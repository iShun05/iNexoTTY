# Historial de iNexoTTY

## v0.30 — 2026-12-06

**Afecta a macOS**

**Cambiado**
- **Los enlaces web preguntan antes de abrirse:** un clic normal sobre un enlace `http`, `https` o `mailto` muestra «¿Abrir … en el navegador?»; Intro o un segundo clic en el enlace lo abren y Esc (o cualquier otra tecla) cancela. ⌘ + clic sigue abriéndolo directamente. Seleccionar texto arrastrando no pregunta.
- **Botón del micrófono más visible:** 44 pt y aro fino que lo separa del fondo.

**Corregido**
- **«Los últimos vídeos de un canal» sin títulos:** `read_web` lee ahora el feed público de un canal de YouTube (`youtube.com/@canal`) y devuelve los 15 últimos vídeos con título, fecha y enlace. Antes solo se obtenía el enlace del canal.

**Archivos y pruebas**
- `crates/tty-app/src/window.rs`, `crates/tty-render/src/voice.rs`, `crates/tty-assistant/src/lib.rs`. Pruebas y clippy sin fallos; prueba nueva del feed y prueba real contra un canal de YouTube. La pregunta del enlace no se ha probado a mano en la ventana.

## v0.29 — 2026-12-06

**Afecta a macOS**

**Añadido**
- **Botón de micrófono para hablar con una IA.** En la esquina inferior derecha del contenido, redondeado, se asoma solo cuando el panel con foco es una conversación con Claude Code, Codex, Gemini, Antigravity, opencode u Ollama (y se esconde en una terminal normal). Un clic empieza a escuchar, la píldora se ensancha con lo que vas diciendo y el aro sigue el volumen de tu voz; otro clic (o ⇧⌘M) termina y escribe el texto en el panel de la IA como un pegado y **sin pulsar Intro**, para que lo revises. Esc cancela.
- **Permisos resueltos de antemano:** textos de uso del micrófono y del reconocimiento de voz en `Info.plist`, derecho `com.apple.security.device.audio-input` en la firma, y petición ordenada de ambos permisos al primer uso. Si alguno está denegado, el aviso lo dice y un clic en el micrófono abre el panel de Ajustes correspondiente.
- **Reconocimiento en tu Mac** siempre que el idioma lo permite; si no, usa los servidores de Apple y la app lo avisa. El audio no se guarda.
- Ajustes TOML `voice = true` y `voice_language = "es-ES"`; acción «Dictar con el micrófono a la IA del panel» en la paleta.

**Notas**
- Solo macOS. En otros sistemas el dictado avisa de que no está disponible.
- Con «reducir movimiento» el botón aparece sin deslizarse y el aro no late.
- Con un binario suelto (sin `iNexoTTY.app`) el dictado se desactiva con un aviso, porque macOS cierra una app sin textos de permiso al pedirlos.

**Archivos y pruebas**
- `crates/tty-app/src/{voice,voice_stub,window,main}.rs`, `crates/tty-render/src/{voice,lib}.rs`, `crates/tty-core/src/palette.rs`, `crates/tty-config/src/lib.rs`, `packaging/{Info.plist,inexotty.entitlements}`, `scripts/bundle-macos.sh`, `specs/009-dictado-por-voz/`. Pruebas y clippy sin fallos (geometría, recorte del texto, dibujo del botón en cinco estados, configuración, paleta). Los permisos reales y el reconocimiento de voz requieren tu clic y tu voz: no se han podido probar de forma automática.

## v0.28 — 2026-12-06

**Afecta a macOS**

**Cambiado**
- **«Buscar en internet» usa tu SearXNG local** si está configurado (el `SEARXNG_URL` de `mcp.json` o `INEXOTTY_SEARXNG`), sin depender del plugin. Antes solo consultaba Wikipedia y las respuestas instantáneas de DuckDuckGo, que no tienen datos del momento (tiempo, últimos vídeos). Solo se aceptan direcciones locales (`127.0.0.1` o `localhost`).
- La descripción de la herramienta pide al modelo leer con `read_web` el enlace adecuado cuando busca datos del momento, en lugar de contestar que no hay información.

