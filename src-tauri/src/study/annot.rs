//! KMP 学习区 · **手写批注侧车文件**（重构步骤 3）
//!
//! ── 为什么是「文档侧车」而不是数据库 ────────────────────────────────────
//! 批注天然属于**这一份文档**，不是属于"某张卡"。把它塞进 DB 要新增表 + 迁移，
//! 而本项目的迁移数是**被断言钉住的**（`migrations.rs`：`assert_eq!(biz.len(), 13)`）——
//! 为了一个纯派生的东西去动迁移，收益与风险不成比例。
//! ⇒ 落成侧车文件，与 `pages_cache` / `ocr::cache` **同一套键法**。
//!
//! ── 键法必须**复用** `ocr::cache::doc_key`（不许另写一份）─────────────────
//! `doc_key = sha1(前 1 MiB 字节 + "|" + 文件大小)`。
//! 另写一份的后果是「同一份文档两套键」：批注写进 A 键、读的时候按 B 键找 ⇒
//! **什么都找不到，而且不报错**（正是本项目最忌讳的静默失效）。
//!
//! ── 坐标一律**页内比例** `[0,1]`，不存屏幕像素 ──────────────────────────
//! 页盒尺寸在打开后仍会被改写（`lazy.ts::paintImage` 会按源像素重写
//! `width/height`）⇒ 像素坐标会立刻失效。比例坐标天然跟随。
//! **笔宽也归一化**（相对页宽），否则缩放后笔画会粗细不一。
//!
//! ── 目录布局 ────────────────────────────────────────────────────────────
//! `<root>/<doc_key>/v<SCHEMA>/<page:05>.json`
//! root 默认 `app_data/study-annot`，自检隔离用 `KMP_STUDY_ANNOT_ROOT` 覆盖
//! （与 `pages_cache` 的 `KMP_STUDY_PAGES_ROOT` 同一手法）。

use std::path::{Path, PathBuf};

/// 批注 schema。**改它 = 把所有既有批注判为失效**（目录名里带它）。
///
/// 什么时候该改：坐标语义（比例 → 像素）、字段含义变了。
/// 不该改：只是想重跑一遍（那不是缓存）。
pub const SCHEMA: u32 = 1;

/// 批注根目录。自检隔离用 `KMP_STUDY_ANNOT_ROOT` 覆盖。
pub fn root() -> PathBuf {
    match std::env::var_os("KMP_STUDY_ANNOT_ROOT") {
        Some(v) => PathBuf::from(v),
        None => crate::kmp_dirs::app_data_dir().join("study-annot"),
    }
}

/// 该文档的批注目录：`<root>/<doc_key>/v<SCHEMA>/`。
pub fn dir_for(doc_path: &Path) -> Result<PathBuf, String> {
    let key = crate::study::ocr::cache::doc_key(doc_path)?;
    Ok(root().join(key).join(format!("v{SCHEMA}")))
}

fn page_file(doc_path: &Path, page: u32) -> Result<PathBuf, String> {
    Ok(dir_for(doc_path)?.join(format!("{page:05}.json")))
}

/// 一条笔迹（页内比例坐标）。
///
/// `tool` 是**真正落盘的笔工具**：`pen`（普通笔）或 `marker`（荧光笔，半透明）。
/// 橡皮不落盘 —— 它是**操作**（整条擦除），不是一种笔迹。
///
/// 2026-11-14 批 4：`tool` 从"恒为 pen"扩展成 pen/marker，并新增 `pressures`。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stroke {
    pub id: String,
    pub tool: String,
    pub color: String,
    /// 归一化笔宽：相对**页宽**的比例（例 0.004 ≈ 500px 页宽下的 2px）。
    pub width: f64,
    /// 折线顶点，`x,y ∈ [0,1]`。
    pub points: Vec<[f64; 2]>,
    /// 每个顶点的压力（0..1，与 `points` 逐点对齐）。`None` = 这一笔没有压力数据。
    ///
    /// ── 为什么是 `Option` 而不是 `Vec` ─────────────────────────────────────
    /// 老存档（2026-11-14 之前）没有这个字段、鼠标画的笔迹也没有。用 `Vec` 的话
    /// "没有"和"全是 0"无法区分，渲染侧会把整条笔迹画成最细的一根线。
    ///
    /// ── 为什么不加 `skip_serializing_if` ───────────────────────────────────
    /// 加了之后 `None` 时键会整个消失，而跨端对账判据
    /// （`stroke_matches_ts_interface`）比的是**键集**，键一消失就变红。
    /// 存成 `"pressures": null` 体积可忽略（每笔几十字节）。
    #[serde(default)]
    pub pressures: Option<Vec<f64>>,
}

