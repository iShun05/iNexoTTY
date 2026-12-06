//! Render de la rejilla. Cada fila se divide en tramos anclados a su columna (los
//! caracteres anchos van solos) para que una fuente de respaldo no desplace el resto.
//! Solo se vuelven a componer las filas que cambian, y un texto ya compuesto se
//! reutiliza aunque se desplace. La interfaz está en `ui`.

mod glyphs;
mod panels;
mod shapes;
mod ui;
mod voice;

use std::{collections::HashMap, rc::Rc, time::{Duration, Instant}};

use glyphon::{
    Attrs, Buffer, Cache, Color as GColor, Family, FontSystem, Metrics, Resolution, Shaping,
    Style, SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap,
    cosmic_text::fontdb,
};
use shapes::{Instance, Shapes};
use tty_config::{Font, Rgb, Theme};
use tty_core::{
    chrome::Layout,
    layout::{PaneId, Rect},
    motion::Tween,
};
use tty_vt::{Cell, Color, Frame, Row};

pub use panels::{Bar, Chart, Dashboard, MenuRow, MenuView, Tone, UsageView, menu_geometry};
pub use ui::{Hover, Palette, SideView, TabLabel};
pub use voice::{VoiceView, voice_fits, voice_geometry};
pub use glyphon::FontSystem as Fonts;

/// Margen interior de la terminal, en puntos.
pub const MARGIN: f32 = 15.0;
/// Radio de la superficie de trabajo.
const SURFACE_RADIUS: f32 = 12.0;
const CURSOR_GLIDE: Duration = Duration::from_millis(70);
/// Fuente del sistema para la interfaz.
const UI_FONT: &str = ".SF NS";
/// Textos de interfaz compuestos que se conservan.
const UI_CACHE: usize = 600;
const LINE_FACTOR: f32 = 1.28;
/// Tramos compuestos que se guardan antes de retirar los que no están a la vista.
const SHAPED_CACHE: usize = 2048;

/// Compone una vez con las fuentes que se verán al abrir, para que leerlas del
/// disco no retrase el primer fotograma. Pensado para un hilo de arranque.
pub fn warm_fonts(fonts: &mut FontSystem, family: &str) {
    let metrics = Metrics::new(26.0, 33.0);
    for (name, weight) in [(family, Weight::NORMAL), (family, Weight::BOLD), (UI_FONT, Weight::NORMAL), (UI_FONT, Weight::SEMIBOLD)] {
        let mut buffer = Buffer::new(fonts, metrics);
        let attrs = Attrs::new().family(Family::Name(name)).weight(weight);
        buffer.set_text("M iNexoTTY 0123 áñ $", &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(fonts, false);
    }
}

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
    /// Enlace señalado: fila y columnas primera y última.
    pub link: &'a [(u16, u16, u16)],
    /// Posición en el historial: inicio y tamaño del tramo visible, de 0 a 1.
    pub scroll: Option<(f32, f32)>,
}

/// Todo lo que se ve en la ventana.
pub struct Scene<'a> {
    /// Geometría de la interfaz, ya con la animación aplicada.
    pub layout: &'a Layout,
    pub panes: &'a [Pane<'a>],
    pub tabs: &'a [TabLabel],
    pub active_tab: usize,
    /// Píldora de la pestaña activa, quizá a medio camino.
    pub highlight: Rect,
    pub hover: Hover,
    pub sidebar: SideView<'a>,
    pub palette: Option<Palette<'a>>,
    /// Panel de consumo con gráficos; sustituye a la paleta mientras está abierto.
    pub usage: Option<UsageView<'a>>,
    /// Ajustes de una terminal.
    pub menu: Option<MenuView<'a>>,
    /// Botón del micrófono, asomado en la esquina inferior derecha.
    pub voice: Option<VoiceView<'a>>,
    /// Velo sobre el contenido al cambiar de pestaña (1 opaco, 0 nada).
    pub fade: f32,
}

/// Texto ya compuesto y su tamaño.
pub(crate) struct Text {
    buffer: Buffer,
    pub width: f32,
    height: f32,
}

/// Texto colocado y recortado.
pub(crate) struct Label {
    text: Rc<Text>,
    x: f32,
    y: f32,
    clip: Rect,
}

impl Label {
    /// Alineado a la izquierda y centrado en vertical dentro de `row`.
    pub(crate) fn left(text: Rc<Text>, x: f32, row: Rect, clip: Rect) -> Self {
        let y = (row.y + (row.h - text.height) / 2.0).round();
        Self { text, x: x.round(), y, clip }
    }

