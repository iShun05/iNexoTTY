//! Menú de la aplicación en español (sustituye al de `winit`, en inglés).

use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::NSString;

pub fn install() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let bar = NSMenu::new(mtm);
    let holder = NSMenuItem::new(mtm);
    let menu = NSMenu::new(mtm);
    let entries = [
        // El panel estándar muestra la versión y los créditos (con Instagram).
        Some(("Acerca de iNexoTTY", sel!(orderFrontStandardAboutPanel:), "")),
        None,
        Some(("Ocultar iNexoTTY", sel!(hide:), "h")),
        // Cierra la ventana en vez de terminar de golpe: así se confirma si hay programas.
        Some(("Salir de iNexoTTY", sel!(performClose:), "q")),
    ];
    for entry in entries {
        match entry {
            Some((title, action, key)) => {
                // SAFETY: son acciones estándar de NSApplication.
                let item = unsafe {
                    menu.addItemWithTitle_action_keyEquivalent(
                        &NSString::from_str(title),
                        Some(action),
                        &NSString::from_str(key),
                    )
                };
                let _ = item;
            }
            None => menu.addItem(&NSMenuItem::separatorItem(mtm)),
        }
    }
    holder.setSubmenu(Some(&menu));
    bar.addItem(&holder);
    app.setMainMenu(Some(&bar));
}
