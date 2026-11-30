//! KMP 学习区 · **回收站**（2026-11-13 · 指令一百一十一 · 第 1 批 A）
//!
//! ── 为什么现在要做（推翻了 2026-11-11 的决定）────────────────────────────
//! `study_doc_delete` 原来直接 `std::fs::remove_file`，注释写着「不进回收站
//! （2026-11-11 用户拍板）…… 桌面端已经有自己的删除流程」。那时是对的：
//! 学习区只是"放几本书看看"。现在学习区要接住用户自己导入的文档 + 手写批注，
//! 一次误触删掉的就是**不可再生的东西**（批注侧车文件跟着文档键走，删了就没）。
//! master 在 2026-11-13 明确要求「第一层全做且尽可能完善」⇒ 这一版改写这个决定：
//! **删除 = 移进回收站**，能不能真删由用户在设置页决定。
//!
//! ── 为什么自己维护一本文档登记簿，不用系统回收站 ────────────────────────
//! ① 系统回收站里看到的是文件名，看不出"这本书读到哪、在哪个分组"——
//!    恢复回来书是回来了，位置和分组没了，等于"恢复了一半"。
//! ② 各平台调系统回收站要走一堆平台代码（Windows SHFileOperation、
//!    macOS FSMoveObjectToTrashSync、Linux 看桌面环境），还要处理权限失败。
//! ③ 本项目的数据都在 `%LOCALAPPDATA%\kmp\` 下一套自洽目录里
//!    （`study-shelf.json` / `study-annot` / `study-pages` / `study-ocr`），
//!    回收站放同一层最直观，用户想手动翻也能翻到。
//!
//! ── 目录布局 ────────────────────────────────────────────────────────────
//! ```text
//! <root>/                     默认 app_data/study-trash
//!   trash.json                登记簿（唯一真相）
//!   files/<id>__<原文件名>     真正的文件体
//! ```
//! root 默认 `app_data/study-trash`，自检/单测用 `KMP_STUDY_TRASH_ROOT` 覆盖
//! （与 `pages_cache` 的 `KMP_STUDY_PAGES_ROOT`、`annot` 的 `KMP_STUDY_ANNOT_ROOT`
//! 同一手法 —— 测试改进程级环境变量，必须串行，见文件末尾 `ENV_LOCK`）。
//!
//! ── 三条不许越的线 ───────────────────────────────────────────────────────
//! ① **永不自动清理**（master 2026-11-13 拍板）。超过 1 GB 只在界面上提醒，
//!    不弹窗、不删东西。所以本模块**没有** `purge_older_than` 这类函数 ——
//!    不写，就不会有人在别处顺手调它。
//! ② **恢复不许覆盖同名文件**。撞名就改名「原名 (恢复的)」，并如实返回
//!    `renamed: true` 让界面告诉用户。
//! ③ 登记簿坏掉 ⇒ 当作空回收站，并把坏文件改名留证（沿用 `shelf.rs`
//!    `quarantine_bad` 的手法）。**绝不在读不出来的时候用空内容覆盖**。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 回收站登记簿的 schema。改结构时据此迁移（沿用 `shelf.rs` 的做法）。
pub const SCHEMA: u32 = 1;

/// 回收站根目录。自检隔离用 `KMP_STUDY_TRASH_ROOT` 覆盖。
pub fn root() -> PathBuf {
    match std::env::var_os("KMP_STUDY_TRASH_ROOT") {
        Some(v) => PathBuf::from(v),
        None => crate::kmp_dirs::app_data_dir().join("study-trash"),
    }
}

/// 文件体目录。
fn files_dir() -> PathBuf {
    root().join("files")
}

/// 登记簿路径。
fn registry_path() -> PathBuf {
    root().join("trash.json")
}

