// KMP 学习区 · 批6：点一下 → 解释卡（L1 命中 → L3 生成 → 复用 card_writer）
//
// ── 本文件要守住的一件事：**"看到解释卡"与"卡进记忆库"是同一个动作** ──────
// 批3~5 把"点得到、渲染得出来"做完了；本批把"点一下"接到**记忆库**上：
//   · L1 命中（同文档同位置 / 跨文档同内容）⇒ 直接返回**记忆库里那张卡**
//     ——用户看到的不是"又一个 AI 回答"，而是**自己已经存过的那张卡**
//     （含 code / status / due）。这是"复用"两个字的全部含义。
//   · L1 未命中 ⇒ L3 生成 ⇒ 走既有 `card_writer` 写卡 ⇒ 返回新 code。
//
// ── L1 为什么必须查两次，且顺序固定（开工指令 §二.1）────────────────────
//   `anchor`   = 位置键（`sha1(docId|blockPath|range|normalizedText)`），**只有学习区卡有**；
//   `text_key` = 内容键（`sha1(normalize(text))`），**所有卡都有**（老卡由批1 迁移补）。
// 只查 `anchor` ⇒ 批1 给 526 张老卡补的 `text_key` 白补，老卡**永远命中不到**，
// 复用率为 0 而界面上完全看不出来（只会表现为"每次都要等模型"）。
// 顺序也不能反：`anchor` 命中即返回 —— 同位置一定比同内容更精确
// （同一段文字在文档里出现两次时，只有 `anchor` 能区分）。
//
// ── 为什么把模型通道与写卡通道都抽成 trait（同批5 `VisionLatex` 的手法）──
// S6-1 要断的是"**命中 L1 ⇒ 模型调用增量 0**"。若入口直接调 `judge_lib::stream_judge`
// 与 `card_writer::global_tx()`，这条断言在单测里就写不出来（要么联网、要么真的落盘），
// 而"有返回"与"命中 L1"在没有计数的情况下**长得一模一样** —— 这正是 S6-1
// 最容易做成假绿的地方（与批5 的 S5-4 同一形态）。
// 抽一层后：生产走真通道，单测/自检走可计数替身，**断言的仍是同一段入口逻辑**。
//
// ── `unit_id` 为什么是自描述串而不是 `anchor_id`（批6 开工前裁定）─────────
// 批4 的 `Unit` 没有全局 id；若把 `unit_id` 取成 `anchor_id`（sha1），
// 后端就**无法从它还原 `Unit`**（摘要不可逆）⇒ 拿不到 `unit.text`，L1/L3 都做不了。
// 所以 `unit_id` 定为 `"<kind>:<start>-<end>"`（如 `"term:128-132"`）：
// 后端据此在**原文纯文本**上按字符区间切出 `Unit`，`block_path` 再由
// `fallback::blocks` + `assign_block_path` 重算 —— 与批4 `coverage::analyze`
// 用的是**同一条归属规则**（`coverage.rs:245`），故 `anchor_id` 逐字节一致。

use crate::card_writer::{self, CardCmd};
use crate::knowledge;
use crate::vault_io;
// ⚠ `Emitter` 必须显式引入：`AppHandle::emit` / `emit_to` 是 trait 方法，
//   不 `use` 就只有"找不到方法"，而报错信息不会提示你缺的是 use。
use tauri::Emitter;
use futures_util::StreamExt;

// ─────────────────────────────────────────────────────────────
// 前后端契约
// ─────────────────────────────────────────────────────────────

/// 解释卡（后端返回体）。字段名经 `camelCase` 序列化后与
/// `src/app/types.ts::ExplainCard` **逐字一致**（改这里必须同步改那里）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainCard {
    /// 体系主键（frontmatter `code`）。L1 命中时是**记忆库里那张卡**的 code。
    pub code: String,
    /// 卡片标题（与 SQLite `knowledge.title` 同源）。
    pub title: String,
    /// 解释正文（markdown；公式按 `$...$` / `$$...$$` 包裹，由批5 的 KaTeX 渲染）。
    ///
    /// 批8 起它只承载**展开后的 `detail` 段**（连续段落）；首屏那一句在 [`Self::short`]。
    pub body_md: String,
    /// 首屏**一句话**（批8 分层展开的 `short` 段）。
    ///
    /// ── 为什么不给前端从 `bodyMd` 自己切 ────────────────────────────────
    /// 切法必须与 `card_writer::build_card_md` 的「三秒区」一致 ——
    /// 同一张卡在记忆库里显示的那句、与阅读页首屏显示的那句，必须是**同一句**。
    /// 两处各切一次，迟早出现"卡片列表写 A、阅读页写 B"的静默分叉。
    ///
    /// L3 = `GeneratedAnswer.short`；L1 = frontmatter `verdict`，缺失时取正文首句。
    pub short: String,
    /// 依据 / 导航目录（批8 的第三段 `citations` 溯源行）。
    ///
    /// L3 = 模型结构化块给的 `index`（2~4 条 ≤18 字短语）；L1 = 卡片正文
    /// `## 要点` 区的条目（卡片文件是唯一真源，frontmatter 里没有这一项）。
    /// 取不到就是空数组（老卡/手改卡本来就可能没有要点区）—— **不是错误**。
    pub citations: Vec<String>,
    /// 卡片种类。**当前只有两个取值**（重构批 1b 把五层抽取链整个删掉之后）：
    /// * `figure` —— 圈选卡（PDF 位图 / HTML 图，有 `image_path`）；
    /// * `text`   —— HTML 文字 / 公式卡（无图）；
    /// 追问卡走 `"ask"`（见 `study_ask` 的构造点）。
    /// ⚠ 字段名保留 `anchor_kind` 是为兼容既有卡片 frontmatter 与前端 `types.ts`。
    pub anchor_kind: String,
    /// 这张卡是**复用**来的还是**本次生成**的：`"l1"` / `"l3"`。
    /// 前端据此区分"这是你存过的卡"与"刚给你生成的卡"。
    pub source: String,
    /// 掌握状态（`了解中` / `已掌握`）。学习区新卡一律以「了解中」起步。
    pub status: String,
    /// 下次复习日（`YYYY-MM-DD`）。**学习区卡默认空串** —— 不写 `due` 行 ⇒ 不进复习队列。
    pub due: String,
    /// 图片来源（批 S4-7）：点中的是**图片单元**时，这里是磁盘上那张图的绝对路径
    /// （内容寻址后的副本）；普通文本单元为 `None`。
    ///
    /// 前端据此在卡片上显示"图片来源"，也是下一批「识别图中的公式」按钮的入参 ——
    /// 批 8.5 实测该入参在全链路**没有任何生产者**，本字段就是那个生产者。
    pub image_path: Option<String>,
    /// 这张卡在去重体系里的**位置键**（`anchor` / `region_anchor_id[_poly]` 的产物）。
    ///
    /// ── 为什么要把后端算的键**回传**给前端（重构步骤 4）──────────────────
    /// 套索出卡后，前端要把这次圈选存进侧车的 `lassos[]`，并回填它的 `cardAnchor`。
    /// 这个锚点必须是**后端算的那一个**（`sha1(doc|page|poly:...)`）——
    /// 前端自己再算一遍 = 同一份键两套实现，一旦哈希口径漂移，回填的锚点
    /// 与后端 L1 用的锚点就**不是同一个**（症状只是"下次点同一处又生成一张卡"）。
    /// ⇒ 由后端回传，前端只负责存。
    pub anchor: Option<String>,
}

// ─────────────────────────────────────────────────────────────
// 回答生成的结果 DTO
// ─────────────────────────────────────────────────────────────
//
// ⚠ 批 1b：生产它的两条**点读**通道（`AnswerGen` / `JudgeAnswerGen`，入参是
//   `anchor::Unit`）随锚点链一并删除；本结构**保留** —— 追问（`AskGen`）与
//   区域解释（`RegionVision`）两条仍在的链都以它为产物。

/// 生成结果。
#[derive(Debug, Clone, Default)]
pub struct GeneratedAnswer {
    /// 一句话结论（进 frontmatter `verdict`，必须短）。
    pub short: String,
    /// 讲解正文（进卡片正文，也是 SQLite `knowledge.body_md`）。
    pub detail: String,
    /// 要点（进卡片「要点」区，也是 `knowledge` 的索引来源）。
    pub citations: Vec<String>,
    /// 模型给出的**结构化建议块**（`card_domain` / `terms` / `index` / …）。
    ///
 /// ★ 2026-10-23（/ m00184）：平板圈选出来的卡在图谱里**全是「未分类」**。
    ///   根因就在这个结构上 —— 它原来只有 `short` / `detail` / `citations` 三个格子，
    ///   而三条生产实现解析出 `AiSuggestions` 后**只取了 `index`**（喂给 `citations`），
    ///   `card_domain`（学科）与 `terms`（关键词）当场被丢掉。
    ///   于是 `region_explain_core` / `study_ask` 手里根本没有这两样东西可写库，
    ///   `knowledge.domains` 恒为空 ⇒ 图谱只能把它们塞进「未分类」桶。
    ///
    /// 为什么存整个 `AiSuggestions` 而不是拆成 `terms` + `card_domain` 两个字段：
    ///   Windows 那条主路径（`lib.rs` 的流式判读链）拿的就是 `answer_struct.as_ref()`，
    ///   派生概念卡也直接收 `Option<&AiSuggestions>`（`concept::spawn_term_cards`）。
    ///   拆开就等于"同一个模型产物在两条链上各存一份形状"，必然漂移 —— 本项目反复踩过。
    ///
    /// 空 = 模型没给（**不许编**）：写库那一步会把空当"未分类"处理，绝不猜一个最近的顶上。
    pub sugg: Option<kmp_judge::AiSuggestions>,
}

// ─────────────────────────────────────────────────────────────
// 追问回答生成通道（批8）
// ─────────────────────────────────────────────────────────────

/// 追问的回答生成通道。
///
/// ── 为什么追问**不**与点读共用一条生成通道 ───────────────────────────
/// （批 1b 之前那条通道叫 `AnswerGen`，已随锚点链删除；这里保留结论。）
/// 点读的入参是 `Unit`（原文里的一段区间），它的产物会被写卡通道写成一张带
/// `anchor` / `doc_ref` 的学习区卡 —— 那是"原文即界面"
/// 的延伸。追问不是原文里的某一处：它没有区间、没有 `doc_ref`，硬塞进那条通道
/// 就得为它伪造一个 `Unit`（假的 start/end）⇒ 卡片会带上一个**指向别处的锚点**，
/// 症状是"追问卡在阅读页上占掉了某段原文的位置"。两个通道，两种来源，不合并。
pub trait AskGen {
    /// `question` = 用户追问；`context` = 卡片正文（**卡片即上下文**）。
    fn answer(&self, question: &str, context: &str) -> Result<GeneratedAnswer, String>;
}

/// 生产实现：复用判读已有的 provider 通道（同点读通道（批 1b 已删）当初的两条理由：
/// 一次性完整回答才能写卡；流式入口在 async 命令里 `block_on` 会撞上"运行时不嵌套"）。
pub struct JudgeAskGen;

impl AskGen for JudgeAskGen {
    fn answer(&self, question: &str, context: &str) -> Result<GeneratedAnswer, String> {
        // 「回答类设置」在这里读一次（包 4）。此前这里一个字节都不读设置，
        // 症状是「电脑上改了回答风格/引用力度/重试次数/联网检索，平板回答一字不变」。
        let tune = AnswerTune::from_settings();
        let prompt = ask_prompt_tuned(question, context, &tune);
        let raw = ask_with_retry(&prompt, tune.retries())?;
        // 与 L3 同处理：剥离结构化建议块，正文不带 JSON 污染。
        let (clean, sugg) = kmp_judge::parse_ai_suggestions(&raw);
        let detail = if clean.trim().is_empty() { raw.trim().to_string() } else { clean };
        if detail.trim().is_empty() {
            return Err("模型未返回有效回答（回复为空）".into());
        }
        // 先把 index 取出来再判空，避免 `sugg` 被 move 掉。
        let citations = sugg.as_ref().map(|s| s.index.clone()).unwrap_or_default();
        Ok(GeneratedAnswer {
            short: first_sentence(&detail),
            detail,
            citations,
            sugg,
        })
    }
}

/// 「回答类」设置项的**唯一读取点**（2026-11-20 · 包 4）。
///
/// ── 为什么必须有它（这是本次修的一个真 bug）──────────────────────────────
/// 此前 `study/explain.rs` 里 `settings::` **零命中** —— 也就是说：
/// 「回答风格」「自定义模板」「引用背景的力度」「判读重试次数」「联网检索」
/// 这五样设置，在学习区 / 平板圈选这条链上**一个字节都不读**。
/// 症状：在电脑端主对话里改这些设置，回答立刻变；在平板上改，回答一字不变，
/// 而**界面上没有任何提示** —— 用户只会觉得"平板上的回答比电脑上差"。
/// 这不是平台能力差异，是**漏了接线**。
///
/// ── 为什么做成一个结构而不是四个散装参数 ─────────────────────────────────
/// 五个值必须"同一次读、同一份快照"：若每处各读一次设置，圈选进行中用户去改设置
/// 就会出现「prompt 用新版、重试次数用旧版」这种半新半旧的状态，
/// 与 `capture.rs:1121`「起笔那一刻读一次 lasso_mode」是同一条纪律。
///
/// ── 为什么 `Default` 必须是"什么都不改"──────────────────────────────────
/// 自检里 `ask_prompt(q, ctx)` 与面板 prompt 做**逐字节相等**断言
/// （`ask_prompt_reuses_the_shared_answer_style_spec`）。若 `Default` 也去读设置，
/// 那条断言会随用户设置漂移而红 —— 那不是它要断的东西。
/// ⇒ `Default` = 全 None（不改 prompt 一个字节）；只有 `from_settings()` 才填真值。
#[derive(Clone, Default)]
pub(crate) struct AnswerTune {
    /// `prompt_variant`。`None` = 不改（保持 `PromptVariant` 的默认值）。
    variant: Option<kmp_judge::PromptVariant>,
    /// `prompt_custom`。`None` = 不改。
    custom: Option<String>,
    /// `answer_bg_link`。`None` = 不改。
    bg_link: Option<kmp_judge::BgLink>,
    /// `judge_retries` 归一后的尝试次数（1..=5；`Default` 用 1 = 不重试）。
    retries: usize,
    /// 是否做联网检索（`search_enabled`）。`Default` = 不做。
    search: bool,
}

impl AnswerTune {
    /// 从设置里读一次快照（五个值一起读，见结构体注释）。
    pub(crate) fn from_settings() -> Self {
        // `judge_retries` 的归一与 `mainchat.rs:225-230` 逐字一致：
        // `as_u64` → `clamp(1,5)` → 默认 3。两处口径不同会让"同一台机器上
        // 主对话重试 3 次、学习区重试 1 次"，而用户看到的只是"这边更容易失败"。
        let retries = crate::settings::load_settings()
            .ok()
            .and_then(|m| m.get("judge_retries").cloned())
            .and_then(|v| v.as_u64())
            .map(|n| (n as usize).clamp(1, 5))
            .unwrap_or(3);
        // `prompt_custom` 空串按"没填"处理（不传 Some("")，否则 prompt 里会出现
        // 一段空的自定义规范，模型看到的是"规范为空"而不是"没有规范"）。
        let custom_raw = crate::settings::prompt_custom();
        let custom = if custom_raw.trim().is_empty() {
            None
        } else {
            Some(custom_raw)
        };
        Self {
            variant: Some(kmp_judge::PromptVariant::from_setting(
                &crate::settings::prompt_variant(),
            )),
            custom,
            bg_link: Some(crate::settings::answer_bg_link()),
            retries,
            // `search_enabled` 没有独立的 getter（它只在 `websearch::resolve_cfg()`
            // 里被读一次）。这里判「总开关是否关掉」而不是「是否可完全就绪」：
            // 开关开着但 API Key 没填，也要走一次 `run_search` —— 它会带
            // `path="not_configured"` 与具体原因回来，被下面那条 log 如实记下。
            // 若在这里就吞掉，用户会以为"开了联网却一次都没搜"，无从判断是没配好还是没生效。
            search: !matches!(crate::websearch::resolve_cfg(), crate::websearch::CfgState::Disabled),
        }
    }

    /// 重试次数（1..=5）。`Default` 是 1（不重试）。
    pub(crate) fn retries(&self) -> usize {
        self.retries.max(1)
    }

    /// 把设置灌进 prompt 输入包；`search_text` 非空且设置允许时顺带做一次联网检索。
    ///
    /// 联网材料**追加**进 `background` 而不是覆盖：`study_ask` 的 `background`
    /// 是「这张卡的正文」（卡片即上下文），覆盖掉等于让回答失去上下文 ——
    /// 那是比"没有联网"严重得多的降级。
    pub(crate) fn apply(&self, pkt: &mut kmp_judge::JudgeContextPacket, search_text: Option<&str>) {
        if let Some(v) = self.variant {
            pkt.prompt_variant = v;
        }
        if let Some(c) = &self.custom {
            pkt.prompt_custom = Some(c.clone());
        }
        if let Some(b) = self.bg_link {
            pkt.bg_link = b;
        }
        if !self.search {
            return;
        }
        let Some(text) = search_text else { return };
        let q = crate::websearch::extract_query(text, None);
        if q.trim().is_empty() {
            return;
        }
        let out = crate::websearch::run_search(&q);
        if out.path == "disabled" {
            return;
        }
        let Some(block) = out.block else {
            crate::log(&format!(
                "[STUDY][search] 本次未联网（{}）query={}",
                out.reason,
                q.chars().take(40).collect::<String>()
            ));
            return;
        };
        crate::log(&format!(
            "[STUDY][search] 已联网检索 · {} 条来源 · path={} query={}",
            out.snippets.len(),
            out.path,
            q.chars().take(40).collect::<String>()
        ));
        pkt.background = Some(match pkt.background.take() {
            Some(own) if !own.trim().is_empty() => format!("{block}\n\n{own}"),
            _ => block,
        });
    }
}

/// 一次模型调用 → 失败按「判读重试次数」退避重试（包 4）。
///
/// ── 与 `mainchat.rs:236-290` 的差别（**故意的**）──────────────────────────
/// 主对话是**流式**，能看见「一个 token 都没出来」这个中间状态，所以它的重试判据是
/// `first_token_ms.is_none()`。追问（`AskGen`）是**一次性完整调用**，
/// 中间没有可观测状态 ⇒ 只能按「这次调用整个失败了」来重试。
/// 这带来一个已知代价：如果模型已经写了一半才断，重试会把那半截丢掉重来 ——
/// 但一次性调用本来就拿不到半截（`openai_complete` 要么返回整体、要么 Err），
/// 所以实际不损失内容。
///
/// ── 什么时候**不**重试 ─────────────────────────────────────────────────
/// `classify_err` 判定为 `Permanent`（401/403/模型名错/上下文超限这类）时立刻放弃：
/// 重试 5 次只会让用户多等十几秒，然后拿到同一条错误。
fn ask_with_retry(prompt: &str, max_tries: usize) -> Result<String, String> {
    let tries = max_tries.max(1);
    let mut last_err = String::new();
    for attempt in 1..=tries {
        let r = if kmp_judge::is_api_mode() {
            kmp_judge::openai_complete(prompt, &kmp_judge::OpenAICfg::default(), None)
        } else {
            kmp_judge::ollama_complete(prompt, &kmp_judge::OllamaCfg::default())
        };
        match r {
            Ok(raw) => return Ok(raw),
            Err(e) => {
                last_err = e;
                if kmp_judge::classify_err(&last_err) == kmp_judge::ErrClass::Permanent {
                    break;
                }
                if attempt >= tries {
                    break;
                }
                let wait = kmp_judge::backoff_ms(attempt);
                crate::log(&format!(
                    "[STUDY][ask][retry] attempt={attempt}/{tries} 等待 {wait}ms 原因={last_err}"
                ));
                std::thread::sleep(std::time::Duration::from_millis(wait));
            }
        }
    }
    Err(last_err)
}

/// 视觉判读的 prompt（**两个入口唯一共用点**：`JudgeRegionVision` 与 `StreamingRegionVision`）。
///
/// ── 为什么要抽出来（包 4 顺手修的一个隐患）────────────────────────────────
/// 此前两个实现各拼一份同构的 `JudgeContextPacket`，靠注释「必须逐字同源」维持。
/// 包 4 要给两边都加设置项，若继续各拼一份，**下一次改动必然漂移**，
/// 而漂移的症状是"同一块图，学习区与跨应用圈选给出的回答不一样"，极难归因。
/// 抽成一个函数后，"同源"变成编译期保证而不是注释承诺。
///
/// 视觉通道的 `search_text` 传 `None`：圈到的是图，没有可靠文字可检索 ——
/// 拿 `REGION_FOCUS_TEXT` 那句固定说明去搜只会污染 background。
fn region_vision_prompt(tune: &AnswerTune) -> String {
    let mut pkt = kmp_judge::JudgeContextPacket {
        focus: Some(kmp_judge::FocusInfo {
            selected_text: Some(REGION_FOCUS_TEXT.to_string()),
            ..Default::default()
        }),
        // i18n §10.4：判读 prompt 第 9 条按界面语言注入（见 settings::ui_locale）
        locale: crate::settings::ui_locale(),
        ..Default::default()
    };
    tune.apply(&mut pkt, None);
    kmp_judge::model_stream_prompt(&pkt, &[])
}

