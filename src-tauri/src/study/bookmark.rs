//! KMP 学习区 · **书签**（批 2-C，2026-11-13）
//!
//! ── 一句话 ────────────────────────────────────────────────────────────────
//! 用户在某一页 / 某一段摁一下，记一条"回头要看这里"，之后从目录面板里点回去。
//!
//! ── 为什么落成侧车文件而不是数据库 ──────────────────────────────────────────
//! 与 `annot.rs` 同一个理由：书签天然属于**这一份文档**，把它塞进 DB 要新增表 +
//! 迁移，而本项目的迁移数是**被断言钉住的**（`migrations.rs` 里那条
//! `assert_eq!(biz.len(), 13)`）。为一个纯派生的东西动迁移，收益与风险不成比例。
//! ⇒ 与 `pages_cache` / `ocr::cache` / `annot` **同一套键法**。
//!
//! ── 键法必须**复用** `ocr::cache::doc_key`（不许另写一份）─────────────────────
//! `doc_key = sha1(前 1 MiB 字节 + "|" + 文件大小)`。另写一份的后果是
//! 「同一份文档两套键」：书签写进 A 键、读的时候按 B 键找 ⇒ **什么都找不到，
//! 而且不报错**（本项目最忌讳的静默失效）。
//!
//! ── 一条书签记什么 ────────────────────────────────────────────────────────
//! `id` / `label` / `page` / `offset` / `anchor` / `created_at`。
//!   · 分页文档（PDF/Word/幻灯片）：靠 `page` + 页内 `offset`；
//!   · 连续滚动文档（md/网页/纯文本）：`page = 0`，靠整篇 `offset` + 段落 `anchor`。
//! 这与**位置记忆**（`shelf.rs::ShelfEntry` 的 `read_*` 那一组）是同一套口径 ——
//! 刻意共用一套，因为"跳回书签"和"跳回上次读到哪"本质是同一件事，
//! 写成两套坐标迟早会出现"位置记忆能找回、书签找不回"这种荒唐情况。
//!
//! ── 目录布局 ──────────────────────────────────────────────────────────────
//! `<root>/<doc_key>/v<SCHEMA>/bookmarks.json`
//! root 默认 `app_data/study-bookmark`，自检隔离用 `KMP_STUDY_BOOKMARK_ROOT` 覆盖。

use std::path::{Path, PathBuf};

/// 书签 schema。**改它 = 把所有既有书签判为失效**（目录名里带它）。
///
/// 什么时候该改：坐标语义变了（比例 → 像素）、字段含义变了。
/// 不该改：只是想重跑一遍（那不是缓存，那是用户的笔记）。
pub const SCHEMA: u32 = 1;

/// 书签名最多多少字。与 `shelf::MAX_GROUP_NAME_CHARS`（24）不是一个量级：
/// 分组名是"目录名"，书签名是"一句话"，后者可以长一些。
pub const MAX_LABEL_CHARS: usize = 60;

/// 一本书最多多少条书签。
///
/// 500 是"够用且不会让面板卡住"的折中：面板一次只画 200 行
/// （`panel.ts::OUTLINE_BATCH`），500 条远超任何人手动加的量。
/// 上限存在的真正理由是**防手滑/防脚本**：没有上限时一个循环能写出几万条，
/// 下次打开面板就是几秒白屏。
pub const MAX_BOOKMARKS: usize = 500;

/// 书签根目录。自检隔离用 `KMP_STUDY_BOOKMARK_ROOT` 覆盖。
pub fn root() -> PathBuf {
    match std::env::var_os("KMP_STUDY_BOOKMARK_ROOT") {
        Some(v) => PathBuf::from(v),
        None => crate::kmp_dirs::app_data_dir().join("study-bookmark"),
    }
}

/// 该文档的书签目录：`<root>/<doc_key>/v<SCHEMA>/`。
pub fn doc_dir(doc_path: &Path) -> Result<PathBuf, String> {
    let key = crate::study::ocr::cache::doc_key(doc_path)?;
    Ok(root().join(key).join(format!("v{SCHEMA}")))
}

