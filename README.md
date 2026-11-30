# KMP · 哪里不会点哪里

> 在屏幕上圈一段看不懂的内容，它替你读懂，并把知识沉淀成你自己的卡片库。

KMP 是一个 **Windows 桌面端个人学习助手**。你在屏幕上框选任意一块区域 —— 课件、PDF、IDE 里的代码、一段英文、一张图表 ——
它抓取那块区域的内容（截图 OCR / 无障碍树 / 剪贴板），交给大模型流式讲解，
再把讲解结果整理成结构化「认知卡片」写进你的 Obsidian 知识库，并自动建立卡片之间的关联图谱。

**这不是一个更快的搜索框。**它的核心赌注是：**学过的知识应该留在自己的文件里，而不是留在别人的服务器上。**
卡片是纯 Markdown，Vault 是你自己的文件夹，随时可以用任何编辑器打开、用任何工具备份。

> ⚠️ **许可提示**：本项目为 **source-available（源码公开）**，采用
> [PolyForm Noncommercial 1.0.0](LICENSE) —— 允许个人使用、修改、分发，**禁止任何商业用途**。
> 它不是 OSI 定义下的「开源软件」。详见 [许可](#许可) 一节。

---

## 界面

| 主界面 · 对话 | 主界面 · 空态 |
|---|---|
| ![主界面](docs/screenshots/chat.png) | ![空态](docs/screenshots/empty.png) |

| 阅读器 · 深色 | 阅读器 · 图片标注 |
|---|---|
| ![阅读器深色](docs/screenshots/reader-dark.png) | ![图片标注](docs/screenshots/reader-img-handles.png) |

---

## 它到底做什么

```
屏幕圈选  →  取上下文  →  LLM 流式讲解  →  写成卡片  →  进 Vault  →  图谱
   ↑                                                            ↓
   └────────────────  卡片反哺下次讲解的检索  ←──────────────────┘
```

1. **圈选**：全局热键唤出，拖一个框就行。三种模式（矩形 / 段落 / 元素），支持荧光笔与拖拽中的实时预览。
2. **取上下文**：优先读 UI 自动化树拿到**真实文本**（比 OCR 准且免费），拿不到才退回截图 + PaddleOCR，
   再不行就用剪贴板。三种来源按可靠性降级，且**每次都会告诉你用的是哪一种**。
3. **讲解**：SSE 流式输出，逐字显示，可随时中断。
4. **卡片**：讲解结束后按卡片规范结构化 —— 标题 / 一句话结论 / 分点展开 / 代码块 / 关联词。
   为什么是这个结构、每段该写多少字，见 [`docs/card-spec/`](docs/card-spec/).
5. **落库**：直接写进你指定的 Obsidian Vault（纯 Markdown + frontmatter），文件名冲突自动去重。
6. **图谱**：从卡片的关键词与学科标签里长出节点和边，点节点就能回到卡片本身。

除此之外还有：内置阅读器（PDF / EPUB / DOCX / PPTX / Markdown，支持标注、双页、缩放）、
学习区（间隔复习、进度、书签）、词库检索（见下）、导出（Anki / Markdown / 图片）。

### 词库检索（离线）

`kmp-wn.db` 是一个本地中文/英文概念词库，把「栈」「哈希」这类词映射到学科概念、
中英对照与上下位关系，**完全离线**，不联网、不调用模型。

数据来自 CC-CEDICT / CILI / OMW / jieba，**许可义务见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)**。

---

## 许可

**代码**：PolyForm Noncommercial 1.0.0（见 [LICENSE](LICENSE)）

- ✅ 个人学习、研究、实验、爱好项目 —— 随便用，随便改，随便分发
- ✅ 学校、公益组织、政府机构等非商业机构使用
- ❌ **任何商业用途**（含公司内部生产环境使用、SaaS 化、随商业产品分发、提供付费支持）
- ❌ 商用需要单独授权 —— 请开 issue 联系作者

**数据与模型**：`kmp-wn.db` 依 **CC BY-SA 4.0** 分发，嵌入模型依 **MIT** 分发，
与代码许可**互不覆盖**。完整清单见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

---

## 快速开始

### 环境要求

| 依赖 | 版本 | 说明 |
|---|---|---|
| Windows | 10 1809+ / 11 | 目前只支持 Windows（依赖 UI Automation、屏幕捕获、全局热键） |
| Node.js | ≥ 20 | 用 pnpm 管理依赖 |
| pnpm | 11.x | `corepack enable` 即可 |
| Rust | ≥ 1.77 | `rustup` 装 stable 工具链，需 MSVC build tools |
| .NET SDK | 8.0 | 仅打包「圈选探针」需要（`KmpProbe`），日常开发可跳过 |

### 构建

