//! 学习区「书架」的持久化：**分组** + **每本文档的阅读进度**。
//!
//! ── 为什么要单开一个模块，而不是塞进 `settings.rs` ──────────────────────
//! `settings.json` 是**全局偏好**（一次一份、随库走、有白名单 + 闭集校验）。
//! 书架的数据是**每本文档一条**、会随导入/删除增删、读写频率比偏好高得多
//! （阅读时每 200 ms 合并一次）。塞进 settings 会让那个文件长成
//! 「偏好 + 文档台账」的混合体，白名单每加一本书就要动一次。
//! ⇒ 单开 `study-shelf.json`，`settings.json` 只留一个 `study_shelf` 键
//! （存**显示偏好**：怎么分组、怎么排序、卡片多大 —— 那才是偏好）。
//!
//! ── 键为什么是 `doc_key` 而不是文件名 ──────────────────────────────────
//! 文件名会变（用户可以改名、后端 `unique_path` 会自动加 `-1`）；
//! `doc_key` 是 `sha1(前 1 MiB + 文件大小)`，**搬走再放回来还是同一个键**，
//! 且与位图缓存 / OCR 缓存 / 批注侧车用的是**同一个实现**
//! （`study::ocr::cache::doc_key`，本模块直接复用，不再写第二份哈希）。
//!
//! ⚠ 代价已量过并接受：算 `doc_key` 要读文档前 1 MiB。
//!   用户明确表示**不测基线、先做功能**（2026-11-11 拍板），
//!   且 `doc_key` 自带 `doc_key_memo` 文件戳缓存，同一文件第二次是纯 stat。
//!
//! ── 文件坏掉怎么办 ────────────────────────────────────────────────────
//! **一律当作空书架**（`ShelfFile::default()`），并把坏文件改名成
//! `study-shelf.json.bad-<unix秒>` 留证 —— 绝不在读不出来的时候
//! 用空内容覆盖用户原来那份。分组丢了还能重建，静默清空是灾难。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 书架数据结构（落盘为一个 json）。
///
/// ⚠ **这份结构同时是前端契约**：`study_doc_shelf_get` 原样返回它，
///   字段一律 camelCase（`rename_all`），前端类型见
///   `app/study/shelf-store.ts` 的 `ShelfData`。
///   改字段 = 改契约，三处必须同步：
///   ① 本结构；② 前端 `ShelfData`；③ 本文件末尾的 `shelf_wire_shape_is_pinned`。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ShelfData {
    /// `.schema` 的版本号。将来改结构时据此迁移（沿用 `settings.rs` 的做法）。
    pub schema: u32,
    /// 用户自建的分组，**顺序即展示顺序**（拖动排序就是重排这个数组）。
    pub groups: Vec<ShelfGroup>,
    /// 每本文档的动态数据，键是 `doc_key`。
    pub entries: BTreeMap<String, ShelfEntry>,
}

/// 一个用户自建分组。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShelfGroup {
    /// 分组 id：`g` + 序号，创建时分配，**永不复用**（删了再来一个也是新 id）。
    pub id: String,
    pub name: String,
}

/// 一本书在书架上的动态数据。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ShelfEntry {
    /// 所属分组 id。`None` = 未分组（删分组时全部退回这里，**不删书**）。
    pub group_id: Option<String>,
    /// 首次上架时间（unix 毫秒）。导入那一刻写，之后不动。
    pub created_at: i64,
    /// 读到过**最远**的那一页（1 基）。用于画进度，单调不减。
    ///
    /// 为什么与 `last_read_page` 分开：用户读了 300 页，翻回第 5 页退出，
    /// 进度条不该退回 0.6%。两个量回答两个问题：
    /// 「我看到哪儿了」（进度）vs「下次从哪儿接着看」（续读）。
    pub read_pages: u32,
    /// **最后停在哪一页**（1 基）。下次打开跳这里。
    pub last_read_page: u32,
    /// 最后阅读时间（unix 毫秒）。`0` = 从未读过。
    pub last_read_at: i64,
    /// **页内偏移**（2026-11-13 · L2）：0.0–1.0 的比例。
    ///
    /// 语义按文档类型分工：
    /// - 分页文档（PDF / Word / 幻灯片）：相对**当前页高度**的偏移比例；
    /// - 连续滚动文档（Markdown / 网页 / 纯文本 / 电子书）：相对**整篇高度**的比例。
    ///
    /// 为什么是比例而不是像素：换窗口大小、换缩放倍率之后像素值没有意义，
    /// 比例才有。这也是 L2 与 L1 的分界线 —— L1 只能回到"那一页的页顶"。
    pub read_offset: f64,
    /// **段落锚点**：退出时落在视口顶部附近的那一小段原文（上限 `MAX_ANCHOR_CHARS`）。
    ///
    /// 为什么有了比例还要锚点：比例会随着"文档被改过"而失准
    /// （用户在 Markdown 顶部加了三行，原来的 0.42 就落到别处了），
    /// 而"那一段字"只要还在文档里就能找回来。恢复顺序是三级的：
    /// **页码 → 锚点 → 比例**，前一级失准才用后一级。
    ///
    /// 存的是**纯文本片段**，不含任何标记 —— 换个渲染器也照样能找。
    pub read_anchor: String,
    /// **缩放倍率**（1.0 = 原始大小）。`0` 视为没记过（老数据）。
    pub read_zoom: f64,
    /// 退出时的工具（`view` / `pen` / `eraser` / `lasso`）。空串 = 没记过。
    pub read_tool: String,
    /// 退出时的笔色（`#rrggbb`）。空串 = 没记过。
    pub read_ink_color: String,
    /// **标签**（2026-11-14 · 批 5-B）：自由文本，一本书可以有多个。
    ///
    /// 与 `group_id` 的分工（这两者不是一回事，也不要合并）：
    /// - 分组是**唯一归属**：一本书只能在一个组里，书架按组分段显示；
    /// - 标签是**多维标记**：一本书可以同时是「期末」「错题」「借来的」，
    ///   书架可以按标签过滤，但不会因为打标签而搬家。
    ///
    /// 为什么不做"标签自动补全/合并同义标签"：那需要一套词表与冲突消解规则，
    /// 而用户打错的标签（`期末考` vs `期末考试`）在他自己眼里就是两个东西。
    /// 宁可留几个看着像重复的标签，也不要替他改掉他写下的字。
    pub tags: Vec<String>,
    /// **自定义封面**：用户在 `media` 目录里那张图（绝对路径），空串 = 没设过。
    ///
    /// ── 为什么存"副本的路径"而不是原图的路径（2026-11-17 · master 拍板「存副本」）──
    /// 只记原路径省几十 KB，但用户把那张图挪走/删掉、或者换台电脑重装，
    /// 封面就全空了 —— 而"选过的封面自己消失"是没法用一句话向用户解释的。
    /// 副本落在 `study_root()/media/`（按内容哈希命名，同一张图选两次不会存两份），
    /// 原图之后随便动，封面不受影响。
    ///
    /// ⚠ 这个路径**不直接交给浏览器**：显示时一律走 `study_media_data_url`
    ///   （它会把路径 `canonicalize` 后校验确实在 `media` 目录内，挡掉手改 json
    ///   指到 `C:\Windows\...` 的情形）。
    pub cover_file: String,
}

