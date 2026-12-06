//! Dibuja sin ventana y comprueba píxeles. Con `INEXOTTY_PNG_DIR` guarda las imágenes.

use tty_config::{Config, Rgb};
use tty_core::{
    agents::{Agent, Entry, Filter, Row, SideAction, State, sidebar_rows},
    chrome::{Hit, Input, Kind, Layout},
    layout::Rect,
};
use tty_render::{Bar, Chart, Dashboard, Fonts, GridRenderer, Hover, MenuRow, MenuView, Palette, Pane, Scene, SideView, TabLabel, Tone, UsageView, VoiceView, menu_geometry, voice_geometry};
use tty_vt::{Frame, Size, VtEngine};
use tty_vt_ghostty::GhosttyEngine;

const W: u32 = 1792; // múltiplo de 64: las filas de la copia quedan alineadas a 256 bytes
const H: u32 = 1100;
const SCALE: f32 = 2.0;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    renderer: GridRenderer,
}

impl Gpu {
    fn new() -> Option<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = match pollster::block_on(instance.request_adapter(&Default::default())) {
            Ok(adapter) => adapter,
            Err(error) => {
                eprintln!("OMITIDA: sin GPU ({error})");
                return None;
            }
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let config = Config::default();
        let mut renderer = GridRenderer::new(&device, &queue, format, Fonts::new(), config.font, config.theme, SCALE);
        renderer.set_animations(false);
        Some(Self { device, queue, texture, renderer })
    }

    /// Dibuja la escena y devuelve los píxeles RGBA.
    fn draw(&mut self, scene: &Scene<'_>, name: &str) -> Image {
        let view = self.texture.create_view(&Default::default());
        let moving = self.renderer.draw(&self.device, &self.queue, &view, (W, H), scene).unwrap();
        assert!(!moving, "sin animaciones no debe quedar movimiento");
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(W * H * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(W * 4), rows_per_image: Some(H) },
            },
            wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
        );
        self.queue.submit(Some(encoder.finish()));
        buffer.map_async(wgpu::MapMode::Read, .., |r| r.expect("no se pudo leer la GPU"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = buffer.get_mapped_range(..).unwrap().to_vec();
        if let Some(dir) = std::env::var_os("INEXOTTY_PNG_DIR") {
            let path = std::path::Path::new(&dir).join(format!("{name}.png"));
            let mut png = png::Encoder::new(std::fs::File::create(path).unwrap(), W, H);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header().unwrap().write_image_data(&data).unwrap();
        }
        Image(data)
    }
}

struct Image(Vec<u8>);

impl Image {
    fn at(&self, x: f32, y: f32) -> Rgb {
        let i = (y as usize * W as usize + x as usize) * 4;
        Rgb(self.0[i], self.0[i + 1], self.0[i + 2])
    }

    /// Píxeles de la zona que cumplen la condición.
    fn count(&self, r: Rect, wanted: impl Fn(Rgb) -> bool) -> usize {
        let mut n = 0;
        for y in r.y as usize..((r.y + r.h) as usize).min(H as usize) {
            for x in r.x as usize..((r.x + r.w) as usize).min(W as usize) {
                n += usize::from(wanted(self.at(x as f32, y as f32)));
            }
        }
        n
    }
}

fn frame(text: &str) -> Frame {
    let mut engine = GhosttyEngine::new(Size { cols: 60, rows: 20 }, 100).unwrap();
    engine.feed(text.as_bytes());
    let mut frame = Frame::default();
    engine.update(&mut frame);
    frame
}

fn entry(pane: u64, project: &str, title: &str, agent: Option<Agent>, state: Option<State>, focused: bool) -> Entry {
    let since = if agent.is_some() { "2 min".into() } else { String::new() };
    Entry { pane, project: project.into(), title: title.into(), agent, state, since, focused }
}

