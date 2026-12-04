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

use crate::{
    search::{matching_rows, pick, scroll_delta},
    signals::{Scanner, Signal},
};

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
    /// Resultado de la búsqueda en curso.
    pub found: Option<Found>,
    /// Momento de la última salida del programa.
    pub last_output: Option<Instant>,
    /// Código de salida cuando el programa terminó.
    pub exited: Option<u32>,
    /// Líneas de historial por encima de la pantalla.
    pub scrollback: usize,
    /// Cuántas veces ha pedido atención el programa (campana o notificación).
    pub alerts: u64,
    /// Texto de la última notificación; vacío si solo sonó la campana.
    pub notice: Option<String>,
}

/// Posición dentro de las filas que coinciden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Desde 1; 0 si no hay ninguna.
    pub current: usize,
    pub total: usize,
}

enum Request {
    Find(String, bool),
    EndSearch,
    Prompt(bool),
    Resize(Size),
    Scroll(isize),
    ScrollToBottom,
    Busy(mpsc::Sender<bool>),
    Foreground(mpsc::Sender<Option<Vec<String>>>),
    Text(mpsc::Sender<String>),
    LastOutput(mpsc::Sender<Option<String>>),
    Hyperlink(u16, u16, mpsc::Sender<Option<String>>),
    /// Empieza a grabar en un archivo nuevo, o deja de grabar con `None`.
    Record(Option<(std::path::PathBuf, String)>, mpsc::Sender<Result<(), String>>),
}

#[derive(Default)]
struct Shared {
    frame: Frame,
    status: Status,
    /// Hay un aviso enviado que la interfaz aún no ha recogido.
    notified: bool,
}

