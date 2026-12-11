# Verificación manual de Windows y Linux

**Estado: sin soporte declarado.** El código compila de forma cruzada (comprobado con `cargo check` para `x86_64-pc-windows-gnu` y Linux, sustituyendo Ghostty por Alacritty, porque `libghostty-vt` necesita descargar dependencias de Zig). Nada de lo siguiente se ha ejecutado en un sistema real. No se anuncia soporte en README hasta marcar todo en ambos sistemas.

## Windows 10/11 x64
- [ ] `cargo build --release -p tty-app` con Zig 0.15.2 y `libghostty-vt` (¿compila con MSVC?). Si no, decidir motor alternativo.
- [ ] Arranca y abre PowerShell 7 (`pwsh`), con respaldo a Windows PowerShell y `cmd`.
- [ ] ConPTY: colores 256/truecolor, cursor, pantalla alternativa (`vim`, `less`), Unicode, CJK y emoji.
- [ ] Redimensionar la ventana y los paneles actualiza `$Host.UI.RawUI.WindowSize`.
- [ ] Cerrar panel/pestaña termina el árbol de procesos (`taskkill /T`): abrir `pwsh -c "Start-Sleep 600"` y comprobar que no quedan huérfanos.
- [ ] `shell-integration.ps1` desde `$PROFILE`: el directorio se hereda al abrir un panel nuevo.
- [ ] Pegado grande, IME (japonés/chino), teclas AltGr y dead keys.
- [ ] Enlaces `https://` y rutas `C:\…` abren con ⌘→Ctrl+clic.
- [ ] Telemetría de procesos y consumo: hoy usa `ps`, que no existe en Windows; el panel debe degradarse sin errores (pendiente de implementar con la API de procesos).
- [ ] Agentes: `claude.cmd`, `codex.cmd`, `ollama.exe` se detectan en el PATH.
- [ ] Servidores MCP con `npx.cmd` arrancan; al cerrar la app no quedan `node.exe`.
- [ ] Instalador: `scripts/package-windows.ps1`; instala y desinstala sin dejar restos; comprobar el `.sha256`. Sin firma de código: SmartScreen avisará. Falta icono `.ico`.
- [ ] Creación segura de archivos del asistente (`openat`) no existe en Windows: debe fallar con mensaje claro.

## Linux (X11 y Wayland)
- [ ] Compilar con Zig 0.15.2 y librerías (`libxkbcommon`, `wayland`, `x11`).
- [ ] Ventana en GNOME/Wayland, KDE/Wayland y X11: foco, redimensionado, HiDPI y escalado fraccionario.
- [ ] Transparencia/desenfoque (`opacity`, `blur`) según compositor.
- [ ] Portapapeles con `arboard` en Wayland y X11 (puede requerir `wl-clipboard`).
- [ ] Entrada: IME (ibus/fcitx), dead keys, teclas compuestas.
- [ ] Atajo global: hoy solo macOS; decidir si se ofrece en Linux.
- [ ] `shell-integration.bash` y `.zsh` desde `~/.bashrc`/`~/.zshrc`.
- [ ] Papelera del asistente en `~/.local/share/Trash/files` (sin `.trashinfo`: no se podrá restaurar desde el gestor de archivos).
- [ ] `xdg-open` para enlaces y «mostrar en carpeta».
- [ ] Paquete: `scripts/package-linux.sh`; verificar `.sha256`; `.desktop` e icono instalados. Falta AppImage/.deb/Flatpak.

## Matriz común (P0)
- [ ] Colores, enlaces OSC 8, pegado, IME, CJK, emoji, tmux y editores TUI.
- [ ] Caudal, arranque y memoria frente a Ghostty.

## Accesibilidad
Implementado en Windows y Linux (`crates/tty-app/src/a11y.rs`, `accesskit_winit`): ventana, lista de pestañas (con la activa seleccionada), un nodo `Terminal` por panel visible con el texto de la pantalla, aviso en región viva y paleta de órdenes (cuadro de texto + lista). Un lector puede enfocar o activar pestañas y paneles. Solo hay pruebas unitarias del árbol (`cargo test -p tty-app a11y`) y del contraste de los temas (`cargo test -p tty-config`); **nada se ha probado con un lector real**.

Límites conocidos:
- macOS: el adaptador queda desactivado a propósito (intercepta la vista de winit y no se pudo probar). La interfaz se dibuja con wgpu, así que hoy macOS solo expone la ventana; el pendiente de VoiceOver sigue abierto.
- El texto del panel se publica entero como `value`, sin `TextRun` ni selección: no hay lectura por línea ni seguimiento del cursor.
- Las pestañas no publican rectángulo (solo los paneles); las opciones de la paleta no aceptan Clic desde el lector (el teclado sí).
- «Reducir movimiento» solo se lee en macOS; Windows (`SPI_GETCLIENTAREAANIMATION`) y Linux (GNOME `enable-animations`) no.
- Contraste: texto del tema contra fondo ≥ 4,5:1 en los cinco temas y ≥ 7:1 en `contraste`. No se midió el resto de la interfaz (barra lateral, avisos, paleta).

Pruebas manuales pendientes:
- [ ] Windows: Narrator y NVDA anuncian pestañas («seleccionada»), el panel enfocado y su texto; la paleta (Ctrl+Mayús+P) anuncia el cuadro y la opción elegida al moverse con ↑/↓.
- [ ] Linux: Orca (GNOME/Wayland y X11) con lo mismo; comprobar que `AT-SPI` está activo (`gsettings set org.gnome.desktop.interface toolkit-accessibility true`).
- [ ] Un aviso (p. ej. «Copiado») se lee sin mover el foco.
- [ ] Con un lector activo, el rendimiento al volcar mucha salida (`yes | head -100000`) no se degrada.
- [ ] Navegación solo con teclado por pestañas, paneles, paleta y menús (sin ratón).
- [ ] Windows «Alto contraste» y Linux GTK high-contrast: legibilidad con el tema `contraste`.

## CI
`.github/workflows/ci.yml` compila y prueba en macOS, Ubuntu y Windows. No se ha ejecutado aún; los primeros fallos en Windows son esperables (pruebas `tui.rs` usan `/bin/sh` y están limitadas a Unix).