fn file_of(doc_path: &Path) -> Result<PathBuf, String> {
    Ok(doc_dir(doc_path)?.join("bookmarks.json"))
}

/// 一条书签（落盘 JSON 的线上形状）。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Bookmark {
    pub id: String,
    /// 用户给的名字。空串 = 还没起名，前端显示一个按位置生成的名字
    /// （"第 12 页" / "读到 63% 附近"）——**由前端生成**，不落盘，
    /// 这样位置变了它跟着变，而且不占存档。
    pub label: String,
    /// 第几页（`0` = 这份文档没有"页"这个概念）。
    pub page: u32,
    /// 页内比例（分页文档）或整篇比例（连续滚动文档），`0.0 ~ 1.0`。
    pub offset: f64,
    /// 段落锚点（连续滚动文档用；分页文档为空）。
    pub anchor: String,
    pub created_at: i64,
}

impl Default for Bookmark {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            page: 0,
            offset: 0.0,
            anchor: String::new(),
            created_at: 0,
        }
    }
}

/// 一份文档的书签文件（落盘形状）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BookmarkFile {
    pub schema: u32,
    pub doc_key: String,
    pub items: Vec<Bookmark>,
}

impl Default for BookmarkFile {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            doc_key: String::new(),
            items: Vec::new(),
        }
    }
}

fn now_ms() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(_) => 0,
    }
}

/// 规范化：夹比例、压空白、去重 id、按位置排序。
///
/// 为什么排序放在这里而不是加书签时：**用户可能在不同时间加，但想看到的是
/// "按书里顺序排"**（就像书里夹的书签签，翻书时是从前往后遇到的）。
/// 按 `created_at` 排会让第 3 章的书签跑到第 1 章前面，很反直觉。
fn normalize(mut f: BookmarkFile) -> BookmarkFile {
    f.schema = SCHEMA;
    f.items.truncate(MAX_BOOKMARKS);
    for b in &mut f.items {
        b.label = crate::study::shelf::clamp_chars(b.label.trim(), MAX_LABEL_CHARS);
        b.anchor = crate::study::shelf::clamp_anchor(&b.anchor);
        if !b.offset.is_finite() {
            b.offset = 0.0;
        }
        b.offset = b.offset.clamp(0.0, 1.0);
        if b.page > 100_000 {
            b.page = 0;
        }
    }
    // 按"在书里出现的先后"排：先页、再页内偏移。
    f.items.sort_by(|a, b| {
        a.page
            .cmp(&b.page)
            .then(a.offset.partial_cmp(&b.offset).unwrap_or(std::cmp::Ordering::Equal))
            .then(a.created_at.cmp(&b.created_at))
    });
    f
}

/// 读一份文档的书签。文件不存在 ⇒ 空（**不是错误**：还没加过书签是正常状态）。
///
/// 读到的文件若不是合法 JSON ⇒ 报错，不静默返回空。
/// 静默返回空的后果是"书签全丢了"伪装成"还没加过"，而用户没有任何线索。
pub fn load(doc_path: &Path) -> Result<BookmarkFile, String> {
    let key = crate::study::ocr::cache::doc_key(doc_path)?;
    let p = file_of(doc_path)?;
    if !p.is_file() {
        return Ok(BookmarkFile {
            schema: SCHEMA,
            doc_key: key,
            items: Vec::new(),
        });
    }
    let txt = std::fs::read_to_string(&p)
        .map_err(|e| format!("读书签失败（{}）: {e}", p.display()))?;
    let parsed: BookmarkFile = serde_json::from_str(&txt)
        .map_err(|e| format!("书签文件损坏（{}）: {e}", p.display()))?;
    // schema 不一致不报错、只提示：书签是用户的笔记，宁可多给一次也不许整份丢掉。
    // 具体做法是把能认的字段读出来（serde default 已经兜住了），另外**留个字段**
    // 告诉前端"这份书签来自旧版本"。本轮只有 SCHEMA=1，这条分支先只写不读取。
    let mut out = normalize(parsed);
    out.doc_key = key;
    Ok(out)
}

