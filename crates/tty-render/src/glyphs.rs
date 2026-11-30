//! Líneas de caja y elementos de bloque dibujados como rectángulos: así encajan de
//! celda a celda con cualquier fuente e interlineado.

/// Rectángulo relativo a la celda, en píxeles, con su opacidad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub alpha: f32,
}

const NONE: u8 = 0;
const L: u8 = 1;
const H: u8 = 2;

/// Brazos (izquierda, derecha, arriba, abajo) de las líneas finas y gruesas.
fn arms(c: char) -> Option<[u8; 4]> {
    let n = c as u32;
    // Las tablas siguen el orden de Unicode dentro de cada familia.
    let pick = |base: u32, table: &[[u8; 4]]| table.get(n.checked_sub(base)? as usize).copied();
    match n {
        0x2500 => Some([L, L, 0, 0]),
        0x2501 => Some([H, H, 0, 0]),
        0x2502 => Some([0, 0, L, L]),
        0x2503 => Some([0, 0, H, H]),
        0x250C..=0x250F => pick(0x250C, &[[0, L, 0, L], [0, H, 0, L], [0, L, 0, H], [0, H, 0, H]]),
        0x2510..=0x2513 => pick(0x2510, &[[L, 0, 0, L], [H, 0, 0, L], [L, 0, 0, H], [H, 0, 0, H]]),
        0x2514..=0x2517 => pick(0x2514, &[[0, L, L, 0], [0, H, L, 0], [0, L, H, 0], [0, H, H, 0]]),
        0x2518..=0x251B => pick(0x2518, &[[L, 0, L, 0], [H, 0, L, 0], [L, 0, H, 0], [H, 0, H, 0]]),
        0x251C..=0x2523 => pick(0x251C, &[
            [0, L, L, L], [0, H, L, L], [0, L, H, L], [0, L, L, H],
            [0, L, H, H], [0, H, H, L], [0, H, L, H], [0, H, H, H],
        ]),
        0x2524..=0x252B => pick(0x2524, &[
            [L, 0, L, L], [H, 0, L, L], [L, 0, H, L], [L, 0, L, H],
            [L, 0, H, H], [H, 0, H, L], [H, 0, L, H], [H, 0, H, H],
        ]),
        0x252C..=0x2533 => pick(0x252C, &[
            [L, L, 0, L], [H, L, 0, L], [L, H, 0, L], [H, H, 0, L],
            [L, L, 0, H], [H, L, 0, H], [L, H, 0, H], [H, H, 0, H],
        ]),
        0x2534..=0x253B => pick(0x2534, &[
            [L, L, L, 0], [H, L, L, 0], [L, H, L, 0], [H, H, L, 0],
            [L, L, H, 0], [H, L, H, 0], [L, H, H, 0], [H, H, H, 0],
        ]),
        0x253C..=0x254B => pick(0x253C, &[
            [L, L, L, L], [H, L, L, L], [L, H, L, L], [H, H, L, L],
            [L, L, H, L], [L, L, L, H], [L, L, H, H], [H, L, H, L],
            [L, H, H, L], [H, L, L, H], [L, H, L, H], [H, H, H, L],
            [H, H, L, H], [H, L, H, H], [L, H, H, H], [H, H, H, H],
        ]),
        0x2574..=0x257F => pick(0x2574, &[
            [L, 0, 0, 0], [0, 0, L, 0], [0, L, 0, 0], [0, 0, 0, L],
            [H, 0, 0, 0], [0, 0, H, 0], [0, H, 0, 0], [0, 0, 0, H],
            [L, H, 0, 0], [0, 0, L, H], [H, L, 0, 0], [0, 0, H, L],
        ]),
        _ => None,
    }
}

/// Tramo de una línea doble: posición fija, inicio y fin.
type Run = (f32, f32, f32);

struct Cell {
    w: f32,
    h: f32,
    /// Grosor de la línea fina.
    t: f32,
    out: Vec<Shape>,
}

