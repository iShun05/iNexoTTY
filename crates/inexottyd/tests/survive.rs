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
