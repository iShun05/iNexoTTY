//! Enlaces y rutas bajo el puntero, y escritura segura de rutas.

use std::path::{Path, PathBuf};

use tty_vt::Frame;

/// Qué hay bajo el puntero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// `http`, `https` o `mailto`.
    Web(String),
    /// Ruta que existe en este equipo.
    Path(PathBuf),
    /// Dato que se copia al pulsarlo: IP, hash, CVE o MAC, con su nombre.
    Value(&'static str, String),
}

/// Reconoce datos habituales en laboratorios de seguridad.
pub fn value_kind(text: &str) -> Option<&'static str> {
    let ipv4 = |t: &str| {
        let parts: Vec<&str> = t.split('.').collect();
        parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok_and(|n| n <= 255))
    };
    let (host, suffix) = text.split_once([':', '/']).unwrap_or((text, ""));
    if ipv4(host) && suffix.bytes().all(|b| b.is_ascii_digit()) && suffix.len() <= 5 {
        return Some("IP");
    }
    let hex = |t: &str| t.bytes().all(|b| b.is_ascii_hexdigit());
    if let Some(rest) = text.strip_prefix("CVE-").or_else(|| text.strip_prefix("cve-"))
        && let Some((year, number)) = rest.split_once('-')
        && year.len() == 4
        && (4..=7).contains(&number.len())
        && (year.to_owned() + number).bytes().all(|b| b.is_ascii_digit())
    {
        return Some("CVE");
    }
    let mac: Vec<&str> = text.split([':', '-']).collect();
    if mac.len() == 6 && mac.iter().all(|p| p.len() == 2 && hex(p)) {
        return Some("MAC");
    }
    // Hashes: MD5, SHA-1, SHA-256 y SHA-512; con alguna letra, para no confundir números.
    if matches!(text.len(), 32 | 40 | 64 | 128) && hex(text) && text.bytes().any(|b| b.is_ascii_alphabetic()) {
        return Some("Hash");
    }
    None
}

/// Enlace encontrado: su destino y las celdas que ocupa (fila, primera y última columna).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub target: Target,
    pub cells: Vec<(u16, u16, u16)>,
}

const SCHEMES: [&str; 3] = ["https://", "http://", "mailto:"];

fn breaks(c: char) -> bool {
    c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '`' | '<' | '>' | '|' | '│')
}

/// Quita la puntuación final y los cierres que no se abrieron dentro del enlace.
fn trim_end(text: &[char]) -> usize {
    let mut end = text.len();
    while end > 0 {
        let last = text[end - 1];
        let open = match last {
            ')' => Some('('),
            ']' => Some('['),
            '}' => Some('{'),
            _ => None,
        };
        let count = |c| text[..end].iter().filter(|&&x| x == c).count();
        let unmatched = open.is_some_and(|open| count(last) > count(open));
        if unmatched || matches!(last, '.' | ',' | ';' | ':' | '!' | '?') {
            end -= 1;
        } else {
            break;
        }
    }
    end
}

/// Ruta local de una palabra, si existe. Admite `ruta:línea:columna`.
fn local(word: &str, cwd: Option<&Path>, home: &Path) -> Option<PathBuf> {
    let mut candidate = word;
    loop {
        let path = if let Some(rest) = candidate.strip_prefix("file://") {
            Path::new(rest.get(rest.find('/')?..)?).to_path_buf()
        } else if let Some(rest) = candidate.strip_prefix("~/") {
            home.join(rest)
        } else if candidate.starts_with('/') {
            PathBuf::from(candidate)
        } else if candidate.contains('/') || candidate.contains('.') {
            cwd?.join(candidate)
        } else {
            return None;
        };
        // Un nombre hecho solo de puntos y barras no es un enlace útil.
        if candidate.chars().any(|c| c.is_alphanumeric()) && path.exists() {
            return Some(path);
        }
        let (shorter, number) = candidate.rsplit_once(':')?;
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        candidate = shorter;
    }
}

/// Enlace OSC 8 en la celda: destino que da el programa y celdas contiguas con enlace.
/// Solo se admiten esquemas web y rutas locales que existen.
pub fn hyperlink_at(frame: &Frame, row: u16, col: u16, uri: &str) -> Option<Link> {
    let line = frame.rows.get(usize::from(row))?;
    if !line.cells.get(usize::from(col))?.link {
        return None;
    }
    let target = if SCHEMES.iter().any(|s| uri.starts_with(s)) {
        Target::Web(uri.to_owned())
    } else {
        let rest = uri.strip_prefix("file://")?;
        let path = PathBuf::from(rest.get(rest.find('/')?..)?);
        path.exists().then_some(Target::Path(path))?
    };
    let linked = |x: usize| line.cells.get(x).is_some_and(|c| c.link);
    let mut first = usize::from(col);
    while first > 0 && linked(first - 1) {
        first -= 1;
    }
    let mut last = usize::from(col);
    while linked(last + 1) {
        last += 1;
    }
    Some(Link { target, cells: vec![(row, first as u16, last as u16)] })
}

