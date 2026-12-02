# Mejoras propuestas tras la v0.20

Ordenadas por lo que más acerca el chat local y el consumo a un uso diario cómodo.

## Chat con Ollama
1. **Respuesta en streaming** (`stream: true`): ver escribir al modelo y poder cancelar con Ctrl-C sin perder el contexto.
2. **Elegir modelo con ↑/↓** en lugar de escribir un número, y recordar el último elegido para abrir directo.
3. **Permiso por sesión para lo de solo lectura** (buscar, leer páginas): un «permitir durante esta sesión» opcional, conservando el código para crear archivos, abrir apps y plugins.
4. **Búsqueda web completa configurable** (por ejemplo una instancia SearXNG propia) sin necesidad de plugin.
5. **Contexto de proyecto**: leer `README`/`AGENTS.md` de la carpeta de trabajo, con permiso, al empezar la conversación.
6. **Guardar y reanudar conversaciones** por terminal, en local y con borrado a petición.

## Plugins MCP
7. **Lista de servidores y herramientas en el menú ⋯** y activar o desactivar cada servidor por separado.
8. **Permiso por herramienta** recordado solo para la sesión (p. ej. una herramienta de consulta que el usuario marque como segura).
9. **Transporte HTTP** además de stdio, y reinicio de un servidor caído sin salir del chat.

## Barra y terminales
10. **Cerrar varias a la vez**: «cerrar las inactivas» y «cerrar las de este proyecto».
11. **Ajustes propios en shells normales**: tamaño de letra y silenciar avisos por terminal.
12. **Reordenar y agrupar** sesiones arrastrando en la barra.
13. **Insignia del modelo y de los ajustes** (internet, equipo, plugins) en la fila de cada chat.

## Consumo y gráficos
14. **Rango elegible** (5 min, 1 h, 24 h) y ejes con valores mínimo y máximo.
15. **Detalle al pasar el puntero** por una curva: hora y valor exactos.
16. **Vista por proceso** del árbol de cada terminal, con barras ordenadas.
17. **Aviso opcional** cuando los modelos en RAM superen un umbral, con «Liberar RAM» a un clic.
18. **Exportar el historial a CSV** desde el panel.
19. **Liberar un modelo concreto** en lugar de todos, y descarga automática tras un tiempo sin uso (opcional y apagada por defecto).

## Terminal
20. **Iconos de dos celdas**: reservar la segunda celda cuando una fuente Nerd Font dibuja un icono más ancho que la celda.
21. **Linux y Windows** (fase 2): la barra, el menú y el consumo ya son independientes de macOS salvo la apertura de apps.