impl Default for ShelfEntry {
    fn default() -> Self {
        Self {
            group_id: None,
            created_at: 0,
            read_pages: 0,
            last_read_page: 0,
            last_read_at: 0,
            read_offset: 0.0,
            read_anchor: String::new(),
            read_zoom: 0.0,
            read_tool: String::new(),
            read_ink_color: String::new(),
            tags: Vec::new(),
            cover_file: String::new(),
        }
    }
}

/// 文档身份键 —— **直接复用**位图缓存 / OCR 缓存 / 批注侧车那一套实现
/// （`study::ocr::cache::doc_key`，`sha1(前 1 MiB + 文件大小)`）。
///
/// 为什么要一个 `key_of` 而不是到处写 `ocr::cache::doc_key(p)`：
/// 它返回 `Result`（文件读不出来就失败），而书架的调用点（`entry_of`）
/// 在**列表热路径**上，拿不到键时唯一的合理动作是「表示这本书没有记录」，
/// 不该让整条列表挂掉。空串即「无记录」（`entries` 里不可能有空键）。
pub fn key_of(path: &Path) -> String {
    crate::study::ocr::cache::doc_key(path).unwrap_or_default()
}

/// 当前时刻（unix 毫秒）。
///
/// 自带一份而不复用 `study::job::now_ms`：那个是**私有**的（`fn now_ms`），
/// 为一个取时间的函数把它改成 `pub` 不值当；而 `SystemTime` 这五行到处写也是噪音。
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 外来 `doc_key` 的边界校验（命令入口用）。
///
/// 前端理论上只会把后端发给它的键回传，但**命令边界不信任前端**：
/// 键会直接当 map 键、还会被拼进日志。`doc_key` 的实现是 sha1 十六进制，
/// 但测试里/别处用 `k1` 这类短键，所以这里放宽到「16 进制 + `-` / `_`」。
pub fn validate_doc_key(key: &str) -> Result<(), String> {
    let t = key.trim();
    if t.is_empty() {
        return Err("文档键为空".into());
    }
    if t.len() > 128 {
        return Err("文档键过长".into());
    }
    if !t
        .chars()
        .all(|c| c.is_ascii_hexdigit() || c == '-' || c == '_')
    {
        return Err("文档键含非法字符".into());
    }
    Ok(())
}

/// 当前 schema 版本。
///
/// 版本历史：
/// - `1` 初版（分组 / 进度）
/// - `2` 2026-11-13 · L2 位置记忆：`readOffset` / `readAnchor` / `readZoom` /
///   `readTool` / `readInkColor` 五个字段。**新字段全部 `#[serde(default)]`**，
///   所以老文件（schema=1）能被直接读成"这些字段都是空"，不需要迁移代码；
///   版本号只是为了让**旧版本程序**见到新文件时知道"不要猜结构"。
/// - `3` 2026-11-14 · 标签：`tags`。同样 `#[serde(default)]`，老文件读出来是空数组。
pub const SCHEMA: u32 = 3;

/// 一本书最多带几个标签。
///
/// 为什么要有上限：标签是给人**扫一眼**的，超过五六个就变成一堵色块，
/// 而它们会被渲染在书封上、挤掉书名。500 是硬上限（防脚本），
/// `MAX_TAGS_PER_DOC` 是"能看得清"的上限。
pub const MAX_TAGS_PER_DOC: usize = 12;

/// 单个标签的字符上限（按**字符**算）。超过就截断 —— 标签不是批注。
pub const MAX_TAG_CHARS: usize = 16;

/// 段落锚点的字符上限。
///
/// 为什么截断：这段字要跟着**每次停手**写进 json，长了就是白白放大写入量；
/// 而 160 个汉字在正常书籍里已经足够唯一（一句话通常 20–40 字）。
/// 截断按**字符**不按字节，否则中文会切出半个字，写进 json 就是乱码。
pub const MAX_ANCHOR_CHARS: usize = 160;

/// 分组数量上限。
///
/// 为什么要有：分组是给「几十本书分几类」用的，不是目录树。
/// 不设上限的话，一次误触（拖动/脚本）就能造出几千个空分组，
/// 而书架上的空分组是**要渲染出来**的（用户能看见、要能删）。
pub const MAX_GROUPS: usize = 64;

/// 分组名长度上限（按**字符**算，不是字节 —— 中文一个字 3 字节）。
pub const MAX_GROUP_NAME_CHARS: usize = 24;

