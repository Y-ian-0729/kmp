[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [ไทย](README.th.md) · [Deutsch](README.de.md) · **Español** · [Français](README.fr.md)

# KMP · Haz clic donde no entiendas

> Delimita en la pantalla un fragmento que no entiendas, la aplicación lo interpreta por ti y convierte ese conocimiento en tu propia biblioteca de tarjetas.

KMP es un **asistente personal de aprendizaje para el escritorio de Windows**. Delimitas en pantalla cualquier región — diapositivas de clase, un PDF, código del IDE, un párrafo en inglés, un gráfico —
la aplicación extrae el contenido de esa región (OCR de la captura / árbol de accesibilidad / portapapeles), lo entrega a un modelo grande que explica en streaming,
y después organiza el resultado en «tarjetas de conocimiento» estructuradas que escribe en tu bóveda de Obsidian, creando además de forma automática un grafo de relaciones entre las tarjetas.

**No es un buscador más rápido.** Su apuesta central es que **el conocimiento aprendido debe quedarse en tus propios archivos y no en el servidor de otra persona.**
Las tarjetas son Markdown puro, la bóveda es tu propia carpeta y puedes abrirla en cualquier editor o respaldarla con cualquier herramienta en cualquier momento.

> ⚠️ **Aviso de licencia**: este proyecto es **source-available (código disponible)** y se distribuye bajo
> [PolyForm Noncommercial 1.0.0](LICENSE) — permite el uso personal, la modificación y la distribución, y **prohíbe cualquier uso comercial**.
> No es «software de código abierto» según la definición de la OSI. Consulta la sección [Licencia](#licencia).

---

## Interfaz

| Interfaz principal · chat | Interfaz principal · estado vacío |
|---|---|
| ![Interfaz principal](docs/screenshots/chat.png) | ![Estado vacío](docs/screenshots/empty.png) |

| Lector · modo oscuro | Lector · anotación de imágenes |
|---|---|
| ![Lector en modo oscuro](docs/screenshots/reader-dark.png) | ![Anotación de imágenes](docs/screenshots/reader-img-handles.png) |

---

## Qué hace exactamente

```
captura en pantalla  →  obtener contexto  →  explicación del LLM en streaming  →  escribir la tarjeta  →  entrar en la bóveda  →  grafo
      ↑                                                                                                                               ↓
      └───────────────────────────────  la tarjeta alimenta la recuperación de la próxima explicación  ←──────────────────────────────┘
```

1. **Captura**: se invoca con un atajo global y basta con arrastrar un rectángulo. Tres modos (rectángulo / párrafo / elemento), con resaltador y vista previa en tiempo real durante el arrastre.
2. **Obtención del contexto**: se lee primero el árbol de UI Automation para conseguir el **texto real** (más preciso que el OCR y gratuito); solo si no está disponible se recurre a la captura + PaddleOCR,
   y en último término al portapapeles. Las tres fuentes se degradan por fiabilidad y **siempre se indica cuál se ha utilizado**.
3. **Explicación**: salida en streaming por SSE, mostrada carácter a carácter y interrumpible en cualquier momento.
4. **Tarjeta**: al terminar la explicación, el resultado se estructura según la especificación de tarjetas — título / conclusión en una frase / desarrollo por puntos / bloques de código / términos relacionados.
   Por qué esta estructura y cuánto texto debe llevar cada sección, en [`docs/card-spec/`](docs/card-spec/).
5. **Persistencia**: se escribe directamente en la bóveda de Obsidian que indiques (Markdown puro + frontmatter); los conflictos de nombre de archivo se deduplican automáticamente.
6. **Grafo**: los nodos y las aristas surgen de las palabras clave y las etiquetas de materia de las tarjetas; al pulsar un nodo se vuelve a la tarjeta correspondiente.

Además incluye: lector integrado (PDF / EPUB / DOCX / PPTX / Markdown, con anotaciones, doble página y zoom),
zona de estudio (repaso espaciado, progreso, marcadores) y exportación (Anki / Markdown / imágenes).

---

## Licencia

**Código**: PolyForm Noncommercial 1.0.0 (ver [LICENSE](LICENSE))

- ✅ Aprendizaje personal, investigación, experimentación y proyectos de aficionado — úsalo, modifícalo y distribúyelo libremente
- ✅ Uso por parte de escuelas, organizaciones sin ánimo de lucro, organismos públicos y otras instituciones no comerciales
- ❌ **Cualquier uso comercial** (incluido el uso en entornos de producción internos de una empresa, la conversión en SaaS, la distribución junto a un producto comercial o la oferta de soporte de pago)
- ❌ El uso comercial requiere una autorización aparte — abre un issue para contactar con el autor

**Datos y modelos**: el modelo de embeddings se distribuye bajo **MIT** y **no queda cubierto** por la licencia del código.
La lista completa está en [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

---

## Inicio rápido

### Descarga directa

¿No quieres preparar un entorno de compilación? Descarga un instalador desde **[Releases → última versión](https://github.com/Y-ian-0729/kmp/releases/latest)**.

| Archivo | Nota |
|---|---|
| `KMP_0.3.2_x64-setup.exe` | Recomendado. Doble clic; se instala en el perfil del usuario, sin permisos de administrador |
| `KMP_0.3.2_x64_en-US.msi` | Para despliegue MSI / directivas de grupo / instalación silenciosa |

La compilación desde el código fuente está más abajo.

### Requisitos del entorno

| Dependencia | Versión | Notas |
|---|---|---|
| Windows | 10 1809+ / 11 | Por ahora solo se admite Windows (depende de UI Automation, captura de pantalla y atajos globales) |
| Node.js | ≥ 20 | Las dependencias se gestionan con pnpm |
| pnpm | 11.x | Basta con `corepack enable` |
| Rust | ≥ 1.77 | Instala la toolchain stable con `rustup`; requiere MSVC build tools |
| .NET SDK | 8.0 | Solo se necesita para empaquetar la «sonda de captura» (`KmpProbe`); en el desarrollo diario puede omitirse |

### Compilación

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp

# 1) dependencias del frontend (atención: xlsx se instala desde el CDN oficial de SheetJS, hace falta acceso a cdn.sheetjs.com)
pnpm install

# 2) descargar los recursos de ejecución (modelo de embeddings / runtime de ONNX, ~40 MB en total)
#    estos archivos no están en git; se descargan de los adjuntos de Release
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1

# 3) ejecutar en modo desarrollo
pnpm tauri dev

# 4) empaquetar el instalador (msi / nsis; los artefactos quedan en src-tauri/target/release/bundle/)
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

> **¿Qué ocurre si faltan los archivos de recursos?** Las funciones de similitud semántica se **desactivan en silencio** y el resto sigue funcionando con normalidad.
> La aplicación no se cae, pero pierde parte de sus capacidades — por eso no conviene saltarse el paso 2.
> `scripts/build-release.ps1` verifica ambos archivos antes de empaquetar y rechaza la compilación si falta alguno.

También se puede usar directamente `start-kmp.cmd`: instala las dependencias, compila el frontend, recompila Rust de forma incremental, imprime el commit de esta compilación y luego arranca el binario recién generado.

### Configurar la API Key

Tras el primer arranque, entra en **Ajustes → modelo de análisis / servicio de recuperación**:

- **Modelo de análisis** (quién mira la imagen y explica después de la captura): DeepSeek, endpoints compatibles con OpenAI, etc.
- **Servicio de recuperación** (búsqueda en línea para complementar el contexto): Bocha y similares

La clave se guarda en local; en Windows se cifra con DPAPI antes de escribirse en disco y **nunca** aparece en claro en registros ni en archivos de configuración.

---

## Stack técnico

| Capa | Elección | Por qué |
|---|---|---|
| Envoltorio | Tauri 2 | Instalador de ~10 MB, sin arrastrar un Chromium |
| Backend | Rust | Necesita llamar directamente a Win32 (UI Automation / atajos / captura de pantalla) y transmitir en streaming con baja latencia |
| Frontend | TypeScript nativo + Vite | Sin framework. El estado de la interfaz es complejo pero la ruta de renderizado es simple; el beneficio del framework no compensa su coste de depuración |
| Datos | SQLite | Índice de tarjetas y progreso de estudio; archivo único, respaldable, sin necesidad de servidor |
| Almacenamiento de tarjetas | Archivos Markdown puros | El usuario puede irse en cualquier momento. Es una promesa del producto, no un detalle de implementación |

Los detalles de la arquitectura están en [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

---

## Estructura de directorios

```
src/                 frontend (TS nativo)
  app/               interfaz principal, lector, grafo, zona de estudio
  lab/               banco de pruebas de componentes (no se publica con el paquete)
  selftest/          scripts de autodiagnóstico del frontend
  styles.css         estilos globales y tokens de diseño
  assets/            iconos y recursos estáticos
src-tauri/           backend en Rust
  src/               capa de comandos (#[tauri::command]) y módulos de cada función
  judge/             crate independiente: herramientas de puntuación / evaluación de calidad
  vendor/wry/        parche de wry para múltiples webviews en Android ([patch.crates-io])
  android-keystore/  equivalente de DPAPI en el lado Android (se conserva, no se publica)
  resources/         recursos de ejecución (los archivos grandes no entran en el repositorio, ver arriba)
KmpProbe/            sonda de captura en C# (obtiene el árbol de UI Automation)
docs/                arquitectura, especificación de tarjetas, capturas de pantalla
  ARCHITECTURE.md    descripción del estado actual; léelo antes de cambiar código
  BUILD.md           pasos completos y trampas de compilar desde el código fuente
  card-spec/         especificación estructural de las tarjetas de conocimiento
tools/               scripts de auditoría y compilación
scripts/             scripts de descarga de recursos, empaquetado e instalación
test/                pruebas unitarias del frontend (vitest)
```

---

## Desarrollo

```powershell
pnpm dev            # solo el frontend (vite, puerto 1420)
pnpm tauri dev      # frontend + Rust a la vez
pnpm test           # vitest
pnpm lint           # eslint
npx tsc --noEmit    # comprobación de tipos

cd src-tauri; cargo test --lib    # pruebas unitarias de Rust
```

Antes de modificar nada, se recomienda leer [`CONTRIBUTING.md`](CONTRIBUTING.md).

---

## Limitaciones conocidas

- **Solo Windows.** Parte del código de la versión para tablet Android se conserva en el repositorio (el parche de `src-tauri/android-keystore/` y `vendor/wry/`),
  pero no se publica instalador ni se garantiza que compile.
- La extracción de texto de la captura depende de UI Automation y **no funciona con aplicaciones Electron ni con algunos juegos** (se degrada a OCR).
- El diseño del grafo se vuelve notablemente lento con más de ~800 nodos.

---

## Agradecimientos

- [TAURI](https://tauri.app/) — envoltorio e IPC
- [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) — base del modelo de embeddings
- [ONNX Runtime](https://onnxruntime.ai/) — inferencia local

---

## Contacto

- Errores / sugerencias de funciones: abre un [Issue](https://github.com/Y-ian-0729/kmp/issues)
- Problemas de seguridad: **no** abras un issue público, consulta [SECURITY.md](SECURITY.md)
- Licencia comercial: moyizhongchuang@outlook.com