**Corregido**
- **Búsquedas que fallaban siempre** («SearXNG server Error (404)» y «Sin resultados»): ahora, si SearXNG no responde, el error dice dónde lo buscó y cómo arrancarlo (`docker start searxng`), y se recurre a Wikipedia con un aviso.
- **README:** SearXNG pasa al puerto 8889; en el 8888 chocaba con otros contenedores (un Apache respondía 404 y SearXNG no arrancaba).

**Archivos y pruebas**
- `crates/tty-assistant/src/lib.rs`, `README.md`. Pruebas de `tty-assistant` y clippy sin fallos; prueba nueva con respuestas de SearXNG simuladas y prueba real contra SearXNG (temperaturas de Valencia y vídeos de un canal). Probado también con SearXNG caído. Sin probar a mano en la ventana.

## v0.27 — 2026-12-04

**Afecta a macOS**

**Añadido**
- **Enviar a un agente** (⇧⌘E y paleta): pega en el panel de un agente la selección, o la salida de la última orden, como bloque de código y sin pulsar Intro, para que añadas tu pregunta. Elige el agente que espera o, si no, el que lleva más tiempo quieto.
- **Hipervínculos OSC 8:** ⌘ + clic abre los enlaces que marcan los programas (Claude Code, `ls --hyperlink`, gcc…), aunque el texto visible no sea la dirección. Solo `http`, `https`, `mailto` y rutas locales que existen.

**Rendimiento**
- Sin pérdida: volcado de 200 MB a 364 MB/s y arranque de 168 ms, con el equipo cargado (carga 10).

**Archivos y pruebas**
- `crates/tty-vt/src/lib.rs`, `crates/tty-vt-ghostty/src/lib.rs`, `crates/tty-core/src/{links,session,palette}.rs`, `crates/tty-app/src/window.rs`. Pruebas y clippy sin fallos, incluido un enlace OSC 8 real en un PTY. Sin probar a mano en la ventana.

## v0.26 — 2026-12-04

**Afecta a macOS**

**Añadido**
- **Fragmentos de órdenes con variables** en la paleta: nmap (servicios y todos los puertos), escucha con nc, servidor HTTP, cabeceras y ping. Usan `$IP`, `$LHOST` y `$PUERTO`, y se escriben en el panel sin pulsar Intro. El nombre muestra ya la IP a la que se aplican.
- **Fijar `$IP` y `$LHOST`** desde la paleta con la selección o el portapapeles; solo se aceptan valores sin espacios ni símbolos de shell.
- **Configuración:** `[vars]` y `[[snippets]]` (nombre y texto) para tus propios fragmentos.
- **La barra muestra el objetivo** (`IP` y `LHOST`) cuando lo has fijado.

**Rendimiento**
- Sin cambios: arranque 163 ms y volcado de 200 MB a 339 MB/s, medidos con el equipo muy cargado (carga 12).

**Archivos y pruebas**
- `crates/tty-core/src/{snippets,palette}.rs`, `crates/tty-config/src/lib.rs`, `crates/tty-app/src/window.rs`. Pruebas y clippy sin fallos. Sin probar a mano en la ventana.

## v0.25 — 2026-12-04

**Afecta a macOS**

**Añadido**
- **Copiar la salida de la última orden** (⇧⌘O): sin el prompt ni la orden, también con prompts de varias líneas. Necesita la integración de zsh.
- **Codificar y decodificar** en la paleta: Base64 (también la variante para URL), URL y hexadecimal (admite `0x` y `\x`), y SHA-256. Usa la selección o, si no hay, el portapapeles; el resultado se copia.

- **⌘ + clic copia IP, hashes, CVE y MAC** que aparezcan en la salida (con subrayado al pasar el puntero, como los enlaces).

**Rendimiento**
- Sin agentes abiertos no se leen los registros de Claude Code y Codex cada 3 s, y el consumo se muestrea cada 20 s en lugar de 5 cuando nadie lo mira.
- Medido con el equipo cargado (carga 6–10): arranque 161 ms, volcado de 200 MB a 345 MB/s, reposo 0,22 % de CPU con un panel y 0,47 % con barra y dos paneles. El perfil en reposo solo muestra esperas.

