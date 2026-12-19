# video-joiner

Une varios videos en un solo archivo **respetando la resolucion y la calidad**
de cada uno, con:

- **Pantalla negra de inicio** con titulo y descripcion configurables y
  duracion en formato `HH:MM:SS`.
- **Fundido a negro entre secciones**: cada video hace fade-out a negro al
  final y fade-in desde negro al comenzar (audio incluido).
- **Interfaz simple por consola**: carpeta origen, nombre del archivo final,
  titulo, descripcion (opcional), duracion de la portada, carpeta destino
  (por defecto la de origen), resolucion y calidad.
- **Progreso en vivo**: barra de avance, porcentaje, tiempo transcurrido,
  tiempo restante estimado y velocidad de proceso.

## Ejecutable autonomo

`video-joiner.exe` (~62 MB, disponible en
[Releases](https://github.com/Deveamar/video-joiner/releases)) es autonomo:

- Lleva **ffmpeg incrustado** dentro del propio .exe (build estatico, sin
  DLLs externas) y lo extrae una sola vez en
  `%LOCALAPPDATA%\video-joiner\bin\ffmpeg.exe` (o `%TEMP%\video-joiner\bin`).
  No necesita ffmpeg instalado ni en el `PATH`.
- Lleva el **icono** incrustado (SVG original en `assets/icon.svg`,
  convertido a `assets/icon.ico` con tamanos 16, 24, 32, 48, 64, 128, 256).
- Si se define `FFMPEG_PATH`, se usa ese ffmpeg en lugar del incrustado.
- No requiere `ffprobe` (el sondeo se hace con `ffmpeg -i`).

## Requisitos (compilar)

- Rust / Cargo y [ffmpeg](https://ffmpeg.org/) solo si quieres regenerar
  `assets/ffmpeg.exe`. El codigo genera ejecutables para Windows, Linux y macOS.

## Compilar

```bash
cd video-joiner
cargo build --release
```

El binario queda en `target/release/video-joiner.exe`.

## Uso

```bash
video-joiner.exe
```

Flujo de preguntas:

1. **Carpeta origen**: se listan todos los videos compatibles
   (`mp4, m4v, mov, mkv, webm, avi, wmv, flv, ts, m2ts, mpg, mpeg, ogv, 3gp, vob, asf`),
   ordenados de forma natural (`clip2` antes que `clip10`).
2. **Nombre del archivo final** (se agrega `.mp4` si falta).
3. **Titulo** y **descripcion** de la portada negra (la descripcion es
   opcional; usa `\n` para forzar saltos de linea).
4. **Duracion de la portada** en `HH:MM:SS` (por defecto `00:00:05`).
5. **Carpeta destino** (por defecto la misma que el origen; se crea si no existe).
6. **Resolucion de salida** (por defecto la del grupo mayoritario, con
   prioridad por duracion total; empate -> mayor area).
7. **Calidad CRF** (0-51, menor = mejor; por defecto 18) y **preset** de
   codificacion (por defecto `medium`).
8. **Cantidad de volumenes** (por defecto `0` = un solo video). Con `N > 1`
   los videos se reparten en partes iguales (lo que sobra se reparte en los
   primeros) y se generan `nombre_vol1.mp4`, `nombre_vol2.mp4`, ... con la
   misma configuracion (titulo, descripcion, resolucion, fps, calidad);
   al titulo de la portada se le agrega automaticamente `(Vol.1)`, `(Vol.2)`, ...
   Ejemplo: 60 videos en 3 volumenes -> 3 archivos de 20 videos cada uno.
   El maximo es la cantidad de videos disponibles.
9. Resumen y confirmacion; luego arranca el proceso (un volumen a la vez).

## Como se respeta la resolucion y la calidad

- La resolucion objetivo se calcula a partir del propio material (la mas
  usada, ponderada por duracion), nunca se impone un valor arbitrario; ademas
  se puede escribir manualmente.
- Los videos con otra relacion de aspecto se **escalan proporcionalmente**
  (`lanczos`) y se **rellenan con negro** (letterbox/pillarbox). Nunca se
  recortan ni se deforman.
- Todo se codifica **una sola vez** en H.264 (`libx264`) con CRF fijo, que es
  calidad constante: no se re-codifica en cadena ni se pierde calidad por
  generaciones.
- Audio unificado a AAC 192 kbps / 48 kHz / estereo. Los videos sin audio
  reciben silencio, para que el encadenado no se desincronice.
- El FPS de salida es el mayor del grupo (acotado a 60), para no perder
  fluidez.

## Notas

- El fundido de cada seccion dura `min(1s, 25% de su duracion)`.
- Si un video no se puede analizar, se omite con un aviso y el resto continua.
- El grafo de filtros se escribe en un archivo temporal
  (`-filter_complex_script`), por lo que no hay limite practico de cantidad
  de videos por longitud de linea de comandos.
- Codificar 1080p con `medium` suele ir a ~0.3-1.0x en tiempo real. Para
  pruebas rapidas usa `veryfast` o `ultrafast`.
