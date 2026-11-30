//! Dibuja sin ventana y comprueba píxeles. Con `INEXOTTY_PNG=ruta` guarda la imagen.

use tty_config::{Config, Rgb};
use tty_core::layout::Rect;
use tty_core::agents::{Agent, Entry, Filter, State, sidebar_rows};
use tty_render::{Fonts, GridRenderer, Palette, Pane, Scene, Sidebar, TabLabel};
use tty_vt::{Frame, Size, VtEngine};
use tty_vt_ghostty::GhosttyEngine;

const W: u32 = 1024; // múltiplo de 64: las filas de la copia quedan alineadas a 256 bytes
const H: u32 = 384;

#[test]
fn fondos_cursor_seleccion_y_texto() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = match pollster::block_on(instance.request_adapter(&Default::default())) {
        Ok(adapter) => adapter,
        Err(error) => {
            eprintln!("OMITIDA: sin GPU ({error})");
            return;
        }
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let extent = wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let config = Config::default();
    let mut renderer = GridRenderer::new(&device, &queue, format, Fonts::new(), config.font, config.theme, 2.0);
    let mut engine = GhosttyEngine::new(Size { cols: 50, rows: 8 }, 100).unwrap();
    engine.feed("\x1b[1;32miNexoTTY\x1b[0m áéíóú ñ €\r\n\x1b[48;2;200;0;0m     \x1b[0m \x1b[4msubrayado\x1b[0m \x1b[7minverso\x1b[0m\r\n漢字かな한글 😀🚀 │┌─┐\r\nseleccionado\r\n$ ".as_bytes());
    let mut frame = Frame::default();
    engine.update(&mut frame);
    let mut glyph_frame = Frame::default();
    let mut glyph_engine = GhosttyEngine::new(Size { cols: 50, rows: 8 }, 100).unwrap();
    glyph_engine.feed("\u{2588}\u{2588}\r\n\u{2588}\u{2588}\r\n\u{2502}\r\n\u{2502}\r\n\u{23fa} \u{2590}\u{259b}\u{2588}\u{2588}\u{2588}\u{259c}\u{258c}\r\n    \u{259d}\u{259c}\u{2588}\u{2588}\u{2588}\u{2588}\u{259b}\u{2598}\r\n\u{256d}\u{2500}\u{256e} \u{2554}\u{2550}\u{2557} \u{250f}\u{2501}\u{2513}\r\n\u{2570}\u{2500}\u{256f} \u{255a}\u{2550}\u{255d} \u{2517}\u{2501}\u{251b}".as_bytes());
    glyph_engine.update(&mut glyph_frame);
    let selected = |_col: u16, row: u16| row == 3;
    let full = Rect { x: 0.0, y: 0.0, w: W as f32, h: H as f32 };
    let pane = Pane { id: 1, area: full, frame: &frame, selected: Some(&selected), marks: &[(0, 0, 7)], focused: true, preedit: "", banner: Some("Aviso de prueba") };
    let scene = Scene { panes: std::slice::from_ref(&pane), tabs: &[], active_tab: 0, palette: None, sidebar: None };
    let view = texture.create_view(&Default::default());
    renderer.draw(&device, &queue, &view, (W, H), &scene).unwrap();

    // Bloques y líneas: sin huecos entre filas; el símbolo ⏺ no sale en color.
    {
        let full = Rect { x: 0.0, y: 0.0, w: W as f32, h: H as f32 };
        let pane = Pane { id: 9, area: full, frame: &glyph_frame, selected: None, marks: &[], focused: false, preedit: "", banner: None };
        renderer.draw(&device, &queue, &view, (W, H), &Scene { panes: std::slice::from_ref(&pane), tabs: &[], active_tab: 0, palette: None, sidebar: None }).unwrap();
        if let Some(path) = std::env::var_os("INEXOTTY_PNG_GLYPHS") {
            save(&device, &queue, &texture, extent, path);
        }
        let data = pixels(&device, &queue, &texture, extent);
        let (cw, ch) = renderer.cell_size();
        let margin = renderer.margin();
        let at = |x: usize, y: usize| { let i = (y * W as usize + x) * 4; [data[i], data[i + 1], data[i + 2]] };
        let x = (margin + cw) as usize;
        for y in margin as usize..(margin + 2.0 * ch) as usize {
            assert!(at(x, y)[0] > 200, "hueco en el bloque en y={y}");
        }
        let middle = (margin + cw / 2.0).round() as usize;
        for y in (margin + 2.0 * ch) as usize..(margin + 4.0 * ch) as usize {
            assert!((middle - 2..=middle + 2).any(|x| at(x, y)[0] > 100), "hueco en la línea en y={y}");
        }
        for y in (margin + 4.0 * ch) as usize..(margin + 5.0 * ch) as usize {
            for x in margin as usize..(margin + cw) as usize {
                let [r, g, b] = at(x, y);
                assert!(r.abs_diff(g) < 40 && g.abs_diff(b) < 40, "símbolo en color en {x},{y}: {r},{g},{b}");
            }
        }
        // Se vuelve a la escena principal para las comprobaciones finales.
        renderer.draw(&device, &queue, &view, (W, H), &scene).unwrap();
    }

    // Barra lateral con sesiones.
    {
        let entry = |pane, project: &str, title: &str, agent, state, focused| Entry { pane, project: project.into(), title: title.into(), agent, state, since: "2 min".into(), focused };
        let entries = [
            entry(1, "iNexoTTY", "Barra lateral de agentes con título largo", Some(Agent::Claude), Some(State::Working), true),
            entry(2, "iNexoTTY", "Revisar pruebas", Some(Agent::Codex), Some(State::Waiting), false),
            entry(3, "web", "zsh", None, None, false),
        ];
        let rows = sidebar_rows(&entries, Filter::All, "", &[Agent::Claude, Agent::Gemini]);
        let mut small = GridRenderer::new(&device, &queue, format, Fonts::new(), Config::default().font, Config::default().theme, 1.0);
        let side = Sidebar { rows: &rows, filter: Filter::All, query: "", searching: false, scroll: 0 };
        let x = small.sidebar_width();
        let pane = Pane { id: 5, area: Rect { x, y: 0.0, w: W as f32 - x, h: H as f32 }, frame: &frame, selected: None, marks: &[], focused: true, preedit: "", banner: None };
        small.draw(&device, &queue, &view, (W, H), &Scene { panes: std::slice::from_ref(&pane), tabs: &[], active_tab: 0, palette: None, sidebar: Some(side) }).unwrap();
        if let Some(path) = std::env::var_os("INEXOTTY_PNG_SIDEBAR") {
            save(&device, &queue, &texture, extent, path);
        }
        let data = pixels(&device, &queue, &texture, extent);
        let claude = data.chunks(4).filter(|p| p[0].abs_diff(217) < 4 && p[1].abs_diff(119) < 4 && p[2].abs_diff(87) < 4).count();
        assert!(claude > 100, "falta el monograma de Claude: {claude}");
        renderer.draw(&device, &queue, &view, (W, H), &scene).unwrap();
    }

    // Segunda imagen: pestañas, dos paneles y paleta.
    if let Some(path) = std::env::var_os("INEXOTTY_PNG_TABS") {
        let bar = renderer.tab_bar_height();
        let half = Rect { x: 0.0, y: bar, w: 511.0, h: H as f32 - bar };
        let right = Rect { x: 513.0, ..half };
        let panes = [
            Pane { id: 1, area: half, frame: &frame, selected: None, marks: &[], focused: false, preedit: "", banner: None },
            Pane { id: 2, area: right, frame: &frame, selected: None, marks: &[], focused: true, preedit: "", banner: None },
        ];
        let items = [("Nueva pestaña", "⌘T"), ("Dividir a la derecha", "⌘D")];
        let tabs = [
            TabLabel { title: "zsh".into(), agent: None },
            TabLabel { title: "un título muy largo que debe recortarse en su pestaña".into(), agent: Some(Agent::Claude) },
        ];
        let scene = Scene { panes: &panes, tabs: &tabs, active_tab: 0, palette: Some(Palette { query: "di", items: &items, selected: 1 }), sidebar: None };
        renderer.draw(&device, &queue, &view, (W, H), &scene).unwrap();
        save(&device, &queue, &texture, extent, path);
        renderer.draw(&device, &queue, &view, (W, H), &Scene { panes: std::slice::from_ref(&pane), tabs: &[], active_tab: 0, palette: None, sidebar: None }).unwrap();
    }

    if let Some(path) = std::env::var_os("INEXOTTY_PNG") {
        save(&device, &queue, &texture, extent, path);
    }
    let data = pixels(&device, &queue, &texture, extent);
    let (cw, ch) = renderer.cell_size();
    let margin = renderer.margin();
    let pixel = |col: f32, row: f32| {
        let (x, y) = ((margin + col * cw) as usize, (margin + row * ch) as usize);
        let i = (y * W as usize + x) * 4;
        Rgb(data[i], data[i + 1], data[i + 2])
    };
    assert_eq!(pixel(40.5, 6.5), Rgb(0, 0, 0), "fondo del tema");
    assert_eq!(pixel(2.5, 1.5), Rgb(200, 0, 0), "fondo de celda");
    assert_ne!(pixel(30.5, 3.5), Rgb(0, 0, 0), "selección");
    assert_ne!(pixel(2.5, 4.5), Rgb(0, 0, 0), "cursor");
    assert_ne!(pixel(8.05, 0.1), pixel(7.95, 0.1), "marca de búsqueda");
    let lit = data.chunks(4).take((W * 60) as usize).filter(|p| p[1] > 100).count();
    assert!(lit > 100, "no se ve texto: {lit} píxeles");
}

fn pixels(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture, extent: wgpu::Extent3d) -> Vec<u8> {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(W * H * 4),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(W * 4), rows_per_image: Some(H) },
        },
        extent,
    );
    queue.submit(Some(encoder.finish()));
    buffer.map_async(wgpu::MapMode::Read, .., |r| r.expect("no se pudo leer la GPU"));
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    buffer.get_mapped_range(..).unwrap().to_vec()
}

fn save(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture, extent: wgpu::Extent3d, path: std::ffi::OsString) {
    let data = pixels(device, queue, texture, extent);
    let mut png = png::Encoder::new(std::fs::File::create(path).unwrap(), W, H);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header().unwrap().write_image_data(&data).unwrap();
}
