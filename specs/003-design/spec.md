# Especificación 003 — Rediseño de la interfaz (v0.7)

**Petición del usuario (2026-11-30):** «mejora todo lo posible el apartado de diseño», con animaciones y bordes redondeados. · Norma base: «Diseño Apple y Pixel».

## Dirección
Segunda petición del mismo día: seguir una línea como la de Hermes y llevarla a iNexo. Los valores y principios están en [DESIGN.md](../../DESIGN.md). Donde Hermes usa esquinas casi rectas, prevalece la petición de bordes redondeados.

## Alcance
- Pestañas como píldoras dentro de la barra de título, con cerrar al pasar y botón «+».
- Barra lateral con control segmentado, buscador, tarjetas de sesión y accesos a agentes.
- Paleta y avisos flotantes con sombra.
- Animaciones: barra lateral, pestaña activa, paleta, cambio de contenido, cursor y estado «Trabajando».
- Estados al pasar el puntero.
- Sin animaciones si macOS pide reducir movimiento o `animations = false`; en reposo no se redibuja.

Fuera: vidrio translúcido del sistema (pendiente de valorar).
