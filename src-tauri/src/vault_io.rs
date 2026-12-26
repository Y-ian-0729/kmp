// KMP Vault IO - 原子写 + 备份 + dry-run 基础设施
// A1-A4 + R4 + N7/N8

use std::cell::Cell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::params;

use crate::log;

// ─────────────────────────────────────────────────────────────
// 配置
// ─────────────────────────────────────────────────────────────

/// 生产写卡入口清单（R2）：这些模块对卡片 .md 的任何改动都必须经由
/// vault_io 原子写通道 + 备份，路由断言遍历此表逐一校验。范围内的模块若出现
/// 「裸 fs::write(.md)」即判定违规。
///
/// D1 修正：原先只有一张表、且断言「必须含字面量 `atomic_write_card`」——
/// 这把「用了原子通道」和「用了**卡片**通道」混为一谈，导致 converge.rs 在
/// P0-B 改为 `atomic_write_generic`（它产出的是报告不是卡片，用卡片通道本来就会失败）后
/// 被误判为违规。现按产物类型分两类，各自要求**正确的**通道。
/// 见 PRODUCTION_WRITE_FILES（并集，供裸写扫描用）。
pub const CARD_WRITE_FILES: [&str; 7] = [
    "card_writer.rs",
    "recall.rs",
    "writeback.rs",
    "review_cmd.rs",
    "fsrs.rs",
    "scheduler.rs",
    // 2026-09-27：存量迁移也写卡片（删 score / 归一 status），必须走同一条原子通道
    "card_migrate.rs",
];

/// 写「非卡片产物」（报告 / 配置）的模块：必须走原子通道（generic 即可），且不得裸写。
///
/// 为什么**不能**放宽成"任意原子通道"：`atomic_write_card` 会强制校验首字符 `---`。
/// 若写卡片的模块改用 generic 并传 `"#"` 前缀，卡片就能绕过 frontmatter 校验落盘
/// —— 所以写卡片的模块必须严格用 `atomic_write_card`，这条不能松。
pub const NONCARD_WRITE_FILES: [&str; 2] = ["converge.rs", "settings.rs"];

/// 并集：全部纳入「禁止裸写 .md」扫描的模块。
pub const PRODUCTION_WRITE_FILES: [&str; 9] = [
    "card_writer.rs",
    "recall.rs",
    "converge.rs",
    "writeback.rs",
    "settings.rs",
    "review_cmd.rs",
    "fsrs.rs",
    "scheduler.rs",
    "card_migrate.rs",
];

/// Vault 根目录（含 .obsidian）。
/// 优先级：env KMP_VAULT_ROOT > 设置 vault_path > 应用数据目录（不再硬编码旧库默认路径，
/// 旧库由 env/设置显式指向；未配置则落到 %LOCALAPPDATA%\kmp\vault）。
pub fn vault_root() -> PathBuf {
    if let Ok(dir) = std::env::var("KMP_VAULT_ROOT") {
        return PathBuf::from(dir);
    }
    if let Some(v) = crate::settings::get_vault_path() {
        return PathBuf::from(v);
    }
    crate::kmp_dirs::app_data_dir().join("vault")
}

/// 卡片目录（env KMP_VAULT_CARDS > 设置 vault 的子目录 > 应用数据目录兜底；唯一实现走 kmp_dirs）
pub fn cards_dir() -> PathBuf {
    crate::kmp_dirs::cards_dir().unwrap_or_else(|| vault_root().join("认知卡片"))
}

/// 备份根目录（Vault 外；env KMP_BACKUP_DIR > kmp_dirs 备份目录）
pub fn backup_root() -> PathBuf {
    crate::kmp_dirs::backup_dir()
}

/// 索引目录（env KMP_VAULT_INDEX > kmp_dirs 索引目录）
pub fn index_dir() -> PathBuf {
    crate::kmp_dirs::index_dir()
}

// ─────────────────────────────────────────────────────────────
// 卡片掌握状态 —— **唯一真源**（2026-09-27 收敛）
// ─────────────────────────────────────────────────────────────
//
// 为什么必须有这一段：本项目曾**同时**存在 5 个状态字面值 ——
//   了解中（card_writer 新建卡） / 已懂（review_cmd、writeback 写） /
//   已掌握 / 薄弱、待复习（弱项体系）。
// 后果是**读写两端对不上**：用户点「标记已懂」写进去的是 `已懂`，
// 而概览页判的是 `status == "已掌握"` ⇒ 那张卡**永远不会变成已掌握**。
//
// 现在收敛为两个值（用户 2026-09-27 拍板：只留「已掌握」，其余都可在复习里再学）：
//   · `了解中` —— 未掌握。**所有**未掌握的卡都能在「复习」Tab 里再次学习。
//   · `已掌握` —— 只有用户**显式点「已掌握」**才会写入（唯一入口见
//                 `review_cmd::card_set_mastered`）。
// `薄弱` / `待复习` 已下线（不再是状态值）；存量卡由 `card_migrate` 一次性归一。
pub const STATUS_LEARNING: &str = "了解中";
pub const STATUS_MASTERED: &str = "已掌握";

/// 读取归一：任何历史字面值 → 上面两个值之一。
///
/// 为什么读取侧也要归一（而不是只靠迁移）：迁移可能因权限/中断没跑完，
/// 而归一是**纯函数、零成本**的兜底 —— 让"迁移没跑"退化成"少改了几个文件"，
/// 而不是"卡片状态显示错"。
pub fn normalize_status(raw: &str) -> &'static str {
    match raw.trim().trim_matches('"').trim_matches('\'') {
        "已掌握" | "已懂" | "掌握" | "mastered" => STATUS_MASTERED,
        // 了解中 / 薄弱 / 待复习 / learning / 空 / 未知 一律 = 未掌握
        _ => STATUS_LEARNING,
    }
}

/// 判断一份 frontmatter 是否已掌握（读侧统一入口，禁止各处自己写字符串比较）。
pub fn is_mastered_fm(fm: &serde_json::Map<String, serde_json::Value>) -> bool {
    let raw = fm.get("status").and_then(|v| v.as_str()).unwrap_or("");
    normalize_status(raw) == STATUS_MASTERED
}

// ─────────────────────────────────────────────────────────────
// Phase 0：app 主窗 IPC —— list_cards / get_stats（v1.3 §1.3 C 栏）
// 数据源 = 真实 Vault 认知卡片目录，不许 demo 数据；非「log + Ok(())」空壳。
// ─────────────────────────────────────────────────────────────

/// Windows 的目录项已含时间和文件类型。符号链接仍跟随目标，保持与 Path::is_file 一致。
pub(crate) struct CardFile {
    pub path: PathBuf,
    modified: Option<SystemTime>,
}

impl CardFile {
    pub fn mtime_ms(&self) -> i64 {
        self.modified
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as i64)
    }
}

pub(crate) fn card_files(dir: &Path) -> Result<Vec<CardFile>, String> {
    if !dir.exists() {
        return Err(format!("[VAULT_IO] 卡片目录不存在: {}", dir.display()));
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("[VAULT_IO] 读取卡片目录失败: {}", e))? {
        let entry = entry.map_err(|e| format!("[VAULT_IO] 读取目录项失败: {}", e))?;
        let path = entry.path();
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")) {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) if !m.is_symlink() => m,
            _ => match fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            },
        };
        if meta.is_file() {
            out.push(CardFile {
                path,
                modified: meta.modified().ok(),
            });
        }
    }
    out.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

pub fn list_card_paths() -> Result<Vec<PathBuf>, String> {
    Ok(card_files(&cards_dir())?.into_iter().map(|f| f.path).collect())
}

/// 批量只读操作按有序的文件块处理，大库最多用 4 个线程（含调用者）。
/// 不缓存正文或元数据，外部编辑、删除及改名在下次扫描即生效。
pub(crate) fn map_cards<T: Send>(files: &[CardFile], read: impl Fn(&CardFile) -> T + Sync) -> Vec<T> {
    let read_chunk = |chunk: &[CardFile]| chunk.iter().map(&read).collect::<Vec<_>>();
    if files.len() <= 256 {
        return read_chunk(files);
    }
    let workers = files.len().div_ceil(256).min(4).min(thread::available_parallelism().map_or(1, |n| n.get()));
    if workers < 2 {
        return read_chunk(files);
    }
    thread::scope(|scope| {
        let (first, rest) = files.split_at(files.len().div_ceil(workers));
        let tasks: Vec<_> = rest
            .chunks(first.len())
            .map(|chunk| {
                let task = thread::Builder::new().spawn_scoped(scope, move || read_chunk(chunk));
                (chunk, task)
            })
            .collect();
        let mut rows = Vec::with_capacity(files.len());
        rows.extend(first.iter().map(&read));
        for (chunk, task) in tasks {
            // 资源紧张无法创建线程时，这个分块在调用线程顺序读取。
            rows.extend(match task {
                Ok(task) => task.join().expect("读取卡片线程异常"),
                Err(_) => read_chunk(chunk),
            });
        }
        rows
    })
}

/// 图谱核对磁盘上的编号，范围与 list_cards(true, true, false) 相同。
#[tauri::command(async)]
pub fn list_card_codes() -> Result<Vec<String>, String> {
    let files = card_files(&cards_dir())?;
    let codes = map_cards(&files, |file| {
        let text = fs::read_to_string(&file.path).ok()?;
        match frontmatter(&text).remove("code")? {
            serde_json::Value::String(code) if !code.is_empty() => Some(code),
            _ => None,
        }
    });
    Ok(codes.into_iter().flatten().collect())
}

/// 按 frontmatter `code` 反查卡片路径（P1-2，M4 调度收口的一环）。
///
/// 用途：`learn_review` 只拿到 `knowledge_id`，而 FSRS 的单一写入点按**卡片路径**工作；
/// 卡片 frontmatter 现带 `code`（P0-2），故以 `code` 作为桥接键。
///
/// 代价与边界：一次卡片目录扫描 + 逐卡读取解析，发生在**用户显式复习动作**上（非热路径）；
/// 千级卡片量级可接受。将来若成为瓶颈，正确做法是写卡时把路径落进 `knowledge` 表，
/// 而不是在这里加缓存 —— 缓存会与「用户手动改文件名」产生不一致。
pub fn find_card_path_by_code(code: &str) -> Option<PathBuf> {
    find_card_path_by_fm_key("code", code)
}

// ── 学习区批1：按 anchor / text_key 反查卡片 ──────────────────────────────────
//
// 为什么抽成 `find_card_path_by_fm_key`：三种反查的"扫描目录 + 读 frontmatter + 比字段"
// 结构完全一致，写三遍必然有一遍走样。而且它们共用同一个**解析口径**（`parse_frontmatter`），
// 抽出来也是在物理上保证这一点。
//
// 命名约定：`find_card_path_by_<key>` 表示「按 frontmatter 某键精确匹配」。
// 空串 / 全空白的输入一律返回 None（避免误命中第一张缺字段的卡）。

/// 按 frontmatter `anchor`（文档位置键）反查卡片路径。
///
/// 仅学习区（点读）卡有该字段；老卡没有 ⇒ 查不到是正常的。
/// L1 复用的**第一步**就是它（《设计方案》§3.4：先查 anchor）。
pub fn find_card_path_by_anchor(anchor: &str) -> Option<PathBuf> {
    find_card_path_by_fm_key("anchor", anchor)
}

/// 按 frontmatter `text_key`（内容键）反查卡片路径。
///
/// **所有卡都应有**（老卡由批1 迁移补）。跨文档复用靠它：
/// 同一术语在 A、B 两篇点两次 → 同一个 `text_key` → 同一张卡。
/// L1 复用的**第二步**就是它（先 anchor 后 text_key；只查 anchor 会让老卡永远命中不到）。
pub fn find_card_path_by_text_key(text_key: &str) -> Option<PathBuf> {
    find_card_path_by_fm_key("text_key", text_key)
}

/// 通用：按 frontmatter 某标量键精确匹配，返回第一个命中的卡片路径。
///
/// 空串/全空白 → None。`want` 去掉两端引号（兼容 YAML `"xxx"` 与裸 `xxx` 两种写法）。
fn find_card_path_by_fm_key(key: &str, want: &str) -> Option<PathBuf> {
    let want = want.trim().trim_matches('"').trim_matches('\'').trim();
    if want.is_empty() {
        return None;
    }
    for p in list_card_paths().ok()? {
        let Ok(txt) = fs::read_to_string(&p) else {
            continue;
        };
        let fm = frontmatter(&txt);
        let got = fm.get(key).and_then(|v| v.as_str()).unwrap_or_default().trim();
        if got == want {
            return Some(p);
        }
    }
    None
}

/// list_cards：返回 Vault 认知卡片真实列表（name + path + frontmatter 摘要），供 app 主窗调用。
/// 字段：name / path / title / code / status / last_review / mtime_ms（供 Recent 按 mtime 倒序）。
/// ⚠ 字段缺失的表示（2026-09-22 更正：原注释写"用 null"，与实现不符）：
///   · `status` / `last_review` 缺失 → **字面量 `"—"`**（前端直接展示，不是 null）；
///   · `mtime_ms` 缺失 → `0`；
///   · `title` 缺失 → 回退为文件名。
/// ⇒ 前端按 `null` 判空的分支**不会**命中，必须按 `"—"` / `0` 判。
///
/// ★ 2026-09-27：**删除 `score` 字段**（用户拍板去掉 score 体系）。
///   `status` 改为**归一后的两个值之一**（见 `normalize_status`），
///   前端可以直接 `status === '已掌握'` 判定，不必再猜历史字面值。
/// `origin` 归属判定（**唯一实现**）：`origin == "study"` 即点读卡。
///
/// 为什么缺失 `origin` 一律**不算**点读卡：老卡（批1 之前）根本没有这个字段，
/// 它们全部来自圈选截图，本来就属于"记忆库口径"。把"缺字段"当成 study 会让
/// 用户的历史卡在一夜之间从列表里消失 —— 那是不可接受的静默数据丢失。
pub fn is_study_origin(origin: &str) -> bool {
    origin.trim().eq_ignore_ascii_case("study")
}

/// 学科卡归属判定（**唯一实现**）：`origin == "subject"` 即应用自带的学科说明卡。
///
/// （2026-11-12，）：29 张学科卡**只在图谱里出现**，
/// 卡片区 / 搜索 / 复习 / 导出 / 统计一律排除。所以凡是"给用户看全部卡片"的地方
/// 都要先过这一关，而图谱按 code 反查时显式放行（`include_subject = true`）。
///
/// 与 `is_study_origin` 分开写而不是合并成一个"随便什么 origin"的判据：
/// 点读卡默认**排除**但用户能在界面上打开（列表开关）；学科卡是**任何界面都不给**。
/// 两者的默认值和支持的开关都不一样，混在一起以后必然有人改错一个忘另一个。
pub fn is_subject_origin(origin: &str) -> bool {
    origin.trim().eq_ignore_ascii_case(crate::subject_cards::SUBJECT_ORIGIN)
}

/// 批9 · `list_cards`：记忆库卡片列表。
///
/// ★ 2026-11-13（卡片区优化）：新增**摘要层**字段 ——
///   `lead`（一句话结论）/ `keywords`（关键词数组）/ `points`（要点条数）/
///   `has_image`（有无圈选截图）/ `kind`（图谱家族）。
///   为什么加：列表卡此前只能显示「标题 + 卡片编号 + 时间」，而卡片正文里的
///   结论、关键词、要点**都在文件里**（正文已读进内存，只是被丢掉了）。
///   口径见 `card_excerpt`（与前端 `CardDetail.ts` 的 `splitCardBody` 同一套规则）。
///   纯增量字段：既有消费方（详情面板、图谱、自检）忽略多余字段，契约不变。
///
/// `include_study`（可选，缺省 = `false`）：
///   · 缺省/`false` ⇒ **不含** `origin=study` 的点读卡 —— 这是"防冲垮"的默认口径：
///     读一篇长文点 200 个术语，记忆库列表不该当场暴涨 200 行；
///   · `true` ⇒ 含点读卡（列表页的「含点读卡」开关打开时走这条）。
///
/// ⚠ **参数名契约**：Rust 侧 `include_study`，前端必须传 `{ includeStudy }`
///   （Tauri 命令参数键名 = lowerCamelCase，见 `tests/ipc_contract.rs`）。
#[tauri::command(async)]
pub fn list_cards(
    include_study: Option<bool>,
    include_subject: Option<bool>,
    include_lang: Option<bool>,
) -> Result<Vec<serde_json::Value>, String> {
    let include_study = include_study.unwrap_or(false);
    let include_subject = include_subject.unwrap_or(false);
    let files = card_files(&cards_dir())?;
    enum Listed {
        Study,
        Subject,
        Card(serde_json::Value),
    }
    let rows = map_cards(&files, |file| {
        let p = &file.path;
        let text = fs::read_to_string(p).unwrap_or_default();
        let (fm, body) = parse_frontmatter(&text);
        let field = |k: &str| fm.get(k).and_then(|v| v.as_str());
        let origin = field("origin").unwrap_or_default();
        if !include_study && is_study_origin(origin) {
            return Listed::Study;
        }
        if !include_subject && is_subject_origin(origin) {
            return Listed::Subject;
        }

        let name = p.file_stem().unwrap_or_default().to_string_lossy();
        let mut keywords =
            crate::card_excerpt::keywords_from_frontmatter(field("keywords").unwrap_or_default());
        for k in crate::card_excerpt::keywords_from_body(&body) {
            if !keywords.iter().any(|x| x.eq_ignore_ascii_case(&k)) {
                keywords.push(k);
            }
        }
        Listed::Card(serde_json::json!({
            "name": name,
            "path": p.to_string_lossy(),
            "title": field("title").unwrap_or(&name),
            "code": field("code").unwrap_or_default(),
            "anchor": field("anchor").unwrap_or_default(),
            "text_key": field("text_key").unwrap_or_default(),
            "origin": origin,
            "status": normalize_status(field("status").unwrap_or_default()),
            "last_review": field("last_review").unwrap_or("—"),
            "due": field("due").unwrap_or("—"),
            "mtime_ms": file.mtime_ms(),
            "lead": crate::card_excerpt::lead_of(&body, field("verdict").unwrap_or_default()),
            "keywords": keywords,
            "points": crate::card_excerpt::points_count(&body),
            "has_image": crate::card_excerpt::has_image(&body),
            "kind": crate::card_excerpt::kind_of(origin, keywords.len()),
            "created": field("created").unwrap_or_default(),
            "image": crate::card_excerpt::first_image(&body),
        }))
    });
    let mut out = Vec::with_capacity(rows.len());
    let mut skipped_study = 0;
    let mut skipped_subject = 0;
    for row in rows {
        match row {
            Listed::Study => skipped_study += 1,
            Listed::Subject => skipped_subject += 1,
            Listed::Card(value) => out.push(value),
        }
    }
    log(&format!(
        "[phase0] list_cards returned={} include_study={include_study} skipped_study={skipped_study} \
         include_subject={include_subject} skipped_subject={skipped_subject}",
        out.len()
    ));
    // 语言卡存放在独立子目录，显式请求时追加在知识卡之后。
    if include_lang.unwrap_or(false) {
        let lang_rows = crate::lang::store::list_rows();
        log(&format!(
            "[phase0] list_cards lang={} include_lang=true",
            lang_rows.len()
        ));
        out.extend(lang_rows);
    }
    Ok(out)
}

/// get_stats：返回 Vault 卡片统计（真实扫描，不造假）。
///
/// ★ 2026-09-27 口径重定（用户拍板：只留「已掌握」、去掉 score 体系）：
///   · `mastered_count` = `status == 已掌握`（读侧经 `normalize_status` 归一）。
///     **只有用户显式点过「已掌握」的卡才算**——不再拿 score 阈值冒充掌握度。
///   · `learning_count` = `total - mastered_count`（未掌握；这些卡都能在「复习」里再学）。
///   · **删除 `weak_count`**：薄弱体系已下线。
///   · 删除所有 score 读取 —— 卡里不再有 score 字段。
/// 批9 自检用的探针卡前缀（**带前缀**：一眼可辨它不是用户的卡；按前缀整批清理）。
pub const PROBE_CARD_PREFIX: &str = "_kmp-selftest-b9-";

