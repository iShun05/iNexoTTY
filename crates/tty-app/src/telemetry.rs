//! Muestreo de recursos de procesos y persistencia de métricas por ejecución.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tty_core::layout::PaneId;

/// El panel de consumo no necesita cargar un histórico mayor para mostrar tendencias recientes.
const MAX_READ_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcessUsage {
    pub pid: u32,
    /// Porcentaje de CPU comunicado por `ps` para ese proceso.
    pub cpu_percent: f32,
    /// Memoria residente (RSS) en bytes.
    pub memory_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PaneTelemetry {
    pub pane_id: PaneId,
    pub root_pid: u32,
    pub processes: Vec<ProcessUsage>,
    /// `None` significa que el sistema no pudo proporcionar datos del árbol.
    pub cpu_percent: Option<f32>,
    pub memory_bytes: Option<u64>,
    pub prompt_tokens: Option<u64>,
    pub generated_tokens: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TelemetryTotals {
    pub cpu_percent: Option<f32>,
    pub memory_bytes: Option<u64>,
    pub prompt_tokens: Option<u64>,
    pub generated_tokens: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TelemetryFrame {
    /// Identificador de la ejecución de la aplicación; lo asigna el consumidor.
    #[serde(default)]
    pub run: u64,
    pub timestamp_unix_ms: u64,
    pub panes: Vec<PaneTelemetry>,
    /// Uso directo de iNexoTTY, sin contar los paneles que se miden por separado.
    #[serde(default)]
    pub application_cpu_percent: Option<f32>,
    #[serde(default)]
    pub application_memory_bytes: Option<u64>,
    /// CPU y RSS del servidor local de Ollama y sus procesos descendientes.
    #[serde(default)]
    pub ollama_cpu_percent: Option<f32>,
    #[serde(default)]
    pub ollama_memory_bytes: Option<u64>,
    pub totals: TelemetryTotals,
    /// Memoria de modelos externos (por ejemplo, Ollama), separada del RSS de procesos.
    #[serde(default)]
    pub model_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TelemetryRecord {
    #[serde(default)]
    pub run: u64,
    pub timestamp_unix_ms: u64,
    pub panes: Vec<PaneTelemetry>,
    #[serde(default)]
    pub application_cpu_percent: Option<f32>,
    #[serde(default)]
    pub application_memory_bytes: Option<u64>,
    #[serde(default)]
    pub ollama_cpu_percent: Option<f32>,
    #[serde(default)]
    pub ollama_memory_bytes: Option<u64>,
    pub totals: TelemetryTotals,
    #[serde(default)]
    pub model_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TelemetrySummary {
    pub records: usize,
    pub runs: usize,
    pub average_cpu_percent: Option<f32>,
    pub average_ollama_cpu_percent: Option<f32>,
    pub peak_memory_bytes: Option<u64>,
    pub peak_model_bytes: Option<u64>,
    /// Suma de los contadores acumulados más recientes de cada ejecución.
    pub prompt_tokens: Option<u64>,
    pub generated_tokens: Option<u64>,
}

#[derive(Clone, Debug)]
struct ProcessRow {
    pid: u32,
    parent_pid: u32,
    cpu_percent: f32,
    memory_bytes: u64,
    comm: String,
}

#[derive(Debug, Default)]
pub struct TelemetrySampler {
    _state: (),
}

impl TelemetrySampler {
    /// Lee la tabla de procesos una vez y suma cada PID raíz con sus descendientes.
    pub fn sample(&mut self, panes: &[(PaneId, u32)]) -> TelemetryFrame {
        let process_rows = read_process_table().unwrap_or_default();
        let application = process_rows
            .iter()
            .find(|row| row.pid == std::process::id());
        let ollama = aggregate_ollama(&process_rows);
        let mut frame = TelemetryFrame {
            timestamp_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .min(u128::from(u64::MAX)) as u64,
            panes: panes
                .iter()
                .map(|&(pane_id, root_pid)| pane_telemetry(pane_id, root_pid, &process_rows))
                .collect(),
            application_cpu_percent: application.map(|row| row.cpu_percent),
            application_memory_bytes: application.map(|row| row.memory_bytes),
            ollama_cpu_percent: ollama.map(|stats| stats.0),
            ollama_memory_bytes: ollama.map(|stats| stats.1),
            ..TelemetryFrame::default()
        };
        frame.refresh_totals();
        frame
    }
}

impl TelemetryFrame {
    /// Asigna los contadores acumulados de la sesión a un panel y recalcula los totales.
    pub fn set_tokens(&mut self, pane_id: PaneId, prompt_tokens: u64, generated_tokens: u64) {
        if let Some(pane) = self.panes.iter_mut().find(|pane| pane.pane_id == pane_id) {
            pane.prompt_tokens = Some(prompt_tokens);
            pane.generated_tokens = Some(generated_tokens);
            self.refresh_totals();
        }
    }

    fn refresh_totals(&mut self) {
        let sampled: Vec<_> = self
            .panes
            .iter()
            .filter(|pane| pane.cpu_percent.is_some() || pane.memory_bytes.is_some())
            .collect();
        self.totals.cpu_percent = (self.application_cpu_percent.is_some()
            || self.ollama_cpu_percent.is_some()
            || !sampled.is_empty())
        .then(|| {
            self.application_cpu_percent.unwrap_or_default()
                + self.ollama_cpu_percent.unwrap_or_default()
                + sampled
                    .iter()
                    .filter_map(|pane| pane.cpu_percent)
                    .sum::<f32>()
        });
        self.totals.memory_bytes = (self.application_memory_bytes.is_some()
            || self.ollama_memory_bytes.is_some()
            || !sampled.is_empty())
        .then(|| {
            self.application_memory_bytes.unwrap_or_default()
                + self.ollama_memory_bytes.unwrap_or_default()
                + sampled
                    .iter()
                    .filter_map(|pane| pane.memory_bytes)
                    .sum::<u64>()
        });
        self.totals.prompt_tokens = self
            .panes
            .iter()
            .any(|pane| pane.prompt_tokens.is_some())
            .then(|| {
                self.panes
                    .iter()
                    .filter_map(|pane| pane.prompt_tokens)
                    .sum()
            });
        self.totals.generated_tokens = self
            .panes
            .iter()
            .any(|pane| pane.generated_tokens.is_some())
            .then(|| {
                self.panes
                    .iter()
                    .filter_map(|pane| pane.generated_tokens)
                    .sum()
            });
    }

    fn record(&self) -> TelemetryRecord {
        TelemetryRecord {
            run: self.run,
            timestamp_unix_ms: self.timestamp_unix_ms,
            panes: self.panes.clone(),
            application_cpu_percent: self.application_cpu_percent,
            application_memory_bytes: self.application_memory_bytes,
            ollama_cpu_percent: self.ollama_cpu_percent,
            ollama_memory_bytes: self.ollama_memory_bytes,
            totals: self.totals.clone(),
            model_bytes: self.model_bytes,
        }
    }
}

pub struct TelemetryHistory;

impl TelemetryHistory {
    /// Añade una instantánea JSONL; crea la carpeta superior cuando hace falta.
    pub fn append(path: &Path, frame: &TelemetryFrame) -> io::Result<()> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        let mut line = serde_json::to_vec(&frame.record()).map_err(io::Error::other)?;
        line.push(b'\n');
        match file.write(&line)? {
            written if written == line.len() => Ok(()),
            _ => Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "append de telemetría incompleto",
            )),
        }
    }

    /// Lee el histórico; las líneas vacías se ignoran y una línea dañada se informa.
    pub fn read(path: &Path) -> io::Result<Vec<TelemetryRecord>> {
        let mut file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let length = file.metadata()?.len();
        let start = length.saturating_sub(MAX_READ_BYTES);
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::with_capacity((length - start) as usize);
        file.read_to_end(&mut bytes)?;
        parse_history_bytes(bytes, start != 0)
    }

    /// Resume muestras de todas las ejecuciones, sin sumar varias veces contadores acumulados.
    pub fn summarize(records: &[TelemetryRecord]) -> TelemetrySummary {
        let mut cpu_sum = 0.0;
        let mut cpu_samples = 0usize;
        let mut ollama_cpu_sum = 0.0;
        let mut ollama_cpu_samples = 0usize;
        let mut latest_tokens: BTreeMap<(u64, PaneId), (Option<u64>, Option<u64>)> =
            BTreeMap::new();
        let mut summary = TelemetrySummary {
            records: records.len(),
            ..TelemetrySummary::default()
        };
        for record in records {
            if let Some(cpu) = record.totals.cpu_percent {
                cpu_sum += cpu;
                cpu_samples += 1;
            }
            if let Some(cpu) = record.ollama_cpu_percent {
                ollama_cpu_sum += cpu;
                ollama_cpu_samples += 1;
            }
            summary.peak_memory_bytes =
                max_optional(summary.peak_memory_bytes, record.totals.memory_bytes);
            summary.peak_model_bytes = max_optional(summary.peak_model_bytes, record.model_bytes);
            for pane in &record.panes {
                let counters = latest_tokens.entry((record.run, pane.pane_id)).or_default();
                counters.0 = max_optional(counters.0, pane.prompt_tokens);
                counters.1 = max_optional(counters.1, pane.generated_tokens);
            }
        }
        // Por registros, no por paneles: una muestra sin paneles también pertenece a una ejecución.
        summary.runs = records.iter().map(|r| r.run).collect::<HashSet<_>>().len();
        summary.average_cpu_percent = (cpu_samples != 0).then_some(cpu_sum / cpu_samples as f32);
        summary.average_ollama_cpu_percent =
            (ollama_cpu_samples != 0).then_some(ollama_cpu_sum / ollama_cpu_samples as f32);
        summary.prompt_tokens = latest_tokens
            .values()
            .any(|(prompt, _)| prompt.is_some())
            .then(|| {
                latest_tokens
                    .values()
                    .filter_map(|(prompt, _)| *prompt)
                    .sum()
            });
        summary.generated_tokens = latest_tokens
            .values()
            .any(|(_, generated)| generated.is_some())
            .then(|| {
                latest_tokens
                    .values()
                    .filter_map(|(_, generated)| *generated)
                    .sum()
            });
        summary
    }
}

fn parse_history_bytes(
    mut bytes: Vec<u8>,
    truncated_start: bool,
) -> io::Result<Vec<TelemetryRecord>> {
    if truncated_start {
        if let Some(newline) = bytes.iter().position(|byte| *byte == b'\n') {
            bytes.drain(..=newline);
        } else {
            return Ok(Vec::new());
        }
    }
    // Una caída durante el último append puede dejar solo la última línea incompleta.
    if !bytes.ends_with(b"\n") {
        if let Some(newline) = bytes.iter().rposition(|byte| *byte == b'\n') {
            bytes.truncate(newline + 1);
        } else {
            return Ok(Vec::new());
        }
    }
    bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).map_err(io::Error::other))
        .collect()
}