```powershell
git clone <this-repo> kmp
cd kmp

# 1) 前端依赖（注意：xlsx 从 SheetJS 官方 CDN 安装，需要能访问 cdn.sheetjs.com）
pnpm install

# 2) 拉取运行时资源（词库 / 嵌入模型 / ONNX 运行库，共约 76 MB）
#    这些文件不进 git，从 Release 附件下载
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1

# 3) 开发运行
pnpm tauri dev

# 4) 打包安装包（msi / nsis，产物在 src-tauri/target/release/bundle/）
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

> **资源文件缺失会怎样？** 词库检索、语义相似度这些功能会**静默关闭**，其余功能照常。
> 应用不会崩，但会少掉一部分能力 —— 所以第 2 步别跳过。
> `scripts/build-release.ps1` 会在打包前校验这三个文件，缺了直接拒绝出包。

也可以直接用 `start-kmp.cmd`：它会装依赖、构建前端、增量编译 Rust、打印本次构建的 commit，然后启动刚编出来的那个二进制。

### 配置 API Key

首次启动后进 **设置 → 判读模型 / 检索服务**：

- **判读模型**（圈选后由谁看图说话）：DeepSeek、OpenAI 兼容端点等
- **检索服务**（联网搜索补充上下文）：博查 Bocha 等

Key 存在本地，Windows 下用 DPAPI 加密后才落盘，**不会**写进任何日志或配置文件明文。

---

## 技术栈

| 层 | 选型 | 为什么 |
|---|---|---|
| 外壳 | Tauri 2 | 安装包 ~10 MB，不用背一个 Chromium |
| 后端 | Rust | 需要直接调 Win32（UI Automation / 热键 / 屏幕捕获），且要低延迟流式 |
| 前端 | 原生 TypeScript + Vite | 无框架。界面状态复杂但渲染路径简单，框架的收益不抵它的调试成本 |
| 数据 | SQLite | 卡片索引、学习进度、词库，单文件、可备份、无需服务 |
| 卡片存储 | 纯 Markdown 文件 | 用户随时能离开。这是产品承诺，不是实现细节 |

架构细节见 [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)。

---

## 目录结构

```
src/                 前端（原生 TS）
  app/               主界面、阅读器、图谱、学习区
  lab/               组件试验台（不随打包产物发布）
  selftest/          前端自检脚本
  styles.css         全局样式与设计令牌
  assets/            图标与静态资源
src-tauri/           Rust 后端
  src/               命令层（#[tauri::command]）与各功能模块
  judge/             独立 crate：判分 / 质量评估工具
  vendor/wry/        wry 的 Android 多 webview 补丁（[patch.crates-io]）
  android-keystore/  Android 侧的 DPAPI 等价实现（保留，不发布）
  resources/         运行时资源（大文件不入库，见上）
KmpProbe/            C# 圈选探针（取 UI 自动化树）
docs/                架构、卡片规范、截图
  ARCHITECTURE.md    现状描述，改代码前先读
  BUILD.md           从源码构建的完整步骤与坑
  card-spec/         认知卡片的结构规范
tools/               审计与构建脚本
scripts/             资源下载、打包、安装脚本
test/                前端单元测试（vitest）
```

---

## 开发

```powershell
pnpm dev            # 只跑前端（vite，端口 1420）
pnpm tauri dev      # 前端 + Rust 一起跑
pnpm test           # vitest
pnpm lint           # eslint
npx tsc --noEmit    # 类型检查

cd src-tauri; cargo test --lib    # Rust 单元测试
```

改动前建议先读 [`CONTRIBUTING.md`](CONTRIBUTING.md)。

---

## 已知限制

- **只有 Windows。** Android 平板端的部分代码保留在仓库里（`src-tauri/android-keystore/` 与 `vendor/wry/` 的补丁），
  但不出安装包、不保证可构建。
- 圈选取词依赖 UI Automation，**对 Electron 应用和部分游戏无效**（会降级到 OCR）。
- 词库对专业术语覆盖不全（「栈」「哈希」这类词在 OMW 中文词网里本就缺失，靠补充词条覆盖）。
- 图谱布局在节点超过 ~800 个时会明显卡顿。

---

## 致谢

- [TAURI](https://tauri.app/) —— 外壳与 IPC
- [CC-CEDICT](https://cc-cedict.org/)、[Open Multilingual WordNet](https://omwn.org/)、
  [CILI](http://ili.globalwordnet.org/)、[jieba](https://github.com/fxsjy/jieba) —— 词库数据
- [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) —— 嵌入模型基座
- [ONNX Runtime](https://onnxruntime.ai/) —— 本地推理
- [NewtouchCode](https://www.newtouchcode.com/) —— 技术支持

---

## 联系

- Bug / 功能建议：开 [Issue](https://github.com/Y-ian-0729/kmp/issues)
- 安全问题：**不要**开公开 issue，见 [SECURITY.md](SECURITY.md)
- 商业授权：开 issue 或邮件联系
