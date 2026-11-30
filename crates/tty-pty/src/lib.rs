//! PTY multiplataforma (Unix y ConPTY) con lectura acotada.

use std::{
    io::{self, Read, Write},
    path::PathBuf,
    thread,
};

use crossbeam_channel::{Receiver, bounded};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// Bloques pendientes como máximo: si el consumidor se retrasa, el programa se frena.
const QUEUE_CHUNKS: usize = 8;
const CHUNK_BYTES: usize = 64 * 1024;

/// Programa a lanzar. Sin `program` se abre la shell del usuario como shell de acceso.
#[derive(Clone, Debug, Default)]
pub struct Command {
    pub program: Option<String>,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    /// Variables heredadas que no deben llegar al programa.
    pub env_remove: Vec<String>,
}

impl Command {
    pub fn new(program: &str, args: &[&str]) -> Self {
        Self {
            program: Some(program.to_owned()),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            ..Self::default()
        }
    }
}

/// Control del proceso y del tamaño.
pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
}

/// Extremos de un PTY recién abierto.
pub struct Spawned {
    pub pty: Pty,
    /// Salida del programa; el canal se cierra al llegar al final.
    pub output: Receiver<Vec<u8>>,
    /// Entrada del programa. Escribir puede bloquear si el programa no lee.
    pub input: Box<dyn Write + Send>,
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { cols: cols.max(1), rows: rows.max(1), pixel_width: 0, pixel_height: 0 }
}

fn other(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

pub fn spawn(command: &Command, cols: u16, rows: u16) -> io::Result<Spawned> {
    let pair = native_pty_system().openpty(size(cols, rows)).map_err(other)?;
    let mut builder = match &command.program {
        Some(program) => {
            let mut builder = CommandBuilder::new(program);
            builder.args(&command.args);
            builder
        }
        None => CommandBuilder::new_default_prog(),
    };
    if let Some(cwd) = &command.cwd {
        builder.cwd(cwd);
    }
    for key in &command.env_remove {
        builder.env_remove(key);
    }
    builder.env("TERM", "xterm-256color");
    for (key, value) in &command.env {
        builder.env(key, value);
    }
    let child = pair.slave.spawn_command(builder).map_err(other)?;
    // Sin cerrar el extremo esclavo no llega el fin de archivo al terminar el programa.
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(other)?;
    let input = pair.master.take_writer().map_err(other)?;
    let (sender, output) = bounded(QUEUE_CHUNKS);
    thread::Builder::new().name("pty-read".into()).spawn(move || {
        let mut buffer = vec![0; CHUNK_BYTES];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    if sender.send(buffer[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    })?;
    Ok(Spawned { pty: Pty { master: pair.master, child }, output, input })
}

impl Pty {
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.master.resize(size(cols, rows)).map_err(other)
    }

    /// Código de salida si el programa ya terminó.
    pub fn try_exit_code(&mut self) -> io::Result<Option<u32>> {
        Ok(self.child.try_wait()?.map(|status| status.exit_code()))
    }

    /// Hay un programa en primer plano distinto del que se lanzó (solo Unix).
    pub fn busy(&self) -> bool {
        #[cfg(unix)]
        {
            let leader = self.master.process_group_leader().and_then(|p| u32::try_from(p).ok());
            leader.zip(self.child.process_id()).is_some_and(|(leader, child)| leader != child)
        }
        #[cfg(not(unix))]
        false
    }

    pub fn kill(&mut self) -> io::Result<()> {
        self.child.kill()
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
