//! Consumo de los agentes, leído de los registros que ellos guardan en este equipo.
//! Solo se extraen fechas, modelos y contadores: las estructuras de lectura no
//! tienen ningún campo para el contenido de las conversaciones.

use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Deserialize;

const DAY: u64 = 86_400;
const WEEK: u64 = 7 * DAY;
/// Una línea mayor se descarta sin analizarla.
const MAX_LINE: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    /// Entrada que no vino de la caché.
    pub input: u64,
    pub output: u64,
    /// Entrada leída o escrita en la caché.
    pub cache: u64,
}

impl Tokens {
    fn add(&mut self, other: Self) {
        self.input += other.input;
        self.output += other.output;
        self.cache += other.cache;
    }

    pub fn total(self) -> u64 {
        self.input + self.output + self.cache
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Totals {
    pub day: Tokens,
    pub week: Tokens,
    /// Modelos de la semana, de mayor a menor consumo.
    pub models: Vec<(String, Tokens)>,
}

/// Ventana de cuota que informa Codex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub used_percent: f32,
    pub window_minutes: u64,
    pub resets_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub claude: Option<Totals>,
    pub codex: Option<Totals>,
    pub codex_limits: Vec<Limit>,
}

/// Segundos desde 1970 de una fecha `AAAA-MM-DDThh:mm:ss…Z` (UTC).
fn epoch(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || !text.ends_with('Z') || bytes[10] != b'T' {
        return None;
    }
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // Días desde 1970 con el calendario gregoriano, contando los años desde marzo.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    u64::try_from(days * 86_400 + hour * 3600 + minute * 60 + second).ok()
}

/// Archivos `.jsonl` modificados dentro de la semana, hasta la profundidad dada.
fn recent(dir: &Path, depth: usize, since: SystemTime, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        // No se siguen enlaces simbólicos.
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() && depth > 0 {
            recent(&path, depth - 1, since, out);
        } else if kind.is_file()
            && path.extension().is_some_and(|e| e == "jsonl")
            && entry.metadata().and_then(|m| m.modified()).is_ok_and(|m| m >= since)
        {
            out.push(path);
        }
    }
}

/// Líneas que contienen la marca, sin cargar el archivo entero.
fn lines(path: &Path, mark: &str, mut each: impl FnMut(&str)) {
    let Ok(file) = File::open(path) else { return };
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if line.len() > MAX_LINE {
            continue;
        }
        if let Ok(text) = std::str::from_utf8(&line)
            && text.contains(mark)
        {
            each(text);
        }
    }
}

#[derive(Deserialize)]
struct ClaudeLine {
    timestamp: String,
    #[serde(rename = "requestId", default)]
    request: String,
    message: ClaudeMessage,
}

#[derive(Deserialize)]
struct ClaudeMessage {
    id: String,
    model: String,
    usage: ClaudeUsage,
}

#[derive(Deserialize)]
struct ClaudeUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
}

#[derive(Default)]
struct Sum {
    totals: Totals,
    models: HashMap<String, Tokens>,
    any: bool,
}

impl Sum {
    fn add(&mut self, now: u64, at: u64, model: &str, tokens: Tokens) {
        let age = now.saturating_sub(at);
        if age >= WEEK || tokens.total() == 0 {
            return;
        }
        self.any = true;
        self.totals.week.add(tokens);
        if age < DAY {
            self.totals.day.add(tokens);
        }
        let name: String = model.chars().filter(|c| !c.is_control()).take(40).collect();
        self.models.entry(name).or_default().add(tokens);
    }

    fn finish(mut self) -> Option<Totals> {
        let mut models: Vec<_> = self.models.into_iter().collect();
        models.sort_by(|a, b| b.1.total().cmp(&a.1.total()).then(a.0.cmp(&b.0)));
        self.totals.models = models;
        self.any.then_some(self.totals)
    }
}