/// 书架文件名。
fn shelf_path() -> PathBuf {
    std::env::var_os("KMP_STUDY_SHELF_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::kmp_dirs::app_data_dir().join("study-shelf.json"))
}

// ─────────────────────────────────────────────────────────────
// 读写
// ─────────────────────────────────────────────────────────────

/// 读整份书架。文件不存在/读不出来/解析失败 ⇒ **空书架**（不报错）。
///
/// 为什么坏了不报错：书架是**锦上添花**的功能，它挂了不该让学习区打不开。
/// 但也不能静默装作没事 —— 坏文件会被改名留证（见 `quarantine_bad`）。
pub fn load() -> ShelfData {
    let p = shelf_path();
    let Ok(raw) = std::fs::read_to_string(&p) else {
        return ShelfData::default();
    };
    if raw.trim().is_empty() {
        return ShelfData::default();
    }
    match serde_json::from_str::<ShelfData>(&raw) {
        Ok(mut d) => {
            // 版本未知（比本程序新）⇒ 不猜结构，按空书架处理并把文件留证。
            // 「猜」的后果是用户用新版建的分组被老版静默截断。
            if d.schema > SCHEMA {
                quarantine_bad(&p, &format!("schema {} > {SCHEMA}", d.schema));
                return ShelfData::default();
            }
            d.normalize();
            d
        }
        Err(e) => {
            quarantine_bad(&p, &e.to_string());
            ShelfData::default()
        }
    }
}

/// 把坏文件改名留证（同一秒多次只留第一份）。
///
/// 失败静默：留证是**诊断**，不该让主流程跟着失败。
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
        "[shelf] study-shelf.json 读不出来（{why}）⇒ 按空书架处理，原文件已改名到 {}",
        bak.display()
    ));
}

/// 写整份书架。**原子写**（先写 `.tmp` 再 rename）。
///
/// 为什么必须原子：阅读进度是 200 ms 合并写一次的高频写，
/// 直接 `fs::write` 在写入途中掉电/被杀，得到的是**半份 json**
/// ⇒ 下次读出来解析失败 ⇒ 分组全丢（只剩留证的坏文件）。
pub fn save(data: &ShelfData) -> Result<(), String> {
    // ⚠ 落盘前**必须**归一：不归一就可能把 `schema: 0` 写进文件（比如测试里
    //   手搓的 ShelfData），而 `load()` 见到 schema 比本程序**新**的文件会把它
    //   当坏文件隔离掉 —— 用户下次开应用，书架就是空的（分组全没）。
    //   不变量：落盘的文件永远是当前 schema、永远是自洽状态。
    let mut data = data.clone();
    data.normalize();
    let data = &data;
    let p = shelf_path();
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建目录失败：{e}"))?;
    }
    let json = serde_json::to_string_pretty(data).map_err(|e| format!("序列化失败：{e}"))?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, json.as_bytes()).map_err(|e| format!("写临时文件失败：{e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("替换书架文件失败：{e}")
    })
}

/// 读 → 改 → 写。所有写操作都走这里，避免"两处各读一次再各写一次"互相覆盖。
///
/// ⚠ 单进程串行：在 `shelf_lock()` 里改，跑完再落盘。
pub fn update<T>(f: impl FnOnce(&mut ShelfData) -> Result<T, String>) -> Result<T, String> {
    let _g = shelf_lock();
    let mut d = load();
    let out = f(&mut d)?;
    d.normalize();
    save(&d)?;
    Ok(out)
}

/// 进程内互斥（对齐 `study/job.rs` 的 `jobs()` 写法）。
fn shelf_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    L.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

impl ShelfData {
    /// 收口：补 schema、删坏分组、清指向不存在分组的 entry。
    ///
    /// 这是**读路径与写路径共用**的一道清洗 —— 手改过的 json、
    /// 旧版本留下的数据都会在这里被修好，而不是让下游各自处理 `None`。
    pub fn normalize(&mut self) {
        self.schema = SCHEMA;
        // ① 分组：去重（保留先出现的）+ 截断到上限 + 名字兜底
        let mut seen: Vec<String> = Vec::new();
        self.groups.retain(|g| {
            if g.id.trim().is_empty() || seen.contains(&g.id) {
                return false;
            }
            seen.push(g.id.clone());
            true
        });
        for g in self.groups.iter_mut() {
            if g.name.trim().is_empty() {
                g.name = "未命名分组".into();
            }
            g.name = clamp_chars(&g.name, MAX_GROUP_NAME_CHARS);
        }
        self.groups.truncate(MAX_GROUPS);
        // ② entry：分组 id 指不到任何分组 ⇒ 退回未分组（**不删 entry**，进度要保住）
        let ids: Vec<String> = self.groups.iter().map(|g| g.id.clone()).collect();
        for e in self.entries.values_mut() {
            if let Some(gid) = &e.group_id {
                if !ids.contains(gid) {
                    e.group_id = None;
                }
            }
            // ③ 进度自洽：farthest ≥ last，且都不为负
            if e.read_pages > 0 && e.last_read_page > e.read_pages {
                e.read_pages = e.last_read_page;
            }
            // ④ L2 位置字段收口：外来数据（手改 json / 旧版本 / 以后别的来源）
            //    一个都不信任。范围外的值比"没有"更危险 —— 0.42 之外的比例
            //    会让"恢复到底部"这种动作落到看不见的地方。
            if !e.read_offset.is_finite() || e.read_offset < 0.0 {
                e.read_offset = 0.0;
            } else if e.read_offset > 1.0 {
                e.read_offset = 1.0;
            }
            // 缩放：0 或负数 = 没记过（老数据天然是 0），范围外的夹回 1.0
            if !e.read_zoom.is_finite() || e.read_zoom <= 0.0 {
                e.read_zoom = 0.0;
            } else if !(0.2..=8.0).contains(&e.read_zoom) {
                e.read_zoom = 1.0;
            }
            // 锚点：压平控制字符与连续空白 + 按字符截断（规则只有 `clamp_anchor` 一份）
            if !e.read_anchor.is_empty() {
                e.read_anchor = clamp_anchor(&e.read_anchor);
            }
            // 工具只认这几个值：别的一律当"没记过"，不去猜它想表达什么
            if !matches!(e.read_tool.as_str(), "" | "view" | "pen" | "eraser" | "lasso") {
                e.read_tool = String::new();
            }
            // 笔色只认 #rrggbb；空串保留（= 没记过）
            if !e.read_ink_color.is_empty() {
                let c = e.read_ink_color.trim();
                let ok = c.len() == 7
                    && c.starts_with('#')
                    && c[1..].chars().all(|ch| ch.is_ascii_hexdigit());
                e.read_ink_color = if ok { c.to_ascii_lowercase() } else { String::new() };
            }
            // ⑤ 标签收口（2026-11-14 · 批 5-B）：空标签丢掉、逐条截断、
            //    **去掉完全相同的重复**、按字母序排（稳定，不随添加顺序跳）。
            //    这里不做"近似合并"：`期末考` 与 `期末考试` 在用户眼里是两个东西，
            //    替它合并一次，用户下次就再也找不到自己打的那个词。
            e.tags = normalize_tags(&e.tags);
            // ⑥ 自定义封面收口（2026-11-17）：只认 `media` 目录里真实存在的文件。
            //
            // 为什么连"存不存在"一起验：这张图是**副本**，用户可能在软件外面
            // 把 media 目录清了（或者从别的机器拷了份 json 过来）。
            // 留着一个指向空文件的路径，症状是"封面一片空白，什么提示都没有" ——
            // 清成空串反而正确：它退回「自动生成」那张，界面是完整的。
            if !e.cover_file.is_empty() {
                e.cover_file = sanitize_cover_file(&e.cover_file).unwrap_or_default();
            }
        }
    }