#[test]
fn interfaz_y_terminal() {
    let Some(mut gpu) = Gpu::new() else { return };
    let text = frame("\x1b[1;32miNexoTTY\x1b[0m áéíóú ñ €\r\n\x1b[48;2;200;0;0m     \x1b[0m \x1b[4msubrayado\x1b[0m \x1b[7minverso\x1b[0m\r\n漢字かな한글 😀🚀\r\nseleccionado\r\n\u{23fa} \u{2590}\u{259b}\u{2588}\u{2588}\u{2588}\u{259c}\u{258c}\r\n\u{256d}\u{2500}\u{2500}\u{256e}\r\n\u{2502}  \u{2502}\r\n\u{2570}\u{2500}\u{2500}\u{256f}\r\n\u{2588}\u{2588}\r\n\u{2588}\u{2588}\r\n$ ");
    let selected = |_col: u16, row: u16| row == 3;

    // Una pestaña, sin barra lateral.
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 0.0, tabs: 1, fullscreen: false, rows: &[], scroll: 0.0 });
    let c = layout.content;
    let pane = Pane { id: 1, area: c, frame: &text, selected: Some(&selected), marks: &[(0, 0, 7)], focused: true, preedit: "", banner: Some("Hay un programa en marcha. Repite la orden para cerrar."), link: &[], scroll: None };
    let tabs = [TabLabel { title: "zsh".into(), agent: None, attention: false }];
    let side = || SideView { filter: Filter::All, query: "", searching: false, pulse: 0.3 };
    let scene = Scene { layout: &layout, panes: std::slice::from_ref(&pane), tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: side(), palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
    let image = gpu.draw(&scene, "sencilla");
    let (cw, ch) = gpu.renderer.cell_size();
    let margin = gpu.renderer.margin();
    let cell = |col: f32, row: f32| image.at(c.x + margin + col * cw, c.y + margin + row * ch);
    let black = Rgb(0, 0, 0);
    assert_eq!(cell(40.5, 12.5), black, "superficie de la terminal");
    assert_eq!(cell(2.5, 1.5), Rgb(200, 0, 0), "fondo de celda");
    assert_ne!(cell(30.5, 3.5), black, "selección");
    assert_ne!(cell(2.5, 10.5), black, "cursor");
    assert_ne!(cell(8.05, 0.1), cell(7.95, 0.1), "marca de búsqueda");
    // Esquina redondeada: fuera de la curva queda el marco; dentro, la superficie.
    let chrome = image.at(2.0, 200.0);
    assert_ne!(chrome, black, "el marco no es negro puro");
    assert_eq!(image.at(c.x + 1.0, c.y + 1.0), chrome, "la esquina debe ser redonda");
    assert_eq!(image.at(c.x + 40.0, c.y + c.h - 60.0), black);
    // Bloques sin huecos entre filas y símbolo sin color.
    for y in (c.y + margin + 8.0 * ch) as usize..(c.y + margin + 10.0 * ch) as usize {
        assert!(image.at(c.x + margin + cw, y as f32).0 > 200, "hueco en el bloque en y={y}");
    }
    let symbol = Rect { x: c.x + margin, y: c.y + margin + 4.0 * ch, w: cw, h: ch };
    assert_eq!(image.count(symbol, |p| p.0.abs_diff(p.1) > 40 || p.1.abs_diff(p.2) > 40), 0, "símbolo en color");

    // Barra lateral, pestañas, dos paneles y puntero encima de una pestaña.
    let entries = [
        entry(1, "iNexoTTY", "Barra lateral de agentes con un título muy largo", Some(Agent::Claude), Some(State::Working), true),
        entry(2, "iNexoTTY", "Revisar pruebas", Some(Agent::Codex), Some(State::Waiting), false),
        entry(3, "web", "zsh", None, None, false),
    ];
    let rows = sidebar_rows(&entries, Filter::All, "", &Agent::ALL, &[]);
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 1.0, tabs: 3, fullscreen: false, rows: &rows, scroll: 0.0 });
    let c = layout.content;
    let half = (c.w / 2.0).floor();
    let other = frame("~/proyecto\r\n$ cargo test\r\n\x1b[32mtest result: ok\x1b[0m\r\n$ ");
    let panes = [
        Pane { id: 1, area: Rect { w: half, ..c }, frame: &text, selected: None, marks: &[], focused: true, preedit: "", banner: None, link: &[], scroll: None },
        Pane { id: 2, area: Rect { x: c.x + half + 2.0, w: c.w - half - 2.0, ..c }, frame: &other, selected: None, marks: &[], focused: false, preedit: "", banner: None, link: &[], scroll: None },
    ];
    let tabs = [
        TabLabel { title: "claude".into(), agent: Some(Agent::Claude), attention: false },
        TabLabel { title: "un título muy largo que debe recortarse en su pestaña".into(), agent: Some(Agent::Codex), attention: false },
        TabLabel { title: "zsh".into(), agent: None, attention: false },
    ];
    let hover = Hover { on: Some(Hit::Tab(1)), leaving: Some((Hit::Launch(Agent::Gemini), 0.6)) };
    let scene = Scene { layout: &layout, panes: &panes, tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover, sidebar: side(), palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
    let image = gpu.draw(&scene, "completa");
    let claude = layout.items.iter().find(|i| matches!(&i.kind, Kind::Session(e) if e.pane == 1)).unwrap().rect;
    // La insignia es un velo del color del agente con su letra en ese color.
    assert!(image.count(claude, |p| p.0.abs_diff(217) < 12 && p.1.abs_diff(119) < 12 && p.2.abs_diff(87) < 12) > 20, "insignia de Claude");
    assert!(image.count(c, |p| p.1 > 150) > 100, "texto en los paneles");

    // Paleta abierta sobre todo lo anterior.
    let items = [("Nueva pestaña", "⌘T"), ("Dividir a la derecha", "⌘D"), ("Mostrar u ocultar la barra de sesiones", "⌘B")];
    let scene = Scene { layout: &layout, panes: &panes, tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: side(), palette: Some(Palette { query: "di", items: &items, selected: 1, read_only: false, progress: 1.0 }), usage: None, menu: None, voice: None, fade: 0.0 };
    let behind = image.at(c.x + c.w - 40.0, c.y + c.h - 40.0);
    let image = gpu.draw(&scene, "paleta");
    assert!(image.at(c.x + c.w - 40.0, c.y + c.h - 40.0).1 <= behind.1, "el fondo se atenúa");
    let panel = Rect { x: W as f32 / 2.0 - 400.0, y: 150.0, w: 800.0, h: 200.0 };
    assert!(image.count(panel, |p| p.0 > 180) > 100, "texto de la paleta");
}

