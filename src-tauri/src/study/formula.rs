// KMP 学习区 · 图片公式 → LaTeX（批5；批 1b 收缩）
//
// ⚠ 批 1b：本文件原先是「L3 公式层」，负责从正文里按 `$...$` / `$$...$$` 抽出公式
//   **单元**（`anchor::Unit`）。那条抽取链随锚点/点读一并删除 ⇒ 只剩下面这一半：
//   把**一张图**送进视觉通道转成 LaTeX，并把结果按图片内容寻址写进缓存
//   （`formula_latex_cache`）。消费者是卡片的「转为 LaTeX」按钮与区域出卡链。

/// 从 `from` 起找 `$$` 的起始下标。
/// 从 `from` 起找**行内**公式的收尾 `$`：不许跨行，也不许撞上 `$$`。
// ─────────────────────────────────────────────────────────────
// 批5：图片公式 → LaTeX（缓存键 + 转换入口）
// ─────────────────────────────────────────────────────────────
//
// ── 为什么缓存键取"图片字节"而不是"文档 + 坐标"（开工指令 §八.3）──────
// 取文档+坐标 ⇒ 同一张公式图在另一篇文档里再遇到，键不同 ⇒ 再转一次（又花一次钱）。
// 取图片内容 ⇒ 内容寻址，跨文档、跨会话、跨重启都命中。这也是 V13 建表时
// 把 `source`（来源文档）**排除在键之外**的原因 —— 它只作可解释线索。
//
// ── 为什么把缓存抽成 trait 而不是直接调 `db::global()` ───────────────
// 单测里没有 `global()`（那是 app 启动时装的），若入口直接依赖它，
// "缓存命中 ⇒ 模型调用增量 0"这条断言就只能靠集成/自检跑，单测写不出来。
// 抽一层 `LatexCache` 后：生产用 `DbLatexCache`（V13 表，真持久化），
// 单测用内存实现，**断言的是同一段入口逻辑**。

use crate::dedup;

/// 图片公式的缓存键：`sha1(图片字节)`（40 位小写十六进制）。
///
/// 转调 `dedup::sha1_bytes_hex` —— 摘要算法在全仓只有一条路径（同 `text_key` 的纪律）。
pub fn image_cache_key(image: &[u8]) -> String {
    dedup::sha1_bytes_hex(image)
}

/// 事件埋点（可观测底座，`evt.rs`）。
pub const EVT_STAGE: &str = "study.formula";
pub const EVT_LATEX_CONVERTED: &str = "latex_converted";
pub const EVT_LATEX_CACHE_HIT: &str = "latex_cache_hit";
/// 预转时模型判定"这张图不是公式"（负结果，已进缓存）
pub const EVT_LATEX_NOT_FORMULA: &str = "latex_not_formula";

/// 视觉模型（图片 → LaTeX）的抽象。
///
/// 为什么抽 trait：① 生产实现走**真实多模态通道**（`JudgeVisionLatex`），
/// 单测/自检要能换成**可计数**的替身 —— 本批的核心判据
/// "缓存命中 ⇒ 模型调用增量 0"必须能数出来，否则"命中缓存"与"又调了一次模型"
/// 在测试里长得一模一样（这正是 S5-4 最容易做成假绿的地方）；
/// ② 批6 若给图片公式加"上传即转"，换的是实现，不是这条入口。
pub trait VisionLatex {
    /// 返回该图对应的 LaTeX（**不含** `$` 定界符）。
    ///
    /// `image`：图片字节 —— 缓存键的来源（内容寻址，见 `image_cache_key`）；
    /// `path`：图片的磁盘路径 —— 多模态通道要读真实文件（缩放 + JPEG 编码）。
    /// 两个参数都要，是因为**键取内容、通道取文件**：键若掺进路径就跨不了文档
    /// （§八.3），而通道没法只拿字节去猜编码格式。
    fn to_latex(&self, image: &[u8], path: &str) -> Result<String, String>;
}

