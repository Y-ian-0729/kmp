**中文** · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [ไทย](README.th.md) · [Deutsch](README.de.md) · [Español](README.es.md) · [Français](README.fr.md)

# KMP · 哪里不会点哪里

在 Windows 上圈出看不懂的公式、代码或段落，让 AI 结合画面讲解。把值得回顾的答案保存成 Markdown 卡片，以后可以从卡片回到书中原页，或在知识图谱里探索相关概念。

**[下载 Windows 版](https://github.com/Y-ian-0729/kmp/releases/latest)** · [v0.3.4 更新说明](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.4) · [报告问题](https://github.com/Y-ian-0729/kmp/issues)

> **从旧版升级前**，请确认当前使用的是原来的记忆库，完全退出 KMP，备份整个记忆库文件夹和应用数据目录（默认在 `%LOCALAPPDATA%\kmp`）。首次启动 v0.3.4 时，原有记录会与当时配置的记忆库关联。

## 快速开始

1. **安装。** 在 Windows 10（1809 或更新版本）或 Windows 11 上，从[发布页](https://github.com/Y-ian-0729/kmp/releases/latest)下载 `x64-setup.exe` 结尾的安装包。需要集中部署时可选 `.msi`。
2. **配置提问服务。** 打开「设置」，在「提问与看图」选择服务和模型，在「服务密钥」填写相应的 API 密钥。要解释图表，请选择支持图片的模型。网上搜索可不配置。
3. **试着圈一道题。** 在主对话点「圈选讲解」和「开始圈选」，10 秒内开始拖动，松开鼠标就会提交。也可以按住默认快捷键 `Alt+1` 拖动，松开快捷键提交。按 `Esc` 取消。
4. **留一张卡片。** 保存讲解后点「查看卡片」。下次复习时点「考考我」，先写出自己的答案，再展开原讲解对照。

## 从问题到复习

| 想做什么 | 怎样操作 |
| --- | --- |
| 继续追问 | 在小窗选择要引用的内容，带回主对话，编辑后再发送。回答可以停止、重试，切换页面会保留本次会话的草稿。 |
| 找回一张卡 | 按标题、关键词或结论筛选。离开有改动的卡片时，可以继续编辑、保存或放弃修改。 |
| 浏览知识图谱 | 鼠标移到圆点上可查看直接相连的内容，单击打开卡片，拖动空白处平移，滚轮缩放。关闭卡片、点空白处或按 `Esc` 可取消高亮。 |
| 读课件、做标注 | 在学习区导入 PDF、EPUB、DOCX、PPTX 或 Markdown 文件。阅读时可以加书签、做标注，下次从上次读到的位置继续。 |
| 回到书中原页 | 有来源记录的卡片会显示「回到原文」。临时查看不会覆盖阅读进度，主动翻页或继续阅读后才会更新。 |
| 复习单词 | 在语言学习模式保存词条，按复习日期回想、翻面和评分。重复保存同一个词会保留进度。 |

从其他页面的卡片进入图谱后，按 `Esc` 可以返回原卡。如果上面还开着另一张卡，先按一次 `Esc` 关掉它。卡片自测只供自己对照，不会自动评分或调整单词复习日期。

## 界面预览

| 卡片 | 知识图谱 |
| --- | --- |
| ![按知识点浏览卡片](docs/design/kmp-ui-live/cards.png) | ![查看卡片之间的联系](docs/design/kmp-ui-live/graph.png) |
| **学习区** | **阅读器** |
| ![按阅读进度整理书架](docs/design/kmp-ui-live/study.png) | ![从卡片返回资料原页](docs/design/kmp-ui-live/reader.png) |

截图使用示例资料。还可以查看[主对话](docs/design/kmp-ui-live/chat.png)、[圈选小窗](docs/design/kmp-ui-live/panel-answer.png)和[更多操作截图](docs/design/KMP-正式应用优化与验收.md)。[设计演示](docs/design/KMP-UI-Demo.html)可下载后用浏览器打开，部分设计仍在开发。

## 文件和隐私

- **卡片留在本机。** 在设置中选择记忆库文件夹，更换位置后重启生效。每个位置单独保存记录。卡片可以用 Obsidian 或普通文本编辑器打开，备份时请复制整个记忆库文件夹。
- **提问会发送内容。** 使用在线服务时，问题、选中的文字或截图以及相关上下文可能发给所选服务商。请避开密码、密钥和其他敏感内容。服务商可能收费。
- **看图、本地认字和搜索可以分别设置。** 默认开启看图，关闭本地认字和网上搜索。如果应用无法提供选中文字的位置，可以开启本地认字。开启搜索后，搜索服务商会收到检索词，短问题可能整句发送。

## 从源码运行

建议使用 Windows x64、Node.js 22 或 24、pnpm 11、稳定版 Rust 和 MSVC C++ 构建工具。打包圈选辅助程序还需要 .NET 8 SDK。安装依赖时需能访问 `cdn.sheetjs.com`。

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp
pnpm install --frozen-lockfile
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1 -Tag v0.3.1
pnpm tauri dev
```

`-Tag v0.3.1` 只指定[模型和运行库的下载位置](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.1)，源码仍在 `main`。缺少这两个文件时，相似连线等功能受限，打包脚本也会停止。安装包用户无需另行下载。

### 检查和打包

```powershell
pnpm typecheck
pnpm lint
pnpm test
pnpm audit:readme
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo test --manifest-path src-tauri/judge/Cargo.toml
pnpm build:bundle
```

安装包输出到 `src-tauri/target/release/bundle/`。详见[构建说明](docs/BUILD.md)和[贡献指南](CONTRIBUTING.md)。

### 项目结构

| 路径 | 内容 |
| --- | --- |
| `src/` | TypeScript 和 Vite 编写的主窗口、圈选小窗、图谱和阅读器 |
| `src-tauri/` | Tauri 2、Rust 桌面功能、SQLite 索引和学习记录 |
| `KmpProbe/` | Windows 圈选取词辅助程序 |
| `test/`、`tools/`、`scripts/` | 自动测试、检查工具和构建脚本 |

更多背景见[架构说明](docs/ARCHITECTURE.md)和[卡片规范](docs/card-spec/)。目前只发布 Windows 版。大量节点会影响图谱流畅度，内置相似度模型对中文以外的词汇覆盖有限。

## 许可和联系

代码以 [PolyForm Noncommercial 1.0.0](LICENSE) 公开，限非商业用途。商业授权请联系 [moyizhongchuang@outlook.com](mailto:moyizhongchuang@outlook.com)。基于 [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) 的模型权重按 MIT 许可分发，[ONNX Runtime](https://onnxruntime.ai/) 等依赖的许可见[第三方声明](THIRD-PARTY-NOTICES.md)。

功能建议或故障请提交 [Issue](https://github.com/Y-ian-0729/kmp/issues)。安全问题请按[安全报告指南](SECURITY.md)私下联系。
