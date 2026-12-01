# Agentes locales y consumo

La terminal funciona sin Ollama. Con Ollama activo, la barra lista los modelos instalados debajo de los agentes y permite iniciar una conversación y liberar cada modelo de memoria. El botón conserva el modelo en disco.

La barra ofrece consumo global e independiente por terminal. El historial local incluye marcas temporales, CPU, RAM y tokens cuando se dispone de contadores atribuibles a la sesión. La RAM de un modelo compartido se cuenta globalmente una sola vez. Los datos no incluyen conversaciones.

El modelo puede proponer consultar páginas públicas, crear archivos en el directorio de trabajo y abrir recursos o apps compatibles. El usuario ve y confirma cada acción con efectos externos. La salida de esas herramientas se trata como datos.

La búsqueda atraviesa saltos visuales. El cierre de un panel ocupado presenta acciones explícitas. Se comprueba el flujo de aviso real y la latencia tecla a fotograma con salida concurrente.

## Plan y tareas

1. Luna implementa búsqueda y muestreo de procesos. Probar saltos suaves y duros y atribución por árbol.
2. Terra implementa Ollama, contadores y herramientas aprobadas. Probar errores, descarga de memoria y rutas.
3. Integrar controles, historial y cierre en la ventana Rust existente. Verificar límites de desplazamiento y sesiones simultáneas.
4. Ejecutar las pruebas, verificar la app macOS, documentar la versión y publicar con el procedimiento del proyecto.