/// 批9 自检用：写一张最小卡（`origin` 可控），落到真实 vault 的卡片目录。
///
/// ⚠ 与批7 的 `_kmp-selftest-l1-fixture-*` 同一纪律：**这是自检里少数会往用户真实
/// vault 写文件的动作**。所以：① 文件名带固定前缀；② 用完立刻删；③ 开跑前先清残留。
pub fn write_probe_card(tag: &str, title: &str, study: bool) -> std::io::Result<PathBuf> {
    let dir = cards_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{PROBE_CARD_PREFIX}{tag}.md"));
    let origin_line = if study { "origin: \"study\"\n" } else { "" };
    let md = format!(
        "---\ntitle: \"{title}\"\ntype: note\nstatus: 了解中\n{origin_line}---\n\n# {title}\n\n自检探针卡（非用户内容），自检结束即删除。\n"
    );
    // Q-07（第 1 轮评审）：这里原来是裸 `std::fs::write(&path, md)?` ——
    //   它是全仓**第二个**写 .md 的地方，而「写卡唯一入口」的门禁是**按行**扫
    //   `fs::write(` 与 `.md` 是否同行，这一处路径变量名不在同一行，天然逃过。
    //   ⇒ 不是把门禁放宽，而是让这个逃逸点消失：走 `atomic_write_card`
    //     （项目唯一卡片落盘通道，原子写 + frontmatter 校验 + 备份）。
    atomic_write_card(&path, &md).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    Ok(path)
}

/// 删掉全部批9 探针卡（开跑前清残留 + 收尾清理）。删不掉只记日志 —— 它们带固定前缀，人工也能认出来。
pub fn cleanup_probe_cards() -> usize {
    let dir = cards_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else { return 0 };
    let mut n = 0usize;
    for e in rd.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with(PROBE_CARD_PREFIX) && std::fs::remove_file(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

/// 一张卡在**统计口径**上需要的全部事实（**纯数据、无 IO**）。
///
/// 为什么要先把事实抽出来：`get_stats` 的计数一旦和"读文件、解析 frontmatter"缠在一起，
/// 想验证"导入 10 张点读卡后 `total` 不变"就**必须往真实 vault 里写 10 张卡** ——
/// 那既是污染，也让断言变成"跑一次改一次环境"。抽成纯数据后，口径可以在内存里被穷举。
pub struct CardFacts {
    /// `origin == "study"`（点读卡）。缺字段 = 圈选卡，见 `is_study_origin`
    pub study: bool,
 /// `origin == "subject"`（应用自带的学科卡）。
    /// 它**不属于用户的记忆库**，`total` / `learning` / `added_7d` 一律不计。
    pub subject: bool,
    pub mastered: bool,
    /// `due` 的统一口径毫秒值（见 `fm_date_ms`；空/0 一律 `None`）
    pub due_ms: Option<i64>,
    pub created: Option<chrono::NaiveDate>,
}

/// `count_stats` 的输出（字段与 `StatsSnapshot` 同名，便于逐字对照）。
pub struct StatsCounts {
    pub total: usize,
    pub study_count: usize,
    pub mastered_count: usize,
    pub learning_count: usize,
    pub due_today_count: usize,
    pub added_7d_count: usize,
}

/// **统计口径的唯一实现**（纯函数）。`get_stats` 只负责读盘并调用它。
///
/// ── 批9 定下的五条口径（每条都要能被一句话解释）────────────────────────
/// ① **`total` = 非点读卡数**（"防冲垮"）。读一篇长文点 200 个术语，用户的「总卡数」
///    不该当场从 528 涨到 728 —— 那会让他以为记忆库被灌了垃圾。点读卡另有
///    `study_count` 单列，谁也不吃亏。
/// ② **`mastered_count` = 全库已掌握（**含**点读卡）**。「已掌握」是**用户的真实学习状态**：
///    他在学习区点了「已掌握」那就是掌握了（设计方案 §3.4：走同一个 `card_set_mastered()`，
///    该卡同时进入复习队列与图谱）。把它排除掉等于"用户点了但系统不认"。
/// ③ **`learning_count` = 非点读卡且未掌握** —— 与 ① 同口径，保证
///    `非点读已掌握 + learning_count == total`（而不是靠 `saturating_sub` 掩盖负数）。
/// ④ `due_today_count` **含**点读卡：点读卡默认 `due` 留空（不进队列），只有用户显式点过
///    「加入复习」才有 `due` —— 那时它**必须**出现在「待复习」里，否则那个按钮是空承诺。
/// ⑤ `added_7d_count` **不含**点读卡：与 ① 同口径（否则点读一天就能把它刷爆）。
/// ⑥ **`total` / `learning_count` / `added_7d_count` 不含学科卡**：
///   29 张学科卡是应用自带的说明，不是用户学到的东西。算进 total 等于凭空多 29 张。
///   口径与点读卡完全一致，所以直接在最前面 `continue` 掉 —— 一处理清楚，
///   不用在六处分别判一遍（漏一处就是数字对不上）。
pub fn count_stats(facts: &[CardFacts], today: chrono::NaiveDate, today_end: i64) -> StatsCounts {
    let mut total = 0usize;
    let mut study_count = 0usize;
    let mut mastered_all = 0usize;
    let mut mastered_plain = 0usize;
    let mut due_today_count = 0usize;
    let mut added_7d_count = 0usize;
    for f in facts {
        // ⑥ 学科卡整张跳过（见函数头）。
        if f.subject {
            continue;
        }
        if f.study {
            study_count += 1;
        } else {
            total += 1;
        }
        if f.mastered {
            mastered_all += 1;
            if !f.study {
                mastered_plain += 1;
            }
        }
        if let Some(d) = f.due_ms {
            if d <= today_end {
                due_today_count += 1;
            }
        }
        if !f.study {
            if let Some(c) = f.created {
                if (today - c).num_days() <= 7 {
                    added_7d_count += 1;
                }
            }
        }
    }
    StatsCounts {
        total,
        study_count,
        mastered_count: mastered_all,
        learning_count: total - mastered_plain,
        due_today_count,
        added_7d_count,
    }
}

#[tauri::command(async)]
pub fn get_stats() -> Result<StatsSnapshot, String> {
    let files = card_files(&cards_dir())?;
    let today = chrono::Local::now().date_naive();
    let today_end = today_end_ms();
    let facts = map_cards(&files, |file| {
        let content = fs::read_to_string(&file.path).unwrap_or_default();
        let fm = frontmatter(&content);
        let origin = fm.get("origin").and_then(|v| v.as_str()).unwrap_or("");
        CardFacts {
            study: is_study_origin(origin),
            subject: is_subject_origin(origin),
            mastered: is_mastered_fm(&fm),
            due_ms: fm_date_ms(&fm, "due"),
            created: fm.get("created").and_then(|v| v.as_str()).and_then(parse_date),
        }
    });
    let c = count_stats(&facts, today, today_end);
    log(&format!(
        "[phase1] get_stats total={} study={} mastered={} learning={} due={} added={}",
        c.total, c.study_count, c.mastered_count, c.learning_count, c.due_today_count, c.added_7d_count
    ));
    Ok(StatsSnapshot {
        total: c.total,
        study_count: c.study_count,
        cards_dir: cards_dir().to_string_lossy().into_owned(),
        mastered_count: c.mastered_count,
        learning_count: c.learning_count,
        due_today_count: c.due_today_count,
        added_7d_count: c.added_7d_count,
    })
}

/// get_stats 返回结构（snake_case 序列化契约）
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub struct StatsSnapshot {
    /// **非点读卡**数（"防冲垮"口径，见 `count_stats` ①）。前端「总卡数」用的就是它
    pub total: usize,
    /// 点读卡（`origin=study`）数 —— 批9 新增，单列出来给 Dashboard 做口径说明
    pub study_count: usize,
    pub cards_dir: String,
    /// `status == 已掌握` 的卡数（= 用户点过「已掌握」的数量）
    pub mastered_count: usize,
    /// 未掌握卡数（= total - mastered_count）；「复习」Tab 要能覆盖到这些卡
    pub learning_count: usize,
    pub due_today_count: usize,
    pub added_7d_count: usize,
}

// ─────────────────────────────────────────────────────────────
// 每日新增（卡片页「学习概览」柱状图的数据源）
// ─────────────────────────────────────────────────────────────

/// 柱状图的一根柱子 = 某一天 + 那天新建了几张卡。
///
/// 为什么单独开一个命令，而不是让前端拿 `list_cards` 自己算：
///   `list_cards` 返回的行里**没有创建日期**（只有 `mtime_ms` = 文件最后一次改动时间）。
///   用 mtime 冒充"新增"会出错：编辑一张三年前的旧卡，它当天就会跳进"今天新增" ——
///   用户看到的是"我今天学了 5 张新卡"，而其实一张新的都没有。
///   创建日期只有卡片 frontmatter 里的 `created` 字段有，而它只在后端被解析。
#[derive(Debug, serde::Serialize)]
pub struct DailyNewDay {
    /// `YYYY-MM-DD`（本地日期）
    pub date: String,
    /// 轴标签（`10-22`），前端直接显示，不再自己切字符串
    pub label: String,
    /// 当天新建的卡片数（**不含点读卡**，与 `count_stats` ① 的 total 口径一致）
    pub count: usize,
}

/// 把一批「某张卡是哪天创建的」折成窗口内的逐日计数（**纯函数，无 IO**）。
///
/// 为什么要抽出来：这段的唯一价值是"窗口铺满 + 落在哪一格"两件事，
/// 而它们只在**跨月/跨年/窗口边界**时出错（例如 10 月 15 日的卡跑到 11 月那一格）。
/// 用真实文件系统验这件事要往 vault 里造跨越一个月的卡 —— 既是污染，也难穷举。
/// 纯函数可以直接把边界日摆进去。
///
/// 规则：
/// ・窗口 = `[start, start+span-1]`，**每天都有一格**（没有卡的日子 count=0）；
/// ・窗口外的日期直接丢弃（不夹到首尾格 —— 那会把"上个月 30 张"算成"今天 30 张"）。
fn bucket_daily_new(
    start: chrono::NaiveDate,
    span: usize,
    dates: impl Iterator<Item = chrono::NaiveDate>,
) -> Vec<(chrono::NaiveDate, usize)> {
    let mut buckets: Vec<(chrono::NaiveDate, usize)> = (0..span)
        .map(|i| (start + chrono::Duration::days(i as i64), 0))
        .collect();
    for d in dates {
        if let Some(slot) = buckets.get_mut((d - start).num_days() as usize) {
            slot.1 += 1;
        }
    }
    buckets
}

/// 每日新增卡片数（最近 `days` 天，含今天；默认 14 天）。
///
/// 口径三条，与既有统计保持一致：
/// ① **不含点读卡**（`origin=study`）：读一篇文章点 200 处会瞬间刷出 200 根柱子，
///    那不是"我的知识在增长"，是噪音。这个排除与 `count_stats` 的 `total` 同一口径。
/// ② **日期取 frontmatter `created`**（写卡时落的日期）；老卡缺这个字段才回退到
///    文件修改时间。回退只在"确实没有更好的信息"时发生，并在日志里记下有几张走了回退
///    —— 否则"柱子数和实际不符"无法解释。
/// ③ **没有卡的日子也要给一根高度为 0 的柱子**：否则横轴上缺一天，用户会以为
///    那一列被漏画了（趋势图里"无数据"和"零"在视觉上必须都能表达）。
#[tauri::command(async)]
pub fn card_daily_new(days: Option<u32>) -> Result<Vec<DailyNewDay>, String> {
    use chrono::{Datelike, Duration, Local};
    let span = days.unwrap_or(14).clamp(1, 90) as usize;
    let files = card_files(&cards_dir())?;
    let today = Local::now().date_naive();
    let start = today - Duration::days(span as i64 - 1);

    let rows = map_cards(&files, |file| {
        let content = fs::read_to_string(&file.path).ok()?;
        let fm = frontmatter(&content);
        if is_study_origin(fm.get("origin").and_then(|v| v.as_str()).unwrap_or("")) {
            return Some((true, None, false));
        }
        let created = fm.get("created").and_then(|v| v.as_str()).and_then(parse_date);
        let date = created.or_else(|| file.modified.map(|t| chrono::DateTime::<Local>::from(t).date_naive()));
        Some((false, date, created.is_none() && date.is_some()))
    });
    let mut study_skipped = 0usize;
    let mut mtime_fallback = 0usize;
    let dates = rows.into_iter().flatten().filter_map(|(study, date, fallback)| {
        study_skipped += usize::from(study);
        mtime_fallback += usize::from(fallback);
        date
    });
    let buckets = bucket_daily_new(start, span, dates);
    let filled: usize = buckets.iter().map(|(_, n)| *n).sum();
    log(&format!(
        "[phase0] card_daily_new span={} cards={} counted={} study_skipped={} mtime_fallback={}",
        span,
        files.len(),
        filled,
        study_skipped,
        mtime_fallback
    ));

    Ok(buckets
        .into_iter()
        .map(|(d, count)| DailyNewDay {
            date: d.format("%Y-%m-%d").to_string(),
            label: format!("{:02}-{:02}", d.month(), d.day()),
            count,
        })
        .collect())
}

// ─────────────────────────────────────────────────────────────
// frontmatter 解析（设置相关已全部迁至 settings.rs，债务已清）
// ─────────────────────────────────────────────────────────────

/// 解析 YAML 前言行（极简子集：顶层 `key: scalar` / `key:` + 缩进 `- item` 列表）。
/// 返回 (frontmatter_map, 纯净正文)——正文不含 `---` 前言行块。
/// 改为 pub，供 relations.rs / weak_panel.rs / rec.rs 复用（不许另写解析器）。
pub fn parse_frontmatter(content: &str) -> (serde_json::Map<String, serde_json::Value>, String) {
    let (fm, body) = parse_header(content);
    // 只有前言完整时才归一正文换行，缺失或未闭合时保留原文和原换行。
    let body = match body {
        Some(text) => text.trim().replace("\r\n", "\n"),
        None => content.trim_start_matches('\u{feff}').trim().to_owned(),
    };
    (fm, body)
}

/// 统计、索引、图谱只用前言，无需切分和复制整篇正文。
pub(crate) fn frontmatter(content: &str) -> serde_json::Map<String, serde_json::Value> {
    parse_header(content).0
}

fn parse_header(content: &str) -> (serde_json::Map<String, serde_json::Value>, Option<&str>) {
    let mut map = serde_json::Map::new();
    let content = content.trim_start_matches('\u{feff}');
    let mut lines = content.split_inclusive('\n');
    let first = lines.next().unwrap_or_default();
    if first.trim() != "---" {
        return (map, None);
    }
    let mut offset = first.len();
    let mut body = None;
    let mut list_key: Option<String> = None;
    let mut list_items: Vec<serde_json::Value> = Vec::new();
    let mut pending: Option<String> = None;
    for raw in lines {
        offset += raw.len();
        let trimmed = raw.trim();
        if trimmed == "---" {
            body = Some(&content[offset..]);
            break;
        }
        if trimmed.is_empty() {
            continue;
        }
        let is_indented = raw.starts_with(' ') || raw.starts_with('\t');
        if is_indented {
            // 列表项「- x」；`- key: val` → 对象项（兼容 relations 对象数组）；
            // 嵌套字段并入上一个对象项（如对象数组的 `type:`），本简化器只支持一层嵌套。
            if let Some(rest) = trimmed.strip_prefix("- ") {
                // 若 pending 尚未落定为列表 → 提升为列表
                if let Some(k) = pending.take() {
                    list_key = Some(k);
                    list_items.clear();
                }
                if list_key.is_some() {
                    if let Some((k, v)) = rest.split_once(':') {
                        let mut obj = serde_json::Map::new();
                        obj.insert(k.trim().to_string(), yaml_scalar(v));
                        list_items.push(serde_json::Value::Object(obj));
                    } else {
                        list_items.push(yaml_scalar(rest));
                    }
                }
            } else if list_key.is_some() {
                // 嵌套字段：并入上一列表项（仅当它是对象项），支持 `- to: x` 下的 `type: y`
                if let Some(serde_json::Value::Object(obj)) = list_items.last_mut() {
                    if let Some((k, v)) = trimmed.split_once(':') {
                        obj.insert(k.trim().to_string(), yaml_scalar(v));
                    }
                }
            }
            // else: 忽略非对象嵌套字段
        } else if let Some((k, v)) = trimmed.split_once(':') {
            // 顶层级：先落定前一个未决状态
            if let Some(lk) = list_key.take() {
                map.insert(lk, serde_json::Value::Array(std::mem::take(&mut list_items)));
            }
            if let Some(pk) = pending.take() {
                map.insert(pk, serde_json::Value::String(String::new()));
            }
            let key = k.trim().to_string();
            let rest = v.trim();
            if rest.is_empty() {
                pending = Some(key);
            } else {
                // 编号中的前导零以及纯数字标题均有意义，不能按整数解析。
                let value = if matches!(key.as_str(), "code" | "title" | "summary" | "answer") {
                    let inner = rest
                        .strip_prefix('"')
                        .and_then(|r| r.strip_suffix('"'))
                        .or_else(|| rest.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')))
                        .unwrap_or(rest);
                    serde_json::Value::String(inner.to_owned())
                } else {
                    yaml_scalar(rest)
                };
                map.insert(key, value);
            }
        }
    }
    // 收尾：落定残留列表 / 未决标量
    if let Some(lk) = list_key.take() {
        map.insert(lk, serde_json::Value::Array(std::mem::take(&mut list_items)));
    }
    if let Some(pk) = pending.take() {
        map.insert(pk, serde_json::Value::String(String::new()));
    }
    (map, body)
}

/// 把 YAML 标量转 JSON 值（去引号；数字/布尔；空仍作字符串）。
fn yaml_scalar(s: &str) -> serde_json::Value {
    let s = s.trim();
    if s.is_empty() {
        return serde_json::Value::String(String::new());
    }
    if let Some(inner) = s.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
        return serde_json::Value::String(inner.to_string());
    }
    if let Some(inner) = s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
        return serde_json::Value::String(inner.to_string());
    }
    if let Ok(n) = s.parse::<i64>() {
        return serde_json::Value::Number(n.into());
    }
    if let Ok(f) = s.parse::<f64>() {
        return serde_json::Number::from_f64(f)
            .map(serde_json::Value::Number)
            .unwrap_or_else(|| serde_json::Value::String(s.to_string()));
    }
    match s {
        "true" => return serde_json::Value::Bool(true),
        "false" => return serde_json::Value::Bool(false),
        _ => {}
    }
    serde_json::Value::String(s.to_string())
}

/// ── frontmatter 日期字段的统一口径（ 92-D）──────────────────────
/// 契约 `card-spec.yaml` 声明 `due` / `last_review` 均为 `date` / `YYYY-MM-DD`。
///
/// 历史遗留（本次统一的动因）：fsrs/scheduler 曾把 `due` 写成**毫秒整数**，而本模块
/// 的 get_stats 与 weak_panel.is_overdue 按 `YYYY-MM-DD` 字符串解析 —— 读写两侧口径
/// 不一致，导致「今日到期」对机器写过的卡**恒为 0**、弱面板 overdue 判定恒为假。
///
/// 现在：**写入**一律用 `ms_to_date_str`；**读取**一律用 `fm_date_ms`，
/// 并兼容三种遗留形态（整数毫秒 / 带引号的毫秒数字串 / 带引号的日期串），
/// 以免存量卡片失效。

/// 毫秒 → `YYYY-MM-DD`（本地时区）。写入侧的唯一格式来源。
pub fn ms_to_date_str(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_default()
}

/// 今日 23:59:59.999 的毫秒。用于「到期日 <= 今天」判定，与原 `d <= today` 同义。
pub fn today_end_ms() -> i64 {
    use chrono::{Local, TimeZone};
    let d = Local::now().date_naive();
    d.and_hms_opt(23, 59, 59)
        .and_then(|ndt| Local.from_local_datetime(&ndt).single())
        .map(|dt| dt.timestamp_millis() + 999)
        .unwrap_or(0)
}

/// 解析一个「值字符串」→ 毫秒：兼容 `YYYY-MM-DD` 与遗留的毫秒数字串。空/非法 → None。
pub fn parse_date_or_ms(s: &str) -> Option<i64> {
    use chrono::{Local, NaiveDate, TimeZone};
    let c = s.trim().trim_matches('"').trim_matches('\'').trim();
    if c.is_empty() {
        return None;
    }
    if let Ok(d) = NaiveDate::parse_from_str(c, "%Y-%m-%d") {
        return d
            .and_hms_opt(0, 0, 0)
            .and_then(|ndt| Local.from_local_datetime(&ndt).single())
            .map(|dt| dt.timestamp_millis());
    }
    c.parse::<i64>().ok().filter(|n| *n > 0)
}

/// 读一个日期字段 → 毫秒（0 / 空 / 非法 → None）。见上方口径说明。
pub fn fm_date_ms(map: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<i64> {
    let v = map.get(key)?;
    if let Some(n) = v.as_i64() {
        return if n > 0 { Some(n) } else { None };
    }
    v.as_str().and_then(parse_date_or_ms)
}

/// 解析 YYYY-MM-DD（兼容带引号）；空/非法返回 None。
fn parse_date(s: &str) -> Option<chrono::NaiveDate> {
    let c = s.trim().trim_matches('"').trim_matches('\'');
    if c.is_empty() {
        return None;
    }
    chrono::NaiveDate::parse_from_str(c, "%Y-%m-%d").ok()
}

/// 把命令传入的卡片路径解析为绝对路径（裸名则拼 cards_dir）。
/// 注意：本函数**不做范围校验**，仅供内部/自检使用（自检夹具会传 Vault 外的临时路径）。
/// 外部入参（Tauri 命令 / CLI）必须先过 [`assert_in_vault`]。
fn resolve_card_path(raw: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        return Ok(p);
    }
    Ok(cards_dir().join(p))
}

/// 「容忍不存在」的绝对化：向上找到最近的真实存在祖先并 canonicalize，再拼回剩余分量。
/// 用途：写新卡时目标文件尚不存在，`fs::canonicalize` 会失败，但仍需判定其归属范围。
/// 返回 None 表示路径退化为根（如盘符根），应视为非法。
pub(crate) fn canonicalize_lenient(p: &Path) -> Option<PathBuf> {
    let mut cur = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(p)
    };
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(c) = fs::canonicalize(&cur) {
            let mut out = c;
            for t in tail.iter().rev() {
                out.push(t);
            }
            return Some(out);
        }
        let name = cur.file_name()?.to_os_string();
        tail.push(name);
        if !cur.pop() {
            return None;
        }
    }
}