**Archivos y pruebas**
- `crates/tty-core/src/{transform,links,session,palette}.rs`, `crates/tty-app/src/window.rs`. Pruebas y clippy sin fallos, incluida la salida de la última orden con un PTY real. Sin probar a mano en la ventana.

## v0.24 — 2026-12-04

**Afecta a macOS**

**Añadido**
- **Escribir en todos los paneles a la vez** (⇧⌘I y paleta): lo que tecleas o pegas llega a todos los paneles visibles de la pestaña, con un aviso permanente mientras está activo. Útil en laboratorios con varias máquinas.
- **Grabar un panel** (⇧⌘R y paleta) en un archivo de texto de Descargas, sin colores ni códigos de control, con título, carpeta y hora. Sirve para apuntes y evidencias de prácticas.

**Cambiado**
- **Barra lateral más despejada al abrir:** el medidor de tokens, el consumo global y los filtros solo aparecen cuando hay algún agente abierto; el buscador, con más de cinco sesiones; los dossiers de iRelevo en pausa ya no se listan; y los botones ⋯, ⧉ y × de cada sesión salen al pasar el puntero.

**Límites conocidos**
- La difusión y la grabación tienen pruebas con un PTY real; la barra nueva no se ha revisado a mano en la ventana.

**Archivos y pruebas**
- `crates/tty-core/src/{record,session,palette}.rs`, `crates/tty-app/src/window.rs`, `specs/008-nivel-pro/plan.md`. Pruebas y clippy sin fallos.

## v0.23 — 2026-12-04

**Afecta a macOS**

**Añadido**
- **Aviso al terminar una orden larga** (10 s o más) en un panel que no estás mirando, con lo que tardó. Necesita la integración de zsh.
- **Reabrir lo último cerrado** (⇧⌘T): abre su carpeta en una pestaña nueva.
- **Carpeta del panel** en la paleta: mostrar en Finder y copiar la ruta.

**Mejorado**
- **Ampliar un panel** hace una transición y recuerda cómo volver.

**Límites conocidos**
- Las funciones nuevas tienen pruebas automáticas o de compilación, pero no se han probado a mano en la ventana.

**Archivos y pruebas**
- `crates/tty-core/src/{signals,session,palette}.rs`, `crates/tty-app/src/window.rs`. Pruebas y clippy sin fallos, incluida una orden real de más de 10 s en un PTY.

## v0.22 — 2026-12-04

**Añadido**
- **Ir a la sesión que te necesita** (⇧⌘A y paleta): salta primero a las que pidieron atención y después a los agentes quietos, la que más lleva esperando primero.
- **Cuánto contexto queda:** el resumen de cada respuesta del chat local indica el porcentaje ocupado y avisa a partir del 85 %.
- **Ampliar un panel** (⇧⌘⏎ y paleta) para que ocupe la pestaña, y volver al reparto.
- **`/nuevo`** en el chat local: empieza de cero sin cerrar la sesión.

**Mejorado**
- **Las conversaciones largas aguantan más:** los resultados de herramientas de turnos anteriores quedan resumidos.

**Corregido**
- **Una página web podía llenar todo el contexto** del modelo local, que olvidaba las instrucciones y la pregunta: llegaba el HTML crudo, hasta 32.000 caracteres. Ahora llega solo el texto, recortado según el contexto.
- **Una página movida llegaba vacía** al modelo; ahora se le dice adónde redirige para que la pida.
- **Algunas webs públicas se rechazaban** como si fueran locales (todo `192.0.x.x`, por ejemplo `iana.org`).
- **Las páginas que no están en UTF-8** fallaban enteras.

**Límites conocidos**
- ⇧⌘A, ⇧⌘⏎ y `/nuevo` tienen pruebas automáticas, pero no se han probado a mano en la ventana.

**Archivos y pruebas**
- `crates/tty-core/src/{agents,layout,palette}.rs`, `crates/tty-assistant/src/lib.rs`, `crates/tty-app/src/window.rs`. Pruebas y clippy sin fallos, lectura de una web real, 26 comprobaciones con Ollama simulado y acciones con un modelo real.

