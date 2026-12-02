//! Interfaz alrededor de la terminal según `DESIGN.md`: barra de título con
//! pestañas, barra lateral, paleta y avisos.

use tty_config::Rgb;
use tty_core::{
    agents::{Agent, Entry, Filter, MeterRow, SideAction, State},
    chrome::{Hit, Item, Kind, Layout},
    layout::Rect,
};

use crate::{GridRenderer, Label, Layer};

/// Pestaña tal como se muestra.
pub struct TabLabel {
    pub title: String,
    pub agent: Option<Agent>,
    /// Algún panel de la pestaña pide atención.
    pub attention: bool,
}

pub struct SideView<'a> {
    pub filter: Filter,
    pub query: &'a str,
    pub searching: bool,
    /// Fase (0 a 1) del latido de los agentes que trabajan.
    pub pulse: f32,
}

pub struct Palette<'a> {
    pub query: &'a str,
    /// Nombre y atajo.
    pub items: &'a [(&'a str, &'a str)],
    pub selected: usize,
    pub read_only: bool,
    /// Avance de la entrada, de 0 a 1.
    pub progress: f32,
}

/// Qué está bajo el puntero y qué resaltado se está desvaneciendo.
#[derive(Clone, Copy, Default)]
pub struct Hover {
    pub on: Option<Hit>,
    pub leaving: Option<(Hit, f32)>,
}

impl Hover {
    /// Intensidad del resaltado: entra al instante y sale gradualmente.
    fn amount(&self, hit: Hit) -> f32 {
        if self.on == Some(hit) {
            1.0
        } else {
            self.leaving.filter(|(h, _)| *h == hit).map_or(0.0, |(_, a)| a)
        }
    }
}

/// Colores derivados del tema.
pub(crate) struct Tokens {
    pub chrome: Rgb,
    pub surface: Rgb,
    pub text: Rgb,
    pub secondary: Rgb,
    pub tertiary: Rgb,
    pub faint: Rgb,
    pub ink: Rgb,
    pub accent: Rgb,
}

/// `amount` de `over` sobre `under`.
pub(crate) fn mix(under: Rgb, over: Rgb, amount: f32) -> Rgb {
    let channel = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * amount).round() as u8;
    Rgb(channel(under.0, over.0), channel(under.1, over.1), channel(under.2, over.2))
}

pub(crate) const AMBER: Rgb = Rgb(0xf2, 0xc2, 0x65);
pub(crate) const GREEN: Rgb = Rgb(0x5f, 0xd7, 0xa0);
pub(crate) const BLUE: Rgb = Rgb(0x7a, 0xa2, 0xf7);
pub(crate) const RED: Rgb = Rgb(0xf0, 0x71, 0x78);

impl GridRenderer {
    pub(crate) fn tokens(&self) -> Tokens {
        let (fg, bg) = (self.theme.foreground, self.theme.background);
        let chrome = mix(bg, fg, 0.05);
        Tokens {
            chrome,
            surface: bg,
            text: mix(chrome, fg, 0.94),
            secondary: mix(chrome, fg, 0.74),
            tertiary: mix(chrome, fg, 0.54),
            faint: mix(chrome, fg, 0.44),
            ink: fg,
            accent: self.theme.cursor,
        }
    }

    pub(crate) fn pt(&self, points: f32) -> f32 {
        (points * self.scale).round()
    }

    /// Insignia del agente: monograma sobre un velo de su color.
    fn badge(&mut self, agent: Option<Agent>, area: Rect, size: f32, clip: Rect, layer: &mut Layer) {
        let t = self.tokens();
        let (color, letter) = match agent {
            Some(a) => {
                let (r, g, b) = a.color();
                (Rgb(r, g, b), a.monogram().to_string())
            }
            None => (t.tertiary, "›".to_owned()),
        };
        let radius = self.pt(6.0).min(area.h / 3.0);
        layer.shapes.push(self.tint(area, color, 0.20, radius));
        let label = self.ui_text(&letter, size, true, color, area.w);
        layer.labels.push(Label::centered(label, area, clip));
    }

    fn highlight(&mut self, rect: Rect, base: f32, hover: f32, radius: f32, layer: &mut Layer) {
        let t = self.tokens();
        let alpha = base + hover * 0.06;
        if alpha > 0.001 {
            layer.shapes.push(self.tint(rect, t.ink, alpha, radius));
        }
    }