impl Cell {
    /// Rectángulo entre dos esquinas, recortado a la celda.
    fn fill(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, alpha: f32) {
        let (x0, x1) = (x0.clamp(0.0, self.w), x1.clamp(0.0, self.w));
        let (y0, y1) = (y0.clamp(0.0, self.h), y1.clamp(0.0, self.h));
        if x1 > x0 && y1 > y0 {
            self.out.push(Shape { x: x0, y: y0, w: x1 - x0, h: y1 - y0, alpha });
        }
    }

    /// Posición del borde izquierdo o superior de una línea centrada.
    fn mid(size: f32, thickness: f32) -> f32 {
        ((size - thickness) / 2.0).round()
    }

    fn lines(&mut self, [left, right, up, down]: [u8; 4]) {
        let (w, h, t) = (self.w, self.h, self.t);
        let thick = |weight: u8| if weight == H { t * 2.0 } else { t };
        // En el cruce, cada brazo cubre el grosor del perpendicular más ancho.
        let vertical = thick(up.max(down));
        let horizontal = thick(left.max(right));
        let (vx, hy) = (Self::mid(w, vertical), Self::mid(h, horizontal));
        for (weight, from, to) in [(left, 0.0, vx + if up.max(down) == NONE { vertical / 2.0 } else { vertical }), (right, if up.max(down) == NONE { vx + vertical / 2.0 } else { vx }, w)] {
            if weight != NONE {
                let y = Self::mid(h, thick(weight));
                self.fill(from, y, to, y + thick(weight), 1.0);
            }
        }
        for (weight, from, to) in [(up, 0.0, hy + if left.max(right) == NONE { horizontal / 2.0 } else { horizontal }), (down, if left.max(right) == NONE { hy + horizontal / 2.0 } else { hy }, h)] {
            if weight != NONE {
                let x = Self::mid(w, thick(weight));
                self.fill(x, from, x + thick(weight), to, 1.0);
            }
        }
    }

    /// Esquinas redondeadas: un cuarto de circunferencia y dos tramos rectos.
    fn arc(&mut self, right: bool, down: bool) {
        let (w, h, t) = (self.w, self.h, self.t);
        let (x, y) = (Self::mid(w, t) + t / 2.0, Self::mid(h, t) + t / 2.0);
        let radius = (w / 2.0).min(h / 2.0) - t / 2.0;
        let (sx, sy) = (if right { 1.0 } else { -1.0 }, if down { 1.0 } else { -1.0 });
        let (cx, cy) = (x + sx * radius, y + sy * radius);
        let steps = (radius * 2.0).ceil().max(4.0) as u32;
        for i in 0..=steps {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32;
            let (px, py) = (cx - sx * radius * a.cos(), cy - sy * radius * a.sin());
            self.fill(px - t / 2.0, py - t / 2.0, px + t / 2.0, py + t / 2.0, 1.0);
        }
        let (x0, x1) = if right { (cx, w) } else { (0.0, cx) };
        self.fill(x0, y - t / 2.0, x1, y + t / 2.0, 1.0);
        let (y0, y1) = if down { (cy, h) } else { (0.0, cy) };
        self.fill(x - t / 2.0, y0, x + t / 2.0, y1, 1.0);
    }