## v0.21 — 2026-12-04

**Afecta a macOS**

**Mejorado**
- **Más memoria de conversación en los modelos locales:** el chat pide a Ollama 8192 tokens de contexto en lugar de los 4096 por defecto (o el máximo del modelo, si es menor). Las instrucciones y herramientas ocupan unos 2000–2500.

**Límites conocidos**
- Con `qwen3:4b-agente` en un Mac de 16 GB, la memoria del modelo pasa de 2,96 a 3,55 GiB. 16384 se descartó porque subía a 4,71 GiB.
- Una conversación larga puede superar igualmente el contexto.

**Archivos y pruebas**
- `crates/tty-assistant/src/lib.rs`. Pruebas y clippy sin fallos, 26 comprobaciones con Ollama simulado y modelo real (`/api/ps` informa 8192).

## v0.20 — 2026-12-04

**Afecta a macOS**

- **Ollama, con los demás agentes.** Aparece en «Nueva sesión» y en la paleta con la letra O. Abre una terminal de chat; si hay más de un modelo instalado, pregunta cuál usar (`/modelo` lo cambia en cualquier momento). OpenCode pasa a la letra D.
- **Ajustes de cada terminal de chat:** internet, manipulación del equipo y plugins (servidores MCP), cada uno encendido o apagado, y cambio de modelo. Se cambian con el botón ⋯ de la sesión en la barra o escribiendo `/internet`, `/equipo` y `/plugins`; se aplican al siguiente mensaje.
- **Búsqueda en internet** (`search_web`): consulta Wikipedia y las respuestas instantáneas de DuckDuckGo por direcciones fijas HTTPS.
- **Plugins MCP** (stdio, protocolo 2025-11-25) desde `~/.config/inexotty/mcp.json`, con el formato `mcpServers` habitual. Los tres ajustes empiezan activos; los servidores arrancan solo si hay alguno configurado, y cada llamada muestra el servidor.
- **Extraer contexto:** botón ⧉ en cada sesión de la barra (y en su menú ⋯ y en la paleta) que copia y guarda en Descargas un Markdown con todo lo hablado y los resultados de las herramientas; en cualquier terminal incluye todo su historial.
- **Borrar de forma segura:** nueva herramienta `trash_file` que mueve un archivo a la Papelera (recuperable; solo archivos, sin seguir enlaces). Antes el modelo decía haber borrado archivos sin tener cómo.
- **Instrucciones al modelo:** buscar en internet antes de decir que no puede, contar como hecho solo lo que una herramienta confirme, no sobrescribir y usar la Papelera para borrar. «Ya existe un archivo» sustituye al error `File exists (os error 17)`.
- **Sin códigos a cada rato:** las acciones de las herramientas activas se aprueban solas y se muestran (`✓ Aprobado automáticamente`). «Aprobar las acciones automáticamente» en el menú ⋯, o `/permisos preguntar` y `/permisos auto`, lo cambian por terminal. Los límites de seguridad no cambian (no sobrescribe, HTTPS públicas, apps permitidas).
- **Lo que crea el modelo va a Descargas** salvo que se pida otra ubicación; con ruta absoluta o `~/…` puede usar cualquier carpeta personal no oculta ni Library, creando las que falten.
- **Medidor de tokens en vivo:** en el chat (streaming de Ollama) se ven tokens, tok/s y RAM mientras responde, y un resumen con la velocidad real de generación. En la barra, siempre a la vista, **Tokens en vivo** con curva y reparto entre Claude Code, Codex y chats locales, más la memoria de Ollama.
- **Chat más visual y con los pasos a la vista:** muestra qué hace el modelo (pensando, herramienta propuesta, permiso en recuadro, resultado con su tiempo), con rueda de espera, Markdown con formato (negritas, listas, enlaces, código) ajustado al ancho de la terminal y un resumen por respuesta (tiempo, tokens y herramientas).
- **Barra lateral:** cada sesión tiene ⋯ (ajustes, renombrar, consumo, cerrar) y × para cerrarla. «Liberar RAM de Ollama» es una sola fila y solo aparece con modelos cargados. Se retira la lista de modelos de la barra.
- **Consumo con gráficos y datos:** tarjetas con valor y curva reciente (CPU, memoria, modelos en RAM, tokens), barras de reparto de tokens por agente y de cuota, y debajo las filas exactas y el historial.

