# KMP 架构总览

> 本文件是 KMP 当前架构的**唯一定义**。它描述代码**现在是这样**，不是曾经设想过什么。
>
> ⚠ **数字口径**：本文所有计数（命令数、行数、版本号、窗口尺寸）都是从代码里
> **程序化取数**得出的，不是凭记忆写的。凭记忆写数字曾导致过 7 处漂移。
> **改本文前请先重新取数。**
>
> 历史设计稿（`card-spec/`、`design/`）描述的是**设计意图或某一版交互方案**，
> 不作为代码现状的依据。


---

## 1. 一句话定位

KMP（哪里不会点哪里）是一个 **Windows 桌面个人学习助手**：屏幕上圈选不懂的内容 → 本地 OCR/UI Automation 取上下文 →
LLM 流式讲解 → 自动生成「认知卡片」存入 Obsidian Vault → 图谱 / 学习区 / 导出构成知识体系。

技术栈：**Tauri 2.11 + Rust + 原生 TypeScript（无前端框架）+ SQLite + Obsidian Vault**。

**发布目标平台（决策 D3-b）**：**Windows 为主，Android 移植保留**。
Android 侧不是空头承诺——4 个 `*-linux-android` target 已装、NDK 28.2 已配，
且 `cargo check --lib --target aarch64-linux-android` 在 **debug / release / release+selftest 三种模式下均 exit 0**
（见 §8.2 的验证证据）。发布产物仍只出 Windows 安装包（`bundle.targets = ["msi","nsis"]`）。

## 2. 运行时形态：四窗口 + 三外部边界

| 窗口 label | 尺寸 | 关键属性 | 用途 |
|---|---|---|---|
| `app` | 1200×760 | 有装饰、可缩放、`visible=true` | 主窗：主对话 / 图谱 / 卡片 / 学习区 / 设置（五模块平级） |
| `kmp-ball` | 80×80 | 透明/无装饰/`visible=true` | 悬浮球常驻入口 |
| `kmp-panel` | 380×560 | 透明/无装饰/`visible=false` | 多轮追问面板（抽屉式，贴近球） |
| `kmp-ballmenu` | 212×172 | 透明/无装饰/`visible=false` | 悬浮球右键会话菜单 |

> 上一版列的 `kmp-popup`（480×320）**已不存在**；`tauri.conf.json` 现为**恰好这 4 个窗口**
> （`selftest.rs:2016` 的 `EXPECTED_WINDOW_LABELS: [&str; 4]` 会断言这一点）。

> 另有一个**不在 `tauri.conf.json` 中**的窗口：圈选覆盖层。它由 `capture.rs` 直接调 Win32
> 创建（`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`，覆盖整个虚拟屏）。

**控制权归属**：四个窗口**全部由 Rust 侧创建/定位/显隐**，前端只发命令收事件，不直接操作其它窗口。
这是刻意选择——避开了 Tauri 多窗口常见的焦点与置顶冲突。
（Android 侧 `win_set_visible` 会额外走 `wry::set_webview_visible` + `apply_android_overlay_frame`；
桌面侧这两个调用是 no-op，见 `lib.rs:456-488`。）

**三个外部边界**：
1. **C# 探针进程**（`KmpProbe/`）——命名管道 `\\.\pipe\kmp-probe`，单行 JSON 协议；负责 Windows.Media.Ocr + UI Automation 取文本。
2. **LLM / 检索 API**——DeepSeek（判读，SSE 流式）、千帆 / 博查（联网检索）。
3. **SQLite + Obsidian Vault**——见 §5。

## 3. 进程内分层

**两个 Rust crate**：主 crate `kmp-app`（`src-tauri/src/`）与判读库 `kmp_judge`（`src-tauri/judge/src/`）。
判读库独立成 crate 是 **Android 移植（`3694392` 批Android-1 · Q1-B）** 的产物：Tauri 入口必须留在主 lib，
而判读逻辑要与 Tauri 解耦（`judge_selftest` "只编 judge 不编 GUI" 靠这个）。

```
commands (Tauri IPC，注册 115 个，声明 115 个，差集 0)
   │
   ├─ 采集：capture.rs（WH_MOUSE_LL/WH_KEYBOARD_LL 钩子 + 手势状态机 + GDI 截图）1231 行
   │        lasso.rs（纯几何：平滑/面积/凸包/闭合/滚轮平移换算）597 行
   │        probe.rs（管道客户端：自拉起 + 连接重试 + 降级档位判定）662 行
   │        context.rs（BackgroundContext 编排 + context_block/selection 落库）768 行
   │
   ├─ 判读（crate `kmp_judge`，位于 judge/src/）：
   │        lib.rs（输入归一化 / prompt / 流式与非流式 / 取消令牌）5174 行
   │        ask_quality.rs（判读质量档位）420 行
   │        provider_slots.rs（provider 槽位）164 行
   │        dpapi.rs（Windows DPAPI 桥接 + 非 Windows 加密实现登记表）307 行
   │        websearch.rs（主 crate：provider 抽象 bocha|qianfan + 净化 + 缓存 + 降级计数）2010 行
   │
   ├─ 存储：kmp_dirs.rs（唯一路径来源）260 行 · db.rs（连接+WAL）88 行
   │        migrations.rs（user_version 版本化，当前 **V13**）908 行
   │        knowledge.rs（CRUD/星标/级联删除）1280 行 · code.rs（编号 8+2n hex）311 行
   │        pathkey.rs（来源归一化）192 行
   │        vault_io.rs（Vault 原子写 / 按卡锁 / frontmatter 解析 / 备份）2818 行
   │        card_writer.rs（卡片 md 生成 + 去重登记）1699 行
   │
   ├─ 记忆体系：graph.rs（graph_edge 双模式图谱）1361 行 · graph_topic.rs（主题图谱）1737 行
   │            learn.rs（学习三入口：随机 / 顺序 / 星标）· recall.rs（三路召回融合）915 行
   │            relations.rs 101 行 · converge.rs（5 个收敛产出）690 行
   │            writeback.rs 974 行
   │            ⚠ 2026-10-20 已下线：fsrs.rs / scheduler.rs / rec.rs / review_cmd.rs / stats.rs
   │              （复习体系、已掌握状态、置信度整块移除，见 §9 变更记录）
   │
   ├─ 学习资料：study/ 子模块（16 文件 **17457 行**）—— PDF/EPUB/docx 解析、页位图缓存、
   │            OCR 子系统（**当前生产链未接线**，见 §8.3）、标注、公式、区域讲解
   │
   ├─ 导出与自动化：export.rs（SQLite → Obsidian 单向导出）433 行 · kmp_cli.rs（无头 CLI）338 行
   │
   └─ 横切：settings.rs（含 DPAPI 凭据）1057 行 · obs.rs 54 行 · hotkey.rs 643 行
            selftest.rs 2819 行 · selftest_trigger.rs 436 行 · lib.rs 4638 行 · main.rs 26 行
```

**已删除的模块（不要找它们）**：
- `present.rs`（712 行死代码）—— 已删除：`PresentCmd` 全项目零发送点，
  启动时白建 1 个 40ms 轮询线程 + 2 个置顶分层窗口。
- `weak_panel.rs` —— 已删（`6a29679`）。
- `ask_quality.rs` / `dpapi.rs` / `judge_lib.rs` —— **不在 `src/`**，
  已随 `3694392` 迁入 `judge/src/`（`judge_lib.rs` 即现在的 `judge/src/lib.rs`）。

## 4. 主链路数据流（圈选 → 落卡）

```
按住 Alt+` ≥300ms
  → hotkey.rs（message-only 窗口 + 消息泵；WM_HOTKEY 只做 arm，非 toggle）
  → capture.rs 装 WH_MOUSE_LL / WH_KEYBOARD_LL + 建圈选覆盖层
  → 用户自由笔画（lasso.rs 实时平滑）／滚轮 delta 平移已有点集
  → 松开热键 → lasso::auto_complete() → LassoGeometry{bbox, points}
  → capture_region_to_png()（GDI BitBlt → BGRA→RGBA → PNG，按 scroll_offset 重截）
  → CaptureEvent::Done → 【读超时】probe.rs 命名管道请求 → C# 探针 UIA/OCR → ContextPacket
  → context.rs::BackgroundContext::from_probe() → prompt_block()
  → websearch.rs::run_search()（可选；2.5s 预算；结果经净化后注入 prompt）
  → run_popup_stream() SSE 流式 → emit "popup-chunk" → 前端渲染
  → 写卡（card_writer）+ 落库（knowledge::insert + context_block/selection）
  → 判读结束按门控展开 kmp-panel，emit "t03-knowledge-saved"
