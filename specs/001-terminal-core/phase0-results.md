# Fase 0 — resultados (2026-11-30)

Equipo: Mac16,12 (Apple M4, 16 GB), macOS 27.2.1, con corriente. Rust 1.100.1, Zig 0.15.2.
Datos: bloques deterministas de 4 MiB, 256 MiB por caso, trozos de 64 KiB, rejilla 120×40.

## Motores VT
| Caudal en MiB/s, 3 rondas (macOS) | alacritty_terminal 0.26.0 | libghostty-vt 0.2.2 |
|---|---|---|
| ASCII, solo análisis | 156–210 | 889–1087 |
| ASCII, con instantánea | 144–198 | 360–467 |
| Color, solo análisis | 123–167 | 75–94 |
| Color, con instantánea | 117–148 | 86–95 |
| Unicode, solo análisis | 161–203 | 298–492 |
| Unicode, con instantánea | 168–204 | 234–304 |

Hay bastante variación entre rondas; son medidas orientativas, sin aislar la máquina.

| Memoria residente añadida (20 000 líneas de 117 columnas, límite 10 000) | MiB | Líneas guardadas |
|---|---|---|
| alacritty_terminal | 32,2 | 10 000 |
| libghostty-vt (con la corrección del límite) | 14,4 | 13 625 |

| Comprobación | alacritty_terminal | libghostty-vt |
|---|---|---|
| 14 casos de contrato (macOS y Linux ARM64) | todos | todos |
| OSC 7 (directorio) | el adaptador no lo obtiene | sí |
| Toolchain | solo Rust | Rust + Zig 0.15.2 |

## Hallazgos
1. `alacritty_terminal` 0.26.0 entra en pánico al escribir un carácter ancho con 1 columna. El adaptador exige 2.
2. `max_scrollback` de libghostty-vt son bytes, no líneas. El adaptador convierte (12 bytes por celda, fijado con las columnas iniciales; el límite es aproximado y no se recalcula al redimensionar).
3. `libghostty-vt-sys` 0.2.2 exige Zig 0.15.2; el README de la rama principal habla de 0.17, que falla.
4. En este macOS la fuente china por defecto de `cosmic-text` (PingFang) no se encuentra: los ideogramas salían vacíos. Se nombra Hiragino Sans GB.
5. Con un solo búfer por fila y sin desactivar el ajuste, una fuente de respaldo ocultaba la fila. Ahora cada tramo se ancla a su columna.
6. La secuencia 👩‍💻 se dibuja como dos emoji con `alacritty_terminal`. No se ha probado el agrupado de grafemas en libghostty-vt.

## PTY (`tty-pty`)
5 pruebas con procesos reales (salida y código, escritura, redimensionado, contrapresión con Ctrl+C, terminar): correctas en macOS y Linux ARM64. En Windows no se han escrito ni ejecutado.

## Render
| Medida (macOS, release) | Valor |
|---|---|
| Primer dibujo fuera de pantalla, 12 filas | 26–52 ms |
| Dibujo con 1 fila cambiada | 1,1–2,2 ms |
| Arranque hasta presentar el primer fotograma (11 ejecuciones) | 203–303 ms |

Desglose del arranque (5 ejecuciones, acumulado): bucle de eventos 80–128 ms, ventana 109–161, GPU 113–168, fuentes y atlas 149–220, presentación 221–303. Binario sin empaquetar.

Vistos en imagen: acentos, kana, hangul, ideogramas, emoji en color, combinados y cajas. Faltan fondos, cursor y subrayado.

## Compilación
| Destino | Resultado |
|---|---|
| macOS ARM64 | compila y pasa pruebas |
| Linux ARM64 (contenedor) | compila y pasa pruebas |
| Linux x86_64 | `cargo check` desde macOS (motores y PTY) |
| Windows x86_64 GNU | `cargo check` de todo el workspace desde macOS; sin enlazar ni ejecutar |
| Windows x86_64 MSVC | motores en Rust puro, PTY y render pasan `cargo check`; libghostty-vt falla al cruzar (faltan cabeceras de MSVC) |

## Sin medir
Comparación con Ghostty como aplicación (RNF05), latencia tecla-fotograma (RNF02), CPU en reposo (RNF03), memoria de la aplicación completa (RNF04), IME interactivo y Windows real.

## Decisión (aprobada por el usuario el 2026-11-30)
**libghostty-vt como motor por defecto y `alacritty_terminal` como alternativa detrás de `VtEngine`.**
- A favor: mucho más rápido en ASCII y mejor en Unicode, menos de la mitad de memoria por línea medida y expone el directorio OSC 7.
- En contra: peor caudal con mucho color (investigar), Zig antiguo fijado, bindings inestables, no puede cambiar de hilo y MSVC sin verificar.
- Puerta en la fase 2: si no compila y pasa el contrato en Windows x86_64 real, Windows usará `alacritty_terminal`.

## Cómo repetirlo
```sh
source scripts/env.sh
cargo test --workspace
cargo build --release
"$CARGO_TARGET_DIR/release/tty-bench" ghostty caudal
"$CARGO_TARGET_DIR/release/tty-bench" alacritty memoria 10000
"$CARGO_TARGET_DIR/release/tty-render" --first-frame
```
