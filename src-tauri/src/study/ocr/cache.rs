//! KMP 学习区 · OCR 缓存与冻结（O2）
//!
//! ── 这一层为什么必须在锚点接入**之前**做完 ──────────────────────────────
//! 锚点/卡片的键（`anchor_id`）里含**字符偏移**：
//! `sha1(doc_id | block_path | start-end | text)`。
//! 若 T_ref 每次重开都重跑 OCR，文本一漂移，**所有锚点与卡片当场失效**，
//! 而症状只是"以前能点的地方现在点不出来了" —— 静默、且无法追查。
//! ⇒ **先冻结，再接锚点**。顺序反了，后面每一批都要重来。
//!
//! ── 冻结的粒度：**页**，而不是整本文档 ─────────────────────────────────
//! 单页 OCR 实测 2.4–3.0 s（release），699 页 ≈ 30 分钟。要求"整本识别完才能用"
//! 是不可接受的。于是按页冻结、按需识别。
//!
//! ── 偏移稳定 vs 页序：O2 的判断被后续实测推翻（批 O6-4 修正）──────────────
//! O2 的解法曾是：**每页的 `base` 首次落盘时分配、此后永不改变**，T_ref 按 `base`
//! 升序拼接 —— 于是"先识别第 500 页、再识别第 100 页"不会移动已有页的偏移。
//! 它当时把代价写成："T_ref 的页间顺序可能不是页码顺序。**这无害**"。
//!
//! ⚠ **那句"无害"是错的**，而且是典型的一句注释比代码多说的缺陷：
//!   `doc_text` 当时的唯一消费者是前端 `anchors/map.ts::alignNorm` ——
//!   它用**双指针**把 T_ref 的归一化串与 T_dom（页面顺序渲染出来的 DOM 文本）
//!   逐字符对齐，而这要求两侧的**相对顺序一致**。
//!   T_ref 一旦按"到达顺序"排，两侧顺序就不同 ⇒ 对齐在前瞻窗口（`win=64`）外
//!   失同步 ⇒ 每个单元**仍然都能点出卡**（所以表面上一切正常），
//!   只是包住的文字与单元内容不是同一段。这正是 S7-1b 要防的假绿。
//!   注意 O2 的推理在**分块**那一步是成立的（`fallback::blocks` 按换行切块，
//!   页与页之间本来就断开）；它错在把结论外推到了**对齐**这一步。
//!
//! ⚠⚠ **2026-10-11 订正（B4）**：上面这条理由**已无活的消费者支撑** ——
//!   `anchors/map.ts::alignNorm` 随批1b（`abd0f36`「删掉点读锚点整套」）**已不存在**。
//!   此刻 `ocr::cache::doc_text` 只有两个生产读取点：`parse.rs:107` 与 `parse.rs:137`
//!   （`extract_text` 的扫描件分支），而 `parse::extract_text` 自身也已无生产调用方。
//!   ⇒ 原文那句"唯一消费者是 alignNorm"是**过期陈述**，留在这里会让后来者以为
//!     对齐链还在、从而照着一个不存在的约束做判断（本项目最忌讳的失效形态）。
//!
//!   规则**仍然保留**，但换成不依赖已删代码的那条理由：
//!   · **页序是 `doc_text` 的接口契约**（它的 doc 注释即以此措辞承诺）。缓存一旦按
//!     "到达顺序"落盘，将来接通消费者时**磁盘上已有的旧数据就是错的** ——
//!     而那一刻没人会想起回头改这里。按页码排 = 让旧数据永远是对的。
//!   · 排序零成本（`out.sort_by_key`），删掉它省不下任何东西，却要重算一遍风险。
//!   ⇒ 保留"按页码升序"，但**不再声称它服务于 alignNorm**。
//!
//! ⇒ 现在的规则：**T_ref 按页码升序拼接**。代价与收益重算如下：
//!   · 收益：T_ref 与 DOM 同序 ⇒ 对齐成立（这是"原文即界面"的前提）；
//!   · 代价：冻结一页**更靠前**的页，会让它后面所有页的偏移后移 ⇒
//!     那些页上旧卡片的 `anchor`（**位置键**）失配。
//!     但卡片还有 `text_key`（**内容键**），L1 仍然命中、**不花模型调用** ——
//!     少掉的只是"同位置复用"这条捷径。两害相权，取对齐。
//!   · `base` 因此**不再落盘**：它曾经"永不变"，而真实偏移现在会变。
//!     把一个已经不再成立的说法写进文件，只会让下一个人照着它写错。
//!     真实偏移按需算：`offset_of()`。
//!
//! ── 缓存放哪（⚠ 方案初稿这里写错了）────────────────────────────────────
//! 初稿写的是 `study_root()/ocr/`。但 `study_root()` 是**临时目录**
//!（`%TEMP%\kmp-study-st`，自检夹具用的）。系统清理临时目录 ⇒ 缓存全丢 ⇒
//! 所有锚点失效，而界面上只会表现为"卡片点不出来"。
//! 本项目在 `user_docs_dir()` 的注释里已经踩过同一条教训
//!（"落 %TEMP% 的后果不是多占空间，而是…查不出根因"）。
//! ⇒ 落 `app_data_dir()/study-ocr/`（与用户文档同源、同生命周期），
//!   自检隔离用 `KMP_STUDY_OCR_ROOT` 覆盖。

use super::layout::{Band, FigureRect};
use super::ppocr::OcrLine;
use std::io::Read;
use std::path::{Path, PathBuf};

/// 缓存 schema 版本。
///
/// ⚠ **改这个数 = 把所有既有 OCR 缓存判为失效**（目录名里带它）。
/// 什么时候该改：单元坐标/字段语义变了、版面判据变了、模型换了。
/// ⚠ 本字段升到 2 的原因就是**字段语义变了**：`base` 被移除
///   （它曾是"永不变的页起始偏移"，而 T_ref 改按页码排之后这个说法不再成立，
///   见文件头）。⇒ 1 版缓存会被 `load_page` 判为不存在，这是**有意的**。
/// 不该改：只是想重跑一遍（那用"重新识别"）。
pub const SCHEMA: u32 = 2;

/// 一页的冻结结果。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CachedPage {
    pub schema: u32,
    pub page: u32,
    pub width: u32,
    pub height: u32,
    /// 产出它的引擎标识（换引擎 ⇒ 目录也会变，见 `SCHEMA` 的注释）
    pub engine: String,
    /// 冻结时刻（毫秒 epoch）
    pub frozen_at: i64,
    /// 版面层判出的图区（页内比例）—— 留档，便于事后核对"为什么这行被判成图内文字"
    pub figures: Vec<FigureRect>,
    pub lines: Vec<CachedLine>,
}

/// 一行（含版面分类）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CachedLine {
    pub text: String,
    pub score: f32,
    /// 原图像素坐标：左上→右上→右下→左下
    pub quad: [[f32; 2]; 4],
    pub band: Band,
}

impl CachedLine {
    pub fn bbox(&self) -> (f32, f32, f32, f32) {
        let xs = self.quad.iter().map(|p| p[0]);
        let ys = self.quad.iter().map(|p| p[1]);
        let (x0, x1) = xs.fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let (y0, y1) = ys.fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        (x0, y0, x1 - x0, y1 - y0)
    }
    pub fn is_body(&self) -> bool {
        self.band == Band::Body
    }
}

