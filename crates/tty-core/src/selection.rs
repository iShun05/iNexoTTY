//! Selección sobre la pantalla visible.

use std::time::{Duration, Instant};

use tty_vt::Frame;

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// Posición en celdas (fila, columna), ordenable en sentido de lectura.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub row: u16,
    pub col: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Point,
    pub head: Point,
}

impl Selection {
    fn range(self) -> (Point, Point) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }

    pub fn contains(self, point: Point) -> bool {
        let (start, end) = self.range();
        point >= start && point <= end
    }

    /// Texto seleccionado; las líneas ajustadas se unen sin salto.
    pub fn text(self, frame: &Frame) -> String {
        let (start, end) = self.range();
        let mut out = String::new();
        for y in start.row..=end.row {
            let Some(row) = frame.rows.get(usize::from(y)) else { break };
            let from = if y == start.row { usize::from(start.col) } else { 0 };
            let to = if y == end.row { usize::from(end.col) + 1 } else { row.cells.len() };
            let mut line = String::new();
            for cell in row.cells.iter().take(to).skip(from).filter(|c| c.width != 0) {
                line.push_str(if cell.text.is_empty() { " " } else { &cell.text });
            }
            let joins = row.wrapped && y != end.row;
            out.push_str(if joins { &line } else { line.trim_end() });
            if !joins && y != end.row {
                out.push('\n');
            }
        }
        out
    }

    /// Palabra bajo el punto (separada por espacios y puntuación de shell).
    pub fn word(frame: &Frame, point: Point) -> Option<Self> {
        let row = frame.rows.get(usize::from(point.row))?;
        let is_word = |i: usize| {
            row.cells.get(i).is_some_and(|c| {
                c.width == 0 || c.text.chars().next().is_some_and(|ch| !ch.is_whitespace() && !"\"'`()[]{}<>|;,".contains(ch))
            })
        };
        let col = usize::from(point.col);
        if !is_word(col) {
            return None;
        }
        let start = (0..=col).rev().take_while(|&i| is_word(i)).last()?;
        let end = (col..row.cells.len()).take_while(|&i| is_word(i)).last()?;
        Some(Self {
            anchor: Point { row: point.row, col: start as u16 },
            head: Point { row: point.row, col: end as u16 },
        })
    }

    pub fn line(frame: &Frame, row: u16) -> Option<Self> {
        let cells = frame.rows.get(usize::from(row))?.cells.len();
        Some(Self {
            anchor: Point { row, col: 0 },
            head: Point { row, col: cells.saturating_sub(1) as u16 },
        })
    }
}

/// Estado del ratón al seleccionar: arrastre, doble y triple clic.
#[derive(Debug, Default)]
pub struct Selector {
    pub selection: Option<Selection>,
    /// Punto donde empezó el arrastre en curso.
    anchor: Option<Point>,
    last_click: Option<(Instant, Point, u8)>,
    /// Texto que había bajo la selección terminada.
    selected_text: Option<String>,
}

impl Selector {
    pub fn press(&mut self, frame: &Frame, point: Point, now: Instant) {
        let clicks = match self.last_click {
            Some((at, last, count)) if last == point && now.duration_since(at) < DOUBLE_CLICK => count % 3 + 1,
            _ => 1,
        };
        self.last_click = Some((now, point, clicks));
        self.anchor = (clicks == 1).then_some(point);
        // Un clic sin arrastrar no deja selección.
        self.selection = match clicks {
            2 => Selection::word(frame, point),
            3 => Selection::line(frame, point.row),
            _ => None,
        };
        self.selected_text = self.selection.map(|s| s.text(frame));
    }

    /// La selección va sobre la pantalla visible: deja de valer si cambia su texto.
    pub fn validate(&mut self, frame: &Frame) {
        let Some(selection) = self.selection else { return };
        let text = selection.text(frame);
        match &self.selected_text {
            Some(before) if *before != text && !self.dragging() => {
                self.clear();
            }
            _ => self.selected_text = Some(text),
        }
    }

    /// Devuelve `true` si cambió la selección.
    pub fn drag(&mut self, point: Point) -> bool {
        let Some(anchor) = self.anchor else { return false };
        let next = (point != anchor || self.selection.is_some()).then_some(Selection { anchor, head: point });
        std::mem::replace(&mut self.selection, next) != next
    }

    pub fn release(&mut self, frame: &Frame) {
        self.anchor = None;
        self.selected_text = self.selection.map(|s| s.text(frame));
    }

    pub fn dragging(&self) -> bool {
        self.anchor.is_some()
    }

    pub fn clear(&mut self) -> bool {
        self.anchor = None;
        self.selection.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use tty_vt::{Cell, Row};

    use super::*;

    fn frame(lines: &[(&str, bool)]) -> Frame {
        let rows = lines
            .iter()
            .map(|(text, wrapped)| Row {
                cells: text.chars().map(|c| Cell { text: c.to_string(), width: 1, ..Cell::default() }).collect(),
                wrapped: *wrapped,
                dirty: false,
            })
            .collect();
        Frame { rows, ..Frame::default() }
    }

    const fn point(row: u16, col: u16) -> Point {
        Point { row, col }
    }

    #[test]
    fn texto_con_ajuste_y_saltos() {
        let f = frame(&[("abcd", true), ("ef  ", false), ("gh  ", false)]);
        let all = Selection { anchor: point(2, 3), head: point(0, 0) };
        assert_eq!(all.text(&f), "abcdef\ngh");
        assert!(all.contains(point(1, 0)));
        assert!(!all.contains(point(3, 0)));
    }

    #[test]
    fn arrastre_y_clics() {
        let f = frame(&[("uno dos", false)]);
        let t = Instant::now();
        let mut s = Selector::default();
        s.press(&f, point(0, 0), t);
        assert_eq!(s.selection, None);
        assert!(s.drag(point(0, 2)));
        assert_eq!(s.selection.unwrap().text(&f), "uno");
        s.release(&f);
        assert!(!s.drag(point(0, 6)));
        assert_eq!(s.selection.unwrap().text(&f), "uno");
        // Doble clic: palabra; triple: línea.
        let t = t + Duration::from_secs(1);
        s.press(&f, point(0, 5), t);
        assert_eq!(s.selection, None);
        s.press(&f, point(0, 5), t + Duration::from_millis(100));
        assert_eq!(s.selection.unwrap().text(&f), "dos");
        s.press(&f, point(0, 5), t + Duration::from_millis(200));
        assert_eq!(s.selection.unwrap().text(&f), "uno dos");
        assert!(s.clear());
    }

    #[test]
    fn solo_se_invalida_si_cambia_su_texto() {
        let mut f = frame(&[("uno", false), ("dos", false)]);
        let mut s = Selector::default();
        let t = Instant::now();
        s.press(&f, point(0, 0), t);
        s.drag(point(0, 2));
        s.release(&f);
        // Una fila marcada como cambiada pero con el mismo texto no la borra.
        f.rows.iter_mut().for_each(|r| r.dirty = true);
        f.rows[1].cells[0].text = "x".into();
        s.validate(&f);
        assert!(s.selection.is_some());
        f.rows[0].cells[0].text = "y".into();
        s.validate(&f);
        assert!(s.selection.is_none());
    }

    #[test]
    fn palabra_y_linea() {
        let f = frame(&[("ls /tmp/a (x)", false)]);
        assert_eq!(Selection::word(&f, point(0, 5)).unwrap().text(&f), "/tmp/a");
        assert_eq!(Selection::word(&f, point(0, 2)), None);
        assert_eq!(Selection::line(&f, 0).unwrap().text(&f), "ls /tmp/a (x)");
    }
}
