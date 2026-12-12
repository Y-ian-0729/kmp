[中文](README.md) · **English** · [日本語](README.ja.md) · [한국어](README.ko.md) · [ไทย](README.th.md) · [Deutsch](README.de.md) · [Español](README.es.md) · [Français](README.fr.md)

# KMP · Wherever You Get Stuck (哪里不会点哪里)

> Capture a chunk of content on screen you don't understand, it reads it for you, and turns what it learned into a library of cards that belongs to you.

KMP is a **personal learning assistant for the Windows desktop**. You drag a box around any region of the screen — a lecture slide, a PDF, code in your IDE, a paragraph of English, a chart —
it captures the content of that region (screenshot OCR / accessibility tree / clipboard), hands it to an LLM for a streamed explanation,
then organizes the explanation into structured "cognitive cards" that get written into your Obsidian vault, and automatically builds a link graph between the cards.

**This is not a faster search box.** The core bet is this: **what you've learned should stay in your own files, not on someone else's server.**
Cards are plain Markdown, the vault is your own folder — open it in any editor, back it up with any tool, whenever you want.

> ⚠️ **License note**: this project is **source-available**, under
> [PolyForm Noncommercial 1.0.0](LICENSE) — personal use, modification and redistribution are allowed, **any commercial use is not**.
> It is not "open source software" as defined by the OSI. See the [License](#license) section.

---

## Interface

| Main window · Chat | Main window · Empty state |
|---|---|
| ![main window](docs/screenshots/chat.png) | ![empty state](docs/screenshots/empty.png) |

| Reader · Dark | Reader · Image annotations |
|---|---|
| ![reader dark](docs/screenshots/reader-dark.png) | ![image annotations](docs/screenshots/reader-img-handles.png) |

---

## What It Actually Does

```
capture  →  gather context  →  LLM streamed explanation  →  write to card  →  into the vault  →  graph
   ↑                                                                                                 ↓
   └────────────────────────  cards feed retrieval for the next explanation  ←───────────────────────┘
```

1. **Capture**: bring it up with a global hotkey, drag a box, done. Three modes (rectangle / paragraph / element), with a highlighter and a live preview while dragging.
2. **Gather context**: it prefers the UI Automation tree to get the **real text** (more accurate than OCR and free); only if that fails does it fall back to screenshot + PaddleOCR,
   and to the clipboard after that. Three sources, degrading by reliability — and **it always tells you which one it used**.
3. **Explanation**: SSE streaming output, rendered token by token, interruptible at any time.
4. **Cards**: when the explanation ends, it gets structured per the card spec — title / one-sentence conclusion / key points expanded / code blocks / related terms.
   For why this structure, and how much to write in each section, see [`docs/card-spec/`](docs/card-spec/).
5. **Writing**: written straight into the Obsidian vault you point it at (plain Markdown + frontmatter), with filename collisions de-duplicated automatically.
6. **Graph**: nodes and edges grow out of the cards' keywords and subject tags; click a node and you're back at the card itself.

There's also: a built-in reader (PDF / EPUB / DOCX / PPTX / Markdown, with annotations, two-page spreads and zoom),
study (spaced repetition, progress, bookmarks), and export (Anki / Markdown / images).

---

## License

**Code**: PolyForm Noncommercial 1.0.0 (see [LICENSE](LICENSE))

- ✅ Personal learning, research, experiments, hobby projects — use it, change it, redistribute it freely
- ✅ Use by schools, non-profits, government agencies and other non-commercial organizations
- ❌ **Any commercial use** (including production use inside a company, turning it into a SaaS, shipping it alongside a commercial product, or offering paid support)
- ❌ Commercial use needs a separate license — please open an issue to contact the author

**Data and models**: the embedding model is distributed under **MIT**, and the two licenses **do not cover each other**.
The full list is in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

---

## Quick Start

### Download an Installer

Don't want to set up a toolchain? Grab an installer from **[Releases → latest](https://github.com/Y-ian-0729/kmp/releases/latest)**.

| File | Notes |
|---|---|
| `KMP_0.3.2_x64-setup.exe` | Recommended. Double-click; installs per-user, no admin rights needed |
| `KMP_0.3.2_x64_en-US.msi` | For MSI deployment / Group Policy / silent install |

Building from source is described below.

### Requirements

| Dependency | Version | Notes |
|---|---|---|
| Windows | 10 1809+ / 11 | Windows only for now (relies on UI Automation, screen capture, global hotkeys) |
| Node.js | ≥ 20 | dependencies managed with pnpm |
| pnpm | 11.x | `corepack enable` is enough |
| Rust | ≥ 1.77 | install the stable toolchain with `rustup`; MSVC build tools required |
| .NET SDK | 8.0 | only needed to build the capture probe (`KmpProbe`); day-to-day development can skip it |

### Build

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp

# 1) Frontend dependencies (note: xlsx installs from the official SheetJS CDN, so cdn.sheetjs.com must be reachable)
pnpm install

# 2) Fetch runtime resources (embedding model / ONNX runtime, ~40 MB total)
#    These files are not in git; download them from the Release assets
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1

# 3) Run in development
pnpm tauri dev

# 4) Package the installers (msi / nsis, output in src-tauri/target/release/bundle/)
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

> **What happens if the resource files are missing?** Features like semantic similarity are **silently switched off**; everything else works as usual.
> The app won't crash, but it will be missing part of its capabilities — so don't skip step 2.
> `scripts/build-release.ps1` checks both files before packaging and refuses to build if either is missing.

You can also just use `start-kmp.cmd`: it installs dependencies, builds the frontend, compiles Rust incrementally, prints the commit this build came from, then launches the binary it just built.

### Configure the API Key

After the first launch, open **settings → analyze model / retrieval service**:

- **Analyze model** (who looks at the image and talks after a capture): DeepSeek, OpenAI-compatible endpoints, etc.
- **Retrieval service** (web search to supplement context): Bocha and others

Keys are stored locally; on Windows they're encrypted with DPAPI before they hit disk, and are **never** written to any log or config file in plain text.

---

## Tech Stack

| Layer | Choice | Why |
|---|---|---|
| Shell | Tauri 2 | ~10 MB installer, no Chromium to carry around |
| Backend | Rust | needs to call Win32 directly (UI Automation / hotkeys / screen capture), and needs low-latency streaming |
| Frontend | Vanilla TypeScript + Vite | no framework. The UI state is complex but the render path is simple; a framework's payoff doesn't cover its debugging cost |
| Data | SQLite | card index, study progress; single file, easy to back up, no server needed |
| Card storage | Plain Markdown files | users can walk away at any time. This is a product promise, not an implementation detail |

Architecture details are in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

---

## Project Layout

```
src/                 frontend (vanilla TS)
  app/               main window, reader, graph, study
  lab/               component playground (not shipped in builds)
  selftest/          frontend self-test scripts
  styles.css         global styles and design tokens
  assets/            icons and static assets
src-tauri/           Rust backend
  src/               command layer (#[tauri::command]) and feature modules
  judge/             standalone crate: judging / quality evaluation tooling
  vendor/wry/        wry's Android multi-webview patch ([patch.crates-io])
  android-keystore/  Android-side DPAPI equivalent (kept, not shipped)
  resources/         runtime resources (large files not in the repo, see above)
KmpProbe/            C# capture probe (reads the UI Automation tree)
docs/                architecture, card spec, screenshots
  ARCHITECTURE.md    describes the current state; read it before changing code
  BUILD.md           full steps and pitfalls for building from source
  card-spec/         structural spec for cognitive cards
tools/               audit and build scripts
scripts/             resource download, packaging, install scripts
test/                frontend unit tests (vitest)
```

---

## Development

```powershell
pnpm dev            # frontend only (vite, port 1420)
pnpm tauri dev      # frontend + Rust together
pnpm test           # vitest
pnpm lint           # eslint
npx tsc --noEmit    # type check

cd src-tauri; cargo test --lib    # Rust unit tests
```

Read [`CONTRIBUTING.md`](CONTRIBUTING.md) before making changes.

---

## Known Limitations

- **Windows only.** Some of the Android tablet code stays in the repo (`src-tauri/android-keystore/` and the `vendor/wry/` patch),
  but there's no installer for it and no guarantee it builds.
- Capture's text extraction relies on UI Automation, and **doesn't work for Electron apps or some games** (it falls back to OCR).
- Graph layout gets noticeably janky past ~800 nodes.

---

## Credits

- [TAURI](https://tauri.app/) — shell and IPC
- [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) — base embedding model
- [ONNX Runtime](https://onnxruntime.ai/) — local inference

---

## Contact

- Bugs / feature requests: open an [Issue](https://github.com/Y-ian-0729/kmp/issues)
- Security issues: **don't** open a public issue, see [SECURITY.md](SECURITY.md)
- Commercial licensing: moyizhongchuang@outlook.com
