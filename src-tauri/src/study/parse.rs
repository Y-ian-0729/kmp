//! 学习区 · 文档解析：**原文纯文本（T_ref）+ 元数据**
//!
//! ── 职责为什么收窄到这一步（批3 指令 §五）─────────────────────────────
//! 本模块**不产出任何用于显示的 HTML**。显示由前端渲染器负责
//! （pdf.js / docx-preview / markdown-it）—— 那边才看得到版式、字体、表格边框。
//! 本模块只产出两样东西：
//!   ① 纯文本 T_ref —— 批3 判据1 的参照文本（前端渲染完取 textContent 得 T_dom，
//!      比对"等距抽取的 100 个片段有多少出现在 T_dom 里"）
//!   ② 元数据 —— 批3 判据2/3 用（PDF 页数 / docx 表格数 / docx 图片数）
//!
//! ── 为什么 T_ref 必须由 Rust 独立提取，而不是复用前端的 pdf.js 文本层 ──
//! 若两边都出自同一个库，**库自身的解析缺陷会同时出现在两边而互相抵消** ——
//! 渲染丢了半页、pdf.js 自己也少解析了半页，命中率照样 100%。
//! 只有两个独立实现互相对账，才能构成"渲染有没有丢原文"的真交叉验证。
//! 这正是判据1 把 T_ref 放在"后端"的原因。

use std::io::Read;
use std::path::Path;

/// 文档格式（按扩展名判定）。
///
/// ── 2026-11-12「格式扩展」批：6 种 → 12 种 ────────────────────────────────
/// 用户实测拖 `.doc` 进来「一直显示转换中」，根因是旧表只认 6 个扩展名，
/// 其余全部兜底成 `Txt` —— 二进制文件被当文本用 `<pre>` 原样吐出来，看着就是乱码。
///
/// ★ 为什么是**拆成 12 类**而不是"一个 ext 一个变体"：
///   判定的粒度决定前端渲染器的数量。每一种渲染器都对应一套排版策略，
///   把 40 多个扩展名压成 12 个**排版上真的不同**的类，前端才有的放矢。
///   （`.rs` 和 `.py` 排版完全一样 ⇒ 同一个 `Code`，语言在渲染时按扩展名再细分。）
///
/// ⚠ 变体的**顺序与字符串值**都是对外契约：
///   · 字符串值写进 `StudyDocEntry.format` → 落盘到书架 JSON 与 Tauri DTO，
///     前端 `ipc.ts::DocFormat` 与 `render/index.ts` 的 switch 逐字对应；
///   · **不许**随手改名或调序（JSON 里存过的值会对不上）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocFormat {
    Pdf,
    Docx,
    Md,
    Html,
    Txt,
    Image,
    /// `.doc` `.rtf` `.odt` `.wps` —— 需要结构化解析（RTF 分支已支持，其余要另存）
    Word,
    /// `.xlsx` `.xlsm` `.ods` `.csv` `.tsv` —— 表格
    Sheet,
    /// `.pptx` `.pptm` `.odp` —— 幻灯片
    Slides,
    /// 各种语言源码 / 配置 / 日志 —— 等宽 + 高亮
    Code,
    /// `.epub` —— 打包的电子书
    Epub,
    /// `.json` `.xml` `.yaml` 等结构化文本 —— 格式化或高亮显示
    Data,
    /// 认不出来的扩展名（`.exe` / `.zip` / 拼错的后缀）。
    ///
    /// ⚠ 它不是"第 13 种可渲染格式"，而是**失败态**：前端据此直说
    ///   「认不出这是什么格式」，而不是像旧版那样当文本读出一屏乱码。
    Unknown,
}

impl DocFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            DocFormat::Pdf => "pdf",
            DocFormat::Docx => "docx",
            DocFormat::Md => "md",
            DocFormat::Html => "html",
            DocFormat::Txt => "txt",
            DocFormat::Image => "image",
            DocFormat::Word => "word",
            DocFormat::Sheet => "sheet",
            DocFormat::Slides => "slides",
            DocFormat::Code => "code",
            DocFormat::Epub => "epub",
            DocFormat::Data => "data",
            DocFormat::Unknown => "unknown",
        }
    }

    /// 这个格式本身是不是纯文本（T_ref 可以直接从文件里读出来）。
    ///
    /// 单独成一个方法而不是在 `extract_text_native` 里散着写 `matches!`：
    /// 下面那个 match 是**穷尽**的，新增变体时编译器会强制在这里想一遍
    /// "它是文本吗"，而不是让新格式悄悄掉进 `Txt` 分支去读二进制。
    ///
    /// `allow(dead_code)` 的理由：生产代码用的是 `extract_text_native` 里那个
    /// 穷尽 match；本方法是给**未来给新格式加分支的人**和单测用的。
    /// 不加这条会挂一个 warning，而 warning 多了就没人看了。
    #[allow(dead_code)]
    pub fn is_text_like(self) -> bool {
        matches!(
            self,
            DocFormat::Md
                | DocFormat::Html
                | DocFormat::Txt
                | DocFormat::Code
                | DocFormat::Data
        )
    }
}

/// 按扩展名判定格式。
///
/// ── 兜底策略为什么**改掉**了（这是本批最关键的语义变更）──────────────────
/// 旧行为：未知扩展名 ⇒ `Txt`（注释原话「宁可当文本读，也不要直接报错」）。
/// 问题：`.exe` / `.zip` / `.docx` 拼错成 `.docx0` 全都被当文本读，
/// 屏幕上是一屏二进制乱码，用户唯一的感受是「这软件坏了」。**不报错**在
/// 这里并不等于友好 —— 它等于误导。
///
/// 新行为：只有**明确是文本**的扩展名才进 `Txt`，其余一律 `Unknown`，
/// 由 `extract_text_native` 直说「认不出这是什么格式」。
pub fn detect_format(path: &Path) -> DocFormat {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => DocFormat::Pdf,

        // ── Word 家族 ──────────────────────────────────────────────────
        "docx" | "docm" | "dotx" | "dotm" => DocFormat::Docx,
        "doc" | "dot" | "rtf" | "odt" | "ott" | "wps" | "wpt" => DocFormat::Word,

        // ── 表格家族 ───────────────────────────────────────────────────
        "xlsx" | "xlsm" | "xltx" | "ods" | "ots" | "csv" | "tsv" => DocFormat::Sheet,

        // ── 幻灯片家族 ─────────────────────────────────────────────────
        "pptx" | "pptm" | "potx" | "potm" | "ops" | "odp" | "otp" => DocFormat::Slides,

        // ── 网页与标记文本 ─────────────────────────────────────────────
        "md" | "markdown" | "mdown" | "mkd" => DocFormat::Md,
        "html" | "htm" | "xhtml" | "mht" | "mhtml" => DocFormat::Html,

        // ── 电子书 ─────────────────────────────────────────────────────
        "epub" => DocFormat::Epub,

        // ── 图片（判据4：原图显示）────────────────────────────────────────
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "ico" | "avif" => {
            DocFormat::Image
        }

        // ── 纯文本（明确是文本的才进来）───────────────────────────────────
        "txt" | "text" | "log" | "nfo" | "readme" => DocFormat::Txt,

        // ── 结构化数据文本：格式化后显示更好读 ─────────────────────────────
        "json" | "jsonc" | "json5" | "yaml" | "yml" | "toml" | "ini" | "cfg" | "conf"
        | "properties" | "xml" | "xsd" | "xsl" | "plist" | "reg" => DocFormat::Data,

        // ── 源码与脚本：等宽 + 高亮 ──────────────────────────────────────
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "vue" | "svelte" | "py" | "pyw"
        | "java" | "kt" | "kts" | "scala" | "groovy" | "go" | "c" | "h" | "cc" | "cpp" | "cxx"
        | "hpp" | "hh" | "hxx" | "cs" | "fs" | "vb" | "php" | "rb" | "pl" | "pm" | "lua" | "r"
        | "jl" | "dart" | "swift" | "m" | "mm" | "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1"
        | "bat" | "cmd" | "sql" | "css" | "scss" | "sass" | "less" | "styl" | "asm" | "s"
        | "v" | "sv" | "vhdl" | "proto" | "graphql" | "gql" | "dockerfile" | "makefile"
        | "cmake" | "gradle" | "tex" | "bib" | "diff" | "patch" | "gitignore" | "env" => {
            DocFormat::Code
        }

        // ⚠ 见上文「兜底策略为什么改掉了」
        _ => DocFormat::Unknown,
    }
}

/// 文件名本身就能判定的（没有扩展名的那几个：`Dockerfile` / `Makefile` / `.gitignore`）。
///
/// 为什么要单独一条：这类开发中最常见的文件**根本没有扩展名**，
/// 只按 `extension()` 判会全部掉进 `Unknown`，而这恰恰是程序员最想直接读的那批。
pub fn detect_format_by_name(path: &Path) -> DocFormat {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match name.as_str() {
        "dockerfile" | "makefile" | "cmakelists.txt" | "procfile" | "gemfile" | "rakefile" => {
            DocFormat::Code
        }
        "cargo.lock" | "package-lock.json" | "pnpm-lock.yaml" | "tsconfig.json" => DocFormat::Data,
        _ => detect_format(path),
    }
}

/// 文档元数据（判据2/3 的比对基准）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct DocMeta {
    pub format: String,
    pub bytes: u64,
    /// PDF：页数（判据2）
    pub pages: Option<u32>,
    /// docx：`<w:tbl>` 数（判据3）
    pub tables: Option<u32>,
    /// docx：`word/media/` 图片数（判据3）
    pub images: Option<u32>,
}

// ─────────────────────────────────────────────────────────────
// 提取入口
// ─────────────────────────────────────────────────────────────

/// 提取原文纯文本（T_ref）。
/// 图片类返回空串 —— 图片没有文字层，判据1 对它不适用（由判据4 断言"原图显示出来了"）。
/// 已知"原生文本为空"的文档（`路径|大小` → 记录时刻）。进程级缓存。
///
/// ⚠ 键里带**文件大小**：用户重新导入同名文件时大小通常不同 ⇒ 缓存自然失效。
///   不带大小的话，替换文件后我们会一直拿旧的判断（而症状是"新文件明明有文字层
///   却走了 OCR 分支"，很难查）。
static NATIVE_EMPTY: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashSet<String>>,
> = std::sync::OnceLock::new();

fn native_empty_cache() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    NATIVE_EMPTY.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

fn doc_stamp(path: &Path) -> String {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    format!("{}|{size}", path.display())
}