```

降级档位（`probe.rs`）：`0:uia` → `2:ocr` → `1:title-process` → `3:minimal`。

> 前端渲染 `popup-chunk` 的文件现名 `src/popup-demo.ts`（上一版写作 `popup.ts`）。

## 5. 存储：双写与一致性

| 侧 | 角色 | 说明 |
|---|---|---|
| **Obsidian Vault** | 用户可见的卡片文件（`认知卡片/*.md`） | frontmatter + 5 段正文模板；用户可在 Obsidian 里编辑 |
| **SQLite**（`%LOCALAPPDATA%\kmp\kmp-v2.db`，**`user_version=13`**） | 热索引 + 结构化查询 | 编号体系、层级树、图谱边、对话、向量、运行事件、**FTS5 全文索引（trigram 分词，支持中文子串）** |
| **索引 JSON**（Vault 外 `_assets/_index/`） | 去重登记 / 降级统计 / 评分计数 | `card_dedup.json` / `degrade_tally.json` / `card_hits.json` |

**schema 现状（程序化取数）**：`migrations.rs` 有 **13 张表**
（`context_block` `conversation_msg` `conversation_session` `formula_latex_cache` `graph_edge`
`graph_topic` `graph_topic_member` `knowledge` `meta` `path` `runtime_event` `selection` `unit_embed`）、
**1 个 FTS 虚表** `knowledge_fts`、迁移函数到 **`migration_v13`**。

**当前状态（诚实标注）**：两侧**尚未建立一致性机制**，也**没有可关联的主键**——
卡片 frontmatter 里没有 `code` 字段，无法与 SQLite 的编号体系 join。
契约 `card-spec.yaml` 声明的「Vault 为唯一真源、可全量重建」**尚未落地**。

### 5.1 写入通道（不得绕过）

| 通道 | 用途 | 强制校验 |
|---|---|---|
| `vault_io::atomic_write_card(path, content)` | **卡片** markdown | 写回后内容必须以 `---` 开头（有 frontmatter）；tmp + rename |
| `vault_io::atomic_write_generic(path, content, must_start)` | **非卡片** md / JSON / 设置 | 写回后内容必须以 `must_start` 开头 |

**不变量**：任何落盘都必须走这两条之一。`converge.rs` 的 5 个产出曾是例外（错走卡片通道，
首行是 `#` 导致全部校验失败、从未落盘）——已修正。

### 5.1.1 frontmatter 写入

**不变量**：frontmatter 的写入只有 `vault_io::set_fm_line(lines, key, value)` 一个实现
（原先 fsrs.rs / scheduler.rs 各有一份逐字节相同的拷贝，已合并；二者已随复习体系下线）。
语义是「以 `key:` 定位替换该行，其余行**逐字节保留**」。

**禁止**按解析结果重建 frontmatter。`parse_frontmatter` 只支持一层嵌套、不支持行内数组、
会静默忽略不认识的字段 —— 用它回写会让未知字段/注释/多行值永久消失（真实数据丢失路径）。
`writeback` 原先的 `render()` 正是这样做的，已改为就地打补丁
（`FmDoc.head_lines` 保留原始行，解析器只负责读值）。

### 5.2 路径安全

**不变量**：任何来自 IPC / CLI 的路径都必须先过 `vault_io::assert_in_vault(path)`。

- `canonicalize_lenient()` —— 「容忍不存在」的绝对化（写新卡时目标尚不存在），解析 `..` / 符号链接 / 大小写
- `is_within_root(root, target)` —— 纯判定，用 `Path` **分量**比较（不是字符串前缀，`vault-evil` 不会被当作 `vault` 内部）
- 收口点：`run_exclusive_on_card()`（**写路径的唯一咽喉**：card_writer / recall / writeback；原先还有 fsrs / review_cmd，已随复习体系下线）
  + `get_card()` + `get_relations()`

**导出目录例外**：导出目标本就在 Vault 外，改由 `export.rs::assert_safe_export_dir()` 把关
（应用 data 目录内放行；外部须「不存在 / 空目录 / 含 `.kmp-export` 归属标记」）。

### 5.3 备份纪律（A4）

**不变量**：改写既有卡之前必须备份成功，否则不写盘。
`backup_file()` / `backup_files()` 失败一律 `?` 传播（不得 `let _ =` 吞掉）。
备份落在 Vault **之外**（`kmp_dirs::backup_dir()`），按 task 标签分配额保留。

### 5.4 卡片数与 DB 行的口径（2026-09-23 · P0-1b 裁定）

**该等式只是「新写入的不变量」，不是「存量校验式」。不要拿它去断言全库。**

- **新写入**（P0-1a 之后）：
  `count(knowledge WHERE kind_tags <> 'question')` **==** Vault 卡片数（构造性 1:1）。
  其中 `question` 行是追问链的**锚点**，**不是卡片**、不写 `.md`；`answer` 行**是卡片**、必须写。
- **存量**（2026-09-23 实测）：非 question 行 **791** vs Vault 卡片 **512** ⇒ 差 **279**
  = 277 条**缺对偶卡**的历史曝光行（`kind_tags=''`；实测 **277/277 全部是会话根**）
  （**已裁定不补写**：补写 = 凭空制造 277 张 OCR 噪声卡，
  Vault 512 → 789）+ 2 条 `answer`（已由 `tools/oneoff/backfill-answer-md.py` 补写，
  Vault **512 → 514** ⇒ 差 **277**，**该差值不会归零**）。
- **277 条的成因**：去重（L1/L2/L3）**只拦写文件、不拦落库** —— 同一段证据重复曝光会重复落 DB 行，
  但只在**首次**曝光时写出 `.md`。已由 P0-1a 收口（新写入恢复 1:1）。
- ⚠ **这 277 行绝不能按「孤儿」删除**（277 条缺卡行**全部**是会话根）：判读链对**每一行**都调用
  `conversation::find_or_create_session(db, pc.knowledge_id)`，
  **用该行自身 id 当会话根** ⇒ 实测 **786/793** 行是会话根（且全部 `kind_tags=''`；例外 7 行
  = 3 条空 + 2 `question` + 2 `answer`）；而
  `conversation_session.root_knowledge_id → knowledge(id)` 是 **CASCADE**（`foreign_keys=ON`）⇒
  删这 277 行会**连带删掉 277 个会话及其全部消息**（按外键推算约占全库 35%）。
  例外：`panel_ask` 建的 2 条 `question` + 2 条 `answer`（追问链子行）**不是**会话根。
- 相关待拍项（**未实现**）：删卡前的「该行是 N 个会话的根」提示/拒绝（`delete_knowledge`），
  与上述 277 条的最终去留，一并挂 **T-5** 一次拍。

## 6. 关键设计决定（改代码前先读）

| 决定 | 原因 |
|---|---|
| **Rust 独占窗口控制权** | 避开多窗口焦点/置顶冲突 |
| **全局低级钩子做输入屏蔽** | 唯一能吞系统级输入的手段；回调内**不得做重绘**（超 300ms 会被系统静默摘钩） |
| **编号 `PATH(4hex)+ANSWER(4hex)+LEVEL(2hex)×n`** | 长度 8+2n；PATH 与 ANSWER 均从 `0000` 起；单事务 `UPDATE seq=seq+1` 再读回 |
| **按卡锁而非全局锁** | 允许不同卡并行；仅进程内（跨进程/Obsidian 并发不在保护范围） |
| **判读逻辑独立成 crate `kmp_judge`** | Android 入口要求 Tauri 的 `run()` 在主 lib；判读与 Tauri 解耦后 `judge_selftest` 可只编判读 |
| **自检体系用 `kmp_selftest` 特性门控** | 见 §7.4 —— 自检代码 1.1 万行不再进发布产物 |
| ~~`present.rs` 独立进程内分层窗口~~ | **已删除**（死代码，见 §3） |
| **日志只写文件、UI 无入口** | 用户明确要求；日志经 `kmp_dirs::app_data_dir()`（可用 `KMP_APP_DATA` 重定向） |
| **`.obsidian` 存在性校验** | 启动期 `validate_backup_safety` 前置要求，避免把非 Vault 目录当 Vault |

## 7. 开发与验证

### 7.1 构建前置（**干净检出必读**）

```
pnpm install && pnpm build     # ← 必须先做：tauri::generate_context! 要求 ../dist 存在
cargo test                     # 见 7.2
cargo build                    # 主程序（debug：自检开）
```

**日常启动请用 `kmp-app/start-kmp.cmd`** —— 它先构建再启动，所以永远跑的是最新，并会打印本次 commit。
详见 [BUILD.md](BUILD.md) 的构建与运行一节。

**确认当前跑的是哪一版**（三处都报 commit，不必猜）：
托盘 tooltip 悬停 · `kmp-app.exe version` · 日志首屏 `[BUILD]` 行。

`CARGO_HOME=D:\dev\.cargo`（本机）；crates.io 索引直连可用，**无需配 cargo 镜像**。

### 7.2 验证分层

| 层 | 命令 | 说明 |
|---|---|---|
| L1 | `cargo build` / `cargo test --no-run` / `pnpm build` / `tsc --noEmit` | 编译与静态 |
| L2 | `cargo test` | 单元测试。**权威口径**（`cargo test --list`，2026-10-11 实测）：`--lib` **393** 条、全部目标 **396** 条、release `--lib` **389** 条；`--ignored` 5 条。字面计数：`#[test]` **459** 处、`#[ignore]` 纯属性行 **10** 处（差额来自注释里提到这些标记 + `#[cfg]` 门控掉的测试）。实跑 debug：**388 passed / 0 failed / 5 ignored** |
| L3 | `KMP_*_SELFTEST=1` 系列 | 端到端自检；无头跑用 `KMP_SELFTEST_EXIT=1` + `KMP_SELFTEST_EXIT_MS` |
| L4 | 桌面冒烟 | 见 §8.2 的桌面验证清单 |
| L5 | 数据安全 | 快照存在 / 数量守恒 / 迁移可逆 / 无残留 tmp |
| **L0（新增）** | `python tools/audit_invoke_keys.py` | **IPC 契约门禁**：前端 invoke 键名对账（270/270）+ 命令注册对账（115/115，差集 0） |

> ⚠ **`cargo test --release` 与 `cargo test` 的差异**：`kmp_selftest` 的判据是
> `any(kmp_selftest, test)`（见 §7.4），所以**测试在两种 profile 下都开**，
> 不存在"release 下测试变少"的情况。

**测试隔离约定**：自检通过 `KMP_VAULT_ROOT` / `KMP_VAULT_CARDS` / `KMP_VAULT_INDEX` / `KMP_CONVERGE_OUT` /
`KMP_DB_PATH` / `KMP_APP_DATA` 指向临时目录。

**⚠ 三点实测补充（2026-09-22；同日二次修订）**：

1. **自检必须自带路径隔离**。若自检把样本写在 `%TEMP%\<name>\` 却不设 `KMP_VAULT_ROOT`，
   则 `assert_in_vault` 会拿**环境里的**根去比对，一律判越界 —— 表现为「写入全丢」「守卫 FAIL」
   这类**看起来像真实缺陷的假警报**（项目因此误判过两次）。
   正确做法：`vault_io::TempVaultEnv::new(&dir)`（RAII，自动还原；需备份目录用 `with_backup`）。
   按设计使用「当前配置的 vault」的自检（`vault_io::selftest` / `card_writer` 自检）应改用
   `vault_io::lease_vault_env()`：**只占租约、不改根**。
2. **「一 flag 一进程」已降级为建议（不再是硬要求）**。原因是新增了
   `vault_io::VAULT_ENV_LEASE` 全局租约：自检临时占用 vault 环境时**独占租约**，
   并发运行会自动串行化。实测：7 个 flag 同进程（无租约）会互相翻根而假失败；
   加租约后**同一脚本全部通过**。
   **唯一硬约束：租约不可重入** —— 持有租约期间不得再调用另一个会取租约的自检（会自锁）。
3. **无头运行**：从 bash **前台**直接运行无参 exe 会立即静默退出（零输出、未进 `main`）；
   请以独立进程方式启动（`start "" target\debug\kmp-app.exe`），与 `start-kmp.cmd` 一致。

### 7.3 一次性脚本

`kmp-app/tools/oneoff/` 与 `knowledge-card-spec/calibration/oneoff/` 下的脚本是**历史一次性工具**，
不会被任何代码引用；其中的路径已参数化（`KMP_CAPTURES_DIR` / `KMP_VAULT_ROOT` / `-Exe`）。
`knowledge-card-spec/calibration/` 根下的 `dryrun-*.js` / `export_mindmap.py` / `sample-*` / `hits.json`
是**在校准测试的在用夹具**，不是一次性文件。

### 7.4 自检体系的门控（2026-10-11 · 整改 B1/B2 · **决策 D1-a**）

**问题**：自检代码约 1.1 万行（`selftest.rs` 2819 行 + `src/selftest/` 9 文件 + 各模块内联测试），
原先**无条件进发布产物**；前端 `src/selftest/` 也被静态 import 进主 bundle。

**决策 D1-a 的形态**：保留自检、但用 **feature gate**（不是删除、不是拆独立 crate）。
Cargo **无法按 profile 改变 `default` features**，所以由 `build.rs` 注入 cfg：

| 条件 | `kmp_selftest` | 说明 |
|---|---|---|
| `cargo build`（debug） | **ON** | `CARGO_CFG_DEBUG_ASSERTIONS` 存在 |
| `cargo build --release` | **OFF** | 发布产物不含自检 |
| `--features selftest` | **ON** | 显式opt-in，任何 profile 都行 |
| `cargo test`（任意 profile） | **ON** | 判据是 `any(kmp_selftest, test)` —— 见下 |

⚠ **判据必须写 `any(kmp_selftest, test)`，不能只写 `kmp_selftest`**：
`KMP_SEARCH_MOCK` 被一个**真实的 `#[test]`** 读取（`websearch.rs:1746`
`qianfan_execute_paths_via_fake_server`），只写 `kmp_selftest` 会让
`cargo test --release` 与 `cargo test` **行为不一致**。

**机制（前端侧）**：`vite.config.ts` 用 `define` 注入编译期常量 `__KMP_SELFTEST__`：

| 命令 | `__KMP_SELFTEST__` |
|---|---|
| `vite build` | ON |
| `vite build --mode release` | **OFF** |
| `tauri build --debug` | ON（CLI 设 `TAURI_ENV_DEBUG=true`） |

`main.ts` 里自检模块改为**条件动态 import**：`if (__KMP_SELFTEST__) { await import("./selftest") }`。
`package.json` 因此新增 `build:release`，且 `tauri.conf.json` 的 `beforeBuildCommand` 改为
`pnpm build:release` —— **让发布路径不可能泄漏**。
`vite.lab.config.ts`（UI Lab）也必须 `define` 该常量（值 `true`），否则会 `ReferenceError`。

**残留风险**：手写 `pnpm build && cargo build --release` 仍会开自检 —— 这是刻意把后果留在
**开发侧**而非发布侧，已记录在 §8.4（决策 D6-a）。

## 8. 当前债务与去向

下列是**已知但尚未处理**或**已处理但需留痕**的关键项：

### 8.1 文档漂移（已由 D4-a 修复，留痕备查）

上一版 `ARCHITECTURE.md`（2026-09-20，基线 `ca4dc64`）的 **11 处** 失效声称，
现已全部订正（旧版留底在 `archive/ARCHITECTURE-旧版-2026-09-20（已被 D4-a 重写）.md`）：

| # | 旧版声称 | 现状 |
|---|---|---|
| 1 | `app` 窗 800×600 | **1200×760** |
| 2 | 有 `kmp-popup` 480×320 | **无此窗口**（仅 4 窗） |
| 3 | `kmp-ball` 56×56 | **80×80** |
| 4 | `kmp-panel` 400×520 | **380×560** |
| 5 | 注册 **46** 个命令 | **115**（声明 115，差集 0） |
| 6 | `migrations.rs` 当前 **V5** | **V13**（13 张表） |
| 7 | `user_version=6` | **13** |
| 8 | `judge_lib.rs` / `ask_quality.rs` / `dpapi.rs` 在 `src/` | 均在 **`judge/src/`**（`3694392`） |
| 9 | `weak_panel.rs` 存在 | **已删**（`6a29679`） |
| 10 | `main.rs` 单文件 4800+ 行 / `fn main()` 1335 行 / setup 闭包 1214 行 | `main.rs` **26 行**；`run()` 在 `lib.rs:1236`；`.setup()` 闭包在 `lib.rs:1436` |
| 11 | `cargo test` 当前 **126 passed / 7 ignored** | **388 passed / 5 ignored**（`--lib` 393 条） |

**交接文档**（`00-README-交接说明.md`，2026-09-11）的 **9 条结构性声称全部失效**，
已移入 `archive/`。失效项含：ENV 调度块行号、setup 顺序行号、`invoke_handler` 位置、
`GetMessageW`（实际是 `PeekMessageW` + 20ms sleep）、热键 id 表（无 id=2）、
probe 自拉起（已实现）、`main.rs` 行数、故障注入开关数、`指令NN` 出现次数（131 → 463）。

### 8.2 平台（决策 D3-b：保留 Android）

Android 移植的**代码面是完整的、可编译的**，但**没有发布流程**。验证证据：

| 检查 | 结果 |
|---|---|
| `rustup target list --installed` | 4 个 `*-linux-android` 已装 |
| `cargo check --lib --target aarch64-linux-android` | **exit 0**（142 warning 全是 `never used`，0 error） |
| 同上 `--release` | **exit 0** |
| 同上 `--features selftest` | **exit 0** |
| `hotkey_stub.rs` / `capture_stub.rs` 对外接口 | 覆盖真实模块被**模块外**引用的全部符号（10 / 13 个） |

**未做**（诚实标注）：
- 无 Android 打包/签名/安装流程（`bundle.targets` 只出 msi+nsis）。
- `sync-android-src.py`（Kotlin 胶水同步进 `gen/`）**没有接入任何构建脚本**，需手动跑。
- 平板专属 UI 降级（`platform_info` 命令 + 前端分支）已在代码里，但**未在真机验收**。
- ⚠ **不要在 Windows 上顺手删 `#[cfg(target_os="android")]` 分支**：
  它们都带 cfg，对 Windows 产物**零影响**，删了反而失去 Android 能力。

### 8.3 OCR 链路：**生产链未接线**（决策 D2 的最终口径：(b) 缩小范围）

> **决策记录（2026-10-11）**：D2 原三选一为 (a) 接通 / (b) 删除 / (c) 冻结。
> 用户先选 (a)「扩范围」（重建消费侧），复核取证后**改选 (b)「缩小范围」**。
> 撤回 (a) 的依据：删除**不是遗留垃圾，而是有计划、已验收的替换** ——
> 重构台账记录 7 步全 ✅，且记明了
> **顺序理由**：`detectInkRegions` 的输入含文字层，而扫描件文字层来自 OCR ⇒
> 若在区域链活着时删 OCR，扫描件图区热区会从「每个图区一块」退化成「整页一块」。
> 所以顺序被刻意排成 **3 → 4（套索先替换区域链数据源）→ 2′（才删 OCR）**。
>
> **(b) 的实际执行口径 = 「保留全部代码与资产 + 只订正失效声称」**：
> `study/ocr/` 的引擎/布局/缓存代码与 31.59 MB 资产**一个字节都没删**
> （未加 `#[cfg(feature = "ocr")]`，因为那会改动公共面且无收益）；
> 做的是修 P2-6/7/8/10 + 订正 9 处「把已删符号当作活着的」注释。
> ⇒ **重建消费侧已明确放弃，不是待办事项**。

⚠ 这是当前最需要知道的一条。`study/ocr/` 子系统（含 31.59 MB（31,592,826 B） 模型资产）**代码完整、测试通过**，
但**没有任何生产调用方**：

- `ocr::recognize` / `cache::save_page` / `cache::build_page` / `layout::classify` 在
  `cargo check` 里全部报 `never used`（`src/study/ocr/*` 共 **54 条** `never used`）。
- `parse::extract_text`（唯一会读 OCR 文本的出口）**只有 2 个调用方，都不是生产路径**：
  `study/mod.rs:4416` 在 `run_study_selftest` 内、`study/mod.rs:8087` 在 `#[cfg(test)]` 内。
- 前端消费侧已删：`abd0f36`「批1b」删掉「点读锚点」整套（`anchors/` + `coverage.rs`）；
  `9476468`「批2′」删掉 `render/ocr-layer.ts` 与 `ocr-job.ts`（numstat +645/−2404）。
- **唯一幸存的生产读取**是 `explain.rs:971` 的 `cache::load_page(..).map(..)`，
  它把结果当 `Option` 传给 `region_crop::ensure_page_dims` 的 `frozen` 参数 —— **冷缓存时传 `None`**，
  于是只做一个 ≥300×300 的下界检查（`Some(..)` 分支才会硬校验 ±1px）。
- 页位图缓存（`pages_cache`）是**另一条独立链**，生产在用；它把图降到 `STORE_MAX_SIDE=1600`，
  而 OCR 设计尺度是前端 `render/pdf.ts` 的 `OCR_TARGET_LONG_SIDE=2200` ——
  **两者的 `sha1(裁剪字节)` 不是同一个键**，所以不能拿页位图喂 OCR（会降识别率，
  且会让 `ensure_page_dims` 的 `Some` 分支对每次区域讲解硬报错）。

**因此**：`assets/ocr/*` **未随包分发**（`tauri.conf.json` 的 `bundle` 无 `resources` 键，
`start-kmp.cmd` 也不拷贝）。这与审计报告 §11.4 的裁定一致：
**链路仍是死的时，打包 31.59 MB（31,592,826 B） 只是白增体积**。
恢复这条链需要**同时**重建消费侧（doc-text 命令 + 文本层或区域取文），
单接通 `ocr::recognize` 只会写出一个没人读的缓存。

**⚠ 2026-10-11（审计整改 B4-(b)）：这件事已被明确放弃，不是待办。**
用户拍板选 (b) 缩小范围，理由是上面那条顺序理由 —— 重建消费侧等于跟一个
已验收的重构对着干。本次只做了「便宜且诚实」的部分：

| 做了 | 没做（且**不打算**做） |
|---|---|
| 修 P2-7 恒真断言（换成走真实路径的判据） | ❌ 重建 doc-text 命令 |
| 修 P2-8 `reset_engine` 注释/代码不符 | ❌ 重建文字层（`render/ocr-layer.ts`） |
| 修 P2-10 三处静默 `.ok()` 降级 | ❌ 加 `bundle.resources: ["assets/ocr/*"]` |
| 保留 `cache::build_page` 并写明「不要删」 | ❌ 加 `start-kmp.cmd` 拷贝步骤 |
| 订正 9 处失效点名（改为带日期的史注） | ❌ 删 `study/ocr/` 任何代码 |

**`assets/ocr/*` 保持不打包**：31.59 MB（31,592,826 B）只在磁盘上。
审计报告 §11.4 的裁定「链路仍是死的时，打包只是白增体积」在 (b) 下**继续成立**，
因为 (b) 没有让链路活起来 —— 它只是把「死」这件事**如实记录下来**。

### 8.4 已知风险（决策 D6-a 接受并记录）

| 风险 | 现状 | 谁能触发 |
|---|---|---|
| 自检随发布出货 | **已由 B1/B2 门控**：`cargo build --release` 与 `vite build --mode release` 都不含自检 | 无 |
| 残留：手写命令绕过门控 | `pnpm build && cargo build --release` 会**开**自检（`build.rs` 只看 debug 断言 + 显式 feature） | 开发者手动执行 |
| 残留：`--features selftest` 打 release 包 | 会带自检 | 开发者显式加 feature |
| `KMP_*` 环境变量 | 自检相关 env 只在自检开时被读；生产路径不读 | 能改本机环境变量的人 |

**"谁能设 env"**：`KMP_*` 系列由**进程环境变量**控制，所以能设 env 的人 =
本机用户（含任何能以该用户身份起进程的程序）。发布产物不含自检，故该面只在
**开发者自己**用 `--features selftest` 或 debug 构建时存在。

### 8.5 代码质量债务（未处理）

- 双写无一致性、无可关联主键。
- 字段口径三套并存（frontmatter 毫秒 / frontmatter 按日期解析 / DB 秒）。
- `verified=true` 保护未实现；`writeback` 整份重建会丢解析器不认识的字段。
- 取消令牌是进程级单例，`panel_ask` 无取消通道。
- `lib.rs` 4638 行（`run()` 与 `.setup()` 闭包仍是巨型函数）—— 分解属语义重构，**未做**。
- `knowledge_fts` 的**空壳问题已修**（V6 迁移补了触发器 + 回填）。
- 前端 a11y/对比度/监听器泄漏（审计报告 §11.3 B8–B10 的范围）。
- **B11**：测试里环境变量未普遍串行化 —— 目前只有 `ocr/cache.rs` 的 `ENV_LOCK`、`vault_io.rs` 的 `lease_vault_env()` 等少数几处。并发跑测试时若两个用例同时改同一 env，会互相翻根而假失败（指令九十八实测过）。

---

## 9. 变更记录：复习体系 / 网课 / 已掌握 / 置信度下线（2026-10-20）

**背景**：功能面过大，且这四块**没有真实使用**（复习队列无人排队、`mastery` 全库为 `new`、
`confidence` 全项目零读取）。为收窄到可交付范围，整块移除；其余功能零改动。

**删掉的（净 −26,880 行 / 84 文件）**

| 块 | 前端 | 后端 | 关键点 |
|---|---|---|---|
| 网课 | `pages/Lesson.ts` `pages/Courses.ts` `app/lesson/*`（14 文件 11,862 行）+ vite 两插件 | **0**（纯 fetch 静态 JSON） | 与其余功能无耦合，最先删 |
| 复习 | `pages/Review.ts` `pages/Rec.ts` `selftest/review.ts` | `fsrs.rs` `scheduler.rs` `rec.rs` `review_cmd.rs` `stats.rs` | 状态全在 frontmatter，**不在 SQLite 建表** |
| 已掌握 | 仪表盘统计卡 5→2、卡片筛选 5→2、掌握徽章 | `card_set_mastered`、`learn_got`、`get_stats` 三项 | 连带 3 个真实消费者（Dashboard/Reader/ExplainCard）|
| 置信度 | 图谱滑杆、卡片 frontmatter | `graph.rs` 字段、`card_writer` 模板 | **保留** `OcrInfo.confidence`（识别质量，有真实用途）|

**保留下来的（易误删）**

- `src-tauri/src/study/**`（学习区 PDF/OCR/讲解/圈选）—— **核心功能**，与网课无关。
- `recall.rs` / `RecallSearch` —— 是**召回搜索**，不是复习。
- `card_migrate.rs` —— 清的是历史 `score` 字段，与调度无关。
- `knowledge.due` / `stability` / `difficulty` 列 —— **留列不写**（SQLite 删列要重建表，收益 < 风险）。

**数据处置**：用户裁决「以前的卡片全部删除」⇒ 备份后清空 Vault 卡片与 `knowledge` /
`conversation_*` / `runtime_event`；备份在 `kmp-backup/delete-prep-20261020/`。

**验证基线**（删除后）：`cargo test --lib` **421 passed / 0 failed / 5 ignored**
（原 435，删的是复习用例）；`tsc` / `eslint` / `vite build` 全绿；
PHASE0 8/9、PHASE5 10/11 —— 两处红都不是本次引入，见提交信息。

---

## 10. 变更记录：记忆库壳下线，图谱 / 卡片升为顶层模块（2026-10-20）

**背景**：侧栏里的「记忆库」只是一个**壳**（父项 + 两个子 Tab），它自己落地的那页概览
（总卡数 + 分类 chips + 卡片网格）与卡片页高度重复。master 裁决：壳不要了，两个子 Tab 各自成模块。

**改了什么**

| 面 | 改造前 | 改造后 |
|---|---|---|
| 侧栏 | 7 项（4 顶层 + 2 子项） | **5 项，全部顶层** |
| 路由 | `#/vault` + `?tab=graph` / `?tab=learn` | `#/graph` / `#/cards`（`#/vault*` 深链归一化重定向） |
| 页面 | `Vault.ts`（壳）+ `VaultOverview.ts`（概览） | `Cards.ts`（学习入口 + 全部卡片） |
| 顶栏 | 记忆库两条 Tab 共用网格 / 列表 / 新建卡片 | 只有 `#/cards` 有网格 / 列表；**「新建卡片」删除** |

**一并修掉的**（都属"接线断了但界面上看不出来"那一类）

- 顶栏网格 / 列表：此前只被**已删除的概览页**监听 ⇒ 改发 `kmp-cards-view`，由 `CardList` 接。
- `GraphPage` 缺 `unmount()` ⇒ 路由切走时 rAF / ResizeObserver 不停，现补上实现。
- 仪表盘「去学习」带 `&name=` 参数，而 `CardList` 从不读它（只认 filter / q / study）⇒ 参数删除。
- `CardList.setFilter` 重建 hash 时丢掉 `study` ⇒ 补上（地址栏与实际口径不再分叉）。
- `Sidebar` 的「记忆库总卡数」徽标删除：它在卡片页与仪表盘各有一份真数，且省掉一次启动期 `get_stats`。

**判据**：`phase0` 侧栏 href 全集 5 项 + **负向**断言（无 `#/vault`、无「记忆库」文案、无缩进子项）；
`phase1` / `phase2` 目标改 `#/cards`；`phase5` 页面集改 4 条平级路由；
后端 `SIDEBAR_EXPECTED` 6 → 5，`sidebar_learn_renamed` → `sidebar_vault_removed`（跨端键名同批改）。

**已知取舍**：概览页独有的「按分类浏览」**未迁移**（master 选 Q1-A）。卡片页保留搜索 +
「全部 / 7 日新增 / 含点读卡」三种口径。分类要回来，得先定口径：用图谱 `category` 节点，
还是写进卡片 frontmatter —— 两套并存会造出第二个"看起来能筛、实际口径不一"的入口。

---

## 11. 变更记录：圈选截图错位 / 面板自适应 / 卡片五段式 / 图片预览与复制（2026-10-21）

**背景**：master 报四条问题 —— ①悬浮会话窗口只有第一次圈选能正确显示截图，之后有时不出现、
有时要等到下一次圈选才出现在下方；②窗口能拉大小，里面的对话却不跟着变；③落卡后的卡片内容
顺序不对；④面板里的截图和卡片里的截图都点不开、也拿不走。

**根因（四条都已定位到具体行，不是"可能"）**

| # | 根因 | 位置 |
|---|---|---|
| ① | 建圈选条时**立刻**去取图，而那时拿到的编号还是上一轮的；取不到图又整条删除，后到的图只能回落挂到回答气泡下。另：落库通知不分来源，追问 / 学习区也会来改圈选条 | `src/panel.ts` 旧 `attachShot` / `pushSelectionNote` / `t03-knowledge-saved` |
| ② | 气泡宽度写死 `280px`、截图高度写死 `220px`，与窗口尺寸无关 | `panel.html` 旧 `.msg` / `.sel-shot` |
| ③ | 截图与落卡时间是**模板外追加**的，被整块「机器信息」压到最后；落卡时间记的是圈选时刻 | `src-tauri/src/card_writer.rs` 旧 `do_write` |
| ④ | 面板点图只是原地换一个 CSS 类；卡片里的 `![](...)` 是相对路径，WebView 解析到应用资源根 ⇒ 一直是裂图。全项目零剪贴板能力 | `src/panel.ts` / `src/app/components/CardDetail.ts` / `src-tauri` |

**改了什么**

| 面 | 改造前 | 改造后 |
|---|---|---|
| 圈选条 | 建条即取图，取空即删条 | 条归**本轮**：编号由落库事件带进来，容器记住自己的编号，取不到图**收起不删** |
| 落库通知 | `{knowledge_id, code}`，不分来源 | 加 `kind`（`selection` / `ask` / `study`），只有圈选才准贴图 |
| 面板尺寸 | `max-width: 280px` 定值 | `min(86%, 620px)`；截图高 `clamp(160px, 42vh, 460px)`；位置下限统一 340×400 |
| 卡片版式 | 标题→关键词→内容→机器信息→截图→记录于 | 标题→关键词→内容（含原文）→**截图**→**记录于**→机器信息 |
| 机器信息 | 界面里露出 `## 原文` 折叠 + 「技术信息」20+ 字段 | 文件里**一个都不删**，界面上**一律不渲染**（`<details>` 区、注释、技术信息块都撤掉） |
| 卡片配图 | 相对路径 ⇒ 裂图 | 新增命令 `vault_io::card_asset_data_url` 读成 `data:` URL（不改 CSP） |
| 点图 | 原地撑高 | 共享预览弹层 `src/app/image-lightbox.ts`：大图 + 「复制图片」+ Esc 只关弹层 |
| 复制图片 | 无 | 新增命令 `clipboard_img::copy_image_to_clipboard`：Windows `CF_DIB`，用**已在依赖树里**的 `windows-sys`（零新依赖），成功才显示「已复制」 |

**判据**

- `cargo test --lib card_writer::tests::card_md_orders_title_keywords_content_shot_then_time`
  ——按**位置先后**断言五段顺序（不是 `contains`：旧版式每段都在，只断言包含等于没锁住）。
- `cargo test --lib card_md_has_no_shot_or_time_when_not_given` ——无图 / 无写卡时刻不写空段。
- `cargo test --lib vault_io::p0_tests::card_asset_data_url_reads_relative_image_and_rejects_escape`
  ——读得到**且**拒绝绝对路径 / `..` 出界 / 非图片。
- `cargo test --lib clipboard_img::tests::*` ——写入走真剪贴板（`KMP_CLIPBOARD_TEST=1` 才真跑，
  默认跳过以免顶掉用户剪贴板）；实测写完后 `Get-Clipboard -Format Image` 能读出该图。
- 全量：`cargo test --lib` 434 passed / 0 failed；`tsc --noEmit`、`npm run build` 全过。

**已知取舍**

- **存量卡片不会自动重排**：新顺序只对之后写的卡生效。要统一，需要一次批量重写（会改用户 Vault 里的文件，得单独拍板）。
- 机器信息只是**不显示**，仍在卡片文件里 —— 排查与审计要看的是文件本身，不是界面。
- 复制图片目前只有 Windows 实现；其他平台返回「当前平台暂不支持复制图片」，不留假成功。
- 面板若在判读开始的通知到达**之前**重载过，`t03-knowledge-saved` 会补建一条圈选条再贴图
  （图在对话框末尾而不是回答上方）；正常路径不会走到这一支。

---

## 12. 变更记录：会话浮窗「清空」按钮 / 流式不再跟随滚动（2026-12-04）

**背景**：master 报会话浮窗（`panel.html`）两件事 ——
① 标题栏的「收起（─）」和「关闭（✕）」是同一个动作（两者 handler 逐字相同：
`saveGeo()` + `invoke("panel_hide", {})`），想清屏时无处可点；
② 流式输出时“界面跟着动”，想把联网搜索提示固定在回答上方、方便从头读，
且“用户即使不滑到最下，下次回答也不能卡顿”。

**根因（两件都已定位到具体行）**

| # | 根因 | 位置 |
|---|---|---|
| ① | 两个按钮绑了**同一份**实现；仓库里也没有“清空”这个语义的入口（`newChat()` 只挂在右键菜单的「新对话」上） | `src/panel.ts` 旧 `#min` / `#close` 绑定段 |
| ② | 全文件有 **9 处无条件的 `msgs.scrollTop = msgs.scrollHeight`**，其中 `applyChunk` 里是**每个 chunk 一次**。这同时造成“跟随”（回答越长越把界面往下拽，用户往上读一个字就被拉回底部）和“卡”（每个 chunk 读一次 `scrollHeight` = 强制同步布局，SSE 密集时一帧内反复 flush layout） | `src/panel.ts` 旧 `markAnswerSaved` / `renderAttachments` / `pushMsg` / `attachShot` / `pushSelectionNote` / `pushNote` / `applyChunk` / `showJudging` / `t03-panel-open` |

**改了什么**

| 面 | 改造前 | 改造后 |
|---|---|---|
| 标题栏 | `#min`（收起）+ `#close`（关闭），两者同义 | 删 `#min`，原位置换成 `#clear`（🗑，`aria-label="清空对话"`）；只留 `#close` |
| 清空语义 | 无入口 | 复用 `newChat()`：清对话区 DOM、内存追问上下文、待挂接知识 id、流式状态；**知识卡与数据库 `conversation_msg` 一概不动**（右键「取回上次会话」仍能找回）⇒ 因此**不带二次确认** |
| 流式中清空 | 清空后下一个 chunk 会把气泡重建出来 | `dropStream` 丢弃开关吃掉本轮残余 chunk；复位点在 `beginRound()`（每轮开头），避免网络错误等不到 `done` 时把**下一轮**也吞掉 |
| 滚动写入 | 9 处散落、无条件、每 chunk 一次 | 收敛到 `scrollNow()` 一处，**一帧最多一次**（`scrollSoon()` 走 rAF 合帧），只有 `follow` / `anchor` / `off` 三种模式 |
| 用户意图 | 无法覆盖（一直被拉底） | `msgs` 上的 `wheel` / `touchmove` / `pointerdown` / `keydown`(翻页键) ⇒ 立即转 `off`，本轮不再动视野 |
| 浏览器插手 | Chrome 自动滚动锚定会自己改 `scrollTop` | `#msgs { overflow-anchor: none }`，位置由 JS 全权决定 |

**滚动策略（改这块之前先读）**

`anchor` 的规则是「**还没顶到 ⇒ 继续贴底；顶到了 ⇒ 立刻转 `off`，此后本轮一个字都不许动**」。
两种错法都试过，别再改回去：

- **一开始就冻住** ⇒ 回答刚建出来时气泡是空的、撑不满一屏，提示条顶不上去，于是停在旧底位：
  提示条吊在视口下沿、回答从它下面往屏幕外长，全被切掉 —— 正是需求要反着的形态。
- **每帧都重新顶（不转 `off`）** ⇒ 回答长过一屏后视野仍随文字上移，用户刚读到的句子被推走，
  等于换个参照物的“跟随”。

分界点只能是「顶到没顶到」，且两段在分界点取值相同（都是内容高度的连续函数）⇒ 无跳变。
`gap < -1` 那一支（一次性涌入超一屏，只有非流式回落会走成这个形状）是**拉回**而不是跟随：
把提示条往下拉回顶部让用户从答案开头读起，方向与“把新字拽进视野”相反。

**判据**

- `pnpm typecheck` / `pnpm lint` / `pnpm test`（86 passed，其中 `test/panel-scroll.test.ts` 19 个）
  全过；`pnpm build`；`node tools/audit-icons.mjs` 通过。
- `Select-String -Path src/panel.ts -Pattern 'scrollTop\s*='` —— 实际写入只允许**两处**：
  ① `scrollNow()` 里的 `if (d.target !== null) msgs.scrollTop = d.target;`（本节的策略应用点）；
  ② `keepViewportStable()` 里的 `msgs.scrollTop = Math.max(0, beforeTop + delta);`
  —— 后者是 §13 加的**补偿**写入（语义 = 抵消自己造成的位移，**不是跟随**，不受 `off` 约束）。
  所以本节原本写的「唯一一处」在 §13 之后已不成立，别照旧口径去报错。
  出现**第三处**实际写入即说明又有人在业务函数里直接写滚动了。
- 目视：发一问 → 视野上移到「联网提示贴顶」→ 此后正文继续输出而画面**不动**；上滑后再发一问，
  新一轮仍从「提示条在最上方」重新开始。

**已知取舍**

- 清空**不删数据库**。想彻底删掉某段会话目前没有入口（`conversation.rs` 也没有 delete 命令）；
  若以后要加，得同时处理 `conversation_msg` 与 `conversation_session` 的级联。
- `beginRound()` 挂在四处：`ask()`、`t03-panel-judging`（圈选路径，不经过 `ask()`）、
  `t03-panel-open`（重开面板）、`newChat()`。**新增“一轮回答的起点”时必须补挂**，
  否则上一轮用户手动滚动留下的 `off` 会一直生效，那一轮的回答会出现在视野之外。
- 决策逻辑抽到了 `src/panel-scroll.ts`（纯算术、不碰 DOM），由 `test/panel-scroll.test.ts`
  的 19 个用例钉住；`panel.ts` 只负责测量与应用。这么做的原因是：jsdom 里 `scrollHeight`
  恒为 0，直接测 `panel.ts` 得不到有效断言，而把「该不该动、动到哪」变成输入输出的纯函数后
  就能测了 —— 上面的 ⑤ 分支 bug（冲过头再回拉）正是靠轨迹回归用例抓出来的。
- **测量层**（`scrollNow()` 怎么读布局）单测覆盖不到，2026-12-04 用一次性脚本接过真 Chrome
  的排版引擎验证过四个场景：短回答单调推进到「提示条贴顶（anchorGap = 8）」后冻结；
  用户中途上滑后位置一个像素都不再变；一次性涌入（非流式回落）拉回后答案开头没被切掉；
  清空后重问能从顶部重新开始。脚本没进仓库（不引 playwright 依赖），要复现就照上面四条重写。
  顺带记一个坑：验证时必须让回答**真的撑过一屏**，否则 `max` 很小、几步就到顶，
  「越过一屏后是否冻结」这条根本跑不到 —— 第一版脚本就是这么假绿的。

---

## 13. 变更记录：修「回答完成时鼠标图标抖动」（2026-12-04）

**现象**（master 报）：回答一结束，鼠标指针上的图标会不受控地抖一下 / 变一下。

**定位方法**：不靠读代码猜，直接照 `panel.html` 的真 CSS + `tokens.css` 拼一个复现页，
用 CDP 驱动真 Chrome 的排版引擎逐帧采样。过程中**否掉过三个候选根因**（都别再去查）：

- `src/stream-render.ts:156` 的 `this.target.innerHTML = this.mdHtml + tail`（每帧整棵子树重建）：
  实测节点身份每帧都变（59/59 帧），但**光标值变化 0、往返 0**。同构替换不改 `cursor` 判定。
- flex 把气泡压扁：`.msg.assistant` 带 `overflow: hidden`，本是 column flex 的直接子项会被压到容器高；
  但真结构是 `.message-row > div > .msg`，中间那层无 overflow、走 `min-height: auto` 靠内容撑高。
  实测 `lastRowH=2113 / mdScrollH=2091 / clipped=0`，没被裁。
- JS 定时器 / Rust 侧改光标：`panel.ts` 全文件 rAF 只有 `scrollSoon` 内一处；
  `src-tauri/src/*.rs` 搜 `set_cursor|cursor_icon|CursorIcon` 命中 0。

**根因（两条，互相独立，都实测到具体数字）**

| # | 根因 | 位置 | 实测 |
|---|---|---|---|
| ① | 回答结束后 `attachShot()` 把圈选截图 append 进 `.msg.selection` 圈选条，而**那条在回答之上** ⇒ 下面所有内容（含指针下那段文字）整体下移。插完只调 `scrollSoon()`，但此刻 `scrollMode` 已是 `off`，`scrollSoon` **直接 return**，补偿从未发生 | `src/panel.ts` `attachShot()` 的 `note.appendChild(img)`；`scrollSoon()` 的 `if (scrollMode === "off" \|\| scrollFrame) return;` | 一张 600×360 图 = **205px**，正好一整段高度。旧行为位移 205px，新行为 0px |
| ② | `#msgs` 同时写了 `scrollbar-width: 4px`（**非法值**，标准只收 `auto\|thin\|none`，Chromium 整条丢弃）与 `scrollbar-color`（非 auto ⇒ 切到标准滚动条路径，**连带废掉** `::-webkit-scrollbar{width:4px}`）⇒ 实际滚动条 15px 且**占宽**；内容一跨过一屏 `clientWidth` 就从 500 跳到 485，每段按新宽度重新折行 | `panel.html` 原 `#msgs` 的 `scrollbar-width` / `scrollbar-color` 两条 + `#msgs::-webkit-scrollbar` | 占宽 **0 → 15**；`scrollbar-width` 取值校验：`4px`→被丢弃、`12px`→被丢弃、`thin`/`auto`/`none`→接受 |

「光标图标抖」是这两条位移的**可见症状**：内容在动 ⇒ `document.elementFromPoint` 命中的元素
每帧都在换（`DIV.md` ↔ `IMG.sel-shot`，后者 `cursor: zoom-in`）⇒ 图标跟着变。

**改了什么**

| 面 | 改造前 | 改造后 |
|---|---|---|
| 滚动条声明 | `scrollbar-width: 4px` + `scrollbar-color` + `::-webkit-scrollbar{width:4px}` | 删前两条（让 webkit 的 4px 真正生效），加 `scrollbar-gutter: stable` 把槽位**常驻** |
| 截图插入 | `note.appendChild(img)` 后 `scrollSoon()`（本轮已 `off` ⇒ 空转） | 包进 `keepViewportStable(() => {...})`：先记 `scrollHeight`，改 DOM，再按差值补 `scrollTop` |

`keepViewportStable()` 放在 `src/panel.ts` 滚动策略应用层（`stopFollowingByUser` 之前）。
它的语义是「**抵消自己造成的位移**」，不是「跟随」—— 所以**不受 `off` 约束**。
这点是刻意的：把补偿塞进 `scrollSoon` 会让 `off` 变成一个软绵绵的东西，
用户手动滚上去之后又会被拽回来，那正是上一批（§12）刚修好的毛病。

**判据**

- `pnpm typecheck` / `pnpm lint` / `pnpm test`（86 passed）/ `pnpm build` / `node tools/audit-icons.mjs` 全过。
- `#msgs` 宽度稳定性：内容「不溢出 / 溢出 / 再回落到不溢出」三种状态下 `clientWidth` **恒为 496**、
  槽宽**恒为 4**。出现第二个取值即说明 `scrollbar-*` 那两条又被写回去了。
- 截图插入：被追踪段落的 `getBoundingClientRect().top` 在插入前后**完全相等**（0px 位移）；
  边界（视野在顶时插入）`scrollTop` 不为负。
- 复核命令（去注释后比对，避免误命中注释里引用的旧代码）：
  `[regex]::Replace($css, '(?s)/\*.*?\*/', '')` 后**不应**再出现 `scrollbar-width:4px` /
  `scrollbar-color: rgba`，**应**出现 `scrollbar-gutter: stable`。