/// 「重新识别」的**影响面**（Q3-a：必须做成预演报告，不能一点就重跑）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct OcrImpact {
    /// 已有缓存的页数
    pub pages_ready: u32,
    /// 缓存占用的字节数
    pub bytes: u64,
    /// **会被作废的卡片数**（frontmatter `doc_ref` 以本文档路径开头的卡）
    pub cards_affected: u32,
}

// ── 目录与键 ────────────────────────────────────────────────────────────

/// OCR 缓存根目录（**稳定目录**，见文件头）。
pub fn ocr_root() -> PathBuf {
    match std::env::var_os("KMP_STUDY_OCR_ROOT") {
        Some(v) => PathBuf::from(v),
        None => crate::kmp_dirs::app_data_dir().join("study-ocr"),
    }
}

/// 文档的内容键：`sha1(前 1 MiB 字节 + 文件大小)`。
///
/// ⚠ **「字节」是 2026-10-02 起才真正成立的**：在修掉 `compute_doc_key` 里那道
///   `from_utf8_lossy` 之前，这句话与实现不是同一件事（多对一的 lossy 会先丢信息）。
///   键错在**"读错书"**。
/// ⚠ **本键有三条下游，且性质不同** —— `ocr::cache`（可重算）、
///   `pages_cache`（可重算）、**`annot` 手写批注侧车（⚠ 不可重算）**。
///   `annot.rs:9` 写明「键法**必须复用** `doc_key`（不许另写一份）」。
///   ⇒ 改这个键时**必须**先想清楚下游是缓存还是用户手写数据。
///
/// ── 为什么用**内容**而不是路径 ──────────────────────────────────────────
/// 路径改名/移动是常事（用户把书从下载目录挪进学习区就变了）。
/// 用路径做键的话，一移动就整个缓存作废 ⇒ 重新识别 30 分钟。
/// 用"前 1 MiB + 大小"：既便宜（不读整个 70 MB），又足够区分不同文档；
/// 与 `images::materialize_bytes` 的内容寻址是同一思路。
/// ── 备忘表：为什么要它（2026-09-30 真机实测）───────────────────────────
/// 本函数要读文档**前 1 MiB** 再 sha1，而它被 `pages_cache` / `annot` / `ocr`
/// 的**每一条路径**反复调用 —— 「列一次页面位图清单」就是对同一份 699 页 / 71 MiB
/// 的扫描书问 **N 次**（N = 已缓存页数），因为 `pages_cache::aspect_of` 里也走 `dir_for`。
///
/// 实测（真书，已缓存 164 页）：
///   · `study_page_bitmaps` = **1640 ms（release）/ 5.1~6.9 s（debug）** ⇒ 单页 **9.9 ms**；
///   · A/B 归因（同样 8 页位图、只换文档）：1 KiB 文档 0.6 ms/页 ｜ 74 MiB 全 ASCII 2.3 ｜
///     **74 MiB 随机二进制 12.1** ｜ 真书 9.9
///     ⇒ 成本**不在位图身上、在文档身上**，就是这里。
///     ⚠ 这组数字里"随机二进制比全 ASCII 慢 5 倍"的那个原因**已经没有了**：
///       当时归因到"二进制头要过 `from_utf8_lossy`，它要分配并扫描"，
///       而 2026-10-02 那次口径修正把 lossy 从摘要路径上**整个拿掉**了
///       （`from_utf8_lossy` 多对一 ⇒ 先丢信息再哈希，键会碰撞）。
///       所以现在该看的是 `head` 直接进 sha1 的成本；上面 12.1 ms/页 那一档
///       在新实现下**应当回落**，但**尚未实测**（别把这行当已证事实往下引）。
///
/// ── ⚠ 这个键有**三条**下游，性质**不一样**（2026-10-02 修正时才数清）──────
///   · `ocr::cache`（本模块）—— **可重算**（重跑识别即可）
///   · `pages_cache`（页面位图）—— **可重算**（重渲即可）
///   · `annot`（**手写批注侧车**）—— ⚠ **不可重算**：那是用户一笔一笔写下的东西
/// ⇒ 键的口径错在**"读错书"**，且作废面的大小**取决于下游是缓存还是手写数据**。
///   数漏一条的后果很具体：会把"作废一批缓存"误报成"顺手重算一下"，
///   而实际上**丢掉的是用户手写批注**。
///   · 699 页全量缓存后外推 **6.9 s（release）/ 19 s（debug）**，
///     而它在**每次打开文档的必经路径**上 ⇒ 不修就是「打开变慢，查不出原因」。
///
/// ── 为什么用「路径 + 大小 + mtime」而不是只按路径 ────────────────────────
/// 只按路径：文档被**原地替换**之后键不会变 ⇒ 缓存与批注一起指向另一本书。
/// 加大小与 mtime 双条件后，替换必然改其中之一（除非刻意伪造两个戳），
/// 与 `study::parse::native_is_empty` 那张「按文件戳自失效」的记忆表是同一套纪律。
///
/// ⚠ 残余风险（写清楚，别让它将来变成"看错书"的悬案）：**同一路径 + 同一长度 +
///   同一 mtime**、但内容不同的替换会被认成同一份文档。Windows 上 mtime 的更新
///   粒度约 **15 ms**，所以能触发它的操作用一句话说就是
///   "在同一 tick 内把一份书换成长度**完全相同**、内容不同的另一份" ——
///   实际不可能发生，但窗口是**理论上存在**的，所以记在这里。
///   不为此加"读前 64 字节"之类的弱校验：那会给出"看起来更安全"的假象，
///   而真正要付的代价（读 1 MiB + sha1）正是这个备忘要省掉的东西。
///
/// ── 为什么先问文件戳而不是先算 ──────────────────────────────────────────
/// `metadata()` 是微秒级，读 1 MiB + sha1 是毫秒级 —— 顺序反了备忘就白做。
static DOC_KEY_MEMO: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, (String, u64, u128)>>,
> = std::sync::OnceLock::new();

