//! Grabación de un panel en texto plano: lo que el programa escribe, sin colores ni
//! secuencias de control, para apuntes y evidencias de prácticas.

use std::{fs::File, io::Write, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Text,
    Escape,
    /// CSI: parámetros hasta una letra final.
    Csi,
    /// OSC, DCS, APC…: hasta BEL o ESC \.
    Long,
    LongEscape,
}

/// Quita las secuencias de escape; admite secuencias partidas entre llamadas.
#[derive(Debug, Default)]
pub struct Plain {
    state: State,
    /// Bytes UTF-8 de un carácter que llegó a medias.
    pending: Vec<u8>,
}

impl Plain {
    pub fn feed(&mut self, bytes: &[u8]) -> String {
        let mut kept = std::mem::take(&mut self.pending);
        for &byte in bytes {
            self.state = match (self.state, byte) {
                (State::Text, 0x1b) => State::Escape,
                (State::Text, b'\n' | b'\t') => {
                    kept.push(byte);
                    State::Text
                }
                // Retorno de carro, campana y demás controles no aportan al texto.
                (State::Text, 0..=0x1f | 0x7f) => State::Text,
                (State::Text, _) => {
                    kept.push(byte);
                    State::Text
                }
                (State::Escape, b'[') => State::Csi,
                (State::Escape, b']' | b'P' | b'_' | b'^' | b'X') => State::Long,
                (State::Escape, _) => State::Text,
                (State::Csi, 0x40..=0x7e) => State::Text,
                (State::Csi, _) => State::Csi,
                (State::Long, 0x07) => State::Text,
                (State::Long, 0x1b) => State::LongEscape,
                (State::Long, _) => State::Long,
                (State::LongEscape, b'\\') => State::Text,
                (State::LongEscape, _) => State::Long,
            };
        }
        // Un carácter cortado al final espera al siguiente bloque.
        let valid = match std::str::from_utf8(&kept) {
            Ok(_) => kept.len(),
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            Err(_) => kept.len(),
        };
        self.pending = kept.split_off(valid);
        String::from_utf8_lossy(&kept).into_owned()
    }
}

/// Grabación en curso.
pub struct Recorder {
    file: File,
    plain: Plain,
}

impl Recorder {
    /// Crea el archivo; nunca sobrescribe uno existente.
    pub fn create(path: &Path, header: &str) -> std::io::Result<Self> {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(header.as_bytes())?;
        Ok(Self { file, plain: Plain::default() })
    }

    pub fn write(&mut self, bytes: &[u8]) {
        let text = self.plain.feed(bytes);
        if !text.is_empty() {
            let _ = self.file.write_all(text.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deja_solo_el_texto() {
        let mut p = Plain::default();
        let out = p.feed(b"\x1b[1;31mrojo\x1b[0m\r\n\x1b]0;titulo\x07hola\x1b]133;A\x1b\\ fin\x07\n");
        assert_eq!(out, "rojo\nhola fin\n");
    }

    #[test]
    fn secuencias_y_caracteres_partidos() {
        let mut p = Plain::default();
        let ñ = "ñ".as_bytes();
        assert_eq!(p.feed(&[b'a', 0x1b, b'[', b'3']), "a");
        assert_eq!(p.feed(&[b'2', b'm', b'b', ñ[0]]), "b");
        assert_eq!(p.feed(&[ñ[1], b'c']), "ñc");
    }

    #[test]
    fn graba_sin_sobrescribir() {
        let dir = std::env::temp_dir().join(format!("inexotty-rec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        let _ = std::fs::remove_file(&path);
        let mut r = Recorder::create(&path, "# cabecera\n").unwrap();
        r.write(b"\x1b[32mok\x1b[0m\r\n");
        drop(r);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# cabecera\nok\n");
        assert!(Recorder::create(&path, "").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
