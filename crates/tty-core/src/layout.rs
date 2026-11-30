//! Pestañas y divisiones. Solo geometría y orden: no sabe de sesiones ni de ventana.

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
    Split(Axis, Box<Node>, Box<Node>),
}

impl Node {
    fn ids(&self, out: &mut Vec<PaneId>) {
        match self {
            Self::Leaf(id) => out.push(*id),
            Self::Split(_, a, b) => {
                a.ids(out);
                b.ids(out);
            }
        }
    }

    /// Cuántas columnas o filas de paneles ocupa en un eje; reparte el espacio por igual.
    fn weight(&self, axis: Axis) -> f32 {
        match self {
            Self::Split(own, a, b) if *own == axis => a.weight(axis) + b.weight(axis),
            _ => 1.0,
        }
    }

    fn split(&mut self, target: PaneId, axis: Axis, new: PaneId) -> bool {
        match self {
            Self::Leaf(id) if *id == target => {
                *self = Self::Split(axis, Box::new(Self::Leaf(target)), Box::new(Self::Leaf(new)));
                true
            }
            Self::Leaf(_) => false,
            Self::Split(_, a, b) => a.split(target, axis, new) || b.split(target, axis, new),
        }
    }

    /// Árbol sin la hoja indicada; `None` si no queda nada.
    fn without(self, target: PaneId) -> Option<Self> {
        match self {
            Self::Leaf(id) => (id != target).then_some(Self::Leaf(id)),
            Self::Split(axis, a, b) => match (a.without(target), b.without(target)) {
                (Some(a), Some(b)) => Some(Self::Split(axis, Box::new(a), Box::new(b))),
                (only, None) | (None, only) => only,
            },
        }
    }

    fn place(&self, area: Rect, gap: f32, out: &mut Vec<(PaneId, Rect)>) {
        match self {
            Self::Leaf(id) => out.push((*id, area)),
            Self::Split(axis, a, b) => {
                let share = a.weight(*axis) / (a.weight(*axis) + b.weight(*axis));
                let (first, second) = match axis {
                    Axis::Columns => {
                        let w = ((area.w - gap) * share).round().max(0.0);
                        (Rect { w, ..area }, Rect { x: area.x + w + gap, w: (area.w - w - gap).max(0.0), ..area })
                    }
                    Axis::Rows => {
                        let h = ((area.h - gap) * share).round().max(0.0);
                        (Rect { h, ..area }, Rect { y: area.y + h + gap, h: (area.h - h - gap).max(0.0), ..area })
                    }
                };
                a.place(first, gap, out);
                b.place(second, gap, out);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    root: Node,
    pub focused: PaneId,
}

impl Tab {
    pub fn panes(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        self.root.ids(&mut out);
        out
    }

    pub fn layout(&self, area: Rect, gap: f32) -> Vec<(PaneId, Rect)> {
        let mut out = Vec::new();
        self.root.place(area, gap, &mut out);
        out
    }

    /// Panel contiguo en una dirección: el más cercano que se solape en el otro eje.
    pub fn neighbor(&self, area: Rect, direction: Direction) -> Option<PaneId> {
        let rects = self.layout(area, 1.0);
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
        self.tabs.insert(at, Tab { root: Node::Leaf(id), focused: id });
        self.active = at;
        id
    }

    /// Divide el panel con foco; el nuevo recibe el foco.
    pub fn split(&mut self, axis: Axis) -> Option<PaneId> {
        self.tabs.get(self.active)?;
        let id = self.next_id();
        let tab = &mut self.tabs[self.active];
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

    pub fn select_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active = index;
        }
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