fn doc_key_memo(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, (String, u64, u128)>> {
    DOC_KEY_MEMO.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// 文件的**戳**：`(大小, mtime 纳秒)`。读不到（文件不在）返回 `None`。
fn file_stamp(doc_path: &Path) -> Option<(u64, u128)> {
    let md = std::fs::metadata(doc_path).ok()?;
    Some((md.len(), mtime_nanos(&md)))
}

fn mtime_nanos(md: &std::fs::Metadata) -> u128 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// 未命中备忘时的**唯一**出路：真读、真算。测试靠它计次（见 `computes_for`）。
///
/// 键是 `sha1(前 1 MiB **原始字节** + "|" + 文件大小)`。
///
/// ⚠ **2026-10-02 修正（口径缺陷 · 静默失效）**：这里原来把
///   `head` 先过一道 `String::from_utf8_lossy(&hasher_input)` 才交给 sha1，
///   而 `from_utf8_lossy` 是**多对一**的 —— PDF 头是二进制，过它等于
///   **先把信息丢掉再哈希**，与上面这句话声称的"字节"不是同一件事。
///   丢信息的最短证明：1 字节的非法序列 `[0x80]` 与 3 字节的**合法**序列
///   `[0xEF,0xBF,0xBD]`（`U+FFFD` 自身的 UTF-8 编码）**塌缩成同一个字符**；
///   把两者**对调位置**塞进同一个 ASCII 前缀，就得到
///   「**等长 + 字节不同 + lossy 后逐字节相同**」的一对文件。
///   后果落点：键 = **三条**下游链的目录名 ——
///   `ocr/cache`（本模块，可重算）、`pages_cache::dir_for`（页面位图，可重算）、
///   ⚠ **`annot::dir_for`（手写批注侧车，`annot.rs:42`，**不可重算** —— 那是用户
///   一笔一笔写下的东西）⇒ 键一碰撞，三份不同的书共用一个目录
///   = 读到**另一本书**的识别文本 / 页面位图，**并且打开别人的批注**。
///   判据：`doc_key_distinguishes_bytes_that_from_utf8_lossy_collapses`。
///
/// ⚠ **这次修正会作废既有目录名**（键变了 ⇒ 目录名变了），**这是有意的**：
///   旧键是多对一映射的产物，继续沿用它等于继续保留那个碰撞。
///   ⚠ **作废面里混着不可重算的东西**：`annot` 的既有**手写批注**会一并失联
///   （**不会**被自动迁移、当前也没有迁移逻辑）⇒ 见文件头「三条下游」那段。
///   两条缓存链的代价是**一次性**重算（699 页全量渲染实测 6.9 s release / 19 s debug），
///   与 `SCHEMA` 升版同一性质 —— 宁可重算一次，也不要在错键上继续缓存。
fn compute_doc_key(doc_path: &Path) -> Result<(String, u64, u128), String> {
    #[cfg(test)]
    note_compute(&doc_path.to_string_lossy());
    let mut f = std::fs::File::open(doc_path).map_err(|e| format!("打开文档失败: {e}"))?;
    let mut head = vec![0u8; 1024 * 1024];
    let n = f.read(&mut head).map_err(|e| format!("读文档头失败: {e}"))?;
    head.truncate(n);
    let md = f.metadata().ok();
    let size = md.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = md.as_ref().map(mtime_nanos).unwrap_or(0);
    // ⭐ 摘要**原始字节**。走 `sha1_bytes_hex`（全仓唯一那条摘要路径，
    //   `sha1_hex` 本身也转调它）⇒ 这里不引入第二套实现。
    let mut hasher_input = head;
    hasher_input.extend_from_slice(format!("|{size}").as_bytes());
    Ok((crate::dedup::sha1_bytes_hex(&hasher_input), size, mtime))
}

/// 测试专用：记下"真算过哪些路径"，供 `computes_for` 计数。
///
/// ⚠ 为什么要按**路径**记账，而不是用一个全局计数器：`cargo test` 在**同一进程里
///   多线程**跑用例，`annot.rs` / `study/mod.rs` 的用例也会调 `doc_key`
///   ⇒ 全局差值会被别的线程抬高，断言变成 flaky。这类 flaky 比不写测试更坏。
#[cfg(test)]
fn compute_log() -> &'static std::sync::Mutex<Vec<String>> {
    static LOG: std::sync::OnceLock<std::sync::Mutex<Vec<String>>> = std::sync::OnceLock::new();
    LOG.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

#[cfg(test)]
fn note_compute(path: &str) {
    if let Ok(mut g) = compute_log().lock() {
        g.push(path.to_string());
    }
}

/// 该路径**真算过**几次（测试用）。
#[cfg(test)]
fn computes_for(path: &str) -> usize {
    compute_log()
        .lock()
        .map(|g| g.iter().filter(|x| x.as_str() == path).count())
        .unwrap_or(0)
}

pub fn doc_key(doc_path: &Path) -> Result<String, String> {
    let key_id = doc_path.to_string_lossy().to_string();
    // ① 先问备忘：文件戳没变就直接返回，一个字节的文档内容都不读
    if let Some((size, mtime)) = file_stamp(doc_path) {
        if let Ok(g) = doc_key_memo().lock() {
            if let Some((k, s, m)) = g.get(&key_id) {
                if *s == size && *m == mtime {
                    return Ok(k.clone());
                }
            }
        }
    }
    // ② 未命中：真算，然后记下（含戳，供下一次比对）
    let (k, size, mtime) = compute_doc_key(doc_path)?;
    if let Ok(mut g) = doc_key_memo().lock() {
        g.insert(key_id, (k.clone(), size, mtime));
    }
    Ok(k)
}

/// 该文档的缓存目录：`<root>/<doc_key>/v<SCHEMA>/`。
pub fn dir_for(doc_path: &Path) -> Result<PathBuf, String> {
    Ok(ocr_root().join(doc_key(doc_path)?).join(format!("v{SCHEMA}")))
}

fn page_file(doc_path: &Path, page: u32) -> Result<PathBuf, String> {
    Ok(dir_for(doc_path)?.join(format!("{page:05}.json")))
}

/// 清掉**本 schema 之前**的缓存目录（`<root>/<doc_key>/v1` 之类）。
///
/// ── 为什么要有它（实测）────────────────────────────────────────────────
/// 目录名带 schema 版本 ⇒ 升版本之后旧目录**谁也不会再读**，但也**谁也不会去删**
/// （`clear()` 只删当前版本目录里的文件）。实测 SCHEMA 1→2 之后，v1 原地留了
/// **796 KB** —— 不报错、不被引用、也不会自己消失，正是"孤文件债"的形态。
///
/// ⚠ 只删**严格小于**当前版本、且目录名形如 `v<数字>` 的项；
///   解析不出来的名字一律跳过 —— 宁可留着，也不误删。
///   返回清掉的目录数（>0 时调用方会记一条日志）。
fn gc_old_versions(doc_path: &Path) -> u32 {
    let Ok(cur) = dir_for(doc_path) else { return 0 };
    let Some(parent) = cur.parent() else { return 0 };
    let Ok(rd) = std::fs::read_dir(parent) else { return 0 };
    let mut n = 0u32;
    for e in rd.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(num) = name.strip_prefix('v').and_then(|x| x.parse::<u32>().ok()) else {
            continue;
        };
        if num >= SCHEMA {
            continue;
        }
        if std::fs::remove_dir_all(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

// ── 读写 ────────────────────────────────────────────────────────────────

/// ⚠ P2-10 订正（B4 · 2026-10-11）：本函数**曾经把三种失败压成同一个 `None`** ——
/// 「这一页从没冻结过」「文件读不动」「JSON 解析不了」在调用点完全无法区分。
/// 症状：识别过一次的页**看起来像从没识别过**（`explain.rs` 会去打日志说"整页尺寸
/// 只做了下限校验"，而人只会以为"这页还没识别"），唯一的补救动作永远想不起来。
///
/// 修法**刻意不动签名**：3 个调用点（`explain.rs:971`、`layout.rs:261`、`layout.rs:309`）
/// 对"坏缓存"的正确反应本来就是**当作不存在**；要改的是"不吭声"，不是返回值类型。
/// ⇒ 文件**确实不存在**仍然静默 `None`（那是正常状态，不是异常）；
///   存在却读不动 / 解析不了 ⇒ 记日志后 `None`。
pub fn load_page(doc_path: &Path, page: u32) -> Option<CachedPage> {
    // ③ 连缓存路径都算不出来：`page_file → dir_for → doc_key` 要读文档头 1 MiB，
    //    文档本身读不动时它返回 `Err`。这**不是**"没有这一页"，是"这份文档取不到键"。
    let p = match page_file(doc_path, page) {
        Ok(p) => p,
        Err(e) => {
            crate::log(&format!(
                "[study][ocr] 缓存路径算不出来（按不存在处理）：{} 第 {page} 页 —— {e}",
                doc_path.display()
            ));
            return None;
        }
    };
    let s = match std::fs::read_to_string(&p) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            crate::log(&format!(
                "[study][ocr] 缓存页读不动（按不存在处理）：{} —— {e}",
                p.display()
            ));
            return None;
        }
    };
    let cp: CachedPage = match serde_json::from_str(&s) {
        Ok(cp) => cp,
        Err(e) => {
            crate::log(&format!(
                "[study][ocr] 缓存页解析失败（按不存在处理）：{} —— {e}",
                p.display()
            ));
            return None;
        }
    };
    // schema 不符的缓存一律视为不存在（目录里已经带了版本，这里是第二道保险）
    if cp.schema != SCHEMA {
        return None;
    }
    Some(cp)
}

/// 原子落盘（临时文件 + rename）。失败返回 `Err`，**不静默**。
pub fn save_page(doc_path: &Path, cp: &CachedPage) -> Result<(), String> {
    let p = page_file(doc_path, cp.page)?;
    let dir = p.parent().ok_or("缓存路径无父目录")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("建缓存目录失败: {e}"))?;
    let s = serde_json::to_string(cp).map_err(|e| format!("序列化失败: {e}"))?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, s.as_bytes()).map_err(|e| format!("写临时文件失败: {e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("改名失败: {e}"))?;
    // 顺手 GC 旧版本目录（放在落盘成功之后：先保证当前这页可用，再清理垃圾）
    let stale = gc_old_versions(doc_path);
    if stale > 0 {
        crate::log(&format!(
            "[study][ocr] 已清理 {stale} 个旧 schema 缓存目录（当前 v{SCHEMA}）"
        ));
    }
    Ok(())
}

/// 已冻结的全部页，**按页码升序**（= T_ref 的拼接顺序）。
/// OCR 缓存占用的字节数（Q3-a 的"清除离线数据"要显示体积）。
pub fn bytes_on_disk(doc_path: &Path) -> u64 {
    let Ok(dir) = dir_for(doc_path) else { return 0 };
    let Ok(rd) = std::fs::read_dir(&dir) else { return 0 };
    rd.filter_map(|e| e.ok())
        .map(|e| e.metadata().map(|m| m.len()).unwrap_or(0))
        .sum()
}

pub fn pages(doc_path: &Path) -> Vec<CachedPage> {
    let Ok(dir) = dir_for(doc_path) else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    // ⚠ P2-10 订正（B4 · 2026-10-11）：原实现是两个 `filter_map(..ok())` 串起来 ——
    //   坏掉的页会被**静默丢弃**，症状是 T_ref「凭空少了一段」而没有任何一处报错，
    //   并且少的那段**不会**出现在任何计数里（`pages().len()` 与 `has_pages()` 都自洽）。
    //   ⇒ 改成逐条处理：schema 不符（旧版本遗留，`gc_old_versions` 会清）静默跳过是对的，
    //     而**读不动 / 解析不了**必须留痕。
    let mut out: Vec<CachedPage> = Vec::new();
    for e in rd.filter_map(|e| e.ok()) {
        let path = e.path();
        if path.extension().map(|x| x != "json").unwrap_or(true) {
            continue;
        }
        let s = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(err) => {
                crate::log(&format!(
                    "[study][ocr] 缓存页读不动（跳过这一页）：{} —— {err}",
                    path.display()
                ));
                continue;
            }
        };
        match serde_json::from_str::<CachedPage>(&s) {
            Ok(c) if c.schema == SCHEMA => out.push(c),
            // schema 不符：目录名已带版本，这里是第二道保险 ⇒ 静默跳过（不是异常）
            Ok(_) => {}
            Err(err) => {
                crate::log(&format!(
                    "[study][ocr] 缓存页解析失败（跳过这一页）：{} —— {err}",
                    path.display()
                ));
            }
        }
    }
    // ★ 按**页码**排，不按到达顺序排 —— T_ref 必须与渲染出来的 DOM 同序，
    //   否则前端的双指针对齐会失同步（见文件头那一段）。
    // 能红验证：把这行删掉（目录遍历顺序不稳定）或改排 `frozen_at`
    // ⇒ `doc_text_is_in_page_order_not_arrival_order` 立刻红。
    out.sort_by_key(|c| c.page);
    out
}

/// 一页的**正文**文本（只有 `Band::Body` 的行进 T_ref）。
///
/// 为什么用 `\n` 连接：`fallback::blocks` 按换行切块，于是"每行一个块"这件事
/// 在 OCR 文档上自然成立。前端 `map.ts::normalize` 会**剥掉全部空白**，
/// 所以 DOM 文本层与这里的字符序列只要一致即可，分隔符不参与比对。
pub fn body_text_of(cp: &CachedPage) -> String {
    cp.lines
        .iter()
        .filter(|l| l.is_body())
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 某页的正文在 **T_ref** 里的起始偏移（按页码序**现算**）。
///
/// ⚠ 这个值**会变**：冻结一页更靠前的页，它后面所有页的偏移都后移。
///   所以它只能用于"当场排查 / 自检"，**不得**被当作稳定键存起来用。
/// 每页「正文（`band == Body`）的字符数」的**进程内记忆**。
///
/// ── 为什么必须记忆（实测，不是猜测）────────────────────────────────────
/// `offset_of(page)` 要"把前面各页的正文长度加起来"，而它每次都会 `pages()`
/// —— 那会把**每一页的 JSON 都读一遍并解析**。实测 **≈0.95 ms/页**
/// （51 页那次的 2650 次解析 = 2521 ms）。
/// 制作任务是**逐页**调用它的（每冻结一页取一次 `base`）⇒ O(页数²)：
/// 699 页 ≈ 24 万次解析 ≈ **3.9 分钟**，而它干的事只是"数一串长度"。
///
/// ── 为什么键里带「mtime + 文件长度」而不是手工失效 ──────────────────────
/// 页被重写 ⇒ 时间戳与长度变 ⇒ 键不同 ⇒ **自动失效**。
/// 手工失效（在 `save_page` / `clear` 里删条目）要求以后**每加一个写入点都记得同步**；
/// 漏一次就是"用旧长度算偏移"，而症状是所有卡片指到错误的原文位置、**且不报错**。
/// 本仓库对这种"要记得做"的设计一贯不信任（同 `negative_cache_mark`）。
///
/// ⚠ 已知边界：**同一毫秒内、且文件长度完全相同**的改写会漏。制作路径不会这样
///   （一页只写一次）；真碰到时代价是那一次偏移偏一点，下次该文件被写即自愈。
fn body_len_memo() -> &'static std::sync::Mutex<std::collections::HashMap<String, usize>> {
    static M: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, usize>>> =
        std::sync::OnceLock::new();
    M.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// 记忆表的上限。超了就**整个清掉** —— 它是纯记忆，清空永远安全，
/// 而无限增长会让长会话慢慢吃掉内存（每条只有一个 usize，但键是路径串）。
const BODY_LEN_MEMO_MAX: usize = 20000;

/// 该页在 T_ref 里贡献的字符数（0 = 正文为空 ⇒ 不进 T_ref、也不算分隔符）。
fn cached_body_len(p: &Path) -> usize {
    let Ok(md) = std::fs::metadata(p) else {
        return 0;
    };
    let stamp = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let key = format!("{}|{stamp}|{}", p.display(), md.len());
    if let Ok(g) = body_len_memo().lock() {
        if let Some(v) = g.get(&key) {
            return *v;
        }
    }
    let n = std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<CachedPage>(&s).ok())
        .filter(|c| c.schema == SCHEMA)
        .map(|c| body_text_of(&c).chars().count())
        .unwrap_or(0);
    if let Ok(mut g) = body_len_memo().lock() {
        if g.len() >= BODY_LEN_MEMO_MAX {
            g.clear();
        }
        g.insert(key, n);
    }
    n
}

/// 单页版的起始偏移。
/// ⚠ 代价是 **O(页数) 次 JSON 解析**（每调一次都要 `pages()`）⇒ 逐页循环里请改用
///   `offsets_of`（那个函数上有实测数字）。
pub fn offset_of(doc_path: &Path, page: u32) -> usize {
    // ⚠ 这里**只扫文件名取页码**（不解析 JSON）—— `pages()` 会把每页都读一遍并解析，
    //   逐页调用变成 O(页数²)（本函数上方那段实测）。
    let Ok(dir) = dir_for(doc_path) else {
        return 0;
    };
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let mut nums: Vec<u32> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
        .filter_map(|e| {
            e.path()
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<u32>().ok())
        })
        .collect();
    nums.sort_unstable();
    let mut off = 0usize;
    for p in nums {
        if p == page {
            return off;
        }
        let n = cached_body_len(&dir.join(format!("{p:05}.json")));
        if n > 0 {
            // +1 = 与 `doc_text` 拼接时那个 `\n` 对齐（空正文不进 T_ref，也不算分隔符）
            off += n + 1;
        }
    }
    off
}

