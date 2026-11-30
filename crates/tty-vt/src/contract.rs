//! Pruebas de contrato que todo motor debe superar.

use crate::{Color, Frame, MouseMode, Size, VtEngine};

const SIZE: Size = Size { cols: 20, rows: 5 };

fn run<E: VtEngine>(make: &impl Fn(Size, usize) -> E, input: &[u8]) -> (E, Frame) {
    let mut engine = make(SIZE, 1000);
    engine.feed(input);
    let mut frame = Frame::default();
    engine.update(&mut frame);
    (engine, frame)
}

/// Cada caso devuelve su nombre y si pasa; así se comparan motores completos.
pub fn check<E: VtEngine>(make: impl Fn(Size, usize) -> E) -> Vec<(&'static str, bool)> {
    let mut results = Vec::new();

    let (_, f) = run(&make, b"hola\r\nmundo");
    results.push(("texto", f.rows.len() == 5 && f.rows[0].text() == "hola" && f.rows[1].text() == "mundo"));
    results.push(("cursor", f.cursor.col == 5 && f.cursor.row == 1 && f.cursor.visible));

    let (_, f) = run(&make, b"\x1b[1;31mR\x1b[0;38;2;1;2;3;48;5;200mV");
    let (r, v) = (&f.rows[0].cells[0], &f.rows[0].cells[1]);
    results.push(("color", r.fg == Color::Indexed(1) && r.attrs.bold && v.fg == Color::Rgb(1, 2, 3) && v.bg == Color::Indexed(200)));

    let (_, f) = run(&make, "漢x".as_bytes());
    let c = &f.rows[0].cells;
    results.push(("ancho_doble", c[0].text == "漢" && c[0].width == 2 && c[1].width == 0 && c[2].text == "x"));

    let (_, f) = run(&make, "e\u{301}z".as_bytes());
    results.push(("combinado", f.rows[0].cells[0].text == "e\u{301}" && f.rows[0].cells[1].text == "z"));

    let (mut e, _) = run(&make, b"\x1b[3;4H\x1b[6n");
    results.push(("respuesta_dsr", e.take_replies() == b"\x1b[3;4R" && e.take_replies().is_empty()));

    let (mut e, mut f) = run(&make, b"base\x1b[?1049h\x1b[Halterna");
    let alt = f.rows[0].text() == "alterna";
    e.feed(b"\x1b[?1049l");
    e.update(&mut f);
    results.push(("pantalla_alterna", alt && f.rows[0].text() == "base"));

    let (mut e, mut f) = run(&make, b"abcdefghijklmnopqrstuvwxyz");
    let wrapped = f.rows[1].text() == "uvwxyz";
    e.resize(Size { cols: 40, rows: 5 });
    e.update(&mut f);
    results.push(("reajuste", wrapped && f.rows[0].text() == "abcdefghijklmnopqrstuvwxyz" && f.rows[0].cells.len() == 40));

    let lines: String = (0..50).map(|i| format!("l{i}\r\n")).collect();
    let (e, f) = run(&make, lines.as_bytes());
    results.push(("historial", e.scrollback_len() == 46 && f.rows[0].text() == "l46"));

    // El límite se pide en líneas: deben conservarse al menos esas.
    let mut e = make(Size { cols: 120, rows: 5 }, 5000);
    for i in 0..8000 {
        e.feed(format!("{i:0>110}\r\n").as_bytes());
    }
    results.push(("limite_en_lineas", e.scrollback_len() >= 5000));

    let (e, _) = run(&make, b"\x1b]2;mi titulo\x07");
    results.push(("titulo", e.title().as_deref() == Some("mi titulo")));

    let (mut e, mut f) = run(&make, b"a\r\nb\r\nc\r\nd");
    e.update(&mut f);
    e.feed(b"\x1b[4;1HD");
    e.update(&mut f);
    results.push(("filas_sucias", f.rows[3].dirty && !f.rows[0].dirty && !f.rows[1].dirty));

    let mut e = make(SIZE, 1000);
    for byte in "\x1b[32mñ€".as_bytes() {
        e.feed(std::slice::from_ref(byte));
    }
    let mut f = Frame::default();
    e.update(&mut f);
    results.push(("entrada_partida", f.rows[0].text() == "ñ€" && f.rows[0].cells[0].fg == Color::Indexed(2)));

    let (_, f) = run(&make, b"abcdefghijklmnopqrstuvwxyz\r\nfin");
    results.push(("marca_de_ajuste", f.rows[0].wrapped && !f.rows[1].wrapped && !f.rows[2].wrapped));

    let (mut e, _) = run(&make, b"");
    let initial = e.modes();
    e.feed(b"\x1b[?1h\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[?1004h\x1b[?1049h");
    let on = e.modes();
    e.feed(b"\x1b[?1l\x1b[?2004l\x1b[?1002l\x1b[?1006l\x1b[?1004l\x1b[?1049l");
    let off = e.modes();
    results.push(("modos", !initial.app_cursor && !initial.bracketed_paste && initial.mouse == MouseMode::Off
        && on.app_cursor && on.bracketed_paste && on.mouse == MouseMode::Drag && on.sgr_mouse && on.focus_events && on.alt_screen
        && !off.app_cursor && !off.bracketed_paste && off.mouse == MouseMode::Off && !off.alt_screen));

    let lines: String = (0..30).map(|i| format!("l{i}\r\n")).collect();
    let (mut e, mut f) = run(&make, lines.as_bytes());
    let bottom = f.rows[0].text() == "l26" && e.scroll_offset() == 0;
    e.scroll(-3);
    e.update(&mut f);
    let up = f.rows[0].text() == "l23" && f.rows[4].text() == "l27" && e.scroll_offset() == 3 && !f.cursor.visible;
    e.scroll_to_bottom();
    e.update(&mut f);
    results.push(("desplazamiento", bottom && up && f.rows[0].text() == "l26" && e.scroll_offset() == 0 && f.cursor.visible));

    let lines: String = (0..30).map(|i| format!("l{i} ñ 漢\r\n")).collect();
    let (mut e, _) = run(&make, lines.as_bytes());
    e.scroll(-10);
    let history = e.history();
    results.push(("historial_completo", history.len() == 31 && history[0].text == "l0 ñ 漢" && history[29].text == "l29 ñ 漢"
        && history[30].text.is_empty() && e.scroll_offset() == 10));

    // Entrada hostil: no debe provocar pánico.
    let (mut e, mut f) = run(&make, b"\x1b[999999;999999H\x1b[999999@\x1b]8;;\x07\x1bP\xff\xfe\x1b\\\xc3");
    e.resize(Size { cols: 1, rows: 1 });
    e.feed("漢\x1b[99999L".as_bytes());
    e.update(&mut f);
    results.push(("entrada_hostil", f.rows.len() == 1));

    results
}