    pub(crate) fn draw_sidebar(&mut self, layout: &Layout, view: &SideView<'_>, hover: &Hover, layer: &mut Layer) {
        let clip = Rect {
            x: 0.0,
            y: layout.titlebar.h,
            w: (layout.sidebar.x + layout.sidebar.w).max(0.0),
            h: layout.sidebar.h,
        };
        let items: Vec<Item> = layout.items.clone();
        for item in &items {
            if item.rect.y + item.rect.h <= clip.y || item.rect.y >= clip.y + clip.h {
                continue;
            }
            self.draw_item(item, view, hover, clip, layer);
        }
    }

    fn draw_item(&mut self, item: &Item, view: &SideView<'_>, hover: &Hover, clip: Rect, layer: &mut Layer) {
        let t = self.tokens();
        let r = item.rect;
        let pad = self.pt(8.0);
        match &item.kind {
            Kind::Track => {
                let radius = self.pt(9.0);
                layer.shapes.push(self.tint(r, t.ink, 0.05, radius));
            }
            Kind::Filter(filter, count) => {
                let active = *filter == view.filter;
                let radius = self.pt(7.0);
                let over = hover.amount(Hit::Filter(*filter));
                self.highlight(r, if active { 0.10 } else { 0.0 }, over, radius, layer);
                let name = match filter {
                    Filter::All => "Todas",
                    Filter::Waiting => "Esperan",
                    Filter::Working => "Activas",
                };
                let color = if active { t.text } else { t.tertiary };
                let label = self.ui_text(&format!("{name}  {count}"), 11.5, active, color, r.w);
                layer.labels.push(Label::centered(label, r, clip));
            }
            Kind::Search => {
                let radius = self.pt(8.0);
                let over = hover.amount(Hit::Search);
                self.highlight(r, if view.searching { 0.09 } else { 0.05 }, over * 0.5, radius, layer);
                // Lupa de trazo fino: un aro y su mango.
                let d = self.pt(9.0);
                let ring = Rect { x: r.x + self.pt(10.0), y: r.y + (r.h - d) / 2.0 - self.pt(1.0), w: d, h: d };
                layer.shapes.push(self.ring(ring, t.tertiary, self.pt(1.0).max(1.0), d / 2.0));
                for step in 0..3 {
                    let dot = self.pt(1.5).max(1.0);
                    let at = Rect { x: ring.x + d - dot * 0.4 + step as f32 * dot * 0.6, y: ring.y + d - dot * 0.4 + step as f32 * dot * 0.6, w: dot, h: dot };
                    layer.shapes.push(self.fill(at, t.tertiary, 1.0, dot / 2.0));
                }
                let (text, color) = if view.searching {
                    (format!("{}▏", view.query), t.text)
                } else if view.query.is_empty() {
                    ("Buscar sesiones".to_owned(), t.faint)
                } else {
                    (view.query.to_owned(), t.text)
                };
                let x = r.x + self.pt(28.0);
                let label = self.ui_text(&text, 12.5, false, color, r.x + r.w - x - pad);
                layer.labels.push(Label::left(label, x, r, clip));
            }
            Kind::Header(name) => {
                let label = self.ui_text(name, 11.0, true, t.faint, r.w - pad);
                layer.labels.push(Label::left(label, r.x + pad, r, clip));
            }
            Kind::Session(entry) => self.draw_session(entry, r, view.pulse, hover, clip, layer),
            Kind::Empty => {
                let label = self.ui_text("Sin sesiones", 12.5, false, t.faint, r.w);
                layer.labels.push(Label::centered(label, r, clip));
            }
            Kind::Dossier(dossier) => {
                let top = Rect { y: r.y + self.pt(3.0), h: self.pt(19.0), ..r };
                let bottom = Rect { y: r.y + self.pt(21.0), h: self.pt(16.0), ..r };
                let width = r.w - 2.0 * pad;
                let goal = self.ui_text(&dossier.goal, 12.5, false, t.secondary, width);
                layer.labels.push(Label::left(goal, r.x + pad, top, clip));
                let line = format!("{} · {} de {}", dossier.status, dossier.done, dossier.total);
                let label = self.ui_text(&line, 11.0, false, t.tertiary, width);
                layer.labels.push(Label::left(label, r.x + pad, bottom, clip));
            }
            Kind::Control(action, text) => {
                let over = hover.amount(Hit::Control(*action));
                // Ajustes y cierre de una sesión son botones de icono; el resto, filas de texto.
                let icon = matches!(action, SideAction::SessionMenu(_) | SideAction::ExtractContext(_) | SideAction::CloseSession(_));
                let primary = matches!(action, SideAction::GlobalUsage);
                let base = if icon { 0.0 } else { 0.045 };
                self.highlight(r, base, over, self.pt(6.0), layer);
                let color = if matches!(action, SideAction::GlobalUsage) {
                    t.accent
                } else if icon {
                    mix(t.faint, t.text, over)
                } else {
                    t.secondary
                };
                let size = if icon { 15.0 } else { 12.0 };
                let label = self.ui_text(text, size, primary, color, r.w - if icon { 0.0 } else { 2.0 * pad });
                layer.labels.push(if icon { Label::centered(label, r, clip) } else { Label::left(label, r.x + pad, r, clip) });
            }
            Kind::Meter(meter) => self.draw_meter(meter, r, clip, layer),
            Kind::Launch(agent) => {
                let over = hover.amount(Hit::Launch(*agent));
                let radius = self.pt(8.0);
                self.highlight(r, 0.0, over, radius, layer);
                let side = self.pt(20.0);
                let icon = Rect { x: r.x + pad, y: r.y + (r.h - side) / 2.0, w: side, h: side };
                self.badge(Some(*agent), icon, 11.0, clip, layer);
                let color = if over > 0.5 { t.text } else { t.secondary };
                let x = icon.x + side + pad;
                let label = self.ui_text(agent.name(), 13.0, false, color, r.x + r.w - x - pad);
                layer.labels.push(Label::left(label, x, r, clip));
                if over > 0.01 {
                    let plus = self.ui_text("+", 14.0, false, mix(t.chrome, t.ink, 0.54 * over), self.pt(16.0));
                    layer.labels.push(Label::left(plus, r.x + r.w - self.pt(18.0), r, clip));
                }
            }
        }
    }

