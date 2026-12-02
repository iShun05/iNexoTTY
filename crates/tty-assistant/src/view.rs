//! Presentación del chat en la terminal: colores, spinner de espera, descripción legible
//! de cada herramienta y un Markdown ligero con ajuste de línea.
//!
//! Todo texto que viene del modelo o de una herramienta se limpia de caracteres de
//! control antes de llegar aquí: los únicos escapes que se emiten son los de este módulo.

use serde_json::Value;
use std::{
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub const ACCENT: &str = "\x1b[38;2;158;230;200m";
pub const GREEN: &str = "\x1b[38;2;95;215;160m";
pub const AMBER: &str = "\x1b[38;2;242;194;101m";
pub const RED: &str = "\x1b[38;2;240;113;120m";
pub const BLUE: &str = "\x1b[38;2;122;162;247m";
pub const DIM: &str = "\x1b[38;2;128;128;128m";
pub const BOLD: &str = "\x1b[1m";
pub const UNDERLINE: &str = "\x1b[4m";
pub const RESET: &str = "\x1b[0m";

pub fn paint(style: &str, text: &str) -> String {
    format!("{style}{text}{RESET}")
}

/// Ancho de la terminal, entre 40 y 110 columnas.
pub fn terminal_width() -> usize {
    #[cfg(unix)]
    {
        let mut size: libc::winsize = unsafe { std::mem::zeroed() };
        // SAFETY: `ioctl` rellena una estructura propia y de tamaño fijo.
        if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut size) } == 0 && size.ws_col > 0 {
            return usize::from(size.ws_col).clamp(40, 110);
        }
    }
    80
}

/// Lo que el modelo ha hecho hasta ahora en esta respuesta, para el medidor en vivo.
#[derive(Default)]
pub struct Meter {
    /// Tokens generados en esta respuesta.
    pub generated: AtomicU64,
    /// Memoria que Ollama tiene cargada; 0 si no se conoce.
    pub ram: AtomicU64,
}

/// Memoria legible con coma decimal: `812 MiB`, `2,96 GiB`.
pub fn size(bytes: u64) -> String {
    let mib = bytes as f64 / 1_048_576.0;
    if mib >= 1024.0 { format!("{:.2} GiB", mib / 1024.0).replace('.', ",") } else { format!("{mib:.0} MiB") }
}

/// Rueda de espera con el tiempo transcurrido, en una sola línea que se borra al parar.
pub struct Spinner {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Spinner {
    pub fn start(label: &str) -> Self {
        Self::run(label, None)
    }

    /// Rueda con medidor en vivo: tokens, velocidad y memoria del modelo.
    pub fn start_meter(idle: &str, meter: Arc<Meter>) -> Self {
        Self::run(idle, Some(meter))
    }