/// 每一页的 T_ref 起始偏移（**一次算完**，返回 `页 → 偏移`）。
///
/// ── 为什么必须一次算完（实测 2.5 s）────────────────────────────────────
/// `offset_of(page)` 内部要 `pages()` —— 那会把**每一页的 JSON 都读一遍并解析**。
/// 逐页调它 = O(页数²) 次解析。实测：51 页、`study_ocr_cached_layers`（⚠ 该命令
/// 已随重构步骤 2′（`9476468`）删除；这个读数是**在它还在时**测的，保留以说明
/// 量级）一次
/// **2521 ms**（≈2650 次文件解析），而它做的事只是"把前面各页的正文长度加起来"。
/// 真书 699 页时是 699² ≈ **49 万次解析** —— 那已经不是慢，是打不开。
///
/// ⚠ `offset_of`（单页版）保留给"一次只问一页、且只问一次"的调用方；
///   **逐页循环里不要用它**。两处口径由单测 `offsets_agree_with_offset_of` 逐页互证。
pub fn offsets_of(ps: &[CachedPage]) -> std::collections::HashMap<u32, usize> {
    let mut out = std::collections::HashMap::with_capacity(ps.len());
    let mut off = 0usize;
    for c in ps {
        out.insert(c.page, off);
        let t = body_text_of(c);
        if !t.is_empty() {
            // +1 = 与 `doc_text` 拼接时那个 `\n` 对齐（空正文不进 T_ref，也不算分隔符）
            off += t.chars().count() + 1;
        }
    }
    out
}