pub fn extract_text(path: &Path) -> Result<String, String> {
    // ── 短路：这份文档我们已经确认过"原生没文字"，且已有 OCR 冻结页 ──────
    //   此时**不必**再跑一遍 `pdf_extract`（对 71 MB 扫描书是一秒级）。
    let stamp = doc_stamp(path);
    let known_empty = native_empty_cache()
        .lock()
        .map(|s| s.contains(&stamp))
        .unwrap_or(false);
    if known_empty && crate::study::ocr::cache::has_pages(path) {
        let t = crate::study::ocr::cache::doc_text(path);
        if !t.trim().is_empty() {
            return Ok(t);
        }
    }

    let native = extract_text_native(path)?;
    // ── 扫描件分流（O5）────────────────────────────────────────────────
    // 纯扫描件**没有文字层** ⇒ 上面这条链返回空串 ⇒ 后面所有基于
    // "字符偏移"的东西（单元、锚点、卡片）都无从谈起。
    // 若该文档已有**冻结的 OCR 文本**，就用它当 T_ref。
    //
    // ── 为什么把分流放在这里，而不是在各调用点 ──────────────────────────
    // `extract_text` 是 T_ref 的**唯一出口**。
    //
    // ⚠ 2026-10-11 订正（审计整改 B4-(b)）：原句点名 `coverage::analyze_doc` 与
    //   `study_doc_text` —— 两者都已随批1b（`abd0f36`「删掉点读锚点整套」）删除。
    //   **如实记录现状**：本函数现在只有 2 个调用方，且**都不是生产路径** ——
    //     · `study/mod.rs:4416`（在 `#[cfg(kmp_selftest)]` 的 `run_study_selftest` 内）
    //     · `study/mod.rs:8087`（在 `#[cfg(test)]` 内）
    //   ⇒ 这就是审计报告 §5 P1-2「OCR 子系统整体死掉」的**直接证据之一**：
    //   T_ref 的出口还在、分流逻辑还在，但**没有生产代码来问它**。
    //   本步（B4-(b) 缩小范围）**不重建消费者**，只保证这句话不再误导后来者。
    // 在这里分一次流，下游**一行都不用改**就能吃到 OCR 文本；
    // 反之若在调用点各分一次，迟早漏掉一处，症状是"有的判据在 OCR 文本上算、
    // 有的还在空串上算"，而两边都不会报错。
    //
    // ⚠ 判据用 `trim().is_empty()` 而不是 `is_empty()`：空白页 PDF 会解出
    // 空白页 PDF 会解出「两个换行符」这种"看着非空、其实没字"的内容。
    // ⚠ 只在**文本为空**时才分流 ⇒ 有文字层的 PDF 行为**逐字节不变**。
    if !native.trim().is_empty() {
        return Ok(native);
    }
    // 记下来：下次直接短路，不再白跑一遍 pdf_extract
    if let Ok(mut m) = native_empty_cache().lock() {
        m.insert(stamp);
    }
    if crate::study::ocr::cache::has_pages(path) {
        let t = crate::study::ocr::cache::doc_text(path);
        if !t.trim().is_empty() {
            crate::log(&format!(
                "[study][ocr] 扫描件 T_ref 走 OCR 文本：{} 字（{}）",
                t.chars().count(),
                path.display()
            ));
            return Ok(t);
        }
    }
    Ok(native)
}

/// 原生提取（不含 OCR 分流）。**保留原名语义**：这是"这份文件自己有多少文字"的定义，
/// 版面层/自检要用它判断"是不是扫描件"。
pub fn extract_text_native(path: &Path) -> Result<String, String> {
    match detect_format_by_name(path) {
        // ── 文本类：直接读字节（`read_text_file` 会吃掉 BOM）───────────────
        DocFormat::Txt | DocFormat::Code | DocFormat::Data => read_text_file(path),
        DocFormat::Md => Ok(md_to_text(&read_text_file(path)?)),
        DocFormat::Html => Ok(html_to_text(&read_text_file(path)?)),
        DocFormat::Docx => Ok(docx_parts(path)?.0),
        DocFormat::Pdf => {
            pdf_extract::extract_text(path).map_err(|e| format!("PDF 文本提取失败: {e}"))
        }
        // ── 图片：没有文字层（判据4 用 `imgOk` 兜）───────────────────────────
        DocFormat::Image => Ok(String::new()),

        // ── 新增格式的 T_ref ─────────────────────────────────────────────
        // ⚠ 这里返回的是**尽力而为的近似**，不是与前端逐字对账的基准：
        //   判据1（片段命中率 99/100）只对 pdf/docx/md/html/txt 这些
        //   "两边都有独立实现"的格式成立。对下面这批格式，前后端读的是
        //   同一个 zip 包里的同一份 XML，交叉验证的价值本来就有限。
        //
        //   · epub：取各章 XHTML 的纯文本（与前端 epubjs 渲染出来的字
        //     **大致**对得上：排版会丢，但正文不会丢）；
        //   · sheet：取单元格文本，一行一条（前端渲染成表格）；
        //   · slides：取每页形状里的文字；
        //   · word：`.rtf` 能解、`.doc`(OLE2 二进制) 解不了 ⇒ 见下面的分支。
        DocFormat::Epub => Ok(epub_to_text(path)),
        DocFormat::Sheet => Ok(sheet_to_text(path)),
        DocFormat::Slides => Ok(slides_to_text(path)),
        DocFormat::Word => word_to_text(path),

        // ── 失败态：把"认不出来"说清楚 ─────────────────────────────────────
        // 旧版这里是 `_ => DocFormat::Txt`，于是 .exe 被当成文本读出一屏乱码。
        DocFormat::Unknown => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            Err(format!(
                "认不出「{name}」是什么格式（按扩展名判不了）。\
                 支持 PDF / Word / Excel / PPT / EPUB / Markdown / 网页 / 文本 / 源码 / 图片。"
            ))
        }
    }
}

// ─────────────────────────────────────────────────────────────
// 新格式的 T_ref 提取（2026-11-12 格式扩展批）
// ─────────────────────────────────────────────────────────────
//
// ── 这一组函数的共同纪律 ────────────────────────────────────────────────
// ① **绝不 panic**：用户拖进来的文件可能是坏的、截断的、改了后缀的。
//    任何一处 `unwrap()` 都会让整个导入链路炸掉，而用户只看到"导入失败"。
//    所以每处都 `?` 或 `unwrap_or_default`。
// ② **不为了 T_ref 引入新依赖**：`zip` 与 `quick-xml` 已经是直接依赖
//    （Cargo.toml L95/96），够用了。给 `.doc`(OLE2) 引一个 ole 解析库
//    只为读一段文字，不值 —— 所以 `.doc` 走"说清楚做不到"的分支。
// ③ 返回值允许"不完美"：见 `extract_text_native` 里那段说明。

/// 从 zip 里读一个成员成字符串（成员不存在返回 `None`，不报错）。
fn zip_text(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Option<String> {
    let mut e = zip.by_name(name).ok()?;
    let mut s = String::new();
    e.read_to_string(&mut s).ok()?;
    Some(s)
}

/// 极简 XML/HTML 转纯文本：去标签、解实体、块级标签补换行。
///
/// 为什么不用 `quick-xml` 正经解析：这里要的是"大致文字"，不是结构。
/// 手写一遍 30 行，比给一个 XML 事件循环接一堆状态机便宜得多，也更好读。
fn markup_to_text(src: &str) -> String {
    let mut out = String::with_capacity(src.len() / 2);
    let mut rest = src;
    while let Some(lt) = rest.find('<') {
        // 标签前的字符就是正文
        out.push_str(&rest[..lt]);
        rest = &rest[lt..];
        let Some(gt) = rest.find('>') else {
            break;
        };
        let tag = &rest[1..gt];
        rest = &rest[gt + 1..];
        // 块级标签 → 换行（否则整章会挤成一行）
        let name = tag.trim_start_matches('/').split_whitespace().next().unwrap_or("");
        let block = matches!(
            name.to_ascii_lowercase().as_str(),
            "p" | "div" | "br" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                | "title" | "section" | "article" | "chapter" | "header" | "footer"
                | "blockquote" | "pre" | "td" | "th"
        );
        if block {
            out.push('\n');
        }
    }
    out.push_str(rest);
    xml_unescape(&out)
}

/// `.epub` → 各章正文拼起来。
///
/// 只读名字以 `.xhtml` / `.html` / `.htm` 结尾的成员，**跳过** `META-INF/`：
/// 那里是容器清单，`.opf` 里有标题但没有正文。
fn epub_to_text(path: &Path) -> String {
    let Ok(f) = std::fs::File::open(path) else {
        return String::new();
    };
    let Ok(mut zip) = zip::ZipArchive::new(f) else {
        return String::new();
    };
    let mut names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|e| e.name().to_string()))
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            !l.starts_with("meta-inf/")
                && (l.ends_with(".xhtml") || l.ends_with(".html") || l.ends_with(".htm"))
        })
        .collect();
    // 按包内路径排序：epub 的章节顺序通常与路径字典序一致（`chap1`、`chap2`…）。
    // ⚠ 不完全等于 `spine` 的阅读顺序（极少数书会乱序），但 T_ref 只用来"大致对账"，
    //   不值得为此再解析一遍 OPF。
    names.sort();
    let mut out = String::new();
    for n in names {
        if let Some(xml) = zip_text(&mut zip, &n) {
            let t = markup_to_text(&xml);
            if !t.trim().is_empty() {
                out.push_str(t.trim());
                out.push('\n');
            }
        }
    }
    out
}

/// `.xlsx` / `.ods` / `.csv` → 单元格文本，一行一条。
fn sheet_to_text(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    // CSV / TSV 根本不是 zip，直接当普通文本读（还省一次解压）
    if ext == "csv" || ext == "tsv" {
        return std::fs::read(path)
            .map(|b| String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string())
            .unwrap_or_default();
    }

    let Ok(f) = std::fs::File::open(path) else {
        return String::new();
    };
    let Ok(mut zip) = zip::ZipArchive::new(f) else {
        return String::new();
    };

    // 共享字符串表：单元格里存的是索引，真正的文字在这里。
    // `<si>` 之间可能是富文本，所以每个 `<si>` 里把所有 `<t>` 拼起来。
    let mut shared: Vec<String> = Vec::new();
    let mut shared_xml = String::new();
    // ⚠ 不能写 `["a","b"].iter().find_map(|n| zip.by_name(n).ok())` ——
    //   它返回的是**借用**，借用不能从 `FnMut` 闭包里逃出来（E0373）。
    if zip.by_name("xl/sharedStrings.xml").is_ok() {
        if let Some(s) = zip_text(&mut zip, "xl/sharedStrings.xml") {
            shared_xml = s;
        }
    } else if let Some(s) = zip_text(&mut zip, "xl/SharedStrings.xml") {
        shared_xml = s;
    }
    if !shared_xml.is_empty() {
        for si in shared_xml.split("<si>").skip(1) {
            let body = si.split("</si>").next().unwrap_or("");
            let mut text = String::new();
            for t in body.split("<t").skip(1) {
                if let Some(gt) = t.find('>') {
                    let after = &t[gt + 1..];
                    text.push_str(after.split("</t>").next().unwrap_or(""));
                }
            }
            shared.push(xml_unescape(&text));
        }
    }

    // 逐张工作表取单元格；`<v>` 放值，`<is><t>` 放内联字符串
    let sheet_names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|e| e.name().to_string()))
        .filter(|n| n.starts_with("xl/worksheets/") && n.ends_with(".xml"))
        .collect();
    let mut out = String::new();
    for n in sheet_names {
        let Some(xml) = zip_text(&mut zip, &n) else {
            continue;
        };
        for row in xml.split("<row").skip(1) {
            let mut line: Vec<String> = Vec::new();
            for c in row.split("<c").skip(1) {
                let t_attr = attr_of(&c[..c.find('>').unwrap_or(0)], "t");
                let raw = if let Some(v) = c.split("<v>").nth(1) {
                    v.split("</v>").next().unwrap_or("").to_string()
                } else if let Some(is) = c.split("<t").nth(1) {
                    is.split('>')
                        .nth(1)
                        .and_then(|r| r.split("</t>").next())
                        .unwrap_or("")
                        .to_string()
                } else {
                    String::new()
                };
                let cell = if t_attr.as_deref() == Some("s") {
                    raw.parse::<usize>()
                        .ok()
                        .and_then(|i| shared.get(i).cloned())
                        .unwrap_or_default()
                } else {
                    xml_unescape(&raw)
                };
                if !cell.trim().is_empty() {
                    line.push(cell);
                }
            }
            if !line.is_empty() {
                out.push_str(&line.join("\t"));
                out.push('\n');
            }
        }
    }
    out
}