/// 原子写（`*.tmp` + rename），校验 schema 与 docKey。
pub fn save(doc_path: &Path, data: &BookmarkFile) -> Result<(), String> {
    let key = crate::study::ocr::cache::doc_key(doc_path)?;
    let mut d = data.clone();
    d.schema = SCHEMA;
    d.doc_key = key;
    let body = serde_json::to_string_pretty(&d).map_err(|e| format!("书签序列化失败: {e}"))?;
    let p = file_of(doc_path)?;
    let dir = p.parent().ok_or("书签路径无父目录")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("建书签目录失败: {e}"))?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, body.as_bytes()).map_err(|e| format!("写书签失败: {e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("书签改名失败: {e}"))?;
    Ok(())
}

/// 列出一份文档的全部书签（已按书里顺序排好）。
pub fn list(doc_path: &Path) -> Result<Vec<Bookmark>, String> {
    Ok(load(doc_path)?.items)
}

/// 加一条书签，返回它（带后端生成的 id 与时间）。
///
/// `label` 允许为空 —— 空标签由前端按位置生成显示名，用户想改名再改。
/// **这里不做"是不是重复了"的判断**：同一页加两次是合法的
/// （用户可能在那一页做了两处不同的记号）。真要合并是 UI 的事，不是存档的事。
pub fn add(
    doc_path: &Path,
    page: u32,
    offset: f64,
    anchor: &str,
    label: &str,
) -> Result<Bookmark, String> {
    let mut f = load(doc_path)?;
    if f.items.len() >= MAX_BOOKMARKS {
        return Err(format!("一本书最多 {MAX_BOOKMARKS} 条书签（先删掉一些再加）"));
    }
    let at = now_ms();
    // id 用"时间戳 + 冲突时递增"，不引随机数库：书签量级小，同一毫秒撞两次时
    // 加个后缀就够了，且 id 可读（出问题能一眼看出是什么时候加的）。
    let mut id = format!("b{at}");
    let mut n = 1;
    while f.items.iter().any(|b| b.id == id) {
        n += 1;
        id = format!("b{at}_{n}");
    }
    let b = Bookmark {
        id,
        label: crate::study::shelf::clamp_chars(label.trim(), MAX_LABEL_CHARS),
        page: if page > 100_000 { 0 } else { page },
        offset: if offset.is_finite() { offset.clamp(0.0, 1.0) } else { 0.0 },
        anchor: crate::study::shelf::clamp_anchor(anchor),
        created_at: at,
    };
    f.items.push(b.clone());
    f = normalize(f);
    save(doc_path, &f)?;
    // normalize 会按位置重排 ⇒ 用 id 找回"刚加的那条"再返回，
    // 不能直接返回 `b`：如果 pre-normalize 的 label/anchor 被夹过，两者就不一致了。
    Ok(f.items.iter().find(|x| x.id == b.id).cloned().unwrap_or(b))
}

/// 改名。`label` 传空串 = 恢复成"按位置自动生成"的显示名。
pub fn rename(doc_path: &Path, id: &str, label: &str) -> Result<(), String> {
    let mut f = load(doc_path)?;
    let found = f.items.iter_mut().find(|b| b.id == id);
    let Some(b) = found else {
        return Err("这条书签已经不在（可能刚被删掉）".into());
    };
    b.label = crate::study::shelf::clamp_chars(label.trim(), MAX_LABEL_CHARS);
    save(doc_path, &f)
}

/// 删一条。找不到 ⇒ 报错（**不静默成功**：静默成功会让"点了删除没反应"变常态）。
pub fn remove(doc_path: &Path, id: &str) -> Result<(), String> {
    let mut f = load(doc_path)?;
    let before = f.items.len();
    f.items.retain(|b| b.id != id);
    if f.items.len() == before {
        return Err("这条书签已经不在（可能刚被删掉）".into());
    }
    save(doc_path, &f)
}

// ─────────────────────────────────────────────────────────────
// Tauri 命令
// ─────────────────────────────────────────────────────────────

/// 列出一份文档的全部书签。
///
/// ⚠ 参数是**路径**不是文档键（2026-11-13 修的那个 bug 的教训）：
/// 前端手里只有路径，换算在后端做，且只做一处（`ocr::cache::doc_key`）。
#[tauri::command(async)]
pub fn study_bookmark_list(doc_path: String) -> Result<Vec<Bookmark>, String> {
    list(Path::new(&doc_path))
}

/// 加一条书签。
#[tauri::command(async)]
pub fn study_bookmark_add(
    doc_path: String,
    page: u32,
    offset: f64,
    anchor: String,
    label: String,
) -> Result<Bookmark, String> {
    add(Path::new(&doc_path), page, offset, &anchor, &label)
}

/// 给一条书签改名。
#[tauri::command(async)]
pub fn study_bookmark_rename(doc_path: String, id: String, label: String) -> Result<(), String> {
    rename(Path::new(&doc_path), &id, &label)
}

/// 删一条书签。
#[tauri::command(async)]
pub fn study_bookmark_remove(doc_path: String, id: String) -> Result<(), String> {
    remove(Path::new(&doc_path), &id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⚠ 这些用例都要改**进程级**环境变量 `KMP_STUDY_BOOKMARK_ROOT`，而 `cargo test`
    /// 默认多线程并行跑同一进程 —— 不加锁就会互相踩（症状：断言拿到另一个用例
    /// 设的根目录，看起来像"代码有 bug"）。约定与 `pages_cache` / `ocr::cache` / `annot` 一致。
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_env() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kmp-bookmark-test-{tag}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn doc(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("kmp-bookmark-doc-{tag}.pdf"));
        std::fs::write(&p, format!("%PDF-1.4 bookmark {tag}").as_bytes()).unwrap();
        p
    }

    /// 一个用例一个根目录：`KMP_STUDY_BOOKMARK_ROOT` 指到用例自己的 tmp。
    fn setup(tag: &str) -> (std::sync::MutexGuard<'static, ()>, PathBuf) {
        let g = lock_env();
        let d = tmp(tag);
        std::env::set_var("KMP_STUDY_BOOKMARK_ROOT", &d);
        (g, d)
    }

    #[test]
    fn add_list_remove_roundtrip() {
        let (_g, _d) = setup("roundtrip");
        let p = doc("roundtrip");
        assert_eq!(list(&p).unwrap(), Vec::new(), "还没加过 ⇒ 空，不是错误");

        let a = add(&p, 12, 0.42, "", "第二章要点").unwrap();
        assert_eq!(a.page, 12);
        assert!((a.offset - 0.42).abs() < 1e-9);
        assert_eq!(a.label, "第二章要点");
        assert!(a.created_at > 0);

        let b = add(&p, 3, 0.1, "", "").unwrap();
        // 按书里顺序排：第 3 页那条在前。
        let got = list(&p).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].id, b.id, "按位置排序，第 3 页在前");
        assert_eq!(got[1].id, a.id);

        remove(&p, &a.id).unwrap();
        let after = list(&p).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, b.id);

        // 删不存在的必须报错（静默成功会让"点了没反应"变常态）。
        assert!(remove(&p, "nope").is_err());
    }

    #[test]
    fn rename_and_empty_label_means_auto() {
        let (_g, _d) = setup("rename");
        let p = doc("rename");
        let a = add(&p, 5, 0.0, "", "").unwrap();
        assert_eq!(a.label, "", "没给名字 ⇒ 空串，由前端按位置生成显示名");

        rename(&p, &a.id, "重点公式").unwrap();
        assert_eq!(list(&p).unwrap()[0].label, "重点公式");

        // 改回空串 = 恢复自动命名。
        rename(&p, &a.id, "").unwrap();
        assert_eq!(list(&p).unwrap()[0].label, "");

        assert!(rename(&p, "nope", "x").is_err());
    }

    #[test]
    fn bookmarks_survive_reload_and_keep_doc_key() {
        let (_g, _d) = setup("survive");
        let p = doc("survive");
        add(&p, 7, 0.5, "这一段是原文", "记为书签").unwrap();
        // 重新 load（模拟关掉程序再开）：数据必须还在，且 docKey 与文件对得上。
        let f = load(&p).unwrap();
        assert_eq!(f.items.len(), 1);
        assert_eq!(f.items[0].anchor, "这一段是原文");
        assert_eq!(f.doc_key, crate::study::ocr::cache::doc_key(&p).unwrap());
        assert_eq!(f.schema, SCHEMA);
    }

    #[test]
    fn two_documents_do_not_share_bookmarks() {
        let (_g, _d) = setup("twodocs");
        let a = doc("two-a");
        let b = doc("two-b");
        add(&a, 1, 0.0, "", "A 的书签").unwrap();
        assert_eq!(list(&a).unwrap().len(), 1);
        assert_eq!(list(&b).unwrap().len(), 0, "另一本书不许看到别人的书签");
        // 反过来加一条，两边各自独立。
        add(&b, 2, 0.0, "", "B 的书签").unwrap();
        assert_eq!(list(&a).unwrap()[0].label, "A 的书签");
        assert_eq!(list(&b).unwrap()[0].label, "B 的书签");
    }

    #[test]
    fn bad_values_are_clamped_not_saved() {
        let (_g, _d) = setup("clamp");
        let p = doc("clamp");
        // 偏移超界、标签超长、锚点带换行 ⇒ 全部夹到合法范围。
        let long = "字".repeat(MAX_LABEL_CHARS + 30);
        let a = add(&p, 1, 7.5, "第一行\n第二行", &long).unwrap();
        assert!((a.offset - 1.0).abs() < 1e-9, "offset 夹到 1.0");
        assert_eq!(a.label.chars().count(), MAX_LABEL_CHARS);
        assert!(!a.anchor.contains('\n'), "锚点不许带换行");
        let b = add(&p, 1, -3.0, "", "").unwrap();
        assert!((b.offset - 0.0).abs() < 1e-9, "负的 offset 夹到 0.0");
    }

    #[test]
    fn too_many_bookmarks_is_refused() {
        let (_g, _d) = setup("cap");
        let p = doc("cap");
        // 直接写满上限（不循环调 add，那会写 500 次盘）。
        let mut f = load(&p).unwrap();
        for i in 0..MAX_BOOKMARKS {
            f.items.push(Bookmark {
                id: format!("x{i}"),
                label: String::new(),
                page: (i as u32) + 1,
                offset: 0.0,
                anchor: String::new(),
                created_at: 1,
            });
        }
        save(&p, &f).unwrap();
        let err = add(&p, 1, 0.0, "", "").unwrap_err();
        assert!(err.contains("最多"), "上限必须如实报出来，实际：{err}");
    }

    #[test]
    fn corrupt_file_is_an_error_not_an_empty_list() {
        let (_g, _d) = setup("corrupt");
        let p = doc("corrupt");
        add(&p, 1, 0.0, "", "x").unwrap();
        // 把文件写坏：必须报错，不能当成"还没加过书签"（那会把用户的书签悄悄抹掉）。
        let f = file_of(&p).unwrap();
        std::fs::write(&f, b"{ not json").unwrap();
        let err = load(&p).unwrap_err();
        assert!(err.contains("损坏"), "实际：{err}");
    }

    #[test]
    fn wire_shape_is_pinned() {
        let (_g, _d) = setup("wire");
        let p = doc("wire");
        let a = add(&p, 9, 0.25, "锚点", "名字").unwrap();
        let v = serde_json::to_value(&a).unwrap();
        let obj = v.as_object().unwrap();
        // 线上形状（camelCase）。TS 侧 `Bookmark` 必须逐个对上。
        for k in ["id", "label", "page", "offset", "anchor", "createdAt"] {
            assert!(obj.contains_key(k), "线上缺字段 {k}：{v}");
        }
        assert_eq!(obj.len(), 6, "多出字段说明有人加了东西没说：{v}");
        assert_eq!(v["createdAt"].as_i64().unwrap(), a.created_at);
    }
}