/// 生产实现：**复用判读已有的多模态通道**（执行方案批5：「点击 → 复用已有多模态通道
/// （`judge_vision_enabled`）识别 → LaTeX → KaTeX 渲染」）。
///
/// 为什么复用而不是新起一条 HTTP 路径：
///   · `judge_lib::png_path_to_vision_data_url` 已经做了"最长边 ≤1024 + JPEG q82 + base64"
///     这套体积控制（截图通道实测过的参数），另写一份必然与它漂移；
///   · `judge_lib::openai_complete` 已经带上了本项目踩过的全部坑：禁用环境变量代理、
///     连接/整体分开计时、Windows 错误码分类、`thinking: disabled`；
///   · 于是这里只剩"换个 prompt + 洗回复"这点真正属于公式的事。
pub struct JudgeVisionLatex;

/// 公式图 → LaTeX 的指令。
///
/// 三条约束都是**为了少洗一次回复**：① 只输出 LaTeX（不要解释/不要 markdown）；
/// ② 不要 `$` 定界符（卡片侧自己补 `$$`，重复包裹会渲染成 `$$$$x$$$$`）；
/// ③ 保留原图的换行结构（多行推导公式排版才有意义）。
const FORMULA_LATEX_PROMPT: &str = "\
这张图片里是数学公式（可能来自教材扫描件或截图）。请把它转写成 LaTeX。

要求：
1. 只输出 LaTeX 代码本身，不要任何解释、不要 markdown 围栏、不要 `$` 或 `$$` 定界符；
2. 忠实还原：上下标、分式、根号、求和/积分号、矩阵、希腊字母一律照原样；
3. 若图中有多行公式，保留换行结构；
4. 若图中根本没有公式，只回复：NOT_A_FORMULA";

impl VisionLatex for JudgeVisionLatex {
    fn to_latex(&self, _image: &[u8], path: &str) -> Result<String, String> {
        // 视觉开关关闭时**明确报错**而不是回落到别的通道：
        // 公式图没有文本可 OCR，"关掉视觉还硬转"只会返回一段猜出来的假公式。
        if !kmp_judge::judge_vision_enabled() {
            return Err(
                "视觉判读已关闭（settings.judge_vision_enabled=false），无法识别公式图".into(),
            );
        }
        let (data_url, _jpeg_len) = kmp_judge::png_path_to_vision_data_url(path)?;
        let cfg = kmp_judge::OpenAICfg::default();
        let raw = kmp_judge::openai_complete(FORMULA_LATEX_PROMPT, &cfg, Some(&data_url))?;
        parse_latex_reply(&raw)
    }
}

/// "这张图里没有公式" —— **既是**模型回复的哨兵，**也是**缓存里的哨兵值。
///
/// 为什么负结果也必须有哨兵：`to_latex` 在 `Err` 时提前返回、不落缓存 ⇒
/// 同一张非公式图**每跑一次预转都要再问一遍模型**。一个有 100 张插图的教材
/// 就是每次白花 100 次调用。把本串原样写进 `formula_latex_cache.latex` 即可：
/// `parse_latex_reply` 已经拒绝它，所以它**不可能**与真 LaTeX 撞。
pub const NOT_FORMULA_MARK: &str = "NOT_A_FORMULA";

/// 负结果的提示语。**唯一出处**：`parse_latex_reply` 返它，
/// `to_latex` 按它分流 —— 两处必须同一个串，所以是常量不是字面量。
pub const NOT_FORMULA_MSG: &str = "这张图里没有可识别的公式";

