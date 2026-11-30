# 构建说明

面向想从源码构建、或想理解构建产物里有什么的人。只想用的话见 [README](../README.md#快速开始)。

## 1. 工具链

| 依赖 | 版本 | 为什么需要 |
|---|---|---|
| Windows | 10 1809+ / 11 | 后端直接调 Win32：UI Automation、全局热键、BitBlt 屏幕捕获、DPAPI。没有跨平台抽象层 |
| Rust | ≥ 1.77 | `Cargo.toml` 用了较新的 resolver 特性 |
| MSVC Build Tools | 2019+ | Rust 的 `-msvc` target 与 `rusqlite` 的 bundled SQLite 都要 C 编译器 |
| Node.js | ≥ 20 | Vite 5 的下限 |
| pnpm | 11.x | lockfile 版本锁定，用 npm 装出来的树可能与 lockfile 不一致 |
| .NET SDK | 8.0 | **仅**打「圈选探针」`KmpProbe` 时需要。`pnpm tauri dev` 不需要 |

装齐之后：

```powershell
corepack enable          # 让 pnpm 版本跟 package.json 的 packageManager 走
rustup target list --installed   # 应有 x86_64-pc-windows-msvc
```

## 2. 依赖安装

```powershell
pnpm install
```

⚠ **这一步需要能访问 `https://cdn.sheetjs.com`。**
`xlsx`（SheetJS）已经不在 npm registry 上，`package.json` 里直接写的是官方 CDN 的 tarball URL。
公司网络或离线环境下这会挂，症状是 `ERR_PNPM_FETCH_404` 或长时间卡在 `xlsx`。

## 3. 运行时资源

三个文件共约 76 MB，**不进 git**，从 GitHub Release 附件获取：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1
```

| 文件 | 大小 | 落到哪 | 缺了会怎样 |
|---|---|---|---|
| `kmp-wn.db` | 36.6 MB | `src-tauri/resources/` | 词库检索、概念映射静默关闭 |
| `model_quantized.onnx` | 23.1 MB | `src-tauri/resources/embed/` | 语义相似度、关键词向量检索关闭 |
| `onnxruntime.dll` | 16.5 MB | `src-tauri/resources/embed/` | 同上（模型加载失败） |

**「静默关闭」是设计选择。** 应用不会崩、不会弹错误框，只是相关功能不出现。
这是为了让第一次 `git clone` 的人能立刻跑起来看界面，而不是被 76 MB 卡住。
但如果你要验证完整功能，别跳过这一步 —— 可以用设置页或日志确认这些能力是否在线。

脚本是幂等的：已存在且字节数正确的文件会跳过。离线环境用 `-LocalDir <目录>`。

### 为什么这些文件不放进仓库

- clone 一次要多下 76 MB，而它们几乎从不改动；
- git 对二进制不做增量存储，每次改动都会让仓库体积翻倍；
- 它们都有独立的上游来源与许可（见 [THIRD-PARTY-NOTICES](../THIRD-PARTY-NOTICES.md)），
  单独作为 Release 附件分发更清楚。

## 4. 开发与打包

```powershell
pnpm tauri dev      # 前端 + Rust，热重载前端
pnpm tauri build    # 出 msi + nsis，产物在 src-tauri/target/release/bundle/
```

`pnpm tauri dev` 会先跑 `pnpm dev`（Vite，端口 1420），再 `cargo run`。
Rust 侧首次编译要几分钟（依赖树很大），之后增量在十几秒量级。

打包前请确认真实资源文件已就位 —— 打包脚本会把 `src-tauri/resources/` 下的文件原样塞进安装包，
**缺失的文件不会报错，只会静默不打包**，装出来的应用就少那部分能力。

## 5. 圈选探针（可选）

`KmpProbe` 是一个 C# 小程序，负责在圈选时读取 UI 自动化树（拿到真实文本而不是 OCR 图像）。
源码在 `KmpProbe/`，需要单独发布：

```powershell
dotnet publish KmpProbe/KmpProbe.csproj -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true
```

产物约 41 MB（自包含），需要放到 `src-tauri/resources/KmpProbe/KmpProbe.exe`。
`.gitignore` 已排除该目录 —— 每次打包现场发布，避免「库里的 exe 与源码不一致」。

**日常开发不需要它。** 缺了探针时圈选会降级到 OCR 路径，功能仍可用，只是取词没那么准。

## 6. OCR 资产（可选）

`assets/ocr/` 里有 PaddleOCR 的检测/识别模型与配置，由 `tools/fetch-ocr-assets.py` 从本机已安装的
`onnxruntime` / `rapidocr_onnxruntime` 包里取出（**零网络**，脚本头注释里有说明）。
同样不入库（约 31 MB，可重建）。

## 7. 测试与检查

```powershell
npx tsc --noEmit                     # 类型
pnpm lint                            # eslint
pnpm test                            # vitest
cd src-tauri; cargo test --lib       # Rust 单元测试
cd src-tauri; cargo test --manifest-path judge/Cargo.toml   # 判读库
```

前端测试只有三个文件（启动闪屏 / 内容脱敏 / 表格渲染），覆盖的是「错了会很难发现」的部分，
不追求行覆盖率。Rust 侧测试多得多，主要集中在路径解析、词库查询、卡片写入这些纯逻辑模块。

> **刚 clone 下来可以直接跑 `cargo test`**，不需要先构建前端。
> Tauri 的 `generate_context!` 宏在编译期要求 `frontendDist`（即 `../dist`）存在，
> 否则会以 `The frontendDist configuration is set to "../dist" but this path doesn't exist` 失败；
> `build.rs` 检测到 `dist/` 缺失时会放一个占位 `index.html` 并打印 warning 绕过这一限制。
> 占位页只服务于「编译能过」，真正运行应用前仍需 `pnpm build`。

## 8. 构建期注入的信息

`src-tauri/build.rs` 会把 git 状态编进二进制：

| 变量 | 内容 | 用在哪 |
|---|---|---|
| `KMP_BUILD_COMMIT` | `git rev-parse --short=12 HEAD` | 启动日志首行、托盘 tooltip、`kmp-app version` |
| `KMP_BUILD_BRANCH` | 当前分支 | 同上 |
| `KMP_BUILD_DIRTY` | 工作区是否有**已跟踪文件**的改动 | 同上（`dirty` 表示这个二进制不对应任何干净提交） |

所以从源码构建时**必须在 git 仓库里构建**，否则这三项都是 `unknown`。
这不是装饰：同时存在多个 `target/debug/kmp-app.exe` 时，只有它能告诉你手上跑的是哪一版。

## 9. 常见问题

**`cargo build` 卡在 `wry` 编译**
`Cargo.toml` 里有 `[patch.crates-io] wry = { path = "vendor/wry" }`，vendor 目录必须完整
（`Cargo.toml` + `src/` + `build.rs`），只拷改动文件编不过。该补丁只影响 Android 目标，
但 patch 会对全平台生效，所以 Windows 侧也要能编过。

**打包出来体积异常小**
多半是资源文件缺失（第 3 步没跑）。装好的应用会静默少掉词库和语义功能。

**`pnpm install` 报 `ERR_PNPM_FETCH_404`**
网络访问不到 `cdn.sheetjs.com`，见第 2 步。

**前端起得来但圈选没反应**
检查全局热键是否被别的软件占用；再看日志里 `[BUILD]` 之后有没有探针启动失败的信息。
