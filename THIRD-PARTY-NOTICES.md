# 第三方组件与数据来源声明 / Third-Party Notices

本文件列出 KMP 分发物中包含的第三方代码、模型与数据，以及各自的许可条款。
**发布二进制或源码时本文件必须一并分发。**

---

## 1. 词典数据（`src-tauri/resources/kmp-wn.db`）

发行版 `kmp-wn.db` 是一个 SQLite 词库，由以下几个上游数据源构建而成。
**这是本项目许可义务最重的部分**，再分发时必须满足下列全部条件。

| 数据源 | 用途 | 许可 | 义务 |
|---|---|---|---|
| **CC-CEDICT** | 中英对照释义（199,736 条释义 / 554,289 条英文→中文倒排） | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) | **署名 + 相同方式共享** |
| **CILI 1.0**（Collaborative Interlingual Index） | 跨语言索引（117,659 个 ILI） | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | 署名 |
| **OMW-CMN 2.0**（Open Multilingual WordNet 中文部分） | 中文词网（42,300 概念 / 63,339 词） | 随包 LICENSE（WordNet 式许可） | 保留版权声明 |
| **jieba** 词典 | 中文词频（349,045 词） | [MIT](https://github.com/fxsjy/jieba/blob/master/LICENSE) | 保留版权声明 |

### ⚠ CC BY-SA 4.0 的相同方式共享（ShareAlike）义务

`kmp-wn.db` 属于 CC-CEDICT 的**衍生作品**（改编数据库）。因此：

- 本项目**代码**依 PolyForm Noncommercial 1.0.0 授权，**不覆盖** `kmp-wn.db`；
- `kmp-wn.db` 及其衍生版本按 **CC BY-SA 4.0** 分发；
- 你若再分发修改过的 `kmp-wn.db`，必须以 CC BY-SA 4.0 授权，并保留上述署名。

这两者可以并存：代码与数据是不同作品，各自适用各自的许可。

### 署名文本（CC BY-SA 4.0 §3(a)）

> 本产品包含来自 CC-CEDICT（https://cc-cedict.org/，CC BY-SA 4.0）、
> CILI 1.0（http://ili.globalwordnet.org/，CC BY 4.0）、
> Open Multilingual WordNet（https://omwn.org/）与 jieba（https://github.com/fxsjy/jieba，MIT）
> 的数据，经本项目整理、合并与结构化后存为 `kmp-wn.db`。
> 该数据库文件按 CC BY-SA 4.0 授权发布。

---

## 2. 嵌入模型（`src-tauri/resources/embed/`）

| 文件 | 说明 | 许可 |
|---|---|---|
| `model_quantized.onnx` | 基于 **BAAI/bge-small-zh-v1.5** 微调后做 int8 量化的 ONNX 模型（hidden 512 / 4 层 / 8 头 / vocab 21128，与上游同构） | 上游模型为 [MIT](https://huggingface.co/BAAI/bge-small-zh-v1.5)；本项目微调产物的许可见下 |
| `vocab.txt` | 随模型分发的 BERT 中文词表 | 同上 |
| `config.json` | 模型结构配置 | 同上 |
| `onnxruntime.dll` | ONNX Runtime 1.20.1 运行库 | [MIT](https://github.com/microsoft/onnxruntime/blob/main/LICENSE) |

我们基于 MIT 许可的 bge-small-zh-v1.5 做了领域微调与量化，**微调后的模型权重仍按 MIT 授权发布**
（MIT 允许衍生作品改用其他条款，但我们选择保持宽松，以便任何人复用）。

---

## 3. 前端依赖（`package.json` / `pnpm-lock.yaml`）

完整清单见 lockfile。以下为许可上需要特别注意的项：

| 包 | 许可 | 备注 |
|---|---|---|
| `xlsx`（SheetJS） | Apache-2.0 | **不走 npm registry**，从 `https://cdn.sheetjs.com/xlsx-0.20.3/xlsx-0.20.3.tgz` 安装。SheetJS 已迁出 npm，构建时需要网络可访问该 CDN |
| `pdfjs-dist` | Apache-2.0 | 分发时保留 `wasm/jbig2_nowasm_fallback.js` 等资产 |
| `epubjs` | BSD-2-Clause | |
| `katex` | MIT | |
| `markdown-it` / `highlight.js` / `jszip` / `docx-preview` / `pptx-preview` | MIT | |
| `@tauri-apps/api` | Apache-2.0 OR MIT | |

## 4. Rust 依赖（`src-tauri/Cargo.toml` / `Cargo.lock`）

主要项：`tauri`（Apache-2.0 OR MIT）、`rusqlite`（MIT，bundled SQLite 为 Public Domain）、
`reqwest`（Apache-2.0 OR MIT）、`tokio`（MIT）、`ort`（Apache-2.0 OR MIT）、
`windows-sys`（Apache-2.0 OR MIT）、`image`（Apache-2.0 OR MIT）。

### vendored 补丁：`src-tauri/vendor/wry`

本项目对 `wry` 0.55.1 打了一个 **Android 多 webview 修复补丁**，通过 `[patch.crates-io]` 生效。
该补丁**仅影响 Android 目标**的 IPC 路由，Windows 侧行为不变。

> 上游 wry 为 Apache-2.0 OR MIT。修改后的副本继续沿用双许可，
> 修改内容见 `src-tauri/vendor/wry/src/android/`。

---

## 5. 图标与素材

- `src/assets/imgs/newtouchcode-logo.png` —— 第三方合作方标识，**随项目一同公开分发前请确认授权**。
  若无法确认，删除该文件并移除引用即可，不影响功能。
- `src-tauri/icons/` —— 本项目自有图标。
- `docs/screenshots/` —— 本项目界面截图，随文档一并公开。

---

## 6. 如何自行重建 `kmp-wn.db`

`kmp-wn.db` 未随源码仓库分发（36.6 MB，超出常规仓库体积），改为 Release 附件提供。
如果你希望自行从上游数据构建，见 `docs/BUILD.md` 中「资源文件」一节。
上游数据的获取方式与许可条款同本文第 1 节。
