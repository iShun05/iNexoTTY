//! Datos del panel de consumo: tarjetas con curvas, barras de reparto y las filas exactas.

use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use tty_core::{layout::PaneId, usage};
use tty_render::{Bar, Chart, Dashboard, Tone};

use crate::telemetry::{
    PaneTelemetry, TelemetryFrame, TelemetryHistory, TelemetryRecord, TelemetryTotals,
};

type Row = (String, String);

/// Muestras que caben en una curva.
const POINTS: usize = 48;

fn value<T>(number: Option<T>, format: impl FnOnce(T) -> String) -> String {
    number.map_or_else(|| "Sin datos".into(), format)
}

/// Memoria legible: MiB hasta 1 GiB y GiB a partir de ahí.
pub fn size(bytes: u64) -> String {
    let mib = bytes as f64 / 1_048_576.0;
    if mib >= 1024.0 { format!("{:.2} GiB", mib / 1024.0) } else { format!("{mib:.1} MiB") }
}

fn memory(bytes: Option<u64>) -> String {
    value(bytes, size)
}

/// Recuentos grandes en pocas cifras: `1,2 M`, `12,3 k`.
fn compact(n: u64) -> String {
    match n {
        1_000_000.. => format!("{:.1} M", n as f64 / 1e6),
        1_000.. => format!("{:.1} k", n as f64 / 1e3),
        _ => n.to_string(),
    }
}

fn metrics(rows: &mut Vec<Row>, totals: &TelemetryTotals) {
    rows.extend([
        ("CPU de procesos".into(), value(totals.cpu_percent, |n| format!("{n:.1} %"))),
        ("RAM residente de procesos".into(), memory(totals.memory_bytes)),
        ("Tokens de entrada · modelos locales".into(), value(totals.prompt_tokens, |n| n.to_string())),
        ("Tokens generados · modelos locales".into(), value(totals.generated_tokens, |n| n.to_string())),
    ]);
}

fn session(frame: &TelemetryFrame, pane: PaneId) -> Option<TelemetryTotals> {
    let pane = frame.panes.iter().find(|p| p.pane_id == pane)?;
    Some(TelemetryTotals {
        cpu_percent: pane.cpu_percent,
        memory_bytes: pane.memory_bytes,
        prompt_tokens: pane.prompt_tokens,
        generated_tokens: pane.generated_tokens,
    })
}

/// Una muestra reducida a lo que dibujan las curvas.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sample {
    cpu: Option<f32>,
    memory: Option<u64>,
    models: Option<u64>,
    prompt: Option<u64>,
    generated: Option<u64>,
}

fn sample(totals: &TelemetryTotals, panes: &[PaneTelemetry], models: Option<u64>, pane: Option<PaneId>) -> Option<Sample> {
    match pane {
        Some(id) => {
            let p = panes.iter().find(|p| p.pane_id == id)?;
            Some(Sample { cpu: p.cpu_percent, memory: p.memory_bytes, models: None, prompt: p.prompt_tokens, generated: p.generated_tokens })
        }
        None => Some(Sample {
            cpu: totals.cpu_percent,
            memory: totals.memory_bytes,
            models,
            prompt: totals.prompt_tokens,
            generated: totals.generated_tokens,
        }),
    }
}

/// Historial y última muestra en orden cronológico; la última no se repite si ya está guardada.
fn samples(records: &[TelemetryRecord], latest: Option<&TelemetryFrame>, run: u64, pane: Option<PaneId>) -> Vec<Sample> {
    let mut out: Vec<Sample> = records
        .iter()
        .filter(|r| pane.is_none() || r.run == run)
        .filter_map(|r| sample(&r.totals, &r.panes, r.model_bytes, pane))
        .collect();
    if let Some(frame) = latest
        && records.last().is_none_or(|r| frame.timestamp_unix_ms > r.timestamp_unix_ms)
        && let Some(now) = sample(&frame.totals, &frame.panes, frame.model_bytes, pane)
    {
        out.push(now);
    }
    out
}