fn claude(root: &Path, now: u64, since: SystemTime) -> Option<Totals> {
    let mut files = Vec::new();
    recent(root, 3, since, &mut files);
    // Cada respuesta se repite una vez por bloque y puede copiarse entre sesiones:
    // se cuenta una sola vez, con sus contadores más altos.
    let mut replies: HashMap<(String, String), (u64, String, Tokens)> = HashMap::new();
    for file in files {
        lines(&file, "\"usage\"", |text| {
            let Ok(line) = serde_json::from_str::<ClaudeLine>(text) else { return };
            let Some(at) = epoch(&line.timestamp) else { return };
            let u = line.message.usage;
            let tokens = Tokens {
                input: u.input_tokens,
                output: u.output_tokens,
                cache: u.cache_creation_input_tokens + u.cache_read_input_tokens,
            };
            let slot = replies.entry((line.message.id, line.request)).or_insert((at, line.message.model, tokens));
            if tokens.total() > slot.2.total() {
                slot.2 = tokens;
            }
        });
    }
    let mut sum = Sum::default();
    for (at, model, tokens) in replies.into_values() {
        sum.add(now, at, &model, tokens);
    }
    sum.finish()
}

#[derive(Deserialize)]
struct CodexLine {
    timestamp: String,
    #[serde(rename = "type")]
    kind: String,
    payload: CodexPayload,
}

#[derive(Deserialize)]
struct CodexPayload {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    info: Option<CodexInfo>,
    #[serde(default)]
    rate_limits: Option<CodexLimits>,
}

#[derive(Deserialize)]
struct CodexInfo {
    total_token_usage: CodexUsage,
}

#[derive(Clone, Copy, Default, Deserialize)]
struct CodexUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cached_input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
}

#[derive(Deserialize)]
struct CodexLimits {
    primary: Option<CodexLimit>,
    secondary: Option<CodexLimit>,
}

#[derive(Deserialize)]
struct CodexLimit {
    used_percent: f32,
    window_minutes: u64,
    resets_at: u64,
}

fn codex(root: &Path, now: u64, since: SystemTime) -> (Option<Totals>, Vec<Limit>) {
    let mut files = Vec::new();
    recent(root, 4, since, &mut files);
    let mut sum = Sum::default();
    let mut limits: (u64, Vec<Limit>) = (0, Vec::new());
    for file in files {
        let mut model = String::from("codex");
        let mut before = CodexUsage::default();
        // «turn_context» y «token_count» comparten esta marca.
        lines(&file, "\"t", |text| {
            if !text.contains("\"token_count\"") && !text.contains("\"turn_context\"") {
                return;
            }
            let Ok(line) = serde_json::from_str::<CodexLine>(text) else { return };
            if line.kind == "turn_context" {
                if let Some(name) = line.payload.model {
                    model = name;
                }
                return;
            }
            if line.payload.kind.as_deref() != Some("token_count") {
                return;
            }
            let Some(at) = epoch(&line.timestamp) else { return };
            if let Some(found) = line.payload.rate_limits.filter(|_| at >= limits.0) {
                let list = [found.primary, found.secondary]
                    .into_iter()
                    .flatten()
                    .filter(|l| l.resets_at > now && l.used_percent.is_finite())
                    .map(|l| Limit { used_percent: l.used_percent.clamp(0.0, 100.0), window_minutes: l.window_minutes, resets_at: l.resets_at })
                    .collect();
                limits = (at, list);
            }
            let Some(total) = line.payload.info.map(|i| i.total_token_usage) else { return };
            // Los totales son acumulados de la sesión: se suma lo que crece.
            // Si bajan, el contador empezó de nuevo.
            let reset = total.input_tokens < before.input_tokens || total.output_tokens < before.output_tokens;
            let base = if reset { CodexUsage::default() } else { before };
            let input = total.input_tokens - base.input_tokens;
            let cached = total.cached_input_tokens.saturating_sub(base.cached_input_tokens).min(input);
            let tokens = Tokens { input: input - cached, output: total.output_tokens - base.output_tokens, cache: cached };
            before = total;
            sum.add(now, at, &model, tokens);
        });
    }
    (sum.finish(), limits.1)
}

