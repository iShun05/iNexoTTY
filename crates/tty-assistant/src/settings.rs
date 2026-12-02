//! Ajustes de un chat local. Los comparten el chat (que corre en la terminal) y la
//! barra lateral de la app mediante un archivo pequeño que se reemplaza de forma atómica.

use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

/// Qué puede hacer el modelo en esta terminal. Cada acción sigue pidiendo permiso.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Modelo elegido; vacío mientras no se haya elegido.
    pub model: String,
    /// Búsqueda y lectura de páginas públicas, y abrir el navegador.
    pub web: bool,
    /// Crear archivos en la carpeta de trabajo, mostrarlos en Finder y abrir apps permitidas.
    pub equipment: bool,
    /// Herramientas de los servidores MCP configurados.
    pub plugins: bool,
    /// Las acciones de las herramientas activas se aprueban solas y se muestran igualmente.
    /// Con `false`, cada una pide un código nuevo.
    pub auto_approve: bool,
}

impl Default for Settings {
    fn default() -> Self {
        // Todo activo: cada acción sigue pidiendo permiso, y los plugins solo arrancan
        // si hay servidores en `mcp.json`.
        Self { model: String::new(), web: true, equipment: true, plugins: true, auto_approve: true }
    }
}

impl Settings {
    /// Resumen de una línea para la terminal.
    pub fn summary(&self) -> String {
        let state = |on: bool| if on { "sí" } else { "no" };
        format!(
            "modelo {} · internet {} · equipo {} · plugins {}",
            if self.model.is_empty() { "sin elegir" } else { &self.model },
            state(self.web),
            state(self.equipment),
            state(self.plugins)
        )
    }
}

/// Archivo de ajustes que acompaña al de contadores (`1-2.json` → `1-2.settings.json`).
pub fn settings_path(counters: &Path) -> PathBuf {
    counters.with_extension("settings.json")
}

pub fn read_settings(path: &Path) -> Option<Settings> {
    const MAX: u64 = 16 * 1024;
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn write_settings(path: &Path, settings: &Settings) -> Result<(), String> {
    write_atomic(path, &serde_json::to_vec(settings).map_err(|e| e.to_string())?)
}

/// Reemplaza el archivo sin que un lector vea contenido a medias.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::fs::OpenOptions;
    let name = path.file_name().ok_or("Falta el nombre del archivo")?.to_string_lossy();
    for _ in 0..100 {
        let mut random = [0u8; 16];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut random))
            .map_err(|e| e.to_string())?;
        let nonce: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let temporary = path.with_file_name(format!(".{name}.{nonce}.tmp"));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&temporary) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        };
        let result = file.write_all(bytes).and_then(|_| std::fs::rename(&temporary, path));
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        return result.map_err(|e| e.to_string());
    }
    Err("No se pudo reservar el archivo temporal".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta_con_valores_por_defecto() {
        let dir = std::env::temp_dir().join(format!("inexotty-ajustes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let counters = dir.join("7-1.json");
        let path = settings_path(&counters);
        assert_eq!(path.file_name().unwrap(), "7-1.settings.json");
        assert_eq!(read_settings(&path), None);
        let mut settings = Settings { model: "qwen3".into(), ..Settings::default() };
        assert!(settings.web && settings.equipment && settings.plugins && settings.auto_approve);
        write_settings(&path, &settings).unwrap();
        assert_eq!(read_settings(&path), Some(settings.clone()));
        settings.plugins = false;
        write_settings(&path, &settings).unwrap();
        assert!(!read_settings(&path).unwrap().plugins);
        // Un archivo parcial o con campos de menos conserva los valores por defecto.
        std::fs::write(&path, r#"{"web":false}"#).unwrap();
        let partial = read_settings(&path).unwrap();
        assert!(!partial.web && partial.equipment && partial.model.is_empty());
        std::fs::write(&path, "no es json").unwrap();
        assert_eq!(read_settings(&path), None);
        assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
