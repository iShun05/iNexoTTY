/// Límites conocidos de este motor secundario (la app usa Ghostty): no expone OSC 8 y
/// no agrupa banderas, tonos ni secuencias ZWJ en un solo grafema.
const LIMITES: [&str; 4] = ["enlaces_osc8", "emoji_bandera", "emoji_tono", "emoji_zwj"];

#[test]
fn matriz() {
    let results = tty_vt::matrix::check(tty_vt_alacritty::AlacrittyEngine::new);
    let failed: Vec<_> = results.iter().filter(|(n, ok)| !ok && !LIMITES.contains(n)).map(|(n, _)| *n).collect();
    let fixed: Vec<_> = results.iter().filter(|(n, ok)| *ok && LIMITES.contains(n)).map(|(n, _)| *n).collect();
    println!("{} casos, fallan: {failed:?}", results.len());
    assert!(failed.is_empty(), "fallan: {failed:?}");
    assert!(fixed.is_empty(), "ya pasan, quítalos de LIMITES: {fixed:?}");
}