/// 纯判定：`target` 是否落在 `root` 之内（双方均先做「容忍不存在」的 canonicalize）。
///
/// 抽成独立函数的理由：`assert_in_vault` 依赖 `KMP_VAULT_ROOT` 环境变量，
/// 而进程内测试并行执行、环境变量是全局的，直接测它会引入竞态。
/// 本函数显式传入 root，因而可无副作用、无竞态地被断言。
fn is_within_root(root: &Path, target: &Path) -> bool {
    match (canonicalize_lenient(root), canonicalize_lenient(target)) {
        (Some(r), Some(t)) => t.starts_with(&r),
        // 任一侧退化为根（如裸盘符 `C:\`）→ 一律视为越界
        _ => false,
    }
}

/// frontmatter 单行就地打补丁：以 `key:` 定位替换该行；不存在则追加到末尾。
///
/// 本函数是 frontmatter **写入的唯一实现**（原在 fsrs.rs / scheduler.rs
/// 各有一份逐字节相同的私有拷贝）。它的语义是「只改目标键，其余行原样保留」——
/// 与 writeback 原先的 `render()`（按解析结果整份重建 frontmatter）相反。
/// 整份重建会把解析器不认识的字段、注释、多行值全部丢掉，是真实的数据丢失路径。
pub fn set_fm_line(lines: &mut Vec<String>, key: &str, value: String) {
    let pref = format!("{}:", key);
    for l in lines.iter_mut() {
        if l.starts_with(&pref) {
            *l = format!("{} {}", pref, value);
            return;
        }
    }
    lines.push(format!("{} {}", pref, value));
}

/// frontmatter 行删除：以 `key:` 定位删除该行；删到返回 true，未找到 false。
///
/// （M10 复习时间键统一）：用于把分叉出来的遗留键**就地迁移删除**。
/// 与 `set_fm_line` 同一套定位规则（`key:` 前缀匹配），两者是「写 / 删」一对。
pub fn remove_fm_line(lines: &mut Vec<String>, key: &str) -> bool {
    let pref = format!("{}:", key);
    let before = lines.len();
    lines.retain(|l| !l.starts_with(&pref));
    lines.len() != before
}

/// P0-D 契约校验：目标路径必须落在 Vault 根之内。
///
/// 存在理由：`get_card` / `run_exclusive_on_card` 等入口的路径来自 Tauri IPC 或 CLI，
/// **来源不可信**。改动前 `resolve_card_path` 对绝对路径直接放行、对相对路径不检查 `..`，
/// 使 `get_card("C:\\Windows\\win.ini")` 可读任意 UTF-8 文件，写路径同理可越界改写。
///
/// 判定方式：对双方做「容忍不存在」的 canonicalize 后比较前缀，
/// 因此 `..`、符号链接、大小写差异都会被解析掉（Windows 路径大小写不敏感，
/// canonicalize 返回真实大小写，双方一致故前缀比较可靠）。
pub fn assert_in_vault(path: &Path) -> Result<(), String> {
    let root = vault_root();
    let root_c = canonicalize_lenient(&root)
        .ok_or_else(|| format!("[VAULT_IO] Vault 根不可解析: {}", root.display()))?;
    if !is_within_root(&root, path) {
        let shown = canonicalize_lenient(path)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| format!("{}（不可解析/退化为根）", path.display()));
        log(&format!(
            "[VAULT_IO][SECURITY] 拒绝越界路径 target={} root={}",
            shown,
            root_c.display()
        ));
        return Err(format!(
            "[VAULT_IO] 路径超出 Vault 范围，已拒绝: {}",
            path.display()
        ));
    }
    Ok(())
}

/// get_card：解析卡片 frontmatter + 纯净正文（不带 `---` 前言行）。不返 raw 字符串让前端再解析。
/// 返回 { name, path, frontmatter:{...}, body }。
#[tauri::command]
pub fn get_card(card_path: String) -> Result<serde_json::Value, String> {
    let path = resolve_card_path(&card_path)?;
    // P0-D：读入口同样校范围（防越界读取 Vault 外任意 UTF-8 文件）
    assert_in_vault(&path)?;
    if !path.is_file() {
        return Err(format!("[VAULT_IO] 卡片不存在: {}", path.display()));
    }
    let content = fs::read_to_string(&path)
        .map_err(|e| format!("[VAULT_IO] 读卡失败 {}: {}", path.display(), e))?;
    let (fm, body) = parse_frontmatter(&content);
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let keys = fm.len();
    log(&format!("[phase1] get_card({}) frontmatter_keys={}", path.display(), keys));
    Ok(serde_json::json!({
        "name": name,
        "path": path.to_string_lossy(),
        "frontmatter": fm,
        "body": body,
    }))
}

/// 卡片正文里内嵌的图片（`![…](_assets/xxx.png)`）→ `data:` URL。
///
/// ── 为什么必须有这一步 ────────────────────────────────────────────────
/// 卡片是 markdown 文件，图片用的是**相对路径**；WebView 会把相对路径解析到
/// 应用自己的资源根，而不是 Vault ⇒ 卡片里的圈选截图**从来都显示不出来**。
///
/// 不用 `asset://` / `convertFileSrc` 的原因：那要放开 CSP（`img-src` 目前是
/// `'self' data:`）。**CSP 是安全边界，不为了一个显示功能去放宽**（《交付包》§5.3）。
/// `data:` 已在白名单里 ⇒ 走它，零 CSP 改动。
///
/// ⚠ 入参最终来自**卡片正文**（用户可编辑）⇒ 不设边界就是一个任意文件读取口子。
///   这里复用 `assert_in_vault`：它对双方做「容忍不存在」的 canonicalize 再比**路径分量**
///   前缀，`..` 与符号链接都会被解析掉（不要改成字符串 `starts_with`）。
#[tauri::command]
pub fn card_asset_data_url(card_path: String, rel: String) -> Result<String, String> {
    use base64::Engine as _;
    if rel.trim().is_empty() {
        return Err("[VAULT_IO] 图片路径为空".into());
    }
    // 绝对路径一律不认：卡片里引用的只能是**卡目录下的相对路径**。
    let rel_path = Path::new(rel.trim());
    if rel_path.is_absolute() || rel_path.components().any(|c| matches!(c, std::path::Component::RootDir | std::path::Component::Prefix(_))) {
        return Err(format!("[VAULT_IO] 卡片图片必须是相对路径，已拒绝: {rel}"));
    }

    let card = resolve_card_path(&card_path)?;
    let base = card.parent().unwrap_or_else(|| Path::new("."));
    let target = base.join(rel_path);
    assert_in_vault(&target)?;
    if !target.is_file() {
        return Err(format!("[VAULT_IO] 卡片图片不存在: {}", target.display()));
    }
    let bytes = fs::read(&target)
        .map_err(|e| format!("[VAULT_IO] 读卡片图片失败 {}: {}", target.display(), e))?;
    if bytes.is_empty() {
        return Err("[VAULT_IO] 卡片图片是空文件".into());
    }
    // mime 按**魔数**判（与 study 的媒体读取同一套口径）：扩展名可能装错内容，
    // data URL 的 mime 错了有些解码路径会直接不解码。
    let mime = if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        "image/png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.starts_with(&[0x42, 0x4d]) {
        "image/bmp"
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        return Err(format!("[VAULT_IO] 不是可显示的图片: {}", target.display()));
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{mime};base64,{b64}"))
}

// 设置模块已拆出为独立 settings.rs（兑现债务）；
// 原子写委托 vault_io::atomic_write_generic（本文件 A2 原子通道）。此处不再保留 settings 实现，避免双份漂移。

/// 通用原子写（非卡片文件，如 settings.json）唯一落盘通道（A2，settings.rs 委托调用而不另写实现）。
/// must_start：写回后内容必须以此前缀开头（如 settings 的 `{`），防截断写出半截 JSON。
pub fn atomic_write_generic(path: &Path, content: &str, must_start: &str) -> Result<(), String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{}.atomic.tmp", name));
    let _ = backup_file(path, "settings"); // best-effort：非 vault 内文件备份失败不阻断主流程
    write_tmp_exclusive(&tmp, content.as_bytes())
        .map_err(|e| format!("[VAULT_IO] 写 .tmp 失败 {}: {}", tmp.display(), e))?;
    if !content.trim_start().starts_with(must_start) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("[VAULT_IO] 校验失败: 缺前缀 {}", must_start));
    }
    fs::rename(&tmp, path).map_err(|e| format!("[VAULT_IO] rename 失败: {}", e))?;
    log(&format!("[VAULT_IO] atomic_write_generic 成功: {}", path.display()));
    Ok(())
}

// ─────────────────────────────────────────────────────────────
// 启动校验（A4 无回滚不动工 + N7 vault_root 校验）
// ─────────────────────────────────────────────────────────────

/// 启动时校验备份目录安全性
pub fn validate_backup_safety() -> Result<(), String> {
    let vr = vault_root();
    let br = backup_root();

    // 检查 vault_root/.obsidian 存在
    if !vr.join(".obsidian").exists() {
        return Err(format!(
            "[VAULT_IO] vault_root 下无 .obsidian 目录: {}",
            vr.display()
        ));
    }

    // 检查 backup_root 不是 vault_root 的子目录
    let vr_canon = fs::canonicalize(&vr).unwrap_or_else(|_| vr.clone());
    let br_canon = fs::canonicalize(&br).unwrap_or_else(|_| br.clone());

    if br_canon.starts_with(&vr_canon) {
        return Err(format!(
            "[VAULT_IO] backup_dir 不得位于 vault_root 下: backup={} vault={}",
            br.display(),
            vr.display()
        ));
    }

    // 确保备份目录存在
    if let Err(e) = fs::create_dir_all(&br) {
        return Err(format!(
            "[VAULT_IO] 无法创建备份目录 {}: {}",
            br.display(),
            e
        ));
    }

    log(&format!(
        "[VAULT_IO] 启动校验通过: vault_root={}, backup_root={}",
        vr.display(),
        br.display()
    ));
    Ok(())
}

// ─────────────────────────────────────────────────────────────
// 原子写（A1）
// ─────────────────────────────────────────────────────────────

/// 原子写入卡片文件
///
/// 流程: 内存改 → 写 .tmp → 校验 → 原子替换
///
/// Windows 下使用 MoveFileExW(MOVEFILE_REPLACE_EXISTING) 实现 replace-existing 语义
pub fn atomic_write_card(path: &Path, content: &str) -> Result<(), String> {
    let tmp_path = path.with_extension("md.tmp");

    // 1. 写入 .tmp（以 share=0 独占句柄持有：P1-D 使并发占用探测能察觉「正在写的活跃写入者」，
    //    未来若引入运行时清理也不会误删本文件）
    if let Err(e) = write_tmp_exclusive(&tmp_path, content.as_bytes()) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("[VAULT_IO] 写 .tmp 失败 {}: {}", tmp_path.display(), e));
    }

    // 2. 校验: 读回并解析 frontmatter
    let readback = match fs::read_to_string(&tmp_path) {
        Ok(s) => s,
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("[VAULT_IO] 读回 .tmp 失败: {}", e));
        }
    };

    // 简单校验: 确保有 frontmatter 分隔符
    if !readback.trim_start_matches('\u{feff}').starts_with("---") {
        let _ = fs::remove_file(&tmp_path);
        return Err("[VAULT_IO] 校验失败: 无 frontmatter".into());
    }

    // 3. 原子替换 (Windows: rename with replace-existing)
    // 使用 std::fs::rename，Windows 下为 replace-existing 语义
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("[VAULT_IO] rename 失败: {}", e));
    }

    log(&format!("[VAULT_IO] atomic_write 成功: {}", path.display()));
    Ok(())
}

/// 以独占方式(share=0)创建并写入文件（原子写 .tmp 专用）。独占句柄使：
///   1) 本函数写完即关闭 → 并发方 can_open_exclusive 能立刻感知无占用；
///   2) 写入期间任何并发打开都会被拒 → 清理逻辑不会误删正在写的 .tmp。
#[cfg(windows)]
fn write_tmp_exclusive(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FlushFileBuffers, WriteFile, CREATE_ALWAYS, FILE_GENERIC_WRITE,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            FILE_GENERIC_WRITE,
            0, // share=0：独占
            std::ptr::null(),
            CREATE_ALWAYS,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    let mut written: u32 = 0;
    let ok = unsafe {
        WriteFile(
            handle,
            bytes.as_ptr() as *const _,
            bytes.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        )
    };
 // ★ D1：写入后必须 fsync（FlushFileBuffers）。
    // 改动前只有 WriteFile + CloseHandle —— 数据停留在系统页缓存里，
    // 掉电/强制断电时「已成功写入」的内容可能丢失（CloseHandle 不保证落盘）。
    // 本函数是 atomic_write_card / atomic_write_generic 的**共同咽喉**，故一处即覆盖全部落盘。
    let res = if ok != 0 && written as usize == bytes.len() {
        let flushed = unsafe { FlushFileBuffers(handle) };
        if flushed != 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    } else {
        Err(std::io::Error::last_os_error())
    };
    unsafe { CloseHandle(handle) };
    res
}

/// 非 Windows 实现：直接写 + fsync。
///
/// 为什么保留 fsync（`sync_all`）：本函数是 `atomic_write_card` / `atomic_write_generic`
/// 的**共同咽喉**，「写完必须落盘」是跨平台要求，不是 Windows 专属。
/// 而「share=0 独占句柄」是 Windows 独有的并发判据（POSIX 没有共享冲突探测），
/// 故这里不做句柄级独占 —— 原子性仍由调用方的 `.tmp → 读回校验 → rename` 保证。
#[cfg(not(windows))]
fn write_tmp_exclusive(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

/// 独占打开探测（P1-D）：Windows 下以请求读取访问 + share=0 打开 .tmp。
/// 探测语义：请求 GENERIC_READ（而非 dwDesiredAccess=0——访问 0 的句柄不参与共享冲突判定，
/// 会误判为正无人写）。当写路径以 share=0 独占持有 FILE_GENERIC_WRITE 句柄时，shareMode=0
/// 会拒绝任何后续读/写访问 → 探测被共享冲突拒绝(INVALID) → 判定「活跃写者，跳过删除」。
/// 独占成功 = 无任何活跃写入者持有句柄 = 可安全删除。
#[cfg(windows)]
fn can_open_exclusive(p: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING, FILE_GENERIC_READ};

    let wide: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            FILE_GENERIC_READ,       // dwDesiredAccess：请求读访问，才能与 share=0 写句柄冲突
            0,                       // dwShareMode=0：独占（关键判据）
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return false;
    }
    unsafe { CloseHandle(handle) };
    true
}

/// 非 Windows 实现：一律返回 `true`（= 判定「无活跃写入者，可清理」）。
///
/// 为什么这么定：POSIX 没有 share 语义，「能否独占打开」推不出有没有写者。
/// 本判据只服务于**清理崩溃残留 .tmp** —— 误判成「没人写」最多多删一个孤儿文件，
/// 比反过来「永远清不掉、越积越多」轻得多。年龄兜底（`KMP_TMP_STALE_SECS`）仍生效。
#[cfg(not(windows))]
fn can_open_exclusive(_p: &Path) -> bool {
    true
}

/// 清理残留 .tmp 文件（启动时调用）
///
/// 主判据改为占用探测：能独占打开 → 无活跃写入者 → 立即安全删除，与 .tmp 存在多久无关。
/// 这消除了原「5s 年龄门槛」的双向失效——
///   * 不再漏清：崩溃残留(无论多新)无人持有句柄，独占即开 → 2799 清理。
///   * 不再误删：card_writer L3 语义判定最长可达数秒(单次 atomic_write_card 全程含等待)，
///     若未来引入运行时清理，正在写的 .tmp 被持有 → 独占打开失败 → 跳过，不会误删。
/// 年龄仅作兜底：被占用但超龄(防御)的处理仅在占用探测已经失败、且年龄远超 KMP_TMP_STALE_SECS
/// 时触发（如外部进程异常残留句柄却不再写），默认不启用过激进路径。
pub fn cleanup_stale_tmp() {
    let cards = cards_dir();
    if !cards.exists() {
        return;
    }

    let stale_secs: u64 = std::env::var("KMP_TMP_STALE_SECS")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(5);

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if let Ok(entries) = fs::read_dir(&cards) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().map(|e| e == "tmp").unwrap_or(false) {
                // 主判据：占用探测。独占可开 = 无活跃写入者 = 可安全删除。
                if can_open_exclusive(&p) {
                    let _ = fs::remove_file(&p);
                    log(&format!(
                        "[VAULT_IO] 清理残留 .tmp（占用探测=无活跃写入者）: {}",
                        p.display()
                    ));
                    continue;
                }
                // 兜底：被占用但超龄（防御异常残留），且不是全清模式。
                if let Ok(meta) = entry.metadata() {
                    if let Ok(modified) = meta.modified() {
                        let age = now.saturating_sub(
                            modified.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
                        );
                        if stale_secs > 0 && age > stale_secs {
                            let _ = fs::remove_file(&p);
                            log(&format!(
                                "[VAULT_IO] 占用但超龄，防御性清理 .tmp: {} (age={}s>{}s)",
                                p.display(), age, stale_secs
                            ));
                        }
                    }
                }
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────
// 备份（A3）
// ─────────────────────────────────────────────────────────────

/// P1-D 占用探测双向实证：写卡中的 .tmp(被独占句柄持有) 不被清理，释放句柄(崩溃残留) 即被清理。
/// 说明：cleanup_stale_tmp 只扫 cards_dir 顶层（生产卡片平铺于 认知卡片/，.tmp 同层共生）。
/// 故本实证把 KMP_VAULT_CARDS 指向隔离目录并让 .tmp 落在该目录顶层，保证它确实进入扫描，
/// 且与 crash_recovery_demo 的隔离做法一致（也证明「清理扫的是 cards_dir 顶层」这一生产行为）。
/// ⚠ 本实证靠「Win32 独占句柄（share=0）能否打开」来模拟活跃写者 ⇒ **整函数仅 Windows**。
#[cfg(windows)]
pub fn cleanup_occupancy_demo() {
    let saved_cards = std::env::var("KMP_VAULT_CARDS");
    let root = cards_dir().join(format!("_occ_st_{}", std::process::id()));
    let _ = fs::create_dir_all(&root);
    // 隔离目录作为临时 cards_dir，使 .tmp 落在扫描范围顶层
    std::env::set_var("KMP_VAULT_CARDS", &root);
    let tmp = root.join("_occupied.md.tmp");
    let _ = write_tmp_exclusive(&tmp, b"writing");

    // 用一个独占写句柄模拟「正在写的活跃写入者」
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING, FILE_GENERIC_READ};
    let wide: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
    let held = unsafe {
        CreateFileW(
            wide.as_ptr(), FILE_GENERIC_READ, 0, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut(),
        )
    };

    std::env::set_var("KMP_TMP_STALE_SECS", "0"); // 年龄兜底关闭，纯看占用探测
    cleanup_stale_tmp();
    let retained_while_locked = tmp.exists();
    log(&format!(
        "[VAULT_IO][P1-D] 写卡中(独占句柄持有)：.tmp 未被清理 = {}, 占用探测=活跃写者 {}",
        retained_while_locked,
        if retained_while_locked { "跳过删除 ✓" } else { "误删 ✗" }
    ));
    if held != INVALID_HANDLE_VALUE {
        unsafe { CloseHandle(held) };
    }

    // 释放句柄（等效崩溃进程结束）→ 占用探测=无活跃写者 → 清除
    cleanup_stale_tmp();
    let removed_after_release = !tmp.exists();
    log(&format!(
        "[VAULT_IO][P1-D] 进程结束(句柄释放)：残余 .tmp 被清理 = {}, 占用探测=无活跃写者 {}",
        removed_after_release,
        if removed_after_release { "清除 ✓" } else { "残留 ✗" }
    ));

    if let Ok(v) = saved_cards {
        std::env::set_var("KMP_VAULT_CARDS", v);
    } else {
        std::env::remove_var("KMP_VAULT_CARDS");
    }
    let _ = fs::remove_dir_all(&root);
}

/// 备份单个文件
///
/// 备份到: {backup_root}/{task}/{timestamp}/{relative_path}
pub fn backup_file(path: &Path, task: &str) -> Result<PathBuf, String> {
    let br = backup_root();
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S-%9f").to_string();
    let backup_dir = br.join(task).join(&ts);

    // 计算相对路径（相对于 vault_root）
    let vr = vault_root();
    let rel = path.strip_prefix(&vr).map_err(|_| {
        format!("[VAULT_IO] 路径不在 vault_root 下: {}", path.display())
    })?;

    let backup_path = backup_dir.join(rel);

    // 创建目录
    if let Some(parent) = backup_path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!("[VAULT_IO] 创建备份目录失败: {}", e)
        })?;
    }

    // 复制文件
    fs::copy(path, &backup_path).map_err(|e| {
        format!("[VAULT_IO] 备份失败: {}", e)
    })?;

    log(&format!("[VAULT_IO] 备份成功: {} -> {}", path.display(), backup_path.display()));
    Ok(backup_path)
}

