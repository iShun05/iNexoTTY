//! Una sesión: un programa en un PTY y un motor VT en su propio hilo.

use std::{
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, mpsc},
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, Sender, at, never, select, unbounded};
use tty_pty::{Command, Pty};
use tty_vt::{Frame, Modes, Size, VtEngine};

/// Como mucho se publica una pantalla en este intervalo: preparar una tras cada
/// lectura del PTY (unos 1 KiB en macOS) costaba más que analizar la salida.
const FRAME_INTERVAL: Duration = Duration::from_millis(8);
const MAX_TITLE: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub title: Option<String>,
    pub modes: Modes,
    pub scroll_offset: usize,
    /// Directorio anunciado por la shell (OSC 7).
    pub cwd: Option<PathBuf>,
    /// Código de salida cuando el programa terminó.
    pub exited: Option<u32>,
}

enum Request {
    Resize(Size),
    Scroll(isize),
    ScrollToBottom,
    Busy(mpsc::Sender<bool>),
}

#[derive(Default)]
struct Shared {
    frame: Frame,
    status: Status,
    /// Hay un aviso enviado que la interfaz aún no ha recogido.
    notified: bool,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    // Un pánico en otro hilo no invalida los datos de pantalla.
    shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct Session {
    shared: Arc<Mutex<Shared>>,
    requests: Sender<Request>,
    input: mpsc::Sender<Vec<u8>>,
}

impl Session {
    /// `make` crea el motor dentro del hilo de la sesión; `wake` avisa de cambios.
    pub fn spawn<E, F, W>(command: Command, size: Size, make: F, wake: W) -> io::Result<Self>
    where
        E: VtEngine,
        F: FnOnce(Size) -> Result<E, String> + Send + 'static,
        W: Fn() + Send + 'static,
    {
        let spawned = tty_pty::spawn(&command, size.cols, size.rows)?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (requests, request_receiver) = unbounded();
        let (input, input_receiver) = mpsc::channel::<Vec<u8>>();
        // La escritura va en su propio hilo: así Ctrl+C no espera a la salida pendiente.
        let mut writer = spawned.input;
        thread::Builder::new().name("pty-write".into()).spawn(move || {
            for bytes in input_receiver {
                if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
                    break;
                }
            }
        })?;
        let worker = Worker {
            pty: spawned.pty,
            output: spawned.output,
            requests: request_receiver,
            replies: input.clone(),
            shared: Arc::clone(&shared),
            frame: Frame::default(),
            wake,
        };
        thread::Builder::new().name("vt".into()).spawn(move || match make(size) {
            Ok(engine) => worker.run(engine),
            Err(error) => {
                eprintln!("no se pudo crear el motor VT: {error}");
                lock(&worker.shared).status.exited = Some(1);
                (worker.wake)();
            }
        })?;
        Ok(Self { shared, requests, input })
    }

    /// Estado publicado, sin copiar la pantalla.
    pub fn status(&self) -> Status {
        lock(&self.shared).status.clone()
    }

    /// Pregunta en el momento si hay un programa en primer plano además de la shell:
    /// un programa silencioso no genera pantallas que lo anuncien.
    pub fn busy(&self) -> bool {
        let (sender, receiver) = mpsc::channel();
        self.requests.send(Request::Busy(sender)).is_ok()
            && receiver.recv_timeout(Duration::from_millis(200)).unwrap_or(false)
    }

    pub fn input(&self, bytes: Vec<u8>) {
        // Si el programa ya terminó no hay a quién escribir.
        let _ = self.input.send(bytes);
    }

    pub fn resize(&self, size: Size) {
        let _ = self.requests.send(Request::Resize(size));
    }

    pub fn scroll(&self, delta: isize) {
        let _ = self.requests.send(Request::Scroll(delta));
    }

    pub fn scroll_to_bottom(&self) {
        let _ = self.requests.send(Request::ScrollToBottom);
    }

    /// Copia en `frame` las filas cambiadas desde la última llamada y las marca.
    /// La marca se acumula: la interfaz la quita cuando de verdad dibuja la fila.
    pub fn snapshot(&self, frame: &mut Frame) -> Status {
        let mut shared = lock(&self.shared);
        shared.notified = false;
        frame.rows.resize_with(shared.frame.rows.len(), Default::default);
        for (target, source) in frame.rows.iter_mut().zip(shared.frame.rows.iter_mut()) {
            if source.dirty || target.cells.len() != source.cells.len() {
                target.cells.clone_from(&source.cells);
                target.wrapped = source.wrapped;
                target.dirty = true;
                source.dirty = false;
            }
        }
        frame.cursor = shared.frame.cursor;
        shared.status.clone()
    }
}