/// Busca un enlace en la celda indicada, siguiendo las líneas ajustadas.
pub fn link_at(frame: &Frame, row: u16, col: u16, cwd: Option<&Path>, home: &Path) -> Option<Link> {
    let row = usize::from(row);
    frame.rows.get(row)?;
    let mut first = row;
    while first > 0 && frame.rows[first - 1].wrapped {
        first -= 1;
    }
    let mut last = row;
    while frame.rows[last].wrapped && last + 1 < frame.rows.len() {
        last += 1;
    }
    // Un carácter por celda visible, con su posición.
    let mut chars = Vec::new();
    for (y, line) in frame.rows.iter().enumerate().take(last + 1).skip(first) {
        for (x, cell) in line.cells.iter().enumerate() {
            if cell.width != 0 {
                chars.push((cell.text.chars().next().unwrap_or(' '), y as u16, x as u16, u16::from(cell.width.max(1))));
            }
        }
    }
    let at = chars.iter().position(|&(_, y, x, w)| usize::from(y) == row && col >= x && col < x + w)?;
    if breaks(chars[at].0) {
        return None;
    }
    let start = chars[..at].iter().rposition(|c| breaks(c.0)).map_or(0, |i| i + 1);
    let end = chars[at..].iter().position(|c| breaks(c.0)).map_or(chars.len(), |i| at + i);
    let word: Vec<char> = chars[start..end].iter().map(|c| c.0).collect();
    let text: String = word.iter().collect();
    // La dirección puede ir pegada a algo, como «ver:https://…» o «(https://…)».
    let web = SCHEMES.iter().filter_map(|s| text.find(s).map(|i| (text[..i].chars().count(), s.len()))).min();
    let (from, target) = match web {
        Some((from, scheme)) => {
            let len = trim_end(&word[from..]);
            if len <= scheme {
                return None;
            }
            (from..from + len, Target::Web(word[from..from + len].iter().collect()))
        }
        None => {
            let from = word.iter().position(|c| !matches!(c, '(' | '[' | '{')).unwrap_or(0);
            let len = trim_end(&word[from..]);
            let candidate: String = word[from..from + len].iter().collect();
            let target = match local(&candidate, cwd, home) {
                Some(path) => Target::Path(path),
                None => Target::Value(value_kind(&candidate)?, candidate),
            };
            (from..from + len, target)
        }
    };
    if !from.contains(&(at - start)) {
        return None;
    }
    let mut cells: Vec<(u16, u16, u16)> = Vec::new();
    for &(_, y, x, w) in &chars[start + from.start..start + from.end] {
        match cells.last_mut() {
            Some(span) if span.0 == y => span.2 = x + w - 1,
            _ => cells.push((y, x, x + w - 1)),
        }
    }
    Some(Link { target, cells })
}

/// `true` si abrir la ruta es inocuo: una carpeta corriente. Los archivos y los
/// paquetes (carpetas con extensión, como las apps) solo se muestran en el Finder.
pub fn opens_directly(path: &Path) -> bool {
    path.is_dir() && path.extension().is_none()
}

