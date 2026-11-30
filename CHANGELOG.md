# Historial de iNexoTTY

## v0.1 — 2026-11-30

**Añadido** (macOS, Apple Silicon)

- **Terminal de una ventana** con tu shell de acceso, color verdadero, Unicode y programas de pantalla completa.
- **Motor libghostty-vt**, con `alacritty_terminal` de reserva tras la misma API.
- Historial, selección, copiar y pegar con aviso de varias líneas, informes de ratón y composición de texto.
- **Configuración** TOML validada con recarga.
- Logo de iNexo, panel Acerca de con versión e Instagram.

**Límites conocidos**

- El volcado de texto con color rinde en torno al 36 % de Ghostty (objetivo 70 %).
- ⌘C/⌘V, arrastre, ratón en programas, IME y recarga de configuración no se han probado a mano.
- Sin pestañas ni divisiones. Linux y Windows aún no se publican.

**Archivos y pruebas**

- `crates/`, `scripts/bundle-macos.sh`, `packaging/`. 29 pruebas automáticas en macOS; medidas en `specs/001-terminal-core/phase1-results.md`.
