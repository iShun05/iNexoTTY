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
- macOS ya expone NSAccessibility. En Windows (UI Automation) y Linux (AT-SPI) no hay puente: pendiente (p. ej. `accesskit_winit`). Probar con Narrator, NVDA y Orca cuando exista.
- [ ] Navegación solo con teclado por pestañas, paneles, paleta y menús.

## CI
`.github/workflows/ci.yml` compila y prueba en macOS, Ubuntu y Windows. No se ha ejecutado aún; los primeros fallos en Windows son esperables (pruebas `tui.rs` usan `/bin/sh` y están limitadas a Unix).