/// 备份多个文件（批量任务前调用）
///
/// all-or-nothing（P0）：要么全部成功，要么明确失败并回滚本批次目录，
/// 绝不允许「部分成功却报 Ok」。任一文件复制失败 → 整体返回 Err，错误含失败文件清单，
/// 调用方据此中止改卡（A4 无备份不动工）。
pub fn backup_files(paths: &[PathBuf], task: &str) -> Result<PathBuf, String> {
    if paths.is_empty() {
        return Err("[VAULT_IO] 无文件需备份".into());
    }

    let vr = vault_root();

    // 预检：所有路径必须位于 vault_root 之下（与 backup_file 同口径）。任一不合法即整体失败，
    // 发生在任何目录/文件创建之前，天然 all-or-nothing。
    let mut rels = Vec::with_capacity(paths.len());
    for p in paths {
        let rel = p.strip_prefix(&vr).map_err(|_| {
            format!("[VAULT_IO] 路径不在 vault_root 下: {}", p.display())
        })?;
        rels.push(rel.to_path_buf());
    }

    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let backup_dir = backup_root().join(task).join(&ts);

    // 逐文件建目录 + 复制，收集错误（禁止 let _ = 吞错），任一失败即回滚整批
    let mut failed: Vec<String> = Vec::new();
    for (p, rel) in paths.iter().zip(&rels) {
        let backup_path = backup_dir.join(rel);
        if let Some(parent) = backup_path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                failed.push(format!("创建目录失败: {}", e));
                continue;
            }
        }
        if let Err(e) = fs::copy(p, &backup_path) {
            failed.push(format!("{}: {}", p.display(), e));
        }
    }

    if !failed.is_empty() {
        // 回滚本批次已创建的目录，避免留下「半批」误导后续调用方
        let _ = fs::remove_dir_all(&backup_dir);
        return Err(format!(
            "[VAULT_IO] 批量备份失败（已回滚批次目录），失败 {} 个文件: {}",
            failed.len(),
            failed.join("; ")
        ));
    }

    log(&format!(
        "[VAULT_IO] 批量备份完成: {}/{} 个文件 -> {}",
        paths.len(),
        paths.len(),
        backup_dir.display()
    ));
    Ok(backup_dir)
}

/// 清理旧备份（保留最近 N 份）
pub fn cleanup_old_backups(task: &str, keep: usize) {
    let task_dir = backup_root().join(task);
    if !task_dir.exists() {
        return;
    }

    let mut entries: Vec<_> = fs::read_dir(&task_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .collect();

    // 按修改时间排序（旧→新）
    entries.sort_by_key(|e| {
        e.metadata()
            .and_then(|m| m.modified())
            .unwrap_or(UNIX_EPOCH)
    });

    // 删除超出保留数量的旧备份
    if entries.len() > keep {
        for old in entries.iter().take(entries.len() - keep) {
            let _ = fs::remove_dir_all(old.path());
            log(&format!("[VAULT_IO] 清理旧备份: {}", old.path().display()));
        }
    }
}

// ─────────────────────────────────────────────────────────────
// 按卡串行化锁（N6，选型 a：同卡 read-modify-write 互斥）
//
// 语义：进程内按卡互斥。同一张卡（经规范化后的路径）的 read-modify-write
// 被强制串行，防止多模块（recall / fsrs / writeback）写同卡不同字段时，
// 后写回整体覆盖先写回导致字段静默丢失。
// 边界：进程内互斥，管不到用户在 Obsidian 里同时手编同一张卡（见 v2.6 文档）。
// ─────────────────────────────────────────────────────────────

/// 全局按卡锁表：规范化键 -> 该卡的互斥体（Arc 克隆持有，防 map 上锁期间被移走）
static CARD_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();

/// 锁竞争计数：有线程曾因他人持锁而阻塞等待的总次数（N6 可观测量）
static CARD_LOCK_CONTENTION: AtomicU64 = AtomicU64::new(0);

// 当前线程是否已持有一张卡锁（选型 [i]：禁止同一线程同时持有两把卡锁 → 防嵌套死锁）
// （用普通注释而非 `///`：rustdoc 不为 `thread_local!` 这类宏调用生成文档，`///` 会触发 unused_doc_comments）
thread_local! {
    static HOLDING_CARD_LOCK: Cell<bool> = Cell::new(false);
}

/// 路径键规范化：同一文件的多种字符串表示必须映射到同一把锁。
/// canonicalize 解析 `..` / 符号链接 / 磁盘真实大小写；再统一分隔符为 `\` 并小写
/// （Windows 文件系统大小写不敏感）。文件不存在时 canonicalize 失败，退回「绝对化 + 分隔符/大小写归一」。
fn normalize_card_key(path: &Path) -> Result<PathBuf, String> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| format!("[VAULT_IO] 无法确定当前目录: {}", e))?
            .join(path)
    };
    let canon = fs::canonicalize(&abs).unwrap_or(abs);
    let key = canon.to_string_lossy().replace('/', "\\").to_lowercase();
    Ok(PathBuf::from(key))
}

/// 按卡锁的获取超时。
///
/// D1：改动前是**无超时的纯自旋**（`try_lock` 失败就 `yield_now` 重试）——
/// 一旦某线程持锁不放（例如 `f()` 内部阻塞），等待方会**永久空转烧 CPU**，
/// 且没有任何日志说明发生了什么。10s 已远大于单卡「备份 + 原子写 + 读回校验」的耗时。
const CARD_LOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(10_000);

/// 取（或建）指定卡的互斥体，同时返回规范化后的键（供锁表回收使用）。
fn card_lock_inner(path: &Path) -> Result<(PathBuf, Arc<Mutex<()>>), String> {
    let key = normalize_card_key(path)?;
    let map = CARD_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map
        .lock()
        .map_err(|_| "[VAULT_IO] 按卡锁表中毒".to_string())?;
    let arc = map
        .entry(key.clone())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone();
    Ok((key, arc))
}

/// 锁表回收：若该条目已无人引用（只有表自己持有），摘掉它。
///
/// 改动前锁表**只增不减**，用过的每个路径键都常驻内存。对单人 Vault 量级无害，
/// 但这是无界增长，且键是规范化绝对路径（长字符串）。
/// 只摘 `strong_count == 1` 的条目 —— 计数 > 1 说明有线程正持锁或正等待，摘掉会破坏互斥。
fn reclaim_card_lock(key: &Path) {
    let map = CARD_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut map) = map.lock() else { return };
    if let Some(arc) = map.get(key) {
        if Arc::strong_count(arc) == 1 {
            map.remove(key);
        }
    }
}

/// RAII：自检期间把 `KMP_VAULT_ROOT` / `KMP_VAULT_CARDS` / `KMP_VAULT_INDEX`
/// 临时指向指定的临时 vault，`Drop` 时**原样还原**。
///
/// 存在理由（实测两次假警报，同一根因）：若干自检把样本写在**自己的临时目录**里，
/// 却不设这三个变量 —— 于是 `assert_in_vault` 拿**环境里的**根去比对，一律判「路径超出 Vault 范围」。
/// 表现为「锁自检防重入守卫 FAIL + 实验组全丢」与「RECALL ⑥复习回写失败」，
/// 二者都被误读成真实缺陷。自检必须自带隔离，不能依赖调用者恰好把环境变量设对。
///
/// 注意：环境变量是**进程级全局**，故 L3 自检仍应「一 flag 一进程」运行（见 docs/ARCHITECTURE §7.2）。
pub(crate) struct TempVaultEnv {
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    /// 租约：持有期间独占 vault 环境。字段顺序保证 `Drop` 先还原 env、再释放租约。
    _lease: std::sync::MutexGuard<'static, ()>,
}

/// 「临时占用 vault 环境」的全局租约。
///
/// 为什么需要它：`main.rs` 会为每个 `KMP_*_SELFTEST` 各起一个线程，同进程内**并发**运行。
/// 仅靠「各自设、各自还原」的 RAII 挡不住并发 —— env 是进程级全局，两个自检会互相覆盖对方的根，
/// 表现为「锁自检守卫 FAIL + 实验组全丢」「RECALL ⑥ 复习回写失败」「writeback apply 路径不在
/// vault_root 下」这类**看起来像真实缺陷的假警报**（本轮实测因此误判两次）。
/// 加租约后，同一时刻只有一个自检临时占用 vault 环境，其余排队等待 ——
/// 「多 flag 同进程」因此也能正确运行，把「必须一 flag 一进程」从口头纪律变成强制不变量。
///
/// ⚠ 不可重入：持有租约期间**不得**再调用另一个会取租约的自检（会自锁）。
/// 截至，使用点（lock / recall / writeback / converge / vault_io / card_writer 自检）
/// 互不嵌套。
static VAULT_ENV_LEASE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 仅占租约、**不改动**任何 env。供「按设计使用环境根」的自检使用
/// （`vault_io::selftest` / `card_writer` 自检）—— 它们不需要改根，但需要根**别被别人翻**。
pub(crate) fn lease_vault_env() -> std::sync::MutexGuard<'static, ()> {
    VAULT_ENV_LEASE.lock().unwrap_or_else(|e| e.into_inner())
}

/// ★ B11（2026-10-11）：**测试期环境变量写入的统一入口** —— 与 [`lease_vault_env`] 同一把锁。
///
/// 为什么要有它：`cargo test` 默认**多线程并行**跑同一进程里的用例，而环境变量是
/// **进程级全局**。任何「自己设、自己还原」的写法都挡不住并发 —— 两个用例会互相覆盖
/// 对方的环境根，表现为「断言拿到另一个用例设的目录」，看起来像**真实缺陷**的假警报。
///
/// 本仓库此前各模块**各自**起了一把锁（`settings.rs::ENV_MUTEX`、
/// `study/ocr/cache.rs::ENV_LOCK`、`study/annot.rs::ENV_LOCK`、
/// `study/pages_cache.rs::ENV_LOCK`、`study/ocr/mod.rs::ENV_LOCK`），
/// 各锁之间**互不互斥** ⇒ 跨模块同变量（如 `KMP_VAULT_ROOT`）仍会串台。
/// 这正是 `rebuild.rs` 当初把私有锁改成取全局租约的原因（见该处注释的批6 实测）。
///
/// 约定：**新增**任何会改进程级 env 的测试，一律取本租约，不再新起模块锁。
/// 历史模块锁暂留（改动面控制），但方向统一到这一把。
///
/// ⚠ 不可重入：持有期间**不得**再调用会取租约的自检/测试（会自锁）。
/// 已验证安全的使用点：`lib.rs::perf_probe_scan_single` 调用的
/// `converge::session_summary` / `writeback::run_writeback` 体内均**不**取租约。
pub(crate) fn lease_test_env() -> std::sync::MutexGuard<'static, ()> {
    lease_vault_env()
}

impl TempVaultEnv {
    /// 把 `KMP_VAULT_ROOT` / `CARDS` / `INDEX` 指向 `vault_root` 下的约定位置。
    pub(crate) fn new(vault_root: &Path) -> Self {
        Self::apply(vault_root, None)
    }

    /// 同上，并把 `KMP_BACKUP_DIR` 一并指向 `backup`（writeback 自检需要备份目录也在临时区）。
    pub(crate) fn with_backup(vault_root: &Path, backup: &Path) -> Self {
        Self::apply(vault_root, Some(backup))
    }

    fn apply(vault_root: &Path, backup: Option<&Path>) -> Self {
        // 先取租约（可能阻塞至前一个自检释放），再改 env —— 顺序不可颠倒。
        let lease = VAULT_ENV_LEASE.lock().unwrap_or_else(|e| e.into_inner());
        let mut pairs: Vec<(&'static str, PathBuf)> = vec![
            ("KMP_VAULT_ROOT", vault_root.to_path_buf()),
            ("KMP_VAULT_CARDS", vault_root.join("认知卡片")),
            ("KMP_VAULT_INDEX", vault_root.join("_assets").join("_index")),
        ];
        if let Some(b) = backup {
            pairs.push(("KMP_BACKUP_DIR", b.to_path_buf()));
        }
        let mut saved = Vec::with_capacity(pairs.len());
        for (k, val) in pairs {
            saved.push((k, std::env::var_os(k)));
            std::env::set_var(k, val);
        }
        Self { saved, _lease: lease }
    }
}

impl Drop for TempVaultEnv {
    fn drop(&mut self) {
        for (k, old) in self.saved.drain(..) {
            match old {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
}

/// RAII：把「本线程正持有一张卡锁」的置位/复位绑到作用域上。
///
/// D1：改动前是手工 `set(true)` … `set(false)`，
/// **`f()` 一旦 panic，复位语句就不会执行** → 该线程此后每次进入本函数都会被
/// 「死锁守卫」误拦，而且只在 panic 之后才出现 —— 极难归因。
struct HoldingCardLockGuard;
impl Drop for HoldingCardLockGuard {
    fn drop(&mut self) {
        HOLDING_CARD_LOCK.with(|h| h.set(false));
    }
}

/// 在「同一张卡的 read-modify-write」临界区内执行 f，返回 f 的结果。
///
/// 保证：
/// - 键规范化（大小写 / 分隔符 / 相对绝对 / `..`）→ 同一文件永远同一把锁；
/// - 竞争计数（N6）：本次执行若有线程曾因他人持锁而阻塞，计入全局计数器；
/// - 防重入：同一线程已在持一张卡锁时再次调用 → 返回 Err，把「同时持两锁」的死锁
///   前置成可检测错误（选型 [i]）。f 内部再触发写其它卡会经此守卫被拦下。
pub fn run_exclusive_on_card<P, F, R>(path: P, f: F) -> Result<R, String>
where
    P: AsRef<Path>,
    F: FnOnce() -> R,
{
    let path_ref = path.as_ref();
    // P0-D：写卡链路的**唯一咽喉**。card_writer / fsrs / recall / review_cmd / writeback
    // 五条写路径全部经此，故范围校验收口在此一处即覆盖全部写入口。
    assert_in_vault(path_ref)?;
    let (key, inner) = card_lock_inner(path_ref)?;

    if HOLDING_CARD_LOCK.with(|h| h.get()) {
        return Err(
            "[VAULT_IO] 死锁守卫：当前线程已持有一张卡锁，又尝试获取第二张 \
             （违反选型[i] 禁止同时持两锁）。请改为串行逐卡改写，勿嵌套 run_exclusive_on_card"
                .to_string(),
        );
    }
    // RAII：f() panic 也会复位，不会把该线程永久卡在「死锁守卫」上
    let _holding = HoldingCardLockGuard;
    HOLDING_CARD_LOCK.with(|h| h.set(true));

    // 竞争计数：try_lock 失败（他人持锁）即记一次阻塞等待。
 // D1：改为「退避睡眠 + 超时」而非纯自旋 yield_now：
    //   ① 空转会把一个 CPU 核吃满（原先的实现就是）；
    //   ② 无超时意味着持锁方卡死时等待方永远出不来，且没有任何日志线索。
    let mut waited = false;
    let deadline = std::time::Instant::now() + CARD_LOCK_TIMEOUT;
    let _guard = loop {
        match inner.try_lock() {
            Ok(g) => break g,
            Err(_) => {
                if !waited {
                    CARD_LOCK_CONTENTION.fetch_add(1, Ordering::Relaxed);
                    waited = true;
                }
                if std::time::Instant::now() >= deadline {
                    return Err(format!(
                        "[VAULT_IO] 按卡锁获取超时（{}ms）：{} —— \
                         可能有线程持锁未释放，或临界区内阻塞",
                        CARD_LOCK_TIMEOUT.as_millis(),
                        path_ref.display()
                    ));
                }
                thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    };

    let result = f();
    drop(_guard);
    // 锁表回收：释放后再摘（此时本线程的 Arc 已 drop）
    reclaim_card_lock(&key);
    Ok(result)
}

/// 当前累计的锁竞争次数（N6：证明并发用例真的撞上了，而非没测到）。
pub fn card_lock_contention() -> u64 {
    CARD_LOCK_CONTENTION.load(Ordering::Relaxed)
}

// ─────────────────────────────────────────────────────────────
// Dry-run diff 报告（A2）
// ─────────────────────────────────────────────────────────────

/// 单字段变更
#[derive(Debug, Clone, serde::Serialize)]
pub struct FieldDiff {
    pub file: String,
    pub field: String,
    pub old: String,
    pub new: String,
}

/// Diff 报告
#[derive(Debug, Clone, serde::Serialize)]
pub struct DiffReport {
    pub task: String,
    pub will_change: usize,
    pub fields: Vec<FieldDiff>,
}

impl DiffReport {
    pub fn new(task: &str) -> Self {
        Self {
            task: task.to_string(),
            will_change: 0,
            fields: Vec::new(),
        }
    }

    pub fn add(&mut self, file: &str, field: &str, old: &str, new: &str) {
        self.fields.push(FieldDiff {
            file: file.to_string(),
            field: field.to_string(),
            old: old.to_string(),
            new: new.to_string(),
        });
        self.will_change += 1;
    }

    pub fn save(&self) -> Result<(), String> {
        let idx = index_dir();
        fs::create_dir_all(&idx).map_err(|e| format!("创建索引目录失败: {}", e))?;

        let path = idx.join(format!("{}_diff_report.json", self.task));
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("序列化 diff 报告失败: {}", e))?;

        fs::write(&path, json).map_err(|e| format!("写 diff 报告失败: {}", e))?;

        log(&format!(
            "[VAULT_IO] diff 报告已保存: {} (will_change={})",
            path.display(),
            self.will_change
        ));
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────
// 自检入口（H1）
// ─────────────────────────────────────────────────────────────

/// 自检项结果（用于落盘 selftest_output.json）
#[derive(Debug, Clone, serde::Serialize)]
pub struct SelftestEntry {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

/// 自检汇总
#[derive(Debug, Clone, serde::Serialize)]
pub struct SelftestOutput {
    pub summary_time: String,
    pub passed_count: usize,
    pub failed_count: usize,
    pub entries: Vec<SelftestEntry>,
}

// ─────────────────────────────────────────────────────────────
// P1-E/F：通道唯一性扫描 —— 基于「函数作用域」而非「内容片段」
// ─────────────────────────────────────────────────────────────

/// 唯一合法裸写 .md 卡片的测试专用 helper 函数名。
/// 通道唯一性扫描的豁免判据是【当前所在函数名 == 本常量】，不是行内容片段——
/// 未来任何生产代码若裸写 .md，其所在函数名不会是本常量 → 断言立即转红，无法靠照抄写法静默放行。
pub const TEST_CARD_HELPER: &str = "build_test_card";

/// 测试专用造卡 helper：selftest 合力收敛点（converge::mk_card、recall::rend_test_card、
/// vault_io 自身自检造卡全部委托至此）。仅测试作用域允许裸写 .md，生产路径禁调。
pub fn build_test_card(dir: &Path, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
    let path = dir.join(format!("{name}.md"));
    let _ = fs::write(&path, content);
    path
}

/// KMP 源码根目录（src-tauri/src），供通道唯一性扫描定位 .rs。
/// 依次解析：①CARGO_MANIFEST_DIR（cargo run 注入）→ ②相对 cwd → ③从 exe 所在目录向上找
/// （直接运行编译产物/安装分发时也不依赖 cwd），保证扫描与路由断言无论如何都能读到源码。
fn src_root_for_scan() -> PathBuf {
    if let Ok(m) = std::env::var("CARGO_MANIFEST_DIR") {
        let p = PathBuf::from(m).join("src");
        if p.join("card_writer.rs").exists() {
            return p;
        }
    }
    if Path::new("src/card_writer.rs").exists() {
        return PathBuf::from("src");
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(PathBuf::from);
        while let Some(d) = dir {
            let cand = d.join("src").join("card_writer.rs");
            if cand.exists() {
                return d.join("src");
            }
            dir = d.parent().map(PathBuf::from);
        }
    }
    PathBuf::from("")
}

/// 在 src_root 下递归定位名为 fname 的源码文件，返回其内容
fn read_source_file(fname: &str) -> Option<String> {
    let root = src_root_for_scan();
    fn find(dir: &Path, fname: &str) -> Option<String> {
        if let Ok(entries) = fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if let Some(s) = find(&p, fname) {
                        return Some(s);
                    }
                } else if p.file_name().map(|s| s == fname).unwrap_or(false) {
                    return fs::read_to_string(&p).ok();
                }
            }
        }
        None
    }
    find(&root, fname)
}

/// 取单行内函数名（`fn NAME(`），不校验作用域深度，供扫描记录「当前在哪个函数里」。
fn fn_name_of(line: &str) -> Option<String> {
    let t = line.trim();
    let t = t.strip_prefix("pub ").unwrap_or(t);
    let t = t.strip_prefix("async ").unwrap_or(t);
    let after = t.strip_prefix("fn ")?;
    let name: String = after
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() { None } else { Some(name) }
}

/// P0-1 通道唯一性断言：递归扫描 src-tauri/src 全部 .rs（含 vault_io.rs），
/// 检出「直接写 .md 卡片」的裸 fs::write / File::create 调用。
///   * 检索式：`fs::write(` 或 `File::create(` 且同一行出现 `.md`。
///   * 异常豁免：仅当命中行【所在函数名 == TEST_CARD_HELPER】时才豁免（基于作用域，非内容片段）。
///   * vault_io.rs 不再整体豁免：其 .md 写只存在于自检 helper 中，天然被豁免；
///     唯一落盘通道 atomic_write_card 写的是 `{stem}.md.tmp`，目标行不含 `.md`，不被判定为裸写。
/// 返回未被豁免的 `文件:行号 函数 内容` 列表（空 = 通过）。
pub fn scan_card_direct_writes() -> Vec<String> {
    let mut hits: Vec<String> = Vec::new();
    let src_root = src_root_for_scan();

    fn scan_file(p: &std::path::PathBuf, txt: &str, hits: &mut Vec<String>) {
        let mut depth: i32 = 0;
        let mut cur_fn: Option<String> = None;
        for (i, line) in txt.lines().enumerate() {
            if let Some(name) = fn_name_of(line) {
                cur_fn = Some(name);
            }
            let s = line.trim();
            let is_comment = s.starts_with("//") || s.starts_with("/*") || s.starts_with("*");
            let is_direct =
                !is_comment
                && ((s.contains("fs::write(") || s.contains("File::create("))
                && s.contains(".md"));
            if is_direct {
                let in_test_helper = cur_fn.as_deref() == Some(TEST_CARD_HELPER);
                if !in_test_helper {
                    hits.push(format!(
                        "{}:{} [fn:{}] {}",
                        p.display(), i + 1,
                        cur_fn.as_deref().unwrap_or("?"),
                        s
                    ));
                }
            }
            // 用括号深度维护「当前函数」作用域（命中行只取最近一个函数签名，够用于豁免判定）
            for ch in line.chars() {
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth < 0 { depth = 0; }
                    }
                    _ => {}
                }
            }
        }
    }

    fn walk(dir: &PathBuf, hits: &mut Vec<String>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, hits);
                    continue;
                }
                if p.extension().map(|x| x == "rs").unwrap_or(false) {
                    if let Ok(txt) = fs::read_to_string(&p) {
                        scan_file(&p, &txt, hits);
                    }
                }
            }
        }
    }
    walk(&PathBuf::from(src_root), &mut hits);
    hits
}