/// 一条套索（步骤 4 才产出；本步只保证字段/往返成立）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lasso {
    pub id: String,
    #[serde(default)]
    pub polygon: Vec<[f64; 2]>,
    #[serde(default)]
    pub created_at: u64,
    /// 步骤 4 出卡后回填（本步为 null）。
    #[serde(default)]
    pub card_anchor: Option<String>,
    #[serde(default)]
    pub card_code: Option<String>,
}

/// 一个**可编辑文本框**（2026-11-15 批 9 新增）。
///
/// ── 为什么坐标是「页内比例」而不是像素 ─────────────────────────────────
/// 与 `Stroke.points` 完全同一条理由（见文件头）：页盒尺寸在打开后仍会被改写，
/// 而且用户随时会缩放 / 进全屏。像素坐标在 130% 或全屏下会跑到别的地方去，
/// 比例坐标天然跟随。
///
/// ── 为什么 `w/h` 也是比例，而不是像素宽高 ──────────────────────────────
/// 用户调的是一个「框在纸上占多大」，不是"多少设备像素"。存比例 ⇒ 缩放时框
/// **和纸一起变大**，文字也跟着变 —— 这正是"贴在纸上的一张便签"该有的行为。
///
/// ── `text` 只存纯文本，不存 HTML ────────────────────────────────────────
/// 输入控件是 `textarea`（原生），里面本来就只可能是纯文本。存 HTML 会引入
/// 一条"谁来净化"的问题，而本项目没有任何 HTML 净化设施 ⇒ 宁可只有纯文本。
///
/// ── 为什么字段名全是单词，却仍然写 `rename_all = "camelCase"` ────────────
/// 今天没有多词字段，但**以后加**（比如 `fontSize`）时若忘了这行，线上就会
/// 冒出 `font_size`，而 `assert_keys` 的"不许出现下划线"会立刻红。
/// 留着这一行等于把纪律提前钉在结构体上，成本是零。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextBox {
    pub id: String,
    /// 左上角 x，`[0,1]`，相对**页宽**。
    pub x: f64,
    /// 左上角 y，`[0,1]`，相对**页高**。
    pub y: f64,
    /// 宽，`[0,1]`，相对**页宽**。
    pub w: f64,
    /// 高，`[0,1]`，相对**页高**。
    pub h: f64,
    /// 外观预设 id（`plain` / `solid` / `dashed` / `bar` / `card` / `sticky` /
    /// `shadow` / `dark` 之一）。**存 id 不存 CSS** —— 否则以后改配色，老存档
    /// 会永远停在旧配色上（而且是"只有老框怪"这种最难查的差异）。
    pub style: String,
    /// 内容（纯文本，可多行）。
    pub text: String,
    /// 这个框"贴在正文的哪句话上"（批 11 · 2026-11-15）。
    ///
    /// ── 为什么光有 `x/y` 不够（master 报"框位置闪动、和页面对不上"）────
    /// `y` 是**相对页高**的比例。PDF 一页就是真的一页，比例稳定；但 md / txt /
    /// docx 这类**连续滚动文档整篇只算一页**（`HTML_DOC_PAGE`），页高就是整篇
    /// 文章的高度 —— 实测一份 md 是 22495px。于是 `y = 0.149` 表示"从文章顶
    /// 往下 3352px"，而用户心里想的是"贴在这一段旁边"。
    /// 只要文档高度变一点（图片加载完、缩放、换窗口宽度导致折行变化），
    /// 同一个比例就落到别的段落上 —— 这就是"闪动"。
    ///
    /// 所以新增一句**原文锚点**：定位时先按原文找回那一行，再按 `dy` 微调。
    /// 空串 = 没取到锚点（PDF 页本来就不需要，或准星落在空白上），
    /// 此时行为退回纯粹按比例 —— 与老存档完全一致。
    #[serde(default)]
    pub anchor: String,
    /// 框顶边相对**锚点那一行**顶边的距离，单位是**页宽的比例**。
    ///
    /// 为什么用页宽当尺子：本项目所有"跟纸一起缩放的长度"都以页宽为准
    /// （`overlay.ts` 里框高就是按页宽折算的）。用页高的话，连续滚动文档的
    /// 页高有 2 万多像素，一个 0.001 的误差就是 22px。
    #[serde(default)]
    pub dy: f64,
}