    /// Medidor de tokens: cifra, curva de los últimos minutos y reparto por agente.
    fn draw_meter(&mut self, meter: &MeterRow, r: Rect, clip: Rect, layer: &mut Layer) {
        use crate::panels::Tone;
        let t = self.tokens();
        layer.shapes.push(self.tint(r, t.ink, 0.045, self.pt(9.0)));
        let inset = self.pt(10.0);
        let inner = r.w - 2.0 * inset;
        let top = Rect { y: r.y + self.pt(6.0), h: self.pt(18.0), ..r };
        let label = self.ui_text("Tokens en vivo", 11.0, false, t.tertiary, inner);
        layer.labels.push(Label::left(label, r.x + inset, top, clip));
        let value = self.ui_text(&meter.value, 12.5, true, t.accent, inner);
        let x = r.x + r.w - inset - value.width;
        layer.labels.push(Label::left(value, x, top, clip));
        let spark = Rect { x: r.x + inset, y: r.y + self.pt(26.0), w: inner, h: self.pt(24.0) };
        // La muestra más reciente queda siempre en el borde derecho.
        let recent = &meter.points[meter.points.len().saturating_sub(48)..];
        let mut points = vec![0.0f32; 48 - recent.len()];
        points.extend(recent.iter().map(|p| *p as f32));
        self.sparkline(spark, &points, Tone::Accent, 1.0, layer);
        let detail = self.ui_text(&meter.detail, 10.5, false, t.secondary, inner);
        layer.labels.push(Label::left(detail, r.x + inset, Rect { y: r.y + self.pt(52.0), h: self.pt(14.0), ..r }, clip));
        if !meter.note.is_empty() {
            let note = self.ui_text(&meter.note, 10.5, false, t.faint, inner);
            layer.labels.push(Label::left(note, r.x + inset, Rect { y: r.y + self.pt(65.0), h: self.pt(14.0), ..r }, clip));
        }
    }