/// 视觉判读的一次调用 + 退避重试（与 `ask_with_retry` 同一套判据）。
///
/// 单独一份而不是复用一个泛型：视觉调用只有 `openai_complete`
/// （`ollama_complete` 不支持 image_data_url，这是判读 crate 的既有边界），
/// 硬塞进 `ask_with_retry` 会引入一个永远走不到的分支。
fn vision_with_retry(
    prompt: &str,
    data_url: Option<&str>,
    max_tries: usize,
) -> Result<String, String> {
    let tries = max_tries.max(1);
    let mut last_err = String::new();
    for attempt in 1..=tries {
        match kmp_judge::openai_complete(prompt, &kmp_judge::OpenAICfg::default(), data_url) {
            Ok(raw) => return Ok(raw),
            Err(e) => {
                last_err = e;
                if kmp_judge::classify_err(&last_err) == kmp_judge::ErrClass::Permanent {
                    break;
                }
                if attempt >= tries {
                    break;
                }
                let wait = kmp_judge::backoff_ms(attempt);
                crate::log(&format!(
                    "[STUDY][vision][retry] attempt={attempt}/{tries} 等待 {wait}ms 原因={last_err}"
                ));
                std::thread::sleep(std::time::Duration::from_millis(wait));
            }
        }
    }
    Err(last_err)
}

/// 追问 prompt 的**唯一组装点**（批8）。
///
/// ── 为什么抽成纯函数（不留在 `JudgeAskGen` 里）────────────────────────────
/// G2 ① 要断的是"追问回答沿用 `ANSWER_STYLE_SPEC`（首句定调 → 一段连续详述 → 依据）"。
/// 真答案要一次模型调用（自检禁止联网），**能离线断的就是"prompt 里有没有那份规范"**。
/// 组装逻辑若埋在一个必须联网的实现里，这条断言只能靠"读代码"证明 —— 抽出来后
/// 它是一段可执行的判据，且规范一旦被删/被换成第二份措辞，断言当场变红。
///
/// ── 分工（别搞混）────────────────────────────────────────────────────
/// **问题**走 `focus.selected_text`，**卡片正文**走 `background`。
/// 反过来的后果是 prompt 把卡片正文当成"被圈选的那段"，于是首句定调去复述卡片
/// 而不是回答问题 —— 而 `ANSWER_STYLE_SPEC` 第 1 条要求的正是"主语是问题里的那个东西"。
///
/// `history` 末条为 `user` ⇒ 走**追问**模板（`PromptKind::Ask`），与面板追问同源；
/// 同源是硬要求：两处各写一份模板，`ANSWER_STYLE_SPEC` 第 12 条（公式要包 `$`）这类
/// 细节必然漂移，而漂移的症状是"卡片上公式显示成一行代码"。
pub(crate) fn ask_prompt(question: &str, context: &str) -> String {
    ask_prompt_tuned(question, context, &AnswerTune::default())
}

/// 带「回答类设置」的追问 prompt。`ask_prompt` 是它的默认档（`AnswerTune::default()`）。
///
/// ── 为什么保留 `ask_prompt` 而不是让所有调用点都传 tune ──────────────────
/// 自检 `ask_prompt_reuses_the_shared_answer_style_spec` 直接拿 `ask_prompt(q, ctx)`
/// 与面板 prompt 做逐字节相等断言。若把它改成需要传参，那条断言就被迫写
/// `AnswerTune::default()`，语义上没问题、但会让后来的人以为"要自己造一个默认值"。
/// 保留零参入口 = 默认档是**唯一自然的那条路**。
pub(crate) fn ask_prompt_tuned(question: &str, context: &str, tune: &AnswerTune) -> String {
    let mut pkt = ask_pkt(question, context);
    // 追问的检索词就是用户问的那句（与 `mainchat.rs` 同口径）。
    tune.apply(&mut pkt, Some(question));
    kmp_judge::model_stream_prompt(&pkt, &[("user".to_string(), question.to_string())])
}

/// 追问的 prompt 输入包（**不含**「回答类设置」）。
fn ask_pkt(question: &str, context: &str) -> kmp_judge::JudgeContextPacket {
    kmp_judge::JudgeContextPacket {
        focus: Some(kmp_judge::FocusInfo {
            selected_text: Some(question.trim().to_string()),
            ..Default::default()
        }),
        background: {
            let c = context.trim();
            if c.is_empty() {
                None
            } else {
                Some(c.to_string())
            }
        },
 // ★ 2026-10-23（「待定1：要补」）：追问卡也要能进图谱分类。
        //   追问走的是 `PromptKind::Ask` 分支，那条分支里 `want_card_meta` 是
        //   「要不要附带学科/关键词清单」的唯一开关（默认 false ⇒ 模型不返回这两项，
        //   下游就算接了也只会写空数组）。圈选/视觉链走 `First` 分支，本来就带这块。
        //   ⚠ 打开后 prompt 会长一截（`judge` 里有预算阶梯测试盯着），
        //     若将来顶到 `PROMPT_MAX_CHARS` 会先丢联网材料、再压历史轮数。
        want_card_meta: true,
        // i18n §10.4：判读 prompt 第 9 条按界面语言注入（见 settings::ui_locale）
        locale: crate::settings::ui_locale(),
        ..Default::default()
    }
}

/// 取首句作为"一句话结论"。
///
/// 与 `card_writer::build_card_md` 的 `lead_block` 同一口径（按 `。！？\n` 切首句）：
/// 两处若用不同的切法，卡片顶部「一句话结论」与 frontmatter `verdict` 会不一致。
fn first_sentence(text: &str) -> String {
    let t = text.trim();
    let first = t.split(['。', '！', '？', '\n']).next().unwrap_or("").trim();
    let base = if first.is_empty() { t } else { first };
    base.chars().take(80).collect()
}

/// 从生成结果里取出「要写进卡的关键词与学科」，喂给 `mainchat::apply_model_meta`。
///
/// ── 为什么单独抽一步（而不是在两处各写一遍 match）────────────────────────
/// `region_explain_core` 与 `study_ask` 都要这一步，而它正是 2026-10-23 那个
/// 「平板圈选全是未分类」缺陷的**接缝**：模型给了、结构里存了，却没被交到写库那一步。
/// 抽成纯函数 ⇒ 可以用一条离线断言钉住"模型给了就一定要交给写库"，
/// 不必连模型、不必建卡文件。
///
/// 返回 `None` 而不是空 Vec：语义是「模型没给」（与 `Some(vec![])`「模型给了但为空」
/// 区分开）—— 虽然 `apply_model_meta` 对两者的处理都落到未分类，但把"没给"写成
/// `None` 才能让日志的「来源」三档说真话。
fn card_meta_of(ans: &GeneratedAnswer) -> (Option<Vec<String>>, Option<String>) {
    match ans.sugg.as_ref() {
        Some(s) => (
            Some(s.terms.iter().map(|t| t.term.clone()).collect::<Vec<_>>()),
            Some(s.card_domain.clone()),
        ),
        None => (None, None),
    }
}

/// 追问卡拿不到学科时，**继承它挂靠的那张主卡的学科**。
///
/// ── 为什么需要这一步（2026-10-23 · 拍板「A」）───────────────
/// 追问走的是 `PromptKind::Ask` 分支。即便 `ask_prompt` 已打开 `want_card_meta`，
/// 模型**仍然会时不时不吐那块 JSON**（真机实测：同一台设备、同一条链路，
/// 圈选十次十次都吐，追问两次两次都没吐）。症状与缺陷本身一样安静：
/// 卡照出、正文照显示，只有 `knowledge.domains` 空着 ⇒ 图谱里「未分类」。
///
/// 反复加强 prompt 只能提高概率、治不了根，而且那份措辞 Windows 也在用，
/// 改动是连带的。真正稳的做法是**从结构上兜住**：一张追问卡必然挂在某张卡下面
/// （`root` = 链根），「我刚才在问的那个东西属于哪个学科」这件事主卡早就知道。
/// ⇒ 主卡有学科就抄过来，主卡也没有就不抄。
///
/// ── 三条边界（都是有意为之，不要"顺手"改掉）──────────────────────────────
/// · **只抄学科，不抄关键词**：关键词是「这张卡实际讲了哪些词」，追问讲的词
///   与主卡不同，抄过来就是编造；何况老卡的 `keywords` 里还有 `["图片区域"]`
///   这类自指垃圾（2026-10-23 真机库里 id 1-5 就是），抄了只会污染新数据。
/// · **主卡自己也没有 ⇒ 不抄**：宁可「未分类」也不猜一个最近的顶上（master 定的一贯口径，
///   错的比缺的难发现得多）。
/// · **只有拿不到时才抄**：模型已经给出了学科就以它为准，继承不覆盖。
///
/// ── 为什么抽成独立函数 ────────────────────────────────────────────────────
/// 与 `card_meta_of` 同一理由：这是可离线断言的规则，不必连模型、不必建卡文件。
/// 抽出来后测试能直接造一个内存库、插两张卡，把三条边界一条条钉住。
fn inherit_domain_from_mother(db: &crate::db::Db, kid: i64, root: i64, tag: &str) {
    // 链根就是自己（不去重命中时必须能走到这里）：没有"母卡"可抄。
    if kid == root {
        return;
    }
    // 锁只在读两列时持有，下面 `set_domains` 会自己再取一次锁（parking_lot 的
    // Mutex 不可重入 ⇒ 必须先把读锁放掉，否则同线程自锁）
    let (own, mother) = {
        let conn = db.conn.lock();
        (
            knowledge::get_domains(&conn, kid),
            knowledge::get_domains(&conn, root),
        )
    };
    if !own.is_empty() {
        // 模型已经给出学科 ⇒ 以它为准，不覆盖
        return;
    }
    if mother.is_empty() {
        crate::log(&format!(
            "{tag} 学科继承跳过 kid={kid} from={root} —— 母卡自己也没有学科（宁可未分类也不猜）"
        ));
        return;
    }
    match knowledge::set_domains(db, kid, &mother) {
        Ok(()) => crate::log(&format!(
            "{tag} 学科继承 kid={kid} from={root} domains={mother:?} 来源=母卡"
        )),
        // 继承失败只记日志：卡已经出好了，退化成「未分类」不影响用户读卡
        Err(e) => crate::log(&format!("{tag} 学科继承失败 kid={kid} from={root} err={e}")),
    }
}

/// 把卡片正文切成「连续正文」与「要点条目」两段 —— 批8 分层的**唯一实现**。
///
/// ── 为什么必须由后端切、且只有这一处（批8）──────────────────────────────
/// S8-1 要求"展开后 `detail` 是**连续段落**"，而卡片正文按既有口径把要点写成
/// `## 要点`（卡片文件）/ `### 要点`（DB `body_md`）的**分点列表**。若原样返回：
///   ① 展开区里是一串分点 ⇒ `bullet_rate()` 判据当场不达标；
///   ② 同一批要点在展开区与溯源行里**各显示一遍**（用户看到两份）。
/// 于是"正文去掉要点区"这一步必须发生**一次**：前端自己切 = 两处各留一套
/// （`types.ts::ExplainCard.bodyMd` 已写明"分层由**后端**切好，前端不自己切"）。
///
/// 返回 `(连续正文, 要点条目)`：两者都保留 —— 要点没有丢，只是从展开区搬到了溯源行。
fn split_citations(body: &str) -> (String, Vec<String>) {
    let mut prose: Vec<&str> = Vec::new();
    let mut cites: Vec<String> = Vec::new();
    let mut in_section = false;
    let mut saw_item = false;
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with('#') {
            // 进入 / 离开「要点」区：标题文本去 `#` 与空白后必须**恰好**是 `要点`，
            // 避免把 `## 要点补充说明` 之类误当成要点区。
            in_section = t.trim_start_matches('#').trim() == "要点";
            if !in_section {
                prose.push(line);
            }
            continue;
        }
        if !in_section {
            prose.push(line);
            continue;
        }
        // ⚠ 标题与条目之间**必有一个空行**（`build_card_md` 写的是 `## 要点\n\n- …`）：
        //   所以空行**不能**直接结束本区 —— 那样一条都读不到，且症状是"溯源行永远空"
        //   而看不出原因。结束条件是"**已经读到过条目之后**再遇空行"（见下）。
        if let Some(item) = t.strip_prefix("- ") {
            let item = item.trim();
            if !item.is_empty() {
                cites.push(item.to_string());
                saw_item = true;
            }
        } else if t.is_empty() && saw_item {
            // 条目之后的空行 = 本区结束（`build_card_md` 的要点段以 `\n\n` 收尾）。
            in_section = false;
        }
        // 其余行（比如紧邻标题的那个空行）忽略，继续待在区内。
    }
    (prose.join("\n").trim().to_string(), cites)
}

// ─────────────────────────────────────────────────────────────
// 写卡通道（可注入）
// ─────────────────────────────────────────────────────────────

/// 写卡通道。生产 = `GlobalCardSink`（`card_writer` 全局通道）；
/// 单测/自检 = 捕获替身（断言"命中 L1 时**根本没投递**"）。
///
/// 返回 `false` = 通道未就绪（写卡线程还没起来）。调用方**只记日志、不阻断** ——
/// 落库已经成功，卡片的 .md 稍后可由批9 的补写路径补上，不能因此让用户看不到解释。
pub trait CardSink {
    fn send(&self, cmd: CardCmd) -> bool;
}

/// 生产实现：把 `CardCmd` 投给既有写卡线程（**唯一写卡入口**，不另起一套写 md）。
pub struct GlobalCardSink;

impl CardSink for GlobalCardSink {
    fn send(&self, cmd: CardCmd) -> bool {
        match card_writer::global_tx() {
            Some(tx) => tx.send(cmd).is_ok(),
            None => false,
        }
    }
}

// ─────────────────────────────────────────────────────────────
// S4-7b · 绘制块（PDF 上"画出来"的那一块）→ 解释卡
// ─────────────────────────────────────────────────────────────
//
// 与点读单元（`explain_core`）的**根本差别**：单元有字，区域**没有字**。
// 于是：① 它的 `anchor`/`text_key` 不能从文本派生；② L3 必须走**视觉**通道；
// ③ 卡片的 `evidence_text` 没有"原文依据"可填（必须诚实处理，见 `study_region_card_cmd`）。

/// 区域解释的**焦点说明**。
///
/// 为什么不是把 region 的坐标拼进去：提示词里的"焦点"是给模型看的语境。
/// 坐标对模型毫无意义（它看到的是裁好的那张图），反而会诱导它去"描述坐标"。
/// 这一句只做一件事：**如实告诉它没有文字可用**，免得它去编一段原文。
const REGION_FOCUS_TEXT: &str =
    "（这是一块图片区域：原文里没有与它对应的文字，请只根据图本身解释它。）";

/// 「看一块图并解释它」的通道（S4-7b · 阶段 C）。
pub trait RegionVision {
    /// `png_path`：**已落盘**的图（视觉通道要读真实文件做缩放 + 编码）。
    fn explain(&self, png_path: &str) -> Result<GeneratedAnswer, String>;
}

/// 生产实现：复用既有视觉通道（`png_path_to_vision_data_url` + `openai_complete`）。
///
/// 与 `formula::JudgeVisionLatex` 同构：**不新起 HTTP 路径**，共用那套已经踩过坑的
/// 客户端（禁环境变量代理、连接/整体分开计时、`thinking: disabled`）。
/// 差别只在 prompt 与"洗回复"的方式（这里复用 `parse_ai_suggestions`，与点读同款）。
pub struct JudgeRegionVision;

impl RegionVision for JudgeRegionVision {
    fn explain(&self, png_path: &str) -> Result<GeneratedAnswer, String> {
        if !kmp_judge::judge_vision_enabled() {
            return Err("视觉判读已关闭（settings.judge_vision_enabled=false），无法解释这块图".into());
        }
        let (data_url, _len) = kmp_judge::png_path_to_vision_data_url(png_path)?;
        // 与 `StreamingRegionVision` 同源：两个入口都调 `region_vision_prompt()`。
        let tune = AnswerTune::from_settings();
        let prompt = region_vision_prompt(&tune);
        // 重试：视觉调用同样是"要么整体、要么 Err"，用同一份退避逻辑。
        let raw = vision_with_retry(&prompt, Some(&data_url), tune.retries())?;
        let (clean, sugg) = kmp_judge::parse_ai_suggestions(&raw);
        let detail = if clean.trim().is_empty() { raw.trim().to_string() } else { clean };
        if detail.trim().is_empty() {
            return Err("模型未返回有效讲解（回复为空）".into());
        }
        Ok(GeneratedAnswer {
            short: first_sentence(&detail),
            detail,
            citations: sugg.as_ref().map(|s| s.index.clone()).unwrap_or_default(),
            sugg,
        })
    }
}

/// 逐字流版：**边判读边往会话小窗推字**（平板跨应用圈选用）。
///
/// ── 为什么要这条（master 2026-10-21 原话）──────────────────────────────
/// 「单击悬浮球出现的会话框里没有刚刚圈选的内容与回答，圈选完弹出的是主界面，
///   与桌面端完全不一样」。桌面端圈完选弹的是**会话小窗**、判读内容**逐字吐**进去；
/// 第 4 步 4c 的初版是把主界面拉到前台 + 飘一条提示条 —— 两回事。
///
/// ── 与 `JudgeRegionVision` 的关系 ────────────────────────────────────
/// prompt / 视觉通道 / 洗回复**完全同一套**（同一个 `REGION_FOCUS_TEXT`、
/// 同一个 `png_path_to_vision_data_url`、同一个 `parse_ai_suggestions`），
/// 唯一差别是「一次性拿整段」换成「逐块拿 + 逐块 emit」。
/// ⇒ 两条路的判读质量不可能不同（差异只可能来自模型本身的非确定性）。
///
/// ── 为什么可以 `block_on` ────────────────────────────────────────────
/// 本函数只在**后台线程**里被调用（`capture_region_explain` 起的那条，
/// 见该命令注释「为什么必须另起线程」）。tokio 的 `block_on` 在非 runtime
/// 工作线程上调用是安全的；若在主线程调则会阻塞界面，所以调用点做了隔离。
struct StreamingRegionVision {
    app: tauri::AppHandle,
}

impl RegionVision for StreamingRegionVision {
    fn explain(&self, png_path: &str) -> Result<GeneratedAnswer, String> {
        if !kmp_judge::judge_vision_enabled() {
            return Err("视觉判读已关闭（settings.judge_vision_enabled=false），无法解释这块图".into());
        }
        let (data_url, _len) = kmp_judge::png_path_to_vision_data_url(png_path)?;
        // ⚠ prompt 的构造必须与 `JudgeRegionVision` **逐字同源** ——
        //   否则同一块图在「学习区」与「跨应用圈选」两个入口下会拿到不同质量的回答，
        //   而用户只会觉得"平板上的回答比电脑上差"，无从归因。
        //   包 4 之后「同源」的做法是两个都调 `region_vision_prompt()`，不再各拼一份。
        let tune = AnswerTune::from_settings();
        let prompt = region_vision_prompt(&tune);

        // 逐字流：边收边 emit（与桌面端 `run_popup_stream` 同一套事件名与分片契约）。
        let app = self.app.clone();
        let mut full = String::new();
        let mut error_text: Option<String> = None;
        let mut got_done = false;
        let mut chunk_count = 0usize;
        let t0 = std::time::Instant::now();
        let first_token = std::sync::Arc::new(std::sync::Mutex::new(None::<u64>));

        // ── 退避重试（包 4 补的；此前这条流式路径**一次都不重试**）──────────
        // 判据与 `mainchat.rs:222` 那句注释同口径：**只在一个 token 都没出来时重试**。
        // `chunk_count == 0` 意味着界面上一个字都没画出来，重试对用户不可见；
        // 一旦已有正文再重试，界面会出现"写了一半突然重来"，比失败更糟。
        let max_tries = tune.retries();
        'retry: for attempt in 1..=max_tries {
            full.clear();
            error_text = None;
            got_done = false;
            chunk_count = 0;

            crate::kmp_runtime().block_on(async {
                let mut stream = kmp_judge::stream_judge(prompt.clone(), Some(data_url.clone())).await;
                while let Some(chunk) = stream.next().await {
                    // P0-A 契约（与 `run_popup_stream` 同款）：错误分片单独归档，**绝不进 full**。
                    // 不这么做的话「连接失败」那段错误文本会被当作模型答案写进卡片正文。
                    if chunk.is_error {
                        error_text = Some(chunk.text.clone());
                    } else if chunk_counts_as_answer(&chunk) {
                        chunk_count += 1;
                        if let Ok(mut g) = first_token.lock() {
                            if g.is_none() && !chunk.text.is_empty() {
                                *g = Some(t0.elapsed().as_millis() as u64);
                            }
                        }
                        full.push_str(&chunk.text);
                    }
                    if chunk.done {
                        got_done = true;
                        let _ = app.emit(
                            "popup-chunk",
                            &kmp_judge::StringChunk {
                                text: chunk.text,
                                done: true,
                                source: Some("vision".to_string()),
                                is_error: chunk.is_error,
                            },
                        );
                        break;
                    }
                    if let Err(e) = app.emit("popup-chunk", &chunk) {
                        crate::log(&format!("[CAPTURE][stream] emit 失败: {e}"));
                    }
                }
            });

            if got_done && !full.trim().is_empty() {
                break 'retry;
            }
            if chunk_count > 0 {
                // 已经出过正文 ⇒ 不重试（见上面那段注释）。
                break 'retry;
            }
            if let Some(e) = &error_text {
                if kmp_judge::classify_err(e) == kmp_judge::ErrClass::Permanent {
                    break 'retry;
                }
            }
            if attempt >= max_tries {
                break 'retry;
            }
            let wait = kmp_judge::backoff_ms(attempt);
            crate::log(&format!(
                "[CAPTURE][stream][retry] attempt={attempt}/{max_tries} 等待 {wait}ms 原因={}",
                error_text.as_deref().unwrap_or("没收到结束标记")
            ));
            std::thread::sleep(std::time::Duration::from_millis(wait));
        }