**Corregido**

- Con iconos de fuentes Nerd Font (fastfetch, starship…) las columnas quedaban desalineadas: cada icono se ancla ahora a su celda y el texto que sigue conserva su columna.

**Límites conocidos**

- La búsqueda integrada cubre Wikipedia y respuestas instantáneas; una búsqueda web completa se consigue con un plugin MCP de búsqueda.
- Probado contra un Ollama simulado con un servidor MCP real (26 comprobaciones) y con un modelo real (`qwen3:4b-agente`): respuesta, medidor en vivo, crear un archivo, moverlo a la Papelera y buscar en Wikipedia. La interfaz se revisó solo en parte: apertura, iconos alineados y arranque de la sesión de Ollama.
- Con un modelo cargado con 4096 tokens de contexto, las instrucciones y herramientas ocupan más de la mitad (unos 2000–2500), así que queda poco para la conversación.
- Los registros de Claude Code y Codex llegan al terminar cada respuesta, no palabra a palabra; Gemini, Antigravity y opencode no tienen cifras legibles todavía.
- Los ajustes independientes por terminal solo existen para los chats de Ollama; una shell normal ofrece renombrar, consumo y cierre.

**Archivos y pruebas**

- `crates/tty-assistant/src/{lib,mcp,settings,view}.rs`, `crates/tty-core/src/{agents,chrome,palette}.rs`, `crates/tty-render/src/{panels,ui,lib}.rs`, `crates/tty-app/src/{window,usage_view,main}.rs`. Pruebas nuevas de ajustes, cliente MCP, geometría, gráficos, menú y alineación de iconos.

## v0.19 — 2026-12-01

**Afecta a macOS**

- Barra lateral más compacta. El botón de uso acompaña a cada sesión y el botón de liberar RAM comparte la fila del modelo.
- Pestañas más cortas, con acento de selección que acompaña a la animación existente.
- Más margen interior en la terminal y valores destacados en el panel de consumo.

## v0.18 — 2026-12-01

**Afecta a macOS**

- La barra lateral abre chats con modelos locales de Ollama y ofrece un botón por modelo para liberarlo de memoria.
- Consumo global y por terminal, con historial local configurable de CPU, RAM residente y tokens disponibles. La memoria compartida de Ollama aparece una vez.
- Los modelos compatibles pueden proponer consultas a URLs HTTPS públicas, creación de archivos en la carpeta de la sesión y apertura de aplicaciones permitidas. Se solicita consentimiento para cada operación.
- La búsqueda atraviesa saltos visuales de línea y el cierre de un programa activo pide confirmación explícita.
- Modo de diagnóstico `INEXOTTY_INPUT_BENCH=1` para medir desde el envío de una tecla de prueba hasta presentar su eco. En Apple M4, con salida concurrente, 30 muestras dieron 33,29 ms de mediana y 50,56 ms de p99.

## v0.17 — 2026-12-01

**Rendimiento** (macOS)

- El arranque hasta el prompt baja de 186–190 ms a 151 ms (medianas de 30 arranques alternados con la v0.16, con el equipo cargado).
- Las fuentes se empiezan a cargar antes de preparar la aplicación y se dejan listas en ese hilo las que se ven al abrir.

**Límites conocidos**

- La meta de 150 ms queda a 1 ms en estas condiciones; lo que más pesa ya depende de macOS (arrancar la aplicación, crear la ventana y entregar el primer fotograma).

**Archivos y pruebas**

- `crates/tty-app/src/{main,window}.rs`, `crates/tty-render/src/lib.rs`. 90 pruebas en macOS.

## v0.16 — 2026-12-01

**Rendimiento** (macOS)

