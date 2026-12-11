//! `inexottyd`: posee los PTY; las ventanas y la CLI son clientes que se unen y se sueltan.
//! Al soltarse un cliente el proceso sigue; al volver a unirse recibe la salida reciente.
#![cfg(unix)]

pub mod client;

use std::{
    collections::{HashMap, VecDeque},
    io::Write,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use serde::{Deserialize, Serialize};
use tty_pty::{Command, Pty};

/// Salida reciente que se reenvía al unirse. Es texto crudo, no el estado de pantalla:
/// una pantalla completa de una TUI puede reconstruirse a medias hasta el siguiente repintado.
const REPLAY_BYTES: usize = 256 * 1024;
const MAX_SESSIONS: usize = 256;
const MAX_INPUT: usize = 64 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Request {
    Spawn { program: Option<String>, args: Vec<String>, cwd: Option<PathBuf>, cols: u16, rows: u16 },
    List,
    /// Convierte la conexión en flujo: llegan `Output` y `Exited` hasta que se cierre.
    Attach { id: u32 },
    Input { id: u32, data: Vec<u8> },
    Resize { id: u32, cols: u16, rows: u16 },
    /// Termina el proceso y olvida la sesión.
    Kill { id: u32 },
    Shutdown,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Response {
    Ok,
    Spawned { id: u32 },
    Sessions(Vec<Info>),
    Output(Vec<u8>),
    Exited(Option<u32>),
    Error(String),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Info {
    pub id: u32,
    pub pid: Option<u32>,
    pub exited: Option<u32>,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Default)]
struct State {
    ring: VecDeque<u8>,
    subs: Vec<Sender<Response>>,
    exit: Option<Option<u32>>,
    size: (u16, u16),
}

struct Session {
    pty: Mutex<Pty>,
    input: Mutex<Box<dyn Write + Send>>,
    pid: Option<u32>,
    state: Mutex<State>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Session {
    fn broadcast(&self, msg: Response) {
        // Un cliente lento se descarta (puede volver a unirse); nunca frena al PTY.
        lock(&self.state).subs.retain(|s| !matches!(s.try_send(msg.clone()), Err(TrySendError::Full(_) | TrySendError::Disconnected(_))));
    }

    fn pump(self: Arc<Self>, output: Receiver<Vec<u8>>) {
        for chunk in output {
            {
                let mut st = lock(&self.state);
                st.ring.extend(&chunk);
                let extra = st.ring.len().saturating_sub(REPLAY_BYTES);
                st.ring.drain(..extra);
            }
            self.broadcast(Response::Output(chunk));
        }
        let mut tries = 0;
        let code = loop {
            if let Ok(Some(c)) = lock(&self.pty).try_exit_code() {
                break Some(c);
            }
            // shortcut: sondeo cada 20 ms; sin código tras 5 s se informa None. Cambiar por espera bloqueante si pesa.
            thread::sleep(Duration::from_millis(20));
            if lock(&self.state).exit.is_some() {
                return;
            }
            tries += 1;
            if tries > 250 {
                break None;
            }
        };
        lock(&self.state).exit = Some(code);
        self.broadcast(Response::Exited(code));
    }

    fn info(&self, id: u32) -> Info {
        let st = lock(&self.state);
        Info { id, pid: self.pid, exited: st.exit.flatten(), cols: st.size.0, rows: st.size.1 }
    }
}

#[derive(Default)]
pub struct Daemon {
    sessions: Mutex<HashMap<u32, Arc<Session>>>,
    next: AtomicU32,
    stop: AtomicBool,
}

impl Daemon {
    /// Atiende conexiones hasta recibir `Shutdown`.
    pub fn serve(self, listener: &tty_ipc::Listener) {
        let me = Arc::new(self);
        while !me.stop.load(Ordering::Acquire) {
            let Ok(stream) = listener.accept() else { continue };
            if me.stop.load(Ordering::Acquire) {
                break;
            }
            let me = me.clone();
            let path = listener.path().to_owned();
            thread::spawn(move || me.connection(stream, &path));
        }
        for s in lock(&me.sessions).values() {
            let _ = lock(&s.pty).kill();
        }
    }

    fn get(&self, id: u32) -> Result<Arc<Session>, String> {
        lock(&self.sessions).get(&id).cloned().ok_or_else(|| format!("sesión {id} no existe"))
    }

    fn connection(&self, stream: UnixStream, path: &std::path::Path) {
        let out = Arc::new(Mutex::new(match stream.try_clone() {
            Ok(s) => s,
            Err(_) => return,
        }));
        let send = |r: &Response| tty_ipc::write_frame(&mut *lock(&out), r).is_ok();
        let mut reader = stream;
        let mut attached = false;
        // Error de protocolo o de E/S: se corta la conexión; los PTY siguen vivos.
        while let Ok(Some(req)) = tty_ipc::read_frame::<Request>(&mut reader) {
            let reply = match req {
                Request::Attach { id } if attached => Response::Error(format!("ya unido; id {id} ignorado")),
                Request::Attach { id } => match self.get(id) {
                    Ok(s) => {
                        attached = true;
                        let rx = subscribe(&s);
                        let out = out.clone();
                        thread::spawn(move || {
                            for msg in rx {
                                if tty_ipc::write_frame(&mut *lock(&out), &msg).is_err() {
                                    break;
                                }
                            }
                        });
                        continue;
                    }
                    Err(e) => Response::Error(e),
                },
                Request::Shutdown => {
                    self.stop.store(true, Ordering::Release);
                    let _ = send(&Response::Ok);
                    let _ = UnixStream::connect(path); // despierta accept()
                    return;
                }
                other => self.handle(other),
            };
            if !send(&reply) {
                break;
            }
        }
    }

    fn handle(&self, req: Request) -> Response {
        match req {
            Request::Spawn { cols: 0, .. } | Request::Spawn { rows: 0, .. } | Request::Resize { cols: 0, .. } | Request::Resize { rows: 0, .. } => {
                Response::Error("tamaño inválido: columnas y filas deben ser > 0".into())
            }
            Request::Spawn { program, args, cwd, cols, rows } => {
                if lock(&self.sessions).len() >= MAX_SESSIONS {
                    return Response::Error("demasiadas sesiones".into());
                }
                let cmd = Command { program, args, cwd, ..Command::default() };
                match tty_pty::spawn(&cmd, cols, rows) {
                    Ok(sp) => {
                        let s = Arc::new(Session {
                            pid: sp.pty.pid(),
                            pty: Mutex::new(sp.pty),
                            input: Mutex::new(sp.input),
                            state: Mutex::new(State { size: (cols, rows), ..State::default() }),
                        });
                        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
                        lock(&self.sessions).insert(id, s.clone());
                        thread::spawn(move || s.pump(sp.output));
                        Response::Spawned { id }
                    }
                    Err(e) => Response::Error(e.to_string()),
                }
            }
            Request::List => {
                let mut v: Vec<_> = lock(&self.sessions).iter().map(|(id, s)| s.info(*id)).collect();
                v.sort_by_key(|i| i.id);
                Response::Sessions(v)
            }
            Request::Input { id, data } if data.len() > MAX_INPUT => Response::Error(format!("entrada de {id} demasiado grande")),
            Request::Input { id, data } => self.get(id).map_or_else(Response::Error, |s| match lock(&s.input).write_all(&data) {
                Ok(()) => Response::Ok,
                Err(e) => Response::Error(e.to_string()),
            }),
            Request::Resize { id, cols, rows } => self.get(id).map_or_else(Response::Error, |s| {
                let mut st = lock(&s.state); // el cerrojo cubre comparar, aplicar y guardar: sin carreras entre clientes
                if st.size == (cols, rows) {
                    return Response::Ok; // sin cambio no hay SIGWINCH espurio al hijo
                }
                match lock(&s.pty).resize(cols, rows) {
                    Ok(()) => {
                        st.size = (cols, rows);
                        Response::Ok
                    }
                    Err(e) => Response::Error(e.to_string()),
                }
            }),
            Request::Kill { id } => match lock(&self.sessions).remove(&id) {
                Some(s) => {
                    let _ = lock(&s.pty).kill();
                    Response::Ok
                }
                None => Response::Error(format!("sesión {id} no existe")),
            },
            Request::Attach { .. } | Request::Shutdown => unreachable!("tratados en connection"),
        }
    }
}

/// Cola con el historial y luego lo nuevo, sin huecos ni duplicados (todo bajo un cerrojo).
fn subscribe(s: &Session) -> Receiver<Response> {
    let (tx, rx) = bounded(1024);
    let mut st = lock(&s.state);
    if !st.ring.is_empty() {
        let _ = tx.try_send(Response::Output(st.ring.iter().copied().collect()));
    }
    if let Some(code) = st.exit {
        let _ = tx.try_send(Response::Exited(code));
    }
    st.subs.push(tx);
    rx
}
