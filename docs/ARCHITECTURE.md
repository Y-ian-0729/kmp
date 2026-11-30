# KMP 架构总览（对齐现状）

> **STATUS: ACTIVE** —— 本文件是 KMP 当前架构的**唯一现状描述**。
> **基线：`4720e2b`**（`master`，485 commits / 625 tracked files）
> **本文生成于 2026-10-11**，配套审计报告 `KMP-全量审计报告-2026-10-11.md` 与整改批次 B1–B11。
>
> ⚠ **数字口径**：本文所有计数（命令数、行数、版本号、窗口尺寸）都是
> **从代码里程序化取数**得出的，不是凭记忆写的。上一版（2026-09-20）的 7 处漂移
> 正是"凭记忆写数字"造成的 —— 见 §8.1。**改本文前请先重新取数。**
>
> 历史文档（`archive/` 下的 `system_design_v2.md`、`design-full-self-hosted-v2.*`、
> `ui-execution-plan-v1.*`、`UIplan.md`、`ARCHITECTURE-旧版-2026-09-20（已被 D4-a 重写）.md`）
> **描述的是设计意图或旧版本，不作为现状依据**。交接文档
> `00-README-交接说明-2026-09-11（已归档）.md` 已移入 `archive/`（其 9 条结构性声称全部失效，见 §8.1）。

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
- `present.rs`（712 行死代码）—— 已于指令九十五删除：`PresentCmd` 全项目零发送点，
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
首行是 `#` 导致全部校验失败、从未落盘）——已在指令九十修正。

### 5.1.1 frontmatter 写入（指令九十二）

**不变量**：frontmatter 的写入只有 `vault_io::set_fm_line(lines, key, value)` 一个实现
（原先 fsrs.rs / scheduler.rs 各有一份逐字节相同的拷贝，已合并；二者已随复习体系下线）。
语义是「以 `key:` 定位替换该行，其余行**逐字节保留**」。

**禁止**按解析结果重建 frontmatter。`parse_frontmatter` 只支持一层嵌套、不支持行内数组、
会静默忽略不认识的字段 —— 用它回写会让未知字段/注释/多行值永久消失（真实数据丢失路径）。
`writeback` 原先的 `render()` 正是这样做的，已在指令九十二改为就地打补丁
（`FmDoc.head_lines` 保留原始行，解析器只负责读值）。

### 5.2 路径安全（指令九十建立）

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
| ~~`present.rs` 独立进程内分层窗口~~ | **已于指令九十五删除**（死代码，见 §3） |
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
详见 [如何启动与确认版本.md](如何启动与确认版本.md)。

**确认当前跑的是哪一版**（三处都报 commit，不必猜）：
托盘 tooltip 悬停 · `kmp-app.exe version` · 日志首屏 `[BUILD]` 行。

`CARGO_HOME=D:\dev\.cargo`（本机）；crates.io 索引直连可用，**无需配 cargo 镜像**。

### 7.2 验证分层

| 层 | 命令 | 说明 |
|---|---|---|
| L1 | `cargo build` / `cargo test --no-run` / `pnpm build` / `tsc --noEmit` | 编译与静态 |
| L2 | `cargo test` | 单元测试。**权威口径**（`cargo test --list`，2026-10-11 实测）：`--lib` **393** 条、全部目标 **396** 条、release `--lib` **389** 条；`--ignored` 5 条。字面计数：`#[test]` **459** 处、`#[ignore]` 纯属性行 **10** 处（差额来自注释里提到这些标记 + `#[cfg]` 门控掉的测试）。实跑 debug：**388 passed / 0 failed / 5 ignored** |
| L3 | `KMP_*_SELFTEST=1` 系列 | 端到端自检；无头跑用 `KMP_SELFTEST_EXIT=1` + `KMP_SELFTEST_EXIT_MS` |
| L4 | 桌面冒烟 | 见 `docs/整改验证证据-指令九十.md` §6 的 15 项清单 |
| L5 | 数据安全 | 快照存在 / 数量守恒 / 迁移可逆 / 无残留 tmp |
| **L0（新增）** | `python tools/audit_invoke_keys.py` | **IPC 契约门禁**：前端 invoke 键名对账（270/270）+ 命令注册对账（115/115，差集 0） |

> ⚠ **`cargo test --release` 与 `cargo test` 的差异**：`kmp_selftest` 的判据是
> `any(kmp_selftest, test)`（见 §7.4），所以**测试在两种 profile 下都开**，
> 不存在"release 下测试变少"的情况。

**测试隔离约定**：自检通过 `KMP_VAULT_ROOT` / `KMP_VAULT_CARDS` / `KMP_VAULT_INDEX` / `KMP_CONVERGE_OUT` /
`KMP_DB_PATH` / `KMP_APP_DATA` 指向临时目录。

**⚠ 三点实测补充（指令九十八，2026-09-22；同日二次修订）**：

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

完整台账见 [`审计整改台账.md`](审计整改台账.md)。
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
> 撤回 (a) 的依据：删除**不是遗留垃圾，而是有计划、有编号、已验收的替换** ——
> 权威计划 `_archive/runs/study/_重构进度.md` §2 台账 7 步全 ✅，且其 §4 记明了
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

## 附：本文的取数方式（复现用）

本文所有数字由一次性脚本从代码里读出，口径如下（复现时按此写）：

- **命令数**：`#[tauri::command]` 正则扫描 `src/**/*.rs`，与 `generate_handler![]` 列表取差集；
  权威口径以 `python tools/audit_invoke_keys.py` 为准（它会剥掉条目上的 `#[cfg]` 属性）。
- **行数**：`bytes.count(b'\n') + 1`（**不是** 编辑器显示的"行数"）。
- **schema 版本**：`migrations.rs` 里 `user_version = N` 字面量与 `migration_vN` 函数名取最大值。
- **窗口**：解析 `tauri.conf.json` 的 `app.windows`。
- **测试数**：以 `cargo test --list` 为准（**实际编译进去的**）；`#[test]` 字面计数只能当对照 —— 两者差额来自注释里提到标记 + `#[cfg]` 门控。
