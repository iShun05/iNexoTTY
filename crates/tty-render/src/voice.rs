//! Botón flotante del micrófono: se asoma en la esquina inferior derecha mientras se habla
//! con una IA y, al escuchar, se ensancha con lo que se va entendiendo. Sigue `DESIGN.md`:
//! superficie plana, icono monoline dibujado con formas y un solo acento.

use tty_config::Rgb;
use tty_core::layout::Rect;

use crate::{
    GridRenderer, Label, Layer,
    shapes::Instance,
    ui::mix,
};

/// Qué se dibuja del dictado en este fotograma.
#[derive(Clone, Copy, Debug, Default)]
pub struct VoiceView<'a> {
    /// 0 oculto, 1 asomado del todo.
    pub peek: f32,
    /// 0 botón redondo, 1 píldora con el texto.
    pub open: f32,
    /// Escuchando: el botón se rellena con el acento y su aro sigue la voz.
    pub listening: bool,
    /// Esperando un permiso o cerrando: atenuado.
    pub busy: bool,
    /// El puntero está encima.
    pub hover: bool,
    /// Volumen de la voz, de 0 a 1.
    pub level: f32,
    /// Lo entendido hasta ahora; vacío si aún no se oye nada.
    pub caption: &'a str,
}

const BUTTON: f32 = 44.0;
const MARGIN: f32 = 14.0;
const PILL: f32 = 320.0;
/// Cuánto sube el botón al asomarse.
const LIFT: f32 = 10.0;

/// Hay sitio para el botón: en ventanas diminutas no se dibuja ni se puede pulsar.
pub fn voice_fits(content: Rect, scale: f32) -> bool {
    content.w >= (140.0 * scale).round() && content.h >= (110.0 * scale).round()
}

/// Rectángulo del botón (o de la píldora) dentro del contenido. Lo usan el dibujo y el ratón.
/// El borde derecho no se mueve: al ensancharse crece hacia la izquierda.
pub fn voice_geometry(content: Rect, scale: f32, open: f32) -> Rect {
    let pt = |v: f32| (v * scale).round();
    let side = pt(BUTTON);
    let room = (content.w - 2.0 * pt(MARGIN)).max(side);
    let wide = pt(PILL).min(room);
    let width = (side + (wide - side) * open.clamp(0.0, 1.0)).round();
    Rect {
        x: content.x + content.w - pt(MARGIN) - width,
        y: content.y + content.h - pt(MARGIN) - side,
        w: width,
        h: side,
    }
}

/// Final del texto que cabe en `max` caracteres, con «…» delante si se recortó.
pub(crate) fn tail(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let keep = max.saturating_sub(1).max(1);
    let rest: String = text.chars().skip(count - keep).collect();
    format!("…{}", rest.trim_start())
}

impl GridRenderer {
    /// Una pieza del icono: rectángulo con esquinas redondeadas y opacidad propia.
    fn piece(&self, r: Rect, color: Rgb, alpha: f32) -> Instance {
        self.fill(r, color, alpha, r.w.min(r.h) / 2.0)
    }

    /// Micrófono de trazo fino centrado en (`cx`, `cy`): cápsula, soporte en U, pie y base.
    fn draw_mic(&self, cx: f32, cy: f32, color: Rgb, alpha: f32, layer: &mut Layer) {
        let s = self.scale;
        let pt = |v: f32| (v * s).round();
        let stroke = (1.6 * s).round().max(1.0);
        // Cápsula.
        let body = Rect { x: (cx - pt(3.5)).round(), y: (cy - pt(9.0)).round(), w: pt(7.0), h: pt(12.0) };
        let mut capsule = self.ring(body, color, stroke, body.w / 2.0);
        capsule.border[3] = alpha;
        layer.shapes.push(capsule);
        // Soporte en U: dos brazos y un arco de puntos que se pisan para formar una línea continua.
        let radius = pt(7.0) - stroke / 2.0;
        let (centre_y, arm_top) = (cy + pt(1.0), cy - pt(2.0));
        for side in [-1.0_f32, 1.0] {
            let x = cx + side * radius - stroke / 2.0;
            layer.shapes.push(self.piece(Rect { x, y: arm_top, w: stroke, h: centre_y - arm_top + stroke / 2.0 }, color, alpha));
        }
        let steps = ((std::f32::consts::PI * radius) / (stroke * 0.4)).ceil().max(8.0) as usize;
        for i in 0..=steps {
            let angle = std::f32::consts::PI * i as f32 / steps as f32;
            let (x, y) = (cx + radius * angle.cos(), centre_y + radius * angle.sin());
            layer.shapes.push(self.piece(Rect { x: x - stroke / 2.0, y: y - stroke / 2.0, w: stroke, h: stroke }, color, alpha));
        }
        // Pie y base.
        let foot_top = centre_y + radius;
        layer.shapes.push(self.piece(Rect { x: cx - stroke / 2.0, y: foot_top, w: stroke, h: pt(2.6) }, color, alpha));
        layer.shapes.push(self.piece(Rect { x: cx - pt(4.0), y: foot_top + pt(2.6) - stroke / 2.0, w: pt(8.0), h: stroke }, color, alpha));
    }