- Con salida continua la CPU baja alrededor de un 40 %: de 28,5 % a 17,2 % con unas 80 líneas por segundo, de 10,2 % a 6,0 % con unas 20 y de 30,7 % a 19,6 % con salida más rápida (porcentaje de un núcleo).
- El texto ya compuesto se reutiliza aunque se desplace; antes se componían de nuevo todas las filas en cada línea.
- Los espacios finales de cada fila ya no se componen.
- El caudal de volcado no cambia (312 frente a 308 MB/s en rondas alternadas).

**Archivos y pruebas**

- `crates/tty-render/src/lib.rs`, `crates/tty-render/tests/image.rs`. 90 pruebas en macOS; la nueva comprueba que una pantalla desplazada se ve idéntica, píxel a píxel, a una compuesta desde cero.

## v0.15 — 2026-12-01

**Rendimiento** (macOS)

- La salida masiva pasa de unos 205 a 323–336 MB/s. En volcados de 200 MB y 1 GB iguala o supera a Ghostty 1.4.0 en el equipo de prueba (110 %).
- El PTY se lee por tandas: tras cada lectura se insiste 10 µs antes de dormir y se entregan bloques de hasta 64 KiB, sin retenerlos más de 2 ms.
- Sin coste apreciable en reposo ni con salida a goteo (28,6 % frente a 29,1 % de CPU con unas 80 líneas por segundo).

**Cambiado**

- En Unix el descriptor del PTY es no bloqueante; la escritura espera si el programa no está leyendo.
- `scripts/medir.py`: alterna ambas terminales, hace 5 rondas, descarta una de calentamiento y admite `INEXOTTY_MB`.

**Límites conocidos**

- El código de lectura también se compila en Linux, donde no se ha probado.

**Archivos y pruebas**

- `crates/tty-pty/src/{lib,unix}.rs`, `crates/tty-pty/tests/pty.rs`. 89 pruebas en macOS (nuevas: salida completa y en orden, goteo sin retención y escritura grande).

## v0.14 — 2026-12-01

**Añadido**

- `scripts/medir.py`: mide arranque, CPU y memoria en reposo y volcado de texto, con comparación opcional con Ghostty.

**Resultados** (Apple M4, macOS)

- Arranque hasta el prompt: 193 ms. Reposo: 0,10 % de CPU con un panel y 0,53 % con la barra y dos paneles. Memoria: 75–83 MB.
- Volcado de 200 MB: 204 MB/s frente a 333 MB/s de Ghostty 1.4.0 (61 %).

**Límites conocidos**

- No se alcanza la meta de arranque (150 ms) ni el 70 % del caudal de Ghostty.
- Las pruebas a mano con ratón, avisos de agentes, atajo global, translucidez e IME siguen pendientes.

**Archivos y pruebas**

- `scripts/medir.py`, `specs/004-daily-use/results.md`. La app no cambia de comportamiento.

## v0.13 — 2026-11-30

**Añadido** (macOS)

- Atajo global opcional (`hotkey`) para mostrar u ocultar la app.
- Fondo translúcido opcional (`opacity`) con desenfoque (`blur`).

**Límites conocidos**

- El atajo trae la ventana normal; no es una ventana aparte que baje desde arriba.
- El atajo, el desenfoque y el aspecto translúcido en pantalla no se han probado a mano.

**Archivos y pruebas**

- `crates/tty-app/src/{hotkey,window}.rs`, `tty-render`, `tty-config`. 86 pruebas en macOS, con comprobación de opacidad por píxeles; arranque comprobado con las tres opciones activas.

## v0.12 — 2026-11-30

**Añadido** (macOS)

- Pestaña nueva en la carpeta que pide iNexo («Abrir en iNexoTTY», iNexo 0.7.21).
- Dossiers abiertos de iRelevo en la barra de sesiones, en solo lectura.

**Límites conocidos**

- La apertura desde iNexo no se ha probado a mano con las dos apps.

**Archivos y pruebas**

- `crates/tty-core/src/{ecosystem,agents,chrome}.rs`, `tty-render`, `tty-app`. 83 pruebas en macOS.

## v0.11 — 2026-11-30

**Añadido** (macOS)