/// 一个**可以拖、可以缩、可以转的图片**（2026-11-15 批 9 新增）。
///
/// ── 为什么只存文件名/路径，不存图片字节 ─────────────────────────────────
/// 一张 2MB 的图 base64 之后约 2.7MB，而这一页的 JSON 每次拖一下、打一个字
/// 都要整份重写（`save` 是原子写整个文件）。把字节塞进来，等于每敲一个键
/// 写 2.7MB —— 用不了几分钟就把盘写满，而且每一次都可能有半秒卡顿。
/// 所以图片走**已有的内容寻址媒体目录**（`study::images::materialize_bytes`
/// 按 sha1 落 `study_root()/media/<hash>.<ext>`），这里只记那个路径。
/// 顺带得到两个好处：同内容的两张图自动共用一份文件；换文档也能读到。
///
/// ── 为什么坐标仍是「页内比例」 ──────────────────────────────────────────
/// 与 `TextBox` 完全同一条理由（见上）。额外一点：图片的**宽**用比例存，
/// **高按原图宽高比算**（不存 h）—— 存了 h 就等于允许把图拉扁，
/// 而"图片被拉变形"通常是用户手滑，不是本意。要改形状应该是裁切功能的事。
///
/// ── `rot` 单位是**度**，不是弧度 ────────────────────────────────────────
/// CSS `transform: rotate()` 吃的是角度，存弧度每次渲染都要转一遍，
/// 而人眼调的也是"转多少度"。存度数少一次换算 = 少一个出错的地方。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageBox {
    pub id: String,
    /// 中心点 x，`[0,1]`，相对**页宽**。
    ///
    /// ⚠ 图片用**中心点**而不是左上角：旋转是绕中心转的，若存左上角，
    ///   转 90° 之后整张图会甩出去一大截（左上角不在旋转中心上）。
    pub x: f64,
    /// 中心点 y，`[0,1]`，相对**页高**。
    pub y: f64,
    /// 宽，`[0,1]`，相对**页宽**。
    pub w: f64,
    /// 旋转角（度，顺时针为正，取 `[-180, 180)`）。
    #[serde(default)]
    pub rot: f64,
    /// 媒体文件路径（`study_root()/media/<sha1>.<ext>` 的绝对路径）。
    ///
    /// 与卡片里的 `imagePath` 同一套口径，前端用同一个命令
    /// `study_media_data_url` 换成 data URL 显示（CSP 只允许 `self` + `data:`）。
    pub file: String,
}

/// 一个**标注钉点**：纸上的一颗小图标，点开写一段说明（2026-11-15 批 10 新增）。
///
/// ── 它和文本框的区别，决定了字段为什么这么少 ────────────────────────────
/// 文本框是"一块可以拖动编辑的区域"，钉点是"指向某一处的书签"。所以钉点
/// **只有一个坐标**（它的中心），没有宽高 —— 它在纸上的大小是固定的
/// （屏幕上恒定 24px 左右，不随缩放变大），因为它是"标记"而不是"内容"。
/// 一旦允许它随纸放大，缩到 50% 时它会小到点不中。
///
/// ── 为什么坐标是「页内比例」而不是像素 ──────────────────────────────────
/// 与 `TextBox` / `ImageBox` 完全同一条理由：页面本身会被 `zoom` 缩放、
/// 会被滚走、全屏时会变宽。存像素的话换一个窗口尺寸就全错位了。
///
/// ── `kind` 存 id 不存样式 ───────────────────────────────────────────────
/// 第一版三种：`dot`（小圆点）/ `flag`（旗子）/ `star`（星标）。和 `TextBox.style`
/// 一样存 id，以后改配色/换图标不会让老钉点停在旧外观上；加第四种也不用
/// 改存档格式（未知 id 一律按 `dot` 画，见 `pin.ts`）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    pub id: String,
    /// 中心点 x，`[0,1]`，相对**页宽**。
    pub x: f64,
    /// 中心点 y，`[0,1]`，相对**页高**。
    pub y: f64,
    /// 图标样式 id（`dot` / `flag` / `star` 之一；未知值按 `dot` 画）。
    pub kind: String,
    /// 点开之后显示/编辑的那段文字（纯文本，可多行）。
    #[serde(default)]
    pub text: String,
}

