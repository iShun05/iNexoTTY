//! Lectura por tandas en Unix. El PTY de macOS entrega alrededor de 1 KiB por
//! lectura: dormir entre una y otra frena al programa, así que se insiste unos
//! microsegundos antes de esperar y los trozos se juntan antes de entregarlos.

use std::{
    io::{self, Read, Write},
    os::fd::{AsRawFd, BorrowedFd, OwnedFd, RawFd},
    time::{Duration, Instant},
};

use crossbeam_channel::Sender;

use crate::CHUNK_BYTES;

/// Tiempo insistiendo sin datos antes de entregar lo leído y dormir.
const SPIN: Duration = Duration::from_micros(10);
/// Con un goteo continuo no se retiene una tanda más que esto.
const MAX_BATCH: Duration = Duration::from_millis(2);

type Input = Box<dyn Write + Send>;

/// Pone el descriptor maestro en modo no bloqueante. Si no se puede, devuelve la
/// entrada tal cual y se sigue leyendo en modo bloqueante.
pub(crate) fn prepare(fd: Option<RawFd>, input: Input) -> io::Result<(Input, Option<OwnedFd>)> {
    let Some(fd) = fd else { return Ok((input, None)) };
    // SAFETY: `fd` es el descriptor del PTY maestro, abierto durante esta llamada.
    let master = unsafe { BorrowedFd::borrow_raw(fd) };
    // Copias propias: siguen valiendo aunque el PTY se suelte antes que los hilos.
    let (reading, writing) = (master.try_clone_to_owned()?, master.try_clone_to_owned()?);
    // SAFETY: `fcntl` solo consulta y cambia las marcas de un descriptor abierto.
    let changed = unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        flags >= 0 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == 0
    };
    if !changed {
        return Ok((input, None));
    }
    Ok((Box::new(Waiting { inner: input, fd: writing }), Some(reading)))
}

/// Espera a que el descriptor admita la operación. `false` si ya no sirve.
fn wait(fd: &OwnedFd, events: libc::c_short) -> bool {
    let mut poll = libc::pollfd { fd: fd.as_raw_fd(), events, revents: 0 };
    loop {
        // SAFETY: se pasa un único `pollfd` válido.
        if unsafe { libc::poll(&mut poll, 1, -1) } >= 0 {
            return poll.revents & events != 0;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return false;
        }
    }
}

/// Escritura que espera cuando el programa no está leyendo.
struct Waiting {
    inner: Input,
    fd: OwnedFd,
}

impl Write for Waiting {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        loop {
            match self.inner.write(buf) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if !wait(&self.fd, libc::POLLOUT) {
                        return Err(io::ErrorKind::BrokenPipe.into());
                    }
                }
                result => return result,
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub(crate) fn read_batches(mut reader: impl Read, fd: &OwnedFd, sender: &Sender<Vec<u8>>) {
    let mut buffer = vec![0; CHUNK_BYTES];
    let mut filled = 0;
    let mut started = Instant::now();
    let mut idle: Option<Instant> = None;
    // Entrega lo acumulado; `false` si ya nadie escucha.
    let send = |buffer: &[u8], filled: &mut usize| {
        let length = std::mem::take(filled);
        length == 0 || sender.send(buffer[..length].to_vec()).is_ok()
    };
    loop {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(n) => {
                if filled == 0 {
                    started = Instant::now();
                }
                filled += n;
                idle = None;
                if (filled == buffer.len() || started.elapsed() >= MAX_BATCH) && !send(&buffer, &mut filled) {
                    return;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if idle.get_or_insert_with(Instant::now).elapsed() < SPIN {
                    std::hint::spin_loop();
                    continue;
                }
                if !send(&buffer, &mut filled) {
                    return;
                }
                // Con el otro extremo cerrado quedan datos o un fin de archivo por leer.
                wait(fd, libc::POLLIN);
                idle = None;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    send(&buffer, &mut filled);
}
