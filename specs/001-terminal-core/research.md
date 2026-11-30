# Investigación y decisiones (comprobado el 2026-11-30)

## Punto de partida local
- **iNexo 0.7.15 (entonces Nexo)**: Tauri 2 + TypeScript + xterm.js, solo publicado para macOS Apple Silicon. `src-tauri/src/terminal.rs` usa PTY Unix y en otras plataformas devuelve «no disponible». Fuente en `~/Documents/Codex/2026-11-23/new-chat-3/work/nexo-next` (fuera de `Desarrollo/`), remoto `iShun05/Nexo`; la descripción del repo aún dice 0.7.10.
- **conector inexo 0.3.2**: Python 3, MCP + panel HTTP en 127.0.0.1 con token efímero. Solo macOS (`osascript`, `~/Library/Application Support/Claude Team`, manifiesto `darwin`). Fuente en `~/Documents/Codex/2026-11-29/new-chat/outputs/claude-team` (commit f9ccef0), sin remoto configurado.
- Equipo: macOS 27.2.1, Mac16,12, 16 GB. rustc 1.94.1; sin Zig ni CMake. Ghostty e iTerm instalados.

## D1 · Lenguaje y forma: Rust, app nativa
| Opción | A favor | En contra |
|---|---|---|
| **Rust + winit + wgpu** (elegida) | nativa en 3 sistemas, control de latencia, comparte crates con iNexo | hay que construir la interfaz, IME y accesibilidad |
| Tauri + xterm.js | reutiliza iNexo, rápido de hacer | webview por medio; difícil cumplir «rápida» |
| Swift + libghostty | excelente en Apple | no cubre Windows con el mismo código |
| Fork de Ghostty / Alacritty / Rio | mucho hecho | hereda su arquitectura; Ghostty no publica app para Windows (sin verificar a fecha de hoy) |

## D2 · Motor VT: libghostty-vt tras el trait `VtEngine`
- libghostty-vt 1.0 (2026-11-06) declara ABI C estable y licencia MIT; probado en Linux x86_64/aarch64, macOS 13+ y Windows x86_64; Windows arm64 se compila sin probarse. No aporta renderizado. Fuente: <https://mitchellh.com/writing/libghostty-1-0>
- Bindings Rust `libghostty-vt` 0.2.2: se declaran inestables, fijan el commit `vt-1.0.2`, necesitan Zig 0.17.x. El README pide Rust 1.96 y crates.io indica 1.90: verificar en la fase 0. <https://github.com/Uzaaft/libghostty-rs>
- Alternativa: `alacritty_terminal` 0.26.0 (Rust puro, Apache-2.0). Se decide con el banco de la fase 0.

## D3 · Dependencias candidatas (última estable consultada en crates.io)
`portable-pty` 0.9.0 (Unix y ConPTY; publicada en 2025-02) · `winit` 0.30.13 · `wgpu` 30.0.2 · `glyphon` 0.12.0 (requiere wgpu ^30 y cosmic-text ^0.19) · `tokio` 1.54.1 · `interprocess` 2.4.10 · `rmcp` 3.12.0 · `accesskit` 0.25.2 · `toml` 1.2.3 · `notify` 9.0.0 · `wasmtime` 51.0.0 (fase 5). Zig estable en Homebrew: 0.17.1.

## D4 · Sesiones: demonio propio opcional
El proceso `inexottyd` posee los PTY; la ventana es un cliente. En fase 1 va dentro del mismo proceso pero detrás de la misma API, para separarlo en fase 3 sin reescribir.

## D5 · Integración por protocolo, no por código compartido obligatorio
iNexo puede además usar el crate `tty-pty` para tener terminal en Windows/Linux. inexo (Python) habla solo el protocolo.

## Fase 0 (2026-11-30)
**Decidido:** libghostty-vt por defecto y `alacritty_terminal` de reserva detrás de `VtEngine` (aprobado el 2026-11-30). Cifras y hallazgos en [phase0-results.md](phase0-results.md). Corrige D2 y D3: los bindings 0.2.2 necesitan Zig 0.15.2, no 0.17.

## Fase 1
Medidas y límites de la v0.1 en [phase1-results.md](phase1-results.md).

## Riesgos
| Riesgo | Mitigación |
|---|---|
| Igualar a Ghostty en rendimiento es difícil | el valor es multiplataforma + ecosistema; medir pronto |
| Bindings inestables | trait propio, versión fijada, plan B |
| Texto, IME y accesibilidad en render propio | prototipo en fase 0; probar teclado español y emoji |
| Windows: ConPTY y GPU en VM ARM | conseguir prueba en x86_64 real; ARM64 sin garantía |
| Alcance de «completa» | cada fase entrega una versión usable |
| Un agente de IA escribe en la shell | permisos por sesión y confirmación (contrato) |

## Costes posibles (no contratar sin aprobación)
Firma y notarización de Apple, certificado de firma de Windows, minutos de CI en repo privado.
