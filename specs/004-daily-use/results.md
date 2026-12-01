# Resultados 004

## v0.14 — mediciones (2026-12-01)

Equipo: Mac16,12 (Apple M4, 16 GB), macOS, con corriente y pantalla desbloqueada. Ghostty 1.4.0. Carga media del equipo entre 3 y 6 (indexado de Spotlight y otras apps abiertas). Una sola tanda.

Método: `source scripts/env.sh && cargo build --release -p tty-app && python3 scripts/medir.py --ghostty`. Binario de la v0.13 sin empaquetar, con carpeta personal y configuración vacías.

| Id | Objetivo | Medido | Estado |
|---|---|---|---|
| RNF01 arranque hasta el prompt | ≤ 250 ms, meta 150 | 193 ms (mediana de 6) | Cumple; no llega a la meta |
| RNF02 tecla → fotograma | ≤ 8 ms p99 | — | Sin medir |
| RNF03 CPU en reposo, 60 s | ≈ 0 % | 0,10 % (1 panel, 10 000 líneas); 0,53 % (barra y 2 paneles) | Cumple; la barra cuesta más |
| RNF04 memoria residente | ≤ 150 MB | 75 MB y 83 MB | Cumple |
| RNF05 caudal frente a Ghostty | ≥ 70 % | 204 frente a 333 MB/s en 99×27 (medianas de 3): 61 % | **No cumple** |

Límites: RNF05 pide 1 GB y se midieron 200 MB; el tiempo es el de `cat`, no el del último fotograma; no se comprobó que cada ventana estuviera visible; las rondas de cada terminal no se alternaron. Con la barra abierta el reposo bajó desde el 2,25 % de la v0.6.

## v0.15 — caudal (2026-12-01)

**Causa.** La sesión sin ventana rendía lo mismo que leer el PTY sin analizar (209–217 MiB/s) y el motor solo llega a 510–530: el límite era la lectura. Con el hilo dormido entre lecturas de ~1 KiB, cada una costaba despertar al lector.

**Prueba aislada** (programa en C, `cat` de 200 MiB): bloqueante 199–236 MiB/s; `poll` 232–260; insistir 5–100 µs sin bloquear, 354–401 en la mayoría de rondas (dos de 121 y 178 con 20 y 100 µs). Consultar con `poll` antes de cada lectura fue irregular (147–267) y se descartó.

**Resultado** (app, 99×27, rondas alternadas, carga media 4–7):

| Volcado | iNexoTTY | Ghostty 1.4.0 | Relación |
|---|---|---|---|
| 200 MB | 323 MB/s (312–328) | 294 (198–299) | 110 % |
| 1 GB | 336 MB/s (283–342) | 306 (188–327) | 110 % |

RNF05 **cumple** en este equipo. Dos tandas anteriores, sin ronda de calentamiento, dieron 100 % y 108 %. Sin ventana: 333–366 MiB/s. La primera ronda de cada tanda lee un archivo recién escrito y ronda los 147 MB/s también en la versión anterior; el script la descarta.

Arranque 167–177 ms y reposo 0,03 % / 0,37 % en las tandas de esta versión.

## v0.16 — salida a goteo (2026-12-01)

**Causa.** El muestreo (`sample`) mostraba la composición de texto (`cosmic-text`, `harfrust`) como principal trabajo propio: al desplazarse la salida cambian todas las filas y se componían de nuevo. **Corrección.** Caché de tramos compuestos por contenido y estilo (máximo 2048 antes de retirar los que no están a la vista).

| Salida | CPU v0.15 | CPU v0.16 |
|---|---|---|
| `sleep(0.05)` entre líneas | 10,2 % | 6,0 % |
| `sleep(0.01)` | 28,5 % y 28,8 % | 17,2 % y 17,2 % |
| `sleep(0.002)` | 30,7 % | 19,6 % |

Tiempo de CPU del proceso (`ps`) durante 20 s tras 5 s de arranque. Lo que queda es dibujar y presentar cada fotograma; bajar más exigiría limitar los fotogramas por segundo, que se nota a la vista.

## v0.17 — arranque (2026-12-01)

**Desglose de la v0.16** (marcas temporales, 12 arranques, carga ≈ 13–25): bucle de eventos 55 ms; arranque de la aplicación 19; ventana 30–32; adaptador y dispositivo 3; render 15 (de ellos 14 en la primera composición de fuentes); sesión 4–7; primer fotograma disponible 32–43; dibujo 13–14.

**Corrección.** La carga de fuentes arranca antes del bucle de eventos y compone ya las que se verán.

| Ronda de 30 arranques alternados | v0.16 | v0.17 |
|---|---|---|
| 1 | 189,9 ms (186,6–194,4) | 151,6 ms (149,7–161,6) |
| 2 | 186,1 ms (179,8–192,0) | 150,9 ms (147,7–156,9) |

Mediana y cuartiles de `prompt_ms` con `INEXOTTY_BENCH=1`, carpeta personal vacía, carga media del equipo 8–22. RNF01: cumple los 250 ms; la meta de 150 queda a ~1 ms. No se ha medido el arranque en frío tras reiniciar.

## Pendiente
Pruebas a mano: enlaces, arrastrar archivos, separadores y pestañas, campana de un agente real, apertura desde iNexo, atajo global, translucidez, copiar y pegar, IME.