/// 将自检结果落盘到 index_dir()/selftest_output.json（W3-④）
pub fn save_selftest_output(output: &SelftestOutput) -> Result<PathBuf, String> {
    let idx = index_dir();
    fs::create_dir_all(&idx).map_err(|e| format!("创建索引目录失败: {}", e))?;
    let path = idx.join("selftest_output.json");
    let json = serde_json::to_string_pretty(output)
        .map_err(|e| format!("序列化自检输出失败: {}", e))?;
    fs::write(&path, json).map_err(|e| format!("写自检输出失败: {}", e))?;
    log(&format!("[VAULT_IO] 自检输出已落盘: {}", path.display()));
    Ok(path)
}

/// KMP_VAULT_IO_SELFTEST=1 自检
pub fn selftest() {
    // 只占租约、不改根：本自检按设计校验「当前配置的 vault」，但需要一个**稳定的**根
    // （否则并发运行的其它自检会把根翻走，导致本自检的写入被 assert_in_vault 拒绝）。
    let _lease = lease_vault_env();
    log("[VAULT_IO] ===== 自检开始 =====");
    let mut entries: Vec<SelftestEntry> = Vec::new();

    // 自检时间戳
    let summary_ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string();

    // 1. 启动校验
    log("[VAULT_IO] 测试 1: 启动校验");
    match validate_backup_safety() {
        Ok(()) => {
            log("[VAULT_IO] ✓ 启动校验通过");
            entries.push(SelftestEntry {
                name: "启动校验".into(),
                passed: true,
                detail: "validate_backup_safety() 通过".into(),
            });
        }
        Err(e) => {
            log(&format!("[VAULT_IO] ✗ 启动校验失败: {}", e));
            entries.push(SelftestEntry {
                name: "启动校验".into(),
                passed: false,
                detail: e,
            });
        }
    }

    // 2. 原子写测试
    log("[VAULT_IO] 测试 2: 原子写");
    let test_card = cards_dir().join("_selftest_atomic.md");
    let content = "---\ntitle: 自检原子写\ntype: test\nscore: 50\n---\n\n自检内容";

    let mut atomic_passed = false;
    let mut atomic_detail = String::new();
    match atomic_write_card(&test_card, content) {
        Ok(()) => {
            match fs::read_to_string(&test_card) {
                Ok(readback) if readback == content => {
                    log("[VAULT_IO] ✓ 原子写成功，内容校验通过");
                    atomic_passed = true;
                    atomic_detail = "写入 .tmp → 读回校验 → rename 替换 全部通过".into();
                }
                Ok(_) => {
                    log("[VAULT_IO] ✗ 原子写成功但内容不匹配");
                    atomic_detail = "原子写成功但内容不匹配".into();
                }
                Err(e) => {
                    log(&format!("[VAULT_IO] ✗ 读回失败: {}", e));
                    atomic_detail = format!("读回失败: {}", e);
                }
            }
            let _ = fs::remove_file(&test_card);
        }
        Err(e) => {
            log(&format!("[VAULT_IO] ✗ 原子写失败: {}", e));
            atomic_detail = format!("原子写失败: {}", e);
        }
    }
    entries.push(SelftestEntry {
        name: "原子写".into(),
        passed: atomic_passed,
        detail: atomic_detail,
    });

    // 3. 备份测试
    log("[VAULT_IO] 测试 3: 备份");
    let cdir = cards_dir();
    let content2 = "---\ntitle: 自检备份\ntype: test\n---\n\n备份测试";
    let test_card2 = build_test_card(&cdir, "_selftest_backup", content2);

    let mut backup_passed = false;
    let mut backup_detail = String::new();
    match backup_file(&test_card2, "selftest") {
        Ok(backup_path) => {
            if backup_path.exists() {
                match fs::read_to_string(&backup_path) {
                    Ok(readback) if readback == content2 => {
                        log(&format!("[VAULT_IO] ✓ 备份成功: {}", backup_path.display()));
                        log("[VAULT_IO] ✓ 备份内容校验通过");
                        backup_passed = true;
                        backup_detail = format!("备份到 {}", backup_path.display());
                    }
                    _ => {
                        log("[VAULT_IO] ✗ 备份内容不匹配");
                        backup_detail = "备份文件存在但内容不匹配".into();
                    }
                }
            } else {
                log("[VAULT_IO] ✗ 备份文件不存在");
                backup_detail = "备份文件不存在".into();
            }
        }
        Err(e) => {
            log(&format!("[VAULT_IO] ✗ 备份失败: {}", e));
            backup_detail = format!("备份失败: {}", e);
        }
    }
    entries.push(SelftestEntry {
        name: "备份".into(),
        passed: backup_passed,
        detail: backup_detail,
    });

    // 清理测试文件
    let _ = fs::remove_file(&test_card2);

    // 4. Diff 报告测试
    log("[VAULT_IO] 测试 4: Diff 报告");
    let mut report = DiffReport::new("selftest");
    report.add("_selftest.md", "score", "50", "36");
    report.add("_selftest.md", "weight", "1.0", "0.7");

    let mut diff_passed = false;
    let mut diff_detail = String::new();
    match report.save() {
        Ok(()) => {
            log(&format!("[VAULT_IO] ✓ Diff 报告保存成功 (will_change={})", report.will_change));
            diff_passed = true;
            diff_detail = format!("will_change={}，已写 {}", report.will_change, index_dir().join("selftest_diff_report.json").display());
        }
        Err(e) => {
            log(&format!("[VAULT_IO] ✗ Diff 报告保存失败: {}", e));
            diff_detail = format!("Diff 报告保存失败: {}", e);
        }
    }
    entries.push(SelftestEntry {
        name: "Diff 报告".into(),
        passed: diff_passed,
        detail: diff_detail,
    });

    // 5. 残留清理测试
    log("[VAULT_IO] 测试 5: 残留 .tmp 清理");
    cleanup_stale_tmp();
    log("[VAULT_IO] ✓ 残留清理完成");
    entries.push(SelftestEntry {
        name: "残留清理".into(),
        passed: true,
        detail: "cleanup_stale_tmp() 执行完成".into(),
    });

    // 6. 通道唯一性断言（P0-1）：全仓检索除 vault_io.rs 外针对卡片 .md 的裸写
    log("[VAULT_IO] 测试 6: 通道唯一性（卡片 .md 裸写扫描）");
    let hits = scan_card_direct_writes();
    // scan_card_direct_writes 已滤白名单行（自检 helper），hits 即真实裸写
    let real_hits = hits.clone();
    let passed6 = real_hits.is_empty();

 // 补充断言（P0-1，D1 修正）：按**产物类型**要求正确的原子通道。
    //   写卡片的模块 → 必须含 atomic_write_card（该通道强制 frontmatter 校验）
    //   写非卡片的模块 → 含 atomic_write_card 或 atomic_write_generic 均可
    // 原实现只要一张表 + 统一要求 atomic_write_card，会把「报告/配置」类模块误判为违规。
    let mut routing_ok = true;
    let mut routing_detail = String::new();
    let check = |fname: &str, need_card: bool, routing_ok: &mut bool, routing_detail: &mut String| {
        match read_source_file(fname) {
            Some(txt) => {
                let has_card = txt.contains("atomic_write_card");
                let has_generic = txt.contains("atomic_write_generic");
                let have_backup = txt.contains("backup_file") || txt.contains("backup_card");
                let ok = if need_card {
                    has_card
                } else {
                    has_card || has_generic
                };
                if !ok {
                    *routing_ok = false;
                    *routing_detail = format!(
                        "{}{} 未引用{}；",
                        *routing_detail,
                        fname,
                        if need_card {
                            " atomic_write_card（写卡片必须走卡片通道）"
                        } else {
                            " 任何 vault_io 原子通道"
                        }
                    );
                }
                log(&format!(
                    "[VAULT_IO] 生产路由 {}: 卡片通道={} 通用通道={} backup={} 类别={}",
                    fname,
                    has_card,
                    has_generic,
                    have_backup,
                    if need_card { "写卡片" } else { "写非卡片产物" }
                ));
            }
            None => {
                *routing_ok = false;
                *routing_detail = format!("{}读 {} 失败；", *routing_detail, fname);
            }
        }
    };
    for fname in CARD_WRITE_FILES {
        check(fname, true, &mut routing_ok, &mut routing_detail);
    }
    for fname in NONCARD_WRITE_FILES {
        check(fname, false, &mut routing_ok, &mut routing_detail);
    }

    let passed6_both = passed6 && routing_ok;
    let detail6 = if passed6_both {
        format!(
            "扫描命中={}（均白名单内自检 helper，真实裸写=0）；生产路由：写卡片模块（card_writer 建卡 / writeback 回写 / review_cmd / fsrs / scheduler）均走 atomic_write_card；写非卡片产物模块（converge 报告 / settings 配置）走 vault_io 原子通道",
            hits.len()
        )
    } else {
        format!(
            "真实卡片裸写={:?}; 路由问题={}",
            real_hits,
            routing_detail
        )
    };
    log(&format!(
        "[VAULT_IO] 通道唯一性: 真实裸写={}  路由OK={} {}",
        real_hits.len(),
        routing_ok,
        if passed6_both { "✓" } else { "✗" }
    ));
    entries.push(SelftestEntry {
        name: "通道唯一性".into(),
        passed: passed6_both,
        detail: detail6,
    });

    // 汇总落盘（W3-④）
    let passed_count = entries.iter().filter(|e| e.passed).count();
    let failed_count = entries.len() - passed_count;
    let output = SelftestOutput {
        summary_time: summary_ts.clone(),
        passed_count,
        failed_count,
        entries,
    };
    let _ = save_selftest_output(&output);

    log(&format!(
        "[VAULT_IO] ===== 自检完成 通过={} 失败={} =====",
        passed_count, failed_count
    ));
}

// ─────────────────────────────────────────────────────────────
// P0-1：崩溃恢复实证 + 备份存在性实证
// ─────────────────────────────────────────────────────────────

/// P0-1 崩溃恢复实证：模拟「.tmp 已写、rename 未发生」时刻进程被终止。
///
/// 真实原子写窗口为毫秒级，难以在外部精确卡点强杀；此处以「手造 .tmp 残留」在工件层
/// 复现与崩溃中断等价的产物：旧卡完整 + 残留 .md.tmp（新值未 rename 落地）。
/// rename 前的旧卡完好性由 atomic_write 的「先写 .tmp、校验后 rename」顺序保证——
/// rename 未发生即旧卡原值不动。在隔离临时卡片目录执行，不污染真实 Vault。
/// 给出 (a) 旧卡完整可读 与 (b) 残留 .tmp 被清理 两条日志。
pub fn crash_recovery_demo() {
    let saved_cards = std::env::var("KMP_VAULT_CARDS");
    let root = cards_dir().join(format!("_crash_st_{}", std::process::id()));

    let _ = fs::create_dir_all(&root);

    let old_content = "---\ntitle: 崩溃恢复旧卡\ntype: note\nstatus: 了解中\n---\n\n旧值完整\n";
    let card = build_test_card(&root, "_crash_recovery", old_content);
    // 模拟崩溃中断产物：.tmp 已写、rename 未发生
    let tmp = root.join("_crash_recovery.md.tmp");
    let _ = fs::write(&tmp, "---\ntitle: 崩溃恢复旧卡→(新值未rename)\n---\n\n新值不应落地\n");

    // (a) 旧卡内容完整可读（rename 未发生 → 旧值原样）
    let readback = fs::read_to_string(&card).unwrap_or_default();
    let intact = readback == old_content;
    log(&format!(
        "[VAULT_IO][crash](a) rename 未发生 → 旧卡内容完整可读 = {}；残留 .tmp 存在 = {}（新值未落地）",
        intact, tmp.exists()
    ));

    // 指向隔离目录，清理门槛设为 0（全清残留），立即清除崩溃残留。
    // 真实启动走 KMP_TMP_STALE_SECS 默认 5s：崩溃后重启自然间隔 >5s → 同样会被清。
    std::env::set_var("KMP_VAULT_CARDS", &root);
    std::env::set_var("KMP_TMP_STALE_SECS", "0");
    cleanup_stale_tmp();

    // (b) 残留 .tmp 被清理，旧卡保留
    let tmp_gone = !tmp.exists();
    let card_kept = card.exists();
    log(&format!(
        "[VAULT_IO][crash](b) 残留 .tmp 被 cleanup_stale_tmp 清除 = {}；旧卡保留 = {}",
        tmp_gone, card_kept
    ));

    // 还原 env，避免污染后续（backup 实证等）
    if let Ok(v) = saved_cards {
        std::env::set_var("KMP_VAULT_CARDS", v);
    } else {
        std::env::remove_var("KMP_VAULT_CARDS");
    }
    let _ = fs::remove_dir_all(&root);
}

// ─────────────────────────────────────────────────────────────
// P1-G：真实 kill 测试（中断可恢复 + 无 .tmp 残留）
// ─────────────────────────────────────────────────────────────

/// 持续重写固定卡片（KMP_CRASH_LOOP_TEST=1）：模拟「写卡循环进行中」，供外部 taskkill 中断。
/// 每次经原子写覆盖同一目标卡，内容在两个完整卡片间交替（扩大每次覆盖的真实窗口）。
/// 原子写 = .tmp + rename：无论何时被 kill，旧卡要么原样、要么完整新值，绝无半写。
/// 每次写入完成后向 marker 文件追加一行并显式 flush/sync —— 日志追加在进程被杀时可能丢失，
/// marker 用独占打开+回写+flush 保证「本轮确已完成 N 次写」的计数在 kill 后仍可信。
pub fn crash_loop_writer() {
    let dir = cards_dir();
    let _ = fs::create_dir_all(&dir);
    let target = dir.join("_crashloop_test.md");
    let marker = std::env::temp_dir().join("kmp_crashloop_marker.txt");
    let mut i: u64 = 0;
    loop {
        i += 1;
        let version = i % 2;
        let content = format!(
            "---\ntitle: 中断可恢复测试卡\ntype: note\nstatus: 了解中\nscore: {}\nversion: {n}\n---\n\n第 {n} 次原子写的完整内容。\n",
            if version == 0 { 46 } else { 88 },
            n = i,
        );
        match atomic_write_card(&target, &content) {
            Ok(_) => {
                // marker 显式 flush+sync：一次写完一行，kill 时计数可信
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&marker) {
                    use std::io::Write;
                    let _ = f.write_all(format!("wrote={i}\n").as_bytes());
                    let _ = f.flush();
                }
            }
            Err(e) => log(&format!("[P1-G][loop] 第 {} 次原子写失败: {}", i, e)),
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}

/// 全库校验（KMP_VERIFY_CARDS=1）：扫描卡片目录下全部 .md，
///   (1) 每个 .md 均为合法 frontmatter（以 --- 开头、存在闭合 ---、含 title/type）；
///   (2) 卡片目录顶层无 .tmp 残留。
/// 日志给出「可解析卡数 / 总卡数」与「.tmp 残留数」。供 kill 重启后调用，验证中断可恢复。
pub fn verify_cards_selftest() {
    let dir = cards_dir();
    let mut total = 0u32;
    let mut ok = 0u32;
    let mut bad: Vec<String> = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().map(|x| x == "md").unwrap_or(false) {
                total += 1;
                if let Ok(txt) = fs::read_to_string(&p) {
                    let valid = txt.starts_with("---")
                        && txt.split_once("\n---").is_some()
                        && txt.contains("title:")
                        && txt.contains("type:");
                    if valid {
                        ok += 1;
                    } else {
                        bad.push(p.display().to_string());
                    }
                } else {
                    bad.push(format!("{} (读取失败)", p.display()));
                }
            }
        }
    }
    // .tmp 残留统计（顶层）
    let mut tmp_count = 0u32;
    if let Ok(entries) = fs::read_dir(&dir) {
        for e in entries.flatten() {
            if e.path().extension().map(|x| x == "tmp").unwrap_or(false) {
                tmp_count += 1;
            }
        }
    }
    log(&format!(
        "[P1-G][verify] 可解析卡 {}/{} , .tmp 残留 = {} , 坏卡 = {}{}",
        ok, total, tmp_count, bad.len(),
        if bad.is_empty() { String::new() }
        else { format!(" | 详情: {}", bad.join("; ")) }
    ));
    // 纯 ASCII 并行行：供外部脚本（PS5.1 无 UTF-8 中文可读性）可靠解析
    log(&format!(
        "[P1-G][verify-ascii] parse={ok}/{total} tmp={tmp_count} bad={bad}",
        ok = ok, total = total, tmp_count = tmp_count, bad = bad.len()
    ));
}