    pub(crate) fn centered(text: Rc<Text>, area: Rect, clip: Rect) -> Self {
        let x = area.x + (area.w - text.width) / 2.0;
        Self::left(text, x, area, clip)
    }

    /// En la posición exacta, sin centrar.
    fn at(text: Rc<Text>, x: f32, y: f32, clip: Rect) -> Self {
        Self { text, x, y, clip }
    }
}

/// Formas y textos de una capa.
#[derive(Default)]
pub(crate) struct Layer {
    pub shapes: Vec<Instance>,
    pub labels: Vec<Label>,
}

/// Intersección de dos rectángulos.
fn intersect(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Rect { x, y, w: ((a.x + a.w).min(b.x + b.w) - x).max(0.0), h: ((a.y + a.h).min(b.y + b.h) - y).max(0.0) }
}

/// Texto con un mismo color, peso e inclinación.
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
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

/// Área de uso privado, donde viven los iconos de las fuentes Nerd Font (fastfetch, starship…).
/// Cada fuente de reserva les da un ancho distinto: si fluyen con el texto, lo desplazan.
fn is_private_use(c: char) -> bool {
    matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{ffffd}' | '\u{100000}'..='\u{10fffd}')
}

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

/// Lo que determina cómo queda compuesto un tramo (la columna no influye).
type ShapeKey = (bool, Vec<(String, Look)>);

/// Filas compuestas de un panel.
type Rows = Vec<Vec<(usize, Rc<Buffer>)>>;