    pub(crate) fn draw_voice(&mut self, content: Rect, view: &VoiceView<'_>, layer: &mut Layer) {
        let peek = view.peek.clamp(0.0, 1.0);
        // Sin sitio suficiente no se dibuja nada: no debe tapar el texto en ventanas diminutas.
        if peek <= 0.001 || !voice_fits(content, self.scale) {
            return;
        }
        let t = self.tokens();
        let slot = voice_geometry(content, self.scale, view.open);
        let r = Rect { y: slot.y + (1.0 - peek) * self.pt(LIFT), ..slot };
        let radius = r.h / 2.0;
        self.floating(r, radius, peek, layer);
        // Aro fino para que el botón se distinga del fondo oscuro.
        let mut edge = self.ring(r, mix(t.chrome, t.ink, 0.28), (1.0 * self.scale).round().max(1.0), radius);
        edge.border[3] *= peek;
        layer.shapes.push(edge);
        let panel = mix(t.chrome, t.ink, 0.035);
        if view.hover && !view.busy {
            layer.shapes.push(self.tint(r, t.ink, 0.07 * peek, radius));
        }
        let icon = Rect { x: r.x + r.w - r.h, y: r.y, w: r.h, h: r.h };
        let (cx, cy) = (icon.x + icon.w / 2.0, icon.y + icon.h / 2.0);
        let glyph = if view.listening {
            // Aro que sigue la voz y disco de acento con el icono oscuro encima.
            let level = view.level.clamp(0.0, 1.0);
            let halo = self.pt(30.0) + level * self.pt(9.0);
            layer.shapes.push(self.tint(
                Rect { x: cx - halo / 2.0, y: cy - halo / 2.0, w: halo, h: halo },
                t.accent,
                (0.10 + 0.24 * level) * peek,
                halo / 2.0,
            ));
            let disk = self.pt(30.0);
            layer.shapes.push(self.fill(Rect { x: cx - disk / 2.0, y: cy - disk / 2.0, w: disk, h: disk }, t.accent, peek, disk / 2.0));
            t.chrome
        } else if view.busy {
            mix(panel, t.secondary, 0.5)
        } else if view.hover {
            t.text
        } else {
            t.secondary
        };
        self.draw_mic(cx, cy, glyph, peek, layer);

        if view.open > 0.55 {
            let pad = self.pt(16.0);
            let room = (icon.x - r.x - pad - self.pt(4.0)).max(1.0);
            let size = 12.5;
            let (text, color) = if view.caption.is_empty() {
                ("Escuchando…".to_owned(), t.tertiary)
            } else {
                // Se enseña el final, que es lo último que se ha dicho.
                let mut keep = (room / (self.pt(size) * 0.52)).floor().max(4.0) as usize;
                let mut text = tail(view.caption, keep);
                for _ in 0..8 {
                    if self.ui_text(&text, size, false, t.text, 100_000.0).width <= room || keep <= 4 {
                        break;
                    }
                    keep = (keep - (keep / 8).max(1)).max(4);
                    text = tail(view.caption, keep);
                }
                (text, t.text)
            };
            let label = self.ui_text(&text, size, false, color, room);
            layer.labels.push(Label::left(label, r.x + pad, r, Rect { x: r.x + pad, y: r.y, w: room, h: r.h }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTENT: Rect = Rect { x: 240.0, y: 40.0, w: 900.0, h: 600.0 };

    #[test]
    fn el_boton_queda_en_la_esquina_inferior_derecha() {
        let r = voice_geometry(CONTENT, 1.0, 0.0);
        assert_eq!((r.w, r.h), (44.0, 44.0));
        assert_eq!(r.x + r.w, CONTENT.x + CONTENT.w - 14.0);
        assert_eq!(r.y + r.h, CONTENT.y + CONTENT.h - 14.0);
        // A doble resolución todo se duplica.
        let retina = voice_geometry(Rect { x: 480.0, y: 80.0, w: 1800.0, h: 1200.0 }, 2.0, 0.0);
        assert_eq!((retina.w, retina.h), (88.0, 88.0));
    }

    #[test]
    fn la_pildora_crece_hacia_la_izquierda_sin_mover_el_borde_derecho() {
        let closed = voice_geometry(CONTENT, 1.0, 0.0);
        let half = voice_geometry(CONTENT, 1.0, 0.5);
        let open = voice_geometry(CONTENT, 1.0, 1.0);
        assert_eq!(open.w, 320.0);
        assert!(closed.w < half.w && half.w < open.w);
        for r in [half, open] {
            assert_eq!(r.x + r.w, closed.x + closed.w);
            assert_eq!(r.y, closed.y);
        }
    }

    #[test]
    fn en_ventanas_estrechas_la_pildora_cabe_en_el_contenido() {
        let narrow = Rect { x: 0.0, y: 0.0, w: 200.0, h: 300.0 };
        let r = voice_geometry(narrow, 1.0, 1.0);
        assert!(r.x >= narrow.x + 14.0 - 0.5, "{r:?}");
        assert_eq!(r.x + r.w, narrow.w - 14.0);
        // Un valor fuera de rango no la saca de su sitio.
        assert_eq!(voice_geometry(CONTENT, 1.0, 7.0), voice_geometry(CONTENT, 1.0, 1.0));
        assert_eq!(voice_geometry(CONTENT, 1.0, -3.0), voice_geometry(CONTENT, 1.0, 0.0));
    }

    #[test]
    fn el_texto_largo_conserva_su_final() {
        assert_eq!(tail("hola", 10), "hola");
        assert_eq!(tail("abre el archivo de configuración", 12), "…nfiguración");
        assert!(tail("una frase bastante larga que no cabe", 8).starts_with('…'));
        assert!(tail("una frase bastante larga que no cabe", 8).ends_with("cabe"));
        // Nunca se parte un carácter.
        assert_eq!(tail("ñandú ñandú", 5).chars().count(), 5);
        assert_eq!(tail("", 5), "");
    }
}