/// 「不是公式」的**机器标记**（2026-12-07 · i18n P0-A3）。
///
/// 前端 `ExplainCard.ts` 原来用 `msg.includes("没有可识别的公式")` 判断这次失败
/// 到底是"图里没公式"（正常结论，要好好说）还是"真故障"（要如实报错）——
/// 那又是一处"拿中文当逻辑判据"。文案一翻译，判据永远不成立 ⇒ 用户看到
/// 「转换失败：这张图里没有可识别的公式」，把一句正常结论说成了故障。
///
/// ⇒ 错误串前面挂这枚 ASCII 标记，前端只认它。
/// ⚠ 与 `NOT_FORMULA_MARK`（`NOT_A_FORMULA`，模型回复的哨兵、也进缓存）**不是一回事**：
///   那个是**对模型说的**暗号，这个是**对前端说的**暗号。别混用 ——
///   把它们合成一个会让"改模型提示词"和"改前端契约"绑死在一起。
pub const NOT_FORMULA_ERR_CODE: &str = "[KMP_NOT_FORMULA]";

/// `Result` 里的错误串（带标记）。命令出口统一走它，前端按标记分流。
pub fn not_formula_error() -> String {
    format!("{NOT_FORMULA_ERR_CODE}{NOT_FORMULA_MSG}")
}

/// 负结论在**缓存里**的取值：`NOT_A_FORMULA#<转换指令的短哈希>`。
///
/// ── 为什么要带指令哈希，而不是写死一个版本号 ─────────────────────────────
/// 改转换指令会让**旧的负结论失效** —— 它们是被另一版指令判出来的。
/// 而写死版本号就得靠人记得升，
/// 且忘了升是**完全静默**的（重跑一遍不报错，只是"一片非公式"，看起来和以前一样）。
/// 带哈希则**改指令即自动失效**：不用记，也没有"忘了升版本"这个失效模式。
///
/// ⚠ **只有负结论**带哈希。一段真 LaTeX 就是真 LaTeX，与哪版指令产出的无关；
/// 而"不是公式"是个**可错的判断**，改就该重问一次。
fn negative_cache_mark() -> &'static str {
    static M: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let h = crate::dedup::sha1_bytes_hex(FORMULA_LATEX_PROMPT.as_bytes());
        format!("{NOT_FORMULA_MARK}#{}", &h[..8])
    })
}

/// 一个缓存值是不是**负结论**（含旧指令留下的 —— 它们带的是别的哈希）。
///
/// ⚠ 判定用 `starts_with` 而不是相等：**旧哈希的负结论也必须被认出来**，
///   否则一个旧标记会被当成"真 LaTeX"渲染到卡片上（那才是最难看的失败形态）。
///   代价是"恰好以 `NOT_A_FORMULA` 开头的真 LaTeX"会被误判 —— 概率可忽略，
///   而且方向是安全的（判成负结论只会多问一次模型，不会渲染出垃圾）。
fn is_negative(value: &str) -> bool {
    value.starts_with(NOT_FORMULA_MARK)
}

/// 这个负结论是不是**当前指令**产出的（否 = 过期，要重问一次）。
fn is_current_negative(value: &str) -> bool {
    value == negative_cache_mark()
}

/// 把模型回复洗成**裸 LaTeX**（不含 `$` 定界符）。
///
/// 为什么必须洗：卡片侧是 `renderMarkdown("$$" + latex + "$$")`（见 `ExplainCard.ts`）。
/// 模型即便被要求"不要定界符"，仍经常回 ```latex … ``` 或 `$$…$$` ——
/// 不剥掉就会渲染出 `$$$$x$$$$`（公式里套公式）这种一眼可见的乱码。
/// 这是"把模型当不可信输入"的一处具体落点，与 `html:false` 同一条纪律。
fn parse_latex_reply(raw: &str) -> Result<String, String> {
    let mut s = raw.trim();
    // ① ``` 围栏（开栏行可能带语言标记，如 ```latex）
    if let Some(rest) = s.strip_prefix("```") {
        s = match rest.find('\n') {
            Some(i) => &rest[i + 1..],
            None => "",
        };
        if let Some(i) = s.rfind("```") {
            s = &s[..i];
        }
        s = s.trim();
    }
    // ② 定界符：`$$…$$` 必须先于 `$…$`（先长后短，同 extract 的次序问题）
    if s.len() >= 4 && s.starts_with("$$") && s.ends_with("$$") {
        s = &s[2..s.len() - 2];
    } else if s.len() >= 2 && s.starts_with('$') && s.ends_with('$') {
        s = &s[1..s.len() - 1];
    }
    let out = s.trim().to_string();
    if out.is_empty() {
        return Err("模型未返回 LaTeX（回复为空）".into());
    }
    if out == NOT_FORMULA_MARK {
        return Err(NOT_FORMULA_MSG.into());
    }
    Ok(out)
}