    /// Líneas dobles. `a` y `b` son las dos posiciones en cada eje.
    fn double(&mut self, c: char) -> bool {
        let (w, h, t) = (self.w, self.h, self.t);
        let (ax, ay) = (Self::mid(w, t) - t, Self::mid(h, t) - t);
        let (bx, by) = (ax + 2.0 * t, ay + 2.0 * t);
        // Cada tramo: horizontal (y, desde, hasta) o vertical (x, desde, hasta).
        let (across, along): (&[Run], &[Run]) = match c {
            '═' => (&[(ay, 0.0, w), (by, 0.0, w)], &[]),
            '║' => (&[], &[(ax, 0.0, h), (bx, 0.0, h)]),
            '╔' => (&[(ay, ax, w), (by, bx, w)], &[(ax, ay, h), (bx, by, h)]),
            '╗' => (&[(ay, 0.0, bx + t), (by, 0.0, ax + t)], &[(bx, ay, h), (ax, by, h)]),
            '╚' => (&[(by, ax, w), (ay, bx, w)], &[(ax, 0.0, by + t), (bx, 0.0, ay + t)]),
            '╝' => (&[(by, 0.0, bx + t), (ay, 0.0, ax + t)], &[(bx, 0.0, by + t), (ax, 0.0, ay + t)]),
            '╠' => (&[(ay, bx, w), (by, bx, w)], &[(ax, 0.0, h), (bx, 0.0, ay + t), (bx, by, h)]),
            '╣' => (&[(ay, 0.0, ax + t), (by, 0.0, ax + t)], &[(bx, 0.0, h), (ax, 0.0, ay + t), (ax, by, h)]),
            '╦' => (&[(ay, 0.0, w), (by, 0.0, ax + t), (by, bx, w)], &[(ax, by, h), (bx, by, h)]),
            '╩' => (&[(by, 0.0, w), (ay, 0.0, ax + t), (ay, bx, w)], &[(ax, 0.0, ay + t), (bx, 0.0, ay + t)]),
            '╬' => (&[(ay, 0.0, ax + t), (ay, bx, w), (by, 0.0, ax + t), (by, bx, w)], &[(ax, 0.0, ay + t), (bx, 0.0, ay + t), (ax, by, h), (bx, by, h)]),
            _ => return false,
        };
        for &(y, from, to) in across {
            self.fill(from, y, to, y + t, 1.0);
        }
        for &(x, from, to) in along {
            self.fill(x, from, x + t, to, 1.0);
        }
        true
    }

    fn block(&mut self, c: char) -> bool {
        let (w, h) = (self.w, self.h);
        let (mx, my) = ((w / 2.0).round(), (h / 2.0).round());
        let eighth = |size: f32, n: u32| (size * n as f32 / 8.0).round();
        match c as u32 {
            0x2580 => self.fill(0.0, 0.0, w, my, 1.0),
            // Octavos inferiores, de ▁ a █.
            n @ 0x2581..=0x2588 => self.fill(0.0, h - eighth(h, n - 0x2580), w, h, 1.0),
            // Octavos izquierdos, de ▉ a ▏.
            n @ 0x2589..=0x258F => self.fill(0.0, 0.0, eighth(w, 0x2590 - n), h, 1.0),
            0x2590 => self.fill(mx, 0.0, w, h, 1.0),
            n @ 0x2591..=0x2593 => self.fill(0.0, 0.0, w, h, 0.25 * (n - 0x2590) as f32),
            0x2594 => self.fill(0.0, 0.0, w, eighth(h, 1), 1.0),
            0x2595 => self.fill(w - eighth(w, 1), 0.0, w, h, 1.0),
            n @ 0x2596..=0x259F => {
                // Cuadrantes: 1 arriba-izquierda, 2 arriba-derecha, 4 abajo-izquierda, 8 abajo-derecha.
                let mask = [4u8, 8, 1, 13, 9, 7, 11, 2, 6, 14][(n - 0x2596) as usize];
                for (bit, x0, y0, x1, y1) in [(1, 0.0, 0.0, mx, my), (2, mx, 0.0, w, my), (4, 0.0, my, mx, h), (8, mx, my, w, h)] {
                    if mask & bit != 0 {
                        self.fill(x0, y0, x1, y1, 1.0);
                    }
                }
            }
            _ => return false,
        }
        true
    }
}

