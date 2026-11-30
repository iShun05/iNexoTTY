# Plan 001 — iNexoTTY

Base: `spec.md`, `research.md`, `contracts/ecosystem-protocol.md`.

## Arquitectura
```
 iNexo (Tauri)  conector (Python)  agentes MCP
      \                |                /
       +------ protocolo local (tty-ipc) ------+
                        |
 tty-app (winit) → tty-render (wgpu) ← tty-core (sesiones, paneles, permisos)
                                          ├─ tty-vt  (trait VtEngine)
                                          ├─ tty-pty (Unix / ConPTY)
                                          └─ tty-config
```
Hilos: lectura de PTY por sesión → estado VT → instantánea → render bajo demanda (solo filas sucias). El render nunca bloquea la lectura ni la escritura.

## Estructura del repo
```
crates/{tty-vt,tty-pty,tty-config,tty-core,tty-render,tty-ipc,tty-app,tty-cli}
integrations/{connector,desktop,mcp}
assets/  benches/  tests/  specs/  docs/
```

## Fases (cada una termina en algo comprobable)
| Fase | Versión | Contenido | Puerta de salida | Estimación* |
|---|---|---|---|---|
| 0 Pruebas técnicas | sin release | dos motores VT, render de rejilla, PTY | decisión VT escrita con cifras; RNF ajustados | 1–2 sem |
| 1 Núcleo macOS | v0.1 | una ventana, shell, color, Unicode, selección, scroll, config básica, icono | P1 en macOS y RNF medidos | 3–5 sem |
| 2 Completa y multiplataforma | v0.2–v0.4 | pestañas, divisiones, paleta, búsqueda, temas, shell integration, Linux y Windows | P1+P2 en 3 sistemas | 6–10 sem |
| 3 Sesiones | v0.5–v0.6 | `inexottyd`, reconectar, CLI, perfiles SSH | cerrar la ventana no mata procesos | 3–5 sem |
| 4 Ecosistema | v0.7–v0.8 | protocolo, permisos, MCP, adaptadores iNexo e inexo | P4 de extremo a extremo; pruebas de denegación | 3–5 sem |
| 5 Pulido | v0.9–v1.0 | extensiones WASM, imágenes, accesibilidad, instaladores, actualizaciones firmadas | listas de seguridad y lanzamiento de las normas | 5–8 sem |

\* Orientativa para una persona con agentes de IA a tiempo parcial; no es un compromiso. Recalcular tras la fase 0.

La versión salta a `v1.0` después de `v0.9`, según las normas.

## Trabajos fuera de este repo
1. Mover los fuentes de iNexo e inexo a `Documents/Desarrollo/` y dar a inexo un repo privado.
2. inexo multiplataforma: sustituir `osascript` y las rutas de macOS.
3. iNexo en Windows/Linux, opcionalmente sobre `tty-pty`.

## Requisitos para empezar
- `brew install zig` (0.17.x) y `rustup update`.
- Windows: máquina x86_64 real o CI; la VM ARM de Parallels no cubre la plataforma probada por libghostty-vt.
- Linux: VM ARM64 existente y CI x86_64.
- Revisar y aprobar spec, plan y tareas.

## Pruebas
Unitarias por crate · reproducción de flujos VT grabados y fuzzing del parser y del IPC · matriz TUI manual por plataforma · bancos (`hyperfine`, volcado grande, latencia instrumentada) · seguridad: acceso sin permiso, token revocado, escape malicioso, pegado multilínea, OSC 52.

## Comprobación contra la constitución
Los seis principios tienen fase y prueba asignadas. Sin excepciones.
