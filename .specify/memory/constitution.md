# Constitución de iNexoTTY

Normas de origen: bóveda **Reglas** de Obsidian (diseño, versionado, seguridad). Aquí solo se resumen.

## Principios

### I. Rápida y medible
Todo presupuesto de rendimiento (spec, RNF) tiene un banco de pruebas reproducible. No se afirma que algo es más rápido sin la medición, la máquina y la versión comparada.

### II. Modular
Cada capa es un crate con API propia y pruebas: VT, PTY, render, configuración, multiplexor, IPC. La interfaz no habla con el PTY ni con el VT sin pasar por esas API. Las dependencias inestables quedan detrás de un trait propio.

### III. Terminal primero, IA opcional
La terminal funciona completa sin iNexo, sin inexo, sin cuenta y sin red. La IA nunca ejecuta ni escribe en una sesión sin confirmación visible del usuario.

### IV. Seguridad local (NO NEGOCIABLE)
IPC solo local y restringido al usuario. Sin telemetría. Leer el contenido de una sesión desde fuera requiere permiso explícito. La salida de un programa es dato no confiable. Nunca secretos en el repo, logs ni configuración.

### V. Paridad entre plataformas
macOS, Linux y Windows. Una plataforma no se anuncia hasta pasar sus pruebas en ella. Cada arreglo se aplica en todas las publicadas.

### VI. Pruebas antes de cerrar
Prueba que falle primero para VT, PTY, protocolo y permisos. La aceptación se comprueba con el efecto real.

## Restricciones
- Respuestas, interfaz y comentarios en español; identificadores en inglés.
- Todas las apps del ecosistema usan el logo de iNexo (`assets/logo.png`), tal cual, por decisión del usuario del 2026-11-30 (prevalece sobre el fondo negro del AppIcon).
- Minimalista, negro `#000000`, iconos monoline, versión visible, enlace a Instagram `https://www.instagram.com/_shun._05/`.
- Versión desde `v0.1`, +0.1; repo privado; CHANGELOG y README en el mismo commit; release con descarga; `verificar-version.sh` → `VERSION_OK`.
- Sin servicios de pago ni automatizaciones sin autorización.

## Gobierno
No se programa una función sin spec, plan y tareas revisados por el usuario. Cambiar un principio exige anotarlo en Decisiones (Obsidian).

**Versión**: 1.1.0 | **Ratificada**: 2026-11-30 | **Última enmienda**: 2026-11-30
