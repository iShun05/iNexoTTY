# Matriz de terminal y bancos (2026-12-10)

Entorno: contenedor Linux x86_64, sin Zig ni GPU. **No es macOS ni equivale a las cifras de `phase1-results.md`.**

## Verificado aquí (motor Alacritty)
`cargo test -p tty-vt-alacritty`: 11 pruebas correctas.

| Área | Prueba | Estado |
|---|---|---|
| Colores 16, 256, 24 bits (`;` y `:`), fondo, restablecer, negrita/cursiva/subrayado/inverso | `tty_vt::matrix` | pasa |
| CJK, kana, hangul; carácter ancho en el borde | `tty_vt::matrix` | pasa |
| Emoji simple | `tty_vt::matrix` | pasa |
| Regiones de desplazamiento, IL/DL, guardar/restaurar cursor, índice inverso, borrado, dibujo de líneas DEC, tabuladores | `tty_vt::matrix` | pasa |
| Pegado delimitado (modo 2004) y ESC incrustado, por PTY real con `cat -v` | `tests/programas.rs` | pasa |
| `vim` con CJK, emoji y combinados: texto guardado byte a byte | `tests/programas.rs` | pasa |
| `tmux`: pantalla alterna, división, borde `│`, redimensionado y tamaño del PTY del panel | `tests/programas.rs` | pasa |

### Límites del motor Alacritty (fallan en la matriz, declarados en `LIMITES`)
Enlaces OSC 8 (`hyperlink` no implementado), y banderas, tonos de piel y secuencias ZWJ no se agrupan en un grafema de 2 columnas. La app usa Ghostty; no se ha comprobado aquí si Ghostty los resuelve.

## No verificado (no se pudo ejecutar aquí)
- **Motor Ghostty**: `libghostty-vt-sys` necesita bajar dependencias de `deps.files.ghostty.org`, bloqueado en este entorno. `crates/tty-vt-ghostty/tests/matrix.rs` está escrito pero **no se ha compilado ni ejecutado**; ejecutar en macOS: `cargo test -p tty-vt-ghostty`. Tampoco se ha corrido `tty-core/tests/tui.rs`.
- IME, teclas muertas, enlaces con ⌘+clic, portapapeles, `htop`, `ssh`, editores TUI distintos de vim/tmux, vttest: requieren la app con ventana.
- Comparación con Ghostty (RNF05), RNF02 (tecla → fotograma) y arranque (RNF01): requieren macOS y la app; siguen en `scripts/medir.py`.
- Windows y Linux reales con ventana.

## Bancos reproducibles
`scripts/bench.sh [MB]` (mide Ghostty además si hay `zig`). Sin `zig` usa `tty-bench --no-default-features`.
Una pasada, 100 MB, este contenedor (cifras orientativas, una sola ejecución):

| Prueba | Resultado |
|---|---|
| Solo PTY (`cat`) | 95 MiB/s |
| Alacritty caudal ascii / color / unicode (sin instantáneas) | 131 / 151 / 169 MiB/s |
| Alacritty caudal con instantáneas | 121 / 134 / 147 MiB/s |
| Alacritty analizando archivo con color | 145–147 MiB/s |
| Alacritty memoria, 10 000 líneas de scrollback | 28,3 MiB |
