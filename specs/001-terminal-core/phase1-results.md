# Fase 1 — v0.1 para macOS (2026-11-30)

Equipo: Mac16,12 (Apple M4, 16 GB), macOS 27.2.1, con corriente. Rust 1.100.1, Zig 0.15.2.

## Rendimiento (app instalada)
| Id | Objetivo | Medido | Estado |
|---|---|---|---|
| RNF01 arranque hasta el prompt | ≤ 250 ms (v0.1), meta 150 | 191–219 ms en 5 arranques; 391–1006 ms el primero tras compilar o instalar | Cumple en caliente |
| RNF02 tecla → fotograma | ≤ 8 ms p99 | — | Sin medir |
| RNF03 CPU en reposo | ≈ 0 % | 0,07 % en 30 s | Cumple |
| RNF04 memoria, 1 ventana | ≤ 150 MB | huella 59 MB (residente 106 MB) al arrancar; residente 102 MB tras volcar 600 MB | Cumple |
| RNF05 caudal frente a Ghostty | ≥ 70 % | `cat` de 200 MB con color: 1,75–1,96 s frente a 0,58–0,71 s de Ghostty 1.4.0 (≈ 36 %) | **No cumple** |
| RNF06 Ctrl+C con salida masiva | responde | prueba automática con `yes`: correcta | Cumple |

RNF05: una sola máquina y tres repeticiones; las ventanas no se igualaron en tamaño ni se comprobó que siguieran visibles. La causa probable es el análisis de color del motor (en la fase 0, 75–95 MiB/s con color frente a 900 con texto simple). Falta perfilarlo.

## Matriz de programas
| Caso | Automática (PTY + motor + sesión) | En pantalla |
|---|---|---|
| zsh de acceso, prompt y colores del usuario | sí (`sh`) | sí |
| Acentos, ñ, €, ideogramas, emoji | sí | sí |
| `vim` | editar y guardar | abre, dibuja y sale |
| `less` | paginar y salir | no |
| `top` | dibujar y salir | no |
| Historial | sí | rueda |
| Redimensionar | llega al programa | no |
| Selección | arrastre, palabra y línea (lógica) | doble clic |
| Acerca de, versión e Instagram | — | sí |

macOS: 29 pruebas automáticas correctas (una de ellas con 17 casos para cada motor). Linux y Windows no se han vuelto a probar en esta fase.

## Sin probar
Copiar y pegar con ⌘C/⌘V y su aviso, arrastre en pantalla, ratón dentro de programas, IME y teclas muertas con teclado físico, recarga de configuración en la app, cambio de pantalla/escala, `ssh`.

## Limitaciones de v0.1
Una ventana y una sesión. Las líneas de caja dejan huecos verticales. La selección solo cubre la pantalla visible. Sin enlaces, portapapeles OSC 52 (desactivado a propósito), cursor parpadeante ni accesibilidad. El cambio de `scrollback` y `shell` requiere abrir de nuevo. El menú solo ofrece Acerca de, Ocultar y Salir.
