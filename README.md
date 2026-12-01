<p align="center"><img src="assets/logo.svg" width="128" alt="Logo de iNexoTTY"></p>
<h1 align="center">iNexoTTY</h1>
<p align="center">Terminal nativa, rápida y modular, escrita en Rust, con libghostty-vt y dibujo por GPU.</p>
<p align="center">[iNexo](https://github.com/iShun05/Nexo) · **iNexoTTY** · [iRelevo](https://github.com/iShun05/iRelevo)</p>
<p align="center"><img src="docs/captura.png" width="900" alt="iNexoTTY con datos de ejemplo"></p>
**Versión actual:** v0.19 · **Plataforma publicada:** macOS 13 o posterior, Apple Silicon (probada en macOS 27.2.1). Linux y Windows llegan en la fase 2.

## Descargar e instalar
1. Descarga [iNexoTTY.zip](https://github.com/iShun05/iNexoTTY/releases/latest/download/iNexoTTY.zip).
2. Descomprime y arrastra **iNexoTTY.app** a **Aplicaciones**.
3. La app lleva firma local (ad hoc) y no está notarizada: si macOS la bloquea, permítela en **Ajustes del Sistema → Privacidad y seguridad**.

## Funciones principales
- Pestañas, divisiones y paleta de órdenes. Los paneles nuevos abren en el directorio del actual (si la shell lo anuncia).
- Interfaz según [DESIGN.md](DESIGN.md): pestañas en la barra de título, superficies redondeadas, paleta flotante y animaciones (`animations = false` o «Reducir movimiento» las apagan).
- Barra de sesiones (⌘B): paneles por proyecto, agente detectado, estado estimado, búsqueda y apertura de agentes instalados.
- Líneas de caja y bloques dibujados por la app, sin huecos con cualquier fuente.
- Búsqueda en el historial sin distinguir mayúsculas ni tildes.
- Salto entre órdenes (necesita la integración de la shell) y cinco temas sobre negro.
- Pide confirmación antes de cerrar si hay un programa en marcha.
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

## Modelos locales y consumo

En macOS, abre la barra lateral con ⌘B. **Modelos locales · Ollama** aparece debajo de **Nueva sesión** y lista los modelos instalados de un Ollama activo en `127.0.0.1:11434`. Selecciona un modelo para abrir su terminal de conversación. **Liberar RAM** detiene su carga en Ollama y conserva los pesos en disco. Si otro panel vuelve a consultar el modelo, Ollama lo carga de nuevo.

Un modelo compatible puede proponer leer una URL HTTPS pública, crear un archivo nuevo en el directorio de trabajo o abrir el navegador, Finder, Calculator o TextEdit, y mostrar un elemento de la carpeta de trabajo en Finder. La terminal muestra la operación y pide un código nuevo para autorizar cada propuesta. El historial de consumo guarda cifras, sin registrar las conversaciones.

**Consumo global** muestra los procesos de las terminales, memoria compartida comunicada por Ollama, los tokens de sesiones locales y los recuentos disponibles de Claude Code y Codex. **Uso** junto a cada terminal muestra el árbol de procesos y, para un chat local, sus propios tokens. Los procesos de Ollama se comparten entre chats. El ajuste TOML `usage_history = false` pausa el registro de muestras. El historial se recorre con ↑/↓ o la rueda.

La búsqueda reconoce frases partidas por el ancho del panel. Si hay un programa activo, macOS muestra botones explícitos para cancelar o cerrar.

| Atajo | Acción |
|---|---|
| ⇧⌘P | paleta de órdenes |
| ⌘ + clic | abrir enlace o mostrar archivo |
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
| [`v0.19`](https://github.com/iShun05/iNexoTTY/releases/tag/v0.19) **(actual)** | 2026-12-01 | Pestañas, barra lateral y consumo más legibles | [Ver código](https://github.com/iShun05/iNexoTTY/tree/v0.19) · [ZIP](https://github.com/iShun05/iNexoTTY/archive/refs/tags/v0.19.zip) |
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
