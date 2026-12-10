use tty_vt::Size;
use tty_vt_ghostty::GhosttyEngine;

#[test]
fn matriz() {
    let make = |size: Size, scrollback| GhosttyEngine::new(size, scrollback).expect("no se pudo crear el motor");
    let results = tty_vt::matrix::check(make);
    let failed: Vec<_> = results.iter().filter(|(_, ok)| !ok).map(|(n, _)| *n).collect();
    println!("{} casos, fallan: {failed:?}", results.len());
    assert!(failed.is_empty(), "fallan: {failed:?}");
}
