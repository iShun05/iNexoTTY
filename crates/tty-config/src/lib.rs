//! Configuración en TOML, validada y con recarga al cambiar el archivo.

use std::{
    path::{Path, PathBuf},
    str::FromStr,
};

use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Deserializer, de::Error as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: &'static str,
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    /// Los 16 colores ANSI.
    pub palette: [Rgb; 16],
}

/// Nombres de los temas incluidos; todos sobre fondo negro.
pub const THEMES: [&str; 5] = ["inexo", "gris", "polar", "ambar", "contraste"];

const fn rgb(n: u32) -> Rgb {
    Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

impl Theme {
    pub fn preset(name: &str) -> Option<Self> {
        // Texto, cursor, selección y los 16 colores ANSI.
        let (name, foreground, cursor, selection, palette): (&'static str, u32, u32, u32, [u32; 16]) = match name {
            "inexo" => ("inexo", 0xe6e6e6, 0x9ee6c8, 0x264f78, [
                0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5,
                0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
            ]),
            "gris" => ("gris", 0xd0d0d0, 0xffffff, 0x404040, [
                0x000000, 0xc47a7a, 0x8faf8f, 0xc9b98a, 0x8a9fc0, 0xb095b8, 0x8ab5b5, 0xd0d0d0,
                0x707070, 0xe09a9a, 0xaecbae, 0xe3d3a6, 0xa8bcdc, 0xccb1d4, 0xa8d1d1, 0xffffff,
            ]),
            "polar" => ("polar", 0xd8dee9, 0x88c0d0, 0x434c5e, [
                0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
                0x4c566a, 0xd08770, 0xb5d19c, 0xf2d9a0, 0x8fb4d8, 0xc79fc0, 0x8fbcbb, 0xeceff4,
            ]),
            "ambar" => ("ambar", 0xffb000, 0xffd060, 0x5a3d00, [
                0x000000, 0xe0602a, 0xc8a000, 0xffcc33, 0xa87000, 0xd08030, 0xe0a840, 0xffc050,
                0x7a5500, 0xff7a40, 0xe0bc20, 0xffdd66, 0xc89020, 0xf0a050, 0xffc860, 0xffe0a0,
            ]),
            "contraste" => ("contraste", 0xffffff, 0xffff00, 0x0050c0, [
                0x000000, 0xff5f5f, 0x5fff5f, 0xffff5f, 0x6fa8ff, 0xff6fff, 0x5fffff, 0xffffff,
                0xa0a0a0, 0xff8787, 0x87ff87, 0xffff87, 0x9fc5ff, 0xff9fff, 0x87ffff, 0xffffff,
            ]),
            _ => return None,
        };
        Some(Self {
            name,
            background: rgb(0x000000),
            foreground: rgb(foreground),
            cursor: rgb(cursor),
            selection: rgb(selection),
            palette: palette.map(rgb),
        })
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::preset(THEMES[0]).expect("el tema por defecto existe")
    }
}

impl<'de> Deserialize<'de> for Theme {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::try_from(ThemeFile::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

/// Un tema incluido y, encima, los colores que se quieran cambiar.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    name: Option<String>,
    background: Option<Rgb>,
    foreground: Option<Rgb>,
    cursor: Option<Rgb>,
    selection: Option<Rgb>,
    palette: Option<[Rgb; 16]>,
}

impl TryFrom<ThemeFile> for Theme {
    type Error = String;

    fn try_from(file: ThemeFile) -> Result<Self, Self::Error> {
        let name = file.name.as_deref().unwrap_or(THEMES[0]);
        let base = Self::preset(name)
            .ok_or_else(|| format!("tema desconocido «{name}»: usa {}", THEMES.join(", ")))?;
        Ok(Self {
            name: base.name,
            background: file.background.unwrap_or(base.background),
            foreground: file.foreground.unwrap_or(base.foreground),
            cursor: file.cursor.unwrap_or(base.cursor),
            selection: file.selection.unwrap_or(base.selection),
            palette: file.palette.unwrap_or(base.palette),
        })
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
    /// Transiciones de la interfaz (se apagan solas si macOS pide reducir movimiento).
    pub animations: bool,
    /// Programa en lugar de tu shell; vacío usa la shell de acceso.
    pub shell: Vec<String>,
    /// Al abrir, recuperar pestañas, divisiones y carpetas de la última vez.
    pub restore_session: bool,
    /// Los agentes abiertos desde iNexoTTY tocan la campana cuando necesitan atención.
    pub agent_bell: bool,
    /// Guarda muestras de consumo en este equipo.
    pub usage_history: bool,
    /// Botón del micrófono para dictar a una IA.
    pub voice: bool,
    /// Idioma del dictado (por ejemplo `es-ES` o `en-US`).
    pub voice_language: String,
    /// Atajo para mostrar u ocultar la app desde cualquier sitio; vacío, ninguno.
    pub hotkey: String,
    /// Opacidad del fondo, de 0.5 a 1 (opaco).
    pub opacity: f32,
    /// Desenfoca lo que hay detrás cuando el fondo es translúcido.
    pub blur: bool,
    /// Valores para los fragmentos: `IP`, `LHOST`, `PUERTO`…
    pub vars: std::collections::BTreeMap<String, String>,
    /// Fragmentos propios, además de los incluidos.
    pub snippets: Vec<Snippet>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snippet {
    pub name: String,
    pub text: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font: Font::default(),
            theme: Theme::default(),
            scrollback: 10_000,
            option_as_alt: false,
            confirm_multiline_paste: true,
            animations: true,
            shell: Vec::new(),
            restore_session: true,
            agent_bell: true,
            usage_history: true,
            voice: true,
            voice_language: "es-ES".into(),
            hotkey: String::new(),
            opacity: 1.0,
            blur: false,
            vars: std::collections::BTreeMap::new(),
            snippets: Vec::new(),
        }
    }
}

/// Plantilla que se crea al abrir la configuración por primera vez.
pub const TEMPLATE: &str = r##"# Configuración de iNexoTTY. Se aplica al guardar.
# Quita la «#» de lo que quieras cambiar.

# scrollback = 10000                 # solo en ventanas nuevas
# option_as_alt = false
# confirm_multiline_paste = true
# animations = true
# restore_session = true              # recupera pestañas y carpetas al abrir
# agent_bell = true                   # Claude Code avisa con la campana si se abre desde aquí
# usage_history = true                # conserva el historial local de consumo
# voice = true                        # botón del micrófono al hablar con una IA
# voice_language = "es-ES"            # idioma del dictado
# hotkey = "control+Backquote"        # mostrar u ocultar desde cualquier app
# opacity = 1.0                       # de 0.5 a 1; fondo translúcido
# blur = false                        # desenfoque con fondo translúcido
# shell = ["/bin/zsh", "-l"]          # solo en ventanas nuevas

# Fragmentos de la paleta: se escriben sin pulsar Intro y usan estas variables.
# [vars]
# IP = "10.10.11.5"
# LHOST = "10.10.14.2"
# PUERTO = "4444"
#
# [[snippets]]
# name = "Mi escaneo"
# text = "nmap -sV -oN escaneo_$IP.txt $IP"

[font]
# family = "Menlo"
# size = 14.0

[theme]
# name = "inexo"                     # inexo, gris, polar, ambar, contraste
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
    if !(0.5..=1.0).contains(&config.opacity) {
        return Err("opacity debe estar entre 0.5 y 1".into());
    }
    let language = &config.voice_language;
    if language.is_empty() || language.len() > 16 || !language.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("voice_language debe ser un idioma como es-ES o en-US".into());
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

/// Carpeta de datos de la app: Application Support, `%APPDATA%` o `$XDG_DATA_HOME`.
pub fn data_dir() -> Option<PathBuf> {
    let env = |key| std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute());
    data_dir_in(env("HOME").or_else(|| env("USERPROFILE")), env("APPDATA"), env("XDG_DATA_HOME"))
}

fn data_dir_in(home: Option<PathBuf>, appdata: Option<PathBuf>, xdg: Option<PathBuf>) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some(home?.join("Library/Application Support/iNexoTTY"))
    } else if cfg!(windows) {
        Some(appdata.or_else(|| home.map(|h| h.join("AppData/Roaming")))?.join("iNexoTTY"))
    } else {
        Some(xdg.or_else(|| home.map(|h| h.join(".local/share")))?.join("inexotty"))
    }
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
    #[test]
    fn carpeta_de_datos_segun_sistema() {
        let p = |s: &str| Some(std::path::PathBuf::from(s));
        let got = super::data_dir_in(p("/h"), p("/h/AppData/Roaming"), p("/x"));
        let expected = if cfg!(target_os = "macos") {
            "/h/Library/Application Support/iNexoTTY"
        } else if cfg!(windows) {
            "/h/AppData/Roaming/iNexoTTY"
        } else {
            "/x/inexotty"
        };
        assert_eq!(got, p(expected));
        assert_eq!(super::data_dir_in(None, None, None), None);
    }

    use super::*;

    #[test]
    fn variables_y_fragmentos_propios() {
        let config = parse("[vars]\nIP = \"10.10.11.5\"\n\n[[snippets]]\nname = \"Escaneo\"\ntext = \"nmap $IP\"\n").unwrap();
        assert_eq!(config.vars["IP"], "10.10.11.5");
        assert_eq!(config.snippets, vec![Snippet { name: "Escaneo".into(), text: "nmap $IP".into() }]);
        assert!(parse("[[snippets]]\nname = \"x\"\n").is_err(), "falta el texto");
        let template: String = TEMPLATE.lines().map(|l| l.strip_prefix("# ").filter(|r| r.starts_with("[vars]") || r.starts_with("IP =") || r.starts_with("LHOST") || r.starts_with("PUERTO") || r.starts_with("[[snippets]]") || r.starts_with("name =") || r.starts_with("text =")).unwrap_or(l)).collect::<Vec<_>>().join("\n");
        assert_eq!(parse(&template).unwrap().snippets.len(), 1, "el ejemplo de la plantilla funciona");
    }

    #[test]
    fn opacidad_con_limites() {
        assert_eq!(parse("opacity = 0.8").unwrap().opacity, 0.8);
        assert!(parse("opacity = 0.2").is_err() && parse("opacity = 1.5").is_err() && parse("opacity = nan").is_err());
        assert_eq!(parse("").unwrap().hotkey, "");
    }

    #[test]
    fn por_defecto_y_parcial() {
        assert_eq!(parse("").unwrap(), Config::default());
        assert_eq!(parse(TEMPLATE).unwrap(), Config::default());
        let c = parse("scrollback = 5\n[font]\nsize = 18\n[theme]\ncursor = \"#ff0000\"").unwrap();
        assert_eq!((c.scrollback, c.font.size, c.theme.cursor), (5, 18.0, Rgb(255, 0, 0)));
        assert_eq!(c.font.family, "Menlo");
    }

    #[test]
    fn temas_incluidos_y_ajustados() {
        for name in THEMES {
            let theme = Theme::preset(name).unwrap();
            assert_eq!((theme.name, theme.background), (name, Rgb(0, 0, 0)));
        }
        let c = parse("[theme]\nname = \"polar\"\ncursor = \"#010203\"").unwrap();
        assert_eq!(c.theme.cursor, Rgb(1, 2, 3));
        assert_eq!(c.theme.foreground, Theme::preset("polar").unwrap().foreground);
        assert!(parse("[theme]\nname = \"rosa\"").unwrap_err().contains("tema desconocido"));
        assert!(parse("[theme]\ncolor = 1").is_err());
    }

    /// Contraste WCAG 2.1 entre dos colores.
    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let lum = |Rgb(r, g, b): Rgb| {
            let c = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * c(r) + 0.7152 * c(g) + 0.0722 * c(b)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn el_texto_de_los_temas_cumple_wcag_aa() {
        for name in THEMES {
            let t = Theme::preset(name).unwrap();
            assert!(contrast(t.foreground, t.background) >= 4.5, "{name}: texto");
            assert!(contrast(t.cursor, t.background) >= 3.0, "{name}: cursor");
        }
        let t = Theme::preset("contraste").unwrap();
        assert!(contrast(t.foreground, t.background) >= 7.0, "contraste: AAA");
    }

    #[test]
    fn el_dictado_tiene_valores_y_valida_el_idioma() {
        let c = parse("").unwrap();
        assert!(c.voice);
        assert_eq!(c.voice_language, "es-ES");
        assert_eq!(parse("voice = false\nvoice_language = \"en-US\"").unwrap().voice_language, "en-US");
        assert!(parse("voice_language = \"\"").is_err());
        assert!(parse("voice_language = \"es ES\"").is_err());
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
