//! Paneles flotantes con gráficos: el consumo (tarjetas con curvas, barras y filas) y
//! el menú de ajustes de una terminal. Siguen `DESIGN.md`: planos, sin cajas anidadas.

use tty_config::Rgb;
use tty_core::layout::Rect;

use crate::{
    GridRenderer, Label, Layer,
    ui::{AMBER, BLUE, GREEN, RED, mix},
};

/// Color de una serie; sale del tema, no se elige por pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Accent,
    Green,
    Amber,
    Blue,
}

/// Tarjeta con un valor actual y su evolución.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chart {
    pub label: String,
    pub value: String,
    /// Muestras de la más antigua a la más reciente.
    pub points: Vec<f32>,
    pub tone: Tone,
}

/// Barra horizontal con una fracción de 0 a 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bar {
    pub label: String,
    pub value: String,
    pub fraction: f32,
    pub tone: Tone,
}

/// Todo lo que muestra el panel de consumo: gráficos y datos.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dashboard {
    pub charts: Vec<Chart>,
    pub bars_title: String,
    pub bars: Vec<Bar>,
    pub rows: Vec<(String, String)>,
}

impl Dashboard {
    pub fn is_empty(&self) -> bool {
        self.charts.is_empty() && self.bars.is_empty() && self.rows.is_empty()
    }
}

pub struct UsageView<'a> {
    pub title: &'a str,
    pub dashboard: &'a Dashboard,
    /// Todavía se leen los registros.
    pub loading: bool,
    /// Primera fila visible de la lista de datos.
    pub cursor: usize,
    pub progress: f32,
}

pub struct MenuRow<'a> {
    pub label: &'a str,
    pub value: &'a str,
    /// `Some` dibuja un interruptor.
    pub toggle: Option<bool>,
    pub danger: bool,
}

pub struct MenuView<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub rows: &'a [MenuRow<'a>],
    pub selected: usize,
    pub progress: f32,
}

/// Panel del menú y la fila de cada ajuste. La usan el dibujo y el ratón.
pub fn menu_geometry(window: Rect, scale: f32, count: usize) -> (Rect, Vec<Rect>) {
    let pt = |v: f32| (v * scale).round();
    let width = pt(400.0).min(window.w - pt(32.0)).max(1.0);
    let (head, row) = (pt(58.0), pt(38.0));
    let panel = Rect {
        x: ((window.w - width) / 2.0).round(),
        y: pt(76.0).min(window.h * 0.12).round(),
        w: width,
        h: head + row * count as f32 + pt(14.0),
    };
    let rows = (0..count)
        .map(|i| Rect { x: panel.x + pt(6.0), y: panel.y + head + row * i as f32, w: panel.w - pt(12.0), h: row })
        .collect();
    (panel, rows)
}

impl GridRenderer {
    fn tone(&self, tone: Tone) -> Rgb {
        match tone {
            Tone::Accent => self.tokens().accent,
            Tone::Green => GREEN,
            Tone::Amber => AMBER,
            Tone::Blue => BLUE,
        }
    }

    /// Curva de barras finas: las antiguas atenuadas y la última a pleno color.
    pub(crate) fn sparkline(&mut self, area: Rect, points: &[f32], tone: Tone, alpha: f32, layer: &mut Layer) {
        let t = self.tokens();
        let color = self.tone(tone);
        let line = self.pt(1.0).max(1.0);
        layer.shapes.push(self.tint(Rect { y: area.y + area.h - line, h: line, ..area }, t.ink, 0.10 * alpha, 0.0));
        let slots = 48usize;
        let shown = &points[points.len().saturating_sub(slots)..];
        if shown.is_empty() {
            return;
        }
        let max = shown.iter().copied().fold(f32::EPSILON, f32::max);
        let slot = area.w / slots.max(shown.len()) as f32;
        let bar = (slot * 0.68).max(1.0);
        let inner = area.h - line - self.pt(2.0);
        for (i, value) in shown.iter().enumerate() {
            let height = (inner * (value / max).clamp(0.0, 1.0)).max(self.pt(1.5));
            let rect = Rect { x: (area.x + slot * i as f32).round(), y: area.y + inner - height + self.pt(1.0), w: bar, h: height };
            let last = i + 1 == shown.len();
            layer.shapes.push(self.fill(rect, color, alpha * if last { 1.0 } else { 0.45 }, (bar / 2.0).min(self.pt(2.0))));
        }
    }

