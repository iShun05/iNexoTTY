# Diseño iNexo

Lenguaje visual común del ecosistema iNexo. Se aplica primero en iNexoTTY (v0.7). Toma como referencia los principios de la guía de diseño de Hermes Desktop (Nous Research, MIT) con identidad, valores y código propios, sin usar su marca ni sus recursos. Complementa la norma «Diseño Apple y Pixel».

## Principios
1. **Plano, sin cajas dentro de cajas.** Se agrupa con espacio y, como mucho, una línea fina.
2. **Solo lo flotante se eleva:** sombra suave hacia abajo en capas y un contorno casi invisible.
3. **Una fuente por decisión:** colores y medidas salen de las tablas de abajo.
4. **Respuesta inmediata.** El estado se pinta al instante; al retirar el puntero, el resaltado se desvanece (100 ms).
5. **El movimiento acompaña, nunca retrasa.** Se apaga si el sistema pide reducirlo. En reposo no se redibuja.
6. **Nada roba el foco:** lo que ocurre en segundo plano actualiza insignias, no cambia de panel.

## Color (sobre el texto del tema)
| Uso | Valor |
|---|---|
| Marco de la ventana | texto al 5 % sobre negro |
| Superficie de trabajo | negro del tema |
| Texto principal / secundario / terciario / tenue | 94 / 74 / 54 / 44 % |
| Línea fina | 8 % |
| Relleno al pasar / seleccionado / control | 6 / 10 / 5 % |
| Acento | verde del logo (cursor del tema) |

## Forma y espacio (puntos)
Radios: control 7 · fila 9 · superficie 12 · flotante 14 · píldora completa. Rejilla de 4. Barra de título 36, barra lateral 248, margen exterior 8, margen de la terminal 15.

## Tipografía
Interfaz con la fuente del sistema: 15 entrada, 13 filas, 12 controles, 11 metadatos. Terminal con la fuente monoespaciada elegida.

## Translucidez
Opcional y desactivada: marco y superficie comparten la opacidad elegida (la superficie queda algo más sólida), con desenfoque a petición. Texto, celdas con color y paneles flotantes no cambian.

## Movimiento
| Qué | Duración |
|---|---|
| Resaltado al salir | 100 ms |
| Cursor | 70 ms |
| Pestaña activa, cambio de contenido | 180 ms |
| Paleta | 160 ms |
| Barra lateral | 220 ms |

Salida cúbica, sin rebotes.

## Logotipo
Familia «Pliegue»: matriz de 21×21 puntos sobre negro, en un cuadrado redondeado (824 en un lienzo de 1024). Dos tamaños de punto, rejilla apagada al 13 %, luz desde arriba a la izquierda y menta `#9ee6c8` como único acento. iNexo son dos lazos que se unen en un nudo menta; iNexoTTY, el prompt con cursor menta; la herramienta, una entrada que tras la banda menta se abre en tres. La fuente de cada app es su `assets/logo.svg`.

## Refinamiento de la v0.19

Las sesiones y modelos conservan su acción contextual en la misma fila. El acento marca la selección y destaca los valores en la vista de consumo. La geometría de dibujado y pulsación comparte los mismos rectángulos.

- [Barras laterales de Apple](https://developer.apple.com/design/human-interface-guidelines/sidebars) · jerarquía clara y acciones principales visibles.
- [Barras de herramientas de Apple](https://developer.apple.com/design/human-interface-guidelines/toolbars) · controles agrupados y pestañas integradas en el marco.
- [Márgenes de terminal de Ghostty](https://ghostty.org/docs/config/reference#window-padding-x) · separación entre celdas y borde medida en puntos.

## Refinamiento de la v0.20

Las sesiones llevan dos botones de icono (⋯ y ×) alineados a la derecha de su fila. El menú de ajustes es un panel flotante con interruptores (pista de 34×20 puntos, encendido en el acento). El consumo combina tarjetas con curva de barras finas (la última a pleno color), barras horizontales de 7 puntos y la lista exacta debajo.

| Serie | Color |
|---|---|
| Acento (CPU) | verde del logo |
| Azul (memoria) | `#7aa2f7` |
| Ámbar (modelos, cuotas) | `#f2c265` |
| Verde (tokens) | `#5fd7a0` |
| Peligro (cerrar) | `#f07178` |

Los iconos de uso privado (Nerd Font) se dibujan anclados a su celda para que el texto que les sigue conserve su columna.