/// Ruta de un OSC 7 (`file://equipo/ruta` con %XX). Solo rutas absolutas.
fn local_path(value: &str) -> Option<PathBuf> {
    let path = match value.strip_prefix("file://") {
        Some(rest) => &rest[rest.find('/')?..],
        None => value,
    };
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let hex = tail.get(..2).filter(|h| first == b'%' && h.iter().all(u8::is_ascii_hexdigit));
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                rest = &tail[2..];
            }
            None => {
                bytes.push(first);
                rest = tail;
            }
        }
    }
    let path = PathBuf::from(String::from_utf8(bytes).ok()?);
    path.is_absolute().then_some(path)
}

struct Worker<W> {
    pty: Pty,
    output: Receiver<Vec<u8>>,
    requests: Receiver<Request>,
    replies: mpsc::Sender<Vec<u8>>,
    shared: Arc<Mutex<Shared>>,
    frame: Frame,
    wake: W,
}

impl<W: Fn()> Worker<W> {
    fn publish(&mut self, engine: &mut dyn VtEngine, exited: Option<u32>) {
        engine.update(&mut self.frame);
        let status = Status {
            title: engine.title().map(|t| t.chars().filter(|c| !c.is_control()).take(MAX_TITLE).collect()),
            modes: engine.modes(),
            scroll_offset: engine.scroll_offset(),
            cwd: engine.working_dir().and_then(|d| local_path(&d)),
            exited,
        };
        let mut shared = lock(&self.shared);
        shared.frame.rows.resize_with(self.frame.rows.len(), Default::default);
        for (target, source) in shared.frame.rows.iter_mut().zip(&self.frame.rows) {
            if source.dirty || target.cells.len() != source.cells.len() {
                target.cells.clone_from(&source.cells);
                target.wrapped = source.wrapped;
                target.dirty = true;
            }
        }
        shared.frame.cursor = self.frame.cursor;
        shared.status = status;
        let notify = !shared.notified;
        shared.notified = true;
        drop(shared);
        if notify {
            (self.wake)();
        }
    }

    fn apply(&mut self, engine: &mut dyn VtEngine, request: Request) {
        match request {
            Request::Resize(size) => {
                engine.resize(size);
                if let Err(error) = self.pty.resize(size.cols, size.rows) {
                    eprintln!("no se pudo redimensionar el PTY: {error}");
                }
            }
            Request::Scroll(delta) => engine.scroll(delta),
            Request::ScrollToBottom => engine.scroll_to_bottom(),
            Request::Busy(reply) => {
                let _ = reply.send(self.pty.busy());
            }
        }
    }

    fn feed(&self, engine: &mut dyn VtEngine, bytes: &[u8]) {
        engine.feed(bytes);
        let replies = engine.take_replies();
        if !replies.is_empty() {
            let _ = self.replies.send(replies);
        }
    }

    fn run(mut self, mut engine: impl VtEngine) {
        let requests = self.requests.clone();
        let output = self.output.clone();
        let mut last_publish: Option<Instant> = None;
        // Hay cambios sin publicar: se publican al cumplirse el intervalo.
        let mut pending = false;
        loop {
            let deadline = match last_publish {
                Some(last) if pending => at(last + FRAME_INTERVAL),
                _ => never(),
            };
            select! {
                recv(requests) -> request => {
                    // El canal se cierra al soltar la sesión: termina el programa.
                    let Ok(request) = request else { return };
                    self.apply(&mut engine, request);
                    pending = true;
                }
                recv(output) -> chunk => {
                    let Ok(chunk) = chunk else { break };
                    self.feed(&mut engine, &chunk);
                    // Con salida continua se siguen atendiendo las peticiones.
                    while let Ok(request) = requests.try_recv() {
                        self.apply(&mut engine, request);
                    }
                    pending = true;
                }
                recv(deadline) -> _ => {}
            }
            // Tras una pausa, el primer cambio se ve al instante.
            if pending && last_publish.is_none_or(|last| last.elapsed() >= FRAME_INTERVAL) {
                self.publish(&mut engine, None);
                last_publish = Some(Instant::now());
                pending = false;
            }
        }
        // Fin de la salida: se espera brevemente el código de salida.
        let deadline = Instant::now() + Duration::from_secs(2);
        let code = loop {
            match self.pty.try_exit_code() {
                Ok(Some(code)) => break code,
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                _ => break 1,
            }
        };
        self.publish(&mut engine, Some(code));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn rutas_osc7() {
        let ok = |v: &str| local_path(v).unwrap().display().to_string();
        assert_eq!(ok("file://mac.local/Users/a/Mis%20cosas/%C3%B1"), "/Users/a/Mis cosas/ñ");
        assert_eq!(ok("file:///tmp"), "/tmp");
        assert_eq!(ok("/a/100%"), "/a/100%");
        assert_eq!(local_path("file://soloequipo"), None);
        assert_eq!(local_path("relativa"), None);
        assert_eq!(local_path("%ff/x"), None);
    }
}