    pub(crate) fn draw_usage(&mut self, window: Rect, view: &UsageView<'_>, layer: &mut Layer) {
        let t = self.tokens();
        let a = view.progress.clamp(0.0, 1.0);
        let d = view.dashboard;
        layer.shapes.push(self.shadow_fill(window, 0.42 * a));
        let width = self.pt(620.0).min(window.w - self.pt(32.0)).max(1.0);
        let (pad, gap) = (self.pt(18.0), self.pt(10.0));
        let head = self.pt(54.0);
        let tile = Rect { x: 0.0, y: 0.0, w: ((width - 2.0 * pad - gap) / 2.0).max(1.0), h: self.pt(92.0) };
        let chart_rows = d.charts.len().div_ceil(2);
        let charts_h = chart_rows as f32 * (tile.h + gap);
        let bar_row = self.pt(26.0);
        let bars_h = if d.bars.is_empty() { 0.0 } else { self.pt(28.0) + bar_row * d.bars.len() as f32 + gap };
        let row = self.pt(30.0);
        let fixed = head + charts_h + bars_h + self.pt(12.0);
        let list = if view.loading { 1 } else { d.rows.len() };
        let room = ((window.h * 0.9 - fixed) / row).floor().max(1.0) as usize;
        let visible = room.min(9).min(list);
        let height = fixed + row * visible as f32 + if visible > 0 { self.pt(8.0) } else { 0.0 };
        let r = Rect {
            x: ((window.w - width) / 2.0).round(),
            y: (self.pt(48.0).min(window.h * 0.06) - self.pt(10.0) * (1.0 - a)).round(),
            w: width,
            h: height.min(window.h - self.pt(16.0)),
        };
        self.floating(r, self.pt(14.0), a, layer);
        let fade = |color: Rgb| mix(mix(t.chrome, t.surface, 0.5), color, a);

        // Cabecera: título y, si la lista es larga, la posición en ella.
        let title = self.ui_text(view.title, 15.0, true, fade(t.text), width - 2.0 * pad - self.pt(80.0));
        layer.labels.push(Label::left(title, r.x + pad, Rect { h: head, ..r }, r));
        let hint = if list > visible && !view.loading { format!("{}/{}  ·  Esc", view.cursor + 1, list) } else { "Esc".to_owned() };
        let hint = self.ui_text(&hint, 11.0, false, fade(t.faint), self.pt(120.0));
        let hint_x = r.x + r.w - pad - hint.width;
        layer.labels.push(Label::left(hint, hint_x, Rect { h: head, ..r }, r));
        let divider = Rect { x: r.x, y: r.y + head - 1.0, w: r.w, h: self.pt(0.5).max(1.0) };
        layer.shapes.push(self.tint(divider, t.ink, 0.08 * a, 0.0));
        let mut y = r.y + head + gap / 2.0;

        // Tarjetas: valor actual y curva reciente.
        for (i, chart) in d.charts.iter().enumerate() {
            let (col, line) = (i % 2, i / 2);
            let rect = Rect {
                x: r.x + pad + col as f32 * (tile.w + gap),
                y: y + line as f32 * (tile.h + gap),
                w: tile.w,
                h: tile.h,
            };
            layer.shapes.push(self.tint(rect, t.ink, 0.05 * a, self.pt(10.0)));
            let inset = self.pt(12.0);
            let inner = rect.w - 2.0 * inset;
            let color = self.tone(chart.tone);
            let label = self.ui_text(&chart.label, 11.0, false, fade(t.tertiary), inner);
            layer.labels.push(Label::left(label, rect.x + inset, Rect { y: rect.y + self.pt(8.0), h: self.pt(16.0), ..rect }, rect));
            let value = self.ui_text(&chart.value, 20.0, true, fade(mix(t.text, color, 0.35)), inner);
            layer.labels.push(Label::left(value, rect.x + inset, Rect { y: rect.y + self.pt(24.0), h: self.pt(28.0), ..rect }, rect));
            let spark = Rect { x: rect.x + inset, y: rect.y + rect.h - self.pt(34.0), w: inner, h: self.pt(26.0) };
            if chart.points.is_empty() {
                let none = self.ui_text("Sin muestras", 11.0, false, fade(t.faint), inner);
                layer.labels.push(Label::left(none, spark.x, spark, rect));
            } else {
                self.sparkline(spark, &chart.points, chart.tone, a, layer);
            }
        }
        y += charts_h;

        // Barras: reparto de tokens y cuotas.
        if !d.bars.is_empty() {
            let title = self.ui_text(&d.bars_title, 11.0, true, fade(t.faint), width - 2.0 * pad);
            layer.labels.push(Label::left(title, r.x + pad, Rect { y, h: self.pt(24.0), ..r }, r));
            y += self.pt(28.0);
            let inner = width - 2.0 * pad;
            let (label_w, value_w) = (inner * 0.34, inner * 0.24);
            let track_x = r.x + pad + label_w + gap;
            let track_w = (inner - label_w - value_w - 2.0 * gap).max(1.0);
            for bar in &d.bars {
                let line = Rect { x: r.x + pad, y, w: inner, h: bar_row };
                let label = self.ui_text(&bar.label, 12.0, false, fade(t.secondary), label_w);
                layer.labels.push(Label::left(label, line.x, line, r));
                let h = self.pt(7.0);
                let track = Rect { x: track_x, y: y + (bar_row - h) / 2.0, w: track_w, h };
                layer.shapes.push(self.tint(track, t.ink, 0.08 * a, h / 2.0));
                let fraction = bar.fraction.clamp(0.0, 1.0);
                if fraction > 0.0 {
                    let fill = Rect { w: (track.w * fraction).max(h), ..track };
                    layer.shapes.push(self.fill(fill, self.tone(bar.tone), 0.9 * a, h / 2.0));
                }
                let value = self.ui_text(&bar.value, 12.0, true, fade(t.text), value_w);
                let x = line.x + line.w - value.width;
                layer.labels.push(Label::left(value, x, line, r));
                y += bar_row;
            }
            y += gap;
        }

        // Datos: la lista exacta, con cebra y desplazamiento.
        if !view.loading && !d.rows.is_empty() && (!d.charts.is_empty() || !d.bars.is_empty()) {
            // Una línea fina separa los gráficos de los datos exactos.
            let line = Rect { x: r.x + pad, y: y - gap / 2.0, w: r.w - 2.0 * pad, h: self.pt(0.5).max(1.0) };
            layer.shapes.push(self.tint(line, t.ink, 0.08 * a, 0.0));
        }
        if view.loading {
            let area = Rect { y, h: row, ..r };
            let text = self.ui_text("Leyendo los registros…", 13.0, false, fade(t.faint), width);
            layer.labels.push(Label::centered(text, area, r));
            return;
        }
        let first = if view.cursor < list { view.cursor.saturating_sub(visible.saturating_sub(1)) } else { 0 };
        for (i, (name, value)) in d.rows.iter().skip(first).take(visible).enumerate() {
            let area = Rect { x: r.x + self.pt(6.0), y: y + row * i as f32, w: r.w - self.pt(12.0), h: row };
            if i % 2 == 0 {
                layer.shapes.push(self.tint(area, t.ink, 0.035 * a, self.pt(6.0)));
            }
            let value_text = self.ui_text(value, 12.0, true, fade(t.accent), area.w / 2.0);
            let value_x = area.x + area.w - self.pt(12.0) - value_text.width;
            let label = self.ui_text(name, 13.0, false, fade(t.secondary), (value_x - area.x - self.pt(24.0)).max(1.0));
            layer.labels.push(Label::left(label, area.x + self.pt(12.0), area, r));
            layer.labels.push(Label::left(value_text, value_x, area, r));
        }
    }

