#[test]
fn contrato() {
    let results = tty_vt::contract::check(tty_vt_alacritty::AlacrittyEngine::new);
    let failed: Vec<_> = results.iter().filter(|(_, ok)| !ok).map(|(n, _)| *n).collect();
    println!("{} casos, fallan: {failed:?}", results.len());
    assert!(failed.is_empty(), "fallan: {failed:?}");
}