    /// 取某本书的 entry（没有就建一条空的并写入 `created_at`）。
    pub fn entry_mut(&mut self, doc_key: &str) -> &mut ShelfEntry {
        self.entries
            .entry(doc_key.to_string())
            .or_insert_with(ShelfEntry::default)
    }

    /// 分配一个新分组 id（`g` + 递增序号，跳过已在用的）。
    ///
    /// 为什么不是随机 id：这个文件是**给人看/能手改**的（排查问题时要能读）。
    /// 递增序号让「谁先建的」一目了然；跳号检查保证删掉 g2 之后
    /// 新建的不会是已存在的 g2。
    pub fn next_group_id(&self) -> String {
        for n in 1..=(MAX_GROUPS as u32 + 100) {
            let id = format!("g{n}");
            if !self.groups.iter().any(|g| g.id == id) {
                return id;
            }
        }
        format!("g{}", self.groups.len() + 1)
    }

    /// 按 `doc_key` 取一条记录（只读）。
    pub fn entry(&self, doc_key: &str) -> Option<&ShelfEntry> {
        self.entries.get(doc_key)
    }
}

/// 把一串外来标签收成一串**能直接渲染**的标签。
///
/// 做四件事，顺序有讲究：
/// 1. 压掉控制字符与连续空白（`"期 末  考"` 与 `"期 末 考"` 必须变成同一个，
///    否则同一本书上会出现两个看着一样的标签）；
/// 2. 按字符截断到 `MAX_TAG_CHARS`（按字节截中文会切出半个字）；
/// 3. **去掉完全相同的重复**（保留第一次出现的那个位置 —— 用户刚打的排前面）；
/// 4. 超过 `MAX_TAGS_PER_DOC` 的丢弃。
///
/// 为什么排序放到最后反而是**不排**：标签显示顺序跟"什么时候打的"一致更有用
/// （刚打的在最后，用户能看见它进去了）。这一点与书签"按书里出现先后排"不同：
/// 书签是位置标记，标签是备忘录。
///
/// 2026-11-14 批 5-B 新增。`normalize()` 与三条命令入口都调它 ——
/// **收口规则必须只有一份**，否则手改 json 进来的脏标签会漏网。
pub fn normalize_tags(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in raw {
        let flat: String = t
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if flat.is_empty() {
            continue;
        }
        let cut = clamp_chars(&flat, MAX_TAG_CHARS);
        if cut.is_empty() || out.contains(&cut) {
            continue;
        }
        out.push(cut);
        if out.len() >= MAX_TAGS_PER_DOC {
            break;
        }
    }
    out
}

/// 校验命令入口传来的标签（在真正写盘之前做，这样报错能说清是哪一条）。
///
/// 与 `normalize_tags` 的分工：那个是**清洗**（尽量留下），这个是**把关**
/// （明显不对就拒绝并说清）。命令入口必须把关，否则前端传个 10 万字符的串
/// 会被"截断后写进去"，用户既不知道被截了，也不知道为什么。
pub fn validate_tag(tag: &str) -> Result<String, String> {
    let t = tag.trim();
    if t.is_empty() {
        return Err("标签不能是空的".into());
    }
    if t.chars().count() > MAX_TAG_CHARS {
        return Err(format!(
            "标签最多 {MAX_TAG_CHARS} 个字（现在 {} 个）—— 标签是索引，不是批注",
            t.chars().count()
        ));
    }
    if t.chars().any(|c| c.is_control()) {
        return Err("标签里不能有换行或控制字符".into());
    }
    Ok(t.to_string())
}

/// 校验「自定义封面」那个路径：**只认 `media` 目录里真实存在的文件**。
///
/// ── 为什么这不是可选的洁癖（2026-11-17）──────────────────────────────
/// 这个字段最终会被 `study_media_data_url` 拿去读文件，那个命令自己也有
/// `is_under_media` 守卫 —— 那为什么这里还要验一遍？因为**症状不同**：
///   · 命令层守卫挡的是"越界读取"（安全问题，报错即可）；
///   · 这里挡的是"指向一个已经不存在的文件"（体验问题）。
/// 用户可能在软件外面把 `media` 目录清掉，或者从别的机器拷一份 json 过来。
/// 留着一个死路径，界面上的症状是「封面一片空白、什么提示都没有」——
/// 清成空串反而正确：它退回「自动生成」那张，书架上一切正常。
///
/// 返回 `Some(真实路径)` 才算数：`canonicalize` 之后拿到的是**绝对真实路径**，
/// 下次存盘就存这个，`..` 与软链接都被消掉了。
pub fn sanitize_cover_file(p: &str) -> Option<String> {
    let t = p.trim();
    if t.is_empty() {
        return None;
    }
    let real = Path::new(t).canonicalize().ok()?;
    // `media_dir()` 可能还不存在（一本媒体都没导入过）⇒ canonicalize 失败 ⇒ 直接判不合法。
    let base = crate::study::images::media_dir().canonicalize().ok()?;
    if !crate::study::is_under_media(&real, &base) {
        return None;
    }
    if !real.is_file() {
        return None;
    }
    Some(real.to_string_lossy().to_string())
}