/// Ruta escrita para la shell. `None` si lleva caracteres de control.
pub fn quote_path(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    if text.is_empty() || text.chars().any(char::is_control) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() && !c.is_ascii_alphanumeric() && !"/._-+,:@%".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use tty_vt::{Cell, Row};

    use super::*;

    fn frame(rows: &[(&str, bool)]) -> Frame {
        let rows = rows
            .iter()
            .map(|(text, wrapped)| Row {
                cells: text.chars().map(|c| Cell { text: c.to_string(), width: 1, ..Cell::default() }).collect(),
                wrapped: *wrapped,
                ..Row::default()
            })
            .collect();
        Frame { rows, ..Frame::default() }
    }

    fn web(frame: &Frame, row: u16, col: u16) -> Option<String> {
        match link_at(frame, row, col, None, Path::new("/"))?.target {
            Target::Web(url) => Some(url),
            Target::Path(_) | Target::Value(..) => None,
        }
    }

    #[test]
    fn hipervinculos_osc8() {
        let mut f = frame(&[("ver docs aquí", false)]);
        for cell in &mut f.rows[0].cells[4..8] {
            cell.link = true;
        }
        let found = hyperlink_at(&f, 0, 5, "https://docs.rs/x").unwrap();
        assert_eq!(found.target, Target::Web("https://docs.rs/x".into()));
        assert_eq!(found.cells, vec![(0, 4, 7)]);
        assert!(hyperlink_at(&f, 0, 1, "https://a.es").is_none(), "celda sin enlace");
        assert!(hyperlink_at(&f, 0, 5, "javascript:alert(1)").is_none(), "esquema no admitido");
        assert!(hyperlink_at(&f, 0, 5, "file://host/no/existe/zz").is_none());
        assert_eq!(hyperlink_at(&f, 0, 5, "file:///tmp").unwrap().target, Target::Path("/tmp".into()));
    }

    #[test]
    fn reconoce_datos_de_laboratorio() {
        for (text, kind) in [("10.10.14.7", "IP"), ("192.168.1.1:8080", "IP"), ("10.0.0.0/24", "IP"), ("CVE-2021-44228", "CVE"),
            ("5f4dcc3b5aa765d61d8327deb882cf99", "Hash"), ("aa:bb:cc:dd:ee:0f", "MAC"),
            ("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "Hash")] {
            assert_eq!(value_kind(text), Some(kind), "{text}");
        }
        for text in ["1.2.3", "300.1.1.1", "v1.2.3.4", "12345678901234567890123456789012", "CVE-21-1", "hola", "10.0.0.1:abc"] {
            assert_eq!(value_kind(text), None, "{text}");
        }
        let f = frame(&[("host 10.10.14.7 abierto", false)]);
        let found = link_at(&f, 0, 7, None, Path::new("/")).unwrap();
        assert_eq!(found.target, Target::Value("IP", "10.10.14.7".into()));
        assert_eq!(found.cells, vec![(0, 5, 14)]);
    }

    #[test]
    fn direcciones_con_puntuacion_y_parentesis() {
        let f = frame(&[("ver (https://a.es/x_(1)). y ftp://no", false)]);
        assert_eq!(web(&f, 0, 10).as_deref(), Some("https://a.es/x_(1)"));
        assert_eq!(web(&f, 0, 4), None, "el paréntesis no forma parte");
        assert_eq!(web(&f, 0, 0), None);
        assert_eq!(web(&f, 0, 32), None, "solo http, https y mailto");
        assert_eq!(web(&frame(&[("https://", false)]), 0, 2), None);
        assert_eq!(web(&frame(&[("file:///etc/hosts javascript:alert(1)", false)]), 0, 22), None);
    }

    #[test]
    fn enlace_partido_en_dos_filas() {
        let f = frame(&[("a https://ejem", true), ("plo.es/ruta fin", false)]);
        let link = link_at(&f, 1, 2, None, Path::new("/")).unwrap();
        assert_eq!(link.target, Target::Web("https://ejemplo.es/ruta".into()));
        assert_eq!(link.cells, vec![(0, 2, 13), (1, 0, 10)]);
    }

    #[test]
    fn rutas_que_existen() {
        let dir = std::env::temp_dir().join(format!("inexotty-links-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "").unwrap();
        let f = frame(&[("error en src/main.rs:12:5, no en src/otro.rs ~/src ..", false)]);
        let at = |col| link_at(&f, 0, col, Some(&dir), &dir).map(|l| l.target);
        assert_eq!(at(12), Some(Target::Path(dir.join("src/main.rs"))));
        assert_eq!(at(34), None);
        assert_eq!(at(46), Some(Target::Path(dir.join("src"))));
        assert_eq!(at(52), None);
        assert_eq!(link_at(&f, 0, 12, None, &dir), None, "sin directorio no se adivina");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn solo_las_carpetas_corrientes_se_abren() {
        let dir = std::env::temp_dir().join(format!("inexotty-open-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Cosa.app")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("guion.command"), "").unwrap();
        assert!(opens_directly(&dir.join("src")));
        assert!(!opens_directly(&dir.join("Cosa.app")));
        assert!(!opens_directly(&dir.join("guion.command")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rutas_escapadas() {
        assert_eq!(quote_path(Path::new("/a b/c(1)'$x.png")).as_deref(), Some("/a\\ b/c\\(1\\)\\'\\$x.png"));
        assert_eq!(quote_path(Path::new("/año/ñ.txt")).as_deref(), Some("/año/ñ.txt"));
        assert_eq!(quote_path(Path::new("/a\nrm -rf")), None);
        assert_eq!(quote_path(Path::new("")), None);
    }
}
