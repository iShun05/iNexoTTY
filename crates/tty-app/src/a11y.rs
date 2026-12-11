//! Árbol de accesibilidad (AccessKit). La interfaz se dibuja con wgpu, así que
//! los lectores de pantalla solo ven lo que se describe aquí.

use accesskit::{Action, Live, Node, NodeId, Rect, Role, TreeId, TreeInfo, TreeUpdate};
use tty_core::layout::PaneId;

const ROOT: NodeId = NodeId(0);
const TABS: NodeId = NodeId(1);
const NOTICE: NodeId = NodeId(2);
const PALETTE: NodeId = NodeId(3);
const QUERY: NodeId = NodeId(4);
const LIST: NodeId = NodeId(5);
const TAB: u64 = 0x1000;
const OPTION: u64 = 0x2000;
const PANE: u64 = 0x1_0000;

pub struct PaneInfo {
    pub id: PaneId,
    pub name: String,
    /// Pantalla visible, una fila por línea.
    pub text: String,
    pub focused: bool,
    /// x, y, ancho y alto en píxeles de la ventana.
    pub bounds: [f64; 4],
}

#[derive(Default)]
pub struct Snapshot {
    pub title: String,
    /// Título de cada pestaña y si es la activa.
    pub tabs: Vec<(String, bool)>,
    pub panes: Vec<PaneInfo>,
    /// Texto, opciones y la elegida.
    pub palette: Option<(String, Vec<String>, usize)>,
    pub notice: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Target {
    Tab(usize),
    Pane(PaneId),
}

/// Qué elemento de la interfaz es el nodo pedido por el lector de pantalla.
pub fn target(id: NodeId) -> Option<Target> {
    match id.0 {
        n if n >= PANE => Some(Target::Pane((n - PANE) as PaneId)),
        n if (TAB..OPTION).contains(&n) => Some(Target::Tab((n - TAB) as usize)),
        _ => None,
    }
}

fn node(role: Role, label: &str) -> Node {
    let mut node = Node::new(role);
    node.set_label(label);
    node
}

pub fn tree(s: &Snapshot) -> TreeUpdate {
    let mut nodes = Vec::new();
    let mut root = node(Role::Window, &s.title);
    let mut children = vec![TABS];

    let mut tabs = node(Role::TabList, "Pestañas");
    tabs.set_children((0..s.tabs.len() as u64).map(|i| NodeId(TAB + i)).collect::<Vec<_>>());
    nodes.push((TABS, tabs));
    for (i, (title, selected)) in s.tabs.iter().enumerate() {
        let mut tab = node(Role::Tab, title);
        tab.set_selected(*selected);
        tab.add_action(Action::Click);
        tab.add_action(Action::Focus);
        nodes.push((NodeId(TAB + i as u64), tab));
    }

    let mut focus = ROOT;
    for pane in &s.panes {
        let id = NodeId(PANE + u64::from(pane.id));
        let mut node = node(Role::Terminal, &pane.name);
        node.set_value(pane.text.as_str());
        node.set_bounds(Rect { x0: pane.bounds[0], y0: pane.bounds[1], x1: pane.bounds[0] + pane.bounds[2], y1: pane.bounds[1] + pane.bounds[3] });
        node.add_action(Action::Focus);
        node.add_action(Action::Click);
        nodes.push((id, node));
        children.push(id);
        if pane.focused {
            focus = id;
        }
    }

    if let Some(text) = &s.notice {
        let mut notice = node(Role::Label, text);
        notice.set_live(Live::Polite);
        nodes.push((NOTICE, notice));
        children.push(NOTICE);
    }

    if let Some((query, options, selected)) = &s.palette {
        let mut dialog = node(Role::Dialog, "Paleta de órdenes");
        dialog.set_children(vec![QUERY, LIST]);
        nodes.push((PALETTE, dialog));
        let mut input = node(Role::TextInput, "Buscar orden");
        input.set_value(query.as_str());
        nodes.push((QUERY, input));
        let mut list = node(Role::ListBox, "Órdenes");
        list.set_children((0..options.len() as u64).map(|i| NodeId(OPTION + i)).collect::<Vec<_>>());
        nodes.push((LIST, list));
        for (i, label) in options.iter().enumerate() {
            let mut option = node(Role::ListBoxOption, label);
            option.set_selected(i == *selected);
            option.set_position_in_set(i);
            option.set_size_of_set(options.len());
            nodes.push((NodeId(OPTION + i as u64), option));
        }
        children.push(PALETTE);
        focus = QUERY;
    }

    root.set_children(children);
    nodes.push((ROOT, root));
    TreeUpdate { nodes, tree: Some(TreeInfo::new(ROOT)), tree_id: TreeId::ROOT, focus }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Snapshot {
        Snapshot {
            title: "iNexoTTY".into(),
            tabs: vec![("zsh".into(), false), ("vim".into(), true)],
            panes: vec![PaneInfo { id: 7, name: "vim".into(), text: "hola\nmundo".into(), focused: true, bounds: [0.0, 40.0, 800.0, 500.0] }],
            palette: None,
            notice: None,
        }
    }

    #[test]
    fn ids_unicos_y_foco_en_el_panel() {
        let update = tree(&sample());
        let mut ids: Vec<u64> = update.nodes.iter().map(|(id, _)| id.0).collect();
        let total = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), total);
        assert_eq!(update.focus, NodeId(PANE + 7));
        let tab = update.nodes.iter().find(|(id, _)| id.0 == TAB + 1).unwrap();
        assert_eq!(tab.1.is_selected(), Some(true));
        let pane = update.nodes.iter().find(|(id, _)| id.0 == PANE + 7).unwrap();
        assert_eq!(pane.1.value(), Some("hola\nmundo"));
    }

    #[test]
    fn la_paleta_toma_el_foco_y_los_destinos_se_resuelven() {
        let mut s = sample();
        s.palette = Some(("pes".into(), vec!["Nueva pestaña".into(), "Cerrar pestaña".into()], 1));
        let update = tree(&s);
        assert_eq!(update.focus, QUERY);
        let option = update.nodes.iter().find(|(id, _)| id.0 == OPTION + 1).unwrap();
        assert_eq!(option.1.is_selected(), Some(true));
        assert_eq!(target(NodeId(TAB + 1)), Some(Target::Tab(1)));
        assert_eq!(target(NodeId(PANE + 7)), Some(Target::Pane(7)));
        assert_eq!(target(QUERY), None);
        assert_eq!(target(NodeId(OPTION)), None);
    }
}
