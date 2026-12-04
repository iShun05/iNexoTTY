//! Motor VT basado en `libghostty-vt`.

use std::{cell::RefCell, rc::Rc};

use libghostty_vt::{
    RenderState, Terminal, TerminalOptions,
    terminal::{Mode, Point, PointCoordinate, ScrollViewport},
    render::{CellIterator, Dirty, RowIterator},
    screen::{CellWide, RowSemanticPrompt},
    style::{StyleColor, Underline},
};
use tty_vt::{Attrs, Cell, Color, Cursor, Frame, HistoryLine, Modes, MouseMode, Size, VtEngine};

/// Tamaño de celda provisional para los protocolos que informan píxeles.
const CELL_PX: (u32, u32) = (8, 16);

/// `max_scrollback` de libghostty-vt cuenta bytes, no líneas. Medido en la fase 0:
/// unos 9 bytes por celda con texto simple; se reserva margen.
const SCROLLBACK_BYTES_PER_CELL: usize = 12;

pub struct GhosttyEngine {
    terminal: Terminal<'static, 'static>,
    state: RenderState<'static>,
    rows: RowIterator<'static>,
    cells: CellIterator<'static>,
    replies: Rc<RefCell<Vec<u8>>>,
}

impl GhosttyEngine {
    pub fn new(size: Size, scrollback: usize) -> libghostty_vt::error::Result<Self> {
        let mut terminal = Terminal::new(TerminalOptions {
            cols: size.cols.max(1),
            rows: size.rows.max(1),
            max_scrollback: scrollback.saturating_mul(usize::from(size.cols.max(1))).saturating_mul(SCROLLBACK_BYTES_PER_CELL),
        })?;
        let replies = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&replies);
        terminal.on_pty_write(move |_, data| sink.borrow_mut().extend_from_slice(data))?;
        Ok(Self {
            terminal,
            state: RenderState::new()?,
            rows: RowIterator::new()?,
            cells: CellIterator::new()?,
            replies,
        })
    }

    fn try_update(&mut self, frame: &mut Frame) -> libghostty_vt::error::Result<()> {
        let snapshot = self.state.update(&self.terminal)?;
        let (rows, cols) = (usize::from(snapshot.rows()?), usize::from(snapshot.cols()?));
        let resized = frame.rows.len() != rows || frame.rows.first().is_some_and(|r| r.cells.len() != cols);
        let full = resized || matches!(snapshot.dirty()?, Dirty::Full);
        frame.rows.resize_with(rows, Default::default);
        let mut iteration = self.rows.update(&snapshot)?;
        let mut y = 0;
        while let Some(row) = iteration.next() {
            let Some(out_row) = frame.rows.get_mut(y) else { break };
            y += 1;
            out_row.dirty = full || row.dirty()?;
            out_row.wrapped = row.raw_row()?.is_wrapped()?;
            if !out_row.dirty {
                continue;
            }
            out_row.cells.resize_with(cols, Cell::default);
            let mut cells = self.cells.update(row)?;
            let mut x = 0;
            while let Some(cell) = cells.next() {
                let Some(out) = out_row.cells.get_mut(x) else { break };
                x += 1;
                out.text.clear();
                if cell.graphemes_len()? > 0 {
                    cell.graphemes_utf8(&mut out.text)?;
                    if out.text == " " {
                        out.text.clear();
                    }
                }
                out.link = cell.raw_cell()?.has_hyperlink()?;
                out.width = match cell.raw_cell()?.wide()? {
                    CellWide::Wide => 2,
                    CellWide::SpacerTail => 0,
                    _ => 1,
                };
                let style = cell.style()?;
                out.fg = color(style.fg_color);
                out.bg = color(style.bg_color);
                out.attrs = Attrs {
                    bold: style.bold,
                    italic: style.italic,
                    underline: style.underline != Underline::None,
                    inverse: style.inverse,
                };
            }
            row.set_dirty(false)?;
        }
        let position = snapshot.cursor_viewport()?;
        frame.cursor = Cursor {
            col: position.as_ref().map_or(0, |c| c.x),
            row: position.as_ref().map_or(0, |c| c.y),
            visible: snapshot.cursor_visible()? && position.is_some(),
        };
        snapshot.set_dirty(Dirty::Clean)?;
        Ok(())
    }
}

