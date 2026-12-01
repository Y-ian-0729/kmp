# 第三方组件与数据来源声明 / Third-Party Notices

本文件列出 KMP 分发物中包含的第三方代码、模型与数据，以及各自的许可条款。
**发布二进制或源码时本文件必须一并分发。**

---

## 1. 嵌入模型（`src-tauri/resources/embed/`）

| 文件 | 说明 | 许可 |
|---|---|---|
| `model_quantized.onnx` | 基于 **BAAI/bge-small-zh-v1.5** 微调后做 int8 量化的 ONNX 模型（hidden 512 / 4 层 / 8 头 / vocab 21128，与上游同构） | 上游模型为 [MIT](https://huggingface.co/BAAI/bge-small-zh-v1.5)；本项目微调产物的许可见下 |
| `vocab.txt` | 随模型分发的 BERT 中文词表 | 同上 |
| `config.json` | 模型结构配置 | 同上 |
| `onnxruntime.dll` | ONNX Runtime 1.20.1 运行库 | [MIT](https://github.com/microsoft/onnxruntime/blob/main/LICENSE) |

我们基于 MIT 许可的 bge-small-zh-v1.5 做了领域微调与量化，**微调后的模型权重仍按 MIT 授权发布**
（MIT 允许衍生作品改用其他条款，但我们选择保持宽松，以便任何人复用）。

---

## 2. 前端依赖（`package.json` / `pnpm-lock.yaml`）

完整清单见 lockfile。以下为许可上需要特别注意的项：

| 包 | 许可 | 备注 |
|---|---|---|
| `xlsx`（SheetJS） | Apache-2.0 | **不走 npm registry**，从 `https://cdn.sheetjs.com/xlsx-0.20.3/xlsx-0.20.3.tgz` 安装。SheetJS 已迁出 npm，构建时需要网络可访问该 CDN |
| `pdfjs-dist` | Apache-2.0 | 分发时保留 `wasm/jbig2_nowasm_fallback.js` 等资产 |
| `epubjs` | BSD-2-Clause | |
| `katex` | MIT | |
| `markdown-it` / `highlight.js` / `jszip` / `docx-preview` / `pptx-preview` | MIT | |
| `@tauri-apps/api` | Apache-2.0 OR MIT | |

## 3. Rust 依赖（`src-tauri/Cargo.toml` / `Cargo.lock`）

主要项：`tauri`（Apache-2.0 OR MIT）、`rusqlite`（MIT，bundled SQLite 为 Public Domain）、
`reqwest`（Apache-2.0 OR MIT）、`tokio`（MIT）、`ort`（Apache-2.0 OR MIT）、
`windows-sys`（Apache-2.0 OR MIT）、`image`（Apache-2.0 OR MIT）。

### vendored 补丁：`src-tauri/vendor/wry`

本项目对 `wry` 0.55.1 打了一个 **Android 多 webview 修复补丁**，通过 `[patch.crates-io]` 生效。
该补丁**仅影响 Android 目标**的 IPC 路由，Windows 侧行为不变。

> 上游 wry 为 Apache-2.0 OR MIT。修改后的副本继续沿用双许可，
> 修改内容见 `src-tauri/vendor/wry/src/android/`。

---

## 4. 图标与素材

- `src-tauri/icons/` —— 本项目自有图标。
- `docs/screenshots/` —— 本项目界面截图，随文档一并公开。
