//! Búsqueda en el historial y salto entre órdenes. Sin distinguir mayúsculas ni tildes.

use tty_vt::{Frame, HistoryLine, Row};

/// Un carácter por carácter, para que las posiciones no se desplacen.
pub fn fold(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'ä' => 'a',
        'é' | 'è' | 'ë' => 'e',
        'í' | 'ì' | 'ï' => 'i',
        'ó' | 'ò' | 'ö' => 'o',
        'ú' | 'ù' | 'ü' => 'u',
        'ñ' => 'n',
        other => other,
    }
}

/// Posiciones (en caracteres) de las apariciones sin solaparse.
fn find(text: &[char], query: &[char]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = 0;
    while !query.is_empty() && at + query.len() <= text.len() {
        if text[at..at + query.len()] == *query {
            out.push(at);
            at += query.len();
        } else {
            at += 1;
        }
    }
    out
}

fn folded(text: &str) -> Vec<char> {
    text.chars().map(fold).collect()
}

/// Rangos de columnas (inclusive) que coinciden en una fila visible.
pub fn columns_in_row(row: &Row, query: &str) -> Vec<(u16, u16)> {
    let query = folded(query);
    if query.is_empty() {
        return Vec::new();
    }
    // Cada carácter recuerda la primera y última columna de su celda.
    let (mut text, mut columns) = (Vec::new(), Vec::new());
    for (x, cell) in row.cells.iter().enumerate().filter(|(_, c)| c.width != 0) {
        let span = (x as u16, x as u16 + u16::from(cell.width.max(1)) - 1);
        let content = if cell.text.is_empty() {
            " "
        } else {
            &cell.text
        };
        for c in content.chars() {
            text.push(fold(c));
            columns.push(span);
        }
    }
    find(&text, &query)
        .into_iter()
        .map(|at| (columns[at].0, columns[at + query.len() - 1].1))
        .collect()
}

/// Coincidencias en filas visibles, incluidas las que continúan por ajuste automático.
/// Devuelve (fila, columna inicial, columna final); un resultado puede generar dos
/// rangos cuando atraviesa el borde de una fila.
pub fn columns_in_frame(frame: &Frame, query: &str) -> Vec<(u16, u16, u16)> {
    let query = folded(query);
    if query.is_empty() {
        return Vec::new();
    }
    let mut text = Vec::new();
    let mut positions = Vec::new();
    for (y, row) in frame.rows.iter().enumerate() {
        if y > 0 && !frame.rows[y - 1].wrapped {
            text.push('\0');
            positions.push(None);
        }
        for (x, cell) in row.cells.iter().enumerate().filter(|(_, c)| c.width != 0) {
            let span = (x as u16, x as u16 + u16::from(cell.width.max(1)) - 1);
            let content = if cell.text.is_empty() {
                " "
            } else {
                &cell.text
            };
            for c in content.chars() {
                text.push(fold(c));
                positions.push(Some((y as u16, span.0, span.1)));
            }
        }
    }
    find(&text, &query)
        .into_iter()
        .filter_map(|at| {
            let start = positions.get(at).copied().flatten()?;
            let end = positions.get(at + query.len() - 1).copied().flatten()?;
            if start.0 == end.0 {
                Some(vec![(start.0, start.1, end.2)])
            } else {
                let mut ranges = Vec::new();
                let mut current = start.0;
                let mut first = start.1;
                for position in positions[at..at + query.len()].iter().copied().flatten() {
                    if position.0 != current {
                        ranges.push((
                            current,
                            first,
                            frame.rows[current as usize].cells.len().saturating_sub(1) as u16,
                        ));
                        current = position.0;
                        first = position.1;
                    }
                }
                ranges.push((current, first, end.2));
                Some(ranges)
            }
        })
        .flatten()
        .collect()
}

/// Fila elegida entre las candidatas (ordenadas): la anterior (`older`) o posterior a
/// `current`, dando la vuelta. Sin fila actual se empieza por la más reciente.
pub fn pick(rows: &[usize], current: Option<usize>, older: bool) -> Option<usize> {
    let Some(current) = current else {
        return rows.last().copied();
    };
    let next = if older {
        rows.iter().rev().find(|&&r| r < current).or(rows.last())
    } else {
        rows.iter().find(|&&r| r > current).or(rows.first())
    };
    next.copied()
}