**已知取舍**

- `scrollbar-gutter: stable` 让滚动条槽位**永远占 4px**，即使内容不足一屏。
  代价是窄窗下右边恒有一条 4px 空槽；换来的是宽度绝对不跳。若要改成「按需占位」，
  等于把②重新引回来 —— 别改。
- `keepViewportStable` 只补偿 `#msgs` 内部的位移，**管不到窗口尺寸变化**
  （用户拖右下角手柄时内容重排是预期行为，不做补偿）。
- 同类风险点：任何**往已完成回答的上方插内容**的新功能都必须走 `keepViewportStable`。
  目前只有 `attachShot()` 一处在做这件事；`attachKnowledgeBar()` / `markAnswerSaved()`
  是往气泡**内部下方**追加，不推动上方文字，无需补偿（实测确认）。

---

## 14. 变更记录：修「快捷键圈选在终端上异常大量圈选」（2026-12-04）

**现象**（master 报）：在终端窗口里按住圈选快捷键（默认 `Alt+1`），会连续蹦出大量截图与
判读结果；在浏览器/编辑器里同样的手法基本不出事。

**取证方式**（不靠猜：读代码 + 真实日志双向印证）

- 日志在 `C:\Users\17328\AppData\Local\kmp\`：`kmp-YYYYMMDD.log`（全量）+ `logs\t02-lasso-YYYYMMDD.log`
  （结构化 JSON lines，`stage` ∈ arm/sample/release/disarm/persist/judge/wheel）。
- 爆发样本 `09:23:02–09:23:15`（约 12 秒）逐条计数：

| 指标 | 数值 |
|---|---|
| `WM_HOTKEY id=1` 投递 | **157** 条 |
| 物理「按住」实际发生 | **2** 次（70 条/2.09s、85 条/2.51s）+ 2 次单击 |
| `armed set -> true` | 51 |
| `主键已松开 → finish_lasso_on_release` | 51 |
| `点按（未观测到按下）` | 66 |
| `补全完成` / `截图已保存` | 45 / 45 |
| `起笔` / `进入笔画` / `OVERLAY 已显示` | **0 / 0 / 0** |

45 张截图**全部**走「未起笔 → 单击自动扩展」`DEFAULT_W=200 × DEFAULT_H=120`（`src-tauri/src/lasso.rs:13-14`），
bbox 恒为 200×120，位置跟着光标从 `(151,509)` → `(234,570)` → `(280,595)` 连续推进 ——
说明用户当时**正在拖鼠标选文本**，而拖拽的按下事件掉进了「未 armed」的缝隙里被吞了。
`HKCU:\Control Panel\Keyboard` 实测 `KeyboardDelay=1 KeyboardSpeed=31`（系统最快重复速率）。

**根因（三条缺陷串联，缺一条都不会雪崩）**

| # | 缺陷 | 位置 |
|---|---|---|
| ① | 主键刻意不带 `MOD_NOREPEAT`（长按语义需要重复），键重复约 30ms/条；而泵每轮只取一条消息 + 无条件 `sleep(20ms)`，单条处理超 10ms 就开始积压。**处理慢本身就是积压源**：每条都要打日志、写 PNG、发事件 | `src-tauri/src/hotkey.rs` 泵主循环 |
| ② | `prev_primary_down = true` 硬编码，假设「WM_HOTKEY 一定是此刻按下」。积压消息一旦成立，下一拍轮询读到键已松开 ⇒ 判 `EdgeRelease` ⇒ 收尾 ⇒ 截图。**一次按住拆成几十次圈选** | `src-tauri/src/hotkey.rs` arm 分支 |
| ③ | `classify_hotkey_release` 的 `armed` 参数**硬编码 `true`**。真正 disarm 在 capture 线程，泵侧 `is_armed()` 还要几十毫秒才更新 ⇒ 同一次按下先后触发 `EdgeRelease` + `ClickTap` **两次收尾**（实测 51 次 arm 换来 66 次 ClickTap） | `src-tauri/src/hotkey.rs` 松开检测段 |

**为什么偏偏是终端**：仓库里**没有任何终端专属代码**（`src/`、`src-tauri/src/` 搜
`终端|terminal|conhost|mintty|WindowsTerminal` 命中 0）。终端只是把三条缺陷同时踩满：
在里面操作时热键按得更久（vim/复制粘贴）⇒ 积压更多；而每张截图都要写 PNG + 同步写日志
（`src-tauri/src/lib.rs:283-328`，全局 Mutex 下 `write_all`）⇒ 泵更慢 ⇒ 正反馈；
雪崩又把 armed 压成 0–20ms 的碎片 ⇒ 用户真正的拖拽起笔全被吞掉。

**改了什么**

| # | 改动 | 落点 |
|---|---|---|
| 1 | **排空同 id 重复消息** `drain_repeated_hotkey(id)`：`PeekMessageW(PM_NOREMOVE)` 先探一眼，紧跟的 `WM_HOTKEY id=1` 一次性取空，只留最新一条。语义无损 —— 所有重复表达的是同一件事「键还按着」。探测到非本 id 立刻停手，交给主循环按原逻辑分发（**不在排空里重写分发逻辑**） | `src-tauri/src/hotkey.rs` 抽成独立函数，MAIN 分支调用 |
| 2 | **陈旧消息闸门** `is_stale_hotkey_press(gap_since_last_ms)`：相邻两条同 id 消息间隔 `< AUTOREPEAT_GAP_MS`（120ms）即判为**自动重复**丢弃；第一条消息（`None`）永不丢弃。⚠ 判据在 §16 被彻底换掉 —— 这里记的是当时的样子 | 同上 + 纯函数 |
| 3 | `classify_hotkey_release` 的 `armed` 改传 `is_armed()` **真实值**，并新增第 5 参 `already_released`（本次按下是否已收过尾）彻底掐掉同一次按下的二次收尾 | `src-tauri/src/hotkey.rs` |
| 4 | **自动扩展冷却** `should_suppress_release(kind, cooling)`：冷却窗口（`RELEASE_COOLDOWN_MS = 400`）内**只掐 `ClickTap`**，且掐掉时**必须顺手 `disarm_reason("cooldown")`** | `src-tauri/src/hotkey.rs` |
| 5 | armed 期间的重复消息**不再逐条打日志**（原来每秒约 33 行，而写日志正是拖慢泵的东西）。排空条数改为**累计**，在本次按下收尾/空闲时汇总成一行 | 同上 |

**为什么改动 2 最终改成看「消息密度」而不是「物理键态」**：最初写的是
`!phys_down && just_released`（键此刻已松开 **且** 刚收过尾），本意是避开「泵被拖慢时把
正常点按判成残留」。但它把一个自反馈埋进了系统：`just_released` 只有 400ms 宽，冷却一过期，
仍在队列里的残留就又变成「新鲜按下」—— 于是每 430ms 自动扩展一次，见 §16。
真正与状态无关的量只有**事件间隔**：键自动重复的间隔恒为 30–62ms（系统重复速率决定，
和用户按多快无关），而任何一次真实按下的第一条消息前面都不会贴着另一条同 id 消息。

**为什么改动 4 只掐 ClickTap**：45 张截图全部是「未起笔 → 自动扩展」，`起笔` 0 次 ——
真正的拖拽圈选速度受手速限制，不可能连发。把 `EdgeRelease` 也纳入冷却只会让手快的人
连做两次圈选时第二次被无声丢掉。

**为什么不给 WM_HOTKEY 打时间戳**：`lParam` 只有修饰键与 VK，`HOTKEY` 结构里没有时间字段
（带时间戳的是 Raw Input 的 `RAWKEYBOARD`）。曾写过一个 `hotkey_is_fresh(msg_ms, now_ms)`
按投递时间判新鲜度，**已删除** —— 时间根本取不到，且会把快速点按误杀。别把它捡回来。

**判据**

- `cargo test --lib` **741 passed / 0 failed**（其中 `hotkey` 模块 15 个，含 5 个新增：
  `already_released_blocks_second_finish_per_press`、`release_cooldown_ok_cases`、
  `stale_press_is_decided_by_message_density`（**此名已在 §17 改成 `arm_requires_a_real_key_down`**）、
  `cooldown_never_drops_a_real_lasso`、`drain_takes_only_adjacent_same_id_messages`）。
- 排空逻辑走的是**真 Windows 消息队列**测试（`PostThreadMessageW` 造队列
  `[1,1,1,1] [id=4] [1,1,1]`），断言的正是「取走了 3 条、停手在 id=4、后面 3 条没被碰」。
  这层不能只靠纯函数：本次事故整个出在「队列堆了多少、按什么顺序取」上。
- `cargo check --all-targets` 通过。`cargo build` 在应用**正在运行**时会因
  `failed to remove file ...\debug\kmp-app.exe` 失败（Windows 不允许覆盖运行中的 exe），
  先退出 KMP 再构建。
- 真机复验（要看日志）：按住热键 2 秒 → `armed set -> true` **只应出现 1 次**；
  松开后应出现**一行** `本次长按共排空 N 条重复 WM_HOTKEY`（N 与按住时长成正比）；
  不应再出现「点按（未观测到按下）」的连发。

**已知取舍**

- 冷却 400ms 期间如果用户用「点按」方式连续触发自动扩展，第二次会被丢弃并 disarm。
  这是刻意的下限 —— 自动扩展是兜底功能（真正的用法是拖一圈），连按两次多半就是误触。
- 排空只处理**紧跟**的同 id 消息。若队列里夹了别的热键消息，排空到此为止，
  后续仍可能积压 —— 但那时已经不会造成雪崩（`already_released` + 冷却两层兜着）。
- 本次**没有**动 capture 线程的收尾流程。60s 硬超时兜底当时也没动 —— 但那正是
  下一节（§15）事故的伏笔：收尾一旦丢失，键盘屏蔽就要硬撑满一分钟。

---


## 15. 变更记录：修 §14 引入的死锁 —— 圈选后整机卡死 38 秒（2026-12-04）

**现象**：用户报「在终端里尝试圈选，应用直接崩溃了，我电脑都卡死了」。

**先说结论：不是崩溃。** 进程一直活着（PID 23176，CPU 18.6s，51 线程，`Responding=True`），
没有 panic、没有 WER 转储、没有 Application Error 事件。真正发生的是：**全局键盘钩子
把除 Esc 外的所有按键吞了 38 秒**，整机看起来就是死机。根因是 §14 的修复本身。

### 15.1 根因：两个 ARMED 是异步的，而 §14 把重试路径堵死了

`hotkey::ARMED` 与 `capture::ARMED` 是两个**不同的原子量**。arm 事件要经 `lib.rs`
的转发线程 `armed_rx.recv()` → `capture::set_armed()` 才到 capture 侧，是异步的。

日志里那一刻（`kmp-20261204.log`）：

```
16:40:45.746  [HOTKEY] armed set -> true
16:40:45.746  [HOTKEY] 主键已松开 → finish_lasso_on_release   ← 同一毫秒
16:40:45.746  [CAPTURE] armed=true                            ← capture 侧这时才 armed
16:41:08.521  [LASSO] 键盘屏蔽=true                            ← 23 秒后用户按下鼠标
16:41:08.640  [LASSO] 笔画绘制结束 1 点
16:41:46.748  [HOTKEY] armed 超时 60s → disarm                 ← 键盘被吞 38 秒
```

链条：

1. 用户点按得快，泵读到 `WM_HOTKEY` 时键已抬起；§14 的 arm 分支**硬编码**
   `prev_primary_down = true`（谎报按下），于是同一拍底部的 `GetAsyncKeyState`
   就读出「松开边沿」→ 判 `EdgeRelease`。
2. `finish_lasso_on_release()` 只是 Post 一条消息；capture 线程收到时 `is_armed()`
   还是 false ⇒ **收尾被静默丢弃**。
3. 泵同时把 `released_this_press = true`（§14 为「同一次按下只收尾一次」加的），
   于是此后每一拍 `classify_hotkey_release` 都因 `already_released` 返回 `None`
   ⇒ **永远不会再重试**。
4. 用户随后起笔圈选：`capturing=true`、`键盘屏蔽=true`。松笔时 `WM_LBUTTONUP`
   只把 `GESTURE_STATE` 归 Idle，**capturing 与键盘屏蔽都还开着**（等热键收尾）。
5. 收尾已永久失效 ⇒ 只能等 60s 硬超时。这 38 秒里 `keyboard_hook_proc` 吞掉
   除 Esc 外的所有按键。

### 15.2 三处改动

| 文件 | 改动 | 为什么 |
|---|---|---|
| `src-tauri/src/hotkey.rs` arm 分支 | `prev_primary_down = true` → **`phys_down`** | 写死 true 是对系统撒谎，凭空造出一个不存在的松开边沿。用真实态会走 `ClickTap`，同样能收尾 |
| `src-tauri/src/hotkey.rs` 收尾段 | 新增 `should_defer_release(kind, capture_armed, capturing)` 闸门：capture 既没 armed 也没在圈选时**不上任何锁**，只跳过本拍重试；重试上限 `ARM_UNPROPAGATED_TICKS = 75`（≈1.5s），到点两边一起 `disarm_reason("unpropagated")` | 收尾发出去也是白扔；但绝不能同时 latch（那正是死锁成因）。有界重试既留了正常路径，又不会挂满 60s |
| `src-tauri/src/capture.rs` `WM_LBUTTONUP` | 加 `crate::lasso::set_key_block(false)` | 屏蔽的本意是「笔画进行中防误触」，笔画画完就没理由继续吞键。**这是釜底抽薪**：让「收尾丢失」不再等于灾难 |

另外把 `armed_since` 的硬超时**分档**：笔画已结束、仅在等热键松开
（`is_capturing() && !key_blocking()`）⇒ **3 秒**；否则保持 60 秒（不打断真的长笔画）。

### 15.3 判据（改这块之前先确认这几条仍成立）

- `should_defer_release` 为真时，**不得**写 `released_this_press`、**不得**写冷却。
  一旦 latch，就再也等不到下一次机会。
- 延后重试**必须有上界**。无界重试等于把「挂 60s」换成「挂到天荒地老」。
- 全局副作用（键盘屏蔽）必须有**不依赖异步链路**的解除路径。现在有两条：
  松笔即解、`disarm_reason` 顺手解。
- 单测锁住：`defer_release_until_capture_armed`（含「用户正在圈选时不许延后」）、
  `defer_retry_is_bounded`（上限换算成毫秒须落在 0.5~3s）。

### 15.4 教训

§14 的 `already_released` 修的是「同一次按下收尾两次」，却顺手把「第一次收尾没生效、
靠下一拍重试」这条唯一兜底也去掉了。**在一个异步链路上加互斥，必须先确认「失败后谁
来重试」**。当时的测试全绿、日志也看着对（arm 与收尾 1:1 不再雪崩），因为失败路径
需要「arm 事件传播延迟」这个窗口恰好被踩到 —— 而它只在真实点按下才出现。

**验证现状**：`cargo test --lib` 743 passed；`cargo check --all-targets` 通过。
**尚未真机复验** —— 需要在终端里按一下热键（不画）、再拖一圈，确认不再卡死。
（事后：真机试过了，卡死确实没再出现，但暴露出 §16 的另一个问题。）

---

## 16. 变更记录：修「274 次无效圈选」—— 陈旧判据换成了消息密度（2026-12-04）

> ⚠ **本节的做法已被 §17 推翻，只作为返工史保留。** 密度判据本身是错的
> （`gap` 量的不是消息间隔），真机数据又打回了一次。看代码请直接跳到 §17。

§15 修掉了「卡死 38 秒」，但用户随即回报：终端里**又出现大量重复的无效圈选**。
这次不是雪崩成 45 张，而是**每 430ms 一张**，稳定地刷。

### 16.1 根因：§14 的陈旧判据自己形成了一个极限环

`is_stale_hotkey_press(phys_down, just_released)` 判的是 `!phys_down && just_released`，
其中 `just_released` = 「距上次收尾 < `RELEASE_COOLDOWN_MS`(400ms)」。于是：

```
残留消息 arm  →  20ms 后读到键已松开  →  ClickTap  →  自动扩展截图  →  LAST_RELEASE_MS
                                                                        ↓
                        仍在队列里的残留 ←──  400ms 冷却过期  ←──────────┘
