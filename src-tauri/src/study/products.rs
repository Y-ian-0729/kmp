//! KMP 学习区 · **成品页缓存**（阶段 1A：把"排版"变成一次性的事）
//!
//! ── 它与 `pages_cache` 的分工 ────────────────────────────────────────────
//! `pages_cache` 存的是 **PDF 的页面位图**（`<doc_key>/v2/00001.jpg`）；
//! 这里存的是 **连续文档排好版的成品页 HTML**（`<doc_key>/v1/p00001.html`）。
//! 两者服务同一件事的两个半边：**打开时不再重排、不再重渲**。
//!
//! ── 为什么"每页一段 HTML"而不是"整篇一段 HTML + 页高数组" ──────────────
//! ① 打开时只读**首屏那几页**（一页几 KB），整篇一段就得整篇传一遍；
//! ② 页与页之间可以独立失效/重排，将来改分页算法也只影响有变化的页；
//! ③ 磁盘上能直接看见"排到第几页了"，坏一页不影响其它页。
//!
//! ── 键与失效 ────────────────────────────────────────────────────────────
//! `doc_key` **复用** `ocr::cache::doc_key`（内容寻址，`sha1(前 1 MiB + "|" + 大小)`）
//! —— 项目里所有"跟着这份文档走"的缓存都必须是同一个键，否则清理与失效会分叉。
//!
//! 失效判据**两层**，缺一不可：
//!   · `schema != SCHEMA`：**分页算法/存储格式**变了（目录名带版本，整目录作废）；
//!   · `source_sig`（`"<字节数>|<mtime 毫秒>"`）与当前文件对不上：**源文件被换过**
//!     （同一秒内同名替换、重新导入都可能发生）。
//!
//! ⚠ 只靠 `doc_key` 不够：`doc_key` 是**内容**寻址，而"排版结果"还取决于
//!   **页宽页高与引擎版本**。同一份内容、不同页宽 ⇒ 应当是不同的成品。
//!   所以清单里单独记 `pageWidth/pageHeight/engine`，三者任一不符也当没有。

use std::path::{Path, PathBuf};

/// 成品页存储 schema。**改它 = 把所有既有成品判为失效**（目录名里带它）。
///
/// 演进记录：
///   · `1`：页 HTML 里图片是**内联 base64**（`<img src="data:image/png;base64,…">`）。
///   · `2`（2026-11-19 · master 拍板「PPT 每次打开都要渲染那个问题」）：图片改成
///     **按内容编号的侧文件**（`img/<sha1>.<ext>`），页 HTML 里只留 `data-kmp-img="<sha1>"`。
///     理由：实测真机那份 12 页 PPT 的成品共 **104.9 MB**，其中图片 base64 占
///     **101.9 MB（97%）**，而全篇只有 **23 张不同图**、唯一内容 34.2 MB
///     ⇒ 同一张图在 12 页之间被重复内联了 **三遍以上**（页内唯一合计 96.9 MB）。
///     不抽出侧文件，「按页懒读」也没有意义：单页仍是 8.7 MB 上下。
pub const SCHEMA: u32 = 2;

