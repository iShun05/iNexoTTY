//! Matriz de terminal por motor: colores, enlaces, texto ancho y secuencias de tmux/TUI.
//! Mismo formato que `contract::check`: cada caso devuelve su nombre y si pasa.

use crate::{Color, Frame, Size, VtEngine};

const SIZE: Size = Size { cols: 20, rows: 5 };

fn run<E: VtEngine>(make: &impl Fn(Size, usize) -> E, input: &str) -> (E, Frame) {
    let mut engine = make(SIZE, 1000);
    engine.feed(input.as_bytes());
    let mut frame = Frame::default();
    engine.update(&mut frame);
    (engine, frame)
}

pub fn check<E: VtEngine>(make: impl Fn(Size, usize) -> E) -> Vec<(&'static str, bool)> {
    let mut r = Vec::new();

    // Colores: 16 normales y brillantes, 256, verdadero (con ; y con :), fondo y restablecer.
    let (_, f) = run(&make, "\x1b[31mA\x1b[91mB\x1b[44mC\x1b[104mD\x1b[39;49mE");
    let c = &f.rows[0].cells;
    r.push(("color_16", c[0].fg == Color::Indexed(1) && c[1].fg == Color::Indexed(9)
        && c[2].bg == Color::Indexed(4) && c[3].bg == Color::Indexed(12)
        && c[4].fg == Color::Default && c[4].bg == Color::Default));
    let (_, f) = run(&make, "\x1b[38;5;196mA\x1b[38;2;10;20;30mB\x1b[38:2::40:50:60mC\x1b[48;2;1;2;3mD");
    let c = &f.rows[0].cells;
    r.push(("color_256_y_verdadero", c[0].fg == Color::Indexed(196) && c[1].fg == Color::Rgb(10, 20, 30)
        && c[2].fg == Color::Rgb(40, 50, 60) && c[3].bg == Color::Rgb(1, 2, 3)));
    let (_, f) = run(&make, "\x1b[1;3;4;7mA\x1b[22;23;24;27mB");
    let c = &f.rows[0].cells;
    r.push(("atributos", c[0].attrs.bold && c[0].attrs.italic && c[0].attrs.underline && c[0].attrs.inverse
        && !c[1].attrs.bold && !c[1].attrs.italic && !c[1].attrs.underline && !c[1].attrs.inverse));

    // Enlaces OSC 8: BEL o ST, con parámetros, y se cierran.
    let (e, f) = run(&make, "\x1b]8;;http://a.test/1\x07ab\x1b]8;;\x07c\x1b]8;id=x;http://b.test/2\x1b\\d\x1b]8;;\x1b\\");
    let c = &f.rows[0].cells;
    r.push(("enlaces_osc8", c[0].link && c[1].link && !c[2].link && c[3].link
        && e.hyperlink(1, 0).as_deref() == Some("http://a.test/1")
        && e.hyperlink(3, 0).as_deref() == Some("http://b.test/2")
        && e.hyperlink(2, 0).is_none()));

    // CJK, kana y hangul: ancho doble; el carácter ancho no cabe en la última columna y pasa a la fila siguiente.
    let (_, f) = run(&make, "漢字かな한글x");
    let c = &f.rows[0].cells;
    r.push(("cjk", [0, 2, 4, 6, 8, 10].iter().all(|&i| c[i].width == 2 && c[i + 1].width == 0) && c[12].text == "x"));
    let (_, f) = run(&make, "0123456789012345678漢");
    r.push(("cjk_en_el_borde", f.rows[0].text() == "0123456789012345678" && f.rows[1].cells[0].text == "漢" && f.rows[1].cells[0].width == 2));

    // Emoji: simple, bandera, modificador de tono y secuencia ZWJ ocupan un grafema de 2 columnas.
    for (name, emoji) in [("emoji", "😀"), ("emoji_bandera", "🇪🇸"), ("emoji_tono", "👍🏽"), ("emoji_zwj", "👨\u{200d}👩\u{200d}👧")] {
        let (_, f) = run(&make, &format!("{emoji}x"));
        let c = &f.rows[0].cells;
        r.push((name, c[0].text == emoji && c[0].width == 2 && c[1].width == 0 && c[2].text == "x"));
    }

    // Regiones de desplazamiento (tmux, vim, less): la última fila queda fija.
    let (_, f) = run(&make, "\x1b[1;4r\x1b[5;1Hbarra\x1b[1;1H1\r\n2\r\n3\r\n4\r\n5");
    r.push(("region_de_desplazamiento", f.rows[0].text() == "2" && f.rows[2].text() == "4" && f.rows[3].text() == "5" && f.rows[4].text() == "barra"));
    let (_, f) = run(&make, "a\r\nb\r\nc\x1b[2;1H\x1b[L\x1b[3;1H\x1b[M");
    // IL en la fila 2 empuja "b" a la 3 y "c" a la 4; DL en la 3 devuelve "c" a la 3.
    r.push(("insertar_y_borrar_lineas", f.rows[0].text() == "a" && f.rows[1].text().is_empty() && f.rows[2].text() == "c"));
    let (_, f) = run(&make, "abc\x1b7\x1b[3;3Hz\x1b8d");
    r.push(("guardar_y_restaurar_cursor", f.rows[0].text() == "abcd" && f.rows[2].text() == "  z"));
    let (_, f) = run(&make, "1\r\n2\r\n3\x1b[1;1H\x1bM");
    r.push(("indice_inverso", f.rows[0].text().is_empty() && f.rows[1].text() == "1" && f.rows[2].text() == "2"));
    let (_, f) = run(&make, "xxxxxxxx\x1b[1;4H\x1b[K\x1b[2;1Hyy\x1b[2J");
    r.push(("borrado", f.rows.iter().all(|row| row.text().is_empty())));

    // Dibujo de líneas con el juego de caracteres DEC (bordes de tmux, mc, htop).
    let (_, f) = run(&make, "\x1b(0lqqk\x1b(Bx");
    r.push(("dibujo_de_lineas", f.rows[0].text() == "┌──┐x"));

    // Tabuladores y retroceso.
    let (_, f) = run(&make, "a\tb\x08\x08c");
    let c = &f.rows[0].cells;
    r.push(("tabuladores", c[0].text == "a" && c[7].text == "c" && c[8].text == "b"));

    r
}