/// Lee los registros de la última semana bajo la carpeta personal.
pub fn collect(home: &Path, now: SystemTime) -> Report {
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let since = now.checked_sub(Duration::from_secs(WEEK)).unwrap_or(UNIX_EPOCH);
    let (codex, codex_limits) = codex(&home.join(".codex/sessions"), seconds, since);
    Report { claude: claude(&home.join(".claude/projects"), seconds, since), codex, codex_limits }
}

/// Tokens (entrada y salida, sin caché) de los últimos segundos, por agente.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Live {
    pub claude: u64,
    pub codex: u64,
}

/// Cuánto del final de cada registro se lee para el medidor en vivo.
const TAIL: u64 = 768 * 1024;
/// Los registros sin cambios en este tiempo no se miran.
const LIVE_FILES: Duration = Duration::from_secs(15 * 60);

/// Líneas con la marca del final de un archivo, sin leerlo entero.
fn tail_lines(path: &Path, mark: &str, mut each: impl FnMut(&str)) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = File::open(path) else { return };
    let Ok(length) = file.metadata().map(|m| m.len()) else { return };
    let start = length.saturating_sub(TAIL);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return;
    }
    let mut bytes = Vec::new();
    if file.take(TAIL).read_to_end(&mut bytes).is_err() {
        return;
    }
    let text = String::from_utf8_lossy(&bytes);
    // Si se empezó a mitad de archivo, la primera línea puede estar cortada.
    let mut parts = text.lines();
    if start > 0 {
        parts.next();
    }
    for line in parts.filter(|l| l.len() <= MAX_LINE && l.contains(mark)) {
        each(line);
    }
}

/// Tokens de los últimos `window` segundos en los registros de Claude Code y Codex. Es lo que
/// cada agente ha anotado: llega al terminar cada respuesta, no palabra a palabra.
pub fn live(home: &Path, now: SystemTime, window: u64) -> Live {
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let since = now.checked_sub(LIVE_FILES).unwrap_or(UNIX_EPOCH);
    let mut files = Vec::new();
    recent(&home.join(".claude/projects"), 3, since, &mut files);
    let mut replies: HashMap<(String, String), (u64, u64)> = HashMap::new();
    for file in files {
        tail_lines(&file, "\"usage\"", |text| {
            let Ok(line) = serde_json::from_str::<ClaudeLine>(text) else { return };
            let Some(at) = epoch(&line.timestamp) else { return };
            let u = line.message.usage;
            let slot = replies.entry((line.message.id, line.request)).or_insert((at, 0));
            slot.1 = slot.1.max(u.input_tokens + u.output_tokens);
        });
    }
    let claude = replies.into_values().filter(|(at, _)| seconds.saturating_sub(*at) < window).map(|(_, n)| n).sum();

    let mut files = Vec::new();
    recent(&home.join(".codex/sessions"), 4, since, &mut files);
    let mut codex = 0u64;
    for file in files {
        let mut before: Option<CodexUsage> = None;
        tail_lines(&file, "\"token_count\"", |text| {
            let Ok(line) = serde_json::from_str::<CodexLine>(text) else { return };
            if line.payload.kind.as_deref() != Some("token_count") {
                return;
            }
            let (Some(at), Some(total)) = (epoch(&line.timestamp), line.payload.info.map(|i| i.total_token_usage)) else { return };
            // Los totales son acumulados: la primera lectura solo fija el punto de partida.
            if let Some(prev) = before.filter(|p| total.input_tokens >= p.input_tokens && total.output_tokens >= p.output_tokens) {
                let input = (total.input_tokens - prev.input_tokens).saturating_sub(total.cached_input_tokens.saturating_sub(prev.cached_input_tokens));
                if seconds.saturating_sub(at) < window {
                    codex += input + (total.output_tokens - prev.output_tokens);
                }
            }
            before = Some(total);
        });
    }
    Live { claude, codex }
}