/// 分页引擎版本号。**算法改了必须改它** —— 磁盘上的 HTML 是"排好的结果"，
/// 它不会因为代码变了而自己变对新算法。
///
/// 演进记录（写在这里，是因为"为什么这份成品突然被重排"以后一定会被问到）：
///   · `paged-1`：`<pre>` 整块挪页（不切）。
///   · `paged-2`：`<pre>` 改成**按行切**、无换行时按字符切。原来那版遇到
///     "整篇 txt 只有一段、没有任何换行"时，会把它整块推到下一页，
///     下一页又装不下 ⇒ 落到"空页硬放" ⇒ 整篇挤在一页里被裁掉。
///     症状是"这份 txt 只有一页，后面的内容看不见了"，所以必须重排一遍。
///   · `paged-3`：页内正文容器不再吃 `.study-doc__flow` 的 `width: 100%`
///     （绝对定位下它会让 `right` 失效 ⇒ 正文比页边距宽出约 8%，右端被裁）。
///     正文宽变了 ⇒ 每页装得下的字也变了 ⇒ 旧成品必须重排。
///   · `paged-4`：分页前先把正文**序列化再解析**一遍，让"现场排的树"与
///     "读盘复原的树"是同一种树。原来那版，docx 现场排出 22 块、溢出 0，
///     关掉再打开读回同一份 HTML 却变成 26 块、溢出 17px —— 因为浏览器解析
///     `<table>` 会自动补 `<tbody>`、`<p>` 里的块级元素会被拆分配平，
///     而 JS 直接建 DOM 时不会。症状是"第一次打开好好的，再打开最后一行
///     被裁掉"。这是 1B 验收抓到的缺陷，所以成品必须整体重排一次。
///   · `paged-5`：`code` / `data` / `sheet` / `slides` / `word` / `image`
///     也接进成品页（阶段 1C 与阶段 2）。它们原来每次打开都在**自然宽度**下
///     现排一次，表格列宽与代码折行跟着窗口走 —— 这也是"渲染器和页面对不上"
///     的一部分。接进来之后它们在**固定页宽**下排一次、逐页落盘。
///     图片另有差别：只存清单不存页内容（原图就在磁盘，再存一份 base64 等于
///     把文件翻倍），所以图片的旧"成品"本来就不存在，这里只是把清单格式统一了。
///   · `paged-6`：分页器改成**向深处找切点**（`splitDeep`），并且表格能**按行切**
///     （`thead` 复制到下一页）。原来只在顶层判断"这一块能不能按行切"，
///     而各渲染器的产物都是"包装层套包装层"（`section > div > table > tbody > tr`），
///     顶层那块既不是段落、也没有兄弟可挪 ⇒ 一张 60 行的成绩表整块塞进一页，
///     溢出 610px 被裁掉一大半。现在同一份表会按行分成多页，
///     每页都带着表头，翻过去还知道每列是什么。
///   · `paged-7`：代码块（`pre.study-doc__code`）改成**按行元素**切，并且切完
///     把"文字被抽走但空壳还在"的行删掉。原来它走通用的按字符切：代码块里
///     行与行之间没有换行符（每行一个 `span.code-line`，靠 `display:block` 分行），
///     于是 ① 一行代码会被劈到两页上；② 前半页里被清空的上百个 `span` 仍然
///     每行占 19.2px，实测占掉 4211px 而一页只有 1077px 可用 ⇒
///     **代码只显示几十行、下面一大片空白、翻页还是空白**。同一处修法也让
///     md/txt 里被按字符切开的段落不再留空行壳。
///   · `paged-8`：图片不再内联进页 HTML，改成**侧文件**（见 `SCHEMA` 的演进记录）。
///     页里的 `<img src="data:…">` 落盘时换成等价的 `<img data-kmp-img="<sha1>">`
///     （`src` 被摘掉、`width`/`height`/`style` 一律原样保留），读页时再按编号填回。
///     这不是"降质"：字节逐个相同，只是同一张图全篇只存一份。
pub const ENGINE: &str = "paged-8";

/// 成品页目录根。自检隔离用 `KMP_STUDY_PRODUCTS_ROOT` 覆盖。
pub fn root() -> PathBuf {
    match std::env::var_os("KMP_STUDY_PRODUCTS_ROOT") {
        Some(v) => PathBuf::from(v),
        None => crate::kmp_dirs::app_data_dir().join("study-products"),
    }
}

/// 该文档的成品页目录：`<root>/<doc_key>/v<SCHEMA>/`。
pub fn dir_for(doc_path: &Path) -> Result<PathBuf, String> {
    let key = crate::study::ocr::cache::doc_key(doc_path)?;
    Ok(root().join(key).join(format!("v{SCHEMA}")))
}

fn page_file(doc_path: &Path, page: u32) -> Result<PathBuf, String> {
    Ok(dir_for(doc_path)?.join(format!("p{page:05}.html")))
}

fn manifest_file(doc_path: &Path) -> Result<PathBuf, String> {
    Ok(dir_for(doc_path)?.join("manifest.json"))
}

// ── 清单 ────────────────────────────────────────────────────────────────

