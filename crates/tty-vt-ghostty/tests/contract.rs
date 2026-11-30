use tty_vt::{Size, VtEngine};
use tty_vt_ghostty::GhosttyEngine;

fn make(size: Size, scrollback: usize) -> GhosttyEngine {
    GhosttyEngine::new(size, scrollback).expect("no se pudo crear el motor")
}

#[test]
fn contrato() {
    let results = tty_vt::contract::check(make);
    let failed: Vec<_> = results.iter().filter(|(_, ok)| !ok).map(|(n, _)| *n).collect();
    println!("{} casos, fallan: {failed:?}", results.len());
    assert!(failed.is_empty(), "fallan: {failed:?}");
}

#[test]
fn directorio_osc7() {
    let mut engine = make(Size { cols: 20, rows: 5 }, 10);
    engine.feed(b"\x1b]7;file://host/proyecto\x07");
    assert_eq!(engine.working_dir().as_deref(), Some("file://host/proyecto"));
}
