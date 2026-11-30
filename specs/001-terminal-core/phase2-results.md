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

## Pendiente
T021 búsqueda y salto entre órdenes · T022 temas · T023 Linux · T024 Windows · T025 matriz en tres plataformas.

## Arranque de v0.3
Con carga media ≈ 12, 12 arranques alternados de cada versión instalada o descargada: primer fotograma con mediana 625 ms (v0.2; 307–854) y 584 ms (v0.3; 340–834). No se aprecia retroceso, pero en estas condiciones no se cumple RNF01 (≤ 250 ms), que sí se midió el mismo día con menos carga en v0.2.