/// 可计数的替身：不联网、不调模型，返回**确定性**占位 LaTeX。
///
/// 唯一职责是让 S5-4「第二次点击 → 调用增量 0」这条判据**可测**：
/// 它把每次"模型调用"记在 `calls` 上，自检据此断言增量。
/// ⚠ 它**不是**生产实现（生产是 `JudgeVisionLatex`）—— 若有人误把它接到命令上，
///   卡片会显示 `img-xxxxxxxx` 这种占位串，一眼可辨，不会静默出错。
pub struct StubVisionLatex {
    calls: std::cell::Cell<usize>,
}

impl StubVisionLatex {
    pub fn new() -> Self {
        Self {
            calls: std::cell::Cell::new(0),
        }
    }

    /// 到目前为止的"模型调用"次数（测试断言用）。
    pub fn call_count(&self) -> usize {
        self.calls.get()
    }
}

impl Default for StubVisionLatex {
    fn default() -> Self {
        Self::new()
    }
}

impl VisionLatex for StubVisionLatex {
    fn to_latex(&self, image: &[u8], _path: &str) -> Result<String, String> {
        self.calls.set(self.calls.get() + 1);
        // 占位内容与图片内容绑定（同一张图 → 同一段 LaTeX），
        // 于是"第二次返回与第一次逐字节相同"这件事也一并被覆盖。
        let key = image_cache_key(image);
        Ok(format!("\\text{{img-{}}}", &key[..8]))
    }
}

/// 转换结果的缓存后端。生产实现是 `DbLatexCache`（V13 表），单测用内存实现。
pub trait LatexCache {
    fn get(&self, key: &str) -> Option<String>;
    fn put(&self, key: &str, latex: &str, source: &str);
}

/// V13 `formula_latex_cache` 表实现（**真持久化**：跨重启仍然命中）。
pub struct DbLatexCache;

impl DbLatexCache {
    /// 清掉一条缓存。
    ///
    /// 只有自检用：G3 `image_formula_cache_hit` 要断言"首次必 miss、二次必 hit"，
    /// 若上一次自检残留了同一个键，首次就会 hit，断言的前提被打破（假红/假绿都可能）。
    /// 用固定探针图 + 开跑前清键，起点才是确定的；跑完再清一次，不留残渣。
    pub fn forget(key: &str) {
        let Some(db) = crate::db::global() else {
            return;
        };
        let conn = db.conn.lock();
        // ⚠ 静默失效防护（C-桌面端-01 · 2026-10-02）：这里原来把 `execute` 的返回值
        //   用 `let _ =` 整个丢掉 ⇒ DELETE 失败**零痕迹**。
        //   （说明：此处**刻意不复述旧代码原文** —— 判据
        //   `study_dropped_result_tests` 扫的就是本文件，原文照抄会把它自己判红。）
        //   症状是 G3 `image_formula_cache_hit` 的前提（"开跑前清键，起点才确定"）
        //   被悄悄打破，而**失败原因没有任何地方能查**。
        if let Err(e) = conn.execute("DELETE FROM formula_latex_cache WHERE key = ?1", [key]) {
            crate::log(&format!("[study][formula] 清公式缓存失败 key={key}: {e}"));
        }
    }
}

impl LatexCache for DbLatexCache {
    fn get(&self, key: &str) -> Option<String> {
        let db = crate::db::global()?;
        let conn = db.conn.lock();
        conn.query_row(
            "SELECT latex FROM formula_latex_cache WHERE key = ?1",
            [key],
            |r| r.get::<_, String>(0),
        )
        .ok()
    }