/// 从一个标签的属性串里取属性值（`t="s"` → `Some("s")`）。
fn attr_of(tag_body: &str, name: &str) -> Option<String> {
    let pat = format!("{name}=\"");
    let i = tag_body.find(&pat)?;
    let rest = &tag_body[i + pat.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// `.pptx` / `.odp` → 每页的文字。
fn slides_to_text(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let Ok(f) = std::fs::File::open(path) else {
        return String::new();
    };
    let Ok(mut zip) = zip::ZipArchive::new(f) else {
        return String::new();
    };

    let mut names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|e| e.name().to_string()))
        .filter(|n| {
            if ext == "odp" {
                n.starts_with("content")
            } else {
                n.starts_with("ppt/slides/slide") && n.ends_with(".xml")
            }
        })
        .collect();
    names.sort();

    let mut out = String::new();
    for n in names {
        let Some(xml) = zip_text(&mut zip, &n) else {
            continue;
        };
        // pptx 的正文在 `<a:t>` 里；odp 的正文是普通 `<text:p>`，
        // 但整个 content.xml 就一个文件，一起过一遍 markup_to_text 即可。
        let text = if ext == "odp" {
            markup_to_text(&xml)
        } else {
            let mut t = String::new();
            for seg in xml.split("<a:t>").skip(1) {
                t.push_str(seg.split("</a:t>").next().unwrap_or(""));
            }
            xml_unescape(&t)
        };
        if !text.trim().is_empty() {
            out.push_str(text.trim());
            out.push('\n');
        }
    }
    out
}

/// `.doc` / `.rtf` / `.odt` → 纯文本。
///
/// ── 三档处理，**每一档都必须向用户如实交底** ─────────────────────────────
///   ① `.rtf`：RTF 是纯 ASCII 的标记语言，去掉控制字就是正文 —— 能给出**真文本**；
///   ② `.odt` / `.ott`：本质是 zip + `content.xml`，与 epub 同构 —— 能给出**真文本**；
///   ③ `.doc` / `.dot` / `.wps`：OLE2 复合文档，正文是 UTF-16 字节流且没有可靠的
///      长度前缀。**本模块不解**（要解得引一个 ole 解析库，只为读一段文字不值）。
///      退回"能从字节里抠出多少算多少"，并在失败时说清楚该怎么办。
///
/// ⚠ 为什么 `.doc` 不干脆报错：`.doc` 是这本批的主角（用户就是被 `.doc` 卡住的）。
///   报错等于什么都没给。抠字虽然不完美，但用户至少能看到"我的文档里有这些内容"，
///   知道文件本身没坏，只是需要另存一次。
fn word_to_text(path: &Path) -> Result<String, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "rtf" {
        let raw = std::fs::read(path).map_err(|e| format!("读取文件失败: {e}"))?;
        return Ok(rtf_to_text(&String::from_utf8_lossy(&raw)));
    }

    if ext == "odt" || ext == "ott" {
        let f = std::fs::File::open(path).map_err(|e| format!("打开 odt 失败: {e}"))?;
        let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("odt 不是合法 zip: {e}"))?;
        return Ok(zip_text(&mut zip, "content.xml")
            .map(|x| markup_to_text(&x))
            .unwrap_or_default());
    }

    // ── `.doc` / `.wps`：尽力喂出可读文本 ────────────────────────────────
    let raw = std::fs::read(path).map_err(|e| format!("读取文件失败: {e}"))?;
    let text = doc_binary_scrape(&raw);
    if text.trim().is_empty() {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        return Err(format!(
            "「{name}」是老版 Word 的 .doc 格式（二进制），KMP 读不出正文。\n\
             请用 Word 或 WPS 打开它，「另存为」一份 .docx，再把新的拖进来 —— 那样能完整显示排版。"
        ));
    }
    Ok(text)
}

/// 从 OLE2 `.doc` 的字节流里抠出可读文字（UTF-16LE 为主，兼顾单字节段）。
///
/// 判据：连续出现的"可打印字符 + 常用标点"才算正文，其余当二进制噪声跳过。
/// 这不是解析，是**采样** —— 所以调用方必须把它当"近似"用（见上面的说明）。
fn doc_binary_scrape(raw: &[u8]) -> String {
    let mut out = String::new();
    // ── ① UTF-16LE 扫描 ──
    //
    // ⚠ 2026-11-12 实测教训（真文件：1.5 MB 的 .doc 作业指导书）：
    //   最初的写法是"每凑够 2 个可读字符就另起一行输出"，结果是 ——
    //   二进制块里每碰巧撞上一个汉字或一个 ASCII 字母，就吐出一个 2 字符的碎片，
    //   1.5 MB 的文件被切成 **109135 段**，正文首行成了「勸¿」，
    //   而真正的正文（「本文件版权属 深圳市龙图光罩股份有限公司 所有…」）埋在下面。
    //   根因：这是**逐字节**扫描，因为二进制块几乎不含 `00`，所以字节对齐在
    //   UTF-16 和"错一位"之间来回跳，撞中汉字的概率并不低。
    //   ⇒ 现在改成"**长段择优**"：只收 ≥ `DOC_MIN_RUN` 个字符的段，按长度降序保留前
    //     `DOC_KEEP_RUNS` 段，最后按**在文件里出现的先后**重新排好再拼。
    //     段太短说明它更可能是一个巧合而不是正文。
    //
    //   ⚠ 第二处修正：早期版本在"字符不可读"时只把游标 `i` 前进 1 字节，于是
    //     UTF-16LE 的真实编码 `字 00` 里的那个 `00` 会被当成下一次码元的低字节，
    //     两段正文因此粘成一段（回归测试 `doc_binary_scrape_keeps_original_order`
    //     就是被这个咬住的）。现在**读完一个码元就前进 2 字节**，不再错位重扫。
    let mut runs: Vec<(usize, String)> = Vec::new(); // (起始偏移, 文本)
    let mut i = 0usize;
    let mut run = String::new();
    let mut run_start = 0usize;
    while i + 1 < raw.len() {
        let lo = raw[i] as u16;
        let hi = raw[i + 1] as u16;
        let cp = lo | (hi << 8);
        let keep = matches!(char::from_u32(cp as u32), Some(c) if is_readable(c));
        if keep {
            if run.is_empty() {
                run_start = i;
            }
            run.push(char::from_u32(cp as u32).unwrap());
        } else if run.chars().count() >= DOC_MIN_RUN {
            runs.push((run_start, std::mem::take(&mut run)));
        } else {
            run.clear();
        }
        i += 2;
    }
    if run.chars().count() >= DOC_MIN_RUN {
        runs.push((run_start, run));
    }

    // ② 择优：先按长度挑出最像正文的几段
    runs.sort_by(|a, b| b.1.chars().count().cmp(&a.1.chars().count()));
    runs.truncate(DOC_KEEP_RUNS);
    // ③ 再按文件里的先后顺序排回去 —— 顺序是原文的顺序，这一点不能乱
    runs.sort_by_key(|(at, _)| *at);

    for (_, s) in runs {
        let t = s.trim();
        if t.is_empty() {
            continue;
        }
        out.push_str(t);
        out.push('\n');
    }
    out
}

/// `.doc` 二进制刮取时，一段连续可读字符要够长才当正文（见 `doc_binary_scrape` 注释）。
const DOC_MIN_RUN: usize = 4;

/// 最多保留多少段。正文通常被分页符/表格线切成几十段，
/// 500 段足以覆盖一份几十页的图文文档，再多的基本都是二进制巧合。
const DOC_KEEP_RUNS: usize = 500;

/// "这算正文吗"：ASCII 可打印、空格、**各语种的字母与数字**、以及标点/组合符号。
///
/// ── 为什么不能只列中文 + 拉丁补充（2026-12-07 · i18n P0-B2）──────────────
/// 原白名单是 `0x4E00..0x9FFF | 0x3400..0x4DBF | 中文标点 | 全角 | 一般标点 | 0xA0..0xFF`。
/// 复刻同一函数实测（把一段八语种样文灌进去，数保留率）：
///   zh 100% · en 100% · **ja 67%**（假名区 `0x3040..0x30FF` 整段不在表里）
///   · **ko 17%**（谚文 `0xAC00..0xD7AF` 不在表里，只剩零星汉字）
///   · **th 0%**（泰文 `0x0E00..0x0E7F` 不在表里，一个字符都留不下）
///   · de/es/fr 有损（`ä ö ü é è ñ ç` 等拉丁扩展不在 `0xA0..0xFF` 内）
/// 症状不是报错，是 `.doc` 一导入就"抽出来一片空白"或只剩几行 ——
/// 用户会以为文件坏了，其实是抽文时被判成二进制噪声丢掉了。
///
/// ── 为什么改成"按 Unicode 属性"而不是继续堆区段 ──────────────────────
/// 堆区段永远漏下一个语种。`char::is_alphabetic()` 覆盖所有 Unicode **字母**
/// （假名、谚文、泰文、拉丁扩展、西里尔、希腊…），且对随机二进制码位
/// 基本返回 false —— 所以"过滤二进制块"这个原始作用**没有被削弱**。
///
/// ⚠ 它**不够**，必须补两处（否则"能读但读错"）：
///   ① 泰文声调符号（`0x0E31`、`0x0E34..=0x0E3A`、`0x0E47..=0x0E4E`）与拉丁组合
///      附加符（`0x0300..=0x036F`）是 `Mn`（无间距标记），`is_alphabetic()` 为 false。
///      只按字母判会让泰文**掉声调**——声调在泰文里区分词义，掉了就是错字。
///   ② 标点：句读是正文的一部分，丢了会让抽出的文本黏成一坨。
///
/// ⚠ 刻意**不**放宽到"任何非 ASCII 字符"：那等于不过滤，二进制块会被整段当正文
///   （见 `doc_binary_scrape` 注释里 109135 段碎片的教训），反而更糟。
fn is_readable(c: char) -> bool {
    if c.is_ascii_graphic() || c == ' ' {
        return true;
    }
    // 所有文字的字母与数字：汉字、假名、谚文、泰文、拉丁扩展、西里尔…
    if c.is_alphabetic() || c.is_numeric() {
        return true;
    }
    matches!(c as u32,
        // ① 组合标记（"文字的一部分"，不是独立的字）
        0x0300..=0x036F   // 拉丁组合附加符（é/ñ/ü 的分解形式）
        | 0x0E31          // 泰文 MAI HAN-AKAT
        | 0x0E34..=0x0E3A // 泰文元音/声调（上标）
        | 0x0E47..=0x0E4E // 泰文声调符号（上标）
        | 0x3099..=0x309A // 日文浊点
        // ② 标点与符号（与老名单一致，一个字都不减）
        | 0x3000..=0x303F // 中文标点
        | 0xFF00..=0xFFEF // 全角
        | 0x2010..=0x203F // 一般标点
        | 0x00A0..=0x00FF // 拉丁补充（含 £ ¥ © ± 与重音字母）
        | 0x0E50..=0x0E59 // 泰文数字 ๐-๙
    )
}