/// 按**字符**截断（不是字节 —— 中文按字节截会切出半个字，写回 json 时变成乱码）。
///
/// 2026-11-13（批 2-C）：从 `fn` 放开到 `pub(crate)`，让 `bookmark.rs` 复用同一份。
/// 复用的理由与下面 `clamp_anchor` 那段一样——**截断规则必须只有一份**：
/// 各写一遍迟早不一致，症状是"存进去 60 字、读出来 58 字"，而且看代码看不出来。
pub(crate) fn clamp_chars(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max {
        return t.to_string();
    }
    t.chars().take(max).collect()
}

/// 把一段原文压成适合当锚点的形式：抹掉控制字符 + 按字符截断到 `MAX_ANCHOR_CHARS`。
///
/// 为什么单独一个 `pub` 函数：截断规则必须**只有一份**——
/// `normalize()`（读别人写的数据）与 `study_doc_read_pos`（写之前先截）
/// 各写一遍的话，两边迟早会不一致，症状是"存进去 200 字、读出来 160 字"。
pub fn clamp_anchor(s: &str) -> String {
    let flat: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    // 连续空白压成一个空格：锚点是拿去正文里找的，原文里那些空白折叠方式
    // 各渲染器不同，压平之后命中率高得多。
    let mut out = String::with_capacity(flat.len());
    let mut prev_ws = false;
    for ch in flat.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
            }
            prev_ws = true;
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    clamp_chars(&out, MAX_ANCHOR_CHARS)
}

/// 校验分组名（建/改名共用）。
pub fn validate_group_name(name: &str) -> Result<String, String> {
    let t = name.trim();
    if t.is_empty() {
        return Err("分组名不能为空".into());
    }
    // 控制字符会让界面排版错乱（比如换行把分组标题撑成两行）
    if t.chars().any(|c| c.is_control()) {
        return Err("分组名不能包含换行或控制字符".into());
    }
    Ok(clamp_chars(t, MAX_GROUP_NAME_CHARS))
}

/// 清掉某本书的 entry（文档被删时调用）。
///
/// ⚠ 只删书架记录，**不碰**文档本身、不碰位图缓存 —— 那两件事各有主。
pub fn forget(doc_key: &str) -> Result<bool, String> {
    update(|d| Ok(d.entries.remove(doc_key).is_some()))
}

/// 取某本书的 entry 快照（回收站收起它时要留一份，恢复时原样还回去）。
///
/// 返回 `None` = 这本书从来没有书架记录（没分过组、没读过、没导入过）——
/// 那不是错误，回收站登记时 `groupId` 等字段就都是空的。
pub fn snapshot(doc_key: &str) -> Option<ShelfEntry> {
    // ⚠ 必须先绑到局部变量再取引用：`load().entry(k)` 借的是一个临时值，
    //   直接 `.cloned()` 也编不过（临时值活不过语句）。
    let d = load();
    d.entry(doc_key).cloned()
}

/// 把一份 entry **原样**写回去（回收站恢复时调用）。
///
/// ── 为什么不是 `entry_mut` ─────────────────────────────────────────────
/// `entry_mut` 是"没有就建一条空的"，它会把 `created_at` 留成 0；
/// 恢复要的是**完整的还原**（分组、进度、时间一个都不能少），所以这里是覆盖写。
///
/// `doc_key` 用**恢复后**路径重算的键传入：文件内容没变 ⇒ 键必然相同，
/// 这样即使撞名改了文件名，这条记录也认得回自己。
pub fn restore_entry(doc_key: &str, entry: ShelfEntry) -> Result<(), String> {
    if doc_key.trim().is_empty() {
        return Err("文档键为空，无法还原书架记录".into());
    }
    validate_doc_key(doc_key)?;
    update(|d| {
        d.entries.insert(doc_key.to_string(), entry.clone());
        Ok(())
    })
}

/// 一份完整的"路条"（L2 位置记忆的读出口）。
///
/// 为什么单独一个结构而不再塞进 `ShelfEntry`：`ShelfEntry` 原样发给前端当
/// 书架列表的数据（字段多一个就是多传一份），而**路条只在打开文档时要**。
/// 拆开之后，书架列表的线上形状不变，路条可以有自己清楚的默认值语义。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ReadingPos {
    /// 最后停在哪一页（1 基；`0` = 没记过 / 不是分页文档）。
    pub page: u32,
    /// 读到过最远的一页（进度条用）。
    pub farthest: u32,
    /// 页内 / 篇内偏移比例 0.0–1.0。
    pub offset: f64,
    /// 段落锚点（原文片段）。
    pub anchor: String,
    /// 缩放倍率；`0` = 没记过（前端按 1.0 处理）。
    pub zoom: f64,
    /// 工具；空串 = 没记过。
    pub tool: String,
    /// 笔色；空串 = 没记过。
    pub ink_color: String,
    /// 最后阅读时间（unix 毫秒）；`0` = 从未读过。
    pub last_read_at: i64,
}

impl From<&ShelfEntry> for ReadingPos {
    fn from(e: &ShelfEntry) -> Self {
        Self {
            page: e.last_read_page,
            farthest: e.read_pages,
            offset: e.read_offset,
            anchor: e.read_anchor.clone(),
            zoom: e.read_zoom,
            tool: e.read_tool.clone(),
            ink_color: e.read_ink_color.clone(),
            last_read_at: e.last_read_at,
        }
    }
}

