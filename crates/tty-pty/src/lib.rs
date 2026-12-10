//! PTY multiplataforma (Unix y ConPTY) con lectura acotada.

use std::{
    io::{self, Read, Write},
    path::PathBuf,
    thread,
};

use crossbeam_channel::{Receiver, Sender, bounded};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

#[cfg(unix)]
mod unix;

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
    /// También termina los hijos del programa dedicado al cerrar su panel.
    pub kill_process_group: bool,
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
    kill_process_group: bool,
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

/// Shell de acceso. En Windows, PowerShell 7, Windows PowerShell o `%COMSPEC%`, por ese orden.
fn default_prog() -> CommandBuilder {
    #[cfg(windows)]
    {
        let shell = windows_shell(|name| {
            std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
        });
        return CommandBuilder::new(shell.map_or_else(|| std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into()), str::to_owned));
    }
    #[cfg(not(windows))]
    CommandBuilder::new_default_prog()
}

/// Primera shell de PowerShell presente según `exists`.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_shell(exists: impl Fn(&str) -> bool) -> Option<&'static str> {
    ["pwsh.exe", "powershell.exe"].into_iter().find(|name| exists(name))
}

pub fn spawn(command: &Command, cols: u16, rows: u16) -> io::Result<Spawned> {
    let pair = native_pty_system().openpty(size(cols, rows)).map_err(other)?;
    let mut builder = match &command.program {
        Some(program) => {
            let mut builder = CommandBuilder::new(program);
            builder.args(&command.args);
            builder
        }
        None => default_prog(),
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
    let reader = pair.master.try_clone_reader().map_err(other)?;
    let input = pair.master.take_writer().map_err(other)?;
    // En Unix el descriptor pasa a no bloqueante para leer por tandas; lectura y
    // escritura comparten ese modo, así que se preparan juntas.
    #[cfg(unix)]
    let (input, waiter) = unix::prepare(pair.master.as_raw_fd(), input)?;
    let (sender, output) = bounded(QUEUE_CHUNKS);
    thread::Builder::new().name("pty-read".into()).spawn(move || {
        #[cfg(unix)]
        if let Some(waiter) = waiter {
            return unix::read_batches(reader, &waiter, &sender);
        }
        read_blocking(reader, &sender);
    })?;
    Ok(Spawned {
        pty: Pty {
            master: pair.master,
            child,
            kill_process_group: command.kill_process_group,
        },
        output,
        input,
    })
}

/// Lectura sencilla: entrega cada bloque según llega.
fn read_blocking(mut reader: impl Read, sender: &Sender<Vec<u8>>) {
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
}

impl Pty {
    /// PID del proceso raíz lanzado en este PTY.
    pub fn pid(&self) -> Option<u32> {
        self.child.process_id()
    }

    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.master.resize(size(cols, rows)).map_err(other)
    }

    /// Código de salida si el programa ya terminó.
    pub fn try_exit_code(&mut self) -> io::Result<Option<u32>> {
        Ok(self.child.try_wait()?.map(|status| status.exit_code()))
    }

    /// Hay un programa en primer plano distinto del que se lanzó (solo Unix; ConPTY no lo expone).
    pub fn busy(&self) -> bool {
        #[cfg(unix)]
        {
            let leader = self.master.process_group_leader().and_then(|p| u32::try_from(p).ok());
            leader.zip(self.child.process_id()).is_some_and(|(leader, child)| leader != child)
        }
        #[cfg(not(unix))]
        false
    }

    /// Línea de órdenes del programa en primer plano, si no es el que se lanzó.
    pub fn foreground_argv(&self) -> Option<Vec<String>> {
        #[cfg(unix)]
        if self.busy() {
            return process_argv(self.master.process_group_leader()?);
        }
        None
    }

    pub fn kill(&mut self) -> io::Result<()> {
        self.child.kill()
    }
}

/// Argumentos de un proceso propio.
#[cfg(target_os = "macos")]
fn process_argv(pid: libc::pid_t) -> Option<Vec<String>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size: libc::size_t = 0;
    // SAFETY: con el destino nulo, `sysctl` solo escribe el tamaño necesario.
    let sized = unsafe { libc::sysctl(mib.as_mut_ptr(), 3, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) };
    if sized != 0 || size < 4 {
        return None;
    }
    let mut data = vec![0u8; size];
    // SAFETY: `data` tiene `size` bytes y `sysctl` no escribe más de ese tamaño.
    let read = unsafe { libc::sysctl(mib.as_mut_ptr(), 3, data.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
    if read != 0 {
        return None;
    }
    parse_procargs(data.get(..size)?)
}

/// Formato de `KERN_PROCARGS2`: número de argumentos, ruta del ejecutable, ceros de
/// relleno y los argumentos terminados en cero. Detrás va el entorno, que se ignora.
#[cfg(target_os = "macos")]
fn parse_procargs(data: &[u8]) -> Option<Vec<String>> {
    let count = usize::try_from(i32::from_ne_bytes(data.get(..4)?.try_into().ok()?)).ok()?;
    let rest = data.get(4..)?;
    let end = rest.iter().position(|&b| b == 0)?;
    let rest = &rest[end..];
    let start = rest.iter().position(|&b| b != 0)?;
    Some(rest[start..].split(|&b| b == 0).take(count.min(64)).map(|a| String::from_utf8_lossy(a).into_owned()).collect())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn process_argv(pid: libc::pid_t) -> Option<Vec<String>> {
    let data = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let args: Vec<String> = data.split(|&b| b == 0).filter(|a| !a.is_empty()).take(64).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
    (!args.is_empty()).then_some(args)
}

impl Drop for Pty {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            #[cfg(windows)]
            if self.kill_process_group
                && let Some(pid) = self.child.process_id()
            {
                // `kill` solo termina el proceso raíz: `taskkill /T` alcanza también a sus hijos.
                let _ = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).output();
            }
            #[cfg(unix)]
            if self.kill_process_group
                && let Some(pid) = self.child.process_id().and_then(|pid| libc::pid_t::try_from(pid).ok())
                && pid > 1
            {
                // Solo el grupo independiente del proceso que acabamos de comprobar.
                unsafe {
                    if libc::getpgid(pid) == pid {
                        let _ = libc::killpg(pid, libc::SIGKILL);
                    }
                }
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefiere_pwsh_y_cae_a_windows_powershell() {
        assert_eq!(windows_shell(|_| true), Some("pwsh.exe"));
        assert_eq!(windows_shell(|n| n == "powershell.exe"), Some("powershell.exe"));
        assert_eq!(windows_shell(|_| false), None);
    }
}
