# iNexoTTY como centro de todos los agentes de IA — propuesta

**Estado:** propuesta sin aprobar · 2026-12-04 · base: v0.21

Tamaño: P (pequeña), M (media), G (grande). ★ = lo que más cambia el uso diario.

## Punto de partida (comprobado)
- Detecta 6 agentes por el programa en primer plano; el estado se **estima** por actividad y campana.
- La barra solo ve los paneles de esta app. Cerrar la app cierra las sesiones.
- Consumo: tokens de Claude Code y Codex (y chats locales); cuota solo de Codex.
- Los chats de Ollama son los únicos con ajustes propios.
- Instalados: Claude Code 2.1.333, Codex 0.171.0-alpha, Gemini 0.72.0, agy 1.5.21, Ollama 0.40.19. opencode no está.

## Qué ofrecen los propios agentes (visto en su ayuda, sin probar la integración)
- Claude Code: `agents --json`, `--bg`, `--resume`, `--fork-session`, `--worktree`, `--session-id`, `stream-json`, ganchos.
- Codex: `app-server` (experimental), `queue`, `resume`, `fork`, `apply`, `exec`.
- Gemini: `--acp`, `hooks`, `--resume`, `--list-sessions`, `--worktree`, `stream-json`.
- agy: `--conversation`, `--continue`, `stream-json`, `--remote-control`.

## A. Base (sin esto lo demás se queda en estimaciones)
1. ★ Adaptador por agente: una sola interfaz (estado, sesión, modelo, tokens, permisos, reanudar). G
2. ★ Estado real mediante ganchos/protocolos, activables con permiso: trabajando, pide permiso, pregunta, terminado, error. M
3. Registro de agentes configurable: añadir cualquier CLI (Aider, Goose, Copilot CLI…) en TOML. M
4. ★ Sesiones que sobreviven al cerrar la app (proceso en segundo plano propio). G
5. Detectar y listar sesiones abiertas fuera de la app. M

## B. Centro de mando
6. ★ Panel de inicio con todas las sesiones: estado, proyecto, tarea, tiempo, tokens. M
7. ★ Bandeja «Te necesitan»: permisos y preguntas en cola, atajo para saltar a la siguiente. M
8. Aprobar o denegar desde la bandeja viendo la acción completa. G
9. Notificaciones de macOS con agente, proyecto y motivo; clic para ir. P
10. Icono en la barra de menús con recuento y estado. M
11. Vista en mosaico de varios agentes a la vez; ampliar uno. M
12. ⌘K universal: saltar a sesión, proyecto, conversación o acción. M
13. Fijar, agrupar, reordenar, renombrar y cerrar en lote. P

## C. Lanzar y organizar el trabajo
14. ★ Diálogo «Nueva tarea»: proyecto, agente, modelo, esfuerzo, permisos y encargo. M
15. ★ Worktree por agente con un clic (respetando la norma de copia única: temporal y retirado al integrar). M
16. Proyectos: carpetas fijadas con su agente, paneles y órdenes de arranque. M
17. Plantillas de encargos (revisar, probar, publicar). P
18. Cola de tareas por agente: enviar la siguiente al terminar, con confirmación. M
19. Tablero Pendiente / En marcha / Por revisar / Hecho. G
20. Tareas programadas, apagadas por defecto y con aviso de coste. M

## D. Conversaciones y memoria
21. ★ Historial unificado de todas las conversaciones, con buscador. G
22. ★ Reanudar o bifurcar cualquiera desde el historial. M
23. ★ Traspaso entre agentes: «continúa esto en Codex» con resumen y archivos (ampliar «Extraer contexto»). M
24. Compositor de mensajes cómodo: varias líneas, adjuntos, imágenes, `@archivo`. M
25. Dictado por voz (reconocimiento local). M
26. Resumen automático de cada sesión (con modelo local). M
27. Exportar a Obsidian el registro de la sesión. P
28. Biblioteca de fragmentos y contexto reutilizable. P

