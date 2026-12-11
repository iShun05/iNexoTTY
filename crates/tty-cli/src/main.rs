//! `inexottyctl`: gestiona sesiones de `inexottyd` desde la terminal.
//!   ls | new [programa args…] | attach ID | kill ID | stop
//! Desunirse: Ctrl-] (la sesión sigue viva). Solo Unix.
#[cfg(not(unix))]
fn main() {
    eprintln!("inexottyctl: solo Unix por ahora");
    std::process::exit(2);
}

#[cfg(unix)]
fn main() {
    if let Err(e) = unix::run() {
        eprintln!("inexottyctl: {e}");
        std::process::exit(1);
    }
}

#[cfg(unix)]
mod unix {
    use std::{
        io::{self, Read, Write},
        process::{Command, Stdio},
        os::unix::process::CommandExt,
        time::Duration,
    };

    use inexottyd::{Request, Response, client::Client};

    const DETACH: u8 = 0x1d; // Ctrl-]

    /// Conecta; si el daemon no corre (primer uso o caída) lo arranca y espera.
    fn connect() -> io::Result<Client> {
        let path = tty_ipc::default_socket();
        if let Ok(c) = Client::connect(&path) {
            return Ok(c);
        }
        let bin = std::env::current_exe()?.with_file_name("inexottyd");
        let mut cmd = Command::new(bin);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // SAFETY: setsid es async-signal-safe; separa al daemon de esta terminal.
        unsafe { cmd.pre_exec(|| { libc::setsid(); Ok(()) }) };
        cmd.spawn()?;
        Client::connect_retry(&path, Duration::from_secs(5))
    }

    fn expect_ok(r: Response) -> io::Result<()> {
        match r {
            Response::Ok => Ok(()),
            Response::Error(e) => Err(io::Error::other(e)),
            other => Err(io::Error::other(format!("respuesta inesperada: {other:?}"))),
        }
    }

    pub fn run() -> io::Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let id = |i: usize| -> io::Result<u32> {
            args.get(i).and_then(|s| s.parse().ok()).ok_or_else(|| io::Error::other("falta un ID numérico"))
        };
        match args.first().map(String::as_str) {
            Some("ls") => {
                let Response::Sessions(v) = connect()?.call(&Request::List)? else { return Err(io::Error::other("respuesta inesperada")) };
                for i in v {
                    let st = i.exited.map_or("vivo".into(), |c| format!("salió {c}"));
                    println!("{}\tpid {}\t{}x{}\t{st}", i.id, i.pid.unwrap_or(0), i.cols, i.rows);
                }
                Ok(())
            }
            Some("new") => {
                let (cols, rows) = term_size();
                let program = args.get(1).cloned();
                let rest = args.iter().skip(2).cloned().collect();
                match connect()?.call(&Request::Spawn { program, args: rest, cwd: std::env::current_dir().ok(), cols, rows })? {
                    Response::Spawned { id } => {
                        println!("{id}");
                        Ok(())
                    }
                    Response::Error(e) => Err(io::Error::other(e)),
                    other => Err(io::Error::other(format!("respuesta inesperada: {other:?}"))),
                }
            }
            Some("kill") => expect_ok(connect()?.call(&Request::Kill { id: id(1)? })?),
            Some("stop") => expect_ok(connect()?.call(&Request::Shutdown)?),
            Some("attach") => attach(id(1)?),
            _ => Err(io::Error::other("uso: inexottyctl ls | new [programa args…] | attach ID | kill ID | stop")),
        }
    }

    fn term_size() -> (u16, u16) {
        let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
        // SAFETY: ws es válido; si stdout no es tty devuelve error y queda el valor por defecto.
        if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col > 0 && ws.ws_row > 0 { (ws.ws_col, ws.ws_row) } else { (80, 24) }
    }

    struct Raw(libc::termios);
    impl Raw {
        fn enter() -> Option<Self> {
            let mut t: libc::termios = unsafe { std::mem::zeroed() };
            // SAFETY: t es válido; falla si stdin no es un tty.
            if unsafe { libc::tcgetattr(0, &mut t) } != 0 {
                return None;
            }
            let saved = Self(t);
            unsafe { libc::cfmakeraw(&mut t) };
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &t) };
            Some(saved)
        }
    }
    impl Drop for Raw {
        fn drop(&mut self) {
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &self.0) };
        }
    }

    static WINCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    extern "C" fn on_winch(_: libc::c_int) {
        WINCH.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Une la terminal a la sesión. Si la conexión se corta, reintenta (el daemon puede
    /// haberse reiniciado); si la sesión ya no existe, termina con ese error.
    fn attach(id: u32) -> io::Result<()> {
        let _raw = Raw::enter();
        // SAFETY: el manejador solo escribe un atómico (async-signal-safe).
        unsafe { libc::signal(libc::SIGWINCH, on_winch as *const () as libc::sighandler_t) };
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = io::stdin().read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        loop {
            let mut c = connect()?;
            let (cols, rows) = term_size();
            c.send(&Request::Resize { id, cols, rows })?;
            c.send(&Request::Attach { id })?;
            let mut writer = c.0.try_clone()?;
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            let reader = std::thread::spawn(move || {
                let mut c = c;
                let mut out = io::stdout();
                let result = loop {
                    match c.recv() {
                        Ok(Some(Response::Output(b))) => { let _ = out.write_all(&b).and_then(|()| out.flush()); }
                        Ok(Some(Response::Exited(code))) => break Ok(Some(code)),
                        Ok(Some(Response::Error(e))) => break Err(io::Error::other(e)),
                        Ok(Some(_)) => {}
                        Ok(None) | Err(_) => break Ok(None), // conexión perdida
                    }
                };
                let _ = done_tx.send(result);
            });
            // Teclado → daemon, hasta que el lector termine o se pulse Ctrl-].
            let end = loop {
                if let Ok(r) = done_rx.try_recv() { break r; }
                if WINCH.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    let (cols, rows) = term_size();
                    let _ = tty_ipc::write_frame(&mut writer, &Request::Resize { id, cols, rows });
                }
                match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(data) => {
                        if let Some(p) = data.iter().position(|&b| b == DETACH) {
                            if p > 0 { let _ = tty_ipc::write_frame(&mut writer, &Request::Input { id, data: data[..p].to_vec() }); }
                            let _ = writer.shutdown(std::net::Shutdown::Both);
                            let _ = reader.join();
                            eprintln!("\r\n[desunido de {id}]");
                            return Ok(());
                        }
                        let _ = tty_ipc::write_frame(&mut writer, &Request::Input { id, data });
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => return Ok(()), // stdin cerrado
                }
            };
            let _ = reader.join();
            match end {
                Ok(Some(code)) => { eprintln!("\r\n[sesión {id} terminó: {code:?}]"); return Ok(()); }
                Err(e) => return Err(e),
                Ok(None) => { eprintln!("\r\n[conexión perdida; reconectando…]"); std::thread::sleep(Duration::from_millis(300)); }
            }
        }
    }
}