fn curve(samples: &[Sample], pick: impl Fn(&Sample) -> Option<f64>) -> Vec<f32> {
    let start = samples.len().saturating_sub(POINTS);
    samples[start..].iter().map(|s| pick(s).unwrap_or(0.0) as f32).collect()
}

fn charts(samples: &[Sample], global: bool) -> Vec<Chart> {
    let Some(last) = samples.last() else { return Vec::new() };
    let mut charts = vec![
        Chart {
            label: "CPU".into(),
            value: value(last.cpu, |n| format!("{n:.1} %")),
            points: curve(samples, |s| s.cpu.map(f64::from)),
            tone: Tone::Accent,
        },
        Chart {
            label: "Memoria residente".into(),
            value: memory(last.memory),
            points: curve(samples, |s| s.memory.map(|b| b as f64)),
            tone: Tone::Blue,
        },
    ];
    if global && samples.iter().any(|s| s.models.is_some()) {
        charts.push(Chart {
            label: "Modelos en RAM · Ollama".into(),
            value: memory(last.models),
            points: curve(samples, |s| s.models.map(|b| b as f64)),
            tone: Tone::Amber,
        });
    }
    if samples.iter().any(|s| s.generated.is_some()) {
        charts.push(Chart {
            label: "Tokens generados".into(),
            value: value(last.generated, compact),
            points: curve(samples, |s| s.generated.map(|n| n as f64)),
            tone: Tone::Green,
        });
        if !global {
            charts.push(Chart {
                label: "Tokens de entrada".into(),
                value: value(last.prompt, compact),
                points: curve(samples, |s| s.prompt.map(|n| n as f64)),
                tone: Tone::Blue,
            });
        }
    }
    charts
}

/// Reparto de tokens por agente y modelos locales, y cuotas en uso.
fn bars(report: Option<&usage::Report>, latest: Option<&TelemetryFrame>) -> Vec<Bar> {
    let mut tokens: Vec<(String, u64, Tone)> = Vec::new();
    if let Some(report) = report {
        for (name, totals, tone) in [("Claude Code · 7 d", &report.claude, Tone::Accent), ("Codex · 7 d", &report.codex, Tone::Blue)] {
            if let Some(t) = totals {
                tokens.push((name.into(), t.week.total(), tone));
            }
        }
    }
    if let Some(totals) = latest.map(|f| &f.totals) {
        if let Some(n) = totals.prompt_tokens {
            tokens.push(("Locales · entrada".into(), n, Tone::Green));
        }
        if let Some(n) = totals.generated_tokens {
            tokens.push(("Locales · salida".into(), n, Tone::Amber));
        }
    }
    let max = tokens.iter().map(|t| t.1).max().unwrap_or(0).max(1);
    let mut out: Vec<Bar> = tokens
        .into_iter()
        .map(|(label, n, tone)| Bar { label, value: compact(n), fraction: n as f32 / max as f32, tone })
        .collect();
    for limit in report.map(|r| r.codex_limits.as_slice()).unwrap_or_default().iter().take(2) {
        let window = match limit.window_minutes {
            m if m % 1440 == 0 => format!("{} d", m / 1440),
            m => format!("{} h", m / 60),
        };
        out.push(Bar {
            label: format!("Cuota Codex · {window}"),
            value: format!("{:.0} %", limit.used_percent),
            fraction: limit.used_percent / 100.0,
            tone: Tone::Amber,
        });
    }
    out
}