    fn put(&self, key: &str, latex: &str, source: &str) {
        let Some(db) = crate::db::global() else {
            return;
        };
        let conn = db.conn.lock();
        let now = chrono::Local::now().timestamp_millis();
        // ⚠ 静默失效防护（C-桌面端-01 · 2026-10-02）：这里原来把 `execute` 的返回值
        //   用 `let _ =` 整个丢掉 ⇒ **缓存写失败零痕迹**。
        //   （说明：此处**刻意不复述旧代码原文**，理由同上。）
        //   症状不是"报错"而是**用户为同一张图反复付费**（每次转 LaTeX 都真调一次模型），
        //   而且**界面上完全看不出任何异常** —— 缓存读侧 (`get`) 是 `.ok()`，
        //   读不到就当没缓存，两边一叠加就成了一个纯静默的性能黑洞。
        if let Err(e) = conn.execute(
            "INSERT OR REPLACE INTO formula_latex_cache(key, latex, source, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![key, latex, source, now],
        ) {
            crate::log(&format!("[study][formula] 写公式缓存失败 key={key} source={source}: {e}"));
        }
    }
}

/// `to_latex` 的失败原因。
///
/// 为什么不用裸 `String`：预转报告必须把"**这次真调了模型**判定它不是公式"
/// 与"**上次就记下了**、这次只是命中负缓存"分开 —— 前者花了钱，后者省了钱。
/// `Result<_, String>` 装不下这个区分（两者都只能是个错误串）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LatexErr {
    /// 判定"这张图不是公式"。`cached = true` ⇒ 这条判定是**上次记下的**，本次没调模型。
    NotFormula { cached: bool },
    /// 真正的失败（视觉关掉、网络、洗回复为空…）—— 这一态必须被看见。
    Other(String),
}

impl From<LatexErr> for String {
    fn from(e: LatexErr) -> String {
        match e {
            LatexErr::NotFormula { .. } => NOT_FORMULA_MSG.into(),
            LatexErr::Other(s) => s,
        }
    }
}


/// 一次转换的结果。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexOutcome {
    /// LaTeX 本体（不含 `$`）
    pub latex: String,
    /// 缓存键（`sha1(图片字节)`）
    pub key: String,
    /// 本次是否命中缓存（命中 ⇒ 模型调用增量为 0）
    pub cache_hit: bool,
}

