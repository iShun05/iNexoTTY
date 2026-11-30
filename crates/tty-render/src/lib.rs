//! Render de la rejilla. Cada fila se divide en tramos anclados a su columna (los
//! caracteres anchos van solos) para que una fuente de respaldo no desplace el resto.
//! Solo se vuelven a componer las filas que cambian.

mod rects;

use glyphon::{
    Attrs, Buffer, Cache, Color as GColor, Family, FontSystem, Metrics, Resolution, Shaping,
    Style, SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap,
};
use rects::{Instance, Rects};
use tty_config::{Font, Rgb, Theme};
use tty_vt::{Cell, Color, Frame, Row};

pub use glyphon::FontSystem as Fonts;

/// Margen interior en puntos.
pub const MARGIN: f32 = 6.0;
const LINE_FACTOR: f32 = 1.28;

/// Lo que se dibuja encima de la pantalla del programa.
#[derive(Default)]
pub struct Overlay<'a> {
    /// Celda seleccionada.
    pub selected: Option<&'a dyn Fn(u16, u16) -> bool>,
    pub focused: bool,
    /// Texto que se está componiendo con el método de entrada.
    pub preedit: &'a str,
    /// Aviso en la última fila.
    pub banner: Option<&'a str>,
}

/// Texto con un mismo color, peso e inclinación.
#[derive(PartialEq, Clone, Copy)]
struct Look {
    color: Rgb,
    bold: bool,
    italic: bool,
}

/// En este macOS la fuente china que `cosmic-text` pide por defecto (PingFang) no
/// se encuentra y los ideogramas quedan vacíos; se nombra una que sí está.
fn is_han(text: &str) -> bool {
    cfg!(target_os = "macos")
        && text.chars().next().is_some_and(|c| matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'))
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
    /// Por fila, los tramos con su columna inicial.
    rows: Vec<Vec<(usize, Buffer)>>,
    cell: (f32, f32),
    stale: bool,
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
            rows: Vec::new(),
            cell: (1.0, 1.0),
            stale: true,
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
                let name = if is_han(s) { Family::Name("Hiragino Sans GB") } else { Family::Name(family) };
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
            let look = Look { color: cell_colors(&self.theme, cell).0, bold: cell.attrs.bold, italic: cell.attrs.italic };
            let text = if cell.text.is_empty() { " " } else { &cell.text };
            let wide = cell.width == 2;
            if wide || !open {
                let natural = wide && !text.is_ascii();
                segments.push((col, natural, Vec::new()));
                open = !wide;
            }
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

    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &wgpu::TextureView,
        size: (u32, u32),
        frame: &Frame,
        overlay: &Overlay<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let fresh = std::mem::take(&mut self.stale) || self.rows.len() != frame.rows.len();
        self.rows.resize_with(frame.rows.len(), Vec::new);
        for (i, row) in frame.rows.iter().enumerate() {
            if row.dirty || fresh {
                self.rows[i] = self.shape(row);
            }
        }
        let (cw, ch) = self.cell;
        let margin = self.margin();
        let line = (self.scale).max(1.0).round();
        let at = |col: usize, row: usize| (margin + col as f32 * cw, margin + row as f32 * ch);

        // Debajo del texto: fondos, subrayados y selección.
        let mut quads = Vec::new();
        for (y, row) in frame.rows.iter().enumerate() {
            for (x, cell) in row.cells.iter().enumerate() {
                let (px, py) = at(x, y);
                let (fg, bg) = cell_colors(&self.theme, cell);
                // Bordes en píxeles enteros: sin huecos ni solapes entre celdas.
                let (px, width) = (px.round(), at(x + 1, y).0.round() - px.round());
                if let Some(bg) = bg {
                    quads.push(self.rect(size, [px, py, width, ch], bg, 1.0));
                }
                if cell.attrs.underline {
                    quads.push(self.rect(size, [px, py + ch - 2.0 * line, width, line], fg, 1.0));
                }
                if overlay.selected.is_some_and(|f| f(x as u16, y as u16)) {
                    quads.push(self.rect(size, [px, py, width, ch], self.theme.selection, 0.75));
                }
            }
        }
        let below = quads.len() as u32;

        // Encima: cursor, composición y aviso.
        let cursor = frame.cursor;
        let (cx, cy) = at(usize::from(cursor.col), usize::from(cursor.row));
        if cursor.visible && overlay.preedit.is_empty() {
            let color = self.theme.cursor;
            if overlay.focused {
                quads.push(self.rect(size, [cx, cy, cw, ch], color, 0.55));
            } else {
                // Sin foco, solo el contorno.
                for (x, y, w, h) in [(cx, cy, cw, line), (cx, cy + ch - line, cw, line), (cx, cy, line, ch), (cx + cw - line, cy, line, ch)] {
                    quads.push(self.rect(size, [x, y, w, h], color, 1.0));
                }
            }
        }
        let cursor_end = quads.len() as u32;

        let mut extras: Vec<(f32, f32, Buffer)> = Vec::new();
        if !overlay.preedit.is_empty() {
            let look = Look { color: self.theme.foreground, bold: false, italic: false };
            let buffer = self.compose(&[(overlay.preedit.to_owned(), look)], true);
            let width = buffer.layout_runs().map(|r| r.line_w).fold(cw, f32::max);
            quads.push(self.rect(size, [cx, cy, width, ch], self.theme.selection, 1.0));
            extras.push((cx, cy, buffer));
        }
        if let Some(message) = overlay.banner {
            let top = (size.1 as f32 - ch - margin).max(0.0);
            quads.push(self.rect(size, [0.0, top, size.0 as f32, ch + margin], Rgb(0x6b, 0x4e, 0x00), 1.0));
            let look = Look { color: Rgb(255, 255, 255), bold: false, italic: false };
            extras.push((margin, top + margin / 2.0, self.compose(&[(message.to_owned(), look)], true)));
        }
        self.rects.upload(device, queue, &quads);

        self.viewport.update(queue, Resolution { width: size.0, height: size.1 });
        let bounds = TextBounds { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
        let fg = self.theme.foreground;
        let default_color = GColor::rgb(fg.0, fg.1, fg.2);
        let area = move |left: f32, top: f32, buffer| TextArea { buffer, left, top, scale: 1.0, bounds, default_color, custom_glyphs: &[] };
        let areas = self.rows.iter().enumerate().flat_map(|(y, segments)| {
            segments.iter().map(move |(col, buffer)| {
                let (px, py) = (margin + *col as f32 * cw, margin + y as f32 * ch);
                area(px, py, buffer)
            })
        });
        self.text.prepare(device, queue, &mut self.fonts, &mut self.atlas, &self.viewport, areas, &mut self.swash)?;
        let areas = extras.iter().map(|(x, y, buffer)| area(*x, *y, buffer));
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
            self.rects.draw(&mut pass, 0..below);
            self.text.render(&self.atlas, &self.viewport, &mut pass)?;
            self.rects.draw(&mut pass, below..cursor_end);
            self.rects.draw(&mut pass, cursor_end..quads.len() as u32);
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