fn max_optional<T: Ord>(left: Option<T>, right: Option<T>) -> Option<T> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.max(right)),
        (left, right) => left.or(right),
    }
}

fn pane_telemetry(pane_id: PaneId, root_pid: u32, table: &[ProcessRow]) -> PaneTelemetry {
    let children: HashMap<u32, Vec<u32>> = table.iter().fold(HashMap::new(), |mut map, row| {
        map.entry(row.parent_pid).or_default().push(row.pid);
        map
    });
    let mut pending = vec![root_pid];
    let mut seen = HashSet::new();
    while let Some(pid) = pending.pop() {
        if seen.insert(pid) {
            pending.extend(children.get(&pid).into_iter().flatten().copied());
        }
    }
    let processes: Vec<_> = table
        .iter()
        .filter(|row| seen.contains(&row.pid))
        .map(|row| ProcessUsage {
            pid: row.pid,
            cpu_percent: row.cpu_percent,
            memory_bytes: row.memory_bytes,
        })
        .collect();
    let sampled = !processes.is_empty();
    PaneTelemetry {
        pane_id,
        root_pid,
        cpu_percent: sampled.then(|| processes.iter().map(|process| process.cpu_percent).sum()),
        memory_bytes: sampled.then(|| processes.iter().map(|process| process.memory_bytes).sum()),
        processes,
        ..PaneTelemetry::default()
    }
}

