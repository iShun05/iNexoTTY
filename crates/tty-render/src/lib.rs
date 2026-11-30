//! Render de la rejilla. Cada fila se divide en tramos anclados a su columna (los
//! caracteres anchos van solos) para que una fuente de respaldo no desplace el resto.
//! Solo se vuelven a componer las filas que cambian.

mod glyphs;
mod rects;

use glyphon::{
    Attrs, Buffer, Cache, Color as GColor, Family, FontSystem, Metrics, Resolution, Shaping,
    Style, SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap, cosmic_text::fontdb,
};
use rects::{Instance, Rects};
use std::collections::HashMap;
use tty_config::{Font, Rgb, Theme};
use tty_core::{
    agents::{Agent, Entry, Filter, Row as SideRow, State},
    layout::{PaneId, Rect},
};
use tty_vt::{Cell, Color, Frame, Row};

pub use glyphon::FontSystem as Fonts;

/// Margen interior en puntos.
pub const MARGIN: f32 = 6.0;
const LINE_FACTOR: f32 = 1.28;

/// Un panel visible y lo que se dibuja encima de su pantalla.
pub struct Pane<'a> {
    pub id: PaneId,
    /// Zona que ocupa, en píxeles.
    pub area: Rect,
    pub frame: &'a Frame,
    /// Celda seleccionada.
    pub selected: Option<&'a dyn Fn(u16, u16) -> bool>,
    /// Coincidencias de búsqueda: fila y columnas primera y última.
    pub marks: &'a [(u16, u16, u16)],
    /// Con foco se rellena el cursor; sin él solo su contorno.
    pub focused: bool,
    /// Texto que se está componiendo con el método de entrada.
    pub preedit: &'a str,
    /// Aviso en la parte baja del panel.
    pub banner: Option<&'a str>,
}

pub struct Palette<'a> {
    pub query: &'a str,
    /// Nombre y atajo.
    pub items: &'a [(&'a str, &'a str)],
    pub selected: usize,
}

pub struct TabLabel {
    pub title: String,
    pub agent: Option<Agent>,
}

/// Barra lateral de sesiones.
pub struct Sidebar<'a> {
    pub rows: &'a [SideRow],
    pub filter: Filter,
    pub query: &'a str,
    pub searching: bool,
    /// Líneas desplazadas.
    pub scroll: usize,
}

/// Todo lo que se ve en la ventana.
pub struct Scene<'a> {
    pub panes: &'a [Pane<'a>],
    /// Títulos de pestañas; vacío si solo hay una.
    pub tabs: &'a [TabLabel],
    pub active_tab: usize,
    pub palette: Option<Palette<'a>>,
    pub sidebar: Option<Sidebar<'a>>,
}

/// Texto con un mismo color, peso e inclinación.
#[derive(PartialEq, Clone, Copy)]
struct Look {
    color: Rgb,
    bold: bool,
    italic: bool,
    /// Fuente de símbolos para forzar la presentación como texto.
    symbol: Option<&'static str>,
}