    pub(crate) fn draw_menu(&mut self, window: Rect, view: &MenuView<'_>, layer: &mut Layer) {
        let t = self.tokens();
        let a = view.progress.clamp(0.0, 1.0);
        layer.shapes.push(self.shadow_fill(window, 0.42 * a));
        let (panel, rows) = menu_geometry(window, self.scale, view.rows.len());
        let r = Rect { y: panel.y - (self.pt(10.0) * (1.0 - a)).round(), ..panel };
        self.floating(r, self.pt(14.0), a, layer);
        let fade = |color: Rgb| mix(mix(t.chrome, t.surface, 0.5), color, a);
        let pad = self.pt(18.0);
        let head = self.pt(58.0);
        let title = self.ui_text(view.title, 15.0, true, fade(t.text), r.w - 2.0 * pad);
        layer.labels.push(Label::left(title, r.x + pad, Rect { y: r.y + self.pt(8.0), h: self.pt(24.0), ..r }, r));
        let subtitle = self.ui_text(view.subtitle, 11.0, false, fade(t.tertiary), r.w - 2.0 * pad);
        layer.labels.push(Label::left(subtitle, r.x + pad, Rect { y: r.y + self.pt(30.0), h: self.pt(18.0), ..r }, r));
        let divider = Rect { x: r.x, y: r.y + head - 1.0, w: r.w, h: self.pt(0.5).max(1.0) };
        layer.shapes.push(self.tint(divider, t.ink, 0.08 * a, 0.0));
        for (i, (row, slot)) in view.rows.iter().zip(&rows).enumerate() {
            let area = Rect { y: slot.y - (panel.y - r.y), ..*slot };
            let selected = i == view.selected;
            if selected {
                layer.shapes.push(self.tint(area, t.ink, 0.10 * a, self.pt(8.0)));
                let mark = Rect { x: area.x, y: area.y + self.pt(10.0), w: self.pt(3.0), h: area.h - self.pt(20.0) };
                layer.shapes.push(self.fill(mark, t.accent, a, mark.w / 2.0));
            }
            let mut right = area.x + area.w - self.pt(12.0);
            if let Some(on) = row.toggle {
                // Interruptor: pista y bola; encendido en el acento.
                let (w, h) = (self.pt(34.0), self.pt(20.0));
                let track = Rect { x: right - w, y: area.y + (area.h - h) / 2.0, w, h };
                if on {
                    layer.shapes.push(self.fill(track, t.accent, 0.9 * a, h / 2.0));
                } else {
                    layer.shapes.push(self.tint(track, t.ink, 0.16 * a, h / 2.0));
                }
                let d = h - self.pt(6.0);
                let x = if on { track.x + w - d - self.pt(3.0) } else { track.x + self.pt(3.0) };
                let knob = Rect { x, y: track.y + self.pt(3.0), w: d, h: d };
                layer.shapes.push(self.fill(knob, if on { t.surface } else { t.text }, a, d / 2.0));
                right = track.x - self.pt(10.0);
            }
            if !row.value.is_empty() {
                let value = self.ui_text(row.value, 12.0, false, fade(t.tertiary), (area.w * 0.5).max(1.0));
                right -= value.width;
                layer.labels.push(Label::left(value, right, area, r));
                right -= self.pt(12.0);
            }
            let color = if row.danger { RED } else if selected { t.text } else { t.secondary };
            let label = self.ui_text(row.label, 13.0, selected, fade(color), (right - area.x - self.pt(24.0)).max(1.0));
            layer.labels.push(Label::left(label, area.x + self.pt(12.0), area, r));
        }
    }
}