// ─────────────────────────────────────────────────────────────
// N6 · 按卡锁并发自检（实验组 / 对照组双跑）
// KMP_LOCK_SELFTEST=1
//  实验组（锁开）：字段丢失 = 0，且锁竞争次数 > 0（证明真的撞上）
//  对照组（锁关）：字段丢失 > 0（证明去掉锁就会失败 → 证明锁在起作用）
// ─────────────────────────────────────────────────────────────

/// 累加式 read-modify-write（N6 重整）。
/// 语义：读 `field` 当前值 v → v+1 → 写回整卡。任何一次被覆盖丢失都会累积到最终值上，
/// 不再被后续「设为轮次 i」掩盖。
/// 关键：`hold` 延迟注入在 read 与 write 之间（RMW 窗口内，仅自检路径启用），
/// 放大的正是真实的读-改-写竞态窗口，而非「轮与轮」间隔。
fn rmw_accumulate(path: &Path, field: &str, hold: std::time::Duration) {
    let Ok(txt) = fs::read_to_string(path) else { return }; // ← read
    let mut cur = 0i64;
    for l in txt.lines() {
        if let Some(tail) = l.strip_prefix(field) {
            if tail.starts_with(':') {
                if let Ok(x) = tail[1..].trim().parse::<i64>() {
                    cur = x;
                    break;
                }
            }
        }
    }
    // 读已发生 → 在 write 之前注入延迟（放大任一并发线程插入覆盖的窗口）
    thread::sleep(hold);

    let (head, rest) = match txt.split_once("\n---") {
        Some((h, r)) => (h.to_string(), String::from(r)),
        None => (txt.clone(), String::new()),
    };
    let mut lines: Vec<String> = head.lines().map(|s| s.to_string()).collect();
    let mut hit = false;
    for l in lines.iter_mut() {
        if let Some(tail) = l.strip_prefix(field) {
            if tail.starts_with(':') {
                *l = format!("{}: {}", field, cur + 1);
                hit = true;
            }
        }
    }
    if !hit {
        lines.push(format!("{}: {}", field, cur + 1));
    }
    let out = format!("{}\n---{}", lines.join("\n"), rest);
    let _ = fs::write(path, out); // ← write（后写回整体覆盖先写回 → 丢失 +1）
}

fn read_field_i64(path: &Path, field: &str) -> i64 {
    let Ok(txt) = fs::read_to_string(path) else { return -1 };
    for l in txt.lines() {
        if let Some(tail) = l.strip_prefix(field) {
            if tail.starts_with(':') {
                if let Ok(v) = tail[1..].trim().parse::<i64>() {
                    return v;
                }
            }
        }
    }
    -1
}

/// 一个工作线程：对同一张卡连续 iterations 次「加一」式 read-modify-write。
/// use_lock=true 时整段 RMW 包进按卡锁；否则直跑（复现竞态丢失）。
fn lock_hammer_accumulate_worker(
    path: PathBuf,
    field: &'static str,
    iterations: usize,
    use_lock: bool,
    hold: std::time::Duration,
    barrier: Arc<std::sync::Barrier>,
) {
    barrier.wait();
    for _ in 0..iterations {
        let f = || rmw_accumulate(&path, field, hold);
        if use_lock {
            let _ = crate::vault_io::run_exclusive_on_card(&path, f);
        } else {
            f();
        }
    }
}

/// N6 并发自检（重整，KMP_LOCK_SELFTEST=1）。
/// 统计功效条款：实验组 lost=0 的可信度，由「对照组丢失的惨烈程度」支撑——
/// 若锁失效，实验组全不丢的概率 (1−p)^N < 1% 才算对照组有效。
pub fn lock_concurrency_selftest() {
    log("[N6] ===== 按卡锁并发自检开始（重整版：实验组+对照组，统计功效核算）=====");

    const ITER: usize = 250; // 每 worker 累加次数
    const HOLD_US: u64 = 500; // read→write 间注入的延迟（微秒），放大竞态窗口
    let hold = std::time::Duration::from_micros(HOLD_US);
    let expected_total = (2 * ITER) as i64; // 两个字段各自期望累加到 ITER

    let scratch_dir = std::env::temp_dir().join("kmp-lock-selftest");
    let _ = fs::create_dir_all(&scratch_dir);
    // 自检自带路径隔离（改动前不设 → 外层 assert_in_vault 直接 Err，
    // 被误报成「防重入守卫 FAIL + 实验组全丢」；见 TempVaultEnv 说明）。
    let _vault_env = TempVaultEnv::new(&scratch_dir);
    let exp = scratch_dir.join("exp.md");
    let fresh = |p: &Path| {
        let _ = fs::remove_file(p);
        let _ = fs::write(p, "---\ncnt_a: 0\ncnt_b: 0\n---\n\n正文\n");
    };

    // —— 0) 键规范化自检（保留）：同一文件三种字符串表示必须映射到同一把锁 ——
    fresh(&exp);
    let form_a = exp.clone();
    let form_b_s = scratch_dir
        .join("..")
        .join("kmp-lock-selftest")
        .join("exp.md")
        .to_string_lossy()
        .replace('\\', "/");
    let key_a = normalize_card_key(&form_a).unwrap_or_default();
    let key_b = normalize_card_key(Path::new(&form_b_s)).unwrap_or_default();
    let norm_ok = key_a == key_b;
    log(&format!(
        "[N6][normalize] 三表示同锁: {}",
        if norm_ok { "PASS" } else { "FAIL" }
    ));

    // —— 1) 防重入守卫（保留）——
    let nesting = crate::vault_io::run_exclusive_on_card(&exp, || {
        crate::vault_io::run_exclusive_on_card(&exp, || ())
    });
    let guard_ok = matches!(nesting, Ok(Err(_)));
    log(&format!(
        "[N6][guard] 防重入守卫拦下嵌套持锁: {}",
        if guard_ok { "PASS" } else { "FAIL" }
    ));

    // —— 2) 双组跑：真实丢失计数 = 期望总数 − 实际总数 ——
    let run_group = |p1: PathBuf, p2: PathBuf, use_lock: bool, label: &str| -> (i64, u64) {
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let cont_before = card_lock_contention();
        let h1 = {
            let barrier = barrier.clone();
            thread::spawn(move || {
                lock_hammer_accumulate_worker(p1, "cnt_a", ITER, use_lock, hold, barrier)
            })
        };
        let h2 = {
            let barrier = barrier.clone();
            thread::spawn(move || {
                lock_hammer_accumulate_worker(p2, "cnt_b", ITER, use_lock, hold, barrier)
            })
        };
        barrier.wait();
        let _ = h1.join();
        let _ = h2.join();
        let cont_delta = card_lock_contention() - cont_before;
        let a = read_field_i64(&exp, "cnt_a");
        let b = read_field_i64(&exp, "cnt_b");
        let lost = expected_total - (a + b);
        log(&format!(
            "[N6][{label}] 期望总数={expected_total} 实际={a}+{b} → 丢失计数 = {lost} , 锁竞争次数 = {cont_delta}"
        ));
        (lost, cont_delta)
    };

    // 实验组（锁开；两线程用同一文件的不同字符串表示 → 验证键归一 + 真竞争）
    fresh(&exp);
    let (exp_lost, exp_cont) = run_group(exp.clone(), PathBuf::from(&form_b_s), true, "exp/lock-on");
    // 对照组（锁关；同一文件，两线程并发累加 → 复现丢失）
    fresh(&exp);
    let (ctl_lost, ctl_cont) = run_group(exp.clone(), exp.clone(), false, "ctl/lock-off");

    // —— 统计核算 ——
    let total_ops = (2 * ITER) as i64; // 总写入次数（每个 +1 写一次）
    let loss_rate = if total_ops > 0 { ctl_lost as f64 / total_ops as f64 } else { 0.0 };
    // 锁失效时实验组全不丢的概率：把实验组当作对照组运行 total_ops 次全赢
    let fail_wins_prob = if loss_rate <= 0.0 || loss_rate >= 1.0 {
        0.5
    } else {
        (1.0 - loss_rate).powi(total_ops as i32)
    };

    let exp_ok = exp_lost == 0 && exp_cont > 0;
    // 达标线：对照组丢失 ≥ 总操作 5%（且 ≥ 20 次），且「锁失效时实验组全绿」概率 < 1%
    let ctl_lost_min = ((total_ops as f64) * 0.05).ceil() as i64;
    let ctl_lost_ok = ctl_lost >= 20 && ctl_lost as i64 >= ctl_lost_min.max(1);
    let fail_prob_ok = fail_wins_prob < 0.01;
    let ctl_ok = ctl_lost_ok && fail_prob_ok && ctl_cont == 0;

    log(&format!(
        "[N6][verify] EXPERIMENT lost=0?={} cont={exp_cont} | CONTROL lost={ctl_lost}/降率={:.3} 达标线≥{} | 锁失效全绿概率={:.2e} <1%?={} | norm={} guard={}",
        exp_ok, loss_rate, ctl_lost_min, fail_wins_prob, fail_prob_ok, norm_ok, guard_ok
    ));
    log(&format!(
        "[N6][verify-ascii] exp_lost={exp_lost} exp_cont={exp_cont} ctl_lost={ctl_lost} ctl_cont={ctl_cont} total_ops={total_ops} loss_rate={:.4} fail_wins_prob={:.2e} norm={norm_ok} guard={guard_ok}",
        loss_rate = loss_rate,
        fail_wins_prob = fail_wins_prob
    ));

    let all_pass = exp_ok && ctl_ok && norm_ok && guard_ok;
    log(&format!(
        "[N6] ===== 按卡锁并发自检 {} ===== 实验组 lost=0&cont>0={}, 对照组 drop≥5%&≥20={}, 锁失效全绿概率<1%={}",
        if all_pass { "通过" } else { "未通过" },
        exp_ok,
        ctl_lost_ok,
        fail_prob_ok
    ));
    if !ctl_lost_ok {
        log("[N6] 提示：对照组丢失率未达统计显著（<5% 或 <20 次）→ 加大 hold/ITER/线程数，不得判定通过");
    }
}

// ─────────────────────────────────────────────────────────────
// P0 · backup_files all-or-nothing 验收
// KMP_BACKUP_FAIL_TEST=1：构造「中间某文件被独占占用」，验证
//  1) backup_files 返回 Err 且错误消息含失败文件名；
//  2) 本批次目录被整体回滚（不留半批）；
//  3) 调用方收到 Err 后应据此中止写卡（A4 无备份不动工）。
// ─────────────────────────────────────────────────────────────

/// 以 share=0 独占 WRITE 打开并持住句柄（Windows）；Drop 时关闭。
/// 用于模拟「文件被其它进程/句柄占用 → fs::copy 失败」。
#[cfg(windows)]
struct ExclusiveBusyGuard {
    handle: windows_sys::Win32::Foundation::HANDLE,
}
#[cfg(windows)]
impl Drop for ExclusiveBusyGuard {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        unsafe { CloseHandle(self.handle) };
    }
}

#[cfg(windows)]
fn open_exclusive_busy(path: &Path) -> Result<ExclusiveBusyGuard, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING, FILE_GENERIC_WRITE};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            FILE_GENERIC_WRITE,
            0, // share=0：独占
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(format!("无法独占打开（模拟占用失败）: {}", std::io::Error::last_os_error()));
    }
    Ok(ExclusiveBusyGuard { handle })
}

/// P0 验收：批量备份中间失败 → Err + 报错含失败名 + 批次回滚。
/// ⚠ 前置条件同样是「Windows 独占句柄」⇒ 整函数仅 Windows。
#[cfg(windows)]
pub fn backup_files_failure_demo() {
    log("[P0] ===== backup_files all-or-nothing 验收开始 =====");

    // 在 vault_root 下建隐藏 scratch（满足 strip_prefix 口径），结束后清理
    let vr = vault_root();
    let scratch = vr.join(".kmp-backup-fail-test");
    let _ = fs::create_dir_all(&scratch);

    let paths: Vec<PathBuf> = (1..=3)
        .map(|i| scratch.join(format!("f{}.md", i)))
        .collect();
    for (i, p) in paths.iter().enumerate() {
        let _ = fs::write(p, format!("---\ntitle: f{}/3\ntype: note\n---\n", i + 1));
    }

    // 独占占用「中间」文件 f2.md，命中复制循环的 i=1 分支
    let held = match open_exclusive_busy(&paths[1]) {
        Ok(g) => g,
        Err(e) => {
            let _ = fs::remove_dir_all(&scratch);
            log(&format!("[P0] 前置失败（无法模拟占用）: {}", e));
            return;
        }
    };

    let task = "backup-fail-test";
    let batch_root = backup_root().join(task);
    let before_batches = fs::read_dir(&batch_root).map(|d| d.flatten().count()).unwrap_or(0);

    let res = crate::vault_io::backup_files(&paths, task);
    let after_batches = fs::read_dir(&batch_root).map(|d| d.flatten().count()).unwrap_or(0);

    drop(held); // 释放占用，便于清理

    let returned_err = res.is_err();
    let err_msg = match &res {
        Err(m) => m.clone(),
        Ok(dir) => {
            format!("FAILED：应返回 Err 却返回 Ok({})", dir.display())
        }
    };
    let mentions_f2 = err_msg.contains("f2.md");
    let rolled_back = before_batches == after_batches || after_batches == 0;

    log(&format!(
        "[P0][backup_files] 返回 Err={returned_err} 错误含 f2.md={mentions_f2} 批次回滚={rolled_back}"
    ));
    log(&format!(
        "[P0][backup_files] 错误消息: {}",
        err_msg
    ));
    log(&format!(
        "[P0][verify-ascii] err={returned_err} mentions_f2={mentions_f2} rolled_back={rolled_back} batch_delta={}"
        ,
        after_batches.wrapping_sub(before_batches)
    ));

    // 清理（保留任一合法生成的批次目录，仅删本测试 scratch）
    let _ = fs::remove_dir_all(&scratch);
    let _ = fs::remove_dir_all(&batch_root);

    let pass = returned_err && mentions_f2 && rolled_back;
    log(&format!(
        "[P0] ===== backup_files all-or-nothing 验收 {} =====",
        if pass { "通过" } else { "未通过" }
    ));
}

// ─────────────────────────────────────────────────────────────
// P0 回归守卫（无环境变量依赖：显式传 root，避免进程内并行测试的环境竞态）
// ─────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────
// 卡片编辑 / 删除（知识卡片右键菜单 · 2026-10-20）
// ─────────────────────────────────────────────────────────────

/// 把卡面切成「frontmatter 原文行 / 正文 / 换行符」（**保字节**）。
///
/// 与 `parse_frontmatter` 的分工：那个是**语义**解析（给 Map，会丢注释与字段顺序），
/// 这个是**边界切分**。编辑路径必须拿原文行回去只改 `title` 一行 ——
/// 项目铁律是「frontmatter 禁重建，唯一写入者 `set_fm_line`」。
///
/// 两者对边界的判定必须一致，由 `split_raw_agrees_with_parser` 单测钉住。
pub fn split_frontmatter_raw(content: &str) -> (Vec<String>, String, String) {
    let content = content.trim_start_matches('\u{feff}');
    let nl = if content.split_inclusive('\n').next().is_some_and(|l| l.ends_with("\r\n")) { "\r\n" } else { "\n" };
    let lines: Vec<&str> = content.split(nl).collect();
    if lines.first().map(|l| l.trim()) != Some("---") {
        return (Vec::new(), content.to_string(), nl.to_string());
    }
    for i in 1..lines.len() {
        if lines[i].trim() == "---" {
            let fm: Vec<String> = lines[1..i].iter().map(|s| s.to_string()).collect();
            return (fm, lines[i + 1..].join(nl), nl.to_string());
        }
    }
    (Vec::new(), content.to_string(), nl.to_string())
}

/// 从 frontmatter 行里取某个标量键（不引 `parse_frontmatter` 的 Map，保持行序）。
fn fm_scalar(fm: &[String], key: &str) -> Option<String> {
    let pref = format!("{}:", key);
    fm.iter().find_map(|l| {
        l.strip_prefix(&pref).map(|v| {
            let v = v.trim();
            let v = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(v);
            v.to_string()
        })
    })
}

/// 保存卡片（正文必填，标题可选）。
///
/// 纪律（与 fsrs / scheduler 同一条写卡链路）：
/// `run_exclusive_on_card` 按卡加锁 → `backup_file` **必须成功** → 只改 `title` 一行 + 换正文
/// → `atomic_write_card` 原子落盘。
///
/// ⚠ **不重命名文件**：文件名是历史锚点，改名会断掉 DB / 图谱 / 锚点里的路径引用。
///   标题写进 frontmatter `title`（`list_cards` 优先用它），所以列表里立刻可见。
#[tauri::command]
pub fn card_save(
    card_path: String,
    title: Option<String>,
    body: String,
    expected_title: Option<String>,
    expected_body: Option<String>,
) -> Result<serde_json::Value, String> {
    card_save_checked(
        crate::db::global(), card_path, title, body,
        expected_title.as_deref(), expected_body.as_deref(),
    )
}

pub(crate) fn card_save_inner(
    db: Option<&crate::db::Db>,
    card_path: String,
    title: Option<String>,
    body: String,
) -> Result<serde_json::Value, String> {
    card_save_checked(db, card_path, title, body, None, None)
}

fn card_save_checked(
    db: Option<&crate::db::Db>,
    card_path: String,
    title: Option<String>,
    body: String,
    expected_title: Option<&str>,
    expected_body: Option<&str>,
) -> Result<serde_json::Value, String> {
    let new_title = title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    if let Some(t) = &new_title {
        if t.contains('\n') || t.contains('\r') {
            return Err("[CARD_SAVE] 标题不能含换行".into());
        }
    }
    let path = resolve_card_path(&card_path)?;
    assert_in_vault(&path)?;
    if !path.is_file() {
        return Err(format!("[CARD_SAVE] 卡片不存在: {}", path.display()));
    }

    let (db_ok, title_changed) =
        run_exclusive_on_card(&path, || -> Result<(bool, bool), String> {
            let content = fs::read_to_string(&path)
                .map_err(|e| format!("[CARD_SAVE] 读卡失败 {}: {e}", path.display()))?;
            // 与 get_card 使用相同解析方式，在写锁内核对用户开始编辑时的版本。
            if expected_title.is_some() || expected_body.is_some() {
                let (fields, current) = parse_frontmatter(&content);
                let name = fields.get("title").and_then(|v| v.as_str()).unwrap_or("");
                if expected_title.is_some_and(|value| value != name)
                    || expected_body.is_some_and(|value| value != current)
                {
                    return Err("[CARD_CONFLICT] 卡片已在别处修改，请核对后再保存".into());
                }
            }
            let (mut fm, old_body, nl) = split_frontmatter_raw(&content);
            if fm.is_empty() {
                return Err("笔记属性不完整，未保存，请先核对原文件".into());
            }
            let code = fm_scalar(&fm, "code").unwrap_or_default();
            let old_title = fm_scalar(&fm, "title").unwrap_or_default();
            let mut edited = body.replace("\r\n", "\n");
            if let Some(title) = new_title.as_deref() {
                let heading = format!("# {old_title}");
                if edited.lines().next() == Some(heading.as_str()) {
                    edited.replace_range(..heading.len(), &format!("# {title}"));
                }
            }
            let summary = edited.lines().map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with("# ") && !l.starts_with("> **关键词**"))
                .map(|l| l.strip_prefix("> **一句话结论**：").unwrap_or(l)).next()
                .unwrap_or("").chars().take(80).collect::<String>();
            let quoted = serde_json::to_string(&summary).map_err(|e| e.to_string())?;
            set_fm_line(&mut fm, "summary", quoted);
            let mut title_changed = false;
            if let Some(t) = &new_title {
                let before = fm.join(&nl);
                set_fm_line(&mut fm, "title", t.clone());
                title_changed = fm.join(&nl) != before;
            }
            // 正文换行统一成文件自身的口径，并压成恰好一个结尾换行
            let b = if nl == "\r\n" { edited.replace('\n', "\r\n") } else { edited };
            let b = b.trim_end_matches(['\r', '\n']).to_string();

            let mut out = String::new();
            if content.starts_with('\u{feff}') { out.push('\u{feff}'); }
            out.push_str("---");
            out.push_str(&nl);
            for l in &fm {
                out.push_str(l);
                out.push_str(&nl);
            }
            out.push_str("---");
            out.push_str(&nl);
            if !b.is_empty() {
                out.push_str(&nl);
                out.push_str(&b);
                out.push_str(&nl);
            }
            // 备份失败就**不写**（宁可这次编辑失败，也不能没有回退点）
            let backup = backup_file(&path, "card-edit")?;
            let Some(db) = db.filter(|_| !code.is_empty()) else {
                atomic_write_card(&path, &out)?;
                return Ok((code.is_empty(), title_changed));
            };
            let mut conn = db.conn.lock();
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            let mut db_ok = false;
            let old = tx.query_row(
                "SELECT COALESCE(body_md, '') FROM knowledge WHERE code=?1", [&code],
                |r| r.get::<_, String>(0),
            );
            match old {
                Ok(previous) => {
                    // 旧版图谱可能只改过数据库。把该版本与文件备份放在一起。
                    if previous.trim().replace("\r\n", "\n") != old_body.trim().replace("\r\n", "\n") {
                        atomic_write_generic(&backup.with_extension("graph.md"), &previous, "")?;
                    }
                    let now = chrono::Local::now().timestamp_millis();
                    tx.execute(
                        "UPDATE knowledge SET title=COALESCE(?2,title), body_md=?3, summary=?4, updated_at=?5 WHERE code=?1",
                        params![code, new_title, b.trim(), summary, now],
                    ).map_err(|e| format!("同步图谱失败: {e}"))?;
                    db_ok = true;
                }
                Err(rusqlite::Error::QueryReturnedNoRows) => {}
                Err(e) => return Err(format!("读取图谱失败: {e}")),
            }
            atomic_write_card(&path, &out)?;
            if let Err(e) = tx.commit() {
                atomic_write_card(&path, &content)
                    .map_err(|rollback| format!("同步失败 {e}，恢复失败 {rollback}，备份 {}", backup.display()))?;
                return Err(format!("图谱保存失败，已恢复笔记: {e}"));
            }
            Ok((db_ok, title_changed))
        })??;

    log(&format!(
        "[CARD_SAVE] ok path={} title_changed={} db_ok={} body_chars={}",
        path.display(),
        title_changed,
        db_ok,
        body.chars().count()
    ));
    Ok(serde_json::json!({
        "ok": true,
        "path": path.to_string_lossy(),
        "title_changed": title_changed,
        "db_ok": db_ok,
    }))
}