#[test]
fn enlace_desplazamiento_y_atencion() {
    let Some(mut gpu) = Gpu::new() else { return };
    let text = frame("ver https://ejemplo.es\r\n");
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 0.0, tabs: 2, fullscreen: false, rows: &[], scroll: 0.0 });
    let c = layout.content;
    let green = |p: Rgb| p.1 > 150 && p.1 > p.0.saturating_add(30);
    let mut counts = Vec::new();
    for on in [false, true] {
        let link: &[(u16, u16, u16)] = if on { &[(0, 4, 21)] } else { &[] };
        let pane = Pane { id: 1, area: c, frame: &text, selected: None, marks: &[], focused: false, preedit: "", banner: None, link, scroll: on.then_some((0.5, 0.25)) };
        let tabs = [TabLabel { title: "a".into(), agent: None, attention: false }, TabLabel { title: "b".into(), agent: None, attention: on }];
        let scene = Scene { layout: &layout, panes: std::slice::from_ref(&pane), tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: SideView { filter: Filter::All, query: "", searching: false, pulse: 0.0 }, palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
        let image = gpu.draw(&scene, if on { "uso" } else { "uso_sin" });
        let (_, ch) = gpu.renderer.cell_size();
        let margin = gpu.renderer.margin();
        let under = Rect { x: c.x + margin, y: c.y + margin + ch - 6.0, w: 400.0, h: 6.0 };
        let thumb = gpu.renderer.scroll_thumb(c, (0.5, 0.25));
        assert!(thumb.y > c.y && thumb.y + thumb.h < c.y + c.h && thumb.x + thumb.w < c.x + c.w);
        counts.push([
            image.count(under, green),
            image.count(thumb, |p| p.0 > 30),
            image.count(layout.tabs[1], green),
        ]);
    }
    for i in 0..3 {
        assert!(counts[1][i] > counts[0][i] + 20, "señal {i}: {counts:?}");
    }
}

#[test]
fn el_texto_desplazado_se_reutiliza_y_se_ve_igual() {
    let (Some(mut gpu), Some(mut fresh)) = (Gpu::new(), Gpu::new()) else { return };
    let lines = |from: usize| (from..from + 19).map(|i| format!("\x1b[3{}mlinea {i}\x1b[0m   áé 漢 → fin\r\n", i % 7 + 1)).collect::<String>();
    let (before, after) = (frame(&lines(0)), frame(&lines(1)));
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 0.0, tabs: 1, fullscreen: false, rows: &[], scroll: 0.0 });
    let tabs = [TabLabel { title: "zsh".into(), agent: None, attention: false }];
    let draw = |gpu: &mut Gpu, text: &Frame, name: &str| {
        let pane = Pane { id: 1, area: layout.content, frame: text, selected: None, marks: &[], focused: true, preedit: "", banner: None, link: &[], scroll: None };
        let side = SideView { filter: Filter::All, query: "", searching: false, pulse: 0.0 };
        let scene = Scene { layout: &layout, panes: std::slice::from_ref(&pane), tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: side, palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
        gpu.draw(&scene, name)
    };
    draw(&mut gpu, &before, "antes");
    let kept = gpu.renderer.shaped_len();
    let mut scrolled = after.clone();
    scrolled.rows.iter_mut().for_each(|r| r.dirty = true);
    let moved = draw(&mut gpu, &scrolled, "desplazada");
    // Solo se compone lo de la línea nueva; el resto ya estaba.
    let added = gpu.renderer.shaped_len() - kept;
    assert!(added <= 2, "{added} tramos nuevos de {kept}");
    let clean = draw(&mut fresh, &after, "limpia");
    assert!(moved.0 == clean.0, "la imagen difiere de una composición desde cero");
}