        crate::log(&format!(
            "[CAPTURE][stream] total_ms={} first_token_ms={:?} chunks={} chars={} error={}",
            t0.elapsed().as_millis(),
            first_token.lock().ok().and_then(|g| *g),
            chunk_count,
            full.chars().count(),
            error_text.as_deref().unwrap_or("none")
        ));

        // 失败必须**可见且不写卡**（与学习区同步路径同一口径）。
        if let Some(e) = error_text {
            return Err(format!("判读失败：{e}"));
        }
        if !got_done {
            return Err("判读失败：流式连接中途断开（没有收到结束标记）".into());
        }
        let (clean, sugg) = kmp_judge::parse_ai_suggestions(&full);
        let detail = if clean.trim().is_empty() { full.trim().to_string() } else { clean };
        if detail.trim().is_empty() {
            return Err("模型未返回有效讲解（回复为空）".into());
        }
        Ok(GeneratedAnswer {
            short: first_sentence(&detail),
            detail,
            citations: sugg.as_ref().map(|s| s.index.clone()).unwrap_or_default(),
            sugg,
        })
    }
}

/// 流式分片是否算"答案正文"（与 `lib.rs` 的同名判定同源）。
///
/// 单独写一份而不是 `use crate::chunk_counts_as_answer`：那函数在 `lib.rs` 里是
/// 私有的（`fn` 不带 `pub`），跨模块引用会逼着把它提成 `pub(crate)` ——
/// 而它的语义是"判读链内部契约"，暴露出去反而扩大耦合面。
/// ⚠ 两份实现必须**行为一致**：`done` 分片不算正文（它是收尾信号，正文可能为空）。
fn chunk_counts_as_answer(c: &kmp_judge::StringChunk) -> bool {
    !c.done && !c.is_error && !c.text.is_empty()
}

/// 自检替身：**记录收到过哪些 `png_path`**，并回一段确定性文本；不联网。
///
/// 为什么与 S5-6 的 `RecordingVisionLatex` 分开而不是共用一个：两者**目标不同**
/// （一个要 LaTeX 字符串、一个要 `GeneratedAnswer`），共用一个会逼出"既返回公式又返回讲解"
/// 的四不像 trait。代价是两份安装/卸载样板 —— 换来的是各自的判据能独立变红。
pub struct RecordingRegionVision {
    calls: std::sync::atomic::AtomicUsize,
    seen: std::sync::Mutex<Vec<(String, bool)>>,
}

impl RecordingRegionVision {
    pub fn new() -> Self {
        Self {
            calls: std::sync::atomic::AtomicUsize::new(0),
            seen: std::sync::Mutex::new(Vec::new()),
        }
    }
    pub fn snapshot(&self) -> (usize, Vec<(String, bool)>) {
        let n = self.calls.load(std::sync::atomic::Ordering::SeqCst);
        let v = self.seen.lock().map(|g| g.clone()).unwrap_or_default();
        (n, v)
    }
}

impl Default for RecordingRegionVision {
    fn default() -> Self {
        Self::new()
    }
}

impl RegionVision for RecordingRegionVision {
    fn explain(&self, png_path: &str) -> Result<GeneratedAnswer, String> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // 「收到它时它是否存在」在这一刻取（事后取会不同：media 里的副本会被清理策略动过）
        let exists = !png_path.trim().is_empty() && std::path::Path::new(png_path).exists();
        if let Ok(mut g) = self.seen.lock() {
            g.push((png_path.to_string(), exists));
        }
        Ok(GeneratedAnswer {
            short: "自检替身：这是一块图".into(),
            detail: "自检替身返回的讲解（非真实模型输出），用于验证接线与写卡。".into(),
            citations: vec!["自检要点甲".into(), "自检要点乙".into()],
            // 自检替身**不给学科/关键词**：它没问过模型，编一个就等于伪造判读结果。
            // 下游拿到 None 会按「模型没给」处理（落未分类），正是要验的那条分支。
            sugg: None,
        })
    }
}

/// 自检期间**本轮写过卡的 anchor**（收尾时按它把卡删掉，不留残渣）。
static REGION_SELFTEST_ANCHORS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

// ─────────────────────────────────────────────────────────────
// 重构步骤 6 · HTML 路径的**文字/公式通道**（计划 §3.5b）
// ─────────────────────────────────────────────────────────────
//
// 为什么它必须与 `RegionVision` **分开**：两者输入不同（一张落盘的图 / 一段文字），
// 送去模型的东西与 prompt 也不同。共用一个 trait 会逼出"既收路径又收文本"的四不像
// （与批5 `VisionLatex` / `RegionVision` 分开的理由同源）。
//
// ⚠ 这**不是**被删的「点读锚点」的复活：入口仍是**用户自己圈**的套索，
//   这里只是"圈到的是一段文字/一个公式的源码"时该交给谁。

/// 文字/公式通道：把圈出来的内容变成一张解释卡的回答。
pub trait RegionText {
    fn explain(&self, text: &str) -> Result<GeneratedAnswer, String>;
}

/// 生产实现：与 `JudgeAskGen` 同一条客户端路径（api/ollama 二选一），
/// **焦点文本就是所圈内容本身**（不像视觉路那样只放一句"这是一块图"）。
const REGION_TEXT_ASK: &str =
    "请解释我选中的这段内容：先给一句话结论，再给要点（要点用短句，不要客套）。";

pub struct JudgeRegionText;

impl RegionText for JudgeRegionText {
    fn explain(&self, text: &str) -> Result<GeneratedAnswer, String> {
        // 「回答类设置」同样作用于文字/公式通道（包 4）。
        // 检索词用被选中的那段文字（与主对话 `extract_query(&question)` 同口径）。
        let tune = AnswerTune::from_settings();
        let mut pkt = kmp_judge::JudgeContextPacket {
            focus: Some(kmp_judge::FocusInfo {
                selected_text: Some(text.to_string()),
                ..Default::default()
            }),
            // ★ 2026-10-23（真机实测 m03021）：**文字/公式通道**也必须开这个开关。
            //
            // 圈选分两路：圈到图走 `RegionVision`（`PromptKind::First` 分支，本来就挂
            // `index_prompt_block`，里面有 card_domain + terms）；圈到文字/公式走这里
            // （`PromptKind::Ask` 分支），而 Ask 分支只有 `want_card_meta == true` 才挂
            // `card_meta_prompt_block`，否则挂 `suggestion_prompt_block`（只有
            // title/relations/followups，**没有学科和关键词**）。
            //
            // 后果实测：平板圈一个行内公式 ⇒ kid=22 落库 `keywords=[] domains=[]`
            // 标题退回兜底的「图片区域」，图谱里又是一张「未分类」。日志：
            //   `[TERMS] 关键词落库 kid=22 terms=[]`
            //   `[TERMS] 学科落库 kid=22 domains=[] 来源=未分类(模型没给)`
            // 不是应用没接上（接上了，只是模型没东西可交），是这张「表」本身缺那一页。
            want_card_meta: true,
            // i18n §10.4：判读 prompt 第 9 条按界面语言注入（见 settings::ui_locale）
            locale: crate::settings::ui_locale(),
            ..Default::default()
        };
        tune.apply(&mut pkt, Some(text));
        let prompt = kmp_judge::model_stream_prompt(
            &pkt,
            &[("user".to_string(), REGION_TEXT_ASK.to_string())],
        );
        let raw = ask_with_retry(&prompt, tune.retries())?;
        let (clean, sugg) = kmp_judge::parse_ai_suggestions(&raw);
        let detail = if clean.trim().is_empty() { raw.trim().to_string() } else { clean };
        if detail.trim().is_empty() {
            return Err("模型未返回有效讲解（回复为空）".into());
        }
        Ok(GeneratedAnswer {
            short: first_sentence(&detail),
            detail,
            citations: sugg.as_ref().map(|s| s.index.clone()).unwrap_or_default(),
            sugg,
        })
    }
}

/// 自检替身：记录收到的**内容文本**（断言"LaTeX 源码真的递到了后端"），不联网。
pub struct RecordingRegionText {
    calls: std::sync::atomic::AtomicUsize,
    seen: std::sync::Mutex<Vec<String>>,
}

impl RecordingRegionText {
    pub fn new() -> Self {
        Self {
            calls: std::sync::atomic::AtomicUsize::new(0),
            seen: std::sync::Mutex::new(Vec::new()),
        }
    }
    pub fn snapshot(&self) -> (usize, Vec<String>) {
        let n = self.calls.load(std::sync::atomic::Ordering::SeqCst);
        let v = self.seen.lock().map(|g| g.clone()).unwrap_or_default();
        (n, v)
    }
}

impl Default for RecordingRegionText {
    fn default() -> Self {
        Self::new()
    }
}

impl RegionText for RecordingRegionText {
    fn explain(&self, text: &str) -> Result<GeneratedAnswer, String> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Ok(mut g) = self.seen.lock() {
            g.push(text.to_string());
        }
        Ok(GeneratedAnswer {
            short: "自检替身：这是一段文字".into(),
            detail: "自检替身返回的讲解（非真实模型输出），用于验证接线与写卡。".into(),
            citations: vec!["自检要点甲".into(), "自检要点乙".into()],
            // 同视觉替身：不给学科/关键词，避免伪造成判读结果。
            sugg: None,
        })
    }
}

static REGION_TEXT_STUB: std::sync::OnceLock<RecordingRegionText> = std::sync::OnceLock::new();

/// 自检开始：装**文字通道**替身（视觉替身由 `selftest_install_region_stub` 一并装）。
pub fn selftest_install_region_text_stub() {
    let _ = REGION_TEXT_STUB.get_or_init(RecordingRegionText::new);
}

/// 自检用：文字通道替身的调用次数与收到的文本。
pub fn region_text_stub_snapshot() -> (usize, Vec<String>) {
    match REGION_TEXT_STUB.get() {
        Some(s) => s.snapshot(),
        None => (0, Vec::new()),
    }
}

/// 自检收尾：删掉本轮区域卡（按 anchor 反查）。
///
/// 为什么必须删：这些卡是**真写到用户 vault 里**的（走的是生产写卡通道 —— 那是刻意的，
/// 否则"写卡复用同一体系"就测不到）。与批7 的 L1 夹具同一条纪律：
/// 带痕、用完即删。删不掉只记日志（残留可人工识别：`doc_ref` 里带 `%TEMP%\kmp-study-st`）。
pub fn cleanup_region_selftest_cards() {
    let anchors: Vec<String> = match REGION_SELFTEST_ANCHORS.lock() {
        Ok(mut g) => g.drain(..).collect(),
        Err(_) => return,
    };
    for a in anchors {
        if let Some(p) = vault_io::find_card_path_by_anchor(&a) {
            // ⚠ 顺序：**先读标题，再删文件**。`forget_card_registries` 要靠标题摘
            //   `hot_index.json` 里的 `[日期] 标题`，而文件删了就再也读不出标题了。
            let fm = std::fs::read_to_string(&p)
                .ok()
                .map(|t| vault_io::parse_frontmatter(&t).0);
            let title = fm
                .as_ref()
                .and_then(|m| m.get("title").and_then(|v| v.as_str()).map(|s| s.to_string()))
                .unwrap_or_default();
            // code 要在**删文件前**读出来：删完就再也读不到，DB 行就永远删不掉了。
            let code = fm
                .as_ref()
                .and_then(|m| m.get("code").and_then(|v| v.as_str()).map(|s| s.to_string()))
                .unwrap_or_default();
            let file_name = p
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            match std::fs::remove_file(&p) {
                Ok(_) => crate::log(&format!("[STUDY][region] 已清理自检区域卡 {}", p.display())),
                Err(e) => crate::log(&format!("[STUDY][region] 清理自检区域卡失败 {}: {e}", p.display())),
            }
            // 卡片文件删了，**两个索引登记表也要摘** —— 否则 stale dedup 条目会让
            // 将来同内容的真卡被去重**静默跳过**（详见 `forget_card_registries` 的注释）。
            if let Err(e) = crate::card_writer::forget_card_registries(&file_name, &title) {
                crate::log(&format!("[STUDY][region] 摘除索引登记失败（{file_name}）: {e}"));
            }
            // ★ 2026-09-29 补：**DB 行也要删**。
            //   此前只删文件 + 两个索引登记表，漏了 `knowledge` 行 ⇒ 每跑一次自检就在
            //   用户真实 vault 的库里留一行（实测 33 行 `自检要点甲`、path_key="study:region"）。
            //   为什么藏得住：本项目"自检零残留"的度量口径（卡片文件数 / dedup / hot_index）
            //   **三者都不含 DB 行** —— 又一次"度量口径没盖住机制"。
            forget_selftest_region_row(&code);
        }
    }
}

/// 自检替身写进卡片的 summary 标记（**唯一出处**：桩自己那行字）。
///
/// 为什么要在删 DB 行前比对它：这是"删除范围"的第二道闸。只按 code 删的话，
/// 万一 code 反查串到一张**真卡**上（例如用户恰好也点过同一处、卡片被复用），
/// 就会静默删掉用户的记忆。加上这条标记，不匹配就**不删**并记日志 ——
/// 宁可留一行让人看见，也绝不误删。
const SELFTEST_SUMMARY_MARK: &str = "自检替身返回的讲解";

/// 删掉自检区域卡对应的 `knowledge` 行（双保险：code 能查到 **且** summary 带自检标记）。
fn forget_selftest_region_row(code: &str) {
    if code.trim().is_empty() {
        return;
    }
    let db = match crate::db::open(&crate::kmp_dirs::db_path()) {
        Ok(d) => d,
        Err(e) => {
            crate::log(&format!("[STUDY][region] 清理自检区域卡时打不开库（DB 行可能残留）：{e}"));
            return;
        }
    };
    let id = match crate::knowledge::id_by_code(&db, code) {
        Ok(i) => i,
        Err(e) => {
            crate::log(&format!("[STUDY][region] 自检区域卡的 DB 行没找到（code={code}）：{e}"));
            return;
        }
    };
    let marked = {
        let conn = db.conn.lock();
        conn.query_row(
            "SELECT summary FROM knowledge WHERE id=?1",
            rusqlite::params![id],
            |r| r.get::<_, String>(0),
        )
        .map(|s| s.contains(SELFTEST_SUMMARY_MARK))
        .unwrap_or(false)
    };
    if !marked {
        crate::log(&format!(
            "[STUDY][region] 跳过删 DB 行 id={id} code={code}：summary 不含自检标记（保护真卡）"
        ));
        return;
    }
    match crate::knowledge::delete_knowledge(&db, id, false) {
        Ok(_) => crate::log(&format!("[STUDY][region] 已清理自检区域卡的 DB 行 id={id} code={code}")),
        Err(e) => crate::log(&format!("[STUDY][region] 清理自检区域卡 DB 行失败 id={id}: {e}")),
    }
}


/// 自检**开场清扫**：把上一轮**泄漏**在真实 vault 里的夹具卡摘掉。
///
/// ── 为什么必须「开场」扫，光把收尾清理做干净不够 ──────────────────────
/// 写卡是**异步线程**（`card_writer::handle_card`），而收尾清理是**按 anchor 反查**。
/// 最后一条探针的卡往往在 `cleanup_region_selftest_cards()` 之后才落盘 / 入索引
/// ⇒ **每轮都会漏一张**（2026-09-30 实测：绿轮漏 1 张，下一轮开场 `get_stats.study=1`）。
///
/// 那张残留的危害不是"看着脏"：下一轮同内容夹具会在**写卡层**被内容哈希去重
/// （`[CARD] L1 精确去重命中，跳过`）—— **文件不写**，但 region 路径已经把新分配的
/// `code` 交给前端了 ⇒ `find_card_path_by_code` 落空 ⇒
/// 「加入复习」与「已掌握」**双双静默失败**，判据 `card_join_review_sets_due` /
/// `study_mastered_updates_stats` 由此**交替红**（42/0、40/2 交替，实测）。
///
/// 开场扫是**幂等**的：无论上轮漏几张、漏在哪一步，本轮都从干净状态起跑。
///
/// ── 删除依据只有一条 ────────────────────────────────────────────────
/// frontmatter 的 `verdict` 含 `自检替身` —— 那是替身自己那行字
/// （`RecordingRegionVision` / 文字桩的 `short`），**真卡不可能带**。
/// 宁可漏摘也不能误摘：不匹配就原样留着。
pub fn sweep_selftest_fixture_cards() -> usize {
    let dir = vault_io::cards_dir();
    let rd = match std::fs::read_dir(&dir) {
        Ok(r) => r,
        Err(_) => return 0,
    };
    let mut removed = 0usize;
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }
        let txt = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let (fm, _) = vault_io::parse_frontmatter(&txt);
        let get = |k: &str| {
            fm.get(k)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        if !get("verdict").contains("自检替身") {
            continue;
        }
        let title = get("title");
        let code = get("code");
        let file_name = p
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        match std::fs::remove_file(&p) {
            Ok(_) => {
                removed += 1;
                crate::log(&format!(
                    "[STUDY][selftest] 开场清扫残留夹具卡 {}",
                    p.display()
                ));
            }
            Err(err) => {
                crate::log(&format!(
                    "[STUDY][selftest] 开场清扫失败 {}: {err}",
                    p.display()
                ));
                continue;
            }
        }
        // 三件一起做（与收尾清理同一纪律）：文件 → 两个索引登记表 → DB 行。
        // ⚠ 登记表不清，下一轮照样会被内容哈希去重 —— 那才是真正让判据变红的机制。
        if let Err(err) = crate::card_writer::forget_card_registries(&file_name, &title) {
            crate::log(&format!(
                "[STUDY][selftest] 开场清扫：摘除索引登记失败（{file_name}）: {err}"
            ));
        }
        forget_selftest_region_row(&code);
    }
    if removed > 0 {
        crate::log(&format!(
            "[STUDY][selftest] 开场清扫完成：摘掉 {removed} 张残留夹具卡"
        ));
    }
    removed
}
/// 自检开场清扫（**DB 侧**）：删掉上一轮泄漏的夹具 `knowledge` 行。
///
/// ── 为什么必须有它（2026-09-30 实测）────────────────────────────────
/// `study_region_explain` 是**先落库、再写卡**（两阶段）。被内容哈希去重的那几次
/// 只走到"落库"就停了、**没有卡片文件** —— 而收尾清理是按 anchor 反查**文件**、
/// 再从文件 frontmatter 取 `code` 去删行的（`forget_selftest_region_row`）
/// ⇒ 这些行**永远够不着**。实测：15 轮自检在用户真实库里留下 **32 行** `自检要点甲`。
///
/// ── 删除依据 ────────────────────────────────────────────────────────
/// `summary` 含 `SELFTEST_SUMMARY_MARK`（替身自己那行字）。
/// 与 `forget_selftest_region_row` 的第二道闸同一口径：不匹配就**不删**，
/// 宁可留一行让人看见，也绝不误删用户的记忆。
pub fn sweep_selftest_fixture_rows() -> usize {
    let db = match crate::db::open(&crate::kmp_dirs::db_path()) {
        Ok(d) => d,
        Err(e) => {
            crate::log(&format!("[STUDY][selftest] 开场清扫（DB）打不开库：{e}"));
            return 0;
        }
    };
    let ids: Vec<i64> = {
        let conn = db.conn.lock();
        let mut stmt = match conn
            .prepare("SELECT id FROM knowledge WHERE summary LIKE '%' || ?1 || '%'")
        {
            Ok(s) => s,
            Err(e) => {
                crate::log(&format!("[STUDY][selftest] 开场清扫（DB）查询失败：{e}"));
                return 0;
            }
        };
        let rows = stmt.query_map(rusqlite::params![SELFTEST_SUMMARY_MARK], |r| {
            r.get::<_, i64>(0)
        });
        match rows {
            Ok(it) => it.filter_map(|x| x.ok()).collect(),
            Err(e) => {
                crate::log(&format!("[STUDY][selftest] 开场清扫（DB）取值失败：{e}"));
                return 0;
            }
        }
    };
    let mut n = 0usize;
    for id in ids {
        match crate::knowledge::delete_knowledge(&db, id, false) {
            Ok(_) => n += 1,
            Err(e) => crate::log(&format!(
                "[STUDY][selftest] 开场清扫（DB）删行失败 id={id}: {e}"
            )),
        }
    }
    if n > 0 {
        crate::log(&format!(
            "[STUDY][selftest] 开场清扫（DB）完成：删掉 {n} 行残留夹具"
        ));
    }
    n
}

