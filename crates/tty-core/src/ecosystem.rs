//! El resto del ecosistema visto desde la terminal: dossiers de iRelevo (solo
//! lectura) y carpetas que iNexo pide abrir.

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Deserialize;

/// Un dossier de iRelevo que aún no ha terminado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dossier {
    pub goal: String,
    pub status: &'static str,
    pub done: usize,
    pub total: usize,
}

const MAX_FILE: u64 = 1024 * 1024;
const MAX_FILES: usize = 400;
const SHOWN: usize = 3;
const WEEK: u64 = 7 * 86_400;
/// Una petición de apertura más antigua se ignora.
const REQUEST_AGE: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct Plan {
    goal: String,
    status: String,
    #[serde(default)]
    created_at: Option<f64>,
    #[serde(default)]
    tasks: Vec<Task>,
}

#[derive(Deserialize)]
struct Task {
    #[serde(default)]
    status: String,
}

fn label(status: &str) -> Option<&'static str> {
    Some(match status {
        "awaiting_approval" => "Por aprobar",
        "approved" => "En cola",
        "running" => "En marcha",
        "paused" => "Pausado",
        "budget_wait" => "Espera presupuesto",
        _ => return None,
    })
}

/// Dossiers abiertos de la última semana, del más reciente al más antiguo.
pub fn dossiers(dir: &Path, now: SystemTime) -> Vec<Dossier> {
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(u64, Dossier)> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .take(MAX_FILES)
        .filter_map(|entry| {
            let meta = entry.metadata().ok().filter(|m| m.is_file() && m.len() <= MAX_FILE)?;
            let plan: Plan = serde_json::from_slice(&std::fs::read(entry.path()).ok()?).ok()?;
            let created = match plan.created_at {
                Some(at) => at as u64,
                None => meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs(),
            };
            if seconds.saturating_sub(created) >= WEEK {
                return None;
            }
            let goal: String = plan.goal.chars().filter(|c| !c.is_control()).take(80).collect();
            let done = plan.tasks.iter().filter(|t| t.status == "done").count();
            Some((created, Dossier { goal, status: label(&plan.status)?, done, total: plan.tasks.len() }))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.goal.cmp(&b.1.goal)));
    found.into_iter().take(SHOWN).map(|f| f.1).collect()
}

/// Consume una petición de apertura: devuelve la carpeta si es reciente y válida.
/// Solo abre una shell en ella; el archivo nunca contiene órdenes.
pub fn take_open_request(file: &Path, now: SystemTime) -> Option<PathBuf> {
    let meta = std::fs::symlink_metadata(file).ok()?;
    let text = (meta.is_file() && meta.len() <= 4096).then(|| std::fs::read_to_string(file).ok()).flatten();
    // Se retira siempre, valga o no, para no repetirla.
    let _ = std::fs::remove_file(file);
    let age = now.duration_since(meta.modified().ok()?).unwrap_or_default();
    let text = text.filter(|_| age <= REQUEST_AGE)?;
    let line = text.strip_suffix('\n').unwrap_or(&text);
    if line.chars().any(char::is_control) {
        return None;
    }
    let path = PathBuf::from(line);
    (path.is_absolute() && path.is_dir()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("inexotty-eco-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lee_solo_los_dossiers_abiertos_y_recientes() {
        let dir = temp("planes");
        let now = SystemTime::now();
        let seconds = now.duration_since(UNIX_EPOCH).unwrap().as_secs();
        let plan = |name: &str, status: &str, at: u64| {
            let text = format!("{{\"goal\":\"{name}\",\"status\":\"{status}\",\"created_at\":{at}.5,\"tasks\":[{{\"status\":\"done\"}},{{\"status\":\"pending\"}}]}}");
            std::fs::write(dir.join(format!("{name}.json")), text).unwrap();
        };
        plan("viejo", "running", seconds - 8 * 86_400);
        plan("hecho", "done", seconds);
        for (i, name) in ["a", "b", "c", "d"].iter().enumerate() {
            plan(name, "running", seconds - 100 + i as u64);
        }
        std::fs::write(dir.join("providers.json"), "{}").unwrap();
        let found = dossiers(&dir, now);
        assert_eq!(found.iter().map(|d| d.goal.as_str()).collect::<Vec<_>>(), ["d", "c", "b"]);
        assert_eq!((found[0].status, found[0].done, found[0].total), ("En marcha", 1, 2));
        assert!(dossiers(&dir.join("no"), now).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn peticiones_de_apertura() {
        let dir = temp("abrir");
        let file = dir.join("open-request");
        let ask = |text: String, now| {
            std::fs::write(&file, text).unwrap();
            let got = take_open_request(&file, now);
            assert!(!file.exists(), "se consume");
            got
        };
        let now = SystemTime::now();
        assert_eq!(ask(format!("{}\n", dir.display()), now), Some(dir.clone()));
        assert_eq!(ask(format!("{}\nrm -rf /", dir.display()), now), None);
        assert_eq!(ask("relativa".into(), now), None);
        assert_eq!(ask("/no/existe/x".into(), now), None);
        assert_eq!(ask(dir.display().to_string(), now + Duration::from_secs(120)), None, "caducada");
        assert_eq!(take_open_request(&file, now), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
