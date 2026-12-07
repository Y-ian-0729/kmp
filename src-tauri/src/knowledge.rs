// KMP 知识行 DAO（T04）
// 职责：编号落库（含层级 parent 入口）、get/星标置位、级联删除（只删本级上提 / 连带全删）。
// 纪律：表结构不改（字段已就绪）；updated_at 写入毫秒 epoch；任何失败返回 Err 由调用方记录。

use crate::db::Db;
use rusqlite::params;

fn log(msg: &str) {
    crate::log(msg);
}

/// 知识元信息（判读结果 → title/summary/body_md 的落库素材）。
#[derive(Debug, Clone, Default)]
pub struct KnowledgeMeta {
    /// 知识标题（名称非句子，≤20 字；由回答首句规整生成）
    pub title: String,
    /// 一句话简介（≤40 字）
    pub summary: String,
    /// 判读正文（answer 全文 / verdict 兜底）
    pub body_md: String,
}

/// 标题/简介生成（P0-1 方案 b：Rust 规则+截断，不依赖模型返回新字段）。
/// - 去掉首尾空白与句末标点 → 取首句到第一个句末标点/换行；
/// - title 截 ≤20 字；summary 截 ≤40 字。
fn first_sentence(s: &str) -> String {
    let t = s.trim();
    let cut = t
        .char_indices()
        .find(|(_, c)| matches!(c, '。' | '！' | '？' | ';' | '；' | '\n' | '\r'))
        .map(|(i, _)| i);
    match cut {
        Some(i) => t[..i].trim().to_string(),
        None => t.to_string(),
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        s.to_string()
    } else {
        // 含省略号总长 ≤ max：正文保留 max-1 字 + "…"
        let keep = max.saturating_sub(1).max(1);
        s.chars().take(keep).collect::<String>() + "…"
    }
}

/// 疑问套语的**尾部**黑名单（第 21 轮 · Q1-B）。
///
/// 按长度降序排（长的先试），`strip_interrogative` 靠 `rest.len() < cut` 取「剥得最干净」的那个。
///
/// ⚠ **这张表只对中文有效**（2026-12-07 · i18n P0-B3 记）。日/韩/泰/德/西/法的疑问尾
///   各是一套语法（`か` / `까` / `ไหม` / `ist` / `es` / `est-ce`），给每族写一张表
///   等于 7 × 12 条要语言专家审的词表；而这里剥尾的目的只是"别让一个问句当概念词"，
///   通用情形用「句末问号 + 拉丁疑问词前缀」就够。所以非中文走下面 `strip_generic`。
const INTERROGATIVE_TAILS: [&str; 12] = [
    "是怎么实现的", "是如何实现的", "是什么关系", "有哪些应用", "是哪些", "是什么",
    "有哪些", "如何实现", "怎么实现", "为什么", "怎么", "如何",
];

/// 剥掉判读原词**尾部**的疑问套语：「立方晶系晶向长度公式是什么？」→「立方晶系晶向长度公式」。
///
/// ⚠ **只剥尾部**，不动中间 —— 「如何理解晶向长度公式」里的「如何」是真内容的一部分。
/// ⚠ 也**不**顺手剥尾部的「的 / 是」：中文里「目的」「学习的目的」都以「的」结尾，
///   那样剥会把正常词切坏（本轮先想过、算过，放弃）。
///
/// **非中文走 `strip_interrogative_generic`**（2026-12-07 · i18n P0-B3）：
/// 上面那张表对「微分の幾何学的意味は何か」「미분의 의미는 무엇인가」一条都匹配不上，
/// 结果这些问句会整个被当成概念词（甚至带着问号）进图谱。
fn strip_interrogative(s: &str) -> String {
    if !s
        .chars()
        .any(|c| matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF))
    {
        return strip_interrogative_generic(s);
    }
    let mut t = s.trim();
    // 先吃句末标点，否则「X是什么？」里的「？」会挡住「是什么」的匹配
    t = t.trim_end_matches(|c: char| matches!(c, '？' | '?' | '。' | '！' | '!' | ' ' | '\t'));
    let mut cut = t.len();
    for tail in INTERROGATIVE_TAILS {
        if let Some(rest) = t.strip_suffix(tail) {
            if !rest.trim().is_empty() && rest.len() < cut {
                cut = rest.len();
            }
        }
    }
    t[..cut].trim().to_string()
}

/// 非中文的疑问尾剥离：**只剥标点与空白，不查疑问词表**。
///
/// 为什么比中文路径"保守这么多"（2026-12-07 · i18n P0-B3）：
/// 中文的疑问套语在**尾部**（「…是什么」「…怎么实现」），剥尾部天然安全。
/// 而德/西/法/英的疑问词在**开头**（`Was ist…` / `Qué es…` / `Qu'est-ce que…` / `What is…`），
/// 日/韩的在尾部但形状多变（`か` / `까` / `까요` / `인가`）。两边方向都不一样，
/// 硬塞进同一张"尾部表"必出错 —— 而**错的概念词会永久连错边**，比抽不出概念糟得多。
///
/// 所以这里只做一件确定的事：吃句末标点。剩下的交给下游
/// `clean_card_title`（它本来就要求「无句末标点」）。
///
/// ⚠ 副作用（已知、接受）：`Was ist Photosynthese` 剥完仍是整句，会被
///   `clean_card_title` 按长度/句法拒掉 ⇒ **抽不出概念**。
///   这是"抽不出"而不是"抽错"，符合方案 §4.7 的取舍。
fn strip_interrogative_generic(s: &str) -> String {
    s.trim()
        .trim_end_matches(|c: char| {
            c.is_whitespace() || matches!(c, '?' | '？' | '。' | '！' | '!' | '.' | '؟' | '؛')
        })
        .trim()
        .to_string()
}

/// 标题是否**真的在说圈选里的东西**：模型给的标题里至少要出现一个关键词原词。
///
/// 为什么要有这道校验（2026-11-23 · / m00378 ③）：
/// 提示词已经要求「标题必须含 terms 里的关键词原词」，但**提示词不是保证**。
/// 实测事故：圈选「新致杯」三个字，模型给了 `card_title="冠名杯赛的命名方式"`
/// 与 `terms=["新致杯"]` ⇒ 标题在描述**这个话题的类型**，不是**圈选的内容**，
/// 而这一级在 `pick_card_title` 里最优先，于是卡片顶着一个跟原文无关的名字。
/// ⇒ 模型标题若一个词都对不上，判为「它在替用户做概括」，**作废**，
///   让四级优先自然回落到 ②圈选原文 / ③要点 / ④判读原词。
///
/// 比对口径与图谱建边一致（`concept::normalize`）：忽略空白、全角/半角、大小写，
/// 且用**包含**而不是相等 —— 模型把「新致杯」写成「新致杯赛事」也算对上了。
/// 关键词为空时（模型没给 terms）**一律放行**：没有词可对，就不该冤枉模型。
pub fn title_covers_terms(title: &str, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }
    let t = crate::concept::normalize(title);
    if t.is_empty() {
        return true;
    }
    terms.iter().any(|w| {
        let n = crate::concept::normalize(w);
        !n.is_empty() && t.contains(&n)
    })
}

/// 定这张卡的**标题提示**：模型给的标题优先，但它必须「在说圈选里的东西」。
///
/// 两道关（2026-11-23 · / m00378）：
///   ① 模型标题里含任一关键词原词 ⇒ 就用它（这是模型看着原文起的名字，最贴切）；
///   ② 不含 ⇒ **作废**（它在替用户做概括），改用**第一个关键词本身**当标题。
///
/// 为什么 ② 不直接 `None` 交给 `pick_card_title` 往下回落：本机默认**关着本地认字**
/// （`local_ocr_enabled=false`），纯图圈选时 `evidence` 是空串 ⇒ 回落会直接跳到
/// `index[0]`，而 `index` 是**回答的目录**（「冠名杯赛的基本含义」这类），
/// 那又变成「名字来自 AI 回答」了 —— 正是 master 明令禁止的。
/// 关键词是提示词逼着模型**从圈选里逐字抄**出来的，是此刻唯一「只与圈选内容有关」的锚点。
///
/// 返回 `None` = 模型既没给合格标题、也没给关键词 ⇒ 让四级优先照常回落（旧行为）。
pub fn resolve_card_title_hint(model_title: Option<&str>, terms: &[String]) -> Option<String> {
    if let Some(t) = model_title.map(str::trim).filter(|t| !t.is_empty()) {
        if title_covers_terms(t, terms) {
            return Some(t.to_string());
        }
        crate::log(&format!(
            "[TITLE] 模型标题「{}」不含任何关键词 {:?} ⇒ 作废（改用关键词本身）",
            t, terms
        ));
    }
    // 关键词也得过一遍清洗：太短（1 字）/太长（>20 字）的串当标题不合适，宁可不给。
    terms
        .iter()
        .find_map(|w| kmp_judge::clean_card_title(w))
}

/// 卡片标题的**唯一推导点**（第 21 轮 · Q1-B / Q2-A / Q3-C）。
///
/// 四级优先（越靠前越可信）：
///   ① `card_title` —— 模型**显式**给的标题（接口已留；接线见后续批次）
///   ② `index[0]`  —— 模型给的**要点索引**第一条。实测它就是「六方晶系四轴指数」
///      「晶体排列具有周期性」「HCP与FCC间隙对比」这类 6-12 字术语
///      （全库 789/793 行的「### 要点」都由它来），质量远高于回答首句
///   ③ 剥掉疑问词的**判读原词**（「X是什么？」→「X」）
///   ④ 旧口径（回答首句截 20）—— 已知观感缺陷（§N.19），**只作最后兜底**
///
/// ⚠ 为什么不能再拿 ④ 当主路：它是 `first_sentence(回答)`，而《回答规范》第 1 条
/// **强制**首句写「结论」⇒ 两条规格方向相反，规范执行得越到位标题越错
/// （实测 751/793 条以「结论/这段/圈选」开头、111 组重名、只有 5 条像术语）。
pub fn pick_card_title(
    card_title: Option<&str>,
    index: &[String],
    verdict: &str,
    base_plain: &str,
    evidence: &str,
) -> String {
    if let Some(t) = card_title.and_then(kmp_judge::clean_card_title) {
        return t;
    }
    // ②' 「圈选了什么，标题就是什么」（第 27 轮）。
    //
    // ⚠ **只在圈选原文本来就干净时**采纳 —— `clean_card_title` 要求 ≤16 字、无句末标点、
    //   不以元话语开头，所以它天然只会收下「像名词的短串」。
    //   实测反例（必须落到下一级）：UIA 返回整块文本 56 字
    //   `KMP．第26轮一存量清理执行与澄清条C．层命令KMP“pnpmbuild——nOEminpxtscnPXSrC`
    //   —— 那种情况下**本地切出来的可能是 `KMP` 或别的垃圾**，
    //   而「自信的错误标题」比「不够贴切的标题」更糟。⇒ 不做本地切分，交给下一级/模型。
    if let Some(t) = kmp_judge::clean_card_title(evidence) {
        return t;
    }
    for kp in index {
        if let Some(t) = kmp_judge::clean_card_title(kp) {
            return t;
        }
    }
    if let Some(t) = kmp_judge::clean_card_title(&strip_interrogative(verdict)) {
        return t;
    }
    let head = first_sentence(base_plain);
    truncate_chars(
        if head.is_empty() {
            base_plain
        } else {
            head.as_str()
        },
        20,
    )
        .trim_end_matches(['.', '。', '，', ',', ':'])
        .to_string()
}

