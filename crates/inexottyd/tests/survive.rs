#![cfg(unix)]
use std::{path::PathBuf, thread, time::{Duration, Instant}};

use inexottyd::{Daemon, Request, Response, client::Client};

fn start(name: &str) -> (PathBuf, thread::JoinHandle<()>) {
    let dir = std::env::temp_dir().join(format!("inexottyd-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("d.sock");
    let l = tty_ipc::listen(&path).unwrap();
    (path, thread::spawn(move || Daemon::default().serve(&l)))
}

fn c0(p: &PathBuf) -> Client {
    Client::connect(p).unwrap()
}

fn read_until(c: &mut Client, needle: &str) -> String {
    let mut text = String::new();
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        match c.recv().unwrap() {
            Some(Response::Output(b)) => {
                text.push_str(&String::from_utf8_lossy(&b));
                if text.contains(needle) {
                    return text;
                }
            }
            Some(_) => {}
            None => break,
        }
    }
    panic!("no apareció {needle:?}; salida: {text:?}");
}

#[test]
fn session_survives_client_drop_and_replays_on_reattach() {
    let (path, daemon) = start("reattach");
    let mut a = Client::connect(&path).unwrap();
    let Response::Spawned { id } = a.call(&Request::Spawn { program: Some("sh".into()), args: vec![], cwd: None, cols: 80, rows: 24 }).unwrap() else { panic!() };

    a.send(&Request::Attach { id }).unwrap();
    a.send(&Request::Input { id, data: b"echo uno-$((40+2))\n".to_vec() }).unwrap();
    read_until(&mut a, "uno-42");
    drop(a); // la "ventana" se cierra o cae

    let mut b = Client::connect(&path).unwrap();
    let Response::Sessions(v) = b.call(&Request::List).unwrap() else { panic!() };
    assert_eq!((v.len(), v[0].id, v[0].exited), (1, id, None));
    b.send(&Request::Attach { id }).unwrap();
    read_until(&mut b, "uno-42"); // historial reenviado
    b.send(&Request::Input { id, data: b"echo dos; exit 3\n".to_vec() }).unwrap();
    read_until(&mut b, "dos");
    loop {
        match b.recv().unwrap() {
            Some(Response::Exited(code)) => {
                assert_eq!(code, Some(3));
                break;
            }
            Some(_) => {}
            None => panic!("conexión cerrada antes de Exited"),
        }
    }
    assert!(matches!(c0(&path).call(&Request::Kill { id: id + 99 }).unwrap(), Response::Error(_)));
    let mut c = Client::connect(&path).unwrap();
    assert_eq!(c.call(&Request::Shutdown).unwrap(), Response::Ok);
    daemon.join().unwrap();
    assert!(!path.exists());
}

#[test]
fn bad_requests_do_not_kill_the_daemon() {
    let (path, daemon) = start("bad");
    let mut c = Client::connect(&path).unwrap();
    assert!(matches!(c.call(&Request::Attach { id: 7 }).unwrap(), Response::Error(_)));
    assert!(matches!(c.call(&Request::Input { id: 7, data: vec![] }).unwrap(), Response::Error(_)));
    // Mensaje basura: la conexión se corta pero el daemon sigue.
    use std::io::Write;
    let mut raw = Client::connect(&path).unwrap();
    raw.0.write_all(&[0xff, 0xff, 0xff, 0xff]).unwrap();
    assert!(raw.recv().is_err() || raw.recv().unwrap().is_none());
    let mut d = Client::connect_retry(&path, Duration::from_secs(1)).unwrap();
    assert_eq!(d.call(&Request::List).unwrap(), Response::Sessions(vec![]));
    d.call(&Request::Shutdown).unwrap();
    daemon.join().unwrap();
}

/// Hijo que cuenta SIGWINCH y, al recibir `q`, informa tamaño del PTY y cuenta: `SZ:<filas> <cols>-W<n>`.
const PROBE: &str = r#"n=0; trap 'n=$((n+1))' WINCH; while :; do read l; [ "$l" = q ] && echo "SZ:$(stty size)-W$n"; done"#;

fn spawn_probe(c: &mut Client, cols: u16, rows: u16) -> u32 {
    let Response::Spawned { id } = c.call(&Request::Spawn { program: Some("sh".into()), args: vec!["-c".into(), PROBE.into()], cwd: None, cols, rows }).unwrap() else { panic!() };
    id
}

/// Lo que hace `inexottyctl attach` al (re)conectar: Resize y luego Attach.
fn attach_sized(path: &PathBuf, id: u32, cols: u16, rows: u16) -> Client {
    let mut c = Client::connect(path).unwrap();
    c.send(&Request::Resize { id, cols, rows }).unwrap();
    c.send(&Request::Attach { id }).unwrap();
    c
}

fn size_of(path: &PathBuf, id: u32) -> (u16, u16) {
    let Response::Sessions(v) = c0(path).call(&Request::List).unwrap() else { panic!() };
    let i = v.iter().find(|i| i.id == id).unwrap();
    (i.cols, i.rows)
}

#[test]
fn reattach_applies_resize_done_while_detached() {
    let (path, daemon) = start("resize");
    let id = spawn_probe(&mut c0(&path), 80, 24);

    let mut a = attach_sized(&path, id, 80, 24);
    a.send(&Request::Input { id, data: b"q\n".to_vec() }).unwrap();
    read_until(&mut a, "SZ:24 80-W0");
    drop(a);

    let mut b = attach_sized(&path, id, 132, 43); // la ventana cambió de tamaño estando suelta
    b.send(&Request::Input { id, data: b"q\n".to_vec() }).unwrap();
    read_until(&mut b, "SZ:43 132-W1"); // PTY al nuevo tamaño y un solo SIGWINCH
    assert_eq!(size_of(&path, id), (132, 43));

    // Reconectar de nuevo al mismo tamaño no molesta al hijo.
    drop(b);
    let mut c = attach_sized(&path, id, 132, 43);
    c.send(&Request::Input { id, data: b"q\n".to_vec() }).unwrap();
    read_until(&mut c, "SZ:43 132-W1\r\nq\r\nSZ:43 132-W1");

    assert_eq!(c0(&path).call(&Request::Shutdown).unwrap(), Response::Ok);
    daemon.join().unwrap();
}

#[test]
fn reattach_rejects_zero_or_stale_dimensions() {
    let (path, daemon) = start("dims");
    let mut ctl = c0(&path);
    assert!(matches!(ctl.call(&Request::Spawn { program: None, args: vec![], cwd: None, cols: 0, rows: 24 }).unwrap(), Response::Error(_)));
    let id = spawn_probe(&mut ctl, 80, 24);

    for (cols, rows) in [(0, 0), (0, 40), (120, 0)] {
        assert!(matches!(ctl.call(&Request::Resize { id, cols, rows }).unwrap(), Response::Error(_)), "{cols}x{rows}");
        assert_eq!(size_of(&path, id), (80, 24)); // el tamaño guardado no se toca
    }
    assert_eq!(ctl.call(&Request::Resize { id, cols: 80, rows: 24 }).unwrap(), Response::Ok); // igual al guardado

    let mut a = attach_sized(&path, id, 80, 24);
    a.send(&Request::Input { id, data: b"q\n".to_vec() }).unwrap();
    read_until(&mut a, "SZ:24 80-W0"); // ni los rechazados ni el repetido llegaron al hijo
    drop(a);

    for (cols, rows) in [(1, 1), (u16::MAX, u16::MAX)] {
        assert_eq!(ctl.call(&Request::Resize { id, cols, rows }).unwrap(), Response::Ok);
        assert_eq!(size_of(&path, id), (cols, rows));
    }

    let mut b = attach_sized(&path, id, 100, 30); // un attach válido posterior sigue funcionando
    b.send(&Request::Input { id, data: b"q\n".to_vec() }).unwrap();
    read_until(&mut b, "SZ:30 100-W3");
    assert_eq!(size_of(&path, id), (100, 30));

    assert_eq!(ctl.call(&Request::Shutdown).unwrap(), Response::Ok);
    daemon.join().unwrap();
}