/// RTF → 纯文本：去掉控制字与组，处理 `\uN?` / `\'hh` 转义。
///
/// ⚠ 只保留**有文字价值**的东西：`\par` `\line` 变换行，其余控制字整体丢弃。
///   RTF 里 `{\*\generator ...}` 这类"可忽略组"必须整组跳过，否则一串英文元数据
///   会混进正文最前面 —— 那是用户第一眼看到的东西，很显眼。
fn rtf_to_text(src: &str) -> String {
    let mut out = String::new();
    let bytes: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c == '\\' {
            if i + 1 >= bytes.len() {
                break;
            }
            let n = bytes[i + 1];
            match n {
                '\\' | '{' | '}' => {
                    out.push(n);
                    i += 2;
                }
                '\'' => {
                    // \'hh —— 按 GBK/latin1 无法确定，取低字节近似的字符
                    if i + 3 < bytes.len() {
                        let hex: String = bytes[i + 2..i + 4].iter().collect();
                        if let Ok(b) = u8::from_str_radix(&hex, 16) {
                            out.push(b as char);
                        }
                        i += 4;
                    } else {
                        i += 2;
                    }
                }
                'u' => {
                    // \uN? —— N 是十进制 Unicode 码位（负数要 +65536）
                    let mut j = i + 2;
                    let mut sign = 1i32;
                    if j < bytes.len() && bytes[j] == '-' {
                        sign = -1;
                        j += 1;
                    }
                    let mut num = 0i32;
                    let start = j;
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        num = num * 10 + (bytes[j] as i32 - '0' as i32);
                        j += 1;
                    }
                    if j > start {
                        let cp = if sign < 0 { num + 65536 } else { num };
                        if let Some(ch) = char::from_u32(cp as u32) {
                            out.push(ch);
                        }
                        // 跳过可替代字符（\uN 后面通常跟一个 '?'）
                        if j < bytes.len() && bytes[j] == '?' {
                            j += 1;
                        }
                    }
                    i = j;
                }
                '*' => {
                    // {\* ...} 可忽略组：一直跳到配对的 }
                    let mut depth = 0i32;
                    let mut j = i;
                    while j < bytes.len() {
                        match bytes[j] {
                            '{' => depth += 1,
                            '}' => {
                                depth -= 1;
                                if depth == 0 {
                                    j += 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                    i = j;
                }
                _ if n.is_ascii_alphabetic() => {
                    let mut j = i + 1;
                    while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                        j += 1;
                    }
                    let word: String = bytes[i + 1..j].iter().collect();
                    // 参数（`\fs24` 的 24）
                    let mut k = j;
                    if k < bytes.len() && bytes[k] == '-' {
                        k += 1;
                    }
                    while k < bytes.len() && bytes[k].is_ascii_digit() {
                        k += 1;
                    }
                    // 控制字后跟一个空格是分隔符，要吃掉
                    if k < bytes.len() && bytes[k] == ' ' {
                        k += 1;
                    }
                    match word.as_str() {
                        "par" | "line" | "sect" | "page" => out.push('\n'),
                        "tab" => out.push('\t'),
                        _ => {}
                    }
                    i = k;
                }
                _ => {
                    i += 2;
                }
            }
        } else if c == '{' || c == '}' {
            i += 1;
        } else if c == '\n' || c == '\r' {
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    // 压掉连续空行
    let mut cleaned = String::with_capacity(out.len());
    let mut blanks = 0;
    for line in out.lines() {
        let t = line.trim_end();
        if t.trim().is_empty() {
            blanks += 1;
            if blanks > 1 {
                continue;
            }
        } else {
            blanks = 0;
        }
        cleaned.push_str(t);
        cleaned.push('\n');
    }
    cleaned
}

/// 「这份文档**原生**有没有文字层」——**带记忆**的版本（`extract_text` 用的就是这条判据）。
///
/// ── 为什么必须带记忆 ────────────────────────────────────────────────────
/// 它要跑一遍 `pdf_extract`（对 71 MB 扫描书是**一秒级**）。而问它的地方有两处：
///   · `study_doc_is_scan`（阅读页判定懒路径走哪一支；原 `study_ocr_needed`，
///     重构步骤 2′ 随 OCR 一起改名 —— 它答的是 PDF 的固有属性，与 OCR 引擎无关）；
///   · `extract_text`（T_ref 的唯一出口）。
/// 不记忆就会各跑一遍 —— 而症状只是"打开慢一秒"，谁也看不出那是**重复劳动**。
///
/// ⚠ 只记忆"空"这一侧（与 `extract_text` 原来的行为逐字一致）：
///   改成正负都记忆要动 `NATIVE_EMPTY` 的类型，而那个改动会同时改变
///   "有文字层的 PDF" 的既有行为 —— 与本批的目的（打开变快）无关，不做。
pub fn native_is_empty(path: &Path) -> Result<bool, String> {
    let stamp = doc_stamp(path);
    if let Ok(m) = native_empty_cache().lock() {
        if m.contains(&stamp) {
            return Ok(true);
        }
    }
    let native = extract_text_native(path)?;
    let empty = native.trim().is_empty();
    if empty {
        if let Ok(mut m) = native_empty_cache().lock() {
            m.insert(stamp);
        }
    }
    Ok(empty)
}

/// 提取元数据。
pub fn extract_meta(path: &Path) -> Result<DocMeta, String> {
    let fmt = detect_format_by_name(path);
    let bytes = std::fs::metadata(path)
        .map_err(|e| format!("读取文件信息失败: {e}"))?
        .len();
    let (pages, tables, images) = match fmt {
        DocFormat::Pdf => {
            let doc = lopdf::Document::load(path).map_err(|e| format!("PDF 打开失败: {e}"))?;
            (Some(doc.get_pages().len() as u32), None, None)
        }
        DocFormat::Docx => {
            let (_, t, m) = docx_parts(path)?;
            (None, Some(t), Some(m))
        }
        _ => (None, None, None),
    };
    Ok(DocMeta {
        format: fmt.as_str().to_string(),
        bytes,
        pages,
        tables,
        images,
    })
}

// ─────────────────────────────────────────────────────────────
// 图片来源层（批 S4-7）：结构标记 → 文本偏移映射
// ─────────────────────────────────────────────────────────────
//
// ── 这一层存在的唯一理由 ────────────────────────────────────────────────
// 图片在 T_ref 里**没有字**，所以"这张图在文档的哪个字符位置、磁盘上是哪一张"
// 这件事，靠 `extract_text` 的返回值**永远表达不出来**。批 8.5 实测：
// `study_formula_to_latex(image_path)` 的入参在全链路没有任何生产者。
// 本层就是那个生产者 —— 它输出的 `start/end` 与 `extract_text` 的纯文本
// **共用同一个坐标系**（`chars()` 下标），这样图片单元才能和文本单元一起
// 参与同一套 `coverage` 编排与前端映射。
//
// ── 三种格式各怎么定位（口径由监督者 2026-09-28 裁定）───────────────────
//   · md   `![alt](path)`：**alt 留在 T_ref 里**（裁定 口径1）⇒ 区间 = alt 的
//     字符区间、`text` = alt。前端渲染侧必须把 alt 画成可见说明（`flow.ts`），
//     否则 T_ref 有、T_dom 无，判据1 的 100/100 会掉。
//   · html `<img src>`：alt 是**属性**、不是文本节点，渲染后看不见 ⇒ 区间退化为
//     **零宽**（`start == end`）、`text` 为空串。
//   · docx `<w:drawing>` + `word/_rels/document.xml.rels` 解 `r:embed`：同样零宽。
//
// ⚠ 零宽图元（`start == end`）对既有契约有两处影响，都在别处显式处理了：
//   ① `anchor::Unit::is_degenerate` 必须对**带 image_path 的单元**返回 false ——
//      否则图片会被当成"该有锚点却锚了个空的"数据质量问题埋点（假警报）；
//   ② `explain::parse_unit_id` 必须允许 `start == end` —— 否则图元的 `unit_id`
//      反解不回来，"点图 → 出卡"整条链路当场断（症状是点上去报"区间为空"）。

/// 文档里的一处图片引用。
///
/// ⚠ 重构批 1b 之后**没有任何生产者**了：`extract_images` 一族（原消费者是图片单元）
/// 已随图片单元删除。本类型留在这里，是因为**活路径** `md_to_text_core` /
/// `html_to_text_core`（`extract_text` 的 T_ref 出口）签名里还带着
/// `Option<&mut Vec<ImageRef>>` 这个历史参数 ⇒ 删它要改活路径，不在本步范围。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRef {
    /// T_ref 字符偏移（含）。md 指向 alt 起点；html/docx 为零宽位置。
    pub start: usize,
    /// T_ref 字符偏移（不含）。零宽时 `== start`。
    pub end: usize,
    /// 图片字节的取法：
    ///   · md / html —— 文档里的 `src` 字面量（相对路径 / 绝对路径 / URL）；
    ///   · docx —— zip 内的条目名（`word/media/image1.png`）。
    /// 由 `study::images` 负责真正读出字节。
    pub src: String,
    /// 该单元在 T_ref 上的原文（md 的 alt；html / docx 恒为空串）。
    pub text: String,
}











/// 取标签里某个属性的值（属性名大小写不敏感；值可带单/双引号，也可不带）。
///
/// 手写而不是引 XML 库：正文里的 HTML 未必是良构 XML（未闭合的 `<br>`、裸 `&`），
/// 事件式解析器会当场报错并**中断整篇提取**，而本函数只关心一个属性。
fn attr_value(tag: &str, name: &str) -> Option<String> {
    let b = tag.as_bytes();
    let n = name.as_bytes();
    let mut i = 0usize;
    while i + n.len() <= b.len() {
        let boundary = i == 0 || !is_attr_name_byte(b[i - 1]);
        if boundary && (0..n.len()).all(|k| b[i + k].eq_ignore_ascii_case(&n[k])) {
            let mut j = i + n.len();
            while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r' | b'\n') {
                j += 1;
            }
            if b.get(j) == Some(&b'=') {
                j += 1;
                while j < b.len() && matches!(b[j], b' ' | b'\t') {
                    j += 1;
                }
                match b.get(j).copied() {
                    Some(q @ (b'"' | b'\'')) => {
                        let start = j + 1;
                        let quote = if q == b'"' { "\"" } else { "'" };
                        let end = find_from(tag, quote, start)?;
                        return Some(tag[start..end].to_string());
                    }
                    Some(_) => {
                        let start = j;
                        let mut k = j;
                        while k < b.len()
                            && !matches!(b[k], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')
                        {
                            k += 1;
                        }
                        return Some(tag[start..k].to_string());
                    }
                    None => return None,
                }
            }
        }
        i += 1;
    }
    None
}

/// 属性名允许的字节（用来判断"属性名是否从词首开始"，避免命中 `data-src` 里的 `src`）。
fn is_attr_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.')
}

// ─────────────────────────────────────────────────────────────
// 判据1 的三个纯函数（G2 断言对象）
// ─────────────────────────────────────────────────────────────

/// 归一化：① 全角 ASCII（U+FF01..U+FF5E）折成半角；② 去掉**所有**空白字符。
///
/// 为什么连换行、缩进都去掉：T_ref 是"原文"、T_dom 是"渲染结果"，
/// 两者的换行与缩进**必然**不同（渲染会重排、会加页码/容器内距）。
/// 保留空白等于让判据去测"排版是否逐字节一致"——那不是本判据要测的东西。
/// 本判据要测的是**内容有没有丢**，所以只比"可见字符序列"。
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let c = if ('\u{FF01}'..='\u{FF5E}').contains(&ch) {
            // 全角 ASCII → 半角（差 0xFEE0）
            char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch)
        } else if ch == '\u{3000}' {
            ' '
        } else {
            ch
        };
        if !c.is_whitespace() {
            out.push(c);
        }
    }
    out
}