## E. Varios agentes a la vez
29. Enviar el mismo encargo a varios y comparar resultados. M
30. ★ Un agente implementa y otro revisa. M
31. Cadenas: planificar → programar → probar → revisar, con aprobación entre pasos. G
32. Integrar iRelevo: ver, aprobar y seguir dossiers desde la app. G
33. Servidor MCP propio (`inexotty mcp`) para que un agente proponga órdenes o abra paneles (ya previsto en el contrato). G
34. Aviso de choque: dos agentes tocando el mismo archivo. M

## F. Revisar lo que hacen
35. ★ Panel de cambios por sesión con diff. G
36. Aceptar o descartar por archivo o bloque; deshacer hasta un punto de control. G
37. Cronología de la sesión: órdenes, archivos, herramientas y errores. M
38. Lanzar pruebas del proyecto y ver el resultado junto al agente. M
39. Estado de git, PR y CI por sesión. M
40. Vista previa web y de archivos al lado. G

## G. Configuración unificada
41. ★ Un solo lugar para servidores MCP, activables por agente. G
42. Skills y plugins: ver cuáles tiene cada agente y compartirlos (apoyándose en iClaudeKit). G
43. Instrucciones globales y de proyecto: ver qué carga cada uno y detectar diferencias. M
44. Permisos por agente y por proyecto, con perfiles (solo lectura, normal, libre). M
45. Cambiar modelo y esfuerzo desde la barra. M
46. Diagnóstico: instalado, versión, sesión iniciada, MCP caídos, actualizaciones. M

## H. Consumo y límites
47. ★ Cuotas de todos los que las expongan, con hora de reinicio. M (fuente por verificar)
48. Tokens de Gemini, agy y opencode si se pueden leer. M
49. Consumo por proyecto, sesión y tarea. M
50. Avisos de límite y topes por tarea. P
51. Sugerir agente según cuota disponible. M
52. Coste estimado orientativo para API, marcado como estimación. P

## I. Modelos locales
53. Gestor de modelos: descargar, borrar, tamaño, memoria. M
54. Contexto elegible por chat, con indicador de cuánto queda. P
55. Compactar la conversación al acercarse al límite. M
56. Streaming del texto y cancelar con Ctrl-C. M
57. Guardar y reanudar chats locales. P
58. Otros motores locales (LM Studio, llama.cpp, MLX). M
59. Modelo local como ayudante: títulos, resúmenes, explicar errores. M

## J. Seguridad y confianza
60. ★ Registro de auditoría de acciones aprobadas. M
61. Reglas que bloquean órdenes peligrosas (donde el agente permita ganchos). M
62. Aviso de secretos al pegar o extraer contexto. M
63. Aprobación automática de Ollama apagada por defecto tras leer webs. P
64. Aislamiento opcional por sesión. G

## K. Acabado y terminal
65. Ajustes gráficos y asistente de primer arranque. M
66. Varias ventanas, atajos configurables, ampliar panel. M
67. Bloques de orden: copiar salida, estado y duración. M
68. Enlaces OSC 8, imágenes, ligaduras; bash y fish. M
69. Aviso de actualización, notarización (de pago), VoiceOver. M
70. Control desde el iPhone en la red local; después Linux y Windows. G

## Orden propuesto
1. **El centro:** 1, 2, 6, 7, 9.
2. **Memoria:** 21, 22, 23, 14.
3. **Revisión:** 15, 35, 30.
4. **Unificación:** 41, 43, 46, 47.
5. **Resto**, según uso.

## Antes de especificar
- La constitución (III) exige confirmación visible para que la IA ejecute o escriba: 8, 18, 31 y 33 deben respetarla.
- «Chat de IA dentro de la terminal» figura fuera de alcance en la spec 001 y ya se cambió con Ollama; conviene redefinir el alcance: la app pasa a ser centro de agentes.
- No usar credenciales de los agentes para consultar cuotas sin permiso.