pub fn matching_rows(history: &[HistoryLine], query: &str) -> Vec<usize> {
    let query = folded(query);
    if query.is_empty() {
        return Vec::new();
    }
    let mut rows = Vec::new();
    let mut logical = Vec::new();
    let mut row_for_char = Vec::new();
    for (i, line) in history.iter().enumerate() {
        if i > 0 && !history[i - 1].wrapped {
            for at in find(&logical, &query) {
                if let Some(&row) = row_for_char.get(at)
                    && rows.last() != Some(&row)
                {
                    rows.push(row);
                }
            }
            logical.clear();
            row_for_char.clear();
        }
        let chars = folded(&line.text);
        logical.extend(&chars);
        row_for_char.extend(std::iter::repeat_n(i, chars.len()));
    }
    for at in find(&logical, &query) {
        if let Some(&row) = row_for_char.get(at)
            && rows.last() != Some(&row)
        {
            rows.push(row);
        }
    }
    rows
}

/// Cuánto desplazar la vista (negativo hacia el historial) para que la fila
/// `target` quede a `from_top` filas del borde superior.
pub fn scroll_delta(
    total: usize,
    rows: usize,
    offset: usize,
    target: usize,
    from_top: usize,
) -> isize {
    let bottom_top = total.saturating_sub(rows);
    let wanted_top = target.saturating_sub(from_top).min(bottom_top);
    let wanted_offset = bottom_top - wanted_top;
    offset as isize - wanted_offset as isize
}

#[cfg(test)]
mod tests {
    use tty_vt::Cell;

    use super::*;

    #[test]
    fn columnas_con_tildes_y_anchos() {
        let cell = |t: &str, width| Cell {
            text: t.into(),
            width,
            ..Cell::default()
        };
        let row = Row {
            cells: vec![
                cell("漢", 2),
                cell("", 0),
                cell("Á", 1),
                cell("r", 1),
                cell("", 1),
                cell("a", 1),
                cell("R", 1),
            ],
            ..Row::default()
        };
        assert_eq!(columns_in_row(&row, "ar"), [(2, 3), (5, 6)]);
        assert_eq!(columns_in_row(&row, "漢a"), [(0, 2)]);
        assert_eq!(columns_in_row(&row, ""), []);
        assert_eq!(columns_in_row(&row, "zz"), []);
    }

    #[test]
    fn columnas_que_cruzan_un_ajuste_suave() {
        let row = |text: &str, wrapped: bool| Row {
            cells: text
                .chars()
                .map(|c| Cell {
                    text: c.to_string(),
                    width: 1,
                    ..Cell::default()
                })
                .collect(),
            wrapped,
            ..Row::default()
        };
        let frame = Frame {
            rows: vec![row("hola", true), row("mundo", false)],
            ..Frame::default()
        };
        assert_eq!(columns_in_frame(&frame, "lamu"), [(0, 2, 3), (1, 0, 1)]);
        assert!(columns_in_frame(&frame, "la mu").is_empty());
    }

    #[test]
    fn historial_busca_a_traves_de_ajustes_suaves() {
        let history = [
            HistoryLine {
                text: "configur".into(),
                wrapped: true,
                ..HistoryLine::default()
            },
            HistoryLine {
                text: "ación".into(),
                ..HistoryLine::default()
            },
            HistoryLine {
                text: "otra línea".into(),
                ..HistoryLine::default()
            },
            HistoryLine {
                text: "no hay salto".into(),
                ..HistoryLine::default()
            },
        ];
        assert_eq!(matching_rows(&history, "configuración"), [0]);
        assert!(matching_rows(&history, "línea no").is_empty());
    }

    #[test]
    fn elegir_y_dar_la_vuelta() {
        let rows = [2, 5, 9];
        assert_eq!(pick(&rows, None, true), Some(9));
        assert_eq!(pick(&rows, Some(9), true), Some(5));
        assert_eq!(pick(&rows, Some(2), true), Some(9));
        assert_eq!(pick(&rows, Some(9), false), Some(2));
        assert_eq!(pick(&rows, Some(3), false), Some(5));
        assert_eq!(pick(&[], Some(3), false), None);
    }

    #[test]
    fn desplazamiento_hasta_una_fila() {
        // 100 filas, 10 visibles, vista al final (muestra 90..=99).
        assert_eq!(scroll_delta(100, 10, 0, 50, 5), -45);
        assert_eq!(scroll_delta(100, 10, 45, 50, 5), 0);
        assert_eq!(scroll_delta(100, 10, 45, 99, 5), 45);
        assert_eq!(scroll_delta(100, 10, 0, 1, 5), -90);
        assert_eq!(scroll_delta(5, 10, 0, 2, 0), 0);
    }
}
