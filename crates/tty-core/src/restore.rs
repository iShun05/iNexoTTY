//! Sesión guardada entre arranques: pestañas, divisiones, nombres y carpetas.
//! Nunca órdenes, salida ni variables de entorno.

use std::{
    io::{self, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub version: u32,
    pub active: usize,
    pub sidebar: bool,
    #[serde(default)]
    pub tabs: Vec<SavedTab>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedTab {
    pub name: Option<String>,
    pub focused: usize,
    pub tree: SavedNode,
}

/// Panel (solo `cwd`) o división (`axis` y dos hijos).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedNode {
    pub cwd: Option<String>,
    pub axis: Option<String>,
    pub ratio: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<SavedNode>,
}

/// Un archivo mayor no es una sesión de iNexoTTY.
const MAX_BYTES: u64 = 256 * 1024;

impl Saved {
    pub const VERSION: u32 = 1;

    pub fn to_text(&self) -> Option<String> {
        toml::to_string(self).ok()
    }

    pub fn from_text(text: &str) -> Option<Self> {
        toml::from_str::<Self>(text).ok().filter(|s| s.version == Self::VERSION)
    }

    pub fn load(path: &Path) -> Option<Self> {
        if std::fs::metadata(path).ok()?.len() > MAX_BYTES {
            return None;
        }
        Self::from_text(&std::fs::read_to_string(path).ok()?)
    }

    /// Escribe de una vez y solo legible por el usuario.
    pub fn store(&self, path: &Path) -> io::Result<()> {
        let text = self.to_text().ok_or_else(|| io::Error::other("sesión no representable"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&temporary)?.write_all(text.as_bytes())?;
        std::fs::rename(temporary, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escribe_y_lee_el_archivo() {
        let dir = std::env::temp_dir().join(format!("inexotty-session-{}", std::process::id()));
        let path = dir.join("sub/session.toml");
        let saved = Saved {
            version: Saved::VERSION,
            active: 0,
            sidebar: false,
            tabs: vec![SavedTab { name: None, focused: 0, tree: SavedNode { cwd: Some("/tmp/a \"b\"".into()), ..SavedNode::default() } }],
        };
        saved.store(&path).unwrap();
        assert_eq!(Saved::load(&path), Some(saved));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