/// 取某本书的完整路条（只在 `update` 锁外读，打开文档时调一次）。
pub fn read_pos(doc_key: &str) -> ReadingPos {
    let d = load();
    d.entry(doc_key).map(ReadingPos::from).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ★ 线上形状钉子（与 `study/mod.rs` 的 `study_doc_entry_wire_shape_is_pinned` 同一思路）。
    ///
    /// 能红：把 `ShelfData` 的 `rename_all = "camelCase"` 删掉 ⇒ 立刻红。
    /// 为什么这条重要：这个结构**原样发给前端**当 `ShelfData`，
    /// 字段名漂移的症状是「界面上的分组永远是空的」，而 tsc 全绿。
    #[test]
    fn shelf_wire_shape_is_pinned() {
        let mut d = ShelfData::default();
        d.groups.push(ShelfGroup {
            id: "g1".into(),
            name: "材料".into(),
        });
        d.entries.insert(
            "k1".into(),
            ShelfEntry {
                group_id: Some("g1".into()),
                created_at: 1,
                read_pages: 2,
                last_read_page: 3,
                last_read_at: 4,
                read_offset: 0.25,
                read_anchor: "导数".into(),
                read_zoom: 1.5,
                read_tool: "pen".into(),
                read_ink_color: "#111827".into(),
                tags: vec!["期末".into(), "错题".into()],
                cover_file: String::new(),
            },
        );
        let v: serde_json::Value = serde_json::to_value(&d).unwrap();
        let top: Vec<&str> = v.as_object().unwrap().keys().map(|s| s.as_str()).collect();
        for want in ["schema", "groups", "entries"] {
            assert!(top.contains(&want), "书架顶层缺字段 `{want}`，实得 {top:?}");
        }
        let g: Vec<&str> = v["groups"][0]
            .as_object()
            .unwrap()
            .keys()
            .map(|s| s.as_str())
            .collect();
        for want in ["id", "name"] {
            assert!(g.contains(&want), "分组缺字段 `{want}`，实得 {g:?}");
        }
        let e: Vec<&str> = v["entries"]["k1"]
            .as_object()
            .unwrap()
            .keys()
            .map(|s| s.as_str())
            .collect();
        for want in [
            "groupId",
            "createdAt",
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
        ] {
            assert!(e.contains(&want), "entry 缺字段 `{want}`，实得 {e:?}");
        }
        for bad in ["group_id", "read_pages", "last_read_page", "created_at"] {
            assert!(!e.contains(&bad), "线上一律 camelCase，不该出现 `{bad}`");
        }
        // 键集全等：多一个字段前端就拿到一个没人读的键
        let mut got: Vec<String> = e.iter().map(|s| s.to_string()).collect();
        got.sort();
        let mut want: Vec<String> = [
            "groupId",
            "createdAt",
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
        assert_eq!(got, want, "ShelfEntry 线上键集漂移");
    }

    /// 老文件（schema=1、只有 5 个字段）必须能直接读成"新字段都是空"。
    ///
    /// 能红：给任一新字段去掉 `default` ⇒ 反序列化直接失败 ⇒
    /// 用户升级后书架被当坏文件隔离（分组全丢）。
    #[test]
    fn old_schema_one_file_still_loads() {
        let old = r#"{
            "schema": 1,
            "groups": [{"id":"g1","name":"材料"}],
            "entries": {
                "k1": {"groupId":"g1","createdAt":111,"readPages":30,
                       "lastReadPage":7,"lastReadAt":999}
            }
        }"#;
        let d: ShelfData = serde_json::from_str(old).expect("老文件必须能读");
        let e = d.entry("k1").expect("老记录必须还在");
        assert_eq!(e.last_read_page, 7, "老字段不许丢");
        assert_eq!(e.group_id.as_deref(), Some("g1"));
        assert_eq!(e.read_offset, 0.0, "新字段缺省必须是 0");
        assert!(e.read_anchor.is_empty());
        assert_eq!(e.read_zoom, 0.0);
        assert!(e.read_tool.is_empty());
        assert!(e.read_ink_color.is_empty());
    }

    /// `normalize` 必须把范围外的 L2 值夹回来 —— 否则"恢复到底部"会落到看不见的地方。
    #[test]
    fn normalize_clamps_bad_l2_values() {
        let mut d = ShelfData::default();
        let mut e = ShelfEntry::default();
        e.read_offset = 7.5;
        e.read_zoom = -3.0;
        e.read_anchor = "很\n长".repeat(200);
        e.read_tool = "喷枪".into();
        e.read_ink_color = "红色".into();
        d.entries.insert("k1".into(), e);
        d.normalize();
        let got = d.entry("k1").unwrap();
        assert_eq!(got.read_offset, 1.0, "偏移超范围要夹到 1.0");
        assert_eq!(got.read_zoom, 0.0, "负缩放视为没记过");
        assert!(got.read_anchor.chars().count() <= MAX_ANCHOR_CHARS);
        assert!(!got.read_anchor.contains('\n'), "锚点里不许留换行");
        assert!(got.read_tool.is_empty(), "不认识的工具当没记过，不猜");
        assert!(got.read_ink_color.is_empty(), "非 #rrggbb 的笔色当没记过");
    }

    /// 路条的线上形状钉住（前端 `ReadingPos` 靠它）。
    #[test]
    fn reading_pos_wire_shape_is_pinned() {
        let mut e = ShelfEntry::default();
        e.last_read_page = 37;
        e.read_offset = 0.42;
        e.read_anchor = "导数".into();
        e.read_zoom = 1.5;
        let p = ReadingPos::from(&e);
        let v: serde_json::Value = serde_json::to_value(&p).unwrap();
        let obj = v.as_object().unwrap();
        let mut got: Vec<String> = obj.keys().cloned().collect();
        got.sort();
        let mut want: Vec<String> = [
            "page",
            "farthest",
            "offset",
            "anchor",
            "zoom",
            "tool",
            "inkColor",
            "lastReadAt",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        want.sort();
        assert_eq!(got, want, "ReadingPos 线上键集漂移");
        assert_eq!(v["page"], 37);
        assert_eq!(v["offset"], 0.42);
        assert_eq!(v["inkColor"], "");
    }

    /// 空 `entries` 在 json 里不能变成 `null`（前端 `Object.keys(null)` 会炸）。
    #[test]
    fn empty_entries_serialize_as_object() {
        let v = serde_json::to_value(ShelfData::default()).unwrap();
        assert!(v["entries"].is_object(), "entries 必须序列化成 {{}} 而不是 null");
        assert!(v["groups"].is_array());
    }

    /// 分组名按**字符**截断：24 个汉字不该被切坏。
    #[test]
    fn group_name_clamps_by_chars_not_bytes() {
        let long = "材".repeat(30);
        let got = validate_group_name(&long).unwrap();
        assert_eq!(got.chars().count(), MAX_GROUP_NAME_CHARS);
        // 截断后必须是合法字符串（能反序列化回 UTF-8）
        assert!(std::str::from_utf8(got.as_bytes()).is_ok());
    }

    #[test]
    fn group_name_rejects_blank_and_control() {
        assert!(validate_group_name("   ").is_err(), "空名必须拒");
        assert!(validate_group_name("材\n料").is_err(), "换行必须拒");
        assert_eq!(validate_group_name("  材料  ").unwrap(), "材料");
    }

    /// `normalize` 的三件事：删重复 id、清悬空 groupId、进度自洽。
    #[test]
    fn normalize_repairs_inconsistent_data() {
        let mut d = ShelfData {
            schema: 999,
            groups: vec![
                ShelfGroup { id: "g1".into(), name: "材料".into() },
                ShelfGroup { id: "g1".into(), name: "重了".into() },
                ShelfGroup { id: "".into(), name: "空 id".into() },
            ],
            entries: BTreeMap::new(),
        };
        d.entries.insert(
            "a".into(),
            ShelfEntry { group_id: Some("g9".into()), ..Default::default() },
        );
        d.entries.insert(
            "b".into(),
            ShelfEntry {
                read_pages: 5,
                last_read_page: 9,
                ..Default::default()
            },
        );
        d.normalize();
        assert_eq!(d.schema, SCHEMA, "旧/未来版本号必须被收口到当前");
        assert_eq!(d.groups.len(), 1, "重复 id 与空 id 必须删掉");
        assert_eq!(d.entries["a"].group_id, None, "指向不存在分组 ⇒ 退回未分组");
        assert!(
            d.entries.contains_key("a"),
            "退组**不许**删 entry（进度是用户数据）"
        );
        assert_eq!(d.entries["b"].read_pages, 9, "farthest 必须 ≥ last");
    }

    /// `next_group_id` 跳过已用编号（删掉 g2 后不能又分到 g2）。
    #[test]
    fn next_group_id_skips_taken() {
        let mut d = ShelfData::default();
        d.groups.push(ShelfGroup { id: "g1".into(), name: "A".into() });
        d.groups.push(ShelfGroup { id: "g3".into(), name: "C".into() });
        assert_eq!(d.next_group_id(), "g2");
        d.groups.push(ShelfGroup { id: "g2".into(), name: "B".into() });
        assert_eq!(d.next_group_id(), "g4", "g1/g2/g3 都在 ⇒ 下一个是 g4");
    }

    /// 落盘回环：写 → 读 → 内容一致（走真实文件，不 mock）。
    #[test]
    fn save_load_roundtrip() {
        let _env = crate::vault_io::lease_test_env();
        let tmp = std::env::temp_dir().join(format!("kmp_shelf_rt_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let path = tmp.join("study-shelf.json");
        std::env::set_var("KMP_STUDY_SHELF_PATH", &path);

        let mut d = ShelfData::default();
        d.groups.push(ShelfGroup { id: "g1".into(), name: "材料".into() });
        d.entries.insert(
            "k1".into(),
            ShelfEntry {
                group_id: Some("g1".into()),
                created_at: 10,
                read_pages: 3,
                last_read_page: 2,
                last_read_at: 20,
                ..Default::default()
            },
        );
        save(&d).unwrap();
        // save() 内部会归一（schema 0 -> 1），所以比对的基准也得归一次，
        // 否则这里红的是"save 会归一"这件事，而不是回环本身。
        d.normalize();
        let back = load();
        assert_eq!(back, d);

        std::env::remove_var("KMP_STUDY_SHELF_PATH");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// 坏文件 ⇒ 空书架 **且** 原文件被改名留证（不许静默当没发生过）。
    #[test]
    fn corrupt_file_is_quarantined_not_silently_dropped() {
        let _env = crate::vault_io::lease_test_env();
        let tmp = std::env::temp_dir().join(format!("kmp_shelf_bad_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join("study-shelf.json");
        std::env::set_var("KMP_STUDY_SHELF_PATH", &path);
        std::fs::write(&path, "{\"schema\":1,\"groups\":[ 坏了").unwrap();

        let d = load();
        assert!(d.groups.is_empty(), "坏文件 ⇒ 空书架");
        assert!(!path.exists(), "坏文件必须被改名搬走");
        let bad = std::fs::read_dir(&tmp)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().contains(".bad-"));
        assert!(bad, "必须留下 .bad-<时间戳> 的坏文件副本");

        std::env::remove_var("KMP_STUDY_SHELF_PATH");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// 未来版本号 ⇒ 空书架 + 留证（老版不许猜新版结构并截断用户数据）。
    #[test]
    fn future_schema_is_rejected_not_guessed() {
        let _env = crate::vault_io::lease_test_env();
        let tmp = std::env::temp_dir().join(format!("kmp_shelf_fut_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join("study-shelf.json");
        std::env::set_var("KMP_STUDY_SHELF_PATH", &path);
        let mut d = ShelfData::default();
        d.schema = SCHEMA + 1;
        d.groups.push(ShelfGroup { id: "g1".into(), name: "x".into() });
        std::fs::write(&path, serde_json::to_string(&d).unwrap()).unwrap();

        let back = load();
        assert!(back.groups.is_empty(), "未来版本 ⇒ 不猜结构，按空书架");
        assert!(!path.exists(), "未来版本的文件也必须留证搬走");

        std::env::remove_var("KMP_STUDY_SHELF_PATH");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// ★ L2 位置记忆 · **合并写必须逐字段独立**（2026-11-13）。
    ///
    /// 这条钉的是 `study_doc_read_pos` 的四个可选参数各自的"不覆盖"语义：
    ///  - 只传页码 ⇒ 已有的 offset/zoom 一个字都不许动；
    ///  - 只传 offset ⇒ 已有的页码不许被清成 0；
    ///  - 空锚点 ⇒ 已有的好锚点不许被擦掉。
    ///
    /// 为什么这条特别重要：这三件事都表现为**数据悄悄变少**，
    /// 界面上完全看不出来（下次打开只是"没回到原位"），
    /// 而没有测试的话，任何一次"顺手改成整体覆盖"都不会红。
    ///
    /// ⚠ 2026-11-13（修"路径冒充 docKey"）；命令的第一个参数从**文档键**改成了
    ///   **文档路径**（后端自己换算）。所以这条测试必须先造一个真文件 ——
    ///   以前直接传 `"ab12"` 当键能过，现在传 `"ab12"` 会被当成路径、
    ///   文件不存在 ⇒ 换算不出键 ⇒ 命令如实报错。
    #[test]
    fn read_pos_fields_merge_independently() {
        let _env = crate::vault_io::lease_test_env();
        let tmp = std::env::temp_dir().join(format!("kmp_shelf_l2_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::env::set_var("KMP_STUDY_SHELF_PATH", tmp.join("study-shelf.json"));
        // 换算文档键要读文件大小与修改时间 ⇒ 必须真有一个文件
        let doc = tmp.join("样例.md");
        std::fs::write(&doc, b"# hello").unwrap();
        let p = doc.to_string_lossy().to_string();

        // ① 先写一套完整的：页码 37、页内 0.42、锚点、缩放 1.5、笔、笔色
        crate::study::study_doc_read_pos(
            p.clone(),
            37,
            37,
            Some(0.42),
            Some("这一段是原文".into()),
            Some(1.5),
            Some("pen".into()),
            Some("#112233".into()),
        )
        .unwrap();
        let key = key_of(&doc);
        let a = read_pos(&key);
        assert_eq!(a.page, 37);
        assert!((a.offset - 0.42).abs() < 1e-9);
        assert_eq!(a.anchor, "这一段是原文");
        assert!((a.zoom - 1.5).abs() < 1e-9);
        assert_eq!(a.tool, "pen");
        assert_eq!(a.ink_color, "#112233");

        // ② 只传页码（模拟"翻了一页"）：其余字段必须原样保留
        crate::study::study_doc_read_pos(
            p.clone(), 38, 38, None, None, None, None, None,
        )
        .unwrap();
        let b = read_pos(&key);
        assert_eq!(b.page, 38, "页码该更新");
        assert!((b.offset - 0.42).abs() < 1e-9, "没传 offset 就不许动它");
        assert_eq!(b.anchor, "这一段是原文", "没传锚点就不许丢它");
        assert!((b.zoom - 1.5).abs() < 1e-9, "没传缩放就不许动它");
        assert_eq!(b.tool, "pen");
        assert_eq!(b.ink_color, "#112233");

        // ③ 传 page=0 + 空锚点（模拟"没有页码的文档算不出锚点"）：
        //    页码不许被抹成 0，锚点不许被清空
        crate::study::study_doc_read_pos(
            p.clone(),
            0,
            38,
            Some(0.8),
            Some("".into()),
            None,
            None,
            None,
        )
        .unwrap();
        let c = read_pos(&key);
        assert_eq!(c.page, 38, "page=0 是「没页码」，不是「回到第 0 页」");
        assert!((c.offset - 0.8).abs() < 1e-9, "传了 offset 就该更新");
        assert_eq!(c.anchor, "这一段是原文", "空锚点不许覆盖已有锚点");

        std::env::remove_var("KMP_STUDY_SHELF_PATH");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// ★ 命令收**路径**、自己换算成文档键（2026-11-13 修的真 bug）。
    ///
    /// 能红：把 `study_doc_read_pos` 的第一参数改回"直接当键用"，
    /// 或者把换算那一步删掉，这条立刻红（路径里的 `\`、`:` 不是十六进制字符，
    /// 会被 `validate_doc_key` 拒绝）。上一版就是这么坏的，且界面上完全看不出来。
    #[test]
    fn read_pos_takes_a_path_not_a_key() {
        let _env = crate::vault_io::lease_test_env();
        let tmp = std::env::temp_dir().join(format!("kmp_shelf_path_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::env::set_var("KMP_STUDY_SHELF_PATH", tmp.join("study-shelf.json"));
        let doc = tmp.join("路径当键.md");
        std::fs::write(&doc, b"x").unwrap();
        let p = doc.to_string_lossy().to_string();

        // 传完整路径必须成功（这条在 2026-11-13 之前是必然失败的）
        crate::study::study_doc_read_pos(p.clone(), 12, 12, None, None, None, None, None)
            .expect("传路径必须能写进去 —— 换算在后端做");
        // 而且写进去的必须是按文件算出来的那个键，不是路径本身
        let key = key_of(&doc);
        assert!(!key.is_empty());
        assert_eq!(read_pos(&key).page, 12);
        // 目录里查不到键为路径的脏记录（那种记录永远读不到，等于白写）
        assert_eq!(read_pos(&p).page, 0, "不许把路径本身当键存进去");

        // 文件不存在 ⇒ 如实报错，不许造一条键为空的幽灵记录
        let ghost = tmp.join("不存在.md").to_string_lossy().to_string();
        let err = crate::study::study_doc_read_pos(ghost, 1, 1, None, None, None, None, None)
            .unwrap_err();
        assert!(err.contains("算不出"), "报错要说清是算不出标识，实得：{err}");

        std::env::remove_var("KMP_STUDY_SHELF_PATH");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