/// 一条回收站记录。**这份结构同时是前端契约**（`study_trash_list` 原样发出），
/// 字段一律 camelCase，前端类型见 `app/study/trash-store.ts` 的 `TrashEntry`。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TrashEntry {
    /// 记录 id：`t<毫秒>-<序号>`。同时是文件体名的前缀。
    pub id: String,
    /// 原文件名（不含目录）。
    pub name: String,
    /// 原完整路径。恢复时优先放回**原目录**；原目录不可用则退 `user_docs_dir()`。
    pub original_path: String,
    /// 文件字节数（删除那一刻量到的）。
    pub bytes: u64,
    /// 删除时间（unix 毫秒）。
    pub deleted_at: i64,
    /// 文件体在 `files/` 下的名字。
    pub file_name: String,
    /// 删除前的书架快照 —— 恢复时原样还回去，这才是"完整恢复"。
    pub doc_key: String,
    /// 导入时间（unix 毫秒）。**必须一起存**：恢复时若用"现在"当导入时间，
    /// 书架按导入时间排序就把这本书排到最前面了，等于悄悄改了用户的排序。
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub read_pages: u32,
    #[serde(default)]
    pub last_read_page: u32,
    #[serde(default)]
    pub last_read_at: i64,
    /// L2 位置记忆（2026-11-13 起）。删除时一起存，恢复时一起还 ——
    /// 否则"删了再恢复"会把读到的页内位置、缩放、笔迹工具全丢掉。
    #[serde(default)]
    pub read_offset: f64,
    #[serde(default)]
    pub read_anchor: String,
    #[serde(default)]
    pub read_zoom: f64,
    #[serde(default)]
    pub read_tool: String,
    #[serde(default)]
    pub read_ink_color: String,
    /// 标签（2026-11-14 批 5-B）。删除时一起存、恢复时一起还 ——
    /// 否则删了再恢复，用户辛苦打的「期末」「错题」全没了。
    #[serde(default)]
    pub tags: Vec<String>,
    /// 自定义封面那张图在 `media` 目录里的路径（2026-11-17）。删除时一起存、恢复时一起还。
    ///
    /// ⚠ 这张图**不跟着文档一起进回收站**：`media` 里的图按内容哈希命名，
    /// 可能同时被别的书的正文插图用着 —— 删文档时把它搬走，会顺手打断别人。
    /// 所以这里只记路径：恢复时若那张图还在，封面就回来；不在就当没设过
    /// （`normalize()` 会把它清空，退回「自动生成」）。
    #[serde(default)]
    pub cover_file: String,
}

/// 登记簿落盘形状。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TrashData {
    pub schema: u32,
    /// 按删除时间**倒序**维护（最近删的在最前），界面直接照这个顺序画。
    pub entries: Vec<TrashEntry>,
}

/// 一次删除的书架快照（由 `study_doc_delete` 从 `shelf.rs` 拿来）。
#[derive(Debug, Clone, Default)]
pub struct ShelfSnapshot {
    pub doc_key: String,
    /// 导入时间（unix 毫秒）。`0` = 这本书本来就没有书架记录。
    pub created_at: i64,
    pub group_id: Option<String>,
    pub read_pages: u32,
    pub last_read_page: u32,
    pub last_read_at: i64,
    /// L2 位置记忆。删除时一起存，恢复时一起还。
    pub read_offset: f64,
    pub read_anchor: String,
    pub read_zoom: f64,
    pub read_tool: String,
    pub read_ink_color: String,
    /// 标签。删除时一起存、恢复时一起还。
    pub tags: Vec<String>,
    /// 自定义封面路径（2026-11-17）。与 `tags` 同理：删除时存、恢复时还。
    pub cover_file: String,
}

/// 恢复的结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreOutcome {
    /// 恢复到了哪个路径（撞名则是改名后的路径）。
    pub path: String,
    /// 是否因为撞名而改了名。
    pub renamed: bool,
    /// 书架记录有没有跟着还回去（`false` = 这本书本来就没什么可还的）。
    pub shelf_restored: bool,
}

/// 清空的结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmptyOutcome {
    pub count: u32,
    pub freed_bytes: u64,
}

// ─────────────────────────────────────────────────────────────
// 读写
// ─────────────────────────────────────────────────────────────

/// 读整本登记簿。文件不存在/读不出来/解析失败 ⇒ **空回收站**（不报错）。
///
/// 为什么坏了不报错：回收站是"防手滑"，它自己挂了不该让设置页打不开。
/// 但也不许静默装作没事 —— 坏文件改名留证（`quarantine_bad`）。
pub fn load() -> TrashData {
    let p = registry_path();
    let Ok(raw) = std::fs::read_to_string(&p) else {
        return TrashData::default();
    };
    if raw.trim().is_empty() {
        return TrashData::default();
    }
    match serde_json::from_str::<TrashData>(&raw) {
        Ok(mut d) => {
            // 版本比本程序新 ⇒ 不猜结构（猜的后果是把用户还没见过的记录截断）
            if d.schema > SCHEMA {
                quarantine_bad(&p, &format!("schema {} > {SCHEMA}", d.schema));
                return TrashData::default();
            }
            d.normalize();
            d
        }
        Err(e) => {
            quarantine_bad(&p, &e.to_string());
            TrashData::default()
        }
    }
}

/// 把坏文件改名留证（同一秒多次只留第一份）。
fn quarantine_bad(path: &Path, why: &str) {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let bak = path.with_extension(format!("json.bad-{stamp}"));
    if bak.exists() {
        return;
    }
    let _ = std::fs::rename(path, &bak);
    crate::log(&format!(
        "[trash] trash.json 读不出来（{why}）⇒ 按空回收站处理，原文件已改名到 {}",
        bak.display()
    ));
}

/// 写整本登记簿。**原子写**（先写 `.tmp` 再 rename）。
fn save(data: &TrashData) -> Result<(), String> {
    let mut data = data.clone();
    data.normalize();
    let p = registry_path();
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建目录失败：{e}"))?;
    }
    let json = serde_json::to_string_pretty(&data).map_err(|e| format!("序列化失败：{e}"))?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, json.as_bytes()).map_err(|e| format!("写临时文件失败：{e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("替换回收站登记簿失败：{e}")
    })
}