    fn draw_session(&mut self, entry: &Entry, r: Rect, pulse: f32, hover: &Hover, clip: Rect, layer: &mut Layer) {
        let t = self.tokens();
        let pad = self.pt(8.0);
        let radius = self.pt(9.0);
        let over = hover.amount(Hit::Session(entry.pane));
        self.highlight(r, if entry.focused { 0.08 } else { 0.0 }, over, radius, layer);
        if entry.focused {
            let mark = Rect { x: r.x + self.pt(2.0), y: r.y + self.pt(10.0), w: self.pt(2.0), h: r.h - self.pt(20.0) };
            layer.shapes.push(self.fill(mark, t.accent, 0.9, mark.w / 2.0));
        }
        let side = self.pt(26.0);
        let icon = Rect { x: r.x + pad, y: r.y + (r.h - side) / 2.0, w: side, h: side };
        self.badge(entry.agent, icon, 13.0, clip, layer);
        let x = icon.x + side + self.pt(10.0);
        let width = r.x + r.w - x - pad;
        let top = Rect { y: r.y + self.pt(5.0), h: self.pt(19.0), ..r };
        let bottom = Rect { y: r.y + self.pt(23.0), h: self.pt(17.0), ..r };
        let title_color = if entry.focused { t.text } else { t.secondary };
        let title = self.ui_text(&entry.title, 13.0, entry.focused, title_color, width);
        layer.labels.push(Label::left(title, x, top, clip));
        let (status, color) = match entry.state {
            Some(State::Working) => ("Trabajando", GREEN),
            Some(State::Waiting) => ("Esperando", AMBER),
            Some(State::Attention) => ("Necesita atención", self.theme.cursor),
            None => ("Shell", t.faint),
        };
        let mut text_x = x;
        if entry.state.is_some() {
            let d = self.pt(6.0);
            let dot = Rect { x, y: bottom.y + (bottom.h - d) / 2.0, w: d, h: d };
            if entry.state == Some(State::Working) {
                // Halo que se abre y se apaga.
                let spread = self.pt(5.0) * pulse;
                let halo = Rect { x: dot.x - spread, y: dot.y - spread, w: d + 2.0 * spread, h: d + 2.0 * spread };
                layer.shapes.push(self.fill(halo, color, 0.35 * (1.0 - pulse), halo.w / 2.0));
            }
            layer.shapes.push(self.fill(dot, color, 1.0, d / 2.0));
            text_x = x + d + self.pt(6.0);
        }
        let line = if entry.since.is_empty() { status.to_owned() } else { format!("{status} · {}", entry.since) };
        let label = self.ui_text(&line, 11.0, false, t.tertiary, r.x + r.w - text_x - pad);
        layer.labels.push(Label::left(label, text_x, bottom, clip));
    }

