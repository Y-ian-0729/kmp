[中文](README.md) · **English** · [日本語](README.ja.md) · [한국어](README.ko.md) · [ไทย](README.th.md) · [Deutsch](README.de.md) · [Español](README.es.md) · [Français](README.fr.md)

# KMP · Learn from your screen

Select a formula, a snippet of code, or a paragraph on your Windows desktop and ask AI to explain what you see. Save useful explanations as Markdown cards. When you review a card, you can jump back to the page you were reading or explore related ideas in the knowledge graph.

**[Download for Windows](https://github.com/Y-ian-0729/kmp/releases/latest)** · [What’s new in v0.3.4](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.4) · [Report an issue](https://github.com/Y-ian-0729/kmp/issues)

> **Before upgrading**, make sure KMP is using your original vault. Quit KMP completely and back up both the vault folder and the application data folder (by default, `%LOCALAPPDATA%\kmp`). The first time you run v0.3.4, KMP links your existing records to the vault configured at that time.

## Quick start

1. **Install KMP.** On Windows 10 version 1809 or later, or Windows 11, download the installer ending in `x64-setup.exe` from [Releases](https://github.com/Y-ian-0729/kmp/releases/latest). Choose the `.msi` for managed deployments.
2. **Connect an AI service.** Open Settings, choose a provider and model under **Questions and images**, then enter the API key under **Service keys**. For charts or diagrams, choose a model that accepts images. Web search is optional.
3. **Select a problem.** In the main chat, click **Explain a selection** and then **Start selection**. Start dragging within 10 seconds and release the mouse to send. Alternatively, hold the default shortcut `Alt+1` while dragging and release the shortcut to send. Press `Esc` to cancel.
4. **Save a card.** Save the explanation and click **View card**. Next time, choose **Quiz me**, write down what you remember, then reveal the explanation to check your answer.

## From questions to review

| Goal | How it works |
| --- | --- |
| Ask a follow-up | Select a passage in the small window and bring it into the main chat. Edit it before sending. You can stop or retry a response. Drafts survive page changes during the session. |
| Find a card | Filter by title, keyword, or conclusion. When you leave a card with unsaved edits, you can keep editing, save, or discard your changes. |
| Explore the graph | Hover over a node to see its direct connections. Click to open the card, drag empty space to pan, and scroll to zoom. Close the card, click empty space, or press `Esc` to clear the highlight. |
| Study a document | Import PDF, EPUB, DOCX, PPTX, or Markdown files into your study library. Add bookmarks and annotations as you read, then pick up where you left off. |
| Revisit a page | Cards with a recorded source offer **Go to source**. A quick look preserves your reading position. Turning the page or choosing to continue reading updates it. |
| Review vocabulary | Save words in language mode. When a word is due, recall it, flip the card, and rate your answer. Saving the same word again preserves your progress. |

If you entered the graph from a card on another page, press `Esc` to go back. If another card is open, press `Esc` once to close it first. **Quiz me** lets you check your own answer and leaves scores and vocabulary review dates unchanged.

## Screenshots

| Cards | Knowledge graph |
| --- | --- |
| ![Browse cards by topic](docs/design/kmp-ui-live/cards.png) | ![Explore connections between cards](docs/design/kmp-ui-live/graph.png) |
| **Study library** | **Reader** |
| ![Organize books by reading progress](docs/design/kmp-ui-live/study.png) | ![Return to the original page from a card](docs/design/kmp-ui-live/reader.png) |

The screenshots use sample data. See the [main chat](docs/design/kmp-ui-live/chat.png), [selection window](docs/design/kmp-ui-live/panel-answer.png), and [more examples](docs/design/KMP-正式应用优化与验收.md). Download the [interactive design demo](docs/design/KMP-UI-Demo.html) and open it in a browser to preview features still in development.

## Files and privacy

- **Cards stay on your computer.** Choose a vault folder in Settings. Restart KMP to switch folders. Each vault keeps separate records. Open the cards in Obsidian or any text editor. Copy the entire vault folder to back up its files.
- **Online services receive content.** Your provider may receive your question, selected text or screenshot, and related context. Keep passwords, API keys, and other sensitive material out of your selections. Provider charges may apply.
- **Image input, local text recognition, and web search have separate switches.** Image input is on by default. Local OCR and web search start off. If an app cannot report where selected text appears, try local OCR. With search enabled, the search provider receives search terms, which may include a short question in full.

## Run from source

We recommend Windows x64, Node.js 22 or 24, pnpm 11, stable Rust, and the MSVC C++ build tools. Packaging the selection helper also requires the .NET 8 SDK. Dependency installation needs access to `cdn.sheetjs.com`.

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp
pnpm install --frozen-lockfile
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1 -Tag v0.3.1
pnpm tauri dev
```

`-Tag v0.3.1` selects the [release hosting the model and runtime](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.1). Your checkout stays on `main`. Without these two files, features such as similarity links are limited and the packaging script stops. The Windows installers include both files.

### Checks and packaging

```powershell
pnpm typecheck
pnpm lint
pnpm test
pnpm audit:readme
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo test --manifest-path src-tauri/judge/Cargo.toml
pnpm build:bundle
```

Installers appear in `src-tauri/target/release/bundle/`. See the [build guide](docs/BUILD.md) and [contributing guide](CONTRIBUTING.md).

### Project layout

| Path | Contents |
| --- | --- |
| `src/` | Main window, selection window, graph, and reader built with TypeScript and Vite |
| `src-tauri/` | Tauri 2 and Rust desktop features, SQLite indexes, and study records |
| `KmpProbe/` | Windows helper for extracting selected text |
| `test/`, `tools/`, `scripts/` | Automated tests, checks, and build scripts |

See the [architecture notes](docs/ARCHITECTURE.md) and [card format](docs/card-spec/). We currently ship Windows builds only. Large graphs can slow down, and the built-in similarity model has limited coverage of languages other than Chinese.

## License and contact

The source code is available for noncommercial use under [PolyForm Noncommercial 1.0.0](LICENSE). For commercial licensing, contact [moyizhongchuang@outlook.com](mailto:moyizhongchuang@outlook.com). The model weights based on [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) are distributed under MIT. See [third-party notices](THIRD-PARTY-NOTICES.md) for [ONNX Runtime](https://onnxruntime.ai/) and other dependencies.

Use [Issues](https://github.com/Y-ian-0729/kmp/issues) for bug reports and feature requests. Please report security concerns privately using the [security policy](SECURITY.md).
