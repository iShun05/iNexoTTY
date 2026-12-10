# Tareas 001

`[P]` = en paralelo. Las fases 3–5 se detallan al cerrar la anterior.

## Fase 0 · Pruebas técnicas
- [x] T001 Instalar Zig 0.17.x y actualizar Rust; anotar versiones
- [x] T002 Crear el workspace Cargo y el trait `VtEngine` en `crates/tty-vt`
- [x] T003 [P] Implementar el trait con libghostty-vt (versión fijada)
- [x] T004 [P] Implementar el trait con `alacritty_terminal`
- [x] T005 [P] Prototipo `tty-pty` con `portable-pty`: abrir, leer, escribir, redimensionar, terminar (probado en macOS y Linux; Windows en T024)
- [ ] T006 [P] Prototipo de rejilla con wgpu + glyphon: acentos, CJK, emoji, IME — falta probar IME a mano
- [ ] T007 Bancos en `crates/tty-bench`: caudal, arranque, memoria hechos; falta comparar con Ghostty (necesita la app)
- [ ] T008 Compilar los dos motores en Linux y Windows — Linux ARM64 probado; falta Windows real/MSVC
- [x] T009 Escribir la decisión en `research.md` y ajustar RNF

## Fase 1 · v0.1 macOS
- [x] T010 Pruebas de reproducción VT (casos comunes en `tty-vt/src/contract.rs` y `tty-core/tests/tui.rs`)
- [x] T011 [US1] `tty-pty` definitivo con control de contrapresión
- [x] T012 [US1] `tty-core`: ciclo de sesión e instantáneas
- [x] T013 [US1] `tty-render`: filas sucias, cursor, colores, scroll
- [x] T014 [US1] `tty-app`: ventana, teclado, ratón, IME, portapapeles seguro
- [x] T015 [P] `tty-config`: TOML validado y recarga
- [x] T016 [P] Logo de iNexo desde `assets/logo.png` en todos los tamaños, versión visible e Instagram
- [ ] T017 Matriz TUI y medición de RNF — hecho en parte; faltan RNF02, RNF05 y casos manuales (`phase1-results.md`)
- [x] T018 README, CHANGELOG, repo privado, instalable, release y `verificar-version.sh`

## Fase 2 · Completa y multiplataforma
- [x] T019 [US2] Árbol de paneles y pestañas
- [x] T020 [US2] Atajos y paleta de comandos
- [x] T021 [P] [US2] Búsqueda y navegación por comandos (OSC 133/7) 
- [x] T022 [P] [US2] Temas y recarga en caliente
- [ ] T023 [P] Linux (Wayland y X11) y empaquetado
- [ ] T024 [P] Windows (ConPTY, PowerShell, instalador)
- [ ] T025 Matriz TUI en las tres plataformas

## Fases 3–5 (resumen)
- [ ] T026 [US3] `inexottyd`, reconexión y CLI — hecho en Unix: daemon, unirse/soltarse con reenvío del historial, `inexottyctl`; falta integrar `tty-app` como cliente, SIGWINCH en `attach`, Windows y recuperar sesiones si cae el propio daemon (los PTY mueren con él)
- [ ] T027 [US4] `tty-ipc` y permisos, pruebas de denegación primero — hecho en Unix: dir 0700, socket 0600, UID del par, tope de mensaje y pruebas de denegación; faltan tokens por agente/revocación y pipes de Windows
- [ ] T028 [P] [US4] `inexotty mcp`
- [ ] T029 [P] [US4] Adaptador inexo
- [ ] T030 [P] [US4] Botones de iNexo
- [ ] T031 [US5] Extensiones WASM, accesibilidad, instaladores firmados, v1.0