    /// `highlight` es la píldora de la pestaña activa, que puede estar a medio camino.
    pub(crate) fn draw_titlebar(&mut self, layout: &Layout, tabs: &[TabLabel], active: usize, highlight: Rect, hover: &Hover, layer: &mut Layer) {
        let t = self.tokens();
        // Con fondo translúcido el marco ya lo pone el borrado.
        if self.opacity >= 1.0 {
            layer.shapes.push(self.fill(layout.titlebar, t.chrome, 1.0, 0.0));
        }
        let clip = layout.titlebar;
        let radius = self.pt(7.0);

        // Botón de la barra lateral: marco y división, trazo fino.
        let b = layout.toggle;
        self.highlight(b, 0.0, hover.amount(Hit::Toggle), radius, layer);
        let icon = Rect { x: b.x + (b.w - self.pt(15.0)) / 2.0, y: b.y + (b.h - self.pt(12.0)) / 2.0, w: self.pt(15.0), h: self.pt(12.0) };
        let stroke = self.pt(1.0).max(1.0);
        layer.shapes.push(self.ring(icon, t.tertiary, stroke, self.pt(3.0)));
        let split = Rect { x: icon.x + self.pt(5.0), y: icon.y + stroke, w: stroke, h: icon.h - 2.0 * stroke };
        layer.shapes.push(self.fill(split, t.tertiary, 1.0, 0.0));

        if !layout.tabs.is_empty() {
            layer.shapes.push(self.tint(highlight, t.ink, 0.09, radius));
            if highlight.w > self.pt(18.0) {
                let underline = Rect { x: highlight.x + self.pt(8.0), y: highlight.y + highlight.h - stroke, w: highlight.w - self.pt(16.0), h: stroke };
                layer.shapes.push(self.fill(underline, t.accent, 0.75, stroke / 2.0));
            }
        }
        for (i, (tab, &r)) in tabs.iter().zip(&layout.tabs).enumerate() {
            let over = hover.amount(Hit::Tab(i)).max(hover.amount(Hit::CloseTab(i)));
            if i != active {
                self.highlight(r, 0.0, over, radius, layer);
            }
            let pad = self.pt(9.0);
            let mut x = r.x + pad;
            if let Some(agent) = tab.agent
                && r.w > self.pt(54.0)
            {
                let side = self.pt(16.0);
                let icon = Rect { x, y: r.y + (r.h - side) / 2.0, w: side, h: side };
                self.badge(Some(agent), icon, 9.5, clip, layer);
                x += side + self.pt(7.0);
            }
            if tab.attention && r.w > self.pt(40.0) {
                let d = self.pt(6.0);
                let dot = Rect { x, y: r.y + (r.h - d) / 2.0, w: d, h: d };
                layer.shapes.push(self.fill(dot, self.theme.cursor, 1.0, d / 2.0));
                x += d + self.pt(6.0);
            }
            let close = layout.close_button(i).filter(|_| over > 0.01);
            let end = close.map_or(r.x + r.w - pad, |c| c.x - self.pt(4.0));
            let color = if i == active { t.text } else { t.tertiary };
            let label = self.ui_text(&tab.title, 12.0, i == active, color, (end - x).max(0.0));
            layer.labels.push(Label::left(label, x, r, clip));
            if let Some(c) = close {
                let small = self.pt(5.0);
                self.highlight(c, 0.0, hover.amount(Hit::CloseTab(i)) * 2.0, small, layer);
                let cross = self.ui_text("×", 14.0, false, mix(t.chrome, t.ink, 0.74 * over), c.w);
                layer.labels.push(Label::centered(cross, c, clip));
            }
        }

        let p = layout.new_tab;
        let over = hover.amount(Hit::NewTab);
        self.highlight(p, 0.0, over, radius, layer);
        let length = self.pt(11.0);
        let (cx, cy) = (p.x + p.w / 2.0, p.y + p.h / 2.0);
        let color = if over > 0.5 { t.text } else { t.tertiary };
        for bar in [
            Rect { x: (cx - length / 2.0).round(), y: (cy - stroke / 2.0).round(), w: length, h: stroke },
            Rect { x: (cx - stroke / 2.0).round(), y: (cy - length / 2.0).round(), w: stroke, h: length },
        ] {
            layer.shapes.push(self.fill(bar, color, 1.0, stroke / 2.0));
        }
    }

    /// Panel flotante: sombra en capas hacia abajo y contorno casi invisible.
    pub(crate) fn floating(&mut self, r: Rect, radius: f32, alpha: f32, layer: &mut Layer) {
        let t = self.tokens();
        for (drop, spread, strength) in [(2.0, 5.0, 0.45), (8.0, 18.0, 0.40), (20.0, 44.0, 0.35)] {
            let shifted = Rect { y: r.y + self.pt(drop), ..r };
            layer.shapes.push(self.shadow(shifted, strength * alpha, radius, self.pt(spread)));
        }
        let panel = mix(t.chrome, t.ink, 0.035);
        layer.shapes.push(self.panel(r, panel, alpha, radius, t.ink, 0.10 * alpha));
    }

