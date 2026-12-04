# Plan 008 — iNexoTTY al nivel de las mejores terminales

**Fecha:** 2026-12-04 · **Base:** v0.23 · Referencias: Ghostty, WezTerm, Kitty, iTerm2, Warp y tmux.
Se implementa por rondas cortas, cada una probada y publicada. Orden por valor y coste.

## Ronda 1 (en curso)
1. **Escribir en todos los paneles a la vez** (como «synchronize-panes» de tmux o «Broadcast Input» de iTerm2): laboratorios con varias máquinas. Indicador visible siempre que esté activo.
2. **Grabar la sesión** de un panel en un archivo de texto con hora (como `script`/«Log» de iTerm2): apuntes de cursos y evidencias de prácticas.
3. **Conectar por SSH** a los hosts de `~/.ssh/config` desde la barra.

## Ronda 2 — ciberseguridad
4. Resaltar y copiar con un clic IP, hash, CVE, puertos y URL de la salida.
5. Copiar la salida de la última orden (marcas OSC 133).
6. Perfiles de laboratorio: abrir de una vez VPN, máquina atacante, notas y escucha (`nc`) en paneles.
7. Fragmentos de órdenes con variables (`$IP`, `$PUERTO`): nmap, gobuster, ffuf, listeners y shells inversas para laboratorios autorizados.
8. Variables del objetivo visibles en la barra (IP de la máquina, LHOST de la VPN).
9. Codificar y decodificar la selección (Base64, URL, hex, hash).
10. Notas Markdown por proyecto junto a la terminal, exportables a Obsidian.

## Ronda 3 — agentes (spec 007)
11. Estado real por ganchos sin pisar los del usuario.
12. Bandeja «Te necesitan» en la barra con recuento en el icono del Dock.
13. Enviar la selección o el último error a un agente.
14. Reanudar conversaciones de Claude Code, Codex y Gemini.

## Ronda 4 — terminal
15. Hipervínculos OSC 8, imágenes (protocolo Kitty), ligaduras.
16. Varias ventanas, atajos configurables, ventana desplegable con el atajo global.
17. Integración bash y fish; bloques de orden con duración y código de salida.
18. Ajustes gráficos y asistente de primer arranque.

## Ronda 5 — rendimiento y animaciones
19. Medir tecla a fotograma y salida continua en cada versión; no empeorar el arranque.
20. Animaciones al abrir paneles, al cerrar pestañas y en la bandeja; respetando «Reducir movimiento».

## Límites
- Las herramientas ofensivas son para laboratorios y sistemas propios o autorizados.
- Nada se ejecuta solo: los fragmentos se escriben y el usuario pulsa Intro.