/// 由判读素材生成落库元信息（方案 b 规则；answer 有正文时用它，否则 verdict 兜底）。
///
/// 第 21 轮：**标题与摘要解耦**。改动前两者都取同一个 `first_sentence(base)`（只差截断 20/40），
/// 实测抽 400 条、400 条吻合 ⇒ 「标题」这一栏**零独立信息**。
/// 现在 title 走 `pick_card_title` 的四级优先，summary 保持旧口径。
///
/// `key_points` **同时是标题来源 ②**：它在主链路上就是模型给的 `index` —— 所以本次改动
/// 让两个主调用点**零改动**就拿到了「标题取要点[0]」的效果。
pub fn derive_meta(answer: &str, verdict: &str, key_points: &[String]) -> KnowledgeMeta {
    // 旧入口拿不到 evidence（它不在参数里）⇒ 传空串，行为与改动前一致。
    derive_meta_ex(answer, verdict, key_points, None, key_points, "")
}

/// 同 `derive_meta`，但允许把**模型显式给的标题**（Q1-B）额外带进来。
///
/// 为什么另起一个函数、而不是改签名：`derive_meta` 有两处主调用 + 多处测试在用，
/// 改签名会把影响面铺到每个调用点。**加一个可选入口、旧入口变薄封装** ⇒
/// 旧调用点零改动、行为可控。
pub fn derive_meta_ex(
    answer: &str,
    verdict: &str,
    key_points: &[String],
    card_title: Option<&str>,
    index: &[String],
    evidence: &str,
) -> KnowledgeMeta {
    let base = if !answer.trim().is_empty() {
        answer.trim()
    } else if !verdict.trim().is_empty() {
        verdict.trim()
    } else {
        "无有效判读内容"
    };
    // body：answer 全文（+要点）；answer 空 → verdict；全空 → 默认文案
    let mut body = String::new();
    if !answer.trim().is_empty() {
        body.push_str(answer.trim());
    } else if !verdict.trim().is_empty() {
        body.push_str(verdict.trim());
    } else {
        body.push_str(base);
    }
    if !key_points.is_empty() {
        body.push_str("\n\n### 要点\n");
        for kp in key_points.iter().filter(|k| !k.trim().is_empty()) {
            body.push_str(&format!("- {}\n", kp.trim()));
        }
    }
 // E3：title/summary 的来源必须**先剥 Markdown、再截断**。
    // 顺序不能反 —— 先截再剥时，`**` 可能被截成单个 `*`，那时再剥就剥不干净。
    let base_plain: String = base.chars().filter(|c| *c != '*').collect();
    let title_src = first_sentence(&base_plain);
    KnowledgeMeta {
        title: pick_card_title(card_title, index, verdict, &base_plain, evidence),
        summary: truncate_chars(title_src.as_str(), 40),
        body_md: body,
    }
}

/// 写入某张卡的**概念关键词**（V15 · 知识图谱地基）。
///
/// 存 JSON 数组文本（`["CPU","GPU"]`），空数组存 `""`。
/// ⚠ 为什么不用逗号分隔：概念里会出现英文逗号（`TCP, UDP`），分隔会被切错。
///
/// 为什么单独一个函数、而不是 `insert_knowledge` 的参数：
///   `insert_knowledge` 有 40+ 处调用（大半在测试里），加参数会连锁爆掉；
///   落库方（`context::persist_card_and_selection`）已经拿到 `knowledge_id`，
///   事后补一条 UPDATE 即可 —— 零签名改动。
///
/// ⚠ 空 `terms` 也要调用（写 `""`）：否则重复圈选同一内容时，
///   上一轮的关键词会**残留**在新卡的同一行上（去重命中复用行时不会清）。
pub fn set_keywords(db: &Db, id: i64, terms: &[String]) -> Result<(), String> {
    // 去空白、丢空串、去重（保序）—— 模型偶尔会给出空项或重复项。
    let mut clean: Vec<String> = Vec::new();
    for t in terms {
        let t = t.trim();
        if t.is_empty() || clean.iter().any(|c| c == t) {
            continue;
        }
        clean.push(t.to_string());
    }
    let json = serde_json::to_string(&clean).unwrap_or_else(|_| "[]".into());
    let conn = db.conn.lock();
    conn.execute(
        "UPDATE knowledge SET keywords=?1 WHERE id=?2",
        params![json, id],
    )
        .map_err(|e| format!("knowledge.keywords 写入失败: {e}"))?;
    Ok(())
}

