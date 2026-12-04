//! Pestañas y divisiones. Solo geometría y orden: no sabe de sesiones ni de ventana.

use std::path::PathBuf;

use crate::restore::{Saved, SavedNode, SavedTab};

pub type PaneId = u64;

/// Rectángulo en píxeles.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Paneles uno al lado del otro.
    Columns,
    /// Paneles uno encima del otro.
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Leaf(PaneId),
    /// Eje, hijos y reparto elegido a mano (parte del primero); sin él, por igual.
    Split(Axis, Box<Node>, Box<Node>, Option<f32>),
}

/// Línea que separa dos zonas y se puede arrastrar.
#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    /// Camino desde la raíz: `false` primer hijo, `true` segundo.
    pub path: Vec<bool>,
    pub axis: Axis,
    /// Hueco entre las dos zonas.
    pub line: Rect,
    /// Zona que reparte.
    pub area: Rect,
}

/// Ninguna zona se reduce más de esta parte al arrastrar.
const MIN_SHARE: f32 = 0.08;
/// Paneles como máximo al restaurar una sesión.
const MAX_RESTORED: usize = 48;

impl Node {
    fn ids(&self, out: &mut Vec<PaneId>) {
        match self {
            Self::Leaf(id) => out.push(*id),
            Self::Split(_, a, b, _) => {
                a.ids(out);
                b.ids(out);
            }
        }
    }

    /// Cuántas columnas o filas de paneles ocupa en un eje; reparte el espacio por igual.
    fn weight(&self, axis: Axis) -> f32 {
        match self {
            Self::Split(own, a, b, _) if *own == axis => a.weight(axis) + b.weight(axis),
            _ => 1.0,
        }
    }

    fn split(&mut self, target: PaneId, axis: Axis, new: PaneId) -> bool {
        match self {
            Self::Leaf(id) if *id == target => {
                *self = Self::Split(axis, Box::new(Self::Leaf(target)), Box::new(Self::Leaf(new)), None);
                true
            }
            Self::Leaf(_) => false,
            Self::Split(_, a, b, _) => a.split(target, axis, new) || b.split(target, axis, new),
        }
    }

    /// Árbol sin la hoja indicada; `None` si no queda nada.
    fn without(self, target: PaneId) -> Option<Self> {
        match self {
            Self::Leaf(id) => (id != target).then_some(Self::Leaf(id)),
            Self::Split(axis, a, b, ratio) => match (a.without(target), b.without(target)) {
                (Some(a), Some(b)) => Some(Self::Split(axis, Box::new(a), Box::new(b), ratio)),
                (only, None) | (None, only) => only,
            },
        }
    }

    /// Zonas de los dos hijos de una división.
    fn shares(axis: Axis, a: &Node, b: &Node, ratio: Option<f32>, area: Rect, gap: f32) -> (Rect, Rect) {
        let share = ratio.unwrap_or_else(|| a.weight(axis) / (a.weight(axis) + b.weight(axis)));
        match axis {
            Axis::Columns => {
                let w = ((area.w - gap) * share).round().max(0.0);
                (Rect { w, ..area }, Rect { x: area.x + w + gap, w: (area.w - w - gap).max(0.0), ..area })
            }
            Axis::Rows => {
                let h = ((area.h - gap) * share).round().max(0.0);
                (Rect { h, ..area }, Rect { y: area.y + h + gap, h: (area.h - h - gap).max(0.0), ..area })
            }
        }
    }

    fn place(&self, area: Rect, gap: f32, out: &mut Vec<(PaneId, Rect)>) {
        match self {
            Self::Leaf(id) => out.push((*id, area)),
            Self::Split(axis, a, b, ratio) => {
                let (first, second) = Self::shares(*axis, a, b, *ratio, area, gap);
                a.place(first, gap, out);
                b.place(second, gap, out);
            }
        }
    }

    fn dividers(&self, area: Rect, gap: f32, path: &mut Vec<bool>, out: &mut Vec<Divider>) {
        let Self::Split(axis, a, b, ratio) = self else { return };
        let (first, second) = Self::shares(*axis, a, b, *ratio, area, gap);
        let line = match axis {
            Axis::Columns => Rect { x: first.x + first.w, w: gap, ..area },
            Axis::Rows => Rect { y: first.y + first.h, h: gap, ..area },
        };
        out.push(Divider { path: path.clone(), axis: *axis, line, area });
        for (side, node, rect) in [(false, a, first), (true, b, second)] {
            path.push(side);
            node.dividers(rect, gap, path, out);
            path.pop();
        }
    }

