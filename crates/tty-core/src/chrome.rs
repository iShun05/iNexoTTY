//! Geometría de la interfaz que rodea a la terminal. La usan el dibujo y el ratón,
//! así lo que se ve y lo que se pulsa no pueden desajustarse.

use crate::{
    agents::{Agent, Entry, Filter, MeterRow, Row, SideAction},
    ecosystem::Dossier,
    layout::{PaneId, Rect},
};

/// Medidas en puntos; se multiplican por la escala de la pantalla.
pub const TITLEBAR: f32 = 36.0;
pub const SIDEBAR: f32 = 248.0;
pub const GAP: f32 = 8.0;
/// Hueco para los botones de la ventana en macOS.
const TRAFFIC_LIGHTS: f32 = 78.0;
const CONTROL: f32 = 24.0;
/// Centro vertical de los botones de la ventana.
const CONTROL_Y: f32 = 14.0;
const TAB_MAX: f32 = 168.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Fondo del control segmentado de filtros.
    Track,
    Filter(Filter, usize),
    Search,
    Header(String),
    Session(Entry),
    Empty,
    Launch(Agent),
    Dossier(Dossier),
    Control(SideAction, String),
    Meter(MeterRow),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub rect: Rect,
}

pub struct Input<'a> {
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    /// 0 oculta, 1 visible; valores intermedios durante la animación.
    pub sidebar: f32,
    pub tabs: usize,
    pub fullscreen: bool,
    pub rows: &'a [Row],
    /// Desplazamiento de la barra lateral, en píxeles.
    pub scroll: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub scale: f32,
    pub titlebar: Rect,
    pub toggle: Rect,
    pub tabs: Vec<Rect>,
    pub new_tab: Rect,
    /// Panel lateral completo; parte puede quedar fuera durante la animación.
    pub sidebar: Rect,
    pub items: Vec<Item>,
    pub scroll_max: f32,
    /// Zona de los paneles.
    pub content: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Toggle,
    Tab(usize),
    CloseTab(usize),
    NewTab,
    /// Hueco libre de la barra de título: sirve para mover la ventana.
    Titlebar,
    Filter(Filter),
    Search,
    Session(PaneId),
    Launch(Agent),
    Control(SideAction),
    Sidebar,
    Content,
}