fn aggregate_ollama(table: &[ProcessRow]) -> Option<(f32, u64)> {
    let roots: Vec<_> = table
        .iter()
        .filter(|row| row.comm.to_ascii_lowercase().starts_with("ollama"))
        .map(|row| row.pid)
        .collect();
    if roots.is_empty() {
        return None;
    }
    let children: HashMap<u32, Vec<u32>> = table.iter().fold(HashMap::new(), |mut map, row| {
        map.entry(row.parent_pid).or_default().push(row.pid);
        map
    });
    let mut pending = roots;
    let mut seen = HashSet::new();
    while let Some(pid) = pending.pop() {
        if seen.insert(pid) {
            pending.extend(children.get(&pid).into_iter().flatten().copied());
        }
    }
    let processes: Vec<_> = table.iter().filter(|row| seen.contains(&row.pid)).collect();
    (!processes.is_empty()).then(|| {
        (
            processes.iter().map(|row| row.cpu_percent).sum(),
            processes.iter().map(|row| row.memory_bytes).sum(),
        )
    })
}

fn read_process_table() -> io::Result<Vec<ProcessRow>> {
    #[cfg(unix)]
    {
        let output = Command::new("ps")
            .args(["-axo", "pid=,ppid=,%cpu=,rss=,comm="])
            .output()?;
        if !output.status.success() {
            return Err(io::Error::other("ps terminó con error"));
        }
        Ok(parse_process_table(&String::from_utf8_lossy(
            &output.stdout,
        )))
    }
    #[cfg(not(unix))]
    {
        Ok(Vec::new())
    }
}

