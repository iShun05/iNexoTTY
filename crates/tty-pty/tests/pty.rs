//! Pruebas con procesos reales. Solo Unix: en Windows faltan por escribir y ejecutar.
#![cfg(unix)]

use std::{
    io::Write,
    time::{Duration, Instant},
};

use tty_pty::{Command, Spawned, spawn};

const LIMIT: Duration = Duration::from_secs(5);

fn sh(script: &str) -> Spawned {
    spawn(&Command::new("/bin/sh", &["-c", script]), 80, 24).unwrap()
}

fn read_until(pty: &Spawned, needle: &str) -> String {
    let start = Instant::now();
    let mut text = String::new();
    while !text.contains(needle) && start.elapsed() < LIMIT {
        match pty.output.recv_timeout(Duration::from_millis(100)) {
            Ok(chunk) => text.push_str(&String::from_utf8_lossy(&chunk)),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    text
}

fn exit_code(pty: &mut Spawned) -> Option<u32> {
    let start = Instant::now();
    while start.elapsed() < LIMIT {
        if let Some(code) = pty.pty.try_exit_code().unwrap() {
            return Some(code);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

#[test]
fn salida_y_codigo() {
    let mut pty = sh("echo hola; exit 7");
    assert!(read_until(&pty, "hola").contains("hola"));
    assert_eq!(exit_code(&mut pty), Some(7));
}

#[test]
fn escritura() {
    let mut pty = sh("read x; echo recibido-$x");
    pty.input.write_all(b"abc\n").unwrap();
    assert!(read_until(&pty, "recibido-abc").contains("recibido-abc"));
}

#[test]
fn redimensionado() {
    let mut pty = sh("read x; stty size");
    pty.pty.resize(100, 30).unwrap();
    pty.input.write_all(b"\n").unwrap();
    assert!(read_until(&pty, "30 100").contains("30 100"));
}

#[test]
fn contrapresion_y_ctrl_c() {
    let mut pty = sh("exec yes");
    // Sin consumir, la cola se llena y el programa queda frenado sin crecer en memoria.
    std::thread::sleep(Duration::from_millis(300));
    pty.input.write_all(&[3]).unwrap();
    let start = Instant::now();
    while pty.output.recv_timeout(Duration::from_millis(200)).is_ok() && start.elapsed() < LIMIT {}
    assert!(exit_code(&mut pty).is_some(), "yes no terminó tras Ctrl+C");
}

#[test]
fn terminar() {
    let mut pty = sh("exec sleep 60");
    pty.pty.kill().unwrap();
    assert!(exit_code(&mut pty).is_some());
}

#[test]
fn shell_de_acceso_por_defecto() {
    let mut pty = spawn(&Command::default(), 80, 24).unwrap();
    pty.input.write_all(b"echo marca-$((40+2))\n").unwrap();
    assert!(read_until(&pty, "marca-42").contains("marca-42"));
}

#[test]
fn quita_variables_heredadas() {
    // `CARGO_PKG_NAME` la hereda este proceso de prueba.
    let mut command = Command::new("/bin/sh", &["-c", "echo \"[${CARGO_PKG_NAME-sin}]\""]);
    command.env_remove.push("CARGO_PKG_NAME".into());
    let pty = spawn(&command, 80, 24).unwrap();
    assert!(read_until(&pty, "[sin]").contains("[sin]"));
}