/// Une las filas del historial: un salto de línea donde lo puso el programa y ninguno donde
/// solo hubo ajuste por el ancho. Se quitan las líneas en blanco del final.
pub fn join_history(lines: &[tty_vt::HistoryLine]) -> String {
    let mut out = String::new();
    for line in lines {
        out.push_str(&line.text);
        if !line.wrapped {
            out.push('\n');
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// Salida de la última orden terminada, según las marcas de prompt de la shell. El
/// prompt actual dice cuántas líneas ocupa cada prompt (también los de varias líneas).
pub fn last_output(lines: &[tty_vt::HistoryLine]) -> Option<String> {
    let mut logical: Vec<(bool, String)> = Vec::new();
    let mut continues = false;
    for line in lines {
        match logical.last_mut() {
            Some(last) if continues => last.1.push_str(&line.text),
            _ => logical.push((line.prompt, line.text.clone())),
        }
        continues = line.wrapped;
    }
    while logical.last().is_some_and(|l| l.1.trim().is_empty() && !l.0) {
        logical.pop();
    }
    let marks: Vec<usize> = logical.iter().enumerate().filter(|(_, l)| l.0).map(|(i, _)| i).collect();
    let (&current, &previous) = (marks.last()?, marks.get(marks.len().checked_sub(2)?)?);
    let prompt = logical.len() - current;
    let start = (previous + prompt).min(current);
    let text: Vec<&str> = logical[start..current].iter().map(|l| l.1.as_str()).collect();
    let text = text.join("\n");
    let text = text.trim_end();
    (!text.is_empty()).then(|| text.to_owned())
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    // Un pánico en otro hilo no invalida los datos de pantalla.
    shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct Session {
    shared: Arc<Mutex<Shared>>,
    requests: Sender<Request>,
    input: mpsc::Sender<Vec<u8>>,
    pid: Option<u32>,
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
        let pid = spawned.pty.pid();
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
            search: None,
            last_output: None,
            signals: Scanner::default(),
            recorder: None,
            command_since: None,
            alerts: 0,
            notice: None,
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
        Ok(Self { shared, requests, input, pid })
    }

    /// PID de la shell o programa raíz de esta sesión.
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// Estado publicado, sin copiar la pantalla.
    pub fn status(&self) -> Status {
        lock(&self.shared).status.clone()
    }

    /// Busca en el historial: con el mismo texto avanza hacia atrás (`older`) o
    /// hacia delante; con otro empieza por la coincidencia más reciente.
    pub fn find(&self, query: &str, older: bool) {
        let _ = self.requests.send(Request::Find(query.to_owned(), older));
    }

    pub fn end_search(&self) {
        let _ = self.requests.send(Request::EndSearch);
    }

    /// Salta a la orden anterior o siguiente marcada por la shell (OSC 133).
    pub fn jump_to_prompt(&self, older: bool) {
        let _ = self.requests.send(Request::Prompt(older));
    }

    /// Pregunta en el momento si hay un programa en primer plano además de la shell:
    /// un programa silencioso no genera pantallas que lo anuncien.
    pub fn busy(&self) -> bool {
        let (sender, receiver) = mpsc::channel();
        self.requests.send(Request::Busy(sender)).is_ok()
            && receiver.recv_timeout(Duration::from_millis(200)).unwrap_or(false)
    }

    /// Línea de órdenes del programa en primer plano además de la shell.
    pub fn foreground(&self) -> Option<Vec<String>> {
        let (sender, receiver) = mpsc::channel();
        self.requests.send(Request::Foreground(sender)).ok()?;
        receiver.recv_timeout(Duration::from_millis(200)).ok()?
    }

    /// Todo el texto del panel, del historial a la pantalla, sin colores ni espacios finales.
    /// Las filas partidas por el ancho se vuelven a unir. `None` si la sesión no contesta.
    pub fn text(&self) -> Option<String> {
        let (sender, receiver) = mpsc::channel();
        self.requests.send(Request::Text(sender)).ok()?;
        receiver.recv_timeout(Duration::from_secs(2)).ok()
    }

    /// Graba lo que escribe el programa en un archivo nuevo de texto, o deja de grabar.
    pub fn record(&self, target: Option<(std::path::PathBuf, String)>) -> Result<(), String> {
        let (sender, receiver) = mpsc::channel();
        self.requests.send(Request::Record(target, sender)).map_err(|_| "La sesión ha terminado".to_owned())?;
        receiver.recv_timeout(Duration::from_secs(2)).map_err(|_| "La sesión no contesta".to_owned())?
    }

    /// Dirección del hipervínculo OSC 8 en una celda de la vista.
    pub fn hyperlink(&self, col: u16, row: u16) -> Option<String> {
        let (sender, receiver) = mpsc::channel();
        self.requests.send(Request::Hyperlink(col, row, sender)).ok()?;
        receiver.recv_timeout(Duration::from_millis(200)).ok()?
    }

    /// Salida de la última orden; necesita la integración de la shell.
    pub fn last_output(&self) -> Option<String> {
        let (sender, receiver) = mpsc::channel();
        self.requests.send(Request::LastOutput(sender)).ok()?;
        receiver.recv_timeout(Duration::from_secs(2)).ok()?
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

/// Una orden más corta no avisa: se estaba mirando.
const LONG_COMMAND: Duration = Duration::from_secs(10);

/// Texto del aviso al terminar una orden larga.
fn finished_notice(elapsed: Duration) -> Option<String> {
    (elapsed >= LONG_COMMAND).then(|| {
        let s = elapsed.as_secs();
        let time = match s {
            0..60 => format!("{s} s"),
            60..3600 => format!("{} min {} s", s / 60, s % 60),
            _ => format!("{} h {} min", s / 3600, s % 3600 / 60),
        };
        format!("Orden terminada ({time})")
    })
}

struct Worker<W> {
    pty: Pty,
    output: Receiver<Vec<u8>>,
    requests: Receiver<Request>,
    replies: mpsc::Sender<Vec<u8>>,
    shared: Arc<Mutex<Shared>>,
    frame: Frame,
    search: Option<Search>,
    last_output: Option<Instant>,
    signals: Scanner,
    recorder: Option<crate::record::Recorder>,
    /// Desde cuándo corre la orden que marcó la shell.
    command_since: Option<Instant>,
    alerts: u64,
    notice: Option<String>,
    wake: W,
}

struct Search {
    query: String,
    /// Fila elegida, contada desde la más antigua.
    row: Option<usize>,
    found: Found,
}

impl<W: Fn()> Worker<W> {
    fn publish(&mut self, engine: &mut dyn VtEngine, exited: Option<u32>) {
        engine.update(&mut self.frame);
        let status = Status {
            title: engine.title().map(|t| t.chars().filter(|c| !c.is_control()).take(MAX_TITLE).collect()),
            modes: engine.modes(),
            scroll_offset: engine.scroll_offset(),
            cwd: engine.working_dir().and_then(|d| local_path(&d)),
            found: self.search.as_ref().map(|s| s.found),
            last_output: self.last_output,
            exited,
            scrollback: engine.scrollback_len(),
            alerts: self.alerts,
            notice: self.notice.clone(),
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
            Request::Find(query, older) => self.find(engine, query, older),
            Request::EndSearch => {
                self.search = None;
                engine.scroll_to_bottom();
            }
            Request::Prompt(older) => self.jump(engine, older),
            Request::Busy(reply) => {
                let _ = reply.send(self.pty.busy());
            }
            Request::Foreground(reply) => {
                let _ = reply.send(self.pty.foreground_argv());
            }
            Request::Text(reply) => {
                let _ = reply.send(join_history(&engine.history()));
            }
            Request::Hyperlink(col, row, reply) => {
                let _ = reply.send(engine.hyperlink(col, row));
            }
            Request::LastOutput(reply) => {
                let _ = reply.send(last_output(&engine.history()));
            }
            Request::Record(target, reply) => {
                self.recorder = None;
                let result = match target {
                    Some((path, header)) => crate::record::Recorder::create(&path, &header)
                        .map(|r| self.recorder = Some(r))
                        .map_err(|e| e.to_string()),
                    None => Ok(()),
                };
                let _ = reply.send(result);
            }
        }
    }

    fn find(&mut self, engine: &mut dyn VtEngine, query: String, older: bool) {
        let history = engine.history();
        let rows = matching_rows(&history, &query);
        let previous = self.search.as_ref().filter(|s| s.query == query).and_then(|s| s.row);
        let row = pick(&rows, previous, older);
        let current = row.and_then(|r| rows.iter().position(|&x| x == r)).map_or(0, |i| i + 1);
        match row {
            Some(row) => {
                let visible = self.frame.rows.len();
                let delta = scroll_delta(history.len(), visible, engine.scroll_offset(), row, visible / 2);
                engine.scroll(delta);
            }
            None => engine.scroll_to_bottom(),
        }
        self.search = Some(Search { query, row, found: Found { current, total: rows.len() } });
    }

    fn jump(&mut self, engine: &mut dyn VtEngine, older: bool) {
        let history = engine.history();
        let prompts: Vec<usize> = history.iter().enumerate().filter(|(_, l)| l.prompt).map(|(i, _)| i).collect();
        let top = history.len().saturating_sub(self.frame.rows.len() + engine.scroll_offset());
        // Aquí no se da la vuelta: más allá de la última orden se vuelve al final.
        let target = if older {
            prompts.iter().rev().find(|&&r| r < top)
        } else {
            prompts.iter().find(|&&r| r > top)
        };
        match target {
            Some(&row) => {
                let delta = scroll_delta(history.len(), self.frame.rows.len(), engine.scroll_offset(), row, 0);
                engine.scroll(delta);
            }
            None if !older => engine.scroll_to_bottom(),
            None => {}
        }
    }

    fn feed(&mut self, engine: &mut dyn VtEngine, bytes: &[u8]) {
        let mut found = Vec::new();
        self.signals.feed(bytes, &mut found);
        for signal in found {
            let notice = match signal {
                Signal::Notice(text) => Some(text),
                Signal::Bell => None,
                Signal::CommandStart => {
                    self.command_since = Some(Instant::now());
                    continue;
                }
                Signal::CommandEnd => match self.command_since.take().and_then(|since| finished_notice(since.elapsed())) {
                    Some(text) => Some(text),
                    None => continue,
                },
            };
            self.alerts += 1;
            self.notice = notice;
        }
        if let Some(recorder) = &mut self.recorder {
            recorder.write(bytes);
        }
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
                    let query = matches!(request, Request::Busy(_) | Request::Foreground(_));
                    self.apply(&mut engine, request);
                    pending |= !query;
                }
                recv(output) -> chunk => {
                    let Ok(chunk) = chunk else { break };
                    self.feed(&mut engine, &chunk);
                    self.last_output = Some(Instant::now());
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
    #[test]
    fn el_texto_del_panel_une_filas_partidas_y_quita_el_final_vacio() {
        let line = |text: &str, wrapped: bool| tty_vt::HistoryLine { text: text.into(), prompt: false, wrapped };
        let lines = [line("$ ls", false), line("una frase muy larga que se partió", true), line("por el ancho", false), line("", false), line("", false)];
        assert_eq!(super::join_history(&lines), "$ ls\nuna frase muy larga que se partiópor el ancho");
        assert_eq!(super::join_history(&[]), "");
    }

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

#[cfg(test)]
mod notice_tests {
    use super::*;

    #[test]
    fn solo_avisan_las_ordenes_largas() {
        assert_eq!(finished_notice(Duration::from_secs(9)), None);
        assert_eq!(finished_notice(Duration::from_secs(45)).as_deref(), Some("Orden terminada (45 s)"));
        assert_eq!(finished_notice(Duration::from_secs(125)).as_deref(), Some("Orden terminada (2 min 5 s)"));
        assert_eq!(finished_notice(Duration::from_secs(3720)).as_deref(), Some("Orden terminada (1 h 2 min)"));
    }
}

#[cfg(test)]
mod output_tests {
    use super::*;
    use tty_vt::HistoryLine;

    fn line(text: &str, prompt: bool) -> HistoryLine {
        HistoryLine { text: text.into(), prompt, wrapped: false }
    }

    #[test]
    fn salida_de_la_ultima_orden_con_prompt_de_dos_lineas() {
        let lines = [
            line("╭ ~", true), line("╰ ❯ ls", false), line("a.txt", false), line("b.txt", false),
            line("╭ ~", true), line("╰ ❯ nmap 10.0.0.5", false),
            HistoryLine { text: "PORT   STATE ".into(), prompt: false, wrapped: true }, line("SERVICE", false), line("22/tcp open", false), line("", false),
            line("╭ ~", true), line("╰ ❯ ", false), line("", false),
        ];
        assert_eq!(last_output(&lines).as_deref(), Some("PORT   STATE SERVICE\n22/tcp open"));
        assert_eq!(last_output(&lines[..4]), None, "sin prompt anterior no hay orden terminada");
        assert_eq!(last_output(&[line("$ true", true), line("$ ", true)]), None, "una orden sin salida");
    }
}