impl Layout {
    pub fn compute(input: &Input<'_>) -> Self {
        let s = input.scale;
        let px = |v: f32| (v * s).round();
        let titlebar = Rect { x: 0.0, y: 0.0, w: input.width, h: px(TITLEBAR) };
        let control_top = px(CONTROL_Y - CONTROL / 2.0);
        let left = if input.fullscreen { px(GAP) } else { px(TRAFFIC_LIGHTS) };
        let toggle = Rect { x: left, y: control_top, w: px(28.0), h: px(CONTROL) };

        let first = toggle.x + toggle.w + px(GAP);
        let plus = px(28.0);
        let space = (input.width - first - plus - px(2.0 * GAP)).max(0.0);
        let count = input.tabs.max(1) as f32;
        // Las pestañas se estrechan por igual hasta caber.
        let each = (space / count - px(4.0)).min(px(TAB_MAX)).max(1.0).floor();
        let tabs: Vec<Rect> = (0..input.tabs)
            .map(|i| Rect { x: first + i as f32 * (each + px(4.0)), y: control_top, w: each, h: px(CONTROL) })
            .collect();
        let after = tabs.last().map_or(first, |t| t.x + t.w + px(4.0));
        let new_tab = Rect { x: after.min(input.width - plus - px(GAP)), y: control_top, w: plus, h: px(CONTROL) };

        let width = px(SIDEBAR);
        // La barra solo ocupa sitio si la ventana es suficientemente ancha.
        let fits = input.width > width * 1.7;
        let progress = if fits { input.sidebar.clamp(0.0, 1.0) } else { 0.0 };
        let visible = (width * progress).round();
        let sidebar = Rect { x: visible - width, y: titlebar.h, w: width, h: (input.height - titlebar.h).max(0.0) };

        let mut items = Vec::new();
        let mut scroll_max = 0.0;
        if progress > 0.0 {
            let (pad, inner) = (px(10.0), width - px(20.0));
            let x = sidebar.x + pad;
            let mut y = sidebar.y + px(4.0) - input.scroll;
            let mut rows = input.rows.iter().peekable();
            while let Some(row) = rows.next() {
                let mut push = |kind, rect| items.push(Item { kind, rect });
                match row {
                    Row::Filters(counts) => {
                        let track = Rect { x, y, w: inner, h: px(28.0) };
                        push(Kind::Track, track);
                        let part = (inner - px(4.0)) / 3.0;
                        for (i, filter) in Filter::ALL.into_iter().enumerate() {
                            let rect = Rect { x: x + px(2.0) + part * i as f32, y: y + px(2.0), w: part, h: px(24.0) };
                            push(Kind::Filter(filter, counts[i]), rect);
                        }
                        y += px(36.0);
                    }
                    Row::Search => {
                        push(Kind::Search, Rect { x, y, w: inner, h: px(30.0) });
                        y += px(38.0);
                    }
                    Row::Project(name) | Row::Heading(name) => {
                        push(Kind::Header(name.clone()), Rect { x, y: y + px(4.0), w: inner, h: px(20.0) });
                        y += px(28.0);
                    }
                    Row::Session(entry) => {
                        let actions = matches!(rows.peek(), Some(Row::Control(SideAction::SessionMenu(pane), _)) if *pane == entry.pane);
                        let (button, gap) = (px(26.0), px(2.0));
                        let reserved = if actions { 3.0 * button + 2.0 * gap + px(4.0) } else { 0.0 };
                        push(Kind::Session(entry.clone()), Rect { x, y, w: inner - reserved, h: px(42.0) });
                        if actions {
                            // Ajustes y cierre comparten la fila de la sesión, alineados a la derecha.
                            let mut at = x + inner - 3.0 * button - 2.0 * gap;
                            for _ in 0..3 {
                                let wanted = |row: &&Row| matches!(row, Row::Control(SideAction::SessionMenu(p) | SideAction::ExtractContext(p) | SideAction::CloseSession(p), _) if *p == entry.pane);
                                if rows.peek().is_some_and(wanted)
                                    && let Some(Row::Control(action, name)) = rows.next()
                                {
                                    push(Kind::Control(*action, name.clone()), Rect { x: at, y: y + px(8.0), w: button, h: px(26.0) });
                                    at += button + gap;
                                }
                            }
                        }
                        y += px(46.0);
                    }
                    Row::Meter(meter) => {
                        let height = if meter.note.is_empty() { px(66.0) } else { px(80.0) };
                        push(Kind::Meter(meter.clone()), Rect { x, y, w: inner, h: height });
                        y += height + px(6.0);
                    }
                    Row::Empty => {
                        push(Kind::Empty, Rect { x, y, w: inner, h: px(40.0) });
                        y += px(44.0);
                    }
                    Row::NewSession => {
                        push(Kind::Header("Nueva sesión".into()), Rect { x, y: y + px(10.0), w: inner, h: px(20.0) });
                        y += px(34.0);
                    }
                    Row::Relay => {
                        push(Kind::Header("iRelevo".into()), Rect { x, y: y + px(10.0), w: inner, h: px(20.0) });
                        y += px(34.0);
                    }
                    Row::Dossier(dossier) => {
                        push(Kind::Dossier(dossier.clone()), Rect { x, y, w: inner, h: px(40.0) });
                        y += px(44.0);
                    }
                    Row::Control(action, label) => {
                        push(Kind::Control(*action, label.clone()), Rect { x, y, w: inner, h: px(28.0) });
                        y += px(30.0);
                    }
                    Row::Launch(agent) => {
                        push(Kind::Launch(*agent), Rect { x, y, w: inner, h: px(30.0) });
                        y += px(32.0);
                    }
                }
            }
            scroll_max = (y + input.scroll + px(GAP) - input.height).max(0.0);
        }

        let content_x = visible.max(0.0) + if progress > 0.0 { 0.0 } else { px(GAP) };
        let content = Rect {
            x: content_x,
            y: titlebar.h,
            w: (input.width - content_x - px(GAP)).max(1.0),
            h: (input.height - titlebar.h - px(GAP)).max(1.0),
        };
        Self { scale: s, titlebar, toggle, tabs, new_tab, sidebar, items, scroll_max, content }
    }

    /// Botón de cerrar dentro de una pestaña; `None` si es demasiado estrecha.
    pub fn close_button(&self, tab: usize) -> Option<Rect> {
        let r = *self.tabs.get(tab)?;
        let side = (18.0 * self.scale).round();
        (r.w > side * 3.0).then(|| Rect { x: r.x + r.w - side - 3.0 * self.scale, y: r.y + (r.h - side) / 2.0, w: side, h: side })
    }

