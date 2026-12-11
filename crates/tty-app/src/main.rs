//! iNexoTTY: una ventana con pestañas y paneles.

#[cfg(not(target_os = "macos"))]
mod a11y;
#[cfg(target_os = "macos")]
mod hotkey;
mod keys;
#[cfg(target_os = "macos")]
mod menu;
mod telemetry;
mod usage_view;
#[cfg(target_os = "macos")]
mod voice;
#[cfg(not(target_os = "macos"))]
#[path = "voice_stub.rs"]
mod voice;
mod window;

use std::{error::Error, time::Instant};

use winit::event_loop::{ControlFlow, EventLoop};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|arg| arg == "--local-chat") {
        let counters = args.next().ok_or("falta la ruta de contadores")?;
        let model = args.next().and_then(|arg| arg.into_string().ok());
        return tty_assistant::run_interactive(model.as_deref(), std::path::Path::new(&counters)).map_err(Into::into);
    }
    let started = Instant::now();
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("iNexoTTY {VERSION}");
        return Ok(());
    }
    // Se empieza antes de preparar la aplicación para aprovechar esa espera.
    let fonts = window::load_fonts();
    let mut builder = EventLoop::<window::Event>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        builder.with_default_menu(false);
    }
    let event_loop = builder.build()?;
    // Sin eventos no se despierta: CPU en reposo.
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = window::App::new(started, event_loop.create_proxy(), fonts);
    event_loop.run_app(&mut app)?;
    app.into_result()
}