fn parse_process_table(output: &str) -> Vec<ProcessRow> {
    output
        .lines()
        .filter_map(|line| {
            let mut columns = line.split_whitespace();
            let pid = columns.next()?.parse().ok()?;
            let parent_pid = columns.next()?.parse().ok()?;
            let cpu_percent = columns.next()?.parse().ok()?;
            let memory_kib: u64 = columns.next()?.parse().ok()?;
            let comm = columns.next()?.to_owned();
            Some(ProcessRow {
                pid,
                parent_pid,
                cpu_percent,
                memory_bytes: memory_kib.saturating_mul(1024),
                comm,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_arbol_y_suma_solo_sus_descendientes() {
        let table = parse_process_table(
            "10 1 1.5 2 shell\n11 10 2.5 3 vim\n12 11 0.0 4 grep\n20 1 90 9 unrelated\n",
        );
        let pane = pane_telemetry(7, 10, &table);
        assert_eq!(
            pane.processes
                .iter()
                .map(|process| process.pid)
                .collect::<Vec<_>>(),
            [10, 11, 12]
        );
        assert_eq!(pane.cpu_percent, Some(4.0));
        assert_eq!(pane.memory_bytes, Some(9 * 1024));
    }

    #[test]
    fn resumen_suma_contadores_por_panel_y_ejecucion_sin_repetirlos() {
        let mut first = TelemetryFrame {
            run: 44,
            ..TelemetryFrame::default()
        };
        first.panes.push(PaneTelemetry {
            pane_id: 1,
            ..PaneTelemetry::default()
        });
        first.panes.push(PaneTelemetry {
            pane_id: 2,
            ..PaneTelemetry::default()
        });
        first.set_tokens(1, 120, 40);
        first.set_tokens(2, 60, 10);
        let mut next = first.clone();
        next.set_tokens(1, 120, 45);
        let mut closed_pane_only_in_history = next.record();
        closed_pane_only_in_history
            .panes
            .retain(|pane| pane.pane_id == 1);
        let mut later_run = next.record();
        later_run.run = 45;
        later_run.panes.iter_mut().for_each(|pane| {
            pane.prompt_tokens = Some(pane.prompt_tokens.unwrap_or_default() / 2);
            pane.generated_tokens = Some(pane.generated_tokens.unwrap_or_default() / 2);
        });
        let records = [
            first.record(),
            next.record(),
            closed_pane_only_in_history,
            later_run,
        ];
        let summary = TelemetryHistory::summarize(&records);
        assert_eq!(summary.records, 4);
        assert_eq!(summary.runs, 2);
        assert_eq!(summary.prompt_tokens, Some(270));
        assert_eq!(summary.generated_tokens, Some(82));
    }

    #[test]
    fn lectura_ignora_solo_la_ultima_linea_incompleta() {
        let record = TelemetryRecord {
            run: 7,
            ..TelemetryRecord::default()
        };
        let mut bytes = serde_json::to_vec(&record).unwrap();
        bytes.extend_from_slice(b"\n{\"run\":");
        let parsed = parse_history_bytes(bytes, false).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].run, 7);
    }

    #[test]
    fn suma_cpu_de_ollama_por_nombre_del_proceso_y_descendientes() {
        let table = parse_process_table(
            "10 1 1.5 2 shell\n11 1 2.5 3 ollama\n12 11 3.0 4 ollama_llama_server\n13 12 4.0 5 worker\n20 1 90 9 unrelated\n",
        );
        assert_eq!(aggregate_ollama(&table), Some((9.5, 12 * 1024)));
        assert_eq!(aggregate_ollama(&[]), None);
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("inexotty-tel-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("sub/telemetry.jsonl")
    }

    #[test]
    fn historial_ida_y_vuelta_y_archivo_ausente() {
        let path = tmp("ida");
        assert!(TelemetryHistory::read(&path).unwrap().is_empty(), "sin archivo no es error");
        let frame = TelemetryFrame { run: 3, timestamp_unix_ms: 9, model_bytes: Some(7), ..TelemetryFrame::default() };
        TelemetryHistory::append(&path, &frame).unwrap();
        TelemetryHistory::append(&path, &frame).unwrap();
        let records = TelemetryHistory::read(&path).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!((records[0].run, records[0].model_bytes), (3, Some(7)));
    }

    #[test]
    fn una_linea_danada_en_medio_es_error() {
        let bytes = b"{\"run\":1}\nno es json\n{\"run\":2}\n".to_vec();
        assert!(parse_history_bytes(bytes, false).is_err());
        // Lectura truncada por el principio: descarta la primera línea, que puede venir cortada.
        let parsed = parse_history_bytes(b"cortada\n{\"run\":2}\n".to_vec(), true).unwrap();
        assert_eq!(parsed.iter().map(|r| r.run).collect::<Vec<_>>(), [2]);
        assert!(parse_history_bytes(b"sin salto".to_vec(), true).unwrap().is_empty());
    }

    #[test]
    fn totales_suman_app_ollama_y_paneles_o_son_none() {
        let mut frame = TelemetryFrame::default();
        frame.refresh_totals();
        assert_eq!((frame.totals.cpu_percent, frame.totals.memory_bytes), (None, None));
        frame.application_cpu_percent = Some(1.0);
        frame.application_memory_bytes = Some(10);
        frame.ollama_cpu_percent = Some(2.0);
        frame.ollama_memory_bytes = Some(20);
        frame.panes.push(PaneTelemetry { pane_id: 1, cpu_percent: Some(0.5), memory_bytes: Some(5), ..PaneTelemetry::default() });
        frame.refresh_totals();
        assert_eq!((frame.totals.cpu_percent, frame.totals.memory_bytes), (Some(3.5), Some(35)));
        assert_eq!(frame.totals.prompt_tokens, None, "sin contadores no se inventan ceros");
    }

    #[test]
    fn resumen_promedia_cpu_y_toma_picos() {
        let rec = |cpu: f32, mem: u64, ollama: Option<f32>, model: Option<u64>| TelemetryRecord {
            totals: TelemetryTotals { cpu_percent: Some(cpu), memory_bytes: Some(mem), ..Default::default() },
            ollama_cpu_percent: ollama,
            model_bytes: model,
            ..TelemetryRecord::default()
        };
        let summary = TelemetryHistory::summarize(&[rec(2.0, 5, Some(4.0), None), rec(4.0, 9, None, Some(3))]);
        assert_eq!(summary.average_cpu_percent, Some(3.0));
        assert_eq!(summary.average_ollama_cpu_percent, Some(4.0), "solo promedia las muestras con Ollama");
        assert_eq!((summary.peak_memory_bytes, summary.peak_model_bytes), (Some(9), Some(3)));
        assert_eq!(TelemetryHistory::summarize(&[]), TelemetrySummary::default());
    }
}
