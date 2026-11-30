//! Ventana: pestañas, paneles, entrada y dibujo.

use std::{
    collections::HashMap,
    error::Error,
    path::PathBuf,
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

use tty_config::{Config, THEMES, Theme};
use tty_core::{
    agents::{self, Agent, Entry, Filter, Row as SideRow, State as AgentState},
    environment::inherited_to_remove,
    input::{Key, MouseAction, MouseButton as Button, Mods, encode_key, encode_mouse, encode_paste, paste_needs_confirmation},
    layout::{Axis, Closed, Direction, PaneId, Rect, Workspace},
    palette::{Action, Palette},
    search::columns_in_row,
    selection::{Point, Selector},
    session::{Session, Status},
};
use tty_pty::Command;
use tty_render::{Fonts, GridRenderer, Scene, Sidebar, TabLabel};
use tty_vt::{Frame, MouseMode, Size};
use tty_vt_ghostty::GhosttyEngine;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    keyboard::{Key as WKey, KeyCode, NamedKey, PhysicalKey},
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy},
    keyboard::ModifiersState,
    platform::modifier_supplement::KeyEventExtModifierSupplement,
    window::{CursorIcon, Window, WindowId},
};

use crate::keys;

/// Plazo para repetir la orden y confirmar un pegado o un cierre.
const CONFIRM: Duration = Duration::from_secs(5);
/// Tamaño mínimo de un panel que se quiere dividir.
const MIN_SPLIT_COLS: u16 = 20;
const MIN_SPLIT_ROWS: u16 = 6;
/// Retraso entre comprobaciones del programa en primer plano de cada panel.
const POLL: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub enum Event {
    /// La sesión de un panel tiene pantalla nueva.
    Session(PaneId),
    /// El archivo de configuración cambió.
    Config,
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: GridRenderer,
}

struct State {
    gpu: Gpu,
    // Debe soltarse después de la superficie.
    window: Arc<Window>,
}

struct PaneState {
    session: Session,
    frame: Frame,
    status: Status,
    size: Size,
    area: Rect,
    selector: Selector,
    agent: Option<Agent>,
    agent_state: Option<AgentState>,
    /// Desde cuándo está en el estado actual.
    since: Instant,
    last_input: Option<Instant>,
    /// Nombre del proyecto, recalculado al cambiar de directorio.
    project: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Closing {
    Pane(PaneId),
    Window,
}

pub struct App {
    started: Instant,
    /// Modo de medición: sale tras el primer fotograma con texto.
    bench: bool,
    first_frame_reported: bool,
    proxy: EventLoopProxy<Event>,
    fonts: Option<JoinHandle<Fonts>>,
    config_path: Option<PathBuf>,
    config: Config,
    config_error: Option<String>,
    // Mantiene vivo el observador del archivo.
    _watcher: Option<Box<dyn std::any::Any>>,
    state: Option<State>,
    workspace: Workspace,
    panes: HashMap<PaneId, PaneState>,
    palette: Option<Palette>,
    /// Búsqueda abierta: panel y texto.
    search: Option<(PaneId, String)>,
    /// Tema elegido desde la paleta; se olvida al recargar la configuración.
    theme_choice: Option<usize>,
    sidebar: bool,
    filter: Filter,
    side_query: String,
    side_searching: bool,
    side_scroll: usize,
    installed: Vec<Agent>,
    home: PathBuf,
    /// Próxima comprobación de agentes; sin barra ni salida reciente no hay ninguna.
    poll_at: Option<Instant>,
    modifiers: ModifiersState,
    focused: bool,
    preedit: String,
    mouse: PhysicalPosition<f64>,
    /// Botón pulsado y panel donde empezó (para arrastres).
    mouse_down: Option<(Button, PaneId)>,
    mouse_cell: (u16, u16),
    scroll_rest: f64,
    pending_paste: Option<(Instant, PaneId, String)>,
    pending_close: Option<(Instant, Closing)>,
    zoom: f32,
    error: Option<String>,
}

impl App {
    pub fn new(started: Instant, proxy: EventLoopProxy<Event>) -> Self {
        // Cargar las fuentes tarda: se hace mientras se crea la ventana.
        let fonts = std::thread::spawn(Fonts::new);
        let config_path = tty_config::default_path();
        let (config, config_error) = match config_path.as_deref().map(tty_config::load) {
            Some(Ok(config)) => (config, None),
            Some(Err(error)) => (Config::default(), Some(error)),
            None => (Config::default(), None),
        };
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let directories = agents::search_directories(&home, &std::env::var("PATH").unwrap_or_default());
        Self {
            started,
            bench: std::env::var_os("INEXOTTY_BENCH").is_some(),
            first_frame_reported: false,
            proxy,
            fonts: Some(fonts),
            config_path,
            config,
            config_error,
            _watcher: None,
            state: None,
            workspace: Workspace::default(),
            panes: HashMap::new(),
            palette: None,
            search: None,
            theme_choice: None,
            sidebar: false,
            filter: Filter::All,
            side_query: String::new(),
            side_searching: false,
            side_scroll: 0,
            installed: Agent::ALL.into_iter().filter(|a| a.installed(&directories)).collect(),
            home,
            poll_at: None,
            modifiers: ModifiersState::empty(),
            focused: true,
            preedit: String::new(),
            mouse: PhysicalPosition::new(0.0, 0.0),
            mouse_down: None,
            mouse_cell: (0, 0),
            scroll_rest: 0.0,
            pending_paste: None,
            pending_close: None,
            zoom: 0.0,
            error: None,
        }
    }

    pub fn into_result(self) -> Result<(), Box<dyn Error>> {
        self.error.map_or(Ok(()), |e| Err(e.into()))
    }

    fn command(&self, cwd: Option<PathBuf>) -> Command {
        let mut command = Command::default();
        if let Some((program, args)) = self.config.shell.split_first() {
            command.program = Some(program.clone());
            command.args = args.to_vec();
        }
        command.cwd = cwd.filter(|d| d.is_dir()).or_else(|| std::env::var_os("HOME").map(PathBuf::from));
        let inherited: Vec<String> = std::env::vars_os().filter_map(|(k, _)| k.into_string().ok()).collect();
        command.env_remove = inherited_to_remove(inherited.iter().map(String::as_str));
        command.env = vec![
            ("COLORTERM".into(), "truecolor".into()),
            ("TERM_PROGRAM".into(), "iNexoTTY".into()),
            ("TERM_PROGRAM_VERSION".into(), crate::VERSION.into()),
        ];
        // Las apps abiertas desde el Finder no heredan el idioma; sin UTF-8 fallan los acentos.
        if ["LC_ALL", "LC_CTYPE", "LANG"].iter().all(|k| std::env::var_os(k).is_none()) {
            command.env.push(("LANG".into(), "es_ES.UTF-8".into()));
        }
        command
    }

