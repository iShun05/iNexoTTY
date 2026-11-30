# Fase 2 — en curso

## v0.3 (2026-11-30, macOS)
Hecho: T019 (pestañas y paneles), T020 (atajos y paleta).

| Comprobación | Resultado |
|---|---|
| Pruebas automáticas | 41 correctas, clippy sin avisos |
| Dividir a la derecha y abajo, pestaña nueva, volver a la primera | vistas en pantalla |
| Directorio heredado | visto con zsh (`/usr/share`) |
| Paleta: filtrar y cerrar | vista en pantalla |
| Cerrar con programa en marcha | aviso y segundo ⌘W, visto en pantalla |

Sin probar a mano: ⌥⌘ flechas, ⌃Tab, clic en la barra de pestañas, ⌘Q, rueda por panel.

Observado: al encoger un panel justo después de escribir, la shell con prompt de varias líneas puede tapar la salida anterior al redibujarlo. Con `sh` el texto se conserva (prueba `encoger_el_panel_conserva_lo_escrito`); no se ha investigado con zsh.

## v0.4 (2026-11-30, macOS)
Hecho: T021 (búsqueda y salto entre órdenes) y T022 (temas y recarga).

| Comprobación | Resultado |
|---|---|
| Pruebas automáticas | 50 correctas, clippy sin avisos |
| Buscar en 10 000 líneas (release) | 23 ms |
| ⌘F, resaltado, contador y coincidencia anterior | vistos en pantalla |
| ⌘↑ con el zsh del usuario tras cargar la integración | visto en pantalla |
| Cambiar de tema desde la paleta | visto en pantalla (colores) |

Sin probar a mano: recarga del tema al guardar el archivo, ⌘↓, los temas `polar`, `ambar` y `contraste`.

La búsqueda vuelve a leer todo el historial en cada pulsación y trabaja fila a fila.

## v0.5 (2026-11-30, macOS)
Mejoras pedidas antes de seguir con otras plataformas, a partir de una captura de Claude Code dentro de la app.

| Comprobación | Resultado |
|---|---|
| Pruebas automáticas | 55 correctas; las del núcleo, 30 veces seguidas |
| Bloques y líneas entre filas, ⏺ sin color | comprobado por píxeles en dibujo fuera de pantalla; sin ver en la app instalada |
| Variables de agente heredadas → recibidas por la shell | 40 → 0 |
| Arranque con carga media ≈ 9 | 287–346 ms (no cumple 250 ms en estas condiciones) |

## Pendiente
T023 Linux · T024 Windows · T025 matriz en tres plataformas.

## Arranque de v0.3
Con carga media ≈ 12, 12 arranques alternados de cada versión instalada o descargada: primer fotograma con mediana 625 ms (v0.2; 307–854) y 584 ms (v0.3; 340–834). No se aprecia retroceso, pero en estas condiciones no se cumple RNF01 (≤ 250 ms), que sí se midió el mismo día con menos carga en v0.2.
