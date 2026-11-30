//! Traduce teclado, ratón y pegado a los bytes que espera el programa.

use tty_vt::{Modes, MouseMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    F(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Mods {
    /// Parámetro de modificadores de xterm: 1 + Mayús(1) + Alt(2) + Ctrl(4).
    fn param(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }
}

fn control_byte(c: char) -> Option<u8> {
    match c.to_ascii_lowercase() {
        c @ 'a'..='z' => Some(c as u8 - b'a' + 1),
        ' ' | '@' | '2' => Some(0),
        '[' | '3' => Some(27),
        '\\' | '4' => Some(28),
        ']' | '5' => Some(29),
        '^' | '6' => Some(30),
        '_' | '/' | '7' => Some(31),
        '8' | '?' => Some(127),
        _ => None,
    }
}

/// Bytes de una pulsación; `None` si la tecla no produce nada.
pub fn encode_key(key: Key, mods: Mods, modes: Modes) -> Option<Vec<u8>> {
    let with_alt = |mut bytes: Vec<u8>| {
        if mods.alt {
            bytes.insert(0, 27);
        }
        Some(bytes)
    };
    // Teclas con forma «CSI [1;m] letra».
    let letter = |letter: u8, application: bool| {
        let bytes = if mods.param() > 1 {
            format!("\x1b[1;{}{}", mods.param(), char::from(letter)).into_bytes()
        } else if application {
            vec![27, b'O', letter]
        } else {
            vec![27, b'[', letter]
        };
        Some(bytes)
    };
    // Teclas con forma «CSI n[;m] ~».
    let tilde = |number: u8| {
        let bytes = if mods.param() > 1 {
            format!("\x1b[{number};{}~", mods.param())
        } else {
            format!("\x1b[{number}~")
        };
        Some(bytes.into_bytes())
    };
    match key {
        Key::Char(c) => {
            if mods.ctrl {
                with_alt(vec![control_byte(c)?])
            } else {
                with_alt(c.to_string().into_bytes())
            }
        }
        Key::Enter => with_alt(vec![b'\r']),
        Key::Tab if mods.shift => Some(b"\x1b[Z".to_vec()),
        Key::Tab => with_alt(vec![b'\t']),
        Key::Backspace => with_alt(vec![if mods.ctrl { 8 } else { 127 }]),
        Key::Escape => with_alt(vec![27]),
        Key::Up => letter(b'A', modes.app_cursor),
        Key::Down => letter(b'B', modes.app_cursor),
        Key::Right => letter(b'C', modes.app_cursor),
        Key::Left => letter(b'D', modes.app_cursor),
        Key::Home => letter(b'H', modes.app_cursor),
        Key::End => letter(b'F', modes.app_cursor),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F(n @ 1..=4) => letter(b'P' + n - 1, true),
        Key::F(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)]),
        Key::F(_) => None,
    }
}

/// El pegado sin delimitar con varias líneas ejecuta órdenes: hay que confirmarlo.
pub fn paste_needs_confirmation(text: &str, modes: Modes) -> bool {
    !modes.bracketed_paste && text.trim_end_matches(['\r', '\n']).contains(['\r', '\n'])
}