#[test]
fn fondo_translucido() {
    let Some(mut gpu) = Gpu::new() else { return };
    let text = frame("\x1b[48;2;200;0;0m    \x1b[0m");
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 0.0, tabs: 1, fullscreen: false, rows: &[], scroll: 0.0 });
    let c = layout.content;
    let pane = Pane { id: 1, area: c, frame: &text, selected: None, marks: &[], focused: false, preedit: "", banner: None, link: &[], scroll: None };
    let tabs = [TabLabel { title: "zsh".into(), agent: None, attention: false }];
    let scene = Scene { layout: &layout, panes: std::slice::from_ref(&pane), tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: SideView { filter: Filter::All, query: "", searching: false, pulse: 0.0 }, palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
    for (opacity, name) in [(1.0, "opaco"), (0.7, "translucido")] {
        gpu.renderer.set_opacity(opacity);
        let image = gpu.draw(&scene, name);
        let alpha = |x: f32, y: f32| image.0[(y as usize * W as usize + x as usize) * 4 + 3];
        let (cw, ch) = gpu.renderer.cell_size();
        let margin = gpu.renderer.margin();
        let frame_edge = alpha(W as f32 - 3.0, H as f32 / 2.0);
        let surface = alpha(c.x + c.w / 2.0, c.y + c.h / 2.0);
        assert_eq!(alpha(c.x + margin + cw, c.y + margin + ch / 2.0), 255, "una celda con color sigue opaca");
        if opacity == 1.0 {
            assert_eq!((frame_edge, surface), (255, 255));
        } else {
            assert!(frame_edge.abs_diff(178) < 4, "{frame_edge}");
            assert!(surface > frame_edge && surface < 250, "{surface}");
        }
    }
}

/// Escena con datos de ejemplo para la imagen del README (solo con `INEXOTTY_PNG_DIR`).
#[test]
fn captura_de_ejemplo() {
    if std::env::var_os("INEXOTTY_PNG_DIR").is_none() {
        return;
    }
    let Some(mut gpu) = Gpu::new() else { return };
    let left = frame("\x1b[1;32m~/demo/inexo\x1b[0m \x1b[90mmain\x1b[0m\r\n$ cargo test --workspace\r\n\x1b[32m   Compiling\x1b[0m demo v0.1.0\r\n\x1b[32m    Finished\x1b[0m test profile in 2.41s\r\n\x1b[32m     Running\x1b[0m unittests src/lib.rs\r\n\r\nrunning 4 tests\r\ntest layout::split ... \x1b[32mok\x1b[0m\r\ntest input::paste ... \x1b[32mok\x1b[0m\r\ntest search::wide ... \x1b[32mok\x1b[0m\r\ntest theme::load ... \x1b[32mok\x1b[0m\r\n\r\ntest result: \x1b[1;32mok\x1b[0m. 4 passed; 0 failed\r\n\r\n$ ");
    let right = frame("\x1b[1;32m~/demo/web\x1b[0m\r\n$ git log --oneline -4\r\n\x1b[33m9c1f2ab\x1b[0m Ajusta la paleta\r\n\x1b[33m41d07e3\x1b[0m Divide los paneles\r\n\x1b[33mb7a90c4\x1b[0m Añade la búsqueda\r\n\x1b[33m02e6d15\x1b[0m Primer commit\r\n\r\n$ ls\r\n\x1b[34mpublic\x1b[0m  \x1b[34msrc\x1b[0m  README.md  package.json\r\n\r\n$ ");
    let entries = [
        entry(1, "inexo", "Revisar las pruebas", Some(Agent::Claude), Some(State::Working), true),
        entry(2, "inexo", "Documentar la API", Some(Agent::Codex), Some(State::Waiting), false),
        entry(3, "web", "zsh", None, None, false),
    ];
    let rows = sidebar_rows(&entries, Filter::All, "", &Agent::ALL, &[]);
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 1.0, tabs: 3, fullscreen: false, rows: &rows, scroll: 0.0 });
    let c = layout.content;
    let half = (c.w / 2.0).floor();
    let panes = [
        Pane { id: 1, area: Rect { w: half, ..c }, frame: &left, selected: None, marks: &[], focused: true, preedit: "", banner: None, link: &[], scroll: None },
        Pane { id: 2, area: Rect { x: c.x + half + 2.0, w: c.w - half - 2.0, ..c }, frame: &right, selected: None, marks: &[], focused: false, preedit: "", banner: None, link: &[], scroll: None },
    ];
    let tabs = [
        TabLabel { title: "pruebas".into(), agent: Some(Agent::Claude), attention: false },
        TabLabel { title: "documentación".into(), agent: Some(Agent::Codex), attention: false },
        TabLabel { title: "zsh".into(), agent: None, attention: false },
    ];
    let side = SideView { filter: Filter::All, query: "", searching: false, pulse: 0.3 };
    let scene = Scene { layout: &layout, panes: &panes, tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: side, palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
    gpu.draw(&scene, "captura");
}