/// 读某张卡的概念关键词（空 = 没写过 / 没有）。
pub fn get_keywords(conn: &rusqlite::Connection, id: i64) -> Vec<String> {
    let raw: String = conn
        .query_row(
            "SELECT COALESCE(keywords,'') FROM knowledge WHERE id=?1",
            params![id],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if raw.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str::<Vec<String>>(&raw).unwrap_or_default()
}

/// 写某张卡的**学科类别代号**（V16 建列 · V17 换体系 · ISCED-F 2013 第二层 3 位码）。
///
/// 存什么：3 位 ISCED 代号（如 `071` 工程与工程行业），JSON 数组文本，空数组存 `""`。
/// 与 `set_keywords` 同一套约定：空也要写（防重复圈选时残留上一张的类别），
/// 且事后补一条 UPDATE 而不改 `insert_knowledge` 签名。
///
/// ⚠ 校验在这一层做，两道关：
///   ① 必须**在 29 类白名单里**（`kmp_judge::domains::is_valid_domain`）——
///      旧体系的 `0812`、模型自造的 `999`、写中文名、写「053 物理科学」
///      一律丢弃，**绝不猜一个最近的类别顶上**；
/// ② 一张卡**最多留一个**（卡片只有一个谱系）。
///      传进来多个时只取第一个合法的 —— 这正是"模型给了两个就按第一个算"的口径，
///      不做票数统计（票数统计在 `lib.rs` 那一层已经做完才进来）。
///
/// 为什么要连白名单一起校验而不是只查「3 位数字」：只查位数的话，
/// 模型给个 `999` 也会被存进库，图谱上就会长出一个永远空着的第 30 个谱系。
pub fn set_domains(db: &Db, id: i64, codes: &[String]) -> Result<(), String> {
    let mut clean: Vec<String> = Vec::new();
    for c in codes {
        let c = c.trim();
        // 模型偶尔写成「053 物理科学」，切出前 3 位再校验白名单
        let first3: String = c.chars().take(3).collect();
        if !kmp_judge::domains::is_valid_domain(&first3) {
            continue;
        }
        if clean.iter().any(|x| x == &first3) {
            continue;
        }
        clean.push(first3);
        // 一张卡只挂一个谱系
        break;
    }
    let json = serde_json::to_string(&clean).unwrap_or_else(|_| "[]".into());
    let conn = db.conn.lock();
    conn.execute(
        "UPDATE knowledge SET domains=?1 WHERE id=?2",
        params![json, id],
    )
        .map_err(|e| format!("knowledge.domains 写入失败: {e}"))?;
    Ok(())
}

/// 读某张卡的学科代号（空 = 没写过 / 没有）。
pub fn get_domains(conn: &rusqlite::Connection, id: i64) -> Vec<String> {
    let raw: String = conn
        .query_row(
            "SELECT COALESCE(domains,'') FROM knowledge WHERE id=?1",
            params![id],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if raw.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str::<Vec<String>>(&raw).unwrap_or_default()
}

/// 按父节点落库一条知识行（P0-1·5 层级入口，函数级）。
/// - parent=None：顶层（不多余说明，直接走 alloc_code None）；
/// - parent=Some(pid)：alloc_code(parent) 生成 8+2n 位子编号，depth=父+1，level_seq=尾段序号。
/// 入参 body 由 pid.to_code() 保证唯一；单事务内完成编号分配 + 插入。
pub fn insert_knowledge(
    db: &Db,
    path_key: &str,
    parent: Option<i64>,
    meta: &KnowledgeMeta,
) -> Result<i64, String> {
    let cid = crate::code::alloc_code(db, path_key, parent).map_err(|e| e.to_string())?;
    let conn = db.conn.lock();
    let now_ms = chrono::Local::now().timestamp_millis();
    let (depth, level_seq) = match parent {
        None => (0, None),
        Some(pid) => {
            let pdepth: i64 = conn
                .query_row(
                    "SELECT depth FROM knowledge WHERE id=?1",
                    params![pid],
                    |r| r.get(0),
                )
                .map_err(|e| format!("父节点读取失败: {e}"))?;
            // level_seq 列类型为 TEXT：同层序号用定长 2 位十六进制字符串（与 code 尾段一致）
            let seq = cid.levels.last().map(|&b| format!("{:02x}", b));
            (pdepth + 1, seq)
        }
    };
    conn.execute(
        "INSERT INTO knowledge(code, path_id, parent_id, depth, level_seq, title, summary, body_md, got, starred, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, ?9, ?9)",
        params![
            cid.to_code(),
            cid.path_id,
            parent,
            depth,
            level_seq,
            meta.title,
            meta.summary,
            meta.body_md,
            now_ms
        ],
    )
    .map_err(|e| format!("knowledge 落库失败: {e}"))?;
    Ok(conn.last_insert_rowid())
}

/// 记忆体系存量基线（阶段 F，拍板 #4）：迁移 v3 时记录的最大 knowledge.id。
///
/// **语义（原注释把方向说反了，2026-09-22 实测更正）**：
/// graph / learn / export / conversation 一律**只认 `id > baseline` 的卡**
/// —— 即新体系产生的卡（见 `graph.rs` 的 `WHERE ... AND id > ?2`）；
/// 旧卡（`id <= baseline`）保留在库里，但不参与展示与关联。
///
/// ⚠ **因此 `baseline` 必须等于「当前库里已有的最大 id」**：
/// 它是在迁移时按 `COALESCE(MAX(id), 0)` 写的。**清空 knowledge 表后必须一并重置为 0**，
/// 否则新写的第一张卡（`id = 1`）会因 `1 > 1` 为假而被静默漏掉
/// —— 2026-09-22 全量清库后就撞上了这个（`baseline` 仍是旧值 1）。
/// 缺省 0（空库/未迁移时不过滤，所有卡都算新卡）。
pub fn baseline_id(conn: &rusqlite::Connection) -> i64 {
    conn.query_row(
        "SELECT CAST(value AS INTEGER) FROM meta WHERE key='baseline_knowledge_id'",
        [],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

/// 置位 get/星标（P0-2·1 DAO；字段已存在，禁止新增迁移）。
pub fn set_knowledge_flags(db: &Db, id: i64, got: bool, starred: bool) -> Result<(), String> {
    let conn = db.conn.lock();
    let now_ms = chrono::Local::now().timestamp_millis();
    conn.execute(
        "UPDATE knowledge SET got=?1, starred=?2, updated_at=?3 WHERE id=?4",
        params![if got { 1 } else { 0 }, if starred { 1 } else { 0 }, now_ms, id],
    )
    .map_err(|e| format!("置位失败: {e}"))?;
    Ok(())
}

/// 查询某条是否有下级。
pub fn has_children(db: &Db, id: i64) -> Result<bool, String> {
    let conn = db.conn.lock();
    let n: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM knowledge WHERE parent_id=?1",
            params![id],
            |r| r.get(0),
        )
        .map_err(|e| format!("下级查询失败: {e}"))?;
    Ok(n > 0)
}

/// 删除（P0-3）：
/// - cascade=true：删除本条，**由外键级联**连带删除 ——
///   子孙（`parent_id` 自引用 CASCADE）· `context_block` · `selection` · `graph_edge` ·
///   **`conversation_session`（`root_knowledge_id` CASCADE）及其全部 `conversation_msg`**；
///   另有 `conversation_msg.ref_knowledge_id` 为 SET NULL（消息留下、引用清空）。外键已启用
///   （`db.rs` 里 `foreign_keys = ON`），所以上述级联**真的会触发**。
/// - cascade=false（只删本级）：先把直接下级"上提一层"（parent_id 挂到本条的 parent_id，depth-1），再删本条。
///   连线删除（多代）在 SQLite 需要逐层上提：这里从最深→最浅逐代执行，见 delete_self_promote。
///   ⚠ **本分支同样会触发上面那条 `conversation_session` 级联** —— 最后一步仍是 `DELETE FROM knowledge`。
/// ⚠ **删一张卡常常等于删一条会话**：判读链会为**每一个** knowledge 行开一条会话
///   （`main.rs:1925` 主路径 / `main.rs:2243` 回落路径调
///   `find_or_create_session(db, pc.knowledge_id)`，用行自身 id 当会话根）。
///   2026-09-23 实测：281 条「有 DB 行、无 .md」的行里 **277 条正是会话根**，
///   删掉它们会连带删 **277 条会话 / 553 条消息**（全库 786 会话 / 1575 消息的 35%）。
///   ⇒ 调用方若要在 UI 上放开「删除卡片」，应先告知这条影响面（见
///   `KMP-P0-1b-存量处置-预演与签字清单.html`）。
pub fn delete_knowledge(db: &Db, id: i64, cascade: bool) -> Result<(), String> {
    let conn = db.conn.lock();
    if cascade {
        conn.execute("DELETE FROM knowledge WHERE id=?1", params![id])
            .map_err(|e| format!("级联删除失败: {e}"))?;
        return Ok(());
    }
    // 只删本级：递归上提（先深后浅），保证任何深度的孙辈最终挂到被删节点的父级
    delete_self_promote(&conn, id)?;
    Ok(())
}

/// 只删本级：把直接下级"上提一层"（挂到被删节点的父级），后代 depth 整体 -1，再删本条。
/// 语义裁定：直接子级的 parent_id → 被删节点父级；孙辈 parent 不变（仍挂原父），
/// 但整棵子树绝对深度减 1（原父上提一层）。不会变孤儿、不会被误删。
fn delete_self_promote(conn: &rusqlite::Connection, id: i64) -> Result<(), String> {
    // 被删节点的 parent_id（上提目标）
    let target_parent: Option<i64> = conn
        .query_row(
            "SELECT parent_id FROM knowledge WHERE id=?1",
            params![id],
            |r| r.get(0),
        )
        .ok();
    // 收集整棵后代（不含被删节点）：子级 + 孙辈…
    let mut stack: Vec<i64> = vec![id];
    let mut descendants: Vec<i64> = Vec::new();
    while let Some(cur) = stack.pop() {
        let children: Vec<i64> = {
            let mut stmt = conn
                .prepare("SELECT id FROM knowledge WHERE parent_id=?1")
                .map_err(|e| format!("子级查询失败: {e}"))?;
            let rows: Vec<i64> = stmt
                .query_map(params![cur], |r| r.get(0))
                .map_err(|e| format!("子级查询失败: {e}"))?
                .collect::<rusqlite::Result<Vec<i64>>>()
                .map_err(|e| format!("子级查询失败: {e}"))?;
            rows
        };
        for c in children {
            if c != id && !descendants.contains(&c) {
                descendants.push(c);
                stack.push(c);
            }
        }
    }
    let now_ms = chrono::Local::now().timestamp_millis();
    // ① 全部后代 depth -1（原父上提一层，层级整体上移）
    for c in &descendants {
        conn.execute(
            "UPDATE knowledge SET depth=depth-1, updated_at=?2 WHERE id=?1",
            params![c, now_ms],
        )
        .map_err(|e| format!("后代深度调整失败: {e}"))?;
    }
    // ② 直接子级挂到被删节点的父级
    conn.execute(
        "UPDATE knowledge SET parent_id=?1, updated_at=?2 WHERE parent_id=?3",
        params![target_parent, now_ms, id],
    )
    .map_err(|e| format!("子级上提失败: {e}"))?;
    conn.execute("DELETE FROM knowledge WHERE id=?1", params![id])
        .map_err(|e| format!("删除失败: {e}"))?;
    Ok(())
}

/// 读取单条（取证用：真实落库字段值）。
#[derive(Debug, serde::Serialize)]
pub struct KnowledgeRow {
    pub id: i64,
    pub code: String,
    pub parent_id: Option<i64>,
    pub depth: i64,
    pub level_seq: Option<String>,
    pub title: String,
    pub summary: String,
    pub body_md: String,
    pub got: i64,
    pub starred: i64,
    pub created_at: i64,
}

pub fn get_knowledge(db: &Db, id: i64) -> Result<KnowledgeRow, String> {
    let conn = db.conn.lock();
    conn.query_row(
        "SELECT id, code, parent_id, depth, level_seq, title, summary, body_md, got, starred, created_at
         FROM knowledge WHERE id=?1",
        params![id],
        |r| {
            Ok(KnowledgeRow {
                id: r.get(0)?,
                code: r.get(1)?,
                parent_id: r.get(2)?,
                depth: r.get(3)?,
                level_seq: r.get(4)?,
                title: r.get(5)?,
                summary: r.get(6)?,
                body_md: r.get(7)?,
                got: r.get(8)?,
                starred: r.get(9)?,
                created_at: r.get(10)?,
            })
        },
    )
    .map_err(|e| format!("读取失败: {e}"))
}

// ── T04 Tauri 命令（命名已核对：与 generate_handler 现有列表无冲突）──
// 既有命令前缀 review_/settings_/scheduler_/fsrs_/rel_/rec_/card_/vault_io:: 等；
// （原列表里的 weak_ 前缀随薄弱体系于 2026-09-27 下线）
// 本轮新增以 knowledge_ 开头，明显区分且无重名。

/// 置位 get/星标（前端点击后调用）。
#[tauri::command]
pub fn knowledge_set_flags(id: i64, got: bool, starred: bool) -> Result<(), String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    set_knowledge_flags(db, id, got, starred)
}

/// 查询某条是否有下级（删除前询问用）。
#[tauri::command]
pub fn knowledge_has_children(id: i64) -> Result<bool, String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    has_children(db, id)
}

/// 删除：cascade=true 连下级全删；false 只删本级（下级上提一层）。
#[tauri::command]
pub fn knowledge_delete(id: i64, cascade: bool) -> Result<(), String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    log(&format!("[T04] 删除 id={id} cascade={cascade}"));
    delete_knowledge(db, id, cascade)
}

/// 读取单条（前端展示 / 真机取证）。
#[tauri::command]
pub fn knowledge_get(id: i64) -> Result<KnowledgeRow, String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    get_knowledge(db, id)
}

/// 取某条编号（context 落库回执用）。
pub fn get_code(db: &Db, id: i64) -> Result<String, String> {
    let conn = db.conn.lock();
    conn.query_row("SELECT code FROM knowledge WHERE id=?1", params![id], |r| {
        r.get(0)
    })
        .map_err(|e| format!("读取 code 失败: {e}"))
}