/// 图片公式 → LaTeX（**先查缓存**）。
///
/// 唯一的转换入口：命令层与自检都走这里。若让命令层自己查一遍缓存、
/// 自检再走另一条路，"缓存命中"就会变成只在其中一条路上成立的分叉（假绿）。
///
/// `image` 是图片**字节**（算缓存键），`image_path` 是它的磁盘路径
/// （交给视觉通道读文件，并作为 `source` 列写进缓存，供"哪张图先转的"追溯）。
pub fn to_latex(
    vision: &dyn VisionLatex,
    cache: &dyn LatexCache,
    image: &[u8],
    image_path: &str,
) -> Result<LatexOutcome, LatexErr> {
    let key = image_cache_key(image);
    if let Some(latex) = cache.get(&key) {
        if !is_negative(&latex) {
            // 真 LaTeX ⇒ 两条路都命中（跨文档复用，见 §八.3）。
            crate::evt::push(
                EVT_STAGE,
                EVT_LATEX_CACHE_HIT,
                true,
                0,
                &format!("key={key}"),
            );
            return Ok(LatexOutcome {
                latex,
                key,
                cache_hit: true,
            });
        }
        // ── 到这里：缓存里是**负结论**。只有**当前指令**产出的才认 ─────────
        //   判据是 `negative_cache_mark`（带预转指令的哈希）：改过指令 ⇒ 旧结论过期 ⇒ 重问一次。
        //   为什么不再区分"谁问的"：那个区分是为预转存在的（用户显式点按钮时不认后台猜测），
        //   预转已删（批 1a）⇒ 只剩一条路，区分失去意义。
        if is_current_negative(&latex) {
            // 同一张图第二次点 ⇒ 吃缓存、不再花钱。
            // 这一条同时是"负结果进缓存"的**验收点**：第二次不再调模型、也不返回空 LaTeX。
            crate::evt::push(
                EVT_STAGE,
                EVT_LATEX_CACHE_HIT,
                true,
                0,
                &format!("key={key} 负结果"),
            );
            return Err(LatexErr::NotFormula { cached: true });
        }
        // 旧指令留下的负结论 ⇒ **必须真问一次**，且留痕（否则"为什么这次又调了模型"无法解释）
        crate::evt::push(
            EVT_STAGE,
            EVT_LATEX_NOT_FORMULA,
            true,
            0,
            &format!("key={key} 忽略负缓存重问（指令已更新 ⇒ 旧结论过期）"),
        );
    }
    let t0 = std::time::Instant::now();
    let latex = match vision.to_latex(image, image_path) {
        Ok(v) => v,
        Err(e) => {
            // ★ 负结果**也落缓存**（见 `NOT_FORMULA_MARK` 的注释）。
            //   `Evt` 仍记一条，便于事后区分"跳过"与"没跑过"。
            if e == NOT_FORMULA_MSG {
                cache.put(&key, negative_cache_mark(), image_path);
                crate::evt::push(
                    EVT_STAGE,
                    EVT_LATEX_NOT_FORMULA,
                    true,
                    0,
                    &format!("key={key}"),
                );
                return Err(LatexErr::NotFormula { cached: false });
            }
            return Err(LatexErr::Other(e));
        }
    };
    cache.put(&key, &latex, image_path);
    crate::evt::push(
        EVT_STAGE,
        EVT_LATEX_CONVERTED,
        true,
        t0.elapsed().as_millis() as i64,
        &format!("key={key} source={image_path}"),
    );
    Ok(LatexOutcome {
        latex,
        key,
        cache_hit: false,
    })
}