    fn font(&self) -> tty_config::Font {
        let mut font = self.config.font.clone();
        font.size = (font.size + self.zoom).clamp(6.0, 96.0);
        font
    }

    fn theme(&self) -> Theme {
        self.theme_choice
            .and_then(|i| Theme::preset(THEMES[i % THEMES.len()]))
            .unwrap_or_else(|| self.config.theme.clone())
    }

    fn init(&mut self, event_loop: &ActiveEventLoop) -> Result<State, Box<dyn Error>> {
        let attributes = Window::default_attributes()
            .with_title("iNexoTTY")
            .with_inner_size(LogicalSize::new(880.0, 560.0))
            .with_min_inner_size(LogicalSize::new(240.0, 120.0))
            .with_theme(Some(winit::window::Theme::Dark));
        let window = Arc::new(event_loop.create_window(attributes)?);
        window.set_ime_allowed(true);
        window.set_cursor(CursorIcon::Text);
        self.apply_option_key(&window);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(event_loop.owned_display_handle()),
        ));
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            power_preference: wgpu::PowerPreference::LowPower,
            ..Default::default()
        }))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))?;
        let physical = window.inner_size();
        let config = surface
            .get_default_config(&adapter, physical.width.max(1), physical.height.max(1))
            .ok_or("la superficie gráfica no es compatible")?;
        surface.configure(&device, &config);
        let fonts = self.fonts.take().and_then(|h| h.join().ok()).unwrap_or_else(Fonts::new);
        let renderer = GridRenderer::new(
            &device,
            &queue,
            config.format,
            fonts,
            self.font(),
            self.theme(),
            window.scale_factor() as f32,
        );
        if let Some(path) = &self.config_path {
            let proxy = self.proxy.clone();
            self._watcher = tty_config::watch(path, move || {
                let _ = proxy.send_event(Event::Config);
            })
            .map(|w| Box::new(w) as Box<dyn std::any::Any>);
        }
        window.request_redraw();
        Ok(State { gpu: Gpu { device, queue, surface, config, renderer }, window })
    }

    fn apply_option_key(&self, window: &Window) {
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::{OptionAsAlt, WindowExtMacOS};
            window.set_option_as_alt(if self.config.option_as_alt { OptionAsAlt::Both } else { OptionAsAlt::None });
        }
        #[cfg(not(target_os = "macos"))]
        let _ = window;
    }

    fn redraw(&self) {
        if let Some(state) = &self.state {
            state.window.request_redraw();
        }
    }

    /// Ancho de la barra lateral; se oculta sola si la ventana es muy estrecha.
    fn side_width(&self) -> f32 {
        let Some(state) = &self.state else { return 0.0 };
        let width = state.gpu.renderer.sidebar_width();
        if self.sidebar && (state.window.inner_size().width as f32) > width * 1.6 { width } else { 0.0 }
    }

    /// Zona de paneles: la ventana menos las barras lateral y de pestañas.
    fn content_area(&self) -> Option<Rect> {
        let state = self.state.as_ref()?;
        let size = state.window.inner_size();
        let bar = if self.workspace.tabs.len() > 1 { state.gpu.renderer.tab_bar_height() } else { 0.0 };
        let left = self.side_width();
        Some(Rect { x: left, y: bar, w: (size.width as f32 - left).max(1.0), h: (size.height as f32 - bar).max(1.0) })
    }

    /// Coloca los paneles de la pestaña activa y ajusta sus rejillas.
    fn relayout(&mut self) {
        let Some(area) = self.content_area() else { return };
        let Some(state) = &self.state else { return };
        let gap = (state.window.scale_factor() as f32).max(1.0).round();
        for (id, rect) in self.workspace.tab().map(|t| t.layout(area, gap)).unwrap_or_default() {
            let Some(pane) = self.panes.get_mut(&id) else { continue };
            let size = grid_size(rect, &state.gpu.renderer);
            pane.area = rect;
            if size != pane.size {
                pane.size = size;
                pane.session.resize(size);
                pane.selector.clear();
            }
        }
        state.window.request_redraw();
    }

    fn reconfigure(&mut self) {
        let (font, theme) = (self.font(), self.theme());
        if let Some(state) = &mut self.state {
            state.gpu.renderer.configure(font, theme, state.window.scale_factor() as f32);
        }
        self.relayout();
    }

    fn reload_config(&mut self) {
        let Some(path) = &self.config_path else { return };
        match tty_config::load(path) {
            Ok(config) => {
                self.config = config;
                self.config_error = None;
                self.theme_choice = None;
                if let Some(state) = &self.state {
                    self.apply_option_key(&state.window);
                }
                self.reconfigure();
            }
            // Se conserva la configuración anterior.
            Err(error) => {
                self.config_error = Some(error);
                self.redraw();
            }
        }
    }

    /// Lanza la sesión de un panel recién creado en el árbol.
    fn spawn_pane(&mut self, id: PaneId, cwd: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
        // El programa arranca ya con el tamaño que tendrá su panel.
        let planned = self.content_area().zip(self.workspace.tab()).and_then(|(area, tab)| {
            let rect = tab.layout(area, 1.0).into_iter().find(|(pane, _)| *pane == id)?.1;
            Some(grid_size(rect, &self.state.as_ref()?.gpu.renderer))
        });
        let size = planned.unwrap_or(Size { cols: 80, rows: 24 });
        let (proxy, scrollback) = (self.proxy.clone(), self.config.scrollback);
        let session = Session::spawn(
            self.command(cwd),
            size,
            move |size| GhosttyEngine::new(size, scrollback).map_err(|e| e.to_string()),
            move || {
                let _ = proxy.send_event(Event::Session(id));
            },
        )?;
        let pane = PaneState {
            session,
            frame: Frame::default(),
            status: Status::default(),
            size,
            area: Rect::default(),
            selector: Selector::default(),
            agent: None,
            agent_state: None,
            since: Instant::now(),
            last_input: None,
            project: agents::project_name(&self.home, &self.home),
        };
        self.panes.insert(id, pane);
        Ok(())
    }

    fn focused_pane(&self) -> Option<&PaneState> {
        self.panes.get(&self.workspace.focused()?)
    }

    fn focused_pane_mut(&mut self) -> Option<&mut PaneState> {
        self.panes.get_mut(&self.workspace.focused()?)
    }

    fn open(&mut self, split: Option<Axis>) {
        let cwd = self.focused_pane().and_then(|p| p.status.cwd.clone());
        let id = match split {
            None => Some(self.workspace.new_tab()),
            Some(axis) => {
                let fits = self.focused_pane().is_some_and(|p| match axis {
                    Axis::Columns => p.size.cols >= MIN_SPLIT_COLS,
                    Axis::Rows => p.size.rows >= MIN_SPLIT_ROWS,
                });
                if fits { self.workspace.split(axis) } else { None }
            }
        };
        let Some(id) = id else { return };
        match self.spawn_pane(id, cwd) {
            Ok(()) => {
                self.report_focus_change();
                self.relayout();
            }
            Err(error) => {
                self.workspace.close(id);
                self.config_error = Some(format!("no se pudo abrir la shell: {error}"));
                self.relayout();
            }
        }
    }

    /// Cierra un panel; si tiene un programa en marcha pide repetir la orden.
    fn close_pane(&mut self, event_loop: &ActiveEventLoop, id: PaneId) {
        let busy = self.panes.get(&id).is_some_and(|p| p.session.busy());
        if busy && !self.confirmed(Closing::Pane(id)) {
            return;
        }
        self.remove_pane(event_loop, id);
    }

    fn remove_pane(&mut self, event_loop: &ActiveEventLoop, id: PaneId) {
        let closed = self.workspace.close(id);
        self.panes.remove(&id);
        match closed {
            Closed::Everything => event_loop.exit(),
            Closed::Unknown => {}
            Closed::Pane | Closed::Tab => self.relayout(),
        }
    }

    fn close_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.panes.values().any(|p| p.session.busy()) && !self.confirmed(Closing::Window) {
            return;
        }
        event_loop.exit();
    }

    fn confirmed(&mut self, what: Closing) -> bool {
        if self.pending_close.is_some_and(|(at, pending)| pending == what && at.elapsed() < CONFIRM) {
            self.pending_close = None;
            return true;
        }
        self.pending_close = Some((Instant::now(), what));
        self.redraw();
        false
    }

    /// Avisa a los programas que piden saber si tienen el foco.
    fn report_focus(&self, id: Option<PaneId>, focused: bool) {
        if let Some(pane) = id.and_then(|id| self.panes.get(&id))
            && pane.status.modes.focus_events
        {
            pane.session.input(if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
        }
    }

    /// Actualiza qué agente hay en cada panel y su estado. Devuelve si algo cambió.
    fn poll_agents(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        for pane in self.panes.values_mut() {
            let agent = pane.session.foreground().and_then(|argv| Agent::detect(&argv));
            pane.status.last_output = pane.session.status().last_output;
            let state = agent.map(|_| agents::classify(now, pane.status.last_output, pane.last_input));
            if agent != pane.agent || state != pane.agent_state {
                pane.agent = agent;
                pane.agent_state = state;
                pane.since = now;
                changed = true;
            }
        }
        changed
    }

    /// Hay motivo para volver a mirar: barra visible o un agente que aún trabaja.
    fn needs_poll(&self) -> bool {
        self.side_width() > 0.0 || self.panes.values().any(|p| p.agent_state == Some(AgentState::Working))
    }

    fn poll_soon(&mut self) {
        self.poll_at.get_or_insert_with(|| Instant::now() + POLL);
    }

    fn title_of(pane: &PaneState) -> String {
        pane.status
            .title
            .clone()
            .filter(|t| !t.is_empty())
            .or_else(|| pane.agent.map(|a| a.name().to_owned()))
            .or_else(|| pane.status.cwd.as_ref()?.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "shell".into())
    }

    fn side_rows(&self) -> Vec<SideRow> {
        let focused = self.workspace.focused();
        let entries: Vec<Entry> = self
            .workspace
            .tabs
            .iter()
            .flat_map(|tab| tab.panes())
            .filter_map(|id| {
                let pane = self.panes.get(&id)?;
                Some(Entry {
                    pane: id,
                    project: pane.project.clone(),
                    title: Self::title_of(pane),
                    agent: pane.agent,
                    state: pane.agent_state,
                    since: pane.agent.map(|_| agents::ago(pane.since.elapsed())).unwrap_or_default(),
                    focused: Some(id) == focused,
                })
            })
            .collect();
        agents::sidebar_rows(&entries, self.filter, &self.side_query, &self.installed)
    }

    fn toggle_sidebar(&mut self) {
        self.sidebar = !self.sidebar;
        self.side_searching = false;
        self.side_scroll = 0;
        if self.sidebar {
            self.poll_agents();
            self.poll_soon();
        } else {
            self.side_query.clear();
            self.filter = Filter::All;
        }
        self.relayout();
    }

    /// Abre una pestaña y escribe en su shell la orden del agente.
    fn launch(&mut self, agent: Agent) {
        let before = self.workspace.focused();
        self.open(None);
        if self.workspace.focused() != before
            && let Some(pane) = self.focused_pane()
        {
            pane.session.input(format!("{}\r", agent.command()).into_bytes());
            self.poll_soon();
        }
    }

    /// Cambia a la pestaña del panel y le da el foco.
    fn go_to(&mut self, id: PaneId) {
        self.refocus(|w, _| {
            if let Some(index) = w.tabs.iter().position(|t| t.panes().contains(&id)) {
                w.select_tab(index);
                w.focus(id);
            }
        });
    }

    fn sidebar_click(&mut self, position: PhysicalPosition<f64>) {
        let Some(state) = &self.state else { return };
        let line = (position.y as f32 / state.gpu.renderer.sidebar_line_height()).max(0.0) as usize + self.side_scroll;
        let (margin, width) = (state.gpu.renderer.margin(), state.gpu.renderer.sidebar_width());
        let rows = self.side_rows();
        let row = agents::row_at(&rows, line).cloned();
        self.side_searching = matches!(row, Some(SideRow::Search));
        match row {
            Some(SideRow::Filters(_)) => {
                let each = (width - 2.0 * margin) / 3.0;
                let index = ((position.x as f32 - margin) / each).clamp(0.0, 2.0) as usize;
                self.filter = Filter::ALL[index];
                self.side_scroll = 0;
            }
            Some(SideRow::Session(entry)) => self.go_to(entry.pane),
            Some(SideRow::Launch(agent)) => self.launch(agent),
            _ => {}
        }
        self.redraw();
    }

    fn sidebar_key(&mut self, event: &KeyEvent) {
        match &event.logical_key {
            WKey::Named(NamedKey::Escape) => {
                self.side_query.clear();
                self.side_searching = false;
            }
            WKey::Named(NamedKey::Enter) => {
                self.side_searching = false;
                let first = self.side_rows().into_iter().find_map(|r| match r {
                    SideRow::Session(e) => Some(e.pane),
                    _ => None,
                });
                if let Some(id) = first {
                    self.go_to(id);
                }
            }
            WKey::Named(NamedKey::Backspace) => {
                self.side_query.pop();
            }
            _ => {
                if let Some(text) = &event.text {
                    self.side_query.extend(text.chars().filter(|c| !c.is_control()));
                }
            }
        }
        self.side_scroll = 0;
        self.redraw();
    }

    fn report_focus_change(&mut self) {
        self.close_search();
        self.preedit.clear();
        self.pending_paste = None;
        self.redraw();
    }

    /// Ejecuta un cambio de foco o pestaña y avisa a los paneles afectados.
    fn refocus(&mut self, change: impl FnOnce(&mut Workspace, Rect)) {
        let Some(area) = self.content_area() else { return };
        let before = self.workspace.focused();
        change(&mut self.workspace, area);
        let after = self.workspace.focused();
        if before != after {
            self.report_focus(before, false);
            self.report_focus(after, true);
            self.report_focus_change();
        }
        self.relayout();
    }

    fn run(&mut self, event_loop: &ActiveEventLoop, action: Action) {
        let go = |direction: Direction| {
            move |w: &mut Workspace, area: Rect| {
                if let Some(id) = w.tab().and_then(|t| t.neighbor(area, direction)) {
                    w.focus(id);
                }
            }
        };
        match action {
            Action::NewTab => self.open(None),
            Action::SplitRight => self.open(Some(Axis::Columns)),
            Action::SplitDown => self.open(Some(Axis::Rows)),
            Action::ClosePane => {
                if let Some(id) = self.workspace.focused() {
                    self.close_pane(event_loop, id);
                }
            }
            Action::NextTab => self.refocus(|w, _| w.cycle_tab(1)),
            Action::PreviousTab => self.refocus(|w, _| w.cycle_tab(-1)),
            Action::FocusLeft => self.refocus(go(Direction::Left)),
            Action::FocusRight => self.refocus(go(Direction::Right)),
            Action::FocusUp => self.refocus(go(Direction::Up)),
            Action::FocusDown => self.refocus(go(Direction::Down)),
            Action::Copy => self.copy(),
            Action::Paste => self.paste(),
            Action::ZoomIn => {
                self.zoom = (self.zoom + 1.0).min(60.0);
                self.reconfigure();
            }
            Action::ZoomOut => {
                self.zoom = (self.zoom - 1.0).max(-8.0);
                self.reconfigure();
            }
            Action::ZoomReset => {
                self.zoom = 0.0;
                self.reconfigure();
            }
            Action::OpenConfig => self.open_config(),
            Action::Search => {
                if let Some(id) = self.workspace.focused()
                    && self.search.as_ref().is_none_or(|s| s.0 != id)
                {
                    self.close_search();
                    self.search = Some((id, String::new()));
                    self.redraw();
                }
            }
            Action::PreviousPrompt | Action::NextPrompt => {
                if let Some(pane) = self.focused_pane() {
                    pane.session.jump_to_prompt(action == Action::PreviousPrompt);
                }
            }
            Action::ToggleSidebar => self.toggle_sidebar(),
            Action::NewClaude => self.launch(Agent::Claude),
            Action::NewCodex => self.launch(Agent::Codex),
            Action::NewAntigravity => self.launch(Agent::Antigravity),
            Action::NewGemini => self.launch(Agent::Gemini),
            Action::NewOpenCode => self.launch(Agent::OpenCode),
            Action::NextTheme => {
                let current = THEMES.iter().position(|&n| n == self.theme().name).unwrap_or(0);
                self.theme_choice = Some((current + 1) % THEMES.len());
                self.reconfigure();
            }
        }
    }

    fn close_search(&mut self) {
        if let Some((id, _)) = self.search.take() {
            if let Some(pane) = self.panes.get(&id) {
                pane.session.end_search();
            }
            self.redraw();
        }
    }

    /// Cambia el texto buscado y vuelve a buscar.
    fn edit_search(&mut self, change: impl FnOnce(&mut String)) {
        let Some((id, query)) = &mut self.search else { return };
        change(query);
        if let Some(pane) = self.panes.get(id) {
            if query.is_empty() {
                pane.session.end_search();
            } else {
                pane.session.find(query, true);
            }
        }
        self.redraw();
    }

    fn search_key(&mut self, event: &KeyEvent) {
        match &event.logical_key {
            WKey::Named(NamedKey::Escape) => self.close_search(),
            WKey::Named(NamedKey::Enter) => {
                let older = !self.modifiers.shift_key();
                if let Some((id, query)) = &self.search
                    && !query.is_empty()
                    && let Some(pane) = self.panes.get(id)
                {
                    pane.session.find(query, older);
                }
            }
            WKey::Named(NamedKey::Backspace) => self.edit_search(|q| {
                q.pop();
            }),
            _ => {
                if let Some(text) = event.text.as_ref().filter(|t| t.chars().all(|c| !c.is_control())) {
                    self.edit_search(|q| q.push_str(text));
                }
            }
        }
    }

    fn mods(&self) -> Mods {
        Mods {
            shift: self.modifiers.shift_key(),
            ctrl: self.modifiers.control_key(),
            alt: self.modifiers.alt_key() && (self.config.option_as_alt || !cfg!(target_os = "macos")),
        }
    }

    /// Envía entrada del usuario al panel con foco: vuelve al final y quita la selección.
    fn send(&mut self, bytes: Vec<u8>) {
        let had_paste = self.pending_paste.take().is_some();
        let had_close = self.pending_close.take().is_some();
        let Some(pane) = self.focused_pane_mut() else { return };
        if pane.status.scroll_offset > 0 {
            pane.session.scroll_to_bottom();
        }
        pane.session.input(bytes);
        pane.last_input = Some(Instant::now());
        if pane.selector.clear() || had_paste || had_close {
            self.redraw();
        }
    }

    fn copy(&mut self) {
        let Some(pane) = self.focused_pane() else { return };
        let Some(selection) = pane.selector.selection else { return };
        let text = selection.text(&pane.frame);
        if let Err(error) = arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
            eprintln!("no se pudo copiar: {error}");
        }
    }

    fn paste(&mut self) {
        let text = match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("no se pudo leer el portapapeles: {error}");
                return;
            }
        };
        let Some(id) = self.workspace.focused() else { return };
        let Some(modes) = self.panes.get(&id).map(|p| p.status.modes) else { return };
        let confirmed = self
            .pending_paste
            .take()
            .is_some_and(|(at, pane, pending)| at.elapsed() < CONFIRM && pane == id && pending == text);
        if !confirmed && self.config.confirm_multiline_paste && paste_needs_confirmation(&text, modes) {
            self.pending_paste = Some((Instant::now(), id, text));
            self.redraw();
            return;
        }
        let bytes = encode_paste(&text, modes);
        self.send(bytes);
    }

    /// Orden asociada a un atajo, si lo es.
    fn shortcut(&self, event: &KeyEvent) -> Option<Option<Action>> {
        let (shift, alt) = (self.modifiers.shift_key(), self.modifiers.alt_key());
        // Ctrl+Tab no depende de la distribución del teclado.
        if self.modifiers.control_key() && event.logical_key == WKey::Named(NamedKey::Tab) {
            return Some(Some(if shift { Action::PreviousTab } else { Action::NextTab }));
        }
        let command = if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key() && shift
        };
        if !command {
            return None;
        }
        if alt {
            let action = match event.logical_key {
                WKey::Named(NamedKey::ArrowLeft) => Some(Action::FocusLeft),
                WKey::Named(NamedKey::ArrowRight) => Some(Action::FocusRight),
                WKey::Named(NamedKey::ArrowUp) => Some(Action::FocusUp),
                WKey::Named(NamedKey::ArrowDown) => Some(Action::FocusDown),
                _ => None,
            };
            return Some(action);
        }
        // Los corchetes se reconocen por posición: en el teclado español requieren Opción.
        match event.physical_key {
            PhysicalKey::Code(KeyCode::BracketLeft) if shift => return Some(Some(Action::PreviousTab)),
            PhysicalKey::Code(KeyCode::BracketRight) if shift => return Some(Some(Action::NextTab)),
            _ => {}
        }
        match event.logical_key {
            WKey::Named(NamedKey::ArrowUp) => return Some(Some(Action::PreviousPrompt)),
            WKey::Named(NamedKey::ArrowDown) => return Some(Some(Action::NextPrompt)),
            _ => {}
        }
        Some(match keys::character(&event.key_without_modifiers()).map(|c| c.to_ascii_lowercase()) {
            Some('f') => Some(Action::Search),
            Some('b') => Some(Action::ToggleSidebar),
            Some('t') => Some(Action::NewTab),
            Some('d') if shift => Some(Action::SplitDown),
            Some('d') => Some(Action::SplitRight),
            Some('w') => Some(Action::ClosePane),
            Some('c') => Some(Action::Copy),
            Some('v') if !event.repeat => Some(Action::Paste),
            Some('+' | '=') => Some(Action::ZoomIn),
            Some('-') => Some(Action::ZoomOut),
            Some('0') => Some(Action::ZoomReset),
            Some(',') => Some(Action::OpenConfig),
            _ => None,
        })
    }

    fn open_config(&mut self) {
        let Some(path) = self.config_path.clone() else { return };
        if let Err(error) = tty_config::ensure_file(&path) {
            self.config_error = Some(format!("no se pudo crear la configuración: {error}"));
            self.redraw();
            return;
        }
        // `-t` abre el editor de texto predeterminado.
        #[cfg(target_os = "macos")]
        if let Err(error) = std::process::Command::new("/usr/bin/open").arg("-t").arg(&path).spawn() {
            eprintln!("no se pudo abrir la configuración: {error}");
        }
    }

    fn palette_key(&mut self, event_loop: &ActiveEventLoop, event: &KeyEvent) {
        let Some(palette) = &mut self.palette else { return };
        match &event.logical_key {
            WKey::Named(NamedKey::Escape) => self.palette = None,
            WKey::Named(NamedKey::ArrowUp) => palette.step(-1),
            WKey::Named(NamedKey::ArrowDown) => palette.step(1),
            WKey::Named(NamedKey::Backspace) => palette.edit(|q| {
                q.pop();
            }),
            WKey::Named(NamedKey::Enter) => {
                let chosen = palette.chosen();
                self.palette = None;
                if let Some(action) = chosen {
                    self.run(event_loop, action);
                }
            }
            _ => {
                if let Some(text) = &event.text {
                    palette.edit(|q| q.extend(text.chars().filter(|c| !c.is_control())));
                }
            }
        }
        self.redraw();
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, event: KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        let command = if cfg!(target_os = "macos") { self.modifiers.super_key() } else { self.modifiers.control_key() };
        // ⇧⌘P abre y cierra la paleta.
        if command
            && self.modifiers.shift_key()
            && keys::character(&event.key_without_modifiers()).is_some_and(|c| c.eq_ignore_ascii_case(&'p'))
        {
            self.palette = if self.palette.is_some() { None } else { Some(Palette::default()) };
            self.redraw();
            return;
        }
        if self.palette.is_some() {
            self.palette_key(event_loop, &event);
            return;
        }
        // ⌘1…⌘9 eligen pestaña.
        if command
            && let Some(n @ 1..=9) = keys::character(&event.key_without_modifiers()).and_then(|c| c.to_digit(10))
        {
            self.refocus(|w, _| w.select_tab(n as usize - 1));
            return;
        }
        if let Some(action) = self.shortcut(&event) {
            if let Some(action) = action {
                self.run(event_loop, action);
            }
            return;
        }
        // Mientras se compone texto, las teclas son del método de entrada.
        if !self.preedit.is_empty() {
            return;
        }
        if self.search.is_some() {
            self.search_key(&event);
            return;
        }
        if self.side_searching {
            self.sidebar_key(&event);
            return;
        }
        let mods = self.mods();
        let Some(pane) = self.focused_pane_mut() else { return };
        let modes = pane.status.modes;
        // Mayús + RePág/AvPág recorren el historial.
        if mods.shift && !modes.alt_screen {
            let page = isize::from(pane.size.rows as i16).max(2) - 1;
            let delta = match keys::named(&event.logical_key) {
                Some(Key::PageUp) => Some(-page),
                Some(Key::PageDown) => Some(page),
                _ => None,
            };
            if let Some(delta) = delta {
                pane.session.scroll(delta);
                pane.selector.clear();
                return;
            }
        }
        let bytes = if let Some(key) = keys::named(&event.logical_key) {
            encode_key(key, mods, modes)
        } else if mods.ctrl || mods.alt {
            keys::character(&event.key_without_modifiers()).and_then(|c| encode_key(Key::Char(c), mods, modes))
        } else {
            event.text.as_ref().map(|t| t.as_bytes().to_vec())
        };
        if let Some(bytes) = bytes {
            self.send(bytes);
        }
    }

    fn pane_at(&self, position: PhysicalPosition<f64>) -> Option<PaneId> {
        let panes = self.workspace.tab()?.panes();
        panes.into_iter().find(|id| {
            self.panes.get(id).is_some_and(|p| p.area.contains(position.x as f32, position.y as f32))
        })
    }

    fn cell_in(&self, id: PaneId, position: PhysicalPosition<f64>) -> Option<(u16, u16)> {
        let state = self.state.as_ref()?;
        let pane = self.panes.get(&id)?;
        let (cw, ch) = state.gpu.renderer.cell_size();
        let margin = state.gpu.renderer.margin();
        let clamp = |v: f32, size: f32, max: u16| ((v - margin) / size).max(0.0).min(f32::from(max.saturating_sub(1))) as u16;
        Some((
            clamp(position.x as f32 - pane.area.x, cw, pane.size.cols),
            clamp(position.y as f32 - pane.area.y, ch, pane.size.rows),
        ))
    }

    /// `true` si el ratón es para el programa (Mayús fuerza la selección local).
    fn mouse_to_program(&self, id: PaneId) -> bool {
        self.panes.get(&id).is_some_and(|p| p.status.modes.mouse != MouseMode::Off) && !self.modifiers.shift_key()
    }

    fn report_mouse(&self, id: PaneId, button: Button, action: MouseAction) {
        let (col, row) = self.mouse_cell;
        if let Some(pane) = self.panes.get(&id)
            && let Some(bytes) = encode_mouse(button, action, col, row, self.mods(), pane.status.modes)
        {
            pane.session.input(bytes);
        }
    }

    fn mouse_moved(&mut self, position: PhysicalPosition<f64>) {
        self.mouse = position;
        // Un arrastre sigue en el panel donde empezó aunque el puntero salga.
        let Some(id) = self.mouse_down.map(|(_, id)| id).or_else(|| self.pane_at(position)) else { return };
        let Some(cell) = self.cell_in(id, position) else { return };
        if cell == self.mouse_cell {
            return;
        }
        self.mouse_cell = cell;
        let to_program = self.mouse_to_program(id);
        let Some(pane) = self.panes.get_mut(&id) else { return };
        if pane.selector.dragging() {
            if pane.selector.drag(Point { row: cell.1, col: cell.0 }) {
                self.redraw();
            }
        } else if to_program {
            self.report_mouse(id, self.mouse_down.map_or(Button::None, |(b, _)| b), MouseAction::Move);
        }
    }

    fn mouse_button(&mut self, pressed: bool, button: MouseButton) {
        let button = match button {
            MouseButton::Left => Button::Left,
            MouseButton::Middle => Button::Middle,
            MouseButton::Right => Button::Right,
            _ => return,
        };
        let position = self.mouse;
        if pressed {
            if self.palette.take().is_some() {
                self.redraw();
                return;
            }
            if (position.x as f32) < self.side_width() {
                self.sidebar_click(position);
                return;
            }
            if std::mem::take(&mut self.side_searching) {
                self.redraw();
            }
            let tabs = self.workspace.tabs.len();
            if let Some(area) = self.content_area()
                && tabs > 1
                && (position.y as f32) < area.y
            {
                let index = GridRenderer::tab_at(position.x as f32 - area.x, area.w, tabs);
                self.refocus(|w, _| w.select_tab(index));
                return;
            }
            let Some(id) = self.pane_at(position) else { return };
            self.refocus(|w, _| w.focus(id));
            self.mouse_down = Some((button, id));
        }
        let Some((_, id)) = self.mouse_down else { return };
        if !pressed {
            self.mouse_down = None;
        }
        if let Some(cell) = self.cell_in(id, position) {
            self.mouse_cell = cell;
        }
        let dragging = self.panes.get(&id).is_some_and(|p| p.selector.dragging());
        if self.mouse_to_program(id) && !dragging {
            self.report_mouse(id, button, if pressed { MouseAction::Press } else { MouseAction::Release });
            return;
        }
        if button != Button::Left {
            return;
        }
        let point = Point { row: self.mouse_cell.1, col: self.mouse_cell.0 };
        let Some(pane) = self.panes.get_mut(&id) else { return };
        if pressed {
            pane.selector.press(&pane.frame, point, Instant::now());
        } else {
            pane.selector.release(&pane.frame);
        }
        self.redraw();
    }

    fn scroll_sidebar(&mut self, delta: MouseScrollDelta) {
        let Some(state) = &self.state else { return };
        let line = state.gpu.renderer.sidebar_line_height();
        let visible = (state.window.inner_size().height as f32 / line) as usize;
        let total: usize = self.side_rows().iter().map(SideRow::lines).sum();
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => -y.round() as isize,
            MouseScrollDelta::PixelDelta(p) => {
                self.scroll_rest -= p.y / f64::from(line);
                let whole = self.scroll_rest.trunc();
                self.scroll_rest -= whole;
                whole as isize
            }
        };
        self.side_scroll = self.side_scroll.saturating_add_signed(lines).min(total.saturating_sub(visible));
        self.redraw();
    }

    /// La rueda actúa sobre el panel bajo el puntero.
    fn wheel(&mut self, delta: MouseScrollDelta) {
        if (self.mouse.x as f32) < self.side_width() {
            self.scroll_sidebar(delta);
            return;
        }
        let Some(id) = self.pane_at(self.mouse) else { return };
        let Some(state) = &self.state else { return };
        let line = f64::from(state.gpu.renderer.cell_size().1);
        // Positivo en `winit`: el contenido baja, es decir, hacia el historial.
        self.scroll_rest += match delta {
            MouseScrollDelta::LineDelta(_, y) => f64::from(y) * 3.0,
            MouseScrollDelta::PixelDelta(p) => p.y / line,
        };
        let lines = self.scroll_rest.trunc() as isize;
        if lines == 0 {
            return;
        }
        self.scroll_rest -= lines as f64;
        let up = lines > 0;
        if let Some(cell) = self.cell_in(id, self.mouse) {
            self.mouse_cell = cell;
        }
        if self.mouse_to_program(id) {
            for _ in 0..lines.unsigned_abs() {
                self.report_mouse(id, if up { Button::WheelUp } else { Button::WheelDown }, MouseAction::Press);
            }
            return;
        }
        let Some(pane) = self.panes.get_mut(&id) else { return };
        if pane.status.modes.alt_screen {
            if pane.status.modes.alt_scroll {
                let key = if up { Key::Up } else { Key::Down };
                if let Some(bytes) = encode_key(key, Mods::default(), pane.status.modes) {
                    pane.session.input(bytes.repeat(lines.unsigned_abs()));
                }
            }
        } else {
            pane.session.scroll(-lines);
            pane.selector.clear();
        }
    }

    fn session_changed(&mut self, event_loop: &ActiveEventLoop, id: PaneId) {
        let Some(pane) = self.panes.get_mut(&id) else { return };
        let previous_offset = pane.status.scroll_offset;
        pane.status = pane.session.snapshot(&mut pane.frame);
        if previous_offset != pane.status.scroll_offset {
            pane.selector.clear();
        }
        pane.selector.validate(&pane.frame);
        if let Some(cwd) = &pane.status.cwd {
            pane.project = agents::project_name(cwd, &self.home);
        }
        let exited = pane.status.exited;
        self.poll_soon();
        // Una salida correcta cierra el panel; si falla, se muestra.
        if exited == Some(0) {
            self.remove_pane(event_loop, id);
            return;
        }
        self.redraw();
    }

    fn tab_titles(&self) -> Vec<TabLabel> {
        if self.workspace.tabs.len() < 2 {
            return Vec::new();
        }
        self.workspace
            .tabs
            .iter()
            .map(|tab| {
                let pane = self.panes.get(&tab.focused);
                TabLabel {
                    title: pane.map_or_else(|| "shell".into(), Self::title_of),
                    agent: pane.and_then(|p| p.agent),
                }
            })
            .collect()
    }

    /// Aviso del panel: solo uno, por orden de importancia.
    fn banner(&self, id: PaneId, focused: bool) -> Option<String> {
        let close_key = if cfg!(target_os = "macos") { "⌘W" } else { "Ctrl+Mayús+W" };
        if let Some(code) = self.panes.get(&id).and_then(|p| p.status.exited) {
            return Some(format!("El programa terminó con el código {code}. {close_key} cierra el panel."));
        }
        if let Some((_, what)) = self.pending_close.filter(|(at, _)| at.elapsed() < CONFIRM) {
            let here = what == Closing::Pane(id) || (what == Closing::Window && focused);
            if here {
                return Some("Hay un programa en marcha. Repite la orden para cerrar.".into());
            }
        }
        if let Some((_, query)) = self.search.as_ref().filter(|s| s.0 == id) {
            let found = self.panes.get(&id).and_then(|p| p.status.found);
            let result = match found {
                _ if query.is_empty() => String::new(),
                Some(f) if f.total == 0 => "sin resultados".into(),
                Some(f) => format!("{}/{}", f.current, f.total),
                None => "…".into(),
            };
            return Some(format!("Buscar: {query}▏  {result}   ⏎ anterior · ⇧⏎ siguiente · Esc"));
        }
        if !focused {
            return None;
        }
        if let Some((_, _, text)) = self.pending_paste.as_ref().filter(|(at, pane, _)| at.elapsed() < CONFIRM && *pane == id) {
            return Some(format!("Vas a pegar {} líneas. Repite ⌘V para confirmar.", text.lines().count()));
        }
        self.config_error
            .as_ref()
            .map(|e| format!("Configuración no aplicada: {}", e.split_whitespace().collect::<Vec<_>>().join(" ")))
    }

    fn draw(&mut self) -> bool {
        let tabs = self.tab_titles();
        let focused_id = self.workspace.focused();
        let visible = self.workspace.tab().map(|t| t.panes()).unwrap_or_default();
        let banners: Vec<Option<String>> = visible.iter().map(|&id| self.banner(id, Some(id) == focused_id)).collect();
        let title = self
            .focused_pane()
            .and_then(|p| p.status.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "iNexoTTY".into());
        let matches = self.palette.as_ref().map(|p| p.matches()).unwrap_or_default();
        let items: Vec<(&str, &str)> = matches.iter().map(|m| (m.1, m.2)).collect();
        let side_rows = if self.side_width() > 0.0 { self.side_rows() } else { Vec::new() };
        let Some(state) = &mut self.state else { return false };
        state.window.set_title(&title);
        let gpu = &mut state.gpu;
        let texture = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                state.window.request_redraw();
                return false;
            }
            // Ventana tapada: las filas siguen marcadas y se dibujan al volver a verse.
            _ => return false,
        };
        let selections: Vec<_> = visible
            .iter()
            .map(|id| {
                let selection = self.panes.get(id).and_then(|p| p.selector.selection);
                move |col, row| selection.is_some_and(|s| s.contains(Point { row, col }))
            })
            .collect();
        let marks: Vec<Vec<(u16, u16, u16)>> = visible
            .iter()
            .map(|id| {
                let query = self.search.as_ref().filter(|s| s.0 == *id).map(|s| s.1.as_str());
                let Some((query, pane)) = query.zip(self.panes.get(id)) else { return Vec::new() };
                pane.frame
                    .rows
                    .iter()
                    .enumerate()
                    .flat_map(|(y, row)| columns_in_row(row, query).into_iter().map(move |(a, b)| (y as u16, a, b)))
                    .collect()
            })
            .collect();
        let panes: Vec<tty_render::Pane<'_>> = visible
            .iter()
            .zip(&selections)
            .zip(&banners)
            .zip(&marks)
            .filter_map(|(((id, selected), banner), marks)| {
                let pane = self.panes.get(id)?;
                let has_focus = Some(*id) == focused_id;
                Some(tty_render::Pane {
                    id: *id,
                    area: pane.area,
                    frame: &pane.frame,
                    selected: Some(selected),
                    marks,
                    focused: self.focused && has_focus && self.palette.is_none(),
                    preedit: if has_focus && self.palette.is_none() { &self.preedit } else { "" },
                    banner: banner.as_deref(),
                })
            })
            .collect();
        let scene = Scene {
            panes: &panes,
            tabs: &tabs,
            active_tab: self.workspace.active,
            palette: self.palette.as_ref().map(|p| tty_render::Palette { query: &p.query, items: &items, selected: p.selected }),
            sidebar: (!side_rows.is_empty()).then(|| Sidebar {
                rows: &side_rows,
                filter: self.filter,
                query: &self.side_query,
                searching: self.side_searching,
                scroll: self.side_scroll,
            }),
        };
        let view = texture.texture.create_view(&Default::default());
        let size = (gpu.config.width, gpu.config.height);
        if let Err(error) = gpu.renderer.draw(&gpu.device, &gpu.queue, &view, size, &scene) {
            eprintln!("error de dibujo: {error}");
        }
        state.window.pre_present_notify();
        gpu.queue.present(texture);
        drop(panes);
        // Las filas visibles ya se dibujaron.
        for id in &visible {
            if let Some(pane) = self.panes.get_mut(id) {
                pane.frame.rows.iter_mut().for_each(|r| r.dirty = false);
            }
        }
        if let Some(pane) = focused_id.and_then(|id| self.panes.get(&id)) {
            let (cw, ch) = gpu.renderer.cell_size();
            let margin = gpu.renderer.margin();
            state.window.set_ime_cursor_area(
                PhysicalPosition::new(
                    f64::from(pane.area.x + margin + f32::from(pane.frame.cursor.col) * cw),
                    f64::from(pane.area.y + margin + f32::from(pane.frame.cursor.row) * ch),
                ),
                PhysicalSize::new(cw, ch),
            );
        }
        true
    }

    /// Imprime los tiempos de arranque y devuelve `true` cuando ya hay texto.
    fn report_startup(&mut self) -> bool {
        let elapsed = self.started.elapsed().as_secs_f64() * 1000.0;
        if !std::mem::replace(&mut self.first_frame_reported, true) {
            println!("primer_fotograma_ms={elapsed:.1}");
        }
        let ready = self.focused_pane().is_some_and(|p| p.frame.rows.iter().any(|r| !r.text().is_empty()));
        if ready {
            println!("prompt_ms={elapsed:.1}");
        }
        ready
    }
}

