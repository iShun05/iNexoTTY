use std::{
    io,
    os::unix::net::UnixStream,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use crate::{Request, Response};

pub struct Client(pub UnixStream);

impl Client {
    pub fn connect(path: &Path) -> io::Result<Self> {
        tty_ipc::connect(path).map(Self)
    }

    /// Reintenta con espera creciente hasta `wait`: cubre el arranque del daemon o su reinicio tras una caída.
    pub fn connect_retry(path: &Path, wait: Duration) -> io::Result<Self> {
        let end = Instant::now() + wait;
        let mut pause = Duration::from_millis(10);
        loop {
            match Self::connect(path) {
                Ok(c) => return Ok(c),
                // Un directorio inseguro no mejora esperando.
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied || Instant::now() >= end => return Err(e),
                Err(_) => {
                    thread::sleep(pause);
                    pause = (pause * 2).min(Duration::from_millis(500));
                }
            }
        }
    }

    pub fn send(&mut self, r: &Request) -> io::Result<()> {
        tty_ipc::write_frame(&mut self.0, r)
    }

    /// `None` si el daemon cerró la conexión.
    pub fn recv(&mut self) -> io::Result<Option<Response>> {
        tty_ipc::read_frame(&mut self.0)
    }

    /// Petición con una respuesta (no usar tras `Attach`).
    pub fn call(&mut self, r: &Request) -> io::Result<Response> {
        self.send(r)?;
        self.recv()?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }
}