/// 一页的批注（落盘 JSON 的线上形状）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotPage {
    pub schema: u32,
    pub doc_key: String,
    pub page: u32,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub strokes: Vec<Stroke>,
    #[serde(default)]
    pub lassos: Vec<Lasso>,
    /// 可编辑文本框（2026-11-15 批 9）。
    ///
    /// ── 为什么 `#[serde(default)]` 但**不加** `skip_serializing_if` ────────
    /// `default` 让**老存档**（没有这个键）照常读出来，不会报"缺字段"；
    /// 不加 `skip_serializing_if` 是因为跨端对账判据
    /// （`annot_page_wire_shape_is_pinned` / `annot_page_matches_ts_interface`）
    /// 比的是**键集**，键一消失就红。空数组的体积极小。
    #[serde(default)]
    pub textboxes: Vec<TextBox>,
    /// 可拖可缩可转的图片（2026-11-15 批 9）。同 `textboxes` 的 `default` 纪律。
    #[serde(default)]
    pub images: Vec<ImageBox>,
    /// 标注钉点（2026-11-15 批 10）。同 `textboxes` 的 `default` 纪律。
    #[serde(default)]
    pub pins: Vec<Pin>,
    /// 这一页的坐标是不是**从"整篇算一页"的老布局迁移过来的**（阶段 3 · 2026-11-16）。
    ///
    /// ── 它到底在记什么 ──────────────────────────────────────────────────
    /// 值是迁移时用的**页数**；`0` 表示"原生坐标，没迁移过"。
    ///
    /// ── 为什么必须有这么个记号（不能靠"猜"）──────────────────────────────
    /// 阶段 1 之前，md / txt / docx 这类连续文档**整篇只算一页**，批注里的 `y`
    /// 是"占整篇文章高度的比例"。阶段 1A~1C 之后同一份文档变成 N 张固定纸，
    /// 同一个 `y` 就变成"占**一页**高度的比例" —— 不迁移的话，原来散落在文末的
    /// 笔迹会全部挤到第 1 页顶部。
    ///
    /// 迁移只能做一次：把"占整篇的比例"换算成"第几页的第几成"之后，
    /// 再迁一次就会二次缩放，笔迹越迁越歪。而"要不要迁"**没法从坐标本身看出来**
    /// （迁移后的坐标同样是合法的 `[0,1]`），所以必须留一个显式记号。
    /// 放在批注 JSON 里而不是别处，是因为它绑定的是**这份文档的这批批注**：
    /// 文档被删、批注被清，记号一起消失，不会留下"孤儿标记"把新批注挡在门外。
    #[serde(default)]
    pub migrated_from: u32,
}

/// 一页还没写过批注时的**空模板**（`load` 对不存在的页返回它，而不是 Err）。
///
/// ── 为什么返回空模板而不是报错 ──────────────────────────────────────────
/// 阅读页挂载手写层时**每一页都要 load 一次**。不存在就报错的话，用户一进阅读页
/// 就会看到一屏红字（而"还没写过"是完全正常的状态）。
/// 空模板也顺手把 `docKey` 填好，前端不必再算一次键。
pub fn template_json(doc_path: &Path, page: u32) -> Result<String, String> {
    if page == 0 {
        return Err("页码从 1 开始".into());
    }
    let key = crate::study::ocr::cache::doc_key(doc_path)?;
    let v = serde_json::json!({
        "schema": SCHEMA,
        "docKey": key,
        "page": page,
        "updatedAt": 0,
        "strokes": [],
        "lassos": [],
        "textboxes": [],
        "images": [],
        "pins": [],
        "migratedFrom": 0,
    });
    Ok(v.to_string())
}

/// 读一页批注的**原始 JSON 文本**；不存在 ⇒ 空模板。
///
/// 读到的文件若**不是合法 JSON** 就报错（不静默返回空 —— 那会让"批注丢了"
/// 伪装成"还没写过"）。
pub fn load(doc_path: &Path, page: u32) -> Result<String, String> {
    let p = page_file(doc_path, page)?;
    if !p.is_file() {
        return template_json(doc_path, page);
    }
    let txt = std::fs::read_to_string(&p).map_err(|e| format!("读批注失败（第 {page} 页）: {e}"))?;
    // 校验一下：坏文件必须报错，不能当成"空批注"糊过去。
    serde_json::from_str::<AnnotPage>(&txt)
        .map_err(|e| format!("批注文件损坏（第 {page} 页）: {e}"))?;
    Ok(txt)
}