/// Formas de un carácter en una celda de `w`×`h`; `None` si lo dibuja la fuente.
pub fn shapes(c: char, w: f32, h: f32, thickness: f32) -> Option<Vec<Shape>> {
    if !('\u{2500}'..='\u{259F}').contains(&c) {
        return None;
    }
    let mut cell = Cell { w, h, t: thickness.max(1.0).round(), out: Vec::new() };
    if let Some(arms) = arms(c) {
        cell.lines(arms);
    } else {
        match c {
            '╭' => cell.arc(true, true),
            '╮' => cell.arc(false, true),
            '╯' => cell.arc(false, false),
            '╰' => cell.arc(true, false),
            _ if cell.double(c) || cell.block(c) => {}
            // Discontinuas, diagonales y dobles mixtas quedan para la fuente.
            _ => return None,
        }
    }
    Some(cell.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = 16.0;
    const H: f32 = 36.0;

    fn get(c: char) -> Vec<Shape> {
        shapes(c, W, H, 2.0).unwrap_or_else(|| panic!("sin dibujo para {c}"))
    }

    /// `true` si algún rectángulo cubre el punto.
    fn covers(c: char, x: f32, y: f32) -> bool {
        get(c).iter().any(|s| x >= s.x && x < s.x + s.w && y >= s.y && y < s.y + s.h)
    }

    #[test]
    fn lineas_que_llegan_a_los_bordes() {
        let (cx, cy) = (W / 2.0, H / 2.0);
        assert!(covers('─', 0.0, cy) && covers('─', W - 0.5, cy) && !covers('─', cx, 0.0));
        assert!(covers('│', cx, 0.0) && covers('│', cx, H - 0.5) && !covers('│', 0.0, cy));
        assert!(covers('┌', W - 0.5, cy) && covers('┌', cx, H - 0.5) && covers('┌', cx, cy));
        assert!(!covers('┌', 0.0, cy) && !covers('┌', cx, 0.0));
        assert!(covers('┼', 0.0, cy) && covers('┼', cx, 0.0) && covers('╴', 0.0, cy) && !covers('╴', W - 0.5, cy));
        for c in ['╭', '╮', '╯', '╰'] {
            assert!(!covers(c, cx, cy), "{c} debe ser curva");
        }
        assert!(covers('╭', W - 0.5, cy) && covers('╭', cx, H - 0.5));
        assert!(covers('╯', 0.0, cy) && covers('╯', cx, 0.0));
        assert!(!covers('═', cx, cy) && !covers('╬', cx, cy));
    }

    #[test]
    fn bloques() {
        let area = |c| get(c).iter().map(|s| s.w * s.h).sum::<f32>();
        assert_eq!(area('█'), W * H);
        assert_eq!(area('▀'), W * H / 2.0);
        assert_eq!(area('▄'), W * H / 2.0);
        assert_eq!(area('▌') + area('▐'), W * H);
        assert_eq!(area('▛'), W * H * 0.75);
        assert_eq!(area('▘') + area('▝') + area('▖') + area('▗'), W * H);
        assert_eq!(get('▒')[0].alpha, 0.5);
        assert!(covers('▁', 1.0, H - 0.5) && !covers('▁', 1.0, H / 2.0));
    }

    #[test]
    fn todo_dentro_de_la_celda() {
        let mut drawn = 0;
        for c in '\u{2500}'..='\u{259F}' {
            if let Some(list) = shapes(c, 15.0, 33.0, 1.7) {
                drawn += 1;
                assert!(!list.is_empty(), "{c}");
                for s in list {
                    assert!(s.x >= 0.0 && s.y >= 0.0 && s.x + s.w <= 15.0 && s.y + s.h <= 33.0, "{c}: {s:?}");
                }
            }
        }
        // 160 en total menos 12 discontinuas, 3 diagonales y 18 dobles mixtas.
        assert_eq!(drawn, 127);
        assert_eq!(shapes('a', 8.0, 16.0, 1.0), None);
        assert_eq!(shapes('╱', 8.0, 16.0, 1.0), None);
    }
}
