# Especificación 009 · Dictado por voz para hablar con una IA

**Estado:** implementación en v0.29 · **Plataforma:** macOS 13 o posterior (Apple Silicon)

## Problema

Hablar con Claude Code, Codex, Gemini, Antigravity, opencode u Ollama obliga a teclear cada mensaje. El usuario quiere dictarlo con el micrófono, sin salir de la terminal ni abrir otra app.

## Qué se pide

1. Un **botón de micrófono** en la esquina inferior derecha del contenido, con borde redondeado.
2. **Oculto** mientras el panel con foco no sea una conversación con una IA. Al enfocar un panel con IA (o abrir un chat de Ollama) **se asoma** como un pequeño aviso flotante; al salir, se esconde.
3. Un clic empieza a escuchar; otro clic termina y **escribe lo dicho en el panel de la IA**, sin pulsar Intro (así se puede revisar y corregir antes de enviar).
4. **Permisos resueltos de antemano:** textos de uso en `Info.plist`, derecho de audio en la firma y petición ordenada del permiso al primer uso, para que funcione a la primera.

## Decisiones

- **Reconocimiento de Apple (`Speech`) y captura con `AVAudioEngine`**, llamados directamente desde Rust (`objc2`). Sin servidores propios, sin claves, sin dependencias de pago.
- **En el equipo siempre que se pueda:** se exige reconocimiento local si el modelo del idioma está instalado. Si no lo está, se usa el de Apple y la app lo avisa en el aviso breve; nunca se hace en silencio.
- **Idioma:** `voice_language` en la configuración; por defecto `es-ES`.
- **Texto como pegado:** se envía con las mismas reglas que ⌘V (pegado entre corchetes si el programa lo pide), nunca con Intro, y al panel donde se empezó a dictar aunque el foco cambie.
- **Un solo motor activo:** solo se escucha en un panel a la vez. Esc cancela; otro clic o ⇧⌘M termina.
- **Diseño:** superficie oscura y plana, icono monoline dibujado con formas (sin imágenes), acento menta del resto de la interfaz, aro que sigue el volumen de la voz mientras se escucha. Con «reducir movimiento» el botón aparece sin deslizarse y el aro no late.
- **Sin grabar nada:** el audio no se guarda; solo se conserva el texto reconocido hasta que se escribe en el panel.

## Estados

| Estado | Aspecto | Clic |
|---|---|---|
| Oculto | No se dibuja | — |
| Reposo | Círculo con micrófono | Pide permisos si faltan y empieza |
| Pidiendo permiso | Micrófono atenuado | Ignorado |
| Escuchando | Píldora que se ensancha con el texto parcial y el aro de volumen | Termina y escribe |
| Terminando | Micrófono atenuado | Ignorado |
| Error | Aviso breve con la causa y cómo arreglarla | Reintenta; si el permiso está denegado, abre el panel de Ajustes correspondiente |

## Fuera de alcance

- Responder con voz (síntesis).
- Dictar en una terminal normal sin IA.
- Palabra de activación o escucha continua.
- Transcribir audio de archivos.

## Pruebas

- Unitarias: geometría del botón (esquina, píldora, límites), recorte del texto parcial por la izquierda, visibilidad según el panel, codificación del texto dictado.
- En el equipo: arranque del motor, estado de permisos y soporte del idioma local; permisos reales con el clic del usuario (no automatizable).
