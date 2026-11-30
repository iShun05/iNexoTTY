//! Configuración en TOML, validada y con recarga al cambiar el archivo.

use std::{
    path::{Path, PathBuf},
    str::FromStr,
};

use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Deserializer, de::Error as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl FromStr for Rgb {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let hex = value
            .strip_prefix('#')
            .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| format!("color no válido «{value}»: usa #rrggbb"))?;
        let n = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
        Ok(Self((n >> 16) as u8, (n >> 8) as u8, n as u8))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?.parse().map_err(D::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Font {
    pub family: String,
    /// Puntos, antes de aplicar la escala de la pantalla.
    pub size: f32,
}

impl Default for Font {
    fn default() -> Self {
        Self { family: "Menlo".into(), size: 14.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    /// Los 16 colores ANSI.
    pub palette: [Rgb; 16],
}

impl Default for Theme {
    fn default() -> Self {
        let rgb = |n: u32| Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8);
        Self {
            background: rgb(0x000000),
            foreground: rgb(0xe6e6e6),
            cursor: rgb(0x9ee6c8),
            selection: rgb(0x264f78),
            palette: [
                0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5,
                0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
            ]
            .map(rgb),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub font: Font,
    pub theme: Theme,
    /// Líneas de historial (aproximadas).
    pub scrollback: usize,
    /// `true`: la tecla Opción actúa como Alt y deja de escribir símbolos.
    pub option_as_alt: bool,
    pub confirm_multiline_paste: bool,
    /// Programa en lugar de tu shell; vacío usa la shell de acceso.
    pub shell: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font: Font::default(),
            theme: Theme::default(),
            scrollback: 10_000,
            option_as_alt: false,
            confirm_multiline_paste: true,
            shell: Vec::new(),
        }
    }
}

/// Plantilla que se crea al abrir la configuración por primera vez.
pub const TEMPLATE: &str = r##"# Configuración de iNexoTTY. Se aplica al guardar.
# Quita la «#» de lo que quieras cambiar.

# scrollback = 10000                 # solo en ventanas nuevas
# option_as_alt = false
# confirm_multiline_paste = true
# shell = ["/bin/zsh", "-l"]          # solo en ventanas nuevas

[font]
# family = "Menlo"
# size = 14.0

[theme]
# background = "#000000"
# foreground = "#e6e6e6"
# cursor = "#9ee6c8"
# selection = "#264f78"
"##;

pub fn parse(text: &str) -> Result<Config, String> {
    let config: Config = toml::from_str(text).map_err(|e| e.to_string())?;
    if !(6.0..=96.0).contains(&config.font.size) {
        return Err("font.size debe estar entre 6 y 96".into());
    }
    if config.scrollback > 1_000_000 {
        return Err("scrollback no puede superar 1000000".into());
    }
    Ok(config)
}

/// Sin archivo se usan los valores por defecto.
pub fn load(path: &Path) -> Result<Config, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(format!("no se pudo leer {}: {e}", path.display())),
    }
}

/// `$INEXOTTY_CONFIG` o `~/.config/inexotty/config.toml`.
pub fn default_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("INEXOTTY_CONFIG") {
        return Some(path.into());
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config/inexotty/config.toml"))
}

pub fn ensure_file(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, TEMPLATE)
}

/// Llama a `changed` cuando cambia el archivo. Se observa la carpeta porque muchos
/// editores sustituyen el archivo al guardar.
pub fn watch(path: &Path, changed: impl Fn() + Send + 'static) -> Option<notify::RecommendedWatcher> {
    let name = path.file_name()?.to_owned();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event
            && !event.kind.is_access()
            && event.paths.iter().any(|p| p.file_name() == Some(&name))
        {
            changed();
        }
    })
    .ok()?;
    watcher.watch(path.parent()?, RecursiveMode::NonRecursive).ok()?;
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn por_defecto_y_parcial() {
        assert_eq!(parse("").unwrap(), Config::default());
        assert_eq!(parse(TEMPLATE).unwrap(), Config::default());
        let c = parse("scrollback = 5\n[font]\nsize = 18\n[theme]\ncursor = \"#ff0000\"").unwrap();
        assert_eq!((c.scrollback, c.font.size, c.theme.cursor), (5, 18.0, Rgb(255, 0, 0)));
        assert_eq!(c.font.family, "Menlo");
    }

    #[test]
    fn errores_con_linea() {
        let error = parse("scrollback = 5\nfuente = 3\n").unwrap_err();
        assert!(error.contains("line 2"), "{error}");
        assert!(parse("[theme]\ncursor = \"rojo\"").unwrap_err().contains("#rrggbb"));
        assert!(parse("[theme]\ncursor = \"#ñññ\"").is_err());
        assert!(parse("[font]\nsize = 900").unwrap_err().contains("font.size"));
    }

    #[test]
    fn avisa_al_guardar() {
        let dir = std::env::temp_dir().join(format!("inexotty-config-{}", std::process::id()));
        let path = dir.join("config.toml");
        ensure_file(&path).unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        let _watcher = watch(&path, move || {
            let _ = sender.send(());
        })
        .unwrap();
        std::fs::write(&path, "scrollback = 1\n").unwrap();
        receiver.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(load(&path).unwrap().scrollback, 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