/// 成品页的清单。
///
/// 字段名刻意与前端 TS 接口**逐字一致**（`#[serde(rename_all = "camelCase")]`），
/// 由 `cross_end_dto_reconciliation_tests` 那一套口径盯着。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProductManifest {
    /// 存储 schema（写时由后端填，前端传什么都不算数）。
    pub schema: u32,
    /// 分页引擎版本（前端传，后端只做校验）。
    pub engine: String,
    /// 成品页宽（CSS px）。**固定值**，不跟窗口走 —— 这正是"拉到多宽都不重排"的前提。
    pub page_width: f64,
    /// 成品页高（CSS px）。
    pub page_height: f64,
    /// 共几页。
    pub pages: u32,
    /// 全部页都已落盘。
    pub complete: bool,
    /// 源文档格式（`md` / `txt` …）。打开时据此决定用哪条链。
    pub format: String,
    /// 源文件字节数（写时由后端回填）。
    pub bytes: u64,
    /// `"<字节数>|<mtime 毫秒>"`。与当前文件不符 ⇒ 整份作废。
    pub source_sig: String,
    /// 排完的时刻（毫秒纪元），仅用于展示与排查。
    pub built_at: i64,
    /// 排版要用的附加 CSS（阶段 1B 起）。
    ///
    /// 目前只有 docx 会用到：`docx-preview` 自生成的那份 `<style>`（823 字符，
    /// 全部以 `.docx` 为前缀）不在页 HTML 里，而秒开那条路**没有跑 docx-preview**，
    /// 生成不出它。不随清单存下来，秒开时整页会退回浏览器默认样式
    /// （段落挤成一团、表格没有边框）。其它格式是空串。
    ///
    /// `#[serde(default)]` 必须留：1A 时期落盘的清单里没有这个键，
    /// 不加的话读旧清单会整份反序列化失败（表现为"每次打开都重排一遍"）。
    #[serde(default)]
    pub style_css: String,
}

impl Default for ProductManifest {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            engine: ENGINE.to_string(),
            page_width: 0.0,
            page_height: 0.0,
            pages: 0,
            complete: false,
            format: String::new(),
            bytes: 0,
            source_sig: String::new(),
            built_at: 0,
            style_css: String::new(),
        }
    }
}