- **Panel de uso** de Claude Code y Codex a partir de sus registros locales: tokens de 24 horas y 7 días, modelos y cuota de Codex.
- **Campana de Claude Code** en las sesiones abiertas desde iNexoTTY (`agent_bell`).

**Límites conocidos**

- El consumo es el que cada agente anota en este Mac; no incluye otros equipos ni la cuota de Claude. Antigravity y Gemini no aparecen.
- El estado «Trabajando / Esperando» sigue siendo una estimación.
- La campana de los agentes no se ha comprobado con una sesión real.

**Archivos y pruebas**

- `crates/tty-core/src/{usage,agents,palette}.rs`, `tty-app`. 81 pruebas en macOS; el panel se calculó sobre registros reales en 237 ms.

## v0.10 — 2026-11-30

**Añadido** (macOS)

- ⌘ + clic en direcciones y rutas; los archivos solo se muestran en el Finder.
- Arrastrar archivos escribe su ruta escapada.
- Separadores arrastrables, indicador de historial, renombrar y reordenar pestañas.
- Recuperación de pestañas, divisiones, nombres y carpetas (`restore_session`).
- Avisos de campana y notificaciones OSC 9 / 777: panel marcado y aviso en el Dock.

**Límites conocidos**

- Sin hipervínculos OSC 8. Un enlace dibujado con saltos de línea propios del programa no se une.
- Las funciones nuevas de ratón no se han probado a mano.

**Archivos y pruebas**

- `crates/tty-core/src/{links,signals,restore,layout,session}.rs`, `tty-app`, `tty-render`. 77 pruebas en macOS; recuperación de sesión comprobada en una copia aislada (3 paneles en sus carpetas, 0 % de CPU en reposo).

## v0.9 — 2026-11-30

**Añadido**

- Proyecto de código abierto con licencia MIT, logo e imagen de ejemplo en el README.

**Archivos y pruebas**

- `LICENSE`, `README.md`, `docs/captura.png` (dibujada por la prueba `captura_de_ejemplo` con datos ficticios), `scripts/`. macOS Apple Silicon.

## v0.8 — 2026-11-30

**Cambiado** (macOS)

- **Icono nuevo.** Familia «Pliegue» en matriz de puntos: el prompt y el cursor en menta sobre negro.

**Archivos y pruebas**

- `assets/logo.png`, `assets/logo.svg`. Sin cambios de funcionamiento.

## v0.7 — 2026-11-30

**Cambiado** (macOS)

- **Interfaz rediseñada** según `DESIGN.md`: barra de título integrada con pestañas, superficie redondeada, barra lateral plana, tipografía del sistema, paleta y avisos flotantes con sombra.

**Añadido**

- Cerrar pestaña al pasar el puntero o con clic central, botón «+», botón de barra lateral, mover y ampliar la ventana desde la barra de título.
- Animaciones de barra lateral, pestaña activa, cambio de pestaña, paleta, cursor, resaltados y agentes trabajando; opción `animations`.

**Límites conocidos**

- Sin vidrio translúcido. El panel de uso y los avisos de agentes siguen pendientes.

**Archivos y pruebas**

- `crates/tty-core/src/{chrome,motion}.rs`, `crates/tty-render/src/{shapes,ui}.rs`, `tty-app`. 64 pruebas en macOS, con comprobación de píxeles.

## v0.6 — 2026-11-30

**Añadido** (macOS)

- **Barra de sesiones** (⌘B) con filtros, búsqueda y sesiones agrupadas por proyecto.
- **Detección de agentes** (Claude Code, Codex, Antigravity, Gemini, opencode) y monograma en pestañas.
- **Nueva sesión** de cualquier agente instalado, desde la barra o la paleta.

**Límites conocidos**

- El estado «Trabajando / Esperando» se estima por la actividad y puede equivocarse.
- Sin avisos cuando un agente espera.

**Archivos y pruebas**

- `crates/tty-core/src/agents.rs`, `tty-pty`, `tty-render`, `tty-app`. 60 pruebas en macOS; barra y Claude Code vistos en pantalla.

## v0.5 — 2026-11-30

**Corregido** (macOS)

