//! 学习区（点读）· 模块出口
//!
//! 批3 范围：**保真渲染层的地基**。
//!   · `parse`  —— 原文纯文本（T_ref）+ 元数据（判据1/2/3 的比对基准）
//!   · 本文件   —— 样例文档生成 + 前端读取命令 + 自检（判据1~4）
//!
//! 批4 曾在此加入**锚点覆盖层**（`anchor`/`coverage`/`fallback`/`figure`/
//! `problem`/`terms`/`terms_llm`）。
//!
//! ⚠ 批1b（重构 · D2）：阅读页改成「套索圈选 + 手写批注」，可点内容由**用户自己圈**，
//! 不再由机器切 —— 上述五层抽取链 + 术语层整条删除。**保留**：
//!   · `sentence` —— 分句器（`context.rs` 的圈选背景切分仍在用）
//!   · `region_crop` / `explain::study_region_explain` —— 区域出卡链（步骤 4 的套索要复用）
//!   · 卡片体系 / 渲染保真 / OCR 与位图缓存

/// 重构步骤 3：手写批注**文档侧车**（笔迹 / 套索的落盘、读取、页码清单）。
/// 键法复用 `ocr::cache::doc_key`（唯一实现），坐标一律页内比例 `[0,1]`。
pub mod annot;
/// 学习区**书签**（2026-11-13 · · 第 2 批 C）。
///
/// 用户在某页/某段摁一下记一条，之后从目录面板点回去。
/// 与手写批注同样落成**文档侧车文件**（`study-bookmark/<doc_key>/v1/bookmarks.json`），
/// 不进 DB —— 理由与 `annot.rs` 相同：本项目的迁移数被
/// `migrations.rs::assert_eq!(biz.len(), 13)` 钉住，为一个纯派生的东西动迁移
/// 收益与风险不成比例。
/// ⚠ 键法必须复用 `ocr::cache::doc_key`（唯一实现），不许另写一份：
///   另写一份的症状是「同一份文档两套键」，书签写进 A 键、按 B 键找 ⇒
///   **什么都找不到而且不报错**。
/// ⚠ 坐标口径与 `shelf.rs` 的 `read_*` 那一组**完全一致**（分页文档 = 页码 + 页内比例，
///   连续滚动文档 = `page 0` + 整篇比例 + 段落锚点）——"跳回书签"与"跳回上次读到哪"
///   本质是同一件事，写成两套坐标迟早出现"位置记忆能找回、书签找不回"。
pub mod bookmark;
pub mod explain;
pub mod formula;
/// GBK / GB18030 严格解码（2026-11-12 格式扩展批；同日晚间换成正式解码器）。
///
/// 只服务 `parse::read_text_file`：`.txt/.csv/.ini/.log` 这类文件在国内
/// 有相当一部分是 GBK，原来的 `from_utf8_lossy` 会把它们变成一屏 `�`。
/// 单独成文件是为了把"解析 + 自检"收在一处，不把 `parse.rs` 撑得更长。
pub mod gbk_tables;
pub mod images;
// 「制作智能学习文档」的任务状态（批 J1）：寿命比页面长，所以放后端
pub mod job;
// 扫描件 OCR（离线内嵌 ONNX Runtime；见 `ocr/mod.rs` 文件头）
pub mod ocr;
pub mod pages_cache;
pub mod parse;
/// 学习区**成品页**（2026-11-15 · 阶段 1A）：把"排版"也变成一次性的事。
///
/// `pages_cache` 存 PDF 的**页面位图**；这里存连续文档（md/txt/docx…）**排好版的
/// 每一页 HTML**。两者合起来才叫"打开只摆出来，不重排不重渲"。
/// 键复用 `ocr::cache::doc_key`，失效判据见 `products::read_manifest` 的注释。
pub mod products;
/// Q1：区域裁剪的**唯一实现**（点击与预转必须同字节，否则缓存键对不上）
pub mod region_crop;
/// 分句器（批4 起与 `context.rs` 的圈选背景切分共用同一实现）。
/// ⚠ 批1b：锚点/点读链已删，本模块**保留** —— 桌面圈选上下文仍在用
///   （`context.rs::split_sentence_or_fixed`），它不是锚点层的私产。
pub mod sentence;
/// 学习区**正文全文搜索**（2026-11-13 · · 第 3 批）。
///
/// 书架搜索框原本只过滤**文档名**，用户"记得在哪本书里看过这句话"却找不到。
/// 这是学习区里**第一个进主库**的模块（此前全部走侧车文件），因为它要的就是
/// FTS5 索引，而库已经是 bundled 的 rusqlite + `-DSQLITE_ENABLE_FTS5`。
/// ⚠ 中文分词是这一批的关键：`unicode61` 把整串中文当一个词（搜「导数」永远 0 条），
///   `trigram` 短于三字一律 0 条（实测 `导数`=0、`斜率`=0）。最终方案是
///   **入库逐字切开、查询按短语匹配**（`search.rs::index_text` / `query_to_fts`），
///   详细实测结论写在 `search.rs` 文件头，改之前务必先读。
/// ⚠ 参数一律是**文档路径**，换算 doc_key 在后端做 ——「路径冒充文档键」那个 bug 的教训。
pub mod search;
/// 学习区书架（分组 / 阅读进度 / 阅读位置）。2026-11-11 书架改造，
/// 分支 feature/study-shelf-v4 引入。数据落 `study_shelf.json`，与位图缓存共用同一套 doc_key。
pub mod shelf;
/// 学习区**回收站**（2026-11-13 · · 第 1 批 A）。
///
/// 删除文档不再直接抹掉，而是搬进 `study-trash/` 并登记；
/// 真删由用户在设置页自己点。**永不自动清理**（超过 1 GB 只提醒）。
/// 详见本文件头。
pub mod trash;

use crate::log;
use crate::vault_io;
use std::path::{Path, PathBuf};
use tauri::Emitter;

/// 启动日志（项目惯例：每个模块独立加载时打一行）
pub fn module_loaded_log() {
    log("[study] study module loaded（保真渲染：parse + 样例 + 判据）");
}

// ─────────────────────────────────────────────────────────────
// 目录
// ─────────────────────────────────────────────────────────────

/// 学习区工作目录。自检与样例默认落在 `%TEMP%\kmp-study-st\`，
/// 可用 `KMP_STUDY_ROOT` 覆盖（自检隔离用，与项目其它自检的临时 Vault 同一思路）。
pub fn study_root() -> PathBuf {
    match std::env::var_os("KMP_STUDY_ROOT") {
        Some(v) => PathBuf::from(v),
        None => std::env::temp_dir().join("kmp-study-st"),
    }
}

/// 样例文档目录
pub fn fixtures_dir() -> PathBuf {
    study_root().join("docs")
}

// ─────────────────────────────────────────────────────────────
// 样例文档
// ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct SampleDoc {
    pub name: String,
    pub path: String,
    pub format: String,
    /// 空文件样例（0 字节 txt）：判据4 要求渲染空态、不报错、不出现任何非空数字
    pub empty: bool,
    /// **辅助样例**（重构步骤 6）：只服务「HTML 套索分流」探针，**不进片段命中率**。
    ///
    /// 为什么必须单列：这份 md 里有 `$…$`/`$$…$$` 公式。渲染成 KaTeX 后
    /// `T_dom` 里**不再有** `$E=mc^2$` 这串字 ⇒ 判据1（片段命中率）一旦抽到它会掉；
    /// 而"公式能取到源码"这条能力又只能靠真公式来验。两者不能同时塞进同一份样例，
    /// 所以把它标成辅助样例、在判据1 的循环里跳过（判据4 的"非空"仍覆盖它）。
    pub aux: bool,
}

/// 生成 5 种格式的样例文档 + 一份 0 字节 txt，返回清单。
///
/// 为什么由代码生成而不是把二进制样例提交进仓库：
///   PDF / docx 是**二进制**，提交进仓库后没人看得懂里面是什么，也没法 review；
///   而生成器是纯代码，改一句话就能造出"丢了表格"的对照样例（能红验证要用）。
/// 生成是**幂等**的：已存在且字节数一致就跳过，不反复重写。
pub fn write_fixtures() -> Result<Vec<SampleDoc>, String> {
    write_fixtures_in(&fixtures_dir())
}

/// 样例生成的实际实现（目录由调用方给，便于单测指到隔离目录）。
pub fn write_fixtures_in(dir: &Path) -> Result<Vec<SampleDoc>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建样例目录失败: {e}"))?;

    let body = sample_prose();
    let mut docs = Vec::new();

    let txt = dir.join("样例-纯文本.txt");
    // ── 批 S5-6 · txt 专有的"**文本公式**"用例 ────────────────────────────
    // S5-6 必须验反面：「识别图中的公式」这个入口**不得误伤文本公式 `$..$`**。
    // 但夹具里原本一个 `$..$` 都没有，反面就无从验起。
    //
    // 为什么只加在 **txt**（不改 md / html / docx）：
    //   ① md / html 走 markdown-it + KaTeX，`$E=mc^2$` 会渲染成 `.katex` 的标记，
    //      `textContent` 里**不再有** `$E=mc^2$` 这串字 ⇒ 判据1（片段命中率）
    //      一旦抽到它就会掉到门槛（99/100）以下 —— 那是**夹具自己**制造的假红；
    //   ② docx 的正文是 OOXML 生成出来的，加公式要动 `make_docx`，改动面大且无关。
    //   txt 是**逐字原样**渲染（`flow.ts` 用 `pre.textContent = source`），
    //   T_dom 与 T_ref 完全一致 ⇒ 只有它能同时满足"原文里有 `$..$`"和"命中率不掉"。
    let txt_body = format!("{body}\n质能方程 $E = mc^2$ 是狭义相对论的结论。\n");
    write_if_changed(&txt, txt_body.as_bytes())?;
    docs.push(doc_entry("样例-纯文本.txt", &txt, false));

    let md = dir.join("样例-标记文本.md");
    write_if_changed(&md, sample_markdown(&body).as_bytes())?;
    docs.push(doc_entry("样例-标记文本.md", &md, false));

    let html = dir.join("样例-网页.html");
    write_if_changed(&html, sample_html(&body).as_bytes())?;
    docs.push(doc_entry("样例-网页.html", &html, false));

    let docx = dir.join("样例-富文本文档.docx");
    build_docx(&docx, &body)?;
    docs.push(doc_entry("样例-富文本文档.docx", &docx, false));

    let pdf = dir.join("样例-固定版式.pdf");
    build_pdf(&pdf)?;
    docs.push(doc_entry("样例-固定版式.pdf", &pdf, false));

    // 图片/扫描件：判据1 对它不适用（没有文字层），由判据4 断言"原图真的解码出像素"。
    // 用与 docx 内嵌图同一个 `make_png()`：这样"渲染器把图片显示出来了吗"这件事
    // 在两种格式上测的是同一张图，出问题时不必怀疑"是不是这张图本身有问题"。
    let image = dir.join("样例-扫描图片.png");
    write_if_changed(&image, &make_png()?)?;
    docs.push(doc_entry("样例-扫描图片.png", &image, false));

    let empty = dir.join("样例-空文件.txt");
    write_if_changed(&empty, b"")?;
    let mut e = doc_entry("样例-空文件.txt", &empty, true);
    e.format = "txt".into();
    docs.push(e);

    // ── 重构步骤 6 · 辅助样例：带公式的 md（只服务「HTML 套索取公式源码」）──────
    // ⚠ `aux = true`：**不进片段命中率**（判据1 的 T_ref/T_dom 在公式处必然对不上，
    //   理由见 `SampleDoc::aux` 的字段注释）。
    let formula_md = dir.join("样例-公式.md");
    write_if_changed(&formula_md, sample_formula_markdown().as_bytes())?;
    docs.push(doc_entry_aux("样例-公式.md", &formula_md));

    Ok(docs)
}

/// 辅助样例正文（重构步骤 6）：含行内与独立行公式。
///
/// 布局刻意"每段一个公式"——套索探针按**元素外接矩形**画圈，
/// 单独成段能保证圈住的就是那一个 `.katex`，不与周围文字混在一起。
fn sample_formula_markdown() -> String {
    [
        "# 公式分流样例",
        "",
        "下面这一行里有一个行内公式：$E = mc^2$ 请圈住它。",
        "",
        "独立成段的公式在这里：",
        "",
        "$$F = \\frac{G m_1 m_2}{r^2}$$",
        "",
        "（这份样例只服务「HTML 套索取公式源码」的探针，不参与片段命中率。）",
    ]
    .join("\n")
}

fn doc_entry(name: &str, path: &Path, empty: bool) -> SampleDoc {
    SampleDoc {
        name: name.to_string(),
        path: path.to_string_lossy().to_string(),
        format: parse::detect_format(path).as_str().to_string(),
        empty,
        aux: false,
    }
}

/// 辅助样例条目（见 [`SampleDoc::aux`]）。
fn doc_entry_aux(name: &str, path: &Path) -> SampleDoc {
    let mut d = doc_entry(name, path, false);
    d.aux = true;
    d
}

/// 内容一致就**不碰文件**（既不重写，也不刷新 mtime）。
///
/// ── 2026-11-15 批 12：从"只比大小"改成"逐字节比对" ──────────────────────
/// 原来只比 `metadata().len()`。对纯文本没问题，但对**二进制夹具**是致命的：
/// docx / pdf 同样长度、不同字节的情况真实存在（zip 时间戳就是典型），
/// 跳过写入看似"省事"，实则会把一份**过期内容**留在盘上，而调用方以为它已更新。
///
/// 反过来更要紧的是：只要内容真的没变，就**绝对不能**重写文件 ——
/// 文档身份是 `sha1(前 1 MiB 字节 + 大小)`，mtime 一般不参与，但重写会换字节
/// ⇒ 身份漂移 ⇒ 阅读位置/批注/页面缓存全部失联（实测同一份 docx 堆了 12 条记录）。
/// 所以这里的判据必须是"字节完全相同 ⇒ 一个字节都不写"。
fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Ok(old) = std::fs::read(path) {
        if old == bytes {
            return Ok(());
        }
    }
    std::fs::write(path, bytes).map_err(|e| format!("写入 {} 失败: {e}", path.display()))
}

// ─────────────────────────────────────────────────────────────
// 取证路由（KMP_STUDY_SHOT，仅用于批3 截图）
// ─────────────────────────────────────────────────────────────

/// 按样例文件名给出阅读页路由：`#/study/read?doc=<百分号转义后的路径>`。
///
/// 为什么要它：批3 的交付证据要求 5 张"渲染后的原文"截图，而阅读页在本批
/// **还没有 UI 入口**（阅读页布局属批7）。没有入口就没人能走到那个路由。
/// 这里只把"路由怎么拼"这件事交给后端（它才知道样例落在哪个临时目录），
/// 导航本身复用既有的 `navigate_app`（托盘菜单同一条路径）。
///
/// 为什么必须百分号转义：前端 `Router::parseHash` 用 `URLSearchParams` 解析，
/// 而 `URLSearchParams` **会**做百分号解码。Windows 路径含 `\`（以及本项目的
/// 中文样例文件名），不转义的话 `?doc=C:\Users\...` 里的 `\` 与后续内容会被
/// 当成非法/截断的参数，`doc` 拿到一个不存在的路径。
pub fn shot_route(name: &str) -> Result<String, String> {
    let docs = write_fixtures()?;
    let d = docs
        .iter()
        .find(|d| d.name == name)
        .ok_or_else(|| {
            let names: Vec<&str> = docs.iter().map(|d| d.name.as_str()).collect();
            format!("样例中没有名为「{name}」的文档（可选：{}）", names.join(" / "))
        })?;
    Ok(format!("#/study/read?doc={}", percent_encode(&d.path)))
}

/// 最小百分号转义，等价于 JS 的 `encodeURIComponent`：
/// 只保留 ASCII 字母/数字与 `-._~`，其余字节一律 `%XX`（UTF-8 逐字节）。
fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~') {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// ── 样例正文 ──────────────────────────────────────────────
// 为什么正文要**够长**：判据1 抽 100 段 × 每段 10 字，归一化后需 ≥ 1000 字
// 才能抽满 100 段。正文太短会让片段数不足，判据退化成"抽了几段算几段"。
// 为什么正文**不能重复**：能红验证要"丢掉表格后命中率掉下来"——
// 若表格文字在别处也出现，丢了也照样命中，判据就红不了。
fn sample_prose() -> String {
    [
        "学习区的第一条底线是原文即界面。用户上传的文档在屏幕上必须保持他熟悉的样子，标题还是标题，表格还是表格，任何重排都会让他在寻找某句话时失去参照。",
        "保真渲染要解决的不是美观问题，而是定位问题。一个人回忆起某个概念时，记住的往往是它在页面上的位置：右上角的方框、第三段末尾的公式、页面下半部分的示意图。位置一旦被重排，记忆里的线索就断了。",
        "因此阅读页不做任何自作主张的排版。字体、字号、行距、缩进、分页都由原文件决定，应用只负责把它们忠实地画出来，再在它们之上叠加可点击的透明层。",
        "透明层是点读的入口。用户在原文上按住鼠标划过一句话，应用要知道他划的是哪一句，这就需要在原文里建立位置索引，把屏幕坐标还原成文档里的位置。",
        "位置索引的建立依赖纯文本。只有先把原文的文字顺序抽出来，才能把屏幕上的选区映射回文档中的偏移量，再据此找到上下文并交给模型解释。",
        "渲染与解析必须来自两条独立的实现路径。如果渲染器和解析器共用同一份代码，它们会一起犯错，一起把错误掩盖过去，验收时看到的是一片绿色。",
        "验收的判据因此写成片段命中率。从原文里等距抽取一百个片段，逐一检查它们是否出现在渲染结果的文字里，命中数低于九十九就说明有内容没有画出来。",
        "这条判据只做单向检查。渲染结果可以合理地多出页码、页眉和容器留白，但绝不能少于原文；少一个字都意味着用户会点到一个不存在的位置。",
        "表格与图片同样要计数核对。表格的数量不能少于原文件里的表格数量，图片的数量也不能少于原文件里嵌入的图片数量，否则用户会发现文档缺了一块。",
        "空文件是一种特殊情况。零字节的纯文本不应该报错，也不应该显示任何数字，它应当安静地呈现一个空态，让人知道这里确实什么都没有。",
        "公式是最难的一环，它需要额外的排版引擎参与，属于后续批次的工作，本批次只保证普通文字与表格图片的位置正确。",
        "以上这些约束共同指向同一个目标：让用户觉得屏幕上就是他自己那份文件，而不是应用替他重做的一份文件。",
        "文档格式各不相同，纯文本、标记语言、富文本文档与固定版式文档各有各的解析方式，但它们最终都要汇入同一个入口，由入口按格式分派给对应的渲染器。",
        "入口的存在让阅读页不必了解每种格式的细节，它只需要拿到路径与格式，剩下的交给渲染器，这样新增格式时改动面被限制在一个文件里。",
        "样例正文的长度并非随手而定。它必须长到足以让等距抽样取满一百个片段，否则判据会退化成抽到几段算几段，门槛也就形同虚设。",
        "措辞同样要避免周期性。一旦句子自我重复，丢掉其中一处仍能在另一处找到，绿色便成了假象，这正是保真验收最需要提防的东西。",
    ]
    .join("\n\n")
}

/// 取前 `n` 个**字符**。
///
/// 为什么不能用 `&s[..n]`：那是**字节**切片。中文一个字 3 字节，
/// `&"…". [..24]` 极易切在一个字的中间 → `panic: not a char boundary`。
/// 这不是理论风险：本文件的样例生成第一版就是这么写的，单测当场崩在 `..20`。
fn take_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn sample_markdown(body: &str) -> String {
    let paras: Vec<&str> = body.split("\n\n").collect();
    let mut s = String::new();
    s.push_str("# 学习区保真渲染样例\n\n");
    s.push_str(&format!("## 一、原文即界面\n\n{}\n\n", paras[0]));
    s.push_str(&format!("{}\n\n", paras[1]));
    s.push_str("### 要点清单\n\n");
    s.push_str(&format!("- 第一条：**{}**\n", take_chars(paras[2], 24)));
    s.push_str(&format!("- 第二条：*{}*\n", take_chars(paras[3], 24)));
    s.push_str(&format!("- 第三条：`{}`\n\n", take_chars(paras[4], 20)));
    s.push_str(&format!("## 二、独立路径\n\n{}\n\n", paras[5]));
    s.push_str(&format!("{}\n\n", paras[6]));
    s.push_str(&format!("{}\n\n", paras[7]));
    s.push_str(&format!("参见[渲染与解析的关系](https://example.com/fidelity)。\n\n"));
    // 图片（批 S4-7）：相对路径指向同目录的 `样例-扫描图片.png`（由 `write_fixtures_in` 生成）。
    // alt 是**作者写的图注**，按裁定 口径1 留在 T_ref 里，渲染侧必须把它画成可见说明
    // （`flow.ts`）—— 否则 T_ref 有、T_dom 无，判据1 会掉。
    s.push_str("![样例插图：一张渐变位图](样例-扫描图片.png)\n\n");
    s.push_str("| 判据 | 要求 |\n|---|---|\n");
    s.push_str("| 片段命中率 | 不低于九十九 |\n");
    s.push_str("| 页数一致 | 固定版式逐页核对 |\n");
    s.push_str("| 表格图片在位 | 数量不得少于原文 |\n\n");
    s.push_str("## 三、计数与空态\n\n");
    s.push_str(&format!("{}\n\n", paras[8]));
    s.push_str(&format!("{}\n\n", paras[9]));
    s.push_str("```text\n空文件不得报错，也不得出现任何非空数字。\n```\n\n");
    s.push_str("## 四、后续批次\n\n");
    s.push_str(&format!("{}\n\n", paras[10]));
    s.push_str(&format!("{}\n\n", paras[11]));
    s.push_str(&format!("{}\n\n", paras[12]));
    s.push_str(&format!("{}\n\n", paras[13]));
    s.push_str(&format!("{}\n\n", paras[14]));
    s.push_str(&format!("{}\n", paras[15]));
    s
}

fn sample_html(body: &str) -> String {
    let paras: Vec<&str> = body.split("\n\n").collect();
    let mut s = String::new();
    s.push_str("<!DOCTYPE html>\n<html lang=\"zh\">\n<head>\n<meta charset=\"utf-8\">\n");
    s.push_str("<title>学习区保真渲染样例</title>\n");
    s.push_str("<style>body{color:#333}</style>\n");
    s.push_str("<script>var unused = 1 < 2;</script>\n");
    s.push_str("</head>\n<body>\n");
    s.push_str("<h1>学习区保真渲染样例</h1>\n");
    s.push_str("<h2>一、原文即界面</h2>\n");
    s.push_str(&format!("<p>{}</p>\n", paras[0]));
    s.push_str(&format!("<p>{}</p>\n", paras[1]));
    s.push_str("<h3>要点清单</h3>\n<ul>\n");
    s.push_str(&format!("<li><strong>{}</strong></li>\n", paras[2]));
    s.push_str(&format!("<li><em>{}</em></li>\n", paras[3]));
    s.push_str(&format!("<li>{}</li>\n", paras[4]));
    s.push_str("</ul>\n");
    s.push_str("<h2>二、独立路径</h2>\n");
    s.push_str(&format!("<p>{}</p>\n", paras[5]));
    s.push_str(&format!("<p>{}</p>\n", paras[6]));
    s.push_str(&format!("<p>{}</p>\n", paras[7]));
    // 图片（批 S4-7）：html 的 alt 是**属性**、不是文本节点 ⇒ 不进 T_ref（零宽图元）。
    s.push_str("<p><img src=\"样例-扫描图片.png\" alt=\"样例插图\"></p>\n");
    s.push_str("<table border=\"1\">\n<tr><th>判据</th><th>要求</th></tr>\n");
    s.push_str("<tr><td>片段命中率</td><td>不低于九十九</td></tr>\n");
    s.push_str("<tr><td>页数一致</td><td>固定版式逐页核对</td></tr>\n");
    s.push_str("<tr><td>表格图片在位</td><td>数量不得少于原文</td></tr>\n");
    s.push_str("</table>\n");
    s.push_str("<h2>三、计数与空态</h2>\n");
    s.push_str(&format!("<p>{}</p>\n", paras[8]));
    s.push_str(&format!("<p>{}</p>\n", paras[9]));
    s.push_str("<h2>四、后续批次</h2>\n");
    s.push_str(&format!("<p>{}</p>\n", paras[10]));
    s.push_str(&format!("<p>{}</p>\n", paras[11]));
    s.push_str(&format!("<p>{}</p>\n", paras[12]));
    s.push_str(&format!("<p>{}</p>\n", paras[13]));
    s.push_str(&format!("<p>{}</p>\n", paras[14]));
    s.push_str(&format!("<p>{}</p>\n", paras[15]));
    s.push_str("</body>\n</html>\n");
    s
}

// ── docx 生成 ────────────────────────────────────────────
// 手工拼最小合法 docx（zip + OOXML）。为什么不用现成的 docx 写库：
// 只需要"一份带标题/正文/表格/图片的真 docx"，为它拉一个写库不划算，
// 而 zip 已是既有依赖，OOXML 的这四样结构本身很短。

/// 批3 样例用的 docx（标题固定，并在第 6 段前插一个小标题）。
fn build_docx(path: &Path, body: &str) -> Result<(), String> {
    build_docx_with(path, "学习区保真渲染样例", Some((5, "二、独立路径")), body)
}

/// 拼一份最小合法 docx（标题与小标题可指定）。
///
/// `title` / `section` 提成参数：调用方按需指定文案（批 1b 起教材样例已随锚点链删除）。
fn build_docx_with(
    path: &Path,
    title: &str,
    section: Option<(usize, &str)>,
    body: &str,
) -> Result<(), String> {
    use std::io::Write;
    let paras: Vec<&str> = body.split("\n\n").collect();

    let mut body_xml = String::new();
    body_xml.push_str(&format!(
        "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val=\"36\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
        xml_escape(title)
    ));
    for (i, p) in paras.iter().enumerate() {
        if let Some((idx, text)) = section {
            if i == idx {
                body_xml.push_str(&format!(
                    "<w:p><w:r><w:rPr><w:b/><w:sz w:val=\"28\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                    xml_escape(text)
                ));
            }
        }
        body_xml.push_str(&format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", xml_escape(p)));
    }

    // 表格：3 列 × 4 行（表头 + 3 行）。内容刻意独一无二 —— 能红验证要靠"丢掉表格"掉命中率。
    body_xml.push_str("<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>判据对照表</w:t></w:r></w:p>");
    body_xml.push_str("<w:tbl>");
    let rows: [(&str, &str, &str); 4] = [
        ("判据编号", "检查对象", "判定门槛"),
        ("判据甲", "片段命中率", "不低于九十九"),
        ("判据乙", "固定版式页数", "逐页核对一致"),
        ("判据丙", "表格与图片数量", "不得少于原文"),
    ];
    for (a, b, c) in rows {
        body_xml.push_str("<w:tr>");
        for cell in [a, b, c] {
            body_xml.push_str(&format!(
                "<w:tc><w:tcPr><w:tcW w:w=\"3000\" w:type=\"dxa\"/></w:tcPr><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:tc>",
                xml_escape(cell)
            ));
        }
        body_xml.push_str("</w:tr>");
    }
    body_xml.push_str("</w:tbl>");

    // 内嵌图片（word/media/image1.png），由 rId10 引用。
    // 批 S4-7：图与文字**同段** —— 这样"图元位置"必须由 `docx_scan` 在同一条
    // 文本提取管线里按 `<w:t>` / `<w:drawing>` 的**先后**算出，另写一份扫描器必然漂移。
    body_xml.push_str(DOCX_DRAWING);

    // T43 第二批：**第二张内嵌图**（rId11，字节不同 ⇒ 内容哈希不同 ⇒ anchor 不同）。
    // 为什么必须有它：probeHtmlLasso ② 与 probeLasso 现在都要在 docx 上"圈图出卡"，
    // 而 `study_region_explain` 在自检期会**预清理同 anchor 旧卡**，且写卡线程按标题
    // 去重 ⇒ 同一张图被 explain 两次时，第二张卡的文件永远不会落盘（实测
    // code=00000002 CARD_FILE_NOT_FOUND，join/emonster 三条红全是它）。两张图各归
    // 各的探针（htmlLasso 圈第一张、probeLasso 圈第二张）⇒ 互不绞杀。
    body_xml.push_str(DOCX_DRAWING2);

    // 重构步骤 6 · OMML 公式段落（计划 D12）：验证 docx 公式**渲染成 KaTeX**。
    // 为什么放进夹具而不是纯单测：`docx_omml_renders_katex` 断的是**渲染后的 DOM**
    // 里出现 `.katex`，那只能在前端真渲染路径上跑。
    // ⚠ 公式文本走 `m:t`（不是 `w:t`）⇒ **不进** `parse::extract_text` 的 T_ref，
    //   所以它不会让判据1 掉（这正是"公式可以放夹具里"的前提）。
    body_xml.push_str(DOCX_OMML_PARA);

    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
         xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\">\
         <w:body>{body_xml}<w:sectPr/></w:body></w:document>"
    );

    let png = make_png()?;
    let png2 = make_png2()?;

    // ── 2026-11-15 批 12：docx 必须**逐字节可复现** ─────────────────────────
    // 原来这里 `File::create` 直接写盘，zip 的 `SimpleFileOptions::default()`
    // 会把 `last_modified_time` 取成**当前时间**（`DateTime::default_for_write()`，
    // 见 zip-8.6.0 `src/write.rs:746`）⇒ 同样内容每次生成的字节都不同。
    //
    // 后果非常严重：文档"身份证号"是 `sha1(前 1 MiB 字节 + "|" + 大小)`
    // （`ocr::cache::doc_key`），而 `write_fixtures` 每次进书架都会被调用
    // （`study_docs_list` 里）⇒ **每刷新一次书架，样例 docx 就换一个身份**
    // ⇒ 阅读位置、批注、页面缓存全部对不上号（实测同一份 docx 在
    // `study-shelf.json` 里堆了 12 条键不同、值相同的记录）。
    //
    // 修法两条，缺一不可：
    //   ① 给每个 zip 条目一个**固定时间章**（1980-01-01，DOS 时间戳的零点）；
    //   ② 不再直接写盘，改成先写进内存，再走 `write_if_changed` 逐字节比对
    //      —— 即使将来内容真的改了，也不会无谓地刷新 mtime。
    let buf: Vec<u8> = Vec::new();
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(buf));
    let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        // 固定时间章：DOS 时间戳能表达的最早时刻。**不要**改成 `None`
        // （`None` 会回落到 `default_for_write()` = 当前时间，前功尽弃）。
        .last_modified_time(zip::DateTime::default());
    let mut put = |name: &str, data: &[u8]| -> Result<(), String> {
        zw.start_file(name, opts)
            .map_err(|e| format!("docx 写入 {name} 失败: {e}"))?;
        zw.write_all(data)
            .map_err(|e| format!("docx 写入 {name} 失败: {e}"))
    };
    put("[Content_Types].xml", DOCX_CONTENT_TYPES.as_bytes())?;
    put("_rels/.rels", DOCX_RELS.as_bytes())?;
    put("word/document.xml", document.as_bytes())?;
    put("word/_rels/document.xml.rels", DOCX_DOC_RELS.as_bytes())?;
    put("word/media/image1.png", &png)?;
    put("word/media/image2.png", &png2)?;
    let cursor = zw.finish().map_err(|e| format!("docx 收尾失败: {e}"))?;
    // 逐字节比对后再决定要不要落盘（见本函数开头那段"身份证号"注释）。
    write_if_changed(path, cursor.get_ref())
}

const DOCX_CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Default Extension=\"png\" ContentType=\"image/png\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
</Types>";

const DOCX_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";

const DOCX_DOC_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId10\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/image1.png\"/>\
<Relationship Id=\"rId11\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/image2.png\"/>\
</Relationships>";

const DOCX_DRAWING: &str = "<w:p><w:r><w:t>下图是本样例内嵌的位图：</w:t></w:r><w:r><w:drawing>\
<wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\" \
xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\">\
<wp:extent cx=\"2286000\" cy=\"1143000\"/><wp:docPr id=\"1\" name=\"Picture 1\"/>\
<a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
<a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
<pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
<pic:nvPicPr><pic:cNvPr id=\"1\" name=\"image1.png\"/><pic:cNvPicPr/></pic:nvPicPr>\
<pic:blipFill><a:blip r:embed=\"rId10\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
<pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"2286000\" cy=\"1143000\"/></a:xfrm>\
<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>";

/// T43 第二批 · docx 的**第二张**内嵌图（rId11 / image2.png）。
/// 与第一张字节不同 ⇒ 内容哈希不同 ⇒ `study_region_explain` 的 anchor 不同 ⇒
/// probeHtmlLasso（圈第一张）与 probeLasso（圈第二张）的两次 explain 互不触发
/// 对方的预清理/写卡去重。尺寸 1524000×762000 EMU = 160×80 CSS px。
const DOCX_DRAWING2: &str = "<w:p><w:r><w:t>下图是本样例内嵌的第二张位图：</w:t></w:r><w:r><w:drawing>\
<wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\" \
xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\">\
<wp:extent cx=\"1524000\" cy=\"762000\"/><wp:docPr id=\"2\" name=\"Picture 2\"/>\
<a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
<a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
<pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
<pic:nvPicPr><pic:cNvPr id=\"2\" name=\"image2.png\"/><pic:cNvPicPr/></pic:nvPicPr>\
<pic:blipFill><a:blip r:embed=\"rId11\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
<pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1524000\" cy=\"762000\"/></a:xfrm>\
<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>";

/// 重构步骤 6 · docx 里的 OMML 公式段落（计划 D12 的夹具素材）。
///
/// 公式刻意用最常见的两种构造：幂 `x^2` 与分式 `a/b`（外加一个 `=`）。
/// 它们足够覆盖 `mml-latex.ts` 的 `msup` / `mfrac` / `ms` 三条分支，
/// 而"能不能渲染成 `.katex`"这件事与公式复杂度无关。
/// ⚠ 公式文本用 `m:t`（OMML 的文本标签），**不是** `w:t` ⇒ 不进 T_ref。
const DOCX_OMML_PARA: &str = "<w:p><w:r><w:t>下面这条是公式：</w:t></w:r>\
<m:oMath>\
<m:sSup><m:e><m:r><m:t>x</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup>\
<m:r><m:t>=</m:t></m:r>\
<m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f>\
</m:oMath>\
<w:r><w:t>公式结束。</w:t></w:r></w:p>";

/// 用既有 `image` 依赖生成一张 PNG，避免往仓库塞二进制常量。
fn make_png() -> Result<Vec<u8>, String> {
    let img = image::RgbImage::from_fn(240, 120, |x, y| {
        image::Rgb([(x % 256) as u8, (y * 2 % 256) as u8, 96])
    });
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| format!("生成 PNG 失败: {e}"))?;
    Ok(buf.into_inner())
}

/// T43 第二批 · docx 第二张内嵌图：**字节必须与 `make_png` 不同**
/// （anchor = 图片内容哈希 ⇒ 字节相同就会与第一张共享 anchor ⇒ 预清理互相绞杀）。
fn make_png2() -> Result<Vec<u8>, String> {
    let img = image::RgbImage::from_fn(160, 80, |x, y| {
        image::Rgb([(y * 3 % 256) as u8, (x * 5 % 256) as u8, 200])
    });
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| format!("生成 PNG2 失败: {e}"))?;
    Ok(buf.into_inner())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// ── PDF 生成 ─────────────────────────────────────────────
// 手工拼 2 页 PDF（Helvetica + 标准 xref）。
//
// 为什么正文用 ASCII：Type1 标准字体（Helvetica）只有单字节编码，
// 中文需要 CID 字体 + 内嵌字库，手工构造不现实。ASCII 正文足以验证
// "固定版式文档的文字有没有被完整画出来"这件事本身。
// 为什么是 **2 页**：判据2 要断言"页数一致"。单页 PDF 会让该断言退化成恒真。

fn build_pdf(path: &Path) -> Result<(), String> {
    build_pdf_with(path, &pdf_lines())
}

/// 用给定正文行拼 2 页 PDF。
///
/// 为什么要把 `lines` 提成参数：批4 的真实文档抽样（裁决一）需要一份**教材风格**的
/// PDF —— 它得带 `Figure N` 图注，才能给出"多少图靠图注覆盖、多少漏检"的具体数字。
/// 而 `pdf_lines()` 是保真渲染那批的正文（没有图注），两者不能共用同一份内容。
/// S4-7b 夹具：**绘制块**（矢量图 + 栅格图）的算子。
///
/// ── 为什么夹具必须有它 ────────────────────────────────────────────────
/// 原来的夹具 PDF **只有文本算子**（`BT/Tj/T*`），页 `Resources` 里连 `/XObject`
/// 都没有 ⇒ "绘制块热区"要处理的东西在夹具里**一个都没有**，连"写出来看一眼"都做不到。
///
/// ── 为什么画在**右边缘**（x ≥ 420）─────────────────────────────────────
/// 正文从 `x=40` 起、每行折到 72 字符（Helvetica 10pt ⇒ 约 360pt 宽）⇒ 正文右边界约在 `x≈400`。
/// 把绘制块放在 `x ∈ [420,580]` 就**永远不与正文重叠** —— 这一点对后续的
/// "**未被文本层覆盖的墨迹**"区域检测是硬前提：若图与字叠在一起，
/// 扣掉文本层后剩下的墨迹会把字的边缘也算进来，区域会糊成一片。
/// 另一页（第 2 页）**故意不画任何东西** —— 用来证明检测不会在空白页上凭空造出区域。
fn pdf_probe_drawing_ops() -> String {
    let mut s = String::new();
    // 矢量 ①：填充矩形（"图表的柱子"）
    s.push_str("q 0.20 0.60 0.70 rg 430 700 140 60 re f Q\n");
    // 矢量 ②：折线（"曲线图"）—— 与矩形分开，便于验证"两个区域"而不是一个
    s.push_str("q 0.10 0.10 0.10 RG 2 w 430 640 m 500 600 l 570 645 l S Q\n");
    // 栅格：一张 4x4 的图（`/Im1 Do`，矩阵把它放大到 130x90 并摆到 x=430）
    s.push_str("q 130 0 0 90 430 470 cm /Im1 Do Q\n");
    s
}

/// S4-7b 夹具：那张 4×4 栅格图的**原始字节**（未压缩 RGB，48 字节）。
///
/// ⚠ 取值**刻意限制在可打印 ASCII（0x20–0x7E）**：本 PDF 生成器把整个文件拼成
///   `String`（`out.push_str`），而 Rust 的 `String` 必须是合法 UTF-8 ——
///   任意二进制字节会当场构不出字符串。0x20–0x7E 每个字节都是单字节 UTF-8，
///   于是"能放进 String"与"是合法像素数据"同时成立。
///   （真实 PDF 的图通常压缩过、含任意字节；这里只为让夹具**结构上**含一张图。）
fn pdf_probe_image_bytes() -> Vec<u8> {
    let mut v = Vec::with_capacity(4 * 4 * 3);
    for y in 0u8..4 {
        for x in 0u8..4 {
            v.push(0x20 + x * 0x10); // R：横向渐变
            v.push(0x40 + y * 0x10); // G：纵向渐变
            v.push(0x60);            // B：常数
        }
    }
    v
}

fn build_pdf_with(path: &Path, lines: &[String]) -> Result<(), String> {
    let half = lines.len() / 2;
    // 第 1 页 = 正文 + 绘制块；第 2 页只有正文（对照组）；
    // 第 3 页 = **只有绘制块、一个文字算子都没有**（扫描件的形态）
    let p1 = format!("{}{}", pdf_content_stream(&lines[..half]), pdf_probe_drawing_ops());
    let p2 = pdf_content_stream(&lines[half..]);
    // ── 为什么保留第 3 页（"只有图、没有文字算子"的那一页）──────────────────
    // 它原本是为了给**已删的**区域检测（`detectInkRegions`）喂一个"扫描件形态"的
    // 页面（被判据 `pdf_textless_page_whole_region` 用来证"整页退化"）。
    // 区域检测与那 4 条区域判据已在**重构步骤 2′**删除 ⇒ 这一页不再是任何断言的
    // 标的。**但仍然保留**，两个理由：
    //   ① `study_pdf_page_count` 断的是夹具 PDF 的页数（= 3）—— 删页会当场把它打红；
    //   ② 它是"同一份 PDF 里混着无文字算子页"的唯一叶片，后面的渲染判据与真机
    //      CDP 复测都拿它当"这一页没有原生文字层"的样本。
    let p3 = pdf_probe_drawing_ops();

    let mut objs: Vec<String> = Vec::new();
    objs.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    objs.push("<< /Type /Pages /Kids [3 0 R 6 0 R 9 0 R] /Count 3 >>".into());
    objs.push(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 5 0 R >> /XObject << /Im1 8 0 R >> >> /Contents 4 0 R >>"
            .into(),
    );
    objs.push(format!("<< /Length {} >>\nstream\n{}endstream", p1.len(), p1));
    objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());
    objs.push(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 5 0 R >> >> /Contents 7 0 R >>"
            .into(),
    );
    objs.push(format!("<< /Length {} >>\nstream\n{}endstream", p2.len(), p2));
    // obj 8：那张 4×4 的栅格图（未压缩 RGB）。为什么放最后：对象号 = push 序号 + 1，
    // 前面的 Kid/Contents 引用都是写死的号，**只在末尾追加**才不会动到任何既有编号。
    let img = pdf_probe_image_bytes();
    let img_str = String::from_utf8(img.clone()).map_err(|e| format!("图像字节非 UTF-8: {e}"))?;
    objs.push(format!(
        "<< /Type /XObject /Subtype /Image /Width 4 /Height 4 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream\n{}endstream",
        img.len(),
        img_str
    ));

    // obj 9/10：**第 3 页**（只有绘制块，没有 `BT`/`Tj`）。
    // 必须在**末尾追加** —— 对象号 = push 序号 + 1，前面那些写死的引用（`/Im1 8 0 R` 等）
    // 只在"不动既有编号"的前提下才成立。
    objs.push(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /XObject << /Im1 8 0 R >> >> /Contents 10 0 R >>"
            .into(),
    );
    objs.push(format!("<< /Length {} >>\nstream\n{}endstream", p3.len(), p3));

    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{}\nendobj\n", i + 1, o));
    }
    let xref_at = out.len();
    out.push_str(&format!("xref\n0 {}\n", objs.len() + 1));
    out.push_str("0000000000 65535 f \n");
    for off in &offsets {
        out.push_str(&format!("{off:010} 00000 n \n"));
    }
    out.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        objs.len() + 1,
        xref_at
    ));

    // PDF 的内容本身是确定性的（没有时间戳参与），但**无条件重写**会让
    // mtime 每次都变 ⇒ `ocr::cache::doc_key` 的缓存键失效、每次进书架都重算
    // sha1。走 `write_if_changed` 之后，内容没变就一个字节都不碰。
    write_if_changed(path, out.as_bytes()).map_err(|e| format!("写入 PDF 失败: {e}"))
}

fn pdf_content_stream(lines: &[String]) -> String {
    let mut s = String::from("BT\n/F1 10 Tf\n13 TL\n40 800 Td\n");
    for l in lines {
        s.push_str(&format!("({}) Tj\nT*\n", pdf_escape(l)));
    }
    s.push_str("ET\n");
    s
}

fn pdf_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)")
}

/// PDF 正文：ASCII、不重复、分两页。
pub(crate) fn pdf_lines() -> Vec<String> {
    let paras = [
        "Fidelity rendering keeps the document the user uploaded, not a re-typeset copy.",
        "The problem it solves is location, not beauty. People remember where a sentence sat on the page.",
        "So the reader never invents layout: fonts, sizes, spacing and pagination all come from the file.",
        "A transparent layer sits on top of the page and turns a drag of the mouse into a position in the text.",
        "That position is recovered from the plain text of the original, which is why parsing must be exact.",
        "Rendering and parsing are deliberately two separate implementations so that they cannot share a bug.",
        "The acceptance rule is a fragment hit rate: one hundred evenly spaced ten character samples.",
        "The comparison is one directional. Extra page numbers are fine; a missing sentence is not.",
        "Tables and images are counted as well, and the counts may never fall below the original.",
        "An empty file must render an empty state without errors and without any non zero number.",
        "Formulas need a separate typesetting engine and belong to a later batch of work.",
        "All of these constraints point at one goal: the screen should look like the user's own file.",
        "A sample that is too short cannot fill one hundred evenly spaced fragments, so the threshold quietly stops meaning anything.",
        "Wording must not repeat either. If a sentence appears twice, losing one copy still leaves a hit, and green turns into an illusion.",
        "Every format finally meets the same entry point, which dispatches to the right renderer so that adding a format touches a single file.",
    ];
    let mut lines = Vec::new();
    for p in paras {
        // 逐段折行，让每页的行数足够多、总字符量足够抽满 100 段
        let words: Vec<&str> = p.split(' ').collect();
        let mut cur = String::new();
        for w in words {
            if cur.len() + w.len() + 1 > 72 {
                lines.push(std::mem::take(&mut cur));
            }
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(w);
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        lines.push(String::new());
    }
    lines
}

// ─────────────────────────────────────────────────────────────
// 前端读取命令
// ─────────────────────────────────────────────────────────────

/// 样例文档清单（幂等生成后返回）。
///
/// 阅读页与自检都从这里取路径 —— 保证"人工截图看到的"与"自检断言的"
/// 是**同一批文件**，否则截图绿、自检红（或反过来）都没法解释。
#[tauri::command]
pub fn study_sample_docs() -> Result<Vec<SampleDoc>, String> {
    write_fixtures()
}

/// 批 S4-7c：把「落盘的图片副本」读成 `data:` URL，供阅读页把内嵌图**真正画出来**。
///
/// ── 为什么必须有它（这不是"锦上添花"，是「原文即界面」的最后一块）────────
/// md 里写的是 `![alt](样例-扫描图片.png)` —— 那是**文档里的相对路径**；
/// html 里的 `<img src>` 同理。webview 以应用自身为 base，取不到这个相对路径
/// ⇒ 用户看到的是一张**坏图**：原文里明明有图，阅读页却画不出来。
/// 而"原文即界面"的核心承诺就是"渲染原文，而不是重排原文" —— 连图都不显示，承诺是空的。
///
/// 修复材料在 S4-7 就备齐了：`images::materialize()` 已把图片字节按内容寻址落到
/// `study_root()/media/` 下，卡片与锚点上都带着那条绝对路径（`imagePath`）。
/// 这里只差"把字节读回来变成 data URL"这一步。
///
/// ── 为什么不用 `asset://` 协议或 `convertFileSrc` ────────────────────────
/// 那要放开 CSP（`img-src` 目前是 `'self' data:`）。**CSP 是安全边界，不许为了
/// 一个功能擅自放宽**（《交付包》§5.3）。`data:` 已在白名单里 ⇒ 走它，零 CSP 改动。
///
/// ⚠ **路径必须被限制在 media 目录内**：这个入参最终来自卡片 frontmatter / 锚点，
///   不加限制就是一个"任意文件读取"口子。用 `canonicalize()` 之后比**路径前缀**
///   （不是字符串 `starts_with` —— 后者会被 `..` 与符号链接绕过）。
/// 媒体路径守卫的**唯一实现**（纯函数，可直接验）。
///
/// 为什么单独抽出来：这是本模块唯一一个"入参最终来自数据（卡片 frontmatter / 锚点属性）"
/// 的读文件命令 —— 守卫写错就是**任意文件读取**。抽成纯函数后，它的分量边界
/// （`..` / 同前缀兄弟目录 / 目录自身）可以在**不碰环境变量、不建目录**的前提下被穷举。
///
/// ⚠ 用 `Path::starts_with`（按**路径分量**比较）而不是 `str::starts_with`：
///   后者会被 `…/media-evil/x.png` 这类"字符串前缀相同"的路径绕过。
/// ⚠ `real == media`（指向目录本身）不算合法 —— 它本来就不是一张图。
pub fn is_under_media(real: &std::path::Path, media: &std::path::Path) -> bool {
    real != media && real.starts_with(media)
}

/// 按**魔数**判图片 mime；认不出返回 `None`。
///
/// 为什么不信扩展名：`src` 里写的 `.png` 完全可能装着 JPEG。data URL 的 mime
/// 错了，有些浏览器会**直接不解码**（图是空的，且控制台只有一行 warning）。
/// 与 `images::guess_ext` 是同一套判断，只是那一侧要的是扩展名、这一侧要的是 mime。
fn image_mime_by_magic(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.starts_with(&[0x42, 0x4d]) {
        Some("image/bmp")
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

#[tauri::command]
pub fn study_media_data_url(path: String) -> Result<String, String> {
    use base64::Engine as _;
    let real = std::path::Path::new(&path)
        .canonicalize()
        .map_err(|e| format!("读不到媒体文件: {e}"))?;
    let base = images::media_dir()
        .canonicalize()
        .map_err(|e| format!("media 目录不存在: {e}"))?;
    if !is_under_media(&real, &base) {
        return Err(format!("媒体路径越界（不在 media 目录内）: {}", real.display()));
    }
    let bytes = std::fs::read(&real).map_err(|e| format!("读取媒体失败: {e}"))?;
    if bytes.is_empty() {
        return Err("媒体文件是空的".into());
    }
    let mime = image_mime_by_magic(&bytes).unwrap_or("application/octet-stream");
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    ))
}

/// 单张**用户插入**的图片大小上限（24 MiB，按 base64 解码后的字节算）。
///
/// 为什么比 `DOC_IMAGE_MAX_BYTES`（8 MiB）宽松：那个是"正文里引用的图"，
/// 一次渲染要读几十张，总开销是乘出来的；这个是用户**主动插一张**，
/// 一张 4000×3000 的手机照片解码后就 8~12 MiB，按 8 MiB 限会显得莫名其妙
/// 地拒绝一张正常照片。而它只落一次盘、只读一次，24 MiB 不会拖垮谁。
const INSERT_IMAGE_MAX_BYTES: usize = 24 * 1024 * 1024;

/// 把**前端选的一张图**落进 `study_root()/media/`，返回磁盘绝对路径。
///
/// ── 为什么要有这条命令（`study_media_data_url` 不够用的地方）──────────────
/// 已有的那条只负责**读**（媒体文件 → data URL）。而"插入图片"的第一步是
/// **写**：用户在 `<input type="file">` 里选了一张图，拿到的只是 webview 里的
/// 一个 `File` 对象，磁盘上从来没有过这个文件（Tauri 里 `File.path` 也拿不到
/// 真实路径，前端没有 `plugin-fs`）。所以必须把字节交给后端落盘。
///
/// ── 为什么传 base64 而不是字节数组 ────────────────────────────────────
/// Tauri v2 的 IPC 对 `Vec<u8>` 会走 JSON 数字数组（每字节一个 token），
/// 一张 2 MiB 的图会膨胀成 ~8 MiB 的 JSON 文本再解析一遍。`ipc.ts` 里
/// `studyDocImport` 早就因此选了 base64，这里沿用同一条口径。
///
/// ── 为什么直接复用 `materialize_bytes` ────────────────────────────────
/// 它已经做了三件我们正需要的事：按**魔数**判扩展名（不信文件名）、
/// 按 sha1 内容寻址（同一张图不会存两份）、目录不存在就建。
/// 重写一遍只会多出一份会漂移的拷贝。
#[tauri::command]
pub fn study_media_save_image(data_b64: String) -> Result<String, String> {
    use base64::Engine as _;
    let raw = data_b64.trim();
    if raw.is_empty() {
        return Err("图片内容是空的".into());
    }
    // 前端送来的可能是完整的 `data:image/png;base64,xxxx`，也可能只是裸 base64。
    // 两种都收（`FileReader.readAsDataURL` 给的是前者，手写测试脚本常给后者）。
    let bare = match raw.find(";base64,") {
        Some(i) => &raw[i + ";base64,".len()..],
        None => raw,
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(bare)
        .map_err(|e| format!("图片不是合法的 base64: {e}"))?;
    if bytes.is_empty() {
        return Err("图片解码后是空的".into());
    }
    if bytes.len() > INSERT_IMAGE_MAX_BYTES {
        return Err(format!(
            "图片太大了（{} MB，上限 {} MB）",
            bytes.len() / (1024 * 1024),
            INSERT_IMAGE_MAX_BYTES / (1024 * 1024)
        ));
    }
    // 只收图片：`materialize_bytes` 对认不出的魔数会退回 `png` 扩展名，
    // 那会让一个 PDF/可执行文件顶着 `.png` 落进媒体目录。
    if image_mime_by_magic(&bytes).is_none() {
        return Err("这不是一张能识别的图片（只支持 PNG / JPEG / GIF / BMP / WebP）".into());
    }
    images::materialize_bytes(&bytes, "").ok_or_else(|| "图片落盘失败（看磁盘权限/空间）".to_string())
}

/// 单张正文图的大小上限（8 MiB）。
///
/// 为什么要有上限：这条命令会被**正文里每一个 `<img>`** 调用一次，返回的是
/// base64（体积 ×1.37）。一份塞了 20 张 20MB 扫描图的 md，光这一步就是 500MB
/// 字符串进 webview —— 那不是"慢"，是直接卡死。
/// 超过上限时返回 `Err`，前端**保持图片不显示**（本来也显示不出来），
/// 但正文文字照常可读 —— 一张图不该拖垮整篇文章。
const DOC_IMAGE_MAX_BYTES: u64 = 8 * 1024 * 1024;

/// 读文档**同目录**资源（正文图片 / 网页引用的本地 `.css`）时共用的落盘校验。
///
/// 为什么抽成一条：下文的 `study_doc_image_data_url` 与 `study_doc_asset_text`
/// 守卫**必须完全一致** —— 这类命令的漏洞从来不是"路径没校验"，而是
/// "两条命令里有一条校验写漏了一句"。两份拷贝迟早会漂移，所以只留一份。
///
/// 返回的是 `canonicalize()` 之后的**真实路径**（符号链接已被解析），调用方
/// 拿到它之后只管读字节，不用再验一遍越界。
fn resolve_doc_relative_path(doc_path: &str, rel_src: &str) -> Result<PathBuf, String> {
    let src = rel_src.trim();
    if src.is_empty() {
        return Err("图片地址是空的".into());
    }
    // ② 先按 url 的部分去掉 query/fragment，再解码
    let no_frag = src.split(['?', '#']).next().unwrap_or("");
    let decoded = percent_decode(no_frag).ok_or_else(|| "图片地址不是合法的百分号编码".to_string())?;
    let decoded = decoded.trim();
    if decoded.is_empty() {
        return Err("图片地址是空的".into());
    }
    let p = std::path::Path::new(decoded);
    // ⚠ Windows 上 `is_absolute()` **只认"有盘符且有反斜杠"**：
    //   `C:\x.png` 是绝对，`/etc/passwd` 却**不是**（它有根、没盘符）。
    //   而 `Path::join` 遇到"有根"的路径会**整个替换**掉基准目录
    //   ⇒ `fixtures_dir().join("/etc/passwd")` 变成当前盘根下的 `/etc/passwd`。
    //   所以必须把 `has_root()` 也一起拦（单测 `doc_image_rejects_absolute_and_drive_paths` 钉这条）。
    if p.is_absolute() || p.has_root() {
        return Err(format!("图片地址不许是绝对路径: {decoded}"));
    }
    // Windows 下 `C:/x.png` 在 Rust 里 is_absolute() 为 true，但 `C:x.png`
    // （盘符相对路径）不是 —— 它同样会跳出文档目录，单独挡一道。
    if decoded.len() >= 2 && decoded.as_bytes()[1] == b':' {
        return Err(format!("图片地址不许带盘符: {decoded}"));
    }

    // ① 文档所在目录必须在白名单内
    let doc = std::path::Path::new(doc_path);
    let doc_dir = doc
        .parent()
        .ok_or_else(|| format!("文档路径没有上级目录: {doc_path}"))?;
    let doc_dir_real = doc_dir
        .canonicalize()
        .map_err(|e| format!("文档所在目录读不到: {e}"))?;
    let allowed = [fixtures_dir(), user_docs_dir()];
    let doc_dir_ok = allowed.iter().any(|d| {
        d.canonicalize()
            .map(|real| real == doc_dir_real)
            .unwrap_or(false)
    });
    if !doc_dir_ok {
        return Err(format!(
            "不支持从这个位置读取正文图片: {}",
            doc_dir_real.display()
        ));
    }

    // ② 拼起来再 canonicalize，然后验它没跑出文档目录
    let target = doc_dir_real.join(decoded);
    let real = target
        .canonicalize()
        .map_err(|e| format!("正文图片读不到（{}）: {e}", target.display()))?;
    if !(real != doc_dir_real && real.starts_with(&doc_dir_real)) {
        return Err(format!("图片路径越界（不在文档目录内）: {}", real.display()));
    }
    Ok(real)
}

/// 把 md / html 正文里的**相对路径图片**读成 data URL（2026-11-13 · 方案A 配套）。
///
/// ── 它解决的是"必然裂图"这个已登记的遗留项 ─────────────────────────────
/// md 正文里的 `![说明](图片.png)` 渲染成 `<img src="图片.png">`。那个相对路径
/// 是**文档作者写的那一刻成立的**，而在 webview 里，相对路径的基准是应用自己的
/// 页面地址（`tauri://localhost/`），不是文档所在目录 ⇒ 取不到，必然裂图。
/// `render/flow.ts` 的注释里把这件事记成了"已知遗留"。
///
/// ── 为什么不让前端自己拼 ─────────────────────────────────────────────────
/// 前端拿不到"读任意磁盘文件"的能力（也不该拿到）。文件字节只有后端能读。
/// 而现成的 `study_media_data_url` 只认 `study_root()/media/` 内的路径 ——
/// 正文图片在**文档旁边**，不在 media 里 ⇒ 那条命令用不了，必须新开一条。
///
/// ── 安全边界（三条，缺一条就是任意文件读取）─────────────────────────────
/// ① `doc_path` 的父目录必须**正好是**内置样例目录或用户导入目录。
///    这两个目录是所有文档的唯一来源（`study_doc_import(_path)` 都拷到后者）。
/// ② `rel_src` **不接受绝对路径**、不接受盘符 —— 只允许文档目录内的相对路径，
///    且 `canonicalize()` 之后必须仍在该目录内（这样 `../` 与符号链接都被挡住）。
/// ③ 只回**真图片**（魔数可辨）+ 单张 ≤ 8 MiB。
///
/// ⚠ `rel_src` 到这儿已经是**百分号编码过**的了：markdown-it 会把中文文件名
///   编成 `%E6%A0%B7%E4%BE%8B.png`（实测）。所以必须先解码再拼路径 ——
///   不解码就会去找一个字面名叫 `%E6%A0%B7...` 的文件，永远找不到。
///
/// ⚠ 失败一律返回 `Err`，**不返回空串**：前端据此"这张图就不显示了"，
///   而不是把 `<img src="">` 留在页面上（空 src 在某些浏览器里会去请求页面本身）。
#[tauri::command(async)]
pub fn study_doc_image_data_url(doc_path: String, rel_src: String) -> Result<String, String> {
    use base64::Engine as _;
    // 路径守卫全部收在 `resolve_doc_relative_path` 里（与 `study_doc_asset_text` 共用）。
    let real = resolve_doc_relative_path(&doc_path, &rel_src)?;
    let meta = std::fs::metadata(&real).map_err(|e| format!("读不到图片信息: {e}"))?;
    if !meta.is_file() {
        return Err(format!("不是一个文件: {}", real.display()));
    }
    if meta.len() > DOC_IMAGE_MAX_BYTES {
        return Err(format!(
            "图片太大（{} MB，上限 {} MB）：{}",
            meta.len() / 1024 / 1024,
            DOC_IMAGE_MAX_BYTES / 1024 / 1024,
            real.display()
        ));
    }
    let bytes = std::fs::read(&real).map_err(|e| format!("读取图片失败: {e}"))?;
    if bytes.is_empty() {
        return Err("图片文件是空的".into());
    }
    // ③ 只回真图片
    let mime = image_mime_by_magic(&bytes).ok_or_else(|| {
        format!(
            "这个文件不是能显示的图片（认不出格式）: {}",
            real.display()
        )
    })?;
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    ))
}

/// 网页同目录的本地 `.css` 文本上限（4 MiB）。
///
/// 为什么要有：`<link rel=stylesheet href="style.css">` 指向的是**文档旁边**的文件。
/// iframe 里那个相对路径同样取不到（基准是应用页面地址），必须由后端读出来内联。
/// CSS 是纯文本，正常几 KB；给 4 MiB 是"有人把整个框架的样式表塞在文档旁边"的余量。
const DOC_ASSET_TEXT_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// 读文档**同目录**的本地文本资源（当前只有网页引用的 `.css`）—— 2026-11-13 · html 原生渲染配套。
///
/// ── 它解决的是什么 ──────────────────────────────────────────────────────
/// 导入的 `.html` 常常长这样：
/// ```html
/// <link rel="stylesheet" href="style.css">
/// ```
/// 用 iframe 装整页（甲方案）之后，`style.css` 这个相对路径的基准仍是
/// **应用自己的页面地址**，不是文档目录 ⇒ 样式表加载失败 ⇒ 网页看着还是"没装修"。
/// 所以要把 css 的**字节读成文本**，前端再以 `<style>` 内联进画框。
///
/// ── 安全边界 ────────────────────────────────────────────────────────────
/// 路径校验**完全复用** `resolve_doc_relative_path`（与正文取图逐字同一套守卫：
/// 文档目录必须在样例目录/导入目录内、不许绝对路径/盘符、canonicalize 后不许越界）。
/// 额外两条：① 大小 ≤ 4 MiB；② 读出来必须是**合法文本**（编码判定复用
/// `parse::read_text_file`，它在严格 UTF-8 / GB18030 都判负时才会 lossy 兜底）。
///
/// ⚠ 失败一律 `Err`，不返回空串：前端据此"这条样式表跳过"，
///   而不是往画框里塞一个空的 `<style></style>`。
#[tauri::command(async)]
pub fn study_doc_asset_text(doc_path: String, rel_src: String) -> Result<String, String> {
    let real = resolve_doc_relative_path(&doc_path, &rel_src)?;
    let meta = std::fs::metadata(&real).map_err(|e| format!("读不到样式表信息: {e}"))?;
    if !meta.is_file() {
        return Err(format!("不是一个文件: {}", real.display()));
    }
    if meta.len() > DOC_ASSET_TEXT_MAX_BYTES {
        return Err(format!(
            "样式表太大（{} MB，上限 {} MB）：{}",
            meta.len() / 1024 / 1024,
            DOC_ASSET_TEXT_MAX_BYTES / 1024 / 1024,
            real.display()
        ));
    }
    // 编码判定不许在这里另写一套：GBK 的 .css 在国内不罕见，
    // 抄错一次就是"像中文但内容全错"（parse.rs 里记着那次教训）。
    let text = parse::read_text_file(&real)?;
    if text.trim().is_empty() {
        return Err(format!("样式表是空的: {}", real.display()));
    }
    Ok(text)
}

/// 百分号解码（`%E6%A0%B7` → `样`）。
///
/// 为什么不用现成 crate：只为一个 `%XX` 引入一个依赖，比这 20 行代价大；
/// 而且这里的语义要**窄** —— 遇到不合法的 `%zz` 直接返回 `None`（调用方据此
/// 拒绝这张图），而不是像 url 库那样原样留着（那会去找一个带百分号的文件名）。
///
/// ⚠ `+` **不当空格**：那是 `application/x-www-form-urlencoded` 的规矩，
///   URL 路径里 `+` 就是加号本身。按 form 的规矩解，`a+b.png` 会被解成 `a b.png`。
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if i + 2 >= b.len() {
                return None;
            }
            let hi = (b[i + 1] as char).to_digit(16)?;
            let lo = (b[i + 2] as char).to_digit(16)?;
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// 读取文档原始字节。返回 `Response`（Raw）而不是 `Vec<u8>`：
/// 后者会被序列化成 JSON 数字数组，一个 5MB 的 PDF 就是 500 万个数字。
/// Raw 走 ArrayBuffer，前端 pdf.js / docx-preview 正好要的就是这个。
// ══ 2026-10-22（开卷卡顿整改批 1）· 为什么本组命令必须是 `async` ══════════════
// Tauri v2 的 `#[tauri::command]`（**不带 async**）在**收到 IPC 的那条线程上就地跑完**
// （宏源码 `tauri-macros-2.6.3/src/command/wrapper.rs:264`：`Blocking => "sync"`，
//  走 `body_blocking` ⇒ `resolver.respond(...)` 同步回包）。而那条线程同时负责
// **派发前端每一次 invoke 的响应与事件回调** ⇒ 一个重命令跑多久，整个应用的
// “点了要有反应”就中断多久。表现就是 master 报的「整个应用都开始卡顿」。
//
// 加上 `(async)` 之后宏走 `sync_threadpool`（`body_async` → `respond_async_serialized`
// → `async_runtime::spawn`）⇒ 同一段同步代码被丢到 tokio 工作线程，函数体一个字不用改。
//
// 本组命令为什么算“重”（都实测过，见各处注释与 `kmp-20261022.log`）：
//   · `study_doc_bytes`      读整本 75 MB；
//   · `study_doc_meta`       `lopdf::Document::load` 全量解析（真书 153–203 ms，每次开书都跑）；
//   · `study_doc_is_scan`    `pdf_extract` 整本抽文字（699 页 ≈1 s，且只记忆“空”这一侧）；
//   · `study_page_bitmap_put` 解码整页 PNG + 缩放 + JPEG 重编码（≈49 ms/页）；
//   · `study_page_bitmap`    读一页 JPEG + base64（≈337 KB/页）；
//   · `study_page_bitmaps` / `study_docs_list` / `study_doc_pages_cached` 逐个文档重算 `doc_key`（要读前 1 MiB 再 sha1）；
//   · `study_doc_import(_path)` 拷贝/写入 75 MB。
//
// ⚠ 刻意**不全量**改成 async：命令清单守卫（`the_command_list_matches_the_source`）
//   只认名字、不认识属性，所以“哪些是 async”没有编译期约束 —— 这份名单靠人守，
//   新增重命令时**必须**照这一段的判据补 `(async)`。
// ⚠ 反例（别抄）：`async` 不会自动并行化 CPU 密集活，它只是**不占 IPC 线程**；
//   真正的重活（光栅化）已移到前端 Web Worker，见 `src/app/study/bitmap-job.ts`。
#[tauri::command(async)]
pub fn study_doc_bytes(path: String) -> Result<tauri::ipc::Response, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("读取文档失败: {e}"))?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// 打开一份 PDF **所需的一切**，全部来自清单 + 目录列举。
///
/// ── 为什么需要这条命令（批 3 · 打开就是成品）────────────────────────────
/// 改建之前，打开链上要做三件重活，全都是「本来只需要一个数字」：
///   ① `study_doc_meta`  → `lopdf::Document::load` 整本解析（真书 153–203 ms，**每次开书**）；
///   ② `study_doc_is_scan` → `pdf_extract` 整本抽文字（699 页 ≈1 s，且只记忆"空"这一侧，
///      有文字层的书每次打开都白跑）；
///   ③ `studyDocBytes` 读整本 75 MB（只有原生文字层分支需要，为建文字层）。
/// 这三件事的结论（页数 / 是否扫描件 / 首页比例）**一生只需要算一次**，做完就该冻在盘上。
/// 加工时（`study_job_start`）已经把它们写进清单 ⇒ 打开路径读一个几十字节的 json 即可。
///
/// ⚠ 清单缺席时 `pages=0`、`scanned=None`、`prepComplete=false` —— 调用方据此
///   回落到旧路径（`study_doc_meta` + `study_doc_is_scan`）。**不许**把"不知道"当"没有"。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocPrepInfo {
    /// 文档格式（`pdf` / `docx` / …）。扩名判出来的，很便宜。
    pub format: String,
    /// 文件字节数（`std::fs::metadata`，缓存命中，不读内容）。
    pub bytes: u64,
    /// 总页数；0 = 清单里没有（从没起过加工任务）。
    pub pages: u32,
    /// 是否扫描件；`None` = 没判过。**`None` 与 `Some(false)` 是两件事**。
    pub scanned: Option<bool>,
    /// 首页高宽比（高 ÷ 宽）；0 = 未知。
    pub aspect: f64,
    /// 盘上已缓存多少页。
    pub pages_cached: u32,
    /// 整本加工做完了没有（跨进程有效的闸门依据）。
    pub prep_complete: bool,
    /// 首次上架时间（unix 毫秒，`0` = 书架还没记过这本书）。书架「按导入时间排序」用。
    pub created_at: u64,
    /// 读到过**最远**的那一页（1 基，`0` = 没读过）。进度条画的就是它。
    ///
    /// 与 `last_read_page` 是两个问题：读了 300 页、翻回第 5 页退出，进度条不该退回，
    /// 但下次应该从第 5 页接着看。
    pub read_pages: u32,
    /// 阅读百分比（0~100 的整数，后端算好给前端；total 为 0 时一律给 0）。
    pub read_percent: u32,
    /// 最后阅读时间（unix 毫秒，`0` = 从未读过）。书架「按最后阅读时间排序」用。
    pub last_read_at: u64,
    /// **最后停在哪一页**（1 基，`0` = 没读过）。下次打开跳这里。
    pub last_read_page: u32,
}

/// 读"打开这份文档需要知道什么"。**纯清单读取，不解析文档**。
#[tauri::command(async)]
pub fn study_doc_prep(path: String) -> Result<DocPrepInfo, String> {
    let p = Path::new(&path);
    if !p.is_file() {
        return Err(format!("文档不存在：{path}"));
    }
    let m = pages_cache::read_manifest(p);
    // 书架台账：一次读盘，下面 5 个字段都从这一条取（避免每格各读一次 json）
    let shelf_data = shelf::load();
    let se = shelf_data.entries.get(&shelf::key_of(p));
    let read_pages = se.map(|e| e.read_pages).unwrap_or(0);
    Ok(DocPrepInfo {
        format: parse::detect_format(p).as_str().to_string(),
        bytes: std::fs::metadata(p).map(|x| x.len()).unwrap_or(0),
        pages: m.as_ref().map(|x| x.pages).unwrap_or(0),
        scanned: m.as_ref().and_then(|x| x.scanned),
        aspect: m.as_ref().map(|x| x.aspect).unwrap_or(0.0),
        pages_cached: pages_cache::pages(p),
        prep_complete: m.as_ref().map(|x| x.complete).unwrap_or(false),
        // ── 书架（2026-11-11）：阅读页顶栏「读到第几页」也走同一份台账 ──
        // ⚠ 台账里是 `i64`（serde 的毫秒），这里统一成 `u64`：负值不存在，
        //   而 `as u64` 只会在脏数据（手改 JSON 写了个负数）时变成极大值，
        //   后果只是排序靠前，不会 panic。
        created_at: se.map(|e| e.created_at.max(0) as u64).unwrap_or(0),
        read_pages,
        read_percent: percent_of(read_pages, m.as_ref().map(|x| x.pages).unwrap_or(0)),
        last_read_at: se.map(|e| e.last_read_at.max(0) as u64).unwrap_or(0),
        last_read_page: se.map(|e| e.last_read_page).unwrap_or(0),
    })
}

/// 文档元数据（判据2/3 的比对基准）
#[tauri::command(async)]
pub fn study_doc_meta(path: String) -> Result<parse::DocMeta, String> {
    // ⚠ 这一段是阅读页打开链的**第一跳**，而它对 PDF 走的是 `lopdf::Document::load`
    //   —— 整个 71 MB 文件都要被解析一遍。P2 之前**没人量过它**，于是
    //   "打开慢"一直被归因到渲染上（渲染确实是 70 s，但这一跳可能也不小）。
    //   量出来才谈得上优化 ⇒ 先把耗时**显式化**。
    let t0 = std::time::Instant::now();
    let meta = parse::extract_meta(Path::new(&path))?;
    crate::log(&format!(
        "[study][meta] extract_meta 耗时 {} ms（{path}）",
        t0.elapsed().as_millis()
    ));
    Ok(meta)
}


// ─────────────────────────────────────────────────────────────
// 自检（KMP_STUDY_SELFTEST=1）
// ─────────────────────────────────────────────────────────────

static STUDY_SELFTEST_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static STUDY_UI_RESULT: std::sync::OnceLock<std::sync::Mutex<serde_json::Value>> =
    std::sync::OnceLock::new();

fn result_slot() -> &'static std::sync::Mutex<serde_json::Value> {
    STUDY_UI_RESULT.get_or_init(|| std::sync::Mutex::new(serde_json::Value::Null))
}

/// 前端可经 invoke 轮询到 true 而驱动学习区自检（规避事件桥不投递）。
#[tauri::command]
pub fn study_selftest_active() -> Result<bool, String> {
    Ok(STUDY_SELFTEST_ACTIVE.load(std::sync::atomic::Ordering::SeqCst))
}

/// 前端渲染完成后回填（每份文档一条）。
#[tauri::command]
pub fn study_ui_selftest_result(payload: serde_json::Value) -> Result<(), String> {
    if let Ok(mut g) = result_slot().lock() {
        *g = payload;
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────
// 批7 · 阅读页的数据出口（单元清单 / 文档清单 / 导入）
// ─────────────────────────────────────────────────────────────


// ─────────────────────────────────────────────────────────────
// 批 J1 · 「制作智能学习文档」的任务（状态在后端，页面随时可读）
// ─────────────────────────────────────────────────────────────
//
// ── 为什么这组命令必须在后端 ────────────────────────────────────────────
// 需求：「加工在应用运行期间一直进行，即使用户使用其他功能或切换后台」，
// 且「进度显示在学习区上传的文档卡片区域」——
// 也就是说，**任务活着的时候，用户可能已经不在阅读页、甚至不在学习区**。
// 状态若存前端组件里，组件一卸载就没了 ⇒ 必须存后端，任何页面读同一份。

/// 启动一次制作任务。已存在运行中的同文档任务 ⇒ **报错**（不静默替换）。
// ⚠ 2026-10-22（批 1）：这里体内容错一次 `parse::extract_meta`（= 全量 lopdf 解析，
//   真书 153–203 ms）只为把 `to` 收敛到真实页数 ⇒ 同属重命令，必须 `async`。
#[tauri::command(async)]
pub fn study_job_start(
    doc_id: String,
    degree: String,
    from: u32,
    to: u32,
) -> Result<job::JobState, String> {
    let d = job::Degree::parse(&degree);
    // 页码范围兜底：499 页的书传 from=1,to=9999 时收敛到真实页数
    let total_pages = parse::extract_meta(Path::new(&doc_id))
        .ok()
        .and_then(|m| m.pages)
        .filter(|p| *p > 0);
    let to = match total_pages {
        Some(p) => to.min(p),
        None => to,
    };
    // 批 1b：三分量（文字 / 公式 / 图）随锚点链一并删除 ⇒ 只剩「文字（页数）」一个分量。
    let st = job::start(&doc_id, d, from, to)?;
    // 批 2：把总页数记进清单 —— 打开路径要它，而且**不能靠数 jpg 推**
    // （「699 页做了 300 页」和「300 页做完了」在文件系统里长得一样）。
    // 失败只记日志：清单写不进去的后果是下次仍显示"加工中"，不该让任务起不来。
    if let Some(p) = total_pages {
        if let Err(e) = pages_cache::set_total_pages(Path::new(&doc_id), p) {
            crate::log(&format!("[study][job] 总页数写清单失败（{e}）"));
        }
    }
    // 批 2：扫描件属性与首页比例也在**这里**判一次（后台线程、一生一次）。
    // ⚠ 这是打开路径能省掉"整本 pdf_extract ≈1 s"的前提：
    //   `native_is_empty` 只记忆"空"这一侧，有文字层的书以前每次打开都白跑一遍。
    if let Ok(empty) = parse::native_is_empty(Path::new(&doc_id)) {
        if let Err(e) = pages_cache::set_scanned(Path::new(&doc_id), Some(empty)) {
            crate::log(&format!("[study][job] 扫描件标记写清单失败（{e}）"));
        }
    }
    crate::log(&format!(
        "[study][job] 启动 文档={} 档位={} 页={}-{}（文字 {}）",
        doc_id,
        d.as_str(),
        from,
        to,
        st.text_total
    ));
    Ok(st)
}

/// 读任务状态（卡片轮询它显示总进度；`None` = 该文档没做过/没在跑）。
#[tauri::command]
pub fn study_job_status(doc_id: String) -> Result<Option<job::JobState>, String> {
    Ok(job::get(&doc_id))
}

/// 进度上报（批 1b：只剩「文字（页数）」一个分量）。
#[tauri::command]
pub fn study_job_update(doc_id: String, text_done: u32) -> Result<Option<job::JobState>, String> {
    job::update(&doc_id, text_done)
}

/// 收尾：`cancelled=true` 记"用户取消"，`error` 非空记"失败"。
///
/// ⚠ 三个终态必须分开记：都收成"结束"的话，"为什么这文档只做了一半"就查不出来了。
#[tauri::command]
pub fn study_job_finish(
    doc_id: String,
    cancelled: bool,
    error: Option<String>,
) -> Result<Option<job::JobState>, String> {
    let st = job::finish(&doc_id, cancelled, error)?;
    if let Some(j) = &st {
        // 批 2：清单里的"整本做完"标记只在**正常完成 且 盘上真的齐了**时置 true。
        // ⚠ 取消/失败一律写 false —— 否则用户取消到一半，下次打开会被放进一本缺页的书
        //   （master 的裁决是「加工未完成不许打开」，这条标记就是那个闸门的存续依据）。
        // ⚠ 也不能只看 phase：任务"跑完"了但有几页解码失败照样是 Done（进度照样走满），
        //   所以必须拿**盘上的张数**和区间长度对一遍 —— 目录列举是廉价的。
        let want = j.to.saturating_sub(j.from) + 1;
        let have = pages_cache::pages(Path::new(&doc_id));
        let done = matches!(j.phase, job::JobPhase::Done) && want > 0 && have >= want;
        if let Err(e) = pages_cache::mark_complete(Path::new(&doc_id), done) {
            crate::log(&format!("[study][job] 完成标记写清单失败（{e}）"));
        }
        if matches!(j.phase, job::JobPhase::Done) && !done {
            crate::log(&format!(
                "[study][job] 任务已跑完但盘上只有 {have}/{want} 页 ⇒ 不标完成（缺页的书不许打开）"
            ));
        }
        // 第一页比例趁收尾记进清单（`aspect_of` 只读 JPEG 头，微秒级）。
        // 打开路径要用它建页盒骨架 —— 那时代替"逐页解码/解析整本"。
        if let Some(a) = pages_cache::aspect_of(Path::new(&doc_id), 1) {
            if let Err(e) = pages_cache::set_aspect(Path::new(&doc_id), a) {
                crate::log(&format!("[study][job] 首页比例写清单失败（{e}）"));
            }
        }
        // 完成时若文字分量还没接满，如实记 —— 这是"进度条消失前停在 87%"的唯一解释来源
        crate::log(&format!(
            "[study][job] 收尾 文档={} 阶段={:?} 文字 {}/{}",
            doc_id, j.phase, j.text_done, j.text_total
        ));
    }
    Ok(st)
}


/// 用户导入的学习区文档目录。
///
/// ── 为什么**必须**是稳定目录（开工指令 §五 附带硬要求）────────────────
/// 落 `%TEMP%` 的后果不是"多占点空间"，而是：系统清理临时目录后，卡片
/// frontmatter 里的 `doc_ref` 指向一份不存在的文件 ⇒ 溯源跳回永远打不开，
/// 而界面上只会显示"渲染失败"，查不出根因。
/// 因此与 vault 同源，落 `kmp_dirs::app_data_dir()`；自检隔离用
/// `KMP_STUDY_USER_DOCS` 覆盖（与 `KMP_STUDY_ROOT` 同一手法）。
pub fn user_docs_dir() -> PathBuf {
    match std::env::var_os("KMP_STUDY_USER_DOCS") {
        Some(v) => PathBuf::from(v),
        None => crate::kmp_dirs::app_data_dir().join("study-docs"),
    }
}

/// 学习区文档清单条目（阅读页/列表页共用）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyDocEntry {
    pub name: String,
    pub path: String,
    /// 这份文档的**标识**（sha1 十六进制串，40 位）。书架登记簿、回收站、手写批注、
    /// OCR 缓存全都按它索引 —— **不是**路径。
    ///
    /// ── 为什么清单里必须把这个键带给前端（2026-11-13 修 bug 时加的）──────
    /// 前端手里只有路径（阅读页地址是 `#/study/read?doc=<路径>`），而登记簿是按
    /// 这个键存的。书架视图判断「这本书在哪个分组」时拿路径去查按键存的表 ——
    /// 永远查不到 ⇒ 书永远显示在「未分组」，拖进分组也当没拖（这一条从书架 v4
    /// 起就是坏的）。后端列表这边一直是对的（`entry_of` 里 `shelf.entries.get(&key)`），
    /// 错的只是它没把这个键告诉前端。
    pub doc_key: String,
    pub format: String,
    pub bytes: u64,
    /// 内置样例（随应用生成，不是用户导入的）
    pub builtin: bool,
    /// 这份文档**已缓存**多少页页面位图（= "打开就能用"的页数）。
    ///
    /// ⚠ 重构步骤 2′ 起口径变了：原来是"已冻结多少页 **OCR**"（"制作"做到哪儿了）。
    /// D11 取消「制作」概念 ⇒ 位图改为**阅读时自动落盘**（`study_page_bitmap_put`）。
    /// 于是这个数换成正生正长的那个量（位图页数），字段名保持不变
    /// （线上形状由下面的 `study_doc_entry_wire_shape_is_pinned` 钉住，不许动）。
    pub pages_cached: u32,
    /// 这份文档**一共多少页**（0 = 还没起过加工任务，页数未知）。
    ///
    /// ── 批 2 为什么要它进清单 ──────────────────────────────────────────────
    /// 盘上的 jpg 张数推不出总页数：「699 页做了 300 页」与「300 页做完了」
    /// 在文件系统里长得一模一样 ⇒ 不看这里就只能靠打开 PDF 解析整本来判。
    /// 来源是 `pages_cache` 的清单文件（任务启动时写入），读它是**一次 json 读**。
    pub total_pages: u32,
    /// 整本加工**做完**了没有（清单文件里的结论，重启后仍然有效）。
    ///
    /// master 的裁决是「加工未完成不许打开」—— 那个闸门必须跨进程存活，
    /// 否则关一次应用再打开就能钻进一本半成品。**看不到清单时一律 `false`**。
    pub prep_complete: bool,
    /// 首次上架时间（unix 毫秒，`0` = 书架还没记过这本书）。书架「按导入时间排序」用。
    pub created_at: u64,
    /// 读到过**最远**的那一页（1 基，`0` = 没读过）。进度条画的就是它。
    ///
    /// 与 `last_read_page` 是两个问题：读了 300 页、翻回第 5 页退出，进度条不该退回，
    /// 但下次应该从第 5 页接着看。
    pub read_pages: u32,
    /// 阅读百分比（0~100 的整数，后端算好给前端；total 为 0 时一律给 0）。
    pub read_percent: u32,
    /// 最后阅读时间（unix 毫秒，`0` = 从未读过）。书架「按最后阅读时间排序」用。
    pub last_read_at: u64,
    /// **最后停在哪一页**（1 基，`0` = 没读过）。下次打开跳这里。
    pub last_read_page: u32,
    /// **自定义封面**那张图在 `media` 目录里的绝对路径，空串 = 没设过（2026-11-17）。
    ///
    /// 为什么不在这里直接给 data URL：清单是**每次刷新书架都全量重发**的，
    /// 28 本书各带一张 30KB 的 base64 就是 840KB 的字符串要在 IPC 里搬一遍，
    /// 而绝大多数书用的是「自动生成」。给出路径、让封面按需单独取（`studyMediaDataUrl`），
    /// 只给真正设过自定义封面的那几本付这份钱。
    ///
    /// ⚠ 路径只是**线索**：显示前必须经过 `study_media_data_url` 的
    ///   `is_under_media` 守卫（手改 json 指到 `C:\Windows\...` 会被挡下）。
    pub cover_file: String,
}


/// 这份文档**已缓存**多少页页面位图（只读目录，便宜）。
///
/// ⚠ 重构步骤 2′ 起口径从"已冻结 OCR 页数"换成"已缓存页面位图页数"（见
/// `StudyDocEntry::pages_cached` 的注释）：OCR 已删，位图改为阅读时自动落盘。
#[tauri::command(async)]
pub fn study_doc_pages_cached(doc_id: String) -> Result<u32, String> {
    Ok(pages_cache::pages(Path::new(&doc_id)))
}

/// 页面位图清单：**页码数组 + 一份代表性比例**。
///
/// ── 为什么不逐页给比例（2026-09-30 真机实测改的口径）────────────────────
/// 旧形状是 `Vec<{page, aspect}>`，**每页**调一次 `pages_cache::aspect_of`，
/// 而它 → `page_file` → `dir_for` → **`ocr::cache::doc_key`**
/// ⇒ 每页都重读一遍文档前 1 MiB 再 sha1。实测（699 页扫描书，已缓存 164 页）：
///   · `study_page_bitmaps` = **1640 ms（release）/ 5.1~6.9 s（debug）**，单页 **9.9 ms**；
///   · A/B 归因（同样 8 页位图、只换文档）：1 KiB 文档 0.6 ms/页 ｜ 74 MiB 全 ASCII 2.3 ｜
///     **74 MiB 随机二进制 12.1** ｜ 真书 9.9 ⇒ 成本不在位图身上、在**文档**身上。
/// ⇒ 699 页全量缓存后外推 **6.9 s（release）/ 19 s（debug）**，
///   而它在**每次打开文档的必经路径**上 ⇒ 收成「页码数组 + 只对**一页**算比例」。
///   目录列举本身是微秒级（`read_dir`）。
///
/// ── 为什么"一页的比例"够用（这条要能被证伪，所以写清机理）──────────────
/// ① 比例只用于**占位**：`render/lazy.ts::paintImage` 画完会用**真实像素**
///    重新锁定页盒宽高（`lazy.ts:303-310`）⇒ 估错了会自纠；
/// ② 扫描书的页几乎一定同尺寸（同一台扫描仪、同一次进纸）；
/// ③ 旧代码在"该页无位图"时**本来就用**同一个 `fallbackAspect` 兜底 —— 不是新行为；
/// ④ 位图落盘统一过 `STORE_MAX_SIDE` 缩边 ⇒ 尺度一致，不会一半按这个比例一半按那个。
/// 代价（要认）：页与页长宽比差异**很大**的文档，占位高度会在滚到时跳一下
/// —— 今天也会跳（未画页一律用 fallback），只是跳的幅度更大一点。
///
/// ⚠ 取哪一页：**最小已缓存页**（升序第一页）。不写死第 1 页，因为它不一定被缓存过。
///   空清单时 `aspect = 0.0` ⇒ 调用方必须回落默认比例，**不许当 0 用**。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageBitmapList {
    /// 已缓存的页码（升序）
    pub pages: Vec<u32>,
    /// 页码最小的那一页的 高 ÷ 宽；`0.0` = 没有缓存或读不出（调用方回落默认值）
    pub aspect: f64,
}

/// 这份文档**已有页面位图**的清单。
///
/// ── 阅读页为什么要它 ────────────────────────────────────────────────────
/// 页面位图是"打开就能用"的唯一来源（P1）。有了清单，阅读页就能做到：
///   · 这一页有位图 ⇒ **直接显示图片**（不打开 pdf.js、不读 71 MB 字节）；
///   · 没有 ⇒ 才回落到 pdf.js 按需渲染那一页。
/// 逐页问 N 次 IPC 会把"秒开"变成 N 次往返 ⇒ 一次给全清单。
#[tauri::command(async)]
pub fn study_page_bitmaps(doc_id: String) -> Result<PageBitmapList, String> {
    let path = Path::new(&doc_id);
    let pages = pages_cache::list(path);
    // 只对**一页**算比例。`aspect_of` 每次都要走 `doc_key`（读文档前 1 MiB）——
    // 逐页算就是旧口径那个 9.9 ms/页，见 `PageBitmapList` 的注释。
    let aspect = pages
        .first()
        .and_then(|p| pages_cache::aspect_of(path, *p))
        .unwrap_or(0.0);
    Ok(PageBitmapList { pages, aspect })
}

/// 落一页页面位图（裸 base64 整页 PNG）。返回本次真正写入的字节数（已存在时为 0）。
///
/// ── 为什么需要这条命令（重构步骤 2′）────────────────────────────────────
/// 页面位图此前是 `study_ocr_page` 的**副产物**（它本来就收到整页 PNG，顺手存一份）。
/// 步骤 2′ 删掉 OCR 之后，那条命令没了 ⇒ **位图断了供给 ⇒ 阅读页全白**。
/// 这条命令就是补位：只做"存一张显示用的位图"，与识别、与卡片、与锚点都无关。
///
/// ── 幂等与"已存在则跳过" ────────────────────────────────────────────────
/// 与 `pages_cache::save_page` **同一语义**（存在即跳过，返回 0）。
/// 调用方（阅读页）是 **fire-and-forget**：失败只记日志，绝不打断阅读。
#[tauri::command(async)]
pub fn study_page_bitmap_put(
    doc_id: String,
    page: u32,
    page_png_b64: String,
) -> Result<u32, String> {
    if page == 0 {
        return Err("页码从 1 开始".into());
    }
    let path = Path::new(&doc_id);
    // 已存在就直接跳过 —— 连 base64 都不必解（一页 PNG ≈3 MB，解一次是实打实的开销）。
    if pages_cache::has_page(path, page) {
        return Ok(0);
    }
    let raw = ocr::decode_b64(&page_png_b64)?;
    pages_cache::save_page(path, page, &raw)
}

/// 这份文档**需不需要**逐页文字识别（= 它**原生**没有文字层，是扫描件）。
///
/// ── 为什么它必须活着（重构步骤 2′ 从 `study_ocr_needed` 改名而来）────────
/// 它答的是 **PDF 的固有属性**（原生有没有文字层），与"要不要跑 OCR"其实无关：
/// 阅读页的**懒路径要靠它分支**——
///   · 扫描件：页盒宽度用可用宽、比例取位图、**不打开 pdf.js**（秒开的全部收益在这）；
///   · 原生文字层 PDF：页盒要 pdf.js 的原始尺寸，文字层也由 pdf.js 建。
/// 名字里带 `ocr` 是历史包袱（它当年是为门控 OCR 才加的），OCR 删掉之后
/// 再叫 `study_ocr_needed` 会让人以为还有一条 OCR 链 ⇒ 按"改名保语义"处理。
///
/// ⚠ 不要用"当前页面有没有字"当门控：那是**运行态**，渲染一页之后就不一样了。
/// 门控只能依赖固有属性。开销由 `parse::native_is_empty` 的记忆承担（一本书付一次）。
#[tauri::command(async)]
pub fn study_doc_is_scan(doc_id: String) -> Result<bool, String> {
    crate::study::parse::native_is_empty(Path::new(&doc_id))
}

/// 取一页页面位图，返回 `data:` URL。
///
/// ── 为什么是 data URL 而不是 `blob:` ────────────────────────────────────
/// CSP 的 `img-src` 是 `'self' data:` —— **没有 `blob:`**。`createObjectURL`
/// 会得到一个 blob: URL，`<img>` 直接被 CSP 拦掉，症状是"图永远是坏的"，
/// 而控制台之外什么都看不见（本项目最忌讳的静默失效）。
/// 放宽 CSP 也能解决，但既有取舍是**能不放宽就不放宽**。
/// 代价：base64 比原始字节大 1/3（一页 ≈253 KB ⇒ ≈337 KB），且只对**可见页**付一次。
#[tauri::command(async)]
pub fn study_page_bitmap(doc_id: String, page: u32) -> Result<String, String> {
    // ⚠ `.encode()` 是 **trait 方法**（`base64::Engine`），不在作用域里就是
    //   "no method named encode found" —— 与 `study_media_data_url` 同一处坑，
    //   那里也是在本函数内单独 `use`。放在模块顶层会污染整文件。
    use base64::Engine as _;
    if page == 0 {
        return Err("页码从 1 开始".into());
    }
    let bytes = pages_cache::read_page(Path::new(&doc_id), page)?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    ))
}

/// 封面小图的长边上限（2026-11-17 · master「取首页」）。
///
/// ── 为什么是 480 而不是直接给阅读页那张 1600 ────────────────────────────
/// 书架一屏并排 28 本书，卡片封面实际显示宽度只有 **约 150–200 px**（含 2× DPR
/// 也就 400）。1600 那张每页 ≈250 KB，28 本 = 7 MB base64（≈9.3 MB 字符串）
/// 一次性塞进 WebView ⇒ 打开书架先卡一下、内存也白占。
/// 480 长边在 2× DPR 下仍然够清晰，单本压到 **≈30 KB**（体积约为原来的 1/8）。
///
/// ⚠ 这是**只读派生图**，不落盘、不进 `pages_cache`：缓存键按页号命名，
///   往里塞一张"缩过的第 1 页"会让阅读页读到糊图（尺度契约由前端 Worker 说了算，
///   见 `pages_cache` 文件头）。宁可每次现算 —— 解码+缩放+编码实测 **≈18 ms**。
const COVER_MAX_SIDE: u32 = 480;
/// 封面小图的长边下限（调用方传更小的值就夹到这）。
const COVER_MIN_SIDE: u32 = 160;
/// 封面小图的 JPEG 质量。书架上是缩略图，q78 肉眼看不出与 q85 的差别，
/// 但每本再省约 15% 体积。
const COVER_JPEG_QUALITY: u8 = 78;

/// 取一本书**第 1 页**的小缩略图，给书架封面用（`settings.cover === 'first'`）。
///
/// ── 为什么返回值是 JSON 而不是 `Result<data_url, String>` ────────────────
/// 「取不到封面」有**四种完全不同的原因**，界面必须说得清是哪一种：
///   · `doc_missing`   —— 文件不在了（用户在外面删了/改名了）
///   · `no_page`       —— 这本从来没生成过页面图（非 PDF，或加工还没做到第 1 页）
///   · `read_failed`   —— 磁盘上有但读不出来（权限/损坏）
///   · `decode_failed` —— 读到了但图解不开（文件损坏）
/// 全都塞进 `Err(String)` 的话，前端只能把 `e` 整段贴给用户，或者干脆
/// 一律说「取不到」—— 前者像报错日志，后者等于**不告诉原因**（本项目最忌讳的）。
/// 所以这里 `Ok(json)` 永远返回，让前端按 `reason` 说人话。
///
/// ── 为什么不顺手缓存到磁盘 ──────────────────────────────────────────────
/// 它是**纯派生**的东西，代价 18 ms，而多一份缓存就多一套失效判据
/// （源位图重做 ⇒ 缩略图过期 ⇒ 症状是"封面还是旧的"却查不出来）。
#[tauri::command(async)]
pub fn study_cover_thumb(doc_id: String, max_side: Option<u32>) -> Result<serde_json::Value, String> {
    use base64::Engine as _;
    use serde_json::json;

    let side = max_side
        .unwrap_or(COVER_MAX_SIDE)
        .clamp(COVER_MIN_SIDE, COVER_MAX_SIDE);
    let path = Path::new(&doc_id);

    if !path.is_file() {
        return Ok(json!({
            "ok": false,
            "reason": "doc_missing",
            "message": "这份文档已经不在了（可能在软件外面被删掉或改名了）。",
        }));
    }
    if !pages_cache::has_page(path, 1) {
        return Ok(json!({
            "ok": false,
            "reason": "no_page",
            "message": "这本还没有第 1 页的页面图。只有 PDF 会生成页面图；其它格式请改用「自动生成」封面。",
        }));
    }
    let bytes = match pages_cache::read_page(path, 1) {
        Ok(b) => b,
        Err(e) => {
            return Ok(json!({
                "ok": false,
                "reason": "read_failed",
                "message": format!("第 1 页的图读不出来：{e}"),
            }))
        }
    };
    let img = match image::load_from_memory(&bytes) {
        Ok(i) => i,
        Err(e) => {
            return Ok(json!({
                "ok": false,
                "reason": "decode_failed",
                "message": format!("第 1 页的图解不开：{e}"),
            }))
        }
    };
    let (w, h) = (img.width(), img.height());
    let long = w.max(h);
    // ⚠ 只在**超出**时缩，不放大：把一张小图放大到 480 只会更糊。
    let out_img = if long > side {
        let k = side as f32 / long as f32;
        let nw = ((w as f32 * k).round().max(1.0)) as u32;
        let nh = ((h as f32 * k).round().max(1.0)) as u32;
        img.resize(nw, nh, image::imageops::FilterType::Triangle)
            .to_rgb8()
    } else {
        img.to_rgb8()
    };
    let mut out: Vec<u8> = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(
        &mut std::io::Cursor::new(&mut out),
        COVER_JPEG_QUALITY,
    )
    .encode(
        out_img.as_raw(),
        out_img.width(),
        out_img.height(),
        image::ExtendedColorType::Rgb8,
    )
    .map_err(|e| format!("封面缩略图编码失败: {e}"))?;

    Ok(json!({
        "ok": true,
        "reason": "ok",
        "message": "",
        "data_url": format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&out)
        ),
        "bytes": out.len(),
        "width": out_img.width(),
        "height": out_img.height(),
    }))
}

// ── 自定义封面（2026-11-17 · master「自定义封面要切实实现」）──────────────
//
// 两条命令：设 / 清。**都按 `doc_path` 收口**（前端手里只有路径，
// 换算 doc_key 在后端做 —— 「路径冒充文档键」那个 bug 的教训见文件头）。
//
// 为什么不直接把 `study_media_save_image` 的结果写进 json：
// 落盘（字节 → media 目录）与登记（media 路径 → 书架台账）是两件事，
// 中间隔着「这本文档的 doc_key 是多少」和「台账文件要原子写」。
// 让前端先存图再自己写台账，等于让前端拥有写台账的能力 —— 那条路迟早出事。

/// 给一本书设**自定义封面**：把前端选的那张图存进 media 目录，并记进书架台账。
///
/// 返回落盘后的**绝对路径**（前端可以不管它，但日志里有用）。
///
/// ⚠ 这里**不做缩放**：封面显示时才缩（CSS `object-fit: cover` 已经够用）。
///   为什么不在存的时候缩 —— 用户之后可能想让卡片变大（书架尺寸有三档），
///   存成 480 就再也放不大了，而那是一次性、不可逆的损失。
///   代价是 media 目录里可能躺着一张 8 MB 的原图；用户自己选的图，认了。
#[tauri::command]
pub fn study_doc_cover_set(doc_path: String, data_b64: String) -> Result<String, String> {
    let doc_key = doc_key_of_path(&doc_path)?;
    // 复用插入图片那条路：魔数校验、24 MiB 上限、按内容哈希去重，全都一致。
    let stored = study_media_save_image(data_b64)?;
    crate::study::shelf::update(|d| {
        let e = d.entry_mut(&doc_key);
        e.cover_file = stored.clone();
        Ok(())
    })?;
    crate::log(&format!(
        "[shelf] 自定义封面已设置 doc_key={doc_key} file={stored}"
    ));
    Ok(stored)
}

/// 清掉一本书的自定义封面（回到「自动生成」那张）。
///
/// ── 为什么不顺手删掉 media 里那张文件 ──────────────────────────────────
/// 那张图是**按内容哈希**命名的，同一张图可能被别的书（或正文插图）用着。
/// 删文件要先扫一遍全库确认没人用 —— 而"清封面"是一个用户点一下就期待
/// 立刻回到干净状态的轻动作。留一份孤儿文件，代价是几十 KB 磁盘；
/// 删错一次，代价是别人正文里的图片变成碎图。
#[tauri::command]
pub fn study_doc_cover_clear(doc_path: String) -> Result<(), String> {
    let doc_key = doc_key_of_path(&doc_path)?;
    crate::study::shelf::update(|d| {
        if let Some(e) = d.entries.get_mut(&doc_key) {
            e.cover_file = String::new();
        }
        Ok(())
    })?;
    crate::log(&format!("[shelf] 自定义封面已清除 doc_key={doc_key}"));
    Ok(())
}

// ── 成品页（2026-11-15 · 阶段 1A）─────────────────────────────────────────
//
// 五条命令与 `products.rs` 一一对应。**参数一律是文档路径**：换算 doc_key 在后端做
// （「路径冒充文档键」那个 bug 的教训，见 `mod.rs` 文件头）。
//
// ⚠ 清单的 `schema` / `bytes` / `sourceSig` / `builtAt` 由后端**回填**，
//   前端传进来的这四个字段被无条件覆盖 —— 它们是不可信输入。

/// 读成品页清单。没有 / 版本不符 / 源文件被换过 ⇒ `None`（前端据此走"重新排版"）。
#[tauri::command(async)]
pub fn study_products_manifest(doc_path: String) -> Result<Option<products::ProductManifest>, String> {
    Ok(products::read_manifest(Path::new(&doc_path)))
}

/// 读第 N 页的成品 HTML。
#[tauri::command(async)]
pub fn study_products_page(doc_path: String, page: u32) -> Result<String, String> {
    products::read_page(Path::new(&doc_path), page)
}

/// 读**一张**图片侧文件的 base64 正文（不含 `data:` 前缀）。
///
/// 2026-11-19（master「PPT 每次打开都要渲染」）：成品页里的图片已抽成侧文件，
/// 页面骨架先摆出来、图滚到再一张张补 —— 一次只搬一张图，而不是每次搬 8.7 MB。
/// 只接受我们写出去的「<sha1>.<ext>」文件名，带路径成分一律拒。
#[tauri::command(async)]
pub fn study_products_image(doc_path: String, name: String) -> Result<String, String> {
    products::read_image_b64(Path::new(&doc_path), &name)
}

/// 落一页成品 HTML，返回写入字节数。
#[tauri::command(async)]
pub fn study_products_put_page(doc_path: String, page: u32, html: String) -> Result<u32, String> {
    products::write_page(Path::new(&doc_path), page, &html)
}

/// 写清单（收尾时调用）。返回后端**回填后**的清单，前端据此更新自己的副本。
#[tauri::command(async)]
pub fn study_products_manifest_put(
    doc_path: String,
    manifest: products::ProductManifest,
) -> Result<products::ProductManifest, String> {
    products::write_manifest(Path::new(&doc_path), &manifest)
}

/// 丢掉该文档的全部成品页，返回（页数, 释放字节数）。
///
/// ⚠ 与 `pages_cache::clear` 同一纪律：调用方必须先展示过影响面。
#[tauri::command(async)]
pub fn study_products_clear(doc_path: String) -> Result<(u32, u64), String> {
    let path = Path::new(&doc_path);
    let (n, bytes) = products::stats(path);
    let Ok(dir) = products::dir_for(path) else { return Ok((0, 0)) };
    if !dir.exists() {
        return Ok((0, 0));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("清成品页失败: {e}"))?;
    Ok((n, bytes))
}

/// 学习区文档清单：**用户导入的在前、内置样例在后**。
/// 为什么要把内置样例也列出来：列表页若只列用户导入的，首次进入就是空页 ——
/// 而"空页"与"功能坏了"长得一模一样（批3 文件头同一条教训）。
/// 样例带 `builtin=true`，前端据此分组显示，不会让用户以为那是他自己传的。
#[tauri::command(async)]
pub fn study_docs_list() -> Result<Vec<StudyDocEntry>, String> {
    let mut out: Vec<StudyDocEntry> = Vec::new();

    // 书架数据（分组/阅读进度）**只读一次**：它是几十 KB 的 json，
    // 逐本读会把列表拖成 N 次磁盘读。
    let shelf = shelf::load();

    if let Ok(rd) = std::fs::read_dir(user_docs_dir()) {
        let mut user: Vec<StudyDocEntry> = rd
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .filter_map(|e| entry_of(&e.path(), false, &shelf))
            .collect();
        user.sort_by(|a, b| a.name.cmp(&b.name));
        out.extend(user);
    }

    if let Ok(docs) = write_fixtures() {
        for d in docs {
            if let Some(e) = entry_of(Path::new(&d.path), true, &shelf) {
                out.push(e);
            }
        }
    }
    Ok(out)
}

/// 书架数据（分组/阅读进度）由**调用方**读一次再传进来。
///
/// 为什么不在本函数里自己 `shelf::load()`：`study_docs_list` 一次要出几十条，
/// 每条读一遍几十 KB 的 json ⇒ 列表被拖成 N 次磁盘读。
fn entry_of(path: &Path, builtin: bool, shelf: &shelf::ShelfData) -> Option<StudyDocEntry> {
    let meta = std::fs::metadata(path).ok()?;
    // 清单是一个小 json（几十字节），读它比数目录里的 jpg 还便宜 ⇒ 进列表没有代价。
    let manifest = pages_cache::read_manifest(path);
    let total_pages = manifest.as_ref().map(|m| m.pages).unwrap_or(0);
    // 书架那条记录（没有就是"这本书还没被书架记过"）。键是 doc_key，
    // 与位图缓存 / OCR 缓存 / 批注侧车**同一套哈希**（`shelf::key_of` 只是转调）。
    let key = shelf::key_of(path);
    let se = shelf.entries.get(&key);
    let read_pages = se.map(|e| e.read_pages).unwrap_or(0);
    Some(StudyDocEntry {
        name: path.file_name()?.to_string_lossy().to_string(),
        path: path.to_string_lossy().to_string(),
        // 把键带给前端：书架分组、手写批注、OCR 缓存都按它索引，
        // 前端手里只有路径，没有它就只能拿路径硬查（永远查不到 → 书永远「未分组」）。
        doc_key: key.clone(),
        format: parse::detect_format(path).as_str().to_string(),
        bytes: meta.len(),
        builtin,
        // 只读一下位图目录（便宜）。⚠ **不要**在这里判"原生有没有文字层"：
        // `extract_text_native` 只在"结果为空"时有记忆，有文字层的 PDF 每次都真跑一遍
        // `pdf_extract`（699 页约 1 s），而本函数每次进学习区都会调 ⇒ 列表被拖慢。
        // 扫描件属性改由加工时写进清单（`manifest.scanned`）——那一次开销在后台线程里。
        pages_cached: pages_cache::pages(path),
        total_pages,
        // ⚠ 看不到清单 ⇒ `false`。这与"做完没做完"同向：宁可多显示一次"加工中"，
        //   也不能把半成品放进去（master 的裁决是"不允许"）。
        prep_complete: manifest.as_ref().map(|m| m.complete).unwrap_or(false),
        // ── 书架（2026-11-11）────────────────────────────────────────────
        created_at: se.map(|e| e.created_at.max(0) as u64).unwrap_or(0),
        read_pages,
        // 百分比**由后端算**：`total_pages` 可能为 0（没有清单），
        // 前端各自处理除零迟早出现"书架写 0%、阅读页写 NaN"。
        read_percent: percent_of(read_pages, total_pages),
        last_read_at: se.map(|e| e.last_read_at.max(0) as u64).unwrap_or(0),
        last_read_page: se.map(|e| e.last_read_page).unwrap_or(0),
        // 自定义封面：`normalize()` 已经把这个路径验过一遍（必须真实存在于 media 目录），
        // 这里原样带出去即可 —— 前端拿到非空值就去 `study_media_data_url` 取图。
        cover_file: se.map(|e| e.cover_file.clone()).unwrap_or_default(),
    })
}

/// 阅读百分比（0~100 的整数，四舍五入）。
///
/// ⚠ `total` 为 0（没有清单 / 页数未知）⇒ **0**，绝不是 100 ——
/// 「不知道总共多少页」显示成「读完了」是最糟的那种错。
fn percent_of(read: u32, total: u32) -> u32 {
    if total == 0 {
        return 0;
    }
    let got = (read.min(total) as f64) * 100.0 / (total as f64);
    got.round().clamp(0.0, 100.0) as u32
}

/// 读整份书架（前端首次进学习区时拉一次）。
///
/// 为什么不复用 `study_docs_list` 的返回值：列表里每本书已经带了 5 个书架字段，
/// 但**空分组**只有这份数据里有 —— 用户新建了一个还没装书的分组时，
/// 光看列表根本不知道它存在。
#[tauri::command]
pub fn study_doc_shelf_get() -> crate::study::shelf::ShelfData {
    crate::study::shelf::load()
}

/// 新建分组，返回新分组的 id。
#[tauri::command]
pub fn study_doc_group_create(name: String) -> Result<String, String> {
    let name = crate::study::shelf::validate_group_name(&name)?;
    crate::study::shelf::update(|d| {
        if d.groups.len() >= crate::study::shelf::MAX_GROUPS {
            return Err(format!(
                "分组最多 {} 个（再多就不是书架了，是目录树）",
                crate::study::shelf::MAX_GROUPS
            ));
        }
        if d.groups.iter().any(|g| g.name == name) {
            return Err(format!("已经有叫「{name}」的分组了"));
        }
        let id = d.next_group_id();
        d.groups.push(crate::study::shelf::ShelfGroup {
            id: id.clone(),
            name: name.clone(),
        });
        crate::log(&format!("[shelf] 新建分组 {id} 「{name}」"));
        Ok(id)
    })
}

/// 分组改名。
#[tauri::command]
pub fn study_doc_group_rename(group_id: String, name: String) -> Result<(), String> {
    let name = crate::study::shelf::validate_group_name(&name)?;
    crate::study::shelf::update(|d| {
        if d.groups.iter().any(|g| g.id != group_id && g.name == name) {
            return Err(format!("已经有叫「{name}」的分组了"));
        }
        let g = d
            .groups
            .iter_mut()
            .find(|g| g.id == group_id)
            .ok_or_else(|| "这个分组已经不在了（可能刚被删掉）".to_string())?;
        g.name = name;
        Ok(())
    })
}

/// 删除分组。**只删分组，书退回「未分组」，一本书都不删。**
///
/// 返回被退回未分组的书的数量（前端拿它说「N 本书移回了未分组」）。
#[tauri::command]
pub fn study_doc_group_delete(group_id: String) -> Result<u32, String> {
    crate::study::shelf::update(|d| {
        let before = d.groups.len();
        d.groups.retain(|g| g.id != group_id);
        if d.groups.len() == before {
            return Err("这个分组已经不在了（可能刚被删掉）".to_string());
        }
        // 退回未分组（`normalize` 也会做，但这里显式做一次让返回值有意义）
        let mut moved = 0u32;
        for e in d.entries.values_mut() {
            if e.group_id.as_deref() == Some(group_id.as_str()) {
                e.group_id = None;
                moved += 1;
            }
        }
        Ok(moved)
    })
}

/// 重排分组（拖动排序的结果整份传回来）。
///
/// 契约：传入的是**全部**分组 id 的新顺序。缺的忽略、多的忽略，
/// 没提到的分组按原顺序接在后面 —— 前端漏发一个也不至于把那个分组弄丢。
#[tauri::command]
pub fn study_doc_group_order(ids: Vec<String>) -> Result<(), String> {
    crate::study::shelf::update(|d| {
        let mut out: Vec<crate::study::shelf::ShelfGroup> = Vec::with_capacity(d.groups.len());
        for id in &ids {
            if let Some(pos) = d.groups.iter().position(|g| &g.id == id) {
                out.push(d.groups.remove(pos));
            }
        }
        out.extend(d.groups.drain(..));
        d.groups = out;
        Ok(())
    })
}

/// **给一本书整个换掉标签**（2026-11-14 · 批 5-B）。
///
/// 为什么是"整个换掉"而不是"加一个/删一个"三条命令：
/// 标签面板是**一个输入框 + 一排已选 chip**，用户改完点确定时手上就是完整一份。
/// 拆成 add/remove 两条的话，前端要自己算差集，而差集算错（比如大小写不同）
/// 的症状是"删不掉那个标签，点几次都在" —— 整个换掉没有这种中间态。
///
/// 返回**收口之后**真正存下来的那份：前端拿它重画，才看得见"空标签被丢了、
/// 重复的只留一个、超长的被截了"。
#[tauri::command]
pub fn study_doc_tags_set(doc_path: String, tags: Vec<String>) -> Result<Vec<String>, String> {
    let doc_key = doc_key_of_path(&doc_path)?;
    if tags.len() > crate::study::shelf::MAX_TAGS_PER_DOC * 4 {
        return Err(format!(
            "一次传了 {} 个标签，最多 {} 个 —— 这多半是前端出错了",
            tags.len(),
            crate::study::shelf::MAX_TAGS_PER_DOC
        ));
    }
    // 逐条把关（空、超长、控制字符），报错要能说清是哪一条
    let mut clean: Vec<String> = Vec::with_capacity(tags.len());
    for t in &tags {
        clean.push(crate::study::shelf::validate_tag(t)?);
    }
    crate::study::shelf::update(|d| {
        let e = d.entry_mut(&doc_key);
        e.tags = crate::study::shelf::normalize_tags(&clean);
        Ok(e.tags.clone())
    })
}

/// **全局标签清单**（含每本书各用了几次）—— 给书架的标签筛选行用。
///
/// 为什么单独一条命令而不是让前端遍历 `study_doc_shelf_get` 的 entries 自己数：
/// ① 前端遍历要在每次打标签后重算一遍，容易和存档不同步；
/// ② 排序规则（先按次数降序、次数相同按字母序）应该只有一份实现 —— 两端各写
///    一遍的话，同一份数据在两处的顺序会不一样，用户看着像"标签列表在跳"。
#[tauri::command]
pub fn study_doc_tags_all() -> Vec<(String, u32)> {
    let d = crate::study::shelf::load();
    let mut counts: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    for e in d.entries.values() {
        for t in &e.tags {
            *counts.entry(t.clone()).or_insert(0) += 1;
        }
    }
    let mut out: Vec<(String, u32)> = counts.into_iter().collect();
    // 次数降序优先，同次数按名字升序（BTreeMap 出来已经是名字升序，排序是稳定的）
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// **前端给路径，后端自己换算成文档键**（2026-11-13 起）。
///
/// ── 为什么改口径（这是修一个真 bug，不是改名）────────────────────────────
/// 后端拿路径换算文档键，前端就**没有机会**传错。改之前的口径是"前端直接给键"，
/// 而前端手里从来只有路径（`#/study/read?doc=<路径>`）⇒ 它只能拿路径冒充键，
/// 于是每条命令都在第一句 `validate_doc_key` 上被拒（路径里的 `\`、`:` 不是十六进制字符）。
///
/// 后果有多严重（2026-11-13 实测）：书架登记簿里 5 本书的
/// `readPages` / `lastReadPage` / `lastReadAt` / `readZoom` **全是 0** ——
/// 位置记忆从"书架 v4"上线起就没真正记下过任何一本；分组拖拽同理，
/// `bucketDocs` 按路径查按哈希存的登记簿，永远查不到 ⇒ 书永远显示在「未分组」。
/// 之所以一直没被发现：前端失败只 `console.warn`，不进程序日志。
///
/// 换算这一步必须在后端，因为 `doc_key`（sha1）的算法只有一份
/// （`ocr::cache::doc_key`）；前端自己算一份就是两份真相，改一处就对不上。
fn doc_key_of_path(doc_path: &str) -> Result<String, String> {
    if doc_path.trim().is_empty() {
        return Err("文档路径为空".into());
    }
    // `shelf::key_of` 对读不出键的路径返回空串（它内部 `.unwrap_or_default()`）——
    // 空串进 `entry_mut` 会造出一条键为空的幽灵记录，所以这里必须转成错误。
    let key = crate::study::shelf::key_of(std::path::Path::new(doc_path));
    if key.is_empty() {
        return Err(format!("算不出这份文档的标识（文件可能已经不在了）：{doc_path}"));
    }
    Ok(key)
}

/// 把书移到某分组（`group_id` 传 `None` = 移回未分组）。
///
/// `doc_path` 是文档的**磁盘路径**，不是文档键 —— 换算见 `doc_key_of_path`。
#[tauri::command]
pub fn study_doc_move(doc_path: String, group_id: Option<String>) -> Result<(), String> {
    let doc_key = doc_key_of_path(&doc_path)?;
    crate::study::shelf::update(|d| {
        if let Some(gid) = &group_id {
            if !d.groups.iter().any(|g| &g.id == gid) {
                return Err("目标分组已经不在了".to_string());
            }
        }
        let now = crate::study::shelf::now_ms();
        let e = d.entry_mut(&doc_key);
        if e.created_at == 0 {
            e.created_at = now;
        }
        e.group_id = group_id;
        Ok(())
    })
}

/// 记录阅读位置（L2：2026-11-13 起多了五个可选的路条字段）。
///
/// `page` = 现在停在哪一页；`farthest` = 读到过最远的一页（单调不减）。
/// 两个都做 `max` 收口：用户往回翻时 `page` 会变小，但 `farthest` 不许退
/// —— 进度条不该因为「翻回去看了一眼」就掉回 0.6%。
///
/// **非分页文档怎么办**：Markdown / 网页 / 纯文本 / 电子书没有页码，前端传
/// `page=0`、`farthest=0`，靠 `offset` + `anchor` 定位。所以 `page=0` 不许
/// 被当成"没读到"而把已有的页码清掉 —— 这里只在 `page > 0` 时才写页码。
///
/// ⚠ 前端按 **200 ms 合并写**调用本命令（滚动事件里直接 invoke 会把 IPC 打满）。
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn study_doc_read_pos(
    doc_path: String,
    page: u32,
    farthest: u32,
    offset: Option<f64>,
    anchor: Option<String>,
    zoom: Option<f64>,
    tool: Option<String>,
    ink_color: Option<String>,
) -> Result<(), String> {
    let doc_key = doc_key_of_path(&doc_path)?;
    // 锚点先截断再进锁：截断是纯函数，不该占着锁做
    let anchor = anchor.map(|a| crate::study::shelf::clamp_anchor(&a));
    crate::study::shelf::update(|d| {
        let now = crate::study::shelf::now_ms();
        let e = d.entry_mut(&doc_key);
        if e.created_at == 0 {
            e.created_at = now;
        }
        // ⚠ page=0 表示"这份文档没有页码"，不是"回到第 0 页"。
        //   直接写会把用户之前在 PDF 里读到的第 37 页抹成 0。
        if page > 0 {
            e.last_read_page = page;
        }
        e.read_pages = e.read_pages.max(farthest).max(page);
        if let Some(v) = offset {
            if v.is_finite() {
                e.read_offset = v.clamp(0.0, 1.0);
            }
        }
        if let Some(a) = anchor {
            // 空锚点**不覆盖**已有的：前端算不出锚点（比如扫不到文字）时
            // 传空串，此时该保留上一次的好锚点，而不是把它擦掉。
            if !a.is_empty() {
                e.read_anchor = a;
            }
        }
        if let Some(v) = zoom {
            if v.is_finite() && v > 0.0 {
                e.read_zoom = v.clamp(0.2, 8.0);
            }
        }
        if let Some(t) = tool {
            // ⚠ 批 6 补上 `marker`：批 4 加荧光笔时这里漏了，症状是
            //   「用荧光笔读书 → 关掉 → 重开变成普通笔」，而且不报任何错。
            if matches!(
                t.as_str(),
                "view" | "pen" | "eraser" | "lasso" | "marker"
            ) {
                e.read_tool = t;
            }
        }
        if let Some(c) = ink_color {
            if c.is_empty() || (c.len() == 7 && c.starts_with('#')) {
                e.read_ink_color = c.to_ascii_lowercase();
            }
        }
        e.last_read_at = now;
        Ok(())
    })
}

/// 取一份文档的完整路条（打开文档时调一次）。
///
/// 与 `study_doc_shelf_get` 的区别：那个返回**整个书架**（列表要用的），
/// 这个只返回**一本**的路条，而且带 `offset`/`anchor`/`zoom` 这些
/// 列表根本不需要的字段。分成两条而不是给列表加字段，是为了让书架列表的
/// 线上形状保持不变（它有自己的钉子测试）。
///
/// 没有记录 ⇒ 返回全默认值（`page=0`、`zoom=0`），**不报错** ——
/// 第一次打开的书本来就没有路条。
#[tauri::command]
pub fn study_doc_read_pos_get(doc_path: String) -> Result<crate::study::shelf::ReadingPos, String> {
    let doc_key = doc_key_of_path(&doc_path)?;
    Ok(crate::study::shelf::read_pos(&doc_key))
}

/// 从**磁盘路径**导入（拖拽落下的就是真实路径）。
///
/// 为什么不直接引用原路径、非要拷一份：用户可能把文件放在桌面或下载目录，
/// 移动/删除后 `doc_ref` 就成了死链。拷进学习区目录 = 卡片与原文同生共死。
#[tauri::command(async)]
pub fn study_doc_import_path(src: String) -> Result<StudyDocEntry, String> {
    let src_path = PathBuf::from(&src);
    let meta = std::fs::metadata(&src_path).map_err(|e| format!("读不到源文件：{e}"))?;
    if !meta.is_file() {
        return Err(format!("不是文件：{src}"));
    }
    let dir = user_docs_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建导入目录失败：{e}"))?;
    let name = safe_file_name(
        src_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default()
            .as_str(),
    )?;
    let dst = unique_path(&dir, &name);
    std::fs::copy(&src_path, &dst).map_err(|e| format!("拷贝失败：{e}"))?;
    // 新导入的书在书架上还没有记录 ⇒ 顺手补一条（`created_at` = 现在），
    // 这样「按导入时间排序」立刻有值，不用等用户打开一次。
    let _ = shelf::update(|d| {
        let e = d.entry_mut(&shelf::key_of(&dst));
        if e.created_at == 0 {
            e.created_at = shelf::now_ms();
        }
        Ok(())
    });
    entry_of(&dst, false, &shelf::load())
        .ok_or_else(|| "导入后读取元数据失败".to_string())
}

/// 从**字节**导入（`<input type="file">` 走这条：它拿不到真实路径）。
///
/// `data_b64` 用 base64 而不是 `Vec<u8>`：Tauri v2 的 IPC 对 `Vec<u8>` 会走
/// JSON 数字数组（每字节一个 token），一份 2MB 的 PDF 会被放大成 ~8MB 的 JSON。
#[tauri::command(async)]
pub fn study_doc_import(file_name: String, data_b64: String) -> Result<StudyDocEntry, String> {
    use base64::Engine;
    let dir = user_docs_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建导入目录失败：{e}"))?;
    let raw = base64::engine::general_purpose::STANDARD
        .decode(data_b64.trim())
        .map_err(|e| format!("文件内容解码失败：{e}"))?;
    let name = safe_file_name(&file_name)?;
    let dst = unique_path(&dir, &name);
    std::fs::write(&dst, &raw).map_err(|e| format!("写入失败：{e}"))?;
    // 与 `study_doc_import_path` 同纪律：新导入的书顺手补一条书架记录
    let _ = shelf::update(|d| {
        let e = d.entry_mut(&shelf::key_of(&dst));
        if e.created_at == 0 {
            e.created_at = shelf::now_ms();
        }
        Ok(())
    });
    entry_of(&dst, false, &shelf::load()).ok_or_else(|| "导入后读取元数据失败".to_string())
}

/// `study_doc_delete` 的返回值：顺手释放了多少离线缓存。
///
/// 为什么把"释放了多少"回给前端：用户点了删除，界面上至少要能看到
/// "清了 412 页 / 38.2 MB"，否则删掉一堆大文件而磁盘没变，会以为没删成。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteOutcome {
    pub freed_pages: u32,
    pub freed_bytes: u64,
}

/// 删除一份**用户导入**的文档。
///
/// ── 2026-11-13 起：删除 = **移进回收站** ──────────────────────────────
/// 这条推翻了 2026-11-11「不进回收站、直接删」的决定。那时的判断是
/// 「桌面端已经有自己的删除流程，再套一层回收站要么和系统回收站重复」——
/// 在学习区只放几本样书的时候成立。现在学习区接住了**用户自己导入的文档
/// 与手写批注**（批注侧车跟着文档键走，文档一没就找不回来），误删一份
/// 就是不可再生的损失。master 在 2026-11-13 要求「第一层全做且尽可能完善」，
/// 于是改成：删除只把它搬进 `study-trash`，**真删由用户在设置页自己点**
/// （`study_trash_purge` / `study_trash_empty`）。详见 `study/trash.rs` 文件头。
///
/// ── 为什么要做的三道闸（一条都没放松）─────────────────────────────
/// ① **只删学习区目录里的文件**：`doc_path` 来自前端，若直接搬走，
///    一个构造出来的路径就能搬走用户任意位置的文件。所以校验"父目录 == user_docs_dir()"。
/// ② **内置样例拒删**：它们是每次启动重新生成的只读夹具，删了下次又出现，
///    用户会以为"删除失效"。
/// ③ **doc_key 先算再删**：移走之后就算不出来了（要读前 1 MiB）。
///    所以键要在 `move_to_trash` **之前**取，之后才能清它的书架记录与离线缓存。
///
/// `also_offline`：是否连离线页面位图 + OCR 缓存一起清（同一份内容可能被别的
/// 文件名引用，所以默认 false —— 让用户自己决定要不要牺牲那份缓存）。
#[tauri::command(async)]
pub fn study_doc_delete(
    doc_path: String,
    also_offline: bool,
) -> Result<DeleteOutcome, String> {
    let path = PathBuf::from(&doc_path);
    let dir = user_docs_dir();

    // ① 必须是 user_docs_dir() 的直接子文件
    let parent_ok = path
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .zip(dir.canonicalize().ok())
        .map(|(a, b)| a == b)
        .unwrap_or(false);
    if !parent_ok {
        return Err(format!("只允许删除学习区目录里的文档：{doc_path}"));
    }
    let meta = std::fs::metadata(&path).map_err(|e| format!("读不到文件：{e}"))?;
    if !meta.is_file() {
        return Err(format!("不是文件：{doc_path}"));
    }

    // ② 内置样例拒删（它们在 fixtures_dir，不在 user_docs_dir —— 上面那道闸
    //    其实已经挡住了；这里再判一次是为了给出**说得清**的错误，而不是"路径不合法"）
    if path.starts_with(fixtures_dir()) {
        return Err("内置样例不能删除（每次启动会重新生成）".into());
    }

    // ③ 键要先算：删掉文件之后就读不出内容哈希了
    let key = shelf::key_of(&path);

    let mut freed_pages = 0u32;
    let mut freed_bytes = 0u64;
    if also_offline && !key.is_empty() {
        // pages_cache::stats 直接返回 (页数, 字节数)，不是 Result
        let (p, b) = pages_cache::stats(&path);
        freed_pages += p;
        freed_bytes += b;
        let _ = pages_cache::clear(&path);
        // ocr::cache 没有 stats，只有 bytes_on_disk 与 pages
        freed_pages += crate::study::ocr::cache::pages(&path).len() as u32;
        freed_bytes += crate::study::ocr::cache::bytes_on_disk(&path);
        let _ = crate::study::ocr::cache::clear(&path);
    }

    // 书架快照要在"移进回收站"**之前**取：移走之后按新路径就算不出同一个键了。
    // 这份快照跟着回收站记录走，恢复时原样还回去（分组 + 进度都不丢）。
    let old = shelf::snapshot(&key).unwrap_or_default();
    let snap = trash::ShelfSnapshot {
        doc_key: key.clone(),
        created_at: old.created_at,
        group_id: old.group_id,
        read_pages: old.read_pages,
        last_read_page: old.last_read_page,
        last_read_at: old.last_read_at,
        read_offset: old.read_offset,
        read_anchor: old.read_anchor,
        read_zoom: old.read_zoom,
        read_tool: old.read_tool,
        read_ink_color: old.read_ink_color,
        tags: old.tags,
        cover_file: old.cover_file,
    };

    // ── 2026-11-13 起：删除 = **移进回收站**，不再直接抹掉 ─────────────────
    // 推翻 2026-11-11「不进回收站」的决定，理由见 `study/trash.rs` 文件头：
    // 现在学习区接住了用户自己的文档与手写批注，误删一份就是不可再生的损失。
    // 真删由用户在设置页「回收站」里自己点（`study_trash_purge` / `study_trash_empty`）。
    let moved = trash::move_to_trash(&path, snap)
        .map_err(|e| format!("移入回收站失败（文件未删除）：{e}"))?;

    // 书架记录跟着走（回收站那条登记已经带着快照，恢复时能完整还回来）
    if !key.is_empty() {
        let _ = shelf::forget(&key);
    }

    crate::log(&format!(
        "[study] 删除文档（已移入回收站） name={} trash_id={} freed_pages={} freed_bytes={}",
        path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
        moved.id,
        freed_pages,
        freed_bytes
    ));
    Ok(DeleteOutcome { freed_pages, freed_bytes })
}

/// 只取**末段文件名**并挡掉路径穿越。
///
/// 为什么必须挡：`file_name` 来自前端，`"..\\..\\settings.json"` 这类串若被
/// 直接 `join` 上去，导入就变成了"往任意位置写文件"。文件名里出现分隔符一律拒绝，
/// 而不是"取末段了事"——静默改名会让用户找不到自己传的文件。
fn safe_file_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("文件名为空".into());
    }
    if n.contains('/') || n.contains('\\') || n.contains("..") || n.contains(':') {
        return Err(format!("文件名含路径分隔符，已拒绝：{name}"));
    }
    Ok(n.to_string())
}

/// 同名文件不覆盖，改成 `名字-1.ext`、`名字-2.ext`。
///
/// 为什么**不覆盖**：导入的是用户的原始资料，覆盖等于静默丢文件；
/// 而"两次拖同一个文件"是很自然的动作，必须有个确定性的结果。
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|s| s.to_string_lossy().to_string());
    for i in 1..1000 {
        let cand = match &ext {
            Some(e) => dir.join(format!("{stem}-{i}.{e}")),
            None => dir.join(format!("{stem}-{i}")),
        };
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(name)
}

/// `html_import_sanitizes` 的**判定**部分（与回填解耦）。
///
/// ⭐ 为什么要抽成独立函数：G3 判据**平时跑不到**（要真机自检），
///   而「判据自己有没有判别力」必须在**常规回归里**就能验。
///   抽出来之后，`study_html_sanitize_behavior_tests` 可以直接喂它
///   「实测干净值」与「逐维变异值」⇒ **造红验的是判据，不是被测对象**。
///
/// ⚠ 输入是 `ui.sanitize` 那一个对象；输出 `(passed, 逐条对照的可读说明)`。
fn html_import_sanitizes(san: &serde_json::Value) -> (bool, String) {
    let s_str = |k: &str| san.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let s_u64 = |k: &str| san.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
    let s_list = |k: &str| -> Vec<String> {
        san.get(k)
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };
    let ready = san.get("ready").and_then(|v| v.as_bool()).unwrap_or(false);
    let err = s_str("error");
    let n_cases = s_u64("caseCount");
    let names = s_list("caseNames");
    let tags = s_u64("residualTags");
    let handlers = s_u64("residualHandlers");
    let js_urls = s_u64("residualJsUrls");
    let dirty = s_list("dirtyCases");
    let non_idem = s_list("nonIdempotent");
    let benign_tags = s_str("benignTags");
    let benign_text = s_str("benignText");

    // ① **覆盖契约**：9 个危险标签每个都要有一条**专属**载荷（`tag_*`）。
    //    少一条即红 —— 否则「把某标签从清单里删掉、载荷也忘了写」会一起溜过去。
    const REQUIRED_TAGS: [&str; 9] = [
        "tag_script", "tag_style", "tag_link", "tag_iframe", "tag_object", "tag_embed",
        "tag_base", "tag_meta", "tag_form",
    ];
    let missing: Vec<&str> = REQUIRED_TAGS
        .iter()
        .copied()
        .filter(|r| !names.iter().any(|n| n == r))
        .collect();

    // ② **反向**：良性内容必须原样保留。
    //    ⚠ 这半边与 ③ 同样重要：只断「残余为 0」的话，一个 `return ""` 的实现**照样全绿**。
    let benign_tags_ok = ["P", "B", "A", "IMG"]
        .iter()
        .all(|t| benign_tags.split(',').any(|x| x == *t));
    let benign_text_ok = benign_text == "hello worldL";

    let ok = ready
        && err.is_empty()
        && n_cases >= REQUIRED_TAGS.len() as u64
        && missing.is_empty()
        && tags == 0
        && handlers == 0
        && js_urls == 0
        && dirty.is_empty()
        && non_idem.is_empty()
        && benign_tags_ok
        && benign_text_ok;

    (
        ok,
        format!(
            "探针已跑={ready}、载荷 {n_cases} 条（须≥{}）、报错={err}；\
             缺专属载荷的危险标签={}（须无）；\
             净化后**重新解析**的残余：危险标签={tags} 事件属性={handlers} `javascript:`={js_urls}（须全 0）、\
             有残余的载荷={}（须空）、不幂等的载荷={}（须空）；\
             良性对照保留 tags=[{benign_tags}]（须含 P,B,A,IMG）文本=[{benign_text}]（须 hello worldL）",
            REQUIRED_TAGS.len(),
            if missing.is_empty() { "无".to_string() } else { missing.join(",") },
            if dirty.is_empty() { "无".to_string() } else { dirty.join(",") },
            if non_idem.is_empty() { "无".to_string() } else { non_idem.join(",") },
        ),
    )
}


/// G3 判据 `lasso_branch_diff_pinned` 的**期望差集**（504 格穷举的实测产物）。
///
/// ⚠ 这份清单是**实测**出来的，不是设计出来的：
///   `probeLassoBranchDiff()` 本体（`selftest/study.ts`）→ vite 打包 → 真 Chrome 154 跑，
///   2026-10-02 06:2x。20 条里 18 条属「容差 = 0」那一族（`hit.ts` 早就写明），
///   2 条属「`poly.length === 1`」那一族（**`hit.ts` 当年完全没写**，见提交 `0e7401b`）。
const WANT_LASSO_BRANCH_DIFFS: [&str; 130] = [
    "1点/同号单圈/中心/t0.05/L>none",
    "1点/异号y/中心/t0.05/L>none",
    "1点/异号x/中心/t0.05/L>none",
    "1点/同号单圈/中心/t0.005/L>none",
    "1点/异号y/中心/t0.005/L>none",
    "1点/异号x/中心/t0.005/L>none",
    "1点/同号单圈/中心/t0/L>none",
    "1点/异号y/中心/t0/L>none",
    "1点/异号x/中心/t0/L>none",
    "2点/异号y/中心/t0.05/L>none",
    "2点/异号x/中心/t0.05/L>none",
    "2点/异号y/中心/t0.005/L>none",
    "2点/异号x/中心/t0.005/L>none",
    "2点/同号单圈/中心/t0/L>none",
    "2点/异号y/中心/t0/L>none",
    "2点/异号x/中心/t0/L>none",
    "2点/异号y/角旁/t0.05/L>none",
    "2点/异号x/角旁/t0.05/L>none",
    "2点/异号y/角旁/t0.005/L>none",
    "2点/异号x/角旁/t0.005/L>none",
    "2点/异号y/斜边中点/t0.05/L>none",
    "2点/异号x/斜边中点/t0.05/L>none",
    "2点/异号y/斜边中点/t0.005/L>none",
    "2点/异号x/斜边中点/t0.005/L>none",
    "2点/同号单圈/斜边中点/t0/L>none",
    "2点/异号y/斜边中点/t0/L>none",
    "2点/异号x/斜边中点/t0/L>none",
    "2点/异号y/顶点/t0.05/L>none",
    "2点/异号x/顶点/t0.05/L>none",
    "2点/异号y/顶点/t0.005/L>none",
    "2点/异号x/顶点/t0.005/L>none",
    "2点/同号单圈/顶点/t0/L>none",
    "2点/同号+退化/顶点/t0/deg>none",
    "2点/异号y/顶点/t0/L>none",
    "2点/异号x/顶点/t0/L>none",
    "2点重合/异号y/中心/t0.05/L>none",
    "2点重合/异号x/中心/t0.05/L>none",
    "2点重合/异号y/中心/t0.005/L>none",
    "2点重合/异号x/中心/t0.005/L>none",
    "2点重合/同号单圈/中心/t0/L>none",
    "2点重合/异号y/中心/t0/L>none",
    "2点重合/异号x/中心/t0/L>none",
    "2点相距远/异号y/角上/t0.05/L>none",
    "2点相距远/异号x/角上/t0.05/L>none",
    "2点相距远/异号y/角上/t0.005/L>none",
    "2点相距远/异号x/角上/t0.005/L>none",
    "2点相距远/异号y/角旁/t0.05/L>none",
    "2点相距远/异号x/角旁/t0.05/L>none",
    "2点相距远/异号y/角旁/t0.005/L>none",
    "2点相距远/异号x/角旁/t0.005/L>none",
    "2点相距远/异号y/斜边中点/t0.05/L>none",
    "2点相距远/异号x/斜边中点/t0.05/L>none",
    "2点相距远/异号y/斜边中点/t0.005/L>none",
    "2点相距远/异号x/斜边中点/t0.005/L>none",
    "2点相距远/同号单圈/斜边中点/t0/L>none",
    "2点相距远/异号y/斜边中点/t0/L>none",
    "2点相距远/异号x/斜边中点/t0/L>none",
    "3点共线/异号y/中心/t0.05/L>none",
    "3点共线/异号x/中心/t0.05/L>none",
    "3点共线/异号y/中心/t0.005/L>none",
    "3点共线/异号x/中心/t0.005/L>none",
    "3点共线/同号单圈/中心/t0/L>none",
    "3点共线/异号y/中心/t0/L>none",
    "3点共线/异号x/中心/t0/L>none",
    "3点共线/异号y/角上/t0.05/L>none",
    "3点共线/异号x/角上/t0.05/L>none",
    "3点共线/异号y/角上/t0.005/L>none",
    "3点共线/异号x/角上/t0.005/L>none",
    "3点共线/同号单圈/角上/t0/L>none",
    "3点共线/异号y/角上/t0/L>none",
    "3点共线/异号x/角上/t0/L>none",
    "3点共线/异号y/角旁/t0.05/L>none",
    "3点共线/异号x/角旁/t0.05/L>none",
    "3点共线/异号y/角旁/t0.005/L>none",
    "3点共线/异号x/角旁/t0.005/L>none",
    "3点共线/异号y/斜边中点/t0.05/L>none",
    "3点共线/异号x/斜边中点/t0.05/L>none",
    "3点共线/异号y/斜边中点/t0.005/L>none",
    "3点共线/异号x/斜边中点/t0.005/L>none",
    "3点共线/同号单圈/斜边中点/t0/L>none",
    "3点共线/异号y/斜边中点/t0/L>none",
    "3点共线/异号x/斜边中点/t0/L>none",
    "3点共线/异号y/顶点/t0.05/L>none",
    "3点共线/异号x/顶点/t0.05/L>none",
    "3点共线/异号y/顶点/t0.005/L>none",
    "3点共线/异号x/顶点/t0.005/L>none",
    "3点共线/同号单圈/顶点/t0/L>none",
    "3点共线/同号+退化/顶点/t0/deg>none",
    "3点共线/异号y/顶点/t0/L>none",
    "3点共线/异号x/顶点/t0/L>none",
    "3点重合/异号y/中心/t0.05/L>none",
    "3点重合/异号x/中心/t0.05/L>none",
    "3点重合/异号y/中心/t0.005/L>none",
    "3点重合/异号x/中心/t0.005/L>none",
    "3点重合/同号单圈/中心/t0/L>none",
    "3点重合/异号y/中心/t0/L>none",
    "3点重合/异号x/中心/t0/L>none",
    "5点自交/异号y/中心/t0.05/L>none",
    "5点自交/异号x/中心/t0.05/L>none",
    "5点自交/异号y/中心/t0.005/L>none",
    "5点自交/异号x/中心/t0.005/L>none",
    "5点自交/同号单圈/中心/t0/L>none",
    "5点自交/异号y/中心/t0/L>none",
    "5点自交/异号x/中心/t0/L>none",
    "5点自交/异号y/角旁/t0.05/L>none",
    "5点自交/异号x/角旁/t0.05/L>none",
    "5点自交/异号y/角旁/t0.005/L>none",
    "5点自交/异号x/角旁/t0.005/L>none",
    "5点自交/异号y/斜边中点/t0.05/L>none",
    "5点自交/异号x/斜边中点/t0.05/L>none",
    "5点自交/异号y/斜边中点/t0.005/L>none",
    "5点自交/异号x/斜边中点/t0.005/L>none",
    "5点自交/同号单圈/斜边中点/t0/L>none",
    "5点自交/异号y/斜边中点/t0/L>none",
    "5点自交/异号x/斜边中点/t0/L>none",
    "5点自交/异号y/顶点/t0.05/L>none",
    "5点自交/异号x/顶点/t0.05/L>none",
    "5点自交/异号y/顶点/t0.005/L>none",
    "5点自交/异号x/顶点/t0.005/L>none",
    "5点自交/同号单圈/顶点/t0/L>none",
    "5点自交/同号+退化/顶点/t0/deg>none",
    "5点自交/异号y/顶点/t0/L>none",
    "5点自交/异号x/顶点/t0/L>none",
    "4点全同x/异号y/中心/t0.05/L>none",
    "4点全同x/异号x/中心/t0.05/L>none",
    "4点全同x/异号y/中心/t0.005/L>none",
    "4点全同x/异号x/中心/t0.005/L>none",
    "4点全同x/同号单圈/中心/t0/L>none",
    "4点全同x/异号y/中心/t0/L>none",
    "4点全同x/异号x/中心/t0/L>none",
];

/// G3 判据 `lasso_branch_diff_pinned` 的**判定**部分（与回填解耦）。
///
/// ── 这条在钉什么 ────────────────────────────────────────────────────────
/// `hit.ts::pickLassoAt` 有两条分支（标量 `tol` / 各向异性 `{x,y}`），
/// 而 `hit.ts` 的注释原来宣称两分支「逐位等价」——已实测证伪（提交 `0e7401b`），
/// 改成「差集是三族」之后，**那张差集表本身必须被钉住**，
/// 否则改了一侧而没人发现，注释就又变成一句没验证的话（D4 / D50）。
///
/// ── 为什么是**穷举**而不是抽样 ──────────────────────────────────────────
/// `poly.length` 是**离散**的（0/1/2/…），「离边线多远」是**连续**的。
/// 连续量抽 40 万次都可能 0 次命中边界；离散量把取值档扫全就是**完备**的。
/// ⚠ 本判据**覆盖不到**第三族（`|d - t| ≲ 3 ulp` 的判定窗口）——
///   自然数坐标落进 3 ulp 窗口的概率 ~1e-16 ⇒ 那一族在自然格里**恒为 0 格**。
///   它由 `hit.ts` 注释里那份 72 万组 ulp 对拍负责，**这里不假装覆盖它**。
///
/// ⭐ 为什么要同时断 `cells / scalarHits / anisoHits` **三个数**和**逐格清单**：
///   只比 `diffCount` 会被「差集少一格 + 多一格」正好抵消 ⇒ 假绿。
///   只比清单又挡不住「有人少放一档形状、把差集一起删掉」。
///   三个数是**整张 504 格表的摘要**，清单是**逐格**的，两者交叉才咬得住。
///
/// ⚠ **这条红了不一定是坏事**：差集**变小**通常意味着有人修好了
///   `poly.length === 1` 那一族（那正是 `hit.ts` 注释里登记的「一道还没被踩到的坑」）。
///   ⇒ 红的正确处理是「同步 `hit.ts` 的差集表 + 同步本文件的 `WANT_LASSO_BRANCH_DIFFS`」，
///   **不是**把判据改松、更不是把行为改回去。
fn lasso_branch_diff_pinned(branch: &serde_json::Value) -> (bool, String) {
    const WANT_CELLS: u64 = 1344; // 12 形状 × 7 探针点 × 4 容差 × 4 场景
    const WANT_SCALAR_HITS: u64 = 490; // 标量分支命中格数
    const WANT_ANISO_HITS: u64 = 360; // 各向异性分支命中格数
    let cells = branch.get("cells").and_then(|v| v.as_u64()).unwrap_or(0);
    let scalar_hits = branch.get("scalarHits").and_then(|v| v.as_u64()).unwrap_or(0);
    let aniso_hits = branch.get("anisoHits").and_then(|v| v.as_u64()).unwrap_or(0);
    let diff_count = branch.get("diffCount").and_then(|v| v.as_u64()).unwrap_or(0);
    let got: Vec<&str> = branch
        .get("diffs")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .split(';')
        .filter(|s| !s.is_empty())
        .collect();

    // 逐格**按序**比对 —— 顺序被打乱也要被抓（zip 天然覆盖）
    let first_mismatch = got
        .iter()
        .zip(WANT_LASSO_BRANCH_DIFFS.iter())
        .enumerate()
        .find(|(_, (g, w))| g != w)
        .map(|(i, (g, w))| format!("第{}格 got={g} want={w}", i + 1));
    let missing = WANT_LASSO_BRANCH_DIFFS.len().saturating_sub(got.len());
    let extra = got.len().saturating_sub(WANT_LASSO_BRANCH_DIFFS.len());

    let ok = cells == WANT_CELLS
        && scalar_hits == WANT_SCALAR_HITS
        && aniso_hits == WANT_ANISO_HITS
        && diff_count == WANT_LASSO_BRANCH_DIFFS.len() as u64
        && first_mismatch.is_none()
        && missing == 0
        && extra == 0;

    (
        ok,
        format!(
            "穷举格数={cells}（须 {WANT_CELLS}）；两列命中：标量 {scalar_hits}（须 {WANT_SCALAR_HITS}）/ \
各向异性 {aniso_hits}（须 {WANT_ANISO_HITS}）；差集 {diff_count} 格（须 {}）、清单实到 {} 条、 \
缺 {missing} 条、多 {extra} 条；首个不符={}。\
⚠ 差集**变小**通常意味着有人修好了「poly.length === 1」那一族（hit.ts 注释里登记的未踩坑）—— \
正确处理是**同步 hit.ts 的差集表 + 同步本文件的 WANT_LASSO_BRANCH_DIFFS**，不是把判据改松。",
            WANT_LASSO_BRANCH_DIFFS.len(),
            got.len(),
            first_mismatch.clone().unwrap_or_else(|| "无".to_string()),
        ),
    )
}

/// G3 判据 `lasso_degenerate_miss_log_pinned` 的**期望 8 档**（真 Chromium 实测产物）。
///
/// ⚠ 这份清单是**实测**出来的，不是设计出来的：`probeLassoDegenerateMissLog()`
///   **本体**（`selftest/study.ts`）→ vite 打包 → 真 Chromium 跑，2026-10-02 07:3x。
/// 每档形如 `档名/选中结果/兜底日志数/漏档日志数/未归类日志数`。
const WANT_LASSO_DEGENERATE_CASES: [&str; 8] = [
    // ↓↓ P1 的正例：**0 段**（单点圈）在各向异性分支下恒不命中，且**退化** ⇒ 必须留痕
    "单点-各向异性/none/h0/m1/o0",
    // ↓ 换探针点（离得更远）：结论必须**不变** —— 它压根不看距离
    "单点-各向异性-远/none/h0/m1/o0",
    // ↓ **反证边界**：2 点圈是 **1 段**、**能**命中 ⇒ 走「兜底」那条日志，**不是**漏档。
    //   ⚠ 我第一版注释写「2 点共线……同样恒不命中」是**错的**，实测打脸（结果是 L/h1）。
    //   真值只有一条：**0 段**才让 `anisoDistanceToPolygon` 恒给 `Infinity`。
    "2点共线-各向异性/L/h1/m0/o0",
    // ↓ 退化圈与正常圈并存、正常圈**命中** ⇒ 退化那个走未命中路，仍须留痕
    "单点+正常圈-命中正常/big/h0/m1/o0",
    // ↓ 改前就有的那条「兜底」日志：单点圈在**标量**容差下是命中的
    "单点-标量-命中/L/h1/m0/o0",
    // ↓ 以下两档是**不误报**：非退化圈**一条日志都不许有**
    "正常圈-未命中-各向异性/none/h0/m0/o0",
    "正常圈-命中/big/h0/m0/o0",
    // ↓ 正常圈命中 + 另有单点圈未命中 ⇒ 只该有**漏档**那一条，不该有「兜底」那一条
    "正常圈命中+单点未命中/big/h0/m1/o0",
];

/// G3 判据 `lasso_degenerate_miss_log_pinned` 的**判定**部分（与回填解耦）。
///
/// ── 这条在钉什么（总监 07:0x 派下的 P1）──────────────────────────────
/// `hit.ts::pickLassoAt` 的「未命中」那条路原来是一个**裸 `continue`**，
/// 位置在退化计数**之前** ⇒ 最极端的退化圈（`poly.length === 1`）在各向异性分支下
/// 恒 `near === false` ⇒ 每次都被丢掉，而退化计数**一次都没被加过**
/// ⇒ **日志不响、现象全无**。D6 要求「静默失效若连痕迹都不留，门槛定错 /
/// 数据源出问题时就永远查不出来」，而退化兜底存在的理由恰恰是
/// 「别让用户画的残影永远点不到、连删都删不了」——最该被看见的就是这一族。
/// 修法**只补痕迹**：`best` / `fallback` 的选择与改前**逐字等价**。
///
/// ⛔ **本判据刻意不覆盖**：1 点圈**该不该可命中**（那会**改变命中语义**，
///   属产品决定，已由总监判为 **P2 显式挂起**）。这里只钉「它有没有留痕」。
///
/// ── 为什么必须**观测日志**而不是返回值 ─────────────────────────────────
/// 命中语义一个字没动 ⇒ **改前改后返回值完全相同**。
/// ⇒ 任何只观测返回值的判据都会**恒绿**，等于没钉。
///
/// ── 为什么必须同时钉「不误报」的一面 ─────────────────────────────────
/// 只钉「该响的时候响了」⇒ 把 `degenerateMiss` 无脑写成 `+1` 也能全绿。
/// `pureNonDegenerateLogs` 那一维就是为这件事存在的：两档**纯非退化**圈必须零日志。
/// W2-2 · 2026-10-03 · 学习区列表页（`Study.ts`）导入**部分成功**的运行时判定。
///
/// ── 为什么要有它（它与 `study_import_honesty_tests` 的分工）────────────────
/// `study_import_honesty_tests`（`#[cfg(test)]`）**读源码**，钉「补做循环在 `finally` 之后」
/// 与「部分成功分支插值真实份数」；它**看不见运行时**。
/// 本函数吃的是**前端探针在真机上跑出来的 DOM 事实**，补两处源码判据够不到的地方：
///   ① 文案**真的**落到状态栏上（源码里写了 ≠ 用户看得见）；
///   ② `busy` **真的**释放了 —— 这是源码判据完全没覆盖的一条，而它最狠：
///      `busy` 一旦泄漏，这张页面**从此再也不接受任何导入**，
///      用户只看到一行「上一次导入还没完成，请稍候…」，而「稍候」永远不会结束。
///
/// ── 口径：三个数都是**钉死的具体值**，不是下界（D88）────────────────────
///   探针注入「第 1 份成功、第 2 份抛错」⇒ 成功份数必须**恰好 1**、失败起点**恰好第 2 份**。
///   写成 `>= 1` 会让「多报了几份」也过 —— 而那正是本条要抓的病。
///
/// ── ⚠ 2026-12-07 · i18n：判的是**数字**，不是**文案** ──────────────────────
/// 从前这三个字段由探针拿**中文正则**去 `statusText` 里抠（`/已导入\s*(\d+)\s*份/`、
/// `/第\s*(\d+)\s*份起失败/`、`/还没完成/`）。状态文案是**翻译过的句子** —— 英文
/// `Imported 1; failed from number 2: …`、日语、韩语、德语… 一个都匹配不上 ⇒
/// `partialCount/failFromIndex` 恒 null、`retryAccepted` 恒 true ⇒
/// **非中文界面下本条恒红**，而产品在那些界面上同样诚实。那是量具在量语种。
/// 现在 `Study.setStatus()` 把同样的事实写进 `data-imported / data-failed-from /
/// data-busy-rejected`，探针只读结构化值；`statusText` 降级成**诊断信息**（只在
/// 判红时给人看），不再参与判定。
fn study_import_partial_failure_is_honest(v: &serde_json::Value) -> (bool, String) {
    const WANT_SUCCESS_COUNT: u64 = 1;
    const WANT_FAIL_FROM: u64 = 2;

    if let Some(e) = v.get("error").and_then(|x| x.as_str()) {
        if !e.is_empty() {
            return (
                false,
                format!("探针自身报错（**不是**页面不诚实）：{e}\n\
                 ⚠ 修法在 `selftest/study.ts::probeStudyImportPartial`，不要去改 Study.ts"),
            );
        }
    }
    let partial = v.get("partialCount").and_then(|x| x.as_u64());
    let fail_from = v.get("failFromIndex").and_then(|x| x.as_u64());
    let is_err = v.get("statusIsError").and_then(|x| x.as_bool()).unwrap_or(false);
    let written = v.get("statusWritten").and_then(|x| x.as_bool()).unwrap_or(false);
    let retry_ok = v.get("retryAccepted").and_then(|x| x.as_bool()).unwrap_or(false);
    let status = v.get("statusText").and_then(|x| x.as_str()).unwrap_or("");
    let retry_status = v.get("retryStatusText").and_then(|x| x.as_str()).unwrap_or("");

    // 反恒真：状态栏里必须**真的**多了一条非空文案，否则下面全是空谈。
    // ⚠ 这条查的是「有没有写出东西」，与语种无关；它以前查的是文案里有没有
    //   中文关键词（`不存在|找不到|…`），而那串关键词在非中文界面天然不存在，
    //   更糟的是 `{e}` 本身跟着 **Windows 的 UI 语言**走（en-US 上是
    //   `The system cannot find the path specified`）⇒ 同一份代码在两台机器上判出相反结论。
    if !written {
        return (
            false,
            format!("状态栏里什么都没有（探针写不进去，或页面压根没更新状态）⇒ 这次**没观测到**任何东西。\n\
             文案：{status:?}\n\
             ⚠ 这一条不许当成「页面诚实」——它只说明**这次没观测到**（D13）。"),
        );
    }

    let mut why: Vec<String> = Vec::new();
    if !is_err {
        why.push("失败后状态栏**没有**进入 error 态（用户看不出这次导入失败了）".into());
    }
    match partial {
        Some(n) if n == WANT_SUCCESS_COUNT => {}
        Some(n) => why.push(format!("状态栏说成功 {n} 份（须恰好 {WANT_SUCCESS_COUNT}）")),
        None => why.push(
            "状态栏**读不出**「已导入 N 份」⇒ 它很可能一律说了「导入失败」".into(),
        ),
    }
    match fail_from {
        Some(n) if n == WANT_FAIL_FROM => {}
        Some(n) => why.push(format!("状态栏说第 {n} 份起失败（须恰好第 {WANT_FAIL_FROM} 份）")),
        None => why.push("状态栏**读不出**「第 N 份起失败」".into()),
    }
    if !retry_ok {
        why.push(
            "失败后再导一次**被挡在门外**（`busy` 没释放）\
             ⇒ `busy` 泄漏了，这张页面从此再也不接受任何导入"
                .into(),
        );
    }

    if why.is_empty() {
        (
            true,
            format!(
                "真故障（第 1 份真导入成功 / 第 2 份文件不存在）后：\
                 成功 {WANT_SUCCESS_COUNT} 份 / 第 {WANT_FAIL_FROM} 份起失败 / error 态 ✓ / \
                 再导一次已被受理 ⇒ 状态栏与真实结果一致，busy 已释放"
            ),
        )
    } else {
        (
            false,
            format!(
                "✗ {}\n   实际状态文案：{status:?}\n   重试后文案：{retry_status:?}",
                why.join("\n   ✗ ")
            ),
        )
    }
}


fn lasso_degenerate_miss_log_pinned(v: &serde_json::Value) -> (bool, String) {
    const WANT_CASES_COUNT: u64 = 8;
    const WANT_PURE_COUNT: u64 = 2;
    const WANT_PURE_LOGS: &str = "000;000"; // 两档纯非退化圈：h/m/o 全为 0
    let cases_count = v.get("casesCount").and_then(|x| x.as_u64()).unwrap_or(0);
    let pure_count = v
        .get("pureNonDegenerateCount")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let pure_logs = v
        .get("pureNonDegenerateLogs")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    let miss_only_single = v
        .get("missOnlySinglePoint")
        .and_then(|x| x.as_bool())
        .unwrap_or(false);
    let cases_str = v.get("cases").and_then(|x| x.as_str()).unwrap_or("");
    let got: Vec<&str> = if cases_str.is_empty() {
        Vec::new()
    } else {
        cases_str.split(';').filter(|s| !s.is_empty()).collect()
    };

    // 逐档**按序**比对 —— 顺序被打乱也要被抓（zip 天然覆盖）
    let first_mismatch = got
        .iter()
        .zip(WANT_LASSO_DEGENERATE_CASES.iter())
        .enumerate()
        .find(|(_, (g, w))| g != w)
        .map(|(i, (g, w))| format!("第{}档 got={g} want={w}", i + 1));
    let missing = WANT_LASSO_DEGENERATE_CASES.len().saturating_sub(got.len());
    let extra = got.len().saturating_sub(WANT_LASSO_DEGENERATE_CASES.len());

    let ok = cases_count == WANT_CASES_COUNT
        && pure_count == WANT_PURE_COUNT
        && pure_logs == WANT_PURE_LOGS
        && miss_only_single
        && first_mismatch.is_none()
        && missing == 0
        && extra == 0;

    (
        ok,
        format!(
            "档数={cases_count}（须 {WANT_CASES_COUNT}）；纯非退化档={pure_count}（须 {WANT_PURE_COUNT}）、\
其日志「{pure_logs}」（须「{WANT_PURE_LOGS}」——非退化圈必须零日志）；\
漏档只发生在 0 段那一族={miss_only_single}（须 true）；清单实到 {} 档、缺 {missing} 档、多 {extra} 档；\
首个不符={}。\n\
⚠ 这条红了通常意味着有人把 P1 的痕迹删掉了（把未命中那个裸 continue 改回去），\
或给非退化圈误加了日志。⛔ 它**不**管「1 点圈该不该可命中」—— 那是 P2，属产品决定。",
            got.len(),
            first_mismatch.clone().unwrap_or_else(|| "无".to_string()),
        ),
    )
}


/// 自检主流程（由 main.rs 在 KMP_STUDY_SELFTEST=1 时于独立线程调用）。
pub fn run_study_selftest(app: tauri::AppHandle) {
    use std::sync::atomic::Ordering;

    // ── 自检必须把**派生缓存**也一起隔离（P2 修，源自一次真实误判）──────────
    // 样例文档落在 `%TEMP%\kmp-study-st`，但 `pages_cache` 与 `ocr::cache` 的根
    // 默认是 **app_data** ⇒ 自检每跑一次，就往用户的**真实缓存目录**里留下一份
    // 「夹具文档的页面位图 + OCR 页」。
    //
    // ⚠ 后果不只是垃圾：那份夹具 PDF **原生有文字层**，却因为"有一张位图"
    //   被阅读页判成扫描件 ⇒ 改从（几乎为空的）OCR 缓存取文字层
    //   ⇒ **G3 的 5 条 PDF 判据全红**（「pdf 锚点 0 != Unit 21」）。
    //   修法是两层的：① 阅读页的入口条件改成固有属性（`isScan`）；
    //   ② 就是这里 —— 让自检**不再往真实目录里写**，从源头断掉这类耦合。
    //
    // ⚠ 这两个变量是**进程级**的，而自检就跑在真实 app 进程里 ——
    //   与既有 `KMP_VAULT_ROOT` 的处置一致（只在 `KMP_STUDY_SELFTEST=1` 时发生）。
    std::env::set_var("KMP_STUDY_PAGES_ROOT", study_root().join("pages"));
    std::env::set_var("KMP_STUDY_OCR_ROOT", study_root().join("ocr"));
    // 重构步骤 3：批注侧车同样是**派生数据**，自检必须隔离 —— 否则每跑一次
    // 就往用户真实的 `app_data/study-annot` 里留下一份「夹具文档的批注」。
    std::env::set_var("KMP_STUDY_ANNOT_ROOT", study_root().join("annot"));

    let mut entries: Vec<vault_io::SelftestEntry> = Vec::new();

    let docs = match write_fixtures() {
        Ok(d) => d,
        Err(e) => {
            log(&format!("[STUDY][selftest] 样例生成失败: {e}"));
            return;
        }
    };
    log(&format!(
        "[STUDY][selftest] 样例已生成 {} 份于 {}",
        docs.len(),
        fixtures_dir().display()
    ));

    STUDY_SELFTEST_ACTIVE.store(true, Ordering::SeqCst);
    // 开场清扫：摘掉上一轮泄漏在真实 vault 里的夹具卡（幂等，抗写卡异步竞态）。
    // 开场清扫：摘掉上一轮泄漏在真实 vault 里的夹具卡（幂等，抗写卡异步竞态）。
    explain::sweep_selftest_fixture_rows();


    // ── 批 S4-7b · 区域解释替身（同样只在自检期间在岗）────────────────────
    // 不装的话，点一块图会真的走视觉模型：既联网、又慢、结果不确定，
    // 而且它一旦返回合法卡片就会**写进用户 vault**（与 S4-7 的 D1 同一个坑）。
    explain::selftest_install_region_stub();
    log("[STUDY][selftest] 已装区域解释替身（S4-7b）");

    let _ = app.emit("study-ui-selftest", serde_json::json!({ "docs": docs }));

    // 等前端回填（渲染 6 份文档含 pdf.js 逐页渲染 + 批7 阅读页探针，给足时间）
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    let ui = loop {
        {
            if let Ok(g) = result_slot().lock() {
                if !g.is_null() {
                    break g.clone();
                }
            }
        }
        if std::time::Instant::now() > deadline {
            log("[STUDY][selftest] 前端回填超时（120s）");
            break serde_json::Value::Null;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    };

    if ui.is_null() {
        entries.push(vault_io::SelftestEntry {
            name: "study_render_all_formats".into(),
            passed: false,
            detail: "前端回填超时，未取到任何渲染结果".into(),
        });
        finish(entries, Vec::new(), true);
        return;
    }

    let rows = ui.get("rows").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let by_name = |n: &str| -> Option<serde_json::Value> {
        rows.iter().find(|r| r.get("name").and_then(|v| v.as_str()) == Some(n)).cloned()
    };

    // ── ④-2（T29）· PDF 能力是否可用 —— 决定"平板不支持 PDF"这一片判据记 N/A 还是 FAIL ──
    // 背景（T27）：探针把 lasso / region_menu / card / bitmap / annot 全部锚在 PDF 夹具上
    //（study.ts:1564-1641），而平板 WebView 116 渲染不出 PDF（T11/T21§3.3）⇒ 这一大片判据
    // 以 FAIL 出现，与"真回归"不可分辨。收尾时把**因缺 PDF 而红**的判据改记 N/A（口径止血；
    // ④-1 换基底才是根治）。
    // 检测源：pdf 那行的渲染结果 —— renderDoc 对 PDF 抛能力错误 ⇒ row.error 非空 ⇒ 判"无 PDF"。
    // 另给一个确定性开关：`KMP_STUDY_FORCE_NO_PDF=1` 强制按"无 PDF"处理，让桌面也能复测 N/A 分支
    //（造红用，见 §⑤；生产/桌面默认不设此变量 ⇒ 行为不变）。
    let pdf_rendered_ok = match rows
        .iter()
        .find(|r| r.get("format").and_then(|v| v.as_str()) == Some("pdf"))
    {
        None => false, // 报告里没有 pdf 行 = 压根没渲染出来
        Some(r) => match r.get("error").and_then(|v| v.as_str()) {
            Some(e) => e.trim().is_empty(), // 有非空 error ⇒ 渲染失败
            None => true,                   // 无 error ⇒ 渲染成功
        },
    };
    let pdf_available = pdf_rendered_ok && std::env::var("KMP_STUDY_FORCE_NO_PDF").is_err();

    // ── 判据1：片段命中率（100 段 × 10 字，≥ 99）──
    let mut worst: Option<(String, usize, usize)> = None;
    let mut missing_ref: Vec<String> = Vec::new();
    for d in &docs {
        // 三类样例**不能**进本判据，否则会以"永远红"的形式把真信号淹掉：
        //   · 图片 —— 没有文字层，T_ref 与 T_dom 都是空串；
        //   · 0 字节文件 —— T_ref 为空 ⇒ 片段总数 0 ⇒ `total == 100` 恒不成立，
        //     它会被判成"命中 0/0，未达 99"（实测第一版正是这样：11 条里唯一一条 FAIL）。
        //   · **辅助样例**（重构步骤 6）—— 含 `$..$` 公式，渲染成 KaTeX 后 T_dom 里
        //     不再有那串字（详见 `SampleDoc::aux`），抽到它必掉。
        // 它们的"渲染出来了吗"分别由判据4 的 `imgOk` 与空态断言覆盖。
        if d.format == "image" || d.empty || d.aux {
            continue;
        }
        let t_ref = match parse::extract_text(Path::new(&d.path)) {
            Ok(t) => t,
            Err(e) => {
                missing_ref.push(format!("{}: {e}", d.name));
                continue;
            }
        };
        let row = match by_name(&d.name) {
            Some(r) => r,
            None => {
                missing_ref.push(format!("{}: 前端无结果", d.name));
                continue;
            }
        };
        if let Some(err) = row.get("error").and_then(|v| v.as_str()) {
            missing_ref.push(format!("{}: 渲染报错 {err}", d.name));
            continue;
        }
        let t_dom = row.get("text").and_then(|v| v.as_str()).unwrap_or("");
        let (hits, total) = parse::hit_count(&t_ref, t_dom, 100, 10);
        let ok = total == 100 && hits >= 99;
        if !ok || worst.as_ref().map(|(_, h, _)| hits < *h).unwrap_or(true) {
            worst = Some((d.name.clone(), hits, total));
        }
        entries.push(vault_io::SelftestEntry {
            name: format!("study_hit_rate[{}]", d.format),
            passed: ok,
            detail: format!("{}：命中 {hits}/{total}（门槛 99/100）", d.name),
        });
    }
    if !missing_ref.is_empty() {
        entries.push(vault_io::SelftestEntry {
            name: "study_ref_text_available".into(),
            passed: false,
            detail: missing_ref.join("；"),
        });
    }
    let _ = worst;

    // ── 判据2：PDF 页数一致 ──
    if let Some(d) = docs.iter().find(|d| d.format == "pdf") {
        let meta_pages = parse::extract_meta(Path::new(&d.path)).ok().and_then(|m| m.pages);
        let ui_pages = by_name(&d.name)
            .and_then(|r| r.get("pages").and_then(|v| v.as_u64()))
            .map(|v| v as u32);
        entries.push(vault_io::SelftestEntry {
            name: "study_pdf_page_count".into(),
            passed: meta_pages.is_some() && meta_pages == ui_pages,
            detail: format!("后端页数={meta_pages:?} 前端 numPages={ui_pages:?}（须相等且非空）"),
        });

        // ── 判据2 附：worker 落在降级链哪一级（开工指令 §二 高危① 要求"记录每级结果"）──
        //   `same-origin-url` = 级①（同源 ?url worker，CSP 未放宽）；`main-thread` = 级②。
        //   断言"必须是这两者之一"而不是写死"必须是级①"：级② 也是本批允许的达标路径，
        //   写死会让断言在合法降级时变假红。真正要挡住的是**取值异常**（空串/未知值），
        //   那意味着探测逻辑坏了、而 PDF 可能只是碰巧画出来了。
        let (mode, reason) = by_name(&d.name)
            .map(|r| {
                (
                    r.get("workerMode").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    r.get("workerReason").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                )
            })
            .unwrap_or_default();
        entries.push(vault_io::SelftestEntry {
            name: "study_pdf_worker_level".into(),
            passed: mode == "same-origin-url" || mode == "main-thread",
            detail: format!("降级链落在 {mode:?}（须为 same-origin-url/级① 或 main-thread/级②）：{reason}"),
        });
    }

    // ── 判据3：docx 表格与图片在位 ──
    if let Some(d) = docs.iter().find(|d| d.format == "docx") {
        let meta = parse::extract_meta(Path::new(&d.path)).ok();
        let want_tbl = meta.as_ref().and_then(|m| m.tables).unwrap_or(0);
        let want_img = meta.as_ref().and_then(|m| m.images).unwrap_or(0);
        let row = by_name(&d.name).unwrap_or(serde_json::Value::Null);
        let got_tbl = row.get("tables").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let got_img = row.get("images").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        entries.push(vault_io::SelftestEntry {
            name: "study_docx_tables_in_place".into(),
            passed: want_tbl > 0 && got_tbl >= want_tbl,
            detail: format!("原 docx 表格={want_tbl} 渲染后 DOM table={got_tbl}（须 ≥）"),
        });
        entries.push(vault_io::SelftestEntry {
            name: "study_docx_images_in_place".into(),
            passed: want_img > 0 && got_img >= want_img,
            detail: format!("原 docx 图片={want_img} 渲染后 DOM img={got_img}（须 ≥）"),
        });
    }

    // ── 判据4：5 种格式都渲染出非空内容 ──
    let mut nonempty_bad: Vec<String> = Vec::new();
    for d in &docs {
        if d.empty {
            continue;
        }
        let row = match by_name(&d.name) {
            Some(r) => r,
            None => {
                nonempty_bad.push(format!("{}: 无结果", d.name));
                continue;
            }
        };
        if row.get("error").and_then(|v| v.as_str()).is_some() {
            nonempty_bad.push(format!("{}: 报错", d.name));
            continue;
        }
        let ok = if d.format == "image" {
            // 图片的"非空"= 有 img 且已解码出像素（naturalWidth>0）
            row.get("imgOk").and_then(|v| v.as_bool()).unwrap_or(false)
        } else {
            row.get("text").and_then(|v| v.as_str()).map(|t| !t.trim().is_empty()).unwrap_or(false)
        };
        if !ok {
            nonempty_bad.push(format!("{}: 渲染为空", d.name));
        }
    }
    entries.push(vault_io::SelftestEntry {
        name: "study_all_formats_nonempty".into(),
        passed: nonempty_bad.is_empty(),
        detail: if nonempty_bad.is_empty() {
            "5 种格式（pdf/docx/md/html/txt）+ 图片均渲染出非空内容".into()
        } else {
            nonempty_bad.join("；")
        },
    });

    // ── 判据4 附：0 字节 txt → 空态、不报错、不出现任何非空数字 ──
    if let Some(d) = docs.iter().find(|d| d.empty) {
        let row = by_name(&d.name).unwrap_or(serde_json::Value::Null);
        let err = row.get("error").and_then(|v| v.as_str());
        let text = row.get("text").and_then(|v| v.as_str()).unwrap_or("");
        let digits = text.chars().filter(|c| c.is_ascii_digit()).count();
        entries.push(vault_io::SelftestEntry {
            name: "study_empty_txt_renders_empty_state".into(),
            passed: err.is_none() && text.trim().is_empty() && digits == 0,
            detail: format!(
                "0 字节 txt：报错={:?} 文字长度={} 数字字符数={digits}（须无报错、无文字、无数字）",
                err,
                text.trim().len()
            ),
        });
    }


    // ─────────────────────────────────────────────────────────
    // 批5 · G3 自检四项（公式渲染）
    // ─────────────────────────────────────────────────────────
    //
    // 四项里两项要看 DOM（`card_math_rendered` / `image_formula_latex_optin`）——
    // 判定仍按批3/批4 的分工：**前端只渲染并回填，判定在 Rust**（`ui.formula`）。
    // 为什么不在前端就地判：前端若自己写一遍"有没有 .katex"，两处漂移时
    // 自检会"绿着报错"（批3 文件头同一理由）。

    let formula_probe = ui.get("formula").cloned().unwrap_or(serde_json::Value::Null);
    let f_bool = |k: &str| formula_probe.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let f_u64 = |k: &str| formula_probe.get(k).and_then(|v| v.as_u64()).unwrap_or(0);

    // ── G3 ①：卡片公式 KaTeX 渲染（S5-1）──
    // 判据三条一起守：① 行内 `$x^2$` 与独立行 `$$E=mc^2$$` **都**产出 `.katex`；
    // ② 代码块里的 `$` **不得**被排版成公式（`katexInCode` 必须 0，否则"价格 $5 到 $10"
    //    会被当成数学，模型输出里带代码块时尤其明显）；③ 本批**没有**打开 `html:false`：
    //    正文里的裸 `<img onerror>` 既不能成真元素，也必须仍以转义文本形式可见。
    {
        let katex = f_u64("katexCount");
        let display = f_u64("katexDisplayCount");
        let in_code = f_u64("katexInCode");
        let raw_img = f_bool("rawImgCreated");
        let escaped = f_bool("rawHtmlEscaped");
        entries.push(vault_io::SelftestEntry {
            name: "card_math_rendered".into(),
            passed: katex >= 2 && display >= 1 && in_code == 0 && !raw_img && escaped,
            detail: format!(
                ".katex={katex}（须≥2：行内+独立行）、.katex-display={display}（须≥1）；\
                 代码块内公式={in_code}（须0）；裸 HTML 未成元素={} 且被转义={escaped}（须均真）",
                !raw_img
            ),
        });
    }

    // ── G3 ②：图片公式才有「转为 LaTeX」入口（S5-3）──
    // 两个方向都要断：图片公式卡**必须有且可点**；文字卡**必须没有** ——
    // 只断前者的话，一个"所有卡片都长按钮"的实现照样绿，而那正是要挡的假绿。
    {
        let text_btn = f_bool("textCardHasButton");
        let img_btn = f_bool("imageCardHasButton");
        let enabled = f_bool("imageCardButtonEnabled");
        entries.push(vault_io::SelftestEntry {
            name: "image_formula_latex_optin".into(),
            passed: !text_btn && img_btn && enabled,
            detail: format!(
                "文字卡有按钮={text_btn}（须假）；图片公式卡有按钮={img_btn} 且可点={enabled}（须均真）"
            ),
        });
    }

    // ── G3 ④：`html_import_sanitizes`（★ `sanitizeHtml` 的**行为**覆盖 · 此前为零）──
    //
    // ⚠ 为什么这条与已有的 `study_html_sanitize_tests`（判据，结构层）**不是一回事**：
    //   判据能证明「`DROP_TAGS` 里有 `FORM`」，
    //   **证明不了「喂进去一个 `<form>` 它真的不见了」** —— 前者是文本，后者是行为（D50 主面）。
    //
    // ⚠ 为什么按「**净化后重新解析的结构**」断，而不是「输出里有没有这个串」——
    //   实测（真 Chrome + 生产 `flow.ts` 本体）：喂 `<scr<script>ipt>alert(1)</script>`，
    //   输出是 `<scr<script>ipt&gt;window.__pwned=1</scr<script>`，
    //   **字面上仍含 `<script`**，但重新解析后是 **0 个 script 元素**
    //   （净化器走 `body.innerHTML` 往返，文本里的 `<` 被转义）。
    //   ⇒ 若按字面断，这条会**误红**，而且红得很有道理。
    //
    // ⚠ 反向也要断（防「全删了也算过」）：良性载荷的 `P,B,A,IMG` 与文本必须**原样留下**。
    selftest_html_import_sanitizes(&ui, &mut entries);

    // ── G3 ⑤：`lasso_branch_diff_pinned`（★ `pickLassoAt` **两条分支的差集** · 此前为零）──
    //
    // ⚠ 为什么这条与已有的 `lasso_hit_rules` **不是一回事、也不重复**：
    //   `lasso_hit_rules` 钉的是**标量分支**的既有真值表（一个字节都不动它）；
    //   这里钉的是**两条分支在哪里不一样**——而 `hit.ts` 原来把后者写成「逐位等价」，
    //   该说法已实测证伪（提交 `0e7401b`：400000 组里 36.4% 逐位不等）。
    //   ⇒ 「差集表」是注释里的一句断言，必须有机器钉着，否则又是 D4 说的那种假注释。
    //
    // ⚠ 本判据**覆盖不到**第三族（`|d-t| ≲ 3 ulp` 的判定窗口）——自然坐标落不进那个窗口。
    //   那一族由 `hit.ts` 注释里 72 万组 ulp 对拍负责，**不假装在这里覆盖**。
    selftest_lasso_branch_diff_pinned(&ui, &mut entries);

    // ── G3 ⑥：`lasso_degenerate_miss_log_pinned`（★ P1 · 退化圈的**静默漏档**）──
    //
    // ⚠ 为什么这条与上面那条**互不覆盖**：
    //   `lasso_branch_diff_pinned` 钉的是**返回值**（哪一格两条分支不一样）；
    //   这条钉的是**那两条日志出不出现**。P1 **只补痕迹、不改命中语义**
    //   ⇒ 改前改后返回值完全相同 ⇒ 只观测返回值的判据**恒绿**，等于没钉。
    //
    // ⚠ 这条是**接线**：payload 少 `degenerateLog` 这个键，Rust 侧读到的是
    //   「探针没回填」而不是「漏档日志没了」——两者修法完全不同，别混。
    selftest_lasso_degenerate_miss_log_pinned(&ui, &mut entries);

    // ── G3 ⑦：`study_import_partial_failure_is_honest`（W2-2 · 2026-10-03）──
    //
    // ⚠ 为什么这条**不是** `study_import_honesty_tests` 的重复：
    //   那一组（`#[cfg(test)]`）**读源码**，钉的是「补做循环在 `finally` 之后」
    //   与「部分成功分支插值了真实份数」；
    //   这条**跑真页面**（`Study.ts` 的 G3 覆盖此前为 **0**），钉的是**运行时**两件事：
    //     ① 注入「第 2 份导入抛错」后，状态文案必须**如实**说「已导入 1 份、第 2 份起失败」；
    //     ② `busy` 必须**已释放** —— 再导一次要被受理。
    //   ② 是源码判据**完全没覆盖**的：它既不在 `try` 也不在 `catch` 的字面上，
    //   只看「`busy = false` 待在 `finally` 里」⇒ 一旦被挪出去，页面**永久拒绝导入**，
    //   而用户只看到一行「上一次导入还没完成，请稍候…」，永远等不到「稍候」结束。
    //
    // ⚠ **反恒真**（D4）：`importCalled` 必须真的驱动到导入，否则「文案诚实」会
    //   在探针压根没跑起来时也成立。三个数都是**钉死的具体值**，不是下界。
    selftest_study_import_partial_failure_is_honest(&ui, &mut entries);

    // ── G3 ③：转一次永久缓存（S5-4）—— 断言**模型调用增量 0** ──
    // 走**生产实现** `DbLatexCache`（V13 表）而不是内存替身：本项要证明的是
    // "在真实运行的 app 里，第二次点击不会再花一次钱"，只有真表能证明跨调用持久。
    // 用固定探针图 + 开跑前清键 ⇒ 起点确定（首次必 miss）；跑完再清，不留残渣。
    //
    // ⚠ 视觉侧**故意**用可计数的 `StubVisionLatex`：① 自检不得发网络请求（硬约束2）；
    //   ② 判据问的是"调用了几次"，真实通道无法计数。缓存侧与视觉侧各自用"能证明该条
    //   判据的那一个实现"，是这一项唯一诚实的组合方式。
    selftest_image_formula_cache_hit(&ui, &mut entries);

    // ── G3 ④：设置项注册（S5-5）──
    //
    // ★ 2026-11-16：原先这里调 `selftest_study_formula_latex_setting`，断言
    //   `study_formula_latex`「在白名单里、默认 on_demand、非法值被拒」。
    //   那个字段是**零读取者**的假开关，已被 master 拍板整项删除 —— 断言对象不存在了。
    //   这里改成验一件仍然成立、且更该守的事：**删掉的假字段不许回到白名单**。
    //   （与 settings.rs 的 `removed_dead_fields_never_come_back` 同口径，
    //     一个在单测层、一个在运行期自检层。）
    {
        let dead = ["wordnet_enabled", "theme", "ui_language", "model_provider", "study_formula_latex"];
        let came_back: Vec<&str> = dead
            .iter()
            .copied()
            .filter(|f| crate::settings::SETTINGS_WHITELIST.contains(f))
            .collect();
        let ok = came_back.is_empty();
        entries.push(vault_io::SelftestEntry {
            name: "G3-④ 假设置字段已删除".into(),
            passed: ok,
            detail: format!(
                "已删字段不许回白名单；回魂的={:?}；白名单共 {} 项",
                came_back,
                crate::settings::SETTINGS_WHITELIST.len()
            ),
        });
        log(&format!(
            "[G3][④] 假设置字段已删除 came_back={:?} → PASS={}",
            came_back, ok
        ));
    }

    // ─────────────────────────────────────────────────────────
    // 批7 · G3 自检七项（阅读页：可点 / 无溢出 / 映射正确 / PDF 热区 / 文字层不搬页 / 抽屉降级 / 幂等）
    // ─────────────────────────────────────────────────────────
    //
    // 判定分工与批3/批4/批5 相同：**前端只渲染并回填，判定在 Rust**。
    // 本批新增的一层理由：S7-1b（映射正确）**只能**在真 DOM 上测 ——
    // 映射的输入之一是渲染结果（T_dom），Rust 侧根本没有它。
    // 若前端自己就地判"命中率"，两处漂移时自检会"绿着报错"（批3 文件头同一理由）。
    //
    // ⚠ 命名口径（§八.1）：本批之后「G3」只指**真机自检项**，`#[test]` 一律叫 G2。
    //   故本块六项全进真机自检。§四 表把"映射准确率""点击幂等"列在 G2 名下，
    //   但两者的输入都含 DOM（T_dom / 右栏卡片数），物理上不可能做成纯 `#[test]`
    //   —— 与 §八.1 为"端到端点击"给出的理由完全同源，故一并落在本块，并在证据 §6 说明。
    {
        let reader = ui.get("reader").cloned().unwrap_or(serde_json::Value::Null);
        let rd_docs: Vec<serde_json::Value> = reader
            .get("docs")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let layout = reader.get("layout").cloned().unwrap_or(serde_json::Value::Null);

        let num = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_u64());
        let sval = |v: &serde_json::Value, k: &str| {
            v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
        };
        let bval = |v: &serde_json::Value, k: &str| {
            v.get(k).and_then(|x| x.as_bool()).unwrap_or(false)
        };

        // ── G3 ②：`reader_no_overflow`（S7-1③）──
        // 判据是 `scrollWidth <= clientWidth`：右侧多出 360px 卡片位后，正文里的
        // `<pre>`/长表格最容易把整行撑破（`min-width:0` 就是为它准备的）。
        // 有溢出时 `scrollWidth > clientWidth` —— 用户看到的是"卡片位被挤出可视区"。
        {
            let mut bad: Vec<String> = Vec::new();
            let mut rows_txt: Vec<String> = Vec::new();
            for d in &rd_docs {
                let fmt = sval(d, "format");
                let ov = d.get("overflow").cloned().unwrap_or(serde_json::Value::Null);
                let sw = num(&ov, "scrollWidth").unwrap_or(0);
                let cw = num(&ov, "clientWidth").unwrap_or(0);
                rows_txt.push(format!("{fmt} {sw}/{cw}"));
                if cw == 0 {
                    bad.push(format!("{fmt}: clientWidth=0（布局没发生，判据无意义）"));
                } else if sw > cw {
                    // 指名是谁撑破的（前端回填 `widest` = 最宽的前 5 个后代）。
                    // 没有它，失败详情只有两个数字，排查要从头再来一遍。
                    let ws = d.get("widest").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                    let who = if ws.is_empty() {
                        "未回填最宽元素".to_string()
                    } else {
                        ws.iter()
                            .map(|w| {
                                format!(
                                    "d{} <{} class=\"{}\"> {}/{}",
                                    num(w, "depth").unwrap_or(0),
                                    sval(w, "tag"),
                                    sval(w, "cls"),
                                    num(w, "scrollWidth").unwrap_or(0),
                                    num(w, "offsetWidth").unwrap_or(0)
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(" | ")
                    };
                    // 批 1b：锚点叠加层已删 ⇒ 详情里不再有 anchorsOutsideLayer/outsideShape，
                    // 只留「是谁撑破的」（页宽 + 最宽的前 5 个后代）—— 判据本身（sw ≤ cw）不变。
                    bad.push(format!(
                        "{fmt}: scrollWidth {sw} > clientWidth {cw}（pageWidth={}；{who}）",
                        num(d, "pageWidth").unwrap_or(0)
                    ));
                }
            }
            entries.push(vault_io::SelftestEntry {
                name: "reader_no_overflow".into(),
                passed: !rd_docs.is_empty() && bad.is_empty(),
                detail: if bad.is_empty() {
                    format!("正文区 scrollWidth/clientWidth：{}（须 ≤）", rows_txt.join("、"))
                } else {
                    bad.join("；")
                },
            });
        }

        // ── G3 ⑥：`reader_float_card_is_fixed`（原 `reader_drawer_downgrade`）──
        //
        // 2026-10-22 改造：右栏 / 抽屉删掉，卡片改成页面正中的浮层（master 拍板 6
        // 「窄屏抽屉布局直接删掉」）。于是原来那三条（阈值函数 / 真实布局切抽屉 /
        // 抽屉下无溢出）**测的对象已经不存在**，整条判据替换成浮层的几何不变量：
        //
        //   ① 浮层根的 `position` 必须是 `fixed` —— 这是"卡片不随正文滚动"的机理；
        //   ② 浮层根**不能**是 `.reader__doc-scroll` 的后代 —— `fixed` 元素落在
        //      `overflow: clip` 的滚动容器里会被**裁掉**（样式照样是 fixed，
        //      所以只断 ① 会假绿）；
        //   ③ 浮层要覆盖住可视区（`inset:0`）—— 否则"页面正中"摆不住。
        //
        // ⚠ 为什么不用"滚一下看位置变没变"：离屏自检宿主里
        //   `scrollHeight == clientHeight` 滚不动（钉了 cell / `.reader` / `.reader__main`
        //   / 滚动容器自己四处高度都无效），那条行为判据在自检里**永远绿**。
        //   详见 `study.ts` 里 G5② 的长注释（三次踩坑记录）。
        {
            let is_fixed = bval(&layout, "cardIsFixed");
            let outside = bval(&layout, "cardOutsideScroller");
            let covers = bval(&layout, "cardCoversViewport");
            let diag = sval(&layout, "cardDiag");
            entries.push(vault_io::SelftestEntry {
                name: "reader_float_card_is_fixed".into(),
                passed: is_fixed && outside && covers,
                detail: format!(
                    "浮层 position:fixed={is_fixed}（须真）、不在正文滚动容器内={outside}（须真）、\
                     覆盖可视区={covers}（须真）；{diag}"
                ),
            });
        }

        // ── G3 ⑥′：`reader_toolrail_sticky`（2026-10-22 · master 第 7 条；
        //    2026-11-19 · master 追加「工具栏紧贴上框，不要留空隙」）──
        //
        // 原始拍板：「工具按键固定在搜索框位置，不随着文本滑动消失」+「只钉工具栏，
        // 文件名那一行让位给正文」。当时工具栏从 `.page-reader__head`（滚动容器**之外**）
        // 挪进 `.reader__doc-scroll` 的首行，靠 `position: sticky; top: 0` 贴住。
        //
        // ★ 2026-11-19 追加（master：「把学习区的工具栏移动到紧贴上框，不要留空隙」）：
        //   真机实测发现它吸顶后停在 y=76，而顶栏底是 52 —— 中间那 24px 是
        //   `.app-content` 的上内距（sticky 的 `top: 0` 贴的是**内边距盒子**）。
        //   于是工具栏改成 `.page-reader` 的第一行（排在文件名行之前），并给阅读页
        //   加 `.app-content--reader { padding-top: 0 }`。判据随之换成三条：
        //     ① `position: sticky` + `top: 0` —— 还是靠它"贴住"；
        //     ② 是 `.page-reader` 的直接子元素、且排在 `.page-reader__head` 之前 ——
        //        页面第一行 = 工具带（这一条替掉旧的"滚动容器直接子元素"）；
        //     ③ 实测贴住内容区顶边（`railRect.top - appRect.top <= 1`）—— 这一条
        //        才是 master 那句话本身。只断 ①② 会出现"结构对、缝还在"。
        //
        // ⚠ 为什么必须有这条：旧结构下"滚到第二屏就摸不到笔和套索"这件事，
        //   **全部既有度量都看不见** —— 元素在、尺寸正常、不溢出、对比度够、不重叠，
        //   而截图永远停在首屏。这是"存在但不可用"的典型。同理，"差 24px 的缝"
        //   也看不见：结构全对、能点能滚，只有拿尺子量才知道没贴住。
        {
            let sticky = bval(&layout, "toolrailSticky");
            let mut in_page = bval(&layout, "toolrailInPage");
            let mut flush = bval(&layout, "toolrailFlushTop");
            let gap = layout
                .get("toolrailGapPx")
                .and_then(|v| v.as_i64())
                .unwrap_or(-1);
            let diag = sval(&layout, "toolrailDiag");
            // 迁移期兼容：旧探针只回填 `toolrailInScroller`（滚动容器直接子元素）。
            // 那一口径在 2026-11-19 之后必然为假 —— 不认它，否则老数据会莫名其妙变红。
            if !in_page && bval(&layout, "toolrailInScroller") {
                in_page = true;
            }
            if !layout.get("toolrailFlushTop").is_some() {
                // 探针没回填几何（老前端产物）：只断前两条，别拿"取不到"当失败。
                flush = sticky && in_page;
            }
            let mut bad: Vec<String> = Vec::new();
            if !sticky {
                bad.push("工具栏不是 `position: sticky; top: 0`（滚到第二屏会跟着正文跑掉）".into());
            }
            if !in_page {
                bad.push("工具栏不是页面第一行（须是 `.page-reader` 的直接子元素且排在文件名行之前）".into());
            }
            if !flush {
                bad.push(format!(
                    "工具栏没贴住内容区顶边：与 `.app-content` 顶端还差 {gap}px（须 ≤ 1）"
                ));
            }
            entries.push(vault_io::SelftestEntry {
                name: "reader_toolrail_sticky".into(),
                passed: bad.is_empty(),
                detail: format!(
                    "进文档 ⇒ 工具栏 sticky+top:0={sticky}（须真）、是页面第一行={in_page}（须真）、\
                     贴住内容区顶边={flush}（须真，实测缝 {gap}px）；{diag}{}",
                    if bad.is_empty() {
                        String::new()
                    } else {
                        format!("；★ {}", bad.join("；"))
                    }
                ),
            });
        }

        // ── 批 7（2026-11-14）：图标带的两条硬约束 ─────────────────────────
        //
        // master 拍板「工具栏改成图标带、单行、不收菜单」。这两条是那次改版的
        // **承诺本身**，而不是"顺便验证一下"：
        //   ⑥′a 永远单行 —— 一旦有人给按钮行加 `flex-wrap: wrap`，页面上仍然
        //        能看（按钮都在、都能点），但回到底部要折两排的旧样子，
        //        而截图永远停在首屏、宽度也常常是宽的，看不出折行。
        //   ⑥′b 每颗图标都有悬停说明 —— 图标没有文字，说明就是它唯一的可读名字。
        //        漏写一颗的表现是"鼠标停上去什么都不出现"，同样极难被发现。
        //
        // ⚠ 为什么查 `.reader__rail-row` 而不查 `.reader__toolrail`：
        //   `.reader__toolrail` 现在刻意保留 `wrap`（让 `.reader__notice` 能独占
        //   一整行），真正要"不换行"的是里面那一条按钮行。查错对象会得到一条
        //   永远为假的断言，白白弄红。
        {
            let single_row = bval(&layout, "railSingleRow");
            let row_diag = sval(&layout, "railRowDiag");
            entries.push(vault_io::SelftestEntry {
                name: "reader_rail_single_row".into(),
                passed: single_row,
                detail: format!(
                    "工具栏按钮行 flex-wrap:nowrap={single_row}（须真，永不折成两排）；{row_diag}"
                ),
            });
        }
        {
            let tips = bval(&layout, "railTips");
            let tips_diag = sval(&layout, "railTipsDiag");
            entries.push(vault_io::SelftestEntry {
                name: "reader_rail_tips".into(),
                passed: tips,
                detail: format!(
                    "工具栏每颗按钮都有非空 data-tip={tips}（须真，图标没有文字说明就等于没名字）；\
                     {tips_diag}"
                ),
            });
        }

        // ── ★ 2026-11-19（master 要求）：进文档后要有「返回学习区」 ────────────
        //
        // 守三条，每一条都能被一处真实的回退弄红：
        //   ① 存在 —— 少了它，沉浸态下就没有任何不依赖侧栏的出口；
        //   ② 钉在 `.reader__rail-scroll` **外面** —— 放进左段会跟着横向滑走，
        //      症状是"工具带滑一段之后返回按钮不见了"，而按钮本身还在 DOM 里，
        //      只看"有没有"永远绿；
        //   ③ 是这一行里**第一颗**按钮、且带 `data-tip` —— 它必须站在入口处
        //      （挨着笔/橡皮放，在频繁点笔的手势流里误触一次就直接跳出书）。
        {
            let back_present = bval(&layout, "railBackPresent");
            let back_outside = bval(&layout, "railBackOutside");
            let back_first = bval(&layout, "railBackFirst");
            let back_tip = sval(&layout, "railBackTip");
            let back_diag = sval(&layout, "railBackDiag");
            let mut bad: Vec<String> = Vec::new();
            if !back_present {
                bad.push("找不到「返回学习区」按钮（[data-role=reader-back]）—— 进文档后没有出口".into());
            }
            if back_present && !back_outside {
                bad.push("★ 返回按钮被放进了可横向滚动的那一段（`.reader__rail-scroll`）—— 工具带滑一段它就跟着滚走了".into());
            }
            if back_present && !back_first {
                bad.push("★ 返回按钮不是工具栏第一颗（它会挤在笔/橡皮旁边，误触一次就跳出书）".into());
            }
            if back_present && back_tip.trim().is_empty() {
                bad.push("返回按钮没有悬停说明（图标没有文字，说明就是它唯一的名字）".into());
            }
            entries.push(vault_io::SelftestEntry {
                name: "reader_rail_back_button".into(),
                passed: bad.is_empty(),
                detail: if bad.is_empty() {
                    format!(
                        "进文档 ⇒ 工具栏最左有「返回学习区」（不随工具带滑动、带说明「{back_tip}」）；{back_diag}"
                    )
                } else {
                    format!("{}；{back_diag}", bad.join("；"))
                },
            });
        }

        // ── G3 ⑦：`reader_click_idempotent`（§四 G2③ 的真机形态）──
        // 同一处再点一次：卡片数**不增**。这既是产品行为（同一处原文只该有一张卡），
        // 也是"点击 → 出卡 → 写卡"整条链路的幂等性在 UI 上的证据。
        //
        // ⚠ 2026-11-18：数据源第三次换手 —— 从"书里画圈"换成"**点已有痕迹**"。
        //   书内画圈出卡整条路线已删（master 拍板「彻底删」），现在阅读页上
        //   唯一能让卡片出现的路径就是点一条痕迹 ⇒ `Reader.openCardByCode`。
        //   断的仍是同一件事：同一条出卡链第二次落到同一处时只增一次卡。
        //   痕迹是探针预置的（`textTraceTarget` + `studyRegionExplain` 拿真 code），
        //   所以 before→after 这一段现在断的是"点一下真的开出卡"，again 断幂等。
        {
            let mut bad: Vec<String> = Vec::new();
            let mut rows_txt: Vec<String> = Vec::new();
            let lasso = reader.get("lasso").cloned().unwrap_or(serde_json::Value::Null);
            let before = lasso.get("clickCardsBefore").and_then(|v| v.as_u64());
            let after = lasso.get("clickCardsAfter").and_then(|v| v.as_u64());
            let again = lasso.get("clickAgainCards").and_then(|v| v.as_u64());
            let opened = lasso.get("clickOpened").and_then(|v| v.as_bool()).unwrap_or(false);
            match (before, after, again) {
                (Some(b), Some(a), Some(ag)) => {
                    rows_txt.push(format!("点痕迹出卡 {b}→{a}→{ag}"));
                    if !opened {
                        bad.push("点一条有卡的痕迹没有开出卡（`openCardByCode` 没走到浮层）".into());
                    }
                    if a != b + 1 {
                        bad.push(format!("点一条有卡的痕迹后卡片数 {b}→{a}（须 +1）"));
                    }
                    if ag != a {
                        bad.push(format!("同一条痕迹再点后卡片数 {a}→{ag}（须不增）"));
                    }
                }
                _ => bad.push("痕迹点击探针未回填（卡片数取不到）".into()),
            }
            entries.push(vault_io::SelftestEntry {
                name: "reader_click_idempotent".into(),
                passed: !rows_txt.is_empty() && bad.is_empty(),
                detail: if bad.is_empty() {
                    format!(
                        "同一处（同一条痕迹）出卡再点卡片数（须 +1 后不增）：{}",
                        rows_txt.join("、")
                    )
                } else {
                    bad.join("；")
                },
            });
        }


        // ── G3 ⑩：`study_cards_do_not_inflate_total`（批9 · S9-1 的真机形态）──
        // 判据 S9-1：「导入点读卡前后 `total` 不变；开关打开后 +N」。
        //
        // 为什么 G2 已经验了还要再来一次：G2 验的是**纯算术**（`count_stats`），
        // 而这条要验**真命令路径** —— `get_stats` 自己去读那个真实 vault 的卡片目录。
        // 两者缺一不可：纯函数绿、而读盘那段写错（比如忘了把 `origin` 读进来），
        // 用户看到的仍然是「点读一本书，总卡数暴涨 200」。
        //
        // ⚠ 这又是一处**会往真实 vault 写文件**的自检（与批7 的 L1 夹具同族）。
        //   纪律一样：固定前缀 `_kmp-selftest-b9-` + 开跑前清残留 + 用完立刻删
        //   + `finish()` 兜底再清一次。写的是 10 张一行的最小卡，不碰任何用户卡。
        {
            let stale = vault_io::cleanup_probe_cards();
            if stale > 0 {
                log(&format!("[STUDY][selftest] 清掉上一轮残留的批9 探针卡 {stale} 张"));
            }
            let before = vault_io::get_stats().ok().map(|s| (s.total, s.study_count));
            let mut written = 0usize;
            for i in 0..10 {
                let tag = format!("i{i}");
                let title = format!("自检点读卡 {i}");
                if vault_io::write_probe_card(&tag, &title, true).is_ok() {
                    written += 1;
                }
            }
            let mid = vault_io::get_stats().ok().map(|s| (s.total, s.study_count));
            vault_io::cleanup_probe_cards();
            let after = vault_io::get_stats().ok().map(|s| (s.total, s.study_count));

            let mut bad: Vec<String> = Vec::new();
            match (before, mid, after) {
                (Some(b), Some(m), Some(a)) => {
                    if written == 0 {
                        bad.push("一张探针卡都没写进去（判据的前提不成立）".into());
                    }
                    if m.0 != b.0 {
                        bad.push(format!(
                            "★ S9-1 不成立：导入 {written} 张点读卡后 total 从 {} 变成 {}（必须不变）",
                            b.0, m.0
                        ));
                    }
                    if m.1 != b.1 + written {
                        bad.push(format!("study_count 必须 +{written}：实测 {} → {}", b.1, m.1));
                    }
                    if a != b {
                        bad.push(format!("清理后没回到原值：{b:?} → {a:?}（探针卡没删干净？）"));
                    }
                    let tail_msg = if bad.is_empty() {
                        String::new()
                    } else {
                        format!("；✗ {}", bad.join("；"))
                    };
                    entries.push(vault_io::SelftestEntry {
                        name: "study_cards_do_not_inflate_total".into(),
                        passed: bad.is_empty(),
                        detail: format!(
                            "导入 {written} 张点读卡：total {}→{}（须不变）、study_count {}→{}（须 +{written}）；清理后回到 {a:?}（须 == {b:?}）{}",
                            b.0, m.0, b.1, m.1, tail_msg
                        ),
                    });
                }
                _ => {
                    entries.push(vault_io::SelftestEntry {
                        name: "study_cards_do_not_inflate_total".into(),
                        passed: false,
                        detail: "get_stats 三次里有取不到值的（卡片目录不存在？）".into(),
                    });
                }
            }
        }
    }

    // ─────────────────────────────────────────────────────────
    // 重构步骤 4 · G3：`lasso_crop_polygon_transparent_outside`（多边形抠图：圈外透明）
    // ─────────────────────────────────────────────────────────
    // 判据：造"白底 + 中心红块"页，套一个只含中心的三角 ⇒
    //       外接矩形**下边两角**（在三角外）alpha == 0，矩形**中心**（在三角内）alpha != 0
    //       且保留原像素（红）。
    //
    // ── 为什么直接调生产函数、不去走一遍命令 ─────────────────────────────
    // 抠图的正确性是**纯后端性质**，与被谁调用无关。这里调的就是
    // `study_region_explain` 多边形分支用的**同一个** `region_crop::crop_polygon_from`
    // ⇒ 把那句"掩膜外 alpha 置 0"删掉，本条当场红。
    // 前端递整页 PNG → 裁剪 → 出卡 的**整条链路**由 `lasso_click_explains` 守。
    selftest_lasso_crop_polygon_transparent_outside(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 重构步骤 4 · G3：`lasso_crop_deterministic_for_same_polygon`（裁剪确定性）
    // ─────────────────────────────────────────────────────────
    // 判据：同页同多边形两次裁剪**逐字节相同**（且 `sha1(字节)` 相同）。
    // 这是"同一圈选点第二次不花钱"的**前提** —— `formula_latex_cache` 的键就是内容哈希。
    //
    // 能红：在 `crop_polygon_from` 里引入任何随调用变化的量（时间/随机滤波）即红。
    selftest_lasso_crop_deterministic_for_same_polygon(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 2026-11-18 · G3：书内「画圈出卡」整条路线**已删除**（master 拍板「彻底删」）
    // ─────────────────────────────────────────────────────────
    // 删掉的是这四条（它们守的都是"在书里拖一个多边形 ⇒ 后端抠图 ⇒ 出卡"那条链）：
    //   · `lasso_click_explains`（拖圈 ⇒ 卡片数 +1、imagePath 非空、落盘回填 anchor）
    //   · `lasso_click_explains_with_image`（卡上渲染预览图 + 公式入口）
    //   · `lasso_same_region_no_duplicate_card`（同一多边形再画一次不新增卡）
    //   · `lasso_persist_is_real`（画完圈不消失 / 关灯看不见 / 重开回来）
    // 以及 `reentry_old_circle_no_duplicate`（重进后"再画一遍旧圈"⇒ 弹菜单）
    //   —— 它依赖的"重画旧圈"能力已经不存在了。
    //
    // ⚠ 这不是"降覆盖"：那五条守的**入口本身消失了**。取而代之的是下面四条，
    //   守的是用户现在真正会走的路径（点痕迹开卡 / 右键删痕迹 / 痕迹默认可见 /
    //   关掉再打开还在）：
    //   · `trace_click_opens_card`          —— 点一下痕迹 ⇒ 直接开卡，且不留旧菜单
    //   · `trace_right_click_deletes_marker`—— 右键 ⇒ 只一项「删除圈选」⇒ 圈没了卡还在
    //   · `trace_missing_or_nocode_hints`   —— 卡丢了/没卡号 ⇒ 说清怎么补救，不静默
    //   · `trace_visible_by_default`        —— 默认看得见、关掉真看不见点不到、开回来
    //   · `trace_survives_reload`           —— 关掉再打开，痕迹和"圈↔卡"绑定都还在
    // 另有 `tap_trace_keeps_lassos`（点痕迹不会又落一份圈）。
    //
    // 后端抠图那条链仍有纯后端的判据守着（`lasso_crop_*`、`html_lasso_exactly_one_payload`），
    // C 步（全局圈选落回书页）要复用的正是它们。
    selftest_tap_trace_keeps_lassos(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 2026-11-18 · G3：`trace_visible_by_default`（痕迹默认看得见、关掉真看不见点不到、开回来）
    // ─────────────────────────────────────────────────────────
    // 上面几条守的是"点得到、不重复、重进还在"；这一条守的是**圈"是不是存在"这件事本身**：
    //   默认可见 / 关掉看不见也点不到 / 再开回来。判据直接**数 canvas 像素** ——
    //   2026-11 那次"圈完就没了"的 bug 里数据全对、只有屏幕是白的，光看数据永远测不出来。
    selftest_trace_visible_by_default(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 批P2/P3 · G3：`reader_lazy_path_is_lazy`（按需加载真的"按需"）
    // ─────────────────────────────────────────────────────────
    // 三条一起守（缺一条，"按需加载"就可能只是一句文档）：
    //   ① 确实走了懒路径（`readerPath == "lazy"`）；
    //   ② 确实**没有全画**（已画出像素的页数 < 页容器数）；
    //   ③ 仍然**可点**（点一条已有痕迹真的能开出卡）—— 省事不许以"点不动"为代价。
    //      ⚠ 批 1b：锚点链已删 ⇒ 改断**区域热区数**（守的是同一件事）。
    //      ⚠ 重构步骤 2′：自动检出的热区整条删除 ⇒ 改断**套索探针在同一个懒路径
    //        阅读页上真的画出了卡**（`reader.lasso.lassoCardsAfter > 0`）。
    //      ⚠ 2026-11-18：书内画圈整条路线已删（master 拍板「彻底删」）⇒ 改断
    //        **点一条预置痕迹真的开出了卡**（`clickOpened && clickCardIsOurCard`）。
    //        守的仍是同一件事（懒路径下还点得动），而且数据源同样是那个
    //        `probeLasso` 探针 —— 它现在走的是"预置痕迹 → 点开卡"这条**生产同款**路径。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // P2 交付懒路径时，夹具 PDF **走不进那条路**（当时入口条件要求"有位图"，而夹具没有）
    // ⇒ 42 条判据里**没有一条**覆盖"按需加载"这件事。
    // ② 也不是形式主义：root 传错那次就是"每一页都被判成在视野内"
    // ⇒ 699 页一次全画、首屏 30.6 s，而 **DOM 看上去完全正常**（只有量一下才知道）。
    {
        let mut parts: Vec<String> = Vec::new();
        let mut bad: Vec<String> = Vec::new();
        // ③ 的数据源（痕迹点击探针的产物）挂在 `reader.lasso` 之下，不在逐份文档的 `docs[]` 里。
        let lasso_click_opens = ui
            .get("reader")
            .and_then(|v| v.get("lasso"))
            .and_then(|v| v.get("clickOpened"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let lasso_click_ours = ui
            .get("reader")
            .and_then(|v| v.get("lasso"))
            .and_then(|v| v.get("clickCardIsOurCard"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        // ⚠ 数据源必须是**阅读页探针自己的** `reader.docs`，不能用顶层 `rows`：
        //   顶层那份是**另一段探针**回填的（它也有 `anchorCount`，因为没有 lazy 路径，
        //   也就没有 `readerPath`）。第一次写错了查表函数 ⇒ 读到 `路径=?、已画 0/0 页`，
        //   而输出看着像"探针没回填" —— 又是一次"指错了数据源、怀疑错了对象"。
        let rd = ui
            .get("reader")
            .and_then(|v| v.get("docs"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        for d in &rd {
            if d.get("format").and_then(|v| v.as_str()) != Some("pdf") {
                continue;
            }
            let name = d.get("name").and_then(|v| v.as_str()).unwrap_or("?").to_string();
            let path = d
                .get("readerPath")
                .and_then(|v| v.as_str())
                .unwrap_or("?")
                .to_string();
            let pages = d.get("pageCount").and_then(|v| v.as_u64()).unwrap_or(0);
            let painted = d.get("paintedPages").and_then(|v| v.as_u64()).unwrap_or(0);
            parts.push(format!(
                "{name}：路径={path}、已画 {painted}/{pages} 页、点痕迹开卡 {}",
                if lasso_click_opens && lasso_click_ours { "成功" } else { "失败" }
            ));
            if path != "lazy" {
                bad.push(format!("{name}: 没走懒路径（={path}）"));
            }
            if pages == 0 {
                bad.push(format!("{name}: 一个页容器都没有"));
            }
            if painted == 0 || painted >= pages {
                // `painted == 0` = 首屏都没有像素；`>= pages` = 退化成"打开时全画"
                bad.push(format!(
                    "{name}: 已画 {painted}/{pages} 页 —— 按需加载没生效（全画完了，或一页都没画）"
                ));
            }
            if !(lasso_click_opens && lasso_click_ours) {
                bad.push(format!(
                    "{name}: 懒路径下点痕迹开不出卡（点不动，或开出来的不是那条痕迹绑的卡）"
                ));
            }
        }
        entries.push(vault_io::SelftestEntry {
            name: "reader_lazy_path_is_lazy".into(),
            passed: !parts.is_empty() && bad.is_empty(),
            detail: format!(
                "{}{}",
                if parts.is_empty() {
                    "探针未回填".to_string()
                } else {
                    parts.join("；")
                },
                if bad.is_empty() {
                    String::new()
                } else {
                    format!("；✗ {}", bad.join("；"))
                }
            ),
        });
    }

    // ─────────────────────────────────────────────────────────
    // 重构步骤 2′ · G3：`page_bitmap_put_without_ocr`（位图供给不再经由 OCR）
    // ─────────────────────────────────────────────────────────
    // 判据：对一份**临时文档**调新命令 `study_page_bitmap_put` 落一页位图 ⇒
    //   ① 首次返回 > 0（真写盘）；
    //   ② `study_page_bitmaps` 列出它，且**代表性 `aspect`** 与递进去那张 PNG 的
    //      **像素比例**一致（页盒比例的唯一同源出处）；
    //   ③ 同一页再落一次返回 0（沿用「已存在则跳过」）；
    //   ④ `study_page_bitmap` 读回的字节以 **JPEG** 魔数开头（存的是 JPEG，不是递来的 PNG）。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // 删掉 OCR 之后，页面位图的**唯一生产者**就是这条命令 —— 原来顺手落盘的是
    // `study_ocr_page`。它一旦失效，懒路径永远没有位图可用 ⇒ 打开一本书**整本空白**。
    // 而这条链**没有别的观测面**：真实开书要一份 699 页的书才有意义，夹具里太小、
    // 肉眼也分不出"没位图"与"位图很淡"。⇒ 用一条直指生产者本身的断言把它钉住。
    //
    // 自检期间 `KMP_STUDY_PAGES_ROOT` 已隔离（见 `run_study_selftest` 开头）
    // ⇒ 临时文档的位图落在自检目录里，**不碰**用户真实缓存；本项收尾自带清理。
    selftest_page_bitmap_put_without_ocr(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 需求 C · 批 C1 · G3：`bitmap_job_fills_all_pages`（上传后把整本位图做全）
    // ─────────────────────────────────────────────────────────
    // 判据：对夹具 PDF 跑**真任务**（批 C2 起走生产入口 `requestBitmapJob()`）⇒
    //   ① 终态 `done`、`done == total == 页数`、任务 `error` 为空；
    //   ② 后端位图清单**涵盖 1..总页数**（这一条才是"做全了"）；
    //   ③ 确实**新写了**页（`writtenPages` 非空）—— 否则 ② 可能只是阅读页顺手落的那一两页；
    //   ④ 任务写的那些页，读回来是 **JPEG**（SOI 魔数）且**长边落在 1600**（存储尺度）；
    //   ⑤ `pageJpegForStore` 直接吐出来的图，长边也必须落在 1600
    //      （前端"渲到存储尺度"这条契约：改成渲 2200 再让后端缩，④ 照样绿，只有 ⑤ 看得见）。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // "打开就快"这条承诺在 C 批之后靠的是"位图已经全在盘上"。而这件事**没有别的观测面**：
    // 位图少几页时阅读页照样显示（现场渲染兜底），界面上看不出差别，
    // 只表现为"某些页翻起来卡" —— 正是本项目最忌的静默退化。
    // 自检期间 `KMP_STUDY_PAGES_ROOT` 已隔离 ⇒ 写的是自检目录，不碰用户真实缓存。
    selftest_bitmap_job_fills_all_pages(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 需求 C · 批 C1 · G3：`bitmap_summary_states_produce`（摘要说产出，不说范围）
    // ─────────────────────────────────────────────────────────
    // 判据：任务收尾摘要必须同时给出**产出的四件事** ——
    //   覆盖页数（`页面位图 N 张`，N == 任务总页数）、`新存 x`、`已有 y`、`失败 z`。
    //
    // ── 为什么单列一条（它比看起来重要）─────────────────────────────────
    // 批 S2 的教训：界面只写"已完成（10–30 页）"时，用户看到的是**范围**不是**产出**
    // —— 实测那次 21 页的任务产出是"新识别 0 页"，界面根本没提，用户以为白跑了一圈。
    // 需求 C 之后这种错觉更容易出现：位图早就缓存过的文档再点一次，
    // 若只报范围，用户无法判断到底做了什么、也没法解释"为什么看起来没变"。
    // ⇒ 把"四件事"钉死：把 `summaryOf` 退回成只报范围 ⇒ 当场红。
    selftest_bitmap_summary_states_produce(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 需求 C · 批 C2 · G3：`bitmap_job_request_is_idempotent`（三个入口同时触发只许做一遍）
    // ─────────────────────────────────────────────────────────
    // 判据：对夹具 PDF 连调 3 次 `requestBitmapJob()`（生产里"导入 + 打开 + 卡片按钮"
    //   同时触发的形态）⇒
    //   ① 第一次调用的**同步返回点**上 `busy` 就必须为真；
    //   ② 三连之后任务**轮数仍为 0**（还没跨过 `studyDocBytes` 那个 await）；
    //   ③ 三连之后**没有**重复入队；
    //   ④ 这一轮收尾后轮数恰好 +1（做了一遍，不是两遍）；
    //   ⑤ 正在做 A 时请求 B ⇒ B 进队列等着（不是 throw、也不是被丢掉）。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // 三个入口是**真会同时发生**的（导入完立刻打开那份文档）。少了 `starting` 占位，
    // 第二次请求会落进"已出队但还没占住"的空档 ⇒ 同一份文档被做两遍：
    // 第二遍全程走"跳过"，界面上什么都不显示，只白烧几百次 IPC。
    // 这正是本项目最忌的那类**静默**退化 —— 没有判据就永远发现不了。
    selftest_bitmap_job_request_is_idempotent(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 需求 C · 批 C2 · G3：`bitmap_fill_decision_rules`（"该不该补做"的两条真值表）
    // ─────────────────────────────────────────────────────────
    // 判据：两条**纯函数**的真值表逐项相等 ——
    //   · `shouldBackfillBitmaps(已缓存页, 总页数)`：阅读页打开时用；
    //   · `shouldOfferBitmapFill(已缓存页, 内置, 忙, 排队)`：卡片按钮显不显示。
    // 期望串写死在两处（前端算、后端比），任一侧改了语义都会当场红。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // 这两条判错了都**不会报错**：前者表现为"打开变慢"（位图不全就现场渲染兜底）、
    // 后者表现为"按钮该出现时不出现"。都是只看界面看不出来的那类。
    selftest_bitmap_fill_decision_rules(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 2026-10-22（开卷卡顿整改批 5）· G3：`reader_open_does_not_block_the_ui`
    // ─────────────────────────────────────────────────────────
    // 判据：① 前置锚点——观测器必须自证能记到一次自造的 130 ms 忙等
    //          （`supported && sawIt`），否则下面的 0 与「观测器没工作」分不开；
    //       ② 逐份样例文档，开卷窗口（`new Reader(path)` → `await ready`）内
    //          不许出现 >100 ms 长任务，合计 ≤ 300 ms；
    //       ③ 每一行都必须在观测器工作状态下量的（`jank.supported == true`）。
    //
    // ── 它有多硬（必须写下来，别高估）─────────────────────────────────
    // 夹具 PDF **只有 2 页** ⇒ 现场那种「699 页一次全画、每页 60–100 ms」的形态
    // 在这份夹具上**凑不出**长任务。所以本条**不是**开卷卡顿的主力守卫 ——
    // 主力是 `reader_lazy_path_is_lazy`（直接数「打开后到底画了几页」）。
    // 本条守的是另一件事：**打开链上还有没有整段的同步活儿**
    // （读整本字节 / 量全本几何 / 一次建全文字层 / 在主线程光栅化）。
    //
    // ── 为什么必须有它 ────────────────────────────────────────────────
    // 这次整改的全部结论都是**时间**，而库内此前 `PerformanceObserver` /
    // `longtask` 一处都没有（2026-10-22 grep 实测 0 处）⇒ 把代码改回旧写法，
    // `tsc` / `eslint` / 三个审计脚本照样全绿，用户重新经历顿挫而所有判据都说好。
    selftest_reader_open_does_not_block_the_ui(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 2026-10-22（开卷卡顿整改批 5）· G3：`bitmap_job_does_not_block_the_ui`
    // ─────────────────────────────────────────────────────────
    // 判据：① 同一观测器锚点；② 任务**真的跑过**（`phase=="done"`、
    //          `done==total>=1`）—— 否则「0 次停顿」只是「什么都没做」；
    //       ③ 加工窗口（`jankReset()` → `bitmapJobIdle()`）内不许出现 >100 ms
    //          长任务，合计 ≤ 500 ms。
    //
    // ── 为什么这是本批最硬的一条 ──────────────────────────────────────
    // 批 2 之前每页都在**界面线程**渲染 + `toBlob` + IPC 落盘，每页 60–100 ms
    // ⇒ 用户边翻边承受整本 699 次顿挫（实测连续 8 分 14 秒）。批 2 把光栅化
    // 整条搬进了 Worker，但「搬进 Worker」这件事**没有任何界面迹象**：
    // 搬回去界面照样出图、磁盘照样有文件，只有时间会变。
    // ⇒ 用长任务计数钉住：光栅化若回到主线程，2 页夹具就能撞出 >100 ms。
    //
    // ⚠ 为什么只有「加工」那条进 `PDF_SUBSTRATE_CRITERIA`，「开卷」那条不进：
    //   · `bitmap_job_does_not_block_the_ui` **必须有一份 PDF** 才能测（夹具里
    //     没有 PDF 时前端只回一行 `{error:"样例里没有 pdf"}`）⇒ 缺 PDF 的宿主
    //     上它该记 **N/A**，不该红（红会让人以为是「加工变卡了」）。
    //   · `reader_open_does_not_block_the_ui` 量的是**每份样例**的开卷窗口，
    //     缺 PDF 时 txt/md/docx/html 四份照样能量 ⇒ 该照常判，不该被 N/A 掩盖。
    //   · 长任务观测本身依赖 `PerformanceObserver`（WebView2 一定有），与
    //     「这台机器能不能渲 PDF」无关 ⇒ 观测器不可用时两条都**如实红**。
    selftest_bitmap_job_does_not_block_the_ui(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 2026-10-22（开卷卡顿整改批 1）：判据 `reader_bitmap_put_is_async_jpeg` **已删除**
    // ─────────────────────────────────────────────────────────
    // 它守的是「阅读页递出去的位图载荷必须是异步 JPEG」—— 而"阅读页产生位图"这件事
    // 本身已被证伪并整条移除（master 裁决：位图只在上传后由加工任务产生一次，
    // 阅读页不再写盘）。判据守的机制不存在了 ⇒ 探针与断言一起删（留空壳会假绿）。
    //
    // ⚠ 别把它"只是不跑了"：`selftest/study.ts` 里那段临时 reader 轮询
    //   `lastBitmapPut` 的代码同批删掉，`Reader` 上的诊断字段也删了
    //   ⇒ 想恢复必须三处一起回来（TS 侧会因字段不存在而编译失败，这正是守卫）。

    // ─────────────────────────────────────────────────────────
    // A 系列 9a · G3：`lasso_hit_rules`（套索命中测试的真值表）
    // ─────────────────────────────────────────────────────────
    // 判据：三条纯函数的真值表逐项相等 ——
    //   · `pointInPolygon`（射线法：正中心 1 / 圈外 0 / 空多边形 0）；
    //   · `polygonArea`（0.8×0.8=0.64 / 0.2×0.2=0.04 / 退化 0）；
    //   · `distanceToPolygon`（边上 0 / 外侧 0.04 / **左边 0.02**）；
    //   · `pickLassoAt`（重叠取面积最小 / 够不着返回 none / 容差内命中）。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // 这三条决定"用户点的是哪一个圈"。判错的症状全是**静默**的：
    //   · `leftEdge` 那一项专门钉**闭合**——手绘圈的收笔边（最后一点→第一点）
    //     是最容易漏的一条边，漏了它左侧/上侧的圈就点不出来，而且看不出原因；
    //   · `pickLassoAt` 的"取面积最小"判错 ⇒ 嵌套圈里总弹外层那个（用户以为点错了）。
    // 期望串写死在这里（前端算、后端比），任一侧改语义都会当场红。
    selftest_lasso_hit_rules(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // C3 三条反例修复的**运行时**真值表（新增判据，不动上面那条）
    // ─────────────────────────────────────────────────────────
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // `lasso_hit_rules` 在 C3 之前就存在，它钉的是"正常圈"的行为。
    // C3 修的三件事（**自交圈** / **退化圈** / **非有限坐标**）此前
    // **只有 `cargo test` 覆盖、没有运行时覆盖** ⇒ 有人改坏 `hit.ts` 时
    // `cargo test` 会红，但**门禁照样绿**（G3 跑不到那几条）。
    // 本条把三件事搬进运行时探针，缺口才真正闭上。
    //
    // ── 能红：11 项里**恰好 6 项**在修复前后不同（实测，非推演）─────────
    //   把 `hit.ts` 回退到 `02e4caf`（三条修复之前）跑同一份探针：
    //     nan.dist      0.5      → Infinity  ← 修复前拿"剩余段"算出幻影距离 ⇒ 错命中
    //     nan.dist1     NaN      → Infinity
    //     nan.inside    1        → 0
    //     degen.pick    degen    → big       ← 退化圈白拿「最具体」
    //     bow.area      0.0100   → 0.4250    ← 幻影面积
    //     bow.pick      bow      → mid       ← 自交圈白拿「最具体」
    //   另外 5 项**两边相同**，它们**不是判别**、是**回归护栏**：
    //     degen.area / degen.pickAlone / bow.insidePt / mid.insidePt / mid.area
    //   ⚠ 其中 `degen.pickAlone=degen` 是**安全底线** —— 退化圈只在
    //     「没有正常圈竞争」时兜底；若有人把兜底也删了，用户就**再也点不到、
    //     也删不掉**那个脏圈。这条不具判别力，但删不得。
    //   ⚠ `bow.insidePt` / `mid.insidePt` 是**反恒真护栏** —— 证明查询点
    //     (0.45, 0.60) 真的**同时**落在两个圈内部。改了坐标而点跑到圈外，
    //     `bow.pick` 会因为「bow 根本没命中」而恒等于 `big` ⇒ 判据变恒真。
    //     （v1 就是这么翻车的：查询点 (0.4,0.5) 落在蝴蝶结**腰部**＝自交区＝外部。）
    selftest_lasso_hit_rules_c3_hardening(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 反例 3 · G3：`lasso_tol_is_anisotropic`（命中容差必须分轴）
    // ─────────────────────────────────────────────────────────
    //
    // 【病灶】比例空间里 1 单位 x = 页宽 px、1 单位 y = 页高 px。
    //   旧实现在 `ink-layer.ts` 里只按 `cssW` 折**一个**标量、x/y 共用
    //   ⇒ A4（比例 1.414）上**纵向容差被放大 41%**
    //   ⇒ 竖着贴着圈外沿点一下，也会弹出别的圈的菜单（**误命中**）。
    //
    // 【判别力实测，6 项里 3 项翻转】
    //   `bandLo` / `bandMid` / `bandHi`（dy 落在「错放大带」`(tolY, tolX]`）
    //   旧=big、新=none ⇒ **整条带子作废**。
    //   另外 3 项**两边相同**，是**回归护栏**，如实标明不充数：
    //     `aboveBand` 带外仍不命中 ｜ `insideTol` 带内仍命中（**别收紧过头** ——
    //     否则用户点在自己画的圈上边线都弹不出菜单）｜ `sideOk` 横向容差没被改小。
    //
    // ⚠ 本条**不碰**既有 `lasso_hit_rules` 的期望串 —— 那是总监的硬约束。
    //   做到「既有串逐字不动」靠的是**构造**而非论证：
    //   `hit.ts::pickLassoAt` 的**标量分支保留了旧表达式原文**，
    //   `probeHitRules` 原三处调用一个字都没改。
    //   （`node probe-tol.mjs` 每次都会把既有串打出来核对。）
    selftest_lasso_tol_is_anisotropic(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // A 系列 9a · G3：`lasso_remove_marker`（「删除圈选」只删圈、且可撤销）
    // ─────────────────────────────────────────────────────────
    // 判据：`addLasso` → `removeLasso` 之后 ——
    //   ① 返回 `true`（真删了）；② 内存里少一条且该 id 消失；③ **落盘也少一条**；
    //   ④ 删除**入撤销栈**（撤销后该圈回来）；⑤ 对已不在的 id 再删返回 `false`。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // 「删除圈选」是**写磁盘**的动作。它失效的样子全是静默的：
    // 空实现 ⇒ 圈不消失（用户以为点了没反应）；漏 `snapshot` ⇒ 误删后 Ctrl+Z 救不回来
    // （而删笔迹/删圈本该对称）；漏 `flush` ⇒ 界面没了、重开又回来。
    // ⚠ "卡片文件仍在"那一条**不在本判据**：9a 还没有真卡的 code 可用，
    //   留到 9d 的 `region_menu_delete_removes_marker`（那时能借套索探针造的真卡）。
    selftest_lasso_remove_marker(&ui, &mut entries);
    // ─────────────────────────────────────────────────────────
    // T28 · G3：`ink_multi_pointer_single_stroke`（多指只认主指针）
    // ─────────────────────────────────────────────────────────
    // 判据：主指针画到一半、**非主指针**（`isPrimary:false`）插进来 down，主指针继续到抬手 ⇒
    //   落盘**仍是 1 笔**、点数 **4**、首点仍是主指针的 down 点。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // 手写层的 `live`/`lastScreen` **全是单槽**（T23 P0#1）：
    // 没有归属检查时，第二根指针的 down 会**无条件重建** `live` ⇒ 第一根的轨迹丢失；
    // 两指的 move 共用 `lastScreen` ⇒ 抽稀阈值（`THIN_PX`）被**跨指**比较 ⇒ 跳变线段。
    // 这条失效**完全没有画面症状**（画出来仍是一条线，只是错的）—— 本项目最怕的一类。
    //
    // 前置锚点：单指对照臂（1 笔 / 3 点）。没有它，"笔数不变"这类断言在链路整体挂掉时
    //   **恒真**（本项目实测过的假绿形态）⇒ 断言一律用**等号**，不用"不增"。
    selftest_ink_multi_pointer_single_stroke(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // T28 · G3：`ink_pen_mode_ignores_touch`（手掌/手指误触不落笔）
    // ─────────────────────────────────────────────────────────
    // 判据：`pen` 模式下派发 `pointerType:'touch'` 的 down/move/up ⇒ 落盘笔迹数**不变**；
    //   随后再补一笔 `pen` ⇒ **+1**（对照臂）。
    //
    // ── 为什么必须是 `pointerType` 而不是 `isPrimary` ─────────────────────
    // `isPrimary` 的语义是「**该 pointerType 的**主指针」⇒ 第一根落下的手指**自己就是
    // primary**，只按它过滤**挡不住手掌**。挡手掌只能用 `pointerType`（T23 P0#1 的另一半）。
    //
    // 前置锚点：touch 之后那一笔 `pen` 必须落盘成功 —— 没有它，"touch 没落盘"在链路
    //   整体挂掉时也成立（恒真）。
    selftest_ink_pen_mode_ignores_touch(&ui, &mut entries);


    // ─────────────────────────────────────────────────────────
    // 9c-B（T18）· G3：`trace_click_opens_card`（点一下痕迹 ⇒ 直接开卡）
    // ─────────────────────────────────────────────────────────
    // 判据：**重进阅读页**（右栏为空 ⇒ 命中 `study_card_by_code` 的 IPC 回退路径）⇒
    //   点一条有卡的痕迹 ⇒ 浮层里出现 `data-unit-id == 该痕迹 cardCode` 的卡、标题非空；
    //   卡片数 +1、同一条再点不增；落盘圈数不变；**不弹旧区域菜单**。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // 2026-11-18 起书内「画圈出卡」整条路线已删，点痕迹是阅读页上**唯一**的出卡入口。
    // 它的失效形态全是静默的：`regionClickHandler` 没接上 ⇒ 点痕迹毫无反应
    // （看着像"没做这个功能"）；开出来的是隔壁那条痕迹的卡 ⇒ 用户拿到的知识是错的
    // （**画面上毫无异常**）；点一下又落一份圈 ⇒ 重开看到两条重叠的圈。
    selftest_trace_click_opens_card(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 9c-B（T18）· G3：`trace_missing_or_nocode_hints`（卡丢了/没卡号 ⇒ 说清怎么补救）
    // ─────────────────────────────────────────────────────────
    // 判据：痕迹的 `cardCode` 指向不存在的卡文件（"zz-missing"）⇒ 点它 ⇒ 面板提示里
    //   必须出现「按 Alt+1」（唯一补救手段），且**不新增卡**；`cardCode` 为 null 的痕迹 ⇒
    //   必须提示「没有关联卡片」。
    // ⚠ 非标记错误也必须显示（绝不静默）—— 点了没反应比报错更难查。
    selftest_trace_missing_or_nocode_hints(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // A 系列 9d（T19）· G3：`trace_right_click_deletes_marker`（右键删圈，卡保住）
    // ─────────────────────────────────────────────────────────
    // 判据：右键痕迹 ⇒ 菜单里**只有**一项「删除圈选」（开卡不该挤进右键菜单）、
    //   菜单不在 `.study-doc` 子树内 ⇒ 点它 ⇒ 屏幕与侧车都没了、**那张卡的 `.md` 仍在盘上**。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // master 的需求是「圈选一次要**永久固定**」：圈是"位置标记"，卡是"那条知识"。
    // 删圈 = 撤销这次标记，**不等于**该把知识删掉 —— 删圈顺手级联删卡就是**数据丢失**。
    // 失效形态完全静默：级联删卡后界面一切正常，用户直到想在记忆库里找那张卡才发现没了。
    // 「屏幕上删了、盘上没删」同样静默：重开就「复活」，用户会以为圈删不掉。
    selftest_trace_right_click_deletes_marker(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // A 系列 9d（T19）· G3：`trace_survives_reload`（关掉再打开，痕迹与圈↔卡绑定都还在）
    // ─────────────────────────────────────────────────────────
    // 判据：**重进文档**（全新 `Reader`，等价于关掉再打开）⇒ 屏幕上痕迹还在（数像素）、
    //       侧车那条痕迹仍在、`cardCode` 仍非空、点一下还能开出卡。
    //
    // ── 为什么必须有它：这是 master 原始需求的**正面**判据 ────────────────
    // 需求原话：「不会有重复圈选，在上传的文档中**圈选一次要永久固定**」。
    // 失效形态：只写内存不落盘 / load 时被过滤掉 ⇒ 重进后圈没了，
    // 用户看到的是"我明明圈过，怎么又要重圈" —— 于是产生**重复圈选**。
    // ⚠ 与 `trace_visible_by_default` 不是重复：那条守"这一屏"，本条守"换一次实例之后"
    //   （缓存 / 懒加载 / 写盘时序能让前者绿、后者红）。
    selftest_trace_survives_reload(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // B 步（T26）· `global_lasso_lands_trace`（屏幕圈选落在书上 ⇒ 自动落一条痕迹）
    // ─────────────────────────────────────────────────────────
    // 判据：该落的时候真落了（屏幕/侧车/绑卡）＋ 形状逐个顶点不许走样 ＋ 落下来的那条
    //       点得开卡、Ctrl+Z 撤得掉 ＋ 三种"拿不准"（滚过 / 没出卡 / 圈在书外）**必须不落**。
    //
    // ── 为什么必须有它 ──────────────────────────────────────────────────
    // 这是 B 步唯一的**新增能力**：以前"在书里圈"和"在屏幕上圈"是两条互不相通的路，
    // 现在合成一条。失效形态全部静默 —— 线画歪了、绑错了卡、或者干脆没落，界面都不报错。
    // ⚠ 歪线比没线更糟：用户会以为圈的是别的地方，以后再也不敢用这条捷径。
    selftest_global_lasso_lands_trace(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // B 步（T26）· `trace_veto_is_silent`（不该落的时候**不许弹提示**）
    // ─────────────────────────────────────────────────────────
    // 判据：跑完三种"不落"之后，阅读页提示条里**没有新冒出**的文案。
    // 纪律原话：「拿不准就不落痕迹、照常出卡」，而且**不弹提示**（只写后台日志）。
    // 失效形态：弹一句"没能记录痕迹" ⇒ 用户以为功能坏了，其实按设计就是没落。
    selftest_trace_veto_is_silent(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // B 步第二轮 · `trace_verdict_rules`（落不落的规则表，逐条钉住）
    // ─────────────────────────────────────────────────────────
    // 判据：把六种输入喂给**生产同一个**判定函数（`trace-link.ts::checkVerdict`），
    //       逐个比对"该放行 / 该否决"。
    // 与上一条的分工：`global_lasso_lands_trace` 守端到端（真的落了、形状对、能用）；
    //   这一条守"该否决的五种一定被否决" —— 规则被改松时，端到端那条在有真圈选时
    //   仍可能绿，只有规则表能立刻变红。
    selftest_trace_verdict_rules(&ui, &mut entries);


    // ─────────────────────────────────────────────────────────
    // G3 · `pdf_wasm_assets_reachable`（2026-09-29 · 用户报「大量空白页」的守门人）
    // ─────────────────────────────────────────────────────────
    // 判据：pdf.js v6 的**图像解码资产**必须同源取得到、MIME 是 JS、体积像解码器。
    //
    // ── 为什么"资产"要单设一条断言 ──────────────────────────────────────
    // pdfjs-dist 6.x 把 **JBIG2 与 CCITT G4** 的解码合并进同一个 wasm 模块
    //（worker 里 `class JBig2CCITTFaxImage extends WasmImage`），资产由宿主提供。
    // 不提供时的失效是**静默**的：取 wasm 404 → 退 JS 兜底也 404 → `throw Jbig2Error`
    // → `getOperatorList` **跳过该 XObject** ⇒ 整页渲染成**空白**，只留一条 warning。
    // 而页数、文本层、锚点数、区域检测**全都正常** —— 实测 699 页扫描书里
    // **628 个 CCITT 页全白 / 71 个 JPEG 页正常**（恰好等于两种编码的页数）。
    // 拿"文字命中率"这类判据**看不见它**（那批页在 T_ref 里本来就没有文字）。
    // ⇒ 这是本项目反复踩的同一类：**静默降级**必须有一处直接指向它的观测面。
    //
    // ⚠ 本项只断"取得到"，不断"解得对"。解得对由夹具页**真的被渲染出像素**
    //   （`study_render_all_formats` 里那页 PDF 的渲染结果）与真文档复测共同覆盖。
    //   重构步骤 2′ 之前这半由 `pdf_textless_page_whole_region`（"那页的图被解出来 ⇒
    //   检出区域"）承担；自动检出一删，那个观测面跟着没了 ⇒ 这一半改由"渲染本身"
    //   承担（本轮真机 CDP 的第①项也直接看"页上有没有像素"）。
    selftest_pdf_wasm_assets_reachable(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // G3 · `unit_kind_visible`（缺陷2 · 单元种类在界面上可区分；批 1b 收窄到「图例」）
    // ─────────────────────────────────────────────────────────
    // 判据（两条，缺一不可）：
    //   ① 默认态仍然**无痕**（图例 `display: none`）—— 批4/批7 的硬契约，
    //      不许为了"看得见"把它破了；
    //   ② 打开「显示可点区域」后，**不同 kind 的颜色必须不同**。
    //
    // ⚠ 批 1b：这条判据原来的对象是**锚点上的 `data-unit-kind`**（不同 kind 的**描边**
    //   颜色必须不同）。锚点链已删 ⇒ 「锚点那一半」的守门对象**消失了**；
    //   按作业单 §0.5 的通用原则（**语义要保住、数据源可以从锚点换成区域**），
    //   收窄到唯一剩下的那一半 —— 头部「种类图例」。守的性质不变：
    //   **种类之间确实不同**（图例项的颜色由 `styles.css` 的「种类可见化」一节按
    //   `data-kind` 给出；锚点侧选择器同时删掉后，图例成为这些色值**唯一**的消费者）。
    //   "开灯后至少有一个非 `none` 的**描边**"那半随锚点一起废除 —— 图例项只有色块、
    //   没有描边，"描边非空"在图例上无意义；本步如实收窄，不假装还守着它。
    //
    // ⚠ `distinctColors` 用"颜色种数 == 图例项数"来断，而不是逐个比对字面色值：
    //   色值是 `styles.css` 的令牌，改配色不该让这条断言变红；它要守的是
    //   "**种类之间确实不同**"这个性质。
    selftest_unit_kind_visible(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // 2026-10-22 已删除：`reader_panel_outside_scroller`（判据与函数一并删）
    // ─────────────────────────────────────────────────────────
    // 它守的是「卡片位（右栏 `<aside>`）不得是滚动容器的后代」—— 这条在
    // 2026-10-22 master 拍板「知识卡片重做 UI 全换」之后**前提消失了**：
    // 卡片现在是页面正中的浮层（`position: fixed` 的 `.kmp-float`），
    // 根本不存在"某个常驻卡片位"可选。
    // ⇒ 新的守门判据是同一条缺陷的**新机理**：`reader_float_card_is_fixed`
    //   （G3 ⑥，要求 `position:fixed` + 不在滚动容器内 + 覆盖可视区三条同时成立）。
    //   旧的那条若留着，会永远报"取不到卡片位"的假红 —— 假红比不判更坏，
    //   它教人忽略红灯。

    // ─────────────────────────────────────────────────────────
    // 批8 · G3 自检（卡片交互：三段式 + 溯源 + 追问入口）
    // ─────────────────────────────────────────────────────────
    //
    // ⚠ 原来这里写着"两项（三段式 + 溯源 / 加入复习写 due）"。`card_join_review_sets_due`
    //   随 24d3cc8「下线复习体系」一起删掉了（`study_join_review` 命令已不存在），
    //   本块只剩 `card_layered_and_cited` 一条 —— 标题按现状改正，免得下次有人
    //   照着这段注释去找一条根本不存在的判据。
    //
    // 分工与批3/4/5/7 相同：**前端只渲染并回填，判定在 Rust**。
    // 本批的新理由：S8-1（三段式）与 S8-2（溯源高亮）的输入都是**真 DOM**
    //   （首屏那句话在不在、detail 收没收、`.hit` 出没出），Rust 侧没有 DOM。
    //
    // ⚠ 追问的**回答形态**不在这里判：它要一次模型调用（自检禁止联网），
    //   由离线 G2（`ask_prompt_reuses_the_shared_answer_style_spec` /
    //   `ask_answer_shape_gate_discriminates_on_bullets`）守；本块只断"入口在不在"。
    {
        let reader = ui.get("reader").cloned().unwrap_or(serde_json::Value::Null);
        let card = reader.get("card").cloned().unwrap_or(serde_json::Value::Null);
        // ⚠ 2026-11-18「一模一样」批次：`sval` 闭包已删 —— 判据改成断"是不是卡片区那张卡"
        //   之后不再读任何字符串字段（`error` 用 `card.get` 直接取），留着会报 unused。
        let num = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_u64());
        let bval = |v: &serde_json::Value, k: &str| {
            v.get(k).and_then(|x| x.as_bool()).unwrap_or(false)
        };

        // ── G3 ①：`card_layered_and_cited` → **书里点开的就是卡片区那张卡** ──
        //
 // 2026-11-18「一模一样」批次（/ m04936 / m04984）：
        // 读书页那张简化卡（`.study-card`：首屏一句 + 展开详解 + 依据 + 自己的追问框）
        // **整条删除**，改为直接复用卡片区的详情卡（`.detail-panel`）。
        // ⇒ 旧的三段式/展开/依据跳回**机制已不存在**，继续断它们只会恒红；
        //   而"书里和卡片区长得一模一样"正是这一批唯一要守住的东西，所以判据
        //   从"三层结构在不在"改成"**是不是那一张卡**、该有的有、不该有的没有"。
        //
        // 本次断的五件事（每条都能被一处真实回退弄红）：
        //   ① 开出来的卡是卡片区那一套（`.detail-panel`），不是别的卡；
        //   ② 正文非空（`bodyTextLen > 0`）—— 取详情时字段接错就会空；
        //   ③ 类型标签在（`.detail-panel__kind`）—— 少了它两张卡看着就不一样；
        //   ④ 有「编辑」与「追问」（master 明确要的两件）；
        //   ⑤ 旧简化卡的两件（展开详解 / 依据）**一个都不能回来**。
        {
            let mut bad: Vec<String> = Vec::new();
            if let Some(err) = card.get("error").and_then(|v| v.as_str()) {
                bad.push(err.to_string());
            }
            if !bval(&card, "usesSharedCard") {
                bad.push("开出来的不是卡片区那张卡（找不到 .detail-panel）".into());
            }
            let blen = num(&card, "bodyTextLen").unwrap_or(0);
            if blen == 0 {
                bad.push("卡片正文为空（取详情时字段没接对）".into());
            }
            if !bval(&card, "hasKindBadge") {
                bad.push("卡头没有类型标签（.detail-panel__kind）—— 与卡片区不一致".into());
            }
            if !bval(&card, "hasEditBtn") {
                bad.push("没有「编辑」入口（master 明确要求书里也能编辑）".into());
            }
            if !bval(&card, "hasAskInput") || !bval(&card, "hasAskBtn") {
                bad.push("没有「追问」入口（对着这张卡接着问的输入框+按钮）".into());
            }
            // ⑤ 旧简化卡的两件，一个都不许回来。
            if bval(&card, "hasExpandButton") {
                bad.push("又出现了「展开详解」按钮（书里应与卡片区一致、没有这件）".into());
            }
            if bval(&card, "hasCiteBtn") {
                bad.push("又出现了「依据」跳回按钮（master 拍板：不留）".into());
            }
            if bval(&card, "hasOldCardBox") {
                bad.push("卡片里还嵌着旧简化卡（.study-card）—— 两套卡又并存了".into());
            }
            // 点「编辑」必须真进编辑态（标题变输入框）；探针随后会自己点「取消」退出。
            if !bval(&card, "editEntered") {
                bad.push("点「编辑」没有进入编辑态（标题没变成输入框）".into());
            }
            entries.push(vault_io::SelftestEntry {
                name: "card_layered_and_cited".into(),
                passed: !card.is_null() && bad.is_empty(),
                detail: format!(
                    "书里点开 ⇒ 卡片区同一张卡（.detail-panel）、正文 {} 字、类型标签={}、制作时间={}、\
                     编辑={}（进入编辑态={}）、追问={}；旧卡残留：展开={} 依据={} 旧卡盒={}{}",
                    blen,
                    bval(&card, "hasKindBadge"),
                    bval(&card, "hasStamp"),
                    bval(&card, "hasEditBtn"),
                    bval(&card, "editEntered"),
                    bval(&card, "hasAskInput") && bval(&card, "hasAskBtn"),
                    bval(&card, "hasExpandButton"),
                    bval(&card, "hasCiteBtn"),
                    bval(&card, "hasOldCardBox"),
                    if bad.is_empty() {
                        String::new()
                    } else {
                        format!("；✗ {}", bad.join("；"))
                    }
                ),
            });
        }

    }

    // ─────────────────────────────────────────────────────────
    // 重构步骤 3 · G3 五项（手写批注：落盘 / 撤销 / 橡皮 / 两条铁律）
    // ─────────────────────────────────────────────────────────
    //
    // 分工同前：前端（`selftest/study.ts::probeAnnot`）只回填**事实**，判定在这里。
    //   · ①②③ 走**真命令**（`study_annot_save` / `study_annot_load`）—— 前端回填
    //     "写进去几条 / 读回来几条 / 逐字段是否相等 / 落盘后还剩哪些 id"；
    //     这里判它的结论 + 计数（浮点逐点比对交给前端 `strokesEqual`，它掌握完整精度）。
    //   · ④⑤ 查的是 **Reader 真挂出来的 canvas**（不是探针自造的），
    //     否则"生产层忘了挂"时探针照样绿（与批7 文件头同一条纪律）。
    {
        let reader = ui.get("reader").cloned().unwrap_or(serde_json::Value::Null);
        let a = reader.get("annot").cloned().unwrap_or(serde_json::Value::Null);
        let bv = |k: &str| a.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        let nv = |k: &str| a.get(k).and_then(|v| v.as_u64());
        // 批 6-④：橡皮挖段要看"两段各留到哪个坐标"，坐标是浮点。
        let fv = |k: &str| a.get(k).and_then(|v| v.as_f64());
        let sv = |k: &str| a.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let av = |k: &str| -> Vec<String> {
            a.get(k)
                .and_then(|v| v.as_array())
                .map(|xs| {
                    xs.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default()
        };
        let nv_arr = |k: &str| -> Vec<f64> {
            a.get(k)
                .and_then(|v| v.as_array())
                .map(|xs| xs.iter().filter_map(|x| x.as_f64()).collect())
                .unwrap_or_default()
        };

        if let Some(err) = a.get("error").and_then(|v| v.as_str()) {
            // 探针整体失败 ⇒ 五条全红并写明原因（不静默 —— 否则会伪装成"功能没做"）。
            for name in [
                "annot_persist_roundtrip",
                "annot_undo_pops_last",
                "annot_eraser_removes_stroke",
                "annot_layer_has_no_text_node",
                "annot_layer_uses_own_canvas_class",
            ] {
                entries.push(vault_io::SelftestEntry {
                    name: name.into(),
                    passed: false,
                    detail: format!("批注探针未取到结果：{err}"),
                });
            }
        } else {
            // ── ① 写 3 条 → 落盘 → 读回逐字段相等（含 width）──
            // 能红：`AnnotStore.flush` 里不调 `studyAnnotSave`（读回是空模板 ⇒ 红）。
            let ok1 = nv("rtAdded") == Some(3) && nv("rtLoaded") == Some(3) && bv("rtDeepEqual");
            entries.push(vault_io::SelftestEntry {
                name: "annot_persist_roundtrip".into(),
                passed: ok1,
                detail: format!(
                    "写入 {} 条 → 读回 {} 条；逐条逐点（含 width={:?}）相等 = {}{}",
                    nv("rtAdded").unwrap_or(0),
                    nv("rtLoaded").unwrap_or(0),
                    nv_arr("rtWidths"),
                    bv("rtDeepEqual"),
                    if ok1 { "" } else { "；✗ 落盘或读回不一致（去掉 flush 里的 studyAnnotSave 即红）" }
                ),
            });

            // ── ② 加 3 条 → 撤销 1 次 → 剩 2 条且**末条消失**（落盘也是 2 条）──
            // 能红：`undo()` 弹出栈但不还原本页数组（或只删内存不落盘）。
            let ok2 = nv("undoBefore") == Some(3)
                && nv("undoAfter") == Some(2)
                && bv("undoApplied")
                && bv("undoLastGone")
                && nv("undoPersisted") == Some(2);
            entries.push(vault_io::SelftestEntry {
                name: "annot_undo_pops_last".into(),
                passed: ok2,
                detail: format!(
                    "撤销前 {} 条 → 撤销后内存 {} 条（末条已消失={}）/ 落盘 {} 条{}",
                    nv("undoBefore").unwrap_or(0),
                    nv("undoAfter").unwrap_or(0),
                    bv("undoLastGone"),
                    nv("undoPersisted").unwrap_or(0),
                    if ok2 { "" } else { "；✗ 撤销必须弹掉最后一条且立即落盘" }
                ),
            });

            // ── ③ 橡皮挖段（2026-11-14 批 6-④ 改成"擦多少去多少"）─────────────
            // 两件事一起判：
            //   a) 两点短线上压中间 ⇒ 那一条**整条消失**、另两条一条不少；
            //   b) 五点长线上压中间 ⇒ **只断成两段**（不是整条消失），两段各留一头、
            //      两段 id 不同、且抹掉的顶点数 > 0。
            // 能红：`eraseAt` 退回"命中就整条删" ⇒ b) 的条数变 0；
            //       只删不挖 ⇒ removedPoints 为 0；
            //       两段沿用同一 id ⇒ distinctIds 为假。
            let ids = av("eraserPersistedIds");
            let target = sv("eraserTargetId");
            let ok3a = bv("eraserGone")
                && bv("eraserKeptOthers")
                && !target.is_empty()
                && ids.len() == 2
                && !ids.iter().any(|x| *x == target);
            let carve_pieces = nv("eraserCarvePieces").unwrap_or(999);
            let carve_removed = nv("eraserCarveRemovedPoints").unwrap_or(0);
            let left_max = fv("eraserCarveLeftMaxX");
            let right_min = fv("eraserCarveRightMinX");
            let ok3b = bv("eraserCarveChanged")
                && carve_pieces == 2
                && bv("eraserCarveKeptFirstId")
                && bv("eraserCarveDistinctIds")
                && carve_removed > 0
                // 左段不许跨过擦除区域（x ≤ 0.2），右段不许从擦除区域里起（x ≥ 0.4）。
                && left_max.map(|v| v <= 0.2 + 1e-9).unwrap_or(false)
                && right_min.map(|v| v >= 0.4 - 1e-9).unwrap_or(false);
            let ok3 = ok3a && ok3b;
            entries.push(vault_io::SelftestEntry {
                name: "annot_eraser_removes_stroke".into(),
                passed: ok3,
                detail: format!(
                    "短线：擦除目标 {} → 落盘剩 {:?}（目标已消失={}、另两条保留={}）／\
                     长线：断成 {} 段、抹掉 {} 个顶点、左段末 x={:?}、右段首 x={:?}（须 ≤0.2 / ≥0.4）{}",
                    if target.is_empty() { "(空)" } else { &target },
                    ids,
                    bv("eraserGone"),
                    bv("eraserKeptOthers"),
                    carve_pieces,
                    carve_removed,
                    left_max,
                    right_min,
                    if ok3 { "" } else { "；✗ 橡皮必须按轨迹挖段：压住的那一段消失、两头还在" }
                ),
            });

            // ── ④ 铁律①：批注层**不产生任何文本节点**（容器文本贡献恰为 0）──
            // 能红：给 `InkLayer` 的 canvas 赋 `textContent`（或挂子文本节点）——
            //   `inkSubtreeTextLen > 0` / `inkChildNodeCount > 0`，
            //   且"拆掉 canvas 后容器文本"会变少 ⇒ 两个不等。
            let ok4 = nv("inkSubtreeTextLen") == Some(0)
                && nv("inkChildNodeCount") == Some(0)
                && nv("docTextLen").is_some()
                && nv("docTextLen") == nv("docTextLenAfterRemovingInk");
            entries.push(vault_io::SelftestEntry {
                name: "annot_layer_has_no_text_node".into(),
                passed: ok4,
                detail: format!(
                    "批注层子树文本 {} 字、子节点 {} 个；容器文本 层在 {} / 拆掉 {}（须相等）{}",
                    nv("inkSubtreeTextLen").unwrap_or(999),
                    nv("inkChildNodeCount").unwrap_or(999),
                    nv("docTextLen").unwrap_or(0),
                    nv("docTextLenAfterRemovingInk").unwrap_or(0),
                    if ok4 { "" } else { "；✗ 铁律①：批注层不得产生文本节点" }
                ),
            });

            // ── ⑤ 铁律②：批注 canvas 用**自己的类名**，不得占用 `.study-doc__canvas` ──
            // 能红：把 `ink-layer.ts` 的 `INK_CANVAS_CLASS` 改成 `study-doc__canvas`
            //   ⇒ `ink_class` 对不上、且 `canvasClassOverlap > 0`，两条一起红。
            //
            // ⚠ 2026-09-30（步骤 7）修掉一条 flaky：这里原来还写着
            //   `page_class == "study-doc__canvas"` —— 那等于要求"页上必须有一张画布画布"。
            //   而**懒路径显示已缓存位图时渲染的是 `<img>`，压根没有 `<canvas>`**
            //   （步骤 2′ 的既定设计）⇒ 位图缓存一热，`pageCanvasClass` 就成了 `""` ⇒ 必红。
            //   实测：连跑 5 次，第 1 次（缓存被清）42/0，第 2~5 次 41/1，红的恒是这一条。
            //   "页上有一张画布画布"不是本条要守的东西 —— 那是它与缓存状态的**意外耦合**。
            //   ⇒ 去掉该耦合，改成"**若**页像素 canvas 存在，则它的类名必须正确"，
            //     并补一条**始终生效**的主断言：两个类名集合不得相交。
            let foreign = av("foreignCanvasClasses");
            let ink_class = sv("inkCanvasClass");
            let page_class = sv("pageCanvasClass");
            let page_count = nv("pageCanvasCount").unwrap_or(0);
            let overlap = nv("canvasClassOverlap").unwrap_or(u64::MAX);
            let ok5 = nv("inkCanvasCount").map(|c| c >= 1).unwrap_or(false)
                && ink_class == "study-ink-canvas"
                && (page_count == 0 || page_class == "study-doc__canvas")
                && foreign.is_empty()
                && overlap == 0;
            entries.push(vault_io::SelftestEntry {
                name: "annot_layer_uses_own_canvas_class".into(),
                passed: ok5,
                detail: format!(
                    "批注 canvas 类名={:?}（{} 张）；页像素 canvas 类名={:?}（{} 张，0 张=该页走 <img> 位图）；\
                     两类名相交数={}；其它 canvas 类名={:?}{}",
                    ink_class,
                    nv("inkCanvasCount").unwrap_or(0),
                    page_class,
                    page_count,
                    if overlap == u64::MAX { "未回填".to_string() } else { overlap.to_string() },
                    foreign,
                    if ok5 { "" } else { "；✗ 铁律②：批注 canvas 不得用 .study-doc__canvas" }
                ),
            });
        }
    }

    // ─────────────────────────────────────────────────────────
    // 重构步骤 6 · G3 五项（HTML 套索分流 / 载荷恰好一个 / 宽度锁死 / docx OMML）
    // ─────────────────────────────────────────────────────────
    //
    // 2026-11-18：这里原本还有两条**前端**判据（`html_lasso_formula_takes_source` /
    // `html_lasso_image_takes_bytes`），数据来自 `selftest/study.ts::probeHtmlLasso`。
    // 书内画圈删掉后那个探针一起删了 ⇒ 只剩**纯后端**的 ③，它不读任何前端键
    // （直接调 `study_region_explain`），所以下面不再取 `reader.htmlLasso` / `reader.layout`。
    {
        // ── ③ `html_lasso_exactly_one_payload`（三个载荷**恰好一个**）────────────
        // 判据（三条一起，缺一条就会"一律报错"式假绿）：
        //   ① 三个都不给 ⇒ 必须报错；
        //   ② 同时给整页 PNG + htmlText（两个）⇒ 必须报错；
        //   ③ **恰好一个**（htmlText）⇒ 必须成功，且**文字通道真的收到了那段文字**。
        //
        // 能红：把 `study_region_explain` 里那段 `payload_count != 1` 校验删掉
        //   ⇒ ①② 变成"猜一个"（`has_png` 优先 ⇒ ① 会在 base64 解码空串上挂、
        //   报的错不是"恰好一个"）⇒ 本条当场红。
        // ③ 是防"一律报错"的对照 —— 少了它，把函数改成无条件 Err 也能让 ①② 变绿。
        {
            let doc_id = "selftest:html-lasso".to_string();
            let none = explain::region_explain_core(
                &doc_id,
                1,
                0.1,
                0.1,
                0.2,
                0.2,
                String::new(),
                None,
                None,
                None,
                None,
                false,
                explain::JudgeRoute::Default,
            );
            let two = explain::region_explain_core(
                &doc_id,
                1,
                0.1,
                0.1,
                0.2,
                0.2,
                "AAAA".to_string(),
                None,
                Some("圈到的文字".to_string()),
                None,
                None,
                false,
                explain::JudgeRoute::Default,
            );
            const PROBE_TEXT: &str = "恰好一个载荷探针文字";
            let one = explain::region_explain_core(
                &doc_id,
                1,
                0.1,
                0.1,
                0.2,
                0.2,
                String::new(),
                None,
                Some(PROBE_TEXT.to_string()),
                None,
                None,
                false,
                explain::JudgeRoute::Default,
            );
            let err_none = none.as_ref().err().cloned().unwrap_or_default();
            let err_two = two.as_ref().err().cloned().unwrap_or_default();
            let one_code = one.as_ref().map(|c| c.code.clone()).unwrap_or_default();
            // 文字通道替身：证明"恰好一个"那次真的把**那段文字**送进了 L3。
            let (text_calls, text_seen) = explain::region_text_stub_snapshot();
            let seen_ok = text_seen.iter().any(|t| t == PROBE_TEXT);
            let mut bad: Vec<String> = Vec::new();
            if !err_none.contains("恰好一个") {
                bad.push(format!(
                    "零个载荷没有报「恰好一个」（实测 Err={err_none:?}）"
                ));
            }
            if !err_two.contains("恰好一个") {
                bad.push(format!(
                    "两个载荷没有报「恰好一个」（实测 Err={err_two:?}）"
                ));
            }
            if one.is_err() {
                bad.push(format!(
                    "恰好一个载荷（htmlText）反而失败了：{}",
                    one.as_ref().err().cloned().unwrap_or_default()
                ));
            } else if one_code.trim().is_empty() {
                bad.push("恰好一个载荷成功了但卡片没有 code（写卡没走通？）".into());
            }
            if !seen_ok {
                bad.push(format!(
                    "文字通道替身没收到那段文字（调用 {text_calls} 次、收到 {} 条）",
                    text_seen.len()
                ));
            }
            entries.push(vault_io::SelftestEntry {
                name: "html_lasso_exactly_one_payload".into(),
                passed: bad.is_empty(),
                detail: if bad.is_empty() {
                    format!(
                        "零载荷 ⇒ Err({err_none:?})；两载荷(PNG+htmlText) ⇒ Err({err_two:?})；\
                         恰好一个(htmlText) ⇒ 出卡 code={}，文字通道收到该文本={seen_ok}（累计调用 {text_calls} 次）",
                        if one_code.trim().is_empty() { "空" } else { "有" }
                    )
                } else {
                    bad.join("；")
                },
            });
        }

        // ── ④ `html_layout_width_is_locked`：已随「右栏 / 抽屉」一并删除（2026-10-22）──
        //
        // 它守的是"同一份 md 在右栏与抽屉两种形态下正文宽必须相同"——而右栏和抽屉
        // 都已经不存在了（master 拍板：卡片改成页面正中的浮层，正文占满宽度）。
        // 现在正文宽度**本来就应该**随窗口变化，所以"宽度锁死"这个不变量是**错的**，
        // 留着它只会把正确的行为判成缺陷。
        //
        // ⚠ 已知代价（如实记录）：宽度不再锁死 ⇒ 中文换行位置会随窗口宽变化，
        //   旧的手写笔迹 / 套索坐标是按"当时那个宽度"算的比例，改窗宽后可能与文字错位。
        //   这是"正文占满"换来的，若将来要治，方向是"笔迹随文档坐标而非容器坐标存"，
        //   而不是把宽度重新钉死。

        // ── ⑤ `docx_omml_renders_katex`（含 OMML 的段落 ⇒ DOM 出现 `.katex`）──────
        // 判据：夹具 docx 里那段 OMML 公式（`m:sSup` 幂 + `m:f` 分式）必须**收口成 KaTeX**
        // —— 前端回填的 `math` 就是"DOM 里新出现的 `.katex` 个数"（见 `docx.ts` 的注释：
        // 只数真的排出来的，没排出来的保留原 MathML）。
        //
        // 能红：把 `renderMathAsKatex` 那一步注释掉（退回中间 MathML）⇒ `math=0` ⇒ 红。
        //   把 `mml-latex.ts` 的 `mfrac` 分支删掉也不够红（整式仍会排出 `.katex`）——
        //   本条守的粒度就是"有没有收口"，`mml-latex` 的分支覆盖由它自己的实现保证。
        {
            let mut bad: Vec<String> = Vec::new();
            let mut math = 0u64;
            match docs.iter().find(|d| d.format == "docx") {
                None => bad.push("样例里没有 docx 文档".into()),
                Some(d) => {
                    let row = by_name(&d.name).unwrap_or(serde_json::Value::Null);
                    if let Some(err) = row.get("error").and_then(|v| v.as_str()) {
                        bad.push(format!("docx 渲染报错：{err}"));
                    }
                    math = row.get("math").and_then(|v| v.as_u64()).unwrap_or(0);
                    if math < 1 {
                        bad.push(
                            "含 OMML 的段落没渲染出 `.katex`（收口成 KaTeX 的公式数为 0）".into(),
                        );
                    }
                }
            }
            entries.push(vault_io::SelftestEntry {
                name: "docx_omml_renders_katex".into(),
                passed: bad.is_empty(),
                detail: format!(
                    "docx 夹具里的 OMML 公式段落 ⇒ DOM 出现 `.katex`（计数 {math}，须 ≥1）{}",
                    if bad.is_empty() {
                        String::new()
                    } else {
                        format!("；✗ {}", bad.join("；"))
                    }
                ),
            });
        }
    }

    // ─────────────────────────────────────────────────────────
    // T33 · G3：侧栏窄屏可折叠（平板竖屏）—— 3 条
    // ─────────────────────────────────────────────────────────
    // 依据：T23 平板 UI 审计 #5 —— `.sidebar` 是 240px 硬值、无折叠机制
    //   ⇒ 竖屏下内容区被压到 ~520px（功能不坏、体验受损）。
    //
    // ⚠ 三条共用一个**前置锚点**：先证"宽屏下宽度**确实**是 240 且此刻没收起"。
    //   没有它，"窄屏变窄了"在折叠逻辑全挂时**也**成立（宽度本来就没变过）⇒ 那是恒真断言。
    //   本项目铁律：恒真的断言比没有更糟。
    selftest_sidebar_collapses_when_narrow(&ui, &mut entries);

    // ─────────────────────────────────────────────────────────
    // T37 · G3：图谱**双指捏合缩放**（T23 平板审计 #4）—— 4 条
    // ─────────────────────────────────────────────────────────
    // 依据：T23 查到 `Graph.ts` 缩放仅 `wheel` + `dblclick`、**无 pinch**
    //   ⇒ 平板上图谱基本无法缩放。T32 已补上（commit ecfa49b），本卡把它**锁进门禁**。
    //
    // ⚠ 四条**共用一个前置锚点**，且这个锚点不是装饰：
    //   T5「范围守 0.3–3」在捏合逻辑**全挂**时也成立 —— zoom 停在 1，1 落在 0.3–3 内
    //   ⇒ 那是一条**恒真断言**，比没有更糟（T33 踩过同款）。
    //   T8 同理：捏合全挂时单指平移照样工作，"ΔpanX == 自身位移"照样成立。
    //   ⇒ 先证"合成事件**真的驱动了**真捏合分支"（anchor 场景 zoom 1→2.0），
    //     再谈 clamp 与交接。锚点不成立 ⇒ 四条一起红，并如实说明是锚点而非功能。

    // ④-2：把"因缺 PDF 而红"的 PDF 基底判据收口成 N/A（pdf_available=true 时为空 ⇒ 桌面不变）。
    let na_names = compute_na_names(&entries, pdf_available);
    finish(entries, na_names, pdf_available);
}

/// B6（2026-10-11）：自检判据段 `bitmap_fill_decision_rules` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_bitmap_fill_decision_rules(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let fr = ui
        .get("reader")
        .and_then(|r| r.get("fillRules"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let s = |k: &str| fr.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let got_backfill = s("backfill");
    let got_offer = s("offer");
    let want_backfill = "0/0=0,0/3=1,2/3=1,3/3=0,4/3=0,3/0=0";
    let want_offer = "0000=1,0100=0,0010=0,0001=0,5000=0,5010=0";
    let mut bad: Vec<String> = Vec::new();
    if got_backfill.is_empty() && got_offer.is_empty() {
        bad.push("探针没回填真值表（接线断了？）".into());
    }
    if got_backfill != want_backfill {
        bad.push(format!(
            "shouldBackfillBitmaps 真值表={got_backfill}（须 {want_backfill}）"
        ));
    }
    if got_offer != want_offer {
        bad.push(format!(
            "shouldOfferBitmapFill 真值表={got_offer}（须 {want_offer}）"
        ));
    }
    entries.push(vault_io::SelftestEntry {
        name: "bitmap_fill_decision_rules".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!("补做判据 6 项 / 按钮判据 6 项全等（{want_backfill}）")
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `bitmap_job_fills_all_pages` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_bitmap_job_fills_all_pages(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let bj = ui
        .get("reader")
        .and_then(|r| r.get("bitmapJob"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let s = |k: &str| -> String {
        bj.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
    };
    let doc_path = s("docPath");
    let phase = s("phase");
    let job_err = s("jobError");
    let probe_err = s("error");
    let src_err = s("srcError");
    let done = bj.get("done").and_then(|v| v.as_i64()).unwrap_or(-1);
    let total = bj.get("total").and_then(|v| v.as_i64()).unwrap_or(-1);
    let src_long = bj.get("srcLong").and_then(|v| v.as_u64()).unwrap_or(0);
    let src_jpeg = bj.get("srcIsJpeg").and_then(|v| v.as_bool()).unwrap_or(false);
    let written: Vec<u32> = bj
        .get("writtenPages")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).collect())
        .unwrap_or_default();

    let mut bad: Vec<String> = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    if !probe_err.is_empty() {
        bad.push(format!("探针抛错：{probe_err}"));
    }
    if doc_path.is_empty() {
        bad.push("探针没回填 docPath（判据的前提不成立）".into());
    }
    if !job_err.is_empty() {
        bad.push(format!("任务 error={job_err}"));
    }
    if phase != "done" {
        bad.push(format!("任务终态 phase={phase}（须 done）"));
    }
    if total < 1 {
        bad.push(format!("total={total}（须 ≥1）"));
    }
    if done != total {
        bad.push(format!("done={done} 与 total={total} 不等（没走完）"));
    }
    if written.is_empty() {
        bad.push("一页都没新写（writtenPages 为空）—— 跳过表错了，或没真落盘".into());
    }
    // ⑤ 前端渲染尺度。字面量 1600 = 前端 `STORE_TARGET_LONG_SIDE` 与后端
    //    `pages_cache::STORE_MAX_SIDE` **必须一致**的那个值 —— 任一侧漂了都该红。
    if !src_err.is_empty() {
        bad.push(format!("pageJpegForStore 探针失败：{src_err}"));
    } else {
        if !src_jpeg {
            bad.push("pageJpegForStore 吐的不是 JPEG（base64 头不是 /9j/）".into());
        }
        if src_long.abs_diff(1600) > 2 {
            bad.push(format!(
                "pageJpegForStore 长边={src_long}（须 1600）—— 渲染尺度漂了：渲大了白烧 CPU、渲小了会糊"
            ));
        }
    }
    // ② 后端清单必须涵盖整本；④ 新写的那几页读回来必须是 1600 长边的 JPEG
    if !doc_path.is_empty() && total >= 1 {
        match study_page_bitmaps(doc_path.clone()) {
            Ok(list) => {
                let missing: Vec<u32> = (1..=total as u32)
                    .filter(|p| !list.pages.contains(p))
                    .collect();
                if !missing.is_empty() {
                    bad.push(format!("位图清单缺页 {missing:?}（整本没做全）"));
                }
                parts.push(format!("清单 {} 页", list.pages.len()));
            }
            Err(e) => bad.push(format!("study_page_bitmaps 报错：{e}")),
        }
    }
    let mut checked = 0usize;
    let mut sample = String::new();
    for p in written.iter().take(8) {
        match study_page_bitmap(doc_path.clone(), *p) {
            Ok(s64) => {
                let raw = ocr::decode_b64(&s64).unwrap_or_default();
                if raw.len() < 3 || raw[..3] != [0xFF, 0xD8, 0xFF] {
                    bad.push(format!("第 {p} 页读回来不是 JPEG（存储格式漂了）"));
                    continue;
                }
                match image::load_from_memory(&raw) {
                    Ok(img) => {
                        let long = img.width().max(img.height());
                        if long.abs_diff(1600) > 2 {
                            bad.push(format!("第 {p} 页落盘长边={long}（须 1600）"));
                        } else {
                            checked += 1;
                            if sample.is_empty() {
                                sample = format!("{p}#{}x{}", img.width(), img.height());
                            }
                        }
                    }
                    Err(e) => bad.push(format!("第 {p} 页位图解不开：{e}")),
                }
            }
            Err(e) => bad.push(format!("第 {p} 页位图读不上来：{e}")),
        }
    }
    entries.push(vault_io::SelftestEntry {
        name: "bitmap_job_fills_all_pages".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "夹具 PDF：经 requestBitmapJob 起任务，done={done}/{total}、新写 {} 页、抽查 {checked} 页（{sample}）、清单全覆盖、落盘 JPEG 长边 1600、前端渲染长边 {src_long}",
                written.len()
            )
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `bitmap_job_request_is_idempotent` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_bitmap_job_request_is_idempotent(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let bj = ui
        .get("reader")
        .and_then(|r| r.get("bitmapJob"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let flag = |k: &str| bj.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let num = |k: &str| bj.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let mut bad: Vec<String> = Vec::new();
    if !flag("busyAfterFirst") {
        bad.push(
            "第一次请求的同步返回点上 busy 还不是真 —— `starting` 占位没生效（空档窗口敞着）"
                .into(),
        );
    }
    if num("runsAfterTriple") != 0 {
        bad.push(format!(
            "三连之后轮数={}（须 0：此时连第一个 await 都没跨过，不该已经启动）",
            num("runsAfterTriple")
        ));
    }
    if flag("queuedAfterTriple") {
        bad.push("同一份文档被重复入队（三连里有请求落进了空档）".into());
    }
    let runs_done = num("runsAfterIdle");
    if runs_done != 1 {
        bad.push(format!(
            "收尾后轮数={runs_done}（须 1）—— 同一份文档被做了 {runs_done} 遍"
        ));
    }
    if !flag("ghostQueued") {
        bad.push("正在做 A 时请求 B，B 没进队列（排队语义丢了）".into());
    }
    entries.push(vault_io::SelftestEntry {
        name: "bitmap_job_request_is_idempotent".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "连调 3 次：busy 同步可见、轮数 0→1、无重复入队；忙时请求另一份 ⇒ 已排队（等待 {} ms 起任务）",
                num("startWaitedMs")
            )
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `bitmap_summary_states_produce` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_bitmap_summary_states_produce(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let bj = ui
        .get("reader")
        .and_then(|r| r.get("bitmapJob"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let summary = bj
        .get("summary")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let total = bj.get("total").and_then(|v| v.as_i64()).unwrap_or(-1);
    let mut bad: Vec<String> = Vec::new();
    if summary.trim().is_empty() {
        bad.push("摘要为空（收尾没算，或任务根本没跑）".into());
    } else {
        let want_count = format!("页面位图 {total} 张");
        if !summary.contains(&want_count) {
            bad.push(format!("摘要里没有「{want_count}」—— 只报了范围没报产出"));
        }
        for k in ["新存", "已有", "失败"] {
            if !summary.contains(k) {
                bad.push(format!("摘要里缺「{k}」这一档"));
            }
        }
    }
    entries.push(vault_io::SelftestEntry {
        name: "bitmap_summary_states_produce".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            summary
        } else {
            format!("{}（原文：{summary}）", bad.join("；"))
        },
    });
}


/// 2026-10-22（开卷卡顿整改 · 批 5）：自检判据段 `reader_open_does_not_block_the_ui`
/// —— 「打开文档不再让整个应用发木」的可证伪观测面。
///
/// ── 判据 ────────────────────────────────────────────────────────────
/// ① 前置锚点：`jankSelfCheck` 必须证明观测器**真能记到**一次自造的 130 ms 忙等
///    （`supported && sawIt`）。没有这个锚点，下面那些 0 与「观测器根本没工作」
///    在数据上**完全无法区分** —— 那正是本项目最忌的假绿。
/// ② 逐份样例文档，开卷窗口（`new Reader(path)` → `await ready`）内：
///    · 不许出现 >100 ms 的长任务（`count100 == 0`）——「明显卡住」那根线；
///    · 长任务合计 ≤ 300 ms —— 零星几十毫秒的排版/GC 允许，但不许回到
///      「一页一顿、连成一片」。
/// ③ 每一份都必须在**观测器工作状态下**量的（该行 `jank.supported == true`），
///    否则那一行是「没量」而不是「不卡」，不许当 0 条算。
///
/// ── 它有多硬（必须写下来，否则以后有人会以为它很硬）──────────────────
/// 夹具 PDF **只有 2 页**。现场那次是 699 页一次全画、每页 60–100 ms ——
/// 同一套写法在 2 页夹具上**凑不出**一次 >100 ms 的长任务。
/// ⇒ 本条不是「开卷卡顿」的主力守卫，主力是 `reader_lazy_path_is_lazy`
///   （它直接数「打开后画出了几页」）。本条守的是另一件事：
///   **主线程上还有没有整段的同步活儿**（读整本字节、量全本几何、
///   一次建全文字层、在主线程光栅化）—— 这类一旦搬回打开链，
///   300 ms 合计天花板与 >100 ms 计数的**头**会先露出来。
///
/// ── 为什么必须有它 ──────────────────────────────────────────────────
/// 这次整改的全部结论都是时间。库内此前 `PerformanceObserver` / `longtask`
/// 一处都没有（2026-10-22 grep 实测 0 处）⇒ 把代码改回旧写法，`tsc` / `eslint` /
/// 三个审计脚本照样全绿，用户重新经历顿挫而所有判据都说好。
fn selftest_reader_open_does_not_block_the_ui(
    ui: &serde_json::Value,
    entries: &mut Vec<vault_io::SelftestEntry>,
) {
    // 开卷窗口的合计天花板（ms）。整本 2 页夹具的正常读数在个位数到几十毫秒之间；
    // 300 留出足够的机器抖动余量，同时远低于「每页 60–100 ms × 多页」那种形态。
    const OPEN_TOTAL_CEIL_MS: f64 = 300.0;

    let reader = ui.get("reader").cloned().unwrap_or(serde_json::Value::Null);
    let sc = reader
        .get("jankSelfCheck")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let sc_supported = sc.get("supported").and_then(|v| v.as_bool()).unwrap_or(false);
    let sc_saw = sc.get("sawIt").and_then(|v| v.as_bool()).unwrap_or(false);
    let sc_max = sc.get("max").and_then(|v| v.as_f64()).unwrap_or(0.0);

    let mut bad: Vec<String> = Vec::new();
    let mut parts: Vec<String> = Vec::new();

    // ① 前置锚点
    if sc.is_null() {
        bad.push("探针没回填 jankSelfCheck（接线断了？判据的前提不成立）".into());
    } else if !sc_supported {
        bad.push(
            "长任务观测器不可用（宿主不支持 PerformanceObserver 的 longtask）\
             ⇒ 本条**测不了**，不能算通过"
                .into(),
        );
    } else if !sc_saw {
        bad.push(format!(
            "观测器没记到自造的一次 130 ms 停顿（读到最长 {sc_max:.0} ms）\
             ⇒ 读数不可信，不能当成「不卡」"
        ));
    }

    // ② ③ 逐份样例文档
    let docs = reader
        .get("docs")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for d in &docs {
        let name = d.get("name").and_then(|v| v.as_str()).unwrap_or("?").to_string();
        let jank = d.get("jank").cloned().unwrap_or(serde_json::Value::Null);
        if jank.is_null() {
            // 该份文档的阅读页本身抛错了 ⇒ 这一行由别的判据去判，
            // 这里不重复报同一个错（否则一处故障会红两条，指错方向）。
            let err = d.get("error").and_then(|v| v.as_str()).unwrap_or("");
            if err.is_empty() {
                bad.push(format!("{name}: 探针没回填 jank（接线断了？）"));
            }
            continue;
        }
        let supported = jank.get("supported").and_then(|v| v.as_bool()).unwrap_or(false);
        let count = jank.get("count").and_then(|v| v.as_f64()).unwrap_or(-1.0);
        let count100 = jank.get("count100").and_then(|v| v.as_f64()).unwrap_or(-1.0);
        let total = jank.get("total").and_then(|v| v.as_f64()).unwrap_or(-1.0);
        let max = jank.get("max").and_then(|v| v.as_f64()).unwrap_or(-1.0);
        if !supported {
            bad.push(format!(
                "{name}: 该文档的窗口里观测器没工作（supported=false）—— \
                 这一份是「没量」，不是「不卡」"
            ));
            continue;
        }
        parts.push(format!(
            "{name}：长任务 {count:.0} 次（>100ms {count100:.0} 次）、最长 {max:.0} ms、合计 {total:.0} ms"
        ));
        if count100 > 0.0 {
            bad.push(format!(
                "{name}: 开卷窗口里出现 {count100:.0} 次 >100 ms 的主线程长任务（最长 {max:.0} ms）\
                 —— 打开时又在主线程干整段活儿了"
            ));
        }
        if total > OPEN_TOTAL_CEIL_MS {
            bad.push(format!(
                "{name}: 开卷窗口长任务合计 {total:.0} ms（天花板 {OPEN_TOTAL_CEIL_MS:.0} ms）"
            ));
        }
    }

    entries.push(vault_io::SelftestEntry {
        name: "reader_open_does_not_block_the_ui".into(),
        passed: !parts.is_empty() && bad.is_empty(),
        detail: format!(
            "{}{}",
            if parts.is_empty() {
                "探针未回填（没有任何一份文档报出 jank）".to_string()
            } else {
                format!(
                    "观测器自证：能记到自造停顿（最长 {sc_max:.0} ms）；{}",
                    parts.join("；")
                )
            },
            if bad.is_empty() {
                String::new()
            } else {
                format!("；✗ {}", bad.join("；"))
            }
        ),
    });
}

/// 2026-10-22（开卷卡顿整改 · 批 5）：自检判据段 `bitmap_job_does_not_block_the_ui`
/// —— 「上传后一次性加工」期间，界面必须仍然能用。
///
/// ── 判据 ────────────────────────────────────────────────────────────
/// ① 前置锚点：同 `reader_open_does_not_block_the_ui` 的观测器自证（`supported && sawIt`）。
/// ② **任务真的跑过**：`phase == "done"` 且 `done == total >= 1`
///    —— 否则「0 次停顿」可能只是「什么都没做」（假绿）。
/// ③ 加工窗口（`jankReset()` → `bitmapJobIdle()`）内：
///    · 不许出现 >100 ms 的长任务（`count100 == 0`）；
///    · 长任务合计 ≤ 500 ms —— 整本允许零星几次进度回写 / IPC / 日志，
///      但绝不允许回到「每页 60–100 ms 在主线程光栅化」那种形态。
///
/// ── 为什么必须有它（这是本批最硬的一条）──────────────────────────────
/// 批 2 之前，每一页都是**界面线程**渲染 + `toBlob` 编码 + IPC 落盘，
/// 每页 60–100 ms ⇒ 用户一边翻书一边承受整本 699 次的顿挫（实测整段 8 分 14 秒）。
/// 批 2 把光栅化整条搬进了 Worker。但「搬进 Worker」这件事**没有任何界面迹象**：
/// 搬回去，界面照样出图、磁盘照样有文件，只有时间戳会变。
/// ⇒ 用长任务计数把它钉住：光栅化若回到主线程，2 页夹具就能撞出 >100 ms 的长任务。
fn selftest_bitmap_job_does_not_block_the_ui(
    ui: &serde_json::Value,
    entries: &mut Vec<vault_io::SelftestEntry>,
) {
    // 加工窗口的合计天花板（ms）。比开卷宽：整本任务允许零星几十毫秒的
    // 进度回写与 IPC；但「每页一顿」在 2 页夹具上就已经 ≥120 ms 且必含 >100 ms 的条目。
    const JOB_TOTAL_CEIL_MS: f64 = 500.0;

    let reader = ui.get("reader").cloned().unwrap_or(serde_json::Value::Null);
    let sc = reader
        .get("jankSelfCheck")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let sc_supported = sc.get("supported").and_then(|v| v.as_bool()).unwrap_or(false);
    let sc_saw = sc.get("sawIt").and_then(|v| v.as_bool()).unwrap_or(false);
    let sc_max = sc.get("max").and_then(|v| v.as_f64()).unwrap_or(0.0);

    let bj = reader
        .get("bitmapJob")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let phase = bj.get("phase").and_then(|v| v.as_str()).unwrap_or("");
    let done = bj.get("done").and_then(|v| v.as_i64()).unwrap_or(-1);
    let total = bj.get("total").and_then(|v| v.as_i64()).unwrap_or(-1);
    let probe_err = bj.get("error").and_then(|v| v.as_str()).unwrap_or("");

    let mut bad: Vec<String> = Vec::new();

    // ① 前置锚点
    if sc.is_null() {
        bad.push("探针没回填 jankSelfCheck（接线断了？判据的前提不成立）".into());
    } else if !sc_supported {
        bad.push(
            "长任务观测器不可用（宿主不支持 PerformanceObserver 的 longtask）\
             ⇒ 本条**测不了**，不能算通过"
                .into(),
        );
    } else if !sc_saw {
        bad.push(format!(
            "观测器没记到自造的一次 130 ms 停顿（读到最长 {sc_max:.0} ms）\
             ⇒ 读数不可信，不能当成「不卡」"
        ));
    }

    // ② 任务真的跑过（否则 ③ 的 0 是「没做事」的 0）
    if !probe_err.is_empty() {
        bad.push(format!("加工探针抛错：{probe_err}"));
    }
    if phase != "done" || total < 1 || done != total {
        bad.push(format!(
            "任务没真跑完（phase={phase}、done={done}/{total}）⇒ 本条无法证明「加工不卡」"
        ));
    }

    // ③ 加工窗口内的主线程
    let jank = bj
        .get("jankWhileRunning")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let mut numbers = String::new();
    if jank.is_null() {
        bad.push("探针没回填 jankWhileRunning（接线断了？）".into());
    } else {
        let supported = jank.get("supported").and_then(|v| v.as_bool()).unwrap_or(false);
        let count = jank.get("count").and_then(|v| v.as_f64()).unwrap_or(-1.0);
        let count100 = jank.get("count100").and_then(|v| v.as_f64()).unwrap_or(-1.0);
        let total_ms = jank.get("total").and_then(|v| v.as_f64()).unwrap_or(-1.0);
        let max = jank.get("max").and_then(|v| v.as_f64()).unwrap_or(-1.0);
        if !supported {
            bad.push(
                "加工窗口里观测器没工作（supported=false）—— 这是「没量」，不是「不卡」".into(),
            );
        } else {
            numbers = format!(
                "长任务 {count:.0} 次（>100ms {count100:.0} 次）、最长 {max:.0} ms、合计 {total_ms:.0} ms"
            );
            if count100 > 0.0 {
                bad.push(format!(
                    "加工期间出现 {count100:.0} 次 >100 ms 的主线程长任务（最长 {max:.0} ms）\
                     —— 光栅化又回到界面线程了（必须全在 Worker 里）"
                ));
            }
            if total_ms > JOB_TOTAL_CEIL_MS {
                bad.push(format!(
                    "加工期间长任务合计 {total_ms:.0} ms（天花板 {JOB_TOTAL_CEIL_MS:.0} ms）"
                ));
            }
        }
    }

    entries.push(vault_io::SelftestEntry {
        name: "bitmap_job_does_not_block_the_ui".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "观测器自证：能记到自造停顿（最长 {sc_max:.0} ms）；夹具 PDF 加工 {total} 页（done={done}）期间{numbers}\
                 —— 光栅化在 Worker 里，界面线程没被占住"
            )
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `html_import_sanitizes` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_html_import_sanitizes(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let san = ui.get("sanitize").cloned().unwrap_or(serde_json::Value::Null);
    let (passed, detail) = html_import_sanitizes(&san);
    entries.push(vault_io::SelftestEntry {
        name: "html_import_sanitizes".into(),
        passed,
        detail,
    });
}

/// B6（2026-10-11）：自检判据段 `image_formula_cache_hit` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_image_formula_cache_hit(_ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let probe: &[u8] = b"\x89PNG\r\n\x1a\n KMP formula selftest probe v1";
    let key = formula::image_cache_key(probe);
    formula::DbLatexCache::forget(&key);
    let vision = formula::StubVisionLatex::new();
    let first =
        formula::to_latex(&vision, &formula::DbLatexCache, probe, "selftest");
    let n1 = vision.call_count();
    let second =
        formula::to_latex(&vision, &formula::DbLatexCache, probe, "selftest");
    let n2 = vision.call_count();
    formula::DbLatexCache::forget(&key);
    let (passed, detail) = match (first, second) {
        (Ok(a), Ok(b)) => (
            !a.cache_hit && b.cache_hit && n1 == 1 && n2 == n1,
            format!(
                "首次 cacheHit={} 模型调用={n1}（须 false/1）；二次 cacheHit={} 模型调用={n2}（须 true，增量 0）",
                a.cache_hit, b.cache_hit
            ),
        ),
        (a, b) => (false, format!("转换失败：{a:?} / {b:?}")),
    };
    entries.push(vault_io::SelftestEntry {
        name: "image_formula_cache_hit".into(),
        passed,
        detail,
    });
}

/// B6（2026-10-11）：自检判据段 `ink_multi_pointer_single_stroke` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_ink_multi_pointer_single_stroke(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let s = |k: &str| l.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let num = |k: &str| l.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let flag = |k: &str| l.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let mut bad: Vec<String> = Vec::new();
    // ── 前置锚点：单指对照臂 ──
    let (base, single_n, single_pts) = (
        num("inkStrokeBase"),
        num("inkSingleStrokeCount"),
        num("inkSinglePointCount"),
    );
    if base != 0 || single_n != 1 || single_pts != 3 {
        bad.push(format!(
            "前置锚点：单指对照臂不成立（resetAnnot 后 base={base}、单指后 {single_n} 笔 / {single_pts} 点，须 0 / 1 / 3）—— 手写链路没通，本判据无法证伪"
        ));
    }
    // ── 主断言：多指序列后仍是 1 笔、4 点、首点 = 主指针 down 点 ──
    let (multi_n, multi_pts) = (num("inkMultiStrokeCount"), num("inkMultiPointCount"));
    if multi_n != single_n + 1 {
        bad.push(format!(
            "多指序列后落盘 {multi_n} 笔（须 {}）—— 第二根指针的 down 重建了 `live`",
            single_n + 1
        ));
    }
    if multi_pts != 4 {
        bad.push(format!(
            "多指序列后这一笔只有 {multi_pts} 个点（须 4）—— 第一根指针已采的点被丢弃（轨迹丢失）"
        ));
    }
    if !flag("inkMultiFirstIsPrimaryDown") {
        bad.push("多指序列后这一笔的首点**不是**主指针的 down 点 —— 笔迹被非主指针接管".into());
    }
    if !s("inkDiag").is_empty() {
        bad.push(format!("手势探针报错：{}", s("inkDiag")));
    }
    entries.push(vault_io::SelftestEntry {
        name: "ink_multi_pointer_single_stroke".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "单指 {single_n} 笔/{single_pts} 点 → 非主指针插队后仍 {multi_n} 笔/{multi_pts} 点、首点=主指针 down；观测 {}",
                s("inkObserved")
            )
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `ink_pen_mode_ignores_touch` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_ink_pen_mode_ignores_touch(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let s = |k: &str| l.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let num = |k: &str| l.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let mut bad: Vec<String> = Vec::new();
    let (multi_n, touch_n, post_n) = (
        num("inkMultiStrokeCount"),
        num("inkTouchStrokeCount"),
        num("inkPostTouchPenCount"),
    );
    // ── 前置锚点：touch 之后再画一笔 pen 必须成功 ──
    if post_n != touch_n + 1 {
        bad.push(format!(
            "前置锚点：touch 之后的对照臂 pen 笔未落盘（{touch_n} → {post_n}，须 +1）—— 手写链路没通，本判据无法证伪"
        ));
    }
    if multi_n < 1 {
        bad.push("前置锚点：pen 模式下先前的 pen 笔未落盘 —— 无法验证 touch 是否被忽略".into());
    }
    // ── 主断言：touch 序列不得落盘 ──
    if touch_n != multi_n {
        bad.push(format!(
            "pen 模式下 touch 序列落盘了笔迹（{multi_n} → {touch_n}）—— 手掌/手指误触即画线"
        ));
    }
    if !s("inkDiag").is_empty() {
        bad.push(format!("手势探针报错：{}", s("inkDiag")));
    }
    entries.push(vault_io::SelftestEntry {
        name: "ink_pen_mode_ignores_touch".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "pen 模式：pen 笔 {multi_n} → touch 后仍 {touch_n}（不落盘）→ 再画 pen {post_n}；观测 {}",
                s("inkObserved")
            )
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `lasso_branch_diff_pinned` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_lasso_branch_diff_pinned(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let bd = ui.get("branchDiff").cloned().unwrap_or(serde_json::Value::Null);
    let (passed, detail) = lasso_branch_diff_pinned(&bd);
    entries.push(vault_io::SelftestEntry {
        name: "lasso_branch_diff_pinned".into(),
        passed,
        detail,
    });
}

/// B6（2026-10-11）：自检判据段 `lasso_crop_deterministic_for_same_polygon` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_lasso_crop_deterministic_for_same_polygon(_ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    // 造一张有花纹的页：纯白图上若没有内容，字节相同不能证明"没引入随机性"。
    let mut pg = image::RgbImage::from_pixel(400, 400, image::Rgb([255u8, 255, 255]));
    for yy in 0..400u32 {
        for xx in 0..400u32 {
            if ((xx / 17) + (yy / 23)) % 3 == 0 {
                pg.put_pixel(xx, yy, image::Rgb([30u8, 90, 200]));
            }
        }
    }
    let poly = [(0.2f32, 0.2f32), (0.8, 0.25), (0.6, 0.8), (0.25, 0.7)];
    let a = crate::study::region_crop::crop_polygon_from(&pg, &poly);
    let b = crate::study::region_crop::crop_polygon_from(&pg, &poly);
    let (passed, detail) = match (a, b) {
        (Ok(a), Ok(b)) => {
            let same_bytes = a == b;
            let is_png = a.starts_with(&[0x89, b'P', b'N', b'G']);
            let same_key = crate::study::formula::image_cache_key(&a)
                == crate::study::formula::image_cache_key(&b);
            (
                same_bytes && is_png && same_key,
                format!(
                    "两次多边形裁剪：逐字节相同={same_bytes}（须真）、产物是 PNG={is_png}、\
                     内容哈希相同={same_key}（须真）"
                ),
            )
        }
        _ => (false, "多边形裁剪报错（见 region_crop 单测）".into()),
    };
    entries.push(vault_io::SelftestEntry {
        name: "lasso_crop_deterministic_for_same_polygon".into(),
        passed,
        detail,
    });
}

/// B6（2026-10-11）：自检判据段 `lasso_crop_polygon_transparent_outside` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_lasso_crop_polygon_transparent_outside(_ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let mut pg = image::RgbImage::from_pixel(400, 400, image::Rgb([255u8, 255, 255]));
    for yy in 150..250u32 {
        for xx in 150..250u32 {
            pg.put_pixel(xx, yy, image::Rgb([255u8, 0, 0]));
        }
    }
    // 大三角 (0.15,0.15)(0.85,0.15)(0.5,0.85)：外接矩形 (0.15,0.15,0.7,0.7) ⇒ 280×280。
    let poly = [(0.15f32, 0.15f32), (0.85, 0.15), (0.5, 0.85)];
    let (passed, detail) = match crate::study::region_crop::crop_polygon_from(&pg, &poly) {
        Ok(bytes) => match image::load_from_memory(&bytes) {
            Ok(dynimg) => {
                let img = dynimg.to_rgba8();
                let (w, h) = (img.width(), img.height());
                let tl = img.get_pixel(0, 0).0[3]; // 左上 = 顶点 ⇒ 圈内
                let bl = img.get_pixel(1, h - 2).0[3]; // 左下 ⇒ 圈外
                let br = img.get_pixel(w - 2, h - 2).0[3]; // 右下 ⇒ 圈外
                let c = img.get_pixel(w / 2, h / 2).0; // 中心 ⇒ 圈内（红块上）
                let has_transparent = img.pixels().any(|p| p.0[3] == 0);
                let has_opaque = img.pixels().any(|p| p.0[3] != 0);
                let ok = w == 280
                    && h == 280
                    && tl == 255
                    && bl == 0
                    && br == 0
                    && c[3] == 255
                    && [c[0], c[1], c[2]] == [255, 0, 0]
                    && has_transparent
                    && has_opaque;
                (
                    ok,
                    format!(
                        "多边形抠图 {w}×{h}（须 280×280）：左上(圈内)α={tl}（须 255）、\
                         左下/右下(圈外)α={bl}/{br}（须 0）、中心α={} 色={:?}（须 255 / [255,0,0]）、\
                         含透明像素={has_transparent}、含不透明像素={has_opaque}",
                        c[3],
                        [c[0], c[1], c[2]]
                    ),
                )
            }
            Err(e) => (false, format!("多边形抠图产物不是合法 PNG：{e}")),
        },
        Err(e) => (false, format!("多边形裁剪报错：{e}")),
    };
    entries.push(vault_io::SelftestEntry {
        name: "lasso_crop_polygon_transparent_outside".into(),
        passed,
        detail,
    });
}

/// B6（2026-10-11）：自检判据段 `lasso_degenerate_miss_log_pinned` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_lasso_degenerate_miss_log_pinned(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let dl = ui.get("degenerateLog").cloned().unwrap_or(serde_json::Value::Null);
    let (passed, detail) = lasso_degenerate_miss_log_pinned(&dl);
    entries.push(vault_io::SelftestEntry {
        name: "lasso_degenerate_miss_log_pinned".into(),
        passed,
        detail,
    });
}

/// B6（2026-10-11）：自检判据段 `lasso_hit_rules` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_lasso_hit_rules(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let h = ui
        .get("reader")
        .and_then(|r| r.get("hitRules"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let s = |k: &str| h.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let (got_inside, got_area, got_dist, got_pick) =
        (s("inside"), s("area"), s("dist"), s("pick"));
    let want_inside = "center=1,outside=0,empty=0";
    let want_area = "big=0.6400,small=0.0400,degenerate=0.0000";
    let want_dist = "onEdge=0.0000,outside004=0.0400,leftEdge=0.0200";
    let want_pick = "overlapTakesSmall=small,missIsNone=none,tolHits=big";
    let mut bad: Vec<String> = Vec::new();
    if got_inside.is_empty() && got_area.is_empty() {
        bad.push("探针没回填命中测试真值表（接线断了？）".into());
    }
    for (name, got, want) in [
        ("pointInPolygon", &got_inside, want_inside),
        ("polygonArea", &got_area, want_area),
        ("distanceToPolygon", &got_dist, want_dist),
        ("pickLassoAt", &got_pick, want_pick),
    ] {
        if got != want {
            bad.push(format!("{name} 真值表={got}（须 {want}）"));
        }
    }
    entries.push(vault_io::SelftestEntry {
        name: "lasso_hit_rules".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!("命中测试 4 组真值表全等（含闭合边 {want_dist}）")
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `lasso_hit_rules_c3_hardening` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_lasso_hit_rules_c3_hardening(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let h = ui
        .get("reader")
        .and_then(|r| r.get("hitRules"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let got_c3 = h
        .get("c3")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    // 期望串**逐字**取自 TS 探针的实际输出（不是手抄）：
    //   node print-c3.mjs  ⇒  本行一字不差
    let want_c3 = "nan.dist=Infinity,nan.dist1=Infinity,nan.inside=0,\
                   degen.area=0.000000,degen.pick=big,degen.pickAlone=degen,\
                   bow.area=0.4250,bow.insidePt=1,mid.insidePt=1,\
                   bow.pick=mid,mid.area=0.0400";
    let mut bad: Vec<String> = Vec::new();
    if got_c3.is_empty() {
        bad.push("探针没回填 C3 真值表（`out.c3` 接线断了？）".into());
    } else if got_c3 != want_c3 {
        bad.push(format!("C3 真值表={got_c3}"));
        bad.push(format!("         须={want_c3}"));
    }
    entries.push(vault_io::SelftestEntry {
        name: "lasso_hit_rules_c3_hardening".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            "C3 三条修复（自交圈 / 退化圈 / 非有限坐标）运行时真值表全等".to_string()
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `lasso_remove_marker` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_lasso_remove_marker(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let a = ui
        .get("reader")
        .and_then(|r| r.get("annot"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let flag = |k: &str| a.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let num = |k: &str| a.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let mut bad: Vec<String> = Vec::new();
    if !flag("rmApplied") {
        bad.push("removeLasso 没返回 true（这条圈不在本页？）".into());
    }
    if num("rmBefore") != 1 || num("rmAfter") != 0 {
        bad.push(format!(
            "删除前后条数 {}/{}（须 1/0）",
            num("rmBefore"),
            num("rmAfter")
        ));
    }
    if !flag("rmGone") {
        bad.push("删除后该 id 仍在内存里".into());
    }
    if num("rmPersisted") != 0 {
        bad.push(format!(
            "落盘仍有 {} 条（删了没写盘？重开就回来了）",
            num("rmPersisted")
        ));
    }
    if !flag("rmUndoApplied") || !flag("rmUndoBack") {
        bad.push("删除没入撤销栈 —— 误删一个圈 Ctrl+Z 救不回来（与删笔迹不对称）".into());
    }
    if flag("rmSecond") {
        bad.push("对已不在的 id 再删仍返回 true（调用方无法区分「圈已不在」）".into());
    }
    entries.push(vault_io::SelftestEntry {
        name: "lasso_remove_marker".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "删圈：{}→{} 条、落盘 {} 条、撤销可回、二次删返回 {}",
                num("rmBefore"),
                num("rmAfter"),
                num("rmPersisted"),
                flag("rmSecond")
            )
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `lasso_tol_is_anisotropic` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_lasso_tol_is_anisotropic(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let h = ui
        .get("reader")
        .and_then(|r| r.get("hitRules"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let got_tol = h
        .get("tol")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    // 期望串**逐字**取自 TS 探针的实际输出（`node probe-tol.mjs`），不是手抄
    let want_tol = "bandLo=none,bandMid=none,bandHi=none,\
                    aboveBand=none,insideTol=big,sideOk=big";
    let mut bad: Vec<String> = Vec::new();
    if got_tol.is_empty() {
        bad.push("探针没回填命中容差真值表（`out.tol` 接线断了？）".into());
    } else if got_tol != want_tol {
        bad.push(format!("命中容差真值表={got_tol}"));
        bad.push(format!("              须={want_tol}"));
    }
    entries.push(vault_io::SelftestEntry {
        name: "lasso_tol_is_anisotropic".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            "命中容差按页宽/页高分轴折算；「错放大带」整条不可命中".to_string()
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `page_bitmap_put_without_ocr` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_page_bitmap_put_without_ocr(_ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let doc = study_root().join("bitmap-put-probe.pdf");
    let mut bad: Vec<String> = Vec::new();
    // 一份最小的"文档"：`doc_key` 是**内容寻址**（sha1(前 1MiB + 长度)），
    // 只要文件存在、可读即可，内容不影响位图路径。
    if let Err(e) = std::fs::write(&doc, b"%PDF-1.4 kmp-selftest-bitmap-put") {
        bad.push(format!("临时文档写不出来（判据的前提不成立）：{e}"));
    }
    // 造一张**真 PNG**：故意取非正方形，否则"比例对不对"断不出名堂。
    let (pw, ph) = (40u32, 90u32);
    let png: Vec<u8> = {
        let img = image::RgbImage::from_pixel(pw, ph, image::Rgb([250u8, 250, 250]));
        let mut buf: Vec<u8> = Vec::new();
        match image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        {
            Ok(()) => buf,
            Err(e) => {
                bad.push(format!("造探针 PNG 失败：{e}"));
                Vec::new()
            }
        }
    };
    let b64: String = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(&png)
    };
    let doc_id = doc.to_string_lossy().to_string();
    let page: u32 = 7;
    let mut wrote: u32 = 0;
    if !png.is_empty() {
        match study_page_bitmap_put(doc_id.clone(), page, b64.clone()) {
            Ok(n) => wrote = n,
            Err(e) => bad.push(format!("study_page_bitmap_put 报错：{e}")),
        }
        if wrote == 0 {
            bad.push("首次落盘返回 0（没写）—— 位图供给断了".into());
        }
        // ② 清单收录 + 比例与该位图**像素**一致
        match study_page_bitmaps(doc_id.clone()) {
            Ok(list) => {
                if !list.pages.contains(&page) {
                    bad.push(format!(
                        "位图清单里没有刚落下的第 {page} 页（清单={:?}）",
                        list.pages
                    ));
                }
                // 这份临时文档**只落了一页** ⇒ 它必然就是"最小已缓存页"，
                // 代表性比例一定取自它 ⇒ 下面的断言与旧口径（逐页比例）**等价**。
                let want = ph as f64 / pw as f64;
                if (list.aspect - want).abs() > 0.01 {
                    bad.push(format!(
                        "代表性 aspect={:.4}（须 ≈{want:.4}）—— 页盒比例取自位图这条路断了",
                        list.aspect
                    ));
                }
            }
            Err(e) => bad.push(format!("study_page_bitmaps 报错：{e}")),
        }
        // ③ 再落一次：跳过
        match study_page_bitmap_put(doc_id.clone(), page, b64) {
            Ok(0) => {}
            Ok(n) => bad.push(format!("同一页再落盘返回 {n}（须 0＝跳过，沿用 save_page 语义）")),
            Err(e) => bad.push(format!("第二次 study_page_bitmap_put 报错：{e}")),
        }
        // ④ 读回的是 JPEG（存的是转码后的 JPEG，不是递来的 PNG）
        match study_page_bitmap(doc_id.clone(), page) {
            Ok(s) => {
                let raw = ocr::decode_b64(&s).unwrap_or_default();
                if raw.len() < 3 || raw[..3] != [0xFF, 0xD8, 0xFF] {
                    bad.push("读回的位图不是 JPEG（前 3 字节不是 SOI）—— 存储格式漂了".into());
                }
            }
            Err(e) => bad.push(format!("study_page_bitmap 读回报错：{e}")),
        }
    }
    // 收尾：清掉这份临时文档的位图与文件，别给后面的判据留状态。
    let _ = pages_cache::clear(&doc);
    let _ = std::fs::remove_file(&doc);
    entries.push(vault_io::SelftestEntry {
        name: "page_bitmap_put_without_ocr".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "临时文档落一页位图（写入 {wrote} 字节）：清单收录、aspect 与像素一致、再落=跳过、读回是 JPEG"
            )
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `pdf_wasm_assets_reachable` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_pdf_wasm_assets_reachable(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let reader = ui.get("reader").cloned().unwrap_or(serde_json::Value::Null);
    let wasm = reader.get("pdfWasm").cloned().unwrap_or(serde_json::Value::Null);
    let files = wasm
        .get("files")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut bad: Vec<String> = Vec::new();
    let mut txt: Vec<String> = Vec::new();
    if files.is_empty() {
        bad.push(
            wasm.get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("探针未回填")
                .to_string(),
        );
    }
    for f in &files {
        let name = f.get("file").and_then(|v| v.as_str()).unwrap_or("?");
        let ok = f.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        let status = f.get("status").and_then(|v| v.as_u64()).unwrap_or(0);
        let bytes = f.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0);
        let ct = f.get("contentType").and_then(|v| v.as_str()).unwrap_or("");
        txt.push(format!("{name}={status}/{bytes}B"));
        if !ok {
            bad.push(format!(
                "{name} 取不到（HTTP {status}）—— pdf.js 会把整页画成空白，且只在控制台留一条 warning"
            ));
        } else if bytes < 10_000 {
            bad.push(format!("{name} 只有 {bytes} 字节 —— 不像是解码器（多半是 404 页面）"));
        } else if !ct.contains("javascript") && !ct.contains("ecmascript") {
            bad.push(format!("{name} 的 MIME 不是 JS（{ct}）—— worker 里的动态 import 会失败"));
        }
    }
    let url = wasm.get("url").and_then(|v| v.as_str()).unwrap_or("");
    entries.push(vault_io::SelftestEntry {
        name: "pdf_wasm_assets_reachable".into(),
        passed: !files.is_empty() && bad.is_empty(),
        detail: format!(
            "解码资产 {url}：{}（须 HTTP 200 + JS MIME + ≥10KB）{}",
            if txt.is_empty() { "探针未回填".to_string() } else { txt.join("、") },
            if bad.is_empty() { String::new() } else { format!("；✗ {}", bad.join("；")) }
        ),
    });
}

/// 2026-10-22：`reader_panel_outside_scroller` 判据已删除（卡片改成浮层后，没有「常驻卡片位」可判）。
/// 替代它的守门判据是 G3 ⑥ 的 `reader_float_card_is_fixed`（调用点在 `run_study_selftest` 里）。

/// 2026-11-18 · G3：`trace_survives_reload`（关掉再打开，痕迹和「圈↔卡」绑定都还在）
///
/// 守的是「永久保留」这四个字里**最核心的那一半**：不是"刚画完看得见"，而是
/// **换一个 Reader 重新打开这本书，痕迹还在、点一下还能开出同一张卡**。
///
/// ⚠ 与 `trace_visible_by_default` 的分工：那条守"这一屏上看得见、点得到"，
///   这条守"换一次实例之后仍然如此" —— 缓存、懒加载、写盘时序三处都能让前一条绿、
///   后一条红（`AnnotStore.load` 缓存优先，痕迹由外部链路直接写盘，不丢缓存就读到旧副本）。
fn selftest_trace_survives_reload(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let flag = |k: &str| l.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let num = |k: &str| l.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let s = |k: &str| l.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut bad: Vec<String> = Vec::new();
    if !flag("traceSeedOk") {
        bad.push(format!(
            "前置锚点：痕迹场景没造好（只写进 {} 条，须 ≥ 2）—— {}",
            num("traceSeedCount"),
            s("traceSeedDiag")
        ));
    }
    if !flag("reloadEcho") {
        bad.push("★ 换一个 Reader 重新打开后，痕迹没回显（lassoCount<1）".into());
    }
    if num("reloadDiskCount") < 1 {
        bad.push(format!(
            "★ 重新打开后侧车里没有痕迹（{} 条）—— 痕迹没有真的固定下来",
            num("reloadDiskCount")
        ));
    }
    if num("reloadPixels") <= 0 {
        bad.push(format!(
            "★ 重新打开后画布上一个痕迹像素都没有（数到 {}，-1=读不到像素）—— 数据在、屏幕空白，正是用户说的「圈完就没了」",
            num("reloadPixels")
        ));
    }
    if s("reloadCardCode").trim().is_empty() {
        bad.push(
            "★ 重新打开后那条痕迹的 `cardCode` 为空 —— 痕迹还在，但已不再指向那张卡（圈↔卡的绑定断了）"
                .into(),
        );
    }
    if !flag("reloadOpened") {
        bad.push("★ 重新打开后点那条痕迹**没有**开出卡（点不动 / 开的不是它绑的卡）".into());
    }
    if flag("reloadMenuLeaked") {
        bad.push("重新打开后点痕迹**又弹出了旧区域菜单**（`RegionMenu` 应已整条删除）".into());
    }
    if !s("reloadError").is_empty() {
        bad.push(format!("重新打开探针报错：{}", s("reloadError")));
    }
    entries.push(vault_io::SelftestEntry {
        name: "trace_survives_reload".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "重新打开：屏幕上痕迹 {} 个（像素 {}）、侧车 {} 条、cardCode={}、点一下开出卡={}",
                num("reloadCount"),
                num("reloadPixels"),
                num("reloadDiskCount"),
                s("reloadCardCode"),
                flag("reloadOpened")
            )
        } else {
            bad.join("；")
        },
    });
}

/// 2026-11-18 · G3：`trace_right_click_deletes_marker`（右键痕迹 ⇒ 只一项「删除圈选」⇒ 圈没了卡还在）
///
/// 守三件事，缺一条「删圈」就可能删错东西：
///   ① 右键真的弹出菜单，且**菜单里只有一项**「删除圈选」
///      （点一下是开卡，唯一的破坏性操作必须走右键，不能跟开卡挤在一个菜单里）；
///   ② 菜单**不得**挂进 `.study-doc` 子树 —— 那会污染容器的文本索引与页盒测量，
///      画面上完全看不出来，只有量一下才知道；
///   ③ ★ 删圈**不许**碰记忆库：圈从屏幕上消失、侧车里那条没了，但卡片 .md 必须还在。
///      这条是唯一断言面 —— 删圈把用户的知识卡一起删掉，是这一类功能最不可接受的失败。
fn selftest_trace_right_click_deletes_marker(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let flag = |k: &str| l.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let num = |k: &str| l.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let s = |k: &str| l.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let items: Vec<String> = l
        .get("rightMenuItems")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str()).map(|x| x.to_string()).collect())
        .unwrap_or_default();
    let mut bad: Vec<String> = Vec::new();
    if !flag("traceSeedOk") || s("traceCardCode").trim().is_empty() {
        bad.push("前置锚点：痕迹场景/真卡没造好 ⇒ 无法验证「删圈不删卡」".into());
    }
    if !flag("rightMenuOpen") {
        bad.push("右键痕迹**没有**弹出菜单（`regionContextHandler` 没接上 / 命中判定失效）".into());
    }
    let want = vec!["删除圈选".to_string()];
    if items != want {
        bad.push(format!(
            "右键菜单项={items:?}（须**只有** {want:?}）—— 开卡不该挤进右键菜单"
        ));
    }
    let (dx, dy) = (num("rightMenuDx"), num("rightMenuDy"));
    if !flag("rightMenuMeasurable") {
        // 量不到尺寸（`display:none` / 已被移出文档）时 `getBoundingClientRect` 全 0，
        // 减出来必然是"天文数字偏移" —— 那不是"跑飞"，得分开报，不然查错方向。
        bad.push(format!(
            "菜单量不到尺寸（rect 全 0，可能被隐藏/移出文档）—— 不是跑飞；click={} menu={}",
            s("rightClickAt"),
            s("rightMenuRect")
        ));
    } else if !flag("rightMenuPlacedAtClick") {
        // ★ 断的是 `ContextMenu` 真正的契约：菜单出现的位置 = clamp(点击点, 视口边距)。
        // 自检期阅读页装在测量用的隐藏格子里，点击点的 client 坐标会是负数
        // （实测 -19539,-509）⇒ 菜单必然被夹到视口边缘。拿"菜单 - 点击点"断"跑飞"
        // 断的是一个用户在屏幕上做不到的点击，是**错的断言**。
        bad.push(format!(
            "菜单没落在 clamp(点击点) 上：click={} 视口内={} 期望={} 实际={}（EDGE=8）",
            s("rightClickAt"),
            flag("rightClickInView"),
            s("rightMenuExpected"),
            s("rightMenuRect")
        ));
    } else if flag("rightClickInView") && (dx < -24 || dx > 24 || dy < -24 || dy > 24) {
        // 点击点确实在视口里时，才额外要求"贴着点击点"（±24 = 贴边翻转的余量）。
        bad.push(format!(
            "菜单相对点击点偏移 ({dx},{dy}) —— 跑飞了（须贴着点击点，允许 ±24 的翻转余量）；\
             click={} page={} menu={}",
            s("rightClickAt"),
            s("rightPageRect"),
            s("rightMenuRect")
        ));
    }
    if flag("rightMenuInDoc") {
        bad.push(
            "★ 菜单挂进了 `.study-doc` 子树 —— 会污染容器文本索引/页盒测量（画面上看不出来）"
                .into(),
        );
    }
    if !flag("rightMenuHasItem") {
        bad.push("菜单里找不到可点的项（`ContextMenu` 的 button 没渲染？）".into());
    }
    if !flag("deletedFromScreen") {
        bad.push(format!(
            "点了「删除圈选」后该页痕迹数不对（{}）—— 屏幕上那条没被删掉",
            num("deletedFromScreen") as i64
        ));
    }
    if !flag("deletedOnDisk") {
        bad.push("★ 侧车里那条痕迹还在 —— 屏幕上删了、盘上没删，重开就会「复活」".into());
    }
    if !flag("deletedCardStillThere") {
        bad.push(format!(
            "★ 删圈后卡的 .md 不见了（code={}、探针 err={}）—— 删圈把用户的知识卡一起删了",
            s("traceCardCode"),
            s("deletedCardError")
        ));
    }
    entries.push(vault_io::SelftestEntry {
        name: "trace_right_click_deletes_marker".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "右键 ⇒ 菜单 {items:?} 在点击点 +({dx},{dy})px、不在文档子树内；删后屏幕与侧车都没了，卡 code={} 仍在盘上",
                s("traceCardCode")
            )
        } else {
            bad.join("；")
        },
    });
}

/// 2026-11-18 · G3：`trace_missing_or_nocode_hints`（卡丢了 / 没卡号 ⇒ 说清怎么补救，不静默）
///
/// 书里禁掉"自己画圈出卡"之后，用户唯一的补救手段是**再圈一次**（Alt+1）。
/// 所以这两条坏情况必须说人话，而不是：
///   · 卡已不在记忆库（`CARD_FILE_NOT_FOUND`）⇒ 提示"按 Alt+1 重新圈这块内容"
///     —— 老文案是「重新圈选」按钮，那个按钮随书内画圈一起删了，留着就是**假按钮**；
///   · 痕迹没有关联卡片（当时没出卡 / 卡被移出）⇒ 提示"没有关联卡片"，不能静默什么都不做。
/// 两条都**不许**新增卡片（用户点一下是为了看内容，不是为了多一张空卡）。
fn selftest_trace_missing_or_nocode_hints(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let flag = |k: &str| l.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let s = |k: &str| l.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    // ★ 2026-12-07 · i18n：**期望文案由前端按当前界面语言回填**（`nocodeExpected` /
    //   `missingExpected`），不再在 Rust 里写死中文子串。
    //
    //   为什么必须这样：这两条断言原来写的是 `hint.contains("没有关联卡片")` /
    //   `msg.contains("按 Alt+1")`。界面做成 8 语种之后，英文界面下那两句分别是
    //   `This mark has no card linked …` / `This card is no longer in the vault — press Alt+1 …`
    //   ⇒ 子串**恒不命中** ⇒ 自检假红（而且红的是"文案其实完全正确"），
    //   用户在非中文界面上跑学习区自检就过不去。
    //
    //   ⚠ 也**不能**就此删掉这条检查：它守的是"用户点了痕迹要有明确说明"，
    //   删了等于把「点了没反应」这个真缺陷放走（前端 `includes` 那层只证明
    //   "面板文本里出现了那句话"，Rust 这层是独立的第二道）。所以改成
    //   **拿前端回填的期望串去比**：判据语义不变（面板必须出现那句说明），
    //   但期望值来自字典，语言无关。
    let se = |k: &str| {
        l.get(k)
            .and_then(|v| v.as_str())
            .filter(|x| !x.is_empty())
            .map(|x| x.to_string())
    };
    let mut bad: Vec<String> = Vec::new();
    if !flag("traceSeedOk") {
        bad.push(format!(
            "前置锚点：痕迹场景没造好（{} 条）—— {}",
            s("traceSeedCount"),
            s("traceSeedDiag")
        ));
    }
    // 缺卡号（`cardCode == null`）那条是**必须**有的：它不是"可选分支"，
    // 而是"当年出卡前被取消"这种真实数据形态。缺它说明取景器没找到足够多的段落。
    let hint = s("nocodePanelMsg");
    if !flag("nocodeHint") {
        bad.push(format!(
            "点一条**没有关联卡片**的痕迹 ⇒ 没有出现说明文案（面板={hint:?}）—— 用户点了没反应"
        ));
    } else if let Some(want) = se("nocodeExpected") {
        if !hint.contains(&want) {
            bad.push(format!(
                "无卡号痕迹的文案不够明确（面板={hint:?}，须含当前语言的说明句 {want:?}）"
            ));
        }
    }
    // 卡丢失那条：`t2` 存在才有；不存在时（本页只有两段可圈文字）跳过 —— 但 detail 里
    // 会如实写出「缺卡那条未测」，不许假装测过。
    let has_missing_case = s("traceSeedDiag").is_empty();
    if has_missing_case {
        let msg = s("missingPanelMsg");
        if !flag("missingHintAlt1") {
            bad.push(format!(
                "点一条**卡已不在记忆库**的痕迹 ⇒ 没有出现补救提示（面板={msg:?}）—— 用户以为圈坏了"
            ));
        } else if let Some(want) = se("missingExpected") {
            if !msg.contains(&want) {
                bad.push(format!(
                    "缺卡痕迹的文案没指向唯一补救手段（面板={msg:?}，须含当前语言的说明句 {want:?}）"
                ));
            }
        }
        if !flag("missingNoNewCard") {
            bad.push("缺卡痕迹点一下**新增了卡片**（必须不新增）—— 空卡比没反应更糟".into());
        }
    }
    entries.push(vault_io::SelftestEntry {
        name: "trace_missing_or_nocode_hints".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            if has_missing_case {
                format!(
                    "无卡号痕迹提示={:?}；缺卡痕迹提示={:?}；两者都不新增卡",
                    s("nocodePanelMsg"),
                    s("missingPanelMsg")
                )
            } else {
                format!(
                    "无卡号痕迹提示={:?}；缺卡那条**未测**（{}）",
                    s("nocodePanelMsg"),
                    s("traceSeedDiag")
                )
            }
        } else {
            bad.join("；")
        },
    });
}

/// 2026-11-18 · G3：`trace_click_opens_card`（点一下痕迹 ⇒ 直接开卡，且不留旧菜单）
///
/// 这是 A 步之后阅读页上**唯一**的出卡入口：点一条痕迹 ⇒ `Reader.openCardByCode`
/// ⇒ 浮层里出现**那条痕迹绑的那张卡**。以前要点「打开」菜单项，菜单已随书内画圈删掉。
///
/// 守四件事：
///   ① 点一下真的开出卡，而且**是它绑的那张**（`data-unit-id == cardCode` 且标题非空）——
///      只断"浮层里有卡"是不够的：旁边另一条痕迹的卡也能满足，等于没测；
///   ② 点一下**不许多落一份圈**（`lassoCount` 不变）—— 点开卡不该改数据；
///   ③ 点一下**不许弹旧区域菜单**（`RegionMenu` 已整条删除，弹出来就是没删干净）；
///   ④ 同一条再点一次：卡片数**不增**（幂等，走 0 IPC 快路径）。
fn selftest_trace_click_opens_card(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let flag = |k: &str| l.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let num = |k: &str| l.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let s = |k: &str| l.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut bad: Vec<String> = Vec::new();
    if !flag("traceEcho") {
        bad.push(format!(
            "前置锚点：痕迹没回显到屏幕上（圈数 {}）—— 后面几条都会跟着假绿",
            num("traceEchoCount")
        ));
    }
    if s("traceCardCode").trim().is_empty() {
        bad.push("前置锚点：预置痕迹没有拿到真卡 code —— 无法验证「点开的是它绑的卡」".into());
    }
    if !flag("clickOpened") {
        bad.push(
            "★ 点一条有卡的痕迹**没有**开出卡（浮层里没出现 data-unit-id==该卡 code 的条目）"
                .into(),
        );
    }
    if !flag("clickCardIsOurCard") {
        bad.push("★ 开出来的卡不是这条痕迹绑的那张（或标题为空）".into());
    }
    let (before, after) = (num("clickTapLassosBefore"), num("clickTapLassosAfter"));
    if before != after || before < 0 {
        bad.push(format!(
            "点一下痕迹后落盘圈数 {before}→{after}（须不变 —— 点开卡又落了一份圈）"
        ));
    }
    if flag("clickMenuLeaked") {
        bad.push("★ 点痕迹**又弹出了旧区域菜单**（`RegionMenu` 应已整条删除）".into());
    }
    let (cb, ca, ag) = (
        num("clickCardsBefore"),
        num("clickCardsAfter"),
        num("clickAgainCards"),
    );
    if ca != cb + 1 {
        bad.push(format!("点一条有卡的痕迹后卡片数 {cb}→{ca}（须 +1）"));
    }
    if ag != ca {
        bad.push(format!("同一条痕迹再点后卡片数 {ca}→{ag}（须不增）"));
    }
    // ── ⑥b ★ 2026-11-19（master 报的真 bug）：关掉卡之后**再点同一条**必须还能打开 ──
    //
    // 症状（master 原话）：「点击打开后关闭就不能再次点击打开了，要先点一下其他痕迹
    // 才能再次点击打开」。根因是 `Reader.float` 那个记牌在浮层关闭时没人擦 ——
    // 浮层关闭发生在 `floating-card.ts` 内部，外面收不到通知 ⇒ 记牌一直指着那张
    // 已经被 `layer.remove()` 摘掉的旧浮层；再点同一条时快路径在**脱离文档的旧子树**
    // 里仍然查得到 `[data-unit-id]` ⇒ "以为卡还开着" ⇒ 直接 return，屏幕什么都不发生。
    //
    // ⚠ 这条判据容易写成恒真：只断"关掉后再点，浮层里有卡"会被上一张没关掉的卡蒙混
    //   过去。所以先断 `reopenFloatGoneAfterClose`（确实关干净了），再断重新打开。
    if !flag("reopenHasCloseBtn") {
        bad.push("前置锚点：浮层的关闭键不见了（无法模拟「关掉卡」这一步）".into());
    }
    if !flag("reopenFloatGoneAfterClose") {
        bad.push("前置锚点：点了关闭键，浮层还在（关检测不成立，后面的 reopen 无意义）".into());
    }
    if !flag("reopenOpened") {
        bad.push(
            "★ **关掉卡之后再点同一条痕迹，卡没有重新打开** —— 这就是 master 报的「要先点一下其他痕迹才能再点开」（`Reader.float` 记牌没被擦掉）"
                .into(),
        );
    }
    if s("reopenPanelStateAfterClose") == "card" {
        bad.push(
            "★ 卡已经关掉了，`panelState` 仍报 'card'（同一个记牌没擦的症状，自检读它会得到过期状态）"
                .into(),
        );
    }
    if !s("error").is_empty() {
        bad.push(format!("痕迹探针报错：{}", s("error")));
    }
    entries.push(vault_io::SelftestEntry {
        name: "trace_click_opens_card".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "点痕迹 ⇒ 浮层开出绑定的那张卡（code={}、标题「{}」）、卡片数 {cb}→{ca}→{ag}（+1 后不增）、落盘圈数 {before}→{after} 不变、无旧菜单；关掉后再点同一条仍能打开（卡片数 {}）",
                s("traceCardCode"),
                s("clickCardTitle"),
                num("reopenCards")
            )
        } else {
            bad.join("；")
        },
    });
}


/// 2026-11-18 · B 步：`global_lasso_lands_trace`（全局圈选落在书上时自动落一条痕迹）
///
/// 这是 B 步唯一的**新增能力**判据：用户按 Alt+1 圈住书里的一段话 ⇒ 出卡的同时，
/// 书页上多出一圈**形状和剪的一模一样**的痕迹，并且绑着那张卡。
///
/// 守四件事：
///   ① 该落的时候真的落了：屏幕上多了线（数像素）、侧车里多了那条、`cardCode` 绑上了；
///   ② 形状不许走样：落下来的多边形与剪的轮廓**逐个顶点**比对（量化到 0.001）；
///   ③ 落下来的那条是"能用"的：点它照样开出那张卡、Ctrl+Z 撤得掉（同一条撤销栈）；
///   ④ 三种"拿不准"必须**不落**（宁缺勿歪）：圈选中滚过屏幕 / 判读没出卡 /
///      圈的区域没主要落在这一页里。
///
/// ── 为什么必须有它 ──────────────────────────────────────────────────
/// 失效形态全部静默：线画歪了、绑错了卡、或者干脆没落 —— 界面都不会报错。
/// 而"歪线"比"没线"更糟：用户会以为圈的是别的地方。
fn selftest_global_lasso_lands_trace(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let flag = |k: &str| l.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let num = |k: &str| l.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let f = |k: &str| l.get(k).and_then(|v| v.as_f64()).unwrap_or(-1.0);
    let s = |k: &str| l.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut bad: Vec<String> = Vec::new();

    if !s("globalTraceError").is_empty() {
        bad.push(format!("全局圈选落痕迹探针报错：{}", s("globalTraceError")));
    }
    // ① 该落的时候落了
    if !flag("globalLanded") {
        bad.push(format!(
            "★ 圈在书上却没有落下痕迹（侧车圈数 {}、屏幕上点不到）",
            num("globalLandCount")
        ));
    }
    if !s("globalLandCode").trim().is_empty() && s("globalLandCode") != s("traceCardCode") {
        bad.push(format!(
            "★ 落下的痕迹绑错了卡：{}（应为 {}）",
            s("globalLandCode"),
            s("traceCardCode")
        ));
    }
    if num("globalLandPixels") <= 0 {
        bad.push(format!(
            "★ 痕迹落盘了但屏幕上没画出来（像素 {}，-1 表示读不到画布）",
            num("globalLandPixels")
        ));
    }
    // ② 形状不许走样（量化到 0.001 ⇒ 容差 0.002 已经很宽）
    let diff = f("globalShapeDiff");
    if diff < 0.0 {
        bad.push("拿不到落下来那条痕迹的多边形（无法比对形状）".into());
    } else if diff > 0.002 {
        bad.push(format!(
            "★ 落下来的痕迹形状和圈的不一样：最大顶点偏差 {diff:.4}（须 ≤ 0.002）"
        ));
    }
    // ③ 落下来的那条必须"能用"
    if !flag("globalOpenOk") {
        bad.push("★ 自动落下的痕迹点一下开不出卡（落了个死痕迹）".into());
    }
    if !flag("globalUndoOk") {
        bad.push("★ 自动落下的痕迹 Ctrl+Z 撤不掉（没进同一条撤销栈）".into());
    }
    // ④ 三种"拿不准"必须不落
    if flag("globalScrolledLanded") {
        bad.push("★ 圈选中屏幕滚动过，却照样落了痕迹（线会歪，宁缺勿歪）".into());
    }
    if flag("globalNoCardLanded") {
        bad.push("★ 判读没出卡（没编号），却落了一条空痕迹（点了没反应）".into());
    }
    if flag("globalOutsideLanded") {
        bad.push("★ 圈的区域没主要落在这一页里（覆盖率不足），却照样落了痕迹".into());
    }
    // ⑤ 2026-11-18 第二轮（master 拍板「方案二」）：判定搬回松手那一瞬之后新增的三道否决
    if flag("globalNotForegroundLanded") {
        bad.push(
            "★ 主程序说「松手那一刻书窗不在前台」，却照样落了痕迹（该照常出卡、不留线）".into(),
        );
    }
    if flag("globalMinorityLanded") {
        bad.push(
            "★ 圈内取样点多数不指向书窗（说明圈在别人窗口上），却照样落了痕迹 —— 会留歪线"
                .into(),
        );
    }
    if flag("globalUnknownLanded") {
        bad.push(
            "★ 圈内有一个取样点问不出结果（宁缺勿歪），却照样落了痕迹".into(),
        );
    }

    entries.push(vault_io::SelftestEntry {
        name: "global_lasso_lands_trace".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "圈到书上 ⇒ 落一条痕迹（code={}，侧车 {} 条、像素 {}、形状偏差 {:.4}）⇒ 点它开得出卡、Ctrl+Z 撤得掉；滚过/没卡号/圈在书外/不在前台/多数点不是书窗/有点取不到 六种拿不准都没落",
                s("globalLandCode"),
                num("globalLandCount"),
                num("globalLandPixels"),
                diff
            )
        } else {
            bad.join("；")
        },
    });
}

/// 2026-11-18 · B 步：`trace_link_veto_reasons_are_silent`（不落痕迹时**不许弹提示**）
///
/// master 拍板的纪律是：拿不准就"照常出卡、但不留线"，而且**不弹提示**
/// （只写后台日志）。理由：用户只是圈了一下，不该被教育"这次没落线"。
///
/// 这条用一个可直接观察的事实来守：跑完那四种"不落"的情形之后，
/// 阅读页的提示条必须是**空的**。失效形态是弹一句"没能记录痕迹"，
/// 用户会以为功能坏了 —— 而实际上它按设计就是没落。
fn selftest_trace_veto_is_silent(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let s = |k: &str| l.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let msg = s("globalVetoNotice");
    let mut bad: Vec<String> = Vec::new();
    if !s("globalTraceError").is_empty() {
        bad.push(format!("探针没跑完：{}", s("globalTraceError")));
    }
    if !msg.trim().is_empty() {
        bad.push(format!(
            "★ 不该落痕迹的时候弹了提示「{}」—— 按纪律应静默（只写日志）",
            msg.trim()
        ));
    }
    entries.push(vault_io::SelftestEntry {
        name: "trace_veto_is_silent".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            "滚过 / 没卡号 / 圈在书外 三种情形都静默（提示条为空）".into()
        } else {
            bad.join("；")
        },
    });
}

/// 2026-11-18 · B 步第二轮：`trace_verdict_rules`（落不落的五条规则，逐条钉住）
///
/// 这是**真机事故的回归判据**（2026-11-18 20:22：master 圈完书上什么都没有）。
///
/// ── 失效形态 ────────────────────────────────────────────────────────
/// 判定「这块像素上显示的是不是这本书」被放在**界面收到通知之后**才做
/// （`isFocused()` / `document.hasFocus()`），而判读浮窗在松手后 25 毫秒就
/// `set_focus()` 抢走焦点 ⇒ 每一次正常圈选都被判「不是当前活动窗口」而静默丢掉。
/// 最坏的地方是它**每次都静默**：界面上一点痕迹都没有，日志里也一个字不留。
///
/// ── 这条判据守什么 ──────────────────────────────────────────────────
/// 判定规则本身（master 拍板的五条）：探针把六种输入喂给生产同一条判定函数
/// （`trace-link.ts` 里导出给自检用的 `checkVerdict`），逐个比对"该放行还是该否决"：
///   ① 全对（在前台、5 点全中）           ⇒ 放行
///   ② 不在前台                          ⇒ 否决
///   ③ 圈内只有 2/5 点指向我们            ⇒ 否决（不过半）
///   ④ 有一个取样点问不出结果             ⇒ 否决（宁缺勿歪）
///   ⑤ 取样点不足 3 个（圈太小）          ⇒ 否决
///   ⑥ 主程序没送判定（老版本后端/漏发）  ⇒ 否决
///
/// 失效形态是"规则被改松了"或"哪条被绕过" —— 那会让歪线重新回到用户书上。
/// 焦点无关性由 `globalFocusAtSend` 这一行现场证据留档（写进档案日志），
/// 真正的行为回归由 `global_lasso_lands_trace` 那条端到端判据守。
fn selftest_trace_verdict_rules(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let s = |k: &str| l.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let num = |k: &str| l.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let mut bad: Vec<String> = Vec::new();

    if !s("globalTraceError").is_empty() {
        bad.push(format!("探针没跑完：{}", s("globalTraceError")));
    }
    if !s("verdictRulesError").is_empty() {
        bad.push(format!("规则表没跑完：{}", s("verdictRulesError")));
    }
    // 六种输入的"该不该放行"，探针逐条比对后把不符的写成一句话塞进这个数组
    let cases = num("verdictRuleCases");
    if cases != 6 {
        bad.push(format!("规则表只跑了 {cases} 条（须 6 条）"));
    }
    let fails = s("verdictRuleFails");
    if !fails.trim().is_empty() {
        bad.push(format!("★ 判定规则与 master 拍板的不一致：{}", fails.trim()));
    }
    entries.push(vault_io::SelftestEntry {
        name: "trace_verdict_rules".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "六种输入逐条比对通过：全对放行；不在前台 / 圈内不过半 / 有点取不到 / 取样不足 / 没送判定 五种一律否决（发事件时这一页有焦点={}）",
                l.get("globalFocusAtSend")
                    .and_then(|v| v.as_bool())
                    .map(|b| if b { "是" } else { "否" })
                    .unwrap_or("未知")
            )
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `sidebar_collapses_when_narrow` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_sidebar_collapses_when_narrow(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let sb = ui
        .get("sidebar")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let flag = |k: &str| sb.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let num = |k: &str| sb.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let s = |k: &str| sb.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    // 前置锚点是否成立（三条都先看它）
    let anchor_ok = flag("found")
        && flag("toggleFound")
        && num("widthWide") == 240
        && !flag("autoWideNarrow")
        && !flag("collapsedAtStart");
    let anchor_why = format!(
        "前置锚点：宽屏侧栏宽 {}（须 240）、autoWideNarrow={}、collapsedAtStart={}、found={}、toggleFound={}；探针 err={}",
        num("widthWide"),
        flag("autoWideNarrow"),
        flag("collapsedAtStart"),
        flag("found"),
        flag("toggleFound"),
        s("error")
    );

    // ① 窄屏 ⇒ 收起（宽度变小）
    {
        let mut bad: Vec<String> = Vec::new();
        if !anchor_ok {
            bad.push(anchor_why.clone());
        } else {
            if !flag("narrowAutoCollapsed") {
                bad.push(format!(
                    "窄屏（innerWidth=1000）后侧栏**没有**收起 —— 宽度仍 {}（自动分支没接上？）",
                    num("widthNarrow")
                ));
            }
            if num("widthNarrow") >= 240 {
                bad.push(format!(
                    "窄屏下宽度 {} 没有变小（须 < 240，期望 56 窄条）",
                    num("widthNarrow")
                ));
            }
        }
        entries.push(vault_io::SelftestEntry {
            name: "sidebar_collapses_when_narrow".into(),
            passed: bad.is_empty(),
            detail: if bad.is_empty() {
                format!(
                    "窄屏 1000 ⇒ 侧栏 {}px → {}px（收起），宽屏基线 {}px",
                    num("widthWide"),
                    num("widthNarrow"),
                    num("widthWide")
                )
            } else {
                bad.join("；")
            },
        });
    }

    // ② 宽屏不折叠（桌面不受影响）
    {
        let mut bad: Vec<String> = Vec::new();
        if !anchor_ok {
            bad.push(anchor_why.clone());
        } else {
            // 与阅读页那条断点**不是同一个量**：这里断的是"主壳窗口 1200 不该触发折叠"
            if flag("autoWideNarrow") {
                bad.push("宽屏（默认 1200）被判定为窄屏 ⇒ 桌面侧栏也会收（条件写反？）".into());
            }
            if num("widthRestored") != 240 {
                bad.push(format!(
                    "探针跑完还原后宽度 {}（须回到 240）—— 探针自己留了痕",
                    num("widthRestored")
                ));
            }
        }
        entries.push(vault_io::SelftestEntry {
            name: "sidebar_wide_stays_expanded".into(),
            passed: bad.is_empty(),
            detail: if bad.is_empty() {
                format!(
                    "宽屏 {}px ⇒ 侧栏保持 {}px，未折叠；探针跑完已还原",
                    num("wideInnerWidth"),
                    num("widthWide")
                )
            } else {
                bad.join("；")
            },
        });
    }

    // ③ 折叠后导航仍可用（+ `aria-current` 不被破坏）
    {
        let mut bad: Vec<String> = Vec::new();
        if !anchor_ok {
            bad.push(anchor_why.clone());
        } else if !flag("narrowAutoCollapsed") {
            // 前置：先证明它**真的收起来了**，否则"能点开"也是恒真
            bad.push("前置锚点：侧栏没先收起 ⇒ 无法验证「收起后还能打开」".into());
        } else {
            if !flag("toggleVisibleNarrow") {
                bad.push("收起后折叠按钮不可见 ⇒ 用户没有可点的东西（平板无键盘！）".into());
            }
            if s("ariaExpandedNarrow") != "false" {
                bad.push(format!(
                    "收起后按钮 aria-expanded={:?}（须 \"false\"）—— 读屏用户不知道当前状态",
                    s("ariaExpandedNarrow")
                ));
            }
            if !flag("clickExpands") {
                bad.push("点了折叠按钮**没有**展开 ⇒ 收起了却打不开".into());
            }
            if num("widthAfterClick") != 240 {
                bad.push(format!(
                    "点按钮后宽度 {}（须 240）",
                    num("widthAfterClick")
                ));
            }
            if !flag("manualOverrideKeptExpanded") {
                bad.push(
                    "手动切过之后，resize 又把状态改回去了 ⇒ 「手动覆盖自动」失效（转屏就失控）"
                        .into(),
                );
            }
            // ③-B 2026-10-22（master 清单第 4 条）：收起态**装得下**。
            //
            // 为什么单独一条：上一版折叠按钮留在品牌行里（logo 36 + gap 12 + 按钮 24
            // = 72px 挤进 56px 窄条），而上面所有断言都能通过 —— 收起了、宽度 56、
            // 按钮可见、能点开。"变窄"与"装得下"是两件事，不能只量前者。
            // ⚠ 探针缺失（老前端 + 新后端）时 flag 为 false（缺省），会在这里打红 ——
            //   这是刻意的：判据要能证明自己量过，不能因为取不到就默认通过。
            if !flag("collapsedNoOverflow") {
                bad.push(format!(
                    "收起态有子元素横向溢出窄条：{} 超出 {}px（可用宽 {}px）—— 窄条装不下，会挤出去",
                    s("collapsedOverflowChild"),
                    num("collapsedOverflowPx"),
                    num("collapsedAvailWidth")
                ));
            }
        }
        // `aria-current`：收起/展开都不该破坏导航语义
        if anchor_ok && num("ariaCurrentCount") != 1 {
            bad.push(format!(
                "侧栏里 aria-current=\"page\" 的项有 {} 个（须恰好 1）—— 导航语义被破坏",
                num("ariaCurrentCount")
            ));
        }
        entries.push(vault_io::SelftestEntry {
            name: "sidebar_nav_usable_after_collapse".into(),
            passed: bad.is_empty(),
            detail: if bad.is_empty() {
                format!(
                    "收起态：按钮可见、点它回到 {}px、手动优先生效；aria-current 仍在（href={}）",
                    num("widthAfterClick"),
                    s("ariaCurrentHref")
                )
            } else {
                bad.join("；")
            },
        });
    }
}

/// B6（2026-10-11）：自检判据段 `study_formula_latex_setting` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
///
/// ★ 2026-11-16：`study_formula_latex` 已被 master 拍板作为**零读取者的假开关**
/// 整项删除（白名单、默认值、闭集校验、这条断言一起删）。函数体保留为注释留证：
/// 将来真要「导入即预转」时，请连控件、读取点、闭集校验、这条自检一起加回，
/// 不要只把字段名塞回白名单 —— 那正是本次清理掉的东西。
/*
fn selftest_study_formula_latex_setting(_ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let has_key = crate::settings::SETTINGS_WHITELIST.contains(&"study_formula_latex");
    ...
}
*/

/// B6（2026-10-11）：自检判据段 `study_import_partial_failure_is_honest` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_study_import_partial_failure_is_honest(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let si = ui.get("studyImport").cloned().unwrap_or(serde_json::Value::Null);
    let (passed, detail) = study_import_partial_failure_is_honest(&si);
    entries.push(vault_io::SelftestEntry {
        name: "study_import_partial_failure_is_honest".into(),
        passed,
        detail,
    });
}

/// 2026-11-18 · G3：`tap_trace_keeps_lassos`（点一下痕迹，不许多落一份圈）
///
/// 以前这条叫 `tap_existing_circle_keeps_lassos`，走的是"点一下弹菜单"；
/// 菜单已随书内画圈删掉，现在点一下 = **直接开卡**，但"点一下不能改数据"这件事没变：
/// 点击只读、只开卡，`lassos` 一条都不许增 —— 一旦增了，重开文档就会看到两条重叠的圈，
/// 用户会以为"圈越点越多"。
fn selftest_tap_trace_keeps_lassos(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let num = |k: &str| l.get(k).and_then(|v| v.as_i64()).unwrap_or(-1);
    let flag = |k: &str| l.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let mut bad: Vec<String> = Vec::new();
    if !flag("traceEcho") {
        bad.push(format!(
            "前置锚点：痕迹没回显到屏幕上（圈数 {}）—— 无法判「点一下圈数不变」",
            num("traceEchoCount")
        ));
    }
    let before = num("clickTapLassosBefore");
    if before < 1 {
        bad.push(format!("前置锚点：点击前落盘圈数 {before}（须 >= 1，场景没造好）"));
    }
    let after = num("clickTapLassosAfter");
    if before != after {
        bad.push(format!(
            "点一下痕迹后落盘圈数 {before} → {after}（须不变 —— 点开卡又落了一份圈）"
        ));
    }
    // 再点一次同样不该增（幂等）。
    let again = num("clickAgainLassos");
    if again >= 0 && again != after {
        bad.push(format!("同一条痕迹再点后落盘圈数 {after} → {again}（须不变）"));
    }
    entries.push(vault_io::SelftestEntry {
        name: "tap_trace_keeps_lassos".into(),
        passed: bad.is_empty(),
        detail: if bad.is_empty() {
            format!("点痕迹 ⇒ 落盘圈数不变：{before} → {after}（再点一次 {again}）")
        } else {
            bad.join("；")
        },
    });
}

/// 2026-11-18 · G3：`trace_visible_by_default`（痕迹"看得见 / 看不见 / 又回来"）
///
/// ── 它守的是**用户真实那条路**，也正是 2026-11-14 起 66 条全绿却挡不住 bug 的洞 ──
/// 那次修复前，所有既有判据（圈数 / 落盘 / 卡码回填）都是绿的，唯一错的是
/// **屏幕上没有那条线**：用户画完圈松手当刻 `redraw()` 看不到 `showRegions`
/// 就把预览擦掉（实测 1200 → 0）；而且"显示圈选"默认关、不持久化
/// ⇒ 每次打开文档都是"圈看不见、点也没反应"。
///
/// 所以这条判据**直接数 canvas 像素**（数据全对、只有屏幕是白的那种 bug 只有像素能抓），
/// 并且走用户真实那条路：查看态 + document 级 click（不是合成 pointerdown 打画布 ——
/// 那条路绕过了 `showRegions`，正是当年 66 条全绿的原因）。
///
/// 与 `trace_survives_reload` 的分工：这条守"这一屏"，那条守"换一次实例之后"
/// （缓存 / 懒加载 / 写盘时序能让前者绿、后者红）。
fn selftest_trace_visible_by_default(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let l = ui
        .get("reader")
        .and_then(|r| r.get("lasso"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let flag = |k: &str| l.get(k).and_then(|v| v.as_bool());
    let num = |k: &str| l.get(k).and_then(|v| v.as_i64());
    let mut bad: Vec<String> = Vec::new();

    // ① 场景必须成立：痕迹在盘上、重开能回显。
    if flag("traceEcho") != Some(true) {
        bad.push(format!(
            "前置：重开阅读页后痕迹未回显（屏幕上 {} 条）—— 后面几条都会跟着假绿",
            num("traceEchoCount").unwrap_or(-1)
        ));
    }
    if let Some(d) = l.get("traceSeedDiag").and_then(|v| v.as_str()) {
        if !d.is_empty() {
            bad.push(format!("探针没跑完：{d}"));
        }
    }

    // ② 默认（一个按钮都不按）就该看得见：偏好 true、根节点带 class、画布有像素。
    if flag("traceDefaultPref") != Some(true) {
        bad.push("默认偏好不是「显示」（须 true —— 圈看不见等于没保留）".into());
    }
    if flag("traceDefaultAnchors") != Some(true) {
        bad.push("默认态阅读页根节点没有 reader--show-anchors".into());
    }
    match num("traceDefaultPixels") {
        Some(n) if n > 0 => {}
        Some(n) => bad.push(format!("默认态画布上没有痕迹（像素={n}，须 > 0）")),
        None => bad.push("没采到默认态画布像素".into()),
    }

    // ③ 关掉显示 ⇒ 真的看不见、也真的点不到（master 拍板「关掉时痕迹不画、也点不到」）。
    if flag("traceHasToggle") != Some(true) {
        bad.push("工具栏里找不到 .reader__toggle（显示圈选按钮）".into());
    }
    match num("traceOffPixels") {
        Some(0) => {}
        Some(n) => bad.push(format!("关掉显示后画布仍有 {n} 像素（痕迹必须看不见）")),
        None => bad.push("没采到关灯后的画布像素".into()),
    }
    if flag("traceOffOpened") == Some(true) {
        bad.push("关掉显示后点痕迹**还能**开卡（看不见的痕迹不该点得到）".into());
    }
    if flag("traceOffPref") != Some(false) {
        bad.push("关掉显示后偏好没有写成 false".into());
    }

    // ④ 再打开 ⇒ 回来（这是"永久保留"最直接的正面证据）。
    match num("traceOnPixels") {
        Some(n) if n > 0 => {}
        Some(n) => bad.push(format!("再打开显示后痕迹没回来（像素={n}）")),
        None => bad.push("没采到再开灯后的画布像素".into()),
    }
    if flag("traceOnPref") != Some(true) {
        bad.push("再打开后偏好不是 true".into());
    }

    entries.push(vault_io::SelftestEntry {
        name: "trace_visible_by_default".into(),
        passed: !l.is_null() && bad.is_empty(),
        detail: if bad.is_empty() {
            format!(
                "默认可见（{}px）· 关掉看不见也点不到（{}px）· 再开回来（{}px）",
                num("traceDefaultPixels").unwrap_or(-1),
                num("traceOffPixels").unwrap_or(-1),
                num("traceOnPixels").unwrap_or(-1)
            )
        } else {
            bad.join("；")
        },
    });
}

/// B6（2026-10-11）：自检判据段 `unit_kind_visible` —— 由 `run_study_selftest` 外提，函数体逐字节未改。
fn selftest_unit_kind_visible(ui: &serde_json::Value, entries: &mut Vec<vault_io::SelftestEntry>) {
    let reader = ui.get("reader").cloned().unwrap_or(serde_json::Value::Null);
    let rec = reader
        .get("kindVisibility")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let s = |k: &str| rec.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let n = |k: &str| rec.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let default_display = s("defaultLegendDisplay");
    // ⚠ 2026-11-18 · 字段名必须跟着探针改：探针那边因为"按钮语义反转"把
    //   `onLegendDisplay` 改名成了 `offLegendDisplay`（点一下 = 关灯）。
    //   留旧名字会读到空串 ⇒ `!= "none"` 恒真 ⇒ 这条判据变成假红，
    //   而假红比没有判据更坏（会被人当成"功能坏了"去改没错的代码）。
    let off_display = s("offLegendDisplay");
    let restored_display = s("restoredLegendDisplay");
    let on_items = n("onItemCount");
    let distinct = n("distinctColors");
    let kinds: Vec<String> = rec
        .get("kindsSeen")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or("?").to_string())
                .collect()
        })
        .unwrap_or_default();
    let mut bad: Vec<String> = Vec::new();
    if let Some(err) = rec.get("error").and_then(|v| v.as_str()) {
        bad.push(err.to_string());
    }
    // ⚠ 2026-11-18 ·「圈选永久保留」修复把「显示圈选」的**默认改成了"开"**
    //   （master 拍板「1 开」：看不见圈正是本次要根治的病；圈是"永久保留"的
    //   可见证据，默认藏着等于没保留）。
    //   ⇒ 这颗按钮的语义从"开灯"反转成"**关灯**"，本判据的口径也随之反转：
    //     默认 = 可见（不是 `none`）；点一下 = 隐藏（`none`）；再点 = 复原。
    //   探针侧同步改成 `offLegendDisplay`（`selftest/study.ts` 里已注明）。
    if default_display == "none" || default_display.is_empty() {
        bad.push(format!(
            "默认态图例被藏起来了（display={default_display}，须可见）—— \
             圈不见 ⇒ 用户以为圈没保留（2026-11-18 修复的那条病）"
        ));
    }
    if off_display != "none" {
        bad.push(format!(
            "关掉「显示圈选」后图例没有隐藏（display={off_display}，须 none）"
        ));
    }
    if on_items == 0 {
        bad.push("图例里一项都没有（种类对照表是空的）".into());
    }
    if distinct != on_items {
        bad.push(format!(
            "图例 {on_items} 项只有 {distinct} 种颜色 —— 种类之间不可区分"
        ));
    }
    if restored_display == "none" || restored_display.is_empty() {
        bad.push(format!(
            "再开回来时图例没有复原成可见（display={restored_display}）"
        ));
    }
    entries.push(vault_io::SelftestEntry {
        name: "unit_kind_visible".into(),
        passed: !rec.is_null() && bad.is_empty(),
        detail: format!(
            "种类图例（批 1b 收窄到图例半边；2026-11-18 起「显示圈选」默认开）：\
             默认 display={default_display}（须可见）、关灯 display={off_display}（须 none）、\
             复原={restored_display}（须可见）；\
             {on_items} 项 / {distinct} 种颜色（须相等）、种类={kinds:?}{}",
            if bad.is_empty() {
                String::new()
            } else {
                format!("；✗ {}", bad.join("；"))
            }
        ),
    });
}

/// ④-2（T29）：锚在 PDF 上、或本质依赖 PDF 渲染的判据清单。
///
/// 当平板 PDF 能力不可用时，这些判据**当前为红**是"平台能力 + 探针基底绑定"的结果，
/// 而非功能回归（T27 结论）⇒ 收尾改记 N/A。桌面（PDF 可渲染）时它们本就绿，不受影响。
/// ⚠ ④-1 把 lasso/region/card/bitmap 探针换到非 PDF 基底后，其中大部分应从本清单移除
///   （它们届时能在平板上真测、该恢复 FAIL 判别力）；留在此处只是 ④-1 落地前的止血。
/// ④-2（T43）· **收窄后**的清单：只剩"真·PDF / 分页文档专属"的 9 条
/// （2026-10-22 前是 9 条；`reader_bitmap_put_is_async_jpeg` 已随手删，
///  同批新增 `bitmap_job_does_not_block_the_ui` —— 一删一增仍是 9 条）。
///
/// T43 第一~三批把 annot / lasso / region_menu / card 探针全部换到 docx 基底
/// ⇒ 它们在平板上被**真测**，红就是真信号 ⇒ **必须出清单**（否则真回归会被
/// N/A 洗掉 —— 判别力就没了）。保留的只有两类：
///   · 直接依赖 PDF 渲染的 5 条（WebView 版本环境，本就是"预期 A"）；
///   · 位图任务 4 条（`requestBitmapJob` 走 pdf.js 光栅化，分页文档专属 —— 裁决 3）。
///     ⚠ 2026-10-22：原为 4 条，`reader_bitmap_put_is_async_jpeg` 随「阅读页不再产生位图」
///       一起删除（见 `run_study_selftest` 里那一段的说明），同批加回
///       `bitmap_job_does_not_block_the_ui`（加工期间的界面流畅度，同样只需 PDF 才能测）。
/// ⚠ `lasso_click_explains` 等已换基底的判据**故意不在清单里**：
///   它们的红在平板上必须原样 FAIL（下面的单测把这条钉死了）。
const PDF_SUBSTRATE_CRITERIA: &[&str] = &[
    // 直接依赖 PDF 渲染（本就是"环境/预期 A"）
    "study_ref_text_available",
    "study_pdf_page_count",
    "study_pdf_worker_level",
    "study_all_formats_nonempty",
    "pdf_wasm_assets_reachable",
    // 位图任务（pdf.js 光栅化，分页文档专属 —— 裁决 3）
    "bitmap_job_fills_all_pages",
    "bitmap_summary_states_produce",
    "bitmap_job_request_is_idempotent",
    // 2026-10-22（批 5）：加工期间的界面流畅度。**必须有 PDF 才能测**
    // （夹具里没有 PDF 时前端只回一行 `{error:…}`）⇒ 缺 PDF 的宿主该记 N/A。
    // ⚠ 同批的 `reader_open_does_not_block_the_ui` **故意不进清单**：它量的是
    //   每份样例的开卷窗口，缺 PDF 时其余四份照样能量 ⇒ 该照常判，不该被 N/A 掩盖。
    "bitmap_job_does_not_block_the_ui",
];

/// ④-2：给定最终判据 + PDF 可用性，算出**应记 N/A** 的判据名。
///
/// 纯函数（不碰 env/IO），好单测。**只有"当前为红 且 在 PDF 基底清单里"才转 N/A** ——
/// 已绿的、不在清单的、PDF 可用（桌面）时，一律不转（否则会把真回归也一并抹成 N/A）。
fn compute_na_names(entries: &[vault_io::SelftestEntry], pdf_available: bool) -> Vec<String> {
    if pdf_available {
        return Vec::new();
    }
    entries
        .iter()
        .filter(|e| !e.passed && PDF_SUBSTRATE_CRITERIA.contains(&e.name.as_str()))
        .map(|e| e.name.clone())
        .collect()
}

/// 收尾统计：返回 (通过, 失败, N/A)。`na` 里的名字从"失败"里摘出来单列。
///
/// 不变式：passed + failed + na == entries.len()（每条非通过要么失败要么 N/A）。
fn summarize_counts(entries: &[vault_io::SelftestEntry], na: &[String]) -> (usize, usize, usize) {
    let naset: std::collections::HashSet<&str> = na.iter().map(String::as_str).collect();
    let passed = entries.iter().filter(|e| e.passed).count();
    let na_n = entries
        .iter()
        .filter(|e| !e.passed && naset.contains(e.name.as_str()))
        .count();
    let failed = entries
        .iter()
        .filter(|e| !e.passed && !naset.contains(e.name.as_str()))
        .count();
    (passed, failed, na_n)
}

/// 组装 `study_selftest_output.json` 的内容（**纯函数，不碰磁盘**）——
/// C-自检判据-01 从 `finish()` 里抽出来的。
///
/// 拆成纯函数是为了能对它写**不写盘**的单测（`unit` 那个）：
/// 写盘版要打 `study_root()`，在单测里跑会往**用户真实 vault** 落文件 ⇒ 违反红线。
///
/// ⚠ `cleanup_completed` 是**事实标记，不是"绿"的背书**：
/// · `false` = 判据**已算完并落盘**，但收尾是否做完**未知**（正在做 / 被杀 / 还没开始）
/// · `true`  = 收尾 A–D **全部走完**
/// ⇒ 下游靠它分清「跑完了」与「跑了一半」。
/// ⚠ 除这个新字段外，`passed_count` / `failed_count` / `na_count` / `na_names` /
///   `entries` / `pdf_available` 的**语义与取值一字未改**（本卡只改「什么时候落盘」，
///   不改「判定成什么」）。
fn build_selftest_output_json(
    entries: &[vault_io::SelftestEntry],
    na_names: &[String],
    pdf_available: bool,
    cleanup_completed: bool,
) -> serde_json::Value {
    let (passed, failed, na) = summarize_counts(entries, na_names);
    let naset: std::collections::HashSet<&str> = na_names.iter().map(String::as_str).collect();
    let tag_of = |e: &vault_io::SelftestEntry| -> &'static str {
        if e.passed {
            "PASS"
        } else if naset.contains(e.name.as_str()) {
            "N/A"
        } else {
            "FAIL"
        }
    };
    serde_json::json!({
        "summary_time": chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        "pdf_available": pdf_available,
        "cleanup_completed": cleanup_completed,
        "passed_count": passed,
        "failed_count": failed,
        "na_count": na,
        "na_names": na_names.to_vec(),
        "entries": entries.iter().map(|e| serde_json::json!({
            "name": e.name,
            "passed": e.passed,
            "na": !e.passed && naset.contains(e.name.as_str()),
            "status": tag_of(e),
            "detail": e.detail,
        })).collect::<Vec<serde_json::Value>>(),
    })
}

/// 把判定结果写进 `study_selftest_output.json`（**覆盖写**）。
///
/// ⚠ 覆盖写 ⇒ 磁盘上留下的可能是**上一轮**的文件 ⇒ 判断「这轮落盘了吗」
///   要读**文件内的 `summary_time`**，**不能只看 mtime**（`00-基线.md`/`02-纪律.md` 记过这个坑）。
fn write_selftest_result(
    entries: &[vault_io::SelftestEntry],
    na_names: &[String],
    pdf_available: bool,
    cleanup_completed: bool,
) {
    let out = build_selftest_output_json(entries, na_names, pdf_available, cleanup_completed);
    let dir = study_root();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("study_selftest_output.json");
    match serde_json::to_string_pretty(&out) {
        Ok(s) => {
            if let Err(e) = std::fs::write(&path, s) {
                log(&format!("[STUDY][selftest] 落盘失败: {e}"));
            } else {
                log(&format!(
                    "[STUDY][selftest] 结果已落盘 {}（cleanup_completed={cleanup_completed}）",
                    path.display()
                ));
            }
        }
        Err(e) => log(&format!("[STUDY][selftest] 序列化失败: {e}")),
    }
}

fn finish(entries: Vec<vault_io::SelftestEntry>, na_names: Vec<String>, pdf_available: bool) {
    // ★★★ C-自检判据-01（2026-10-02）· **判定结果先落地，再收尾** ★★★
    // 为什么：下面「收尾 A–D」四步**任何一步都可能被外部终止**（并发门禁的全机 taskkill、
    //   手工 kill、断电），而改动前 `===== 结果` 与 `study_selftest_output.json`
    //   **都排在收尾之后** ⇒ 一次「死在收尾」会让**已经算完的判定一个字都不剩**，
    //   门禁只能报「未产出结果行」（取证包 F5 / 会话 20261001-171804 实测：
    //   判据其实已全部算完，清理只做到第 6 张（正常 7 张）就被终止 ⇒ 结果一个字没留下）。
    // 怎么做：`entries` / `na_names` / `pdf_available` 在**函数入口就已在内存里**
    //   ⇒ 落盘不必等收尾。把「三态统计 + ★结果行 + 逐条明细 + json」整体提到收尾之前。
    // ⚠ `cleanup_completed=false` 是**事实标记，不是绿 的背书**：
    //   false = 「判据算完了，但收尾是否做完**未知**」⇒ 正是给下游分清
    //   「跑完了」与「跑了一半」用的（详见 write_selftest_result 的文档注释）。
    // ⚠⚠ **由此产生的门禁侧变化 —— 本卡只负责把事实写下来，不负责门禁怎么判**：
    //   ★结果行现在**排在收尾之前** ⇒ 「被杀在收尾中」的运行**也会被 grep 到结果行**。
    //   在门禁接上 cleanup_completed 之前，这种运行**看起来像跑完了**。
    //   ⇒ 已写成判据缺口卡交总监排期（门禁.sh / C-工具门禁-* 的地盘，本卡不越界）。
    let (passed, failed, na) = summarize_counts(&entries, &na_names);
    let naset: std::collections::HashSet<&str> = na_names.iter().map(String::as_str).collect();
    let tag_of = |e: &vault_io::SelftestEntry| -> &'static str {
        if e.passed {
            "PASS"
        } else if naset.contains(e.name.as_str()) {
            "N/A"
        } else {
            "FAIL"
        }
    };
    log(&format!(
        "[STUDY][selftest] ===== 结果 {passed} 通过 / {failed} 失败 / {na} N/A ====="
    ));
    // 逐条落盘（④-3）：每条判据名 + 结果 + detail，N/A 也**原样列出**（不静默跳过）。
    for e in &entries {
        log(&format!(
            "[STUDY][selftest] {} {} :: {}",
            tag_of(e),
            e.name,
            e.detail
        ));
    }
    // ★ 第一次落盘：**此刻收尾一步都还没做** ⇒ cleanup_completed = false
    write_selftest_result(&entries, &na_names, pdf_available, false);

    // ── 以下是收尾 A–D（顺序与集合**一字未改**，一个都不能少）──────────────
    // 批 S4-7b：出口处必卸区域解释替身 —— 这是唯一的收口
    explain::selftest_uninstall_region_stub();
    // S4-7b：探针卡（区域卡 → 重构步骤 2′ 起是套索卡）是**真写进用户 vault** 的
    //（刻意的：要测生产写卡通道）⇒ 收尾必删。
    explain::cleanup_region_selftest_cards();
    // ⚠ 写卡是**异步线程**（`card_writer`），最后一条探针的写卡指令此刻可能**还在队列里**；
    //   而按 anchor 反查要等它落盘并入库索引 ⇒ 收尾清理**必漏 1 张**（实测：每轮漏 1 张卡 + 1 行 DB，
    //   且下一轮开场 `get_stats.study=1`）。这里给写卡线程一个有界静默窗口，再补扫一次。
    //   补不到也不要紧 —— 下一轮自检的**开场清扫**（`sweep_selftest_fixture_cards` /
    //   `sweep_selftest_fixture_rows`）是幂等兜底，保证不会累积。
    std::thread::sleep(std::time::Duration::from_millis(800));
    let swept_files = explain::sweep_selftest_fixture_cards();
    let swept_rows = explain::sweep_selftest_fixture_rows();
    if swept_files > 0 || swept_rows > 0 {
        log(&format!(
            "[STUDY][selftest] 收尾补扫：摘卡 {swept_files} 张 / 删行 {swept_rows} 条（写卡竞态）"
        ));
    }
    // 批9：兜底再清一次探针卡 —— 万一 G3⑩ 在删除前 panic，这里还能收干净。
    let _ = vault_io::cleanup_probe_cards();
    // ★ 收尾 A–D **全部走完** ⇒ 把「收尾完成」标记翻成 true，再落一次盘。
    //   判定内容（counts / entries / na_names / pdf_available）与第一次落盘
    //   **逐字段相同**，唯一差别就是 cleanup_completed
    //   ⇒ 下游据此分清「跑完了」与「跑了一半」。
    // ⚠ 这里**不再**重复打印 `===== 结果` 行：保持它全局唯一、只出现一次，
    //   门禁的 `grep "===== 结果" | tail -1` 语义不变。
    // ⚠ ④-2/④-3 的三态统计现在由 `build_selftest_output_json` 内部完成
    //   （summarize_counts 是纯函数、已有单测钉住）⇒ 这里不再重复算一遍。
    write_selftest_result(&entries, &na_names, pdf_available, true);
    log(&format!(
        "[STUDY][selftest] 收尾完成 · cleanup_completed=true 已落盘（{} 条判据）",
        entries.len()
    ));
}

// ─────────────────────────────────────────────────────────────
// G2 断言（样例生成的护栏）
// ─────────────────────────────────────────────────────────────


// ── 批 4：笔盒 / 荧光笔 / 压感 / 增量绘制（2026-11-14）─────────────────
//
// 这一批有四件事，其中**只有第 4 件是性能修复**，前 3 件是功能：
//   ① 笔盒：颜色 + 三档粗细，按**人**记（`study_ink` 一格设置），不按文档记；
//   ② 荧光笔：半透明 + 加宽，渲染侧**不消费压感**（真实荧光笔笔头不感知压力）；
//   ③ 压感：`Stroke.pressures` 与 `points` 逐点对齐，**缺了按中等力画**；
//   ④ 增量绘制：写字时只画新到的一小段，不再每次 `pointermove` 重画整页。
//
// ④ 的实测依据（1000×1400 canvas、dpr=1、60fps 一帧预算 16.7ms）：
//   现状 0/10/30/60/100 条旧笔迹 = 6.95/6.75/15.30/26.00/41.91 ms（**30 条就超预算**）；
//   增量 0.0031~0.0034 ms，**与旧笔迹条数无关**，加压感后 0.0029~0.0033 ms。
// ⇒ 掉帧的真正原因是"每次重画整页"，与压感无关；压感在增量画法下几乎不花钱。

// ── 批 5-A：深色模式（2026-11-14）─────────────────────────────────────
//
// 这一批只做三件事，但每一件都有一条"改错了看不出来"的坑：
//   ① 一套深色令牌（`tokens.css` 的 `:root[data-theme="dark"]`）；
//   ② 根节点打标记（`appearance.ts::applyThemeToDom` ← `main.ts` 首屏加载前）；
//   ③ 白纸类内容"纸张保持白、周边压暗"（`styles.css` 末尾那节）。
//
// ⚠ 最危险的退化是**偷偷给白纸加 `filter: invert`**：功能完全正常、文字也看得见，
//   但书里的插图/截图会全部变成负片。这条判据就是钉它。

// ── 自检代码的物理隔离（2026-11-24 第 2 轮评审 · M1 第一步）──────────────
//
// 为什么用 `include!` 而不是 `mod`：这些测试模块里的 `use super::*;` 原本指向
// `study`。若改成 `mod study_tests;`，它们的 `super` 会变成 `study_tests`，
// 370 多个路径引用要逐个改 —— 那是重构，不是搬家。`include!` 是**文本粘贴**，
// 作用域与搬家前逐字等价，`cargo test` 的结果必须是同一个。
//
// ⚠ 这**只是第一步**（把文件瘦下来）。真正的目标（样例生成 / 自检主流程也搬走）
//   仍需按垂直切片推进，别以为这条注释写完了 M1 就做完了。
#[cfg(test)]
include!("study_tests.rs");
