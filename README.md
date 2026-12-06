<p align="center"><img src="assets/logo.svg" width="128" alt="Logo de iNexoTTY"></p>
<h1 align="center">iNexoTTY</h1>
<p align="center">Terminal nativa, rápida y modular, escrita en Rust, con libghostty-vt y dibujo por GPU.</p>
<p align="center">[iNexo](https://github.com/iShun05/Nexo) · **iNexoTTY** · [iRelevo](https://github.com/iShun05/iRelevo)</p>
<p align="center"><img src="docs/captura.png" width="900" alt="iNexoTTY con datos de ejemplo"></p>
**Versión actual:** v0.30 · **Plataforma publicada:** macOS 13 o posterior, Apple Silicon (probada en macOS 27.2.1). Linux y Windows llegan en la fase 2.

## Descargar e instalar
1. Descarga [iNexoTTY.zip](https://github.com/iShun05/iNexoTTY/releases/latest/download/iNexoTTY.zip).
2. Descomprime y arrastra **iNexoTTY.app** a **Aplicaciones**.
3. La app lleva firma local (ad hoc) y no está notarizada: si macOS la bloquea, permítela en **Ajustes del Sistema → Privacidad y seguridad**.

## Funciones principales
- Pestañas, divisiones y paleta de órdenes. Los paneles nuevos abren en el directorio del actual (si la shell lo anuncia).
- Interfaz según [DESIGN.md](DESIGN.md): pestañas en la barra de título, superficies redondeadas, paleta flotante y animaciones (`animations = false` o «Reducir movimiento» las apagan).
- Barra de sesiones (⌘B): paneles por proyecto, agente detectado, estado estimado, búsqueda y apertura de agentes instalados. Cada sesión tiene ⋯ (ajustes) y × (cerrar).
- Líneas de caja y bloques dibujados por la app, sin huecos con cualquier fuente.
- Búsqueda en el historial sin distinguir mayúsculas ni tildes.
- Salto entre órdenes (necesita la integración de la shell) y cinco temas sobre negro.
- Si una orden tarda 10 s o más y no la estás mirando, su panel avisa al terminar (con la integración de zsh).
- En la paleta: mostrar en Finder o copiar la carpeta del panel; codificar y decodificar Base64, URL y hexadecimal, y calcular SHA-256 de la selección (o del portapapeles).
- Pide confirmación antes de cerrar si hay un programa en marcha.
- **Fragmentos** en la paleta (escribe «fragmento»): nmap, escucha con nc, servidor HTTP, cabeceras y ping, con `$IP`, `$LHOST` y `$PUERTO` (4444 por defecto). Se escriben sin pulsar Intro. Fija `$IP` o `$LHOST` seleccionando el valor y usando «Fijar la IP…», o en `[vars]`; añade los tuyos con `[[snippets]]` en la configuración.
- ⌘ + clic sobre una IP (con puerto o máscara), un hash, un CVE o una MAC la copia al portapapeles.
- ⌘ + clic abre también los hipervínculos OSC 8 que marcan los programas (Claude Code, `ls --hyperlink`…).
- ⌘ + clic abre direcciones `http`, `https` y `mailto` y carpetas; los archivos se muestran en el Finder (nunca se ejecutan).
- Arrastra archivos a un panel para escribir su ruta ya escapada.
- Arrastra los separadores para cambiar el tamaño de los paneles; doble clic los iguala.
- Indicador de posición en el historial, que se puede arrastrar.
- Doble clic en una pestaña para renombrarla; arrástrala para cambiar su orden.
- Al abrir recupera pestañas, divisiones, nombres y carpetas (`restore_session = false` lo desactiva). No guarda órdenes ni su salida.
- Si un programa toca la campana o envía una notificación (OSC 9 o 777), su panel queda marcado hasta que lo miras, y el icono del Dock avisa sin robar el foco.
- Tu shell de acceso, color verdadero, Unicode, emoji y programas de pantalla completa.
- Historial con rueda o Mayús+RePág/AvPág.
- Selección arrastrando, con doble y triple clic.
- Aviso antes de pegar varias líneas en programas sin pegado delimitado.
- Configuración TOML con recarga al guardar.

## Agentes
- **Avisos.** Si abres Claude Code desde la barra o la paleta, toca la campana al terminar o pedir permiso (solo en esa sesión; tus ajustes no cambian; `agent_bell = false` lo desactiva). Si lo abres escribiendo `claude`, puedes activarlo con `"preferredNotifChannel": "terminal_bell"` en sus ajustes. Codex ya toca la campana por defecto cuando su panel no tiene el foco.
- **Uso** (paleta → «Uso de agentes»): tokens de las últimas 24 horas y 7 días por agente y modelo, y la cuota que informa Codex. Se calcula en tu Mac a partir de los registros de `~/.claude/projects` y `~/.codex/sessions`; solo se leen fechas, modelos y contadores, nunca las conversaciones, y nada sale del equipo.

## Dictado por voz
Cuando el panel con foco habla con una IA (Claude Code, Codex, Gemini, Antigravity, opencode u Ollama), se asoma un botón de micrófono en la esquina inferior derecha; en una terminal normal está oculto. Un clic empieza a escuchar y la píldora muestra lo que vas diciendo; otro clic (o ⇧⌘M) lo escribe en el panel de la IA **sin pulsar Intro**, para que lo revises. Esc cancela. En el primer uso macOS pide dos permisos, micrófono y reconocimiento de voz: pulsa «Permitir» en ambos. Si los denegaste, el aviso lo dice y un clic en el micrófono abre Ajustes. Se reconoce en el propio Mac siempre que el idioma lo permite (si no, usa los servidores de Apple y se avisa); el audio no se guarda. Ajustes: `voice = true` y `voice_language = "es-ES"`. Solo macOS, y desde `iNexoTTY.app`.

## Ollama, modelos locales y consumo

**Ollama** aparece en **Nueva sesión** junto a los demás agentes, con la letra O (también en la paleta: «Nueva sesión de Ollama»). Abre una terminal de chat con tus modelos locales de un Ollama activo en `127.0.0.1:11434`. Con más de un modelo instalado, el propio chat te deja elegir (`/modelo` lo cambia cuando quieras). El chat usa hasta 8192 tokens de contexto; `/nuevo` empieza una conversación de cero.

Cada terminal de chat tiene sus ajustes, independientes de las demás. Se cambian con el botón **⋯** de su sesión en la barra o en el chat con `/internet`, `/equipo` y `/plugins` (sin argumento se invierten; también `on`/`off`). Se aplican al siguiente mensaje:

| Ajuste | Qué permite al modelo | Por defecto |
|---|---|---|
| Internet | buscar (Wikipedia y respuestas de DuckDuckGo), leer una página HTTPS pública y abrir el navegador | sí |
| Equipo | crear un archivo nuevo (sin sobrescribir), mover un archivo a la Papelera (recuperable; es la única forma de borrar), mostrarlo en Finder y abrir Finder, Calculator o TextEdit | sí |
| Plugins | usar las herramientas de tus servidores MCP | sí (si hay servidores configurados) |

En el chat se ve cada paso: la herramienta que propone el modelo, el recuadro de permiso, el resultado con su tiempo y, al final de cada respuesta, el tiempo y los tokens. Las respuestas se muestran con su formato (negritas, listas, enlaces y código). `INEXOTTY_OLLAMA` permite usar otro puerto de este mismo equipo (por ejemplo `http://127.0.0.1:11435`); cualquier otra dirección se ignora.

Con un ajuste apagado, esas herramientas ni se le ofrecen al modelo. `/ajustes` resume el estado.

**Permisos.** Por defecto las acciones de las herramientas activas se aprueban solas y se muestran igualmente (`✓ Aprobado automáticamente`), sin pedir ningún código. El ajuste «Aprobar las acciones automáticamente» del menú ⋯, o `/permisos preguntar`, vuelve a pedir un código nuevo para cada una; `/permisos auto` lo quita otra vez. Los límites no cambian: nunca se sobrescribe un archivo, las páginas solo pueden ser HTTPS públicas y las apps, solo Finder, Calculator o TextEdit. Un texto malicioso en una página podría pedirle al modelo una de esas acciones: si lees páginas que no controlas, usa `/permisos preguntar`.

**Extraer contexto.** Cada sesión de la barra tiene un botón **⧉** (también «Extraer el contexto» en su menú ⋯ y en la paleta) que copia al portapapeles y guarda en Descargas un Markdown con todo lo hablado y los resultados: en un chat de Ollama, la conversación limpia con lo que devolvió cada herramienta; en cualquier otra terminal, todo su texto, historial incluido. Sirve para pasar el contexto a otra IA.

**Dónde guarda.** Lo que crea el modelo va a la carpeta **Descargas** si no pides otra ubicación. Con una ruta absoluta (o `~/…`) puede guardar en cualquier carpeta de tu carpeta personal, creando las que falten, salvo las ocultas (`.ssh`, `.config`…) y `Library`.

**Medidor en vivo.** En el chat, mientras el modelo responde, una línea muestra los tokens generados, la velocidad (tok/s) y la memoria que Ollama tiene cargada; al terminar queda el resumen de la respuesta (tiempo, entrada, salida, velocidad y RAM). En la barra lateral, siempre a la vista y sin abrir ningún menú, **Tokens en vivo** suma los tokens del último minuto de Claude Code, Codex y los chats locales, con su curva y el reparto por agente, y la memoria de Ollama si hay modelos cargados. Los de Claude Code y Codex salen de los registros que ellos guardan y llegan al terminar cada respuesta; Gemini, Antigravity y opencode todavía no guardan cifras que se puedan leer.

**Plugins (MCP).** Se leen de `~/.config/inexotty/mcp.json` con el formato habitual de otros clientes:

```json
{ "mcpServers": { "nombre": { "command": "npx", "args": ["-y", "paquete"], "env": {} } } }
```

Los servidores arrancan al abrir el chat (si «Plugins» está encendido y hay alguno configurado) y se cierran al apagarlos. Con SearXNG configurado, «Buscar en internet» lo usa directamente, sin necesidad del plugin; si no responde, avisa y recurre a Wikipedia.

Búsqueda completa y local con [SearXNG](https://github.com/searxng/searxng) (Docker) y el servidor MCP `mcp-searxng`. Crea `~/.config/inexotty/searxng/settings.yml` con `use_default_settings: true`, una `secret_key` propia, `server.limiter: false` y `search.formats: [html, json]`, y arráncalo solo en local:

```sh
docker run -d --name searxng -p 127.0.0.1:8889:8080 -v ~/.config/inexotty/searxng:/etc/searxng searxng/searxng:latest
```

Después añade a `mcp.json` `"searxng": { "command": "npx", "args": ["-y", "mcp-searxng@2.12.0"], "env": { "SEARXNG_URL": "http://127.0.0.1:8889" } }`. La búsqueda integrada toma esa misma dirección (o `INEXOTTY_SEARXNG`) y solo acepta un servidor local. Usa un puerto libre: si otro contenedor ocupa el mismo (p. ej. un Apache en el 8888), SearXNG no arranca y la búsqueda devuelve 404. Tras reiniciar el equipo, `docker start searxng` lo vuelve a levantar.

**Liberar RAM de Ollama** aparece en la barra solo cuando hay modelos cargados, y descarga todos conservando los pesos en disco. El historial de consumo guarda cifras, sin registrar las conversaciones.

**Consumo global** (y **Ver el consumo** en el menú ⋯ de cada terminal) combina gráficos y datos: tarjetas con el valor actual y su curva reciente (CPU, memoria, modelos en RAM, tokens), barras con el reparto de tokens por agente y las cuotas, y debajo las filas exactas y el historial, que se recorre con ↑/↓ o la rueda. El ajuste TOML `usage_history = false` pausa el registro de muestras.

La búsqueda reconoce frases partidas por el ancho del panel. Si hay un programa activo, macOS muestra botones explícitos para cancelar o cerrar.

| Atajo | Acción |
|---|---|
| ⇧⌘P | paleta de órdenes |
| ⇧⌘A | ir a la siguiente sesión que te necesita |
| ⇧⌘⏎ | ampliar el panel o restaurar el reparto |
| ⇧⌘T | reabrir la carpeta de lo último cerrado |
| ⇧⌘I | escribir en todos los paneles de la pestaña |
| ⇧⌘R | grabar el panel en un texto de Descargas |
| ⇧⌘O | copiar la salida de la última orden |
| ⇧⌘E | enviar la selección o la última salida a un agente |
| ⇧⌘M | dictar con el micrófono a la IA del panel (o el botón del micrófono de la esquina) |
| clic en un enlace web | pregunta si abrirlo en el navegador (Intro o segundo clic confirma) |
| ⌘ + clic | abrir enlace o mostrar archivo directamente |
| ⌘B | barra de sesiones |
| ⌘F | buscar (⏎ anterior, ⇧⏎ siguiente, Esc salir) |
| ⌘↑ / ⌘↓ | orden anterior / siguiente |
| ⌘T | pestaña nueva |
| ⌘D / ⇧⌘D | dividir a la derecha / abajo |
| ⌥⌘ flechas | cambiar de panel |
| ⌘1…⌘9, ⌃Tab, ⇧⌘[ ] | cambiar de pestaña |
| ⌘C / ⌘V | copiar / pegar |
| ⌘+ / ⌘− / ⌘0 | tamaño de letra |
| ⌘, | abrir la configuración |
| ⌘W | cerrar el panel |
| ⌘Q | cerrar la ventana |

Versión y contacto: menú **iNexoTTY → Acerca de iNexoTTY**.

## Ecosistema
- **[iNexo](https://github.com/iShun05/Nexo) → terminal:** «Abrir en iNexoTTY», en las opciones de un proyecto, abre una pestaña en su carpeta. iNexo deja solo la ruta en `~/Library/Application Support/iNexoTTY/open-request`; nunca una orden.
- **[iRelevo](https://github.com/iShun05/iRelevo):** la barra de sesiones muestra los dossiers abiertos de la última semana (objetivo, estado y avance). Es de solo lectura: se aprueban en iRelevo.

## Atajo global y fondo translúcido
Desactivados por defecto. En la configuración:

```toml
hotkey = "control+Backquote"   # muestra u oculta iNexoTTY desde cualquier app
opacity = 0.9                  # de 0.5 a 1
blur = true                    # desenfoca lo que queda detrás
```

El atajo necesita control, option o command. macOS no pide permisos para registrarlo; si otra app ya lo usa, se avisa en el panel.

## Configuración
Archivo `~/.config/inexotty/config.toml` (⌘, lo crea). Opciones: `scrollback`, `option_as_alt`, `confirm_multiline_paste`, `animations`, `restore_session`, `agent_bell`, `hotkey`, `opacity`, `blur`, `shell`, `[font] family, size` y `[theme] name, background, foreground, cursor, selection, palette`.

Temas incluidos: `inexo`, `gris`, `polar`, `ambar` y `contraste`. La paleta («Cambiar de tema») los prueba sin guardarlos; para fijar uno, escribe `name` en `[theme]`.

## Integración con zsh
Para saltar entre órdenes y que los paneles nuevos hereden el directorio, añade a `~/.zshrc`:

```sh
source /Applications/iNexoTTY.app/Contents/Resources/shell-integration.zsh
```

Solo actúa dentro de iNexoTTY.

## Tecnología
Rust · winit · wgpu · glyphon · libghostty-vt (alacritty_terminal de reserva) · portable-pty.

## Estructura
| Carpeta | Contenido |
|---|---|
| `crates/tty-vt*` | API del motor VT y sus dos implementaciones |
| `crates/tty-pty` | procesos y PTY |
| `crates/tty-core` | sesión, entrada y selección |
| `crates/tty-config` | configuración |
| `crates/tty-render` | dibujo |
| `crates/tty-app` | aplicación |
| `crates/tty-bench` | bancos de motores |
| `specs/` | especificación, plan y resultados |

## Rendimiento
Medido el 2026-12-01 en un Mac con Apple M4 ([método y límites](specs/004-daily-use/results.md)):

| Prueba | Resultado |
|---|---|
| Arranque hasta el prompt | 151 ms |
| CPU en reposo (1 panel / barra y 2 paneles) | 0,03 % / 0,37 % |
| Memoria residente | 75–87 MB |
| CPU con salida continua (unas 80 líneas/s) | 17 % de un núcleo |
| Volcado de 1 GB | 336 MB/s (Ghostty 1.4.0: 306 MB/s) |

## Compilar e instalar
Requisitos: Rust 1.100, `brew install zig@0.15` y las herramientas de Xcode.

```sh
source scripts/env.sh
cargo test --workspace
scripts/bundle-macos.sh --install
```

Con `INEXOTTY_SIGN_IDENTITY` se firma con tu certificado; sin ella, de forma local.

## Versiones y código fuente
| Versión | Fecha | Cambios | Código |
|---|---|---|---|
| [`v0.30`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.30) **(actual)** | 2026-12-06 | Enlaces que preguntan, vídeos de canales de YouTube | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.30) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.30.zip) |
| [`v0.29`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.29) | 2026-12-06 | Botón de micrófono para dictar a la IA | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.29) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.29.zip) |
| [`v0.28`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.28) | 2026-12-06 | Búsqueda web con SearXNG propio y avisos claros | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.28) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.28.zip) |
| [`v0.27`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.27) | 2026-12-04 | Enviar a un agente e hipervínculos OSC 8 | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.27) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.27.zip) |
| [`v0.26`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.26) | 2026-12-04 | Fragmentos con $IP, $LHOST y $PUERTO | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.26) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.26.zip) |
| [`v0.25`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.25) | 2026-12-04 | Salida de la última orden, codificar y decodificar, copiar IP y hashes | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.25) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.25.zip) |
| [`v0.24`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.24) | 2026-12-04 | Escribir en todos los paneles, grabar paneles y barra despejada | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.24) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.24.zip) |
| [`v0.23`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.23) | 2026-12-04 | Aviso de órdenes largas, reabrir lo cerrado y carpeta del panel | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.23) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.23.zip) |
| [`v0.22`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.22) | 2026-12-04 | Saltar a quien te necesita, ampliar paneles y mejor chat local | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.22) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.22.zip) |
| [`v0.21`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.21) | 2026-12-04 | Más contexto para los modelos locales | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.21) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.21.zip) |
| [`v0.20`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.20) | 2026-12-04 | Ollama como agente, ajustes por terminal y consumo con gráficos | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.20) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.20.zip) |
| [`v0.19`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.19) | 2026-12-01 | Pestañas, barra lateral y consumo más legibles | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.19) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.19.zip) |
| [`v0.18`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.18) | 2026-12-01 | Modelos locales, consumo y búsqueda mejorada | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.18) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.18.zip) |
| [`v0.17`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.17) | 2026-12-01 | Arranque más rápido | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.17) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.17.zip) |
| [`v0.16`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.16) | 2026-12-01 | Menos CPU con salida continua | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.16) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.16.zip) |
| [`v0.15`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.15) | 2026-12-01 | Salida masiva mucho más rápida | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.15) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.15.zip) |
| [`v0.14`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.14) | 2026-12-01 | Mediciones reproducibles | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.14) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.14.zip) |
| [`v0.13`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.13) | 2026-11-30 | Atajo global y fondo translúcido | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.13) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.13.zip) |
| [`v0.12`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.12) | 2026-11-30 | Conexión con iNexo e iRelevo | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.12) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.12.zip) |
| [`v0.11`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.11) | 2026-11-30 | Avisos de agentes y panel de uso | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.11) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.11.zip) |
| [`v0.10`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.10) | 2026-11-30 | Enlaces, arrastrar archivos, paneles redimensionables, pestañas, sesión y avisos | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.10) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.10.zip) |
| [`v0.9`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.9) | 2026-11-30 | Código abierto (MIT) e imágenes | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.9) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.9.zip) |
| [`v0.8`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.8) | 2026-11-30 | Icono nuevo en matriz de puntos | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.8) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.8.zip) |
| [`v0.7`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.7) | 2026-11-30 | Rediseño de la interfaz y animaciones | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.7) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.7.zip) |
| [`v0.6`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.6) | 2026-11-30 | Barra de sesiones y agentes | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.6) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.6.zip) |
| [`v0.5`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.5) | 2026-11-30 | Cajas y bloques sin huecos, símbolos como texto y entorno limpio | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.5) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.5.zip) |
| [`v0.4`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.4) | 2026-11-30 | Búsqueda, salto entre órdenes y temas | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.4) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.4.zip) |
| [`v0.3`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.3) | 2026-11-30 | Pestañas, divisiones y paleta | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.3) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.3.zip) |
| [`v0.2`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.2) | 2026-11-30 | Salida masiva más rápida | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.2) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.2.zip) |
| [`v0.1`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.1) | 2026-11-30 | Primera versión para macOS | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.1) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.1.zip) |

## Contacto
[Instagram](https://www.instagram.com/_shun._05/)

## Licencia
Código abierto con licencia [MIT](LICENSE). Las dependencias conservan las suyas: [THIRD_PARTY.md](THIRD_PARTY.md).

[Instagram · @_shun._05](https://www.instagram.com/_shun._05/)