    pub fn hit(&self, x: f32, y: f32) -> Hit {
        if self.titlebar.contains(x, y) {
            if self.toggle.contains(x, y) {
                return Hit::Toggle;
            }
            if self.new_tab.contains(x, y) {
                return Hit::NewTab;
            }
            return match self.tabs.iter().position(|t| t.contains(x, y)) {
                Some(i) if self.close_button(i).is_some_and(|c| c.contains(x, y)) => Hit::CloseTab(i),
                Some(i) => Hit::Tab(i),
                None => Hit::Titlebar,
            };
        }
        if x < self.sidebar.x + self.sidebar.w {
            // El fondo del segmentado queda debajo de sus tres opciones.
            return self
                .items
                .iter()
                .filter(|item| item.rect.contains(x, y))
                .find_map(|item| match &item.kind {
                    Kind::Filter(filter, _) => Some(Hit::Filter(*filter)),
                    Kind::Search => Some(Hit::Search),
                    Kind::Session(entry) => Some(Hit::Session(entry.pane)),
                    Kind::Launch(agent) => Some(Hit::Launch(*agent)),
                    Kind::Control(action, _) => Some(Hit::Control(*action)),
                    _ => None,
                })
                .unwrap_or(Hit::Sidebar);
        }
        Hit::Content
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::sidebar_rows;

    fn layout(width: f32, sidebar: f32, tabs: usize, rows: &[Row]) -> Layout {
        Layout::compute(&Input { width, height: 700.0, scale: 1.0, sidebar, tabs, fullscreen: false, rows, scroll: 0.0 })
    }

    fn center(r: Rect) -> (f32, f32) {
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    #[test]
    fn pestanas_botones_y_arrastre() {
        let l = layout(1000.0, 0.0, 3, &[]);
        assert!(l.toggle.x >= 78.0, "no debe tapar los botones de la ventana");
        let (x, y) = center(l.tabs[1]);
        assert_eq!(l.hit(x, y), Hit::Tab(1));
        let (x, y) = center(l.close_button(1).unwrap());
        assert_eq!(l.hit(x, y), Hit::CloseTab(1));
        let (x, y) = center(l.new_tab);
        assert_eq!(l.hit(x, y), Hit::NewTab);
        let (x, y) = center(l.toggle);
        assert_eq!(l.hit(x, y), Hit::Toggle);
        assert_eq!(l.hit(990.0, 10.0), Hit::Titlebar);
        assert_eq!(l.hit(500.0, 300.0), Hit::Content);
        // Muchas pestañas se estrechan sin salirse.
        let crowded = layout(600.0, 0.0, 20, &[]);
        assert!(crowded.tabs.iter().all(|t| t.x + t.w <= 600.0 && t.w >= 1.0));
        assert_eq!(crowded.close_button(0), None);
        assert!(crowded.new_tab.x + crowded.new_tab.w <= 600.0);
    }

    #[test]
    fn barra_lateral_y_contenido() {
        let rows = sidebar_rows(&[], Filter::All, "", &Agent::ALL, &[]);
        let hidden = layout(1000.0, 0.0, 1, &rows);
        assert!(hidden.items.is_empty());
        assert_eq!(hidden.content.x, 8.0);
        let shown = layout(1000.0, 1.0, 1, &rows);
        assert_eq!(shown.content.x, 248.0);
        let launches: Vec<Rect> = shown.items.iter().filter(|i| matches!(i.kind, Kind::Launch(_))).map(|i| i.rect).collect();
        assert_eq!(launches.len(), 6);
        assert!(launches.windows(2).all(|w| w[1].y >= w[0].y + w[0].h), "una fila por agente, sin solaparse");
        let (x, y) = center(launches[1]);
        assert_eq!(shown.hit(x, y), Hit::Launch(Agent::Codex));
        let filter = shown.items.iter().find(|i| matches!(i.kind, Kind::Filter(Filter::Waiting, _))).unwrap();
        let (x, y) = center(filter.rect);
        assert_eq!(shown.hit(x, y), Hit::Filter(Filter::Waiting));
        assert_eq!(shown.hit(3.0, 690.0), Hit::Sidebar);
        // A medio abrir, la barra está desplazada y el contenido acompaña.
        let half = layout(1000.0, 0.5, 1, &rows);
        assert_eq!((half.sidebar.x, half.content.x), (-124.0, 124.0));
        // En ventanas estrechas no se muestra.
        assert!(layout(300.0, 1.0, 1, &rows).items.is_empty());
    }

    #[test]
    fn acciones_contextuales_comparten_fila_y_conservan_su_destino() {
        let session = |pane| Row::Session(Entry {
            pane, project: "demo".into(), title: "Terminal".into(),
            agent: None, state: None, since: String::new(), focused: true,
        });
        let rows = [
            session(7),
            Row::Control(SideAction::SessionMenu(7), "⋯".into()),
            Row::Control(SideAction::ExtractContext(7), "⧉".into()),
            Row::Control(SideAction::CloseSession(7), "×".into()),
            session(8),
            Row::Control(SideAction::SessionMenu(8), "⋯".into()),
            Row::Control(SideAction::ExtractContext(8), "⧉".into()),
            Row::Control(SideAction::CloseSession(8), "×".into()),
        ];
        let layout = layout(1000.0, 1.0, 1, &rows);
        assert_eq!(layout.items.len(), 8);
        for (trio, pane) in layout.items.as_chunks::<4>().0.iter().zip([7, 8]) {
            let expected = [Hit::Session(pane), Hit::Control(SideAction::SessionMenu(pane)), Hit::Control(SideAction::ExtractContext(pane)), Hit::Control(SideAction::CloseSession(pane))];
            for (item, hit) in trio.iter().zip(expected) {
                let (x, y) = center(item.rect);
                assert_eq!(layout.hit(x, y), hit);
            }
            // Los tres comparten fila, de izquierda a derecha y sin tocarse.
            assert!(trio[0].rect.x + trio[0].rect.w <= trio[1].rect.x);
            assert!(trio[1].rect.x + trio[1].rect.w <= trio[2].rect.x);
            assert!(trio[2].rect.x + trio[2].rect.w <= trio[3].rect.x);
            assert!(trio.iter().all(|i| i.rect.y + i.rect.h <= trio[0].rect.y + trio[0].rect.h));
            // Nada se sale de la barra y el título conserva sitio.
            assert!(trio[3].rect.x + trio[3].rect.w <= 248.0);
            assert!(trio[0].rect.w >= 130.0, "el título no se queda sin espacio");
        }
        assert!(layout.items[4].rect.y >= layout.items[0].rect.y + layout.items[0].rect.h, "dos sesiones no se solapan");
    }

    #[test]
    fn el_medidor_de_tokens_esta_siempre_a_la_vista_en_la_barra() {
        let meter = |note: &str| MeterRow { value: "1,2 k tok/min".into(), detail: "Claude 800".into(), note: note.into(), points: vec![0, 5, 9] };
        let rows = [Row::Search, Row::Meter(meter("")), Row::Control(SideAction::GlobalUsage, "Consumo global".into())];
        let l = layout(1000.0, 1.0, 1, &rows);
        let found: Vec<_> = l.items.iter().filter(|i| matches!(i.kind, Kind::Meter(_))).collect();
        assert_eq!(found.len(), 1, "sin abrir ningún submenú");
        let (m, next) = (found[0].rect, l.items.last().unwrap().rect);
        assert!(m.y + m.h <= next.y && m.x + m.w <= 248.0);
        assert_eq!(l.hit(m.x + 5.0, m.y + 5.0), Hit::Sidebar, "es informativo, no un botón");
        // Con nota sobre la memoria del modelo la tarjeta crece sin pisar a la siguiente.
        let taller = layout(1000.0, 1.0, 1, &[Row::Meter(meter("Ollama en RAM · 2.96 GiB")), Row::Control(SideAction::GlobalUsage, "x".into())]);
        let (a, b) = (taller.items[0].rect, taller.items[1].rect);
        assert!(a.h > m.h && a.y + a.h <= b.y);
    }

    #[test]
    fn la_escala_multiplica_las_medidas() {
        let l = Layout::compute(&Input { width: 2000.0, height: 1400.0, scale: 2.0, sidebar: 1.0, tabs: 1, fullscreen: true, rows: &[], scroll: 0.0 });
        assert_eq!((l.titlebar.h, l.content.x, l.toggle.x), (72.0, 496.0, 16.0));
    }
}
