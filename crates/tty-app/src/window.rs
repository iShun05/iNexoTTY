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
    agents::{self, Agent, Entry, Filter, MeterRow, Row as SideRow, SideAction, State as AgentState},
    chrome::{self, Hit, Layout},
    ecosystem::{self, Dossier},
    motion::Tween,
    environment::inherited_to_remove,
    input::{Key, MouseAction, MouseButton as Button, Mods, encode_key, encode_mouse, encode_paste, paste_needs_confirmation},
    layout::{Axis, Closed, Direction, Divider, PaneId, Rect, Workspace},
    links::{self, Link, Target},
    restore::Saved,
    palette::{Action, Palette},
    search::columns_in_frame,
    selection::{Point, Selector},
    session::{Session, Status},
    usage,
};
use tty_pty::Command;
use tty_render::{Dashboard, Fonts, GridRenderer, Hover, MenuRow, MenuView, Scene, SideView, TabLabel, UsageView, VoiceView, menu_geometry, voice_fits, voice_geometry};
use crate::voice::{self, Access, Voice};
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
    window::{CursorIcon, UserAttentionType, Window, WindowId},
};

use crate::{keys, telemetry::{PaneTelemetry, TelemetryFrame, TelemetryHistory, TelemetrySampler}};

/// Plazo para repetir la orden y confirmar un pegado o un cierre.
const CONFIRM: Duration = Duration::from_secs(5);
/// Tamaño mínimo de un panel que se quiere dividir.
const MIN_SPLIT_COLS: u16 = 20;
const MIN_SPLIT_ROWS: u16 = 6;
/// Retraso entre comprobaciones del programa en primer plano de cada panel.
const POLL: Duration = Duration::from_secs(1);
/// Cadencia del latido de los agentes que trabajan, y su periodo.
const PULSE_FRAME: Duration = Duration::from_millis(50);
const PULSE_PERIOD: f32 = 1.6;
const SIDEBAR_TIME: u64 = 220;
const TAB_TIME: u64 = 180;
const PALETTE_TIME: u64 = 160;
const HOVER_TIME: u64 = 100;
const VOICE_TIME: u64 = 200;
/// Lo que se espera al texto final del reconocedor tras terminar de hablar.
const VOICE_FINISH: Duration = Duration::from_secs(4);
/// Margen a cada lado de un separador para poder agarrarlo, en puntos.
const GRIP: f32 = 4.0;
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// La sesión se guarda cuando dejan de llegar cambios durante este tiempo.
const SAVE_DELAY: Duration = Duration::from_millis(800);
/// Con la barra visible, cada cuánto se releen los dossiers de iRelevo.
const DOSSIER_POLL: Duration = Duration::from_secs(5);
/// Cuánto se enseña un aviso breve.
const NOTICE: Duration = Duration::from_secs(6);

#[derive(Debug)]
pub enum Event {
    /// La sesión de un panel tiene pantalla nueva.
    Session(PaneId),
    /// El archivo de configuración cambió.
    Config,
    /// Se pulsó el atajo global.
    Hotkey,
    /// Otra app pide abrir una carpeta.
    OpenRequest,
    /// Terminó la lectura de los registros de uso.
    Usage(u64, Dashboard),
    Telemetry(TelemetrySampler, TelemetryFrame),
    /// Tokens de los últimos 60 s en los registros de Claude Code y Codex.
    Live(usage::Live),
    /// Lista de modelos de Ollama y, si se pidió avisar, el resultado de la operación.
    Models(Result<(Vec<String>, Option<String>), String>, bool),
    /// Algo del dictado: permiso, volumen, texto parcial o final.
    Voice(Voice),
    /// Petición del lector de pantalla.
    #[cfg(not(target_os = "macos"))]
    Access(accesskit_winit::Event),
}

#[cfg(not(target_os = "macos"))]
impl From<accesskit_winit::Event> for Event {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Access(event)
    }
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: GridRenderer,
    alpha_modes: Vec<wgpu::CompositeAlphaMode>,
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
    /// Avisos del programa ya contados y si hay alguno sin ver.
    alerts: u64,
    attention: bool,
    /// Directorio con el que se abrió, mientras la shell no anuncie otro.
    start_dir: Option<PathBuf>,
    local_model: Option<String>,
    counters: Option<PathBuf>,
    /// Ajustes del chat local de este panel, tal como los dejó el último sondeo.
    chat: Option<tty_assistant::Settings>,
    /// Archivo donde se graba el panel.
    recording: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuAction {
    Model,
    Web,
    Equipment,
    Plugins,
    Approvals,
    FreeRam,
    Rename,
    Extract,
    Usage,
    Close,
}

struct MenuItem {
    action: MenuAction,
    label: String,
    value: String,
    toggle: Option<bool>,
    danger: bool,
}

/// Lo que se está arrastrando con el botón izquierdo, además de la selección.
enum Drag {
    Divider(Divider),
    /// Pestaña, posición inicial y si ya se movió.
    Tab(usize, f32, bool),
    /// Indicador de desplazamiento: panel, punto agarrado y última posición pedida.
    Scroll(PaneId, f32, usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Closing {
    Pane(PaneId),
    /// Pestaña, identificada por su primer panel.
    Tab(PaneId),
    Window,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    /// Esperando a que el usuario conceda un permiso.
    Asking,
    Listening,
    /// Se dejó de hablar; falta el texto final.
    Finishing,
}

/// Estado del dictado por voz.
#[derive(Default)]
struct Dictate {
    session: Option<voice::Dictation>,
    /// Panel donde se escribirá lo dictado, aunque el foco cambie.
    pane: Option<PaneId>,
    phase: Phase,
    level: f32,
    caption: String,
    deadline: Option<Instant>,
    /// El clic sobre el botón ya se atendió: se ignora al soltar.
    swallow: bool,
    hover: bool,
    /// Ajustes que abrir con el siguiente clic tras un permiso denegado.
    settings: Option<&'static str>,
}

/// Transiciones de la interfaz.
struct Motion {
    sidebar: Tween,
    palette: Tween,
    tab_x: Tween,
    tab_w: Tween,
    /// Velo sobre el contenido al cambiar de pestaña.
    fade: Tween,
    leaving: Option<(Hit, Tween)>,
    /// Botón del micrófono: asomado y ensanchado.
    voice_peek: Tween,
    voice_open: Tween,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            sidebar: Tween::still(0.0),
            palette: Tween::still(0.0),
            tab_x: Tween::still(-1.0),
            tab_w: Tween::still(0.0),
            fade: Tween::still(0.0),
            leaving: None,
            voice_peek: Tween::still(0.0),
            voice_open: Tween::still(0.0),
        }
    }
}

pub struct App {
    /// Puente con UI Automation (Windows) y AT-SPI (Linux); macOS no lo usa.
    #[cfg(not(target_os = "macos"))]
    access: Option<accesskit_winit::Adapter>,
    dictate: Dictate,
    /// Enlace web pulsado sin ⌘: espera confirmación para abrirse en el navegador.
    pending_link: Option<(Instant, PaneId, String)>,
    /// Variables de los fragmentos fijadas desde la paleta; mandan sobre la configuración.
    lab_vars: std::collections::BTreeMap<String, String>,
    /// Lo que se teclea va a todos los paneles visibles de la pestaña.
    broadcast: bool,
    /// Carpetas de los paneles cerrados, la última al final, para reabrirlos.
    closed: Vec<PathBuf>,
    started: Instant,
    /// Modo de medición: sale tras el primer fotograma con texto.
    bench: bool,
    first_frame_reported: bool,
    input_bench: bool,
    input_probe: Option<(PaneId, Instant, bool)>,
    input_probe_at: Option<Instant>,
    input_probes_sent: u8,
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
    /// Desplazamiento de la barra lateral, en píxeles.
    side_scroll: f32,
    motion: Motion,
    /// El sistema pide reducir el movimiento.
    reduce_motion: bool,
    hover: Option<Hit>,
    /// Último clic en el hueco de la barra de título (doble clic: ampliar).
    titlebar_click: Option<Instant>,
    next_pulse: Option<Instant>,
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
    drag: Option<Drag>,
    /// Enlace bajo el puntero con ⌘ pulsada.
    link: Option<(PaneId, Link)>,
    /// Nombre que se está escribiendo para la pestaña del panel indicado.
    rename: Option<(PaneId, String)>,
    tab_click: Option<(Instant, usize)>,
    divider_click: Option<(Instant, Vec<bool>)>,
    session_path: Option<PathBuf>,
    saved: Option<Saved>,
    save_at: Option<Instant>,
    /// Panel de uso abierto; sin filas mientras se leen los registros.
    usage: Option<Dashboard>,
    /// Menú de ajustes abierto: panel y fila seleccionada.
    menu: Option<(PaneId, usize)>,
    /// Aviso breve que se enseña en el panel con foco.
    notice: Option<(Instant, String)>,
    usage_cursor: usize,
    usage_request: u64,
    telemetry: Option<TelemetrySampler>,
    telemetry_at: Option<Instant>,
    /// Medidor de tokens en vivo de la barra.
    meter_at: Option<Instant>,
    meter_points: std::collections::VecDeque<u32>,
    meter_local: std::collections::VecDeque<(Instant, u64)>,
    meter_now: (usage::Live, u64),
    latest_usage: Option<TelemetryFrame>,
    run_id: u64,
    usage_title: String,
    local_models: Vec<String>,
    models_available: bool,
    models_pending: bool,
    dossiers: Vec<Dossier>,
    dossiers_at: Option<Instant>,
    // Mantiene vivo el observador de peticiones de apertura.
    _requests: Option<Box<dyn std::any::Any>>,
    #[cfg(target_os = "macos")]
    hotkey: crate::hotkey::Global,
}