/// 全文档 T_ref（各页正文按**页码升序**、以 `\n` 连接）。
/// ⚠ 顺序在这里是**契约**，不是实现细节：前端 `alignNorm` 用双指针把它与
///   “按页面顺序渲染出的 DOM 文本”对齐，两侧顺序不同 ⇒ 对齐失同步（见文件头）。
pub fn doc_text(doc_path: &Path) -> String {
    pages(doc_path)
        .iter()
        .map(body_text_of)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 是否有任何已冻结的页（`parse::extract_text` 用它在扫描件上分流）。
pub fn has_pages(doc_path: &Path) -> bool {
    !pages(doc_path).is_empty()
}

/// 「重新识别」的影响面（**先预演再执行**，Q3-a）。
pub fn impact(doc_path: &Path) -> OcrImpact {
    let ps = pages(doc_path);
    let bytes = dir_for(doc_path)
        .ok()
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|rd| rd.filter_map(|e| e.ok()).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0);
    let prefix = doc_path.to_string_lossy().to_string();
    OcrImpact {
        pages_ready: ps.len() as u32,
        bytes,
        cards_affected: count_cards_for_doc(&prefix),
    }
}

/// 统计 `doc_ref` 以该文档开头的卡片数。
///
/// `doc_ref` 的形状（`explain.rs` 产出）：
///   文本单元 `"{doc_id}|{block_path}|{start}-{end}"`
///   绘制块   `"{doc_id}|page{n}|region:x,y,w,h"`
/// ⇒ 前缀匹配即可，且**不会**误伤别的文档（路径不同）。
fn count_cards_for_doc(doc_prefix: &str) -> u32 {
    let dir = crate::vault_io::cards_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else { return 0 };
    let mut n = 0u32;
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.extension().map(|x| x != "md").unwrap_or(true) {
            continue;
        }
        let mut s = String::new();
        if std::fs::File::open(&p).and_then(|mut f| f.read_to_string(&mut s)).is_err() {
            continue;
        }
        let (fm, _) = crate::vault_io::parse_frontmatter(&s);
        if let Some(v) = fm.get("doc_ref").and_then(|v| v.as_str()) {
            if v.starts_with(doc_prefix) {
                n += 1;
            }
        }
    }
    n
}

/// **丢弃**该文档的全部 OCR 缓存（"重新识别"的第一半）。
///
/// ⚠ 调用方必须先跑 `impact()` 并把结果给用户看（Q3-a）。
/// 本函数只负责删，不做任何"要不要删"的判断 —— 判断在 UI 的三段式里。
/// 返回删掉的页数。
pub fn clear(doc_path: &Path) -> Result<u32, String> {
    let dir = dir_for(doc_path)?;
    if !dir.exists() {
        return Ok(0);
    }
    let mut n = 0u32;
    let rd = std::fs::read_dir(&dir).map_err(|e| format!("读缓存目录失败: {e}"))?;
    for e in rd.filter_map(|e| e.ok()) {
        if std::fs::remove_file(e.path()).is_ok() {
            n += 1;
        }
    }
    Ok(n)
}