/// Filas de la barra con los botones de cada sesión, como las arma la ventana.
fn rows_with_actions(entries: &[Entry]) -> Vec<Row> {
    sidebar_rows(entries, Filter::All, "", &Agent::ALL, &[])
        .into_iter()
        .flat_map(|row| {
            let extra = match &row {
                Row::Session(e) => vec![
                    Row::Control(SideAction::SessionMenu(e.pane), "⋯".into()),
                    Row::Control(SideAction::ExtractContext(e.pane), "⧉".into()),
                    Row::Control(SideAction::CloseSession(e.pane), "×".into()),
                ],
                _ => Vec::new(),
            };
            std::iter::once(row).chain(extra)
        })
        .collect()
}

fn dashboard() -> Dashboard {
    let curve = |f: fn(f32) -> f32| (0..40).map(|i| f(i as f32)).collect::<Vec<_>>();
    Dashboard {
        charts: vec![
            Chart { label: "CPU".into(), value: "12.4 %".into(), points: curve(|i| (i * 0.7).sin().abs() * 30.0), tone: Tone::Accent },
            Chart { label: "Memoria residente".into(), value: "412.0 MiB".into(), points: curve(|i| 300.0 + i * 3.0), tone: Tone::Blue },
            Chart { label: "Modelos en RAM · Ollama".into(), value: "2.31 GiB".into(), points: vec![0.0, 0.0, 2.3, 2.3, 2.3], tone: Tone::Amber },
            Chart { label: "Tokens generados".into(), value: "18.2 k".into(), points: curve(|i| i * i), tone: Tone::Green },
        ],
        bars_title: "Tokens de la semana y cuotas".into(),
        bars: vec![
            Bar { label: "Claude Code · 7 d".into(), value: "4.1 M".into(), fraction: 1.0, tone: Tone::Accent },
            Bar { label: "Codex · 7 d".into(), value: "1.2 M".into(), fraction: 0.3, tone: Tone::Blue },
            Bar { label: "Cuota Codex · 5 h".into(), value: "29 %".into(), fraction: 0.29, tone: Tone::Amber },
        ],
        rows: (0..14).map(|i| (format!("Hace {} s", i * 5 + 1), format!("{}.0 % · 5.0 MiB · —", i % 4))).collect(),
    }
}

#[test]
fn consumo_con_graficos_y_datos() {
    let Some(mut gpu) = Gpu::new() else { return };
    let text = frame("~/proyecto\r\n$ ");
    let entries = [
        entry(1, "proyecto", "qwen3:4b-agente", Some(Agent::Ollama), Some(State::Waiting), true),
        entry(2, "proyecto", "zsh", None, None, false),
    ];
    let rows = rows_with_actions(&entries);
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 1.0, tabs: 2, fullscreen: false, rows: &rows, scroll: 0.0 });
    let c = layout.content;
    let pane = Pane { id: 1, area: c, frame: &text, selected: None, marks: &[], focused: true, preedit: "", banner: None, link: &[], scroll: None };
    let tabs = [
        TabLabel { title: "qwen3:4b-agente".into(), agent: Some(Agent::Ollama), attention: false },
        TabLabel { title: "zsh".into(), agent: None, attention: false },
    ];
    let side = SideView { filter: Filter::All, query: "", searching: false, pulse: 0.3 };
    let data = dashboard();
    let mut scene = Scene { layout: &layout, panes: std::slice::from_ref(&pane), tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: side, palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
    scene.usage = Some(UsageView { title: "Consumo global", dashboard: &data, loading: false, cursor: 0, progress: 1.0 });
    let image = gpu.draw(&scene, "consumo");
    let panel = Rect { x: W as f32 / 2.0 - 310.0 * SCALE, y: 60.0, w: 620.0 * SCALE, h: 900.0 };
    let tone = |p: Rgb, want: Rgb| p.0.abs_diff(want.0) < 24 && p.1.abs_diff(want.1) < 24 && p.2.abs_diff(want.2) < 24;
    // Cada serie se dibuja con el color de su tono: curvas y barras.
    for (name, want) in [("acento", Rgb(0x9e, 0xe6, 0xc8)), ("azul", Rgb(0x7a, 0xa2, 0xf7)), ("ámbar", Rgb(0xf2, 0xc2, 0x65)), ("verde", Rgb(0x5f, 0xd7, 0xa0))] {
        assert!(image.count(panel, |p| tone(p, want)) > 40, "falta el tono {name}");
    }
    // Mientras se leen los registros solo hay un mensaje, sin tarjetas.
    let empty = Dashboard::default();
    scene.usage = Some(UsageView { title: "Consumo global", dashboard: &empty, loading: true, cursor: 0, progress: 1.0 });
    let loading = gpu.draw(&scene, "consumo_cargando");
    assert!(loading.count(panel, |p| tone(p, Rgb(0x7a, 0xa2, 0xf7))) < 5);
    // Las filas de datos siguen ahí, con desplazamiento.
    scene.usage = Some(UsageView { title: "Consumo global", dashboard: &data, loading: false, cursor: 13, progress: 1.0 });
    gpu.draw(&scene, "consumo_desplazado");
}