/// `code` → `knowledge.id`（`get_code` 的逆向）。
///
/// 存在的理由（批8 追问）：前端拿到的是**卡片 code**（`ExplainCard.code`，也是
/// 卡片 frontmatter 的 `code`），而"把追问回答挂到这张卡下"要的是 `knowledge.id`。
/// 这个转换只应有**一处**实现 —— 调用方各自写一遍 `SELECT id FROM knowledge WHERE code=?`
/// 时，任一处写错（比如忘了 `trim` 或漏了 `WHERE`）都只在追问链上才暴露。
pub fn id_by_code(db: &Db, code: &str) -> Result<i64, String> {
    let c = code.trim();
    if c.is_empty() {
        return Err("code 为空，无法定位 knowledge 行".into());
    }
    let conn = db.conn.lock();
    conn.query_row("SELECT id FROM knowledge WHERE code=?1", params![c], |r| {
        r.get(0)
    })
        .map_err(|e| format!("找不到 code={c} 的 knowledge 行: {e}"))
}

// ─────────────────────────────────────────────────────────────
// P1-2：SM-2 实现**已删除**，复习算法统一到 FSRS
// ─────────────────────────────────────────────────────────────
// 删除理由（不是简化，是消除分叉）：本文件原有的 `sm2_next_interval` 是
// `learn.rs` 的私有算法源，而复习页走 `fsrs::next_state` —— 同一张卡因此有两个
// 「下次复习日」，`learn_due`（SQLite）与 `scheduler::get_due_today`（Vault）的
// 今日队列不是同一份。
// 现在算法源唯一：`fsrs::next_state`（本模块不再持有任何调度算法）。
//
// 注意：SQLite 的 `knowledge.due` / `review_interval` / `mastery` / `got` 字段**保留**，
// 但它们降级为「FSRS 结果的物化视图」（由 `fsrs::sync_sqlite_schedule` 写），
// 供 `learn_due` 这类纯 SQL 查询使用 —— 不再有独立的算法逻辑。

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn setup() -> Db {
        open_in_memory().expect("内存库")
    }

    fn meta_of(body: &str) -> KnowledgeMeta {
        KnowledgeMeta {
            title: "测试知识".into(),
            summary: "一句话简介".into(),
            body_md: body.to_string(),
        }
    }

    /// 顶层插入：depth=0, level_seq=None；title/summary/body 真实落库非空。
    #[test]
    fn insert_top_level_with_full_meta() {
        let db = setup();
        let m = KnowledgeMeta {
            title: "Rust 所有权规则".into(),
            summary: "所有权是 Rust 的核心内存安全机制".into(),
            body_md: "Rust 中每个值有且只有一个所有者，移动所有权后原变量失效。".into(),
        };
        let kid = insert_knowledge(&db, "github:owner/repo", None, &m).unwrap();
        let row = get_knowledge(&db, kid).unwrap();
        assert_eq!(row.depth, 0);
        assert_eq!(row.level_seq, None);
        assert_eq!(row.title, "Rust 所有权规则");
        assert_eq!(row.summary, "所有权是 Rust 的核心内存安全机制");
        assert_eq!(row.body_md, "Rust 中每个值有且只有一个所有者，移动所有权后原变量失效。");
        assert_eq!(row.got, 0);
        assert_eq!(row.starred, 0);
        assert!(row.created_at > 1_700_000_000_000, "created_at 应为毫秒 epoch");
        // code 顶层应为 00000000（首个 path 首个 answer）
        assert_eq!(row.code, "00000000");
    }

    /// P0-1·5：同一父下连续插入 11 个子节点 → 编号 01…0a,0b 正常进位（8+2n 位子编号），depth/level_seq 正确。
    #[test]
    fn insert_11_children_under_same_parent_rollover() {
        let db = setup();
        let top = insert_knowledge(&db, "github:foo/bar", None, &meta_of("顶层")).unwrap();
        let expected = [
            "0000000001",
            "0000000002",
            "0000000003",
            "0000000004",
            "0000000005",
            "0000000006",
            "0000000007",
            "0000000008",
            "0000000009",
            "000000000a",
            "000000000b",
        ];
        for (i, exp) in expected.iter().enumerate() {
            let kid = insert_knowledge(
                &db,
                "github:foo/bar",
                Some(top),
                &meta_of(&format!("子{}", i + 1)),
            )
            .unwrap();
            let row = get_knowledge(&db, kid).unwrap();
            assert_eq!(row.code, *exp, "第 {} 个子节点编号错误", i + 1);
            assert_eq!(row.depth, 1);
            let seq_expected = format!("{:02x}", i + 1);
            assert_eq!(row.level_seq.as_deref(), Some(seq_expected.as_str()), "同层序号应为 {seq_expected}");
            assert_eq!(row.parent_id, Some(top));
        }
    }

    /// P0-2·4：置位→读回→复位 往返（直接 UPDATE knowledge 表，套 DAO）。
    #[test]
    fn set_flags_roundtrip() {
        let db = setup();
        let kid = insert_knowledge(&db, "github:foo/bar", None, &meta_of("内容")).unwrap();
        set_knowledge_flags(&db, kid, true, true).unwrap();
        let row = get_knowledge(&db, kid).unwrap();
        assert_eq!(row.got, 1);
        assert_eq!(row.starred, 1);
        // 复位
        set_knowledge_flags(&db, kid, false, false).unwrap();
        let row = get_knowledge(&db, kid).unwrap();
        assert_eq!(row.got, 0);
        assert_eq!(row.starred, 0);
        // 单侧置位
        set_knowledge_flags(&db, kid, false, true).unwrap();
        let row = get_knowledge(&db, kid).unwrap();
        assert_eq!(row.got, 0);
        assert_eq!(row.starred, 1);
    }

    /// P0-3·5①：有下级时"只删本级" → 下级仍存在，parent 上提为被删节点的父级，depth 减 1。
    #[test]
    fn delete_self_promotes_children() {
        let db = setup();
        let top = insert_knowledge(&db, "github:foo/bar", None, &meta_of("顶层")).unwrap();
        let mid = insert_knowledge(&db, "github:foo/bar", Some(top), &meta_of("中")).unwrap();
        let leaf = insert_knowledge(&db, "github:foo/bar", Some(mid), &meta_of("叶")).unwrap();
        let leaf2 = insert_knowledge(&db, "github:foo/bar", Some(mid), &meta_of("叶2")).unwrap();

        assert!(has_children(&db, mid).unwrap());
        delete_knowledge(&db, mid, false).unwrap();

        // 下级仍存在，parent 上提到 top，depth-1（原 depth=2 → 1）
        let l1 = get_knowledge(&db, leaf).unwrap();
        assert_eq!(l1.parent_id, Some(top));
        assert_eq!(l1.depth, 1);
        let l2 = get_knowledge(&db, leaf2).unwrap();
        assert_eq!(l2.parent_id, Some(top));
        assert_eq!(l2.depth, 1);
        // 被删节点本身不存在
        assert!(get_knowledge(&db, mid).is_err());
        // top 仍有 2 个下级（未变孤儿）
        assert!(has_children(&db, top).unwrap());
    }

    /// P0-3·5①扩展：三级链路上提 —— 孙辈也保留且挂到正确的祖先。
    #[test]
    fn delete_self_promotes_grandchildren() {
        let db = setup();
        let top = insert_knowledge(&db, "github:foo/bar", None, &meta_of("顶层")).unwrap();
        let mid = insert_knowledge(&db, "github:foo/bar", Some(top), &meta_of("中")).unwrap();
        let leaf = insert_knowledge(&db, "github:foo/bar", Some(mid), &meta_of("叶")).unwrap();
        let grand = insert_knowledge(&db, "github:foo/bar", Some(leaf), &meta_of("孙")).unwrap();

        delete_knowledge(&db, mid, false).unwrap();
        // 叶子上提到 top（直接下级上提一层）
        let l = get_knowledge(&db, leaf).unwrap();
        assert_eq!(l.parent_id, Some(top));
        assert_eq!(l.depth, 1);
        // 孙辈保持挂在其原父（leaf）下，随之上移一层：depth 2
        let g = get_knowledge(&db, grand).unwrap();
        assert_eq!(g.parent_id, Some(leaf), "孙辈应保持挂原父");
        assert_eq!(g.depth, 2, "孙辈深度随父上提后为 2");
    }

    /// P0-3·5②：连带删除（cascade=true）→ 子孙全部消失（ON DELETE CASCADE 真实生效）。
    #[test]
    fn delete_cascade_removes_descendants() {
        let db = setup();
        let top = insert_knowledge(&db, "github:foo/bar", None, &meta_of("顶层")).unwrap();
        let a = insert_knowledge(&db, "github:foo/bar", Some(top), &meta_of("A")).unwrap();
        let a1 = insert_knowledge(&db, "github:foo/bar", Some(a), &meta_of("A1")).unwrap();
        let b = insert_knowledge(&db, "github:foo/bar", Some(top), &meta_of("B")).unwrap();

        delete_knowledge(&db, top, true).unwrap();
        assert!(get_knowledge(&db, top).is_err());
        assert!(get_knowledge(&db, a).is_err());
        assert!(get_knowledge(&db, a1).is_err());
        assert!(get_knowledge(&db, b).is_err());
        // 库中知识行归零
        let conn = db.conn.lock();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM knowledge", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "级联删除后 knowledge 应为空");
    }

    /// derive_meta 规则：title≤20 字（名称非句子）、summary≤40 字、body_md 含要点。
    #[test]
    fn derive_meta_rules() {
        let answer = "Rust 的所有权系统是它内存安全的核心保证。每个值在同一时刻只能有一个所有者。";
        let m = derive_meta(answer, "", &["所有权".to_string(), "内存安全".to_string()]);
        // 第 21 轮 · Q1-B：title **不再取回答首句**，改为取要点[0]。
        // 旧口径（首句截 20）与《回答规范》第 1 条「第 1 句给结论」方向相反 ——
        // 规范执行得越到位标题越错（实测 751/793 条以「结论/这段/圈选」开头，§N.19）。
        assert_eq!(m.title, "所有权", "标题应取要点[0]，不再是回答首句的残片");
        assert!(m.title.chars().count() <= 16, "标题 ≤16 字上限");
        assert!(m.summary.chars().count() <= 40);
        assert_eq!(m.summary, "Rust 的所有权系统是它内存安全的核心保证"); // ≤40 不截断
        assert!(m.body_md.contains("### 要点"), "body 应含要点段");
        assert!(m.body_md.contains("- 所有权"));
        // answer 空 → verdict 兜底
        let m2 = derive_meta("", "判读不确定：模型未给出", &[]);
        assert!(!m2.body_md.is_empty());
        assert!(m2.title.contains("判读不确定"));
        // answer 为空且 key_points 为空 → 默认文案
        let m3 = derive_meta("", "", &[]);
        assert_eq!(m3.body_md, "无有效判读内容");
    }

 /// E3/E4：title/summary 必须先剥 Markdown 再截断。
    /// （顺序反了的话，`**` 会被截成单个 `*`，再剥就剥不净。）
    #[test]
    fn derive_meta_strips_markdown_before_truncating() {
        let m = derive_meta(
            "**释放点**：离开作用域即释放。后续还有更多说明文字。",
            "",
            &[],
        );
        assert!(!m.title.contains('*'), "title 不得残留星号: {}", m.title);
        assert!(!m.summary.contains('*'), "summary 不得残留星号: {}", m.summary);
        assert!(
            m.title.starts_with("释放点"),
            "首句应从加粗短句的正文开始（星号已剥）: {}",
            m.title
        );
    }

 /// 回执取证（ 自检1）：真实落库一条记录并打印全部字段，证明不再是窗口标题/空正文。
    #[test]
    fn real_row_fields_evidence() {
        let db = setup();
        let meta = derive_meta(
            "Rust 的所有权系统通过移动语义确保每个值只有一个所有者，编译期即可杜绝悬垂引用与数据竞争。",
            "Rust 所有权",
            &["移动语义".to_string(), "编译期安全".to_string()],
        );
        let kid = insert_knowledge(&db, "web:example.com/docs", None, &meta).unwrap();
        let row = get_knowledge(&db, kid).unwrap();
        println!(
            "[T04-取证] code={} title={} summary={} body_head={} got={} starred={} created_at_ms={} depth={} parent={:?}",
            row.code,
            row.title,
            row.summary,
            row.body_md.chars().take(60).collect::<String>(),
            row.got,
            row.starred,
            row.created_at,
            row.depth,
            row.parent_id,
        );
        // 断言：title 非窗口标题（≤20 字且含判读内容）、body 非空、时间毫秒级
        assert_ne!(row.title, "example.com"); // 非 URL/窗口标题
        assert!(row.title.chars().count() <= 20);
        assert!(row.body_md.len() > 20, "正文非空");
        assert!(row.created_at > 1_700_000_000_000, "毫秒 epoch");
    }

 /// P0-2·5①：追问落库生成子编号（8+2n）且 parent_id/depth/level_seq 正确。
    /// 模拟 panel_ask 语义：父=刚落库的圈选知识，追问=insert_knowledge(parent)。
    #[test]
    fn panel_followup_creates_child_chain() {
        let db = setup();
        // 顶层（模拟圈选落库）
        let top = insert_knowledge(&db, "web:example.com/docs", None, &meta_of("Rust 所有权")).unwrap();
        let cid = crate::code::alloc_code(&db, "panel:followup", Some(top)).unwrap();
        assert_eq!(cid.levels.len(), 1, "追问一层 = 1 级子编号");
        assert_eq!(cid.to_code().len(), 10, "8+2n = 10 位子编号");
        // 落库（复用 alloc_code 同款逻辑的 insert_knowledge）
        let kid = insert_knowledge(
            &db,
            "panel:followup",
            Some(top),
            &meta_of("追问：所有权转移"),
        )
        .unwrap();
        let row = get_knowledge(&db, kid).unwrap();
        assert_eq!(row.parent_id, Some(top), "父 id 正确");
        assert_eq!(row.depth, 1, "depth = 父+1");
        assert_eq!(row.level_seq.as_deref(), Some("01"), "level_seq 应为 01");
        assert_ne!(row.code, "00000000");
    }

 /// P0-2·5②：同一父下连续追问编号互不冲突（UNIQUE code 不炸），且递增。
    #[test]
    fn panel_followups_do_not_collide() {
        let db = setup();
        let top = insert_knowledge(&db, "web:a.io", None, &meta_of("顶层")).unwrap();
        let mut codes = Vec::new();
        for i in 0..5 {
            let kid = insert_knowledge(
                &db,
                "panel:followup",
                Some(top),
                &meta_of(&format!("追问{i}")),
            )
            .unwrap();
            let row = get_knowledge(&db, kid).unwrap();
            codes.push(row.code.clone());
            assert_eq!(row.parent_id, Some(top));
        }
        let mut sorted = codes.clone();
        sorted.sort();
        assert_eq!(codes, sorted, "子编号应递增（01,02,03,04,05）");
        // 无重复（UNIQUE 约束兜底）
        let uniq: std::collections::HashSet<_> = codes.iter().collect();
        assert_eq!(uniq.len(), codes.len(), "编号不得冲突");
        // 层级未增长（同父）
        let n: i64 = {
            let conn = db.conn.lock();
            conn.query_row(
                "SELECT COUNT(*) FROM knowledge WHERE parent_id=?1",
                params![top],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(n, 5, "5 个追问都挂在同一父下");
    }

 /// 回执4：只读查询生产 DB（%LOCALAPPDATA%\kmp\kmp-v2.db）最近 knowledge 行，
    /// 打印 code/parent_id/depth/level_seq/title 供回执取证。默认 #[ignore]（只读、不造数据）。
    #[test]
    #[ignore = "生产库只读取证，联调用"]
    fn print_prod_db_knowledge_rows() {
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        let db_path = std::path::PathBuf::from(base).join("kmp").join("kmp-v2.db");
        let db = match crate::db::open(&db_path) {
            Ok(d) => d,
            Err(e) => {
                println!("[PROD-DB] 打开失败 {db_path:?}: {e}");
                return;
            }
        };
        let conn = db.conn.lock();
        // 先打印真实列名（避免列名记忆错误导致 0 行取证）
        let cols: Vec<String> = conn
            .prepare("PRAGMA table_info(knowledge)")
            .and_then(|mut st| {
                st.query_map([], |r| r.get::<_, String>(1))
                    .map(|rows| rows.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();
        println!("[PROD-DB] 列名: {:?}", cols);
        let rows: Vec<(String, String, i64, Option<i64>, Option<String>, i64)> = conn
            .prepare("SELECT code,title,depth,parent_id,level_seq,created_at FROM knowledge ORDER BY created_at DESC LIMIT 8")
            .and_then(|mut st| {
                st.query_map([], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
                })
                .map(|rows| rows.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();
        println!("[PROD-DB] 最近 {}/{} 行（真实生产库 {:?}）", rows.len(), {
            conn.query_row("SELECT COUNT(*) FROM knowledge", [], |r| r.get::<_, i64>(0)).unwrap_or(0)
        }, db_path);
        for (code, title, depth, pid, lseq, ts) in rows {
            println!("[PROD-DB] code={code} parent={pid:?} depth={depth} level_seq={lseq:?} title={title} created_at={ts}");
        }
    }

 /// 自检4：模拟「流式完整正文 → derive_meta → insert」落库，打印 title/summary/body_md，
    /// 证明落库素材取自流式全文（未被 256/512 token 截断，结构完整）。
    #[test]
    fn stream_full_text_persist_evidence() {
        let db = setup();
        // 模拟流式收集到的完整正文（重复 3 次构造长文，>300 字，等同圈选一大段的回答）
        let paragraph = "Rust 的所有权系统是它内存安全的核心保证：每个值在同一时刻只能有一个所有者。\
通过移动语义与借用检查器，编译期即可杜绝悬垂引用与数据竞争，既保证安全又不牺牲 C/C++ 级别的性能。";
        let full = paragraph.repeat(3);
        let meta = derive_meta(&full, "已懂", &[]);
        let kid = insert_knowledge(&db, "popup:stream-fulltext", None, &meta).unwrap();
        let row = get_knowledge(&db, kid).unwrap();
        println!(
            "[STREAM-PERSIST] code={} title={} summary_len={} body_chars={} parent={:?} depth={}",
            row.code, row.title, row.summary.chars().count(), row.body_md.chars().count(), row.parent_id, row.depth
        );
        assert!(row.body_md.contains("所有权系统"), "正文取自流式全文");
        assert!(row.body_md.chars().count() > 100, "正文完整未被截断");
        assert!(row.title.chars().count() <= 20, "title 截 ≤20 字");
        assert!(!row.body_md.contains("JSON"), "正文是自然语言而非 JSON 结构");
    }

 /// 自检1：真实网络 10 轮追问链（模拟 panel_ask 主链路逻辑：历史累积 → trim →
    /// 复用 model_stream_prompt → stream_judge → 落库），统计每轮 成败/prompt_bytes/首字延迟/耗时/落库，
    /// 第 10 轮 prompt 长度证据；末尾加一次「带图对照」量测首字延迟影响。
    #[test]
    #[ignore = "真实网络，联调用"]
    fn panel_ask_chain_bench_10() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            use futures_util::StreamExt;
            let db = crate::db::open_in_memory().unwrap();
            let mut history: Vec<(String, String)> = Vec::new();
            let mut ok = 0usize;
            let mut last_prompt_chars = 0usize;
            let questions = [
                "什么是 Rust 的所有权系统？",
                "借用检查器如何工作？",
                "移动语义和拷贝语义的区别？",
                "生命周期标注的作用？",
                "常见的借用冲突错误？",
                "如何避免过度 clone？",
                "闭包里借用要注意什么？",
                "返回引用的 lifetime error？",
                "所有权和并发安全的关系？",
                "总结一下学所有权的关键路径。",
            ];
            for (i, q) in questions.iter().enumerate() {
                let round = i + 1;
                let mut msgs = history.clone();
                msgs.push(("user".into(), q.to_string()));
                let trimmed = kmp_judge::trim_history_default(&msgs);
                let pkt = kmp_judge::JudgeContextPacket {
                    focus: Some(kmp_judge::FocusInfo {
                        selected_text: Some(questions[0].to_string()),
                        ..Default::default()
                    }),
                    // i18n §10.4：判读 prompt 第 9 条按界面语言注入（见 settings::ui_locale）
                    locale: crate::settings::ui_locale(),
                    ..Default::default()
                };
                let prompt = kmp_judge::model_stream_prompt(&pkt, &trimmed);
                last_prompt_chars = prompt.chars().count();
                let prompt_bytes = prompt.len();
                let t_req = std::time::Instant::now();
                let mut first_token_ms: Option<u128> = None;
                let mut full = String::new();
                let mut stream = kmp_judge::stream_judge(prompt, None).await;
                let mut done = false;
                while let Some(c) = stream.next().await {
                    if !c.done {
                        if first_token_ms.is_none() && !c.text.is_empty() {
                            first_token_ms = Some(t_req.elapsed().as_millis());
                        }
                        full.push_str(&c.text);
                    } else {
                        done = true;
                    }
                }
                let total_ms = t_req.elapsed().as_millis();
                let succeed = done && !full.trim().is_empty();
                let persist_ok = if succeed {
                    let meta = crate::knowledge::derive_meta(&full, q, &[]);
                    match crate::knowledge::insert_knowledge(&db, "bench:ask-chain", None, &meta) {
                        Ok(kid) => {
                            let code = crate::knowledge::get_code(&db, kid).unwrap_or_default();
                            println!("[ASK-CHAIN] round={round} 落库 kid={kid} code={code}");
                            true
                        }
                        Err(e) => {
                            println!("[ASK-CHAIN] round={round} 落库失败: {e}");
                            false
                        }
                    }
                } else {
                    false
                };
                println!(
                    "[ASK-CHAIN] round={round} 成败={} prompt_bytes={prompt_bytes} first_token_ms={:?} chars={} total_ms={total_ms} done={done} 落库={persist_ok} 历史条数={}",
                    if succeed { "成功" } else { "失败" },
                    first_token_ms,
                    full.chars().count(),
                    trimmed.len()
                );
                if succeed && persist_ok {
                    ok += 1;
                }
                history.push(("user".into(), q.to_string()));
                history.push(("assistant".into(), full));
            }
            println!(
                "[ASK-CHAIN] 10 轮结果: 成功 {ok}/10；第 10 轮 prompt_chars={last_prompt_chars}"
            );
 // A8：模板开销由常量推导，不再写死 1200 —— 规范本体变胖后
            // 写死的估计会与实现打架（1200 -> 实测值）。
            assert!(
                last_prompt_chars <= kmp_judge::ASK_MAX_CHARS + kmp_judge::template_overhead_chars(),
                "第 10 轮 prompt 仍在预算内（历史 ≤{} + 模板开销 {}）: {last_prompt_chars}",
                kmp_judge::ASK_MAX_CHARS,
                kmp_judge::template_overhead_chars()
            );
            assert!(ok >= 9, "追问链 10 轮应 ≥9 轮稳定，实际 {ok}/10");

            // 带图对照（真实截图 data URL，量测首字延迟影响）
            let captures_dir = std::env::current_dir()
                .map(|d| d.join("../captures"))
                .unwrap_or_default()
                .canonicalize()
                .unwrap_or_default();
            if let Ok(entries) = std::fs::read_dir(&captures_dir) {
                if let Some(p) = entries.filter_map(|e| e.ok().map(|e| e.path()))
                    .find(|p| p.extension().map(|x| x == "png").unwrap_or(false))
                {
                    if let Ok((url, bytes)) = kmp_judge::png_path_to_vision_data_url(p.to_str().unwrap()) {
                        let pkt = kmp_judge::JudgeContextPacket {
                            focus: Some(kmp_judge::FocusInfo {
                                selected_text: Some("看这张截图，回答里面讲了什么？".into()),
                                ..Default::default()
                            }),
                            image_data_url: Some(url.clone()),
                            // i18n §10.4：判读 prompt 第 9 条按界面语言注入（见 settings::ui_locale）
                            locale: crate::settings::ui_locale(),
                            ..Default::default()
                        };
                        let prompt = kmp_judge::model_stream_prompt(&pkt, &[]);
                        let t_req = std::time::Instant::now();
                        let mut first_token_ms: Option<u128> = None;
                        let mut stream = kmp_judge::stream_judge(prompt, Some(url)).await;
                        while let Some(c) = stream.next().await {
                            if !c.done && first_token_ms.is_none() && !c.text.is_empty() {
                                first_token_ms = Some(t_req.elapsed().as_millis());
                                break;
                            }
                        }
                        println!(
                            "[ASK-CHAIN] 带图对照（真实截图 image_bytes={bytes}）first_token_ms={:?}",
                            first_token_ms
                        );
                    }
                }
            }
        });
    }
}

// ─────────────────────────────────────────────────────────────
// 全文检索（V6：接线 knowledge_fts）
// ─────────────────────────────────────────────────────────────

/// 把用户输入转成安全的 FTS5 MATCH 表达式：整体作为短语，内部双引号按 FTS5 规则双写转义。
///
/// 为什么必须转义：直接把原文拼进 MATCH，`"`、`*`、`:`、`-`、`(` 等会被当作 FTS5 语法，
/// 结果是**查询报错**而不是"搜不到"——对用户表现为功能坏掉。
fn fts_phrase(q: &str) -> String {
    format!("\"{}\"", q.trim().replace('"', "\"\""))
}

/// trigram 分词器的**最小可检索长度**。
///
/// 为什么是 3：`tokenize='trigram'` 把文本切成**三字滑窗**（SQLite 官方定义），
/// 于是短于 3 个字符的查询**没有任何 token 可以匹配** ⇒ MATCH 恒返回 0 行。
///
/// ⚠ 这不是「数据没建好」也不是「索引坏了」—— 本次审计实测：
///   活库中**确实存在**的 2 字词 `晶面` / `材料` / `科学` / `教材` / `原子`，
///   MATCH 全部 0 行，而 `LIKE '%词%'` 全部命中；`晶面的`（3 字）MATCH 命中 1 行。
///   并在 scratch FTS5 表上用同一台机器的 SQLite 复现了同样的 0，排除了数据问题。
///   ⇒ 这是**分词器的固有行为**，只能靠兜底绕过，不能靠重建索引修好。
const FTS_MIN_TRIGRAM: usize = 3;

/// 把用户输入转成 `LIKE` 模式串：转义 `%` `_` `\`，两侧补 `%`。
///
/// ⚠ 必须用 `ESCAPE '\'` 配合，否则用户输入里的 `%` / `_` 会变成通配符
///   （搜 `100%` 会命中任意 `100` 开头的串）。
fn like_pattern(q: &str) -> String {
    let mut out = String::with_capacity(q.len() + 2);
    out.push('%');
    for c in q.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// 短查询兜底：`LIKE` 扫描（无相关性排序，按 id 倒序 = 新卡优先）。
///
/// 代价：`LIKE '%x%'` 无法走索引 ⇒ **全表扫描**。可接受的理由：
///   ① 只在 < 3 字符时进入，这是「查不到」比「慢」更糟的场景；
///   ② `knowledge` 是个人知识库量级（本次审计活库 **2 行**）；
///   ③ 它替掉的是**恒定返回 0 行**的行为，不是替掉一个能用的快路径。
fn search_fts_like(db: &Db, q: &str, lim: i64) -> Result<Vec<FtsHit>, String> {
    let conn = db.conn.lock();
    let mut stmt = conn
        .prepare(
 // 学科卡（`path_key = 'subject'`）不进搜索结果 ——
            // 它们是应用自带的说明，不是用户学到的东西，混进来会淹没真正的卡片。
            "SELECT id, code, title,
                    substr(COALESCE(body_md, ''), 1, 120)
             FROM knowledge
             WHERE (title LIKE ?1 ESCAPE '\\'
                OR COALESCE(body_md, '') LIKE ?1 ESCAPE '\\'
                OR COALESCE(summary, '') LIKE ?1 ESCAPE '\\')
               AND path_id NOT IN (SELECT id FROM path WHERE path_key = 'subject')
             ORDER BY id DESC
             LIMIT ?2",
        )
        .map_err(|e| format!("[FTS-LIKE] prepare 失败: {e}"))?;
    let pat = like_pattern(q);
    let rows = stmt
        .query_map(params![pat, lim], |r| {
            Ok(FtsHit {
                id: r.get(0)?,
                code: r.get(1)?,
                title: r.get(2)?,
                snippet: r.get(3)?,
            })
        })
        .map_err(|e| format!("[FTS-LIKE] 查询失败: {e}"))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| format!("[FTS-LIKE] 遍历失败: {e}"))?;
    Ok(rows)
}

/// 全文检索命中项。
#[derive(Debug, Clone, serde::Serialize)]
pub struct FtsHit {
    pub id: i64,
    pub code: String,
    pub title: String,
    /// 正文高亮片段（FTS5 snippet：命中处用 [] 包裹，截断处用 …）
    pub snippet: String,
}

/// 对 knowledge_fts 做短语检索，按相关性（rank）排序返回前 limit 条。
///
/// 说明：本接口**本轮不接 UI**（契约原定"联想搜索 P2 留口"），仅把数据层接通并留出命令。
pub fn search_fts(db: &Db, query: &str, limit: Option<usize>) -> Result<Vec<FtsHit>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let lim = limit.unwrap_or(20).clamp(1, 100) as i64;

    // ⚠ 短查询兜底（B3 · 2026-10-11）：trigram 切的是三字窗 ⇒ < 3 字符时
    //   MATCH **恒定 0 行**（详见 `FTS_MIN_TRIGRAM` 的说明）。
    //   这里必须**按字符数**判（`.chars().count()`），不能按字节（`.len()`）：
    //   一个汉字 UTF-8 占 3 字节 ⇒ 用 `.len()` 会把「晶面」算成 6、绕过兜底，
    //   于是**中文两字词仍然搜不到**（正是本次要修的那个 bug）。
    if q.chars().count() < FTS_MIN_TRIGRAM {
        let rows = search_fts_like(db, q, lim)?;
        // Q-04（第 1 轮评审）：搜索词属隐私，日志里不再记原文，只记长度与命中数。
        log(&format!(
            "[FTS] query_len={} 短查询(<{FTS_MIN_TRIGRAM}) 走 LIKE 兜底 hits={}",
            q.chars().count(),
            rows.len()
        ));
        return Ok(rows);
    }

    let conn = db.conn.lock();
    let mut stmt = conn
        .prepare(
            // 注意：FTS5 的 snippet() / MATCH 必须以**表名**引用虚表，不能用 SQL 别名
            // （用别名会报 `no such column: f`）。
            "SELECT k.id, k.code, k.title,
                    snippet(knowledge_fts, 2, '[', ']', '…', 12)
             FROM knowledge_fts
             JOIN knowledge k ON k.id = knowledge_fts.rowid
             WHERE knowledge_fts MATCH ?1
               -- 学科卡不进搜索（与 LIKE 兜底同一条口径）
               AND k.path_id NOT IN (SELECT id FROM path WHERE path_key = 'subject')
             ORDER BY rank
             LIMIT ?2",
        )
        .map_err(|e| format!("[FTS] prepare 失败: {e}"))?;
    let rows = stmt
        .query_map(params![fts_phrase(q), lim], |r| {
            Ok(FtsHit {
                id: r.get(0)?,
                code: r.get(1)?,
                title: r.get(2)?,
                snippet: r.get(3)?,
            })
        })
        .map_err(|e| format!("[FTS] 查询失败: {e}"))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| format!("[FTS] 遍历失败: {e}"))?;
    // Q-04：同上 —— 不记搜索词原文
    log(&format!("[FTS] query_len={} hits={}", q.chars().count(), rows.len()));
    Ok(rows)
}

/// 全文检索（tauri 命令）。
#[tauri::command]
pub fn kmp_search_fts(query: String, limit: Option<usize>) -> Result<Vec<FtsHit>, String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    search_fts(db, &query, limit)
}