/// 源文件的身份：`"<字节数>|<mtime 毫秒>"`。读不到返回 `None`。
///
/// ⚠ 与 `ocr::cache` 的 `(len, mtime 纳秒)` 不共用是**故意**的：那个是**内容键**的
///   记忆（要和 sha1 一起用），这里是**失效判据**（只在本模块内比较）。
///   共用会诱使别人把 mtime 当成内容身份，那是错的。
pub fn source_sig(doc_path: &Path) -> Option<String> {
    let md = std::fs::metadata(doc_path).ok()?;
    let ms = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    Some(format!("{}|{}", md.len(), ms))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 读清单。**任何一项对不上都当没有**（宁可重排一次，也不拿旧成品充数）。
///
/// 对着的判据有四个：`schema`、`engine`、`source_sig`、以及"页数 > 0"。
pub fn read_manifest(doc_path: &Path) -> Option<ProductManifest> {
    let p = manifest_file(doc_path).ok()?;
    let raw = std::fs::read(&p).ok()?;
    let m: ProductManifest = serde_json::from_slice(&raw).ok()?;
    if m.schema != SCHEMA || m.engine != ENGINE {
        return None;
    }
    if m.pages == 0 || m.page_width <= 0.0 || m.page_height <= 0.0 {
        return None;
    }
    // 源文件被换过 ⇒ 排好的页对新内容没有意义。
    let now = source_sig(doc_path)?;
    if m.source_sig != now {
        return None;
    }
    Some(m)
}

/// 写清单（原子写）。`schema` / `bytes` / `source_sig` / `built_at` 一律**后端回填**，
/// 前端传进来的这四个字段被无条件覆盖 —— 它们是不可信输入。
pub fn write_manifest(doc_path: &Path, m: &ProductManifest) -> Result<ProductManifest, String> {
    let sig = source_sig(doc_path).ok_or("读不到源文件（清单无法记下它的身份）")?;
    let bytes = std::fs::metadata(doc_path).map(|md| md.len()).unwrap_or(0);
    let mut out = m.clone();
    out.schema = SCHEMA;
    out.engine = ENGINE.to_string();
    out.bytes = bytes;
    out.source_sig = sig;
    out.built_at = now_ms();
    let p = manifest_file(doc_path)?;
    let dir = p.parent().ok_or("清单文件无父目录")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("建成品页目录失败: {e}"))?;
    let raw = serde_json::to_vec(&out).map_err(|e| format!("清单序列化失败: {e}"))?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, &raw).map_err(|e| format!("写成品页清单失败: {e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("成品页清单改名失败: {e}"))?;
    Ok(out)
}

// ── 页 ──────────────────────────────────────────────────────────────────

/// 读一页的成品 HTML（**图片仍是占位**，见下）。
///
/// ⚠ 读不到就**报错**，不返回空串 —— 空串会让这一页静默变成**空白纸**，
///   看起来像"这一页本来就没内容"（与 `pages_cache::read_page` 同一条纪律）。
///
/// 2026-11-19 起这页里的图片是 `data-kmp-img="<sha1>.<ext>"` 占位，**不内联 base64**：
/// 真机那份 12 页 PPT 里，单页最大 21.7 MB（整篇 105 MB），一次性连图搬过来
/// 恰恰是"打开要等好几秒"的原因；而这一页的**标记**只有 18 KB。
/// 前端先把标记摆出来、字立刻可见，再按占位逐张补图（`read_image_b64`），
/// 同一张图在一次打开里只取一次。
/// 需要"连图整页"的场合（对账、导出）用 [`read_page_inlined`]。
pub fn read_page(doc_path: &Path, page: u32) -> Result<String, String> {
    if page == 0 {
        return Err("页码从 1 开始".into());
    }
    let p = page_file(doc_path, page)?;
    let raw = std::fs::read_to_string(&p).map_err(|e| format!("读成品页失败（第 {page} 页）: {e}"))?;
    Ok(raw)
}

/// 读一页并把图片 base64 填回去（与落盘前**逐字节相同**）。
///
/// 给对账/导出一类需要"整页原样"的场合用；正常阅读走 [`read_page`] + 逐张补图。
pub fn read_page_inlined(doc_path: &Path, page: u32) -> Result<String, String> {
    let raw = read_page(doc_path, page)?;
    inline_images(doc_path, &raw)
}

/// 落一页成品 HTML（原子写）。
///
/// 与 `pages_cache::save_page` 不同，这里**总是重写**：分页结果不是"渲染像素"，
/// 它是"排版决定"，同一份源文件用同一版引擎重排应当得到同样结果，但**不能假设**
/// —— 所以不做"已存在就跳过"，否则改了算法却看不出变化。
///
/// 写之前先把页内 `src="data:image/…"` 的图片**抽成侧文件**（`img/<sha1>.<ext>`），
/// 页里换成 `data-kmp-img="<sha1>.<ext>"`。同一张图在 12 页里出现 6 次也只存一份；
/// 读页时再填回（`read_page`）。返回值是**实际落盘的页字节数**（外置之后小得多）。
pub fn write_page(doc_path: &Path, page: u32, html: &str) -> Result<u32, String> {
    if page == 0 {
        return Err("页码从 1 开始".into());
    }
    let slim = externalize_images(doc_path, html)?;
    let p = page_file(doc_path, page)?;
    let dir = p.parent().ok_or("成品页路径无父目录")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("建成品页目录失败: {e}"))?;
    let tmp = p.with_extension("html.tmp");
    std::fs::write(&tmp, slim.as_bytes()).map_err(|e| format!("写成品页失败: {e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("成品页改名失败: {e}"))?;
    Ok(slim.len() as u32)
}

/// 已落盘的页码（升序）。
pub fn list(doc_path: &Path) -> Vec<u32> {
    let Ok(dir) = dir_for(doc_path) else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<u32> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "html").unwrap_or(false))
        .filter_map(|e| {
            e.path()
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.trim_start_matches('p').parse::<u32>().ok())
        })
        .collect();
    out.sort_unstable();
    out
}

/// 体积与页数。
///
/// `bytes` 里**含图片侧文件**（`img/` 目录）—— 否则外置之后这个数字会从 105 MB
/// 掉到 3 MB，"占用空间"就成了一句假话。页数只数 `.html`。
pub fn stats(doc_path: &Path) -> (u32, u64) {
    let Ok(dir) = dir_for(doc_path) else { return (0, 0) };
    let Ok(rd) = std::fs::read_dir(&dir) else { return (0, 0) };
    let mut n = 0u32;
    let mut bytes = 0u64;
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.extension().map(|x| x == "html").unwrap_or(false) {
            n += 1;
            bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
        } else if p.is_dir() {
            // 图片侧文件所在目录（`img/`）。
            if let Ok(sub) = std::fs::read_dir(&p) {
                for se in sub.filter_map(|x| x.ok()) {
                    bytes += se.metadata().map(|m| m.len()).unwrap_or(0);
                }
            }
        }
    }
    (n, bytes)
}