/// 读 → 改 → 写。所有写操作都走这里，避免两处各读一次互相覆盖。
fn update<T>(f: impl FnOnce(&mut TrashData) -> Result<T, String>) -> Result<T, String> {
    let _g = trash_lock();
    let mut d = load();
    let out = f(&mut d)?;
    d.normalize();
    save(&d)?;
    Ok(out)
}

/// 进程内互斥（对齐 `shelf.rs` 的 `shelf_lock()`）。
fn trash_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    L.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

impl TrashData {
    /// 收口：补 schema、按删除时间倒序、丢掉没有 id 的记录。
    pub fn normalize(&mut self) {
        self.schema = SCHEMA;
        self.entries.retain(|e| !e.id.trim().is_empty() && !e.file_name.trim().is_empty());
        // ── R-TRASH（2026-11-24 第 2 轮评审）──────────────────────────────
        // 写入侧有 `safe_component()` 清洗，但**读回侧原先不再校验**：
        // `load()` 反序列化后，`restore` / `remove` / `empty` 都直接
        // `files_dir().join(&entry.file_name)`。登记簿一旦被手改（或早期版本写入过脏值），
        // 含 `..\` 或分隔符的 `file_name` 会让 `remove_file` 越出回收站目录。
        //
        // 这里统一收口：`normalize()` 是 `load()` 的必经之路，改这一处
        // 就把 restore / remove / empty 三条路径全盖住了。非法条目**丢弃并留日志**，
        // 不静默 —— 用户至少能在日志里看到"回收站少了东西、因为登记簿脏了"。
        let before = self.entries.len();
        let bad: Vec<(String, String)> = self
            .entries
            .iter()
            .filter(|e| !is_safe_registry_entry(&e.file_name, &e.original_path))
            .map(|e| (e.id.clone(), e.file_name.clone()))
            .collect();
        self.entries.retain(|e| is_safe_registry_entry(&e.file_name, &e.original_path));
        for (id, name) in &bad {
            crate::log(&format!(
                "[trash] 丢弃非法登记条目 id={id} file_name={name:?}（含分隔符 / `..` / 绝对文件名，见 R-TRASH）"
            ));
        }
        if self.entries.len() != before {
            crate::log(&format!(
                "[trash] 登记簿清洗：{} → {} 条（坏条目已丢弃，未删任何磁盘文件）",
                before,
                self.entries.len()
            ));
        }
        // 最近的排最前。`sort_by` 是稳定排序，同一毫秒删的两本保持调用顺序。
        self.entries.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
        // 同一个 id 只留第一条（手改过的 json 可能重复）
        let mut seen: Vec<String> = Vec::new();
        self.entries.retain(|e| {
            if seen.contains(&e.id) {
                return false;
            }
            seen.push(e.id.clone());
            true
        });
    }
}

/// 当前时刻（unix 毫秒）。
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 回收站登记簿里的一条记录是否**可以安全地拿去拼路径**（R-TRASH）。
///
/// `file_name` 必须是**单段文件名**：它会被 `files_dir().join()` 拼成删除/恢复的目标，
/// 含 `..`、分隔符或盘符就能跳出回收站目录。
/// `original_path` 本来就该是绝对路径，所以只禁 `..` 与裸驱动器相对形式。
fn is_safe_registry_entry(file_name: &str, original_path: &str) -> bool {
    let name = file_name.trim();
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    if name.contains('/') || name.contains('\\') || name.contains(':') {
        return false;
    }
    if name.chars().any(char::is_control) {
        return false;
    }
    // original_path 允许绝对路径，但任何 `..` 组件都视为脏值（正常写入不会产生）。
    !std::path::Path::new(original_path.trim())
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
}

/// 把文件名里会干扰文件系统的字符换掉（回收站的文件体名）。
///
/// ⚠ 只处理**文件名**，绝不碰目录：进来的 `name` 已经被 `file_name()` 取过，
///   这里再兜一道纯粹是防"文件名里带 `\` 这种理论上不该出现的东西"。
fn safe_component(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let t = cleaned.trim();
    if t.is_empty() {
        "未命名".into()
    } else {
        t.to_string()
    }
}

/// 给一个新记录分配 id（`t<毫秒>-<序号>`，序号跳过已在用的）。
fn next_id(d: &TrashData) -> String {
    let ms = now_ms();
    for n in 1..=9999u32 {
        let id = format!("t{ms}-{n}");
        if !d.entries.iter().any(|e| e.id == id) {
            return id;
        }
    }
    format!("t{ms}-x{}", d.entries.len() + 1)
}

// ─────────────────────────────────────────────────────────────
// 移动（删除 = 移进回收站）
// ─────────────────────────────────────────────────────────────