/// 卡片上的「转为 LaTeX」按钮 → 本命令（`ExplainCard.ts` 的接线端点）。
///
/// `image_path` 是图片公式单元的**磁盘路径**。返回体带 `cacheHit`，
/// 前端据此提示"已命中缓存（未再次调用模型）"。
#[tauri::command]
pub fn study_formula_to_latex(image_path: String) -> Result<LatexOutcome, String> {
    let bytes = std::fs::read(&image_path).map_err(|e| format!("读取公式图失败: {e}"))?;
    if bytes.is_empty() {
        return Err("公式图为空文件，无法转换".into());
    }
    // 卡片按钮是**唯一**的转换路径（预转已删，见批 1a）
    to_latex(&JudgeVisionLatex, &DbLatexCache, &bytes, &image_path).map_err(|e| match e {
        // "不是公式"是**正常结论**，不是故障：挂上机器标记，前端据此说人话。
        // 其余失败原样传（前面没有标记 ⇒ 前端按故障处理）。
        LatexErr::NotFormula { .. } => not_formula_error(),
        LatexErr::Other(s) => s,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ★ 负结果进缓存的两半：**当前指令**的负结论要认（第二次不花钱），
    /// **旧指令**留下的要当过期（重问一次）。
    ///
    /// ── 为什么这两半必须成对 ──────────────────────────────────────────────
    /// 只认不认过期 ⇒ 改了提示词之后，旧结论把新提示词的效果**永久锁死**
    ///   （重跑一遍不报错、只是"一片非公式"，与改之前一模一样 —— 完全静默）。
    /// 只认过期不认当前 ⇒ 同一张图每点一次花一次钱。
    /// 判据是 `negative_cache_mark` 里带的那段**预转指令哈希**。
    ///
    /// 能红验证：把 `is_current_negative` 改成恒 `true`
    /// ⇒ 第 ② 步（旧结论应被重问）立刻红。
    #[test]
    fn negative_cache_is_honored_when_current_and_stale_re_asked() {
        struct SaysNo(std::cell::Cell<usize>);
        impl VisionLatex for SaysNo {
            fn to_latex(&self, _i: &[u8], _p: &str) -> Result<String, String> {
                self.0.set(self.0.get() + 1);
                Err(NOT_FORMULA_MSG.into())
            }
        }
        let cache = MemCache::default();
        let img: &[u8] = b"\x89PNG-negative-cache-probe";

        // ① 首次：真调一次模型，落**当前版本**的负标记
        let v = SaysNo(std::cell::Cell::new(0));
        assert_eq!(
            to_latex(&v, &cache, img, "p.png").unwrap_err(),
            LatexErr::NotFormula { cached: false }
        );
        assert_eq!(v.0.get(), 1, "首次必须真调一次");

        // ② 二次：命中当前版本的负结论 ⇒ **不再花钱**
        assert_eq!(
            to_latex(&v, &cache, img, "p.png").unwrap_err(),
            LatexErr::NotFormula { cached: true },
            "当前指令的负结论必须被认（否则同一张图每点一次花一次钱）"
        );
        assert_eq!(v.0.get(), 1, "二次不许再调模型");

        // ③ 手工塞一条**旧指令**留下的负标记（不带当前哈希 —— 就是老数据的样子）
        let img2: &[u8] = b"\x89PNG-stale-negative-probe";
        cache.put(&image_cache_key(img2), NOT_FORMULA_MARK, "old.png");
        assert_eq!(
            to_latex(&v, &cache, img2, "p.png").unwrap_err(),
            LatexErr::NotFormula { cached: false },
            "旧指令的负结论必须被当成过期（否则改了提示词也永久锁死）"
        );
        assert_eq!(v.0.get(), 2, "过期 ⇒ 必须真问一次");
        // ④ 问完之后落的是**当前版本**标记 ⇒ 再点就不花钱了
        assert_eq!(
            to_latex(&v, &cache, img2, "p.png").unwrap_err(),
            LatexErr::NotFormula { cached: true }
        );
        assert_eq!(v.0.get(), 2, "覆盖成当前版本之后不该再调模型");
    }

    // ── 批5：图片公式缓存 ─────────────────────────────────────

    /// 内存缓存（单测用）。生产走 `DbLatexCache`（V13 表），它依赖 app 启动时装好的
    /// `db::global()` —— 单测里没有那个全局量，所以这里换一个同 trait 的实现，
    /// **断言的是同一段入口逻辑**（`to_latex`）。
    #[derive(Default)]
    struct MemCache {
        map: std::cell::RefCell<std::collections::HashMap<String, String>>,
    }

    impl LatexCache for MemCache {
        fn get(&self, key: &str) -> Option<String> {
            self.map.borrow().get(key).cloned()
        }
        fn put(&self, key: &str, latex: &str, _source: &str) {
            self.map.borrow_mut().insert(key.to_string(), latex.to_string());
        }
    }

    /// G2 ③：缓存键取**图片内容** —— 同图同键、异图异键。
    ///
    /// 为什么这条是"跨文档复用"的地基：键若掺了文档路径/坐标，
    /// 同一张公式图换一篇文档就命中不到，于是又转一次（又花一次钱）。
    #[test]
    fn image_cache_key_is_content_addressed() {
        let a1: &[u8] = b"\x89PNG-first-formula-image";
        let a2: &[u8] = b"\x89PNG-first-formula-image"; // 同内容（另一份副本）
        let b: &[u8] = b"\x89PNG-second-formula-image";
        assert_eq!(image_cache_key(a1), image_cache_key(a2), "同图必须同键");
        assert_ne!(image_cache_key(a1), image_cache_key(b), "异图必须异键");
        assert_eq!(image_cache_key(a1).len(), 40, "sha1 十六进制应为 40 位");
        // 单源：必须逐字节等于 dedup 的字节版摘要（不许在本模块另写一份）
        assert_eq!(image_cache_key(a1), dedup::sha1_bytes_hex(a1));
    }

    /// S5-4 的**核心断言**：第二次转换必须**命中缓存**，且**模型调用增量为 0**。
    ///
    /// ⚠ "第二次有返回"不等于"命中缓存" —— 所以这里不看返回内容对不对，
    ///   而是**拦截模型调用计数**并断言它没动（与批6 的 L1 命中同一手法）。
    #[test]
    fn second_conversion_hits_cache_and_calls_model_zero_times() {
        let cache = MemCache::default();
        let vision = StubVisionLatex::new();
        let img: &[u8] = b"\x89PNG-formula-for-cache-probe";

        let first =
            to_latex(&vision, &cache, img, "doc-a.pdf#fig1.png").expect("首次转换");
        assert!(!first.cache_hit, "首次必须是未命中");
        assert_eq!(vision.call_count(), 1, "首次应恰好调用模型 1 次");

        // 同一张图、**换一篇文档**（路径不同）—— 键只认图片内容，仍须命中。
        // 这一条正是 §八.3 要的"跨文档复用"。
        let second =
            to_latex(&vision, &cache, img, "doc-b.pdf#fig1.png").expect("二次转换");
        assert!(second.cache_hit, "同图第二次必须命中缓存");
        assert_eq!(vision.call_count(), 1, "命中缓存 ⇒ 模型调用增量必须为 0");
        assert_eq!(first.latex, second.latex, "命中时返回的 LaTeX 必须与首次一致");
        assert_eq!(first.key, second.key);

        // 换一张图 ⇒ 未命中、计数继续增长。没有这一条，上一条可能是"永远 miss"式假绿。
        let other =
            to_latex(&vision, &cache, b"\x89PNG-other", "doc-c.pdf#fig2.png")
                .expect("异图转换");
        assert!(!other.cache_hit);
        assert_eq!(vision.call_count(), 2, "异图应再调一次模型");
    }

    /// 模型回复 → 裸 LaTeX 的清洗（**纯函数**，不发网络请求）。
    ///
    /// 为什么值得单测：卡片侧是 `renderMarkdown("$$" + latex + "$$")`，
    /// 这里漏剥一层，界面上就是 `$$$$x$$$$` 这种公式套公式的乱码；
    /// 而模型"被要求不要围栏"却仍然给围栏是**常态**，不是异常。
    #[test]
    fn parse_latex_reply_strips_fences_and_delimiters() {
        // ① 裸 LaTeX 原样通过
        assert_eq!(parse_latex_reply("x^2 + y^2 = z^2").unwrap(), "x^2 + y^2 = z^2");
        // ② ```latex 围栏（带语言标记）
        assert_eq!(
            parse_latex_reply("```latex\n\\frac{1}{2}\n```").unwrap(),
            "\\frac{1}{2}"
        );
        // ③ 无语言标记的围栏
        assert_eq!(parse_latex_reply("```\na+b\n```").unwrap(), "a+b");
        // ④ 定界符：`$$…$$` 必须先于 `$…$` 剥（先长后短）
        assert_eq!(parse_latex_reply("$$E=mc^2$$").unwrap(), "E=mc^2");
        assert_eq!(parse_latex_reply("$x^2$").unwrap(), "x^2");
        // ⑤ 围栏 + 定界符叠着来（模型最常见的形态）
        assert_eq!(parse_latex_reply("```latex\n$$\\sum_i x_i$$\n```").unwrap(), "\\sum_i x_i");
        // ⑥ 空回复与"图里没公式"都必须**报错**，不能返回空串 ——
        //    空串会被前端 `$$$$` 渲染成一个空公式块，看着"成功了"其实什么都没转。
        assert!(parse_latex_reply("").is_err(), "空回复必须报错");
        assert!(parse_latex_reply("   \n  ").is_err(), "纯空白必须报错");
        assert!(parse_latex_reply("NOT_A_FORMULA").is_err(), "非公式图必须报错");
    }
}