    pub(crate) fn draw_palette(&mut self, window: Rect, palette: &Palette<'_>, layer: &mut Layer) {
        let t = self.tokens();
        let a = palette.progress.clamp(0.0, 1.0);
        layer.shapes.push(self.shadow_fill(window, 0.42 * a));
        let width = self.pt(540.0).min(window.w - self.pt(32.0)).max(1.0);
        let row = self.pt(34.0);
        let head = self.pt(48.0);
        let room = ((window.h * 0.72 - head) / row).floor().max(1.0) as usize;
        let visible = room.min(10);
        // Una lista sin selección (índice fuera de rango) empieza arriba.
        let first = if palette.selected < palette.items.len() { palette.selected.saturating_sub(visible - 1) } else { 0 };
        let shown = palette.items.len().saturating_sub(first).min(visible);
        let height = head + row * shown.max(1) as f32 + self.pt(12.0);
        // Entra desde un poco más arriba.
        let r = Rect {
            x: ((window.w - width) / 2.0).round(),
            y: (self.pt(76.0).min(window.h * 0.12) - self.pt(10.0) * (1.0 - a)).round(),
            w: width,
            h: height,
        };
        let radius = self.pt(14.0);
        self.floating(r, radius, a, layer);
        let fade = |color: Rgb| mix(mix(t.chrome, t.surface, 0.5), color, a);
        let pad = self.pt(16.0);
        let input = Rect { h: head, ..r };
        let (text, color) = if palette.read_only {
            (palette.query.to_owned(), t.text)
        } else if palette.query.is_empty() {
            ("▏Escribe una orden…".to_owned(), t.faint)
        } else {
            (format!("{}▏", palette.query), t.text)
        };
        let label = self.ui_text(&text, 15.0, false, fade(color), width - 2.0 * pad);
        layer.labels.push(Label::left(label, r.x + pad, input, r));
        let line = Rect { x: r.x, y: r.y + head - 1.0, w: r.w, h: self.pt(0.5).max(1.0) };
        layer.shapes.push(self.tint(line, t.ink, 0.08 * a, 0.0));
        if shown == 0 {
            let area = Rect { y: r.y + head + self.pt(4.0), h: row, ..r };
            let label = self.ui_text("Sin coincidencias", 13.0, false, fade(t.faint), width);
            layer.labels.push(Label::centered(label, area, r));
        }
        for (i, (index, (name, shortcut))) in palette.items.iter().enumerate().skip(first).take(shown).enumerate() {
            let area = Rect { x: r.x + self.pt(6.0), y: r.y + head + self.pt(6.0) + row * i as f32, w: r.w - self.pt(12.0), h: row };
            let selected = !palette.read_only && index == palette.selected;
            if selected {
                let radius = self.pt(8.0);
                layer.shapes.push(self.tint(area, t.ink, 0.10 * a, radius));
                let mark = Rect { x: area.x, y: area.y + self.pt(9.0), w: self.pt(3.0), h: area.h - self.pt(18.0) };
                layer.shapes.push(self.fill(mark, t.accent, a, mark.w / 2.0));
            }
            if palette.read_only && i % 2 == 0 {
                layer.shapes.push(self.tint(area, t.ink, 0.035 * a, self.pt(6.0)));
            }
            let hint_color = if palette.read_only && !shortcut.is_empty() { t.accent } else { t.tertiary };
            let hint = self.ui_text(shortcut, 12.0, palette.read_only, fade(hint_color), area.w / 2.0);
            let hint_x = area.x + area.w - self.pt(12.0) - hint.width;
            let color = if selected { t.text } else { t.secondary };
            let label = self.ui_text(name, 13.0, selected, fade(color), hint_x - area.x - self.pt(24.0));
            layer.labels.push(Label::left(label, area.x + self.pt(12.0), area, r));
            layer.labels.push(Label::left(hint, hint_x, area, r));
        }
    }

    /// Aviso flotante en la parte baja de un panel.
    pub(crate) fn draw_banner(&mut self, pane: Rect, message: &str, layer: &mut Layer) {
        let t = self.tokens();
        let pad = self.pt(14.0);
        let max = pane.w - 4.0 * pad;
        let label = self.ui_text(message, 12.5, false, t.text, max.max(1.0));
        let width = label.width + 2.0 * pad + self.pt(14.0);
        let height = self.pt(34.0);
        let r = Rect {
            x: (pane.x + (pane.w - width) / 2.0).round(),
            y: (pane.y + pane.h - height - self.pt(12.0)).max(pane.y),
            w: width,
            h: height,
        };
        let radius = height / 2.0;
        self.floating(r, radius, 1.0, layer);
        let d = self.pt(7.0);
        let dot = Rect { x: r.x + pad, y: r.y + (r.h - d) / 2.0, w: d, h: d };
        layer.shapes.push(self.fill(dot, AMBER, 1.0, d / 2.0));
        layer.labels.push(Label::left(label, dot.x + d + self.pt(7.0), r, pane));
    }
}