static REGION_STUB: std::sync::OnceLock<RecordingRegionVision> = std::sync::OnceLock::new();
static REGION_STUB_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 装替身（自检开始）。视觉 + 文字两条 L3 通道一起装。
pub fn selftest_install_region_stub() {
    let _ = REGION_STUB.get_or_init(RecordingRegionVision::new);
    REGION_STUB_ON.store(true, std::sync::atomic::Ordering::SeqCst);
    selftest_install_region_text_stub();
}

/// 卸替身（自检收尾）。**必须调** —— 否则同进程后续真实点击会静默走替身。
pub fn selftest_uninstall_region_stub() {
    REGION_STUB_ON.store(false, std::sync::atomic::Ordering::SeqCst);
}

pub fn region_stub_active() -> bool {
    REGION_STUB_ON.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn region_stub_snapshot() -> (usize, Vec<(String, bool)>) {
    match REGION_STUB.get() {
        Some(s) => s.snapshot(),
        None => (0, Vec::new()),
    }
}

/// 绘制块的身份键（**唯一实现**）。
///
/// 为什么把矩形**量化到 0.001**（页内比例）：热区是按像素算出来的，
/// 容器宽度/缩放的亚像素差异会让同一块图报出 `0.4213` 与 `0.4214` 两个值 ——
/// 不量化就会"同一块图反复生成新卡"，正是 L1 要避免的那件事。
/// 0.001 在 600px 宽的页面上约 0.6px，肉眼与点击都分不出来。
pub fn region_anchor_id(doc_id: &str, page: u32, r: (f64, f64, f64, f64)) -> String {
    let q = |v: f64| (v * 1000.0).round() / 1000.0;
    let key = format!(
        "{doc_id}|page{page}|region:{:.3},{:.3},{:.3},{:.3}",
        q(r.0), q(r.1), q(r.2), q(r.3)
    );
    crate::dedup::sha1_bytes_hex(key.as_bytes())
}

/// 套索（多边形）的身份键（**唯一实现**，重构步骤 4）。
///
/// 与 [`region_anchor_id`] 同一口径：顶点**逐个量化到 0.001** 后再哈希 ——
/// 用户手画的套索两次不可能逐位相同，不量化就"每点一次都生成新卡"，
/// 正是 L1 要避免的那件事。0.001 在 600px 宽的页面上约 0.6px，肉眼分不出来。
///
/// ⚠ 顶点**顺序敏感**（同一组顶点换个起点会得到不同的键）。这是有意的：
///   顺序不同 = 用户画的路径不同，本就该是两次独立的圈选；
///   而"同一块内容跨文档复用"由 `text_key = sha1(裁剪字节)` 兜底，不靠锚点。
pub fn region_anchor_id_poly(doc_id: &str, page: u32, poly: &[(f64, f64)]) -> String {
    let q = |v: f64| (v * 1000.0).round() / 1000.0;
    let verts: Vec<String> = poly
        .iter()
        .map(|(x, y)| format!("{:.3},{:.3}", q(*x), q(*y)))
        .collect();
    let key = format!("{doc_id}|page{page}|poly:{}", verts.join(";"));
    crate::dedup::sha1_bytes_hex(key.as_bytes())
}


/// HTML（文字 / 公式）的身份键（**唯一实现**，重构步骤 6 · 计划 §3.5b）。
///
/// `sha1(doc | 归一化文本)`。归一化见 [`normalize_region_text`]（折空白、去首尾）。
///
/// ⚠ 与已删的「T_ref 对齐 / 锚点」**没有任何关系**：那条链是"机器把原文切单元、
///   再把屏幕坐标映射回文档偏移"；这里只是"同一份圈出来的文字 ⇒ 同一个键"。
///   实现时**刻意不复用** `Unit` / `coverage` / `parse::normalize` 任何符号名 ——
///   否则后人读到这里会以为锚点系还在。
pub fn region_anchor_id_text(doc_id: &str, text: &str) -> String {
    let key = format!("{doc_id}|text:{}", normalize_region_text(text));
    crate::dedup::sha1_bytes_hex(key.as_bytes())
}

/// 圈选文本的归一化（**只服务去重键**，不参与任何"对齐/映射"）：
/// 折掉所有空白（含换行）为单个空格、去首尾。
///
/// 为什么要折空白：用户圈到的文字里，空白数量由**渲染换行**决定（同一句话在不同
/// 宽度下可能多一个换行）—— 不折的话"同一段文字圈两次"会得到两个键，凭空多出卡。
fn normalize_region_text(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 组装区域卡的写卡指令（与 `study_card_cmd` 同族，字段语义有**一处**必须说清的差别）。
///
/// ⚠ **`evidence_text` 的语义在这里变了**：点读卡填的是"用户点的那段原文"（最诚实的一档），
///   而**区域没有原文**。这里填的是**这块图的身份串**（文档 + 页 + 量化矩形）：
///   非空（空会被 `validate()` 拒 —— 实测过"evidence_text 为空 ⇒ schema 校验失败"）、
///   且**逐块唯一**（否则所有区域卡会在去重上撞成一堆）。
///   ⇒ 它是"位置标识"而不是"原文依据"，这一处**如实登记为偏差**，不假装它是依据。
pub(crate) fn study_region_card_cmd(
    doc_id: &str,
    page: u32,
    r: (f64, f64, f64, f64),
    anchor: &str,
    text_key: &str,
    code: &str,
    title: &str,
    ans: &GeneratedAnswer,
    origin: Option<&str>,
    ts: i64,
) -> CardCmd {
    // ── 来源标记（2026-10-20 · 平板跨应用圈选）────────────────────────────
    // 缺省仍是 `"study"`（**学习区自己的历史口径，不许改**）：`vault_io::list_cards`
    // 按 `origin == "study"` 把点读卡从默认列表里滤掉（防冲垮），改成别的值会让
    // 存量 500+ 张点读卡**一夜之间涌进卡片页**。
    // 平板跨应用圈选是**另一种来源**，调用方显式传 `"capture"` ⇒ 卡片页默认可见
    // （master 拍板：圈出来的卡不该还要手动拨「含点读卡」才看得见）。
    let origin_value = origin
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("study")
        .to_string();
    let q = |v: f64| (v * 1000.0).round() / 1000.0;
    CardCmd {
        verdict: ans.short.clone(),
        evidence_text: format!(
            "图片区域 {} 第{page}页 {:.3},{:.3},{:.3},{:.3}",
            doc_id, q(r.0), q(r.1), q(r.2), q(r.3)
        ),
        evidence_source: "none".into(),
        ts,
        window_label: None,
        bbox: None,
        answer: Some(ans.detail.clone()),
        key_points: ans.citations.clone(),
        source_quote: None,
        code: Some(code.to_string()),
        title: Some(title.to_string()),
        relations: Vec::new(),
        screenshot_path: None,
        evidence_quality: None,
        anchor: Some(anchor.to_string()),
        text_key: Some(text_key.to_string()),
        origin: Some(origin_value),
        doc_ref: Some(format!(
            "{doc_id}|page{page}|region:{:.3},{:.3},{:.3},{:.3}",
            q(r.0), q(r.1), q(r.2), q(r.3)
        )),
    }
}

/// 点一块图 → 解释卡（S4-7b · 阶段 C 的后端）。
///
/// `page_png_b64` 是**整页**原生分辨率 PNG（裸 base64，无 `data:` 前缀）——
/// **不再**是"裁好的那一块"。
///
/// ── 为什么改成递整页（Q1）────────────────────────────────────────────
/// 区域图的去向有三条，其中「`formula_latex_cache` 的键 = `sha1(裁剪字节)`」是
/// **跨路径**的：用户点「转为 LaTeX」时算的是**点击那一刻**裁出来的字节，
/// 而「制作智能学习文档」的预转要**提前**转好落缓存。
/// 两条路各裁一次（前端从屏幕画布裁 / 后端从原生图裁）⇒ 字节必然不同 ⇒ 键对不上
/// ⇒ **预转白做，且不报错**（表现只是"点了还是要联网"）。
/// ⇒ 裁剪收进 Rust（`study::region_crop`），成为唯一实现；前端只递整页 + 矩形。
///
/// ── 三道命中与点读同构（不另立一套）────────────────────────────────────
/// ① L1 按 `anchor`（位置键）⇒ 同一块图只生成一次；
/// ② L1 按 `text_key`（**图片内容哈希**）⇒ **同一张图在不同文档/不同页也只生成一次** ——
///    这是"内容寻址"落在卡片层的好处，与 S4-7 的 media 落盘同一套哈希；
/// ③ 都没有才走视觉通道生成，写卡仍走 `card_writer`（写侧唯一入口）。
#[tauri::command]
pub async fn study_region_explain(
    doc_id: String,
    page: u32,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    page_png_b64: String,
    polygon: Option<Vec<[f64; 2]>>,
    html_text: Option<String>,
    html_image_b64: Option<String>,
) -> Result<ExplainCard, String> {
    // 薄壳：行为与拆分前**逐字一致**
    //   `origin = None`    ⇒ 卡片来源缺省 `"study"`（卡片页按既有口径滤掉点读卡）；
    //   `with_shot = false` ⇒ 区域卡不配图（与历史行为一致）。
    // 正文抽进 `region_explain_core`，好让平板的跨应用圈选（`capture_region_explain`）
    // 复用**同一条**判读/去重/写卡链 —— 两处各写一份必然迟早漂移。
    // S-02（第 1 轮评审）：这是**阻塞**调用（ureq + 多次退避重试，最坏 60s）。
    // 同步命令默认跑在主线程 ⇒ 整段期间窗口拖动、托盘、快捷键、其他 IPC 全部排队。
    // 照 `graph_topic.rs::topic_generate` 的既有写法挪到阻塞线程池。
    tauri::async_runtime::spawn_blocking(move || {
        region_explain_core(
            &doc_id,
            page,
            x,
            y,
            w,
            h,
            page_png_b64,
            polygon,
            html_text,
            html_image_b64,
            None,
            false,
            JudgeRoute::Default,
        )
    })
    .await
    .map_err(|e| format!("区域点读任务失败（执行线程异常）: {e}"))?
}

/// L3 判读走哪条路（2026-10-21 · master 拍板「圈选后的体验要与电脑端一致」）。
///
/// ── 为什么需要这个开关 ───────────────────────────────────────────────
/// 学习区点读卡要的是**同步**判读（一次问完、拿到整段回答再出卡）；
/// 平板跨应用圈选要的是**逐字流**（master 原话：「圈选完弹出的是主界面，
/// 与桌面端完全不一样」—— 桌面端圈完弹会话小窗、判读内容逐字吐在里面）。
/// 两者共用 `region_explain_core` 的裁剪/L1 去重/写卡，**只有判读那一步不同**，
/// 所以把这一步做成开关，而不是复制整条链（复制必然漂移）。
///
/// ⚠ 学习区那条路必须**逐字保持** `Default` 的同步行为：它是生产在用的路径，
///   平板圈选是新增路径。开关默认值的选择以"不改变既有行为"为准。
pub enum JudgeRoute {
    /// 同步判读（`JudgeRegionVision`）—— 学习区点读卡走这条，行为零变化。
    Default,
    /// 逐字流判读 —— 跨应用圈选走这条，边判读边往会话小窗推字。
    Stream(tauri::AppHandle),
}

/// 点一块图 → 解释卡的**唯一实现**（学习区点读 与 平板跨应用圈选共用）。
///
/// 与 `study_region_explain` 的差别只有两个开关：
/// * `origin`     —— 卡片来源标记。`None` ⇒ 缺省 `"study"`；跨应用圈选传 `Some("capture")`
///   （`vault_io::list_cards` 只按 `origin == "study"` 滤点读卡 ⇒ 圈选卡默认在卡片页可见）。
/// * `with_shot`  —— 要不要把这块裁剪图当**卡片配图**复制进 Vault `_assets/`
///   （学习区区域卡历来不配图 ⇒ `false`；跨应用圈选要让人看见"圈的是哪块" ⇒ `true`）。
/// * `judge`      —— 判读走同步还是逐字流（见 `JudgeRoute`）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn region_explain_core(
    doc_id: &str,
    page: u32,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    page_png_b64: String,
    polygon: Option<Vec<[f64; 2]>>,
    html_text: Option<String>,
    html_image_b64: Option<String>,
    origin: Option<&str>,
    with_shot: bool,
    judge: JudgeRoute,
) -> Result<ExplainCard, String> {
    use base64::Engine as _;
    // 重构步骤 4：套索给的是**多边形顶点**（页内比例）。顶点 ≥ 3 才走多边形抠图；
    // 没传 / 顶点不足 ⇒ 退化走矩形（向后兼容，既有调用不受影响）。
    let poly: Option<Vec<(f64, f64)>> = polygon
        .filter(|p| p.len() >= 3)
        .map(|p| p.into_iter().map(|v| (v[0], v[1])).collect());

    // ── ★ 重构步骤 6 · 载荷"恰好一个"（计划 §3.5b 的不变量）──────────────
    // `pagePngB64` / `htmlText` / `htmlImageB64` **必须恰好有一个**。
    // 为什么是**报错**而不是"猜一个"：三条载荷对应三种完全不同的回答输入，
    // 猜错会**静默出一张内容不对的卡**（用户看到一张讲别的东西的卡，没有任何报错）。
    // 空串 / 全空白一律算"没带"（前端用 `''` 显式占位不需要的那两个）。
    let has_png = !page_png_b64.trim().is_empty();
    let html_text: Option<String> =
        html_text.map(|t| normalize_region_text(&t)).filter(|t| !t.is_empty());
    let html_image: Option<String> =
        html_image_b64.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let payload_count = [has_png, html_text.is_some(), html_image.is_some()]
        .into_iter()
        .filter(|b| *b)
        .count();
    if payload_count != 1 {
        return Err(format!(
            "内容载荷必须恰好一个（pagePngB64 / htmlText / htmlImageB64），实际给了 {payload_count} 个"
        ));
    }

    // ── 组装载荷 ─────────────────────────────────────────────────────────
    // 产物五元组：
    //   `key_bytes`  —— `text_key = sha1(它)` 的**内容载荷字节**（口径不变，计划 §3.5b）
    //   `anchor`     —— 位置键（PDF 多边形/矩形；HTML 文字用 `region_anchor_id_text`、
    //                   HTML 图用 `image_cache_key(bytes)`）
    //   `rect`       —— 写进 `doc_ref` / `evidence_text` 的位置标识（页内比例）
    //   `image_path` —— 卡片要预览的图（HTML 文字卡**没有**图 ⇒ `None`）
    //   `l3`         —— L3 走哪条通道（视觉 / 文字）
    enum L3 {
        Vision(String),
        Text(String),
    }
    let bbox_from_poly_or_rect = |poly: &Option<Vec<(f64, f64)>>| -> (f64, f64, f64, f64) {
        match poly {
            Some(pp) => {
                let pf: Vec<(f32, f32)> = pp.iter().map(|(a, b)| (*a as f32, *b as f32)).collect();
                let b = crate::study::region_crop::polygon_bbox(&pf);
                (b.0 as f64, b.1 as f64, b.2 as f64, b.3 as f64)
            }
            None => (x, y, w, h),
        }
    };

    let (key_bytes, anchor, rect, image_path, l3): (
        Vec<u8>,
        String,
        (f64, f64, f64, f64),
        Option<String>,
        L3,
    ) = if has_png {
        // ── ① PDF / 图片：整页原生分辨率 PNG + 多边形/矩形（**原路径，一行未改**）──
        if poly.is_none() && (w <= 0.0 || h <= 0.0) {
            return Err("区域尺寸非法（w/h 必须为正）".into());
        }
        let page_png = base64::engine::general_purpose::STANDARD
            .decode(page_png_b64.trim())
            .map_err(|e| format!("整页图 base64 解码失败: {e}"))?;

        // ── fail-loud：递上来的必须**真的是一整页** ─────────────────────────
        // 这道校验的唯一实现在 `region_crop::ensure_page_dims`（预转走同一条）。
        // 在这里再写一份 = 给下一批留一个"两处强度悄悄漂移"的坑。
        let page_img = crate::study::region_crop::decode_page(&page_png)?;
        crate::study::region_crop::ensure_page_dims(
            (page_img.width(), page_img.height()),
            crate::study::ocr::cache::load_page(std::path::Path::new(doc_id), page)
                .map(|cp| (cp.width, cp.height)),
            page,
        )?;

        // ★ 裁剪 → 落盘一步到位：**落盘用的字节、缓存键用的字节、喂通道的文件
        //   必须是同一份**（分两步各裁一次就等于把 Q1 要消灭的坑重新挖开）。
        let (bytes, png_path, anchor, rect) = match &poly {
            Some(pp) => {
                let pf: Vec<(f32, f32)> = pp.iter().map(|(a, b)| (*a as f32, *b as f32)).collect();
                let (bytes, path) =
                    crate::study::region_crop::crop_polygon_and_materialize_from(&page_img, &pf)?;
                let b = crate::study::region_crop::polygon_bbox(&pf);
                let rect = (b.0 as f64, b.1 as f64, b.2 as f64, b.3 as f64);
                let anchor = region_anchor_id_poly(doc_id, page, pp);
                (bytes, path, anchor, rect)
            }
            None => {
                let rect = (x, y, w, h);
                let (bytes, path) = crate::study::region_crop::crop_and_materialize_from(
                    &page_img,
                    (x as f32, y as f32, w as f32, h as f32),
                )?;
                let anchor = region_anchor_id(doc_id, page, rect);
                (bytes, path, anchor, rect)
            }
        };
        let path_for_card = png_path.clone();
        (bytes, anchor, rect, Some(png_path), L3::Vision(path_for_card))
    } else if let Some(text) = html_text {
        // ── ② HTML 文字 / 公式：直接作为回答输入（公式这里是 LaTeX 源码）──────
        // 位置键 = `sha1(doc | 归一化文本)`（计划 §3.5b）。
        // ⚠ 走的是**卡片去重链**（L1 的位置键 + `text_key`），**不是**已删的 T_ref 对齐
        //   —— 这里**没有**沿用 `Unit`/`coverage`/`parse::normalize` 任何符号。
        let rect = bbox_from_poly_or_rect(&poly);
        let anchor = region_anchor_id_text(doc_id, &text);
        // `text_key` 用**归一化文本的字节**（与 `anchor` 同源；口径不变）。
        let l3 = L3::Text(text.clone());
        (text.into_bytes(), anchor, rect, None, l3)
    } else {
        // ── ③ HTML 图：原图字节（`data:` URL 解出的 base64）⇒ 落 `media/` 后送视觉通道 ──
        let img = html_image.unwrap_or_default();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(img.trim())
            .map_err(|e| format!("HTML 图 base64 解码失败: {e}"))?;
        // 扩展名交给 `materialize_bytes` 自己按**魔数**嗅探（`ext_hint` 传空）。
        let path = crate::study::images::materialize_bytes(&bytes, "")
            .ok_or_else(|| "HTML 图落 media/ 失败（字节为空？）".to_string())?;
        let rect = bbox_from_poly_or_rect(&poly);
        // 位置键 = 图片内容哈希（与 `text_key` 同源）：同一张图跨文档复用，
        // 且"同一块圈选第二次"天然短路（内容没变 ⇒ 键没变）。
        let anchor = crate::study::formula::image_cache_key(&bytes);
        let path_for_card = path.clone();
        (bytes, anchor, rect, Some(path), L3::Vision(path_for_card))
    };
    // `text_key` = **内容载荷字节的哈希**（PDF 是裁剪字节 / HTML 文字是文本字节 /
    // HTML 图是原图字节）。口径不变 ⇒ 跨文档复用保留。理由见函数头 ②。
    let text_key = crate::study::formula::image_cache_key(&key_bytes);


    // ── 自检期：先把这块图**可能存在的旧卡**清掉 ──────────────────────────
    // 为什么必须有这一步：本命令的 L1 有**两道**（位置键 + 图片内容键），
    // 而夹具每次跑出来的图字节相同 ⇒ **第二次跑必然 L1 命中**、根本不走视觉通道。
    // 后果不是"慢一点"，而是断言里的"视觉通道被调用 ≥1 次"在**重跑时必红** ——
    // 那是一条**不可重复**的断言（项目对这类东西的评价：假红比没有更糟）。
    // S5-6 对公式缓存用的是同一招（`DbLatexCache::forget`），这里是它的卡片版。
    //
    // ⚠ 只在 `region_stub_active()`（= 自检进程）时做：生产路径**绝不**因为一次点击
    //   而去删用户的卡。
    if region_stub_active() {
        let mut removed = 0usize;
        for p in [
            vault_io::find_card_path_by_anchor(&anchor),
            vault_io::find_card_path_by_text_key(&text_key),
        ]
        .into_iter()
        .flatten()
        {
            // 去重：两道键可能指向同一张卡
            if p.exists() {
                let title = std::fs::read_to_string(&p)
                    .ok()
                    .map(|t| vault_io::parse_frontmatter(&t).0)
                    .and_then(|fm| fm.get("title").and_then(|v| v.as_str()).map(|s| s.to_string()))
                    .unwrap_or_default();
                let file_name = p
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if std::fs::remove_file(&p).is_ok() {
                    removed += 1;
                    // 与收尾清理同一纪律：文件删了，两个登记表也要摘（见 `forget_card_registries`）
                    // ⚠ 静默失效防护（C-桌面端-01 · 2026-10-02）：原来把
                    //   `forget_card_registries` 的返回值用 `let _ =` 丢掉了。
                    //   这一步失败的后果比"日志好看"严重：**卡文件已经删了、DB 行还在**，
                    //   而 `forget_card_registries` 正是让 DB 行跟着消失的那一步
                    //   ⇒ 失败即留下一条**指向已删文件**的孤儿行，且零痕迹。
                    if let Err(e) = crate::card_writer::forget_card_registries(&file_name, &title) {
                        crate::log(&format!(
                            "[STUDY][region] ⚠ 摘登记表失败（卡文件已删、DB 行可能残留）\
                             file={file_name} title={title}: {e}"
                        ));
                    }
                }
            }
        }
        if removed > 0 {
            crate::log(&format!(
                "[STUDY][region] 自检清理旧区域卡 {removed} 张（anchor={anchor}）"
            ));
        }
        if let Ok(mut g) = REGION_SELFTEST_ANCHORS.lock() {
            g.push(anchor.clone());
        }
    }

    // ── L1 ①：位置键 ──
    // ⚠ 重构步骤 6：`image_path` 对 HTML **文字卡**是 `None`（它没有可预览的图）。
    //   `anchor_kind` 随之分流：有图 ⇒ `figure`，纯文字 ⇒ `text`。
    let kind = if image_path.is_some() { "figure" } else { "text" };
    if let Some(p) = vault_io::find_card_path_by_anchor(&anchor) {
        crate::log(&format!(
            "[STUDY][region] L1 命中（anchor）page={page} path={}",
            p.display()
        ));
        return load_existing_card(&p, kind, image_path.clone());
    }
    // ── L1 ②：内容键（同一份内容跨文档复用）──
    if let Some(p) = vault_io::find_card_path_by_text_key(&text_key) {
        crate::log(&format!(
            "[STUDY][region] L1 命中（text_key=内容载荷）page={page} path={}",
            p.display()
        ));
        return load_existing_card(&p, kind, image_path.clone());
    }

    // ── L3：按载荷分流 —— 图走**视觉通道**，文字/公式走**文字通道** ──────────
    // ⚠ `judge` 只作用于**图**那条（`L3::Vision`）：逐字流是视觉判读才需要的体验，
    //   文字通道（HTML 圈选）在平板上走不到（跨应用圈选递上来的永远是截图）。
    //   给文字通道也加流式会多一处没人验证过的分支，收益为零。
    let ans = match &l3 {
        L3::Vision(path) => {
            if region_stub_active() {
                let stub = REGION_STUB.get_or_init(RecordingRegionVision::new);
                stub.explain(path)?
            } else if let JudgeRoute::Stream(app) = &judge {
                StreamingRegionVision { app: app.clone() }.explain(path)?
            } else {
                JudgeRegionVision.explain(path)?
            }
        }
        L3::Text(text) => {
            if region_stub_active() {
                let stub = REGION_TEXT_STUB.get_or_init(RecordingRegionText::new);
                stub.explain(text)?
            } else {
                JudgeRegionText.explain(text)?
            }
        }
    };
    let mut meta = knowledge::derive_meta(&ans.detail, &ans.short, &ans.citations);
    // 区域卡**没有原文**可当标题 ⇒ 用派生的标题，但套 `clean_card_title` 的同一套约束
    //（2–16 字、拒句末标点）—— 与点读卡走同一个清洗器，不另写一份。
    // `clean_card_title` 在 `judge_lib` 里（2–16 字 / 拒句末标点 / 拒元话语），
    // 与点读卡**共用同一个清洗器**；两处都不合格时退回一个诚实的通用标签，
    // 而不是把一段不合格的长句硬塞进标题（那正是清洗器要挡的东西）。
    let title = kmp_judge::clean_card_title(&meta.title)
        .or_else(|| kmp_judge::clean_card_title(&ans.short))
        .unwrap_or_else(|| "图片区域".to_string());
    meta.title = title.clone();

    let db = crate::db::global().ok_or_else(|| "数据库未就绪".to_string())?;
    let kid = knowledge::insert_knowledge(&db, "study:region", None, &meta)?;
    let code = knowledge::get_code(&db, kid)?;

 // ── 关键词 / 学科 / 派生概念卡（2026-10-23 · / m00184）─────────
    // 根因：这条链过去只写标题+正文，模型给的 `card_domain` / `terms` 在
    //   `GeneratedAnswer` 里就被丢光了 ⇒ `knowledge.domains` 恒空 ⇒ 图谱把它们
    //   全塞进「未分类」桶（`graph.rs` 只按 domains 分谱系）。
    //   平板跨应用圈选、学习区套索圈图**都走这一处**，所以补在这里两处同时生效。
    // 规则**不另写一份**：调 `mainchat::apply_model_meta`（与 `lib.rs` 圈选链、
    //   首页存卡同一套三分支 + 同一套去重），日志前缀取 `[TERMS]` 与圈选侧对齐。
    //   master 的要求是「规则要和 windows 一模一样」——他后面要做云同步，
    //   同一张卡换个来源就必须同形。
    let (terms_now, domain_now) = card_meta_of(&ans);
    crate::mainchat::apply_model_meta(&db, kid, terms_now, domain_now, "[TERMS]");

    // 派生概念卡：与圈选链**同一处调用、同一个入参形状**（`Option<&AiSuggestions>`）。
    // 为什么在关键词落库之后：词卡自身也要落自己的 keywords，否则它在图上
    //   连不到任何东西（只有归属、没有语义边）。
    // 失败只记日志，**不中断出卡** —— 与圈选链口径一致。
    match crate::card_writer::global_tx() {
        Some(tx) => {
            if let Err(e) = crate::concept::spawn_term_cards(&db, &tx, ans.sugg.as_ref(), &title) {
                crate::log(&format!("[TERM_CARD] 派生失败（不影响主卡）: {e}"));
            }
        }
        None => crate::log("[TERM_CARD] 写卡线程未就绪 ⇒ 跳过派生概念卡（不影响主卡）"),
    }

    let mut cmd = study_region_card_cmd(
        doc_id,
        page,
        rect,
        &anchor,
        &text_key,
        &code,
        &title,
        &ans,
        // 学习区自己的点读卡：显式 `None` ⇒ 走缺省 `"study"`（行为零变化）。
        // 平板跨应用圈选那条新命令会显式传 `Some("capture")`。
        origin,
        chrono::Local::now().timestamp_millis(),
    );
    // 跨应用圈选要让人「点开能看见自己圈的是哪块」⇒ 把这块裁剪图当卡片配图。
    // 走的是既有唯一通道 `card_writer::copy_shot_into_vault`
    // （复制进 Vault `_assets/{code}.png` + 正文追加 `![圈选截图](_assets/…)`）。
    // 学习区点读卡保持不配图（`with_shot = false`）⇒ 历史行为零变化。
    if with_shot {
        if let Some(p) = &image_path {
            cmd.screenshot_path = Some(p.clone());
        }
        // ── 让会话小窗能贴出「用户圈的那块图」（2026-10-21）─────────────────
        // `panel.ts:453 attachShot()` 取图的唯一入口是 `selection_screenshot(kid)`，
        // 而它只读 `selection` 表。桌面圈选链在 `context.rs` 里写这张表，
        // **跨应用圈选这条链原本不写** ⇒ 面板拿不到图 ⇒ `attachShot` 里
        // `note.remove()` 把整条圈选提示**静默删掉**（用户只看到一条空白，看不出原因）。
        //
        // 这里补写一行 selection：`screenshot_path` 指向上面那块裁剪图，
        // `lasso_points` 留空数组（跨应用圈选没有"页内套索点"这个概念，
        // 写假坐标比留空更糟 —— 留空时 `selection_screenshot` 只读 path，不受影响）。
        // ⚠ 失败只记日志，**不中断出卡**：贴图是附加信息，不能因为它让整张卡失败
        //   （与 `selection_screenshot` 自己「找不到就 None、不报错」的口径一致）。
        let shot_path = image_path.as_deref().unwrap_or("");
        match crate::context::save_selection(
            &db,
            kid,
            &[],
            (0, 0, 0, 0),
            (0, 0),
            Some(shot_path),
            false,
        ) {
            Ok(_) => crate::log(&format!(
                "[CAPTURE][region] 已登记 selection（kid={kid} 截图={shot_path}）"
            )),
            Err(e) => crate::log(&format!(
                "[CAPTURE][region] selection 登记失败（不影响出卡，只是小窗里贴不出图）：{e}"
            )),
        }
    }
    let sent = GlobalCardSink.send(cmd);
    if !sent {
        crate::log(&format!(
            "[STUDY][region] 写卡通道未就绪：kid={kid} code={code} 只落库不写卡（page={page}）"
        ));
    }
    // ── 让会话小窗挂上「收藏 / 删除」操作条 + 贴出圈选图（2026-10-21）────────
    // `panel.ts:263 listen("t03-knowledge-saved")` 收到后会：
    //   ① 找最近的圈选条（或回答条）并 `attachShot()` —— 靠上一步补写的 `selection` 行取图；
    //   ② `attachKnowledgeBar(kid, code)` —— 挂上收藏/删除。
    // 桌面端的追问落库（`lib.rs:4452`）就是发这条事件；这里照抄同一份载荷。
    // ⚠ 只有流式路线（`JudgeRoute::Stream`）才有 `app` 可发 —— 学习区同步路径
    //   没有 app、也从来不发这条事件（它的面板/卡片是前端直接渲染的），
    //   所以这里用 `if let` 而不是给 `region_explain_core` 再加一个 app 参数：
    //   加参数会让 9 个调用点全部要改，而收益只是让学习区多发一条它不消费的事件。
    if with_shot {
        if let JudgeRoute::Stream(app) = &judge {
            let _ = app.emit_to(
                "kmp-panel",
                "t03-knowledge-saved",
                &serde_json::json!({ "knowledge_id": kid, "code": code, "kind": "study" }),
            );
        }
    }
    crate::log(&format!(
        "[STUDY][region] L3 生成 kid={kid} code={code} page={page} anchor={anchor}"
    ));
    Ok(ExplainCard {
        code,
        title: meta.title,
        body_md: split_citations(&meta.body_md).0,
        short: ans.short.clone(),
        citations: ans.citations.clone(),
        // `anchor_kind`：有图 ⇒ `figure`（这块图在锚点体系里就是"图"）；
        // HTML 文字/公式 ⇒ `text`。两个都是既有 kind，不新造（新 kind 会牵动
        // 模板/前端多处，收益为零）。
        anchor_kind: kind.to_string(),
        source: "l3".into(),
        status: "了解中".into(),
        due: String::new(),
        image_path,
        // 回传后端算的位置键（前端套索出卡后回填侧车 `lassos[].cardAnchor`，见字段注释）。
        anchor: Some(anchor),
    })
}

// ─────────────────────────────────────────────────────────────
// 入口
// ─────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────
// 平板跨应用圈选 → 出卡（2026-10-20 · 第 4 步 4d）
// ─────────────────────────────────────────────────────────────
//
// ── 这条命令要解决的事 ────────────────────────────────────────────────
// 平板上的跨应用圈选（安卓无障碍服务截图 + 悬浮层手绘）到 2026-10-17 只做到
// 「截图能落盘、圈能画」，**画完圈之后没有任何出口** —— 笔画永远烂在设备上
// （`CircleOverlay.kt` 的 `strokeCount()` 全仓库无消费者，已实测确认）。
// 本命令补的就是这个出口：给它「截图在哪、圈了哪几块」，它出卡。
//
// ── 为什么复用 `region_explain_core` 而不是另写一条判读链 ─────────────
// 学习区点读卡的那条链（裁剪 → L1 去重 → 视觉判读 → 写卡）在平板上**已被实测验证**
// （2026-10-17 的日志里有 4 次 `[STUDY][region] L3 生成` → `[CARD] 写卡成功`）。
// 另写一条 = 让「同一块图」在两个入口下走不同的去重口径 ⇒ 迟早重复扣费/重复出卡。
//
// ── 坐标口径（最容易搞错的一处）─────────────────────────────────────
// 安卓侧递上来的是**截图上的像素坐标**（`CircleOverlay.kt` 按 1:1 铺底图，
// 所以屏幕坐标 == 截图像素坐标，见该文件 `onDraw` 的注释）。
// 而 `region_crop::Rect` 是**页内比例 [0,1]** ⇒ 这里必须除以**截图自身宽高**。
// ⚠ 不能除以屏幕宽高：`takeScreenshot` 在部分机型/分辨率下与 `wm size` 不一致，
//   一旦不一致，除以屏幕尺寸会让整块区域**静默偏移**（卡出得来，但图是歪的）。
//
// ── 2026-10-21 改版：从"同步返回卡片"改成"接单 + 后台流式"──────────────
// master 验收后拍板「圈选后的体验要与电脑端一致」：桌面端圈完弹会话小窗、
// 判读内容**逐字吐**进去。同步版做不到这一点（`invoke` 返回时判读已结束，
// 界面上只能一次性刷出全文），所以必须改成：
//   ① 本命令**只做校验**（读图、算区域），立刻返回「接了几块」；
//   ② 真正的判读/写卡交给后台线程，逐块 emit 到会话小窗。
//
// ⚠ 为什么必须**另起线程**而不是在命令里 `block_on`：
//   Tauri 的同步命令跑在主线程上（本文件其它 `#[tauri::command]` 也是），
//   在主线程 `block_on` 一个十几秒的网络流会**冻住整个界面** ——
//   连「正在判读…」都刷不出来，正好是这次要修的那个症状。
/// ── `content_top` 是什么（2026-11-20 · 包3「学习区圈选的永久落位」）──────
///
/// 安卓截图是**内容区**（`CaptureService.cropToContent` 切掉了状态栏与手势条），
/// 而 WebView 因 `enableEdgeToEdge()` 是**铺满整屏**的 ⇒ 两者的 y 原点差一个状态栏。
/// 平板实测：CSS 视口 1138×712、dpr 2.25（⇒ 1602 物理像素高），截图却只有 1504
/// ⇒ 差的 98 像素就是状态栏，折算 43.5 CSS 像素。少了这个补偿，书页上落的痕迹
/// 会**整体上移约 43 像素**（圈的是这行、痕迹画在上一行），而桌面端永远复现不了。
///
/// 它只影响「落痕迹」那条支路：裁卡片区域用的是截图自身坐标系（截图就是它自己），
/// 加不加都一样。所以这里只把它加进 emit 出去的几何，不参与出卡。
///
/// 桌面端不传 ⇒ `None` ⇒ 当作 0（桌面没有"裁掉状态栏"这回事）。
#[tauri::command]
pub fn capture_region_explain(
    app: tauri::AppHandle,
    screenshot_path: String,
    strokes: Vec<Vec<[f64; 2]>>,
    content_top: Option<f64>,
) -> Result<usize, String> {
    // ── ① 读截图 ──────────────────────────────────────────────────────
    let png = std::fs::read(&screenshot_path)
        .map_err(|e| format!("读不到圈选截图 {screenshot_path}: {e}"))?;
    if png.is_empty() {
        return Err(format!("圈选截图是空文件：{screenshot_path}"));
    }
    // 先解一次只为拿**真实像素尺寸**（后面算比例要用）；判读链会再解一次，
    // 但那是 `region_explain_core` 内部的既有开销，不在这里重复实现。
    let (iw, ih) = {
        let img = crate::study::region_crop::decode_page(&png)?;
        (img.width() as f64, img.height() as f64)
    };
    if iw <= 0.0 || ih <= 0.0 {
        return Err(format!("圈选截图的尺寸异常：{iw}×{ih}"));
    }

    // ── ② 内容指纹当 doc_id ────────────────────────────────────────────
    // 同一张截图 ⇒ 同一个 doc_id ⇒ 同一块区域的 `anchor` 稳定 ⇒ 再圈一次是 L1 命中
    // （**不再判读、不再扣费**），而不是又出一张新卡。
    // 跨截图的"同内容"由既有 L1② 兜住：`text_key = sha1(裁剪字节)`，与 doc_id 无关。
    let doc_id = format!(
        "capture:{}",
        crate::study::formula::image_cache_key(&png)
    );

    // ── ③ 先把所有区域算好（纯算术，快）───────────────────────────────
    // 每个笔画 = 一个区域 = 一张卡。用户画一个圈通常是一笔；画两个圈就是两张卡。
    // 空笔画（点数 < 2）直接跳过 —— 那多半是"点了一下"的误触，不当作区域。
    let mut regions: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut skipped = 0usize;
    for (idx, stroke) in strokes.iter().enumerate() {
        let pts: Vec<(f64, f64)> = stroke.iter().map(|p| (p[0], p[1])).collect();
        if pts.len() < 2 {
            skipped += 1;
            continue;
        }
        // 外框（像素 → 页内比例）。`clamp` 兜住"笔画出到屏幕外"的越界点。
        let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
        let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for (px, py) in &pts {
            x0 = x0.min(*px);
            y0 = y0.min(*py);
            x1 = x1.max(*px);
            y1 = y1.max(*py);
        }
        let rx = (x0 / iw).clamp(0.0, 1.0);
        let ry = (y0 / ih).clamp(0.0, 1.0);
        let rw = ((x1 - x0) / iw).clamp(0.0, 1.0 - rx);
        let rh = ((y1 - y0) / ih).clamp(0.0, 1.0 - ry);
        if rw <= 0.0 || rh <= 0.0 {
            // 一条直线（横向或纵向）⇒ 没有面积，不当作区域。
            skipped += 1;
            continue;
        }
        // 只裁了极小一条时给一句人话，而不是让它走到"图太小"的内部报错。
        let px_w = x1 - x0;
        let px_h = y1 - y0;
        if px_w < 24.0 || px_h < 24.0 {
            skipped += 1;
            crate::log(&format!(
                "[CAPTURE][region] 第 {} 笔太小（{:.0}×{:.0}px），跳过",
                idx + 1,
                px_w,
                px_h
            ));
            continue;
        }
        regions.push((rx, ry, rw, rh));
    }

    // ── ④ 一块都没圈到 ⇒ 立刻如实报错（不进后台、不弹空小窗）────────────
    if regions.is_empty() {
        return Err(if skipped > 0 {
            format!("这次圈选没有可出卡的区域（{skipped} 笔因太小或不成形被跳过）")
        } else {
            "这次圈选一块区域都没圈到（没有笔画）".to_string()
        });
    }

    // ── ④½ 通知界面「这次圈选落在哪」（包3 · 学习区永久落位）───────────────
    //
    // ── 为什么这件事必须由后端做，而不是界面自己做 ──────────────────────
    // 界面（`src/app/capture-bridge.ts`）只知道"有个截图 + 几笔像素坐标"，
    // 它**不知道用户当时在读哪一页** —— 圈选浮层盖在别的 App 上，阅读页可能
    // 已经不在前台、甚至已经卸载了。而书页痕迹必须落到**那一页、那个位置**。
    // 所以几何判定放在这里（与桌面端同一条链的同一处），界面只负责"按坐标画"。
    //
    // ── 为什么只认「一笔」────────────────────────────────────────────────
    // 书页痕迹一条对应一张卡（`Reader.traceTarget.prepare` 的覆盖率判据也只按
    // 一个形状算）。多笔 = 多张卡 ⇒ 落哪一条都不对，宁可不落并如实记日志
    // （与 master 拍板的"宁缺勿歪"同口径）。
    //
    // ── 为什么跑在后台线程之外、接单这一刻就发 ───────────────────────────
    // 痕迹比判读**早得多**就该出现（桌面的注释写着"晚一步就可能已经滚动或翻页"）。
    // 用户点完「出卡」立刻要看到书页上多了一圈，而不是等十几秒判读完才出现。
    let mut trace_seq: Option<u64> = None;
    if regions.len() == 1 && strokes.len() == 1 {
        let seq = crate::trace_bridge::next_seq();
        // 补偿「截图被切掉的顶部」：拉回屏幕物理坐标（桌面端 content_top 恒 0）。
        let top_px = content_top.unwrap_or(0.0);
        let pts_screen: Vec<(i32, i32)> = strokes[0]
            .iter()
            .map(|p| (p[0].round() as i32, (p[1] + top_px).round() as i32))
            .collect();
        let (rx, ry, rw, rh) = regions[0];
        let bbox = (
            (rx * iw).round() as i32,
            (ry * ih + top_px).round() as i32,
            (rw * iw).round() as i32,
            (rh * ih).round() as i32,
        );
        // ★ 平板上的「等价判定」—— 为什么可以恒为真：
        //   桌面端那几个取样点问的是"这块像素上显示的是不是我们自己的书窗"，
        //   因为 Windows 圈选是**全局钩子**，用户可能在任何窗口上画。
        //   安卓的截图是**本机无障碍服务**在用户触发那一刻自己截的整屏，
        //   圈选浮层又铺在整屏之上 ⇒ 用户圈到的一定是"这块屏幕上真实显示的东西"，
        //   不存在"截错了窗口"这回事。⇒ samples/hits 给一个恒过的最小值。
        //   真正决定"落不落"的是界面侧的 `traceTarget`（不在阅读页就丢弃）。
        let verdict = crate::trace_bridge::TraceVerdict {
            app_foreground: true,
            samples: 3,
            hits: 3,
            unknown: None,
            picks: Vec::new(),
        };
        crate::trace_bridge::emit_captured(
            &app,
            seq,
            &pts_screen,
            bbox,
            (0, 0),
            &screenshot_path,
            &verdict,
        );
        crate::log(&format!(
            "[TRACE] 平板圈选已通知落位：seq={seq} 点数={} 顶部补偿={:.0}px",
            pts_screen.len(),
            top_px
        ));
        trace_seq = Some(seq);
    } else {
        crate::log(&format!(
            "[TRACE] 本次圈选不落痕迹：{} 块 / {} 笔（只有单笔单块才对应一条痕迹）",
            regions.len(),
            strokes.len()
        ));
    }

    // ── ⑤ 开小窗 + 建圈选条 + 显示「正在判读…」────────────────────────
    // 三件事都在**接单时**做，用户点完「出卡」立刻能看到反馈（不用等判读）。
    crate::open_panel_near_ball(&app);
    let _ = app.emit_to(
        "kmp-panel",
        "t03-panel-judging",
        &serde_json::json!({ "text": "", "role": "selection" }),
    );

    // ── ⑥ 交给后台线程（逐字流判读 + 写卡）─────────────────────────────
    let n = regions.len();
    let app2 = app.clone();
    let shot_for_thread = screenshot_path.clone();
    crate::log(&format!(
        "[CAPTURE][region] 接单 {n} 块（doc_id={doc_id} 跳过 {skipped} 笔）⇒ 后台逐字流判读"
    ));
    std::thread::spawn(move || {
        let png = match std::fs::read(&shot_for_thread) {
            Ok(v) => v,
            Err(e) => {
                crate::log(&format!("[CAPTURE][region] 后台线程重读截图失败：{e}"));
                emit_capture_error(&app2, &format!("读不到圈选截图：{e}"));
                return;
            }
        };
        // 整页 PNG 只 base64 一次（每个区域复用同一份，避免 N 次大拷贝）。
        let b64 = {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode(&png)
        };
        let mut made: Vec<ExplainCard> = Vec::new();
        let mut failed = 0usize;
        for (i, (rx, ry, rw, rh)) in regions.iter().enumerate() {
            // 多区域时插一句分隔，让会话小窗里能看出"这是第几块"。
            if regions.len() > 1 {
                let _ = app2.emit(
                    "popup-chunk",
                    &kmp_judge::StringChunk {
                        text: format!("{}**第 {} 块**\n\n", if i == 0 { "" } else { "\n---\n\n" }, i + 1),
                        done: false,
                        source: None,
                        is_error: false,
                    },
                );
            }
            // 复用学习区判读链：整页 PNG（base64）+ 矩形 + origin=capture + 带截图 + 逐字流。
            // ⚠ `page` 固定 1：跨应用圈选没有"文档页码"这个概念，用 1 只是为了
            //   让 anchor 公式里的 page 段稳定（同一张图永远同一个值）。
            match region_explain_core(
                &doc_id,
                1,
                *rx,
                *ry,
                *rw,
                *rh,
                b64.clone(),
                None,
                None,
                None,
                Some("capture"),
                true,
                JudgeRoute::Stream(app2.clone()),
            ) {
                Ok(card) => {
                    // 第一张卡出编号 ⇒ 立刻告诉界面"那条痕迹可以绑上了"。
                    // 只绑第一张：痕迹与卡片一一对应（多块圈选上面就没落痕迹，
                    // 这里 `trace_seq` 是 None，一次都不会发）。
                    if made.is_empty() {
                        if let Some(seq) = trace_seq {
                            crate::trace_bridge::emit_card(
                                &app2,
                                seq,
                                &card.code,
                                &card.title,
                                card.source != "l1",
                            );
                        }
                    }
                    made.push(card)
                }
                Err(e) => {
                    // 一个区域失败不该让整批白跑（用户可能圈了三块，前两块是好的）。
                    // 但**绝不静默**：日志 + 会话小窗里如实说哪一块没成。
                    failed += 1;
                    crate::log(&format!(
                        "[CAPTURE][region] 第 {} 块判读失败（其余继续）：{e}",
                        i + 1
                    ));
                    let _ = app2.emit(
                        "popup-chunk",
                        &kmp_judge::StringChunk {
                            text: format!("第 {} 块没出卡：{e}", i + 1),
                            done: false,
                            source: None,
                            is_error: true,
                        },
                    );
                }
            }
        }
        // 收尾：done 分片撤掉「正在判读…」占位（与桌面端同一契约）。
        let _ = app2.emit(
            "popup-chunk",
            &kmp_judge::StringChunk {
                text: String::new(),
                done: true,
                source: Some("vision".to_string()),
                is_error: false,
            },
        );
        crate::log(&format!(
            "[CAPTURE][region] 出卡 {} 张，失败 {} 块（doc_id={doc_id}）",
            made.len(),
            failed
        ));
        // 一块都没成 ⇒ 会话小窗里给一句人话（用户不会去翻日志）。
        if made.is_empty() {
            emit_capture_error(&app2, "这次圈选没能出卡（判读全部失败，原因见上面的提示）");
            // 痕迹那边也不能留个空圈：告诉界面把待定的那一条丢掉
            // （与桌面端 `emit_failed` 同一契约，界面收到就 `dropAllPending`）。
            if let Some(seq) = trace_seq {
                crate::trace_bridge::emit_failed(&app2, seq, "判读全部失败，这次没出卡");
            }
        }
    });

    Ok(n)
}

/// 往会话小窗推一句错误（跨应用圈选链路的统一出口）。
///
/// 为什么单拉一个函数：错误必须**同时**进日志与小窗 —— 只写日志用户看不见，
/// 只写小窗事后无从排查。两处都写但写在不同地方，就是这次统一的原因。
fn emit_capture_error(app: &tauri::AppHandle, msg: &str) {
    crate::log(&format!("[CAPTURE][region] 失败：{msg}"));
    let _ = app.emit(
        "popup-chunk",
        &kmp_judge::StringChunk {
            text: msg.to_string(),
            done: false,
            source: None,
            is_error: true,
        },
    );
    let _ = app.emit(
        "popup-chunk",
        &kmp_judge::StringChunk {
            text: String::new(),
            done: true,
            source: Some("vision".to_string()),
            is_error: false,
        },
    );
}

/// L1 命中：直接返回**记忆库里那张卡**（含 code/status/due）。
///
/// 读的是**磁盘上的卡文件**而不是 SQLite 行：用户看到的必须与他在记忆库里
/// 打开的是同一份东西（frontmatter 里 `status` / `due` 可能被人工改过，
/// DB 行未必同步）。这与"卡片 = 唯一真源"的既有口径一致。
fn load_existing_card(
    path: &std::path::Path,
    kind: &str,
    image_path: Option<String>,
) -> Result<ExplainCard, String> {
    let txt = std::fs::read_to_string(path)
        .map_err(|e| format!("读取既有卡片失败 {}: {e}", path.display()))?;
    let (fm, body) = vault_io::parse_frontmatter(&txt);
    let get = |k: &str| {
        fm.get(k)
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let title = {
        let t = get("title");
        if t.is_empty() {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            t
        }
    };
    // 批8：首屏那一句 = frontmatter `verdict`（写卡时就是"一句话结论"）；
    // 老卡/手改卡可能没有 verdict ⇒ 取正文首句兜底（与 `card_writer` 的切法一致）。
    let short = {
        let v = get("verdict");
        if v.is_empty() {
            first_sentence(&body)
        } else {
            v
        }
    };
    // 批8：正文与要点**切一次**（`split_citations`）。展开区只放连续正文；
    // 要点搬到溯源行 —— 否则同一批要点在展开区与溯源行各显示一遍（见 `split_citations`）。
    let (prose, cites) = split_citations(&body);
    Ok(ExplainCard {
        code: get("code"),
        title,
        body_md: prose,
        short,
        // 批8：第三段「溯源行」的条目 —— 从**卡片正文**的 `## 要点` 区读（唯一真源）。
        // 老卡没有这一区 ⇒ 空数组，前端少一行而已（见 `citations_from_card_body`）。
        citations: cites,
        anchor_kind: kind.to_string(),
        source: "l1".into(),
        status: get("status"),
        due: get("due"),
        image_path,
        // L1 命中：位置键从**卡片 frontmatter** 读（卡片是唯一真源；
        // 与 L3 分支用同一个 `anchor` 变量是同一串，这里不重算）。
        anchor: {
            let a = get("anchor");
            if a.is_empty() {
                None
            } else {
                Some(a)
            }
        },
    })
}

// ─────────────────────────────────────────────────────────────
// 追问（批8）：卡片即上下文，复用 conversation_* 表
// ─────────────────────────────────────────────────────────────

/// 追问回答体（前端 `ask.ts` 读它）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskReply {
    /// 用户问的那句（原样回显，前端据此渲染「问」气泡）。
    pub question: String,
    /// 回答卡（**本次新生成**，`source = "ask"`）。
    pub card: ExplainCard,
}

/// 追问（批8）。把"卡片即上下文"接上既有对话链。
///
/// ── 入参为什么是 `code` 而不是 `unit_id` ──────────────────────────────
/// 追问的上下文是**用户正看着的那张卡**，不是原文里的某个区间。前端手上有的
/// 正是 `ExplainCard.code`（卡片 frontmatter 的体系主键）；由它反查
/// `knowledge.id` 才能把问题卡 / 回答卡挂到**同一条对话链**上
/// （链根 = 这张卡，见 `conversation::find_or_create_session`）。
/// 若这里改收 `unit_id`，追问就得先重算 `anchor` 才能找到卡 —— 那是
/// "用原文位置代替卡片身份"，与"卡片即上下文"是两件事。
///
/// ── 为什么不复用 `explain` ────────────────────────────────────────────
/// 见 [`AskGen`] 的文件内注释：追问没有区间、没有 `doc_ref`，产物不是学习区卡。
/// 把「读卡片正文」的结果转成 `(正文, 降级原因)`。
///
/// ⚠ **为什么抽成纯函数**（而不是在 `study_ask` 里 `match`）：
/// 这段容错若埋在 `study_ask` 里面，要断言"读失败时原因被返回出来了"就得
/// 造一个真 DB —— 而自检/CI 里造 DB 又要一整套隔离。
/// 抽成纯函数后，**判定逻辑与写入判据的是同一段代码**，且**不需要任何 I/O**。
///
/// 返回 `(String, Option<String>)` 的形状是刻意的：
/// **`Option` 一旦被 `.unwrap_or_default()` 掉，退化就又变回静默了** ——
/// 所以 `ask_context_degrades_visibly_when_read_fails` 那条判据直接盯住它。
fn degrade_context(res: Result<String, String>) -> (String, Option<String>) {
    match res {
        Ok(s) => (s, None),
        Err(e) => (String::new(), Some(e)),
    }
}

#[tauri::command]
pub async fn study_ask(code: String, question: String) -> Result<AskReply, String> {
    let q = question.trim().to_string();
    if q.is_empty() {
        return Err("追问内容为空".into());
    }
    let db = crate::db::global().ok_or("数据库未就绪，无法记录追问")?;
    let root = knowledge::id_by_code(db, &code)?;
    // 上下文 = 这张卡的正文（**卡片即上下文**）。取不到正文不阻断：
    // `AskGen` 会把 background 留空、退化成"仅凭问题作答"，而不是整条链路失败。
    //
    // ⚠⚠ 静默失效防护（2026-10-02 · W2 · C-桌面端-01）：这里原来写的是
    //   `knowledge::get_knowledge(db, root).map(|r| r.body_md).unwrap_or_default()`
    //   ⇒ `get_knowledge` 返回 `Result<KnowledgeRow, String>`，
    //   **Err 被整个吞掉、连一行日志都没有**。
    //
    //   为什么说它违反的是**本项目自己的规矩**（不是我外加的洁癖）：
    //   · `explain.rs:264` 的接口文档白纸黑字写着「调用方**只记日志、不阻断**」；
    //   · **本函数下方 9 行**（问题卡创建失败）对同一类"不阻断"失败就记了日志：
    //     `crate::log("[STUDY][ask] 问题卡失败（不阻断）: {e}")`。
    //   ⇒ 同一个函数里，一处记一处不记 —— 这本身就是 `02-纪律.md` D5
    //     点名的"静默失效"。
    //
    //   症状：DB 读失败 ⇒ 用户拿到一个"仅凭问题作答"的劣化答案，
    //   而**日志里查不到任何原因**，事后无从定位（D6：容错必须留下能红的证据）。
    //
    //   ⇒ **不阻断的行为保持不变**（那是对的：问题卡仍要能问）；
    //   **只把被吞掉的 Err 变成一条可 grep 的痕迹**。
    let (ctx, degraded) = degrade_context(knowledge::get_knowledge(db, root).map(|r| r.body_md));
    if let Some(e) = degraded {
        crate::log(&format!(
            "[STUDY][ask] 取卡片正文失败（不阻断，退化成仅凭问题作答）code={code} id={root}: {e}"
        ));
    }

    // ── 对话落库（与面板追问同源）：会话 + user 消息 + 问题卡 ──
    // 会话归属与卡片挂载都以**链根**为准（`root_knowledge_id` 的上溯由
    // `conversation` 内部处理），避免多轮追问分裂出多个会话。
    let sid = crate::conversation::find_or_create_session(db, root)?;
    crate::conversation::append_msg_logged(db, sid, "user", &q, None, "");
    if let Err(e) = crate::conversation::create_question_card(db, root, &q) {
        // 问题卡失败只记日志：回答卡与对话回放仍应可用（面板追问同一纪律）。
        crate::log(&format!("[STUDY][ask] 问题卡失败（不阻断）: {e}"));
    }

    // ── 生成（可注入通道的生产实现，见 `JudgeAskGen`）──
    let ans = JudgeAskGen.answer(&q, &ctx)?;

    // ── 回答落库为知识子卡（挂链根 ⇒ 层级平坦，与面板追问同口径）──
    let mut meta = knowledge::derive_meta(&ans.detail, &ans.short, &ans.citations);
    // 标题同一口径（原文优先）：追问的"原文"= 用户问的那句。
    // ⚠ 批 1b：`anchor::title_of_text` 随锚点链删除 ⇒ 按其原口径内联。
    //   它的完整口径是「整段被公式定界符包住时取定界符之间的内容，否则 ≤16 字直用、
    //   超出取前 16 字 + 省略号」；追问的输入是**用户敲的一句话**（纯文本，不含
    //   公式定界符）⇒ 只保留后一半，语义不变。
    let title = {
        let qs = q.trim();
        let mut t: String = qs.chars().take(16).collect();
        if qs.chars().count() > 16 {
            t.push('…');
        }
        if t.is_empty() {
            meta.title.clone()
        } else {
            t
        }
    };
    meta.title = title.clone();
    let kid = knowledge::insert_knowledge(db, "study:ask", Some(root), &meta)?;
    let new_code = knowledge::get_code(db, kid)?;

 // ── 关键词 / 学科 / 派生概念卡（2026-10-23 · 「待定1：要补」）───
    // 与区域卡**同一处规则**（`mainchat::apply_model_meta`），不另写一份。
    // 前置条件：追问 prompt 必须打开 `want_card_meta`（见 `ask_prompt`），
    //   否则模型根本不会返回 `card_domain` / `terms` ⇒ 这里只会写空数组。
    //   空数组也要写 —— 复用行时不留上一轮残留。
    let (terms_now, domain_now) = card_meta_of(&ans);
    crate::mainchat::apply_model_meta(db, kid, terms_now, domain_now, "[STUDY][ask][TERMS]");
 // ★ 2026-10-23（拍板「A」）：模型不吐结构化块时，从母卡继承学科。
    //   必须在 `apply_model_meta` **之后** —— 那一步决定「模型有没有给出学科」，
    //   这里只补它没给出的那种情况。
    inherit_domain_from_mother(db, kid, root, "[STUDY][ask][TERMS]");

    // 派生概念卡：与圈选链同一入口、同一入参形状；失败只记日志、不中断追问。
    match crate::card_writer::global_tx() {
        Some(tx) => {
            if let Err(e) = crate::concept::spawn_term_cards(db, &tx, ans.sugg.as_ref(), &title) {
                crate::log(&format!("[TERM_CARD] 追问派生失败（不影响主卡）: {e}"));
            }
        }
        None => crate::log("[TERM_CARD] 写卡线程未就绪 ⇒ 跳过追问派生概念卡（不影响主卡）"),
    }

    // ⚠ 静默失效防护（C-桌面端-01 · 2026-10-02）：这里原来把 `mark_kind` 的返回值
    // 用 `let _ =` 整个丢掉。
    // （说明：此处**刻意不复述旧代码原文** —— 判据 `study_dropped_result_tests`
    //   扫的就是本文件，原文照抄会把它自己判红。）
    // ⇒ 失败时这张回答卡的 `kind` 停在 `insert_knowledge` 给的默认值，
    //   **用户界面上它就不出现在"回答"那一类里**（列表/筛选按 kind 走），
    //   而**全程零日志、零报错** —— 卡已经写进库了、用户也看到回答了，只有分类悄悄错了。
    if let Err(e) = crate::conversation::mark_kind(db, kid, "answer") {
        crate::log(&format!(
            "[STUDY][ask] ⚠ 标记回答卡 kind 失败 kid={kid} code={new_code} —— \
             该卡可能不出现在「回答」分类里: {e}"
        ));
    }
    crate::conversation::append_msg_logged(db, sid, "assistant", &ans.detail, Some(kid), "");
    crate::log(&format!(
        "[STUDY][ask] 追问回答 kid={kid} code={new_code} root={root} q={}",
        q.chars().take(30).collect::<String>()
    ));

    // ── 写 .md 卡（与面板追问同一不变量：非 question 的知识行都应有卡文件）──
    // ⚠ `origin` 留 `None`（**不是** `study`）：追问卡没有 `anchor` / `doc_ref`，
    //   不属于"原文里的某一处"，故走既有链路（会写 `due` 行）——
    //   学习区卡的"不写 due"只针对点读卡（防冲垮复习队列）。
    let cmd = CardCmd {
        verdict: ans.short.clone(),
        // 追问的"依据"= 用户问的那句（真实、不含糊），比硬编码常量诚实。
        evidence_text: q.clone(),
        evidence_source: "none".into(),
        ts: chrono::Local::now().timestamp_millis(),
        window_label: None,
        bbox: None,
        answer: Some(ans.detail.clone()),
        key_points: ans.citations.clone(),
        source_quote: None,
        code: Some(new_code.clone()),
        title: Some(title.clone()),
        relations: Vec::new(),
        screenshot_path: None,
        evidence_quality: None,
        anchor: None,
        text_key: None,
        origin: None,
        doc_ref: None,
    };
    if !GlobalCardSink.send(cmd) {
        crate::log(&format!(
            "[STUDY][ask] 写卡通道未就绪：kid={kid} code={new_code} 只落库不写卡"
        ));
    }

    Ok(AskReply {
        question: q,
        card: ExplainCard {
            code: new_code,
            title,
            body_md: meta.body_md,
            short: ans.short,
            citations: ans.citations,
            // 追问没有锚点种类；这里如实写 `ask`（前端只拿它当标签显示）。
            anchor_kind: "ask".into(),
            source: "ask".into(),
            status: "了解中".into(),
            due: String::new(),
            // 追问不是"点某一处原文"，没有来源图。
            image_path: None,
            // 追问卡没有位置键（不属于原文里的某一处）。
            anchor: None,
        },
    })
}

// ─────────────────────────────────────────────────────────────
// 加入复习（批8）：显式把学习区卡补回复习队列
// ─────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────
// 批 9c-A（T1 · 2026-09-30）：按 `code` 直取记忆库那张卡（**只读**）
// ─────────────────────────────────────────────────────────────

/// 「**卡片文件不存在**」的固定标记 —— 跨端共享的**可区分**错误码。
///
/// ── 为什么必须有它（这不是"再多一个错误串"）────────────────────────────
/// 已登记的生产侧同源缺陷（`runs/study/_9_方案_圈选永久固定与区域菜单.md` §7-①）：
/// 写卡被**内容去重**跳过时，**落库早已完成** ⇒ 调用方手上可能持有一个
/// **没有对应文件的 code**。若这里退化成"返回一张空卡"或一句通用错误，
/// 用户点「打开」的表现就是**点了没反应、也不报错**（静默失效）。
/// ⇒ 错误串里带这个标记，前端才能把"这张卡的文件不在了"单分一支提示。
///
/// ⚠ 改这个串 = 改跨端契约；必须同步 `src/app/study/ipc.ts` 的注释。
pub const CARD_FILE_NOT_FOUND: &str = "CARD_FILE_NOT_FOUND";

/// 按 `code`（卡片 frontmatter 的体系主键）取回**记忆库里那张卡**。
///
/// ── 与 `study_region_explain` 的 L1 命中分支**同口径** ───────────────────
/// 复用同一个 `load_existing_card`、同一条反查（`vault_io::find_card_path_by_code`）、
/// 同样的 `kind = "text"` / `image_path = None` —— 用户从阅读页「打开」到的卡，
/// 必须与他在记忆库里点开的是**同一份**（读磁盘卡文件，不读 SQLite 行：
/// frontmatter 的 `status` / `due` 可能被人工改过，DB 行未必同步）。
///
/// ── 为什么不重新走 `study_region_explain` ─────────────────────────────
/// 前端手上只有 `code`；那条路要整页 PNG + 页码 + 矩形，会**重新裁剪并再落一张图**，
/// 而这张卡早就躺在记忆库里了。本命令**只读不写**。
///
/// ── 已知边界（本批**不解决**）─────────────────────────────────────────
/// `image_path` **不在**卡片 frontmatter 里 —— 它是区域裁剪当时的产物，
/// 而 `load_existing_card` 的 `image_path` 是**入参**。⇒ 按 code 取回的卡没有预览图。
/// 要补得动写卡侧（把图路径落进卡片），那是另一批。
#[tauri::command]
pub fn study_card_by_code(code: String) -> Result<ExplainCard, String> {
    let c = code.trim();
    if c.is_empty() {
        return Err(format!("{}：卡片 code 为空", CARD_FILE_NOT_FOUND));
    }
    let path = vault_io::find_card_path_by_code(c)
        .ok_or_else(|| format!("{}：找不到 code={c} 的卡片文件", CARD_FILE_NOT_FOUND))?;
    // `kind = "text"`、`image_path = None`：与 L1 纯文字命中分支同口径（见上「已知边界」）。
    load_existing_card(&path, "text", None)
}

/// 按 `code` 取回那张卡的**完整详情**（与卡片区 `get_card` **同一个结构**）。
///
/// ── 为什么不能复用 `study_card_by_code`（「一模一样」）────────
/// `study_card_by_code` 返回的是 `ExplainCard`（标题 / 一句话 / 详解三段），
/// 那是**读书页出卡**用的形状。而卡片区吃的是 `get_card` 的四件套
/// （`name` / `path` / `frontmatter` / `body`）—— 只有拿到 `frontmatter` 和
/// `body`，卡片区那套详情组件才画得出类型标签、关键词、要点小图、制作时间。
///
/// 若让前端自己"再用 code 去 list_cards 里捞 path、再调 get_card"，就多出
/// 一跳且多一处可能对不上（list_cards 只扫一层、code 可能重复）；
/// 前端也不该为了"打开一本书里的卡"而知道卡目录怎么摆。
/// ⇒ 一条命令直接给到与 `get_card` **逐字段相同**的东西，前端两条路的输入完全一致，
/// 这才是「一模一样」在数据层的保证。
///
/// ── 与 `get_card` 的关系 ──────────────────────────────────────────────
/// 解析逻辑**一行没重写**：直接调 `vault_io::get_card(path)`。
/// 两条路（卡片区点卡 / 读书页点痕迹）拿到的是同一个函数产出的同一份 JSON。
#[tauri::command]
pub fn study_card_detail_by_code(code: String) -> Result<serde_json::Value, String> {
    let c = code.trim();
    if c.is_empty() {
        return Err(format!("{}：卡片 code 为空", CARD_FILE_NOT_FOUND));
    }
    let path = vault_io::find_card_path_by_code(c)
        .ok_or_else(|| format!("{}：找不到 code={c} 的卡片文件", CARD_FILE_NOT_FOUND))?;
    vault_io::get_card(path.to_string_lossy().into_owned())
}

// ─────────────────────────────────────────────────────────────
// 2026-11-18 ·「一模一样」批次：按卡列**追问子卡**（master 拍板 m04984）
// ─────────────────────────────────────────────────────────────
/// 一张追问子卡的**最小**信息：编号 + 标题。
///
/// ── 为什么只要两个字段 ────────────────────────────────────────────────
/// 前端拿它只做两件事：**列出标题**、**点标题打开那张卡**。打开走的是
/// `openCardDetailByCode(code)`（与卡片区同一份详情实现）⇒ 再多给正文/时间
/// 都是"传了没人用"，却让 payload 随追问层数线性变大。
#[derive(Debug, Clone, serde::Serialize)]
pub struct TraceChild {
    pub code: String,
    pub title: String,
}

/// 某张卡下面**已经生成过的追问卡**清单（按产生顺序）。
///
/// ── 为什么必须有这条命令（不是"前端能算出来的"）──────────────────────
/// 追问产物在库里是 `knowledge.parent_id = 父卡 id` 且 `kind_tags = 'answer'`
/// 的子行（见本文件 `study_ask`：`insert_knowledge(db, "study:ask", Some(root), …)`
/// + `conversation::mark_kind(db, kid, "answer")`）。
/// 而全仓**没有任何一条 IPC 能按父卡列子卡** —— `knowledge_has_children` 只回
/// 一个 bool，`list_cards` 只扫卡片目录、不带父子关系。
/// 不新增它，界面上就只剩两条歪路：① 从卡片 `.md` 正文里正则刮（追问卡没有
/// 反向链接字段，刮不到）；② 前端猜（把标题前缀去比 —— 同题两条就串卡）。
/// ⇒ 这是"要有这个东西"与"没有这个数据面"的差别，不是实现口味。
///
/// ── 口径（三条，都是有意的）────────────────────────────────────────────
/// 1. **只认 `answer` / `question` 两种 kind**：追问链路上 `question` 是
///    "用户问了但回答还没落库"的那条，双击/超时都可能留下它；把它一起列出来，
///    用户至少能看到"我问过这一句"。除此之外的 kind（`concept` / `claim` /
///    `evidence` / `card`）与追问无关，**一律不列**（否则派生概念卡会冒充追问）。
/// 2. **只认 `id > baseline`**：与 graph / learn / export 同一口径 ——
///    旧体系（迁移前）的卡不参与展示。漏了这条，某些老库上会突然冒出
///    一堆与本次追问无关的历史子行。
/// 3. **按 `id` 升序**：`id` 是自增主键，等价于产生时间；不用 `created_at`
///    是因为它对旧行可能是 0/秒级、排序不稳。
///
/// ── 边界 ──────────────────────────────────────────────────────────────
/// 「卡是什么」以 **`.md` 文件存在**为准（项目一贯契约：非 question 的知识行
/// 都应有卡文件）。这里**不校验文件存在性**：那要多读 N 次盘，而且
/// 前端打开时 `openCardDetailByCode` 已经有"找不到就明说、不静默打开别的卡"的
/// 兜底。列出但打不开的症状是"点了提示找不到"，比"列表里凭空少一条"更容易查。
#[tauri::command]
pub fn study_card_children(code: String) -> Result<Vec<TraceChild>, String> {
    let db = crate::db::global().ok_or("数据库未就绪，无法查追问")?;
    card_children(db, &code)
}

/// `study_card_children` 的**实现本体**（命令壳只负责取全局库句柄）。
///
/// ── 为什么要把"取 `db::global()`"与"查"拆成两层 ──────────────────────
/// 与 `explain_core` / `region_explain_core` 同一手法：入口里一行 `global()` 会让
/// 整段查询**在单测里不可达**（单测没有全局库），于是"列子卡的口径对不对"
/// 就只能靠真机点点看 —— 而它最容易错的地方（kind 过滤、baseline 过滤、排序）
/// 恰恰是"点上去看着有列表"时**看不出来**的。拆开后下面三条单测断的是同一段逻辑。
pub(crate) fn card_children(db: &crate::db::Db, code: &str) -> Result<Vec<TraceChild>, String> {
    let c = code.trim();
    if c.is_empty() {
        // 空 code 不是"没有子卡"，是调用方拿错了东西 —— 必须能区分。
        return Err("卡片 code 为空，无法查追问".into());
    }
    let root = knowledge::id_by_code(db, c)?;
    let conn = db.conn.lock();
    let base = knowledge::baseline_id(&conn);
    let mut stmt = conn
        .prepare(
            "SELECT code, title FROM knowledge \
             WHERE parent_id=?1 AND id > ?2 AND kind_tags IN ('answer','question') \
             ORDER BY id ASC",
        )
        .map_err(|e| format!("追问清单查询准备失败: {e}"))?;
    let rows = stmt
        .query_map(rusqlite::params![root, base], |r| {
            Ok(TraceChild {
                code: r.get(0)?,
                title: r.get(1)?,
            })
        })
        .map_err(|e| format!("追问清单查询失败: {e}"))?;
    let mut out = Vec::new();
    for it in rows {
        match it {
            Ok(v) => out.push(v),
            // 单行读失败只跳过该行、不整条报错：追问清单是"附加信息"，
            // 不能因为一行脏数据把用户眼前的整张卡打没了。
            Err(e) => crate::log(&format!("[STUDY][children] 跳过坏行 code={c}: {e}")),
        }
    }
    Ok(out)
}

// ─────────────────────────────────────────────────────────────
// G2 断言（追问 prompt / 回答切分）
// ─────────────────────────────────────────────────────────────
//
// ⚠ 批 1b：文本点读链（`explain_core` / `unit_from_id`）连同它的可计数替身
// （`testkit: StubAnswerGen` / `CaptureSink` / `DiskSink` / `write_fixture_card`）
// 一并删除 —— 追问这条链（`study_ask`）不依赖它们，下面三条断的是**纯函数**。
#[cfg(test)]
mod tests {
    use super::*;
    // ── 静默失效防护：追问上下文的降级**必须把原因带出来** ──────────────
    //
    // 【判据】ask_context_degrades_visibly_when_read_fails
    //   断言什么：读正文失败时，`degrade_context` 返回**空正文 + Some(原因)**；
    //             读成功时返回**正文 + None**。
    //   怎么造红：把 `degrade_context` 的 Err 分支改回
    //             `Err(_) => (String::new(), None)`（等价于原来的
    //             `.unwrap_or_default()`）⇒ `degraded` 变 None ⇒ 立刻红。
    //   ⚠ 恒真风险：若断言写成"正文为空"，那**两种实现都成立** ⇒ 恒绿。
    //     所以这里盯的是**原因有没有被带出来**，不是"有没有降级"。
    //   ⚠ 这条同时钉住"降级本身仍然发生"（不阻断）——
    //     有人若改成 `Err` 直接返回、阻断整条追问链路，`ctx` 断言会红。
    #[test]
    fn ask_context_degrades_visibly_when_read_fails() {
        let (ok_ctx, ok_why) = degrade_context(Ok("卡片正文".to_string()));
        assert_eq!(ok_ctx, "卡片正文", "读成功时正文必须原样透传");
        assert!(ok_why.is_none(), "读成功时不应带降级原因");

        // ⚠ 这里的 Err 字面量刻意用无语义的 "boom"（原为 "database is locked"）：
        //   `degrade_context` 是**纯函数**、不碰数据库，这个测试是 `Err` 分支的代表性样本。
        //   原字面量长得像真实 DB 错误，导致 W4 读测试失败日志时误判为「DB flaky」，
        //   白查一轮。误导性字面量本身就是缺陷，故改掉。
        let (bad_ctx, bad_why) = degrade_context(Err("boom".to_string()));
        assert!(bad_ctx.is_empty(), "读失败时正文置空（降级仍然发生、不阻断）");
        assert_eq!(
            bad_why.as_deref(),
            Some("boom"),
            "读失败的原因必须被带出来 —— 吞掉它就是静默失效（D5/D6）"
        );
    }

    // ── 批8 · G2 ①：追问沿用 ANSWER_STYLE_SPEC（离线形态）────────────────────

    /// 追问 prompt **就是**面板追问那一份（`PromptKind::Ask` + `ANSWER_STYLE_SPEC`）。
    ///
    /// ── 为什么这条能替 G2 ① 说话 ────────────────────────────────────────
    /// G2 ① 要断的是"追问回答沿用 `ANSWER_STYLE_SPEC`（首句定调 → 一段连续详述 → 依据）"。
    /// 真答案要一次模型调用（自检禁止联网），**离线能断的就是"prompt 里有没有那份规范"**。
    /// 这条一旦变红，只有两种可能：规范被删，或有人给追问另写了一份措辞 ——
    /// 后者正是本项目反复踩的"两处各留一套"。
    ///
 /// ★ 2026-10-23 主动放宽（「待定1：要补」）─────────────────────
    /// 原来第 ③ 条断的是"与面板追问**逐字节**相同"。追问卡现在要带学科/关键词
    ///   （否则它在知识图谱里永远落「未分类」），而 `Ask` 分支里这件事只有
    ///   `want_card_meta` 一个开关 ⇒ 追问的 prompt 必然比面板追问多出一块
    ///   `card_meta_prompt_block`。
    /// 放宽方式（不是删断言，改成分两段断）：
    ///   ③-a 把多出来的那块**摘掉**后必须仍与面板追问逐字节相同
    ///        （规范、历史、背景任何一处漂移照样红）；
    ///   ③-b 多出来的那块必须**真的**是学科/关键词清单（防"开了个假开关"）。
    #[test]
    fn ask_prompt_reuses_the_shared_answer_style_spec() {
        let q = "为什么梯度下降要沿负梯度方向？";
        let ctx = "梯度下降是一种优化算法。";
        let p = ask_prompt(q, ctx);

        // ① 分工：**问题**在 prompt 里、**卡片正文**作为背景也在（卡片即上下文）。
        assert!(p.contains(q), "问题必须在 prompt 里");
        assert!(p.contains(ctx), "卡片正文必须作为背景进 prompt（卡片即上下文）");

        // ② 规范在位（第 2 条 = S8-1「连续段落」的规范来源）。
        assert!(p.contains("【回答规范】"), "必须带回答规范块");
        assert!(p.contains("默认不分点"), "规范第 2 条（默认不分点）必须在位");
        assert!(p.contains("一段连续的自然语言详述"), "规范第 2 条（一段连续）必须在位");
        assert!(p.contains("最多 3 点"), "分点上限也必须在位");

        // ③-a 与面板追问同源：把面板那份的 `packet` 换成"同样打开元数据开关"，
        //     两份必须**逐字节相等**。这才是本条的实质 ——
        //     追问的措辞不许自成一派，差别只允许来自那个开关。
        //
        //     ⚠ `locale` 必须跟着填：`ask_pkt()` 里 `locale: settings::ui_locale()`
        //       会读**真机设置**，而第 9 条（语言）的文案按 locale 变
        //       （`language_rule("en")` = "用英文作答"，`language_rule("")` = 中文那句）。
        //       这里若沿用 `..Default::default()`（空串 ⇒ 中文），在**英文系统**的 CI 上
        //       两边规范第 9 条就不是同一句话，逐字节断言必然红 ——
        //       而本机是中文系统，所以本地永远绿。2026-12 CI 长期红就是这个原因。
        //       填同一个 `ui_locale()` 后，两边取到同一个值，断言才真的在测"措辞同源"。
        let panel_same_switch = kmp_judge::model_stream_prompt(
            &kmp_judge::JudgeContextPacket {
                focus: Some(kmp_judge::FocusInfo {
                    selected_text: Some(q.to_string()),
                    ..Default::default()
                }),
                background: Some(ctx.to_string()),
                want_card_meta: true,
                locale: crate::settings::ui_locale(),
                ..Default::default()
            },
            &[("user".to_string(), q.to_string())],
        );
        assert_eq!(
            p, panel_same_switch,
            "阅读页追问与面板追问（同一个开关）必须组装出同一份 prompt"
        );

        // ③-b 开关确实换了那一块：打开后是「学科/关键词清单」，
        //     关闭时是另一块（旧的只有 title/relations/followups）。
        //     这条防「开了假开关」——开关打开了、块内容却没换，追问卡照样没学科。
        let panel_off = kmp_judge::model_stream_prompt(
            &kmp_judge::JudgeContextPacket {
                focus: Some(kmp_judge::FocusInfo {
                    selected_text: Some(q.to_string()),
                    ..Default::default()
                }),
                background: Some(ctx.to_string()),
                ..Default::default()
            },
            &[("user".to_string(), q.to_string())],
        );
        let meta_block =
            kmp_judge::card_meta_prompt_block(kmp_judge::CardMetaSource::Ask, false);
        assert!(
            p.contains(&meta_block),
            "追问 prompt 必须含学科/关键词清单块（否则追问卡永远「未分类」）"
        );
        assert!(
            !p.contains("\"rel_type\":\"link\""),
            "打开元数据开关后不该再挂着只讲 relations 的旧块（两块同时出现会互相打架）"
        );
        assert!(
            meta_block.contains("card_domain") && meta_block.contains("terms"),
            "元数据块里必须真的点名 card_domain 与 terms（实得：{}）",
            meta_block.chars().take(200).collect::<String>()
        );
        // 关掉开关时不能含这块（否则上面两条就变成恒真）。
        assert!(
            !panel_off.contains(&meta_block),
            "开关关闭时不该含学科/关键词清单块，否则这条判据失去区分力"
        );
    }

    /// S8-1「连续段落」用的那条既有判据（`bullet_rate` / `has_lead_sentence`）
    /// 对**追问回答的两种形态**能区分开。
    ///
    /// ── 为什么要这条（而不是"再写一个段落数 ≥ N"）────────────────────────
    /// 指令 §二 明写："本批判据里的'连续段落'就用**这条既有断言**守，**不要自己另写一个**"。
    /// 但"沿用既有实现"不等于"不必证明它对本批的输出形态有效" —— 若模型给的是
    /// 一串分点，而判据恒绿，S8-1 就成了摆设。这条测试把**两种形态**都喂进去：
    /// 合规的必须 0 分点，违规的必须被同一条判据抓出。
    #[test]
    fn ask_answer_shape_gate_discriminates_on_bullets() {
        // 合规形态（规范第 2 条要求的样子）：一段连续详述。
        let ok = "梯度下降沿负梯度方向更新参数，因为该方向是函数值下降最快的方向。\
                  每一步只依赖当前点的导数，所以实现简单、内存占用小。\
                  需要注意的是，学习率过大会震荡、过小则收敛慢。";
        assert_eq!(
            kmp_judge::ask_quality::bullet_rate(ok),
            0.0,
            "连续段落的分点率必须是 0（否则 S8-1 直接红）"
        );
        assert!(
            kmp_judge::ask_quality::has_lead_sentence(ok),
            "首句必须能独立读懂（首句定调）"
        );

        // 违规形态（全是分点）⇒ **同一条判据**必须抓得住。
        let bad = "梯度下降的要点：\n\n- 方向：负梯度\n- 步长：学习率\n- 风险：局部最优\n";
        assert!(
            kmp_judge::ask_quality::bullet_rate(bad) > 0.5,
            "分点答案必须被同一判据抓出（实得 {}）",
            kmp_judge::ask_quality::bullet_rate(bad)
        );
    }

    // ── 批8 · G2 ⑤：正文与要点**切一次**（S8-1 的"连续段落"靠它）─────────────

    /// `split_citations`：正文里的 `要点` 区被搬到溯源行，展开区只剩**连续正文**。
    ///
    /// 这条守两件事，缺一件 S8-1 就是假绿：
    ///   ① 展开区**不含**分点（`bullet_rate == 0`）—— 否则"连续段落"不成立；
    ///   ② 要点**没被丢掉**（只是换了位置）—— 否则用户少了溯源行。
    #[test]
    fn split_citations_keeps_prose_continuous_and_moves_key_points() {
        let body = "正文第一段。\n\n正文第二段。\n\n### 要点\n\n- 要点甲\n- 要点乙\n";
        let (prose, cites) = split_citations(body);
        assert_eq!(prose, "正文第一段。\n\n正文第二段。");
        assert_eq!(cites, vec!["要点甲".to_string(), "要点乙".to_string()]);
        assert_eq!(
            kmp_judge::ask_quality::bullet_rate(&prose),
            0.0,
            "展开区必须是连续段落（不含分点）"
        );
        assert!(!prose.contains("要点甲"), "要点不得在展开区里重复出现");

        // 老卡 / 手改卡**没有**要点区 ⇒ 正文原样、要点为空（不是错误）。
        let plain = "只有一段正文。";
        let (p2, c2) = split_citations(plain);
        assert_eq!(p2, "只有一段正文。");
        assert!(c2.is_empty(), "没有要点区就该是空数组");

        // 标题文本必须**恰好**是「要点」：`## 要点补充说明` 不是要点区（放宽会把正文吃掉）。
        let lookalike = "前言。\n\n## 要点补充说明\n\n- 甲\n";
        let (p3, c3) = split_citations(lookalike);
        assert!(c3.is_empty(), "`要点补充说明` 不得被当成要点区");
        assert!(p3.contains("- 甲"), "被误判会连正文一起丢：{p3}");

        // 要点区**后面还有正文**时，后续正文必须留住（否则卡片正文被腰斩）。
        let mid = "前言。\n\n## 要点\n\n- 甲\n\n## 后续\n\n后文。\n";
        let (p4, c4) = split_citations(mid);
        assert_eq!(c4, vec!["甲".to_string()]);
        assert!(p4.contains("后文。"), "要点区之后的正文不得丢：{p4}");
        assert!(!p4.contains("甲"), "要点条目不得留在正文里：{p4}");
    }

    // ── 批 9c-A（T1 · 2026-09-30）：按 `code` 直取记忆库那张卡 ────────────────

    /// `study_card_by_code`：`code` → 磁盘卡文件 → `ExplainCard`；**取不到必须可区分**。
    ///
    /// 这条断言守 9c-A 的前两条硬判据：
    ///   ① **命令真的能取到卡**：`title` 必须来自**文件 frontmatter**
    ///      （既不是文件名兜底，也不是空串）。
    ///      造红法：把 `find_card_path_by_code` 换成恒返回 `None` ⇒ 下面第一个
    ///      `expect` 当场红。
    ///   ② **找不到时给可区分错误**：错误串必须含固定标记 `CARD_FILE_NOT_FOUND`。
    ///      造红法：把错误分支改成 `Ok(默认空卡)` ⇒ 第二个 `expect_err` 当场红。
    /// 外加一条语义断言：按 code 取回的是**记忆库里那张卡**（`source == "l1"`，
    /// `status` / `due` 读自文件）—— 它决定前端显示的是"你存过的那张"。
    ///
    /// 为什么 ② 是硬判据：写卡被**内容去重**跳过时落库已完成 ⇒ 调用方可能持有一个
    /// **没有文件的 code**（`runs/study/_9_方案_圈选永久固定与区域菜单.md` §7-①）。
    /// 不区分 ⇒ 用户点「打开」**点了没反应也不报错**。
    ///
    /// ⚠ 本用例改写**进程级** `KMP_VAULT_ROOT`，故取**全局 vault 租约**串行执行
    ///   （`vault_io::lease_vault_env`，与 `rebuild.rs` 的用例同一把锁 ⇒ 跨模块互斥）。
    #[test]
    fn study_card_by_code_reads_frontmatter_title_and_flags_missing_code() {
        let _lease = crate::vault_io::lease_vault_env();
        let dir = std::env::temp_dir()
            .join(format!("kmp-study-card-by-code-{}", std::process::id()));
        let cards = dir.join("认知卡片");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&cards).unwrap();
        // 造卡统一走 `vault_io::build_test_card`：「通道唯一性」扫描按**函数名**豁免裸写，
        // 不识别 `#[cfg(test)]`（见 `vault_io::TEST_CARD_HELPER` 的注释）。
        crate::vault_io::build_test_card(
            &cards,
            "t1",
            "---\ntitle: \"T1 甲卡标题\"\ncode: \"t1c0de01\"\nstatus: \"了解中\"\n---\n正文甲。\n",
        );

        let saved = std::env::var_os("KMP_VAULT_ROOT");
        std::env::set_var("KMP_VAULT_ROOT", &dir);

        let hit = study_card_by_code("t1c0de01".to_string());
        let miss = study_card_by_code("no-such-code".to_string());
        let empty = study_card_by_code("   ".to_string());

        match saved {
            Some(v) => std::env::set_var("KMP_VAULT_ROOT", v),
            None => std::env::remove_var("KMP_VAULT_ROOT"),
        }

        // ① 取到卡：字段来自**文件**（frontmatter），不是文件名兜底、不是空串。
        let card = hit.expect("按已存在的 code 必须取到卡片（造红：让反查恒为 None）");
        assert_eq!(card.title, "T1 甲卡标题", "title 必须来自 frontmatter，实得「{}」", card.title);
        assert_eq!(card.code, "t1c0de01", "回传的 code 必须与文件一致");
        assert_eq!(card.status, "了解中", "status 必须读自卡片文件（人工改过也要跟上）");
        assert_eq!(card.due, "", "学习区卡默认无 due 行 ⇒ 取回是空串");
        assert_eq!(card.source, "l1", "按 code 取回的是**记忆库里那张卡**（l1）");
        assert!(card.image_path.is_none(), "已知边界：本批按 code 取回的卡没有预览图");

        // ② 取不到：**可区分**的错误 —— 不是空卡、不是通用串。
        let e = miss.expect_err("不存在的 code 必须报错（造红：把错误分支改成 Ok(默认卡)）");
        assert!(
            e.contains(CARD_FILE_NOT_FOUND),
            "错误串必须含固定标记 {}，实得：{}",
            CARD_FILE_NOT_FOUND,
            e
        );

        // ③ 空 code 走**同一个**标记 ⇒ 前端只需分一支提示。
        let e2 = empty.expect_err("空 code 必须报错");
        assert!(
            e2.contains(CARD_FILE_NOT_FOUND),
            "空 code 也须带同一个标记，实得：{}",
            e2
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── 2026-10-23 · 平板/学习区卡片「未分类」缺陷的回归断言 ─────────────────
    //
    // 【判据】region_card_meta_reaches_knowledge_columns
    //   断言什么：一条**带着模型结构化建议**（学科 + 关键词）的 `GeneratedAnswer`，
    //             走完「取元数据 → 写库」这条缝之后，`knowledge.keywords` 与
    //             `knowledge.domains` 两列**都有值**。
    //   为什么需要它：缺陷本体不是"解析失败"，而是**解析成功却被丢掉** ——
    //             三条生产实现都 `parse_ai_suggestions` 了，却只取了 `index`；
    //             `GeneratedAnswer` 里没有装 terms/card_domain 的格子 ⇒
    //             `region_explain_core` 拿不到 ⇒ domains 恒空 ⇒ 图谱全落「未分类」。
    //             界面上一切正常（卡照出、正文照显示），只有图谱悄悄错。
    //   怎么造红：
    //     ① 把 `card_meta_of` 改成恒返回 `(None, None)`（等价于"接了但没交下去"）⇒ 红；
    //     ② 把 `region_explain_core` 里那两行 `apply_model_meta` / 派生调用删掉 ⇒
    //        本用例因为直接调 `card_meta_of` + `apply_model_meta` 仍会绿，
    //        所以**另有一条** `region_explain_core_calls_card_meta_pipeline`（源码级）
    //        守着"那两行还在"。两条一起才完整：一条守规则、一条守接线。
    #[test]
    fn region_card_meta_reaches_knowledge_columns() {
        let db = crate::db::open_in_memory().expect("内存库");
        let meta = knowledge::KnowledgeMeta {
            title: "参考面的变化".into(),
            summary: "切应力让参考面转动".into(),
            body_md: "参考面随塑性变形转动。".into(),
        };
        let kid = knowledge::insert_knowledge(&db, "study:region", None, &meta).expect("插卡");

        let ans = GeneratedAnswer {
            short: "参考面会随变形转动".into(),
            detail: "参考面随塑性变形转动。".into(),
            citations: vec![],
            sugg: Some(kmp_judge::AiSuggestions {
                card_domain: "071".into(),
                terms: vec![
                    kmp_judge::TermItem {
                        term: "参考面".into(),
                        gloss: "用来描述取向的假想面".into(),
                    },
                    kmp_judge::TermItem {
                        term: " 参考面 ".into(),
                        gloss: "重复项（归一后应被去掉）".into(),
                    },
                    kmp_judge::TermItem {
                        term: "塑性变形".into(),
                        gloss: "不可恢复的形变".into(),
                    },
                ],
                ..Default::default()
            }),
        };

        let (terms, domain) = card_meta_of(&ans);
        assert_eq!(
            terms.as_deref(),
            Some(&["参考面".to_string(), " 参考面 ".to_string(), "塑性变形".to_string()][..]),
            "关键词必须原样交出去（归一去重是写库那一步的职责，这里不预加工）"
        );
        assert_eq!(domain.as_deref(), Some("071"), "学科代号必须原样交出去");

        crate::mainchat::apply_model_meta(&db, kid, terms, domain, "[TERMS]");

        let conn = db.conn.lock();
        let kws = knowledge::get_keywords(&conn, kid);
        let doms = knowledge::get_domains(&conn, kid);
        drop(conn);
        assert_eq!(
            kws,
            vec!["参考面", "塑性变形"],
            "关键词必须真的落进 knowledge.keywords（造红：card_meta_of 恒返回 None）"
        );
        assert_eq!(
            doms,
            vec!["071"],
            "学科必须真的落进 knowledge.domains —— 空着它在图谱里就是「未分类」"
        );
    }

    /// 模型没给结构化块 ⇒ 关键词写空、学科不猜。
    ///
    /// 这条防的是**另一类**错法：为了让图谱好看，在模型没给的时候
    /// 「挑个最近的类别顶上」。master 的口径是宁可未分类也不猜
    /// （错的比缺的难发现得多）。
    #[test]
    fn region_card_meta_stays_empty_when_model_gave_nothing() {
        let db = crate::db::open_in_memory().expect("内存库");
        let meta = knowledge::KnowledgeMeta {
            title: "图片区域".into(),
            summary: String::new(),
            body_md: "自检替身返回的讲解。".into(),
        };
        let kid = knowledge::insert_knowledge(&db, "study:region", None, &meta).expect("插卡");

        let ans = GeneratedAnswer {
            short: "这是一块图".into(),
            detail: "自检替身返回的讲解。".into(),
            citations: vec![],
            sugg: None,
        };
        let (terms, domain) = card_meta_of(&ans);
        assert!(terms.is_none() && domain.is_none(), "模型没给 ⇒ 交下去的就是 None");
        crate::mainchat::apply_model_meta(&db, kid, terms, domain, "[TERMS]");

        let conn = db.conn.lock();
        let kws = knowledge::get_keywords(&conn, kid);
        let doms = knowledge::get_domains(&conn, kid);
        drop(conn);
        assert!(kws.is_empty(), "没给关键词就写空，实得 {kws:?}");
        assert!(doms.is_empty(), "没给学科就得是「未分类」，绝不猜，实得 {doms:?}");
    }

    /// 源码级接线断言：`region_explain_core` 与 `study_ask` 里那几行**必须还在**。
    ///
    /// ── 为什么要一条扫源码的断言 ────────────────────────────────────────────
    /// 上面两条只证明「规则正确」，不证明「出卡那条链真的调了规则」。
    /// 本缺陷的原形态正是**规则早就有、那条链没调**（首页存卡当初一模一样：
    /// `apply_card_meta` 写得好好的，`mainchat_save_card` 没接就一直没生效）。
    /// 这类"接线掉了"没有任何运行期症状，只能从源码上钉住。
    ///
    /// ⚠ 判据用的是**函数名**而不是行号，改代码位置不会误红；
    ///   只有真把调用删掉（或改名）才红 —— 那正是要拦的事。
    #[test]
    fn explain_chains_are_wired_to_the_card_meta_pipeline() {
        let src = include_str!("explain.rs");
        let core = src
            .find("fn region_explain_core(")
            .expect("找不到 region_explain_core —— 函数被改名则本断言失去意义，必须一起改");
        let ask = src
            .find("pub fn study_ask(")
            .expect("找不到 study_ask —— 函数被改名则本断言失去意义，必须一起改");
        let core_body = &src[core..ask];
        let ask_body = &src[ask..];

        for (name, body) in [("region_explain_core", core_body), ("study_ask", ask_body)] {
            assert!(
                body.contains("apply_model_meta("),
                "{name} 必须把手上的学科/关键词交给写库那一步（否则卡片在知识图谱里全是「未分类」）"
            );
            assert!(
                body.contains("spawn_term_cards("),
                "{name} 必须派生概念卡（与 Windows 圈选链同一入口；master 要求规则一模一样）"
            );
        }
        // 追问那侧的补丁还依赖 prompt 开关：没打开它，模型根本不会返回学科/关键词。
        assert!(
            src.contains("want_card_meta: true"),
            "追问 prompt 必须打开 `want_card_meta`，否则追问卡照样是「未分类」且毫无报错"
        );

        // ★ 文字/公式通道（`JudgeRegionText`）同样要开。
        //
        // 真机实测（2026-10-23 13:23，平板圈一个行内公式）：它走 Ask 分支，
        // 开关没开 ⇒ 模型不返回学科/关键词 ⇒ kid=22 落库 `keywords=[] domains=[]`
        // 标题退回「图片区域」，图谱里又是一张「未分类」。
        // 上面那条 `src.contains("want_card_meta: true")` **管不住这里**：
        // 只要 `ask_prompt` 里还留着那一行，它就恒真了。必须按通道各钉一次。
        let text_start = src
            .find("impl RegionText for JudgeRegionText")
            .expect("找不到 JudgeRegionText 的实现 —— 被改名则本断言失去意义，必须一起改");
        let text_end = src[text_start..]
            .find("pub struct RecordingRegionText")
            .map(|i| text_start + i)
            .expect("找不到 RecordingRegionText —— 被改名则本断言失去意义，必须一起改");
        assert!(
            src[text_start..text_end].contains("want_card_meta: true"),
            "圈文字/公式那条路也必须开 `want_card_meta`，否则圈公式出来的卡永远是「未分类」"
        );
 // 再一道兜底：模型不吐块时从母卡继承（拍板 A）。
        assert!(
            ask_body.contains("inherit_domain_from_mother("),
            "study_ask 必须有「模型不给学科就继承母卡」这一步，否则追问卡会随模型心情时有时无"
        );
    }

    /// 追问卡拿不到学科 ⇒ 继承母卡那一个。
    ///
    /// 真机实测（2026-10-23 06:00 / 06:01 两次追问）：模型两次都没吐结构化块，
    /// `[STUDY][ask][TERMS] 学科落库 kid=17 domains=[] 来源=未分类(模型没给)`。
    /// 这条规则就是给那种情况兜底的。
    #[test]
    fn ask_card_inherits_domain_from_mother_card() {
        let db = crate::db::open_in_memory().expect("内存库");
        let mother = knowledge::insert_knowledge(
            &db,
            "study:region",
            None,
            &knowledge::KnowledgeMeta {
                title: "话的基本含义".into(),
                summary: String::new(),
                body_md: "「话」是汉语里表示言语的字。".into(),
            },
        )
        .expect("插母卡");
        knowledge::set_domains(&db, mother, &["023".to_string()]).expect("母卡写学科");

        let kid = knowledge::insert_knowledge(
            &db,
            "study:ask",
            Some(mother),
            &knowledge::KnowledgeMeta {
                title: "这个字还能组什么词？".into(),
                summary: String::new(),
                body_md: "能组「说话」「电话」等词。".into(),
            },
        )
        .expect("插追问卡");

        inherit_domain_from_mother(&db, kid, mother, "[STUDY][ask][TERMS]");

        let conn = db.conn.lock();
        let doms = knowledge::get_domains(&conn, kid);
        let kws = knowledge::get_keywords(&conn, kid);
        drop(conn);
        assert_eq!(
            doms,
            vec!["023"],
            "追问卡必须继承母卡学科 —— 不继承它在图谱里就是「未分类」（造红：删掉那行调用）"
        );
        assert!(kws.is_empty(), "只继承学科，绝不继承关键词，实得 {kws:?}");
    }

    /// 母卡自己也没学科 ⇒ 追问卡保持未分类，不猜。
    ///
    /// 造的是真机现状：那 9 张老卡（id 1-5、10-13）`domains` 全是空串，
    /// 从它们问出来的追问卡**不许**因此凭空冒出一个学科。
    #[test]
    fn ask_card_stays_unclassified_when_mother_has_no_domain() {
        let db = crate::db::open_in_memory().expect("内存库");
        let mother = knowledge::insert_knowledge(
            &db,
            "study:region",
            None,
            &knowledge::KnowledgeMeta {
                title: "图片区域".into(),
                summary: String::new(),
                body_md: "老卡，学科是空的。".into(),
            },
        )
        .expect("插母卡");
        let kid = knowledge::insert_knowledge(
            &db,
            "study:ask",
            Some(mother),
            &knowledge::KnowledgeMeta {
                title: "这是啥？".into(),
                summary: String::new(),
                body_md: "答。".into(),
            },
        )
        .expect("插追问卡");

        inherit_domain_from_mother(&db, kid, mother, "[STUDY][ask][TERMS]");

        let conn = db.conn.lock();
        let doms = knowledge::get_domains(&conn, kid);
        drop(conn);
        assert!(doms.is_empty(), "母卡没学科就不抄，宁可未分类也不猜，实得 {doms:?}");
    }

    /// 追问卡自己已经有学科（模型给的）⇒ 继承**不许覆盖**。
    #[test]
    fn ask_card_keeps_its_own_domain_and_is_not_overwritten() {
        let db = crate::db::open_in_memory().expect("内存库");
        let mother = knowledge::insert_knowledge(
            &db,
            "study:region",
            None,
            &knowledge::KnowledgeMeta {
                title: "母卡".into(),
                summary: String::new(),
                body_md: "母卡正文。".into(),
            },
        )
        .expect("插母卡");
        knowledge::set_domains(&db, mother, &["023".to_string()]).expect("母卡写学科");
        let kid = knowledge::insert_knowledge(
            &db,
            "study:ask",
            Some(mother),
            &knowledge::KnowledgeMeta {
                title: "追问".into(),
                summary: String::new(),
                body_md: "追问正文。".into(),
            },
        )
        .expect("插追问卡");
        knowledge::set_domains(&db, kid, &["061".to_string()]).expect("追问卡自己写学科");

        inherit_domain_from_mother(&db, kid, mother, "[STUDY][ask][TERMS]");

        let conn = db.conn.lock();
        let doms = knowledge::get_domains(&conn, kid);
        drop(conn);
        assert_eq!(
            doms,
            vec!["061"],
            "模型已经判出学科就以它为准，继承不许覆盖，实得 {doms:?}"
        );
    }

    // ─────────────────────────────────────────────────────────────
 // 2026-11-18 ·「一模一样」批次：追问子卡清单
    // ─────────────────────────────────────────────────────────────
    //
    // 这三条守的是「卡片最下方那排追问标题」的**数据口径**。它们值钱的地方在于：
    // 口径错了界面上**看不出来** —— 列表有内容、标题也对，只是多了一条或少了一条。

    /// 造一张卡并返回它的 `code`。
    fn mk_card(db: &crate::db::Db, path_key: &str, parent: Option<i64>, title: &str) -> (i64, String) {
        let kid = knowledge::insert_knowledge(
            db,
            path_key,
            parent,
            &knowledge::KnowledgeMeta {
                title: title.to_string(),
                summary: String::new(),
                body_md: format!("{title}正文。"),
            },
        )
        .expect("插卡");
        let code = knowledge::get_code(db, kid).expect("取 code");
        (kid, code)
    }

    /// 没有任何追问 ⇒ 返回空清单（不是报错）。
    ///
    /// ── 为什么这条不能省 ──────────────────────────────────────────────────
    /// "查无结果"与"查询报错"在界面上都表现为"列表不出现"。若实现里把
    /// `query_map` 的空结果误当 Err 返回，用户看到的是每次打开卡都弹一句
    /// "追问清单查询失败" —— 而那正是**从来没追问过的卡**（绝大多数）。
    #[test]
    fn card_children_empty_when_never_asked() {
        let db = crate::db::open_in_memory().expect("内存库");
        let (_kid, code) = mk_card(&db, "study:region", None, "母卡");

        let got = card_children(&db, &code).expect("不该报错");
        assert!(got.is_empty(), "没有追问就该是空清单，实得 {got:?}");
    }

    /// 只列**追问**子卡：`answer` / `question` 在列，其它 kind 一律不列。
    ///
    /// ── 怎么造红 ────────────────────────────────────────────────────────
    /// 把 SQL 里的 `kind_tags IN ('answer','question')` 删掉 ⇒ 下面那张
    /// `concept` 派生卡会混进列表 ⇒ 立刻红。
    ///
    /// ── 为什么这条最值钱 ────────────────────────────────────────────────
    /// 追问链路上除了回答卡，还会派生**概念卡**（`spawn_term_cards`），
    /// 它的 `parent_id` 也挂在同一张母卡下。不做 kind 过滤的话，用户会看到
    /// 一排"追问"标题里混着几个词条名 —— 而且**点开也确实是张卡**，
    /// 于是没人会怀疑它是错列的。
    #[test]
    fn card_children_lists_only_ask_kinds() {
        let db = crate::db::open_in_memory().expect("内存库");
        let (mother, mother_code) = mk_card(&db, "study:region", None, "母卡");
        let (ask_kid, _) = mk_card(&db, "study:ask", Some(mother), "为什么会有滑移系");
        crate::conversation::mark_kind(&db, ask_kid, "answer").expect("标 answer");
        let (q_kid, _) = mk_card(&db, "panel:followup", Some(mother), "只问了还没答");
        crate::conversation::mark_kind(&db, q_kid, "question").expect("标 question");
        let (concept_kid, _) = mk_card(&db, "concept:term", Some(mother), "滑移系");
        crate::conversation::mark_kind(&db, concept_kid, "concept").expect("标 concept");

        let got = card_children(&db, &mother_code).expect("不该报错");
        let titles: Vec<&str> = got.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["为什么会有滑移系", "只问了还没答"],
            "只列追问（answer/question）、按产生顺序；概念派生卡不许混进来，实得 {titles:?}"
        );
        assert!(
            got.iter().all(|c| !c.code.trim().is_empty()),
            "每一条都必须带 code —— 前端点标题就靠它打开那张卡，缺了就只剩个点不动的死标题"
        );
    }

    /// 只列**直接子卡**，孙卡不列（否则一层层套下去列表会变成全链）。
    ///
    /// ── 为什么必须钉住 ──────────────────────────────────────────────────
    /// 追问可以一层层往下问（追问卡的追问卡）。若实现写成"递归收集后代"，
    /// 母卡下方会列出**整条链**，用户点开最旧那张也能看到全部 —— 看着"信息很全"，
    /// 实际上层级全丢了，而且层数一深列表会长到没边。
    /// 每张卡只该看到"它自己的下一层"。
    #[test]
    fn card_children_lists_direct_children_only() {
        let db = crate::db::open_in_memory().expect("内存库");
        let (mother, mother_code) = mk_card(&db, "study:region", None, "母卡");
        let (son, _son_code) = mk_card(&db, "study:ask", Some(mother), "第一层追问");
        crate::conversation::mark_kind(&db, son, "answer").expect("标 answer");
        let (grandson, _gc) = mk_card(&db, "study:ask", Some(son), "第二层追问");
        crate::conversation::mark_kind(&db, grandson, "answer").expect("标 answer");

        let got = card_children(&db, &mother_code).expect("不该报错");
        let titles: Vec<&str> = got.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["第一层追问"],
            "母卡只该看到直接下属那一层，孙卡不列，实得 {titles:?}"
        );
    }
}
