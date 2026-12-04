//! Señales de atención en la salida de un programa: campana y notificaciones.
//! Solo observa; los bytes llegan intactos al motor.

/// Longitud máxima de una orden OSC que interesa.
const MAX: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    Bell,
    /// OSC 9 (iTerm2) u OSC 777 `notify`.
    Notice(String),
    /// La shell empezó a ejecutar una orden (OSC 133;C) o volvió al prompt (133;D).
    CommandStart,
    CommandEnd,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Text,
    Escape,
    /// Dentro de una orden OSC.
    Command,
    CommandEscape,
    /// Otras secuencias con cadena (DCS, APC, PM, SOS): su contenido no cuenta.
    Opaque,
    OpaqueEscape,
}

#[derive(Debug, Default)]
pub struct Scanner {
    state: State,
    command: Vec<u8>,
}

impl Scanner {
    /// Admite secuencias partidas entre llamadas.
    pub fn feed(&mut self, bytes: &[u8], out: &mut Vec<Signal>) {
        for &byte in bytes {
            self.state = match (self.state, byte) {
                (State::Text, 0x07) => {
                    out.push(Signal::Bell);
                    State::Text
                }
                (State::Text, 0x1b) => State::Escape,
                (State::Text, _) => State::Text,
                (State::Escape, b']') => {
                    self.command.clear();
                    State::Command
                }
                (State::Escape, b'P' | b'_' | b'^' | b'X') => State::Opaque,
                (State::Escape, 0x1b) => State::Escape,
                (State::Escape, _) => State::Text,
                (State::Command, 0x07) | (State::CommandEscape, b'\\') => {
                    out.extend(notice(&self.command));
                    State::Text
                }
                (State::Command, 0x1b) => State::CommandEscape,
                // CAN y SUB anulan la secuencia.
                (State::Command | State::Opaque, 0x18 | 0x1a) => State::Text,
                (State::Command, _) => {
                    if self.command.len() < MAX {
                        self.command.push(byte);
                    }
                    State::Command
                }
                (State::CommandEscape, _) => State::Text,
                (State::Opaque, 0x1b) => State::OpaqueEscape,
                (State::Opaque, _) => State::Opaque,
                (State::OpaqueEscape, b'\\') => State::Text,
                (State::OpaqueEscape, _) => State::Opaque,
            };
        }
    }
}

fn notice(command: &[u8]) -> Option<Signal> {
    let text = String::from_utf8_lossy(command);
    if text == "133;C" || text.starts_with("133;C;") {
        return Some(Signal::CommandStart);
    }
    if text == "133;D" || text.starts_with("133;D;") {
        return Some(Signal::CommandEnd);
    }
    let message = if let Some(rest) = text.strip_prefix("9;") {
        // «9;4;…» es una barra de progreso, no un aviso.
        let progress = rest == "4" || rest.starts_with("4;");
        (!progress).then(|| rest.to_owned())?
    } else {
        let rest = text.strip_prefix("777;notify;")?;
        rest.split(';').filter(|p| !p.is_empty()).collect::<Vec<_>>().join(": ")
    };
    let clean: String = message.chars().filter(|c| !c.is_control()).take(160).collect();
    (!clean.is_empty()).then_some(Signal::Notice(clean))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(chunks: &[&[u8]]) -> Vec<Signal> {
        let (mut scanner, mut out) = (Scanner::default(), Vec::new());
        for chunk in chunks {
            scanner.feed(chunk, &mut out);
        }
        out
    }

    #[test]
    fn campana_suelta_y_no_la_que_cierra_un_titulo() {
        assert_eq!(scan(&[b"hola\x07"]), vec![Signal::Bell]);
        assert_eq!(scan(&[b"\x1b]0;titulo\x07ya"]), vec![]);
        assert_eq!(scan(&[b"\x1b]2;a\x1b", b"\\\x07"]), vec![Signal::Bell]);
        assert_eq!(scan(&[b"\x1bPdatos\x07mas\x1b\\"]), vec![]);
        assert_eq!(scan(&[b"\x1b[1;31m\x07"]), vec![Signal::Bell]);
    }

    #[test]
    fn marcas_de_orden_de_la_shell() {
        let marks = scan(&[b"\x1b]133;C\x07salida\x1b]133;D;1\x1b\\\x1b]133;A\x07"]);
        assert_eq!(marks, vec![Signal::CommandStart, Signal::CommandEnd]);
    }

    #[test]
    fn notificaciones_partidas() {
        assert_eq!(scan(&[b"\x1b]9;Necesito ", b"permiso\x07"]), vec![Signal::Notice("Necesito permiso".into())]);
        assert_eq!(scan(&[b"\x1b]777;notify;Agente;Listo\x1b\\"]), vec![Signal::Notice("Agente: Listo".into())]);
        assert_eq!(scan(&[b"\x1b]9;4;1;50\x07"]), vec![], "progreso");
        assert_eq!(scan(&[b"\x1b]9;\x07"]), vec![]);
    }
}
