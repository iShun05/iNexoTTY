//! Filas del historial de recursos de la barra lateral.

use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use tty_core::layout::PaneId;

use crate::telemetry::{TelemetryFrame, TelemetryHistory, TelemetryTotals};

type Row = (String, String);

fn value<T>(number: Option<T>, format: impl FnOnce(T) -> String) -> String {
    number.map_or_else(|| "Sin datos".into(), format)
}

fn memory(bytes: Option<u64>) -> String {
    value(bytes, |bytes| {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
    })
}

fn metrics(rows: &mut Vec<Row>, totals: &TelemetryTotals) {
    rows.extend([
        (
            "CPU de procesos".into(),
            value(totals.cpu_percent, |n| format!("{n:.1} %")),
        ),
        (
            "RAM residente de procesos".into(),
            memory(totals.memory_bytes),
        ),
        (
            "Tokens de entrada · modelos locales".into(),
            value(totals.prompt_tokens, |n| n.to_string()),
        ),
        (
            "Tokens generados · modelos locales".into(),
            value(totals.generated_tokens, |n| n.to_string()),
        ),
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

pub fn rows(
    path: Option<&Path>,
    latest: Option<&TelemetryFrame>,
    run: u64,
    pane: Option<PaneId>,
    agent_usage: Vec<Row>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    if let Some(frame) = latest {
        if let Some(totals) =
            pane.map_or_else(|| Some(frame.totals.clone()), |id| session(frame, id))
        {
            metrics(&mut rows, &totals);
        } else {
            rows.push(("Esperando datos de esta terminal".into(), String::new()));
        }
        if pane.is_none() {
            rows.push((
                "CPU compartida · Ollama".into(),
                value(frame.ollama_cpu_percent, |n| format!("{n:.1} %")),
            ));
            rows.push((
                "Memoria de modelos cargados · Ollama".into(),
                memory(frame.model_bytes),
            ));
        }
    } else {
        rows.push(("Esperando la primera muestra".into(), String::new()));
    }
    rows.extend(agent_usage);
    let Some(path) = path else {
        rows.push(("Historial desactivado en Ajustes".into(), String::new()));
        return rows;
    };
    let records = match TelemetryHistory::read(path) {
        Ok(records) => records,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return rows,
        Err(_) => {
            rows.push(("No se pudo leer el historial".into(), String::new()));
            return rows;
        }
    };
    if pane.is_none() && !records.is_empty() {
        let summary = TelemetryHistory::summarize(&records);
        let token_total = summary
            .prompt_tokens
            .zip(summary.generated_tokens)
            .map(|(input, output)| format!("{input}/{output}"));
        rows.push((
            "Muestras guardadas".into(),
            format!("{} · {} ejecuciones", summary.records, summary.runs),
        ));
        rows.push((
            "CPU media · pico de RSS".into(),
            format!(
                "{} · {}",
                value(summary.average_cpu_percent, |n| format!("{n:.1} %")),
                memory(summary.peak_memory_bytes)
            ),
        ));
        rows.push((
            "CPU media · Ollama".into(),
            value(summary.average_ollama_cpu_percent, |n| format!("{n:.1} %")),
        ));
        rows.push((
            "Pico de memoria de modelos".into(),
            memory(summary.peak_model_bytes),
        ));
        rows.push((
            "Tokens locales del historial · entrada/salida".into(),
            token_total.unwrap_or_else(|| "Sin datos".into()),
        ));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let mut history: Vec<Row> = records
        .iter()
        .rev()
        .filter_map(|record| {
            let resource = match pane {
                Some(id) if record.run == run => {
                    let p = record.panes.iter().find(|p| p.pane_id == id)?;
                    (
                        p.cpu_percent,
                        p.memory_bytes,
                        p.prompt_tokens,
                        p.generated_tokens,
                    )
                }
                Some(_) => return None,
                None => (
                    record.totals.cpu_percent,
                    record.totals.memory_bytes,
                    record.totals.prompt_tokens,
                    record.totals.generated_tokens,
                ),
            };
            let seconds = now.saturating_sub(record.timestamp_unix_ms) / 1_000;
            let elapsed = if seconds < 60 {
                format!("Hace {seconds} s")
            } else if seconds < 3_600 {
                format!("Hace {} min", seconds / 60)
            } else if seconds < 86_400 {
                format!("Hace {} h", seconds / 3_600)
            } else {
                format!("Hace {} d", seconds / 86_400)
            };
            let (cpu, ram, prompt, generated) = resource;
            let tokens = prompt
                .zip(generated)
                .map_or_else(|| "—".into(), |(p, g)| format!("{p}/{g}"));
            Some((
                elapsed,
                format!(
                    "{} · {} · {tokens}",
                    value(cpu, |n| format!("{n:.1} %")),
                    memory(ram)
                ),
            ))
        })
        .take(240)
        .collect();
    if !history.is_empty() {
        rows.push((
            "Historial · CPU, RAM y tokens entrada/salida".into(),
            "↑ ↓ · Esc".into(),
        ));
        rows.append(&mut history);
    }
    rows
}
