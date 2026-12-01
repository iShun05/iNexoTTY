//! Motor VT basado en `alacritty_terminal`.

use std::{cell::RefCell, rc::Rc};

use alacritty_terminal::{
    Term,
    event::{Event, EventListener},
    grid::{Dimensions, Scroll},
    index::{Column, Line},
    term::{Config, TermDamage, TermMode, cell::Flags, test::TermSize},
    vte::ansi::{Color as AColor, Processor},
};
use tty_vt::{Attrs, Cell, Color, Cursor, Frame, HistoryLine, Modes, MouseMode, Size, VtEngine};

#[derive(Default)]
struct Shared {
    replies: Vec<u8>,
    title: Option<String>,
}

#[derive(Clone, Default)]
struct Listener(Rc<RefCell<Shared>>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let mut shared = self.0.borrow_mut();
        match event {
            Event::PtyWrite(text) => shared.replies.extend_from_slice(text.as_bytes()),
            Event::Title(title) => shared.title = Some(title),
            Event::ResetTitle => shared.title = None,
            // El portapapeles (OSC 52) se ignora a propósito en el prototipo.
            _ => {}
        }
    }
}

pub struct AlacrittyEngine {
    term: Term<Listener>,
    parser: Processor,
    listener: Listener,
}

impl AlacrittyEngine {
    pub fn new(size: Size, scrollback: usize) -> Self {
        let listener = Listener::default();
        let config = Config { scrolling_history: scrollback, ..Config::default() };
        let term = Term::new(config, &term_size(size), listener.clone());
        Self { term, parser: Processor::new(), listener }
    }
}

/// Con una sola columna, `alacritty_terminal` 0.26.0 entra en pánico al escribir un
/// carácter ancho; se impone el mismo mínimo que usa su propia aplicación.
const MIN_COLS: u16 = 2;

fn term_size(size: Size) -> TermSize {
    TermSize::new(usize::from(size.cols.max(MIN_COLS)), usize::from(size.rows.max(1)))
}

fn color(value: AColor) -> Color {
    match value {
        AColor::Spec(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
        AColor::Indexed(index) => Color::Indexed(index),
        AColor::Named(named) => {
            let index = named as usize;
            if index < 16 { Color::Indexed(index as u8) } else { Color::Default }
        }
    }
}

impl VtEngine for AlacrittyEngine {
    fn name(&self) -> &'static str {
        "alacritty_terminal"
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    fn resize(&mut self, size: Size) {
        self.term.resize(term_size(size));
    }

    fn update(&mut self, frame: &mut Frame) {
        let rows = self.term.screen_lines();
        let cols = self.term.columns();
        let resized = frame.rows.len() != rows || frame.rows.first().is_some_and(|r| r.cells.len() != cols);
        let mut dirty = vec![resized; rows];
        match self.term.damage() {
            TermDamage::Full => dirty.fill(true),
            TermDamage::Partial(lines) => {
                for line in lines {
                    if let Some(flag) = dirty.get_mut(line.line) {
                        *flag = true;
                    }
                }
            }
        }
        self.term.reset_damage();
        frame.rows.resize_with(rows, Default::default);
        let grid = self.term.grid();
        let offset = grid.display_offset();
        for (y, row) in frame.rows.iter_mut().enumerate() {
            row.dirty = dirty[y];
            if !row.dirty {
                continue;
            }
            row.cells.resize_with(cols, Cell::default);
            let line = Line(y as i32 - offset as i32);
            row.wrapped = grid[line][Column(cols - 1)].flags.contains(Flags::WRAPLINE);
            for (x, out) in row.cells.iter_mut().enumerate() {
                let cell = &grid[line][Column(x)];
                out.text.clear();
                let spacer = cell.flags.intersects(Flags::WIDE_CHAR_SPACER);
                if !spacer && cell.c != ' ' && cell.c != '\t' {
                    out.text.push(cell.c);
                    out.text.extend(cell.zerowidth().into_iter().flatten());
                }
                out.width = if spacer { 0 } else if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
                out.fg = color(cell.fg);
                out.bg = color(cell.bg);
                out.attrs = Attrs {
                    bold: cell.flags.contains(Flags::BOLD),
                    italic: cell.flags.contains(Flags::ITALIC),
                    underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
                    inverse: cell.flags.contains(Flags::INVERSE),
                };
            }
        }
        let point = grid.cursor.point;
        frame.cursor = Cursor {
            col: point.column.0 as u16,
            row: (point.line.0.max(0) as usize + offset).min(rows - 1) as u16,
            visible: self.term.mode().contains(TermMode::SHOW_CURSOR) && point.line.0.max(0) as usize + offset < rows,
        };
    }

    fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.listener.0.borrow_mut().replies)
    }

    fn title(&self) -> Option<String> {
        self.listener.0.borrow().title.clone()
    }

    fn working_dir(&self) -> Option<String> {
        None
    }

    fn scrollback_len(&self) -> usize {
        self.term.history_size()
    }

    fn modes(&self) -> Modes {
        let mode = self.term.mode();
        Modes {
            app_cursor: mode.contains(TermMode::APP_CURSOR),
            bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            mouse: if mode.contains(TermMode::MOUSE_MOTION) {
                MouseMode::Motion
            } else if mode.contains(TermMode::MOUSE_DRAG) {
                MouseMode::Drag
            } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
                MouseMode::Click
            } else {
                MouseMode::Off
            },
            sgr_mouse: mode.contains(TermMode::SGR_MOUSE),
            alt_screen: mode.contains(TermMode::ALT_SCREEN),
            alt_scroll: mode.contains(TermMode::ALTERNATE_SCROLL),
            focus_events: mode.contains(TermMode::FOCUS_IN_OUT),
        }
    }

    fn scroll(&mut self, delta: isize) {
        let lines = delta.clamp(-(i32::MAX as isize), i32::MAX as isize) as i32;
        // En `alacritty_terminal` el signo es el contrario: positivo sube.
        self.term.scroll_display(Scroll::Delta(-lines));
    }

    fn scroll_to_bottom(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
    }

    fn history(&self) -> Vec<HistoryLine> {
        let grid = self.term.grid();
        let first = -(grid.history_size() as i32);
        (first..grid.screen_lines() as i32)
            .map(|y| {
                let mut text = String::new();
                let line = Line(y);
                let wrapped = grid[line][Column(grid.columns() - 1)].flags.contains(Flags::WRAPLINE);
                for x in 0..grid.columns() {
                    let cell = &grid[Line(y)][Column(x)];
                    if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                        continue;
                    }
                    text.push(if cell.c == '\t' { ' ' } else { cell.c });
                    text.extend(cell.zerowidth().into_iter().flatten());
                }
                text.truncate(text.trim_end().len());
                // `alacritty_terminal` no registra las marcas OSC 133.
                HistoryLine { text, prompt: false, wrapped }
            })
            .collect()
    }

    fn scroll_offset(&self) -> usize {
        self.term.grid().display_offset()
    }
}
