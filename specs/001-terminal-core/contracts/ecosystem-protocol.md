# Contrato: protocolo iNexo v0 (borrador)

## Transporte
JSON-RPC 2.0, un mensaje por línea. Unix: socket en el directorio de ejecución del usuario, permisos `0600`. Windows: tubería con nombre limitada al usuario actual. Sin TCP.

## Saludo
`hello {client, version, protocol: 0}` → `{server, protocol, capabilities[]}`. Versión incompatible: error y cierre.

## Permisos
Cada cliente se empareja una vez con confirmación en la terminal y recibe un token revocable guardado en el llavero del sistema. Los permisos de sesión caducan al cerrarla.

| Permiso | Permite | Confirmación |
|---|---|---|
| `session.meta` | listar, directorio, estado, código de salida | al emparejar |
| `session.open` | crear pestaña o panel con cwd | al emparejar |
| `session.read` | leer pantalla o salida de una sesión | por sesión |
| `session.propose` | dejar un comando propuesto | siempre: el usuario pulsa Intro |
| `run.report` | publicar avance de un dossier | al emparejar |

No existe un método que ejecute texto sin intervención del usuario. Un token no protege frente a malware que ya corre con tu usuario; se documenta así.

## Métodos
`session.list` · `session.open {cwd, title, argv?}` (con `argv`, confirmación) · `session.read {id, range}` · `session.propose {id, text, reason}` · `run.upsert {runId, title, tasks[{id, provider, model, state, dependsOn}]}` · `run.log {runId, taskId, text}`

## Eventos
`session.exited` · `command.started` · `command.finished {code, durationMs}` · `permission.revoked`

## Reglas de datos
Texto propuesto: se rechazan caracteres de control (incluido salto de línea) y se muestra completo. Lectura: tope de tamaño, aviso visible y filtrado de patrones de secretos (ayuda, no garantía). `run.log` se dibuja como texto sin interpretar secuencias de escape.

## Adaptadores
- **Conector inexo:** cliente Python que traduce el estado de `server.py progress ID` a `run.upsert`. La aprobación de dossiers sigue siendo la de inexo.
- **iNexo:** «Abrir en iNexoTTY» (`session.open`) y «Enviar al terminal» (`session.propose`).
- **Agentes (MCP):** `inexotty mcp` expone estos métodos con los mismos permisos.