/// 把一份文件移进回收站，并登记。
///
/// `snapshot` 是删除那一刻的书架快照（分组 + 阅读位置），恢复时原样还回去。
///
/// ── 跨盘怎么办 ──────────────────────────────────────────────────────────
/// 先试 `std::fs::rename`（同盘是原子改名，最快、最安全）。
/// 失败通常是**跨盘**（Windows `ERROR_NOT_SAME_DEVICE`、Unix `EXDEV`）——
/// 这时退「复制 + 校验大小 + 删原件」。
/// ⚠ 校验大小这一步不许省：复制失败（磁盘满/权限）时若先删了原件，
///   用户的东西就真没了 —— 而这正是回收站要防的事。
pub fn move_to_trash(path: &Path, snapshot: ShelfSnapshot) -> Result<TrashEntry, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("读不到文件：{e}"))?;
    if !meta.is_file() {
        return Err(format!("不是文件：{}", path.display()));
    }
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("取不到文件名：{}", path.display()))?;

    std::fs::create_dir_all(files_dir()).map_err(|e| format!("建回收站目录失败：{e}"))?;

    // id 与文件体名要在锁内定，避免并发删除撞 id
    let (id, body) = {
        let _g = trash_lock();
        let d = load();
        let id = next_id(&d);
        let body = format!("{id}__{}", safe_component(&name));
        (id, body)
    };
    let body_path = files_dir().join(&body);

    // ① 同盘：原子改名
    if std::fs::rename(path, &body_path).is_err() {
        // ② 跨盘兜底：复制 → 校验 → 删原件
        std::fs::copy(path, &body_path).map_err(|e| format!("移入回收站失败（复制失败）：{e}"))?;
        let copied = std::fs::metadata(&body_path).map_err(|e| format!("校验失败：{e}"))?;
        if copied.len() != meta.len() {
            // 复制出来的大小不对 ⇒ 立刻清掉半份，**原件一个字节都不动**
            let _ = std::fs::remove_file(&body_path);
            return Err(format!(
                "移入回收站失败（复制后大小不符：{} vs {}），原文件未动",
                copied.len(),
                meta.len()
            ));
        }
        std::fs::remove_file(path).map_err(|e| format!("原件删除失败（副本已在回收站）：{e}"))?;
    }

    let entry = TrashEntry {
        id,
        name,
        original_path: path.to_string_lossy().to_string(),
        bytes: meta.len(),
        deleted_at: now_ms(),
        file_name: body,
        doc_key: snapshot.doc_key,
        // 没记录过导入时间（本来就是新书）⇒ 用删除这一刻兜底，别留 0
        created_at: if snapshot.created_at > 0 {
            snapshot.created_at
        } else {
            now_ms()
        },
        group_id: snapshot.group_id,
        read_pages: snapshot.read_pages,
        last_read_page: snapshot.last_read_page,
        last_read_at: snapshot.last_read_at,
        read_offset: snapshot.read_offset,
        read_anchor: snapshot.read_anchor,
        read_zoom: snapshot.read_zoom,
        read_tool: snapshot.read_tool,
        read_ink_color: snapshot.read_ink_color,
        tags: snapshot.tags,
        cover_file: snapshot.cover_file,
    };

    // 登记失败 ⇒ 把文件搬回去，绝不留"文件在回收站里但没人认识它"的状态
    let to_save = entry.clone();
    if let Err(e) = update(|d| {
        d.entries.push(to_save.clone());
        Ok(())
    }) {
        let _ = std::fs::rename(&body_path, path);
        return Err(format!("登记回收站失败（文件已退回原位）：{e}"));
    }

    crate::log(&format!(
        "[trash] 收入回收站 name={} bytes={} id={}",
        entry.name, entry.bytes, entry.id
    ));
    Ok(entry)
}

// ─────────────────────────────────────────────────────────────
// 查询
// ─────────────────────────────────────────────────────────────

/// 列出全部记录（最近的在前）。
///
/// 顺手清掉"登记簿里有、文件体已经不在"的僵记录 —— 那种记录点了恢复只会报错。
/// ⚠ 清理只针对**文件已不存在**的情况，绝不因为"太旧/太大"删任何东西。
pub fn list() -> Vec<TrashEntry> {
    let mut d = load();
    let before = d.entries.len();
    d.entries.retain(|e| files_dir().join(&e.file_name).is_file());
    if d.entries.len() != before {
        crate::log(&format!(
            "[trash] 登记簿里有 {} 条记录对应的文件已不存在，已清理",
            before - d.entries.len()
        ));
        let _ = save(&d);
    }
    d.entries
}

/// 回收站占多少字节（登记簿累加，不扫盘 —— 这是设置页要显示的提醒依据）。
pub fn size_bytes() -> u64 {
    load().entries.iter().map(|e| e.bytes).sum()
}

/// 有没有这条记录。
pub fn find(id: &str) -> Option<TrashEntry> {
    load().entries.into_iter().find(|e| e.id == id)
}