/// 写一页批注（原子写：`*.tmp` + rename）。
///
/// 校验三件事，任一不合法 ⇒ Err（**不静默**）：
///   ① JSON 能反序列化成 `AnnotPage`；
///   ② `schema` 与当前 `SCHEMA` 一致；
///   ③ `docKey` / `page` 与落盘位置一致（防止"把第 5 页的内容写进第 7 页"）。
///
/// 返回真正写入的字节数。
pub fn save(doc_path: &Path, page: u32, json: &str) -> Result<u32, String> {
    if json.trim().is_empty() {
        return Err("批注内容为空".into());
    }
    if page == 0 {
        return Err("页码从 1 开始".into());
    }
    let parsed: AnnotPage =
        serde_json::from_str(json).map_err(|e| format!("批注 JSON 不合法: {e}"))?;
    if parsed.schema != SCHEMA {
        return Err(format!(
            "批注 schema 不匹配：文件 {}，当前 {SCHEMA}",
            parsed.schema
        ));
    }
    if parsed.page != page {
        return Err(format!(
            "批注 page 不匹配：内容第 {} 页，目标第 {page} 页",
            parsed.page
        ));
    }
    let key = crate::study::ocr::cache::doc_key(doc_path)?;
    if parsed.doc_key != key {
        return Err("批注 docKey 与本文件不符（批注属于另一份文档？）".into());
    }

    // 用**规范化后**的序列化结果落盘：字段顺序稳定，便于人眼 diff。
    let body = serde_json::to_string(&parsed).map_err(|e| format!("批注序列化失败: {e}"))?;
    let p = page_file(doc_path, page)?;
    let dir = p.parent().ok_or("批注路径无父目录")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("建批注目录失败: {e}"))?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, body.as_bytes()).map_err(|e| format!("写批注失败: {e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("批注改名失败: {e}"))?;
    Ok(body.len() as u32)
}

/// 这份文档**已有批注**的页码（升序）。无 ⇒ 空数组。
pub fn list(doc_path: &Path) -> Vec<u32> {
    let Ok(dir) = dir_for(doc_path) else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<u32> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
        .filter_map(|e| {
            e.path()
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<u32>().ok())
        })
        .collect();
    out.sort_unstable();
    out
}

// ─────────────────────────────────────────────────────────────
// Tauri 命令
// ─────────────────────────────────────────────────────────────

/// 读一页批注（不存在 ⇒ 空模板；**不返回 Err**）。
#[tauri::command]
pub fn study_annot_load(doc_id: String, page: u32) -> Result<String, String> {
    load(Path::new(&doc_id), page)
}

/// 写一页批注（校验 + 原子写），返回写入字节数。
#[tauri::command]
pub fn study_annot_save(doc_id: String, page: u32, json: String) -> Result<u32, String> {
    save(Path::new(&doc_id), page, &json)
}

/// 这份文档已有批注的页码（升序）。
#[tauri::command]
pub fn study_annot_list(doc_id: String) -> Result<Vec<u32>, String> {
    Ok(list(Path::new(&doc_id)))
}

// Only decode the link fields. A page can contain thousands of ink points.
#[derive(serde::Deserialize)]
struct PageLinks {
    #[serde(default)]
    lassos: Vec<CardLink>,
}

#[derive(serde::Deserialize)]
struct CardLink {
    #[serde(rename = "cardCode")]
    code: Option<String>,
}

fn linked_page(doc: &Path, code: &str) -> Option<u32> {
    list(doc).into_iter().find(|page| {
        let Ok(file) = page_file(doc, *page) else { return false };
        let Ok(raw) = std::fs::read_to_string(file) else { return false };
        serde_json::from_str::<PageLinks>(&raw).is_ok_and(|links| {
            links.lassos.iter().any(|link| link.code.as_deref() == Some(code))
        })
    })
}

