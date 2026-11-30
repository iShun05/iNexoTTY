# Especificación 001 — iNexoTTY

**Estado:** aprobado por el usuario el 2026-11-30 · **Fecha:** 2026-11-30 · **Nombre:** iNexoTTY (elegido por el usuario; comando propuesto `inexotty`)

## Objetivo
Terminal nativa, rápida, modular y completa para macOS, Linux y Windows, que sea el terminal común de **iNexo** (app de escritorio) y del **conector inexo** (reparto de trabajo entre IA).

## Historias de usuario (por prioridad)
- **P1 · Usar la shell.** Abro la app y uso zsh, bash, fish o PowerShell con vim, git, ssh y htop sin errores de dibujo. *Aceptación:* matriz de apps TUI y casos de `vttest` registrados por plataforma.
- **P2 · Organizar.** Pestañas, divisiones, paleta de comandos, búsqueda en historial, configuración en archivo con recarga en caliente.
- **P3 · No perder sesiones.** Cierro la ventana y los procesos siguen; vuelvo a conectar. Perfiles SSH desde `~/.ssh/config`.
- **P4 · Ecosistema.** Desde iNexo abro un proyecto en la terminal; veo en paneles el avance de un dossier de inexo; un agente propone un comando y yo lo confirmo.
- **P5 · Ampliar.** Temas y extensiones aisladas con permisos declarados.

## Requisitos funcionales
- RF01 VT: color verdadero, Unicode y grafemas, ancho doble, pantalla alternativa, ratón, pegado delimitado, hipervínculos OSC 8, protocolo de teclado Kitty, imágenes (protocolo Kitty, fase 5).
- RF02 Integración de shell (OSC 133 y 7): saltar entre comandos, copiar salida, duración y código de salida, directorio actual.
- RF03 Texto: fuentes del sistema y de respaldo, ligaduras opcionales, emoji en color, entrada IME.
- RF04 Entrada: atajos configurables, copiar/pegar, aviso al pegar varias líneas.
- RF05 Ventanas: pestañas, divisiones, varias ventanas, restaurar disposición.
- RF06 Configuración TOML validada; un error muestra la línea y conserva la configuración anterior.
- RF07 CLI `inexotty`: abrir, listar, conectar, dividir, `inexotty mcp`.
- RF08 Protocolo del ecosistema: ver `contracts/ecosystem-protocol.md`.
- RF09 Accesibilidad: árbol AccessKit, contraste, reducir movimiento.

## Requisitos no funcionales (objetivos, todavía sin medir; Mac M-series de referencia)
| Id | Métrica | Objetivo |
|---|---|---|
| RNF01 | Arranque en frío hasta el prompt dibujado (sin contar la shell) | ≤ 150 ms |
| RNF02 | Tecla → fotograma presentado, p99, añadido por la app | ≤ 8 ms |
| RNF03 | CPU en reposo con cursor fijo | ≈ 0 % |
| RNF04 | Memoria, 1 pestaña, 10 000 líneas | ≤ 150 MB |
| RNF05 | Volcado de 1 GB de texto | ≥ 70 % del caudal de Ghostty en la misma máquina |
| RNF06 | Salida masiva | la interfaz sigue respondiendo a Ctrl+C |

RNF01 aprobado el 2026-11-30: ≤ 250 ms en v0.1 y 150 ms como meta. Medidas de la v0.1 en `phase1-results.md`.

## Fuera de alcance de la primera versión
Cliente iOS/Android, cuentas y sincronización en la nube, chat de IA dentro de la terminal (eso es iNexo), tienda de extensiones.

## Preguntas abiertas
1. Comando de terminal: propuesta `inexotty`.
2. ¿Windows es imprescindible antes de v1.0? Propuesta: sí, desde la fase 2.
3. ¿Repo privado ahora? Propuesta: crearlo al empezar la fase 1.