```

**冷却一过期，残留就重新满足「新鲜按下」**——因为它判的是「状态」，而状态会自己恢复。
周期因此被钉死在 `400ms + 一个轮询周期 ≈ 430ms`，与消息产生速度无关。

实测（`kmp-20261204.log`，12815 行，整天口径）：`armed set -> true` **73**、
`点按（未观测到按下）` **72**、`单击自动扩展` **124**、`丢弃陈旧 WM_HOTKEY` **64**，
而真正画出笔画的 `[LASSO] 起笔` 只有 **8** 次 —— **124 : 8**，绝大多数圈选不是用户画的。
arm 相邻间隔排序后是 `41, 41, 42, 43, 61×17, 62×16, 63, 65, 81, 82, 431, 431, 451, 452,
487, 489, 509, 757 …` —— 41~82ms 是键自动重复，**431/451/487 正是冷却周期的整数倍**，
一眼能看出循环。

循环的原文就长这样（`17:21:05.857` 丢残留 → `17:21:06.247` 又 arm，间隔 41ms，
按 §16.2 的密度判据本该被丢，当时却放行了）：

```
17:21:05.857  丢弃陈旧 WM_HOTKEY   ← 连丢 12 条（.857/.878/.918/.../.206）
17:21:06.247  armed set -> true                    ← 冷却一过期，残留复活
17:21:06.247  收尾下发时 capture 尚未 armed → 本拍跳过
17:21:06.267  点按（未观测到按下）→ 立即单击自动扩展
17:21:06.268  未起笔 → 单击自动扩展 @ (395,314)
17:21:06.300  armed set -> false …（下一轮 +430ms）
```

### 16.2 改动：判据从「状态」换成「事件间隔」

| # | 改动 | 落点 |
|---|---|---|
| 1 | `is_stale_hotkey_press(gap_since_last_ms: Option<u64>)`：`None` 永不丢弃（第一条消息），`Some(gap)` 当 `gap < AUTOREPEAT_GAP_MS` 时丢弃 | `src-tauri/src/hotkey.rs` |
| 2 | 新增 `pub const AUTOREPEAT_GAP_MS: u64 = 120;` = 实测最大重复间隔 62ms 的两倍余量，仍远低于人手连点下限 | 同上 |
| 3 | 泵内 `last_main_msg_ms: Option<u64>` 记住上一条同 id 消息被读到的时刻，算 `gap` 后立刻更新 | 同上 |
| 4 | 丢弃路径**不再逐条打日志**（残留被逐条消费时会刷几十行，而写日志正是拖慢泵的元凶），改为 `stale_dropped_this_burst += 1`，在 disarm / 空闲时汇总一行 | 同上 |
| 5 | `phys_down` 只保留一处用途：`prev_primary_down = phys_down;`（§15 的真实态）。它**不再**参与陈旧判定 | 同上 |

**为什么密度判据没有极限环**：它只看「两条消息之间隔了多久」，不看系统当前处于什么状态。
无论冷却窗口在哪、无论已经丢了多少条，只要消息挤在自动重复的节拍里就会被一直丢弃；
而用户真正再按一下，间隔必然 ≥ 人手速度（≥120ms），一定放行。**判据本身不含被自己改变的
状态，就不会自反馈。**

### 16.3 判据（改这块之前先确认这几条仍成立）

- `AUTOREPEAT_GAP_MS` 必须 **> 实测最大自动重复间隔（62ms）** 且 **< 人手连点下限**。
  单测 `stale_press_is_decided_by_message_density` 用 `(62..150).contains(...)` 锁住这个区间。
- **第一条消息（`gap == None`）永远不得丢弃**。热键的第一下要是丢了，整个功能就没了。
- 丢弃路径**不许写日志**。写日志 = 拿全局文件锁 + `write_all`，它是泵被拖慢的源头；
  「一边被拖慢、一边为每条拖慢写一行」就是 §14 那个正反馈的雏形。
- `cargo test --lib` **743 passed / 0 failed / 5 ignored**（`hotkey` 模块 15 个）。
- 真机复验看这三条：按住热键 2 秒 → `armed set -> true` **只 1 次**；
  出现**一行** `共丢弃 N 条自动重复残留`；`单击自动扩展` 不再连发。

### 16.4 教训

**用「当前状态」去判「这条消息是不是旧的」，会形成与状态恢复周期同步的极限环。**
"旧" 是事件的属性，不是状态的属性 —— 能表达它的量必须是「事件之间隔了多久」这类
不会被自己改变的东西。这不是第一次：§14 的 `hotkey_is_fresh(msg_ms, now_ms)` 想法方向
是对的（看时间），只是当时误以为时间取不到就放弃了，转而用了错误的代理（物理键态）。
**取不到消息自带的时间戳时，就自己记「上一条什么时候读到的」—— 精度够用，且不被积压欺骗。**

另外：三次返工都在同一个函数上，每次门禁全绿、每次都「看起来对」，
因为错误只在真实硬件节奏下才显形（自动重复速率、20ms 轮询、400ms 冷却三者的公约数）。
**这类与真实时序耦合的 bug，纯函数测试只能锁住「我想要的语义」，锁不住「它会不会和现实
共振」——必须拿真日志算间隔分布。**

---

## 17. 变更记录：修「只有终端才雪崩」—— arm 判据最终改为只看物理键态（2026-12-04）

§16 上线后用户第三次回报，并且**直接推翻了前三版共同的前提**：

> 「这与按的时间没关系吧，只有在终端才出发，不应该是其他原因吗」

用户是对的。§14 / §15 / §16 三版判据都建立在一个通用机制上（长按自动重复 / 冷却周期 /
消息密度），而这些机制**在任何窗口都一样发生**，无法解释「只有终端」。用通用机制解释特异
症状，必然错。这一节是第四次返工，也是真正修掉的那一次。

### 17.1 前三版为什么全错：`gap` 量的不是消息间隔

第三版（§16）用 `gap = now - last_main_msg_ms` 判「这条消息是不是挤在自动重复节拍里」。
但 `last_main_msg_ms` 记的是**消息被读到的时刻**，不是**被投递的时刻**：

```
系统投递（30–62ms/条）→ [队列积压] → 泵读到 → last_main_msg_ms = 读到的时刻
                                        ↑ 中间若被日志锁/截图 I/O 阻塞 400ms，
                                          gap 就会是 400+ms
