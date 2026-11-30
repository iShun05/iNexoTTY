# 004 · Uso diario, agentes y acabado en macOS

Aprobado el 2026-11-30 («haz todo menos Windows y Linux hasta que la terminal esté perfecta aquí»).

## Alcance y versiones
| Versión | Entrega | Se acepta cuando |
|---|---|---|
| v0.10 | **Uso diario y avisos.** ⌘+clic en enlaces y rutas; arrastrar archivos; paneles redimensionables; indicador de desplazamiento; renombrar y reordenar pestañas; restaurar la sesión; campana y notificaciones (OSC 9 y 777) como «necesita atención», sin robar el foco | cada función tiene prueba de su lógica; un aviso marca el panel hasta que se mira |
| v0.11 | **Estado de agentes.** Usar las señales propias de cada agente donde las documente | solo señales verificadas; sin ellas se mantiene la estimación |
| v0.12 | **Uso.** Panel con consumos leídos solo de registros locales de Claude Code y Codex (fechas, modelos y contadores) | nunca se lee ni muestra el contenido de las conversaciones |
| v0.13 | **Ecosistema.** Estado de los dossiers de iRelevo en la barra lateral y apertura de proyectos desde iNexo | solo lectura de iRelevo; ninguna aprobación desde la terminal |
| v0.14 | **Acabado.** Terminal rápida con atajo global y fondo translúcido opcional | ambos desactivados por defecto |
| v0.15 | **Calidad.** Consumo en reposo medido, pruebas manuales y comparación con Ghostty | cifras con método reproducible |

Fuera: Windows y Linux; `inexottyd` y permisos (fase 4 de la 001).

## Reglas
- Un enlace solo abre `http`, `https` y `mailto`. Una carpeta se abre en el Finder; un archivo solo se muestra en él: la salida de un programa nunca ejecuta nada.
- Los archivos arrastrados se escriben escapados; los nombres con caracteres de control se rechazan.
- La sesión guardada contiene pestañas, divisiones, nombres y carpetas. Nunca órdenes, salida ni variables de entorno.
- Sin animaciones continuas nuevas; nada roba el foco.