#[cfg(test)]
mod fts_short_query_tests {
    use super::*;

    /// 造一张有真实行的内存库（走完整迁移 ⇒ 含 V6 的 trigram 虚表与三个触发器）。
    ///
    /// ⚠ `knowledge.path_id` 是 `NOT NULL REFERENCES path(id)` 且 `foreign_keys=ON`
    ///   ⇒ 必须先插一行 `path`，否则 INSERT 直接失败（不是"插进去但查不到"）。
    fn db_with(rows: &[(&str, &str, &str)]) -> Db {
        let db = crate::db::open_in_memory().expect("内存库应能建起");
        {
            let conn = db.conn.lock();
            conn.execute(
                "INSERT INTO path (path_no, path_key, kind) VALUES ('P1', 'k1', 'test')",
                [],
            )
            .expect("插 path 行应成功");
            for (code, title, body) in rows {
                conn.execute(
                    "INSERT INTO knowledge (code, title, body_md, path_id) VALUES (?1, ?2, ?3, 1)",
                    params![code, title, body],
                )
                .expect("插 knowledge 行应成功");
            }
        }
        db
    }

    /// ★ 本测**先证伪 trigram 的前提**，再证兜底生效 —— 否则它可能因为
    ///   「FTS 其实能搜到 2 字词」而变成一条**永远绿的假判据**。
    #[test]
    fn trigram_really_cannot_match_two_chars() {
        let db = db_with(&[("c1", "晶面的基本定义", "晶面是晶体内部的一个平面")]);
        let conn = db.conn.lock();
        let n: i64 = conn
            .query_row(
                "SELECT count(*) FROM knowledge_fts WHERE knowledge_fts MATCH ?1",
                params![fts_phrase("晶面")],
                |r| r.get(0),
            )
            .expect("MATCH 查询本身应能执行");
        assert_eq!(
            n, 0,
            "前提失效：trigram 居然能 MATCH 2 字词（n={n}）⇒ 本兜底已无必要，应删掉兜底分支而不是改这条断言"
        );
    }