```

于是只要泵被阻塞一次，`gap` 就虚高一次 ⇒ 残留消息被当成「新按下」放行 ⇒ arm ⇒
20ms 后读到键已松开 ⇒ `ClickTap` ⇒ 自动扩展出一张 200×120 的截图 ⇒ **写截图日志 + 落盘 PNG** ⇒
泵更慢 ⇒ 下次阻塞更久。这是纯自反馈，**与窗口无关、与用户按多快无关**。

这解释了为什么「修三版都不对」：三版判据的输入信号本身被自己的副作用污染了。

### 17.2 真正的事实：这些消息本来就不该 arm

`WM_HOTKEY` 的语义是「**键被按下**」。读到它时，用 `GetAsyncKeyState(vk) & 0x8000` 问一次
「这个键此刻真的按着吗」：

- **按着** ⇒ 这是一次真实的按下。arm。
- **没按着** ⇒ 这次按下**已经结束了**（用户早已松手），这条消息是陈年残留；
  或者用户做了极快点按（按下与抬起都落在两次 20ms 轮询之间）。

关键认识：**这两种情况无法可靠区分，而且区分它们根本不重要** ——
把残留误当成按下的代价是**凭空一张截图**（用户已经在承受的第 124 次），
把极快点按误当成残留的代价只是**那一次点按不生效**。两害相权，选后者。

### 17.3 改动

| # | 改动 | 落点 |
|---|---|---|
| 1 | `pub fn should_arm_on_message(phys_down: bool) -> bool { phys_down }` —— arm 判据收敛成这一个纯函数 | `src-tauri/src/hotkey.rs` |
| 2 | 泵内 arm 分支：读 `GetAsyncKeyState & 0x8000`，为假就 `stale_dropped_this_burst += 1` 静默丢弃，绝不 arm | 同上 |
| 3 | arm 成功时打一行 `[HOTKEY] arm 现场 前台=<类名 \| 标题 \| exe名 (pid=N)> gap=<ms> phys_down=<bool>`（诊断用，见 §17.5） | 同上 |
| 4 | 删除 `ArmDecision` / `decide_arm` 三态判定，删除 `repeat_dropped_this_burst` —— 判断只剩「按着 / 没按着」两态 | 同上 |
| 5 | `AUTOREPEAT_GAP_MS` 降级为**日志与文档用常量**，不再是判据；`gap` 只进诊断日志；后因 `dead_code` 整个删除 | 同上 |
| 6 | 丢弃条数的汇总点从「未 armed 的 `else` 分支」移到**下一次 arm 成功时**（§17.7） | 同上 |

### 17.4 判据（改这块之前先确认这几条仍成立）

- **读到 `WM_HOTKEY(MAIN)` 时 `GetAsyncKeyState & 0x8000` 为假，一律不得 arm。**
  单测 `arm_requires_a_real_key_down` 锁住这条（`true → arm`、`false → 不 arm`）。
- 丢弃路径**不许写日志**，只做 `+= 1`。写日志 = 全局文件锁 + `write_all`，是泵被拖慢的
  源头；「一边被拖慢、一边为每条拖慢写一行」就是 §14 那个正反馈的雏形。
- arm 时打的那一行诊断日志是**唯一的例外**（每次按下最多一行），因为它是排查
  「只有终端」这类窗口特异性问题**唯一**的实证手段 —— 别再把它当成噪音删掉。
- `cargo test --lib` **743 passed / 0 failed / 5 ignored**（`hotkey` 模块 15 个）。
- 真机复验看三条：终端里按住热键 2 秒 → `armed set -> true` **只 1 次**；
  `arm 现场 前台=...` 那行能看出前台窗口是谁；`单击自动扩展` 不再连发。
- **已按此复验，并补了跨窗口对照 —— 见 §19。**

### 17.5 已知取舍

**「按住热键不拖拽、直接松开 ⇒ 自动扩展出一个默认框」这个用法从此失效。**
它不是设计目标，而是 §14 之前那条 `ClickTap` 兜底路径的副产品：日志里 8 次真实笔画
对应 124 次自动扩展，其中 45 张是在用户**正拖着鼠标选文本**时凭空插入的。
要圈选就拖一圈 —— 这也符合「圈选」这个词的字面语义。

### 17.6 教训（比修复本身重要）

1. **用通用机制解释特异症状，必然错。** 用户连续三次说「跟长按没关系」，三次都被我用
   「自动重复速率 / 冷却周期」挡回去 —— 那些数字都能对上，于是我就停了。但数字能对上
   只说明机制**存在**，不说明它是**这个**bug 的成因。判断标准应该是：**这个机制能解释
   「为什么只在终端」吗？** 不能，就还没找到。
2. **不要用被自己的副作用污染的信号做判据。** `gap` 之所以失真，恰恰因为泵被阻塞；
   而阻塞是「已经出了 bug」的表现。拿这样的量当输入，等于让错误自我放大。
   安全的判据是**外部、不受本进程行为影响**的量 —— 物理键态就属于这类。
3. **`if is_armed()` 会挡掉的东西，不可能是主因。** 按住期间的重复消息早在 arm 分支
   之前就被 `is_armed()` 吞了，所以「按住自动重复」从来不是雪崩的来源。这一点用户
   一句话就点到了，而我绕了三轮。
4. **诊断日志要打在「能区分假设」的位置。** 前三版都没有记录「arm 时的前台窗口」，
   于是「只有终端」这条最关键的相关性从头到尾没被验证过。§17.3 第 3 条就是补这个。

---

## 18. 变更记录：修 §17 自己引入的日志刷屏（2026-12-07）

§17 上线后真机验证通过（用户：**「现在在终端里不会出现重复无效圈选了」**），
但同一次验证的日志里暴露了 **§17 自己写下的新 bug**。

### 18.1 现象

`kmp-20261207.log` 08:06:25–27 这两秒内，`共丢弃 1 条「读到时键已松开」的消息（不再 arm）`
连出 **35 行**，每行数字都是 1，间隔 20–40ms。

### 18.2 原因

我把汇总写在了 `if is_armed() { … } else { … }` 的 **`else` 分支**里，而「未 armed」
是泵的**空转路径**：每 20ms 一轮都会走到。于是「攒够再汇报」退化成「每条残留下一拍
立刻汇报一行」。

```
丢弃 1 条 → 20ms 后 else 分支 → 写一行（拿全局文件锁 + write_all）→ 清 0 → …
```

这恰好是 §14/§17 反复禁止的那件事：**写日志本身就是拖慢泵的东西**。
一个纯粹为了"观察"而加的日志点，把自己变成了正反馈源。

### 18.3 改动

| # | 改动 | 落点 |
|---|---|---|
| 1 | 汇总点移出 `else` 分支，改到**下一次 arm 成功时**（arm 诊断日志之前），文案改为 `上一轮按下共丢弃 N 条…` | `src-tauri/src/hotkey.rs` |
| 2 | `else` 分支内改留一段注释，说明为什么**不能**把汇总放回这里（含 35 行的实测数字） | 同上 |

选「下一次 arm」而不是「定时器 / 累计阈值」的理由：它的**触发频率由真实按键次数决定**，
天然限流；空闲时一行都不写，而被丢弃的残留消息本来也只在按键附近产生 —— 汇报窗口
和产生窗口天然对齐，不丢信息。

### 18.4 判据

- **泵里任何日志点的触发频率都必须由外部事件（按键/窗口消息）决定，绝不能由轮询节拍决定。**
  轮询节拍是 50Hz=每秒 50 行；外部事件是用户按几次就几行。§17.4 那条「丢弃路径不许写日志」
  只说了前半句，这里补上后半句：**汇总路径也不许挂在轮询上。**
- 复验看：按住热键一次，`上一轮按下共丢弃 N 条…` 最多出现 **1 行**（且 N 是累计值）。

### 18.5 顺带确认的两件事（本次真机日志）

1. `arm 现场 前台=CabinetWClass | 哪里不会点哪里-github - 文件资源管理器 | explorer.exe (pid=10740) gap=13375ms phys_down=true`
   —— 诊断日志按设计工作，能直接读出前台窗口。
2. 那次测试**不在终端里**（前台是 explorer.exe），当时「只有终端」未被验证 ——
   **现已补完跨窗口对照，见 §19。** 那次日志的关键数字同样支持环已停止：
   `auto_expanded=true` 计数 **0**、`ClickTap` 计数 **0**、`armed set -> true` **1** 次。

---

## 19. 变更记录与实证：「只有终端」到底成不成立（2026-12-07）

§17 交付时留了一句「`只有终端` 这条相关性仍未被独立验证」。本节把它查完了。

### 19.1 结论（一句话）

**在当前构建里，前台窗口类型与 arm 行为完全无关。** 在 explorer / kmp 自身 / Notepad /
终端（普通权限）四种前台窗口下各按一次热键，每次都是**恰好 arm 1 次**、`auto_expanded=0`、
`ClickTap=0`（见 19.3）。「只有终端」不是终端的属性，而是**旧自反馈环**的表现形式 ——
环一断，终端和其他窗口就没有任何区别了。

### 19.2 复现方法（脚本在工作区根目录，不进仓库）

`D:\哪里不会点哪里\probe-hold.ps1`，用法：

```
pwsh -File .\probe-hold.ps1 -TargetPid <进程号> -ClassLike <窗口类名前缀> -HoldMs 1200
```

它只做三件事：切前台 → 按下 `Alt`、按下 `1` → 等 `HoldMs` → 按 `Esc` → 松开。
不移动鼠标、不画圈。之后读 `kmp-YYYYMMDD.log` 里的 `arm 现场 前台=` 行。

**两个会让实验悄悄失效的陷阱（都踩过）：**

1. **必须在松开 `1` 之前先按 `Esc`。** `Esc` 走 lasso 的取消通道
   （`src-tauri/src/lasso.rs:544`，`armed || capturing` 时 disarm），于是松开时已 not armed，
   不会走 `未起笔 → 单击自动扩展`。否则每次采样都会附带一张截图 + 一次搜索请求。
2. **UIPI：注入的按键过不了完整性级别差。** 本机唯一的终端是**管理员权限**的
   Windows Terminal，而探测进程是普通权限（`elevated=False`）。`SetForegroundWindow`
   能把它切到前台且返回 `True`，但随后注入的 `Alt+1` 被系统静默丢弃 ——
   日志里**一行 arm 记录都没有**。反向同样不成立：前台被高权限窗口占据时，低权限进程
   抢不走前台（`SetForegroundWindow` / `ShowWindow(SW_MINIMIZE)` / 模拟点击标题栏全无效）。
   **结论：做窗口特异性实验，必须用与目标窗口同等或更高权限的进程去发键**，
   或者让用户自己按。别把「切前台成功」当成「按键能到」。

### 19.3 实测表（同一天，同一构建 08:16:35，全程 285 行日志）

| 时刻 | 前台窗口 | `arm 现场 前台=` | arm 次数 | `auto_expanded` |
|---|---|---|---|---|
| 08:40:49 | explorer（托盘溢出窗） | `TopLevelWindowForOverflowXamlIsland \| 系统托盘溢出窗口。 \| explorer.exe` | 1 | 0 |
| 08:49:49 | kmp 自己 | `Tauri Window \| \| kmp-app.exe (pid=2416)` | 1 | 0 |
| 08:51:11 | 终端（普通权限） | `CASCADIA_HOSTING_WINDOW_CLASS \| KMP-PROBE2 \| WindowsTerminal.exe` | 1 | 0 |
| 08:52:15 | Notepad | `Notepad \| 无标题 - Notepad \| Notepad.exe` | 1 | 0 |
| 08:52:34 | 终端（普通权限，按住 1200ms） | 同上 | 1 | 0 |
| 08:52:37 | 终端（紧跟一次短按） | 同上 | 1 | 0 |

后三次的 `gap` 分别是 `64719ms / 18609ms / 3484ms` —— 依然在验证 §17 那条：
**`gap` 只是诊断量，全程没参与过任何判断。**

### 19.4 顺带发现：有一次手动按下完全没反应

用户自己按了一次热键，日志里**没有任何 arm 记录**，界面上也没有任何反应。
唯一留下的痕迹，是下一条 arm 行里的那句汇总：
`[2026-12-07 08:49:49.497] [HOTKEY] 上一轮按下共丢弃 36 条「读到时键已松开」的消息（不再 arm）`

**已确证的部分**：从上一次 arm 成功（08:40:49）到这一次之间，共丢弃了 **36 条**
`WM_HOTKEY(MAIN)` 消息，每条被读到的时候 `phys_down` 都是 false，于是全部按 §17 判据
丢弃，一次都没 arm。

36 条这个数量本身说明它是**自动重复**产生的：点按只会产生 1–2 条，只有按住才会 30ms 一条
地累积。所以那次按键**用了力按住、却没有得到任何响应**。
（注意 36 是**累计值**，无法区分「一次长按」与「几次分别按下」，日志里没有逐次的时间戳。）

**未确证的部分（不要当成结论）**：这 36 条为什么全都在松开之后才被读到。
`gap` 记的是「上一条同 id 消息**被读到**的时刻」，**不是**它到达的时刻，所以日志本身
区分不了这两种情况：
① 泵被占住 ≥1 秒（截图落盘、全局日志锁、后台回填都在泵线程上）；
② 消息在按键期间压根没被取走。
两者对用户的表现完全一样，也都指向同一条：**「读到」晚于「松开」就是这次无声失败的全部**。

（这一段最初被我写成了「泵忙才被吞」——那是把假设当结论。`gap` 在空闲时本来就会
自然变大：08:49:49 那次的 96500ms 只说明「上一条消息是 08:48:12 读到的」。）

**给用户的规避**（不依赖上面哪种成因，两条都成立）：按下去之后**等覆盖层真的出现
再松手**，别「按一下就松」；若发现没反应，松开重按一次即可（不会残留状态）。

### 19.5 判据（以后再看这块必须先确认）

- 任何「窗口特异性」结论都要有 `arm 现场 前台=` 的**直接对照**，不接受推理。
  本次的对照形式就是 19.3 那张表 —— 换窗口、其余条件不变，看行为是否变化。
- 实验脚本必须先按 `Esc` 再松开热键（见 19.2 第 1 条），否则会把截图/搜索混进样本。
- 注入类实验先确认权限级别（见 19.2 第 2 条）；`focused=True` 不代表按键能到。
- `cargo test --lib` 仍是 **743 passed / 0 failed / 5 ignored**。

---

## 附：本文的取数方式（复现用）

本文所有数字由一次性脚本从代码里读出，口径如下（复现时按此写）：

- **命令数**：`#[tauri::command]` 正则扫描 `src/**/*.rs`，与 `generate_handler![]` 列表取差集；
  权威口径以 `python tools/audit_invoke_keys.py` 为准（它会剥掉条目上的 `#[cfg]` 属性）。
- **行数**：`bytes.count(b'\n') + 1`（**不是** 编辑器显示的"行数"）。
- **schema 版本**：`migrations.rs` 里 `user_version = N` 字面量与 `migration_vN` 函数名取最大值。
- **窗口**：解析 `tauri.conf.json` 的 `app.windows`。
- **测试数**：以 `cargo test --list` 为准（**实际编译进去的**）；`#[test]` 字面计数只能当对照 —— 两者差额来自注释里提到标记 + `#[cfg]` 门控。
