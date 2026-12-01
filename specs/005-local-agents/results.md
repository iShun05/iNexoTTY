# Resultados en macOS

- Apple M4. Prueba reproducible `python3 scripts/medir.py --entrada` con dos paneles: un eco dedicado y otro con salida continua (intervalo programado de 12,5 ms). La tanda registró 30 muestras, mediana 33,29 ms y p99 50,56 ms. El intervalo empieza al enviar al PTY y termina al presentar el fotograma con el eco. Queda fuera el trayecto desde la tecla física y el refresco del monitor. La referencia de 8 ms de la fase 004 queda pendiente.
- Ollama y `qwen3:4b-agente:local`: creación autorizada de archivo y denegación de navegación con el modelo real. La consulta de modelos cargados quedó vacía al terminar. La lectura HTTPS pública se validó con IANA.
- Linux y Windows siguen fuera de la publicación de macOS.