/// 把引擎产出的行 + 版面分类组装成一页可落盘的缓存记录。
///
/// ⚠ **当前零调用方**（P2-6）—— 这是重构步骤 2′（`9476468`）把 OCR 写侧
/// （原 `study_ocr_page`）整套下线留下的：缓存**只读不写**了。
///
/// ⚠⚠ **但不要因此删掉它**：它正是写侧接通时需要的那个构造函数 ——
///   参考 `9476468^:kmp-app/src-tauri/src/study/ocr/commands.rs` 的原实现，
///   那一处就是 `cache::build_page(page, w, h, "rapidocr-onnxruntime/1.2.3-models+ort",
///   lay.figures.clone(), raw, lay.bands)` 之后紧接 `cache::save_page`。
///   删不删取决于「OCR 链路是接通还是彻底移除」这个决策（审计报告 D2）：
///   · 若接通 ⇒ 本函数是**必需**的，删了要照着 git 历史重写一遍；
///   · 若移除 ⇒ 它连同 `cache.rs` 的写侧一起删。
///   ⇒ 在决策落地前**保留**，并把这条依赖写在这里，免得后来者按"死代码"处理。
pub fn build_page(
    page: u32,
    width: u32,
    height: u32,
    engine: &str,
    figures: Vec<FigureRect>,
    lines: Vec<OcrLine>,
    bands: Vec<Band>,
) -> CachedPage {
    let cl = lines
        .into_iter()
        .zip(bands)
        .map(|(l, band)| CachedLine {
            text: l.text,
            score: l.score,
            quad: l.quad,
            band,
        })
        .collect();
    CachedPage {
        schema: SCHEMA,
        page,
        width,
        height,
        engine: engine.to_string(),
        frozen_at: now_ms(),
        figures,
        lines: cl,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⚠ 这些用例要改**进程级环境变量** `KMP_STUDY_OCR_ROOT`，而 `cargo test` 默认
    /// **多线程并行**跑同一个进程里的测试 —— 不加锁的话它们会互相踩，
    /// 表现为"偶发失败 / 换个顺序就过"。这类 flaky 比不写测试更坏：它会训练人忽略红灯。
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_env() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kmp-ocr-cache-test-{tag}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn line(text: &str, band: Band) -> CachedLine {
        CachedLine {
            text: text.to_string(),
            score: 0.9,
            quad: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            band,
        }
    }

    fn page(page: u32, lines: Vec<CachedLine>) -> CachedPage {
        CachedPage {
            schema: SCHEMA,
            page,
            width: 100,
            height: 200,
            engine: "test".into(),
            frozen_at: 0,
            figures: vec![],
            lines,
        }
    }

    /// ★ 正文长度的记忆表必须**随文件戳自失效**（本批给 `offset_of` 加的性能修复）。
    ///
    /// ── 为什么这条比"快了多少"更重要 ────────────────────────────────────
    /// 记忆表的失效键是「路径 + mtime + 文件长度」。若谁把它改成"只按路径记"
    /// （最自然的简化），页被**重写**之后就会拿旧长度算偏移 ⇒
    /// 所有卡片指到错误的原文位置，**而且不报错**。
    /// 这条用例把"重写一页 ⇒ 后面页的偏移跟着变"变成可断言的性质。
    ///
    /// 能红验证：把 `cached_body_len` 的键里的 `|{stamp}|{len}` 去掉（只留路径）
    /// ⇒ 第 ③ 步的偏移会停在旧值，本条立刻红。
    #[test]
    fn body_len_memo_follows_rewritten_pages() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_OCR_ROOT", tmp_dir("memo"));
        let doc = std::env::temp_dir().join("kmp-ocr-cache-test-memo.pdf");
        std::fs::write(&doc, b"%PDF-1.4 fake memo").unwrap();

        // 页 1 正文 5 字 ⇒ 页 2 的偏移应为 5 + 1 = 6
        save_page(&doc, &page(1, vec![line("abcde", Band::Body)])).unwrap();
        save_page(&doc, &page(2, vec![line("xyz", Band::Body)])).unwrap();
        assert_eq!(offset_of(&doc, 2), 6, "先测一次，把页 1 的长度写进记忆表");

        // ① 重写页 1，正文变长（内容与长度都变 ⇒ 戳必然不同）
        save_page(&doc, &page(1, vec![line("abcdefghij", Band::Body)])).unwrap();
        assert_eq!(
            offset_of(&doc, 2),
            11,
            "页 1 被重写 ⇒ 页 2 的偏移必须跟着变（记忆表没自失效就会停在 6）"
        );

        // ② 页 1 的正文清空 ⇒ 它不进 T_ref、也不贡献分隔符 ⇒ 页 2 的偏移回到 0
        save_page(&doc, &page(1, vec![])).unwrap();
        assert_eq!(offset_of(&doc, 2), 0, "空正文不计入偏移，也不算分隔符");

        // ③ 与 `offsets_of`（一次算完）仍须逐页一致 —— 两条路不许分叉
        let ps = pages(&doc);
        let offs = offsets_of(&ps);
        for p in 1..=2u32 {
            assert_eq!(
                offs.get(&p).copied().unwrap_or(0),
                offset_of(&doc, p),
                "第 {p} 页：改完 `offset_of` 之后两条路仍须一致"
            );
        }
        let _ = std::fs::remove_dir_all(ocr_root());
    }

    /// **同机 A/B**：`offset_of` 走记忆表 vs 每次 `pages()` 重解析。
    ///
    /// 为什么要有它：本批给 `offset_of` 加的记忆表，收益是"砍掉 O(页数²) 次 JSON 解析"。
    /// 那句话很容易变成口号 —— 于是把它变成**同一个进程里跑出来的两个数**。
    /// 跨版本比较会混入机器状态差异，同机 A/B 把差异压到只剩实现本身。
    ///
    /// 为什么 `#[ignore]`：它是**测量**不是**断言**（不设时限，否则必然 flaky）。
    /// 跑法：`cargo test --bin kmp-app bench_offset_of -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_offset_of() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_OCR_ROOT", tmp_dir("bench"));
        let doc = std::env::temp_dir().join("kmp-ocr-cache-test-bench.pdf");
        std::fs::write(&doc, b"%PDF-1.4 fake bench").unwrap();

        // 300 页、每页一行正文（真书一页几十行，这里只量"解析开销"的量级）
        const N: u32 = 300;
        for p in 1..=N {
            save_page(&doc, &page(p, vec![line("第若干页的正文内容 ABCDEFG 0123456789", Band::Body)]))
                .unwrap();
        }
        // 预热：把 300 页的长度都写进记忆表（第一次调用本来就要解析一遍）
        let _ = offset_of(&doc, N);

        const CALLS: u32 = 200;
        let t0 = std::time::Instant::now();
        for i in 0..CALLS {
            // 每次问一页（制作任务就是这样逐页问的）
            let _ = offset_of(&doc, (i % N) + 1);
        }
        let with_memo = t0.elapsed().as_millis();

        // 旧实现：每次 `pages()` 把 300 页全解析一遍
        let t1 = std::time::Instant::now();
        for i in 0..CALLS {
            let want = (i % N) + 1;
            let mut off = 0usize;
            for c in pages(&doc) {
                if c.page == want {
                    break;
                }
                let t = body_text_of(&c);
                if !t.is_empty() {
                    off += t.chars().count() + 1;
                }
            }
            std::hint::black_box(off);
        }
        let without = t1.elapsed().as_millis();

        println!(
            "offset_of ×{CALLS}（{N} 页）：带记忆 {with_memo} ms ｜ 每次 pages() 重解析 {without} ms"
        );
        // 只做量级检查，不设时限（时限必然 flaky）：
        // 若两条路都近乎 0 ms，说明夹具太小、这条测量失去意义，必须让人看见。
        assert!(
            without > 0 || with_memo > 0,
            "两条路都测成 0 ms ⇒ 夹具太小，这个基准不再说明问题"
        );
        let _ = std::fs::remove_dir_all(ocr_root());
    }

    /// 两处偏移实现必须**逐页一致**（`offsets_of` 一次算完 / `offset_of` 每页重算）。
    ///
    /// ── 为什么要互证，而不是各写一遍期望值 ──────────────────────────────
    /// 它们算的是同一样东西，但走**两条独立代码路径**（一份边遍历边累加、
    /// 一份每页从头重算）。这种"两份实现、一个口径"迟早漂移，而漂移的症状是
    /// **T_ref 偏移整体错位** —— 卡片全部指到错误的原文位置，且**不报错**。
    /// 互证比"再写一遍同样的期望值"有鉴别力：它比的是两条路径的**结果**。
    ///
    /// 夹具里**故意放两页空正文**（第 2、4 页）：空页正是两处最容易分叉的地方
    /// （一处为它加 `+1` 分隔符、一处不加），而"空页"在真书里很常见（插图页）。
    #[test]
    fn offsets_agree_with_offset_of() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_OCR_ROOT", tmp_dir("offsets"));
        let doc = std::env::temp_dir().join("kmp-ocr-cache-test-offsets.pdf");
        std::fs::write(&doc, b"%PDF-1.4 fake offsets").unwrap();

        for (p, text) in [(1u32, "alpha"), (2, ""), (3, "beta"), (4, ""), (5, "gamma")] {
            let lines = if text.is_empty() {
                vec![]
            } else {
                vec![line(text, Band::Body)]
            };
            save_page(&doc, &page(p, lines)).unwrap();
        }

        let ps = pages(&doc);
        assert_eq!(ps.len(), 5);
        let offs = offsets_of(&ps);
        for p in 1..=5u32 {
            assert_eq!(
                offs.get(&p).copied().unwrap_or(0),
                offset_of(&doc, p),
                "第 {p} 页：offsets_of 与 offset_of 不一致"
            );
        }
        assert_eq!(doc_text(&doc), "alpha\nbeta\ngamma");
        let _ = std::fs::remove_dir_all(ocr_root());
    }

    /// ★ 本模块的**核心不变量**（批 O6-4 修正）：T_ref 必须按**页码**排，
    /// 不能按"到达顺序"排。
    ///
    /// ── 为什么它比"偏移永不移位"更重要 ──────────────────────────────────
    /// T_ref 的唯一消费者是前端 `alignNorm`：它用**双指针**把 T_ref 与
    /// "按页面顺序渲染出的 DOM 文本"逐字符对齐。两侧顺序不同 ⇒ 对齐失同步，
    /// 而每个单元**仍然都能点出卡**（看起来是好的），只是包错了文字 —— 静默失效。
    ///
    /// ── 能红验证（分两档，实话说清）────────────────────────────────────
    ///  · 把排序**键**换掉（例如改成按 `frozen_at` = 到达顺序）⇒ 立刻红。
    ///    用例把三页的 `frozen_at` 设成**与页码相反**，所以这一档是**有鉴别力**的。
    ///  · 把 `out.sort_by_key(...)` **整行删掉** ⇒ 在本机**不会红**。
    ///    实测原因：`page_file` 用 `{:05}` 零填充命名，而 NTFS 目录遍历顺序是字典序，
    ///    零填充下字典序 == 数字序 ⇒ 遍历顺序恰好就是页码序。
    ///    （在遍历顺序任意的文件系统如 ext4 上，删掉这行是会被抓到的。）
    ///    ⇒ 那行 sort 是**契约的声明**，不是"多余的保险"：换文件系统就靠它。
    #[test]
    fn doc_text_is_in_page_order_not_arrival_order() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_OCR_ROOT", tmp_dir("order"));
        let doc = std::env::temp_dir().join("kmp-ocr-cache-test-doc.pdf");
        std::fs::write(&doc, b"%PDF-1.4 fake").unwrap();

        // 故意**乱序到达**：500 → 100 → 300。
        // 同时把 `frozen_at` 设成与页码**相反**（500 最"早"、100 最"晚"）——
        // 这样"按冻结时刻排"这种错法才与本用例的期望值分得开。
        let mut p500 = page(500, vec![line("第五百页", Band::Body)]);
        p500.frozen_at = 1;
        let mut p100 = page(100, vec![line("第一百页", Band::Body)]);
        p100.frozen_at = 3;
        let mut p300 = page(300, vec![line("第三百页", Band::Body)]);
        p300.frozen_at = 2;
        save_page(&doc, &p500).unwrap();
        save_page(&doc, &p100).unwrap();
        save_page(&doc, &p300).unwrap();

        // 页码序必须是 100,300,500；按 frozen_at 排则会得到 500,300,100 —— 两者分得开
        let order: Vec<u32> = pages(&doc).iter().map(|c| c.page).collect();
        assert_eq!(order, vec![100, 300, 500], "pages() 必须按页码升序");

        assert_eq!(
            doc_text(&doc),
            "第一百页\n第三百页\n第五百页",
            "T_ref 必须按页码升序，不能按到达顺序"
        );

        // 偏移必须与 `doc_text` 里的**真实位置**一致 —— 不许只是"看起来像"。
        // 每页 4 个字 + 1 个 `\n` ⇒ 100→0、300→5、500→10
        for (pg, want) in [(100u32, 0usize), (300, 5), (500, 10)] {
            assert_eq!(offset_of(&doc, pg), want, "第 {pg} 页的 T_ref 偏移");
        }
        let chars: Vec<char> = doc_text(&doc).chars().collect();
        assert_eq!(chars.len(), 14, "4+1+4+1+4");
        assert_eq!(
            chars[offset_of(&doc, 300)..].iter().collect::<String>(),
            "第三百页\n第五百页",
            "偏移指向的必须是该页正文的开头"
        );
        let _ = std::fs::remove_dir_all(ocr_root());
    }

    /// 只有 `Body` 行进 T_ref；页眉页脚图内文字必须被挡在外面。
    #[test]
    fn only_body_lines_enter_tref() {
        let cp = page(1, vec![
            line("第4章", Band::Header),
            line("晶体中的缺陷", Band::Header),
            line("277", Band::Header),
            line("(a)", Band::Figure),
            line("不滑移", Band::Figure),
            line("这是正文第一行", Band::Body),
            line("这是正文第二行", Band::Body),
            line("477", Band::Footer),
        ],
    );
        assert_eq!(body_text_of(&cp), "这是正文第一行\n这是正文第二行");
    }

    /// 升 schema 之后，**旧版本目录必须被清掉**（否则就是 796 KB 孤儿数据）。
    /// 同时钉住"认不出的目录名不许删"——宁可留着也不误删。
    #[test]
    fn stale_schema_dirs_are_gc_ed_on_write() {
        let _g = lock_env();
        let root = tmp_dir("gc");
        std::env::set_var("KMP_STUDY_OCR_ROOT", &root);
        let doc = std::env::temp_dir().join("kmp-ocr-cache-test-doc-gc.pdf");
        std::fs::write(&doc, b"%PDF-1.4 fake gc").unwrap();

        // 造一个"上一版"目录 + 一个认不出的目录
        let base = root.join(doc_key(&doc).unwrap());
        let old = base.join(format!("v{}", SCHEMA - 1));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("00001.json"), "{}").unwrap();
        let alien = base.join("not-a-version");
        std::fs::create_dir_all(&alien).unwrap();

        save_page(&doc, &page(1, vec![line("正文", Band::Body)])).unwrap();

        assert!(!old.exists(), "旧 schema 目录必须被清掉");
        assert!(alien.exists(), "认不出的目录名不许删");
        assert_eq!(load_page(&doc, 1).map(|c| c.page), Some(1), "当前版本必须可读");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `SCHEMA` 变了 ⇒ 旧缓存**不得**被读到（fail-closed），而不是"尽量用"。
    /// 能红验证：把 `load_page` 里的 schema 断言删掉 ⇒ 这条立刻红。
    #[test]
    fn schema_mismatch_is_treated_as_absent() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_OCR_ROOT", tmp_dir("schema"));
        let doc = std::env::temp_dir().join("kmp-ocr-cache-test-doc2.pdf");
        std::fs::write(&doc, b"%PDF-1.4 fake2").unwrap();
        let mut cp = page(7, vec![line("正文", Band::Body)]);
        save_page(&doc, &cp).unwrap();
        assert!(load_page(&doc, 7).is_some());
        cp.schema = SCHEMA + 1;
        // 直接写进同一路径（模拟"旧版本留下的文件"）
        let p = page_file(&doc, 7).unwrap();
        std::fs::write(&p, serde_json::to_string(&cp).unwrap()).unwrap();
        assert!(load_page(&doc, 7).is_none(), "schema 不符必须当作不存在");
        let _ = std::fs::remove_dir_all(ocr_root());
    }

    /// 路径改名不该丢缓存（键是内容，不是路径）。
    #[test]
    fn doc_key_is_content_based_not_path_based() {
        let d = tmp_dir("key");
        let a = d.join("a.pdf");
        let b = d.join("renamed.pdf");
        std::fs::write(&a, b"same bytes here").unwrap();
        std::fs::copy(&a, &b).unwrap();
        assert_eq!(doc_key(&a).unwrap(), doc_key(&b).unwrap(), "内容相同则键相同");
        // ⚠ 这里**故意**让长度也变（原来是等长的 `b"different bytes"`）：
        //   2026-09-30 给 `doc_key` 加了备忘（戳 = 大小 + mtime），而 Windows 的 mtime
        //   更新粒度约 15 ms —— 同一 tick 内**等长**改写会让戳看起来没变，
        //   这条用例就变成"换个顺序就过"的 flaky。让长度变 ⇒ 断言重新是确定性的。
        std::fs::write(&b, b"different bytes, longer").unwrap();
        assert_ne!(doc_key(&a).unwrap(), doc_key(&b).unwrap(), "内容不同则键不同");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// **同一个文档问两次，只许真算一次**（2026-09-30：真机上 9.9 ms/页 的那笔开销）。
    ///
    /// ── 为什么断**计数**而不断时间 ──────────────────────────────────────────
    /// 时间断言在别人机器 / CI 上必然 flaky（本项目已有一条"训练人忽略红灯"的教训）；
    /// 而"有没有把那 1 MiB 再读一遍、再 sha1 一遍"是**确定性**的。
    ///
    /// 能红验证：把 `doc_key` 里查备忘那一段删掉 ⇒ 第 2 次断言立刻红。
    ///
    /// ⚠ 这个用例**不碰环境变量**（`doc_key` 与缓存根目录无关）⇒ 不必上 `ENV_LOCK`；
    ///   但它用**独占路径**记账，所以与并行跑的其它用例互不干扰。
    #[test]
    fn doc_key_is_memoized_until_the_file_changes() {
        let d = tmp_dir("keymemo");
        let p = d.join("book.pdf");
        std::fs::write(&p, b"first revision").unwrap();
        let id = p.to_string_lossy().to_string();

        let base = computes_for(&id);
        let a = doc_key(&p).unwrap();
        let b = doc_key(&p).unwrap();
        assert_eq!(a, b, "同一份没变过的文件，键必须稳定");
        assert_eq!(
            computes_for(&id) - base,
            1,
            "第二次仍在真算 ⇒ 备忘没生效（真机上这就是每页 9.9 ms）"
        );

        // 内容变了（大小也变）⇒ 必须重算，且键要变
        std::fs::write(&p, b"second revision, longer").unwrap();
        let c = doc_key(&p).unwrap();
        assert_ne!(a, c, "内容变了键必须变（否则缓存会指向另一本书）");
        assert_eq!(computes_for(&id) - base, 2, "文件戳变了必须重算");

        // 再问一次：又该走备忘
        assert_eq!(doc_key(&p).unwrap(), c);
        assert_eq!(computes_for(&id) - base, 2, "戳没变却又重算了 ⇒ 备忘没生效");

        let _ = std::fs::remove_dir_all(&d);
    }

    /// **`doc_key` 必须在原始字节上单射**：两个**字节不同**的文件不得共用同一个键。
    ///
    /// ── 这条钉的是哪一个具体口径 ─────────────────────────────────────────
    /// `doc_key` 的两处注释都自称键是 `sha1(前 1 MiB **字节** + "|" + 文件大小)`，
    /// 而 `compute_doc_key` 实现在摘要**之前**先过了一道
    /// `String::from_utf8_lossy(&hasher_input)`。
    /// `from_utf8_lossy` 是**多对一**的：PDF 头是二进制，过它等于先把信息丢掉再哈希 ——
    /// 而这正是注释里那句"字节"所声称不做的事。
    ///
    /// ── 丢信息的最短证明（下面三条前置断言就是它本身）────────────────────
    ///   · `[0x80]` 是**1 字节**非法序列 ⇒ lossy 把它变成 **1 个** `U+FFFD`；
    ///   · `[0xEF,0xBF,0xBD]` 是 **`U+FFFD` 自身的 3 字节 UTF-8 编码**（合法序列）
    ///     ⇒ lossy 原样保留，同样是 **1 个** `U+FFFD`。
    /// 两者**塌缩成同一个字符**。把它们**对调位置**塞进同一个 ASCII 前缀里，
    /// 就得到「**等长 + 字节不同 + lossy 后逐字节相同**」的一对文件。
    ///
    /// ── 为什么严重（它落在哪条链上）────────────────────────────────────
    /// 键决定**两条**缓存链的目录名（`ocr/cache` 与 `pages_cache` 的 `dir_for` 都走它）
    /// ⇒ 键碰撞 = 两份不同的书共用一个目录 = 读到**另一本书**的识别文本 / 页面位图。
    /// 这与本文件头反复强调的「症状只是以前能点的地方点不出来了」同一等级。
    ///
    /// ── 前置断言为什么必须写在前面 ─────────────────────────────────────
    /// 不先把「夹具确实等长 / 确实字节不同 / 确实 lossy 相同」证死，本条的失败就有
    /// **两种**原因（夹具写错、键算错）⇒ 那就不是一个干净的判据。先断这三条，
    /// 本条的红**唯一**落在 `doc_key` 上。
    #[test]
    fn doc_key_distinguishes_bytes_that_from_utf8_lossy_collapses() {
        let d = tmp_dir("keylossy");
        let a = d.join("a.pdf");
        let b = d.join("b.pdf");
        // 前缀取 ASCII ⇒ lossy 的差异**只**可能来自那两段二进制的位置。
        let x: &[u8] = b"%PDF-1.4 \x80\xEF\xBF\xBD";
        let y: &[u8] = b"%PDF-1.4 \xEF\xBF\xBD\x80";
        // ① 等长 —— 否则 `|{size}` 后缀就先把两者分开了，碰撞根本没机会成立
        assert_eq!(x.len(), y.len(), "夹具前提：两个文件必须等长");
        // ② 字节确实不同（否则本条测的就不是"区分"）
        assert_ne!(x, y, "夹具前提：两个文件必须字节不同");
        // ③ lossy 后逐字节相同 —— 这就是"信息被丢掉"的可复现证据
        assert_eq!(
            String::from_utf8_lossy(x),
            String::from_utf8_lossy(y),
            "夹具前提：lossy 必须把两者塌缩成同一个串（否则第 ④ 条没有意义）"
        );

        std::fs::write(&a, x).unwrap();
        std::fs::write(&b, y).unwrap();
        // ④ 判据本体
        assert_ne!(
            doc_key(&a).unwrap(),
            doc_key(&b).unwrap(),
            "字节不同的两份文档共用了一个内容键 ⇒ 两条缓存链会互相污染（读到另一本书）"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
