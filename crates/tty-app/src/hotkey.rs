//! Atajo global para mostrar u ocultar iNexoTTY desde cualquier app.
//! Desactivado salvo que se escriba en la configuración.

use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use winit::event_loop::EventLoopProxy;

use crate::window::Event;

/// Interpreta el texto de la configuración, como `control+Backquote`.
/// Se exige un modificador para no quitar una tecla normal a todo el sistema.
pub fn parse(text: &str) -> Result<HotKey, String> {
    use global_hotkey::hotkey::Modifiers;
    let key: HotKey = text.trim().parse().map_err(|e| format!("atajo global «{text}» no válido: {e}"))?;
    if !key.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META) {
        return Err(format!("atajo global «{text}»: añade control, option o command"));
    }
    Ok(key)
}

#[derive(Default)]
pub struct Global {
    manager: Option<GlobalHotKeyManager>,
    current: Option<(String, HotKey)>,
}

impl Global {
    /// Registra el atajo configurado y suelta el anterior. Debe llamarse en el hilo principal.
    pub fn set(&mut self, text: &str, proxy: &EventLoopProxy<Event>) -> Result<(), String> {
        if self.current.as_ref().map_or("", |c| c.0.as_str()) == text {
            return Ok(());
        }
        if let (Some(manager), Some((_, key))) = (&self.manager, self.current.take()) {
            let _ = manager.unregister(key);
        }
        if text.trim().is_empty() {
            return Ok(());
        }
        let key = parse(text)?;
        if self.manager.is_none() {
            let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
            let proxy = proxy.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                if event.state == HotKeyState::Pressed {
                    let _ = proxy.send_event(Event::Hotkey);
                }
            }));
            self.manager = Some(manager);
        }
        let Some(manager) = &self.manager else { return Ok(()) };
        manager.register(key).map_err(|e| format!("no se pudo registrar el atajo global «{text}»: {e}"))?;
        self.current = Some((text.to_owned(), key));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atajos_validos_e_invalidos() {
        assert!(parse("control+Backquote").is_ok());
        assert!(parse("super+shift+KeyT").is_ok());
        assert!(parse("KeyT").is_err(), "sin modificador");
        assert!(parse("shift+KeyT").is_err(), "Mayús sola escribe");
        assert!(parse("control+nada").is_err());
    }
}