    /// ★ 兜底生效：2 字词必须能搜到（这是本次修复的目标行为）。
    #[test]
    fn two_char_cjk_query_finds_the_row_via_fallback() {
        let db = db_with(&[
            ("c1", "晶面的基本定义", "晶面是晶体内部的一个平面"),
            ("c2", "材料科学基础", "材料科学与工程导论"),
        ]);
        let hits = search_fts(&db, "晶面", None).expect("短查询不应报错");
        assert_eq!(hits.len(), 1, "『晶面』应命中 1 行，实得 {}", hits.len());
        assert_eq!(hits[0].code, "c1");

        // 另一个 2 字词，确认不是碰巧
        let hits2 = search_fts(&db, "材料", None).expect("短查询不应报错");
        assert_eq!(hits2.len(), 1, "『材料』应命中 1 行，实得 {}", hits2.len());
        assert_eq!(hits2[0].code, "c2");
    }

    /// ★ 长查询仍走 MATCH 路径（**不许**因为兜底把长词也降级成全表扫描）。
    #[test]
    fn three_char_query_still_uses_fts_and_matches() {
        let db = db_with(&[("c1", "晶面的基本定义", "晶面是晶体内部的一个平面")]);
        let hits = search_fts(&db, "晶面的", None).expect("3 字查询应走 FTS");
        assert_eq!(hits.len(), 1, "『晶面的』应命中 1 行，实得 {}", hits.len());
    }