pub struct GridRenderer {
    fonts: FontSystem,
    swash: SwashCache,
    viewport: Viewport,
    atlas: TextAtlas,
    text: TextRenderer,
    overlay_text: TextRenderer,
    shapes: Shapes,
    srgb: bool,
    font: Font,
    theme: Theme,
    scale: f32,
    /// Por panel y fila, los tramos con su columna inicial.
    panes: HashMap<PaneId, Rows>,
    /// Tramos ya compuestos: al desplazarse la salida casi todos se repiten.
    shaped: HashMap<ShapeKey, Rc<Buffer>>,
    cell: (f32, f32),
    stale: bool,
    animations: bool,
    opacity: f32,
    /// Posición animada del cursor de cada panel, relativa a su rejilla.
    cursors: HashMap<PaneId, (Tween, Tween)>,
    ui_cache: HashMap<(String, u32, bool, Rgb, u32), Rc<Text>>,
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
            shapes: Shapes::new(device, format),
            srgb: format.is_srgb(),
            font,
            theme,
            scale,
            panes: HashMap::new(),
            shaped: HashMap::new(),
            cell: (1.0, 1.0),
            stale: true,
            symbols: HashMap::new(),
            animations: true,
            opacity: 1.0,
            cursors: HashMap::new(),
            ui_cache: HashMap::new(),
        };
        renderer.measure();
        renderer
    }

    /// Opacidad del marco y de la superficie; el texto y las celdas con color no cambian.
    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = opacity.clamp(0.0, 1.0);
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

    /// Sin animaciones el cursor salta directamente.
    pub fn set_animations(&mut self, animations: bool) {
        self.animations = animations;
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
        self.ui_cache.clear();
        self.cursors.clear();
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

    fn shape(&mut self, row: &Row) -> Vec<(usize, Rc<Buffer>)> {
        let mut segments: Vec<Segment> = Vec::new();
        let mut open = false;
        for (col, cell) in row.cells.iter().enumerate().filter(|(_, c)| c.width != 0) {
            let mut look = Look { color: cell_colors(&self.theme, cell).0, bold: cell.attrs.bold, italic: cell.attrs.italic, symbol: None };
            let drawn = single(&cell.text).is_some_and(|c| glyphs::shapes(c, 8.0, 16.0, 1.0).is_some());
            let text = if cell.text.is_empty() || drawn { " " } else { &cell.text };
            // Un símbolo que la fuente elegida no tiene va solo y anclado a su celda.
            let symbol = single(text).filter(|c| !c.is_ascii() && cell.width == 1).and_then(|c| self.symbol_family(c));
            let wide = cell.width == 2;
            // Un icono va solo y anclado a su celda, así el texto que sigue conserva su columna.
            let icon = single(text).is_some_and(is_private_use);
            let alone = wide || symbol.is_some() || icon;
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
        // Los espacios finales no se ven: sin ellos se compone menos y se repite más.
        for (_, _, spans) in &mut segments {
            while let Some((text, _)) = spans.last_mut() {
                text.truncate(text.trim_end_matches(' ').len());
                if !text.is_empty() {
                    break;
                }
                spans.pop();
            }
        }
        // Los tramos en blanco no se componen.
        segments.retain(|(_, _, spans)| spans.iter().any(|(s, _)| !s.trim().is_empty()));
        segments.into_iter().map(|(col, natural, spans)| (col, self.reuse((natural, spans)))).collect()
    }

    /// El tramo ya compuesto o, la primera vez, recién compuesto.
    fn reuse(&mut self, key: ShapeKey) -> Rc<Buffer> {
        if let Some(found) = self.shaped.get(&key) {
            return Rc::clone(found);
        }
        let buffer = Rc::new(self.compose(&key.1, key.0));
        self.shaped.insert(key, Rc::clone(&buffer));
        buffer
    }

    /// Textos de la terminal compuestos que se conservan.
    pub fn shaped_len(&self) -> usize {
        self.shaped.len()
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

    fn rgba(&self, color: Rgb, alpha: f32) -> [f32; 4] {
        [self.channel(color.0), self.channel(color.1), self.channel(color.2), alpha]
    }

    /// Rectángulo relleno; con radio 0 sus bordes quedan nítidos.
    pub(crate) fn fill(&self, r: Rect, color: Rgb, alpha: f32, radius: f32) -> Instance {
        Instance { rect: [r.x, r.y, r.w, r.h], color: self.rgba(color, alpha), border: [0.0; 4], style: [radius, 0.0, 0.0, 0.0] }
    }

    /// Opacidad percibida: la GPU mezcla en espacio lineal, donde un velo claro
    /// sobre fondo oscuro se vería mucho más fuerte que lo indicado.
    pub(crate) fn veil(&self, alpha: f32) -> f32 {
        if self.srgb { alpha.clamp(0.0, 1.0).powf(2.2) } else { alpha }
    }

    /// Velo del color indicado con la opacidad tal como se percibe.
    pub(crate) fn tint(&self, r: Rect, color: Rgb, alpha: f32, radius: f32) -> Instance {
        self.fill(r, color, self.veil(alpha), radius)
    }

    /// Solo el contorno.
    pub(crate) fn ring(&self, r: Rect, color: Rgb, stroke: f32, radius: f32) -> Instance {
        Instance { rect: [r.x, r.y, r.w, r.h], color: self.rgba(color, 0.0), border: self.rgba(color, 1.0), style: [radius, stroke, 0.0, 0.0] }
    }

    pub(crate) fn panel(&self, r: Rect, color: Rgb, alpha: f32, radius: f32, edge: Rgb, edge_alpha: f32) -> Instance {
        let stroke = self.scale.max(1.0).round() / 2.0;
        Instance { rect: [r.x, r.y, r.w, r.h], color: self.rgba(color, alpha), border: self.rgba(edge, self.veil(edge_alpha)), style: [radius, stroke.max(1.0), 0.0, 0.0] }
    }

    pub(crate) fn shadow(&self, r: Rect, alpha: f32, radius: f32, spread: f32) -> Instance {
        Instance { rect: [r.x, r.y, r.w, r.h], color: [0.0, 0.0, 0.0, alpha], border: [0.0; 4], style: [radius, 0.0, spread, 0.0] }
    }

    /// Velo negro.
    pub(crate) fn shadow_fill(&self, r: Rect, alpha: f32) -> Instance {
        self.fill(r, Rgb(0, 0, 0), alpha, 0.0)
    }

    /// Texto de interfaz en una línea, recortado con «…» si no cabe.
    pub(crate) fn ui_text(&mut self, text: &str, points: f32, strong: bool, color: Rgb, max_width: f32) -> Rc<Text> {
        let px = (points * self.scale * 4.0).round() / 4.0;
        let max = max_width.max(0.0) as u32;
        let key = (text.to_owned(), px.to_bits(), strong, color, max);
        if let Some(found) = self.ui_cache.get(&key) {
            return Rc::clone(found);
        }
        let metrics = Metrics::new(px, (px * 1.3).round());
        let attrs = Attrs::new()
            .family(Family::Name(UI_FONT))
            .weight(if strong { Weight::SEMIBOLD } else { Weight::NORMAL })
            .color(GColor::rgb(color.0, color.1, color.2));
        let shape = |fonts: &mut FontSystem, value: &str| {
            let mut buffer = Buffer::new(fonts, metrics);
            buffer.set_wrap(Wrap::None);
            buffer.set_size(None, Some(metrics.line_height));
            buffer.set_text(value, &attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            let width = buffer.layout_runs().map(|r| r.line_w).fold(0.0, f32::max);
            Text { buffer, width, height: metrics.line_height }
        };
        let mut result = shape(&mut self.fonts, text);
        if result.width > max_width {
            // Búsqueda del prefijo más largo que cabe junto a los puntos.
            let chars: Vec<char> = text.chars().collect();
            let (mut low, mut high) = (0, chars.len());
            while low < high {
                let middle = (low + high).div_ceil(2);
                let candidate: String = chars[..middle].iter().chain(['…'].iter()).collect();
                if shape(&mut self.fonts, &candidate).width <= max_width {
                    low = middle;
                } else {
                    high = middle - 1;
                }
            }
            let candidate: String = chars[..low].iter().chain(['…'].iter()).collect();
            result = shape(&mut self.fonts, &candidate);
        }
        if self.ui_cache.len() >= UI_CACHE {
            self.ui_cache.clear();
        }
        let result = Rc::new(result);
        self.ui_cache.insert(key, Rc::clone(&result));
        result
    }

    /// Fondos, subrayados, selección y cursor de un panel. Devuelve si el cursor se mueve.
    fn pane_shapes(&mut self, pane: &Pane<'_>, clip: Rect, below: &mut Vec<Instance>, above: &mut Vec<Instance>) -> bool {
        let (cw, ch) = self.cell;
        let margin = self.margin();
        let line = self.scale.max(1.0).round();
        let at = |col: usize, row: usize| (pane.area.x + margin + col as f32 * cw, pane.area.y + margin + row as f32 * ch);
        let inside = |r: Rect| intersect(r, clip);
        for (y, row) in pane.frame.rows.iter().enumerate() {
            for (x, cell) in row.cells.iter().enumerate() {
                let (px, py) = at(x, y);
                let (fg, bg) = cell_colors(&self.theme, cell);
                // Bordes en píxeles enteros: sin huecos ni solapes entre celdas.
                let (px, py) = (px.round(), py.round());
                let width = at(x + 1, y).0.round() - px;
                let height = at(x, y + 1).1.round() - py;
                let full = Rect { x: px, y: py, w: width, h: height };
                if px >= clip.x + clip.w {
                    continue;
                }
                if let Some(bg) = bg {
                    below.push(self.fill(inside(full), bg, 1.0, 0.0));
                }
                if cell.attrs.underline {
                    below.push(self.fill(inside(Rect { y: py + height - 2.0 * line, h: line, ..full }), fg, 1.0, 0.0));
                }
                if pane.selected.is_some_and(|f| f(x as u16, y as u16)) {
                    below.push(self.fill(inside(full), self.theme.selection, 0.75, 0.0));
                }
                if let Some(list) = single(&cell.text).and_then(|c| glyphs::shapes(c, width, height, line)) {
                    for s in list {
                        below.push(self.fill(inside(Rect { x: px + s.x, y: py + s.y, w: s.w, h: s.h }), fg, s.alpha, 0.0));
                    }
                }
            }
        }
        for &(row, first, last) in pane.marks {
            let (x0, y) = at(usize::from(first), usize::from(row));
            let x1 = at(usize::from(last) + 1, usize::from(row)).0;
            let mark = Rect { x: x0.round(), y: y.round(), w: x1.round() - x0.round(), h: ch };
            below.push(self.fill(inside(mark), Rgb(0xb0, 0x82, 0x1c), 0.65, self.scale * 3.0));
        }
        for &(row, first, last) in pane.link {
            let (x0, y) = at(usize::from(first), usize::from(row));
            let x1 = at(usize::from(last) + 1, usize::from(row)).0;
            let under = Rect { x: x0.round(), y: (y + ch - 2.0 * line).round(), w: x1.round() - x0.round(), h: line };
            above.push(self.fill(inside(under), self.theme.cursor, 1.0, 0.0));
        }
        if let Some(thumb) = pane.scroll.map(|s| self.scroll_thumb(pane.area, s)) {
            above.push(self.fill(inside(thumb), self.theme.foreground, 0.32, thumb.w / 2.0));
        }
        let cursor = pane.frame.cursor;
        if !cursor.visible || !pane.preedit.is_empty() {
            self.cursors.remove(&pane.id);
            return false;
        }
        // La posición se anima relativa a la rejilla: así no se mueve con el panel.
        let target = (f32::from(cursor.col) * cw, f32::from(cursor.row) * ch);
        let now = Instant::now();
        let tween = self.cursors.entry(pane.id).or_insert((Tween::still(target.0), Tween::still(target.1)));
        if self.animations {
            tween.0.go(target.0, CURSOR_GLIDE, now);
            tween.1.go(target.1, CURSOR_GLIDE, now);
        } else {
            *tween = (Tween::still(target.0), Tween::still(target.1));
        }
        let moving = tween.0.running(now) || tween.1.running(now);
        let rect = Rect { x: pane.area.x + margin + tween.0.value(now), y: pane.area.y + margin + tween.1.value(now), w: cw, h: ch };
        let color = self.theme.cursor;
        let radius = self.scale * 2.0;
        if clip.contains(rect.x, rect.y) {
            above.push(if pane.focused {
                self.fill(rect, color, 0.6, radius)
            } else {
                self.ring(rect, color, line, radius)
            });
        }
        moving
    }

    /// Indicador de desplazamiento en el borde derecho; también sirve para arrastrarlo.
    pub fn scroll_thumb(&self, area: Rect, (start, size): (f32, f32)) -> Rect {
        let pad = (3.0 * self.scale).round();
        let track = (area.h - 2.0 * pad).max(1.0);
        let h = (track * size).max(24.0 * self.scale).min(track).round();
        let travel = if size < 1.0 { (start / (1.0 - size)).clamp(0.0, 1.0) } else { 0.0 };
        let w = (4.0 * self.scale).round();
        Rect { x: area.x + area.w - w - pad, y: (area.y + pad + (track - h) * travel).round(), w, h }
    }

    /// Dibuja la escena. Devuelve `true` si queda alguna animación propia en curso.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &wgpu::TextureView,
        size: (u32, u32),
        scene: &Scene<'_>,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        if std::mem::take(&mut self.stale) {
            self.panes.clear();
            self.shaped.clear();
        }
        // Solo se guardan los paneles visibles; al volver a uno se compone de nuevo.
        self.panes.retain(|id, _| scene.panes.iter().any(|p| p.id == *id));
        self.cursors.retain(|id, _| scene.panes.iter().any(|p| p.id == *id));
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
        // Al llenarse se quedan solo los que usa alguna fila visible.
        if self.shaped.len() > SHAPED_CACHE {
            self.shaped.retain(|_, buffer| Rc::strong_count(buffer) > 1);
        }

        let (cw, ch) = self.cell;
        let margin = self.margin();
        let scale = self.scale;
        let window = Rect { x: 0.0, y: 0.0, w: size.0 as f32, h: size.1 as f32 };
        let tokens = self.tokens();
        let layout = scene.layout;
        let content = layout.content;
        // Capas: base, sobre el texto de la terminal y flotante.
        let (mut base, mut middle, mut top) = (Layer::default(), Layer::default(), Layer::default());
        let mut moving = false;

        self.draw_sidebar(layout, &scene.sidebar, &scene.hover, &mut base);
        self.draw_titlebar(layout, scene.tabs, scene.active_tab, scene.highlight, &scene.hover, &mut base);
        let radius = (SURFACE_RADIUS * scale).round();
        base.shapes.push(self.panel(content, tokens.surface, self.opacity, radius, tokens.ink, 0.07));

        let split = scene.panes.len() > 1;
        for pane in scene.panes {
            let clip = intersect(pane.area, content);
            moving |= self.pane_shapes(pane, clip, &mut base.shapes, &mut middle.shapes);
            if split {
                // Una sola línea fina separa paneles; el que no tiene foco se atenúa.
                let line = scale.max(1.0).round();
                let a = pane.area;
                if a.x > content.x + 1.0 {
                    middle.shapes.push(self.tint(Rect { x: a.x - line, y: a.y, w: line, h: a.h }, tokens.ink, 0.12, 0.0));
                }
                if a.y > content.y + 1.0 {
                    middle.shapes.push(self.tint(Rect { x: a.x, y: a.y - line, w: a.w, h: line }, tokens.ink, 0.12, 0.0));
                }
                if !pane.focused {
                    middle.shapes.push(self.shadow_fill(Rect { x: clip.x + 1.0, y: clip.y + 1.0, w: clip.w - 2.0, h: clip.h - 2.0 }, 0.28));
                } else {
                    // Marca corta y centrada sobre el panel con foco.
                    let w = (36.0 * scale).min(a.w / 3.0);
                    let bar = Rect { x: (a.x + (a.w - w) / 2.0).round(), y: a.y + (3.0 * scale).round(), w, h: (2.5 * scale).round() };
                    middle.shapes.push(self.fill(intersect(bar, content), tokens.accent, 0.85, bar.h / 2.0));
                }
            }
            if !pane.preedit.is_empty() {
                let x = pane.area.x + margin + f32::from(pane.frame.cursor.col) * cw;
                let y = pane.area.y + margin + f32::from(pane.frame.cursor.row) * ch;
                let look = Look { color: self.theme.foreground, bold: false, italic: false, symbol: None };
                let buffer = self.compose(&[(pane.preedit.to_owned(), look)], true);
                let width = buffer.layout_runs().map(|r| r.line_w).fold(cw, f32::max);
                top.shapes.push(self.fill(Rect { x, y, w: width, h: ch }, self.theme.selection, 1.0, 3.0 * scale));
                top.labels.push(Label::at(Rc::new(Text { buffer, width, height: ch }), x, y, clip));
            }
            if let Some(message) = pane.banner {
                self.draw_banner(clip, message, &mut top);
            }
        }
        if scene.fade > 0.001 {
            let inner = Rect { x: content.x + 1.0, y: content.y + 1.0, w: content.w - 2.0, h: content.h - 2.0 };
            middle.shapes.push(self.fill(inner, tokens.surface, scene.fade.min(1.0), radius));
        }
        if let Some(voice) = &scene.voice {
            self.draw_voice(content, voice, &mut top);
        }
        if let Some(palette) = &scene.palette {
            // Los avisos quedan detrás del velo de la paleta.
            top = Layer::default();
            self.draw_palette(window, palette, &mut top);
        }
        if let Some(usage) = &scene.usage {
            top = Layer::default();
            self.draw_usage(window, usage, &mut top);
        }
        if let Some(menu) = &scene.menu {
            top = Layer::default();
            self.draw_menu(window, menu, &mut top);
        }

        let base_end = base.shapes.len() as u32;
        let middle_end = base_end + middle.shapes.len() as u32;
        let end = middle_end + top.shapes.len() as u32;
        let mut shapes = base.shapes;
        shapes.append(&mut middle.shapes);
        shapes.append(&mut top.shapes);
        self.shapes.upload(device, queue, &shapes, size);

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
        for pane in scene.panes {
            let Some(rows) = panes.get(&pane.id) else { continue };
            let clip = intersect(pane.area, content);
            for (y, segments) in rows.iter().enumerate() {
                for (col, buffer) in segments {
                    let (px, py) = (pane.area.x + margin + *col as f32 * cw, pane.area.y + margin + y as f32 * ch);
                    areas.push(area(px, py, clip, buffer, default_color));
                }
            }
        }
        areas.extend(base.labels.iter().map(|l| area(l.x, l.y, l.clip, &l.text.buffer, default_color)));
        self.text.prepare(device, queue, &mut self.fonts, &mut self.atlas, &self.viewport, areas, &mut self.swash)?;
        let areas = top.labels.iter().map(|l| area(l.x, l.y, l.clip, &l.text.buffer, default_color));
        self.overlay_text.prepare(device, queue, &mut self.fonts, &mut self.atlas, &self.viewport, areas, &mut self.swash)?;

        let clear = wgpu::Color {
            r: f64::from(self.channel(tokens.chrome.0)),
            g: f64::from(self.channel(tokens.chrome.1)),
            b: f64::from(self.channel(tokens.chrome.2)),
            a: f64::from(self.opacity),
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
            self.shapes.draw(&mut pass, 0..base_end);
            self.text.render(&self.atlas, &self.viewport, &mut pass)?;
            self.shapes.draw(&mut pass, base_end..middle_end);
            self.shapes.draw(&mut pass, middle_end..end);
            self.overlay_text.render(&self.atlas, &self.viewport, &mut pass)?;
        }
        queue.submit(Some(encoder.finish()));
        self.atlas.trim();
        Ok(moving)
    }
}

#[cfg(test)]
mod tests {
    use tty_vt::Attrs as VtAttrs;

    use super::*;

    #[test]
    fn los_iconos_de_uso_privado_se_anclan_a_su_celda() {
        for icon in ['\u{e0b0}', '\u{f179}', '\u{f8ff}', '\u{f0493}'] {
            assert!(is_private_use(icon), "{icon:?}");
        }
        for text in ['a', 'ñ', '│', '→', '😀', '\u{e000}'] {
            assert_eq!(is_private_use(text), text == '\u{e000}', "{text:?}");
        }
    }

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