/// Look up an existing trace, excluding deleted books and unrelated filesystem paths.
#[tauri::command(async)]
pub fn study_card_source(code: String) -> Result<Option<(String, u32, u32)>, String> {
    if code.trim().is_empty() {
        return Ok(None);
    }
    let mut docs = super::study_docs_list()?;
    docs.sort_by_key(|doc| std::cmp::Reverse(doc.last_read_at));
    for doc in docs {
        if let Some(page) = linked_page(Path::new(&doc.path), &code) {
            return Ok(Some((doc.path, page, doc.last_read_page)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⚠ 这些用例都要改**进程级**环境变量 `KMP_STUDY_ANNOT_ROOT`，而 `cargo test`
    /// 默认多线程并行跑同一进程 —— 不加锁就会互相踩（症状：断言拿到另一个用例
    /// 设的根目录，看起来像"代码有 bug"）。约定与 `pages_cache` / `ocr::cache` 一致。
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_env() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kmp-annot-test-{tag}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn doc(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("kmp-annot-test-doc-{tag}.pdf"));
        std::fs::write(&p, format!("%PDF-1.4 annot {tag}").as_bytes()).unwrap();
        p
    }

    fn page_json(doc_key: &str, page: u32, pts: Vec<[f64; 2]>) -> AnnotPage {
        AnnotPage {
            schema: SCHEMA,
            doc_key: doc_key.into(),
            page,
            updated_at: 1_759_123_456_789,
            strokes: vec![
                Stroke {
                    id: "s_1".into(),
                    tool: "pen".into(),
                    color: "#111".into(),
                    width: 2.0 / 500.0,
                    points: pts,
                    pressures: None,
                },
            ],
            lassos: vec![],
            textboxes: vec![],
            images: vec![],
            pins: vec![],
            migrated_from: 0,
        }
    }

    /// ① 往返一致（含 width 与每个点）。
    #[test]
    fn card_links_require_the_exact_code_and_follow_changes() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_ANNOT_ROOT", tmp("source"));
        let d = doc("source");
        let key = crate::study::ocr::cache::doc_key(&d).unwrap();
        let mut page = page_json(&key, 24, vec![]);
        page.lassos.push(Lasso {
            id: "a".into(),
            polygon: vec![],
            created_at: 0,
            card_anchor: None,
            card_code: Some("code-12".into()),
        });
        save(&d, 24, &serde_json::to_string(&page).unwrap()).unwrap();
        assert_eq!(linked_page(&d, "code-1"), None);
        assert_eq!(linked_page(&d, "code-12"), Some(24));
        page.lassos.clear();
        save(&d, 24, &serde_json::to_string(&page).unwrap()).unwrap();
        assert_eq!(linked_page(&d, "code-12"), None);
    }

    #[test]
    fn roundtrip_is_lossless() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_ANNOT_ROOT", tmp("roundtrip"));
        let d = doc("rt");
        let key = crate::study::ocr::cache::doc_key(&d).unwrap();
        let pts = vec![[0.12, 0.35], [0.13, 0.36], [0.14, 0.4]];
        let page = page_json(&key, 7, pts.clone());
        let json = serde_json::to_string(&page).unwrap();
        let wrote = save(&d, 7, &json).unwrap();
        assert!(wrote > 0);

        let back: AnnotPage = serde_json::from_str(&load(&d, 7).unwrap()).unwrap();
        assert_eq!(back.schema, SCHEMA);
        assert_eq!(back.page, 7);
        assert_eq!(back.doc_key, key);
        assert_eq!(back.strokes.len(), 1);
        assert_eq!(back.strokes[0].width, page.strokes[0].width);
        assert_eq!(back.strokes[0].points, pts);
        let _ = std::fs::remove_dir_all(root());
    }

    /// ② 不存在的页 ⇒ load 返回**空模板**（不是 Err），且模板里 docKey/page 填好。
    #[test]
    fn load_missing_returns_empty_template() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_ANNOT_ROOT", tmp("missing"));
        let d = doc("missing");
        let key = crate::study::ocr::cache::doc_key(&d).unwrap();
        let v: serde_json::Value = serde_json::from_str(&load(&d, 3).unwrap()).unwrap();
        assert_eq!(v["schema"], SCHEMA);
        assert_eq!(v["docKey"], key);
        assert_eq!(v["page"], 3);
        assert_eq!(v["strokes"].as_array().unwrap().len(), 0);
        assert_eq!(v["lassos"].as_array().unwrap().len(), 0);
        // 2026-11-15 批 9：空模板必须**带上** `textboxes` 键。
        // 漏了它的后果不是报错，而是前端 `page.textboxes.map(...)` 抛
        // `Cannot read properties of undefined` —— 用户看到"一进阅读页就白屏"，
        // 而这条断言把"空模板的键集"钉在这里，漏了当场红。
        assert_eq!(v["textboxes"].as_array().unwrap().len(), 0);
        // 2026-11-15 批 9（图片）：同一条纪律 —— 空模板必须带 `images` 键。
        assert_eq!(v["images"].as_array().unwrap().len(), 0);
        // 2026-11-15 批 10（钉点）：同一条纪律 —— 空模板必须带 `pins` 键。
        assert_eq!(v["pins"].as_array().unwrap().len(), 0);
        assert!(list(&d).is_empty());
        let _ = std::fs::remove_dir_all(root());
    }

    /// ③ 非法 JSON / schema 不符 / page 不符 / docKey 不符 ⇒ 一律 Err，且不落盘。
    #[test]
    fn invalid_inputs_are_rejected() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_ANNOT_ROOT", tmp("invalid"));
        let d = doc("invalid");
        let key = crate::study::ocr::cache::doc_key(&d).unwrap();

        assert!(save(&d, 1, "not json at all").is_err());
        assert!(save(&d, 1, "   ").is_err());
        // schema 不符
        let mut p = page_json(&key, 1, vec![[0.1, 0.1]]);
        p.schema = 99;
        assert!(save(&d, 1, &serde_json::to_string(&p).unwrap()).is_err());
        // page 不符（内容第 2 页写进第 1 页）
        let p2 = page_json(&key, 2, vec![[0.1, 0.1]]);
        assert!(save(&d, 1, &serde_json::to_string(&p2).unwrap()).is_err());
        // docKey 不符
        let mut p3 = page_json(&key, 1, vec![[0.1, 0.1]]);
        p3.doc_key = "deadbeef".into();
        assert!(save(&d, 1, &serde_json::to_string(&p3).unwrap()).is_err());
        // 页码 0
        assert!(save(&d, 0, "{}").is_err());
        // 以上全部失败 ⇒ 一个文件都没落
        assert!(list(&d).is_empty(), "非法输入不许落盘");
        let _ = std::fs::remove_dir_all(root());
    }

    /// ④ list 升序，且不认识的命名不进清单。
    #[test]
    fn list_is_sorted_ascending() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_ANNOT_ROOT", tmp("list"));
        let d = doc("list");
        let key = crate::study::ocr::cache::doc_key(&d).unwrap();
        for p in [12u32, 3, 40, 7] {
            let page = page_json(&key, p, vec![[0.1, 0.1]]);
            save(&d, p, &serde_json::to_string(&page).unwrap()).unwrap();
        }
        assert_eq!(list(&d), vec![3, 7, 12, 40]);
        // 混进一个非页码命名 ⇒ 不许进清单
        let dir = dir_for(&d).unwrap();
        std::fs::write(dir.join("cover.json"), b"{}").unwrap();
        assert_eq!(list(&d), vec![3, 7, 12, 40]);
        let _ = std::fs::remove_dir_all(root());
    }

    /// ⑤ 同一页写两次 ⇒ 后写覆盖前写（原子写不留半个文件）。
    #[test]
    fn second_save_overwrites_first() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_ANNOT_ROOT", tmp("overwrite"));
        let d = doc("overwrite");
        let key = crate::study::ocr::cache::doc_key(&d).unwrap();

        let one = page_json(&key, 5, vec![[0.1, 0.1]]);
        save(&d, 5, &serde_json::to_string(&one).unwrap()).unwrap();
        let two = AnnotPage {
            strokes: vec![
                one.strokes[0].clone(),
                Stroke {
                    id: "s_2".into(),
                    tool: "pen".into(),
                    color: "#111".into(),
                    width: 0.01,
                    points: vec![[0.2, 0.2], [0.3, 0.3]],
                    pressures: None,
                },
            ],
            ..page_json(&key, 5, vec![])
        };
        save(&d, 5, &serde_json::to_string(&two).unwrap()).unwrap();

        let back: AnnotPage = serde_json::from_str(&load(&d, 5).unwrap()).unwrap();
        assert_eq!(back.strokes.len(), 2, "后写必须覆盖前写");
        // 目录里只该有一个文件（临时文件必须已被 rename 掉）
        let dir = dir_for(&d).unwrap();
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["00005.json".to_string()], "不该留下 .tmp");
        let _ = std::fs::remove_dir_all(root());
    }

    /// ⑥（2026-11-15 批 9）文本框往返：坐标 / 外观 / **多行文本**全都不许丢。
    ///
    /// 这条守的是「用户写的东西」：笔迹丢一笔是"少画一条"，文本框丢一行是
    /// **用户真的写下的字**。两者不是一个量级的损失，所以单列一条测试。
    #[test]
    fn textboxes_roundtrip_keep_text_and_geometry() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_ANNOT_ROOT", tmp("textbox"));
        let d = doc("tbox");
        let key = crate::study::ocr::cache::doc_key(&d).unwrap();
        let mut page = page_json(&key, 2, vec![[0.1, 0.1]]);
        page.textboxes = vec![
            TextBox {
                id: "t_1".into(),
                x: 0.125,
                y: 0.5,
                w: 0.25,
                h: 0.125,
                style: "sticky".into(),
                text: "第一行\n第二行\n第三行".into(),
                anchor: "第二章 导数".into(),
                dy: 0.0125,
            },
            TextBox {
                id: "t_2".into(),
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
                style: "dark".into(),
                text: String::new(),
                anchor: String::new(),
                dy: 0.0,
            },
        ];
        save(&d, 2, &serde_json::to_string(&page).unwrap()).unwrap();

        let back: AnnotPage = serde_json::from_str(&load(&d, 2).unwrap()).unwrap();
        assert_eq!(back.textboxes.len(), 2);
        assert_eq!(back.textboxes[0].text, "第一行\n第二行\n第三行");
        assert_eq!(back.textboxes[0].x, 0.125);
        assert_eq!(back.textboxes[0].w, 0.25);
        assert_eq!(back.textboxes[0].style, "sticky");
        // 锚点与相对行的距离也要原样往返（批 11 新增：这就是"贴在那一行"的凭证）。
        assert_eq!(back.textboxes[0].anchor, "第二章 导数");
        assert_eq!(back.textboxes[0].dy, 0.0125);
        // 空文本是**合法状态**（刚放下的空框），不能因为"空"被丢掉。
        assert_eq!(back.textboxes[1].text, "");
        // 笔迹不受影响（加了新字段不许把老的挤掉）。
        assert_eq!(back.strokes.len(), 1);
        let _ = std::fs::remove_dir_all(root());
    }

    /// ⑧ 图片：只存文件名/路径，**绝不存字节**；几何与角度原样往返。
    ///
    /// 这条盯着的是"把 base64 塞进 JSON"那个诱惑 —— 一旦有人这么干，
    /// 这一页的每一次保存都会写几 MB，而下面的 `json.len()` 断言会当场红。
    #[test]
    fn imageboxes_store_path_only_and_keep_geometry() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_ANNOT_ROOT", tmp("imgbox"));
        let d = doc("imgbox");
        let key = crate::study::ocr::cache::doc_key(&d).unwrap();
        let mut page = page_json(&key, 4, vec![[0.2, 0.2]]);
        page.images = vec![
            ImageBox {
                id: "i_1".into(),
                x: 0.5,
                y: 0.25,
                w: 0.3,
                rot: -90.0,
                file: "D:/x/media/abc123.png".into(),
            },
            ImageBox {
                // 负数角度与 0 都要能存（0 是 `serde(default)` 的缺省值，
                // 这里显式写一遍，防止有人把 `#[serde(default)]` 改成 `skip_serializing_if`）。
                id: "i_2".into(),
                x: 0.0,
                y: 0.0,
                w: 1.0,
                rot: 0.0,
                file: "D:/x/media/def456.jpg".into(),
            },
        ];
        let json = serde_json::to_string(&page).unwrap();
        // 大小上限：两条图片记录应该只有几百字节。真塞了字节这里立刻爆。
        assert!(
            json.len() < 1024,
            "图片记录不该含二进制，实测 JSON {} 字节",
            json.len()
        );
        save(&d, 4, &json).unwrap();

        let back: AnnotPage = serde_json::from_str(&load(&d, 4).unwrap()).unwrap();
        assert_eq!(back.images.len(), 2);
        assert_eq!(back.images[0].rot, -90.0);
        assert_eq!(back.images[0].w, 0.3);
        assert_eq!(back.images[0].file, "D:/x/media/abc123.png");
        assert_eq!(back.images[1].rot, 0.0);
        assert_eq!(back.strokes.len(), 1);
        let _ = std::fs::remove_dir_all(root());
    }

    /// ⑦ 标注钉点：坐标、样式、文本往返一致，且**不影响笔迹**。
    ///
    /// ── 为什么单独一条而不是混进上一条 ────────────────────────────────────
    /// 钉点是三种浮层里唯一"只有一点、没有宽高"的，字段集最容易被顺手改坏
    /// （比如有人为了画旗子而加 `w/h`，那会让"换窗口尺寸钉点就变形"）。
    /// 把 `{id,x,y,kind,text}` 这一套钉在这里，加字段就必须同时想清楚。
    #[test]
    fn pins_keep_point_kind_and_text() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_ANNOT_ROOT", tmp("pins"));
        let d = doc("pins");
        let key = crate::study::ocr::cache::doc_key(&d).unwrap();
        let mut page = page_json(&key, 9, vec![[0.3, 0.3]]);
        page.pins = vec![
            Pin {
                id: "p_1".into(),
                x: 0.125,
                y: 0.875,
                kind: "flag".into(),
                text: "这里说的「单智能体」\n是指只有一个调用链".into(),
            },
            Pin {
                // 不认识的样式 id 也要能原样存回去（前端按 dot 画，但不许丢信息）。
                id: "p_2".into(),
                x: 0.0,
                y: 1.0,
                kind: "star".into(),
                text: String::new(),
            },
        ];
        let json = serde_json::to_string(&page).unwrap();
        // 钉点只有一段文字，绝不该把这一页的 JSON 撑大。
        assert!(json.len() < 1024, "钉点不该撑大 JSON，实测 {} 字节", json.len());
        save(&d, 9, &json).unwrap();

        let back: AnnotPage = serde_json::from_str(&load(&d, 9).unwrap()).unwrap();
        assert_eq!(back.pins.len(), 2);
        assert_eq!(back.pins[0].x, 0.125);
        assert_eq!(back.pins[0].y, 0.875);
        assert_eq!(back.pins[0].kind, "flag");
        assert_eq!(back.pins[0].text, "这里说的「单智能体」\n是指只有一个调用链");
        // 空文本合法：用户可能先放个记号，晚点再写。
        assert_eq!(back.pins[1].text, "");
        assert_eq!(back.pins[1].kind, "star");
        assert_eq!(back.strokes.len(), 1);
        let _ = std::fs::remove_dir_all(root());
    }
}