/// 等距抽取片段：从 `text`（应已归一化）里取 `n` 段、每段 `len` 个字符，
/// 起点 = `i * total / n`（`i = 0..n`）。
///
/// 为什么等距而非随机：**可复现**，且能覆盖全文而不是全挤在开头。
/// 为什么单向只查 T_ref→T_dom：反向会误伤（渲染可以合理多出页码、页眉）。
pub fn sample_fragments(text: &str, n: usize, len: usize) -> Vec<String> {
    if n == 0 || len == 0 {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let total = chars.len();
    if total < len {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let start = i * total / n;
        if start + len > total {
            // 文本不足以让这一段完整落位：**跳过而不是截短**。
            // 截短会抽出一个原文里不存在的片段，制造假红。
            continue;
        }
        out.push(chars[start..start + len].iter().collect());
    }
    out
}

/// 片段命中率：返回 `(命中数, 片段总数)`。
///
/// `n=100, len=10` 时，只要 T_ref 长度 ≥ 1000 字符，片段总数就是恰好 100。
pub fn hit_count(ref_raw: &str, dom_raw: &str, n: usize, len: usize) -> (usize, usize) {
    let t_ref = normalize(ref_raw);
    let t_dom = normalize(dom_raw);
    let frags = sample_fragments(&t_ref, n, len);
    let total = frags.len();
    let hits = frags.iter().filter(|f| t_dom.contains(f.as_str())).count();
    (hits, total)
}

// ─────────────────────────────────────────────────────────────
// 各格式的纯文本提取
// ─────────────────────────────────────────────────────────────

/// 读一份**文本类**文件（Txt / Code / Data / Md / Html）的全文。
///
/// ⚠ 2026-11-12 格式扩展批补的编码识别（此前是裸 `from_utf8_lossy`）：
///   国内用户手里的 `.txt` / `.csv` / `.ini` 有相当一部分是 **GBK/GB18030**，
///   而 `from_utf8_lossy` 不会报错 —— 它只是把每个非法字节换成 `�`，
///   于是界面上出现一屏「����GBK」而程序认为"读取成功"。用户看到的就是
///   "KMP 打不开我的文本文件"，而日志里什么都没错。
///
/// 判定顺序（每一步都是**确定性**的，不依赖外部编码探测库）：
///   1. UTF-8 BOM → 直接按 UTF-8；
///   2. UTF-16 BOM（FF FE / FE FF）→ 按 UTF-16；
///   3. 整份是合法 UTF-8 → 按 UTF-8（ASCII 文件也走这里，结果与原来逐字节一致）；
///   4. 否则整份是合法 GB18030 → 按 GB18030；
///   5. 都不合法 → 回退 `from_utf8_lossy`（保持旧行为的**下限**，不会比原来更差）。
///
/// 为什么不用 `charset-normalizer` 之类：那类库靠统计猜，短文件（几行配置）
/// 猜错的概率不低，而猜错的后果是**整篇乱码**；上面这套"先严格、再严格"的
/// 判定在"是 UTF-8 还是 GBK"这个二选一上只要文件非空就几乎不会错 ——
/// GBK 文件碰巧整份都是合法 UTF-8 多字节序列的概率极低。
// 2026-11-13（html 原生渲染配套）：`pub(crate)` 是为了让 `mod.rs` 里
// `study_doc_asset_text`（读文档同目录的 .css）复用它，**不要**在别处另写一套
// —— 编码判定顺序写歪一次，就是"像中文但内容全错"那种最难发现的 bug。
pub(crate) fn read_text_file(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取文件失败: {e}"))?;

    // 1/2. BOM 优先 —— BOM 是文件的自我声明，比任何猜测都可靠
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let s = String::from_utf8_lossy(&bytes[3..]).to_string();
        return Ok(s);
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16_le(&bytes[2..]);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16_be(&bytes[2..]);
    }

    // 3. 严格 UTF-8
    if let Ok(s) = std::str::from_utf8(&bytes) {
        return Ok(s.to_string());
    }

    // 4. 严格 GB18030（GBK 的超集，覆盖国标全部汉字）
    if let Some(s) = decode_gb18030_strict(&bytes) {
        return Ok(s);
    }

    // 5. 都不是 —— 保持旧行为，丢字节的位置显示替换符
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

/// 严格解码 GB18030 / GBK；只要有一个字节不合法就返回 `None`。
///
/// 【2026-11-12 修复：换掉手写的近似码表】
///
/// 初版这里自己 walked 字节结构、汉字靠 `gbk_tables::gbk_pair` 的
/// `0x4E00 + (b0-0xB0)*94 + (b1-0xA1)` 近似式还原 —— 实测**一个字都不对**
/// （中→妄、文→大、学→宵、习→奄、微→她、积→刷）。用户看到的是"一屏看着
/// 像中文、内容全错"的文本，比一屏 `�` 更难发现。
///
/// 现在把"判断 + 解码"两件事都交给 `encoding_rs::GBK`（浏览器内核同一份实现，
/// 且早已在依赖图里，见 `study/gbk_tables.rs` 文件头）。**只保留一条自己的规则**：
/// 纯 ASCII 判负 —— 它已经被第 3 步的 UTF-8 分支接走了，走到这里必然是含非 ASCII
/// 字节的，若在这里返回 `Some` 会让"非法字节恰好都是 ASCII"的文件被误当成 GBK。
fn decode_gb18030_strict(bytes: &[u8]) -> Option<String> {
    if bytes.iter().all(|b| *b < 0x80) {
        return None;
    }
    super::gbk_tables::decode_strict(bytes)
}

/// UTF-16LE 解码（BOM 已剥）。成对代理项按 UTF-16 语义合并。
///
/// 为什么值得单独写一遍而不是包一层：`read_text_file` 只在**确认有 UTF-16 BOM**
/// 时才走到这里（BOM 几乎只出现在 Windows 记事本的"Unicode"保存里），
/// 这条路上保持"宁可显示替换符也不要静默截断"的直觉即可 —— 于是奇数长度直接补 0。
fn decode_utf16_le(bytes: &[u8]) -> Result<String, String> {
    Ok(decode_utf16(bytes, true))
}

fn decode_utf16_be(bytes: &[u8]) -> Result<String, String> {
    Ok(decode_utf16(bytes, false))
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len() / 2 + 1);
    let mut i = 0usize;
    while i < bytes.len() {
        let (a, b) = (bytes[i] as u16, *bytes.get(i + 1).unwrap_or(&0) as u16);
        units.push(if little_endian { a | (b << 8) } else { (a << 8) | b });
        i += 2;
    }
    // `from_utf16_lossy` 会把孤立代理项替换成 U+FFFD，不 panic
    String::from_utf16_lossy(&units)
}

/// docx → `(正文纯文本, <w:tbl> 数, word/media/ 图片数)`
///
/// 为什么手写扫描而不用 quick-xml：正文提取只需要 `<w:t>` 里的文本，
/// 而 `normalize()` 会把段落换行、`<w:tab/>`、`<w:br/>` 产生的空白全部吃掉 ——
/// 段落结构对本判据**不参与比对**。为此引入一套 XML 事件循环是纯负担。
fn docx_parts(path: &Path) -> Result<(String, u32, u32), String> {
    let f = std::fs::File::open(path).map_err(|e| format!("打开 docx 失败: {e}"))?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("docx 不是合法 zip: {e}"))?;

    let mut xml = String::new();
    {
        let mut entry = zip
            .by_name("word/document.xml")
            .map_err(|e| format!("docx 缺少 word/document.xml: {e}"))?;
        entry
            .read_to_string(&mut xml)
            .map_err(|e| format!("读取 document.xml 失败: {e}"))?;
    }

    let mut media = 0u32;
    for i in 0..zip.len() {
        if let Ok(e) = zip.by_index(i) {
            let name = e.name().to_string();
            if name.starts_with("word/media/") && !name.ends_with('/') {
                media += 1;
            }
        }
    }

    let tables = count_occurrences(&xml, "<w:tbl>") + count_occurrences(&xml, "<w:tbl ");
    Ok((docx_text_from_xml(&xml), tables, media))
}

/// 从 `word/document.xml` 取所有 `<w:t>` 文本，**并按 `</w:p>` 补换行**。
///
/// 必须排除 `<w:tbl>` / `<w:tab>` / `<w:tc>` 这类**同前缀**标签 ——
/// 只看 `<w:t` 会把表格标签的正文一起吞掉。判据是"`<w:t` 之后紧跟 `>` 或空白"。
///
/// ── 为什么要补换行（批4 追加）──────────────────────────────────────
/// 批3 只需要 T_ref 与渲染结果做**归一化后**的片段比对（`normalize` 吃掉所有空白），
/// 所以当时"段落换行不参与比对"成立。但批4 的 L1 块层按 `\n` 切块、L5 题目层要求
/// 题号**行首** —— 两者都依赖段落结构。若 docx 的 T_ref 是一条没有换行的长串，
/// docx（教材最常见的格式）上块层会退化成"整篇一块"、题目层直接归零。
/// 补上 `\n` 后：批3 判据1 的输入经 `normalize` 后与补之前**逐字节相同**（不受影响），
/// 而批4 的两层在 docx 上恢复与 md 一致的行为。
fn docx_text_from_xml(xml: &str) -> String {
    docx_text_from_xml_core(xml, None)
}