/// Elimina caracteres de control (incluido ESC, que podría cerrar el delimitador).
pub fn encode_paste(text: &str, modes: Modes) -> Vec<u8> {
    let clean: String = text
        .replace("\r\n", "\r")
        .replace('\n', "\r")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\r' | '\t'))
        .collect();
    if modes.bracketed_paste {
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        clean.into_bytes()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    /// Movimiento sin botones.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    Move,
}

/// Informe de ratón para el programa; celdas desde 0.
pub fn encode_mouse(
    button: MouseButton,
    action: MouseAction,
    col: u16,
    row: u16,
    mods: Mods,
    modes: Modes,
) -> Option<Vec<u8>> {
    let wanted = match (modes.mouse, action) {
        (MouseMode::Off, _) => false,
        (_, MouseAction::Press) => true,
        (_, MouseAction::Release) => !matches!(button, MouseButton::WheelUp | MouseButton::WheelDown),
        (MouseMode::Click, MouseAction::Move) => false,
        (MouseMode::Drag, MouseAction::Move) => button != MouseButton::None,
        (MouseMode::Motion, MouseAction::Move) => true,
    };
    if !wanted {
        return None;
    }
    let mut code: u16 = match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::None => 3,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
    };
    code += 4 * u16::from(mods.shift) + 8 * u16::from(mods.alt) + 16 * u16::from(mods.ctrl);
    if action == MouseAction::Move {
        code += 32;
    }
    if modes.sgr_mouse {
        let end = if action == MouseAction::Release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{};{}{end}", col + 1, row + 1).into_bytes());
    }
    // Formato antiguo: un byte por valor, limitado a 223 columnas o filas.
    if action == MouseAction::Release {
        code = (code & !3) | 3;
    }
    let byte = |v: u16| u8::try_from(v + 32).ok();
    Some(vec![27, b'[', b'M', byte(code)?, byte(col + 1)?, byte(row + 1)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Mods = Mods { shift: false, ctrl: false, alt: false };
    const CTRL: Mods = Mods { shift: false, ctrl: true, alt: false };

    fn key(k: Key, mods: Mods, modes: Modes) -> Vec<u8> {
        encode_key(k, mods, modes).unwrap()
    }

    #[test]
    fn teclas() {
        let modes = Modes::default();
        assert_eq!(key(Key::Char('ñ'), PLAIN, modes), "ñ".as_bytes());
        assert_eq!(key(Key::Char('c'), CTRL, modes), [3]);
        assert_eq!(key(Key::Char('D'), CTRL, modes), [4]);
        assert_eq!(key(Key::Char('b'), Mods { alt: true, ..PLAIN }, modes), b"\x1bb");
        assert_eq!(key(Key::Up, PLAIN, modes), b"\x1b[A");
        assert_eq!(key(Key::Up, PLAIN, Modes { app_cursor: true, ..modes }), b"\x1bOA");
        assert_eq!(key(Key::Right, CTRL, modes), b"\x1b[1;5C");
        assert_eq!(key(Key::F(1), PLAIN, modes), b"\x1bOP");
        assert_eq!(key(Key::F(5), PLAIN, modes), b"\x1b[15~");
        assert_eq!(key(Key::F(12), PLAIN, modes), b"\x1b[24~");
        assert_eq!(key(Key::Tab, Mods { shift: true, ..PLAIN }, modes), b"\x1b[Z");
        assert_eq!(key(Key::Backspace, PLAIN, modes), [127]);
        assert_eq!(encode_key(Key::Char('ñ'), CTRL, modes), None);
    }

    #[test]
    fn pegado_seguro() {
        let off = Modes::default();
        let on = Modes { bracketed_paste: true, ..off };
        assert!(paste_needs_confirmation("a\nrm b", off));
        assert!(!paste_needs_confirmation("una línea\n", off));
        assert!(!paste_needs_confirmation("a\nb", on));
        assert_eq!(encode_paste("a\r\nb\n", off), b"a\rb\r");
        // Un intento de salir del pegado delimitado pierde el ESC.
        assert_eq!(encode_paste("x\x1b[201~y\x07", on), b"\x1b[200~x[201~y\x1b[201~");
        assert_eq!(encode_paste("a\u{9b}201~", on), b"\x1b[200~a201~\x1b[201~");
    }

    #[test]
    fn raton() {
        let modes = Modes { mouse: MouseMode::Click, sgr_mouse: true, ..Modes::default() };
        let send = |b, a, m| encode_mouse(b, a, 4, 2, PLAIN, m);
        assert_eq!(send(MouseButton::Left, MouseAction::Press, modes).unwrap(), b"\x1b[<0;5;3M");
        assert_eq!(send(MouseButton::Left, MouseAction::Release, modes).unwrap(), b"\x1b[<0;5;3m");
        assert_eq!(send(MouseButton::WheelUp, MouseAction::Press, modes).unwrap(), b"\x1b[<64;5;3M");
        assert_eq!(send(MouseButton::Left, MouseAction::Move, modes), None);
        let drag = Modes { mouse: MouseMode::Drag, ..modes };
        assert_eq!(send(MouseButton::Left, MouseAction::Move, drag).unwrap(), b"\x1b[<32;5;3M");
        assert_eq!(send(MouseButton::None, MouseAction::Move, drag), None);
        let old = Modes { sgr_mouse: false, ..modes };
        assert_eq!(send(MouseButton::Left, MouseAction::Press, old).unwrap(), [27, b'[', b'M', 32, 37, 35]);
        assert_eq!(send(MouseButton::Left, MouseAction::Press, Modes::default()), None);
    }
}