impl App {
    pub fn new(started: Instant, proxy: EventLoopProxy<Event>, fonts: JoinHandle<Fonts>) -> Self {
        let config_path = tty_config::default_path();
        let (config, config_error) = match config_path.as_deref().map(tty_config::load) {
            Some(Ok(config)) => (config, None),
            Some(Err(error)) => (Config::default(), Some(error)),
            None => (Config::default(), None),
        };
        let home = tty_assistant::home_dir().unwrap_or_default();
        let directories = agents::search_directories(&home, &std::env::var("PATH").unwrap_or_default());
        Self {
            #[cfg(not(target_os = "macos"))]
            access: None,
            started,
            bench: std::env::var_os("INEXOTTY_BENCH").is_some(),
            first_frame_reported: false,
            input_bench: std::env::var_os("INEXOTTY_INPUT_BENCH").is_some(),
            input_probe: None,
            input_probe_at: None,
            input_probes_sent: 0,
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
            dictate: Dictate::default(),
            pending_link: None,
            search: None,
            theme_choice: None,
            sidebar: false,
            filter: Filter::All,
            side_query: String::new(),
            side_searching: false,
            side_scroll: 0.0,
            motion: Motion::default(),
            reduce_motion: system_reduces_motion(),
            hover: None,
            titlebar_click: None,
            next_pulse: None,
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
            drag: None,
            link: None,
            rename: None,
            tab_click: None,
            divider_click: None,
            session_path: std::env::var_os("INEXOTTY_SESSION")
                .map(PathBuf::from)
                .or_else(|| Some(tty_config::data_dir()?.join("session.toml")))
                .filter(|_| std::env::var_os("INEXOTTY_BENCH").is_none()),
            saved: None,
            save_at: None,
            usage: None,
            menu: None,
            notice: None,
            usage_cursor: 0,
            usage_request: 0,
            telemetry: Some(TelemetrySampler::default()),
            telemetry_at: None,
            meter_at: None,
            meter_points: std::collections::VecDeque::new(),
            meter_local: std::collections::VecDeque::new(),
            meter_now: (usage::Live::default(), 0),
            latest_usage: None,
            run_id: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64,
            usage_title: String::new(),
            local_models: Vec::new(),
            models_available: false,
            models_pending: false,
            dossiers: Vec::new(),
            dossiers_at: None,
            closed: Vec::new(),
            broadcast: false,
            lab_vars: std::collections::BTreeMap::new(),
            _requests: None,
            #[cfg(target_os = "macos")]
            hotkey: Default::default(),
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
        command.cwd = cwd.filter(|d| d.is_dir()).or_else(tty_assistant::home_dir);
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
            .with_theme(Some(winit::window::Theme::Dark))
            .with_transparent(self.config.opacity < 1.0);
        // El adaptador de accesibilidad exige crearse antes de mostrar la ventana.
        #[cfg(not(target_os = "macos"))]
        let attributes = attributes.with_visible(false);
        // La barra de título forma parte de la interfaz: pestañas junto a los botones.
        #[cfg(target_os = "macos")]
        let attributes = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attributes
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true)
        };
        let window = Arc::new(event_loop.create_window(attributes)?);
        #[cfg(not(target_os = "macos"))]
        {
            self.access = Some(accesskit_winit::Adapter::with_event_loop_proxy(event_loop, &window, self.proxy.clone()));
            window.set_visible(true);
        }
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
        let alpha_modes = surface.get_capabilities(&adapter).alpha_modes;
        Ok(State { gpu: Gpu { device, queue, surface, config, renderer, alpha_modes }, window })
    }

    /// Fondo translúcido y desenfoque, si la GPU lo admite.
    fn apply_look(&mut self) {
        let (opacity, blur) = (self.config.opacity, self.config.blur);
        let Some(state) = &mut self.state else { return };
        let wanted = wgpu::CompositeAlphaMode::PostMultiplied;
        let translucent = opacity < 1.0 && state.gpu.alpha_modes.contains(&wanted);
        let mode = if translucent { wanted } else { wgpu::CompositeAlphaMode::Auto };
        state.window.set_transparent(translucent);
        state.window.set_blur(translucent && blur);
        state.gpu.renderer.set_opacity(if translucent { opacity } else { 1.0 });
        if state.gpu.config.alpha_mode != mode {
            state.gpu.config.alpha_mode = mode;
            state.gpu.surface.configure(&state.gpu.device, &state.gpu.config);
        }
        state.window.request_redraw();
    }

    fn apply_hotkey(&mut self) {
        #[cfg(target_os = "macos")]
        if self.state.is_some()
            && let Err(error) = self.hotkey.set(&self.config.hotkey, &self.proxy)
        {
            self.config_error = Some(error);
            self.redraw();
        }
    }

    /// Trae la ventana delante o, si ya lo está, oculta la app.
    fn summon(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = &self.state else { return };
        #[cfg(target_os = "macos")]
        if self.focused && state.window.is_visible() != Some(false) {
            use winit::platform::macos::ActiveEventLoopExtMacOS;
            event_loop.hide_application();
            return;
        }
        state.window.set_minimized(false);
        state.window.set_visible(true);
        state.window.focus_window();
        #[cfg(not(target_os = "macos"))]
        let _ = event_loop;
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

    /// Describe la interfaz al lector de pantalla; no hace nada si no hay ninguno activo.
    #[cfg(not(target_os = "macos"))]
    fn publish_access(&mut self) {
        let Some(mut adapter) = self.access.take() else { return };
        adapter.update_if_active(|| crate::a11y::tree(&self.access_snapshot()));
        self.access = Some(adapter);
    }

    #[cfg(not(target_os = "macos"))]
    fn access_snapshot(&self) -> crate::a11y::Snapshot {
        let focused = self.workspace.focused();
        let panes = self.workspace.tab().map(|t| t.visible()).unwrap_or_default();
        crate::a11y::Snapshot {
            title: "iNexoTTY".into(),
            tabs: self.tab_titles().into_iter().enumerate().map(|(i, t)| (t.title, i == self.workspace.active)).collect(),
            panes: panes
                .iter()
                .filter_map(|id| {
                    let pane = self.panes.get(id)?;
                    let text = pane.frame.rows.iter().map(|r| r.text()).collect::<Vec<_>>().join("\n");
                    let a = pane.area;
                    Some(crate::a11y::PaneInfo {
                        id: *id,
                        name: Self::title_of(pane),
                        text,
                        focused: Some(*id) == focused,
                        bounds: [a.x, a.y, a.w, a.h].map(f64::from),
                    })
                })
                .collect(),
            palette: self.palette.as_ref().map(|p| {
                (p.query.clone(), p.matches().into_iter().map(|m| m.1).collect(), p.selected)
            }),
            notice: self.notice.as_ref().filter(|(at, _)| at.elapsed() < NOTICE).map(|(_, text)| text.clone()),
        }
    }

    /// El lector de pantalla pide enfocar o activar una pestaña o un panel.
    #[cfg(not(target_os = "macos"))]
    fn access_event(&mut self, event: accesskit_winit::WindowEvent) {
        use accesskit_winit::WindowEvent as Access;
        match event {
            Access::InitialTreeRequested => self.publish_access(),
            Access::ActionRequested(request) if matches!(request.action, accesskit::Action::Click | accesskit::Action::Focus) => {
                match crate::a11y::target(request.target_node) {
                    Some(crate::a11y::Target::Tab(index)) if index < self.workspace.tabs.len() => self.refocus(|w, _| w.select_tab(index)),
                    Some(crate::a11y::Target::Pane(id)) if self.panes.contains_key(&id) => self.refocus(|w, _| w.focus(id)),
                    _ => {}
                }
                self.redraw();
            }
            _ => {}
        }
    }

    fn redraw(&self) {
        if let Some(state) = &self.state {
            state.window.request_redraw();
        }
    }

    /// Geometría de la interfaz con la barra lateral en el avance indicado.
    fn layout_at(&self, sidebar: f32, rows: &[SideRow]) -> Option<Layout> {
        let state = self.state.as_ref()?;
        let size = state.window.inner_size();
        Some(Layout::compute(&chrome::Input {
            width: size.width as f32,
            height: size.height as f32,
            scale: state.window.scale_factor() as f32,
            sidebar,
            tabs: self.workspace.tabs.len(),
            fullscreen: state.window.fullscreen().is_some(),
            rows,
            scroll: self.side_scroll,
        }))
    }

    /// Lo que se ve ahora mismo: sirve para el ratón.
    fn current_layout(&self) -> Option<Layout> {
        let rows = if self.sidebar { self.side_rows() } else { Vec::new() };
        self.layout_at(self.motion.sidebar.value(Instant::now()), &rows)
    }

    /// Zona de paneles una vez terminadas las animaciones.
    fn content_area(&self) -> Option<Rect> {
        Some(self.layout_at(if self.sidebar { 1.0 } else { 0.0 }, &[])?.content)
    }

    fn duration(&self, millis: u64) -> Duration {
        if self.config.animations && !self.reduce_motion { Duration::from_millis(millis) } else { Duration::ZERO }
    }

    /// Cambia el elemento bajo el puntero; el anterior se desvanece.
    fn set_hover(&mut self, hover: Option<Hit>) {
        if hover == self.hover {
            return;
        }
        let duration = self.duration(HOVER_TIME);
        self.motion.leaving = self.hover.map(|old| {
            let mut tween = Tween::still(1.0);
            tween.go(0.0, duration, Instant::now());
            (old, tween)
        });
        self.hover = hover;
        self.update_cursor();
        self.redraw();
    }

    fn update_cursor(&self) {
        let Some(state) = &self.state else { return };
        let dragged = match &self.drag {
            Some(Drag::Divider(d)) => Some(d.axis),
            _ => None,
        };
        let divider = dragged.or_else(|| {
            (self.mouse_down.is_none() && self.hover.is_none()).then(|| self.divider_at(self.mouse))?.map(|d| d.axis)
        });
        state.window.set_cursor(match (self.hover, divider) {
            (_, Some(Axis::Columns)) => CursorIcon::ColResize,
            (_, Some(Axis::Rows)) => CursorIcon::RowResize,
            _ if self.dictate.hover => CursorIcon::Pointer,
            _ if self.link.is_some() => CursorIcon::Pointer,
            (None, None) => CursorIcon::Text,
            (Some(Hit::Titlebar | Hit::Sidebar), _) => CursorIcon::Default,
            (Some(Hit::Search), _) => CursorIcon::Text,
            (Some(_), _) => CursorIcon::Pointer,
        });
    }

    fn gap(&self) -> f32 {
        self.state.as_ref().map_or(1.0, |s| (s.window.scale_factor() as f32).max(1.0).round())
    }

    /// Separador entre paneles bajo el puntero.
    fn divider_at(&self, position: PhysicalPosition<f64>) -> Option<Divider> {
        let area = self.content_area()?;
        let grip = GRIP * self.gap();
        let (x, y) = (position.x as f32, position.y as f32);
        self.workspace.tab()?.dividers(area, self.gap()).into_iter().rev().find(|d| {
            let (dx, dy) = if d.axis == Axis::Columns { (grip, 0.0) } else { (0.0, grip) };
            let wide = Rect { x: d.line.x - dx, y: d.line.y - dy, w: d.line.w + 2.0 * dx, h: d.line.h + 2.0 * dy };
            wide.contains(x, y)
        })
    }

    /// Posición en el historial del panel, si no está al final o se está arrastrando.
    fn scroll_position(&self, id: PaneId) -> Option<(f32, f32)> {
        let pane = self.panes.get(&id)?;
        let dragging = matches!(self.drag, Some(Drag::Scroll(d, ..)) if d == id);
        let status = &pane.status;
        if status.modes.alt_screen || status.scrollback == 0 || (status.scroll_offset == 0 && !dragging) {
            return None;
        }
        let rows = f32::from(pane.size.rows);
        let total = status.scrollback as f32 + rows;
        let above = status.scrollback.saturating_sub(status.scroll_offset) as f32;
        Some((above / total, rows / total))
    }

    /// Enlace bajo el puntero, con o sin ⌘.
    fn link_at_mouse(&self) -> Option<(PaneId, Link)> {
        let id = self.pane_at(self.mouse)?;
        let (col, row) = self.cell_in(id, self.mouse)?;
        let pane = self.panes.get(&id)?;
        let cwd = pane.status.cwd.as_deref().or(pane.start_dir.as_deref());
        // Primero el enlace que marca el propio programa (OSC 8), luego lo que se reconoce en el texto.
        let osc8 = pane.frame.rows.get(usize::from(row)).and_then(|r| r.cells.get(usize::from(col))).is_some_and(|c| c.link);
        let marked = osc8.then(|| pane.session.hyperlink(col, row)).flatten().and_then(|uri| links::hyperlink_at(&pane.frame, row, col, &uri));
        Some((id, marked.or_else(|| links::link_at(&pane.frame, row, col, cwd, &self.home))?))
    }

    /// Un clic sin ⌘ sobre un enlace web no lo abre: pregunta antes.
    fn ask_link(&mut self, id: PaneId) {
        let Some((lid, link)) = self.link_at_mouse() else { return };
        let Target::Web(url) = link.target else { return };
        if lid != id {
            return;
        }
        if self.pending_link.as_ref().is_some_and(|(at, pane, pending)| at.elapsed() < CONFIRM && *pane == id && *pending == url) {
            self.pending_link = None;
            self.open_target(&Target::Web(url));
        } else {
            self.pending_link = Some((Instant::now(), id, url));
        }
        self.redraw();
    }

    /// Recalcula el enlace bajo el puntero: solo existe con ⌘ pulsada.
    fn update_link(&mut self) {
        let command = if cfg!(target_os = "macos") { self.modifiers.super_key() } else { self.modifiers.control_key() };
        let found = (command && self.palette.is_none() && self.drag.is_none() && self.hover.is_none())
            .then(|| self.link_at_mouse())
            .flatten();
        if found != self.link {
            self.link = found;
            self.update_cursor();
            self.redraw();
        }
    }

    fn open_target(&mut self, target: &Target) {
        if let Target::Value(kind, text) = target {
            let verb = if matches!(*kind, "IP" | "MAC") { "copiada" } else { "copiado" };
            match arboard::Clipboard::new().and_then(|mut c| c.set_text(text.clone())) {
                Ok(()) => self.notify(format!("{kind} {verb}: {text}")),
                Err(error) => self.notify(format!("No se pudo copiar: {error}")),
            }
            return;
        }
        let mut command = std::process::Command::new("/usr/bin/open");
        match target {
            Target::Web(url) => command.arg(url),
            Target::Path(path) if links::opens_directly(path) => command.arg(path),
            Target::Path(path) => command.arg("-R").arg(path),
            Target::Value(..) => return,
        };
        match command.spawn() {
            // Se recoge el proceso para no dejarlo pendiente.
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(error) => eprintln!("no se pudo abrir el enlace: {error}"),
        }
    }

    /// Un archivo soltado en la ventana se escribe, escapado, en el panel de debajo.
    fn drop_file(&mut self, path: &std::path::Path) {
        let Some(id) = self.pane_at(self.mouse).or_else(|| self.workspace.focused()) else { return };
        let Some(text) = links::quote_path(path) else { return };
        self.refocus(|w, _| w.focus(id));
        let Some(modes) = self.panes.get(&id).map(|p| p.status.modes) else { return };
        let bytes = encode_paste(&format!("{text} "), modes);
        self.send(bytes);
    }

    /// El usuario ha visto el panel con foco: deja de pedir atención.
    fn seen(&mut self) {
        if !self.focused {
            return;
        }
        if let Some(pane) = self.focused_pane_mut()
            && std::mem::take(&mut pane.attention)
        {
            self.redraw();
        }
    }

    /// Archivo donde otra app deja la carpeta que quiere abrir.
    fn request_path(&self) -> Option<PathBuf> {
        Some(self.session_path.as_ref()?.parent()?.join("open-request"))
    }

    fn watch_requests(&mut self) {
        let Some(path) = self.request_path() else { return };
        let Some(parent) = path.parent() else { return };
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
        let proxy = self.proxy.clone();
        self._requests = tty_config::watch(&path, move || {
            let _ = proxy.send_event(Event::OpenRequest);
        })
        .map(|w| Box::new(w) as Box<dyn std::any::Any>);
    }

    /// Abre en una pestaña nueva la carpeta pedida, si hay una petición válida.
    fn open_requested(&mut self) {
        let Some(path) = self.request_path() else { return };
        let Some(dir) = ecosystem::take_open_request(&path, std::time::SystemTime::now()) else { return };
        let id = self.workspace.new_tab();
        match self.spawn_pane(id, Some(dir)) {
            Ok(()) => {
                self.report_focus_change();
                self.relayout();
            }
            Err(error) => {
                self.workspace.close(id);
                self.config_error = Some(format!("no se pudo abrir la carpeta pedida: {error}"));
                self.relayout();
            }
        }
    }

    fn history_path(&self) -> Option<PathBuf> {
        self.session_path.as_ref()?.parent().map(|directory| directory.join("consumo.jsonl"))
    }

    fn show_usage(&mut self) {
        self.show_usage_for(None);
    }

    fn show_session_usage(&mut self, id: PaneId) {
        self.show_usage_for(Some(id));
    }

    fn show_usage_for(&mut self, pane: Option<PaneId>) {
        self.palette = None;
        self.usage = Some(Dashboard::default());
        self.menu = None;
        self.usage_cursor = 0;
        self.usage_request += 1;
        self.usage_title = pane
            .and_then(|id| self.panes.get(&id))
            .map_or_else(|| "Consumo global".to_owned(), |p| format!("Consumo · {}", Self::title_of(p)));
        self.motion.palette = Tween::still(0.0);
        let duration = self.duration(PALETTE_TIME);
        self.motion.palette.go(1.0, duration, Instant::now());
        let proxy = self.proxy.clone();
        let home = self.home.clone();
        let request = self.usage_request;
        let run = self.run_id;
        let path = self.config.usage_history.then(|| self.history_path()).flatten();
        let latest = self.latest_usage.clone();
        std::thread::spawn(move || {
            let report = pane.is_none().then(|| usage::collect(&home, std::time::SystemTime::now()));
            let dashboard = crate::usage_view::dashboard(path.as_deref(), latest.as_ref(), run, pane, report);
            let _ = proxy.send_event(Event::Usage(request, dashboard));
        });
        self.redraw();
    }

    fn token_usage(path: &std::path::Path) -> Option<tty_assistant::TokenUsage> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }

    fn finish_counters(&self, id: PaneId, path: &std::path::Path) {
        if self.config.usage_history
            && let Some(history) = self.history_path()
            && let Some(tokens) = Self::token_usage(path)
        {
            let Some(pane) = self.panes.get(&id) else { return };
            let mut frame = TelemetryFrame {
                run: self.run_id,
                timestamp_unix_ms: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
                panes: vec![PaneTelemetry { pane_id: id, root_pid: pane.session.pid().unwrap_or_default(), ..PaneTelemetry::default() }],
                ..TelemetryFrame::default()
            };
            frame.set_tokens(id, tokens.prompt, tokens.generated);
            if let Err(error) = TelemetryHistory::append(&history, &frame) {
                eprintln!("No se pudieron guardar los tokens finales: {error}");
                return;
            }
        }
        // Los ajustes y la conversación de un chat solo valen mientras está abierto.
        for file in [path.to_path_buf(), tty_assistant::settings_path(path), path.with_extension("transcript.md")] {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Lee en segundo plano los tokens recientes de los registros de los agentes.
    /// Algún panel tiene un agente o un chat local: entonces se ven el medidor y el consumo.
    fn has_agents(&self) -> bool {
        self.panes.values().any(|p| p.agent.is_some() || p.local_model.is_some())
    }

    fn sample_meter(&mut self) {
        let (home, proxy) = (self.home.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let live = usage::live(&home, std::time::SystemTime::now(), 60);
            let _ = proxy.send_event(Event::Live(live));
        });
    }

    /// Suma lo que han consumido los chats locales (por sus contadores) en el último minuto.
    fn local_tokens_per_minute(&mut self) -> u64 {
        let total: u64 = self
            .panes
            .values()
            .filter_map(|p| p.counters.as_deref().and_then(Self::token_usage))
            .map(|t| t.prompt + t.generated)
            .sum();
        let now = Instant::now();
        self.meter_local.push_back((now, total));
        while self.meter_local.len() > 1 && self.meter_local.front().is_some_and(|(at, _)| now.duration_since(*at) > Duration::from_secs(60)) {
            self.meter_local.pop_front();
        }
        total.saturating_sub(self.meter_local.front().map_or(total, |(_, t)| *t))
    }

    fn meter_row(&self) -> MeterRow {
        let (live, local) = self.meter_now;
        let total = live.claude + live.codex + local;
        let note = self
            .latest_usage
            .as_ref()
            .and_then(|f| f.model_bytes)
            .filter(|bytes| *bytes > 0)
            .map_or_else(String::new, |bytes| format!("Ollama en RAM · {}", crate::usage_view::size(bytes)));
        MeterRow {
            value: format!("{} tok/min", usage::short(total)),
            detail: format!("Claude {} · Codex {} · Local {}", usage::short(live.claude), usage::short(live.codex), usage::short(local)),
            note,
            points: self.meter_points.iter().copied().collect(),
        }
    }

    fn sample_usage(&mut self) {
        let Some(mut sampler) = self.telemetry.take() else { return };
        let panes: Vec<_> = self.panes.iter().filter_map(|(&id, pane)| {
            Some((id, pane.session.pid()?, pane.counters.clone()))
        }).collect();
        let path = self.config.usage_history.then(|| self.history_path()).flatten();
        let proxy = self.proxy.clone();
        let run = self.run_id;
        let measure_models = self.models_available;
        std::thread::spawn(move || {
            let roots: Vec<_> = panes.iter().map(|(id, pid, _)| (*id, *pid)).collect();
            let mut frame = sampler.sample(&roots);
            frame.run = run;
            if measure_models {
                frame.model_bytes = tty_assistant::Chat::running_models().ok().map(|models| {
                    models.iter().fold(0u64, |sum, model| sum.saturating_add(model.size))
                });
            }
            for (id, _, file) in panes {
                if let Some(tokens) = file.as_deref().and_then(Self::token_usage) {
                    frame.set_tokens(id, tokens.prompt, tokens.generated);
                }
            }
            if let Some(path) = path
                && let Err(error) = TelemetryHistory::append(&path, &frame)
            {
                eprintln!("No se pudo guardar el historial de consumo: {error}");
            }
            let _ = proxy.send_event(Event::Telemetry(sampler, frame));
        });
    }

    fn start_rename(&mut self, index: usize) {
        let Some(tab) = self.workspace.tabs.get(index) else { return };
        let Some(&first) = tab.panes().first() else { return };
        let current = tab.name.clone().unwrap_or_default();
        self.rename = Some((first, current));
        self.side_searching = false;
        self.close_search();
        self.redraw();
    }

    fn renaming_index(&self) -> Option<usize> {
        let (pane, _) = self.rename.as_ref()?;
        self.workspace.tabs.iter().position(|t| t.panes().contains(pane))
    }

    fn finish_rename(&mut self, keep: bool) {
        let index = self.renaming_index();
        let Some((_, name)) = self.rename.take() else { return };
        if keep && let Some(tab) = index.and_then(|i| self.workspace.tabs.get_mut(i)) {
            let name = name.trim();
            tab.name = (!name.is_empty()).then(|| name.to_owned());
            self.changed();
        }
        self.redraw();
    }

    fn rename_text(&mut self, text: &str) {
        if let Some((_, name)) = &mut self.rename {
            name.extend(text.chars().filter(|c| !c.is_control()));
            *name = name.chars().take(64).collect();
            self.redraw();
        }
    }

    fn rename_key(&mut self, event: &KeyEvent) {
        match &event.logical_key {
            WKey::Named(NamedKey::Escape) => self.finish_rename(false),
            WKey::Named(NamedKey::Enter) => self.finish_rename(true),
            WKey::Named(NamedKey::Backspace) => {
                if let Some((_, name)) = &mut self.rename {
                    name.pop();
                }
                self.redraw();
            }
            _ => {
                if let Some(text) = event.text.clone() {
                    self.rename_text(&text);
                }
            }
        }
    }

    /// Algo de lo que se guarda ha cambiado.
    fn changed(&mut self) {
        if self.session_path.is_some() {
            self.save_at = Some(Instant::now() + SAVE_DELAY);
        }
    }

    fn save_session(&mut self) {
        self.save_at = None;
        let Some(path) = &self.session_path else { return };
        if !self.config.restore_session {
            return;
        }
        let saved = self.workspace.save(self.sidebar, |id| {
            let pane = self.panes.get(&id)?;
            pane.status.cwd.clone().or_else(|| pane.start_dir.clone())
        });
        if saved.tabs.is_empty() {
            // Se cerró el último panel: la próxima vez se empieza de cero.
            let _ = std::fs::remove_file(path);
            self.saved = None;
        } else if self.saved.as_ref() != Some(&saved) {
            match saved.store(path) {
                Ok(()) => self.saved = Some(saved),
                Err(error) => eprintln!("no se pudo guardar la sesión: {error}"),
            }
        }
    }

    /// Abre los paneles de la última vez; `false` si no había nada que recuperar.
    fn restore_session(&mut self) -> bool {
        let saved = self
            .session_path
            .as_deref()
            .filter(|_| self.config.restore_session)
            .and_then(Saved::load);
        let Some(saved) = saved else { return false };
        let (workspace, panes) = Workspace::restore(&saved);
        if panes.is_empty() {
            return false;
        }
        self.workspace = workspace;
        if saved.sidebar {
            self.sidebar = true;
            self.refresh_models();
            self.motion.sidebar = Tween::still(1.0);
            self.poll_soon();
        }
        for (id, cwd) in panes {
            if let Err(error) = self.spawn_pane(id, cwd) {
                self.workspace.close(id);
                self.config_error = Some(format!("no se pudo recuperar un panel: {error}"));
            }
        }
        !self.panes.is_empty()
    }

    /// Coloca los paneles de la pestaña activa y ajusta sus rejillas.
    fn relayout(&mut self) {
        let Some(area) = self.content_area() else { return };
        let animations = self.config.animations && !self.reduce_motion;
        let Some(state) = &mut self.state else { return };
        state.gpu.renderer.set_animations(animations);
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
        self.link = None;
        self.changed();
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
                self.apply_look();
                self.apply_hotkey();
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
        self.spawn_command(id, self.command(cwd), None, None)
    }

    fn spawn_command(&mut self, id: PaneId, command: Command, local_model: Option<String>, counters: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
        // El programa arranca ya con el tamaño que tendrá su panel.
        let planned = self.content_area().zip(self.workspace.tab()).and_then(|(area, tab)| {
            let rect = tab.layout(area, 1.0).into_iter().find(|(pane, _)| *pane == id)?.1;
            Some(grid_size(rect, &self.state.as_ref()?.gpu.renderer))
        });
        let size = planned.unwrap_or(Size { cols: 80, rows: 24 });
        let (proxy, scrollback) = (self.proxy.clone(), self.config.scrollback);
        let start_dir = command.cwd.clone();
        let session = Session::spawn(
            command,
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
            project: agents::project_name(start_dir.as_deref().unwrap_or(&self.home), &self.home),
            alerts: 0,
            attention: false,
            start_dir,
            local_model,
            counters,
            chat: None,
            recording: None,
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
    fn pane_busy(pane: &PaneState) -> bool {
        pane.status.exited.is_none() && (pane.local_model.is_some() || pane.session.busy())
    }

    fn close_pane(&mut self, event_loop: &ActiveEventLoop, id: PaneId) {
        let busy = self.panes.get(&id).is_some_and(Self::pane_busy);
        if busy && !self.confirmed(Closing::Pane(id)) {
            return;
        }
        self.remove_pane(event_loop, id);
    }

    fn remove_pane(&mut self, event_loop: &ActiveEventLoop, id: PaneId) {
        if self.dictate.pane == Some(id) {
            self.voice_reset();
        }
        if let Some(pane) = self.panes.get(&id).filter(|p| p.local_model.is_none())
            && let Some(dir) = pane.status.cwd.clone().or_else(|| pane.start_dir.clone())
        {
            self.closed.push(dir);
            if self.closed.len() > 10 {
                self.closed.remove(0);
            }
        }
        let closed = self.workspace.close(id);
        if self.menu.is_some_and(|(pane, _)| pane == id) {
            self.menu = None;
        }
        if let Some(path) = self.panes.get(&id).and_then(|pane| pane.counters.as_deref()) {
            self.finish_counters(id, path);
        }
        self.panes.remove(&id);
        match closed {
            Closed::Everything => event_loop.exit(),
            Closed::Unknown => {}
            Closed::Pane | Closed::Tab => self.relayout(),
        }
    }

    fn close_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.panes.values().any(Self::pane_busy) && !self.confirmed(Closing::Window) {
            return;
        }
        for (&id, pane) in &self.panes {
            if let Some(path) = pane.counters.as_deref() {
                self.finish_counters(id, path);
            }
        }
        event_loop.exit();
    }

    fn confirmed(&mut self, what: Closing) -> bool {
        #[cfg(target_os = "macos")]
        {
            use objc2::MainThreadMarker;
            use objc2_app_kit::{NSAlert, NSAlertSecondButtonReturn};
            use objc2_foundation::NSString;

            let Some(main_thread) = MainThreadMarker::new() else { return false };
            let (title, message) = match what {
                Closing::Pane(id) => {
                    let title = self.panes.get(&id).map(|pane| {
                        pane.local_model.clone().or_else(|| {
                            let argv = pane.session.foreground()?;
                            std::path::Path::new(argv.first()?).file_name()?.to_str().map(str::to_owned)
                        }).unwrap_or_else(|| Self::title_of(pane))
                    }).unwrap_or_default();
                    ("Cerrar panel", format!("Se interrumpirá el programa activo en «{title}»."))
                }
                Closing::Tab(_) => ("Cerrar pestaña", "Se interrumpirán los programas activos de la pestaña.".into()),
                Closing::Window => ("Cerrar ventana", "Se interrumpirán los programas activos de la ventana.".into()),
            };
            let alert = NSAlert::new(main_thread);
            alert.setMessageText(&NSString::from_str(title));
            alert.setInformativeText(&NSString::from_str(&message));
            let cancel = alert.addButtonWithTitle(&NSString::from_str("Cancelar"));
            cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
            alert.addButtonWithTitle(&NSString::from_str(title));
            alert.runModal() == NSAlertSecondButtonReturn
        }
        #[cfg(not(target_os = "macos"))]
        {
        if self.pending_close.is_some_and(|(at, pending)| pending == what && at.elapsed() < CONFIRM) {
            self.pending_close = None;
            return true;
        }
        self.pending_close = Some((Instant::now(), what));
        self.redraw();
        false
        }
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
        if self.sidebar && self.dossiers_at.is_none_or(|at| now.duration_since(at) >= DOSSIER_POLL) {
            self.dossiers_at = Some(now);
            let dir = std::env::var_os("CLAUDE_TEAM_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| self.home.join("Library/Application Support/Claude Team"));
            let found = ecosystem::dossiers(&dir, std::time::SystemTime::now());
            changed = found != self.dossiers;
            self.dossiers = found;
        }
        for pane in self.panes.values_mut() {
            let agent = pane.session.foreground().and_then(|argv| Agent::detect(&argv));
            pane.status.last_output = pane.session.status().last_output;
            let state = (agent.is_some() || pane.local_model.is_some())
                .then(|| agents::classify(now, pane.status.last_output, pane.last_input));
            // Los ajustes pueden cambiarse desde el propio chat (/modelo, /internet…).
            if let Some(settings) = pane.counters.as_deref().and_then(|c| tty_assistant::read_settings(&tty_assistant::settings_path(c)))
                && pane.chat.as_ref() != Some(&settings)
            {
                if !settings.model.is_empty() {
                    pane.local_model = Some(settings.model.clone());
                }
                pane.chat = Some(settings);
                changed = true;
            }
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
        self.sidebar || self.panes.values().any(|p| p.agent_state == Some(AgentState::Working))
    }

    fn poll_soon(&mut self) {
        self.poll_at.get_or_insert_with(|| Instant::now() + POLL);
    }

    fn title_of(pane: &PaneState) -> String {
        pane.local_model.clone().or_else(|| pane.status
            .title
            .clone()
            .filter(|t| !t.is_empty())
            .or_else(|| pane.agent.map(|a| a.name().to_owned()))
            .or_else(|| pane.status.cwd.as_ref()?.file_name().map(|n| n.to_string_lossy().into_owned()))
            ).unwrap_or_else(|| "shell".into())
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
                    agent: pane.agent.or_else(|| pane.local_model.as_ref().map(|_| Agent::Ollama)),
                    state: if pane.attention { Some(AgentState::Attention) } else { pane.agent_state },
                    since: pane.agent_state.map(|_| agents::ago(pane.since.elapsed())).unwrap_or_default(),
                    focused: Some(id) == focused,
                })
            })
            .collect();
        // Con un Ollama activo se ofrece aunque su programa no esté en el PATH.
        let mut installed = self.installed.clone();
        if self.models_available && !installed.contains(&Agent::Ollama) {
            installed.push(Agent::Ollama);
        }
        // Al abrir se ve poco: lo de agentes aparece cuando hay alguno, los dossiers en
        // pausa no se listan y los botones de cada sesión salen al pasar el puntero.
        let with_agents = entries.iter().any(|e| e.agent.is_some());
        let dossiers: Vec<_> = self.dossiers.iter().filter(|d| d.status != "Pausado").cloned().collect();
        let mut rows = agents::sidebar_rows(&entries, self.filter, &self.side_query, &installed, &dossiers);
        if with_agents {
            rows.insert(2, SideRow::Control(SideAction::GlobalUsage, "Consumo global".into()));
            rows.insert(2, SideRow::Meter(self.meter_row()));
        } else if self.filter == agents::Filter::All {
            rows.retain(|row| !matches!(row, SideRow::Filters(_)));
        }
        let searching = self.side_searching || !self.side_query.is_empty() || entries.len() > 5;
        if !searching {
            rows.retain(|row| !matches!(row, SideRow::Search));
        }
        let hovered = match self.hover {
            Some(Hit::Session(id) | Hit::Control(SideAction::SessionMenu(id) | SideAction::ExtractContext(id) | SideAction::CloseSession(id))) => Some(id),
            _ => None,
        };
        let mut rows: Vec<_> = rows.into_iter().flat_map(|row| {
            let extra = match &row {
                SideRow::Session(entry) if hovered == Some(entry.pane) => vec![
                    SideRow::Control(SideAction::SessionMenu(entry.pane), "⋯".into()),
                    SideRow::Control(SideAction::ExtractContext(entry.pane), "⧉".into()),
                    SideRow::Control(SideAction::CloseSession(entry.pane), "×".into()),
                ],
                _ => Vec::new(),
            };
            std::iter::once(row).chain(extra)
        }).collect();
        // El objetivo del laboratorio, solo cuando se ha fijado.
        let vars = self.vars();
        let lab: Vec<String> = ["IP", "LHOST"].iter().filter_map(|k| vars.get(*k).map(|v| format!("{k} {v}"))).collect();
        if !lab.is_empty() {
            let at = rows.iter().position(|r| matches!(r, SideRow::NewSession)).unwrap_or(rows.len());
            rows.insert(at, SideRow::Heading(format!("Laboratorio · {}", lab.join(" · "))));
        }
        if let Some(bytes) = self.latest_usage.as_ref().and_then(|f| f.model_bytes).filter(|b| *b > 0) {
            rows.push(SideRow::Control(SideAction::UnloadModels, format!("Liberar RAM de Ollama · {}", crate::usage_view::size(bytes))));
        }
        rows
    }

    fn toggle_sidebar(&mut self) {
        self.sidebar = !self.sidebar;
        self.changed();
        self.side_searching = false;
        self.side_scroll = 0.0;
        let duration = self.duration(SIDEBAR_TIME);
        self.motion.sidebar.go(if self.sidebar { 1.0 } else { 0.0 }, duration, Instant::now());
        if self.sidebar {
            self.dossiers_at = None;
            self.refresh_models();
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
            pane.session.input(format!("{}\r", agent.launch_line(self.config.agent_bell)).into_bytes());
            self.poll_soon();
        }
    }

    /// Lee los modelos instalados de Ollama sin molestar si no está activo.
    fn refresh_models(&mut self) {
        if self.models_pending {
            return;
        }
        self.models_pending = true;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = tty_assistant::Chat::models().map(|models| (models, None));
            let _ = proxy.send_event(Event::Models(result, false));
        });
    }

    /// Descarga de memoria todos los modelos cargados; los archivos se conservan.
    fn unload_models(&mut self) {
        if self.models_pending {
            return;
        }
        self.models_pending = true;
        self.notify("Liberando la RAM de Ollama…");
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let freed = tty_assistant::Chat::unload_all()?;
                let message = if freed == 0 { "Ollama no tenía modelos cargados".to_owned() } else { format!("RAM liberada: {freed} modelo(s) descargado(s)") };
                Ok((tty_assistant::Chat::models()?, Some(message)))
            })();
            let _ = proxy.send_event(Event::Models(result, true));
        });
    }

    /// Panel con foco que habla con una IA.
    fn voice_wanted(&self) -> bool {
        self.config.voice && self.focused_pane().is_some_and(|p| p.status.exited.is_none() && (p.agent.is_some() || p.local_model.is_some()))
    }

    fn voice_shown(&self) -> bool {
        self.voice_wanted() || self.dictate.phase != Phase::Idle
    }

    fn scale(&self) -> f32 {
        self.state.as_ref().map_or(1.0, |s| s.window.scale_factor() as f32)
    }

    /// El puntero está sobre el botón del micrófono (solo si se ve).
    fn voice_hit(&self, position: PhysicalPosition<f64>) -> bool {
        if !self.voice_shown() || self.palette.is_some() || self.usage.is_some() || self.menu.is_some() {
            return false;
        }
        let now = Instant::now();
        if self.motion.voice_peek.value(now) < 0.5 {
            return false;
        }
        let Some(content) = self.content_area() else { return false };
        let scale = self.scale();
        if !voice_fits(content, scale) {
            return false;
        }
        let r = voice_geometry(content, scale, self.motion.voice_open.value(now));
        let (x, y) = (position.x as f32, position.y as f32);
        x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
    }

    fn voice_notify(&self) -> voice::Notify {
        let proxy = self.proxy.clone();
        std::sync::Arc::new(move |event| {
            let _ = proxy.send_event(Event::Voice(event));
        })
    }

    /// Termina y descarta cualquier dictado en curso.
    fn voice_reset(&mut self) {
        self.dictate.session = None;
        self.dictate.pane = None;
        self.dictate.phase = Phase::Idle;
        self.dictate.level = 0.0;
        self.dictate.caption.clear();
        self.dictate.deadline = None;
        self.redraw();
    }

    fn voice_fail(&mut self, failure: voice::Failure) {
        self.voice_reset();
        self.dictate.settings = failure.settings;
        let hint = if failure.settings.is_some() { " · Pulsa el micrófono para abrir Ajustes" } else { "" };
        self.notify(format!("{}{hint}", failure.message));
    }

    /// Empieza o termina de escuchar (botón del micrófono y ⇧⌘M).
    fn toggle_dictation(&mut self) {
        match self.dictate.phase {
            Phase::Asking | Phase::Finishing => {}
            Phase::Listening => {
                if let Some(session) = self.dictate.session.as_mut() {
                    session.finish();
                }
                self.dictate.phase = Phase::Finishing;
                self.dictate.deadline = Some(Instant::now() + VOICE_FINISH);
                self.redraw();
            }
            Phase::Idle => {
                if let Some(url) = self.dictate.settings.take() {
                    voice::open_settings(url);
                    return;
                }
                if !self.config.voice {
                    self.notify("El dictado está desactivado: pon voice = true en la configuración");
                    return;
                }
                if !self.voice_wanted() {
                    self.notify("Dictar solo funciona en un panel que habla con una IA");
                    return;
                }
                self.dictate.pane = self.workspace.focused();
                self.dictate.caption.clear();
                self.dictate.level = 0.0;
                match voice::access(&self.voice_notify()) {
                    Access::Granted => self.voice_begin(),
                    Access::Asking => {
                        self.dictate.phase = Phase::Asking;
                        self.notify("Concede el permiso del micrófono y del reconocimiento de voz");
                    }
                    Access::Denied(failure) => self.voice_fail(failure),
                }
            }
        }
    }

    fn voice_begin(&mut self) {
        match voice::Dictation::start(&self.config.voice_language, &self.voice_notify()) {
            Ok(session) => {
                let local = session.local;
                self.dictate.session = Some(session);
                self.dictate.phase = Phase::Listening;
                if !local {
                    self.notify("Sin modelo local del idioma: el dictado usa los servidores de Apple");
                }
                self.redraw();
            }
            Err(failure) => self.voice_fail(failure),
        }
    }

    fn voice_event(&mut self, event: Voice) {
        if self.dictate.phase == Phase::Idle {
            return;
        }
        match event {
            Voice::Ready => {
                if self.dictate.phase == Phase::Asking {
                    self.voice_begin();
                }
            }
            Voice::Level(level) => {
                if self.dictate.phase == Phase::Listening {
                    self.dictate.level = level.clamp(0.0, 1.0);
                    self.redraw();
                }
            }
            Voice::Partial(text) => {
                self.dictate.caption = text;
                self.redraw();
            }
            Voice::Done(text) => {
                let text = if text.trim().is_empty() { std::mem::take(&mut self.dictate.caption) } else { text };
                self.voice_finish(text);
            }
            Voice::Failed(failure) => self.voice_fail(failure),
        }
    }

    /// Escribe lo dictado, como un pegado y sin Intro, en el panel donde se empezó.
    fn voice_finish(&mut self, text: String) {
        let id = self.dictate.pane;
        self.voice_reset();
        let text = text.trim();
        if text.is_empty() {
            self.notify("No se ha oído nada");
            return;
        }
        let Some(pane) = id.and_then(|id| self.panes.get_mut(&id)) else { return };
        let bytes = encode_paste(&format!("{text} "), pane.status.modes);
        if pane.status.scroll_offset > 0 {
            pane.session.scroll_to_bottom();
        }
        pane.session.input(bytes);
        pane.last_input = Some(Instant::now());
        pane.attention = false;
        self.redraw();
    }

    fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((Instant::now(), text.into()));
        self.redraw();
    }

    /// Abre una terminal de chat con un modelo local. Sin modelo, el propio chat
    /// pregunta cuál usar si hay más de uno.
    fn launch_model(&mut self, model: Option<String>) {
        let Some(data) = self.session_path.as_deref().and_then(std::path::Path::parent) else { return };
        let cwd = self.focused_pane().and_then(|pane| pane.status.cwd.clone().or_else(|| pane.start_dir.clone()));
        let mut command = self.command(cwd);
        let program = match std::env::current_exe().ok().and_then(|path| path.into_os_string().into_string().ok()) {
            Some(program) => program,
            None => {
                self.notify("No se pudo localizar iNexoTTY");
                return;
            }
        };
        let id = self.workspace.new_tab();
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let directory = data.join("local-counters");
        if let Err(error) = std::fs::create_dir_all(&directory) {
            self.workspace.close(id);
            self.notify(format!("No se pudieron preparar los contadores: {error}"));
            self.relayout();
            return;
        }
        let counters = directory.join(format!("{stamp}-{id}.json"));
        let Some(counter_arg) = counters.to_str().map(str::to_owned) else {
            self.workspace.close(id);
            self.notify("Ruta de contadores no válida");
            return;
        };
        command.program = Some(program);
        command.kill_process_group = true;
        if self.config.agent_bell {
            command.env.push(("INEXOTTY_LOCAL_BELL".into(), "1".into()));
        } else {
            command.env_remove.push("INEXOTTY_LOCAL_BELL".into());
        }
        command.args = vec!["--local-chat".into(), counter_arg];
        command.args.extend(model.clone());
        match self.spawn_command(id, command, Some(model.unwrap_or_else(|| "Ollama".into())), Some(counters)) {
            Ok(()) => self.report_focus_change(),
            Err(error) => {
                self.workspace.close(id);
                self.notify(format!("No se pudo abrir Ollama: {error}"));
            }
        }
        self.relayout();
    }

    fn menu_items(&self, id: PaneId) -> Vec<MenuItem> {
        let item = |action, label: &str, value: String, toggle, danger| MenuItem { action, label: label.into(), value, toggle, danger };
        let mut items = Vec::new();
        if let Some(chat) = self.chat_settings(id) {
            let model = if chat.model.is_empty() { "sin elegir".to_owned() } else { chat.model.clone() };
            let label = if self.local_models.len() > 1 { "Cambiar de modelo" } else { "Modelo" };
            items.push(item(MenuAction::Model, label, model, None, false));
            items.push(item(MenuAction::Web, "Búsqueda y lectura en internet", String::new(), Some(chat.web), false));
            items.push(item(MenuAction::Equipment, "Manipulación del equipo", String::new(), Some(chat.equipment), false));
            items.push(item(MenuAction::Plugins, "Plugins y servidores MCP", String::new(), Some(chat.plugins), false));
            items.push(item(MenuAction::Approvals, "Aprobar las acciones automáticamente", String::new(), Some(chat.auto_approve), false));
            items.push(item(MenuAction::FreeRam, "Liberar la RAM de los modelos", String::new(), None, false));
        }
        items.push(item(MenuAction::Rename, "Renombrar la pestaña", String::new(), None, false));
        items.push(item(MenuAction::Extract, "Extraer el contexto (copiar y guardar)", String::new(), None, false));
        items.push(item(MenuAction::Usage, "Ver el consumo", String::new(), None, false));
        items.push(item(MenuAction::Close, "Cerrar la terminal", String::new(), None, true));
        items
    }

    /// Ajustes del chat local de un panel; `None` si el panel es una terminal normal.
    fn chat_settings(&self, id: PaneId) -> Option<tty_assistant::Settings> {
        let pane = self.panes.get(&id)?;
        let counters = pane.counters.as_deref()?;
        Some(
            tty_assistant::read_settings(&tty_assistant::settings_path(counters))
                .or_else(|| pane.chat.clone())
                .unwrap_or_else(|| tty_assistant::Settings {
                    model: pane.local_model.clone().filter(|m| m != "Ollama").unwrap_or_default(),
                    ..tty_assistant::Settings::default()
                }),
        )
    }

    /// Cambia un ajuste del chat de un panel. El chat lo lee antes de su siguiente mensaje.
    fn update_chat(&mut self, id: PaneId, change: impl FnOnce(&mut tty_assistant::Settings)) {
        let Some(mut settings) = self.chat_settings(id) else { return };
        change(&mut settings);
        let Some(path) = self.panes.get(&id).and_then(|p| p.counters.as_deref()).map(tty_assistant::settings_path) else { return };
        if let Err(error) = tty_assistant::write_settings(&path, &settings) {
            self.notify(format!("No se pudieron guardar los ajustes: {error}"));
            return;
        }
        if let Some(pane) = self.panes.get_mut(&id) {
            if !settings.model.is_empty() {
                pane.local_model = Some(settings.model.clone());
            }
            pane.chat = Some(settings);
        }
    }

    /// Copia al portapapeles y guarda en Descargas todo lo hablado y los resultados de un panel:
    /// la conversación limpia si es un chat de Ollama, y el texto completo de la terminal si no.
    fn extract_context(&mut self, id: PaneId) {
        let Some(pane) = self.panes.get(&id) else { return };
        let title = Self::title_of(pane);
        let chat = pane
            .counters
            .as_deref()
            .map(|c| c.with_extension("transcript.md"))
            .and_then(|path| std::fs::read_to_string(path).ok())
            .filter(|text| text.contains("## Tú"));
        let (mut text, from_chat) = match chat {
            Some(text) => (text, true),
            None => {
                let screen = pane.session.text().unwrap_or_default();
                let place = pane.status.cwd.as_ref().map_or_else(String::new, |p| format!(" en `{}`", p.display()));
                (format!("# Contexto de «{title}»\n\nTexto de la terminal{place}.\n\n````text\n{screen}\n````\n"), false)
            }
        };
        if !from_chat && text.lines().count() <= 6 {
            self.notify("No hay nada que extraer todavía");
            return;
        }
        // Si es enorme se conserva lo más reciente.
        const MAX: usize = 400_000;
        if text.chars().count() > MAX {
            let tail: String = text.chars().rev().take(MAX).collect::<Vec<_>>().into_iter().rev().collect();
            text = format!("(Se omite el principio por tamaño.)\n\n{tail}");
        }
        let stamp = std::process::Command::new("/bin/date")
            .arg("+%Y-%m-%d_%H-%M-%S")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs().to_string());
        let slug: String = title.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect::<String>().trim_matches('-').chars().take(40).collect();
        let path = tty_assistant::default_dir().join(format!("contexto-{slug}-{stamp}.md"));
        let saved = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()));
        let copied = arboard::Clipboard::new().and_then(|mut c| c.set_text(text.clone())).is_ok();
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let size = format!("{} líneas", text.lines().count());
        self.notify(match (copied, saved.is_ok()) {
            (true, true) => format!("Contexto copiado ({size}) y guardado en Descargas: {name}"),
            (true, false) => format!("Contexto copiado ({size}); no se pudo guardar el archivo"),
            (false, true) => format!("Contexto guardado en Descargas: {name}; no se pudo copiar"),
            (false, false) => "No se pudo copiar ni guardar el contexto".to_owned(),
        });
    }

    fn open_menu(&mut self, id: PaneId) {
        self.palette = None;
        self.usage = None;
        self.menu = Some((id, 0));
        if self.chat_settings(id).is_some() {
            self.refresh_models();
        }
        self.motion.palette = Tween::still(0.0);
        let duration = self.duration(PALETTE_TIME);
        self.motion.palette.go(1.0, duration, Instant::now());
        self.redraw();
    }

    fn activate_menu(&mut self, event_loop: &ActiveEventLoop, id: PaneId, action: MenuAction) {
        match action {
            MenuAction::Model => {
                let models = self.local_models.clone();
                if models.len() < 2 {
                    self.notify("Solo hay un modelo instalado en Ollama");
                } else {
                    self.update_chat(id, |s| {
                        let next = models.iter().position(|m| *m == s.model).map_or(0, |i| (i + 1) % models.len());
                        s.model = models[next].clone();
                    });
                }
            }
            MenuAction::Web => self.update_chat(id, |s| s.web = !s.web),
            MenuAction::Equipment => self.update_chat(id, |s| s.equipment = !s.equipment),
            MenuAction::Plugins => self.update_chat(id, |s| s.plugins = !s.plugins),
            MenuAction::Approvals => self.update_chat(id, |s| s.auto_approve = !s.auto_approve),
            MenuAction::FreeRam => self.unload_models(),
            MenuAction::Rename => {
                self.menu = None;
                if let Some(index) = self.workspace.tabs.iter().position(|t| t.panes().contains(&id)) {
                    self.start_rename(index);
                }
            }
            MenuAction::Extract => {
                self.menu = None;
                self.extract_context(id);
            }
            MenuAction::Usage => {
                self.menu = None;
                self.show_session_usage(id);
            }
            MenuAction::Close => {
                self.menu = None;
                self.hover = None;
                self.close_pane(event_loop, id);
            }
        }
        self.redraw();
    }

    /// Fila del menú bajo el puntero.
    fn menu_row_at(&self, position: PhysicalPosition<f64>) -> Option<usize> {
        let (id, _) = self.menu?;
        let state = self.state.as_ref()?;
        let size = state.window.inner_size();
        let window = Rect { x: 0.0, y: 0.0, w: size.width as f32, h: size.height as f32 };
        let (_, rows) = menu_geometry(window, state.window.scale_factor() as f32, self.menu_items(id).len());
        rows.iter().position(|r| r.contains(position.x as f32, position.y as f32))
    }

    /// Cambia a la pestaña del panel y le da el foco.
    /// Abre en una pestaña nueva la carpeta del último panel cerrado. Los programas no se recuperan.
    fn reopen_closed(&mut self) {
        let Some(dir) = self.closed.pop() else {
            self.notify("No hay nada cerrado que reabrir");
            return;
        };
        let id = self.workspace.new_tab();
        match self.spawn_pane(id, Some(dir)) {
            Ok(()) => {
                self.report_focus_change();
                self.relayout();
            }
            Err(error) => {
                self.workspace.close(id);
                self.notify(format!("No se pudo reabrir: {error}"));
                self.relayout();
            }
        }
    }

    /// Empieza o termina la grabación del panel con foco en un texto de Descargas.
    fn toggle_recording(&mut self) {
        let Some(id) = self.workspace.focused() else { return };
        let Some(pane) = self.panes.get(&id) else { return };
        if let Some(path) = pane.recording.clone() {
            let result = pane.session.record(None);
            if let Some(pane) = self.panes.get_mut(&id) {
                pane.recording = None;
            }
            let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            self.notify(match result {
                Ok(()) => format!("Grabación guardada en Descargas: {name}"),
                Err(error) => format!("Grabación cerrada con un aviso: {error}"),
            });
            return;
        }
        let stamp = std::process::Command::new("/bin/date")
            .arg("+%Y-%m-%d_%H-%M-%S")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs().to_string());
        let slug: String = Self::title_of(pane).chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect::<String>().trim_matches('-').chars().take(40).collect();
        let path = tty_assistant::default_dir().join(format!("grabacion-{slug}-{stamp}.txt"));
        let folder = pane.status.cwd.clone().or_else(|| pane.start_dir.clone()).map(|d| d.display().to_string()).unwrap_or_default();
        let header = format!("# Grabación de iNexoTTY · {} · {stamp}\n# Carpeta: {folder}\n\n", Self::title_of(pane));
        match std::fs::create_dir_all(tty_assistant::default_dir()).map_err(|e| e.to_string()).and_then(|()| pane.session.record(Some((path.clone(), header)))) {
            Ok(()) => {
                if let Some(pane) = self.panes.get_mut(&id) {
                    pane.recording = Some(path);
                }
                self.notify("Grabando este panel · ⇧⌘R para terminar");
            }
            Err(error) => self.notify(format!("No se pudo empezar a grabar: {error}")),
        }
    }

    /// Variables vigentes: por defecto, después la configuración y lo fijado en la paleta.
    fn vars(&self) -> std::collections::BTreeMap<String, String> {
        let mut vars = tty_core::snippets::defaults();
        vars.extend(self.config.vars.clone());
        vars.extend(self.lab_vars.clone());
        vars
    }

    fn snippets(&self) -> Vec<(String, String)> {
        tty_core::snippets::BUILTIN
            .iter()
            .map(|&(n, t)| (n.to_owned(), t.to_owned()))
            .chain(self.config.snippets.iter().map(|s| (s.name.clone(), s.text.clone())))
            .collect()
    }

    /// Nombres con las variables ya sustituidas, para ver a qué se aplican.
    fn snippet_names(&self) -> Vec<String> {
        let vars = self.vars();
        self.snippets().iter().map(|(name, _)| tty_core::snippets::expand(name, &vars).0).collect()
    }

    /// Escribe el fragmento en el panel sin Intro, para que se revise antes de ejecutarlo.
    fn write_snippet(&mut self, index: usize) {
        let Some((_, text)) = self.snippets().into_iter().nth(index) else { return };
        let (text, missing) = tty_core::snippets::expand(&text, &self.vars());
        if !missing.is_empty() {
            self.notify(format!("Falta fijar: ${} (paleta o [vars] en la configuración)", missing.join(", $")));
            return;
        }
        let Some(modes) = self.focused_pane().map(|p| p.status.modes) else { return };
        // Una sola línea: nunca se envía un salto que la ejecute.
        let line: String = text.chars().filter(|c| *c != '\n' && *c != '\r').collect();
        self.send(encode_paste(&line, modes));
    }

    /// Fija una variable con la selección o el portapapeles.
    fn set_lab_var(&mut self, name: &str) {
        let selected = self.focused_pane().and_then(|p| Some(p.selector.selection?.text(&p.frame)));
        let value = selected
            .filter(|s| !s.trim().is_empty())
            .or_else(|| arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok())
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        if !tty_core::snippets::valid_value(&value) {
            self.notify(format!("Selecciona o copia un valor válido para ${name} (sin espacios ni símbolos de shell)"));
            return;
        }
        self.notify(format!("${name} = {value}"));
        self.lab_vars.insert(name.to_owned(), value);
    }

    /// Pega en el panel de un agente la selección o la salida de la última orden, sin
    /// pulsar Intro: el usuario añade su pregunta y la envía. Va al agente que espera, o al primero.
    fn send_to_agent(&mut self) {
        let Some(from) = self.workspace.focused() else { return };
        let selected = self.panes.get(&from).and_then(|p| Some(p.selector.selection?.text(&p.frame))).filter(|s| !s.trim().is_empty());
        let Some(text) = selected.or_else(|| self.panes.get(&from)?.session.last_output()) else {
            self.notify("Selecciona texto o ejecuta una orden antes (hace falta la integración de la shell)");
            return;
        };
        let target = self
            .workspace
            .tabs
            .iter()
            .flat_map(|t| t.panes())
            .filter(|id| *id != from)
            .filter_map(|id| Some((id, self.panes.get(&id)?)))
            .filter(|(_, p)| p.agent.is_some() || p.local_model.is_some())
            .min_by_key(|(_, p)| (p.agent_state != Some(AgentState::Waiting), p.since))
            .map(|(id, _)| id);
        let Some(target) = target else {
            self.notify("No hay ningún agente abierto (Nueva sesión en la barra)");
            return;
        };
        // Bloque de código para que el agente distinga la salida de la pregunta.
        let block = format!("\n```\n{}\n```\n", text.trim_end());
        self.go_to(target);
        let Some(modes) = self.panes.get(&target).map(|p| p.status.modes) else { return };
        self.send(encode_paste(&block, modes));
        let name = self.panes.get(&target).and_then(|p| p.agent).map_or("el chat local", Agent::name);
        self.notify(format!("Enviado a {name} ({} líneas) · escribe tu pregunta", text.lines().count()));
    }

    fn copy_last_output(&mut self) {
        let Some(output) = self.focused_pane().and_then(|p| p.session.last_output()) else {
            self.notify("No hay salida que copiar (hace falta la integración de la shell)");
            return;
        };
        let lines = output.lines().count();
        match arboard::Clipboard::new().and_then(|mut c| c.set_text(output)) {
            Ok(()) => self.notify(format!("Salida copiada ({lines} líneas)")),
            Err(error) => self.notify(format!("No se pudo copiar: {error}")),
        }
    }

    /// Transforma la selección del panel, o el portapapeles si no hay, y copia el resultado.
    fn transform(&mut self, action: Action) {
        use tty_core::transform as t;
        let selected = self.focused_pane().and_then(|p| Some(p.selector.selection?.text(&p.frame))).filter(|s| !s.is_empty());
        let Some(input) = selected.or_else(|| arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()).filter(|s| !s.is_empty()) else {
            self.notify("Selecciona texto o cópialo antes");
            return;
        };
        let result = match action {
            Action::ToBase64 => Some(t::base64_encode(input.as_bytes())),
            Action::FromBase64 => t::base64_decode(input.trim()).map(t::readable),
            Action::ToUrl => Some(t::url_encode(&input)),
            Action::FromUrl => t::url_decode(input.trim()).map(t::readable),
            Action::ToHex => Some(t::hex_encode(input.as_bytes())),
            Action::FromHex => t::hex_decode(input.trim()).map(t::readable),
            _ => sha256(input.as_bytes()),
        };
        let Some(result) = result else {
            self.notify("El texto no tiene ese formato");
            return;
        };
        let shown: String = result.chars().filter(|c| !c.is_control()).take(80).collect();
        match arboard::Clipboard::new().and_then(|mut c| c.set_text(result)) {
            Ok(()) => self.notify(format!("Copiado: {shown}")),
            Err(error) => self.notify(format!("No se pudo copiar: {error}")),
        }
    }

    fn focused_folder(&self) -> Option<PathBuf> {
        self.focused_pane().and_then(|p| p.status.cwd.clone().or_else(|| p.start_dir.clone()))
    }

    fn reveal_folder(&mut self) {
        let Some(dir) = self.focused_folder().filter(|d| d.is_dir()) else {
            self.notify("No se conoce la carpeta de este panel");
            return;
        };
        // Solo carpetas: `open` no ejecuta nada dentro de ellas.
        let opener = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
        if let Err(error) = std::process::Command::new(opener).arg(dir).spawn() {
            self.notify(format!("No se pudo abrir la carpeta: {error}"));
        }
    }

    fn copy_folder(&mut self) {
        let Some(path) = self.focused_folder().map(|d| d.display().to_string()) else {
            self.notify("No se conoce la carpeta de este panel");
            return;
        };
        match arboard::Clipboard::new().and_then(|mut c| c.set_text(path)) {
            Ok(()) => self.notify("Ruta copiada"),
            Err(error) => self.notify(format!("No se pudo copiar: {error}")),
        }
    }

    /// Salta a la siguiente sesión que espera al usuario, si hay alguna.
    fn go_to_pending(&mut self) {
        // Con la barra oculta no hay sondeo: se mira el estado al pedirlo.
        self.poll_agents();
        let waiting: Vec<_> = self
            .panes
            .iter()
            .filter(|(_, p)| p.attention || p.agent_state == Some(AgentState::Waiting))
            .map(|(&id, p)| (id, p.attention, p.since))
            .collect();
        match agents::next_pending(&waiting, self.workspace.focused()) {
            Some(id) => self.go_to(id),
            None => self.notify("Ninguna otra sesión te está esperando"),
        }
    }

    fn go_to(&mut self, id: PaneId) {
        self.refocus(|w, _| {
            if let Some(index) = w.tabs.iter().position(|t| t.panes().contains(&id)) {
                w.select_tab(index);
                w.focus(id);
            }
        });
    }

    /// Cierra todos los paneles de una pestaña.
    fn close_tab(&mut self, event_loop: &ActiveEventLoop, index: usize) {
        let Some(panes) = self.workspace.tabs.get(index).map(|t| t.panes()) else { return };
        let Some(&first) = panes.first() else { return };
        let busy = panes.iter().any(|id| self.panes.get(id).is_some_and(Self::pane_busy));
        if busy {
            // El aviso se ve en la pestaña que se quiere cerrar.
            self.refocus(|w, _| w.select_tab(index));
            if !self.confirmed(Closing::Tab(first)) {
                return;
            }
        }
        self.hover = None;
        for id in panes {
            self.remove_pane(event_loop, id);
        }
    }

    /// Pulsación en la interfaz que rodea a la terminal.
    fn chrome_click(&mut self, event_loop: &ActiveEventLoop, hit: Hit) {
        self.side_searching = hit == Hit::Search;
        match hit {
            Hit::Toggle => self.toggle_sidebar(),
            Hit::Tab(index) => {
                self.refocus(|w, _| w.select_tab(index));
                let double = self.tab_click.take().is_some_and(|(at, i)| i == index && at.elapsed() < DOUBLE_CLICK);
                if double {
                    self.start_rename(index);
                } else {
                    self.tab_click = Some((Instant::now(), index));
                    self.drag = Some(Drag::Tab(index, self.mouse.x as f32, false));
                }
            }
            Hit::CloseTab(index) => self.close_tab(event_loop, index),
            Hit::NewTab => self.open(None),
            Hit::Titlebar => {
                let Some(state) = &self.state else { return };
                let double = self.titlebar_click.take().is_some_and(|at| at.elapsed() < Duration::from_millis(400));
                if double {
                    state.window.set_maximized(!state.window.is_maximized());
                } else {
                    self.titlebar_click = Some(Instant::now());
                    if let Err(error) = state.window.drag_window() {
                        eprintln!("no se pudo mover la ventana: {error}");
                    }
                }
            }
            Hit::Filter(filter) => {
                self.filter = filter;
                self.side_scroll = 0.0;
            }
            Hit::Session(pane) => self.go_to(pane),
            Hit::Launch(Agent::Ollama) => self.launch_model(None),
            Hit::Launch(agent) => self.launch(agent),
            Hit::Control(SideAction::GlobalUsage) => self.show_usage(),
            Hit::Control(SideAction::SessionMenu(id)) => self.open_menu(id),
            Hit::Control(SideAction::ExtractContext(id)) => self.extract_context(id),
            Hit::Control(SideAction::CloseSession(id)) => {
                self.hover = None;
                self.close_pane(event_loop, id);
            }
            Hit::Control(SideAction::UnloadModels) => self.unload_models(),
            Hit::Search | Hit::Sidebar | Hit::Content => {}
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
        self.side_scroll = 0.0;
        self.redraw();
    }

    fn report_focus_change(&mut self) {
        self.close_search();
        self.preedit.clear();
        self.pending_paste = None;
        self.seen();
        self.changed();
        self.redraw();
    }

    /// Ejecuta un cambio de foco o pestaña y avisa a los paneles afectados.
    fn refocus(&mut self, change: impl FnOnce(&mut Workspace, Rect)) {
        let Some(area) = self.content_area() else { return };
        let before = self.workspace.focused();
        let tab = self.workspace.active;
        change(&mut self.workspace, area);
        if tab != self.workspace.active {
            let duration = self.duration(TAB_TIME);
            if !duration.is_zero() {
                self.motion.fade = Tween::still(0.9);
                self.motion.fade.go(0.0, duration, Instant::now());
            }
        }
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
            Action::NewOllama => self.launch_model(None),
            Action::ExtractContext => {
                if let Some(id) = self.workspace.focused() {
                    self.extract_context(id);
                }
            }
            Action::ShowUsage => self.show_usage(),
            Action::NextPending => self.go_to_pending(),
            Action::ReopenTab => self.reopen_closed(),
            Action::Broadcast => {
                self.broadcast = !self.broadcast;
                self.notify(if self.broadcast { "Escribiendo en todos los paneles" } else { "Cada panel recibe solo lo suyo" });
            }
            Action::Record => self.toggle_recording(),
            Action::CopyLastOutput => self.copy_last_output(),
            Action::SetTarget => self.set_lab_var("IP"),
            Action::SendToAgent => self.send_to_agent(),
            Action::Dictate => self.toggle_dictation(),
            Action::SetLhost => self.set_lab_var("LHOST"),
            Action::Snippet(index) => self.write_snippet(index),
            Action::ToBase64 | Action::FromBase64 | Action::ToUrl | Action::FromUrl | Action::ToHex | Action::FromHex | Action::Sha256 => {
                self.transform(action);
            }
            Action::RevealFolder => self.reveal_folder(),
            Action::CopyFolder => self.copy_folder(),
            Action::ToggleMaximize => {
                let zoomed = self.workspace.toggle_zoom();
                let duration = self.duration(TAB_TIME);
                if !duration.is_zero() {
                    // El mismo velo que al cambiar de pestaña.
                    self.motion.fade = Tween::still(0.9);
                    self.motion.fade.go(0.0, duration, Instant::now());
                }
                if zoomed {
                    self.notify("Panel ampliado · ⇧⌘⏎ para volver");
                }
                self.relayout();
            }
            Action::RenameTab => self.start_rename(self.workspace.active),
            Action::MoveTabLeft | Action::MoveTabRight => {
                let from = self.workspace.active;
                let to = if action == Action::MoveTabLeft { from.checked_sub(1) } else { Some(from + 1) };
                if to.is_some_and(|to| self.workspace.move_tab(from, to)) {
                    self.motion.tab_x = Tween::still(-1.0);
                    self.changed();
                    self.redraw();
                }
            }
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
        if self.input_bench && bytes == b"x"
            && let Some(id) = self.workspace.focused()
        {
            self.input_probe = Some((id, Instant::now(), false));
        }
        if self.broadcast
            && let Some(focused) = self.workspace.focused()
        {
            // Los demás paneles visibles reciben lo mismo; el de foco, abajo.
            for id in self.workspace.tab().map(|t| t.visible()).unwrap_or_default() {
                if id != focused
                    && let Some(pane) = self.panes.get(&id)
                {
                    pane.session.input(bytes.clone());
                }
            }
        }
        let Some(pane) = self.focused_pane_mut() else { return };
        if pane.status.scroll_offset > 0 {
            pane.session.scroll_to_bottom();
        }
        pane.session.input(bytes);
        pane.last_input = Some(Instant::now());
        let answered = std::mem::take(&mut pane.attention);
        if pane.selector.clear() || had_paste || had_close || answered {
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
            WKey::Named(NamedKey::Enter) if shift => return Some(Some(Action::ToggleMaximize)),
            _ => {}
        }
        Some(match keys::character(&event.key_without_modifiers()).map(|c| c.to_ascii_lowercase()) {
            Some('f') => Some(Action::Search),
            Some('b') => Some(Action::ToggleSidebar),
            Some('a') if shift => Some(Action::NextPending),
            Some('t') if shift => Some(Action::ReopenTab),
            Some('i') if shift => Some(Action::Broadcast),
            Some('r') if shift => Some(Action::Record),
            Some('o') if shift => Some(Action::CopyLastOutput),
            Some('e') if shift => Some(Action::SendToAgent),
            Some('m') if shift => Some(Action::Dictate),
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
        // Confirmación para abrir un enlace en el navegador.
        if let Some((at, _, url)) = self.pending_link.clone() {
            self.pending_link = None;
            self.redraw();
            if at.elapsed() < CONFIRM {
                match &event.logical_key {
                    WKey::Named(NamedKey::Enter) => {
                        self.open_target(&Target::Web(url));
                        return;
                    }
                    WKey::Named(NamedKey::Escape) => return,
                    _ => {}
                }
            }
        }
        // Esc cancela el dictado sin escribir nada.
        if self.dictate.phase != Phase::Idle && event.logical_key == WKey::Named(NamedKey::Escape) {
            self.voice_reset();
            return;
        }
        let command = if cfg!(target_os = "macos") { self.modifiers.super_key() } else { self.modifiers.control_key() };
        // ⇧⌘P abre y cierra la paleta.
        if command
            && self.modifiers.shift_key()
            && keys::character(&event.key_without_modifiers()).is_some_and(|c| c.eq_ignore_ascii_case(&'p'))
        {
            self.usage = None;
            self.palette = if self.palette.is_some() { None } else { Some(Palette { snippets: self.snippet_names(), ..Palette::default() }) };
            self.side_searching = false;
            self.motion.palette = Tween::still(0.0);
            let duration = self.duration(PALETTE_TIME);
            self.motion.palette.go(1.0, duration, Instant::now());
            self.redraw();
            return;
        }
        if let Some((id, cursor)) = self.menu {
            let count = self.menu_items(id).len().max(1);
            match &event.logical_key {
                WKey::Named(NamedKey::ArrowDown) => self.menu = Some((id, (cursor + 1) % count)),
                WKey::Named(NamedKey::ArrowUp) => self.menu = Some((id, (cursor + count - 1) % count)),
                WKey::Named(NamedKey::Enter | NamedKey::Space) => {
                    if let Some(item) = self.menu_items(id).get(cursor) {
                        let action = item.action;
                        self.activate_menu(event_loop, id, action);
                    }
                }
                WKey::Named(NamedKey::Escape) => self.menu = None,
                _ => {}
            }
            self.redraw();
            return;
        }
        if self.usage.is_some() {
            match &event.logical_key {
                WKey::Named(NamedKey::ArrowDown) => self.scroll_usage(1),
                WKey::Named(NamedKey::ArrowUp) => self.scroll_usage(-1),
                WKey::Named(NamedKey::PageDown) => self.scroll_usage(8),
                WKey::Named(NamedKey::PageUp) => self.scroll_usage(-8),
                WKey::Named(NamedKey::Escape) => {
                    self.usage = None;
                    self.redraw();
                }
                _ => {}
            }
            return;
        }
        if self.palette.is_some() {
            self.palette_key(event_loop, &event);
            return;
        }
        if self.rename.is_some() {
            if self.preedit.is_empty() {
                self.rename_key(&event);
            }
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
        let panes = self.workspace.tab()?.visible();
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
        let over = self.voice_hit(position);
        if over != self.dictate.hover {
            self.dictate.hover = over;
            self.update_cursor();
            self.redraw();
        }
        if let Some((id, cursor)) = self.menu {
            if let Some(row) = self.menu_row_at(position).filter(|row| *row != cursor) {
                self.menu = Some((id, row));
                self.redraw();
            }
            return;
        }
        if self.drag.is_some() {
            self.drag_to(position);
            return;
        }
        if self.mouse_down.is_none() {
            let hit = self.current_layout().map(|l| l.hit(position.x as f32, position.y as f32));
            self.set_hover(hit.filter(|h| *h != Hit::Content && self.palette.is_none()));
            self.update_cursor();
            self.update_link();
        }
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

    fn drag_to(&mut self, position: PhysicalPosition<f64>) {
        let (x, y) = (position.x as f32, position.y as f32);
        match self.drag.take() {
            Some(Drag::Divider(divider)) => {
                let index = self.workspace.active;
                if self.workspace.tabs.get_mut(index).is_some_and(|t| t.set_divider(&divider, Some((x, y)))) {
                    self.drag = Some(Drag::Divider(divider));
                    self.relayout();
                } else {
                    self.drag = Some(Drag::Divider(divider));
                }
            }
            Some(Drag::Tab(mut index, start, mut moved)) => {
                moved |= (x - start).abs() > 6.0 * self.gap();
                if moved
                    && let Some(layout) = self.current_layout()
                    && let Some(over) = layout.tabs.iter().position(|t| x >= t.x && x < t.x + t.w)
                    && self.workspace.move_tab(index, over)
                {
                    index = over;
                    self.tab_click = None;
                    self.motion.tab_x = Tween::still(-1.0);
                    self.changed();
                    self.redraw();
                }
                self.drag = Some(Drag::Tab(index, start, moved));
            }
            Some(Drag::Scroll(id, grab, mut last)) => {
                if let Some((state, pane)) = self.state.as_ref().zip(self.panes.get_mut(&id))
                    && let Some(rows) = Some(f32::from(pane.size.rows))
                {
                    let history = pane.status.scrollback as f32;
                    let size = rows / (history + rows).max(1.0);
                    let top = state.gpu.renderer.scroll_thumb(pane.area, (0.0, size));
                    let bottom = state.gpu.renderer.scroll_thumb(pane.area, (1.0 - size, size));
                    let travel = (bottom.y - top.y).max(1.0);
                    let share = ((y - grab - top.y) / travel).clamp(0.0, 1.0);
                    let offset = ((1.0 - share) * history).round() as usize;
                    if offset != last {
                        pane.session.scroll(last as isize - offset as isize);
                        pane.selector.clear();
                        last = offset;
                    }
                }
                self.drag = Some(Drag::Scroll(id, grab, last));
            }
            None => {}
        }
    }

    /// Empieza a arrastrar un separador o el indicador de desplazamiento.
    fn grab(&mut self, position: PhysicalPosition<f64>) -> bool {
        let (x, y) = (position.x as f32, position.y as f32);
        if let Some(divider) = self.divider_at(position) {
            let double = self.divider_click.take().is_some_and(|(at, path)| path == divider.path && at.elapsed() < DOUBLE_CLICK);
            if double {
                // Doble clic: repartir otra vez por igual.
                let index = self.workspace.active;
                if self.workspace.tabs.get_mut(index).is_some_and(|t| t.set_divider(&divider, None)) {
                    self.relayout();
                }
            } else {
                self.divider_click = Some((Instant::now(), divider.path.clone()));
                self.drag = Some(Drag::Divider(divider));
            }
            return true;
        }
        let Some(id) = self.pane_at(position) else { return false };
        let Some(position) = self.scroll_position(id) else { return false };
        let (Some(state), Some(pane)) = (&self.state, self.panes.get(&id)) else { return false };
        let thumb = state.gpu.renderer.scroll_thumb(pane.area, position);
        let grip = GRIP * self.gap();
        let wide = Rect { x: thumb.x - grip, w: thumb.w + 2.0 * grip, ..thumb };
        if !wide.contains(x, y) {
            return false;
        }
        self.drag = Some(Drag::Scroll(id, y - thumb.y, pane.status.scroll_offset));
        true
    }

    fn mouse_button(&mut self, event_loop: &ActiveEventLoop, pressed: bool, button: MouseButton) {
        let button = match button {
            MouseButton::Left => Button::Left,
            MouseButton::Middle => Button::Middle,
            MouseButton::Right => Button::Right,
            _ => return,
        };
        let position = self.mouse;
        if !pressed && button == Button::Left && self.drag.take().is_some() {
            self.update_cursor();
            self.redraw();
            return;
        }
        if !pressed && button == Button::Left && std::mem::take(&mut self.dictate.swallow) {
            return;
        }
        if pressed {
            if self.rename.is_some() {
                self.finish_rename(true);
            }
            if let Some((id, _)) = self.menu {
                let row = self.menu_row_at(position).filter(|_| button == Button::Left);
                match row.and_then(|row| self.menu_items(id).get(row).map(|item| item.action)) {
                    Some(action) => self.activate_menu(event_loop, id, action),
                    None => self.menu = None,
                }
                self.redraw();
                return;
            }
            if self.usage.take().is_some() | self.palette.take().is_some() {
                self.redraw();
                return;
            }
            if button == Button::Left && self.voice_hit(position) {
                self.dictate.swallow = true;
                self.toggle_dictation();
                return;
            }
            let hit = self.current_layout().map(|l| l.hit(position.x as f32, position.y as f32));
            if let Some(hit) = hit.filter(|h| *h != Hit::Content) {
                if button == Button::Left {
                    self.chrome_click(event_loop, hit);
                } else if button == Button::Middle
                    && let Hit::Tab(index) | Hit::CloseTab(index) = hit
                {
                    self.close_tab(event_loop, index);
                }
                return;
            }
            if std::mem::take(&mut self.side_searching) {
                self.redraw();
            }
            if button == Button::Left {
                if let Some((id, link)) = self.link.clone() {
                    self.refocus(|w, _| w.focus(id));
                    self.open_target(&link.target);
                    return;
                }
                if self.grab(position) {
                    self.update_cursor();
                    return;
                }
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
            let clicked = pane.selector.selection.is_none();
            if clicked && button == Button::Left {
                self.ask_link(id);
            }
        }
        self.redraw();
    }

    fn scroll_sidebar(&mut self, delta: MouseScrollDelta, max: f32) {
        let Some(state) = &self.state else { return };
        let step = state.window.scale_factor() as f32 * 36.0;
        let pixels = match delta {
            MouseScrollDelta::LineDelta(_, y) => -y * step,
            MouseScrollDelta::PixelDelta(p) => -p.y as f32,
        };
        self.side_scroll = (self.side_scroll + pixels).clamp(0.0, max);
        self.redraw();
    }

    /// La rueda actúa sobre el panel bajo el puntero.
    fn scroll_usage(&mut self, amount: isize) {
        if let Some(dashboard) = &self.usage {
            self.usage_cursor = self.usage_cursor.saturating_add_signed(amount).min(dashboard.rows.len().saturating_sub(1));
            self.redraw();
        }
    }

    fn wheel(&mut self, delta: MouseScrollDelta) {
        if self.menu.is_some() {
            return;
        }
        if self.usage.is_some() {
            let y = match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                MouseScrollDelta::PixelDelta(point) => point.y as f32,
            };
            self.scroll_usage(-y.signum() as isize);
            return;
        }
        let layout = self.current_layout();
        if layout.as_ref().is_some_and(|l| l.hit(self.mouse.x as f32, self.mouse.y as f32) != Hit::Content) {
            if let Some(layout) = layout {
                self.scroll_sidebar(delta, layout.scroll_max);
            }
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
        let seen = self.focused && self.workspace.focused() == Some(id);
        let Some(pane) = self.panes.get_mut(&id) else { return };
        let previous_offset = pane.status.scroll_offset;
        pane.status = pane.session.snapshot(&mut pane.frame);
        if let Some((probe, start, ready)) = self.input_probe.as_mut()
            && *probe == id
            && pane.status.last_output.is_some_and(|output| output >= *start)
        {
            *ready = true;
        }
        if previous_offset != pane.status.scroll_offset {
            pane.selector.clear();
        }
        pane.selector.validate(&pane.frame);
        let mut moved = false;
        if let Some(cwd) = &pane.status.cwd {
            let project = agents::project_name(cwd, &self.home);
            moved = pane.start_dir.as_ref() != Some(cwd);
            pane.start_dir = Some(cwd.clone());
            pane.project = project;
        }
        let alerted = pane.status.alerts > pane.alerts;
        pane.alerts = pane.status.alerts;
        pane.attention |= alerted && !seen;
        let exited = pane.status.exited;
        if moved {
            self.changed();
        }
        // El enlace señalado puede haberse movido con la salida.
        if self.link.as_ref().is_some_and(|l| l.0 == id) {
            self.link = None;
            self.update_link();
        }
        // Con la ventana en segundo plano el Dock llama la atención sin robar el foco.
        if alerted && !self.focused && let Some(state) = &self.state {
            state.window.request_user_attention(Some(UserAttentionType::Informational));
        }
        self.poll_soon();
        // Una salida correcta cierra el panel; si falla, se muestra.
        if exited == Some(0) {
            self.remove_pane(event_loop, id);
            return;
        }
        self.redraw();
    }

    fn tab_titles(&self) -> Vec<TabLabel> {
        let renaming = self.renaming_index();
        self.workspace
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let pane = self.panes.get(&tab.focused);
                let title = match &self.rename {
                    Some((_, name)) if renaming == Some(index) => format!("{name}▏"),
                    _ => tab.name.clone().unwrap_or_else(|| pane.map_or_else(|| "shell".into(), Self::title_of)),
                };
                TabLabel {
                    title,
                    agent: pane.and_then(|p| p.agent.or_else(|| p.local_model.as_ref().map(|_| Agent::Ollama))),
                    attention: tab.panes().iter().any(|id| self.panes.get(id).is_some_and(|p| p.attention)),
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
        if let Some((_, pane, url)) = self.pending_link.as_ref().filter(|(at, pane, _)| at.elapsed() < CONFIRM && *pane == id) {
            let _ = pane;
            let short: String = if url.chars().count() > 56 { url.chars().take(55).chain(['…']).collect() } else { url.clone() };
            return Some(format!("¿Abrir {short} en el navegador? Intro o otro clic en el enlace · Esc cancela"));
        }
        if let Some((_, what)) = self.pending_close.filter(|(at, _)| at.elapsed() < CONFIRM) {
            let here = match what {
                Closing::Pane(pane) => pane == id,
                Closing::Tab(_) | Closing::Window => focused,
            };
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
        if self.broadcast && self.workspace.tab().is_some_and(|t| t.visible().len() > 1) {
            let key = if cfg!(target_os = "macos") { "⇧⌘I" } else { "Ctrl+Mayús+I" };
            return Some(format!("⇉ Lo que escribes llega a todos los paneles · {key} para parar"));
        }
        if !focused {
            // Un panel visible sin foco enseña lo que pide el programa.
            return self.panes.get(&id).filter(|p| p.attention).and_then(|p| p.status.notice.clone());
        }
        if let Some((_, _, text)) = self.pending_paste.as_ref().filter(|(at, pane, _)| at.elapsed() < CONFIRM && *pane == id) {
            return Some(format!("Vas a pegar {} líneas. Repite ⌘V para confirmar.", text.lines().count()));
        }
        if let Some((_, text)) = self.notice.as_ref().filter(|(at, _)| at.elapsed() < NOTICE) {
            return Some(text.clone());
        }
        if self.panes.get(&id).is_some_and(|p| p.recording.is_some()) && self.config_error.is_none() {
            return Some("● Grabando este panel · ⇧⌘R para terminar".into());
        }
        self.config_error
            .as_ref()
            .map(|e| format!("Configuración no aplicada: {}", e.split_whitespace().collect::<Vec<_>>().join(" ")))
    }

    fn draw(&mut self) -> bool {
        let tabs = self.tab_titles();
        let focused_id = self.workspace.focused();
        let visible = self.workspace.tab().map(|t| t.visible()).unwrap_or_default();
        let banners: Vec<Option<String>> = visible.iter().map(|&id| self.banner(id, Some(id) == focused_id)).collect();
        let title = self
            .focused_pane()
            .and_then(|p| p.status.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "iNexoTTY".into());
        let matches = self.palette.as_ref().map(|p| p.matches()).unwrap_or_default();
        let items: Vec<(&str, &str)> = matches.iter().map(|m| (m.1.as_str(), m.2)).collect();
        let menu_items = self.menu.map(|(id, _)| self.menu_items(id)).unwrap_or_default();
        let menu_rows: Vec<MenuRow<'_>> = menu_items
            .iter()
            .map(|i| MenuRow { label: &i.label, value: &i.value, toggle: i.toggle, danger: i.danger })
            .collect();
        let menu_title = self.menu.and_then(|(id, _)| self.panes.get(&id)).map(Self::title_of).unwrap_or_default();
        let menu_hint = if self.menu.is_some_and(|(id, _)| self.chat_settings(id).is_some()) {
            "Los cambios se aplican al siguiente mensaje"
        } else {
            "Terminal"
        };
        let now = Instant::now();
        let progress = self.motion.sidebar.value(now);
        let side_rows = if progress > 0.0 { self.side_rows() } else { Vec::new() };
        let Some(layout) = self.layout_at(progress, &side_rows) else { return false };
        // Los paneles ya tienen su tamaño final; solo se desplazan mientras se abre la barra.
        let shift = layout.content.x - self.content_area().map_or(layout.content.x, |c| c.x);
        // La píldora de la pestaña activa se desliza hasta su sitio.
        let target = layout.tabs.get(self.workspace.active).copied().unwrap_or_default();
        if self.motion.tab_x.target() < 0.0 {
            self.motion.tab_x = Tween::still(target.x);
            self.motion.tab_w = Tween::still(target.w);
        } else {
            let duration = self.duration(TAB_TIME);
            self.motion.tab_x.go(target.x, duration, now);
            self.motion.tab_w.go(target.w, duration, now);
        }
        let highlight = Rect { x: self.motion.tab_x.value(now), w: self.motion.tab_w.value(now), ..target };
        let hover = Hover {
            on: self.hover,
            leaving: self.motion.leaving.map(|(hit, tween)| (hit, tween.value(now))),
        };
        let pulse = if self.config.animations && !self.reduce_motion {
            (self.started.elapsed().as_secs_f32() % PULSE_PERIOD) / PULSE_PERIOD
        } else {
            1.0
        };
        let palette_progress = self.motion.palette.value(now);
        let fade = self.motion.fade.value(now);
        let content_fits = voice_fits(layout.content, self.scale());
        let (peek_to, open_to) = (
            if self.voice_shown() && content_fits { 1.0 } else { 0.0 },
            if self.dictate.phase == Phase::Listening { 1.0 } else { 0.0 },
        );
        let voice_time = self.duration(VOICE_TIME);
        if self.motion.voice_peek.target() != peek_to {
            self.motion.voice_peek.go(peek_to, voice_time, now);
        }
        if self.motion.voice_open.target() != open_to {
            self.motion.voice_open.go(open_to, voice_time, now);
        }
        let (voice_peek, voice_open) = (self.motion.voice_peek.value(now), self.motion.voice_open.value(now));
        let motion = &self.motion;
        let mut animating = [motion.sidebar, motion.palette, motion.tab_x, motion.tab_w, motion.fade]
            .iter()
            .any(|t| t.running(now))
            || motion.leaving.is_some_and(|(_, t)| t.running(now))
            || motion.voice_peek.running(now)
            || motion.voice_open.running(now);
        let scrolls: Vec<Option<(f32, f32)>> = visible.iter().map(|&id| self.scroll_position(id)).collect();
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
                columns_in_frame(&pane.frame, query)
            })
            .collect();
        let empty: &[(u16, u16, u16)] = &[];
        let panes: Vec<tty_render::Pane<'_>> = visible
            .iter()
            .zip(&selections)
            .zip(&banners)
            .zip(&marks)
            .zip(&scrolls)
            .filter_map(|((((id, selected), banner), marks), scroll)| {
                let pane = self.panes.get(id)?;
                let has_focus = Some(*id) == focused_id;
                Some(tty_render::Pane {
                    id: *id,
                    area: Rect { x: pane.area.x + shift, ..pane.area },
                    frame: &pane.frame,
                    selected: Some(selected),
                    marks,
                    focused: self.focused && has_focus && self.palette.is_none() && self.usage.is_none() && self.menu.is_none(),
                    preedit: if has_focus && self.palette.is_none() { &self.preedit } else { "" },
                    banner: banner.as_deref(),
                    link: self.link.as_ref().filter(|l| l.0 == *id).map_or(empty, |l| &l.1.cells),
                    scroll: *scroll,
                })
            })
            .collect();
        let scene = Scene {
            layout: &layout,
            panes: &panes,
            tabs: &tabs,
            active_tab: self.workspace.active,
            highlight,
            hover,
            sidebar: SideView {
                filter: self.filter,
                query: &self.side_query,
                searching: self.side_searching,
                pulse,
            },
            palette: self.palette.as_ref().filter(|_| self.usage.is_none() && self.menu.is_none()).map(|p| tty_render::Palette {
                query: &p.query,
                items: &items,
                selected: p.selected,
                read_only: false,
                progress: palette_progress,
            }),
            usage: self.usage.as_ref().filter(|_| self.menu.is_none()).map(|dashboard| UsageView {
                title: &self.usage_title,
                dashboard,
                loading: dashboard.is_empty(),
                cursor: self.usage_cursor,
                progress: palette_progress,
            }),
            menu: self.menu.map(|(_, selected)| MenuView {
                title: &menu_title,
                subtitle: menu_hint,
                rows: &menu_rows,
                selected,
                progress: palette_progress,
            }),
            fade,
            voice: (voice_peek > 0.001).then_some(VoiceView {
                peek: voice_peek,
                open: voice_open,
                listening: self.dictate.phase == Phase::Listening,
                busy: matches!(self.dictate.phase, Phase::Asking | Phase::Finishing),
                hover: self.dictate.hover,
                level: if self.config.animations && !self.reduce_motion { self.dictate.level } else { 0.0 },
                caption: &self.dictate.caption,
            }),
        };
        let view = texture.texture.create_view(&Default::default());
        let size = (gpu.config.width, gpu.config.height);
        match gpu.renderer.draw(&gpu.device, &gpu.queue, &view, size, &scene) {
            Ok(moving) => animating |= moving,
            Err(error) => eprintln!("error de dibujo: {error}"),
        }
        state.window.pre_present_notify();
        gpu.queue.present(texture);
        if let Some((id, at, true)) = self.input_probe
            && visible.contains(&id)
        {
            eprintln!("entrada_a_presentacion_ms={:.3}", at.elapsed().as_secs_f64() * 1_000.0);
            self.input_probe = None;
        }
        drop(panes);
        // Mientras haya movimiento se pide el siguiente fotograma; en reposo, ninguno.
        if animating {
            state.window.request_redraw();
        }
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

/// Carga y prepara las fuentes en paralelo al arranque de la ventana: es lo que
/// más tarda de lo que depende de la app.
pub fn load_fonts() -> JoinHandle<Fonts> {
    std::thread::spawn(|| {
        let mut fonts = Fonts::new();
        // La configuración se relee luego; aquí solo interesa la familia.
        let config = tty_config::default_path().and_then(|p| tty_config::load(&p).ok()).unwrap_or_default();
        tty_render::warm_fonts(&mut fonts, &config.font.family);
        fonts
    })
}

/// Preferencia de accesibilidad «Reducir movimiento».
fn system_reduces_motion() -> bool {
    #[cfg(target_os = "macos")]
    return objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    #[cfg(not(target_os = "macos"))]
    false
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
            if !self.restore_session() {
                self.workspace = Workspace::default();
                let id = self.workspace.new_tab();
                self.spawn_pane(id, None)?;
            }
            self.relayout();
            self.watch_requests();
            self.apply_look();
            self.apply_hotkey();
            self.open_requested();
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
            #[cfg(not(target_os = "macos"))]
            Event::Access(event) => self.access_event(event.window_event),
            Event::Config => self.reload_config(),
            Event::Voice(event) => self.voice_event(event),
            Event::OpenRequest => self.open_requested(),
            Event::Hotkey => self.summon(event_loop),
            Event::Models(result, announce) => {
                self.models_pending = false;
                match result {
                    Ok((models, message)) => {
                        self.models_available = true;
                        self.local_models = models;
                        if let Some(message) = message {
                            // La RAM se ve libre desde ya; la siguiente muestra lo confirma.
                            if let Some(frame) = self.latest_usage.as_mut() {
                                frame.model_bytes = Some(0);
                            }
                            self.notify(message);
                        }
                    }
                    Err(error) => {
                        self.models_available = false;
                        eprintln!("Ollama: {error}");
                        if announce {
                            self.notify("Ollama no responde. Comprueba que está abierto.");
                        }
                    }
                }
                if let Some(layout) = self.current_layout() {
                    self.side_scroll = self.side_scroll.min(layout.scroll_max);
                }
                self.redraw();
            }
            Event::Live(live) => {
                let local = self.local_tokens_per_minute();
                self.meter_now = (live, local);
                self.meter_points.push_back(u32::try_from(live.claude + live.codex + local).unwrap_or(u32::MAX));
                while self.meter_points.len() > 40 {
                    self.meter_points.pop_front();
                }
                if self.sidebar {
                    self.redraw();
                }
            }
            Event::Telemetry(sampler, frame) => {
                self.telemetry = Some(sampler);
                self.latest_usage = Some(frame);
            }
            Event::Usage(request, rows) => {
                // Si ya se cerró el panel, el resultado se descarta.
                if self.usage.is_some() && self.usage_request == request {
                    self.usage = Some(rows);
                    self.redraw();
                }
            }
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
        if self.pending_link.as_ref().is_some_and(|p| expired(p.0)) {
            self.pending_link = None;
            changed = true;
        }
        if self.pending_close.is_some_and(|p| expired(p.0)) {
            self.pending_close = None;
            changed = true;
        }
        if self.save_at.is_some_and(|at| Instant::now() >= at) {
            self.save_session();
        }
        // El reconocedor no entregó el texto final: se usa lo último que se entendió.
        if self.dictate.deadline.is_some_and(|at| Instant::now() >= at) {
            let text = std::mem::take(&mut self.dictate.caption);
            self.voice_finish(text);
        }
        let next = [self.pending_paste.as_ref().map(|p| p.0), self.pending_close.map(|p| p.0), self.pending_link.as_ref().map(|p| p.0)]
            .into_iter()
            .flatten()
            .min();
        if self.poll_at.is_some_and(|at| Instant::now() >= at) {
            self.poll_at = None;
            let agents_changed = self.poll_agents();
            // Con la barra visible se refrescan además los tiempos.
            changed |= agents_changed || self.sidebar;
            if self.needs_poll() {
                self.poll_soon();
            }
        }
        // Latido de los agentes que trabajan, solo con la barra visible.
        let pulsing = self.sidebar
            && self.config.animations
            && !self.reduce_motion
            && self.panes.values().any(|p| p.agent_state == Some(AgentState::Working));
        if !pulsing {
            self.next_pulse = None;
        } else if self.next_pulse.is_none_or(|at| Instant::now() >= at) {
            self.next_pulse = Some(Instant::now() + PULSE_FRAME);
            changed = true;
        }
        if !self.bench && (self.config.usage_history || self.sidebar) && !self.panes.is_empty() {
            if self.telemetry_at.is_none_or(|at| at <= Instant::now()) {
                // A la vista, cada 5 s; si nadie mira el consumo basta con cada 20 s.
                let watching = self.usage.is_some() || (self.sidebar && self.has_agents());
                self.telemetry_at = Some(Instant::now() + Duration::from_secs(if watching { 5 } else { 20 }));
                self.sample_usage();
            }
        } else {
            self.telemetry_at = None;
        }
        // El medidor de la barra se renueva cada pocos segundos mientras se ve (con algún agente).
        if self.sidebar && !self.bench && self.has_agents() {
            if self.meter_at.is_none_or(|at| at <= Instant::now()) {
                self.meter_at = Some(Instant::now() + Duration::from_secs(3));
                self.sample_meter();
            }
        } else {
            self.meter_at = None;
        }
        if self.input_bench && self.state.is_some() && self.input_probes_sent < 30 {
            let at = *self.input_probe_at.get_or_insert_with(|| Instant::now() + Duration::from_secs(2));
            if at <= Instant::now() {
                if self.input_probe.is_none() {
                    self.send(vec![b'x']);
                    self.input_probes_sent += 1;
                }
                self.input_probe_at = Some(Instant::now() + Duration::from_millis(130));
            }
        } else {
            self.input_probe_at = None;
        }
        let wake = [next.map(|at| at + CONFIRM), self.poll_at, self.next_pulse, self.save_at, self.telemetry_at, self.meter_at, self.input_probe_at, self.dictate.deadline].into_iter().flatten().min();
        event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        if changed {
            self.redraw();
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        // Sin error de arranque se guarda el último estado.
        if self.state.is_some() && self.error.is_none() {
            self.save_session();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        #[cfg(not(target_os = "macos"))]
        if let (Some(adapter), Some(state)) = (&mut self.access, &self.state) {
            adapter.process_event(&state.window, &event);
        }
        match event {
            WindowEvent::CloseRequested => self.close_window(event_loop),
            WindowEvent::RedrawRequested => {
                #[cfg(not(target_os = "macos"))]
                self.publish_access();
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
                self.reduce_motion = system_reduces_motion();
                self.report_focus(self.workspace.focused(), focused);
                if focused {
                    self.seen();
                } else {
                    // Sin foco no llegan los cambios de teclas.
                    self.link = None;
                    self.drag = None;
                }
                self.redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                self.update_link();
            }
            WindowEvent::DroppedFile(path) => self.drop_file(&path),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => self.key(event_loop, event),
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                self.preedit = text;
                self.redraw();
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.preedit.clear();
                match &mut self.palette {
                    Some(palette) => palette.edit(|q| q.push_str(&text)),
                    None if self.rename.is_some() => self.rename_text(&text),
                    None if self.search.is_some() => self.edit_search(|q| q.push_str(&text)),
                    None if self.side_searching => self.side_query.push_str(&text),
                    None => self.send(text.into_bytes()),
                }
                self.redraw();
            }
            WindowEvent::Ime(Ime::Disabled) => self.preedit.clear(),
            WindowEvent::CursorMoved { position, .. } => self.mouse_moved(position),
            WindowEvent::MouseInput { state, button, .. } => {
                self.mouse_button(event_loop, state == ElementState::Pressed, button);
            }
            WindowEvent::CursorLeft { .. } => self.set_hover(None),
            WindowEvent::MouseWheel { delta, .. } => self.wheel(delta),
            _ => {}
        }
    }
}

/// SHA-256 con la herramienta del sistema, sin dependencias nuevas.
fn sha256(data: &[u8]) -> Option<String> {
    use std::io::Write as _;
    let mut child = std::process::Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(data).ok()?;
    let output = child.wait_with_output().ok()?;
    String::from_utf8(output.stdout).ok()?.split_whitespace().next().map(str::to_owned)
}