fn docx_text_from_xml_core(xml: &str, mut images: Option<&mut Vec<(usize, String)>>) -> String {
    let mut out = String::new();
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    loop {
        let next_t = find_from(xml, "<w:t", i);
        let next_p = find_from(xml, "</w:p>", i);
        let next_d = find_from(xml, "<w:drawing", i);
        // 三个事件里取最靠前的；并列时按 文本 > 段落 > 图 的优先级
        // （与原实现一致：`pp < tp` 才取段落，相等时取文本）。
        let mut events: [(usize, u8); 3] =
            [(usize::MAX, b't'), (usize::MAX, b'p'), (usize::MAX, b'd')];
        if let Some(p) = next_t {
            events[0].0 = p;
        }
        if let Some(p) = next_p {
            events[1].0 = p;
        }
        if let Some(p) = next_d {
            events[2].0 = p;
        }
        let (at, kind) = events.iter().copied().min_by_key(|(p, _)| *p).expect("events 恒非空");
        if at == usize::MAX {
            break;
        }
        match kind {
            b'p' => {
                out.push('\n');
                i = at + "</w:p>".len();
                continue;
            }
            b'd' => {
                let end_d = find_from(xml, "</w:drawing>", at).unwrap_or(xml.len());
                if let Some(rid) = attr_value(&xml[at..end_d], "r:embed") {
                    if let Some(list) = images.as_deref_mut() {
                        list.push((out.chars().count(), rid));
                    }
                }
                // 只跳过 `<w:drawing` 这个开标签本身：图内的 `<w:t>`（文本框）
                // 仍会被后续迭代找到 —— 与不收集图片时的文本提取保持逐字节一致。
                i = at + "<w:drawing".len();
                continue;
            }
            _ => {
                let after = at + 4;
                match bytes.get(after).copied() {
                    Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n') => {}
                    // 自闭合 `<w:t/>` 或同前缀标签：跳过
                    _ => {
                        i = after;
                        continue;
                    }
                }
                let Some(gt) = find_from(xml, ">", after) else { break };
                let Some(close) = find_from(xml, "</w:t>", gt) else { break };
                out.push_str(&xml_unescape(&xml[gt + 1..close]));
                i = close + 6;
            }
        }
    }
    out
}

fn count_occurrences(hay: &str, needle: &str) -> u32 {
    if needle.is_empty() {
        return 0;
    }
    hay.matches(needle).count() as u32
}

fn find_from(hay: &str, needle: &str, from: usize) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    hay[from..].find(needle).map(|p| p + from)
}



/// markdown 源码 → 纯文本。
///
/// 为什么必须"去标记"而不是原样返回：T_ref 要与**渲染后**的 DOM 文本比。
/// 渲染后 `## 标题` 在 DOM 里只剩「标题」，若 T_ref 保留 `##`，
/// 跨越标记的片段就会命中失败 —— 那是假红，不是渲染丢了内容。
fn md_to_text(src: &str) -> String {
    md_to_text_core(src, None)
}



fn md_to_text_core(src: &str, mut images: Option<&mut Vec<ImageRef>>) -> String {
    let mut out = String::new();
    let mut in_fence = false;
    for line in src.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            // 代码块内容照收（渲染后也在 DOM 里）
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if t.is_empty() || is_markup_only_line(t) {
            continue;
        }
        let mut l = t.to_string();
        loop {
            let lt = l.trim_start();
            if let Some(rest) = lt.strip_prefix('>') {
                l = rest.trim_start().to_string();
            } else {
                break;
            }
        }
        {
            let lt = l.trim_start();
            let hashes = lt.chars().take_while(|c| *c == '#').count();
            if hashes > 0 && lt[hashes..].starts_with(' ') {
                l = lt[hashes..].trim_start().to_string();
            }
        }
        l = strip_list_marker(l.trim_start()).to_string();
        {
            let lt = l.trim_start();
            for p in ["[ ] ", "[x] ", "[X] "] {
                if let Some(rest) = lt.strip_prefix(p) {
                    l = rest.to_string();
                    break;
                }
            }
        }
        let base = out.chars().count();
        let mut found: Vec<InlineImage> = Vec::new();
        out.push_str(&md_inline_with_images(&l, &mut found));
        if let Some(list) = images.as_deref_mut() {
            for im in found {
                let len = im.text.chars().count();
                list.push(ImageRef {
                    start: base + im.at,
                    end: base + im.at + len,
                    src: im.src,
                    text: im.text,
                });
            }
        }
        out.push('\n');
    }
    out
}

/// 整行只有标记字符（分隔线 `---`、表格分隔 `|---|:--:|`）→ 丢弃。
/// 这些字符在渲染后的 DOM 里不会出现，留着会制造假红。
fn is_markup_only_line(t: &str) -> bool {
    if t.len() < 3 {
        return false;
    }
    let rule = t.chars().all(|c| matches!(c, '-' | '*' | '_' | ' '));
    let table_sep = t.contains('|') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '));
    rule || table_sep
}

fn strip_list_marker(s: &str) -> &str {
    for m in ["- ", "* ", "+ "] {
        if let Some(r) = s.strip_prefix(m) {
            return r;
        }
    }
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        let rest = &s[digits.len()..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return r;
        }
    }
    s
}

/// 行内文本里发现的一处图片。`at` 是**该行渲染结果**内的字符下标（调用方再加行首基址）。
struct InlineImage {
    at: usize,
    src: String,
    text: String,
}



