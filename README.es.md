[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [ไทย](README.th.md) · [Deutsch](README.de.md) · **Español** · [Français](README.fr.md)

# KMP · Haz clic donde tengas dudas

En Windows, selecciona en la pantalla una fórmula, un fragmento de código o un párrafo para que la IA te lo explique. Guarda las respuestas útiles en tarjetas Markdown. Desde cada tarjeta puedes volver a la página del libro o explorar conceptos relacionados en el grafo de conocimiento.

**[Descargar para Windows](https://github.com/Y-ian-0729/kmp/releases/latest)** · [Novedades de la v0.3.4](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.4) · [Informar de un problema](https://github.com/Y-ian-0729/kmp/issues)

> **Antes de actualizar**, comprueba que esté seleccionada tu bóveda habitual. Cierra KMP por completo y haz una copia de seguridad de toda la carpeta de la bóveda y de la carpeta de datos de la aplicación (`%LOCALAPPDATA%\kmp` de forma predeterminada). Al iniciar la v0.3.4 por primera vez, KMP vincula tu historial a la bóveda configurada en ese momento.

## Primeros pasos

1. **Instala KMP.** Para Windows 10 (versión 1809 o posterior) o Windows 11, descarga de la [página de versiones](https://github.com/Y-ian-0729/kmp/releases/latest) el instalador cuyo nombre termina en `x64-setup.exe`. El paquete `.msi` permite distribuir la aplicación de forma centralizada.
2. **Configura el servicio de IA.** Abre «Ajustes», elige el servicio y el modelo en «Preguntas e imágenes» e introduce la clave de API correspondiente en «Claves de servicio». Para interpretar gráficos, elige un modelo que admita imágenes. La búsqueda web es opcional.
3. **Selecciona un ejercicio.** En el chat, pulsa «Explicar selección» y luego «Iniciar selección». Empieza a arrastrar el ratón en los 10 segundos siguientes. Al soltar el botón se enviará la selección. También puedes mantener pulsado el atajo predeterminado `Alt+1` mientras arrastras y soltar las teclas para enviar. Pulsa `Esc` para cancelar.
4. **Crea una tarjeta.** Guarda la explicación y pulsa «Guardada · Ver tarjeta». Cuando quieras repasar, pulsa «Ponerme a prueba», escribe tu respuesta y despliega la explicación original para compararlas.

## De la pregunta al repaso

| Objetivo | Cómo hacerlo |
| --- | --- |
| Hacer otra pregunta | Selecciona en la ventana pequeña el texto que quieras citar y llévalo al chat principal. Edita tu mensaje antes de enviarlo. Puedes detener la respuesta y volver a solicitarla. Si cambias de página, el borrador se conserva durante la sesión. |
| Encontrar una tarjeta | Filtra por título, palabra clave o conclusión. Al salir de una tarjeta modificada, puedes seguir editando, guardar los cambios o descartarlos. |
| Explorar el grafo de conocimiento | Pasa el puntero sobre un nodo para ver sus conexiones directas. Haz clic para abrir la tarjeta. Arrastra el fondo para mover el grafo y usa la rueda del ratón para ajustar el zoom. Para quitar el resaltado, cierra la tarjeta, haz clic en un espacio vacío o pulsa `Esc`. |
| Leer y anotar documentos | Importa archivos PDF, EPUB, DOCX, PPTX o Markdown en la zona de estudio. Añade marcadores y anotaciones mientras lees y retoma la lectura donde la dejaste. |
| Volver a la página del libro | Las tarjetas con una fuente registrada muestran «Ir al original». La vista previa conserva tu posición de lectura. Esta se actualiza cuando pasas de página o decides seguir leyendo. |
| Repasar vocabulario | Guarda palabras en el modo «Aprender». Cuando toque repasar, intenta recordar el significado, da la vuelta a la tarjeta y evalúa tu respuesta. Si vuelves a guardar la misma palabra, mantendrás tu progreso. |

Si entras en el grafo desde una tarjeta de otra página, pulsa `Esc` para volver a ella. Si tienes otra tarjeta abierta en el grafo, ciérrala primero con `Esc`. La autoevaluación sirve para comparar tu respuesta con la explicación. KMP no la puntúa ni modifica las fechas de repaso del vocabulario.

## Vista previa

| Tarjetas | Grafo de conocimiento |
| --- | --- |
| ![Explorar tarjetas por concepto](docs/design/kmp-ui-live/cards.png) | ![Ver las relaciones entre las tarjetas](docs/design/kmp-ui-live/graph.png) |
| **Estudio** | **Lectura** |
| ![Organizar la biblioteca según el progreso de lectura](docs/design/kmp-ui-live/study.png) | ![Volver a la página original desde una tarjeta](docs/design/kmp-ui-live/reader.png) |

Las capturas muestran datos de ejemplo. También puedes ver el [chat principal](docs/design/kmp-ui-live/chat.png), la [ventana de explicación de la selección](docs/design/kmp-ui-live/panel-answer.png) y [más capturas de la aplicación](docs/design/KMP-正式应用优化与验收.md). Descarga la [demostración interactiva](docs/design/KMP-UI-Demo.html) y ábrela en el navegador. Algunas funciones todavía están en desarrollo.

## Archivos y privacidad

- **Las tarjetas quedan guardadas en tu equipo.** Elige la carpeta de la bóveda en los ajustes. Si cambias de carpeta, reinicia la aplicación para aplicar el cambio. Cada carpeta conserva sus propios registros. Puedes abrir las tarjetas con Obsidian o con un editor de texto. Para hacer una copia de seguridad, copia la carpeta completa.
- **Al preguntar, envías contenido.** Si utilizas un servicio en línea, el proveedor que elijas puede recibir tu pregunta, el texto seleccionado o una captura de pantalla, además del contexto pertinente. Evita incluir contraseñas, claves y otros datos sensibles. El proveedor puede cobrar por el servicio.
- **La lectura de imágenes, el reconocimiento local de texto y la búsqueda web se configuran por separado.** De forma predeterminada, solo está activa la lectura de imágenes. Si una aplicación no indica la posición del texto seleccionado, puedes activar el reconocimiento local. Si activas la búsqueda web, el buscador recibirá los términos de búsqueda y, en algunos casos, la pregunta completa si es breve.

## Ejecutar desde el código fuente

Recomendamos Windows x64, Node.js 22 o 24, pnpm 11, la versión estable de Rust y las herramientas de compilación de C++ de MSVC. Para empaquetar el programa auxiliar de selección también necesitas el SDK de .NET 8. La instalación de dependencias requiere acceso a `cdn.sheetjs.com`.

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp
pnpm install --frozen-lockfile
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1 -Tag v0.3.1
pnpm tauri dev
```

La opción `-Tag v0.3.1` solo indica [dónde descargar el modelo y la biblioteca de ejecución](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.1). El código permanece en la rama `main`. Si faltan estos dos archivos, las funciones como los enlaces por similitud quedan limitadas y el script que genera los instaladores se detiene. Si usas un instalador, los archivos ya están incluidos.

### Comprobaciones y creación de instaladores

```powershell
pnpm typecheck
pnpm lint
pnpm test
pnpm audit:readme
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo test --manifest-path src-tauri/judge/Cargo.toml
pnpm build:bundle
```

Los instaladores se generan en `src-tauri/target/release/bundle/`. Consulta la [guía de compilación](docs/BUILD.md) y la [guía de contribución](CONTRIBUTING.md).

### Estructura del proyecto

| Ruta | Contenido |
| --- | --- |
| `src/` | Ventana principal, ventana de selección, grafo y lector con TypeScript y Vite |
| `src-tauri/` | Tauri 2, funciones de escritorio en Rust, índice SQLite y registros de aprendizaje |
| `KmpProbe/` | Programa auxiliar de Windows que extrae el texto de la zona seleccionada |
| `test/`, `tools/`, `scripts/` | Pruebas automatizadas, herramientas de verificación y scripts de compilación |

Encontrarás más detalles en la [descripción de la arquitectura](docs/ARCHITECTURE.md) y la [especificación de las tarjetas](docs/card-spec/). Por ahora solo se distribuye la versión para Windows. El grafo puede ralentizarse cuando hay muchos nodos. El modelo de similitud integrado tiene un vocabulario limitado en idiomas distintos del chino.

## Licencia y contacto

El código fuente está disponible bajo la licencia [PolyForm Noncommercial 1.0.0](LICENSE) para usos no comerciales. Para solicitar una licencia comercial, escribe a [moyizhongchuang@outlook.com](mailto:moyizhongchuang@outlook.com). Los pesos del modelo basado en [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) se distribuyen bajo la licencia MIT. Consulta las licencias de [ONNX Runtime](https://onnxruntime.ai/) y las demás dependencias en los [avisos de terceros](THIRD-PARTY-NOTICES.md).

Para sugerir mejoras o informar de errores, abre una [incidencia](https://github.com/Y-ian-0729/kmp/issues). Comunica los problemas de seguridad en privado siguiendo la [guía de seguridad](SECURITY.md).
