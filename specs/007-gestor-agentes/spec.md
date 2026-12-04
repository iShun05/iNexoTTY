# Feature Specification: Centro de mando de agentes

**Feature Branch**: `main` (sin rama propia)

**Created**: 2026-12-04

**Status**: Draft — pendiente de revisión

**Input**: elementos 1, 2, 6, 7 y 9 de [mejoras.md](mejoras.md). Plataforma de esta entrega: macOS.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Saber con certeza qué hace cada agente (Priority: P1)

Cada sesión de agente muestra su estado real: trabajando, pide permiso, pregunta, terminado o error. Si el agente no puede informar de ello, el estado aparece marcado como estimado.

**Why this priority**: el resto del centro depende de que el estado sea fiable.

**Independent Test**: con la barra actual, provocar en un agente cada situación y comparar lo mostrado.

**Acceptance Scenarios**:

1. **Given** un agente compatible con los avisos activados, **When** pide permiso, **Then** su sesión muestra «Pide permiso» y qué quiere hacer.
2. **Given** un agente que piensa en silencio, **When** pasa más de un minuto sin salida, **Then** sigue «Trabajando».
3. **Given** un agente sin avisos disponibles o no activados, **Then** su estado lleva la marca «estimado».
4. **Given** que el usuario activa los avisos de un agente, **Then** antes ve qué se va a cambiar y dónde, y puede rechazarlo.
5. **Given** que ya tiene avisos o ganchos propios configurados, **When** activa o desactiva los de la app, **Then** los suyos siguen intactos.

### User Story 2 - Bandeja «Te necesitan» (Priority: P2)

Una lista reúne las sesiones que esperan algo del usuario y un atajo salta a la siguiente.

**Why this priority**: elimina revisar pestaña por pestaña.

**Independent Test**: con tres sesiones, dos esperando, recorrerlas solo desde la bandeja.

**Acceptance Scenarios**:

1. **Given** dos sesiones esperando, **Then** la bandeja muestra ambas, primero permisos y preguntas y, dentro de cada grupo, la que más lleva esperando.
2. **Given** la bandeja abierta, **When** se elige una entrada, **Then** el foco va a ese panel.
3. **Given** que el usuario responde en el panel, **Then** la entrada desaparece.
4. **Given** ninguna pendiente, **Then** el atajo no cambia el foco y la bandeja lo dice.

### User Story 3 - Avisos de macOS (Priority: P3)

Cuando una sesión que no se está mirando necesita al usuario o termina, llega una notificación con agente, proyecto y motivo.

**Why this priority**: avisa sin tener la app delante.

**Independent Test**: dejar un agente trabajando, cambiar de app y esperar.

**Acceptance Scenarios**:

1. **Given** la app en segundo plano, **When** un agente pide permiso, **Then** aparece un aviso y al pulsarlo se abre ese panel.
2. **Given** el panel visible y enfocado, **Then** no hay aviso.
3. **Given** los avisos denegados en macOS, **Then** la app sigue marcando pestaña y Dock y explica cómo activarlos.

### User Story 4 - Panel de todas las sesiones (Priority: P4)

Una vista a pantalla completa de la ventana con una fila o tarjeta por sesión: agente, proyecto, estado, tiempo en ese estado, última petición resumida y tokens.

**Why this priority**: visión de conjunto; útil cuando hay varias sesiones.

**Independent Test**: abrir cuatro sesiones y obtener esos datos sin entrar en ninguna.

**Acceptance Scenarios**:

1. **Given** varias sesiones, **When** se abre el panel, **Then** se ven todas con sus datos y se actualizan solas.
2. **Given** un dato que el agente no ofrece, **Then** se muestra «sin datos», nunca una cifra inventada.
3. **Given** el panel abierto, **When** se elige una sesión, **Then** se va a ella.

### Edge Cases