#[test]
fn menu_de_terminal_con_interruptores() {
    let Some(mut gpu) = Gpu::new() else { return };
    let text = frame("Escribe tu mensaje.\r\nTú: ");
    let entries = [entry(1, "proyecto", "qwen3:4b-agente", Some(Agent::Ollama), Some(State::Waiting), true)];
    let rows = rows_with_actions(&entries);
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 1.0, tabs: 1, fullscreen: false, rows: &rows, scroll: 0.0 });
    let c = layout.content;
    let pane = Pane { id: 1, area: c, frame: &text, selected: None, marks: &[], focused: true, preedit: "", banner: None, link: &[], scroll: None };
    let tabs = [TabLabel { title: "qwen3:4b-agente".into(), agent: Some(Agent::Ollama), attention: false }];
    let side = SideView { filter: Filter::All, query: "", searching: false, pulse: 0.3 };
    let menu_rows = [
        MenuRow { label: "Cambiar de modelo", value: "qwen3:4b-agente", toggle: None, danger: false },
        MenuRow { label: "Búsqueda y lectura en internet", value: "", toggle: Some(true), danger: false },
        MenuRow { label: "Manipulación del equipo", value: "", toggle: Some(false), danger: false },
        MenuRow { label: "Plugins y servidores MCP", value: "", toggle: Some(false), danger: false },
        MenuRow { label: "Cerrar la terminal", value: "", toggle: None, danger: true },
    ];
    let scene = Scene {
        layout: &layout, panes: std::slice::from_ref(&pane), tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: side,
        palette: None, usage: None,
        menu: Some(MenuView { title: "qwen3:4b-agente", subtitle: "Los cambios se aplican al siguiente mensaje", rows: &menu_rows, selected: 1, progress: 1.0 }),
        voice: None,
        fade: 0.0,
    };
    let image = gpu.draw(&scene, "menu");
    let window = Rect { x: 0.0, y: 0.0, w: W as f32, h: H as f32 };
    let (panel, rects) = menu_geometry(window, SCALE, menu_rows.len());
    assert_eq!(rects.len(), 5);
    assert!(rects.windows(2).all(|w| w[1].y >= w[0].y + w[0].h), "filas sin solaparse");
    assert!(rects.iter().all(|r| r.x >= panel.x && r.x + r.w <= panel.x + panel.w && r.y + r.h <= panel.y + panel.h), "filas dentro del panel");
    // El interruptor encendido usa el acento; el apagado, no.
    let accent = |p: Rgb| p.0.abs_diff(0x9e) < 30 && p.1.abs_diff(0xe6) < 30 && p.2.abs_diff(0xc8) < 30;
    let right = |r: Rect| Rect { x: r.x + r.w - 60.0 * SCALE, w: 60.0 * SCALE, ..r };
    assert!(image.count(right(rects[1]), accent) > 80, "interruptor encendido");
    assert_eq!(image.count(right(rects[2]), accent), 0, "interruptor apagado");
    // La fila peligrosa va en rojo suave.
    let red = |p: Rgb| p.0 > 180 && p.1 < 150 && p.2 < 160;
    assert!(image.count(rects[4], red) > 20, "cerrar en rojo");
}