/// En este macOS la fuente china que `cosmic-text` pide por defecto (PingFang) no
/// se encuentra y los ideogramas quedan vacíos; se nombra una que sí está.
fn is_han(text: &str) -> bool {
    cfg!(target_os = "macos")
        && text.chars().next().is_some_and(|c| matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'))
}

/// Fuentes de macOS con símbolos en blanco y negro.
const SYMBOL_FONTS: [&str; 4] = ["Apple Symbols", "STIX Two Math", "Zapf Dingbats", "Hiragino Sans"];

/// El texto si es exactamente un carácter.
fn single(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

/// Convierte un índice de la paleta de 256 colores.
pub fn indexed(theme: &Theme, index: u8) -> Rgb {
    match index {
        0..=15 => theme.palette[usize::from(index)],
        16..=231 => {
            let n = index - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Rgb(level(n / 36), level(n / 6 % 6), level(n % 6))
        }
        _ => {
            let v = 8 + (index - 232) * 10;
            Rgb(v, v, v)
        }
    }
}

/// Colores finales de texto y fondo; `None` en el fondo si es el del tema.
pub fn cell_colors(theme: &Theme, cell: &Cell) -> (Rgb, Option<Rgb>) {
    let resolve = |color: Color| match color {
        Color::Default => None,
        Color::Indexed(i) => Some(indexed(theme, i)),
        Color::Rgb(r, g, b) => Some(Rgb(r, g, b)),
    };
    // La negrita con un color básico usa su variante brillante.
    let fg_color = match cell.fg {
        Color::Indexed(i @ 0..=7) if cell.attrs.bold => Color::Indexed(i + 8),
        other => other,
    };
    let fg = resolve(fg_color).unwrap_or(theme.foreground);
    let bg = resolve(cell.bg);
    if cell.attrs.inverse {
        (bg.unwrap_or(theme.background), Some(fg))
    } else {
        (fg, bg)
    }
}

/// Tramo pendiente de componer: columna, ancho natural y trozos.
type Segment = (usize, bool, Vec<(String, Look)>);

/// Filas compuestas de un panel.
type Rows = Vec<Vec<(usize, Buffer)>>;

/// Texto suelto (aviso, pestaña, paleta): posición, recorte y contenido.
type Label = (f32, f32, Rect, Buffer);

pub struct GridRenderer {
    fonts: FontSystem,
    swash: SwashCache,
    viewport: Viewport,
    atlas: TextAtlas,
    text: TextRenderer,
    overlay_text: TextRenderer,
    rects: Rects,
    srgb: bool,
    font: Font,
    theme: Theme,
    scale: f32,
    /// Por panel y fila, los tramos con su columna inicial.
    panes: HashMap<PaneId, Rows>,
    cell: (f32, f32),
    stale: bool,
    /// Fuente elegida para cada símbolo ya consultado.
    symbols: HashMap<char, Option<&'static str>>,
}

impl GridRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        fonts: FontSystem,
        font: Font,
        theme: Theme,
        scale: f32,
    ) -> Self {
        let cache = Cache::new(device);
        let viewport = Viewport::new(device, &cache);
        let mut atlas = TextAtlas::new(device, queue, &cache, format);
        let text = TextRenderer::new(&mut atlas, device, wgpu::MultisampleState::default(), None);
        let overlay_text = TextRenderer::new(&mut atlas, device, wgpu::MultisampleState::default(), None);
        let mut renderer = Self {
            fonts,
            swash: SwashCache::new(),
            viewport,
            atlas,
            text,
            overlay_text,
            rects: Rects::new(device, format),
            srgb: format.is_srgb(),
            font,
            theme,
            scale,
            panes: HashMap::new(),
            cell: (1.0, 1.0),
            stale: true,
            symbols: HashMap::new(),
        };
        renderer.measure();
        renderer
    }

    /// Cambia fuente, tema o escala; obliga a componer todo de nuevo.
    pub fn configure(&mut self, font: Font, theme: Theme, scale: f32) {
        self.font = font;
        self.theme = theme;
        self.scale = scale;
        self.measure();
    }

    /// Tamaño de celda en píxeles.
    pub fn cell_size(&self) -> (f32, f32) {
        self.cell
    }

    pub fn margin(&self) -> f32 {
        (MARGIN * self.scale).round()
    }

    pub fn tab_bar_height(&self) -> f32 {
        (self.cell.1 + self.margin() * 1.5).round()
    }

    pub fn sidebar_width(&self) -> f32 {
        (self.cell.0 * 30.0 + self.margin() * 2.0).round()
    }

    pub fn sidebar_line_height(&self) -> f32 {
        (self.cell.1 * 1.25).round()
    }

    /// Índice de la pestaña bajo la coordenada horizontal.
    pub fn tab_at(x: f32, width: f32, count: usize) -> usize {
        ((x / width.max(1.0) * count as f32) as usize).min(count.saturating_sub(1))
    }

    fn font_px(&self) -> f32 {
        self.font.size * self.scale
    }

    fn metrics(&self) -> Metrics {
        Metrics::new(self.font_px(), (self.font_px() * LINE_FACTOR).round())
    }

    fn measure(&mut self) {
        let metrics = self.metrics();
        let family = self.font.family.clone();
        let mut probe = Buffer::new(&mut self.fonts, metrics);
        probe.set_text("M", &Attrs::new().family(Family::Name(&family)), Shaping::Advanced, None);
        probe.shape_until_scroll(&mut self.fonts, false);
        let width = probe
            .layout_runs()
            .next()
            .and_then(|run| run.glyphs.first().map(|g| g.w))
            .unwrap_or(self.font_px() * 0.6);
        self.cell = (width, metrics.line_height);
        self.stale = true;
        self.symbols.clear();
    }

    fn has_glyph(&mut self, family: &str, c: char) -> bool {
        let query = fontdb::Query { families: &[fontdb::Family::Name(family)], ..fontdb::Query::default() };
        let Some(id) = self.fonts.db().query(&query) else { return false };
        self.fonts
            .get_font(id, Weight::NORMAL)
            .is_some_and(|font| font.as_swash().charmap().map(c) != 0)
    }

    /// Los símbolos de ancho 1 se piden como texto (los emoji ocupan 2 celdas). Si
    /// la fuente elegida no los tiene, la sustitución automática daría el emoji en
    /// color: se busca antes una fuente de símbolos.
    fn symbol_family(&mut self, c: char) -> Option<&'static str> {
        if !('\u{2190}'..='\u{2BFF}').contains(&c) {
            return None;
        }
        if let Some(found) = self.symbols.get(&c) {
            return *found;
        }
        let family = self.font.family.clone();
        let found = if self.has_glyph(&family, c) {
            None
        } else {
            SYMBOL_FONTS.into_iter().find(|name| self.has_glyph(name, c))
        };
        self.symbols.insert(c, found);
        found
    }

    /// Compone un texto anclado, con ancho fijo por celda salvo que se pida natural.
    fn compose(&mut self, spans: &[(String, Look)], natural: bool) -> Buffer {
        let metrics = self.metrics();
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, Some(metrics.line_height));
        if !natural {
            buffer.set_monospace_width(Some(self.cell.0));
        }
        let family = &self.font.family;
        let base = Attrs::new().family(Family::Name(family));
        buffer.set_rich_text(
            spans.iter().map(|(s, look)| {
                let name = match look.symbol {
                    Some(symbol) => Family::Name(symbol),
                    None if is_han(s) => Family::Name("Hiragino Sans GB"),
                    None => Family::Name(family),
                };
                let attrs = Attrs::new()
                    .family(name)
                    .color(GColor::rgb(look.color.0, look.color.1, look.color.2))
                    .weight(if look.bold { Weight::BOLD } else { Weight::NORMAL })
                    .style(if look.italic { Style::Italic } else { Style::Normal });
                (s.as_str(), attrs)
            }),
            &base,
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    fn shape(&mut self, row: &Row) -> Vec<(usize, Buffer)> {
        let mut segments: Vec<Segment> = Vec::new();
        let mut open = false;
        for (col, cell) in row.cells.iter().enumerate().filter(|(_, c)| c.width != 0) {
            let mut look = Look { color: cell_colors(&self.theme, cell).0, bold: cell.attrs.bold, italic: cell.attrs.italic, symbol: None };
            let drawn = single(&cell.text).is_some_and(|c| glyphs::shapes(c, 8.0, 16.0, 1.0).is_some());
            let text = if cell.text.is_empty() || drawn { " " } else { &cell.text };
            // Un símbolo que la fuente elegida no tiene va solo y anclado a su celda.
            let symbol = single(text).filter(|c| !c.is_ascii() && cell.width == 1).and_then(|c| self.symbol_family(c));
            let wide = cell.width == 2;
            let alone = wide || symbol.is_some();
            if alone || !open {
                let natural = alone && !text.is_ascii();
                segments.push((col, natural, Vec::new()));
                open = !alone;
            }
            look.symbol = symbol;
            let Some((_, _, spans)) = segments.last_mut() else { continue };
            match spans.last_mut() {
                Some((s, l)) if *l == look => s.push_str(text),
                _ => spans.push((text.to_owned(), look)),
            }
        }
        // Los tramos en blanco no se componen.
        segments.retain(|(_, _, spans)| spans.iter().any(|(s, _)| !s.trim().is_empty()));
        segments.into_iter().map(|(col, natural, spans)| (col, self.compose(&spans, natural))).collect()
    }

    fn channel(&self, value: u8) -> f32 {
        let c = f32::from(value) / 255.0;
        if !self.srgb {
            c
        } else if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn rect(&self, (width, height): (u32, u32), [x, y, w, h]: [f32; 4], color: Rgb, alpha: f32) -> Instance {
        let nx = |v: f32| v / width as f32 * 2.0 - 1.0;
        let ny = |v: f32| 1.0 - v / height as f32 * 2.0;
        Instance {
            rect: [nx(x), ny(y), nx(x + w), ny(y + h)],
            color: [self.channel(color.0), self.channel(color.1), self.channel(color.2), alpha],
        }
    }

    fn label(&mut self, text: &str, color: Rgb, x: f32, y: f32, clip: Rect) -> Label {
        let look = Look { color, bold: false, italic: false, symbol: None };
        (x, y, clip, self.compose(&[(text.to_owned(), look)], false))
    }

    /// Cuadro de color con el monograma del agente.
    fn badge(&mut self, size: (u32, u32), agent: Agent, [x, y]: [f32; 2], clip: Rect, quads: &mut Vec<Instance>, labels: &mut Vec<Label>) -> f32 {
        let (cw, ch) = self.cell;
        let side = (cw * 2.0).round();
        let (r, g, b) = agent.color();
        quads.push(self.rect(size, [x, y, side, ch], Rgb(r, g, b), 1.0));
        labels.push(self.label(&agent.monogram().to_string(), Rgb(0, 0, 0), x + cw / 2.0, y, clip));
        side + cw
    }

    fn sidebar_draw(&mut self, size: (u32, u32), side: &Sidebar<'_>, quads: &mut Vec<Instance>, labels: &mut Vec<Label>) {
        const DIM: Rgb = Rgb(0x8a, 0x8a, 0x8a);
        let (cw, ch) = self.cell;
        let margin = self.margin();
        let width = self.sidebar_width();
        let line = self.sidebar_line_height();
        let height = size.1 as f32;
        let clip = Rect { x: 0.0, y: 0.0, w: width - margin, h: height };
        quads.push(self.rect(size, [0.0, 0.0, width, height], Rgb(0x0c, 0x0c, 0x0c), 1.0));
        quads.push(self.rect(size, [width - self.scale.max(1.0), 0.0, self.scale.max(1.0), height], Rgb(0x2a, 0x2a, 0x2a), 1.0));
        let mut top = -(side.scroll as f32) * line;
        for row in side.rows {
            let row_height = line * row.lines() as f32;
            let (y, text_y) = (top, top + (line - ch) / 2.0);
            top += row_height;
            if y + row_height <= 0.0 || y >= height {
                continue;
            }
            match row {
                SideRow::Filters(counts) => {
                    let each = (width - 2.0 * margin) / 3.0;
                    for (i, (filter, name)) in Filter::ALL.into_iter().zip(["Todas", "Espera", "Activas"]).enumerate() {
                        let x = margin + i as f32 * each;
                        let active = filter == side.filter;
                        if active {
                            quads.push(self.rect(size, [x, y + 2.0, each, line - 4.0], Rgb(0x26, 0x26, 0x26), 1.0));
                        }
                        let color = if active { self.theme.foreground } else { DIM };
                        let segment = Rect { x, y: 0.0, w: each, h: height };
                        labels.push(self.label(&format!("{name} {}", counts[i]), color, x + cw / 2.0, text_y, segment));
                    }
                }
                SideRow::Search => {
                    let fill = if side.searching { Rgb(0x22, 0x22, 0x22) } else { Rgb(0x16, 0x16, 0x16) };
                    quads.push(self.rect(size, [margin, y + 2.0, width - 2.0 * margin, line - 4.0], fill, 1.0));
                    let (text, color) = if side.searching {
                        (format!("{}▏", side.query), self.theme.foreground)
                    } else if side.query.is_empty() {
                        ("Buscar sesiones".to_owned(), DIM)
                    } else {
                        (side.query.to_owned(), self.theme.foreground)
                    };
                    labels.push(self.label(&text, color, margin + cw, text_y, clip));
                }
                SideRow::Project(name) => labels.push(self.label(name, DIM, margin, text_y, clip)),
                SideRow::Session(entry) => self.sidebar_entry(size, entry, y, clip, quads, labels),
                SideRow::Empty => labels.push(self.label("Sin sesiones", DIM, margin + cw, text_y, clip)),
                SideRow::NewSession => labels.push(self.label("Nueva sesión", DIM, margin, text_y, clip)),
                SideRow::Launch(agent) => {
                    let used = self.badge(size, *agent, [margin + cw, text_y], clip, quads, labels);
                    labels.push(self.label(agent.name(), self.theme.foreground, margin + cw + used, text_y, clip));
                }
            }
        }
    }

    fn sidebar_entry(&mut self, size: (u32, u32), entry: &Entry, y: f32, clip: Rect, quads: &mut Vec<Instance>, labels: &mut Vec<Label>) {
        let (cw, ch) = self.cell;
        let margin = self.margin();
        let line = self.sidebar_line_height();
        let first = y + (line - ch) / 2.0;
        if entry.focused {
            quads.push(self.rect(size, [0.0, y, self.sidebar_width() - margin / 2.0, 2.0 * line], Rgb(0x1e, 0x1e, 0x1e), 1.0));
            quads.push(self.rect(size, [0.0, y, 2.0 * self.scale, 2.0 * line], self.theme.cursor, 1.0));
        }
        let x = margin + cw;
        let used = match entry.agent {
            Some(agent) => self.badge(size, agent, [x, first], clip, quads, labels),
            None => {
                labels.push(self.label("›_", Rgb(0x8a, 0x8a, 0x8a), x, first, clip));
                3.0 * cw
            }
        };
        labels.push(self.label(&entry.title, self.theme.foreground, x + used, first, clip));
        let (status, color) = match entry.state {
            Some(State::Working) => ("Trabajando", self.theme.palette[10]),
            Some(State::Waiting) => ("Esperando", self.theme.palette[11]),
            None => ("Shell", Rgb(0x70, 0x70, 0x70)),
        };
        let text = if entry.since.is_empty() { status.to_owned() } else { format!("{status} · {}", entry.since) };
        labels.push(self.label(&text, color, x + used, first + line * 0.9, clip));
    }

    /// Fondos, subrayados, selección y cursor de un panel.
    fn pane_quads(&self, size: (u32, u32), pane: &Pane<'_>, below: &mut Vec<Instance>, above: &mut Vec<Instance>) {
        let (cw, ch) = self.cell;
        let margin = self.margin();
        let line = self.scale.max(1.0).round();
        let at = |col: usize, row: usize| (pane.area.x + margin + col as f32 * cw, pane.area.y + margin + row as f32 * ch);
        for (y, row) in pane.frame.rows.iter().enumerate() {
            for (x, cell) in row.cells.iter().enumerate() {
                let (px, py) = at(x, y);
                let (fg, bg) = cell_colors(&self.theme, cell);
                // Bordes en píxeles enteros: sin huecos ni solapes entre celdas.
                let (px, width) = (px.round(), at(x + 1, y).0.round() - px.round());
                if let Some(bg) = bg {
                    below.push(self.rect(size, [px, py, width, ch], bg, 1.0));
                }
                if cell.attrs.underline {
                    below.push(self.rect(size, [px, py + ch - 2.0 * line, width, line], fg, 1.0));
                }
                if pane.selected.is_some_and(|f| f(x as u16, y as u16)) {
                    below.push(self.rect(size, [px, py, width, ch], self.theme.selection, 0.75));
                }
                if let Some(list) = single(&cell.text).and_then(|c| glyphs::shapes(c, width, ch, line)) {
                    for s in list {
                        below.push(self.rect(size, [px + s.x, py + s.y, s.w, s.h], fg, s.alpha));
                    }
                }
            }
        }
        for &(row, first, last) in pane.marks {
            let (x0, y) = at(usize::from(first), usize::from(row));
            let x1 = at(usize::from(last) + 1, usize::from(row)).0;
            below.push(self.rect(size, [x0.round(), y, x1.round() - x0.round(), ch], Rgb(0x8a, 0x66, 0x00), 0.85));
        }
        let cursor = pane.frame.cursor;
        if cursor.visible && pane.preedit.is_empty() {
            let (cx, cy) = at(usize::from(cursor.col), usize::from(cursor.row));
            let color = self.theme.cursor;
            if pane.focused {
                above.push(self.rect(size, [cx, cy, cw, ch], color, 0.55));
            } else {
                for edge in [[cx, cy, cw, line], [cx, cy + ch - line, cw, line], [cx, cy, line, ch], [cx + cw - line, cy, line, ch]] {
                    above.push(self.rect(size, edge, color, 1.0));
                }
            }
        }
    }

    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &wgpu::TextureView,
        size: (u32, u32),
        scene: &Scene<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if std::mem::take(&mut self.stale) {
            self.panes.clear();
        }
        // Solo se guardan los paneles visibles; al volver a uno se compone de nuevo.
        self.panes.retain(|id, _| scene.panes.iter().any(|p| p.id == *id));
        for pane in scene.panes {
            let mut rows = self.panes.remove(&pane.id).unwrap_or_default();
            let fresh = rows.len() != pane.frame.rows.len();
            rows.resize_with(pane.frame.rows.len(), Vec::new);
            for (target, row) in rows.iter_mut().zip(&pane.frame.rows) {
                if row.dirty || fresh {
                    *target = self.shape(row);
                }
            }
            self.panes.insert(pane.id, rows);
        }

        let (cw, ch) = self.cell;
        let margin = self.margin();
        let (width, height) = (size.0 as f32, size.1 as f32);
        // Capas: bajo el texto, sobre el texto y ventana emergente.
        let (mut below, mut above, mut popup) = (Vec::new(), Vec::new(), Vec::new());
        let mut labels: Vec<Label> = Vec::new();
        let mut popup_labels: Vec<Label> = Vec::new();

        let split = scene.panes.len() > 1;
        for pane in scene.panes {
            let a = pane.area;
            if split {
                // Línea de separación a la izquierda y arriba; la del panel con foco destaca.
                let color = if pane.focused { self.theme.cursor } else { Rgb(0x30, 0x30, 0x30) };
                let t = self.scale.max(1.0).round();
                for edge in [[a.x - t, a.y, t, a.h], [a.x, a.y - t, a.w, t], [a.x + a.w, a.y, t, a.h], [a.x, a.y + a.h, a.w, t]] {
                    let alpha = if pane.focused { 0.8 } else { 1.0 };
                    if pane.focused {
                        above.push(self.rect(size, edge, color, alpha));
                    } else {
                        below.push(self.rect(size, edge, color, alpha));
                    }
                }
            }
            self.pane_quads(size, pane, &mut below, &mut above);
            if !pane.preedit.is_empty() {
                let x = a.x + margin + f32::from(pane.frame.cursor.col) * cw;
                let y = a.y + margin + f32::from(pane.frame.cursor.row) * ch;
                let label = self.label(pane.preedit, self.theme.foreground, x, y, a);
                let w = label.3.layout_runs().map(|r| r.line_w).fold(cw, f32::max);
                popup.push(self.rect(size, [x, y, w, ch], self.theme.selection, 1.0));
                popup_labels.push(label);
            }
            if let Some(message) = pane.banner {
                let top = (a.y + a.h - ch - margin).max(a.y);
                popup.push(self.rect(size, [a.x, top, a.w, ch + margin], Rgb(0x6b, 0x4e, 0x00), 1.0));
                popup_labels.push(self.label(message, Rgb(255, 255, 255), a.x + margin, top + margin / 2.0, a));
            }
        }

        if let Some(side) = &scene.sidebar {
            self.sidebar_draw(size, side, &mut below, &mut labels);
        }

        if scene.tabs.len() > 1 {
            let bar = self.tab_bar_height();
            let left = if scene.sidebar.is_some() { self.sidebar_width() } else { 0.0 };
            let each = (width - left) / scene.tabs.len() as f32;
            below.push(self.rect(size, [left, 0.0, width - left, bar], Rgb(0x12, 0x12, 0x12), 1.0));
            for (i, tab) in scene.tabs.iter().enumerate() {
                let x = left + i as f32 * each;
                let active = i == scene.active_tab;
                if active {
                    below.push(self.rect(size, [x, 0.0, each, bar], Rgb(0x24, 0x24, 0x24), 1.0));
                    below.push(self.rect(size, [x, bar - 2.0 * self.scale, each, 2.0 * self.scale], self.theme.cursor, 1.0));
                }
                let color = if active { self.theme.foreground } else { Rgb(0x8a, 0x8a, 0x8a) };
                let clip = Rect { x: x + margin, y: 0.0, w: (each - 2.0 * margin).max(0.0), h: bar };
                let y = (bar - ch) / 2.0;
                let number = format!("{} ", i + 1);
                labels.push(self.label(&number, color, x + margin, y, clip));
                let mut at = x + margin + cw * number.len() as f32;
                if let Some(agent) = tab.agent
                    && at + 2.0 * cw <= clip.x + clip.w
                {
                    at += self.badge(size, agent, [at, y], clip, &mut below, &mut labels);
                }
                labels.push(self.label(&tab.title, color, at, y, clip));
            }
        }

        if let Some(palette) = &scene.palette {
            let box_w = (cw * 56.0).min(width - 2.0 * margin);
            let visible = (((height * 0.7) / ch) as usize).saturating_sub(2).clamp(1, 12);
            let first = palette.selected.saturating_sub(visible - 1);
            let shown: Vec<_> = palette.items.iter().enumerate().skip(first).take(visible).collect();
            let box_h = ch * (shown.len().max(1) as f32 + 1.0) + 3.0 * margin;
            let x = ((width - box_w) / 2.0).round();
            let y = (height * 0.12).round();
            let clip = Rect { x, y, w: box_w, h: box_h };
            // Las filas y avisos que queden debajo no deben transparentarse.
            popup.clear();
            popup_labels.clear();
            popup.push(self.rect(size, [x - 1.0, y - 1.0, box_w + 2.0, box_h + 2.0], Rgb(0x44, 0x44, 0x44), 1.0));
            popup.push(self.rect(size, [x, y, box_w, box_h], Rgb(0x14, 0x14, 0x14), 1.0));
            let prompt = format!("› {}▏", palette.query);
            popup_labels.push(self.label(&prompt, self.theme.cursor, x + margin, y + margin, clip));
            if shown.is_empty() {
                popup_labels.push(self.label("Sin coincidencias", Rgb(0x8a, 0x8a, 0x8a), x + margin, y + 2.0 * margin + ch, clip));
            }
            for (line, (index, (name, shortcut))) in shown.into_iter().enumerate() {
                let row_y = y + 2.0 * margin + ch * (line as f32 + 1.0);
                if index == palette.selected {
                    popup.push(self.rect(size, [x, row_y, box_w, ch], self.theme.selection, 1.0));
                }
                popup_labels.push(self.label(name, self.theme.foreground, x + margin, row_y, clip));
                let hint_x = x + box_w - margin - cw * shortcut.chars().count() as f32;
                popup_labels.push(self.label(shortcut, Rgb(0x9a, 0x9a, 0x9a), hint_x, row_y, clip));
            }
        }

        let below_end = below.len() as u32;
        let above_end = below_end + above.len() as u32;
        let end = above_end + popup.len() as u32;
        below.extend(above);
        below.extend(popup);
        self.rects.upload(device, queue, &below);

        self.viewport.update(queue, Resolution { width: size.0, height: size.1 });
        let fg = self.theme.foreground;
        let default_color = GColor::rgb(fg.0, fg.1, fg.2);
        fn area<'b>(left: f32, top: f32, clip: Rect, buffer: &'b Buffer, default_color: GColor) -> TextArea<'b> {
            let bounds = TextBounds {
                left: clip.x as i32,
                top: clip.y as i32,
                right: (clip.x + clip.w) as i32,
                bottom: (clip.y + clip.h) as i32,
            };
            TextArea { buffer, left, top, scale: 1.0, bounds, default_color, custom_glyphs: &[] }
        }
        let panes = &self.panes;
        let mut areas = Vec::new();
        // Con la paleta abierta, el texto que quedaría encima de ella se omite.
        let hidden = scene.palette.as_ref().map(|palette| {
            let lines = palette.items.len().clamp(1, 12) as f32 + 1.0;
            let box_w = (cw * 56.0).min(width - 2.0 * margin);
            Rect { x: (width - box_w) / 2.0, y: height * 0.12, w: box_w, h: ch * lines + 3.0 * margin }
        });
        for pane in scene.panes {
            let Some(rows) = panes.get(&pane.id) else { continue };
            for (y, segments) in rows.iter().enumerate() {
                for (col, buffer) in segments {
                    let (px, py) = (pane.area.x + margin + *col as f32 * cw, pane.area.y + margin + y as f32 * ch);
                    let mut clips = vec![pane.area];
                    if let Some(cover) = hidden
                        && py + ch > cover.y
                        && py < cover.y + cover.h
                    {
                        // Se recorta a lo que queda a izquierda y derecha de la paleta.
                        let a = pane.area;
                        clips = vec![
                            Rect { w: (cover.x - a.x).clamp(0.0, a.w), ..a },
                            Rect { x: (cover.x + cover.w).max(a.x), w: (a.x + a.w - (cover.x + cover.w).max(a.x)).max(0.0), ..a },
                        ];
                    }
                    for clip in clips.into_iter().filter(|c| c.w > 0.0) {
                        areas.push(area(px, py, clip, buffer, default_color));
                    }
                }
            }
        }
        areas.extend(
            labels
                .iter()
                .filter(|(x, y, _, _)| !hidden.is_some_and(|c| *x < c.x + c.w && *y + ch > c.y && *y < c.y + c.h && *x >= c.x - cw * 30.0))
                .map(|(x, y, clip, buffer)| area(*x, *y, *clip, buffer, default_color)),
        );
        self.text.prepare(device, queue, &mut self.fonts, &mut self.atlas, &self.viewport, areas, &mut self.swash)?;
        let areas = popup_labels.iter().map(|(x, y, clip, buffer)| area(*x, *y, *clip, buffer, default_color));
        self.overlay_text.prepare(device, queue, &mut self.fonts, &mut self.atlas, &self.viewport, areas, &mut self.swash)?;

        let bg = self.theme.background;
        let clear = wgpu::Color {
            r: f64::from(self.channel(bg.0)),
            g: f64::from(self.channel(bg.1)),
            b: f64::from(self.channel(bg.2)),
            a: 1.0,
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.rects.draw(&mut pass, 0..below_end);
            self.text.render(&self.atlas, &self.viewport, &mut pass)?;
            self.rects.draw(&mut pass, below_end..above_end);
            self.rects.draw(&mut pass, above_end..end);
            self.overlay_text.render(&self.atlas, &self.viewport, &mut pass)?;
        }
        queue.submit(Some(encoder.finish()));
        self.atlas.trim();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tty_vt::Attrs as VtAttrs;

    use super::*;

    #[test]
    fn colores_de_celda() {
        let theme = Theme::default();
        let mut cell = Cell { fg: Color::Indexed(1), ..Cell::default() };
        assert_eq!(cell_colors(&theme, &cell), (theme.palette[1], None));
        cell.attrs = VtAttrs { bold: true, ..VtAttrs::default() };
        assert_eq!(cell_colors(&theme, &cell).0, theme.palette[9]);
        cell = Cell { attrs: VtAttrs { inverse: true, ..VtAttrs::default() }, ..Cell::default() };
        assert_eq!(cell_colors(&theme, &cell), (theme.background, Some(theme.foreground)));
        assert_eq!(indexed(&theme, 16), Rgb(0, 0, 0));
        assert_eq!(indexed(&theme, 231), Rgb(255, 255, 255));
        assert_eq!(indexed(&theme, 255), Rgb(238, 238, 238));
    }
}
