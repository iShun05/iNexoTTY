//! Ventana, entrada y dibujo.

use std::{
    error::Error,
    path::PathBuf,
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

use tty_config::Config;
use tty_core::{
    input::{Key, MouseAction, MouseButton as Button, Mods, encode_key, encode_mouse, encode_paste, paste_needs_confirmation},
    selection::{Point, Selector},
    session::{Session, Status},
};
use tty_pty::Command;
use tty_render::{Fonts, GridRenderer, Overlay};
use tty_vt::{Frame, MouseMode, Size};
use tty_vt_ghostty::GhosttyEngine;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy},
    keyboard::ModifiersState,
    platform::modifier_supplement::KeyEventExtModifierSupplement,
    window::{CursorIcon, Window, WindowId},
};

use crate::keys;

/// Plazo para repetir ⌘V y confirmar un pegado de varias líneas.
const PASTE_CONFIRM: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub enum Event {
    /// La sesión tiene pantalla nueva.
    Session,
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
    session: Session,
    size: Size,
    // Debe soltarse después de la superficie.
    window: Arc<Window>,
}

pub struct App {
    started: Instant,
    /// Modo de medición: sale tras el primer fotograma.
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
    frame: Frame,
    status: Status,
    modifiers: ModifiersState,
    focused: bool,
    preedit: String,
    selector: Selector,
    mouse: PhysicalPosition<f64>,
    mouse_down: Option<Button>,
    mouse_cell: (u16, u16),
    scroll_rest: f64,
    pending_paste: Option<(Instant, String)>,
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
            frame: Frame::default(),
            status: Status::default(),
            modifiers: ModifiersState::empty(),
            focused: true,
            preedit: String::new(),
            selector: Selector::default(),
            mouse: PhysicalPosition::new(0.0, 0.0),
            mouse_down: None,
            mouse_cell: (0, 0),
            scroll_rest: 0.0,
            pending_paste: None,
            zoom: 0.0,
            error: None,
        }
    }

    pub fn into_result(self) -> Result<(), Box<dyn Error>> {
        self.error.map_or(Ok(()), |e| Err(e.into()))
    }

    fn command(&self) -> Command {
        let mut command = Command::default();
        if let Some((program, args)) = self.config.shell.split_first() {
            command.program = Some(program.clone());
            command.args = args.to_vec();
        }
        command.cwd = std::env::var_os("HOME").map(PathBuf::from);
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
            self.config.theme.clone(),
            window.scale_factor() as f32,
        );
        let size = grid_size(physical, &renderer);
        let (proxy, scrollback) = (self.proxy.clone(), self.config.scrollback);
        let session = Session::spawn(
            self.command(),
            size,
            move |size| GhosttyEngine::new(size, scrollback).map_err(|e| e.to_string()),
            move || {
                let _ = proxy.send_event(Event::Session);
            },
        )?;
        if let Some(path) = &self.config_path {
            let proxy = self.proxy.clone();
            self._watcher = tty_config::watch(path, move || {
                let _ = proxy.send_event(Event::Config);
            })
            .map(|w| Box::new(w) as Box<dyn std::any::Any>);
        }
        window.request_redraw();
        Ok(State { gpu: Gpu { device, queue, surface, config, renderer }, session, size, window })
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

    /// Reconfigura el render y la rejilla tras cambiar tamaño, fuente o tema.
    fn relayout(&mut self, rebuild_font: bool) {
        let font = self.font();
        let theme = self.config.theme.clone();
        let Some(state) = &mut self.state else { return };
        if rebuild_font {
            state.gpu.renderer.configure(font, theme, state.window.scale_factor() as f32);
        }
        let physical = state.window.inner_size();
        let size = grid_size(physical, &state.gpu.renderer);
        if size != state.size {
            state.size = size;
            state.session.resize(size);
            self.selector.clear();
        }
        state.window.request_redraw();
    }

    fn reload_config(&mut self) {
        let Some(path) = &self.config_path else { return };
        match tty_config::load(path) {
            Ok(config) => {
                self.config = config;
                self.config_error = None;
                if let Some(state) = &self.state {
                    self.apply_option_key(&state.window);
                }
                self.relayout(true);
            }
            // Se conserva la configuración anterior.
            Err(error) => {
                self.config_error = Some(error);
                self.redraw();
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

    /// Envía entrada del usuario: vuelve al final y quita la selección.
    fn send(&mut self, bytes: Vec<u8>) {
        let Some(state) = &self.state else { return };
        if self.status.scroll_offset > 0 {
            state.session.scroll_to_bottom();
        }
        state.session.input(bytes);
        let had_selection = self.selector.clear();
        if self.pending_paste.take().is_some() || had_selection {
            state.window.request_redraw();
        }
    }

    fn copy(&mut self) {
        let Some(selection) = self.selector.selection else { return };
        let text = selection.text(&self.frame);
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
        let confirmed = self
            .pending_paste
            .take()
            .is_some_and(|(at, pending)| at.elapsed() < PASTE_CONFIRM && pending == text);
        if !confirmed && self.config.confirm_multiline_paste && paste_needs_confirmation(&text, self.status.modes) {
            self.pending_paste = Some((Instant::now(), text));
            self.redraw();
            return;
        }
        let bytes = encode_paste(&text, self.status.modes);
        self.send(bytes);
    }

    /// Atajos con ⌘. Devuelve `true` si la tecla se consumió.
    fn shortcut(&mut self, event_loop: &ActiveEventLoop, event: &KeyEvent) -> bool {
        let command = if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key() && self.modifiers.shift_key()
        };
        if !command {
            return false;
        }
        match keys::character(&event.key_without_modifiers()).map(|c| c.to_ascii_lowercase()) {
            Some('c') => self.copy(),
            Some('v') if !event.repeat => self.paste(),
            Some('w') => event_loop.exit(),
            Some('+' | '=') => {
                self.zoom = (self.zoom + 1.0).min(60.0);
                self.relayout(true);
            }
            Some('-') => {
                self.zoom = (self.zoom - 1.0).max(-8.0);
                self.relayout(true);
            }
            Some('0') => {
                self.zoom = 0.0;
                self.relayout(true);
            }
            Some(',') => self.open_config(),
            _ => {}
        }
        true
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

    fn key(&mut self, event_loop: &ActiveEventLoop, event: KeyEvent) {
        if event.state != ElementState::Pressed || self.shortcut(event_loop, &event) {
            return;
        }
        // Mientras se compone texto, las teclas son del método de entrada.
        if !self.preedit.is_empty() {
            return;
        }
        let mods = self.mods();
        // Mayús + RePág/AvPág recorren el historial.
        if mods.shift && !self.status.modes.alt_screen {
            let page = self.state.as_ref().map_or(1, |s| isize::from(s.size.rows as i16).max(2) - 1);
            let delta = match keys::named(&event.logical_key) {
                Some(Key::PageUp) => Some(-page),
                Some(Key::PageDown) => Some(page),
                _ => None,
            };
            if let (Some(delta), Some(state)) = (delta, &self.state) {
                state.session.scroll(delta);
                self.selector.clear();
                return;
            }
        }
        let bytes = if let Some(key) = keys::named(&event.logical_key) {
            encode_key(key, mods, self.status.modes)
        } else if mods.ctrl || mods.alt {
            keys::character(&event.key_without_modifiers())
                .and_then(|c| encode_key(Key::Char(c), mods, self.status.modes))
        } else {
            event.text.as_ref().map(|t| t.as_bytes().to_vec())
        };
        if let Some(bytes) = bytes {
            self.send(bytes);
        }
    }

    fn cell_at(&self, position: PhysicalPosition<f64>) -> Option<(u16, u16)> {
        let state = self.state.as_ref()?;
        let (cw, ch) = state.gpu.renderer.cell_size();
        let margin = f64::from(state.gpu.renderer.margin());
        let clamp = |v: f64, size: f32, max: u16| ((v - margin) / f64::from(size)).max(0.0).min(f64::from(max.saturating_sub(1))) as u16;
        Some((clamp(position.x, cw, state.size.cols), clamp(position.y, ch, state.size.rows)))
    }

    /// `true` si el ratón es para el programa (Mayús fuerza la selección local).
    fn mouse_to_program(&self) -> bool {
        self.status.modes.mouse != MouseMode::Off && !self.modifiers.shift_key()
    }

    fn report_mouse(&self, button: Button, action: MouseAction) {
        let (col, row) = self.mouse_cell;
        if let (Some(bytes), Some(state)) = (encode_mouse(button, action, col, row, self.mods(), self.status.modes), &self.state) {
            state.session.input(bytes);
        }
    }

    fn mouse_moved(&mut self, position: PhysicalPosition<f64>) {
        self.mouse = position;
        let Some(cell) = self.cell_at(position) else { return };
        if cell == self.mouse_cell {
            return;
        }
        self.mouse_cell = cell;
        if self.selector.dragging() {
            if self.selector.drag(Point { row: cell.1, col: cell.0 }) {
                self.redraw();
            }
        } else if self.mouse_to_program() {
            self.report_mouse(self.mouse_down.unwrap_or(Button::None), MouseAction::Move);
        }
    }

    fn mouse_button(&mut self, pressed: bool, button: MouseButton) {
        let button = match button {
            MouseButton::Left => Button::Left,
            MouseButton::Middle => Button::Middle,
            MouseButton::Right => Button::Right,
            _ => return,
        };
        if let Some(cell) = self.cell_at(self.mouse) {
            self.mouse_cell = cell;
        }
        if self.mouse_to_program() && !self.selector.dragging() {
            self.mouse_down = pressed.then_some(button);
            self.report_mouse(button, if pressed { MouseAction::Press } else { MouseAction::Release });
            return;
        }
        if button != Button::Left {
            return;
        }
        if pressed {
            let point = Point { row: self.mouse_cell.1, col: self.mouse_cell.0 };
            self.selector.press(&self.frame, point, Instant::now());
        } else {
            self.selector.release(&self.frame);
        }
        self.redraw();
    }

    fn wheel(&mut self, delta: MouseScrollDelta) {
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
        if self.mouse_to_program() {
            for _ in 0..lines.unsigned_abs() {
                self.report_mouse(if up { Button::WheelUp } else { Button::WheelDown }, MouseAction::Press);
            }
        } else if self.status.modes.alt_screen {
            if self.status.modes.alt_scroll {
                let key = if up { Key::Up } else { Key::Down };
                if let Some(bytes) = encode_key(key, Mods::default(), self.status.modes) {
                    state.session.input(bytes.repeat(lines.unsigned_abs()));
                }
            }
        } else {
            state.session.scroll(-lines);
            self.selector.clear();
        }
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = &mut self.state else { return };
        let previous_offset = self.status.scroll_offset;
        self.status = state.session.snapshot(&mut self.frame);
        if previous_offset != self.status.scroll_offset {
            self.selector.clear();
        }
        self.selector.validate(&self.frame);
        if let Some(code) = self.status.exited {
            // Una salida correcta cierra la ventana; si falla, se muestra.
            if code == 0 {
                event_loop.exit();
                return;
            }
        }
        state.window.set_title(self.status.title.as_deref().filter(|t| !t.is_empty()).unwrap_or("iNexoTTY"));
        let gpu = &mut state.gpu;
        let texture = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                state.window.request_redraw();
                return;
            }
            // Ventana tapada: las filas siguen marcadas y se dibujan al volver a verse.
            _ => return,
        };
        let banner = if let Some(code) = self.status.exited {
            Some(format!("El programa terminó con el código {code}. ⌘W cierra la ventana."))
        } else if let Some((_, text)) = self.pending_paste.as_ref().filter(|(at, _)| at.elapsed() < PASTE_CONFIRM) {
            Some(format!("Vas a pegar {} líneas. Repite ⌘V para confirmar.", text.lines().count()))
        } else {
            self.config_error.as_ref().map(|e| format!("Configuración no aplicada: {}", e.split_whitespace().collect::<Vec<_>>().join(" ")))
        };
        let selection = self.selector.selection;
        let selected = |col, row| selection.is_some_and(|s| s.contains(Point { row, col }));
        let overlay = Overlay { selected: Some(&selected), focused: self.focused, preedit: &self.preedit, banner: banner.as_deref() };
        let view = texture.texture.create_view(&Default::default());
        let size = (gpu.config.width, gpu.config.height);
        if let Err(error) = gpu.renderer.draw(&gpu.device, &gpu.queue, &view, size, &self.frame, &overlay) {
            eprintln!("error de dibujo: {error}");
        }
        state.window.pre_present_notify();
        gpu.queue.present(texture);
        // Las filas ya se dibujaron.
        for row in &mut self.frame.rows {
            row.dirty = false;
        }
        let (cw, ch) = gpu.renderer.cell_size();
        let margin = f64::from(gpu.renderer.margin());
        state.window.set_ime_cursor_area(
            PhysicalPosition::new(margin + f64::from(self.frame.cursor.col) * f64::from(cw), margin + f64::from(self.frame.cursor.row) * f64::from(ch)),
            PhysicalSize::new(cw, ch),
        );
        if self.bench {
            let elapsed = self.started.elapsed().as_secs_f64() * 1000.0;
            if !std::mem::replace(&mut self.first_frame_reported, true) {
                println!("primer_fotograma_ms={elapsed:.1}");
            }
            // La medición termina al dibujar texto de la shell (su prompt).
            if self.frame.rows.iter().any(|r| !r.text().is_empty()) {
                println!("prompt_ms={elapsed:.1}");
                event_loop.exit();
            }
        }
    }
}