    fn run(label: &str, meter: Option<Arc<Meter>>) -> Self {
        const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let label = label.to_owned();
        let handle = std::thread::spawn(move || {
            let started = Instant::now();
            let mut first_token: Option<Instant> = None;
            let mut frame = 0usize;
            while !flag.load(Ordering::Relaxed) {
                let seconds = started.elapsed().as_secs();
                let time = if seconds >= 2 { format!(" · {seconds} s") } else { String::new() };
                let mut line = format!("{label}…{time}");
                if let Some(meter) = &meter {
                    let tokens = meter.generated.load(Ordering::Relaxed);
                    let ram = meter.ram.load(Ordering::Relaxed);
                    let ram = if ram > 0 { format!(" · RAM {}", size(ram)) } else { String::new() };
                    if tokens > 0 {
                        let begun = *first_token.get_or_insert_with(Instant::now);
                        let elapsed = begun.elapsed().as_secs_f64().max(0.25);
                        let rate = format!("{:.1}", tokens as f64 / elapsed).replace('.', ",");
                        line = format!("Generando · {tokens} tokens · {rate} tok/s{ram}{time}");
                    } else {
                        line = format!("{label}…{ram}{time}");
                    }
                }
                print!("\r\x1b[2K  {ACCENT}{}{RESET} {DIM}{line}{RESET}", FRAMES[frame % FRAMES.len()]);
                let _ = std::io::stdout().flush();
                frame += 1;
                std::thread::sleep(Duration::from_millis(90));
            }
            print!("\r\x1b[2K");
            let _ = std::io::stdout().flush();
        });
        Self { stop, handle: Some(handle) }
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

fn shorten(text: &str, max: usize) -> String {
    let text = clean(text);
    let text = text.trim();
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        format!("{}…", text.chars().take(max.saturating_sub(1)).collect::<String>())
    }
}

/// Nombre legible de la acción y su dato principal.
pub fn describe(name: &str, args: &Value) -> (String, String) {
    let text = |key: &str| args[key].as_str().map(|s| shorten(s, 100)).unwrap_or_default();
    match name {
        "search_web" => ("Buscar en internet".into(), text("query")),
        "read_web" => ("Leer una página".into(), text("url")),
        "open_browser" => ("Abrir en el navegador".into(), text("url")),
        "create_file" => ("Crear un archivo".into(), text("path")),
        "trash_file" => ("Mover a la Papelera".into(), text("path")),
        "reveal_workspace_item" => ("Mostrar en Finder".into(), text("path")),
        "open_application" => ("Abrir una aplicación".into(), text("name")),
        _ => {
            // Herramientas de plugins: `{"server": …, "arguments": {…}}`.
            let server = args["server"].as_str().map_or_else(String::new, |s| shorten(s, 30));
            let tool = name.strip_prefix("mcp_").unwrap_or(name);
            let tool = tool.strip_prefix(&format!("{server}_")).unwrap_or(tool);
            // El dato que más dice de la llamada: una consulta o una dirección antes que un ajuste.
            let main = args["arguments"]
                .as_object()
                .and_then(|o| {
                    ["query", "q", "search", "url", "uri", "path", "file", "name", "text", "prompt"]
                        .iter()
                        .find_map(|key| o.get(*key).and_then(Value::as_str))
                        .or_else(|| o.values().find_map(Value::as_str))
                })
                .map(|s| shorten(s, 100))
                .unwrap_or_default();
            let label = if server.is_empty() { format!("Plugin · {tool}") } else { format!("Plugin {server} · {tool}") };
            (label, main)
        }
    }
}

/// Resumen de una línea del resultado de una herramienta.
pub fn summarize(content: &str) -> String {
    let results = content.matches("Title: ").count();
    if results > 0 {
        return format!("{results} resultados");
    }
    let first = content.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("sin contenido");
    let chars = content.chars().count();
    if chars > first.chars().count() + 1 {
        format!("{} · {chars} caracteres", shorten(first, 70))
    } else {
        shorten(first, 90)
    }
}

/// Tiempo breve: `0,4 s`, `12 s`, `1 min 5 s`.
pub fn seconds(duration: Duration) -> String {
    let secs = duration.as_secs_f64();
    if secs < 10.0 {
        format!("{secs:.1} s").replace('.', ",")
    } else if secs < 60.0 {
        format!("{:.0} s", secs)
    } else {
        format!("{} min {} s", secs as u64 / 60, secs as u64 % 60)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Look {
    Plain,
    Bold,
    Code,
    Link,
    Url,
}

fn style_of(look: Look) -> &'static str {
    match look {
        Look::Plain => "",
        Look::Bold => BOLD,
        Look::Code => ACCENT,
        Look::Link => "\x1b[4m\x1b[38;2;122;162;247m",
        Look::Url => DIM,
    }
}

/// `**negrita**`, `` `código` `` y `[texto](url)`; lo demás queda tal cual.
fn inline(text: &str) -> Vec<(String, Look)> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans: Vec<(String, Look)> = Vec::new();
    let mut plain = String::new();
    let flush = |plain: &mut String, spans: &mut Vec<(String, Look)>| {
        if !plain.is_empty() {
            spans.push((std::mem::take(plain), Look::Plain));
        }
    };
    let find = |from: usize, pattern: &[char]| -> Option<usize> {
        (from..chars.len().saturating_sub(pattern.len() - 1)).find(|&i| chars[i..i + pattern.len()] == *pattern)
    };
    let mut i = 0;
    while i < chars.len() {
        if chars[i..].starts_with(&['*', '*']) && let Some(end) = find(i + 2, &['*', '*']).filter(|&e| e > i + 2) {
            flush(&mut plain, &mut spans);
            spans.push((chars[i + 2..end].iter().collect(), Look::Bold));
            i = end + 2;
        } else if chars[i] == '`' && let Some(end) = find(i + 1, &['`']).filter(|&e| e > i + 1) {
            flush(&mut plain, &mut spans);
            spans.push((chars[i + 1..end].iter().collect(), Look::Code));
            i = end + 1;
        } else if chars[i] == '[' && let Some(mid) = find(i + 1, &[']', '(']) && let Some(end) = find(mid + 2, &[')']) {
            flush(&mut plain, &mut spans);
            let label: String = chars[i + 1..mid].iter().collect();
            let url: String = chars[mid + 2..end].iter().collect();
            spans.push((label, Look::Link));
            spans.push((format!(" ({url})"), Look::Url));
            i = end + 1;
        } else {
            plain.push(chars[i]);
            i += 1;
        }
    }
    flush(&mut plain, &mut spans);
    spans
}

/// Columnas que ocupa un texto, sin contar los escapes de color.
pub fn visible_len(text: &str) -> usize {
    let mut n = 0;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for e in chars.by_ref() {
                if e.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            n += 1;
        }
    }
    n
}

/// Ajusta palabras con estilo a `width` columnas, con sangría propia en las siguientes líneas.
fn wrap(spans: &[(String, Look)], width: usize, first: &str, rest: &str) -> Vec<String> {
    // Un espacio pegado a una palabra con otro estilo no la separa de ella.
    let mut words: Vec<(String, Look, bool)> = Vec::new();
    let mut glue = false;
    for (text, look) in spans {
        let starts_space = text.starts_with(' ');
        for (n, word) in text.split_whitespace().enumerate() {
            let attached = n == 0 && glue && !starts_space;
            words.push((word.to_owned(), *look, attached));
        }
        glue = !text.ends_with(' ');
    }
    let indent = visible_len(first).max(visible_len(rest));
    let room = width.saturating_sub(indent).max(10);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0usize;
    for (word, look, attached) in words {
        let len = word.chars().count();
        let gap = usize::from(used > 0 && !attached);
        if used > 0 && used + gap + len > room {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        if used > 0 && !attached {
            line.push(' ');
            used += 1;
        }
        let style = style_of(look);
        if style.is_empty() {
            line.push_str(&word);
        } else {
            line.push_str(&format!("{style}{word}{RESET}"));
        }
        used += len;
    }
    lines.push(line);
    lines
        .into_iter()
        .enumerate()
        .map(|(n, l)| format!("{}{l}", if n == 0 { first } else { rest }))
        .collect()
}

/// Markdown ligero a líneas con color: títulos, listas, citas, código y énfasis.
pub fn render_markdown(text: &str, width: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut fenced = false;
    for raw in text.replace('\r', "").replace('\t', "    ").lines() {
        let raw = clean(raw);
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            out.push(format!("{DIM}│{RESET} {ACCENT}{raw}{RESET}"));
            continue;
        }
        if trimmed.is_empty() {
            if out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            continue;
        }
        let depth = (raw.len() - trimmed.len()) / 2;
        let pad = " ".repeat(depth.min(6) * 2);
        let heading = trimmed.trim_start_matches('#');
        if trimmed.starts_with('#') && heading.starts_with(' ') && trimmed.len() - heading.len() <= 6 {
            let label = paint(&format!("{BOLD}{ACCENT}"), heading.trim());
            out.push(label);
        } else if trimmed.len() >= 3 && trimmed.chars().all(|c| matches!(c, '-' | '*' | '_')) && trimmed.chars().all(|c| c == trimmed.chars().next().unwrap_or('-')) {
            out.push(paint(DIM, &"─".repeat(width.min(60))));
        } else if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|p| trimmed.strip_prefix(p)) {
            let bullet = format!("{pad}{ACCENT}•{RESET} ");
            out.extend(wrap(&inline(rest), width, &bullet, &format!("{pad}  ")));
        } else if let Some((number, rest)) = trimmed.split_once(['.', ')']).filter(|(n, r)| !n.is_empty() && n.len() <= 3 && n.chars().all(|c| c.is_ascii_digit()) && r.starts_with(' ')) {
            let marker = format!("{pad}{ACCENT}{number}.{RESET} ");
            out.extend(wrap(&inline(rest.trim_start()), width, &marker, &format!("{pad}{}", " ".repeat(number.len() + 2))));
        } else if let Some(rest) = trimmed.strip_prefix('>') {
            let bar = format!("{DIM}▎{RESET} ");
            out.extend(wrap(&inline(rest.trim_start()), width, &bar, &bar));
        } else {
            out.extend(wrap(&inline(trimmed), width, &pad, &pad));
        }
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out
}

/// Interruptor en una línea: `● internet` si está activo y `○ internet` si no.
pub fn switch(label: &str, on: bool) -> String {
    if on { format!("{GREEN}●{RESET} {label}") } else { format!("{DIM}○ {label}{RESET}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Quita los escapes de color para comparar el texto.
    pub fn plain(text: &str) -> String {
        let mut out = String::new();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                for e in chars.by_ref() {
                    if e.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn acciones_con_nombre_legible() {
        assert_eq!(describe("search_web", &json!({"query": "tiempo en Valencia"})), ("Buscar en internet".into(), "tiempo en Valencia".into()));
        assert_eq!(describe("create_file", &json!({"path": "a/b.txt", "content": "x"})).0, "Crear un archivo");
        let plugin = describe("mcp_searxng_searxng_web_search", &json!({"server": "searxng", "arguments": {"language": "es", "query": "rust"}}));
        assert_eq!(plugin.0, "Plugin searxng · searxng_web_search");
        assert_eq!(plugin.1, "rust", "la consulta antes que un ajuste como el idioma");
        // El texto largo o con control se recorta y limpia.
        let long = describe("read_web", &json!({"url": format!("https://a.b/{}\u{1b}[31m", "x".repeat(300))}));
        assert!(long.1.chars().count() <= 100 && !long.1.contains('\u{1b}'));
    }

    #[test]
    fn resumenes_y_tiempos() {
        assert_eq!(summarize("Title: a\nTitle: b\nURL: x"), "2 resultados");
        assert_eq!(summarize("Archivo creado"), "Archivo creado");
        assert!(summarize("primera línea\nsegunda línea larga").contains("caracteres"));
        assert_eq!(summarize(""), "sin contenido");
        assert_eq!(seconds(Duration::from_millis(450)), "0,5 s");
        assert_eq!(seconds(Duration::from_secs(12)), "12 s");
        assert_eq!(seconds(Duration::from_secs(65)), "1 min 5 s");
    }

    #[test]
    fn markdown_con_formato() {
        let lines = render_markdown("# Título\n\nUn **dato** y `código`.\n- uno\n- dos con [enlace](https://a.es)\n1. primero\n\n\n---\n> cita", 60);
        let text: Vec<String> = lines.iter().map(|l| plain(l)).collect();
        assert_eq!(text[0], "Título");
        assert_eq!(text[1], "");
        assert_eq!(text[2], "Un dato y código.");
        assert_eq!(text[3], "• uno");
        assert_eq!(text[4], "• dos con enlace (https://a.es)");
        assert!(lines[2].contains(&format!("{BOLD}dato{RESET}")), "negrita con su escape");
        assert!(lines[2].contains(&format!("{ACCENT}código{RESET}")));
        assert_eq!(text[5], "1. primero");
        assert_eq!(text.iter().filter(|l| l.is_empty()).count(), 2, "las líneas en blanco no se acumulan");
        assert!(text[7].starts_with('─'));
        assert_eq!(text[8], "▎ cita");
        assert!(!text.join("").contains("**"), "no quedan marcas de Markdown");
    }

    #[test]
    fn ajuste_de_linea_con_sangria_colgante() {
        let lines = render_markdown("- una frase bastante larga que debe partirse en varias líneas por el ancho", 30);
        let text: Vec<String> = lines.iter().map(|l| plain(l)).collect();
        assert!(text.len() >= 3, "{text:?}");
        assert!(text[0].starts_with("• "));
        assert!(text[1..].iter().all(|l| l.starts_with("  ") && !l.starts_with("  •")), "sangría colgante: {text:?}");
        assert!(text.iter().all(|l| l.chars().count() <= 30), "{text:?}");
        // Una palabra más larga que la línea no se pierde.
        let url = render_markdown("https://ejemplo.es/una/ruta/muy/larga/que/no/cabe/en/treinta/columnas", 30);
        assert_eq!(plain(&url[0]), "https://ejemplo.es/una/ruta/muy/larga/que/no/cabe/en/treinta/columnas");
    }

    #[test]
    fn el_codigo_no_se_interpreta_y_los_escapes_del_modelo_no_pasan() {
        let lines = render_markdown("```rust\nlet a = **b**;\n```\nhola\u{1b}[31m rojo", 60);
        assert_eq!(plain(&lines[0]), "│ let a = **b**;");
        assert!(!lines[1].contains('\u{1b}'), "el escape del modelo se neutraliza: {:?}", lines[1]);
    }

    #[test]
    fn memoria_legible() {
        assert_eq!(size(812 * 1_048_576), "812 MiB");
        assert_eq!(size(3 * 1_073_741_824), "3,00 GiB");
    }

    #[test]
    fn interruptores() {
        assert_eq!(plain(&switch("internet", true)), "● internet");
        assert_eq!(plain(&switch("equipo", false)), "○ equipo");
    }
}