#[test]
fn los_iconos_de_fuentes_nerd_no_desplazan_el_texto() {
    let Some(mut gpu) = Gpu::new() else { return };
    // Mismas palabras tras iconos distintos del área de uso privado.
    let text = frame("\u{f179} Sistema  macOS 27\r\n\u{f108} Sistema  macOS 27\r\n\u{f0493} Sistema  macOS 27\r\n\u{e0b0} Sistema  macOS 27\r\n");
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 0.0, tabs: 1, fullscreen: false, rows: &[], scroll: 0.0 });
    let c = layout.content;
    let pane = Pane { id: 1, area: c, frame: &text, selected: None, marks: &[], focused: true, preedit: "", banner: None, link: &[], scroll: None };
    let tabs = [TabLabel { title: "zsh".into(), agent: None, attention: false }];
    let side = SideView { filter: Filter::All, query: "", searching: false, pulse: 0.3 };
    let scene = Scene { layout: &layout, panes: std::slice::from_ref(&pane), tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: side, palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
    let image = gpu.draw(&scene, "iconos");
    let (cw, ch) = gpu.renderer.cell_size();
    let margin = gpu.renderer.margin();
    // Desde la tercera celda el texto es igual en las cuatro filas, píxel a píxel.
    let x0 = (c.x + margin + 2.0 * cw) as usize;
    let x1 = (c.x + margin + 24.0 * cw) as usize;
    let row = |n: usize| -> Vec<Rgb> {
        let y0 = (c.y + margin + n as f32 * ch) as usize;
        let mut out = Vec::new();
        for y in y0..y0 + ch as usize {
            for x in x0..x1 {
                out.push(image.at(x as f32, y as f32));
            }
        }
        out
    };
    let first = row(0);
    assert!(first.iter().filter(|p| p.0 > 150).count() > 50, "hay texto que comparar");
    for n in 1..4 {
        assert!(row(n) == first, "el texto de la fila {n} se ha movido por el icono");
    }
}

/// Pinta una conversación del chat guardada con la salida real (solo con `INEXOTTY_TRANSCRIPT`).
#[test]
fn captura_del_chat() {
    let Some(path) = std::env::var_os("INEXOTTY_TRANSCRIPT") else { return };
    let Some(mut gpu) = Gpu::new() else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let mut engine = GhosttyEngine::new(Size { cols: 76, rows: 27 }, 100).unwrap();
    engine.feed(text.as_bytes());
    let mut frame = Frame::default();
    engine.update(&mut frame);
    let entries = [entry(1, "~", "qwen3:4b-agente", Some(Agent::Ollama), Some(State::Waiting), true)];
    let rows = rows_with_actions(&entries);
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 1.0, tabs: 1, fullscreen: false, rows: &rows, scroll: 0.0 });
    let pane = Pane { id: 1, area: layout.content, frame: &frame, selected: None, marks: &[], focused: true, preedit: "", banner: None, link: &[], scroll: None };
    let tabs = [TabLabel { title: "qwen3:4b-agente".into(), agent: Some(Agent::Ollama), attention: false }];
    let side = SideView { filter: Filter::All, query: "", searching: false, pulse: 0.3 };
    let scene = Scene { layout: &layout, panes: std::slice::from_ref(&pane), tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: side, palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
    let name = std::path::Path::new(&std::env::var_os("INEXOTTY_TRANSCRIPT").unwrap()).file_stem().unwrap().to_string_lossy().into_owned();
    gpu.draw(&scene, &name);
}

#[test]
fn el_medidor_de_tokens_se_ve_en_la_barra_sin_abrir_nada() {
    let Some(mut gpu) = Gpu::new() else { return };
    let text = frame("Tú ❯ ");
    let entries = [entry(1, "proyecto", "qwen3:4b-agente", Some(Agent::Ollama), Some(State::Working), true)];
    let mut rows = rows_with_actions(&entries);
    rows.insert(2, Row::Control(SideAction::GlobalUsage, "Consumo global".into()));
    rows.insert(2, Row::Meter(tty_core::agents::MeterRow {
        value: "1,2 k tok/min".into(),
        detail: "Claude 800 · Codex 0 · Local 410".into(),
        note: "Ollama en RAM · 2.96 GiB".into(),
        points: vec![0, 0, 120, 480, 900, 700, 1200, 300, 800, 1200],
    }));
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 1.0, tabs: 1, fullscreen: false, rows: &rows, scroll: 0.0 });
    let pane = Pane { id: 1, area: layout.content, frame: &text, selected: None, marks: &[], focused: true, preedit: "", banner: None, link: &[], scroll: None };
    let tabs = [TabLabel { title: "qwen3:4b-agente".into(), agent: Some(Agent::Ollama), attention: false }];
    let side = SideView { filter: Filter::All, query: "", searching: false, pulse: 0.3 };
    let scene = Scene { layout: &layout, panes: std::slice::from_ref(&pane), tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: side, palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
    let image = gpu.draw(&scene, "medidor");
    let meter = layout.items.iter().find(|i| matches!(i.kind, Kind::Meter(_))).unwrap().rect;
    let mint = |p: Rgb| p.0.abs_diff(0x9e) < 40 && p.1.abs_diff(0xe6) < 40 && p.2.abs_diff(0xc8) < 40;
    assert!(image.count(meter, mint) > 60, "curva y cifra del medidor");
    assert!(image.count(meter, |p| p.0 > 120) > 100, "texto del reparto y de la memoria");
}