fn grid_size(physical: PhysicalSize<u32>, renderer: &GridRenderer) -> Size {
    let (cw, ch) = renderer.cell_size();
    let margin = renderer.margin() * 2.0;
    let fit = |pixels: u32, cell: f32| (((pixels as f32 - margin) / cell).floor().max(1.0) as u32).min(1000) as u16;
    Size { cols: fit(physical.width, cw).max(2), rows: fit(physical.height, ch) }
}

impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        crate::menu::install();
        match self.init(event_loop) {
            Ok(state) => self.state = Some(state),
            Err(error) => {
                self.error = Some(format!("no se pudo iniciar iNexoTTY: {error}"));
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: Event) {
        match event {
            Event::Session => self.redraw(),
            Event::Config => self.reload_config(),
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Único temporizador: retirar el aviso de pegado.
        match &self.pending_paste {
            Some((at, _)) if at.elapsed() < PASTE_CONFIRM => event_loop.set_control_flow(ControlFlow::WaitUntil(*at + PASTE_CONFIRM)),
            Some(_) => {
                self.pending_paste = None;
                event_loop.set_control_flow(ControlFlow::Wait);
                self.redraw();
            }
            None => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => self.draw(event_loop),
            WindowEvent::Resized(size) => {
                if let Some(state) = &mut self.state
                    && size.width > 0
                    && size.height > 0
                {
                    state.gpu.config.width = size.width;
                    state.gpu.config.height = size.height;
                    state.gpu.surface.configure(&state.gpu.device, &state.gpu.config);
                    self.relayout(false);
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => self.relayout(true),
            WindowEvent::Occluded(false) => self.redraw(),
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                if self.status.modes.focus_events
                    && let Some(state) = &self.state
                {
                    state.session.input(if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
                }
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
                self.send(text.into_bytes());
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
