# 贡献指南

感谢你愿意帮忙。这个项目由个人维护，所以下面几条不是形式主义 —— 它们直接决定了你的改动能不能被合并。

## 先读这个

1. [`README.md`](README.md) —— 项目做什么、怎么构建
2. [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) —— 后端模块与数据流
3. [`docs/card-spec/card-spec.yaml`](docs/card-spec/card-spec.yaml) —— 卡片结构规范
4. [`LICENSE`](LICENSE) —— **提交 PR 即表示你同意你的贡献以 PolyForm Noncommercial 1.0.0 授权**

## 许可前提（重要）

本项目是 **source-available**，不是 OSI 开源。这意味着：

- 你的贡献会被用于一个**禁止商业用途**的项目；
- 提交 PR 时请确认你有权这么做（没有从别处拷来 GPL/AGPL 代码）；
- **不要**引入 GPL / AGPL / SSPL 等强 copyleft 依赖 —— 它们与本项目的分发条款冲突。

## 开发环境

```powershell
pnpm install --frozen-lockfile
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1 -Tag v0.3.1
pnpm tauri dev
```

模型和 ONNX 运行库共约 40 MB，托管在 [v0.3.1 的发布附件](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.1)。参数 `-Tag` 只影响资源下载。缺少它们时，相似连线功能受限，发布脚本会停止打包。

## 提交前必须跑

```powershell
npx tsc --noEmit     # 类型检查，必须 0 错
pnpm lint            # eslint
pnpm test            # vitest
cd src-tauri; cargo test --lib
```

CI 会跑同样的四项。**不要**在 PR 里顺手「修好」无关的既有警告 —— 那会让 diff 无法审阅。

## 代码风格

- **注释写「为什么」，不写「是什么」。** 这个项目里几乎所有非常规写法旁边都有一行解释踩过的坑，
  请保持这个习惯。`// 这里加锁是因为……` 有价值，`// 加锁` 没有。
- 前端使用原生 TypeScript，**不引入 UI 框架**。目录和技术选型见 [README](README.md#项目结构)。
- Rust 侧不要用 `unwrap()` 处理可能失败的 I/O；错误要能走到用户可见的提示里。
- 中文注释与中文 UI 文案是项目现状，**继续用中文没问题**，不需要翻译成英文。
- 注释里出现「master」指的是项目作者本人在评审中给出的决定（如 `// master 拍板：面板必须能拖动`）。
  这些注释记录的是「为什么代码长这样」，**请保留，不要批量删除** —— 它们比代码本身更难重建。

## 提交信息

```
<type>(<scope>): <一句话说明>

<可选：为什么要这么改>
```

`type`：`feat` / `fix` / `chore` / `docs` / `test` / `refactor` / `perf`。
`scope` 用模块名，如 `reader`、`graph`、`concept`、`settings`。

## PR 要求

- 一个 PR 只做一件事。混着重构和修 bug 的 PR 会被要求拆开。
- 行为变更要说明**怎么验证的**（截图、录像、测试用例，任何一种都行）。
- UI 改动附前后对比截图。
- 新功能请先开 issue 讨论，避免写完才发现方向不对。

## 不要提交的东西

`.gitignore` 已经覆盖了大部分，但特别注意：

- **任何 API Key、token、密码**。项目历史里曾经泄漏过 key，代价很大。
- `src-tauri/target/`、`node_modules/`、`dist/`
- 个人知识库内容（`knowledge-vault/`）
- 运行时资源大文件（`*.onnx`、`onnxruntime.dll`）—— 走 Release 附件
- 编辑器临时文件、`.bak`、调试截图

## 报告问题

开 issue 时请提供：Windows 版本、应用里显示的构建 commit（托盘悬停或日志首行可见）、
复现步骤、期望行为、实际行为。涉及圈选/OCR 的问题请附截图。

安全问题**不要**开公开 issue，见 [`SECURITY.md`](SECURITY.md)。