pub fn dashboard(
    path: Option<&Path>,
    latest: Option<&TelemetryFrame>,
    run: u64,
    pane: Option<PaneId>,
    report: Option<usage::Report>,
) -> Dashboard {
    let mut rows = Vec::new();
    if let Some(frame) = latest {
        if let Some(totals) = pane.map_or_else(|| Some(frame.totals.clone()), |id| session(frame, id)) {
            metrics(&mut rows, &totals);
        } else {
            rows.push(("Esperando datos de esta terminal".into(), String::new()));
        }
        if pane.is_none() {
            rows.push(("CPU compartida · Ollama".into(), value(frame.ollama_cpu_percent, |n| format!("{n:.1} %"))));
            rows.push(("Memoria de modelos cargados · Ollama".into(), memory(frame.model_bytes)));
        }
    } else {
        rows.push(("Esperando la primera muestra".into(), String::new()));
    }
    let now = SystemTime::now();
    if let Some(report) = &report {
        rows.extend(usage::rows(report, now));
    }
    let bar_list = if pane.is_none() { bars(report.as_ref(), latest) } else { Vec::new() };
    let read = path.map(TelemetryHistory::read);
    let records: &[TelemetryRecord] = match &read {
        Some(Ok(records)) => records,
        _ => &[],
    };
    let chart_list = charts(&samples(records, latest, run, pane), pane.is_none());
    let dashboard = |rows| Dashboard { charts: chart_list.clone(), bars_title: "Tokens de la semana y cuotas".into(), bars: bar_list.clone(), rows };
    match &read {
        None => {
            rows.push(("Historial desactivado en Ajustes".into(), String::new()));
            return dashboard(rows);
        }
        Some(Err(_)) => {
            rows.push(("No se pudo leer el historial".into(), String::new()));
            return dashboard(rows);
        }
        Some(Ok(records)) if records.is_empty() => return dashboard(rows),
        Some(Ok(_)) => {}
    }
    if pane.is_none() {
        let summary = TelemetryHistory::summarize(records);
        let token_total = summary
            .prompt_tokens
            .zip(summary.generated_tokens)
            .map(|(input, output)| format!("{input}/{output}"));
        rows.push(("Muestras guardadas".into(), format!("{} · {} ejecuciones", summary.records, summary.runs)));
        rows.push((
            "CPU media · pico de RSS".into(),
            format!("{} · {}", value(summary.average_cpu_percent, |n| format!("{n:.1} %")), memory(summary.peak_memory_bytes)),
        ));
        rows.push(("CPU media · Ollama".into(), value(summary.average_ollama_cpu_percent, |n| format!("{n:.1} %"))));
        rows.push(("Pico de memoria de modelos".into(), memory(summary.peak_model_bytes)));
        rows.push((
            "Tokens locales del historial · entrada/salida".into(),
            token_total.unwrap_or_else(|| "Sin datos".into()),
        ));
    }
    let now_ms = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let mut history: Vec<Row> = records
        .iter()
        .rev()
        .filter_map(|record| {
            let s = if pane.is_some() && record.run != run { return None } else { sample(&record.totals, &record.panes, record.model_bytes, pane)? };
            let seconds = now_ms.saturating_sub(record.timestamp_unix_ms) / 1_000;
            let elapsed = if seconds < 60 {
                format!("Hace {seconds} s")
            } else if seconds < 3_600 {
                format!("Hace {} min", seconds / 60)
            } else if seconds < 86_400 {
                format!("Hace {} h", seconds / 3_600)
            } else {
                format!("Hace {} d", seconds / 86_400)
            };
            let tokens = s.prompt.zip(s.generated).map_or_else(|| "—".into(), |(p, g)| format!("{p}/{g}"));
            Some((elapsed, format!("{} · {} · {tokens}", value(s.cpu, |n| format!("{n:.1} %")), memory(s.memory))))
        })
        .take(240)
        .collect();
    if !history.is_empty() {
        rows.push(("Historial · CPU, RAM y tokens entrada/salida".into(), "↑ ↓ · Esc".into()));
        rows.append(&mut history);
    }
    dashboard(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(run: u64, at: u64, cpu: f32, bytes: u64, generated: Option<u64>) -> TelemetryRecord {
        TelemetryRecord {
            run,
            timestamp_unix_ms: at,
            totals: TelemetryTotals { cpu_percent: Some(cpu), memory_bytes: Some(bytes), prompt_tokens: generated, generated_tokens: generated },
            ..TelemetryRecord::default()
        }
    }

    #[test]
    fn tamanos_y_recuentos_legibles() {
        assert_eq!(size(5 * 1_048_576), "5.0 MiB");
        assert_eq!(size(3 * 1_073_741_824), "3.00 GiB");
        assert_eq!(compact(999), "999");
        assert_eq!(compact(12_300), "12.3 k");
        assert_eq!(compact(2_500_000), "2.5 M");
    }

    #[test]
    fn las_curvas_siguen_el_historial_sin_repetir_la_ultima_muestra() {
        let records = [record(1, 10, 1.0, 100, None), record(1, 20, 3.0, 200, None)];
        let latest = TelemetryFrame { timestamp_unix_ms: 20, totals: TelemetryTotals { cpu_percent: Some(3.0), ..Default::default() }, ..Default::default() };
        let same = samples(&records, Some(&latest), 1, None);
        assert_eq!(same.len(), 2, "la muestra ya guardada no se repite");
        let newer = TelemetryFrame { timestamp_unix_ms: 30, ..latest };
        assert_eq!(samples(&records, Some(&newer), 1, None).len(), 3);
        let cards = charts(&same, true);
        assert_eq!(cards.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["CPU", "Memoria residente"]);
        assert_eq!(cards[0].points, [1.0, 3.0]);
        assert_eq!(cards[0].value, "3.0 %");
        // Con tokens aparecen sus tarjetas; las de entrada solo en una terminal.
        let with_tokens = [record(1, 10, 1.0, 100, Some(5)), record(1, 20, 2.0, 100, Some(9))];
        let global = charts_for(&with_tokens, true);
        assert!(global.iter().any(|c| c.label == "Tokens generados" && c.value == "9"));
        assert!(!global.iter().any(|c| c.label == "Tokens de entrada"));
        assert!(charts(&[], true).is_empty());
    }

    fn charts_for(records: &[TelemetryRecord], global: bool) -> Vec<Chart> {
        charts(&samples(records, None, 1, None), global)
    }

    #[test]
    fn las_barras_reparten_los_tokens_y_muestran_las_cuotas() {
        let report = usage::Report {
            claude: Some(usage::Totals { week: usage::Tokens { input: 100, output: 300, cache: 600 }, ..Default::default() }),
            codex: Some(usage::Totals { week: usage::Tokens { input: 50, output: 0, cache: 0 }, ..Default::default() }),
            codex_limits: vec![usage::Limit { used_percent: 29.0, window_minutes: 300, resets_at: 0 }],
        };
        let bars = bars(Some(&report), None);
        assert_eq!(bars.len(), 3);
        assert_eq!((bars[0].label.as_str(), bars[0].value.as_str(), bars[0].fraction), ("Claude Code · 7 d", "1.0 k", 1.0));
        assert!((bars[1].fraction - 0.05).abs() < 1e-6);
        assert_eq!((bars[2].label.as_str(), bars[2].value.as_str()), ("Cuota Codex · 5 h", "29 %"));
        assert!((bars[2].fraction - 0.29).abs() < 1e-6);
        assert!(super::bars(None, None).is_empty());
    }

    #[test]
    fn el_panel_combina_graficos_y_datos() {
        let dashboard = dashboard(None, None, 1, None, None);
        assert!(dashboard.charts.is_empty() && dashboard.bars.is_empty());
        assert_eq!(dashboard.rows[0].0, "Esperando la primera muestra");
        assert_eq!(dashboard.rows.last().unwrap().0, "Historial desactivado en Ajustes");
    }

    fn history_file(name: &str, records: &[TelemetryRecord]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("inexotty-usage-{name}-{}.jsonl", std::process::id()));
        let lines: String = records.iter().map(|r| serde_json::to_string(r).unwrap() + "\n").collect();
        std::fs::write(&path, lines).unwrap();
        path
    }

    fn row<'a>(dashboard: &'a Dashboard, label: &str) -> Option<&'a str> {
        dashboard.rows.iter().find(|r| r.0 == label).map(|r| r.1.as_str())
    }

    #[test]
    fn el_panel_lee_el_historial_y_lista_las_filas_recientes() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        // El resumen de tokens se agrega por panel y ejecución: cada registro lleva el suyo.
        let with_pane = |mut r: TelemetryRecord, tokens| {
            r.panes.push(PaneTelemetry { pane_id: 1, prompt_tokens: Some(tokens), generated_tokens: Some(tokens), ..PaneTelemetry::default() });
            r
        };
        let path = history_file("global", &[with_pane(record(1, now - 7_200_000, 1.0, 1_048_576, Some(5)), 5), with_pane(record(2, now - 5_000, 3.0, 2_097_152, Some(9)), 9)]);
        let panel = dashboard(Some(&path), None, 2, None, None);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(row(&panel, "Muestras guardadas"), Some("2 · 2 ejecuciones"));
        assert_eq!(row(&panel, "Tokens locales del historial · entrada/salida"), Some("14/14"));
        let start = panel.rows.iter().position(|r| r.0.starts_with("Historial · ")).unwrap();
        let recent = &panel.rows[start + 1..];
        assert_eq!(recent.len(), 2);
        assert!(recent[0].0.starts_with("Hace ") && recent[0].0.ends_with(" s"), "la más reciente va primero: {:?}", recent[0]);
        assert_eq!(recent[0].1, "3.0 % · 2.0 MiB · 9/9");
        assert_eq!((recent[1].0.as_str(), recent[1].1.as_str()), ("Hace 2 h", "1.0 % · 1.0 MiB · 5/5"));
    }

    #[test]
    fn el_panel_de_una_terminal_solo_muestra_su_ejecucion() {
        let mut other = record(1, 10, 9.0, 1, None);
        other.panes.push(PaneTelemetry { pane_id: 4, cpu_percent: Some(8.0), ..PaneTelemetry::default() });
        let mut mine = record(2, 20, 1.0, 1, None);
        mine.panes.push(PaneTelemetry { pane_id: 4, cpu_percent: Some(2.0), memory_bytes: Some(1_048_576), prompt_tokens: Some(1), generated_tokens: Some(2), ..PaneTelemetry::default() });
        let path = history_file("pane", &[other, mine]);
        let panel = dashboard(Some(&path), None, 2, Some(4), None);
        std::fs::remove_file(&path).unwrap();
        assert!(row(&panel, "Muestras guardadas").is_none(), "el resumen global no aparece en una terminal");
        let start = panel.rows.iter().position(|r| r.0.starts_with("Historial · ")).unwrap();
        assert_eq!(panel.rows.len() - start - 1, 1, "se excluye la ejecución anterior");
        assert_eq!(panel.rows[start + 1].1, "2.0 % · 1.0 MiB · 1/2");
        assert!(panel.bars.is_empty());
    }

    #[test]
    fn el_panel_avisa_de_historial_ilegible_o_vacio() {
        let path = std::env::temp_dir().join(format!("inexotty-usage-malo-{}.jsonl", std::process::id()));
        std::fs::write(&path, "no es json\n{\"run\":1}\n").unwrap();
        let broken = dashboard(Some(&path), None, 1, None, None);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(broken.rows.last().unwrap().0, "No se pudo leer el historial");
        let missing = dashboard(Some(&path), None, 1, None, None);
        assert!(missing.rows.iter().all(|r| !r.0.starts_with("Historial") && !r.0.starts_with("No se pudo")), "archivo ausente = sin muestras: {:?}", missing.rows);
    }

    #[test]
    fn el_panel_pide_datos_si_la_terminal_no_esta_en_la_muestra() {
        let frame = TelemetryFrame::default();
        let panel = dashboard(None, Some(&frame), 1, Some(99), None);
        assert_eq!(panel.rows[0].0, "Esperando datos de esta terminal");
        let global = dashboard(None, Some(&frame), 1, None, None);
        assert_eq!(row(&global, "CPU de procesos"), Some("Sin datos"));
        assert_eq!(row(&global, "Memoria de modelos cargados · Ollama"), Some("Sin datos"));
    }
}
