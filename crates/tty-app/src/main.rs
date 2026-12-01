//! iNexoTTY: una ventana con pestañas y paneles.

#[cfg(target_os = "macos")]
mod hotkey;
mod keys;
#[cfg(target_os = "macos")]
mod menu;
mod window;

use std::{error::Error, time::Instant};

use winit::event_loop::{ControlFlow, EventLoop};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> Result<(), Box<dyn Error>> {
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
