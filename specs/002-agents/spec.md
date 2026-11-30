# Especificación 002 — Panel de agentes y uso

**Estado:** aprobada el 2026-11-30; v0.6 entregada · **Fecha:** 2026-11-30 · **Plataforma:** macOS

## Origen
Petición del usuario: gestionar sus agentes de IA y su consumo desde la terminal. Diseño, código e iconos propios.

## Historias
- **A1 · Ver mis sesiones.** Barra lateral (⌘B) con cada panel agrupado por proyecto: agente, título, estado y tiempo; filtros Todas / Esperando / Trabajando; buscar; clic para ir.
- **A2 · Abrir agentes.** «Nueva sesión» lanza en una pestaña uno de los agentes instalados.
- **A3 · Saber cuándo me necesitan.** Marca en la pestaña y notificación de macOS cuando un agente espera y no lo estoy mirando.
- **A4 · Ver mi consumo.** Panel (⇧⌘U): tokens de entrada y salida, tareas, tiempo, por día, por hora y semana, por modelo y por agente; 7, 30, 90 días y todo.
- **A5 · Icono de agente** monoline en pestañas y barra.
- **A6 (opcional) · Datos del proyecto:** tecnología detectada y rama de Git junto al directorio.

## Requisitos
- Detección del agente por el programa en primer plano del panel (Claude Code, Codex, Antigravity, Gemini, opencode). Sin agente, la sesión se muestra como shell.
- Estado: por avisos del propio programa (BEL, OSC 9) y actividad de salida. Los ganchos de cada agente darían un estado fiable, pero modifican su configuración: solo con permiso.
- Consumo: leer en local los registros de cada agente. Solo fecha, modelo y contadores; **nunca** conversaciones. Nada sale del Mac. Caché incremental propia.
- Rendimiento: no empeorar RNF01–RNF04; la lectura de registros va en segundo plano y solo al abrir el panel.
- Un registro con formato desconocido se muestra como «sin datos», sin inventar cifras.

## Comprobado hoy
| Origen | Registros | Contadores |
|---|---|---|
| Claude Code `~/.claude/projects` | 137 archivos, 453 MB | entrada, salida, caché y modelo presentes |
| Codex `~/.codex/sessions` | 24 archivos, 195 MB | entrada, salida, caché y modelo presentes |
| Antigravity `~/.gemini/antigravity*` | archivos JSONL presentes | **sin verificar** |

## Entregas
| Versión | Contenido |
|---|---|
| v0.6 | A1, A2 y A5 (estado por actividad) |
| v0.7 | A3 y estado fiable (ganchos opcionales) |
| v0.9 | A4 con Claude Code y Codex; Antigravity si se verifica |
| después | A6 |

## Relación con el ecosistema
Prepara la fase 4: la barra lateral podrá mostrar los dossiers del conector inexo (`run.upsert`) y el panel de uso, sus cuotas.

## Fuera de alcance
Controlar o responder a agentes automáticamente, coste en dinero, narrador por voz y barra de cuota (corresponden a la línea de estado de cada agente).

## Preguntas abiertas
1. ¿Qué historias entran y en qué orden?
2. ¿Se permite leer los registros locales para A4?
- 2026-11-30: v0.8 se usó para el icono nuevo; A4 pasa a v0.9.