// ─────────────────────────────────────────────────────────────
// 恢复 / 彻底删除
// ─────────────────────────────────────────────────────────────

/// 撞名时造一个不冲突的路（`a.pdf` → `a (恢复的).pdf` → `a (恢复的2).pdf` …）。
fn non_conflicting(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    // 拆出主名与扩展名（`a.tar.gz` 的扩展名按最后一段算 —— 与资源管理器一致）
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| name.to_string());
    let ext = path
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    for n in 1..=999u32 {
        let cand = if n == 1 {
            dir.join(format!("{stem} (恢复的){ext}"))
        } else {
            dir.join(format!("{stem} (恢复的{n}){ext}"))
        };
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(format!("{stem} (恢复的{}){ext}", now_ms()))
}

/// 恢复一条记录到原位置（原目录不可用则退 `user_docs_dir()`）。
///
/// **不覆盖同名文件**：撞名就改名，并在结果里如实说 `renamed: true`。
pub fn restore(id: &str) -> Result<RestoreOutcome, String> {
    let d = load();
    let entry = d
        .entries
        .iter()
        .find(|e| e.id == id)
        .cloned()
        .ok_or_else(|| format!("回收站里没有这条记录：{id}"))?;
    let src = files_dir().join(&entry.file_name);
    if !src.is_file() {
        return Err(format!("回收站里的文件已不存在：{}", entry.name));
    }

    // ① 优先放回原目录（用户可能是在子目录里删的、或者自己搬过）
    let orig = PathBuf::from(&entry.original_path);
    let want_dir = orig
        .parent()
        .filter(|p| p.is_dir())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(crate::study::user_docs_dir);
    std::fs::create_dir_all(&want_dir).map_err(|e| format!("建目录失败：{e}"))?;

    let target = non_conflicting(&want_dir, &entry.name);
    let renamed = target.file_name().map(|s| s.to_string_lossy().to_string())
        != Some(entry.name.clone());

    if std::fs::rename(&src, &target).is_err() {
        // 跨盘兜底（同 `move_to_trash`）
        let meta = std::fs::metadata(&src).map_err(|e| format!("读不到回收站文件：{e}"))?;
        std::fs::copy(&src, &target).map_err(|e| format!("恢复失败（复制失败）：{e}"))?;
        let copied = std::fs::metadata(&target).map_err(|e| format!("校验失败：{e}"))?;
        if copied.len() != meta.len() {
            let _ = std::fs::remove_file(&target);
            return Err("恢复失败（复制后大小不符），回收站里的副本未动".into());
        }
        std::fs::remove_file(&src).map_err(|e| format!("清理回收站副本失败：{e}"))?;
    }

    // ② 书架快照还回去（键按**恢复后**的路径重算 —— 内容没变，键必然相同；
    //    这样即使撞名改了名，这条记录也认得回自己）
    let new_key = crate::study::shelf::key_of(&target);
    let mut shelf_restored = false;
    if !entry.doc_key.is_empty() || !new_key.is_empty() {
        let snap = crate::study::shelf::ShelfEntry {
            group_id: entry.group_id.clone(),
            // ⚠ 用**当时记下的**导入时间，不用"现在"：否则恢复回来的书会被
            //   按导入时间排序排到最前面，等于悄悄改了用户的书架顺序。
            created_at: entry.created_at,
            read_pages: entry.read_pages,
            last_read_page: entry.last_read_page,
            last_read_at: entry.last_read_at,
            read_offset: entry.read_offset,
            read_anchor: entry.read_anchor.clone(),
            read_zoom: entry.read_zoom,
            read_tool: entry.read_tool.clone(),
            read_ink_color: entry.read_ink_color.clone(),
            tags: entry.tags.clone(),
            cover_file: entry.cover_file.clone(),
        };
        if crate::study::shelf::restore_entry(&new_key, snap).is_ok() {
            shelf_restored = true;
        }
    }

    // ③ 从登记簿摘掉
    update(|d| {
        d.entries.retain(|e| e.id != id);
        Ok(())
    })?;

    crate::log(&format!(
        "[trash] 恢复 name={} to={} renamed={}",
        entry.name,
        target.display(),
        renamed
    ));
    Ok(RestoreOutcome {
        path: target.to_string_lossy().to_string(),
        renamed,
        shelf_restored,
    })
}

/// 彻底删除一条（**不可恢复**），返回释放的字节数。
pub fn purge(id: &str) -> Result<u64, String> {
    let d = load();
    let entry = d
        .entries
        .iter()
        .find(|e| e.id == id)
        .cloned()
        .ok_or_else(|| format!("回收站里没有这条记录：{id}"))?;
    let p = files_dir().join(&entry.file_name);
    let mut freed = 0u64;
    if p.is_file() {
        freed = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        std::fs::remove_file(&p).map_err(|e| format!("彻底删除失败：{e}"))?;
    }
    update(|d| {
        d.entries.retain(|e| e.id != id);
        Ok(())
    })?;
    crate::log(&format!("[trash] 彻底删除 name={} freed={}", entry.name, freed));
    Ok(freed)
}