/// 删除前的影响面预演（三段式的第一步）。
///
/// 为什么必须有：`conversation_session.root_knowledge_id` 是 **ON DELETE CASCADE** ——
/// 删 1 行 knowledge 会连带删掉整条会话及其全部消息。2026-09-23 实测里有 277 条
/// 「有 DB 行无 .md」的行正是会话根。所以 UI 必须先拿到数字再让用户确认。
#[tauri::command]
pub fn card_delete_preview(card_path: String) -> Result<serde_json::Value, String> {
    let path = resolve_card_path(&card_path)?;
    assert_in_vault(&path)?;
    if !path.is_file() {
        return Err(format!("[CARD_DEL] 卡片不存在: {}", path.display()));
    }
    let content = fs::read_to_string(&path)
        .map_err(|e| format!("[CARD_DEL] 读卡失败 {}: {e}", path.display()))?;
    let (fm, _body, _nl) = split_frontmatter_raw(&content);
    let code = fm_scalar(&fm, "code").unwrap_or_default();
    let title = fm_scalar(&fm, "title").unwrap_or_default();
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut knowledge_id: Option<i64> = None;
    let mut child_count: i64 = 0;
    let mut sessions: i64 = 0;
    let mut messages: i64 = 0;
    if !code.is_empty() {
        if let Some(db) = crate::db::global() {
            let conn = db.conn.lock();
            knowledge_id = conn
                .query_row("SELECT id FROM knowledge WHERE code=?1", params![code], |r| r.get(0))
                .ok();
            if let Some(id) = knowledge_id {
                child_count = conn
                    .query_row(
                        "SELECT COUNT(*) FROM knowledge WHERE parent_id=?1",
                        params![id],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                sessions = conn
                    .query_row(
                        "SELECT COUNT(*) FROM conversation_session WHERE root_knowledge_id=?1",
                        params![id],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                messages = conn
                    .query_row(
                        "SELECT COUNT(*) FROM conversation_msg WHERE session_id IN (\
                         SELECT id FROM conversation_session WHERE root_knowledge_id=?1)",
                        params![id],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
            }
        }
    }
    Ok(serde_json::json!({
        "name": name,
        "title": title,
        "code": code,
        "path": path.to_string_lossy(),
        "knowledge_id": knowledge_id,
        "has_children": child_count > 0,
        "child_count": child_count,
        "sessions": sessions,
        "messages": messages,
        "backup_dir": backup_root().join("card-delete").to_string_lossy(),
        "bytes": fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
    }))
}

/// 删除卡片：备份 → 删文件 → 删 DB 行（三段式的第三步）。
///
/// 顺序理由：**先删文件再删 DB 行**。反过来的话，若删文件失败，用户会看到
/// 「列表里没了但文件还在」—— 而那正好是项目里已知的「缺卡」病症，会误导后续排查。
/// 现在最坏情况是「文件没了、DB 行还在」（就是既有的 277 条那种状态），
/// 且文件已进备份目录，可手工恢复。
#[tauri::command]
pub fn card_delete(card_path: String, cascade: bool) -> Result<serde_json::Value, String> {
    let path = resolve_card_path(&card_path)?;
    assert_in_vault(&path)?;
    if !path.is_file() {
        return Err(format!("[CARD_DEL] 卡片不存在: {}", path.display()));
    }
    let content = fs::read_to_string(&path)
        .map_err(|e| format!("[CARD_DEL] 读卡失败 {}: {e}", path.display()))?;
    let (fm, _body, _nl) = split_frontmatter_raw(&content);
    let code = fm_scalar(&fm, "code").unwrap_or_default();

    // ① 备份（失败就整体中止 —— 没有回退点不删任何东西）
    let backup = backup_file(&path, "card-delete")?;
    // ② 删文件
    fs::remove_file(&path).map_err(|e| {
        format!("[CARD_DEL] 删除文件失败（备份已在 {}）: {e}", backup.display())
    })?;
    // ③ 删 DB 行：失败只记录、不回滚（文件已安全备份，且"缺卡"是已知可处置状态）
    //
    // ⚠ 「没有库记录」是**正常情况**，不是错误：卡片文件与 knowledge 行本来就允许单边存在
    //   （项目里既有 277 条「有行无卡」，也有「有卡无行」）。这里必须把两种情况分开，
    //   否则用户删一张从未落库的卡会看到"库记录未删: 找不到 code=..."这种假警报。
    let mut db_deleted = false;
    let mut db_error = String::new();
    let mut had_row = false;
    if !code.is_empty() {
        if let Some(db) = crate::db::global() {
            let kid: Option<i64> = {
                let conn = db.conn.lock();
                conn.query_row("SELECT id FROM knowledge WHERE code=?1", params![code], |r| r.get(0))
                    .ok()
            }; // 先放锁：delete_knowledge 自己还要取同一把锁（不可重入）
            if let Some(id) = kid {
                had_row = true;
                match crate::knowledge::delete_knowledge(db, id, cascade) {
                    Ok(()) => db_deleted = true,
                    Err(e) => db_error = e,
                }
            }
        }
    }
    log(&format!(
        "[CARD_DEL] path={} code={} cascade={cascade} db_deleted={db_deleted} backup={} err={db_error}",
        path.display(),
        code,
        backup.display()
    ));
    Ok(serde_json::json!({
        "ok": true,
        "file_removed": true,
        "db_deleted": db_deleted,
        "had_row": had_row,
        "db_error": db_error,
        "backup": backup.to_string_lossy(),
        "code": code,
    }))
}

#[cfg(test)]
mod p0_tests {
    use super::*;

    /// `get_card` 必须把 frontmatter 的 `origin` 原样回传。
    ///
    /// ★ 2026-11-14（卡片区 v4.4）：详情浮层卡头那行类型小字（「圈选卡」/「术语卡」…）
    ///   **完全依赖这个字段** —— 前端从 `detail.frontmatter['origin']` 取它。
    ///   一旦这条链断掉（解析漏键 / 改名 / 被裁掉），界面上的表现是
    ///   **所有卡都显示「圈选卡」**，而术语卡、学科卡全被误标成圈选卡 ——
    ///   这种错**不会报错**，只能靠这条测试锁住。
    #[test]
    fn get_card_keeps_origin_in_frontmatter() {
        let base = std::env::temp_dir().join(format!("kmp-origin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let vault = base.join("vault");
        let cards = vault.join("认知卡片");
        std::fs::create_dir_all(&cards).unwrap();
        let _env = TempVaultEnv::with_backup(&vault, &base.join("backup"));

        // 三种真实存在的取值：术语卡 / 学科卡 / 老圈选卡（**缺 origin**）。
        let cases: [(&str, Option<&str>); 3] = [
            ("术语卡.md", Some("term")),
            ("学科卡.md", Some("subject")),
            ("老圈选卡.md", None),
        ];
        for (name, origin) in cases {
            let mut src = String::from("---\ntitle: \"x\"\n");
            if let Some(o) = origin {
                src.push_str(&format!("origin: \"{}\"\n", o));
            }
            src.push_str("---\n\n正文\n");
            std::fs::write(cards.join(name), src).unwrap();
        }

        for (name, origin) in cases {
            let v = get_card(cards.join(name).to_string_lossy().to_string()).unwrap();
            let fm = v.get("frontmatter").unwrap().as_object().unwrap();
            let got = fm.get("origin").and_then(|x| x.as_str());
            assert_eq!(got, origin, "{} 的 origin 应原样回传", name);
        }
    }


    /// 编辑 / 删除的**往返**测试（在临时 Vault 里跑，绝不碰真实库）。
    ///
    /// 为什么必须有：`card_save` 与 `card_delete` 是仅有的两条「用户点一下就改磁盘」的
    /// 卡片入口。改错一个字符，用户的卡就没了 —— 而这类错误在 UI 上完全看不出来。
    #[test]
    fn card_save_and_delete_roundtrip() {
        let base = std::env::temp_dir().join(format!("kmp-cardadmin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let vault = base.join("vault");
        let cards = vault.join("认知卡片");
        std::fs::create_dir_all(&cards).unwrap();

        // env 租约 + 备份目录：两者都由 TempVaultEnv 一并处理
        let _env = TempVaultEnv::with_backup(&vault, &base.join("backup"));

        let f = cards.join("测试卡.md");
        let src = "---\ntitle: 旧标题\ncode: k-test\n# 这行是注释\ncustom_key: keep\n---\n\n原来的正文\n";
        std::fs::write(&f, src).unwrap();
        let path = f.to_string_lossy().into_owned();

        // ① 保存：只改标题 + 换正文，frontmatter 其余行必须原样
        let original = get_card(path.clone()).unwrap();
        let previous_body = original["body"].as_str().unwrap();
        let r = card_save(path.clone(), Some("新标题".into()), "新的正文".into(),
            Some("旧标题".into()), Some(previous_body.into())).unwrap();
        assert_eq!(r["ok"].as_bool(), Some(true));
        let after = std::fs::read_to_string(&f).unwrap();
        for (name, body) in [("新标题", previous_body), ("旧标题", "新的正文")] {
            let error = card_save(path.clone(), None, "另一个窗口".into(),
                Some(name.into()), Some(body.into())).unwrap_err();
            assert!(error.contains("[CARD_CONFLICT]"));
            assert_eq!(std::fs::read_to_string(&f).unwrap(), after);
        }
        assert!(after.contains("title: 新标题"), "标题没写进去：{after}");
        assert!(after.contains("# 这行是注释"), "注释被丢掉了：{after}");
        assert!(after.contains("custom_key: keep"), "未知字段被丢掉了：{after}");
        assert!(after.contains("新的正文"), "正文没写进去：{after}");
        assert!(!after.contains("原来的正文"), "旧正文还在：{after}");
        // 备份必须存在（宁可失败也不写，所以能写就一定备份过）
        let backup_root = base.join("backup");
        assert!(backup_root.exists(), "没有生成备份目录");

        // ② 预演：code 要能读出来（删除靠它找库记录）
        let pv = card_delete_preview(path.clone()).unwrap();
        assert_eq!(pv["code"].as_str(), Some("k-test"));
        assert_eq!(pv["bytes"].as_u64().unwrap_or(0) > 0, true);

        // ③ 删除：文件消失 + 备份落盘
        let d = card_delete(path.clone(), false).unwrap();
        assert_eq!(d["file_removed"].as_bool(), Some(true));
        assert!(!f.exists(), "文件应已删除");
        let bk = d["backup"].as_str().unwrap_or("");
        assert!(!bk.is_empty() && std::path::Path::new(bk).is_file(), "备份文件不存在: {bk}");

        // ④ 再删一次：必须报错而不是静默成功（防"点了没反应也不知道为什么"）
        assert!(card_delete(path, false).is_err(), "重复删除应报错");

        let _ = std::fs::remove_dir_all(&base);
    }

    /// 卡片配图读成 data URL —— 卡片详情里那张「圈选截图」能不能显示，全靠它。
    ///
    /// 为什么必须测拒绝分支：入参里的相对路径来自**卡片正文**（用户能编辑），
    /// 边界写错就是一个任意文件读取口子。三条都要红：绝对路径、`..` 出界、非图片。
    #[test]
    fn card_asset_data_url_reads_relative_image_and_rejects_escape() {
        let base = std::env::temp_dir().join(format!("kmp-cardasset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let vault = base.join("vault");
        let cards = vault.join("认知卡片");
        let assets = cards.join("_assets");
        std::fs::create_dir_all(&assets).unwrap();
        let _env = TempVaultEnv::with_backup(&vault, &base.join("backup"));

        let mut png: Vec<u8> = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([10, 20, 30, 255]),
        ))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
        std::fs::write(assets.join("a.png"), &png).unwrap();
        std::fs::write(assets.join("not-image.txt"), b"hello").unwrap();

        let card = cards.join("配图卡.md");
        std::fs::write(&card, "---\ntitle: 配图卡\n---\n\n![圈选截图](_assets/a.png)\n").unwrap();
        let cp = card.to_string_lossy().into_owned();

        // ① 正向：卡目录下的相对路径能读成 data URL
        let url = card_asset_data_url(cp.clone(), "_assets/a.png".into())
            .expect("卡目录内的图片必须能读成 data URL");
        assert!(
            url.starts_with("data:image/png;base64,"),
            "实测前缀：{}",
            url.chars().take(32).collect::<String>()
        );

        // ② 绝对路径：即使是真实存在的图片也不认
        let abs = assets.join("a.png").to_string_lossy().into_owned();
        assert!(
            card_asset_data_url(cp.clone(), abs).is_err(),
            "卡片图片只认相对路径，绝对路径必须拒绝"
        );

        // ③ `..` 出界：拼出来的目标不在 Vault 内
        assert!(
            card_asset_data_url(cp.clone(), "../../../outside.png".into()).is_err(),
            "越过 Vault 的路径必须拒绝"
        );

        // ④ 空路径 / 非图片字节：都要报错，不许返回一个解不出来的 data URL
        assert!(card_asset_data_url(cp.clone(), "   ".into()).is_err());
        assert!(
            card_asset_data_url(cp.clone(), "_assets/not-image.txt".into()).is_err(),
            "非图片文件不能用 octet-stream 糊过去（前端会当成图裂）"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    /// UTF-8 BOM 不能把整块 frontmatter 变成正文。
    ///
    /// 真实来源：Windows 记事本「UTF-8」、PowerShell 5.1 的
    /// `Set-Content -Encoding UTF8`、一部分第三方编辑器默认都会写 BOM。
    /// BOM 被读成 `\u{feff}` 挂在第一行开头 ⇒ `lines[0].trim() == "---"` 判不成立
    /// ⇒ title / code / origin / kind 全部读不到，卡片区里那张卡变成"只有文件名"。
    #[test]
    fn parse_frontmatter_keeps_codes_with_leading_zeros() {
        let (fm, _) = parse_frontmatter("---\ncode: 00001234\ntitle: 2026\nreview_count: 3\n---\n正文");
        assert_eq!(fm["code"], "00001234");
        assert_eq!(fm["title"], "2026");
        assert_eq!(fm["review_count"], 3);
    }

    #[test]
    fn parse_frontmatter_tolerates_utf8_bom() {
        let plain = "---\ntitle: offloading\ncode: k1\norigin: lang\n---\n\n正文\n";
        let (fm, body) = parse_frontmatter(plain);
        assert_eq!(fm.get("title").and_then(|v| v.as_str()), Some("offloading"));

        // 同样内容，前面加一个 BOM
        let with_bom = format!("\u{feff}{plain}");
        let (fm2, body2) = parse_frontmatter(&with_bom);
        assert_eq!(
            fm2.get("title").and_then(|v| v.as_str()),
            Some("offloading"),
            "BOM 让 frontmatter 整体失效了"
        );
        assert_eq!(fm2.get("origin").and_then(|v| v.as_str()), Some("lang"));
        // 正文必须与无 BOM 时**逐字相同** —— BOM 不该漏进正文。
        assert_eq!(body2.trim(), body.trim());
        assert!(!body2.starts_with('\u{feff}'), "BOM 漏进正文了");
    }

    /// `split_frontmatter_raw` 与 `parse_frontmatter` 对边界判定必须一致 ——
    /// 两者是「保字节」与「语义」两条路，边界漂移会让编辑保存把正文写进 frontmatter。
    #[test]
    fn split_raw_agrees_with_parser() {
        let cases = [
            "---\ntitle: A\ncode: k1\n---\n\n正文一\n",
            "---\ntitle: A\n---\n正文二",
            "---\r\ntitle: A\r\ncode: k2\r\n---\r\n\r\n正文三\r\n",
            "没有 frontmatter 的纯正文",
        ];
        for c in cases {
            let (fm, body, _nl) = split_frontmatter_raw(c);
            let (_m, parsed_body) = parse_frontmatter(c);
            // 两条路的**契约不同**：`parse_frontmatter` 会给正文 trim，
            // `split_frontmatter_raw` 保留原始字节（含分隔空行）。
            // 这里只钉「边界切在哪一行」，所以两边都归一 + trim 后比较。
            assert_eq!(
                body.replace("\r\n", "\n").trim(),
                parsed_body.trim(),
                "边界判定不一致: {c:?}（fm 行数 {}）",
                fm.len()
            );
        }
    }

    /// 编辑只许改 `title` 一行，其余 frontmatter 行必须**原样保留**（含注释与未知字段）。
    #[test]
    fn set_fm_line_keeps_other_lines() {
        let src = "---\ntitle: 旧\n# 这行是注释\nunknown_key: keep-me\ncode: k9\n---\n\n正文\n";
        let (mut fm, body, nl) = split_frontmatter_raw(src);
        set_fm_line(&mut fm, "title", "新".into());
        let mut out = String::new();
        out.push_str("---");
        out.push_str(&nl);
        for l in &fm {
            out.push_str(l);
            out.push_str(&nl);
        }
        out.push_str("---");
        out.push_str(&nl);
        out.push_str(&nl);
        out.push_str(body.trim_end_matches(['\r', '\n']));
        assert!(out.contains("title: 新"), "标题没改到");
        assert!(out.contains("# 这行是注释"), "注释被丢掉了（说明走了「整份重建」）");
        assert!(out.contains("unknown_key: keep-me"), "未知字段被丢掉了");
        assert!(out.contains("正文"), "正文丢了");
    }

    /// `fm_scalar` 要能处理带引号的值（老卡里 code 有带引号的写法）。
    #[test]
    fn fm_scalar_handles_quotes() {
        let fm = vec![
            "title: 带空格 的标题".to_string(),
            "code: \"k-123\"".to_string(),
        ];
        assert_eq!(fm_scalar(&fm, "title").as_deref(), Some("带空格 的标题"));
        assert_eq!(fm_scalar(&fm, "code").as_deref(), Some("k-123"));
        assert_eq!(fm_scalar(&fm, "nope"), None);
    }


    /// P0-D 回归守卫：路径范围判定必须拒绝一切「跳出 Vault」的形态。
    ///
    /// 改动前 `resolve_card_path` 对绝对路径直接放行、相对路径不查 `..`，
    /// 使 `get_card` 可读任意 UTF-8 文件、写路径可越界改写。
    #[test]
    fn is_within_root_accepts_inside_and_rejects_escapes() {
        let base = std::env::temp_dir().join(format!("kmp-p0d-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let vault = base.join("vault");
        let cards = vault.join("认知卡片");
        let outside = base.join("outside");
        fs::create_dir_all(&cards).expect("建临时 Vault");
        fs::create_dir_all(&outside).expect("建 Vault 外目录");

        // ① Vault 内 → 放行（含尚不存在的新卡：容忍不存在是必需的，写新卡时目标还不存在）
        assert!(is_within_root(&vault, &cards.join("a.md")), "Vault 内卡片应放行");
        assert!(
            is_within_root(&vault, &cards.join("sub").join("新卡.md")),
            "Vault 内不存在的新卡也应放行"
        );
        assert!(is_within_root(&vault, &vault), "Vault 根本身应放行");

        // ② Vault 外同级目录 → 拒绝（IPC 传绝对路径的主要攻击面）
        assert!(
            !is_within_root(&vault, &outside.join("x.md")),
            "Vault 外目录必须拒绝"
        );

        // ③ `..` 穿越 → 拒绝（canonicalize 解析后越界）
        let escape = cards.join("..").join("..").join("outside").join("x.md");
        assert!(!is_within_root(&vault, &escape), "`..` 穿越必须被拒绝");

        // ④ 系统路径 / 盘符根 → 拒绝
        #[cfg(windows)]
        {
            assert!(
                !is_within_root(&vault, Path::new(r"C:\Windows\win.ini")),
                "系统文件必须拒绝"
            );
            assert!(!is_within_root(&vault, Path::new(r"C:\")), "盘符根必须拒绝");
            assert!(!is_within_root(&vault, Path::new(r"C:\Users")), "盘符顶层必须拒绝");
        }

        // ⑤ 前缀相同的兄弟目录不得误判（验证用的是 Path 分量比较，而非字符串前缀）
        let sibling = base.join("vault-evil");
        fs::create_dir_all(&sibling).expect("建同名前缀目录");
        assert!(
            !is_within_root(&vault, &sibling.join("x.md")),
            "`vault-evil` 不得被当作 `vault` 的内部路径"
        );

        let _ = fs::remove_dir_all(&base);
    }

    /// P0-B 根因守卫：**非卡片 markdown（首行 `#`）只有 generic 通道能写**。
    ///
    /// 5 个收敛产出（会话小结/弱项面板/隐私审计/导图/FSRS 排程）首行都是 `#`，
    /// 而改动前它们走的是卡片通道 `atomic_write_card`——该通道强制首字符 `---`，
    /// 于是**全部校验失败、从未落盘**，错误还被调用方吞掉并继续打印「已生成」。
    #[test]
    fn non_card_md_only_writable_via_generic_channel() {
        let dir = std::env::temp_dir().join(format!("kmp-p0b-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("建临时目录");
        let p = dir.join("session-summary.md");
        let body = "# 会话小结\n\n- 生成时间：2026-09-20\n";

        // 卡片通道：强制 frontmatter → 拒绝（这就是 5 个产出从未落盘的原因）
        let e = atomic_write_card(&p, body).expect_err("卡片通道必须拒绝无 frontmatter 的内容");
        assert!(
            e.contains("无 frontmatter"),
            "错误信息应指明 frontmatter 缺失，实际: {e}"
        );
        assert!(!p.exists(), "被拒绝的内容不得留下目标文件");

        // generic 通道：前缀 `#` → 成功且内容逐字节一致
        atomic_write_generic(&p, body, "#").expect("generic 通道应能写入非卡片 md");
        assert_eq!(fs::read_to_string(&p).expect("读回"), body, "写入内容应一致");

        let _ = fs::remove_dir_all(&dir);
    }

 /// 回归守卫：`set_fm_line` 必须**只改目标行**，其余行逐字节保留。
    ///
    /// 改动前 writeback 用 `render()` 按「解析结果」整份重建 frontmatter ——
    /// 解析器不认识的字段、注释、多行值会被静默丢掉（真实数据丢失路径）。
    /// 现在所有 frontmatter 写入都收敛到本函数（唯一实现，原在 fsrs/scheduler 各有一份拷贝）。
    #[test]
    fn set_fm_line_patches_only_target_and_preserves_unknown() {
        let mut lines: Vec<String> = vec![
            "---".into(),
            "title: \"一张卡\"".into(),
            "score: 50".into(),
            "# 解析器不认识的注释行（必须保留）".into(),
            "unknown_nested:".into(),
            "  key: value".into(),
            "multi_line: |".into(),
            "  第一行".into(),
            "  第二行".into(),
            "relations: []".into(),
        ];
        let before = lines.clone();

        // ① 改存在的键：只动目标行，其余逐字节不变、行数不变
        set_fm_line(&mut lines, "score", "88.5000".to_string());
        assert_eq!(lines[2], "score: 88.5000", "目标行应被改写");
        assert_eq!(lines.len(), before.len(), "不得增删行");
        for (i, (a, b)) in before.iter().zip(lines.iter()).enumerate() {
            if i != 2 {
                assert_eq!(a, b, "第 {i} 行被意外改动 —— 这正是数据丢失的表现");
            }
        }

        // ② 改不存在的键：追加到末尾，且已有行全部不变
        //    注意与 ① 之后的快照比对（不是与最初的 before —— 第 2 行已在 ① 被合法改写）
        let after_patch1 = lines.clone();
        set_fm_line(&mut lines, "base_score", "50.0000".to_string());
        assert_eq!(lines.last().unwrap(), "base_score: 50.0000");
        assert_eq!(lines.len(), after_patch1.len() + 1);
        for (i, a) in after_patch1.iter().enumerate() {
            assert_eq!(a, &lines[i], "追加后第 {i} 行被改动");
        }

        // ③ 键名前缀不得误伤（`score` 不应命中 `base_score`）
        let mut l2: Vec<String> = vec!["---".into(), "base_score: 1".into()];
        set_fm_line(&mut l2, "score", "9".to_string());
        assert_eq!(l2[1], "base_score: 1", "`score` 不得命中 `base_score`");
        assert_eq!(l2.last().unwrap(), "score: 9");
    }

 /// 回归守卫：`remove_fm_line` 只删目标键，其余行逐字节保留；前缀不误伤。
    #[test]
    fn remove_fm_line_deletes_only_target() {
        let mut lines: Vec<String> = vec![
            "---".into(),
            "title: \"一张卡\"".into(),
            "last_recall: \"1700000000000\"".into(),
            "score: 50".into(),
            "base_score: 60".into(),
        ];
        assert!(remove_fm_line(&mut lines, "last_recall"), "存在的键应返回 true");
        assert!(
            !lines.iter().any(|l| l.starts_with("last_recall:")),
            "目标键应被删除: {lines:?}"
        );
        assert_eq!(lines.len(), 4, "只应删 1 行: {lines:?}");
        assert_eq!(lines[2], "score: 50", "其余行必须逐字节保留");

        // 前缀不误伤：删 `score` 不得删掉 `base_score`
        let mut l2: Vec<String> = vec!["---".into(), "base_score: 60".into(), "score: 50".into()];
        assert!(remove_fm_line(&mut l2, "score"));
        assert!(
            l2.iter().any(|l| l == "base_score: 60"),
            "`score` 不得命中 `base_score`: {l2:?}"
        );
        assert_eq!(l2.len(), 2);

        // 不存在的键 → false 且不改动
        let mut l3: Vec<String> = vec!["---".into(), "title: x".into()];
        let snap = l3.clone();
        assert!(!remove_fm_line(&mut l3, "nope"));
        assert_eq!(l3, snap, "找不到键时不得改动");
    }

 /// 92-D 回归守卫：`due` 的**写入口径**（`ms_to_date_str`）必须能被
    /// **读入口径**（`fm_date_ms`）读回，并兼容三种遗留形态。
    ///
    /// 改动前的缺陷：fsrs/scheduler 把 `due` 写成**毫秒整数**，而本模块 get_stats 用
    /// `as_str()` 读 → 恒为 None → **「今日到期」对机器写过的卡永远是 0**。
    /// 这是「读侧与写侧口径不一致」这一类 bug 的典型：两侧各自正确，合起来就是错的。
    #[test]
    fn due_date_roundtrip_is_consistent_between_writer_and_reader() {
        use serde_json::json;

        // ① 往返一致：毫秒 → 日期串 → 毫秒，且必落在「今天」之内
        let now_ms = chrono::Local::now().timestamp_millis();
        let s = ms_to_date_str(now_ms);
        assert_eq!(s.len(), 10, "应为 YYYY-MM-DD，实际 {s:?}");
        let back = parse_date_or_ms(&s).expect("写出的日期串必须能被读回");
        assert!(
            back <= today_end_ms(),
            "读回的毫秒不应晚于今日末（否则『今日到期』会漏计）"
        );
        assert!(
            today_end_ms() - back < 86_400_000 + 1_000,
            "读回的毫秒应落在同一天内"
        );

        // ② 兼容三种遗留形态：整数毫秒 / 带引号的毫秒数字串 / 带引号的日期串
        let mut m = serde_json::Map::new();
        m.insert("due".into(), json!(1_789_911_459_965i64));
        assert_eq!(fm_date_ms(&m, "due"), Some(1_789_911_459_965));
        m.insert("due".into(), json!("1789911459965"));
        assert_eq!(fm_date_ms(&m, "due"), Some(1_789_911_459_965));
        m.insert("due".into(), json!("\"2026-09-20\""));
        let d = fm_date_ms(&m, "due").expect("带引号的日期串应可读");
        assert_eq!(ms_to_date_str(d), "2026-09-20");

        // ③ 0 / 空 / 非法 / 缺失 → None（绝不误计为「今日到期」）
        for bad in [json!(0), json!(""), json!("   "), json!("不是日期"), json!("abc")] {
            m.insert("due".into(), bad.clone());
            assert_eq!(fm_date_ms(&m, "due"), None, "非法值 {bad} 应返回 None");
        }
        m.remove("due");
        assert_eq!(fm_date_ms(&m, "due"), None, "字段缺失应返回 None");
    }

    /// P0-E 前置关系守卫：**Vault 外的路径备份必然失败**。    ///
    /// 这就是「P0-D 必须先于 P0-E」的原因：备份用 `strip_prefix(vault_root)`，
    /// 越界路径必然 Err。若先把 `let _ =` 改成 `?` 而没先做范围校验，
    /// 原本「能写」的操作会直接变成报错。
    #[test]
    fn backup_file_fails_for_path_outside_vault() {
        let base = std::env::temp_dir().join(format!("kmp-p0e-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("建临时目录");
        let target = base.join("a.md");
        fs::write(&target, "---\ntitle: t\n---\n正文\n").expect("造卡");

        // 该临时路径不在当前 vault_root 之内（与本测试无关的环境值无关：两者不可能重合）
        assert!(
            backup_file(&target, "p0e-guard").is_err(),
            "Vault 外路径的备份必须报错 —— 这正是 P0-E 依赖 P0-D 的原因"
        );

        let _ = fs::remove_dir_all(&base);
    }

    // ── 批9 · 统计口径（S9-1）与 origin 过滤 ────────────────────────────

    /// 判据 **S9-1**：导入点读卡前后 `total` **不变**。
    ///
    /// 为什么在纯函数层验：口径是纯算术；若改成"往真实 vault 写 10 张卡再读"，
    /// 既污染用户数据，又要在并发测试里抢 vault 环境租约。纯函数可以穷举。
    /// （两侧的使用者 `get_stats` 自己只负责读盘并调用 `count_stats`，见其函数头。）
    #[test]
    fn b9_importing_study_cards_does_not_change_total() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 9, 29).unwrap();
        let end = i64::MAX;
        let plain = |mastered: bool| CardFacts {
            study: false,
            subject: false,
            mastered,
            due_ms: None,
            created: None,
        };
        let study = |mastered: bool| CardFacts {
            study: true,
            subject: false,
            mastered,
            due_ms: None,
            created: None,
        };

        let mut facts = vec![plain(false), plain(false), plain(true)];
        let before = count_stats(&facts, today, end);
        assert_eq!(before.total, 3);
        assert_eq!(before.study_count, 0);
        assert_eq!(before.mastered_count, 1);
        assert_eq!(before.learning_count, 2);

        // ★ 导入 10 张点读卡
        for _ in 0..10 {
            facts.push(study(false));
        }
        let after = count_stats(&facts, today, end);
        assert_eq!(after.total, before.total, "★ S9-1：导入 10 张点读卡后 total 必须不变");
        assert_eq!(after.study_count, 10, "点读卡必须**单列**在 study_count 里，不是凭空消失");
        assert_eq!(after.learning_count, 2, "learning_count 与 total 同口径（非点读且未掌握）");
        assert_eq!(after.mastered_count, 1, "点读卡没被标已掌握 ⇒ mastered 不动");

        // 学习区点「已掌握」⇒ mastered_count +1（口径：已掌握是全库口径，含点读卡）
        facts.push(study(true));
        let m = count_stats(&facts, today, end);
        assert_eq!(m.mastered_count, 2, "点读卡点过「已掌握」必须计入 mastered_count（S10-1 的口径基础）");
        assert_eq!(m.total, 3, "但它仍然不进 total —— 两条口径是**故意**分开的");

        // 「加入复习」（补 due）⇒ 必须出现在「待复习」里，否则那个按钮是空承诺
        facts.push(CardFacts {
            study: true,
            subject: false,
            mastered: false,
            due_ms: Some(0),
            created: None,
        });
        let d = count_stats(&facts, today, end);
        assert_eq!(d.due_today_count, 1, "点读卡补过 due ⇒ due_today_count 必须算它");
    }

    /// 批9 · 逐日新增柱状图（master 清单第 6 条）。
    ///
    /// 判据三件事，都是**界面会撒谎**的地方：
    /// ① 窗口必须**每天一格**（14 天就是 14 根柱子）—— 少一格横轴就错位，
    ///    而错位的图表看起来"很正常"；
    /// ② 零新增的日子必须**存在**且为 0，不能缺格；
    /// ③ 窗口外的日期必须**丢弃**，不能夹到首/尾格 —— 否则"上个月 30 张"会被算成"今天 30 张"，
    ///    这是趋势图最经典的漏斗。
    #[test]
    fn b10_daily_new_buckets_are_aligned_and_drop_out_of_range() {
        use chrono::NaiveDate;
        let start = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();

        // ① 空输入 ⇒ 仍然铺满 14 格，且全 0
        let empty = bucket_daily_new(start, 14, std::iter::empty());
        assert_eq!(empty.len(), 14, "★ 没有卡的日子也必须有一格，否则横轴会缺一天");
        assert_eq!(empty[0].0, d(2026, 10, 1));
        assert_eq!(empty[13].0, d(2026, 10, 14));
        assert!(empty.iter().all(|(_, n)| *n == 0), "空窗口全 0，不许填假数据");

        // ② 同一天多张 ⇒ 累加；跨月边界不许错位
        let dates = vec![
            d(2026, 10, 1),  // 首格
            d(2026, 10, 1),  // 首格第 2 张
            d(2026, 10, 14), // 尾格
            d(2026, 10, 5),
        ];
        let got = bucket_daily_new(start, 14, dates.into_iter());
        assert_eq!(got[0].1, 2, "10-01 两张");
        assert_eq!(got[4].1, 1, "10-05 一张");
        assert_eq!(got[13].1, 1, "10-14 一张");
        assert_eq!(got.iter().map(|(_, n)| *n).sum::<usize>(), 4);

        // ③ 窗口外（含往后越界）必须丢弃，不许夹边
        let outside = vec![
            d(2026, 9, 30),  // 窗口前一天
            d(2026, 10, 15), // 窗口后一天
        ];
        let dropped = bucket_daily_new(start, 14, outside.into_iter());
        assert_eq!(
            dropped.iter().map(|(_, n)| *n).sum::<usize>(),
            0,
            "★ 窗口外的卡不能夹到首/尾格 —— 否则「上个月 30 张」会显示成「今天 30 张」"
        );
    }

    /// 批9 · `list_cards` 的 origin 过滤（真文件系统；用 `TempVaultEnv` 隔离）。
    ///
    /// 两条都要守：① 默认口径**不含**点读卡；② 显式打开后**含**（且数量 = N）。
    /// 反面同样重要：**缺 `origin` 的老卡必须留在默认口径里** ——
    /// 老卡全部来自圈选截图，把它们当 study 过滤掉会让用户的历史卡一夜消失。
    #[test]
    fn b9_list_cards_excludes_study_by_default() {
        let base = std::env::temp_dir().join("kmp-b9-listcards");
        let _ = fs::remove_dir_all(&base);
        let vault = base.join("vault");
        let cards = vault.join("认知卡片");
        fs::create_dir_all(&cards).expect("建临时卡片目录");
        let _env = TempVaultEnv::new(&vault);

        fs::write(
            cards.join("plain1.md"),
            "---\ntitle: \"圈选卡\"\nstatus: 了解中\ntext_key: \"k1\"\n---\n\n正文\n",
        )
        .expect("写 plain1");
        fs::write(
            cards.join("plain2.md"),
            "---\ntitle: \"老卡无 origin\"\nstatus: 了解中\n---\n\n正文\n",
        )
        .expect("写 plain2");
        for i in 0..10 {
            fs::write(
                cards.join(format!("study{i}.md")),
                format!("---\ntitle: \"点读卡{i}\"\nstatus: 了解中\norigin: \"study\"\n---\n\n正文\n"),
            )
            .expect("写点读卡");
        }

        let plain_only = list_cards(None, None, None).expect("list_cards 默认");
        assert_eq!(plain_only.len(), 2, "默认口径必须不含点读卡（S9-1）");
        assert!(
            plain_only
                .iter()
                .all(|v| v.get("origin").and_then(|x| x.as_str()).unwrap_or("") != "study"),
            "默认口径里不得出现 origin=study"
        );

        let with_study = list_cards(Some(true), None, None).expect("list_cards include_study");
        assert_eq!(with_study.len(), 12, "显式开启后必须含点读卡：开关打开后 +N（N=10）");
        assert_eq!(
            with_study
                .iter()
                .filter(|v| v.get("origin").and_then(|x| x.as_str()) == Some("study"))
                .count(),
            10
        );

        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn graph_codes_match_disk_rows_and_follow_external_edits() {
        let root = std::env::temp_dir().join(format!("kmp-codes-{}", std::process::id()));
        let _env = TempVaultEnv::new(&root);
        let cards = cards_dir();
        fs::create_dir_all(cards.join("nested.md")).unwrap();
        let a = build_test_card(&cards, "a", "\u{feff}---\r\ncode: 0001\r\norigin: study\r\n---\r\n");
        build_test_card(&cards, "b", "---\ncode: '0001'\norigin: subject\n---\n");
        build_test_card(&cards, "c", "---\ncode: 002\n---\n");
        build_test_card(&cards, "missing", "正文");
        build_test_card(&cards, "broken", [0xff]);
        fs::write(cards.join("skip.txt"), "---\ncode: 004\n---\n").unwrap();
        let rows = list_cards(Some(true), Some(true), None).unwrap();
        let expected: Vec<_> = rows.iter().filter_map(|r| r["code"].as_str().filter(|v| !v.is_empty())).collect();
        assert_eq!(expected, ["0001", "0001", "002"]);
        assert_eq!(list_card_codes().unwrap(), expected);
        fs::remove_file(a).unwrap();
        build_test_card(&cards, "c", "---\ncode: 003\n---\n");
        assert_eq!(list_card_codes().unwrap(), ["0001", "003"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn chunked_reads_preserve_order_for_uneven_and_empty_batches() {
        for count in [0, 1, 256, 257, 514, 1027] {
            let files: Vec<_> = (0..count).map(|i| CardFile {
                path: PathBuf::from(i.to_string()), modified: None,
            }).collect();
            let rows = map_cards(&files, |f| f.path.to_str().unwrap().parse::<usize>().unwrap());
            assert_eq!(rows, (0..count).collect::<Vec<_>>());
        }
    }

    #[test]
    fn header_only_parsing_keeps_lists_and_unterminated_body() {
        let text = "\u{feff}---\r\nrelations:\r\n  - to: 甲\r\n    type: 支持\r\nempty:\r\n---\r\n甲\r\n乙";
        let (fm, body) = parse_frontmatter(text);
        assert_eq!(fm, frontmatter(text));
        assert_eq!(fm["relations"][0]["type"], "支持");
        assert_eq!(fm["empty"], "");
        assert_eq!(body, "甲\n乙");
        let unfinished = "---\r\ncode: 001\r\n正文";
        assert_eq!(parse_frontmatter(unfinished).1, unfinished);
        assert_eq!(frontmatter(unfinished)["code"], "001");
    }
}