- **Dibujos de bloques deformados** (logos, marcos): quedaban huecos entre filas. La app dibuja ahora las líneas de caja y los bloques.
- **Símbolos como ⏺ en color:** se muestran como texto con una fuente de símbolos.
- **Entorno heredado:** si la app se abre desde un agente de programación u otra terminal, la shell nueva ya no recibe sus variables de sesión.

**Límites conocidos**

- Las líneas discontinuas, diagonales y dobles mixtas siguen dibujándose con la fuente.

**Archivos y pruebas**

- `crates/tty-render/src/glyphs.rs`, `crates/tty-core/src/environment.rs`, `tty-pty`. 55 pruebas en macOS, con comprobación de píxeles; corregida una prueba intermitente de la integración de zsh.

## v0.4 — 2026-11-30

**Añadido** (macOS)

- **Búsqueda en el historial** (⌘F) con coincidencias resaltadas y contador.
- **Salto entre órdenes** (⌘↑ / ⌘↓) y script de integración para zsh.
- **Cinco temas** sobre fondo negro, elegibles en la configuración o la paleta.

**Límites conocidos**

- La búsqueda no encuentra texto partido entre dos filas.
- El salto entre órdenes requiere la integración de la shell; con el motor de reserva no está disponible.
- Faltan Linux y Windows.

**Archivos y pruebas**

- `crates/tty-core/src/search.rs`, `tty-vt*`, `tty-config`, `packaging/shell-integration.zsh`. 50 pruebas en macOS; búsqueda, salto con zsh y cambio de tema vistos en pantalla.

## v0.3 — 2026-11-30

**Añadido** (macOS)

- **Pestañas y divisiones**, con foco por teclado o clic.
- **Paleta de órdenes** (⇧⌘P) que busca sin tildes.
- Los paneles nuevos heredan el directorio anunciado por la shell.
- **Confirmación** al cerrar un panel o la ventana con un programa en marcha.

**Cambiado**

- ⌘W cierra el panel (antes, la ventana). ⌘Q cierra la ventana y también pide confirmación.

**Límites conocidos**

- No se pueden redimensionar divisiones arrastrando ni reordenar pestañas.
- Faltan búsqueda, temas incluidos, salto entre órdenes, Linux y Windows.

**Archivos y pruebas**

- `crates/tty-core/src/{layout,palette}.rs`, `tty-render`, `tty-app`. 41 pruebas en macOS; pestañas, divisiones, paleta y confirmación vistas en pantalla.

## v0.2 — 2026-11-30

**Mejorado** (macOS)

- **Salida masiva.** La sesión pasa de 76–78 a 180–214 MiB/s sin ventana: la pantalla se prepara como mucho cada 8 ms en vez de tras casi cada lectura del PTY.

**Límites conocidos**

- La comparación con Ghostty no es concluyente: medida con el equipo cargado.
- Siguen sin probarse a mano ⌘C/⌘V, el arrastre, el ratón en programas, IME y la recarga de configuración.

**Archivos y pruebas**

- `crates/tty-core/src/session.rs`, `crates/tty-bench`. Prueba nueva de ritmo de publicación; 30 pruebas en macOS.

## v0.1 — 2026-11-30

**Añadido** (macOS, Apple Silicon)

- **Terminal de una ventana** con tu shell de acceso, color verdadero, Unicode y programas de pantalla completa.
- **Motor libghostty-vt**, con `alacritty_terminal` de reserva tras la misma API.
- Historial, selección, copiar y pegar con aviso de varias líneas, informes de ratón y composición de texto.
- **Configuración** TOML validada con recarga.
- Logo de iNexo, panel Acerca de con versión e Instagram.

**Límites conocidos**

- El volcado de texto con color rinde en torno al 36 % de Ghostty (objetivo 70 %).
- ⌘C/⌘V, arrastre, ratón en programas, IME y recarga de configuración no se han probado a mano.
- Sin pestañas ni divisiones. Linux y Windows aún no se publican.

**Archivos y pruebas**

- `crates/`, `scripts/bundle-macos.sh`, `packaging/`. 29 pruebas automáticas en macOS; medidas en `specs/001-terminal-core/phase1-results.md`.