    fn at_mut(&mut self, path: &[bool]) -> Option<&mut Node> {
        match (path.split_first(), self) {
            (None, node) => Some(node),
            (Some((&side, rest)), Self::Split(_, a, b, _)) => if side { b } else { a }.at_mut(rest),
            (Some(_), Self::Leaf(_)) => None,
        }
    }

    fn save(&self, cwd: &impl Fn(PaneId) -> Option<PathBuf>) -> SavedNode {
        match self {
            Self::Leaf(id) => SavedNode {
                cwd: cwd(*id).and_then(|p| p.to_str().map(str::to_owned)),
                ..SavedNode::default()
            },
            Self::Split(axis, a, b, ratio) => SavedNode {
                axis: Some(if *axis == Axis::Columns { "columns" } else { "rows" }.into()),
                ratio: *ratio,
                children: vec![a.save(cwd), b.save(cwd)],
                cwd: None,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    root: Node,
    pub focused: PaneId,
    /// Nombre puesto a mano; sin él se usa el título del panel.
    pub name: Option<String>,
    /// El panel con foco ocupa toda la pestaña; el reparto se conserva.
    pub zoomed: bool,
}

impl Tab {
    pub fn panes(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        self.root.ids(&mut out);
        out
    }

    /// Paneles que se ven ahora.
    pub fn visible(&self) -> Vec<PaneId> {
        if self.zoomed { vec![self.focused] } else { self.panes() }
    }

    pub fn layout(&self, area: Rect, gap: f32) -> Vec<(PaneId, Rect)> {
        if self.zoomed {
            return vec![(self.focused, area)];
        }
        let mut out = Vec::new();
        self.root.place(area, gap, &mut out);
        out
    }

    pub fn dividers(&self, area: Rect, gap: f32) -> Vec<Divider> {
        let mut out = Vec::new();
        if self.zoomed {
            return out;
        }
        self.root.dividers(area, gap, &mut Vec::new(), &mut out);
        out
    }

    /// Mueve un separador a la posición del puntero; sin posición vuelve a repartir por igual.
    pub fn set_divider(&mut self, divider: &Divider, position: Option<(f32, f32)>) -> bool {
        let share = position.map(|(x, y)| {
            let share = match divider.axis {
                Axis::Columns => (x - divider.area.x) / divider.area.w.max(1.0),
                Axis::Rows => (y - divider.area.y) / divider.area.h.max(1.0),
            };
            share.clamp(MIN_SHARE, 1.0 - MIN_SHARE)
        });
        match self.root.at_mut(&divider.path) {
            Some(Node::Split(axis, _, _, ratio)) if *axis == divider.axis && *ratio != share => {
                *ratio = share;
                true
            }
            _ => false,
        }
    }

    /// Panel contiguo en una dirección: el más cercano que se solape en el otro eje.
    pub fn neighbor(&self, area: Rect, direction: Direction) -> Option<PaneId> {
        // Con un panel ampliado se sigue pudiendo pasar al vecino del reparto real.
        let mut rects = Vec::new();
        self.root.place(area, 1.0, &mut rects);
        let from = rects.iter().find(|(id, _)| *id == self.focused)?.1;
        let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| (a1.min(b1) - a0.max(b0)).max(0.0);
        rects
            .iter()
            .filter_map(|&(id, r)| {
                let (distance, shared) = match direction {
                    Direction::Left => (from.x - (r.x + r.w), overlap(from.y, from.y + from.h, r.y, r.y + r.h)),
                    Direction::Right => (r.x - (from.x + from.w), overlap(from.y, from.y + from.h, r.y, r.y + r.h)),
                    Direction::Up => (from.y - (r.y + r.h), overlap(from.x, from.x + from.w, r.x, r.x + r.w)),
                    Direction::Down => (r.y - (from.y + from.h), overlap(from.x, from.x + from.w, r.x, r.x + r.w)),
                };
                (id != self.focused && distance >= -0.5 && shared > 0.0).then_some((id, distance, shared))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then(b.2.total_cmp(&a.2)))
            .map(|(id, _, _)| id)
    }
}

/// Resultado de cerrar un panel.
#[derive(Debug, PartialEq, Eq)]
pub enum Closed {
    Pane,
    Tab,
    /// No queda ningún panel.
    Everything,
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspace {
    pub tabs: Vec<Tab>,
    pub active: usize,
    last_id: PaneId,
}

impl Workspace {
    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn focused(&self) -> Option<PaneId> {
        self.tab().map(|t| t.focused)
    }

    fn next_id(&mut self) -> PaneId {
        self.last_id += 1;
        self.last_id
    }

    /// Añade una pestaña detrás de la activa y la activa.
    pub fn new_tab(&mut self) -> PaneId {
        let id = self.next_id();
        let at = if self.tabs.is_empty() { 0 } else { self.active + 1 };
        self.tabs.insert(at, Tab { root: Node::Leaf(id), focused: id, name: None, zoomed: false });
        self.active = at;
        id
    }

    /// Divide el panel con foco; el nuevo recibe el foco.
    pub fn split(&mut self, axis: Axis) -> Option<PaneId> {
        self.tabs.get(self.active)?;
        let id = self.next_id();
        let tab = &mut self.tabs[self.active];
        tab.zoomed = false;
        tab.root.split(tab.focused, axis, id).then(|| {
            tab.focused = id;
            id
        })
    }

    pub fn close(&mut self, id: PaneId) -> Closed {
        let Some(index) = self.tabs.iter().position(|t| t.panes().contains(&id)) else { return Closed::Unknown };
        let tab = &mut self.tabs[index];
        let panes = tab.panes();
        match tab.root.clone().without(id) {
            Some(root) => {
                if tab.focused == id {
                    // El foco pasa al panel anterior, o al siguiente si era el primero.
                    let at = panes.iter().position(|p| *p == id).unwrap_or(0);
                    tab.focused = if at > 0 { panes[at - 1] } else { panes[1] };
                }
                tab.root = root;
                tab.zoomed = false;
                Closed::Pane
            }
            None => {
                self.tabs.remove(index);
                if self.active > index || self.active >= self.tabs.len() {
                    self.active = self.active.saturating_sub(1);
                }
                if self.tabs.is_empty() { Closed::Everything } else { Closed::Tab }
            }
        }
    }

    pub fn focus(&mut self, id: PaneId) {
        if let Some(tab) = self.tabs.get_mut(self.active)
            && tab.panes().contains(&id)
        {
            tab.focused = id;
        }
    }

    /// Amplía el panel con foco o devuelve el reparto. Con un solo panel no hace nada.
    pub fn toggle_zoom(&mut self) -> bool {
        let Some(tab) = self.tabs.get_mut(self.active) else { return false };
        tab.zoomed = !tab.zoomed && tab.panes().len() > 1;
        tab.zoomed
    }

    pub fn select_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active = index;
        }
    }

    /// Cambia una pestaña de sitio; la activa sigue siendo la misma.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() {
            return false;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = match self.active {
            a if a == from => to,
            a if from < a && a <= to => a - 1,
            a if to <= a && a < from => a + 1,
            a => a,
        };
        true
    }

    /// Estado que se puede guardar: pestañas, divisiones, nombres y carpetas.
    pub fn save(&self, sidebar: bool, cwd: impl Fn(PaneId) -> Option<PathBuf>) -> Saved {
        let tabs = self
            .tabs
            .iter()
            .map(|tab| SavedTab {
                name: tab.name.clone(),
                focused: tab.panes().iter().position(|&p| p == tab.focused).unwrap_or(0),
                tree: tab.root.save(&cwd),
            })
            .collect();
        Saved { version: Saved::VERSION, active: self.active, sidebar, tabs }
    }

    /// Reconstruye un estado guardado y devuelve la carpeta de cada panel por abrir.
    pub fn restore(saved: &Saved) -> (Self, Vec<(PaneId, Option<PathBuf>)>) {
        fn build(node: &SavedNode, w: &mut Workspace, panes: &mut Vec<(PaneId, Option<PathBuf>)>, depth: usize) -> Option<Node> {
            if depth > 12 || panes.len() >= MAX_RESTORED {
                return None;
            }
            let axis = match node.axis.as_deref() {
                Some("columns") => Axis::Columns,
                Some("rows") => Axis::Rows,
                Some(_) => return None,
                None => {
                    let id = w.next_id();
                    panes.push((id, node.cwd.as_ref().map(PathBuf::from)));
                    return Some(Node::Leaf(id));
                }
            };
            let [a, b] = node.children.as_slice() else { return None };
            let ratio = node.ratio.filter(|r| r.is_finite()).map(|r| r.clamp(MIN_SHARE, 1.0 - MIN_SHARE));
            match (build(a, w, panes, depth + 1), build(b, w, panes, depth + 1)) {
                (Some(a), Some(b)) => Some(Node::Split(axis, Box::new(a), Box::new(b), ratio)),
                (only, None) | (None, only) => only,
            }
        }
        let (mut workspace, mut panes) = (Self::default(), Vec::new());
        for tab in &saved.tabs {
            let Some(root) = build(&tab.tree, &mut workspace, &mut panes, 0) else { continue };
            let mut ids = Vec::new();
            root.ids(&mut ids);
            let focused = ids.get(tab.focused).copied().unwrap_or(ids[0]);
            let name = tab.name.as_ref().map(|n| n.chars().filter(|c| !c.is_control()).take(64).collect());
            workspace.tabs.push(Tab { root, focused, name, zoomed: false });
        }
        workspace.active = saved.active.min(workspace.tabs.len().saturating_sub(1));
        (workspace, panes)
    }

    /// Avanza o retrocede de pestaña dando la vuelta.
    pub fn cycle_tab(&mut self, step: isize) {
        if !self.tabs.is_empty() {
            self.active = (self.active as isize + step).rem_euclid(self.tabs.len() as isize) as usize;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ampliar_un_panel_conserva_el_reparto() {
        let area = Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
        let mut w = Workspace::default();
        let first = w.new_tab();
        assert!(!w.toggle_zoom(), "con un solo panel no hay nada que ampliar");
        let second = w.split(Axis::Columns).unwrap();
        let before = w.tabs[0].layout(area, 2.0);
        assert!(w.toggle_zoom());
        assert_eq!(w.tabs[0].layout(area, 2.0), vec![(second, area)]);
        assert_eq!(w.tabs[0].visible(), vec![second]);
        assert!(w.tabs[0].dividers(area, 2.0).is_empty());
        assert_eq!(w.tabs[0].neighbor(area, Direction::Left), Some(first));
        w.focus(first);
        assert_eq!(w.tabs[0].visible(), vec![first], "la ampliación sigue al foco");
        assert!(!w.toggle_zoom());
        assert_eq!(w.tabs[0].layout(area, 2.0), before);
        w.toggle_zoom();
        w.split(Axis::Rows);
        assert!(!w.tabs[0].zoomed, "al dividir se ve todo");
        w.toggle_zoom();
        w.close(first);
        assert!(!w.tabs[0].zoomed);
    }

    const AREA: Rect = Rect { x: 0.0, y: 0.0, w: 301.0, h: 201.0 };

    fn rect_of(w: &Workspace, id: PaneId) -> Rect {
        w.tab().unwrap().layout(AREA, 1.0).into_iter().find(|(p, _)| *p == id).unwrap().1
    }

    #[test]
    fn dividir_reparte_por_igual() {
        let mut w = Workspace::default();
        let a = w.new_tab();
        let b = w.split(Axis::Columns).unwrap();
        let c = w.split(Axis::Columns).unwrap();
        assert_eq!(w.focused(), Some(c));
        let widths: Vec<f32> = [a, b, c].iter().map(|&id| rect_of(&w, id).w).collect();
        assert!(widths.iter().all(|v| (v - 99.7).abs() < 1.1), "{widths:?}");
        let d = w.split(Axis::Rows).unwrap();
        assert_eq!(rect_of(&w, d).x, rect_of(&w, c).x);
        assert_eq!(rect_of(&w, c).h, 100.0);
        assert_eq!(rect_of(&w, d), Rect { y: 101.0, ..rect_of(&w, d) });
    }

    #[test]
    fn vecinos() {
        let mut w = Workspace::default();
        let a = w.new_tab();
        let b = w.split(Axis::Columns).unwrap();
        let c = w.split(Axis::Rows).unwrap();
        let go = |w: &Workspace, d| w.tab().unwrap().neighbor(AREA, d);
        assert_eq!(go(&w, Direction::Up), Some(b));
        assert_eq!(go(&w, Direction::Left), Some(a));
        assert_eq!(go(&w, Direction::Right), None);
        w.focus(a);
        assert!(matches!(go(&w, Direction::Right), Some(id) if id == b || id == c));
    }

    #[test]
    fn cerrar_paneles_y_pestanas() {
        let mut w = Workspace::default();
        let a = w.new_tab();
        let b = w.split(Axis::Columns).unwrap();
        let other = w.new_tab();
        assert_eq!(w.active, 1);
        w.select_tab(0);
        assert_eq!(w.close(b), Closed::Pane);
        assert_eq!(w.focused(), Some(a));
        assert_eq!(rect_of(&w, a), AREA);
        // Cerrar una pestaña anterior a la activa mantiene la activa.
        w.select_tab(1);
        assert_eq!(w.close(a), Closed::Tab);
        assert_eq!((w.active, w.focused()), (0, Some(other)));
        assert_eq!(w.close(99), Closed::Unknown);
        assert_eq!(w.close(other), Closed::Everything);
        assert_eq!(w.focused(), None);
        assert_eq!(w.split(Axis::Rows), None);
    }

    #[test]
    fn separadores_arrastrables() {
        let mut w = Workspace::default();
        let a = w.new_tab();
        let b = w.split(Axis::Columns).unwrap();
        let c = w.split(Axis::Rows).unwrap();
        let dividers = w.tab().unwrap().dividers(AREA, 1.0);
        assert_eq!(dividers.len(), 2);
        assert_eq!(dividers[0].line, Rect { x: 150.0, y: 0.0, w: 1.0, h: 201.0 });
        assert_eq!((dividers[1].axis, dividers[1].path.clone()), (Axis::Rows, vec![true]));
        assert!(w.tabs[0].set_divider(&dividers[0], Some((75.0, 0.0))));
        assert_eq!((rect_of(&w, a).w, rect_of(&w, b).x), (75.0, 76.0));
        w.tabs[0].set_divider(&dividers[0], Some((-50.0, 0.0)));
        assert_eq!(rect_of(&w, a).w, 24.0, "no desaparece ningún panel");
        assert!(w.tabs[0].set_divider(&dividers[0], None));
        assert_eq!(rect_of(&w, a).w, 150.0);
        // Cerrar un panel conserva el reparto de lo demás.
        w.tabs[0].set_divider(&dividers[0], Some((75.0, 0.0)));
        w.close(c);
        assert_eq!(rect_of(&w, a).w, 75.0);
    }

    #[test]
    fn mover_pestanas() {
        let mut w = Workspace::default();
        let ids: Vec<PaneId> = (0..4).map(|_| w.new_tab()).collect();
        let order = |w: &Workspace| w.tabs.iter().map(|t| t.focused).collect::<Vec<_>>();
        w.select_tab(1);
        assert!(w.move_tab(0, 2));
        assert_eq!(order(&w), [ids[1], ids[2], ids[0], ids[3]]);
        assert_eq!(w.focused(), Some(ids[1]));
        assert!(w.move_tab(0, 3));
        assert_eq!((w.active, w.focused()), (3, Some(ids[1])));
        assert!(!w.move_tab(1, 1) && !w.move_tab(9, 0));
    }

    #[test]
    fn guardar_y_restaurar() {
        let mut w = Workspace::default();
        let a = w.new_tab();
        w.split(Axis::Columns).unwrap();
        w.split(Axis::Rows).unwrap();
        w.new_tab();
        w.select_tab(0);
        w.focus(a);
        w.tabs[0].name = Some("api".into());
        let divider = w.tabs[0].dividers(AREA, 1.0).remove(0);
        w.tabs[0].set_divider(&divider, Some((60.0, 0.0)));
        let saved = w.save(true, |id| Some(PathBuf::from(format!("/p{id}"))));
        let text = saved.to_text().unwrap();
        let (back, panes) = Workspace::restore(&Saved::from_text(&text).unwrap());
        assert_eq!(panes.len(), 4);
        assert_eq!(back.save(true, |id| panes.iter().find(|p| p.0 == id)?.1.clone()), saved);
        // Un archivo manipulado no abre cientos de paneles ni se rompe.
        let mut huge = saved.clone();
        huge.tabs = vec![huge.tabs[0].clone(); 100];
        huge.active = 999;
        let (back, panes) = Workspace::restore(&huge);
        assert!(panes.len() <= MAX_RESTORED && back.active < back.tabs.len());
        assert_eq!(Saved::from_text("version = 9"), None);
        assert_eq!(Saved::from_text("basura ["), None);
    }

    #[test]
    fn recorrer_pestanas() {
        let mut w = Workspace::default();
        w.new_tab();
        w.new_tab();
        w.new_tab();
        w.cycle_tab(1);
        assert_eq!(w.active, 0);
        w.cycle_tab(-1);
        assert_eq!(w.active, 2);
        // La nueva se coloca detrás de la activa.
        w.select_tab(0);
        let id = w.new_tab();
        assert_eq!((w.active, w.tabs[1].focused), (1, id));
    }
}