#[test]
fn boton_de_voz() {
    let Some(mut gpu) = Gpu::new() else { return };
    let text = frame("$ claude\r\n> hola");
    let layout = Layout::compute(&Input { width: W as f32, height: H as f32, scale: SCALE, sidebar: 0.0, tabs: 1, fullscreen: false, rows: &[], scroll: 0.0 });
    let content = layout.content;
    let pane = Pane { id: 1, area: content, frame: &text, selected: None, marks: &[], focused: true, preedit: "", banner: None, link: &[], scroll: None };
    let tabs = [TabLabel { title: "claude".into(), agent: Some(Agent::Claude), attention: false }];
    let side = || SideView { filter: Filter::All, query: "", searching: false, pulse: 0.0 };
    let mut scene = Scene { layout: &layout, panes: std::slice::from_ref(&pane), tabs: &tabs, active_tab: 0, highlight: layout.tabs[0], hover: Hover::default(), sidebar: side(), palette: None, usage: None, menu: None, voice: None, fade: 0.0 };
    let hidden = gpu.draw(&scene, "voz_oculta");

    // En reposo: un círculo con el micrófono, en la esquina, sin tocar el resto.
    let rest = voice_geometry(content, SCALE, 0.0);
    scene.voice = Some(VoiceView { peek: 1.0, ..VoiceView::default() });
    let idle = gpu.draw(&scene, "voz_reposo");
    let differs = |a: &Image, b: &Image, r: Rect| {
        let mut n = 0;
        for y in r.y as usize..(r.y + r.h) as usize {
            for x in r.x as usize..(r.x + r.w) as usize {
                let (p, q) = (a.at(x as f32, y as f32), b.at(x as f32, y as f32));
                n += usize::from(p.0.abs_diff(q.0) > 8 || p.1.abs_diff(q.1) > 8 || p.2.abs_diff(q.2) > 8);
            }
        }
        n
    };
    assert!(differs(&hidden, &idle, rest) > 600, "el botón se ve en su esquina");
    let around = Rect { x: content.x + 20.0, y: content.y + 20.0, w: content.w / 2.0, h: content.h / 2.0 };
    assert_eq!(differs(&hidden, &idle, around), 0, "no toca el resto del contenido");

    // A medio asomar se ve menos que del todo.
    scene.voice = Some(VoiceView { peek: 0.4, ..VoiceView::default() });
    let half = gpu.draw(&scene, "voz_asomando");
    assert!(differs(&hidden, &half, rest) < differs(&hidden, &idle, rest), "se va asomando");

    // Escuchando: píldora con el texto y el disco de acento.
    let open = voice_geometry(content, SCALE, 1.0);
    scene.voice = Some(VoiceView { peek: 1.0, open: 1.0, listening: true, level: 0.6, caption: "abre el archivo de configuración y revisa los permisos del micrófono", ..VoiceView::default() });
    let listening = gpu.draw(&scene, "voz_escuchando");
    let accent = |p: Rgb| p.0.abs_diff(0x9e) < 30 && p.1.abs_diff(0xe6) < 30 && p.2.abs_diff(0xc8) < 30;
    let icon = Rect { x: open.x + open.w - open.h, ..open };
    assert!(listening.count(icon, accent) > 1500, "disco de acento al escuchar");
    assert_eq!(hidden.count(icon, accent), 0);
    let text_area = Rect { x: open.x + 16.0 * SCALE, w: open.w - open.h - 24.0 * SCALE, ..open };
    let light = |p: Rgb| p.0 > 150 && p.1 > 150 && p.2 > 150;
    assert!(listening.count(text_area, light) > 150, "se lee lo que se va diciendo");
    assert!(open.w > rest.w * 5.0 && open.x + open.w == rest.x + rest.w);

    // Con un menú abierto el botón queda debajo del velo y no se dibuja.
    let rows = [MenuRow { label: "Internet", value: "", toggle: Some(true), danger: false }];
    scene.menu = Some(MenuView { title: "claude", subtitle: "", rows: &rows, selected: 0, progress: 1.0 });
    let covered = gpu.draw(&scene, "voz_con_menu");
    assert!(listening.count(icon, accent) > 0);
    assert_eq!(covered.count(icon, accent), 0, "oculto con un panel abierto");
}
