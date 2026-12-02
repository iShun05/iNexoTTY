# Ollama como agente, ajustes por terminal y consumo con gráficos

Ollama se ofrece como un agente más (letra O). Su terminal de chat deja elegir modelo si hay varios y tiene tres ajustes por terminal: internet, equipo y plugins (MCP). Los ajustes viajan en un archivo `<contador>.settings.json` que escriben y leen a la vez el chat y la barra lateral, y se aplican al siguiente mensaje. Cada acción con efectos sigue pidiendo un código nuevo.

La barra da a cada sesión un menú (⋯) y un botón de cierre (×). El consumo muestra tarjetas con curva, barras de reparto y las filas exactas.

Se corrige el desalineado de columnas con iconos Nerd Font anclándolos a su celda.

## Pruebas

1. `crates/tty-assistant`: ajustes, cliente MCP contra un servidor real, filtrado de herramientas, búsqueda.
2. `crates/tty-core`: Ollama como agente, geometría de los botones de sesión.
3. `crates/tty-render/tests/image.rs`: consumo, menú y alineación de iconos (píxeles).
4. Chat completo contra un Ollama simulado con servidor MCP real (16 comprobaciones).
