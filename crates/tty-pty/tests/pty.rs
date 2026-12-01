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
fn expone_pid_del_proceso_raiz() {
    let mut pty = sh("exec sleep 60");
    assert!(pty.pty.pid().is_some());
    pty.pty.kill().unwrap();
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

#[test]
fn salida_abundante_completa_y_en_orden() {
    let pty = sh("i=0; while [ $i -lt 20000 ]; do echo linea-$i; i=$((i+1)); done; echo fin-total");
    let text = read_until(&pty, "fin-total");
    let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("linea-")).collect();
    assert_eq!(lines.len(), 20000);
    assert!(lines.iter().enumerate().all(|(i, l)| *l == format!("linea-{i}")));
}

#[test]
fn un_goteo_no_se_retiene() {
    let pty = sh("printf primero; sleep 3; printf segundo");
    let start = Instant::now();
    assert!(read_until(&pty, "primero").contains("primero"));
    assert!(start.elapsed() < Duration::from_secs(2), "la salida quedó retenida");
}

#[test]
fn escritura_grande_con_el_programa_ocupado() {
    // El programa tarda en leer: la escritura debe esperar sin perder datos ni fallar.
    let mut pty = sh("stty raw -echo; echo listo; sleep 1; head -c 300000 | wc -c");
    assert!(read_until(&pty, "listo").contains("listo"));
    pty.input.write_all(&vec![b'a'; 300_000]).unwrap();
    assert!(read_until(&pty, "300000").contains("300000"));
}