/// 清空回收站（**不可恢复**），返回清掉的条数与字节数。
pub fn empty() -> Result<EmptyOutcome, String> {
    let d = load();
    let mut count = 0u32;
    let mut freed = 0u64;
    for e in &d.entries {
        let p = files_dir().join(&e.file_name);
        if p.is_file() {
            freed += std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(&p).is_ok() {
                count += 1;
            }
        } else {
            // 文件早就没了：登记照清（否则它永远挂在界面上）
            count += 1;
        }
    }
    update(|d| {
        d.entries.clear();
        Ok(())
    })?;
    crate::log(&format!("[trash] 清空回收站 count={count} freed={freed}"));
    Ok(EmptyOutcome {
        count,
        freed_bytes: freed,
    })
}

// ─────────────────────────────────────────────────────────────
// Tauri 命令
// ─────────────────────────────────────────────────────────────

/// 回收站里的全部记录（最近的在前）。
#[tauri::command(async)]
pub fn study_trash_list() -> Result<Vec<TrashEntry>, String> {
    Ok(list())
}

/// 恢复一条记录。
#[tauri::command(async)]
pub fn study_trash_restore(id: String) -> Result<RestoreOutcome, String> {
    restore(&id)
}

/// 彻底删除一条（不可恢复）。
#[tauri::command(async)]
pub fn study_trash_purge(id: String) -> Result<u64, String> {
    purge(&id)
}

/// 清空回收站（不可恢复）。
#[tauri::command(async)]
pub fn study_trash_empty() -> Result<EmptyOutcome, String> {
    empty()
}