/// Cifra abreviada con coma decimal: `950`, `12,3 k`, `4,1 M`.
pub fn short(n: u64) -> String {
    let (value, unit) = match n {
        0..1_000 => return n.to_string(),
        1_000..999_950 => (n as f64 / 1e3, "k"),
        999_950..999_950_000 => (n as f64 / 1e6, "M"),
        _ => (n as f64 / 1e9, "G"),
    };
    format!("{value:.1} {unit}").replace('.', ",")
}

/// Filas (nombre y valor) del panel de uso.
pub fn rows(report: &Report, now: SystemTime) -> Vec<(String, String)> {
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let line = |t: Tokens| format!("{} entrada · {} salida · {} caché", short(t.input), short(t.output), short(t.cache));
    let mut out = Vec::new();
    for (name, totals) in [("Claude Code", &report.claude), ("Codex", &report.codex)] {
        match totals {
            Some(t) => {
                out.push((format!("{name} · 24 h"), line(t.day)));
                out.push((format!("{name} · 7 días"), line(t.week)));
                for (model, tokens) in t.models.iter().take(2) {
                    out.push((format!("   {model}"), format!("{} en 7 días", short(tokens.total()))));
                }
            }
            None => out.push((name.to_owned(), "sin registros en 7 días".to_owned())),
        }
    }
    for limit in &report.codex_limits {
        let window = match limit.window_minutes {
            m if m % 1440 == 0 => format!("{} días", m / 1440),
            m => format!("{} h", m / 60),
        };
        let left = limit.resets_at.saturating_sub(seconds);
        let reset = match left {
            s if s >= DAY => format!("{} días", s / DAY),
            s if s >= 3600 => format!("{} h", s / 3600),
            s => format!("{} min", s / 60),
        };
        out.push((format!("Codex · cuota de {window}"), format!("{:.0} % usado · reinicio en {reset}", limit.used_percent)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_796_040_000; // 2026-11-30T12:00:00Z

    #[test]
    fn medidor_en_vivo_cuenta_solo_la_ventana_reciente() {
        let home = std::env::temp_dir().join(format!("inexotty-vivo-{}", std::process::id()));
        let claude = home.join(".claude/projects/p");
        let codex = home.join(".codex/sessions/2026/11/30");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&codex).unwrap();
        let stamp = |ago: u64| {
            let t = NOW - ago;
            let (h, m, sec) = ((t % 86_400) / 3_600, (t % 3_600) / 60, t % 60);
            format!("2026-11-30T{h:02}:{m:02}:{sec:02}Z")
        };
        let reply = |id: &str, ago: u64, out: u64| format!(
            "{{\"timestamp\":\"{}\",\"requestId\":\"r\",\"message\":{{\"id\":\"{id}\",\"model\":\"m\",\"usage\":{{\"input_tokens\":10,\"output_tokens\":{out},\"cache_read_input_tokens\":5000}}}}}}\n", stamp(ago));
        // La respuesta «a» se repite con más salida; «b» queda fuera de los 60 s.
        std::fs::write(claude.join("s.jsonl"), reply("a", 20, 1) + &reply("a", 19, 40) + &reply("b", 300, 99) + "basura \"usage\"\n").unwrap();
        let count = |ago: u64, input: u64, cached: u64, out: u64| format!(
            "{{\"timestamp\":\"{}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":{{\"total_token_usage\":{{\"input_tokens\":{input},\"cached_input_tokens\":{cached},\"output_tokens\":{out}}}}}}}}}\n", stamp(ago));
        // Parte de 100/5, sube a 300/145 hace 30 s (+60 de entrada sin caché y +4 de salida) y una lectura antigua no cuenta.
        std::fs::write(codex.join("r.jsonl"), count(400, 50, 0, 1) + &count(200, 100, 40, 5) + &count(30, 300, 140, 9)).unwrap();
        let live = live(&home, UNIX_EPOCH + Duration::from_secs(NOW), 60);
        assert_eq!(live.claude, 10 + 40, "entrada y salida, sin caché y sin repetir");
        assert_eq!(live.codex, (300 - 100) - (140 - 40) + (9 - 5), "lo que creció en la ventana");
        assert_eq!(super::live(&home.join("no"), UNIX_EPOCH + Duration::from_secs(NOW), 60), Live::default());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn fechas() {
        assert_eq!(epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch("2026-11-30T12:00:00.123Z"), Some(NOW));
        assert_eq!(epoch("2024-02-29T23:59:59Z"), Some(1_709_251_199));
        assert_eq!(epoch("ayer"), None);
        assert_eq!(epoch("2026-13-01T00:00:00Z"), None);
    }

    #[test]
    fn suma_los_registros_sin_contar_dos_veces() {
        let home = std::env::temp_dir().join(format!("inexotty-usage-{}", std::process::id()));
        let claude = home.join(".claude/projects/p");
        let codex = home.join(".codex/sessions/2026/11/30");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&codex).unwrap();
        let reply = |id: &str, ts: &str, out: u64| format!(
            "{{\"timestamp\":\"{ts}\",\"requestId\":\"r\",\"message\":{{\"id\":\"{id}\",\"model\":\"m1\",\"content\":\"secreto\",\"usage\":{{\"input_tokens\":10,\"output_tokens\":{out},\"cache_read_input_tokens\":100,\"cache_creation_input_tokens\":5}}}}}}\n"
        );
        let text = reply("a", "2026-11-30T11:00:00Z", 1) + &reply("a", "2026-11-30T11:00:01Z", 20)
            + &reply("b", "2026-11-27T11:00:00Z", 7) + &reply("c", "2026-10-01T11:00:00Z", 999) + "basura \"usage\"\n";
        std::fs::write(claude.join("s.jsonl"), text).unwrap();
        let count = |ts: &str, input: u64, cached: u64, out: u64| format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":{{\"total_token_usage\":{{\"input_tokens\":{input},\"cached_input_tokens\":{cached},\"output_tokens\":{out}}}}},\"rate_limits\":{{\"primary\":{{\"used_percent\":29.0,\"window_minutes\":300,\"resets_at\":{}}},\"secondary\":null}}}}}}\n", NOW + 7200
        );
        let text = "{\"timestamp\":\"2026-11-30T10:00:00Z\",\"type\":\"turn_context\",\"payload\":{\"model\":\"g1\"}}\n".to_owned()
            + &count("2026-11-30T10:00:01Z", 100, 40, 5) + &count("2026-11-30T10:00:02Z", 100, 40, 5) + &count("2026-11-30T10:00:03Z", 300, 140, 9);
        std::fs::write(codex.join("rollout.jsonl"), text).unwrap();
        let now = UNIX_EPOCH + Duration::from_secs(NOW);
        let report = collect(&home, now);
        let claude = report.claude.clone().unwrap();
        assert_eq!(claude.day, Tokens { input: 10, output: 20, cache: 105 });
        assert_eq!(claude.week, Tokens { input: 20, output: 27, cache: 210 });
        let codex = report.codex.clone().unwrap();
        assert_eq!(codex.week, Tokens { input: 160, output: 9, cache: 140 });
        assert_eq!(codex.models[0].0, "g1");
        assert_eq!(report.codex_limits.len(), 1);
        let rows = rows(&report, now);
        assert!(rows.iter().any(|r| r.0 == "Codex · cuota de 5 h" && r.1 == "29 % usado · reinicio en 2 h"));
        assert!(!format!("{report:?}{rows:?}").contains("secreto"));
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(collect(&home, now), Report::default());
    }

    #[test]
    fn cifras_abreviadas() {
        assert_eq!([short(950), short(12_340), short(999_999), short(4_100_000)], ["950", "12,3 k", "1,0 M", "4,1 M"]);
    }
}
