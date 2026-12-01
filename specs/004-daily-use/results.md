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

## Pendiente
Pruebas a mano: enlaces, arrastrar archivos, separadores y pestañas, campana de un agente real, apertura desde iNexo, atajo global, translucidez, copiar y pegar, IME.