- El agente se cierra o falla sin avisar: la sesión pasa a shell o «Error», sin quedarse «Trabajando».
- Un programa cualquiera imprime un texto que imita un aviso: no cambia el estado ni crea entradas.
- Varios agentes del mismo tipo en la misma carpeta: cada aviso llega solo a su panel.
- Un agente se actualiza y cambia sus avisos: vuelve a «estimado» e informa.
- Agente lanzado escribiendo su orden, no desde la app: se detecta igual; sin avisos, «estimado».
- Muchos avisos seguidos de una sesión: se agrupan en uno.
- La app se cierra: no quedan cambios que hagan fallar al agente en otra terminal.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Los seis agentes actuales MUST presentarse con los mismos conceptos (estado, fuente del estado, proyecto, tiempo, modelo y tokens), admitiendo «sin datos».
- **FR-002**: Los estados MUST ser: trabajando, pide permiso, pregunta, terminado, error y esperando (estimado).
- **FR-003**: Cada estado MUST indicar si es confirmado por el agente o estimado.
- **FR-004**: La activación de avisos MUST ser opcional, por agente, apagada por defecto, explicada antes y reversible.
- **FR-005**: Activar o desactivar MUST NOT alterar la configuración previa del usuario; cuando el agente lo permita, el cambio MUST limitarse a las sesiones abiertas desde la app.
- **FR-006**: Los avisos MUST aceptarse solo de la sesión que los origina y desde este equipo.
- **FR-007**: El contenido de un aviso MUST tratarse como texto no confiable y MUST NOT ejecutar ni escribir nada en una sesión.
- **FR-008**: La bandeja MUST listar las sesiones pendientes, ordenadas, con salto por clic y por atajo.
- **FR-009**: El usuario MUST responder en el propio panel; aprobar desde la bandeja queda fuera de alcance.
- **FR-010**: Las notificaciones MUST incluir agente, proyecto y motivo, abrir el panel al pulsarlas y poder desactivarse. MUST NOT incluir contenido de la conversación ni de órdenes.
- **FR-011**: El panel MUST mostrar todas las sesiones de la app y permitir filtrar por estado y proyecto.
- **FR-012**: Los textos de peticiones y acciones MUST mostrarse solo en la app y MUST NOT guardarse en disco.
- **FR-013**: Sin ningún agente o aviso activado, la terminal MUST funcionar como hasta ahora.

### Key Entities

- **Sesión de agente**: panel, agente, proyecto, estado, fuente del estado, desde cuándo, modelo, tokens.
- **Pendiente**: sesión, motivo, resumen de la acción, hora.
- **Activación de avisos**: agente, activada o no, qué cambió.

## Success Criteria *(mandatory)*

- **SC-001**: Con avisos activados, un cambio de estado se ve en menos de 2 segundos.
- **SC-002**: En una prueba de 20 situaciones por agente compatible, el estado confirmado es correcto en las 20.
- **SC-003**: Desde cualquier panel, llegar a la sesión que espera requiere una sola acción.
- **SC-004**: Con ocho sesiones, el usuario identifica cuáles le esperan en menos de 5 segundos.
- **SC-005**: Tras desactivar los avisos, la configuración de cada agente es idéntica a la anterior.
- **SC-006**: El arranque y la CPU en reposo no empeoran más de un 5 % respecto a la v0.21.

## Assumptions

- Solo sesiones abiertas dentro de iNexoTTY; las externas y su persistencia son los elementos 4 y 5.
- Estado confirmado como mínimo para Claude Code, Codex y los chats de Ollama. Gemini y agy, si la planificación verifica que lo permiten; opencode no está instalado y queda estimado.
- Verificado el 2026-12-04 solo en ayudas y documentación: Claude Code tiene ganchos de petición de permiso e inicio de sesión; Codex tiene `hooks` activos y este equipo **ya tiene** `notify` y ganchos propios, que no se pueden pisar.
- Linux y Windows no están publicados.
- Respeta la constitución: terminal primero, IA opcional, nada se ejecuta sin confirmación, sin telemetría.