/// 回收站占多少字节（设置页用来判断要不要提醒"超过 1 GB 了"）。
#[tauri::command(async)]
pub fn study_trash_size() -> Result<u64, String> {
    Ok(size_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⚠ 这些用例都要改**进程级**环境变量 `KMP_STUDY_TRASH_ROOT`，而 `cargo test`
    /// 默认多线程并行跑同一进程 —— 不加锁就会互相踩（症状：断言拿到另一个用例
    /// 设的根目录，看起来像"代码有 bug"）。约定与 `annot` / `pages_cache` 一致。
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_env() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tmp_root(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kmp-trash-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::env::set_var("KMP_STUDY_TRASH_ROOT", &d);
        d
    }

    fn cleanup(dir: &Path) {
        std::env::remove_var("KMP_STUDY_TRASH_ROOT");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn make_doc(dir: &Path, name: &str, body: &str) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, body.as_bytes()).unwrap();
        p
    }

    /// ① 移进来 → 列出来 → 原位置真的空了。
    #[test]
    fn move_to_trash_removes_the_original() {
        let _g = lock_env();
        let root = tmp_root("move");
        let docs = root.join("docs");
        let doc = make_doc(&docs, "书.pdf", "hello-recycle");

        let e = move_to_trash(&doc, ShelfSnapshot::default()).unwrap();
        assert_eq!(e.name, "书.pdf");
        assert_eq!(e.bytes, 13);
        assert!(!doc.exists(), "原件必须已经不在原处");
        assert!(files_dir().join(&e.file_name).is_file(), "文件体必须在回收站里");

        let all = list();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, e.id);
        cleanup(&root);
    }

    /// ② 恢复回原位，内容一个字节不差。
    #[test]
    fn restore_puts_it_back_with_identical_bytes() {
        let _g = lock_env();
        let root = tmp_root("restore");
        let docs = root.join("docs");
        let doc = make_doc(&docs, "笔记.md", "# 标题\n正文");

        let e = move_to_trash(&doc, ShelfSnapshot::default()).unwrap();
        assert!(!doc.exists());
        let out = restore(&e.id).unwrap();
        assert_eq!(out.path, doc.to_string_lossy());
        assert!(!out.renamed);
        assert_eq!(std::fs::read_to_string(&doc).unwrap(), "# 标题\n正文");
        assert!(list().is_empty(), "恢复后登记簿必须清空");
        cleanup(&root);
    }

    /// ③ 撞名**不许覆盖**：恢复成「原名 (恢复的)」。这条是本模块最重要的守则。
    #[test]
    fn restore_never_overwrites_an_existing_file() {
        let _g = lock_env();
        let root = tmp_root("conflict");
        let docs = root.join("docs");
        let doc = make_doc(&docs, "报告.pdf", "旧的内容");
        let e = move_to_trash(&doc, ShelfSnapshot::default()).unwrap();
        // 删完之后用户又导了一份同名的
        std::fs::write(&doc, "新的内容").unwrap();

        let out = restore(&e.id).unwrap();
        assert!(out.renamed, "撞名必须如实告诉调用方");
        assert_eq!(std::fs::read_to_string(&doc).unwrap(), "新的内容", "同名文件不许被覆盖");
        let back = PathBuf::from(&out.path);
        assert_eq!(back.file_name().unwrap().to_string_lossy(), "报告 (恢复的).pdf");
        assert_eq!(std::fs::read_to_string(&back).unwrap(), "旧的内容");
        cleanup(&root);
    }

    /// ④ 彻底删除：文件没了、登记也没了，返回释放的字节数。
    #[test]
    fn purge_removes_file_and_entry() {
        let _g = lock_env();
        let root = tmp_root("purge");
        let docs = root.join("docs");
        let doc = make_doc(&docs, "a.txt", "0123456789");
        let e = move_to_trash(&doc, ShelfSnapshot::default()).unwrap();

        let freed = purge(&e.id).unwrap();
        assert_eq!(freed, 10);
        assert!(!files_dir().join(&e.file_name).exists());
        assert!(list().is_empty());
        cleanup(&root);
    }

    /// ⑤ 清空：三条全清，字节数对得上。
    #[test]
    fn empty_clears_everything() {
        let _g = lock_env();
        let root = tmp_root("empty");
        let docs = root.join("docs");
        let mut total = 0u64;
        for (i, body) in ["aaa", "bbbbbb", "c"].iter().enumerate() {
            let d = make_doc(&docs, &format!("f{i}.txt"), body);
            total += body.len() as u64;
            move_to_trash(&d, ShelfSnapshot::default()).unwrap();
        }
        assert_eq!(size_bytes(), total);
        let out = empty().unwrap();
        assert_eq!(out.count, 3);
        assert_eq!(out.freed_bytes, total);
        assert!(list().is_empty());
        assert_eq!(size_bytes(), 0);
        cleanup(&root);
    }

    /// ⑥ 登记簿坏掉 ⇒ 空回收站 + 原文件改名留证（不许静默覆盖）。
    #[test]
    fn corrupt_registry_is_quarantined() {
        let _g = lock_env();
        let root = tmp_root("corrupt");
        std::fs::create_dir_all(root.join("files")).unwrap();
        let reg = root.join("trash.json");
        std::fs::write(&reg, "{\"schema\":1,\"entries\":[ 坏了").unwrap();

        let d = load();
        assert!(d.entries.is_empty(), "坏登记簿 ⇒ 空回收站");
        assert!(!reg.exists(), "坏文件必须被改名搬走");
        let bad = std::fs::read_dir(&root)
            .unwrap()
            .filter_map(|r| r.ok())
            .any(|r| r.file_name().to_string_lossy().contains(".bad-"));
        assert!(bad, "必须留下 .bad-<时间戳> 的坏文件副本");
        cleanup(&root);
    }

    /// ⑦ 书架快照跟着回来：分组 + 阅读位置都要还回去。
    ///
    /// ⚠ 这里**必须**先在书架里真建一个 `g1` 分组 —— `ShelfData::normalize()`
    /// 会把"指向不存在分组"的 entry 退回未分组（那道清洗是防手滑数据，不是 bug）。
    /// 真实场景里删书不删分组，所以恢复时分组还在、归位就成立；
    /// 若用户在书待回收站期间把分组也删了，那恢复回来就是未分组 —— 这是对的行为。
    #[test]
    fn shelf_snapshot_is_restored() {
        let _g = lock_env();
        let root = tmp_root("snapshot");
        // 书架存档也隔离到同一棵临时目录下
        let shelf_path = root.join("study-shelf.json");
        std::env::set_var("KMP_STUDY_SHELF_PATH", &shelf_path);
        let docs = root.join("docs");
        let doc = make_doc(&docs, "s.pdf", "pdf-content");

        // 书架里先有 g1 这个分组（删书不会删分组）
        let mut before = crate::study::shelf::ShelfData::default();
        before.groups.push(crate::study::shelf::ShelfGroup {
            id: "g1".into(),
            name: "材料".into(),
        });
        crate::study::shelf::save(&before).unwrap();

        let key = crate::study::shelf::key_of(&doc);
        let snap = ShelfSnapshot {
            doc_key: key.clone(),
            created_at: 1000, // 导入时间必须原样还回来（不然排序会乱）
            group_id: Some("g1".into()),
            read_pages: 42,
            last_read_page: 7,
            last_read_at: 111,
            ..Default::default()
        };
        let e = move_to_trash(&doc, snap).unwrap();
        let out = restore(&e.id).unwrap();
        assert!(out.shelf_restored);

        let back = crate::study::shelf::load();
        let got = back.entries.get(&key).expect("书架记录必须还回去");
        assert_eq!(got.group_id.as_deref(), Some("g1"));
        assert_eq!(got.created_at, 1000, "导入时间必须原样还回来，不许改成现在");
        assert_eq!(got.read_pages, 42);
        assert_eq!(got.last_read_page, 7);
        assert_eq!(got.last_read_at, 111);

        std::env::remove_var("KMP_STUDY_SHELF_PATH");
        cleanup(&root);
    }

    /// ⑦b 分组在书待回收站期间被删掉 ⇒ 恢复回来是未分组，**但书和进度都在**。
    ///
    /// 这条钉住的是"宁可少归一个组，也不许丢掉书"。
    #[test]
    fn restore_survives_a_deleted_group() {
        let _g = lock_env();
        let root = tmp_root("snapshot-nogroup");
        let shelf_path = root.join("study-shelf.json");
        std::env::set_var("KMP_STUDY_SHELF_PATH", &shelf_path);
        let docs = root.join("docs");
        let doc = make_doc(&docs, "n.pdf", "abc");

        let key = crate::study::shelf::key_of(&doc);
        let snap = ShelfSnapshot {
            doc_key: key.clone(),
            group_id: Some("g9".into()), // 这个分组从来没建过（等价于已被删掉）
            created_at: 500,
            read_pages: 5,
            last_read_page: 3,
            last_read_at: 9,
            ..Default::default()
        };
        let e = move_to_trash(&doc, snap).unwrap();
        let out = restore(&e.id).unwrap();
        assert!(out.shelf_restored);

        let back = crate::study::shelf::load();
        let got = back.entries.get(&key).expect("书必须还在");
        assert_eq!(got.group_id, None, "分组没了就应该退回未分组，不是报错");
        assert_eq!(got.read_pages, 5, "进度不许因为分组没了而丢");
        assert_eq!(got.last_read_page, 3);

        std::env::remove_var("KMP_STUDY_SHELF_PATH");
        cleanup(&root);
    }

    /// ⑧ 线上形状钉子：`TrashEntry` 原样发给前端，字段名漂移的后果是
    ///    "回收站永远是空的，而 tsc 全绿"。与 `shelf_wire_shape_is_pinned` 同一思路。
    #[test]
    fn trash_entry_wire_shape_is_pinned() {
        let e = TrashEntry {
            id: "t1-1".into(),
            name: "a.pdf".into(),
            original_path: "C:/x/a.pdf".into(),
            bytes: 1,
            deleted_at: 2,
            file_name: "t1-1__a.pdf".into(),
            doc_key: "k".into(),
            created_at: 3,
            group_id: None,
            read_pages: 0,
            last_read_page: 0,
            last_read_at: 0,
            read_offset: 0.0,
            read_anchor: String::new(),
            read_zoom: 0.0,
            read_tool: String::new(),
            read_ink_color: String::new(),
            tags: vec!["期末".into()],
            cover_file: String::new(),
        };
        let v: serde_json::Value = serde_json::to_value(&e).unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(|s| s.as_str()).collect();
        let mut got: Vec<String> = keys.iter().map(|s| s.to_string()).collect();
        got.sort();
        let mut want: Vec<String> = [
            "id",
            "name",
            "originalPath",
            "bytes",
            "deletedAt",
            "fileName",
            "docKey",
            "createdAt",
            "groupId",
            "readPages",
            "lastReadPage",
            "lastReadAt",
            "readOffset",
            "readAnchor",
            "readZoom",
            "readTool",
            "readInkColor",
            "tags",
            "coverFile",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        want.sort();
        assert_eq!(got, want, "TrashEntry 线上键集漂移");
        for bad in ["deleted_at", "original_path", "file_name", "doc_key"] {
            assert!(!keys.contains(&bad), "线上一律 camelCase，不该出现 `{bad}`");
        }
    }

    /// ⑨ 最近的排最前（设置页照这个顺序画，不许乱）。
    #[test]
    fn list_is_newest_first() {
        let _g = lock_env();
        let root = tmp_root("order");
        let docs = root.join("docs");
        for i in 0..3 {
            let d = make_doc(&docs, &format!("n{i}.txt"), "x");
            move_to_trash(&d, ShelfSnapshot::default()).unwrap();
            // 拉开毫秒，否则同一毫秒删的三本靠稳定排序兜底，测不出"倒序"
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        let all = list();
        assert_eq!(all.len(), 3);
        assert!(all[0].deleted_at >= all[1].deleted_at);
        assert!(all[1].deleted_at >= all[2].deleted_at);
        cleanup(&root);
    }

    /// ⑩ 文件体被人手动删掉 ⇒ 那条僵记录不该永远挂在界面上。
    #[test]
    fn stale_entry_is_dropped_from_list() {
        let _g = lock_env();
        let root = tmp_root("stale");
        let docs = root.join("docs");
        let doc = make_doc(&docs, "gone.txt", "x");
        let e = move_to_trash(&doc, ShelfSnapshot::default()).unwrap();
        std::fs::remove_file(files_dir().join(&e.file_name)).unwrap();

        assert!(list().is_empty(), "文件体没了，登记就该清掉");
        assert!(load().entries.is_empty(), "清理结果必须落盘");
        cleanup(&root);
    }
}