    /// ★ 边界：恰好 2 字走兜底、恰好 3 字走 FTS —— 且两者都能命中，行为连续。
    #[test]
    fn boundary_between_like_and_fts_is_continuous() {
        let db = db_with(&[("c1", "abcdef", "abcdef body")]);
        for q in ["ab", "abc"] {
            let hits = search_fts(&db, q, None).unwrap_or_else(|e| panic!("q={q} 不应报错: {e}"));
            assert_eq!(hits.len(), 1, "q={q} 应命中 1 行，实得 {}", hits.len());
        }
    }

    /// ★ LIKE 通配符必须被转义：搜 `%` 不该命中所有行。
    #[test]
    fn like_wildcards_are_escaped() {
        let db = db_with(&[
            ("c1", "折扣 50% 的说明", "打折"),
            ("c2", "完全无关的标题", "无关"),
        ]);
        let hits = search_fts(&db, "%", None).expect("短查询不应报错");
        assert_eq!(hits.len(), 1, "『%』应只命中含字面 % 的那 1 行，实得 {}", hits.len());
        assert_eq!(hits[0].code, "c1");
    }

    /// ★ 空查询仍然返回空（不被兜底改成全表返回）。
    #[test]
    fn blank_query_still_returns_empty() {
        let db = db_with(&[("c1", "abc", "abc")]);
        assert!(search_fts(&db, "   ", None).unwrap().is_empty());
        assert!(search_fts(&db, "", None).unwrap().is_empty());
    }
}

#[cfg(test)]
mod card_title_tests {
    use super::*;

    /// 第 21 轮 · Q1-B：标题的四级优先，逐级验证。
    #[test]
    fn card_title_prefers_model_then_index_then_verdict() {
        // ① 模型显式给的标题最优先
        let t = pick_card_title(
            Some("晶向长度公式"),
            &["六方晶系四轴指数".to_string()],
            "立方晶系晶向长度公式是什么？",
            "结论：立方晶系晶向长度公式的推导，核心是把正交晶系通式里的三个点阵常数统一。",
            "",
        );
        assert_eq!(t, "晶向长度公式", "① 模型给的标题必须最优先");

        // ② 没有模型标题 ⇒ 取要点[0]（实测这才是真术语的来源）
        let t2 = pick_card_title(
            None,
            &["六方晶系四轴指数".to_string(), "指数约束关系".to_string()],
            "立方晶系晶向长度公式是什么？",
            "结论：立方晶系晶向长度公式的推导…",
            "",
        );
        assert_eq!(t2, "六方晶系四轴指数", "② 应取要点[0]");

        // ③ 要点也没有 ⇒ 剥掉疑问词的判读原词
        let t3 = pick_card_title(None, &[], "立方晶系晶向长度公式是什么？", "结论：……", "");
        assert_eq!(t3, "立方晶系晶向长度公式", "③ 应剥掉「是什么？」");

        // ④ 全都没有 ⇒ 才回落旧口径（保留旧形态，说明这是最后兜底）
        let t4 = pick_card_title(
            None,
            &[],
            "",
            "结论：这段文字主要介绍了正交晶系的性质，以及它与立方晶系的差别。",
            "",
        );
        assert!(t4.starts_with("结论"), "④ 最后兜底仍是旧口径: {t4}");
        assert!(t4.chars().count() <= 20, "④ 兜底也受 20 字上限: {t4}");
    }

    /// 元话语开头 / 句子 / 超长过短，都必须被 `clean_card_title` 拒掉 —— 这样才会落到下一级。
    #[test]
    fn clean_card_title_rejects_meta_and_sentences() {
        assert_eq!(
            kmp_judge::clean_card_title("晶向长度公式").as_deref(),
            Some("晶向长度公式")
        );
        assert_eq!(
            kmp_judge::clean_card_title("**布拉格定律**").as_deref(),
            Some("布拉格定律"),
            "加粗标记要剥净"
        );
        assert_eq!(
            kmp_judge::clean_card_title("「HCP与FCC间隙对比」").as_deref(),
            Some("HCP与FCC间隙对比"),
            "书名号要剥净"
        );
        // 元话语开头 ⇒ 一定不是概念名（全库 751/793 条标题栽在这里）
        assert!(kmp_judge::clean_card_title("结论：这段文字主要介绍了正交晶系").is_none());
        assert!(kmp_judge::clean_card_title("这段圈选内容的核心结论是").is_none());
        assert!(kmp_judge::clean_card_title("圈选的是一个公式").is_none());
        // 串内带句末标点 ⇒ 这是一句话，不是名词
        assert!(kmp_judge::clean_card_title("晶向长度公式。这是另一句").is_none());
        // 超长 / 过短 / 空
 // 2026-11-23：上限从 16 放宽到 20（①）⇒ 这条要用 >20 字的串
        assert!(kmp_judge::clean_card_title("一二三四五六七八九十一二三四五六七八九十一二三").is_none());
        assert!(kmp_judge::clean_card_title("短").is_none());
        assert!(kmp_judge::clean_card_title("").is_none());
    }