impl GhosttyEngine {
    fn history_line(&self, y: u32, cols: u16) -> libghostty_vt::error::Result<HistoryLine> {
        let mut line = HistoryLine::default();
        let mut graphemes = ['\0'; 32];
        for x in 0..cols {
            let cell = self.terminal.grid_ref(Point::Screen(PointCoordinate { x, y }))?;
            if x == 0 {
                line.prompt = cell.row()?.semantic_prompt()? == RowSemanticPrompt::Prompt;
                line.wrapped = cell.row()?.is_wrapped()?;
            }
            let raw = cell.cell()?;
            if matches!(raw.wide()?, CellWide::SpacerTail | CellWide::SpacerHead) {
                continue;
            }
            if raw.has_text()? {
                // Un grafema más largo que el búfer se omite en la búsqueda.
                let count = cell.graphemes(&mut graphemes).unwrap_or(0);
                line.text.extend(&graphemes[..count]);
            } else {
                line.text.push(' ');
            }
        }
        line.text.truncate(line.text.trim_end().len());
        Ok(line)
    }
}

fn color(value: StyleColor) -> Color {
    match value {
        StyleColor::None => Color::Default,
        StyleColor::Palette(index) => Color::Indexed(index.0),
        StyleColor::Rgb(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
    }
}

impl VtEngine for GhosttyEngine {
    fn name(&self) -> &'static str {
        "libghostty-vt"
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.terminal.vt_write(bytes);
    }

    fn resize(&mut self, size: Size) {
        // Un error aquí solo puede venir de falta de memoria; se conserva el tamaño anterior.
        let _ = self.terminal.resize(size.cols.max(1), size.rows.max(1), CELL_PX.0, CELL_PX.1);
    }

    fn update(&mut self, frame: &mut Frame) {
        if let Err(error) = self.try_update(frame) {
            eprintln!("libghostty-vt: no se pudo actualizar la instantánea: {error}");
        }
    }

    fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.replies.borrow_mut())
    }

    fn title(&self) -> Option<String> {
        self.terminal.title().ok().filter(|t| !t.is_empty()).map(str::to_owned)
    }

    fn working_dir(&self) -> Option<String> {
        self.terminal.pwd().ok().filter(|t| !t.is_empty()).map(str::to_owned)
    }

    fn scrollback_len(&self) -> usize {
        self.terminal.scrollback_rows().unwrap_or(0)
    }

    fn modes(&self) -> Modes {
        let on = |mode| self.terminal.mode(mode).unwrap_or(false);
        Modes {
            app_cursor: on(Mode::DECCKM),
            bracketed_paste: on(Mode::BRACKETED_PASTE),
            mouse: if on(Mode::ANY_MOUSE) {
                MouseMode::Motion
            } else if on(Mode::BUTTON_MOUSE) {
                MouseMode::Drag
            } else if on(Mode::NORMAL_MOUSE) || on(Mode::X10_MOUSE) {
                MouseMode::Click
            } else {
                MouseMode::Off
            },
            sgr_mouse: on(Mode::SGR_MOUSE),
            alt_screen: on(Mode::ALT_SCREEN_SAVE) || on(Mode::ALT_SCREEN) || on(Mode::ALT_SCREEN_LEGACY),
            alt_scroll: on(Mode::ALT_SCROLL),
            focus_events: on(Mode::FOCUS_EVENT),
        }
    }

    fn scroll(&mut self, delta: isize) {
        self.terminal.scroll_viewport(ScrollViewport::Delta(delta));
    }

    fn scroll_to_bottom(&mut self) {
        self.terminal.scroll_viewport(ScrollViewport::Bottom);
    }

    fn hyperlink(&self, col: u16, row: u16) -> Option<String> {
        let cell = self.terminal.grid_ref(Point::Viewport(PointCoordinate { x: col, y: u32::from(row) })).ok()?;
        let mut buf = vec![0u8; 2048];
        let len = cell.hyperlink_uri(&mut buf).ok()?;
        buf.truncate(len);
        String::from_utf8(buf).ok().filter(|u| !u.is_empty())
    }

    fn history(&self) -> Vec<HistoryLine> {
        let total = self.terminal.total_rows().unwrap_or(0);
        let cols = self.terminal.cols().unwrap_or(0);
        (0..total)
            .map(|y| self.history_line(y as u32, cols).unwrap_or_default())
            .collect()
    }

    fn scroll_offset(&self) -> usize {
        self.terminal.scrollbar().map_or(0, |bar| {
            bar.total.saturating_sub(bar.offset.saturating_add(bar.len)) as usize
        })
    }
}