// ── 图片侧文件（SCHEMA 2）─────────────────────────────────────────────────
//
// 为什么要有这一层：真机那份 12 页 PPT 的成品共 105 MB，其中图片 base64 占 102 MB
// （97%），而全篇只有 23 张不同图 —— 同一张图在页与页之间被重复内联了三遍以上。
// 不把它抽出来的话，「按页懒读」等于没做：单页仍是 8.7 MB。
//
// ⚠ 这里**不做任何转码**：解出来的字节原样落盘、读回时原样 base64 回去，
//   前端拿到的 HTML 与落盘前逐字节相同。**不压缩、不降分辨率**。

/// 图片侧文件目录：`<成品目录>/img/`。
fn img_dir(doc_path: &Path) -> Result<PathBuf, String> {
    let dir = dir_for(doc_path)?;
    Ok(dir.join("img"))
}

/// 把 `data:image/png;base64,AAA…` 解析成 `(扩展名, 原始字节)`。
fn decode_data_uri(uri: &str) -> Option<(String, Vec<u8>)> {
    let rest = uri.strip_prefix("data:image/")?;
    let (mime, b64) = rest.split_once(";base64,")?;
    let ext = match mime {
        "png" => "png",
        "jpeg" | "jpg" => "jpg",
        "gif" => "gif",
        "webp" => "webp",
        "bmp" => "bmp",
        _ => return None,
    };
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    Some((ext.to_string(), bytes))
}

/// 扩展名 → data URI 里的 mime 段。
fn mime_of_ext(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => "",
    }
}

/// 逐条重写 `<img …>` 标签，标签外的内容原样保留。
///
/// 手写扫描而不上正则：项目里**没有 `regex` 依赖**，为了这一个用例引一个大依赖
/// 不划算；而且这里要处理的形态非常固定（渲染器产出的 `<img>`，属性值里不会有 `>`）。
fn rewrite_img_tags<F>(html: &str, mut rewrite: F) -> Result<String, String>
where
    F: FnMut(&str) -> Result<String, String>,
{
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    while let Some(off) = html[i..].find("<img") {
        let start = i + off;
        out.push_str(&html[i..start]);
        let end = match html[start..].find('>') {
            Some(o) => start + o + 1,
            None => {
                // 没有闭合的标签：后半段原样收下，不再动它。
                out.push_str(&html[start..]);
                return Ok(out);
            }
        };
        out.push_str(&rewrite(&html[start..end])?);
        i = end;
    }
    out.push_str(&html[i..]);
    Ok(out)
}

/// 把页里内联的 base64 图片抽成侧文件，页内换成 `data-kmp-img="<sha1>.<ext>"`。
///
/// 返回**外置之后**的页 HTML（原 HTML 不动）。同一张图（内容相同）只写一次文件。
pub fn externalize_images(doc_path: &Path, html: &str) -> Result<String, String> {
    if !html.contains(";base64,") {
        return Ok(html.to_string());
    }
    let dir = img_dir(doc_path)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("建图片侧文件目录失败: {e}"))?;
    rewrite_img_tags(html, |tag| {
        let Some(pos) = tag.find("src=\"data:image/") else {
            return Ok(tag.to_string());
        };
        let val_start = pos + "src=\"".len();
        let Some(q_off) = tag[val_start..].find('"') else {
            return Ok(tag.to_string());
        };
        let val_end = val_start + q_off;
        let Some((ext, bytes)) = decode_data_uri(&tag[val_start..val_end]) else {
            // 解不出来（比如 svg 里带引号）就原样留着：宁可这一页大一点，也不能把内容弄坏。
            return Ok(tag.to_string());
        };
        let name = format!("{}.{ext}", crate::dedup::sha1_bytes_hex(&bytes));
        let f = dir.join(&name);
        if !f.is_file() {
            let tmp = dir.join(format!("{name}.tmp"));
            std::fs::write(&tmp, &bytes).map_err(|e| format!("写图片侧文件失败: {e}"))?;
            std::fs::rename(&tmp, &f).map_err(|e| format!("图片侧文件改名失败: {e}"))?;
        }
        let mut out = String::with_capacity(tag.len());
        out.push_str(&tag[..pos]);
        out.push_str("data-kmp-img=\"");
        out.push_str(&name);
        out.push('"');
        out.push_str(&tag[val_end + 1..]);
        Ok(out)
    })
}