fn grid_size(area: Rect, renderer: &GridRenderer) -> Size {
    let (cw, ch) = renderer.cell_size();
    let margin = renderer.margin() * 2.0;
    let fit = |pixels: f32, cell: f32| ((pixels - margin) / cell).floor().clamp(1.0, 1000.0) as u16;
    Size { cols: fit(area.w, cw).max(2), rows: fit(area.h, ch) }
}

impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        crate::menu::install();
        let started = self.init(event_loop).and_then(|state| {
            self.state = Some(state);
            let id = self.workspace.new_tab();
            self.spawn_pane(id, None)?;
            self.relayout();
            Ok(())
        });
        match started {
            Ok(()) => {}
            Err(error) => {
                self.error = Some(format!("no se pudo iniciar iNexoTTY: {error}"));
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        match event {
            Event::Session(id) => self.session_changed(event_loop, id),
            Event::Config => self.reload_config(),
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Único temporizador: retirar los avisos de confirmación.
        let expired = |at: Instant| at.elapsed() >= CONFIRM;
        let mut changed = false;
        if self.pending_paste.as_ref().is_some_and(|p| expired(p.0)) {
            self.pending_paste = None;
            changed = true;
        }
        if self.pending_close.is_some_and(|p| expired(p.0)) {
            self.pending_close = None;
            changed = true;
        }
        let next = [self.pending_paste.as_ref().map(|p| p.0), self.pending_close.map(|p| p.0)]
            .into_iter()
            .flatten()
            .min();
        if self.poll_at.is_some_and(|at| Instant::now() >= at) {
            self.poll_at = None;
            let agents_changed = self.poll_agents();
            // Con la barra visible se refrescan además los tiempos.
            changed |= agents_changed || self.side_width() > 0.0;
            if self.needs_poll() {
                self.poll_soon();
            }
        }
        let wake = [next.map(|at| at + CONFIRM), self.poll_at].into_iter().flatten().min();
        event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        if changed {
            self.redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.close_window(event_loop),
            WindowEvent::RedrawRequested => {
                if self.draw() && self.bench && self.report_startup() {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(state) = &mut self.state
                    && size.width > 0
                    && size.height > 0
                {
                    state.gpu.config.width = size.width;
                    state.gpu.config.height = size.height;
                    state.gpu.surface.configure(&state.gpu.device, &state.gpu.config);
                    self.relayout();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => self.reconfigure(),
            WindowEvent::Occluded(false) => self.redraw(),
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                self.report_focus(self.workspace.focused(), focused);
                self.redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => self.key(event_loop, event),
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                self.preedit = text;
                self.redraw();
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.preedit.clear();
                match &mut self.palette {
                    Some(palette) => palette.edit(|q| q.push_str(&text)),
                    None if self.search.is_some() => self.edit_search(|q| q.push_str(&text)),
                    None if self.side_searching => self.side_query.push_str(&text),
                    None => self.send(text.into_bytes()),
                }
                self.redraw();
            }
            WindowEvent::Ime(Ime::Disabled) => self.preedit.clear(),
            WindowEvent::CursorMoved { position, .. } => self.mouse_moved(position),
            WindowEvent::MouseInput { state, button, .. } => self.mouse_button(state == ElementState::Pressed, button),
            WindowEvent::MouseWheel { delta, .. } => self.wheel(delta),
            _ => {}
        }
    }
}