    /// 非中文标题也要能过 `clean_card_title`（2026-12-07 · i18n P0-B3）。
    ///
    /// 改动前 `CARD_TITLE_MAX_CHARS = 20` 一刀切，把拉丁标题的常见长度
    /// （`Quantenmechanische Wellenfunktion` = 34 字符）整批拒掉 ⇒ 德语/西语/法语
    /// 卡片拿不到模型给的标题，只能退回"要点索引"，标题会变成半句话。
    ///
    /// ⚠ 同时钉住**中文档位一个字没放宽**：>20 字的中文仍必须被拒。
    #[test]
    fn clean_card_title_accepts_all_shipped_languages() {
        let cases: &[(&str, &str)] = &[
            (
                "Quantenmechanische Wellenfunktion",
                "Quantenmechanische Wellenfunktion",
            ),
            (
                "Die Photosynthese der Chloroplasten",
                "Die Photosynthese der Chloroplasten",
            ),
            (
                "La fotosíntesis de las plantas",
                "La fotosíntesis de las plantas",
            ),
            (
                "L'énergie d'activation enzymatique",
                "L'énergie d'activation enzymatique",
            ),
            ("Covalent bond", "Covalent bond"),
            ("光合成の仕組み", "光合成の仕組み"),
            ("광합성의 원리", "광합성의 원리"),
            ("การสังเคราะห์ด้วยแสง", "การสังเคราะห์ด้วยแสง"),
            // 引号/括号要剥净（新增的西语/法语符号）
            ("«Photosynthèse»", "Photosynthèse"),
            ("„Photosynthese“", "Photosynthese"),
            ("(Covalent bond)", "Covalent bond"),
        ];
        for (raw, want) in cases {
            assert_eq!(
                kmp_judge::clean_card_title(raw).as_deref(),
                Some(*want),
                "标题「{raw}」应通过清洗"
            );
        }
    }

    /// 非中文的元话语 / 附属卡要拒，中文的也要继续拒。
    ///
    /// ⚠ 每条都配一个**形近的正常标题**做反例 —— 这是防"表写太宽"的唯一办法：
    ///   第一版 `"here"` 会把 `Heredity` 拦掉，所以改成 `"here is"`。
    #[test]
    fn clean_card_title_rejects_meta_in_all_languages_but_not_lookalikes() {
        // 该拒的
        for t in [
            "Conclusion: the derivative is a slope", // 英语元话语前缀
            "Summary of the chapter",                // 同上
            "Here is an analogy for photosynthesis", // 同上
            "Der Abschnitt beschreibt die Photosynthese", // 德语元话语前缀
            "Zusammenfassung der Ergebnisse",        // 德语
            "La respuesta es la fotosíntesis",       // 西语
            "An analogy for covalent bonds",         // 附属卡（类比）
        ] {
            assert!(
                kmp_judge::clean_card_title(t).is_none(),
                "「{t}」是元话语/附属卡，应被拒"
            );
        }
        // 不该被误伤的形近正常标题
        for t in [
            "Heredity and variation",      // 以 "Here" 开头但不是 "Here is"
            "Derivative as tangent slope", // 以 "Der" 开头但不带尾空格
            "Summary statistics",          // ⚠ 这条**会**被拒（"summary" 是无空格前缀）
        ] {
            let got = kmp_judge::clean_card_title(t);
            if t == "Summary statistics" {
                // 已知取舍：`summary` 不带尾空格是为了拦住 "Summary: ..." 与 "Summary of ..."，
                // 代价是 "Summary statistics" 这种真概念也被拒。**宁可少一张卡的标题**，
                // 也不要让 94.7% 的元话语标题混进来（那是这条勾选框存在的全部理由）。
                assert!(got.is_none(), "「{t}」按当前取舍应被拒");
            } else {
                assert!(got.is_some(), "「{t}」是真概念名，不该被误伤");
            }
        }
        // 中文档位没放宽：>20 字仍拒
        assert!(
            kmp_judge::clean_card_title("一二三四五六七八九十一二三四五六七八九十一二三").is_none()
        );
    }

    /// 第 27 轮：「圈选了什么，标题就是什么」—— 但**只在原文本来就干净时**。
    #[test]
    fn card_title_takes_clean_evidence_but_not_dirty_blob() {
        // 干净：圈选的就是一个短名词 ⇒ 直接用它（这一级优先于要点索引）
        let t = pick_card_title(None, &["命令内容".to_string()], "", "结论：…", "pnpm build");
        assert_eq!(t, "pnpm build", "干净的圈选原文应当直接成为标题");

        // 脏：UIA 返回整块文本（实测 56 字）⇒ **必须落到下一级**，绝不本地乱切
        let dirty = "KMP．第26轮一存量清理执行与澄清条C．层命令KMP“pnpmbuild——nOEminpxtscnPXSrC";
        let t2 = pick_card_title(None, &["命令内容".to_string()], "", "结论：…", dirty);
        assert_eq!(t2, "命令内容", "脏原文不得被采纳（本地切分会产出自信的错误标题）");

        // 干净但太长 ⇒ 同样不采纳（2026-11-23：上限已放宽到 20 字，这条是 23 字）
        let long = "这是一段超过十六个字的圈选原文用来验证长度上限";
        let t3 = pick_card_title(None, &["要点一".to_string()], "", "结论：…", long);
        assert_eq!(t3, "要点一");
    }

 /// 2026-11-23 · 实测事故的回归测试：
    /// 圈选「新致杯」三个字，模型给的标题却是「冠名杯赛的命名方式」——
    /// 这种「标题在讲话题类型、没在讲圈选内容」的标题必须被判定为不合格。
    #[test]
    fn model_title_must_mention_a_keyword() {
        let terms = vec!["新致杯".to_string()];

        // 事故现场：标题一个关键词都不含 ⇒ 判不合格（调用方据此作废它）
        assert!(
            !title_covers_terms("冠名杯赛的命名方式", &terms),
            "不含关键词的标题必须被判不合格"
        );
        // 正常：标题就是关键词本身
        assert!(title_covers_terms("新致杯", &terms));
        // 正常：标题包含关键词（模型多加了修饰也不算错）
        assert!(title_covers_terms("新致杯赛事", &terms));
        // 空白/全半角差异不该影响判断
        assert!(title_covers_terms(" 新致 杯 ", &terms));

        // 多个关键词：命中任意一个就算合格
        let many = vec!["参考面".to_string(), "塑性变形".to_string()];
        assert!(title_covers_terms("参考面的变化", &many));
        assert!(title_covers_terms("塑性变形的成因", &many));
        assert!(!title_covers_terms("晶体结构", &many));

        // 模型没给关键词 ⇒ 没有可比对的依据，不冤枉它
        assert!(title_covers_terms("冠名杯赛的命名方式", &[]));
    }

    /// 标题提示的最终裁定：模型标题不合格时，**改用关键词本身**（不是回落到 AI 回答）。
    #[test]
    fn resolve_title_falls_back_to_keyword_not_to_answer() {
        let terms = vec!["新致杯".to_string()];

        // 事故现场：模型标题不合格 ⇒ 标题取关键词「新致杯」
        assert_eq!(
            resolve_card_title_hint(Some("冠名杯赛的命名方式"), &terms).as_deref(),
            Some("新致杯"),
            "标题必须落回圈选里的关键词，不能是模型概括出来的说法"
        );
        // 模型标题合格 ⇒ 直接用它（它是看着原文起的名字）
        assert_eq!(
            resolve_card_title_hint(Some("新致杯赛事"), &terms).as_deref(),
            Some("新致杯赛事")
        );
        // 模型压根没给标题 ⇒ 同样落回关键词
        assert_eq!(resolve_card_title_hint(None, &terms).as_deref(), Some("新致杯"));
        // 既没标题也没关键词 ⇒ 返回 None，让四级优先照常回落（旧行为）
        assert_eq!(resolve_card_title_hint(None, &[]), None);
        // 空白标题视同没给
        assert_eq!(
            resolve_card_title_hint(Some("   "), &terms).as_deref(),
            Some("新致杯")
        );
    }

    /// 剥疑问词只动**尾部**；中间出现同样的字样一律不碰。
    #[test]
    fn strip_interrogative_only_strips_tail() {
        assert_eq!(strip_interrogative("立方晶系晶向长度公式是什么？"), "立方晶系晶向长度公式");
        assert_eq!(strip_interrogative("Rust侧确定性检测是如何实现的"), "Rust侧确定性检测");
        assert_eq!(strip_interrogative("晶向长度公式"), "晶向长度公式");
        assert_eq!(
            strip_interrogative("如何理解晶向长度公式"),
            "如何理解晶向长度公式",
            "「如何」在中间时不许动它"
        );
    }

    /// 非中文只吃句末标点，**不猜疑问词**（2026-12-07 · i18n P0-B3）。
    ///
    /// 这条测试钉的是"保守"这个决策本身：日/韩/德/西/法的疑问词方向各不相同
    /// （拉丁在开头、日韩在尾部），硬剥一定出错。所以只能剥标点，
    /// 让 `clean_card_title` 去拒——**抽不出概念** 好过 **抽错概念**。
    #[test]
    fn strip_interrogative_generic_only_eats_trailing_punct() {
        // ① 句末标点被吃掉（各语种的问号/句号/感叹号）
        assert_eq!(
            strip_interrogative_generic("Was ist Photosynthese?"),
            "Was ist Photosynthese"
        );
        assert_eq!(
            strip_interrogative_generic("¿Qué es la fotosíntesis?"),
            "¿Qué es la fotosíntesis"
        );
        assert_eq!(
            strip_interrogative_generic("微分の意味は何ですか？"),
            "微分の意味は何ですか"
        );
        assert_eq!(
            strip_interrogative_generic("미분의 의미는 무엇인가?"),
            "미분의 의미는 무엇인가"
        );
        assert_eq!(
            strip_interrogative_generic("Qu'est-ce que l'énergie ?"),
            "Qu'est-ce que l'énergie"
        );
        assert_eq!(
            strip_interrogative_generic("ความหมายคืออะไร?"),
            "ความหมายคืออะไร"
        );

        // ② 疑问词**一个字都不动**（这正是与中文路径的区别）
        assert_eq!(
            strip_interrogative("Was ist Photosynthese?"),
            "Was ist Photosynthese"
        );
        assert_eq!(
            strip_interrogative("微分の意味は何ですか？"),
            "微分の意味は何ですか"
        );

        // ③ 已经是干净概念名的原样返回
        assert_eq!(strip_interrogative("Photosynthese"), "Photosynthese");
        assert_eq!(strip_interrogative("Covalent bond"), "Covalent bond");
        assert_eq!(
            strip_interrogative("  Energía de activación  "),
            "Energía de activación"
        );

        // ④ 空串不炸
        assert_eq!(strip_interrogative(""), "");
        assert_eq!(strip_interrogative("?!"), "");
}
}