/// 把 `data-kmp-img="<name>"` 填回成 `src="data:image/…;base64,…"`。
///
/// 侧文件丢了就**报错**（不放破图、不静默留白）—— 上层据此判这份成品作废、
/// 退回重排一次自愈。
pub fn inline_images(doc_path: &Path, html: &str) -> Result<String, String> {
    if !html.contains("data-kmp-img=") {
        return Ok(html.to_string());
    }
    let dir = img_dir(doc_path)?;
    use base64::Engine as _;
    rewrite_img_tags(html, |tag| {
        let Some(pos) = tag.find("data-kmp-img=\"") else {
            return Ok(tag.to_string());
        };
        let val_start = pos + "data-kmp-img=\"".len();
        let Some(q_off) = tag[val_start..].find('"') else {
            return Ok(tag.to_string());
        };
        let val_end = val_start + q_off;
        let name = &tag[val_start..val_end];
        let bytes = std::fs::read(dir.join(name))
            .map_err(|e| format!("读图片侧文件失败（{name}）: {e}"))?;
        let ext = Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let mime = mime_of_ext(ext);
        if mime.is_empty() {
            return Err(format!("图片侧文件扩展名不认识（{name}）"));
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let mut out = String::with_capacity(tag.len() + b64.len());
        out.push_str(&tag[..pos]);
        out.push_str("src=\"data:");
        out.push_str(mime);
        out.push_str(";base64,");
        out.push_str(&b64);
        out.push('"');
        out.push_str(&tag[val_end + 1..]);
        Ok(out)
    })
}

/// 单张图片按编号取出（`data:` URI 里的 base64 正文，不含前缀）。
///
/// 给前端"先把页骨架摆出来、图滚到再补"用：一次只搬一张图，不再搬整页。
pub fn read_image_b64(doc_path: &Path, name: &str) -> Result<String, String> {
    // 只认「<hex>.<ext>」这种我们自己写出来的文件名，拒绝任何路径成分。
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.starts_with('.')
    {
        return Err("图片名不合法".into());
    }
    let dir = img_dir(doc_path)?;
    let bytes = std::fs::read(dir.join(name)).map_err(|e| format!("读图片侧文件失败（{name}）: {e}"))?;
    use base64::Engine as _;
    Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 这些用例都改**进程级环境变量** `KMP_STUDY_PRODUCTS_ROOT`，`cargo test` 默认多线程
    /// ⇒ 不加锁会互相串台（`pages_cache` 的注释里记着同一课）。
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_env() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kmp-products-test-{tag}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn doc(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, body.as_bytes()).unwrap();
        p
    }

    /// 一页写进去、读回来、清单对得上、页号清单升序。
    #[test]
    fn page_and_manifest_roundtrip() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PRODUCTS_ROOT", tmp("roundtrip"));
        let d = tmp("roundtrip-doc");
        let f = doc(&d, "a.md", "# 标题\n\n正文一段。\n");

        assert!(read_manifest(&f).is_none(), "没排过就该没有清单");
        assert!(read_page(&f, 1).is_err(), "没落盘就该报错，不许给空串");

        write_page(&f, 1, "<p>第一页</p>").unwrap();
        write_page(&f, 2, "<p>第二页</p>").unwrap();
        assert_eq!(read_page(&f, 1).unwrap(), "<p>第一页</p>");
        assert_eq!(list(&f), vec![1, 2]);

        let m = ProductManifest {
            page_width: 800.0,
            page_height: 1132.0,
            pages: 2,
            complete: true,
            format: "md".into(),
            ..Default::default()
        };
        let stored = write_manifest(&f, &m).unwrap();
        assert_eq!(stored.schema, SCHEMA);
        assert_eq!(stored.engine, ENGINE);
        assert!(stored.source_sig.contains('|'), "签名必须带分隔符");
        assert!(stored.built_at > 0);
        assert_eq!(stored.bytes, std::fs::metadata(&f).unwrap().len());

        let back = read_manifest(&f).expect("刚写完就该读得到");
        assert_eq!(back, stored);
        let _ = std::fs::remove_dir_all(root());
    }

    /// 源文件被换过 ⇒ 清单**必须**作废（哪怕页文件还在盘上）。
    ///
    /// 这条是本模块最要紧的判据：漏了它，用户改完文档再打开看到的是**旧内容**，
    /// 而且看起来完全正常（页数、页宽都对，只是字不对）。
    #[test]
    fn stale_source_invalidates_manifest() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PRODUCTS_ROOT", tmp("stale"));
        let d = tmp("stale-doc");
        let f = doc(&d, "b.md", "第一版内容\n");
        write_page(&f, 1, "<p>旧</p>").unwrap();
        let m = ProductManifest {
            page_width: 800.0,
            page_height: 1132.0,
            pages: 1,
            complete: true,
            format: "md".into(),
            ..Default::default()
        };
        write_manifest(&f, &m).unwrap();
        assert!(read_manifest(&f).is_some());

        // 换内容（长度也变，保证 sig 一定不同）
        std::thread::sleep(std::time::Duration::from_millis(20));
        doc(&d, "b.md", "第二版内容，长很多很多很多\n");
        assert!(
            read_manifest(&f).is_none(),
            "源文件换了 ⇒ 旧成品必须作废（否则打开看到的是旧内容）"
        );
        let _ = std::fs::remove_dir_all(root());
    }

    /// 页宽/页高/页数缺失的清单也要当没有 —— 页盒尺寸算不出来就没法"秒开"。
    #[test]
    fn incomplete_manifest_is_rejected() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PRODUCTS_ROOT", tmp("incomplete"));
        let d = tmp("incomplete-doc");
        let f = doc(&d, "c.md", "内容\n");
        // 直接手写一份"页数为 0"的清单（模拟排了一半就被杀掉）
        let m = ProductManifest {
            page_width: 800.0,
            page_height: 1132.0,
            pages: 0,
            complete: false,
            format: "md".into(),
            ..Default::default()
        };
        write_manifest(&f, &m).unwrap();
        assert!(read_manifest(&f).is_none(), "pages=0 的清单不算成品");
        let _ = std::fs::remove_dir_all(root());
    }

    /// 页码从 1 开始；别名/非数字文件名不许污染清单。
    #[test]
    fn page_numbers_start_at_one() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PRODUCTS_ROOT", tmp("pages"));
        let d = tmp("pages-doc");
        let f = doc(&d, "d.md", "内容\n");
        assert!(write_page(&f, 0, "x").is_err());
        assert!(read_page(&f, 0).is_err());
        write_page(&f, 12, "x").unwrap();
        write_page(&f, 3, "y").unwrap();
        assert_eq!(list(&f), vec![3, 12]);
        let dir = dir_for(&f).unwrap();
        std::fs::write(dir.join("cover.html"), b"junk").unwrap();
        assert_eq!(list(&f), vec![3, 12], "非 pNNNNN 命名不得进清单");
        let _ = std::fs::remove_dir_all(root());
    }

    /// 一像素不到的 PNG（真图，不是随手编的字节）—— 用它确认"解出来再 base64 回去"
    /// 是**逐字节相同**的，不是换了张图。
    const TINY_PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

    fn img_tag(b64: &str, extra: &str) -> String {
        format!("<img src=\"data:image/png;base64,{b64}\"{extra}>")
    }

    /// 外置 + 填回必须**逐字节往返**，且 `width`/`height`/`style` 一个都不能动。
    ///
    /// 为什么这条最要紧：这个改动的全部承诺是"画面和原来完全一样，只是不再重复存"。
    /// 一旦往返有偏差，用户看到的就是"图变了/歪了/丢了"，而这在小图上肉眼看不出来。
    #[test]
    fn images_roundtrip_byte_for_byte() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PRODUCTS_ROOT", tmp("img-roundtrip"));
        let d = tmp("img-roundtrip-doc");
        let f = doc(&d, "e.md", "内容\n");

        let tag = img_tag(
            TINY_PNG_B64,
            " width=\"960\" height=\"540\" style=\"position: absolute; left: 0px;\"",
        );
        let page = format!("<div class=\"a\">文字<img src=\"x.png\">不动</div>{tag}<span>尾</span>");
        let written = write_page(&f, 1, &page).unwrap();

        // 盘上的页必须**变小**、并且不再含 base64。
        let on_disk = std::fs::read_to_string(page_file(&f, 1).unwrap()).unwrap();
        assert!(!on_disk.contains(";base64,"), "图片必须已抽出侧文件");
        assert!(on_disk.contains("data-kmp-img="), "必须留占位编号");
        assert!(on_disk.len() < page.len(), "外置之后页必须变小");
        assert_eq!(written as usize, on_disk.len(), "返回值 = 实际落盘字节数");

        // **阅读路径**读到的仍是占位（轻量）——这是"字立刻可见"的前提。
        let light = read_page(&f, 1).unwrap();
        assert_eq!(light, on_disk);
        assert!(!light.contains(";base64,"), "阅读路径不许把 21 MB 图搬过来");

        // **原样路径**必须与落盘前逐字节相同。
        assert_eq!(read_page_inlined(&f, 1).unwrap(), page, "填回后必须与写入时一模一样");

        // `src="x.png"` 这种非 base64 的图不许被动。
        assert!(read_page_inlined(&f, 1).unwrap().contains("<img src=\"x.png\">"));
        let _ = std::fs::remove_dir_all(root());
    }

    /// **同一张图在 12 页里出现 6 次，侧文件只存一份。**
    ///
    /// 这就是整个改动的收益来源：真机那份 PPT 是 12 页 105 MB、图片占 102 MB，
    /// 而全篇只有 23 张不同图。若每页各存一份，"按页懒读"也救不了。
    #[test]
    fn same_image_is_stored_once_across_pages() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PRODUCTS_ROOT", tmp("img-dedup"));
        let d = tmp("img-dedup-doc");
        let f = doc(&d, "f.md", "内容\n");

        let tag = img_tag(TINY_PNG_B64, " width=\"10\" height=\"10\"");
        for page in 1..=6u32 {
            write_page(&f, page, &format!("<p>{page}</p>{tag}")).unwrap();
        }
        let dir = img_dir(&f).unwrap();
        let files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .collect();
        assert_eq!(files.len(), 1, "同一张图跨页只许存一份，实际 {}", files.len());

        // 每一页都还得能原样读回来（不许因为共用而串页）。
        for page in 1..=6u32 {
            let h = read_page_inlined(&f, page).unwrap();
            assert!(h.contains(TINY_PNG_B64), "第 {page} 页的图没填回来");
        }
        let _ = std::fs::remove_dir_all(root());
    }

    /// 侧文件被删（用户清缓存、或者磁盘坏了）⇒ 要图时必须**报错**，不许给破图或空白。
    ///
    /// 报错之后前端会把那一格标成"图没取到"（并在重开时退回重排一次自愈），
    /// 但绝不会悄悄少一张图。
    #[test]
    fn missing_image_file_makes_read_page_fail() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PRODUCTS_ROOT", tmp("img-missing"));
        let d = tmp("img-missing-doc");
        let f = doc(&d, "g.md", "内容\n");
        write_page(&f, 1, &img_tag(TINY_PNG_B64, " width=\"10\" height=\"10\"")).unwrap();
        let dir = img_dir(&f).unwrap();
        for e in std::fs::read_dir(&dir).unwrap().filter_map(|x| x.ok()) {
            std::fs::remove_file(e.path()).unwrap();
        }
        // 阅读路径照旧给标记（字还能读，这是刻意的）。
        assert!(read_page(&f, 1).unwrap().contains("data-kmp-img="));
        // 要图才报错。
        let err = read_page_inlined(&f, 1).unwrap_err();
        assert!(err.contains("读图片侧文件失败"), "实际错误：{err}");
        let _ = std::fs::remove_dir_all(root());
    }

    /// 按编号取单张图：给"骨架先摆、图滚到再补"用；带路径成分的一律拒。
    #[test]
    fn read_image_b64_returns_body_and_rejects_paths() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PRODUCTS_ROOT", tmp("img-one"));
        let d = tmp("img-one-doc");
        let f = doc(&d, "h.md", "内容\n");
        write_page(&f, 1, &img_tag(TINY_PNG_B64, " width=\"10\" height=\"10\"")).unwrap();

        let dir = img_dir(&f).unwrap();
        let name = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .find(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .unwrap();
        assert_eq!(read_image_b64(&f, &name).unwrap(), TINY_PNG_B64);
        for bad in ["", "../../settings.json", "img/x.png", "..\\x.png", ".hidden"] {
            assert!(read_image_b64(&f, bad).is_err(), "`{bad}` 必须被拒");
        }
        let _ = std::fs::remove_dir_all(root());
    }
}
