//! API común de los motores de emulación de terminal.
//! La interfaz y el render solo conocen estos tipos, nunca los del motor.

pub mod contract;
pub mod matrix;

/// Tamaño de la rejilla en celdas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    /// Color por defecto del tema.
    #[default]
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attrs {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    /// Grafema completo; vacío si la celda no dibuja nada.
    pub text: String,
    pub fg: Color,
    pub bg: Color,
    pub attrs: Attrs,
    /// 1 normal, 2 ancho doble, 0 relleno tras un carácter ancho.
    pub width: u8,
    /// Lleva un hipervínculo OSC 8; su dirección se pide con `VtEngine::hyperlink`.
    pub link: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// Cambió desde la actualización anterior.
    pub dirty: bool,
    /// La línea continúa en la fila siguiente por ajuste automático.
    pub wrapped: bool,
}

impl Row {
    /// Texto visible de la fila, sin espacios finales.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for cell in self.cells.iter().filter(|c| c.width != 0) {
            if cell.text.is_empty() {
                out.push(' ');
            } else {
                out.push_str(&cell.text);
            }
        }
        out.trim_end().to_owned()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub col: u16,
    pub row: u16,
    pub visible: bool,
}

/// Instantánea de la pantalla visible; se reutiliza entre actualizaciones.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub rows: Vec<Row>,
    pub cursor: Cursor,
}

/// Qué eventos de ratón pide el programa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseMode {
    #[default]
    Off,
    /// Pulsar y soltar.
    Click,
    /// También arrastrar.
    Drag,
    /// También mover sin botones.
    Motion,
}

/// Modos activados por el programa que cambian cómo se codifica la entrada.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    pub app_cursor: bool,
    pub bracketed_paste: bool,
    pub mouse: MouseMode,
    pub sgr_mouse: bool,
    pub alt_screen: bool,
    /// En pantalla alterna la rueda se convierte en flechas.
    pub alt_scroll: bool,
    pub focus_events: bool,
}

/// Una fila del historial o de la pantalla, sin espacios finales.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryLine {
    pub text: String,
    /// La shell marcó aquí el inicio de una orden (OSC 133).
    pub prompt: bool,
    /// La fila continúa en la siguiente por ajuste automático, no por salto manual.
    pub wrapped: bool,
}

/// Motor VT. No exige `Send`: cada sesión lo mantiene en su propio hilo.
pub trait VtEngine {
    fn name(&self) -> &'static str;
    /// Procesa salida del programa; admite secuencias partidas entre llamadas.
    fn feed(&mut self, bytes: &[u8]);
    fn resize(&mut self, size: Size);
    /// Actualiza `frame` y marca las filas que cambiaron.
    fn update(&mut self, frame: &mut Frame);
    /// Respuestas pendientes de escribir en el PTY.
    fn take_replies(&mut self) -> Vec<u8>;
    fn title(&self) -> Option<String>;
    /// Directorio anunciado con OSC 7; `None` si el motor no lo expone.
    fn working_dir(&self) -> Option<String>;
    fn scrollback_len(&self) -> usize;
    fn modes(&self) -> Modes;
    /// Desplaza la vista; negativo hacia el historial.
    fn scroll(&mut self, delta: isize);
    fn scroll_to_bottom(&mut self);
    /// Líneas entre la vista y el final; 0 si se sigue la salida.
    fn scroll_offset(&self) -> usize;
    /// Historial y pantalla activa, de la fila más antigua a la última.
    fn history(&self) -> Vec<HistoryLine>;
    /// Dirección del hipervínculo OSC 8 de una celda de la vista.
    fn hyperlink(&self, _col: u16, _row: u16) -> Option<String> {
        None
    }
}
