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

## v0.2 — caudal (2026-11-30)

**Causa.** No era el análisis del color, como se supuso en la v0.1: el motor analiza el mismo archivo a 400–530 MiB/s. El PTY de macOS entrega unos 1019 bytes por lectura y la sesión preparaba una pantalla casi tras cada una.

**Corrección.** Como mucho una pantalla cada 8 ms; tras una pausa, el primer cambio se publica al instante.

| Sin ventana (`tty-bench ghostty …`, 200 MB) | MiB/s |
|---|---|
| Sesión antes | 76–78 |
| Sesión después | 180–214 |
| Solo leer el PTY | 128–213 |
| Solo el motor | 399–527 |

La sesión llega ahora cerca de lo que da la lectura del PTY en este equipo. Una cola de 64 o 256 bloques no mejoró de forma apreciable; se mantiene en 8.

**Frente a Ghostty 1.4.0** (app, 102×30, 5 rondas alternadas de 5 volcados, carga media del equipo ≈ 13):

| Segundos | mínimo | mediana | máximo |
|---|---|---|---|
| iNexoTTY | 0,96 | 1,87 | 4,87 |
| Ghostty | 0,60 | 3,56 | 5,57 |

RNF05 queda **sin demostrar**: con el equipo cargado la dispersión es demasiado grande. En el mejor caso iNexoTTY alcanza el 63 % (el 98 % en la ronda más tranquila); por mediana va por delante. Repetir con el equipo en reposo. No se comprobó que cada ventana estuviera visible durante todo el volcado.