/// 同 [`md_inline`]，另把图片（`![alt](src)`）收进 `images`（批 S4-7）。
///
/// 只有 `!` 开头的那种才算图片；`[文字](url)` 是普通链接，不进图片表。
fn md_inline_with_images(s: &str, images: &mut Vec<InlineImage>) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '!' && chars.get(i + 1) == Some(&'[') {
            if let Some((text, target, ni)) = parse_link(&chars, i + 1) {
                let at = out.chars().count();
                out.push_str(&text);
                images.push(InlineImage { at, src: target, text: text.clone() });
                i = ni;
                continue;
            }
        }
        if c == '[' {
            if let Some((text, _, ni)) = parse_link(&chars, i) {
                out.push_str(&text);
                i = ni;
                continue;
            }
        }
        match c {
            '*' | '`' | '~' => {
                i += 1;
            }
            '|' => {
                out.push(' ');
                i += 1;
            }
            '_' => {
                // 词内下划线（snake_case）是内容的一部分，只有成对强调标记才该去掉
                let prev = if i > 0 { chars[i - 1] } else { ' ' };
                let next = chars.get(i + 1).copied().unwrap_or(' ');
                if prev.is_alphanumeric() && next.is_alphanumeric() {
                    out.push('_');
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// 解析 `[文字](目标)`：返回 (文字, 目标, 越过右括号的下标)。
/// 不是链接语法则返回 None（调用方按普通字符处理）。
fn parse_link(chars: &[char], i: usize) -> Option<(String, String, usize)> {
    if chars.get(i) != Some(&'[') {
        return None;
    }
    let mut j = i + 1;
    let mut depth = 1i32;
    let mut text = String::new();
    while j < chars.len() {
        match chars[j] {
            '[' => {
                depth += 1;
                text.push('[');
            }
            ']' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                text.push(']');
            }
            c => text.push(c),
        }
        j += 1;
    }
    if depth != 0 || chars.get(j + 1) != Some(&'(') {
        return None;
    }
    let mut k = j + 2;
    let mut pdepth = 1i32;
    while k < chars.len() {
        match chars[k] {
            '(' => pdepth += 1,
            ')' => {
                pdepth -= 1;
                if pdepth == 0 {
                    break;
                }
            }
            _ => {}
        }
        k += 1;
    }
    if pdepth != 0 {
        return None;
    }
    let target: String = chars[j + 2..k].iter().collect();
    Some((text, target, k + 1))
}

/// HTML → 纯文本：去 head → 去 script/style → 去标签 → 解实体。
///
/// ⚠ 为什么要**整块删掉 `<head>`**（批3 实现时补的）：
///   前端渲染 `.html` 时只取 `<body>`（见 `flow.ts::sanitizeHtml`）—— 文档的
///   `<title>` 不是页面上的可见内容。若 T_ref 把 title 也算进来，它就会在 T_ref 里
///   多出一段"渲染结果里根本没有"的文字，并且**把它之后所有片段的位置整体挪走**，
///   于是判据1 出现假红（红的原因与"渲染丢了内容"无关）。两侧的可见内容定义必须一致。
fn html_to_text(src: &str) -> String {
    html_to_text_core(src, None)
}



/// HTML → 纯文本（与 [`html_to_text`] 同一坐标系；`images` 非空时顺带收图）。
fn html_to_text_core(src: &str, mut images: Option<&mut Vec<ImageRef>>) -> String {
    let stripped = remove_block(&remove_block(&remove_block(src, "head"), "script"), "style");
    let mut out = String::with_capacity(stripped.len());
    let mut run = String::new();
    let mut tag = String::new();
    let mut in_tag = false;
    for c in stripped.chars() {
        match c {
            '<' => {
                // 先把已积累的可见文本解实体后落盘 —— 这样 out 的字符数与最终
                // T_ref 一致，图片位置才能直接取 `out.chars().count()`。
                if !run.is_empty() {
                    out.push_str(&xml_unescape(&run));
                    run.clear();
                }
                in_tag = true;
                tag.clear();
                tag.push(c);
                out.push(' ');
            }
            '>' => {
                in_tag = false;
                tag.push(c);
                if is_img_tag(&tag) {
                    if let (Some(list), Some(srcv)) = (images.as_deref_mut(), attr_value(&tag, "src")) {
                        let at = out.chars().count();
                        list.push(ImageRef {
                            start: at,
                            end: at,
                            src: srcv,
                            text: String::new(),
                        });
                    }
                }
                tag.clear();
                out.push(' ');
            }
            _ => {
                if in_tag {
                    tag.push(c);
                } else {
                    run.push(c);
                }
            }
        }
    }
    if !run.is_empty() {
        out.push_str(&xml_unescape(&run));
    }
    out
}

/// 标签原文是否 `<img ...>`（大小写不敏感；`<imgfoo>` 不算）。
fn is_img_tag(tag: &str) -> bool {
    let b = tag.as_bytes();
    if b.len() < 5 || b[0] != b'<' {
        return false;
    }
    if !(1..4).all(|k| b[k].eq_ignore_ascii_case(&b"img"[k - 1])) {
        return false;
    }
    matches!(b[4], b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n')
}

/// 删掉 `<tag ...> ... </tag>` 整块（大小写不敏感）。
///
/// 大小写不敏感用**逐字节 ASCII 折半**实现，不用 `to_lowercase()`：
/// 后者对某些非 ASCII 字符会改变字节长度（如 'İ'），让下标错位。
///
/// ⚠ 开标签的匹配要求标签名后紧跟 `>`/空白/`/`（见 `find_open_tag`）——
///   否则 `<head` 会命中 `<header>`，然后去找 `</head>` 找不到，
///   把**整个文件剩余部分**当块体删掉（症状：正文凭空消失）。
fn remove_block(s: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::new();
    let mut i = 0usize;
    while let Some(p) = find_open_tag(s, &open, i) {
        out.push_str(&s[i..p]);
        match find_ci(s, &close, p) {
            Some(q) => i = q + close.len(),
            None => {
                i = s.len();
                break;
            }
        }
    }
    if i < s.len() {
        out.push_str(&s[i..]);
    }
    out
}

/// 找 `<tag` 且其后紧跟 `>`、空白或 `/`（排除同前缀标签的误匹配）。
fn find_open_tag(hay: &str, open_lower: &str, from: usize) -> Option<usize> {
    let mut i = from;
    loop {
        let p = find_ci(hay, open_lower, i)?;
        match hay.as_bytes().get(p + open_lower.len()) {
            Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n') | Some(b'/') => {
                return Some(p)
            }
            _ => i = p + open_lower.len(),
        }
    }
}

fn find_ci(hay: &str, needle_lower: &str, from: usize) -> Option<usize> {
    let h = hay.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    let mut i = from;
    while i + n.len() <= h.len() {
        if (0..n.len()).all(|k| h[i + k].to_ascii_lowercase() == n[k]) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// 解 XML/HTML 实体（命名 + 十进制 + 十六进制）。
fn xml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < s.len() {
        if bytes[i] == b'&' {
            if let Some(semi) = s[i..].find(';') {
                if semi <= 10 {
                    if let Some(ch) = decode_entity(&s[i + 1..i + semi]) {
                        out.push(ch);
                        i += semi + 1;
                        continue;
                    }
                }
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_entity(ent: &str) -> Option<char> {
    match ent {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        "mdash" => Some('—'),
        "ndash" => Some('–'),
        "hellip" => Some('…'),
        "copy" => Some('©'),
        _ => {
            let num = ent.strip_prefix('#')?;
            let code = if let Some(hex) = num.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                num.parse::<u32>().ok()?
            };
            char::from_u32(code)
        }
    }
}

// ─────────────────────────────────────────────────────────────
// G2 断言（纯函数单测）
// ─────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_folds_fullwidth_and_drops_whitespace() {
        // 全角字母/数字/标点 → 半角；全角空格与各类空白全部消失
        assert_eq!(normalize("ＡＢＣ１２３！？"), "ABC123!?");
        assert_eq!(normalize("ａ  b\tｃ\n　d"), "abcd");
        assert_eq!(normalize("中文　全角空格"), "中文全角空格");
    }

    #[test]
    fn normalize_keeps_halfwidth_content_unchanged() {
        // 归一化不得改变「非空白、且已是半角」的内容 —— 否则命中率判据失去意义。
        // ⚠ 这里的样例**不能含全角标点**：`，`（U+FF0C）落在 U+FF01..FF5E 内，
        // 按设计就是要被折成 `,` 的（见上一个测试）。`。`（U+3002）不在该区间，故保留。
        let src = "渲染要保真原文即界面。ABC_def-123";
        assert_eq!(normalize(src), "渲染要保真原文即界面。ABC_def-123");
    }

    #[test]
    fn sample_fragments_returns_exactly_n_when_long_enough() {
        let text: String = (0..2000).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
        let frags = sample_fragments(&text, 100, 10);
        assert_eq!(frags.len(), 100);
        assert!(frags.iter().all(|f| f.chars().count() == 10));
        // 等距：首段取开头，末段取到接近结尾
        assert_eq!(frags[0], text.chars().take(10).collect::<String>());
    }

    #[test]
    fn sample_fragments_short_text_yields_fewer_without_panic() {
        // 短文本：返回可用段数（这里 0 段），不 panic
        assert!(sample_fragments("abc", 100, 10).is_empty());
        // 刚好够一段多一点：段数 < n，但每段都是完整 10 字符
        let frags = sample_fragments(&"x".repeat(25), 100, 10);
        assert!(frags.len() < 100);
        assert!(frags.iter().all(|f| f.chars().count() == 10));
    }

    #[test]
    fn empty_input_gives_empty_output_without_panic() {
        assert_eq!(normalize(""), "");
        assert!(sample_fragments("", 100, 10).is_empty());
        assert!(sample_fragments("abcdefghij", 0, 10).is_empty());
        assert!(sample_fragments("abcdefghij", 100, 0).is_empty());
        assert_eq!(hit_count("", "", 100, 10), (0, 0));
    }

    #[test]
    fn hit_count_is_one_directional() {
        let t_ref = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉".repeat(60); // 1200 字
        let t_dom = format!("页码1{t_ref}页码2");
        let (hits, total) = hit_count(&t_ref, &t_dom, 100, 10);
        assert_eq!(total, 100);
        assert_eq!(hits, 100, "渲染多出页码不应算漏（单向比对）");
    }

    #[test]
    fn hit_count_drops_when_content_lost() {
        // ⚠ 必须用**不重复**的文本。若正文是周期串（如把 20 个字 repeat 60 次），
        // 丢掉前半段后片段仍能在后半段找到，命中率照样 100 —— 判据恒绿，是假绿。
        // fixture 的 `sample_prose` 同样刻意不重复，理由一致。
        let t_ref: String = (0..2000u32)
            .map(|i| char::from_u32(0x4E00 + i).unwrap())
            .collect();
        // 只渲染后一半 → 前半段的片段全部落空（约 50 段）
        let t_dom: String = t_ref.chars().skip(1000).collect();
        let (hits, total) = hit_count(&t_ref, &t_dom, 100, 10);
        assert_eq!(total, 100);
        assert!(hits < 60, "丢了一半正文，命中数应当明显掉下来，实测 hits={hits}");
    }

    #[test]
    fn md_to_text_strips_markers_but_keeps_words() {
        let src = "# 一级标题\n\n- 列表项**加粗**\n\n[链接文字](https://example.com)\n\n\
                   | 表头甲 | 表头乙 |\n|---|---|\n| 单元一 | 单元二 |\n\n\
                   ```\ncode_line_1\n```\n\nsnake_case_name\n";
        let t = normalize(&md_to_text(src));
        for expect in [
            "一级标题",
            "列表项加粗",
            "链接文字",
            "表头甲",
            "单元一",
            "code_line_1",
            "snake_case_name",
        ] {
            assert!(t.contains(expect), "去标记后应保留「{expect}」，实测={t}");
        }
        for gone in ["#", "**", "](", "|---", "```"] {
            assert!(!t.contains(gone), "去标记后不应残留「{gone}」，实测={t}");
        }
    }

    #[test]
    fn html_to_text_drops_script_and_keeps_visible_text() {
        let src = "<html><head><style>p{color:red}</style>\
                   <script>var a = 1 < 2;</script></head>\
                   <body><h1>标题一</h1><p>正文 &amp; 实体</p></body></html>";
        let t = normalize(&html_to_text(src));
        assert!(t.contains("标题一"));
        assert!(t.contains("正文&实体"));
        assert!(!t.contains("color:red"));
        assert!(!t.contains("var"));
    }

    /// 批3 补：T_ref 必须与前端渲染的**可见内容**同源。
    ///   前端只渲染 `<body>`（`flow.ts::sanitizeHtml`），所以 head 里的 `<title>`
    ///   不能进 T_ref —— 否则 T_ref 多出一段渲染结果里没有的文字，
    ///   并把它之后所有片段的位置整体挪走，判据1 出现假红。
    ///   同时守住 `find_open_tag` 的边界：`<header>` 不能被当成 `<head` 误删。
    #[test]
    fn html_to_text_drops_head_but_keeps_header() {
        let src = "<html><head><title>不该出现的标题</title><meta charset=\"utf-8\"></head>\
                   <body><header>页眉甲</header><p>正文乙</p></body></html>";
        let t = normalize(&html_to_text(src));
        assert!(t.contains("正文乙"), "实测={t}");
        assert!(t.contains("页眉甲"), "`<header>` 被误当成 `<head` 删掉了，实测={t}");
        assert!(!t.contains("不该出现的标题"), "head 里的 title 不是可见内容，实测={t}");
    }

    #[test]
    fn docx_text_scan_excludes_same_prefix_tags() {
        // <w:tbl> / <w:tab/> / <w:tc> 都是 "<w:t" 前缀，绝不能被当成 <w:t> 的正文
        let xml = "<w:body><w:tbl><w:tr><w:tc><w:t>单元格甲</w:t></w:tc></w:tr></w:tbl>\
                   <w:p><w:r><w:tab/><w:t xml:space=\"preserve\">正文乙</w:t></w:r></w:p></w:body>";
        let t = normalize(&docx_text_from_xml(xml));
        assert!(t.contains("单元格甲"));
        assert!(t.contains("正文乙"));
        assert!(!t.contains("w:tbl"));
        assert!(!t.contains("xml:space"));
    }

    #[test]
    fn entity_decode_handles_named_and_numeric() {
        assert_eq!(xml_unescape("a&amp;b&lt;c&gt;d"), "a&b<c>d");
        assert_eq!(xml_unescape("&#20013;&#x6587;"), "中文");
        assert_eq!(xml_unescape("没有实体"), "没有实体");
    }

    #[test]
    fn detect_format_by_extension() {
        assert_eq!(detect_format(Path::new("a.PDF")), DocFormat::Pdf);
        assert_eq!(detect_format(Path::new("a.docx")), DocFormat::Docx);
        assert_eq!(detect_format(Path::new("a.md")), DocFormat::Md);
        assert_eq!(detect_format(Path::new("a.htm")), DocFormat::Html);
        assert_eq!(detect_format(Path::new("a.png")), DocFormat::Image);
        // ⚠ 2026-11-12 语义反转：未知扩展名不再兜底成 `Txt`
        //   （旧断言 `a.unknown → Txt` 正是"二进制被当文本读出一屏乱码"的来源）
        assert_eq!(detect_format(Path::new("a.unknown")), DocFormat::Unknown);
        assert_eq!(detect_format(Path::new("a.exe")), DocFormat::Unknown);
    }

    /// 2026-11-12 格式扩展批：12 个变体逐个钉住一个代表扩展名。
    ///
    /// 为什么每个变体都要有代表：`as_str` 的返回值是**前后端契约**
    /// （`ipc.ts::DocFormat` 与 `render/index.ts` 的 switch 逐字对应）。
    /// 漏一个变体 → 前端那个分支永远进不去 → 打开某类文件时白屏。
    #[test]
    fn detect_format_covers_all_variants() {
        let cases = [
            ("a.pdf", DocFormat::Pdf),
            ("a.docx", DocFormat::Docx),
            ("a.doc", DocFormat::Word),
            ("a.rtf", DocFormat::Word),
            ("a.odt", DocFormat::Word),
            ("a.xlsx", DocFormat::Sheet),
            ("a.csv", DocFormat::Sheet),
            ("a.pptx", DocFormat::Slides),
            ("a.epub", DocFormat::Epub),
            ("a.rs", DocFormat::Code),
            ("a.py", DocFormat::Code),
            ("a.json", DocFormat::Data),
            ("a.md", DocFormat::Md),
            ("a.html", DocFormat::Html),
            ("a.txt", DocFormat::Txt),
            ("a.jpg", DocFormat::Image),
            ("a.zzz", DocFormat::Unknown),
        ];
        for (p, want) in cases {
            assert_eq!(detect_format(Path::new(p)), want, "扩展名 {p}");
        }
        // `as_str` 的字符串值不许重复（重复 = 前端两个分支抢同一个 case）
        let mut seen = std::collections::HashSet::new();
        for f in [
            DocFormat::Pdf,
            DocFormat::Docx,
            DocFormat::Md,
            DocFormat::Html,
            DocFormat::Txt,
            DocFormat::Image,
            DocFormat::Word,
            DocFormat::Sheet,
            DocFormat::Slides,
            DocFormat::Code,
            DocFormat::Epub,
            DocFormat::Data,
            DocFormat::Unknown,
        ] {
            assert!(seen.insert(f.as_str()), "as_str 重复：{}", f.as_str());
        }
        assert_eq!(seen.len(), 13);
    }

    /// 没扩展名但文件名有意义的（`Dockerfile` / `Makefile`）要认得出来。
    #[test]
    fn detect_format_by_name_handles_extensionless() {
        assert_eq!(
            detect_format_by_name(Path::new("/x/Dockerfile")),
            DocFormat::Code
        );
        assert_eq!(
            detect_format_by_name(Path::new("/x/Makefile")),
            DocFormat::Code
        );
        // 有扩展名的仍走扩展名
        assert_eq!(detect_format_by_name(Path::new("/x/a.md")), DocFormat::Md);
    }

    /// 文本类判定：只有真文本才进 `read_text_file`。
    #[test]
    fn text_like_matches_the_reading_branch() {
        assert!(DocFormat::Txt.is_text_like());
        assert!(DocFormat::Code.is_text_like());
        assert!(DocFormat::Data.is_text_like());
        assert!(DocFormat::Md.is_text_like());
        assert!(DocFormat::Html.is_text_like());
        assert!(!DocFormat::Pdf.is_text_like());
        assert!(!DocFormat::Sheet.is_text_like());
        assert!(!DocFormat::Unknown.is_text_like());
    }

    /// RTF：控制字被剥掉、`\uN` 解成中文、`{\* ...}` 整组跳过。
    #[test]
    fn rtf_to_text_strips_control_words() {
        let src = r"{\rtf1\ansi{\*\generator Riched20}{\fonttbl{\f0 SimSun;}}
\f0\fs24 Hello \u20013?\u25991? world\par second line}";
        let t = rtf_to_text(src);
        assert!(t.contains("Hello 中文 world"), "实际：{t}");
        assert!(t.contains("second line"), "实际：{t}");
        // 可忽略组里的生成器信息不许混进正文
        assert!(!t.contains("Riched20"), "实际：{t}");
        // 控制字本身不许出现
        assert!(!t.contains("\\f0"), "实际：{t}");
    }

    /// 表格文本提取用的属性解析（`<c r="A1" t="s">` → Some("s")）。
    #[test]
    fn attr_of_reads_quoted_attribute() {
        assert_eq!(attr_of(r#" r="A1" t="s""#, "t").as_deref(), Some("s"));
        assert_eq!(attr_of(r#" r="A1""#, "t"), None);
    }

    /// 二进制抠字：UTF-16LE 的中文能被捞出来，纯噪声不会变成满屏字符。
    #[test]
    fn doc_binary_scrape_finds_utf16_text() {
        let mut raw = vec![0u8, 1, 2, 3, 0, 0, 0, 0];
        for ch in "第一章 绪论".encode_utf16() {
            raw.push((ch & 0xFF) as u8);
            raw.push((ch >> 8) as u8);
        }
        raw.extend_from_slice(&[0, 0, 0, 0]);
        let t = doc_binary_scrape(&raw);
        assert!(t.contains("第一章 绪论"), "实际：{t}");
    }

    /// 短碎片不再混进正文（2026-11-12 实测教训的回归测试）。
    ///
    /// 真文件里，逐字节扫描会在二进制块里撞出一堆 2~3 字符的巧合，
    /// 修好之前它们排在最前面，正文被挤到后面。现在少于 `DOC_MIN_RUN` 的段一律丢掉，
    /// 所以下面的 `AB` / `CD` 不该出现。
    #[test]
    fn doc_binary_scrape_drops_short_fragments() {
        let mut raw = Vec::new();
        // 一段噪声里夹着两个 2 字符巧合
        raw.extend_from_slice(&[0xFF, 0xFE, 0x00]);
        for ch in "AB".encode_utf16() {
            raw.push((ch & 0xFF) as u8);
            raw.push((ch >> 8) as u8);
        }
        raw.extend_from_slice(&[0x00, 0x01, 0x02, 0x03]);
        for ch in "CD".encode_utf16() {
            raw.push((ch & 0xFF) as u8);
            raw.push((ch >> 8) as u8);
        }
        raw.extend_from_slice(&[0x00, 0x01, 0x02]);
        // 真正文
        for ch in "这是正文的第一句话".encode_utf16() {
            raw.push((ch & 0xFF) as u8);
            raw.push((ch >> 8) as u8);
        }
        raw.extend_from_slice(&[0x00, 0x00]);

        let t = doc_binary_scrape(&raw);
        assert!(t.contains("这是正文的第一句话"), "正文丢了：{t}");
        assert!(!t.contains("AB"), "短碎片不该出现：{t}");
        assert!(!t.contains("CD"), "短碎片不该出现：{t}");
    }

    /// 长段择优之后仍保持原文顺序（不能被长度排序打乱）。
    #[test]
    fn doc_binary_scrape_keeps_original_order() {
        let mut raw = Vec::new();
        for s in ["甲甲甲甲甲甲甲甲甲甲", "乙乙乙乙乙乙乙乙乙乙乙乙乙乙乙乙"] {
            for ch in s.encode_utf16() {
                raw.push((ch & 0xFF) as u8);
                raw.push((ch >> 8) as u8);
            }
            raw.extend_from_slice(&[0x00, 0x01, 0x02, 0x03]);
        }
        let t = doc_binary_scrape(&raw);
        let a = t.find("甲").expect("缺甲");
        let b = t.find("乙").expect("缺乙");
        assert!(a < b, "顺序被打乱：{t}");
    }

    /// 八语种的每个字都得算"正文"（2026-12-07 · i18n P0-B2）。
    ///
    /// 老白名单只有汉字 + 拉丁补充，实测保留率 zh 100% / **ja 67% / ko 17% / th 0%**，
    /// 症状是 `.doc` 导入后"抽出一片空白"，用户以为文件坏了。
    /// 这里逐字符断言，任何语种的字母/数字/标点都不能被判成二进制噪声。
    #[test]
    fn is_readable_covers_all_shipped_languages() {
        for sample in [
            "光合作用是植物把光能转成化学能的过程。",  // zh
            "Photosynthesis converts light into chemical energy.", // en
            "光合成は植物が光を化学エネルギーに変える反応です。", // ja（含平假名/片假名/浊点）
            "광합성은 식물이 빛을 화학 에너지로 바꾸는 과정이다.", // ko（谚文音节）
            "การสังเคราะห์ด้วยแสงเปลี่ยนพลังงานแสงเป็นพลังงานเคมี", // th（含声调符号）
            "Die Photosynthese wandelt Lichtenergie um (Größe, äöü).", // de
            "La fotosíntesis convierte la energía lumínica en química.", // es
            "La photosynthèse convertit l'énergie lumineuse en chimie.", // fr
        ] {
            for c in sample.chars() {
                assert!(
                    is_readable(c),
                    "字符 {c:?} (U+{:04X}) 被误判成二进制噪声，样本：{sample}",
                    c as u32
                );
            }
        }
        // 真噪声仍须拦住 —— 否则等于不过滤，二进制块会整段变正文
        for junk in ['\u{0000}', '\u{0001}', '\u{0007}', '\u{E000}', '\u{FFFD}'] {
            assert!(!is_readable(junk), "噪声 {junk:?} 不该通过");
        }
    }

    /// `.doc` 二进制抠字在八语种下都要能捞出正文（端到端，不只是字符判据）。
    #[test]
    fn doc_binary_scrape_finds_text_in_all_shipped_languages() {
        for (name, sample) in [
            ("zh", "光合作用把光能转成化学能"),
            ("en", "Photosynthesis converts light energy"),
            ("ja", "光合成は植物が光を化学エネルギーに変える"),
            ("ko", "광합성은 식물이 빛을 화학 에너지로 바꾼다"),
            ("th", "การสังเคราะห์ด้วยแสง"),
            ("de", "Die Photosynthese wandelt Lichtenergie"),
            ("es", "La fotosíntesis convierte la energía"),
            ("fr", "La photosynthèse convertit l'énergie"),
        ] {
            let mut raw = vec![0u8, 1, 2, 3, 0, 0, 0, 0];
            for ch in sample.encode_utf16() {
                raw.push((ch & 0xFF) as u8);
                raw.push((ch >> 8) as u8);
            }
            raw.extend_from_slice(&[0, 0, 0, 0]);
            let t = doc_binary_scrape(&raw);
            assert!(t.contains(sample), "[{name}] 正文丢了：{t}");
        }
    }

    // ── 文本编码判定（2026-11-12 格式扩展批）────────────────────────

    /// GBK 中文 → 正确汉字。
    ///
    /// 2026-11-12：`study::gbk_tables` 已换成 `encoding_rs` 的正式解码器，
    /// 所以这条从"只断言落在汉字区"升级成**断言就是那个字**。
    #[test]
    fn gb18030_decodes_chinese_correctly() {
        // "中文" 的 GBK 字节
        let bytes = vec![0xD6, 0xD0, 0xCE, 0xC4];
        let got = decode_gb18030_strict(&bytes).expect("应判定为 GBK");
        assert_eq!(got, "中文");
    }

    /// 合法 UTF-8 的中文不能被误判成 GBK（UTF-8 分支在前，这条验证"判断不串线"）。
    #[test]
    fn utf8_chinese_is_not_treated_as_gbk() {
        let s = "中文字符串";
        assert!(std::str::from_utf8(s.as_bytes()).is_ok());
        // 同样的字节按 GB18030 解会得到别的字 —— 所以顺序必须是 UTF-8 优先
        let gbk_view = decode_gb18030_strict(s.as_bytes());
        assert_ne!(gbk_view.as_deref(), Some("中文字符串"));
    }

    /// 非法字节（0x7F 作次字节 / 孤立高位字节）⇒ 判为"不是 GB18030"。
    #[test]
    fn gb18030_rejects_illegal_bytes() {
        assert_eq!(decode_gb18030_strict(&[0x81, 0x7F]), None);
        assert_eq!(decode_gb18030_strict(&[0xFF]), None);
        // 纯 ASCII 不该走这条分支
        assert_eq!(decode_gb18030_strict(b"hello"), None);
    }

    /// 四字节区判为合法，并且**还原成真字**（初版只能打 `〓` 占位）。
    #[test]
    fn gb18030_accepts_four_byte_sequences() {
        let bytes = vec![0x81, 0x30, 0x81, 0x30];
        let got = decode_gb18030_strict(&bytes).expect("四字节区应判合法");
        assert_eq!(got.chars().count(), 1);
        assert_eq!(got.chars().next().map(|c| c as u32), Some(0x80));
    }

    /// `read_text_file` 端到端：GBK 文件 → 正确中文；UTF-8 带 BOM → 原样。
    #[test]
    fn read_text_file_handles_gbk_and_bom() {
        let dir = std::env::temp_dir().join(format!("kmp_enc_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");

        let gbk = dir.join("gbk.txt");
        std::fs::write(&gbk, [0xD6u8, 0xD0, 0xCE, 0xC4]).expect("写 GBK 样本");
        let got = read_text_file(&gbk).expect("读 GBK");
        assert_eq!(got, "中文", "GBK 必须还原成真字：{got}");

        let bom = dir.join("bom.txt");
        let mut v = vec![0xEFu8, 0xBB, 0xBF];
        v.extend_from_slice("带 BOM".as_bytes());
        std::fs::write(&bom, v).expect("写 BOM 样本");
        assert_eq!(read_text_file(&bom).expect("读 BOM"), "带 BOM");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
