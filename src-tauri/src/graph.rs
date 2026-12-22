// KMP 知识图谱命令（ · 阶段 B，2026-10-21 换谱系体系）
// 数据源：knowledge 表（节点）+ ISCED-F 2013 第二层 29 类（谱系）。
//
// ★ 2026-10-21 · ：「图谱的分类要是用 isced-f 2013 的第二层 29 个类别来分…
//   意思是以后用户就算无限圈选，最多在知识图谱里也就只有 29 个谱系」。
//
// 边派生规则（纯只读、不写 graph_edge 表）：
//   - hierarchy：parent_id → 子（origin='hierarchy', rel_type='parent'）
//                顶层卡片的 parent_id 由后端补成**所属谱系节点**，于是谱系→卡片也走这条边
//   - keyword  ：两张卡共享概念（origin='keyword', rel_type='shares_keyword'）
//   - explicit ：graph_edge 里 status='confirmed' 的人工/AI 确认边（origin='explicit'）
//   - domain   ：同谱系的卡两两连（origin='domain'，默认关，见设置项 domain_link_enabled）
//
// ★ 已删除：`related`（同 path 同 depth 相邻兄弟互连）。它零语义，且因为所有圈选卡
//   共用同一个 `capture:lasso` path，16 张卡被串成一条长链 ——「固体材料的结构」和
// 「MiniMax 订阅套餐」被强行连在一起，就是 报的「完全错误的分类」。
//
// 节点 id 约定：knowledge 用正 id；谱系节点用负 id（见 `family_id`，-1_000_000 起），
// 与 knowledge id 永不相撞。

use crate::db::global;
use crate::log;
use rusqlite::params;
use serde::Serialize;

/// 图谱节点（前端统一渲染两种模式：关联图谱 / 编号层级）。
#[derive(Serialize, Clone)]
pub struct GraphNode {
    pub id: i64,
    pub code: String,
    pub title: String,
    pub summary: String,
    /// 正文**不在**图谱载荷里（2026-09-23）。
    ///
    /// 实测：全库 body_md 合计 383,189 字符，而组网/树/时间线三镜**一条都不用**
    /// （唯一消费点是详情抽屉的编辑框）—— 却占了 graph_get 载荷约 90%（JSON 后约 1.10 MB）。
    /// 改为抽屉打开时按 id 单取：见 `graph_node_body`。
    /// `'category'` = ISCED 谱系节点 · `'tree'` = 学科名词树上的名词 · `'knowledge'` = 卡片
 /// （2026-11-11 · 新增 `tree`）。
    pub node_type: String,
 /// 卡片的种类（ · 2026-11-12 · ）。
    ///
    /// `"subject"` = 学科卡（应用自带 29 张，唯一允许"没有圈选也存在"的点）
    /// `"single"`  = 单关键词卡（一次圈选产出的普通卡）
    /// `"multi"`   = 多关键词卡（带 ≥2 个关键词，不占树位置，浮在几张词卡中间）
    /// 空 = 非卡片节点（兜底谱系节点）。前端据此上色。
    #[serde(default)]
    pub card_kind: String,
    /// 这张卡（或这个名词）在学科名词树里的**真实路径**，如
    /// `信息与通信技术/软件工程/编程语言/Python`。空 = 没落位 / 不参与。
    ///
 /// 为什么前端要拿到它（拍板 A）：图上只画"有卡的名词"，
    /// 中间那几层被藏掉了，看着像"Python 直接属于信息与通信技术"。
    /// 真实位置得让用户点开抽屉能查到，否则就是骗人。
    #[serde(default)]
    pub tree_path: String,
    pub parent_id: Option<i64>,
    pub category_id: Option<i64>,
    pub depth: i64,
    pub got: bool,
    pub starred: bool,
    pub path_label: String,
    pub created_at: i64, // 阶段 E：时间线镜头按时间排布（分类根取 path.created_at）
    // 阶段 F：记忆体系元数据
    pub kind_tags: String,     // 逗号分隔多标签: question/answer/concept/claim/evidence/card
    pub mastery: String,       // new/learning/mastered（got=1 ↔ mastered，兼容演进）
    /// **概念关键词**（2026-10-21 · V15）：这张卡讲的是哪些概念本身
    /// （`["CPU","GPU"]`）。图谱据此建 `origin='keyword'` 边 —— 这是唯一
    /// **表达真实语义**的连线来源。空 = 旧卡或模型没给。
    pub keywords: Vec<String>,
    /// **谱系代号**（2026-10-21 · V17 换 ISCED-F 2013 第二层 29 类）：这张卡归哪个谱系
 /// （`["061"]`）。一张卡**只挂一个**（「只挂一个（票数最多的）」）。
    ///
    /// 存的是 3 位代号，不是名字 —— 名字统一查 `kmp_judge::domains` 内嵌常量，
    /// 代号稳定且不会因编码出错（master 明天要做多端同步，这列要跟着走）。
    #[serde(default)]
    pub domains: Vec<String>,
    /// 谱系代号的**显示名**（`["信息与通信技术"]`），与 `domains` 一一对应。
    ///
    /// 为什么后端算好再给前端：谱系清单在 `kmp_judge::domains::ISCED_FIELDS`
    /// （内嵌 29 个常量），前端拿不到它；若前端自己再抄一份，国标换版时必然漂移。
    /// 查不到名字时**回落到代号本身**（宁可显示 `061`，也不显示空白）。
    #[serde(default)]
    pub domain_labels: Vec<String>,
}

/// 显式关系类型闭集（阶段 F；前后端共享同一枚举，写入处校验）。
pub const REL_TYPES: [&str; 9] = [
    "parent", "child", "related", "decompose", "answer", "link", "prerequisite", "support", "rebut",
];

/// AI 建议边（graph_edge.status='suggested'，确认采纳才生效；留痕 actor/note）。
#[derive(Serialize, Clone)]
pub struct SuggestedEdge {
    pub id: i64,
    pub src: i64,
    pub dst: i64,
    pub src_title: String,
    pub dst_title: String,
    pub rel_type: String,
    pub weight: f64,
    pub polarity: String,
    pub actor: String,
    pub note: String,
    pub created_at: i64,
}

/// 边（含显式关系库 graph_edge.confirmed 合并；origin='explicit'）。
#[derive(Serialize, Clone)]
pub struct GraphEdge {
    pub src: i64,
    pub dst: i64,
    pub rel_type: String,
    pub origin: String,
    /// 关系强度。
    ///
    /// `Some(w)` **仅**显式关系（`graph_edge` 表里有行，`origin="explicit"`）才有意义；
    /// 派生的层级/兄弟边（`hierarchy` / `related`）在库里没有对应行，所以是 `None`。
    ///
    /// 2026-09-22 补：此前这个字段**根本没被查询**，前端也就无从编辑 ——
    /// 于是 `edge_update_weight` 命令虽在、却没有任何界面入口，权重恒为写入时的 1.0。
    pub weight: Option<f64>,
    /// **仅 `origin='keyword'` 有值**：两张卡共享了哪些概念。
    /// 前端悬停时显示成「因为 CPU、GPU」（其余边恒为空数组）。
    #[serde(default)]
    pub shared_words: Vec<String>,
}

#[derive(Serialize)]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

/// 全量读图谱（阶段 B：数据量小，直接全量；增量计算留待规模上来后）。
/// internal 接收 db（单测直传内存库，与 learn/export 同模式）；tauri 命令经 global 包装。
fn graph_get_inner(db: &crate::db::Db) -> Result<GraphData, String> {
    let conn = db.conn.lock();
    let baseline = crate::knowledge::baseline_id(&conn);

 // 0) 分类根**不再是 path 表**（2026-10-21 · ）。
    //
    // 旧做法（已删除）：每个 `path` 行造一个分类根，名字取「该 path 里 id 最小的那张卡的标题」。
    // 因为所有圈选卡都落在同一个 `capture:lasso` path 上，实际只有 2 个分类根，
    // 名字是「固体材料的结构」和「滑移系统」——**纯属最早那张卡的标题**，
 // 于是「MiniMax 订阅套餐」被归到「固体材料的结构」下面（报的错误分类）。
    //
    // 新做法：谱系 = ISCED-F 2013 第二层的 29 个类别，见下面 1) 段。
    // `path` 表仍然保留（它承载 path_no / kind 等写卡信息），但**不再影响图谱分类**。

    // 2) 知识节点（存量基线过滤 + 元数据列；**不再查 body_md**）
    let mut kn_stmt = conn
        .prepare(
            "SELECT k.id, k.code, k.parent_id, k.depth, k.title, k.summary, k.got, k.starred,
                    p.id, k.created_at,
                    k.kind_tags, k.mastery, COALESCE(k.keywords, ''), COALESCE(k.domains, ''),
                    COALESCE(k.tree_node_id, 0)
             FROM knowledge k
             JOIN path p ON p.id = k.path_id
             WHERE k.id > ?1
             ORDER BY k.path_id, k.depth, k.level_seq, k.id",
        )
        .map_err(|e| format!("knowledge 查询失败: {e}"))?;
    let kn_rows: Vec<(
        i64, String, Option<i64>, i64, String, String, bool, bool,
        i64, i64, String, String, String, String, i64,
    )> = kn_stmt
        .query_map(params![baseline], |r| {
            Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?,
                r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?,
                r.get(13)?, r.get(14)?,
            ))
        })
        .map_err(|e| format!("knowledge 读取失败: {e}"))?
        .collect::<Result<_, _>>()
        .map_err(|e| format!("knowledge 遍历失败: {e}"))?;

    // 概念关键词 → 建边用的倒排（2026-10-21）。键是**归一化后**的词（小写 + 去空白），
    // 这样「CPU」与「cpu 」算同一个概念；显示时用第一次见到的原始写法。
    let mut kw_index: std::collections::HashMap<String, Vec<(i64, String)>> =
        std::collections::HashMap::new();
    // 谱系代号 → 该谱系下的卡片 id（V17 · 2026-10-21）。
    // **只用于「同谱系」的可选连线**（设置项 domain_link_enabled，默认关）。
    let mut dom_index: std::collections::HashMap<String, Vec<i64>> =
        std::collections::HashMap::new();

    // 每张卡最终归到哪个谱系（3 位代号；空串 = 未分类）。
 // 一张卡只挂一个（「只挂一个（票数最多的）」），所以取第一个合法代号；
    // 多个合法代号是 V16 遗留数据，按代号升序稳定取第一个，绝不随机。
    let mut card_family: std::collections::HashMap<i64, String> = std::collections::HashMap::new();

    // 每张卡住进哪个树名词格（`knowledge.tree_node_id`，V18 · 2026-11-11）。
    // 0 = 待落位、-1 = 不参与（动作卡），两者都不进树。
    let mut card_tree: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();

    for (kid, _, _, _, _, _, _, _, _, _, _, _, kw_raw, dom_raw, tree_raw) in &kn_rows {
        // V15：解析概念关键词（JSON 数组文本；空串 / 坏 JSON ⇒ 空 vec，**绝不 Err**）。
        // 为什么解析失败不报错：这列是**派生数据**，解析不了就当没有，
        // 不能因为它让整张图加载失败。
        let mut kws: Vec<String> = if kw_raw.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str::<Vec<String>>(kw_raw).unwrap_or_default()
        };
        kws.retain(|k| !k.trim().is_empty());
        // ⚠ 2026-10-21 修：去重必须按**归一后**的键，不是原始字符串。
        //   原来是 `kws.dedup()`（只去相邻的完全相同串），于是同一张卡里
        //   「CPU」和「cpu 」会**同时留在倒排索引里**：后面两两组合时
        //   `(kid,kid)` 自环被 `if a == b` 挡掉，但**权重会算两次**
        //   （实测出现过 `(1676,1676) 共享1` 这种脏数据）。
        //   现在按归一键去重，同一张卡同一个概念只出现一次。
        {
            let mut seen_kw = std::collections::HashSet::new();
            kws.retain(|k| seen_kw.insert(normalize_kw(k)));
        }
        for k in &kws {
            let norm = normalize_kw(k);
            if norm.is_empty() {
                continue;
            }
            kw_index
                .entry(norm)
                .or_default()
                .push((*kid, k.trim().to_string()));
        }

        // V17：解析谱系代号（同一套约定：坏数据当没有，绝不 Err）。
        // 只认 29 类白名单里的，其余（旧 4 位码、自造码）一律当未分类。
        let mut doms: Vec<String> = if dom_raw.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str::<Vec<String>>(dom_raw).unwrap_or_default()
        };
        doms.retain(|d| kmp_judge::domains::is_valid_domain(d));
        doms.sort();
        doms.dedup();
        let fam = doms.first().cloned().unwrap_or_default();
        for d in &doms {
            dom_index.entry(d.clone()).or_default().push(*kid);
        }
        card_family.insert(*kid, fam);
        // 只有真落在某个树节点上的卡才记（0 待落位、-1 不参与都不记）。
        if *tree_raw > 0 {
            card_tree.insert(*kid, *tree_raw);
        }
    }

    // 哪些卡是学科卡（`path_key = 'subject'`）。按 path 认最权威 ——
    // 学科卡的 path 是固定的 `ffff / subject`，跟用户圈出来的卡天然分开。
    let subject_ids: std::collections::HashSet<i64> = {
        let mut out = std::collections::HashSet::new();
        let mut st = conn
            .prepare(
                "SELECT k.id FROM knowledge k JOIN path p ON p.id = k.path_id
                 WHERE p.path_key = ?1 AND k.id > ?2",
            )
            .map_err(|e| format!("学科卡查询失败: {e}"))?;
        let it = st
            .query_map(params![crate::subject_cards::SUBJECT_PATH_KEY, baseline], |r| {
                r.get::<_, i64>(0)
            })
            .map_err(|e| format!("学科卡查询失败: {e}"))?;
        for v in it {
            if let Ok(id) = v {
                out.insert(id);
            }
        }
        out
    };

 // ★ （2026-11-12 · 第 3 条）：
    //   桥卡在图上**不画点**，画成 A 与 B 之间一根线。
    //   所以先要知道：哪些卡是桥卡、它连的那两个端点还在不在。
    //   - 两端都在 ⇒ 这张桥卡不输出成节点，改输出一根 `origin="bridge"` 的边；
    //   - 任一端被删 ⇒ 线画不出来，桥卡**退化成普通节点**显示，保证卡片不消失。
    let bridge_ids: std::collections::HashSet<i64> = {
        let mut st = conn
            .prepare(
                "SELECT k.id FROM knowledge k JOIN path p ON p.id = k.path_id
                 WHERE p.path_key = ?1 AND k.id > ?2",
            )
            .map_err(|e| format!("桥卡查询失败: {e}"))?;
        let mut out = std::collections::HashSet::new();
        let rows = st
            .query_map(params![crate::bridge_card::BRIDGE_PATH_KEY, baseline], |r| {
                r.get::<_, i64>(0)
            })
            .map_err(|e| format!("桥卡读取失败: {e}"))?;
        for id in rows.flatten() {
            out.insert(id);
        }
        out
    };

    // 单关键词卡按**归一化后的词**建倒排：桥卡靠它找到自己的两个端点。
    // 只收单关键词卡 —— 多关键词卡与学科卡都不当端点（口径与相似连线一致）。
    let mut single_by_kw: std::collections::HashMap<String, Vec<i64>> =
        std::collections::HashMap::new();
    for (kid, _, _pid, _d, _t, _s, _g, _st, _pid2, _ca, _kt, _m, kw_raw, _dom_raw, _tid) in &kn_rows
    {
        if bridge_ids.contains(kid) {
            continue;
        }
        let mut kws: Vec<String> = if kw_raw.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str::<Vec<String>>(kw_raw).unwrap_or_default()
        };
        kws.retain(|k| !k.trim().is_empty());
        if kws.len() != 1 || subject_ids.contains(kid) {
            continue;
        }
        single_by_kw
            .entry(crate::keyword_embed::normalize(&kws[0]))
            .or_default()
            .push(*kid);
    }

    // 桥卡 → (桥卡 id, A 卡 id, B 卡 id)。**一张桥卡只产出一根线**。
    //
 // ★ 2026-11-12 第二次修（一次报的三个现象：
    //   「所有的相似度达到阈值的线都变成了实线，且一直显示，并且点开都是同一张
    //     之前建立过的桥卡的知识卡片」）：
    //   上一版为了修「线画错端点」，把一个词下面**所有**同词卡拿来两两组合，
    //   于是一张桥卡派生出最多 4 根实线（库里同词 5 组）。后果正是 master 看到的：
    //   · 细虚线被好几根粗实线盖住 → "全变成实线了"；
    //   · 这 4 根线点开的都是同一张卡 → "点开都是同一张桥卡"。
    //   根子：桥卡只记了「两个词」，没记「用户当时点的是哪两张卡」。
    //
    //   正确做法：生成桥卡时在 `graph_edge` 补一行
    //   `(src=a_id, dst=b_id, rel_type='bridge', weight=桥卡 id)`，把
    //   「这张桥卡对应哪两张卡」**存下来**，不再靠关键词反推。
    //   读的时候先读这张表；老桥卡（升级前生成的）没有这行，才退回按关键词每边
    //   取 id 最小的**一张**，保证一张桥卡永远只有一根线。
    let mut bridge_pairs: Vec<(i64, i64, i64)> = Vec::new();
    {
        // ① 新桥卡：端点记在 graph_edge 里，权威、唯一
        let mut recorded: Vec<(i64, i64, i64)> = Vec::new(); // (src, dst, 桥卡 id)
        if let Ok(mut st) = conn.prepare(
            "SELECT src_id, dst_id, weight FROM graph_edge
             WHERE rel_type = ?1 AND status = 'confirmed' ORDER BY id",
        ) {
            if let Ok(rows) = st.query_map(params![crate::bridge_card::BRIDGE_REL_TYPE], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, f64>(2)?))
            }) {
                for (a, b, w) in rows.flatten() {
                    let bid = w as i64;
                    if bid > 0 && a > 0 && b > 0 && a != b {
                        recorded.push((a, b, bid));
                    }
                }
            }
        }
        // ② 老桥卡：没有记录行，按关键词取一对（每边 id 最小），一张桥卡也只取一次
        let covered: std::collections::HashSet<i64> =
            recorded.iter().map(|(_, _, c)| *c).collect();
        for (kid, _c, _p, _d, _t, _s, _g, _st, _pid, _ca, _kt, _m, kw_raw, dom_raw, _tid) in &kn_rows
        {
            if !bridge_ids.contains(kid) || covered.contains(kid) {
                continue;
            }
            let mut kws: Vec<String> = if kw_raw.trim().is_empty() {
                Vec::new()
            } else {
                serde_json::from_str::<Vec<String>>(kw_raw).unwrap_or_default()
            };
            kws.retain(|k| !k.trim().is_empty());
            if kws.len() != 2 {
                continue;
            }
            let _ = dom_raw;
            let pick = |kw: &str| -> Option<i64> {
                single_by_kw
                    .get(&crate::keyword_embed::normalize(kw))
                    .and_then(|v| v.iter().min().copied())
            };
            if let (Some(a), Some(b)) = (pick(&kws[0]), pick(&kws[1])) {
                if a != b {
                    recorded.push((a, b, *kid));
                }
            }
        }
        // ③ 统一成 (桥卡 id, A, B)。两端是否真画出来了，留到发边时再判。
        for (a, b, bid) in recorded {
            bridge_pairs.push((bid, a, b));
        }
    }
    // 已经变成线的那几张桥卡：不再当节点输出
    let bridged_as_line: std::collections::HashSet<i64> =
        bridge_pairs.iter().map(|(br, _, _)| *br).collect();
    // 同一根桥卡线只画一次（防御性去重）
    let mut emitted_bridge: std::collections::HashSet<(i64, i64, i64)> =
        std::collections::HashSet::new();
    // 已有桥卡的两端点对（小 id 在前）。相似线要拿它去重 ——
    // 同一对卡之间不该同时出现"青绿虚线（还没生成）"和"青绿实线（已生成）"。
    let bridge_keys: std::collections::HashSet<(i64, i64)> = bridge_pairs
        .iter()
        .map(|(_, a, b)| if a < b { (*a, *b) } else { (*b, *a) })
        .collect();

 // 1') 学科卡 + 卡片的三层结构（ · 2026-11-12 · ）。
    //
    // ── 新规矩（master 原话落地）────────────────────────────────────────
    // 「学科点是唯一允许没有圈选关键词就出现的学科名词树上的点，其他名词点不允许直接出现，
    //   只有在真正用户有这张名词的对应关键词卡后才用真实的关键词卡在这个名词点显示」
    // ⇒ 图上现在**只有三种点，全是知识卡片**：
    //     · 学科卡：29 张随包预置，只在**下面真有卡**时才出现在图上；
    //     · 单关键词卡 / 多关键词卡：用户圈出来的卡。
    //   **名词不再是图上的点** —— 它只在后台参与"卡挂哪儿"的计算。
    //
    // ── 卡挂哪儿（爬父规则）──────────────────────────────────────────────
    // 「把 os库 这个关键词卡直接挂在信息与通信技术这个学科卡下面，中间的所有节点都不显示，
    //   只有在后面用户真实圈选了中间的节点，才会将其嵌入」
    // ⇒ 从卡自己的树节点往上爬，找第一个**已经有卡住着**的树节点，
    //   取那里 id 最小的一张卡当父；一路爬到学科根都没有 ⇒ 挂本学科的学科卡。
    //   中间的空名词层一律不画；将来有了卡落进那层，它会自动长出来。
    //
    // ── 多关键词卡「甲」──────────────────────────────────────────────────
 // 沿用上次拍板：不占树上的位置，浮在它连的那几张关键词卡中间。
    // 所以它们既不进 `node_cards`（不做别人的父），也不参与爬父，只靠 keyword 边被拉过去。
    let mut tree_paths: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
    // 树节点 id → 住在它上面的卡片 id（多关键词卡不进来 —— 它们不占位置）
    let mut node_cards: std::collections::HashMap<i64, Vec<i64>> =
        std::collections::HashMap::new();
    // 树节点 id → 它的父 id（爬父用）
    let mut tree_parent: std::collections::HashMap<i64, Option<i64>> =
        std::collections::HashMap::new();
    // 树节点 id → 学科代号
    let mut tree_domain: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
    // 学科代号 → 该学科卡的知识 id（没有就不进表）
    let mut subject_card: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    // 卡片 → 它要挂的那张**卡**（学科卡或关键词卡）
    let mut card_parent_card: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    // 学科卡所在学科（防御性并进谱系清单，避免边指向没画出来的谱系点）
    let mut tree_domains: Vec<String> = Vec::new();

    // ① 读全树（只读两列：父与学科），供爬父用。4661 行量级，一次读完最省事。
    {
        let mut st = conn
            .prepare("SELECT id, parent_id, domain, COALESCE(path,'') FROM domain_tree")
            .map_err(|e| format!("学科树读取失败: {e}"))?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| format!("学科树读取失败: {e}"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| format!("学科树遍历失败: {e}"))?;
        for (id, parent, domain, path) in rows {
            tree_parent.insert(id, parent);
            tree_domain.insert(id, domain);
            if !path.is_empty() {
                tree_paths.insert(id, path);
            }
        }
    }

    // ② 分出学科卡、单/多关键词卡。学科卡按 `path_key = 'subject'` 认（最权威），
    //    再按 `origin = 'subject'` 兜一层 —— 库里若有半张残卡也不至于漏。
    let mut card_kind_of: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
    for (kid, _code, _pid, _d, _t, _s, _g, _st, _path_id, _ca, _kt, _m, kw_raw, _dom_raw, tid) in
        &kn_rows
    {
        let is_subject = subject_ids.contains(kid);
 // 多关键词卡：带 ≥2 个有效关键词。它们不占树位置（「甲」）。
        let n_kw = if kw_raw.trim().is_empty() {
            0usize
        } else {
            serde_json::from_str::<Vec<String>>(kw_raw)
                .unwrap_or_default()
                .iter()
                .filter(|k| !k.trim().is_empty())
                .count()
        };
        let kind = if is_subject {
            "subject"
        } else if n_kw >= 2 {
            "multi"
        } else {
            "single"
        };
        card_kind_of.insert(*kid, kind.to_string());
        if is_subject {
            // 学科卡住在自己学科的树根上；`domains` 的第一个合法代号就是它的学科
            // 学科卡自己带的学科（`domains` 第一个合法代号）
            let mut sd: Vec<String> = if _dom_raw.trim().is_empty() {
                Vec::new()
            } else {
                serde_json::from_str::<Vec<String>>(_dom_raw).unwrap_or_default()
            };
            sd.retain(|d| kmp_judge::domains::is_valid_domain(d));
            sd.sort();
            if let Some(d) = sd.first() {
                subject_card.insert(d.clone(), *kid);
                tree_domains.push(d.clone());
            }
        } else if kind == "single" && *tid > 0 {
            node_cards.entry(*tid).or_default().push(*kid);
        }
    }

 // ②' ★ 只有「下面真有用户卡片」的学科，学科卡才上图（原话：
    //     「只有用户有了某个学科点下的关键词卡时才会在图谱上显示
    //       对应最上级的学科点关键词卡」）。
    //     风险：29 张学科卡自己就在 `kn_rows` 里，它们自带的 `domains`
    //     会把自己的科目推进 `dom_index` —— 若不过滤，空白学科也会出现。
    //     做法：先收集**非学科卡**用到的所有学科代号，再拿它过滤学科卡表。
    let active_domains: std::collections::HashSet<String> = {
        let mut set = std::collections::HashSet::new();
        for (kid, _c, _p, _d, _t, _s, _g, _st, _pid, _ca, _kt, _m, _kw, dom_raw, _tid) in &kn_rows {
            if subject_ids.contains(kid) {
                continue;
            }
            let mut ds: Vec<String> = if dom_raw.trim().is_empty() {
                Vec::new()
            } else {
                serde_json::from_str::<Vec<String>>(dom_raw).unwrap_or_default()
            };
            ds.retain(|d| kmp_judge::domains::is_valid_domain(d));
            for d in ds {
                set.insert(d);
            }
        }
        set
    };
    subject_card.retain(|code, _| active_domains.contains(code));
    tree_domains.retain(|code| active_domains.contains(code));

    // ③ 爬父：从自己的树节点往上走，找第一个"已经有单关键词卡住着"的节点。
    //    找不到 ⇒ 挂本学科的学科卡（那一层由下面的 fallback 处理）。
    for (kid, kind) in card_kind_of.iter() {
        if kind != "single" {
            continue;
        }
        let start = match card_tree.get(kid) {
            Some(t) if *t > 0 => *t,
            _ => continue, // 没落位的卡走谱系兜底，不参与爬父
        };
        let mut cur = tree_parent.get(&start).copied().flatten();
        let mut guard = 0;
        while let Some(nid) = cur {
            guard += 1;
            if guard > 64 {
                break;
            }
            if let Some(cards) = node_cards.get(&nid) {
                // 同一格可能住着多张卡：取 id 最小那个当父，保证每次打开一致
                if let Some(p) = cards.iter().min().copied() {
                    if p != *kid {
                        card_parent_card.insert(*kid, p);
                    }
                    break;
                }
            }
            cur = tree_parent.get(&nid).copied().flatten();
        }
    }

 // 1) 谱系节点（ISCED-F 2013 第二层 29 类，）。
    //
    // 只画**真的有卡片**的谱系，外加一个「未分类」桶 ——
    // 29 个全画会在空库上摆 29 个孤立节点（master 要的是"最多 29 个"，不是"恒为 29 个"）。
    // 顺序按 ISCED 代号升序，保证每次打开图的位置稳定（否则节点会跳来跳去）。
    let mut nodes: Vec<GraphNode> = Vec::new();
    // ★ 只算「真有用户卡片」的学科（`dom_index` 里还有学科卡自己，
 // 它们不能把一个空白学科拉上图 —— ）。
    let mut used: Vec<String> = dom_index
        .keys()
        .filter(|c| active_domains.contains(*c))
        .cloned()
        .collect();
    used.extend(tree_domains.iter().cloned());
    used.sort();
    used.dedup();
 // ① 学科卡先上：29 张随包卡里，**只有下面真有卡的那几个学科**才画。
    //    卡的 id 是普知识 id（`ffff00xx` 编号），不是负数段 —— 这样它点开就是普通卡片浮层。
    let mut subject_drawn: std::collections::HashSet<String> = std::collections::HashSet::new();
    for code in &used {
        if let Some(sid) = subject_card.get(code) {
            subject_drawn.insert(code.clone());
            let _ = sid;
        }
    }
    // ② 没有学科卡的学科，仍然画老的谱系节点兜底（极少数情况：某个学科下的卡
    //    都是多关键词卡 / 落位失败，`used` 里只有一个没有学科卡的代号）。
    //    学科卡自己也要当知识节点，所以在下面统一按 "knowledge" 输出（见 2) 段）。
    let has_unclassified = kn_rows
        .iter()
        .any(|(kid, ..)| card_family.get(kid).map(|s| s.is_empty()).unwrap_or(true));
    for code in &used {
        if subject_drawn.contains(code) {
            continue;
        }
        let name = family_display_name(code);
        nodes.push(family_node(family_node_id(code), code, &name, 0));
    }
    if has_unclassified || used.is_empty() {
        nodes.push(family_node(UNCLASSIFIED_ID, "", "未分类", 0));
    }

    // 2) 知识节点：学科卡 / 单关键词卡 / 多关键词卡，全是卡片。
    //
 // 挂载优先级（「把 os库 挂在信息与通信技术这个学科卡下面，
    // 中间的所有节点都不显示，只有后面真圈选了中间层才嵌进去」）：
    //   ① 有真实 parent_id（追问/派生的卡）⇒ 挂母卡；
    //   ② 爬父命中了某张**卡** ⇒ 挂那张卡；
    //   ③ 都没有 ⇒ 挂本学科的学科卡；
    //   ④ 连学科卡都没有 ⇒ 挂谱系兜底点（保证不会从图上消失）。
    for (kid, code, parent_id, depth, title, summary, got, starred, _pid, created_at, kind_tags, mastery, kw_raw, dom_raw, tree_raw) in &kn_rows {
        let fam = card_family.get(kid).cloned().unwrap_or_default();
        let fam_id = if fam.is_empty() { UNCLASSIFIED_ID } else { family_node_id(&fam) };
        let fam_label = if fam.is_empty() {
            "未分类".to_string()
        } else {
            family_display_name(&fam)
        };
 // ★ 已经变成一根线的桥卡不再当节点（第 3 条：
        //   「桥卡就是图谱上的一种连线，已经有的桥卡点击那条连线就可以显示」）。
        //   只有端点被删、线画不出来的那种才继续走到下面，退化成普通节点。
        if bridged_as_line.contains(kid) {
            continue;
        }
        // 桥卡若退化成节点（端点被删），也要标出来，别和普通卡混在一起
        let kind = if bridge_ids.contains(kid) {
            crate::bridge_card::BRIDGE_ORIGIN.to_string()
        } else {
            card_kind_of.get(kid).cloned().unwrap_or_default()
        };
        let is_subject = kind == "subject";
        // ★ 学科卡只在「下面真有卡」时上图（m07121）；没卡的学科连点都不出现。
        if is_subject && !subject_card.contains_key(&fam) {
            continue;
        }

        // 学科卡挂「未分类」是不对的：它自己就是学科的根，没有爹。
        let eff_parent: Option<i64> = if is_subject {
            None
        } else if let Some(p) = parent_id {
            Some(*p)
        } else if let Some(pc) = card_parent_card.get(kid) {
            Some(*pc)
        } else if let Some(sid) = subject_card.get(&fam) {
            Some(*sid)
        } else {
            Some(fam_id)
        };

        // 图上层级 = 爹的层级 + 1（学科卡 = 0）。
        //   学科卡：0
        //   挂母卡：母卡 depth + 1（这里沿用库里的 depth，母子关系本来就是按它算的）
        //   挂别的卡：那张卡的 depth + 1（下面统一按 id 升序算，见 depth_of 表）
        let shown_depth: i64 = if is_subject {
            0
        } else if parent_id.is_some() {
            *depth
        } else if card_parent_card.contains_key(kid) {
            // 父卡可能还没算出来，先占位，下面第二遍修正
            *depth
        } else if subject_card.contains_key(&fam) {
            1
        } else {
            *depth
        };

        let mut kws: Vec<String> = if kw_raw.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str::<Vec<String>>(kw_raw).unwrap_or_default()
        };
        kws.retain(|k| !k.trim().is_empty());
        let mut doms: Vec<String> = if dom_raw.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str::<Vec<String>>(dom_raw).unwrap_or_default()
        };
        doms.retain(|d| kmp_judge::domains::is_valid_domain(d));
        doms.sort();
        doms.dedup();
 // 学科卡的关键词就是学科名本身（第 2 条：随包预置、关键词=学科名）
        if is_subject && kws.is_empty() {
            kws.push(title.clone());
        }
 // 这张卡在学科名词树里的**真实**位置（供抽屉显示；图上可能藏了几层 —— 拍板 A）
        let tree_path = if *tree_raw > 0 {
            tree_paths.get(tree_raw).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        let shown_label = if is_subject {
            title.clone()
        } else {
            fam_label.clone()
        };
        nodes.push(GraphNode {
            id: *kid,
            code: code.clone(),
            title: title.clone(),
            summary: summary.clone(),
            node_type: "knowledge".into(),
            card_kind: kind.clone(),
            parent_id: eff_parent,
            category_id: if is_subject { None } else { Some(fam_id) },
            depth: shown_depth,
            got: *got,
            starred: *starred,
            path_label: shown_label,
            created_at: *created_at,
            kind_tags: kind_tags.clone(),
            mastery: mastery.clone(),
            keywords: kws,
            domain_labels: doms.iter().map(|c| family_display_name(c)).collect(),
            domains: doms,
            tree_path,
        });
    }

    // 2b) 修正 depth：卡片挂在卡片下面时，得用**父卡**的 depth + 1。
    //     上面那遍读的是库里的 depth（那是"追问层数"，跟图上的层级不是一回事）。
    {
        let depth_of: std::collections::HashMap<i64, i64> =
            nodes.iter().map(|n| (n.id, n.depth)).collect();
        let parent_of: std::collections::HashMap<i64, Option<i64>> =
            nodes.iter().map(|n| (n.id, n.parent_id)).collect();
        for n in nodes.iter_mut() {
            if n.card_kind == "subject" || n.node_type != "knowledge" {
                continue;
            }
            // 沿爹链往上走到根，层数 = 链长
            let mut lv = 0i64;
            let mut cur = parent_of.get(&n.id).copied().flatten();
            let mut guard = 0;
            while let Some(p) = cur {
                guard += 1;
                if guard > 64 {
                    break;
                }
                lv += 1;
                if depth_of.get(&p).is_some() && parent_of.get(&p).copied().flatten().is_none() {
                    break;
                }
                cur = parent_of.get(&p).copied().flatten();
            }
            n.depth = lv;
        }
    }

    // 3) 边
    // 图上真正画出来的点（相似连线只允许连"看得见的"两张卡）
    let node_ids: std::collections::HashSet<i64> = nodes.iter().map(|n| n.id).collect();
    let mut edges: Vec<GraphEdge> = Vec::new();
 // 3a) 层级边：三种来源，全部画成**一样的线**（第 3 条「变成一样的线」）：
    //     ① 真实 parent_id（追问/派生）⇒ 母卡 → 子卡
    //     ② 爬父命中 ⇒ 那张卡 → 这张卡
    //     ③ 都没有 ⇒ 学科卡（或谱系兜底点）→ 这张卡
    //     线的 origin 统一写 "card"，前端只要看到它就把样式跟其它卡间连线对齐。
    for n in nodes.iter() {
        if n.node_type != "knowledge" {
            continue;
        }
        // 学科卡没有爹（它就是学科的根）
        let Some(p) = n.parent_id else { continue };
        edges.push(GraphEdge {
            src: p,
            dst: n.id,
            rel_type: "parent".into(),
            origin: "card".into(),
            weight: None,
            shared_words: Vec::new(),
        });
    }
    // 3a') 显式关系库（graph_edge.status='confirmed'，阶段 F 决策：只存显式关系，
    // 层级/兄弟派生边仍不入库；渲染时合并。显式边两端也按 baseline 过滤（新体系视图不见旧卡）
    let mut e_stmt = conn
        .prepare(
            "SELECT e.src_id, e.dst_id, e.rel_type, e.weight FROM graph_edge e
             JOIN knowledge s ON s.id = e.src_id
             JOIN knowledge d ON d.id = e.dst_id
             WHERE e.status='confirmed' AND e.rel_type <> 'bridge'
               AND s.id > ?1 AND d.id > ?1",
        )
        .map_err(|e| format!("graph_edge 查询失败: {e}"))?;
    let explicit: Vec<(i64, i64, String, f64)> = e_stmt
        .query_map(params![baseline], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(|e| format!("graph_edge 读取失败: {e}"))?
        .collect::<Result<_, _>>()
        .map_err(|e| format!("graph_edge 遍历失败: {e}"))?;
    for (src, dst, rel, w) in &explicit {
        edges.push(GraphEdge {
            src: *src,
            dst: *dst,
            rel_type: rel.clone(),
            origin: "explicit".into(),
            weight: Some(*w),
            shared_words: Vec::new(),
        });
    }
    // 3b) ★ 已删除「同 path 同 depth 相邻兄弟互连（origin='related'）」。
    //
 // 它是 报的「完全错误的分类」的真凶：所有圈选卡共用同一个
    // `capture:lasso` path，于是 16 张材料学卡和「MiniMax 订阅套餐」被串成一条长链。
    // 那条链零语义 —— 只是「谁先被圈到」。谱系改由 `knowledge.domains` 决定（见 1) 段）。
    // 层级关系仍走 3a) 的真实 parent_id（追问卡 → 母卡）。

    // 3c) keyword：**共享关键词**的卡对连边（2026-10-21 · 知识图谱地基）。
    //
    // ⚠ 这是四种边里**唯一表达真实语义**的一种：
    //   hierarchy = 父子（结构）、related = 同来源相邻（零语义，历史遗留）、
    //   explicit   = 人工/AI 确认（库里少）、keyword = 「这两张卡讲的是同一个概念」。
    //
    // 权重 = **共享了几个**概念（1 个最弱，≥3 个就很强）。
    // 它是**派生值**，库里没有对应行 ⇒ 前端只能显示、不能编辑
    // （与 hierarchy/related 的 `weight: None` 同性质，只是这里有值可显示）。
    let mut kw_pairs: std::collections::HashMap<(i64, i64), (usize, Vec<String>)> =
        std::collections::HashMap::new();
    for (_norm, cards) in kw_index.iter() {
        // `>40` 的是泛词（「方法」「概念」「原理」），连出去会把图织成毛球 ——
        // 与前端「来源分组」同一思路：**高频词不参与建边**。
        if cards.len() < 2 || cards.len() > 40 {
            continue;
        }
        let display = cards[0].1.clone();
        for i in 0..cards.len() {
            for j in (i + 1)..cards.len() {
                let (a, _) = &cards[i];
                let (b, _) = &cards[j];
                if a == b {
                    continue;
                }
                let key = if a < b { (*a, *b) } else { (*b, *a) };
                let e = kw_pairs.entry(key).or_insert_with(|| (0usize, Vec::new()));
                e.0 += 1;
                e.1.push(display.clone());
            }
        }
    }
    for ((a, b), (w, words)) in kw_pairs {
        log(&format!(
            "[graph] keyword 边 a={a} b={b} 共享={w} 词={:?}",
            words
        ));
        edges.push(GraphEdge {
            src: a,
            dst: b,
            rel_type: "shares_keyword".into(),
            origin: "keyword".into(),
            weight: Some(w as f64),
            shared_words: words,
        });
    }

    // 3d) domain：**同一学科**的卡对连边（V16 · 2026-10-21）。
    //
    // ⚠ 默认关（`settings::domain_link_enabled()`，master 拍板 m01448「1、默认关」）。
    //   为什么默认关：实测 19 张卡纯按同学科两两连 = **25 条边**，比关键词方案的
    //   11 条多一倍多，而且语义弱 —— 一个词能挂 7 个学科（「熵」同时属于 0702/0703/
    //   0711/0807/0817/0854/0812），同科 ≠ 相关。它适合当**筛选/分组**用，不适合当主线。
    //
    // 与 keyword 边的区别（前端据此画不同样式）：
    //   keyword = 「这两张卡讲同一个概念」（青色实线，悬停「因为 X」）；
    //   domain  = 「这两张卡同属一个一级学科」（灰色点线，悬停「同属 X」）。
    if crate::settings::domain_link_enabled() {
        append_domain_edges(&mut edges, &dom_index);
    }

 // 3e) bridge：**桥卡的线**（ · 2026-11-12 · 第 3 条）。
    //
    // 「桥卡就是图谱上的一种连线，已经有的桥卡点击那条连线就可以显示」
    // ⇒ A 与 B 之间画一根实线，`origin = "bridge"`，`weight` 记桥卡 id 让前端能点开它。
    //   **默认显示** —— 这是用户花 token 生成的，不该藏起来。
    //
 // ★ ：**一张桥卡只画一根线**。端点来自 graph_edge 的记录（见上面
    //   `bridge_pairs` 的注释）；老桥卡退化成"每边取 id 最小的那张"，也只画一根。
    for (bridge_id, a, b) in &bridge_pairs {
        if *a == *b || !node_ids.contains(a) || !node_ids.contains(b) {
            continue; // 端点已经不在图上了（被删 / 没过基线），这根线就不该存在
        }
        let dash_key = (*bridge_id, *a, *b);
        if !emitted_bridge.insert(dash_key) {
            continue;
        }
        edges.push(GraphEdge {
            src: *a,
            dst: *b,
            rel_type: "bridge".into(),
            origin: crate::bridge_card::BRIDGE_ORIGIN.into(),
            // 桥卡的 id 塞进 weight：前端点这根线时要用它开卡片。
            weight: Some(*bridge_id as f64),
            shared_words: Vec::new(),
        });
    }

 // 3f) similar：**同学科单关键词卡之间的相似连线**。
    //
 // ：「当同一个学科的两个关键词卡的关键词相似度大于一个固定的值时会自动
    // 生成一根线（这根线是最细的，且默认不显示，但是要有一个按钮可以让其显示）」
    // ⇒ 每次 graph_get 当场算、**不落库**：改阈值立即生效，也不留脏线。
    //   代价实测约 1~5 毫秒（509 行的计划里算过）。
    //   默认不画 —— 由前端工具栏第 4 颗「相似连线」开关决定，后端只管把线给出去。
    {
        // ⚠ 必须用 _conn 版本：这里已经持有 `conn` 了，再调 load_vectors(db) 会自锁死。
        let vectors = crate::keyword_embed::load_vectors_conn(&conn);
        if !vectors.is_empty() {
            let threshold = crate::settings::similar_threshold();
            let mut kw_cards: Vec<crate::keyword_embed::KwCard> = Vec::new();
            for (kid, _c, _p, _d, _t, _s, _g, _st, _pid, _ca, _kt, _m, kw_raw, dom_raw, _tid) in
                &kn_rows
            {
                // 桥卡 / 学科卡 / 多关键词卡都不参与（口径见 keyword_embed::pair_similar）
                if bridge_ids.contains(kid) || subject_ids.contains(kid) {
                    continue;
                }
                if !node_ids.contains(kid) {
                    continue; // 没画出来的卡（例如未过基线）不该连线
                }
                let mut kws: Vec<String> = if kw_raw.trim().is_empty() {
                    Vec::new()
                } else {
                    serde_json::from_str::<Vec<String>>(kw_raw).unwrap_or_default()
                };
                kws.retain(|k| !k.trim().is_empty());
                if kws.len() != 1 {
                    continue;
                }
                let mut doms: Vec<String> = if dom_raw.trim().is_empty() {
                    Vec::new()
                } else {
                    serde_json::from_str::<Vec<String>>(dom_raw).unwrap_or_default()
                };
                doms.retain(|d| kmp_judge::domains::is_valid_domain(d));
                doms.sort();
                let domain = doms.first().cloned().unwrap_or_default();
                if domain.is_empty() {
                    continue; // 没学科就没法「同学科比较」
                }
                kw_cards.push(crate::keyword_embed::KwCard {
                    id: *kid,
                    keyword: kws[0].clone(),
                    norm: crate::keyword_embed::normalize(&kws[0]),
                    domain,
                });
            }
            let pairs = crate::keyword_embed::pair_similar(&kw_cards, &vectors, threshold);
            if !pairs.is_empty() {
                log(&format!(
                    "[graph] 相似连线 阈值={threshold} 候选卡={} 连线={}",
                    kw_cards.len(),
                    pairs.len()
                ));
            }
            for p in pairs {
 // ★ 2026-11-12（第 2 条原话：「我要的是还没有生成桥卡的
                //   是青绿色的虚线，已经生成桥卡的是青绿色的实线」）：
                //   这对卡已经有桥卡了，就不再给前端发这根虚线 —— 两根线叠在一处，
                //   谁盖谁都不对。已有桥卡 ⇒ 只留那根实线。
                let key = if p.a < p.b { (p.a, p.b) } else { (p.b, p.a) };
                if bridge_keys.contains(&key) {
                    continue;
                }
                edges.push(GraphEdge {
                    src: p.a,
                    dst: p.b,
                    rel_type: "similar".into(),
                    origin: "similar".into(),
                    // 把相似度给前端：悬停气泡可以显示「相似度 0.71」
                    weight: Some(p.sim),
                    shared_words: vec![p.kw_a, p.kw_b],
                });
            }
        }
    }

    Ok(GraphData { nodes, edges })
}

/// 往上找第一个**要画出来**的祖先名词（不含自己）。找不到返回 `None`（= 挂学科谱系节点）。
///
/// 为什么需要：图上只画"真的住着卡片"的名词，
/// 中间那几层空名词藏起来。于是每个有卡名词要自己找个"最近的、也画出来的"爹，
/// 找不到就直接挂学科 —— 这正是 master 说的"只有 Python 的卡，就直接连到信息与通信技术上"。
fn tree_visible_ancestor(
    conn: &rusqlite::Connection,
    node_id: i64,
    visible: &std::collections::HashSet<i64>,
) -> Option<i64> {
    // 防御：树有环的话不能死循环（灌树时已验过无环，但这条路径是手写 SQL 爬的）。
    let mut guard = 0;
    let mut cur: Option<i64> = conn
        .query_row(
            "SELECT parent_id FROM domain_tree WHERE id=?1",
            params![node_id],
            |r| r.get::<_, Option<i64>>(0),
        )
        .unwrap_or(None);
    while let Some(p) = cur {
        if visible.contains(&p) {
            return Some(p);
        }
        guard += 1;
        if guard > 64 {
            return None;
        }
        cur = conn
            .query_row(
                "SELECT parent_id FROM domain_tree WHERE id=?1",
                params![p],
                |r| r.get::<_, Option<i64>>(0),
            )
            .unwrap_or(None);
    }
    None
}

/// 谱系节点的 id 基数（2026-10-21 · ISCED-29）。
///
/// 约定：谱系节点 id = `-(FAMILY_ID_BASE + 谱系序号)`，序号取 3 位代号转 i64（如 061 → 61）。
/// 为什么用 -1_000_000 起：knowledge 的 id 是自增正数（实测全库 1,700 上下），
/// 负 id 天然不冲突；再减一个足够大的基数，避免将来 knowledge 涨到 6 位数时与 `-61` 撞上。
const FAMILY_ID_BASE: i64 = 1_000_000;

/// 「未分类」桶的 id。用 -1 而不是 0：0 在 SQL 里语义含糊，且前端 `id === 0` 常被当假值。
const UNCLASSIFIED_ID: i64 = -1;

/// 谱系代号 → 谱系节点 id。
fn family_node_id(code: &str) -> i64 {
    match code.trim().parse::<i64>() {
        Ok(n) => -(FAMILY_ID_BASE + n),
        Err(_) => UNCLASSIFIED_ID,
    }
}

/// 学科树行号 → 图上树节点 id（V18 · 2026-11-11）。
///
/// 与谱系段（`1_000_000`）错开，用 `domain_tree::TREE_ID_BASE`（`2_000_000`）。
fn tree_node_id(row_id: i64) -> i64 {
    -(crate::domain_tree::TREE_ID_BASE + row_id)
}

/// 谱系代号的显示名。
///
/// 只认 `kmp_judge::domains::ISCED_FIELDS`（内嵌 29 个常量）——
/// 谱系清单是静态国标，两端必须给出**完全相同**的名字。
/// 查不到（旧 4 位码 / 自造码）⇒ 回落代号本身，绝不编造学科名。
fn family_display_name(code: &str) -> String {
    let c = code.trim();
    if c.is_empty() {
        return "未分类".to_string();
    }
    kmp_judge::domains::domain_name(c)
        .map(|s| s.to_string())
        .unwrap_or_else(|| c.to_string())
}

/// 造一个谱系节点（`node_type='category'`，前端据此画成大一号的"术语"球）。
fn family_node(id: i64, code: &str, title: &str, created_at: i64) -> GraphNode {
    GraphNode {
        id,
        code: if code.trim().is_empty() {
            "P-unclassified".to_string()
        } else {
            format!("P{code}")
        },
        title: title.to_string(),
        summary: String::new(),
        node_type: "category".into(),
        card_kind: String::new(),
        parent_id: None,
        category_id: None,
        depth: 0,
        got: false,
        starred: false,
        path_label: title.to_string(),
        created_at,
        kind_tags: String::new(),
        mastery: String::new(),
        keywords: Vec::new(),
        domains: Vec::new(),
        domain_labels: Vec::new(),
        tree_path: String::new(),
    }
}

/// 3d) 段的本体：把「同一谱系」的卡对追加成 `origin='domain'` 的边。
///
/// 抽成独立函数是为了**能单测**：它的两条门槛（每学科张数上限、已有 keyword 边不叠）
/// 都只在"开关打开"时才走到，而开关读的是**进程级配置文件**。若把逻辑留在
/// `graph_get_inner` 里，测试要么去改 `KMP_SETTINGS_PATH`（进程级 env，与 settings
/// 那组用例抢锁）、要么永远覆盖不到 —— 两者都是本项目踩过的 flaky 来源。
fn append_domain_edges(
    edges: &mut Vec<GraphEdge>,
    dom_index: &std::collections::HashMap<String, Vec<i64>>,
) {
    // 每谱系最多连 `DOMAIN_MAX_CARDS` 张：超了就是「高等数学」这种全班都学的公共课，
    // 连出去等于把所有卡缝成一张毛球（与 keyword 边 `>40` 不建边同一思路）。
    // 29 个谱系里 061（ICT）必然最先撞上限 —— 实测全库 35,387 个 ICT 词。
    const DOMAIN_MAX_CARDS: usize = 6;
    let mut dom_pairs: std::collections::HashMap<(i64, i64), (usize, Vec<String>)> =
        std::collections::HashMap::new();
    for (code, cards) in dom_index.iter() {
        if cards.len() < 2 || cards.len() > DOMAIN_MAX_CARDS {
            continue;
        }
        let display = family_display_name(code);
        for i in 0..cards.len() {
            for j in (i + 1)..cards.len() {
                let (a, b) = (cards[i], cards[j]);
                if a == b {
                    continue;
                }
                let key = if a < b { (a, b) } else { (b, a) };
                let e = dom_pairs
                    .entry(key)
                    .or_insert_with(|| (0usize, Vec::new()));
                e.0 += 1;
                e.1.push(display.clone());
            }
        }
    }
    for ((a, b), (w, mut names)) in dom_pairs {
        // 已有 keyword 边 ⇒ 跳过（keyword 语义更强，不需要再叠一条）
        if edges.iter().any(|e| {
            e.origin == "keyword" && ((e.src == a && e.dst == b) || (e.src == b && e.dst == a))
        }) {
            continue;
        }
        names.sort();
        names.dedup();
        log(&format!(
            "[graph] domain 边 a={a} b={b} 学科={:?}",
            names
        ));
        edges.push(GraphEdge {
            src: a,
            dst: b,
            rel_type: "same_domain".into(),
            origin: "domain".into(),
            weight: Some(w as f64),
            shared_words: names,
        });
    }
}

/// 关键词归一化：去空白 + 全角字母数字转半角 + 转小写。
/// 目的是让「CPU」「cpu 」「ＣＰＵ」落到同一个键上（否则同一个概念会被算成三个）。
fn normalize_kw(k: &str) -> String {
    let mut out = String::with_capacity(k.len());
    for c in k.chars() {
        if c.is_whitespace() {
            continue;
        }
        let n = c as u32;
        let c = if (0xFF01..=0xFF5E).contains(&n) {
            char::from_u32(n - 0xFEE0).unwrap_or(c)
        } else {
            c
        };
        for lc in c.to_lowercase() {
            out.push(lc);
        }
    }
    out
}

/// 全量读图谱（tauri 命令包装）。
#[tauri::command]
pub fn graph_get() -> Result<GraphData, String> {
    let db = global().ok_or("数据库未初始化")?;
    graph_get_inner(db)
}

/// 按需读取单张卡的正文（2026-09-23）。
///
/// 背景：`graph_get` 此前把全库 `body_md` 随图数据一起下发，实测 383,189 字符、
/// JSON 后约 1.10 MB，占载荷约 90%；而组网/树/时间线三镜一个字段都用不到 ——
/// 唯一消费点是详情抽屉的正文编辑框。改成抽屉打开时单取一次（约 10ms）。
///
/// 语义：分类节点（id<0）与不存在的 id 一律返回**空串**而不是 Err ——
/// "没有正文"是正常状态，不该让抽屉弹一个错误框。
#[tauri::command(async)]
pub fn graph_node_body(id: i64) -> Result<String, String> {
    let db = global().ok_or("数据库未初始化")?;
    graph_node_body_inner(db, id)
}

/// 可注入 db 的实现（单测直传内存库，与 graph_get_inner / edge_add_inner 同模式）。
fn graph_node_body_inner(db: &crate::db::Db, id: i64) -> Result<String, String> {
    if id <= 0 {
        return Ok(String::new());
    }
    let row = db.conn.lock().query_row(
        "SELECT code, COALESCE(body_md, '') FROM knowledge WHERE id=?1", params![id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    );
    match row {
        Ok((code, fallback)) => {
            if let Some(path) = card_for_edit(&code)? {
                let text = std::fs::read_to_string(path).map_err(|e| format!("读取笔记失败: {e}"))?;
                Ok(crate::vault_io::split_frontmatter_raw(&text).1.trim().to_string())
            } else {
                Ok(fallback)
            }
        }
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(String::new()),
        Err(e) => Err(format!("读取正文失败: {e}")),
    }
}

// 不猜测同一编号的两张笔记中哪一张应该被修改。
fn card_for_edit(code: &str) -> Result<Option<std::path::PathBuf>, String> {
    if code.is_empty() || !crate::vault_io::cards_dir().exists() { return Ok(None); }
    let mut found = None;
    for path in crate::vault_io::list_card_paths()? {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
        let (fm, _) = crate::vault_io::parse_frontmatter(&text);
        if fm.get("code").and_then(|v| v.as_str()) != Some(code) { continue; }
        if found.is_some() { return Err(format!("编号 {code} 对应多份笔记，请先核对")); }
        if crate::vault_io::split_frontmatter_raw(&text).0.is_empty() {
            return Err("笔记开头的属性不完整，无法编辑".into());
        }
        found = Some(path);
    }
    Ok(found)
}

/// 节点改名：id>0 → knowledge.title；id<0（谱系节点）**拒绝**。
///
/// 2026-10-21 改：以前 id<0 是 path 分类根，改的是 `path.label`。
/// 现在 id<0 是 ISCED-F 的谱系节点，名字来自静态国标常量，**不能改也不该改**
/// （改了就会和 29 类清单对不上，另一端同步过去也是一份错名字）。
#[tauri::command]
pub fn graph_rename(id: i64, title: String) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    graph_rename_inner(&db, id, title)
}

/// 这张卡是不是学科卡（`path_key = 'subject'`）。
///
/// 学科卡的东西全部随包预置 —— 第 3 条拍板「看可以、改不行」。
/// 不在这里拦的话，用户改了下次启动又被随包内容冲掉，等于给了个假按钮。
fn is_subject_card(conn: &rusqlite::Connection, id: i64) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM knowledge k JOIN path p ON p.id = k.path_id
         WHERE k.id = ?1 AND p.path_key = ?2",
        params![id, crate::subject_cards::SUBJECT_PATH_KEY],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .unwrap_or(false)
}

fn graph_rename_inner(db: &crate::db::Db, id: i64, title: String) -> Result<(), String> {
    let conn = db.conn.lock();
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err("标题不能为空".into());
    }
    if id < 0 {
        return Err("谱系名来自 ISCED-F 2013 标准，不能修改".into());
    }
 // ★ 2026-11-12 · 第 3 条「看可以、改不行」：
    //   学科卡的说明与名字都是应用自带、随包预置的，谁都不能改 ——
    //   改了下次启动会被随包内容覆盖回去，等于给了个假按钮。
    if is_subject_card(&conn, id) {
        return Err("学科卡的说明由应用自带，不能修改".into());
    }
    let now_ms = chrono::Local::now().timestamp_millis();
    conn.execute(
        "UPDATE knowledge SET title=?1, updated_at=?2 WHERE id=?3",
        params![title, now_ms, id],
    )
    .map_err(|e| format!("节点改名失败: {e}"))?;
    Ok(())
}

/// 保存正文（抽屉编辑）：同时可改标题。
#[tauri::command(async)]
pub fn graph_save_body(id: i64, title: String, body_md: String) -> Result<(), String> {
    if id < 0 {
        return Err("谱系节点没有正文".into());
    }
    let db = global().ok_or("数据库未初始化")?;
    graph_save_body_inner(db, id, title, body_md)
}

fn graph_save_body_inner(db: &crate::db::Db, id: i64, title: String, body_md: String) -> Result<(), String> {
    let title = title.trim().to_string();
    if title.is_empty() { return Err("标题不能为空".into()); }
    let code: String = {
        let conn = db.conn.lock();
        if is_subject_card(&conn, id) {
            return Err("学科卡的说明由应用自带，不能修改".into());
        }
        conn.query_row("SELECT code FROM knowledge WHERE id=?1", [id], |r| r.get(0))
            .map_err(|e| format!("查找卡片失败: {e}"))?
    };
    if let Some(path) = card_for_edit(&code)? {
        let result = crate::vault_io::card_save_inner(
            Some(db), path.to_string_lossy().into_owned(), Some(title), body_md,
        )?;
        if result["db_ok"] != true { return Err("笔记已保存，图谱记录不存在，请重新预演重建".into()); }
    } else {
        let summary = body_md.trim().chars().take(80).collect::<String>();
        db.conn.lock().execute(
            "UPDATE knowledge SET title=?1, body_md=?2, summary=?3, updated_at=?4 WHERE id=?5",
            params![title, body_md, summary, chrono::Local::now().timestamp_millis(), id],
        ).map_err(|e| format!("正文保存失败: {e}"))?;
    }
    Ok(())
}

#[test]
fn card_and_graph_edits_roundtrip_through_files_and_rebuild() {
    let base = std::env::temp_dir().join(format!("kmp-edit-{}", chrono::Utc::now().timestamp_nanos_opt().unwrap()));
    let _env = crate::vault_io::TempVaultEnv::with_backup(&base, &base.join("backup"));
    let cards = crate::vault_io::cards_dir();
    std::fs::create_dir_all(&cards).unwrap();
    let file = crate::vault_io::build_test_card(&cards, "demo", "---\r\ntitle: 甲\r\ncode: \"01000000\"\r\n---\r\n原文");
    let db = crate::db::open_in_memory().unwrap();
    crate::rebuild::rebuild_index(&db, false).unwrap();
    let id = db.conn.lock().query_row("SELECT id FROM knowledge", [], |r| r.get(0)).unwrap();
    crate::vault_io::card_save_inner(Some(&db), file.display().to_string(), Some("乙".into()), "卡片编辑".into()).unwrap();
    assert_eq!(graph_node_body_inner(&db, id).unwrap(), "卡片编辑");
    assert_eq!(crate::knowledge::get_knowledge(&db, id).unwrap().body_md, "卡片编辑");
    graph_save_body_inner(&db, id, "丙".into(), "图谱编辑".into()).unwrap();
    assert!(std::fs::read_to_string(file).unwrap().contains("图谱编辑"));
    assert_eq!(crate::knowledge::get_knowledge(&db, id).unwrap().summary, "图谱编辑");
    assert_eq!(crate::recall::local_search("图谱编辑").unwrap().hits[0].title, "丙");
    let again = crate::rebuild::rebuild_index(&db, false).unwrap();
    assert!(again.warnings.is_empty());
    assert_eq!(again.updated, 0);
    std::fs::remove_dir_all(base).unwrap();
}

// ─────────────────────────────────────────────────────────────
// 阶段 F：记忆体系元数据 + 显式关系库（graph_edge 正式化）
// ─────────────────────────────────────────────────────────────

fn is_valid_rel(t: &str) -> bool {
    REL_TYPES.contains(&t)
}

/// 校验 src/dst 必须是存在的知识节点（id>0）。
fn ensure_knowledge_exists(conn: &rusqlite::Connection, id: i64) -> Result<(), String> {
    if id <= 0 {
        return Err("关系只能连接知识节点（id 必须为正）".into());
    }
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM knowledge WHERE id=?1", params![id], |r| r.get(0))
        .map_err(|e| format!("节点校验失败: {e}"))?;
    if n == 0 {
        return Err(format!("节点不存在 id={id}"));
    }
    Ok(())
}

fn graph_meta_save_inner(
    db: &crate::db::Db,
    id: i64,
    kind_tags: String,
    mastery: String,
) -> Result<(), String> {
    if id <= 0 {
        return Err("知识节点 id 必须为正".into());
    }
    if !matches!(mastery.as_str(), "new" | "learning" | "mastered") {
        return Err(format!("mastery 校验失败: 非法值 {mastery}"));
    }
    // kind 闭集校验：按逗号拆分逐项校验
    let kinds = ["question", "answer", "concept", "claim", "evidence", "card"];
    for k in kind_tags.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if !kinds.contains(&k) {
            return Err(format!("kind 校验失败: 非法标签 {k}"));
        }
    }
    let conn = db.conn.lock();
    let now_ms = chrono::Local::now().timestamp_millis();
    // got ↔ mastery 兼容（拍板 #7）：mastered → got 置 1；回 new/learning 不清 got（保留学习记录语义，
    // 避免误丢"已掌握"历史，影响 learn_got 与掌握徽标）。单个 UPDATE 用 CASE 保持原子。
    conn.execute(
        "UPDATE knowledge SET kind_tags=?1, mastery=?2,
                got=CASE ?3 WHEN 'mastered' THEN 1 ELSE got END,
                updated_at=?4
         WHERE id=?5",
        params![kind_tags, mastery.clone(), mastery, now_ms, id],
    )
    .map_err(|e| format!("元数据保存失败: {e}"))?;
    Ok(())
}

/// 保存节点元数据（tauri 命令包装）。
#[tauri::command]
pub fn graph_meta_save(id: i64, kind_tags: String, mastery: String) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    graph_meta_save_inner(db, id, kind_tags, mastery)
}

fn edge_add_inner(
    db: &crate::db::Db,
    src: i64,
    dst: i64,
    rel_type: String,
    weight: Option<f64>,
    polarity: Option<String>,
    note: Option<String>,
) -> Result<(), String> {
    let rt = rel_type.trim().to_string();
    if !is_valid_rel(&rt) {
        return Err(format!("rel_type 校验失败: 非法类型 {rt}（闭集：{REL_TYPES:?}）"));
    }
    if src == dst {
        return Err("禁止自环（src == dst）".into());
    }
    let pol = polarity.unwrap_or_default();
    if (rt == "support" || rt == "rebut") && pol.trim().is_empty() {
        return Err("support/rebut 必须提供 polarity（support|rebut）".into());
    }
    let conn = db.conn.lock();
    ensure_knowledge_exists(&conn, src)?;
    ensure_knowledge_exists(&conn, dst)?;
    let w = weight.unwrap_or(1.0);
    conn.execute(
        "INSERT INTO graph_edge(src_id, dst_id, rel_type, weight, origin, status, polarity, actor, note)
         VALUES (?1, ?2, ?3, ?4, 'explicit', 'confirmed', ?5, 'manual', ?6)
         ON CONFLICT(src_id, dst_id, rel_type)
         DO UPDATE SET weight=excluded.weight, polarity=excluded.polarity, note=excluded.note, status='confirmed'",
        params![src, dst, rt, w, pol.trim(), note.unwrap_or_default().trim()],
    )
    .map_err(|e| format!("关系添加失败: {e}"))?;
    crate::log(&format!("[EDGE] add {src} -{rel_type}-> {dst} weight={w}"));
    Ok(())
}

/// 手动添加显式关系（status='confirmed' 直接生效；留痕 actor='manual'）。
#[tauri::command]
pub fn edge_add(
    src: i64,
    dst: i64,
    rel_type: String,
    weight: Option<f64>,
    polarity: Option<String>,
    note: Option<String>,
) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    edge_add_inner(db, src, dst, rel_type, weight, polarity, note)
}

/// 删除显式关系（按 src/dst/rel_type 精确匹配）。
#[tauri::command]
pub fn edge_remove(src: i64, dst: i64, rel_type: String) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    edge_remove_inner(db, src, dst, rel_type)
}

fn edge_remove_inner(db: &crate::db::Db, src: i64, dst: i64, rel_type: String) -> Result<(), String> {
    let conn = db.conn.lock();
    conn.execute(
        "DELETE FROM graph_edge WHERE src_id=?1 AND dst_id=?2 AND rel_type=?3",
        params![src, dst, rel_type],
    )
    .map_err(|e| format!("关系删除失败: {e}"))?;
    crate::log(&format!("[EDGE] remove {src} -{rel_type}-> {dst}"));
    Ok(())
}

/// 更新显式关系权重。
#[tauri::command]
pub fn edge_update_weight(src: i64, dst: i64, rel_type: String, weight: f64) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    edge_update_weight_inner(db, src, dst, rel_type, weight)
}

fn edge_update_weight_inner(db: &crate::db::Db, src: i64, dst: i64, rel_type: String, weight: f64) -> Result<(), String> {
    if !weight.is_finite() || weight <= 0.0 {
        return Err("权重必须为正数".into());
    }
    let conn = db.conn.lock();
    let n = conn
        .execute(
            "UPDATE graph_edge SET weight=?1 WHERE src_id=?2 AND dst_id=?3 AND rel_type=?4",
            params![weight, src, dst, rel_type],
        )
        .map_err(|e| format!("权重更新失败: {e}"))?;
    if n == 0 {
        return Err("未找到该关系（可能已删除）。请先添加再调权重".into());
    }
    Ok(())
}

/// AI 建议列表（graph_edge.status='suggested'；未确认不生效，角标展示）。
#[tauri::command]
pub fn graph_suggestions() -> Result<Vec<SuggestedEdge>, String> {
    let db = global().ok_or("数据库未初始化")?;
    graph_suggestions_inner(db)
}

fn graph_suggestions_inner(db: &crate::db::Db) -> Result<Vec<SuggestedEdge>, String> {
    let conn = db.conn.lock();
    let baseline = crate::knowledge::baseline_id(&conn);
    let mut stmt = conn
        .prepare(
            "SELECT e.id, e.src_id, e.dst_id, s.title, d.title, e.rel_type, e.weight,
                    e.polarity, e.actor, e.note, e.created_at
             FROM graph_edge e
             JOIN knowledge s ON s.id = e.src_id
             JOIN knowledge d ON d.id = e.dst_id
             WHERE e.status='suggested' AND s.id > ?1 AND d.id > ?1
             ORDER BY e.created_at",
        )
        .map_err(|e| format!("建议查询失败: {e}"))?;
    let rows = stmt
        .query_map(params![baseline], |r| {
            Ok(SuggestedEdge {
                id: r.get(0)?,
                src: r.get(1)?,
                dst: r.get(2)?,
                src_title: r.get(3)?,
                dst_title: r.get(4)?,
                rel_type: r.get(5)?,
                weight: r.get(6)?,
                polarity: r.get(7)?,
                actor: r.get(8)?,
                note: r.get(9)?,
                created_at: r.get(10)?,
            })
        })
        .map_err(|e| format!("建议读取失败: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("建议遍历失败: {e}"))?;
    Ok(rows)
}

/// 采纳 AI 建议（status suggested → confirmed；留痕保留 actor/note）。
#[tauri::command]
pub fn edge_confirm(edge_id: i64) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    edge_confirm_inner(db, edge_id)
}

fn edge_confirm_inner(db: &crate::db::Db, edge_id: i64) -> Result<(), String> {
    let conn = db.conn.lock();
    let n = conn
        .execute("UPDATE graph_edge SET status='confirmed' WHERE id=?1 AND status='suggested'", params![edge_id])
        .map_err(|e| format!("建议采纳失败: {e}"))?;
    if n == 0 {
        return Err(format!("未找到待确认建议 edge_id={edge_id}（可能已处理）"));
    }
    crate::log(&format!("[EDGE] confirm #{edge_id}"));
    Ok(())
}

/// 忽略 AI 建议（直接删除，不留残留）。
#[tauri::command]
pub fn edge_reject(edge_id: i64) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    edge_reject_inner(db, edge_id)
}

fn edge_reject_inner(db: &crate::db::Db, edge_id: i64) -> Result<(), String> {
    let conn = db.conn.lock();
    let n = conn
        .execute(
            "DELETE FROM graph_edge WHERE id=?1 AND status='suggested'",
            params![edge_id],
        )
        .map_err(|e| format!("建议忽略失败: {e}"))?;
    if n == 0 {
        return Err(format!("未找到待忽略建议 edge_id={edge_id}（可能已处理）"));
    }
    crate::log(&format!("[EDGE] reject #{edge_id}"));
    Ok(())
}

// ─────────────────────────────────────────────────────────────
// 阶段 G（拍板 #1/#9）：AI 关系建议落库（confirm/judge 实时）+ offline 嵌入批跑
// ─────────────────────────────────────────────────────────────

/// AI 可产出的关系类型子集（target 标题匹配已存在卡）。
///
/// P2-4：**值单源** —— 与 prompt 文本同源于 `kmp_judge::AI_REL_TYPES`
/// （此前此处与 judge_lib 的 prompt 文本各存一份，改一处漏一处就会「prompt 许了、校验拒了」）。
const AI_REL_TYPES: [&str; 7] = kmp_judge::AI_REL_TYPES;

/// 落一条 AI 关系建议（confirm → suggested 待确认；judge → confirmed 直生效，均留痕 actor='judge'）。
/// 目标按标题精确匹配已存在新体系卡；不存在/自环/已有同型边 → 静默跳过（建议是锦上添花，不报错噪声）。
pub fn insert_ai_relation(
    db: &crate::db::Db,
    from_id: i64,
    target_title: &str,
    rel_type: &str,
    reason: &str,
    confirmed: bool,
) -> Result<(), String> {
    let rt = rel_type.trim();
    if !AI_REL_TYPES.contains(&rt) {
        return Err(format!("AI 关系类型非法: {rt}"));
    }
    let conn = db.conn.lock();
    let baseline = crate::knowledge::baseline_id(&conn);
    let tgt: Option<i64> = conn
        .query_row(
            "SELECT id FROM knowledge WHERE title=?1 AND id > ?2 ORDER BY id DESC LIMIT 1",
            params![target_title.trim(), baseline],
            |r| r.get(0),
        )
        .ok();
    let Some(tgt_id) = tgt else {
        return Ok(()); // 目标卡不存在：跳过
    };
    if from_id == tgt_id {
        return Ok(()); // 禁自环
    }
    let exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM graph_edge WHERE src_id=?1 AND dst_id=?2 AND rel_type=?3
             UNION ALL SELECT COUNT(*) FROM graph_edge WHERE src_id=?2 AND dst_id=?1 AND rel_type=?3",
            params![from_id, tgt_id, rt],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if exists > 0 {
        return Ok(()); // 已有相同或反向关系（含待确认的），不重复
    }
    let status = if confirmed { "confirmed" } else { "suggested" };
    let polarity = if rt == "support" || rt == "rebut" { rt } else { "" };
    conn.execute(
        "INSERT INTO graph_edge(src_id, dst_id, rel_type, weight, origin, status, polarity, actor, note)
         VALUES (?1, ?2, ?3, 1.0, 'explicit', ?4, ?5, 'judge', ?6)",
        params![from_id, tgt_id, rt, status, polarity, reason.trim()],
    )
    .map_err(|e| format!("AI 建议写入失败: {e}"))?;
    crate::log(&format!("[AI-EDGE] {from_id} -{rt}-> {tgt_id} status={status}"));
    Ok(())
}

/// P2-2（M8 向量单源）：把 registry 里**已经算好**的向量搬进 `unit_embed`。
///
/// 为什么这是关键一步：`unit_embed` 此前只由 offline 批跑（30 分钟周期、仅近 24h 新卡）
/// 回填，实际长期近乎为空 —— 而 `recall::recall_db` 的语义路读的正是它，
/// 于是「语义召回」在真实使用中从未生效（只有关键词路在工作）。
/// 但向量**不需要重算**：写卡时 L3 去重已经算过一份并存进 `card_dedup.json[].embed`。
/// 本函数只做「搬一次家」——**本地零网络**，搬完 `unit_embed` 即可成为权威向量库。
///
/// 归属解析：registry 按 `file` 记录，而 `unit_embed` 主键是 `code`；桥接键取卡片
/// frontmatter 的 `code`（P0-2 起写卡即带）。**无 `code` 的存量卡一律跳过并计数** ——
/// 不做「按标题猜」的模糊匹配：猜错会把向量挂到别的卡上，比没有更糟。
///
/// 返回 `(回填成功, 跳过(无 code/读不到卡), registry 条目总数)`。
pub fn backfill_unit_embed_from(
    registry_path: &std::path::Path,
    cards_dir: &std::path::Path,
    db: &crate::db::Db,
) -> Result<(usize, usize, usize), String> {
    #[derive(serde::Deserialize)]
    struct Entry {
        file: String,
        #[serde(default)]
        embed: Option<Vec<f32>>,
    }
    #[derive(serde::Deserialize)]
    struct Wrap {
        #[serde(default)]
        cards: Vec<Entry>,
    }

    let txt = std::fs::read_to_string(registry_path)
        .map_err(|e| format!("读 registry 失败 {}: {e}", registry_path.display()))?;
    let wrap: Wrap = serde_json::from_str(&txt).map_err(|e| format!("registry 解析失败: {e}"))?;

    let mut ok = 0usize;
    let mut skipped = 0usize;
    let total = wrap.cards.len();
    let now = chrono::Local::now().timestamp();

    for e in &wrap.cards {
        let Some(vec) = e.embed.as_ref().filter(|v| !v.is_empty()) else {
            skipped += 1;
            continue;
        };
        // registry 的 `file` 是文件名（card_writer 登记时用的 file_name）
        let card = cards_dir.join(&e.file);
        let Ok(card_txt) = std::fs::read_to_string(&card) else {
            skipped += 1;
            continue;
        };
        let (fm, _body) = crate::vault_io::parse_frontmatter(&card_txt);
        let code = fm
            .get("code")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if code.is_empty() {
            skipped += 1;
            continue; // 无 code：不做模糊匹配（见函数说明）
        }
        let blob = bincode_pack(vec);
        {
            let conn = db.conn.lock();
            conn.execute(
                "INSERT OR REPLACE INTO unit_embed(code, model, vec, dim, updated_at)
                 VALUES (?1, 'bge-m3', ?2, ?3, ?4)",
                params![code, blob, vec.len() as i64, now],
            )
            .map_err(|e| format!("unit_embed 写入失败 code={code}: {e}"))?;
        }
        ok += 1;
    }
    crate::log(&format!(
        "[M8] unit_embed 回填：成功={ok} 跳过={skipped} registry 条目={total}"
    ));
    Ok((ok, skipped, total))
}

/// 使用默认路径（`_assets/_index/card_dedup.json` + `认知卡片/`）的回填入口。
pub fn backfill_unit_embed_from_registry(db: &crate::db::Db) -> Result<(usize, usize, usize), String> {
    backfill_unit_embed_from(
        &crate::vault_io::index_dir().join("card_dedup.json"),
        &crate::vault_io::cards_dir(),
        db,
    )
}

/// offline 模式：把新卡（近 24h、无显式边）的 bge-m3 向量回填进 unit_embed。
/// 批次3 P1-E：分批（batch=8）+ 并发 4 路（网络嵌入在锁外并行，写库串行短临界区）；
/// 网络嵌入失败的单卡跳过（不阻塞整体）。
///
/// ★ N1（Cycle 55）：返回 **`(done, failed)`** 而不是只返回 `done`。
///   原先只返回成功数 ⇒ **离线时返回 `Ok(0)`，与"没有新卡要回填"完全无法区分** ——
///   调用方（`run_offline_relation_batch`）据此发出 `ok=true, "embed=0 links=0"`，
///   **把"离线导致全部失败"报成了成功**。这正是台账说的"向量库静默为空"。
///   现在 `failed > 0` 就是**可判定的降级信号**。
pub fn backfill_embeddings(db: &crate::db::Db, window_secs: i64) -> Result<(usize, usize), String> {
    let conn = db.conn.lock();
    let baseline = crate::knowledge::baseline_id(&conn);
    // ★ Cycle 55 修单位 bug：`knowledge.created_at` 是**毫秒** epoch
    //   （knowledge.rs 的测试明确断言 > 1_700_000_000_000），
    //   而这里原先用 `timestamp()`（**秒**）⇒ `created_at >= win` **恒真**，
    //   `window_secs` 形同虚设（"近 24h 新卡"实际是"全库所有卡"）。
    //   发现方式：N1 加的单测取负窗口，本应无卡却返回了 3 张。
    let win = chrono::Local::now().timestamp_millis() - window_secs * 1000;
    let ids: Vec<(i64, String, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT k.id, k.title, k.summary FROM knowledge k
                 WHERE k.id > ?1 AND k.created_at >= ?2
                 ORDER BY k.id ASC LIMIT 50",
            )
            .map_err(|e| format!("批跑查询失败: {e}"))?;
        let rows = stmt
            .query_map(params![baseline, win], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|e| format!("批跑读取失败: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("批跑遍历失败: {e}"))?;
        rows
    };
    drop(conn);
    // 并发嵌入：std::thread::scope 精确借用 db（写库仅在每个嵌入结果返回后加锁短临界区）
    let mut done = 0usize;
    let mut failed = 0usize; // ★ N1：失败数要与成功数一起返回，否则调用方无法识别降级
    const BATCH: usize = 8;
    for chunk in ids.chunks(BATCH) {
        let results: Vec<(i64, bool, Vec<f32>)> = std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|(id, title, summary)| {
                    let text = format!("{title} {summary}");
                    s.spawn(move || match crate::recall::embed_text(&text) {
                        Ok(v) => (*id, true, v),
                        Err(e) => {
                            crate::log(&format!("[EMBED] 嵌入失败跳过 id={id}: {e}"));
                            (*id, false, Vec::new())
                        }
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for (id, ok, vec) in results {
            if !ok || vec.is_empty() {
                failed += 1; // ★ N1：计入失败数（原先只 continue，成功与"全失败"都是 0 条）
                continue;
            }
            let conn2 = db.conn.lock();
            let code: String = conn2
                .query_row("SELECT code FROM knowledge WHERE id=?1", params![id], |r| r.get(0))
                .unwrap_or_default();
            if code.is_empty() {
                continue;
            }
            // 幂等：已有向量则覆盖（新窗口会重复跑，最后写者胜）
            let dim = vec.len() as i64;
            let blob = bincode_pack(&vec);
            conn2
                .execute(
                    "INSERT INTO unit_embed(code, model, vec, dim, updated_at) VALUES (?1, 'bge-m3', ?2, ?3, ?4)
                     ON CONFLICT(code) DO UPDATE SET vec=excluded.vec, dim=excluded.dim, updated_at=excluded.updated_at",
                    params![code, blob, dim, chrono::Local::now().timestamp()],
                )
                .map_err(|e| format!("向量写入失败: {e}"))?;
            done += 1;
        }
    }
    Ok((done, failed))
}

/// offline 模式：基于 unit_embed 已有向量做语义相似批跑 —— 每张近 24h 新卡取其 Top2
/// 相似（相似度 ≥0.5、无显式边、非同 path）卡片，产出 link 建议（actor='rule'，suggested 待确认）。
/// 纯本地计算（不调网络），可单测。
pub fn embed_similar_links(db: &crate::db::Db, window_secs: i64, min_sim: f64) -> Result<usize, String> {
    let conn = db.conn.lock();
    let baseline = crate::knowledge::baseline_id(&conn);
    let win = chrono::Local::now().timestamp_millis() - window_secs * 1000; // ★ 同 backfill：毫秒（原先用秒，窗口恒真）
    // 载入 (knowledge_id, code, title, path_id, vec)
    struct U {
        id: i64,
        code: String,
        path_id: i64,
        vec: Vec<f32>,
    }
    let us: Vec<U> = {
        let mut stmt = conn
            .prepare(
                "SELECT k.id, k.code, k.path_id, u.vec, u.dim
                 FROM unit_embed u
                 JOIN knowledge k ON k.code = u.code
                 WHERE k.id > ?1 AND k.created_at >= ?2",
            )
            .map_err(|e| format!("相似批跑查询失败: {e}"))?;
        let rows = stmt
            .query_map(params![baseline, win], |r| {
                let id: i64 = r.get(0)?;
                let code: String = r.get(1)?;
                let path_id: i64 = r.get(2)?;
                let dim: i64 = r.get(4)?;
                let blob: Vec<u8> = r.get(3)?;
                Ok(U {
                    id,
                    code,
                    path_id,
                    vec: bincode_unpack(&blob, dim as usize),
                })
            })
            .map_err(|e| format!("相似批跑读取失败: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("相似批跑遍历失败: {e}"))?;
        rows
    };
    let mut created = 0usize;
    for (i, a) in us.iter().enumerate() {
        let mut cand: Vec<(f64, i64)> = Vec::new();
        for b in us.iter().skip(i + 1) {
            if a.path_id == b.path_id {
                continue; // 同 path 兄弟本来就 derived related，不重复
            }
            let sim = cosine_f32(&a.vec, &b.vec);
            if sim >= min_sim {
                cand.push((sim, b.id));
            }
        }
        cand.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
        for (sim, b_id) in cand.iter().take(2) {
            let exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM graph_edge WHERE src_id=?1 AND dst_id=?2 AND rel_type='link'",
                    params![a.id, b_id],
                    |r| r.get(0),
                )
                .unwrap_or(1);
            if exists > 0 {
                continue;
            }
            conn.execute(
                "INSERT INTO graph_edge(src_id, dst_id, rel_type, weight, origin, status, polarity, actor, note)
                 VALUES (?1, ?2, 'link', ?3, 'explicit', 'suggested', '', 'rule', '语义相似')",
                params![a.id, b_id, sim],
            )
            .map_err(|e| format!("相似建议写入失败: {e}"))?;
            created += 1;
        }
    }
    Ok(created)
}

/// `keyword_embed.rs` 也要用同一套编码，故放开到 crate 内可见
/// （同 `bincode_unpack` 的理由：两处各写一份编码必然漂移，A 写 B 读就会错位）。
pub(crate) fn bincode_pack(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}
/// P0-4：召回（recall.rs）需要复用同一套向量解码，故放开到 crate 内可见
/// （避免为了读一个 BLOB 再写一份解码实现 —— 两份实现必然漂移）。
pub(crate) fn bincode_unpack(b: &[u8], dim: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(dim);
    for chunk in b.chunks_exact(4).take(dim) {
        let arr: [u8; 4] = [chunk[0], chunk[1], chunk[2], chunk[3]];
        out.push(f32::from_le_bytes(arr));
    }
    out
}
/// 同上：与 `bincode_unpack` 成对，放开给 crate 内召回复用。
pub(crate) fn cosine_f32(a: &[f32], b: &[f32]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for (x, y) in a.iter().zip(b.iter()) {
        let x = *x as f64;
        let y = *y as f64;
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

/// 供自检：内存库种子 + 全量图断言（层级边/关联边/分类根）。
#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{migrations::migrate, open_in_memory};
    use crate::knowledge::{derive_meta, insert_knowledge, set_knowledge_flags, KnowledgeMeta};

    /// ★ N1（Cycle 55）：`backfill_embeddings` 必须**同时**返回失败数。
    /// 这条测"**没有卡可回填**"的路径：应为 `(0, 0)` —— 即 failed=0，
    /// 与"有卡但嵌入全失败"（failed>0）**可区分**。
    /// （真离线那条路径依赖网络、不适合单测；但返回类型已经是 `(done, failed)`，
    ///   类型系统强制调用方处理失败数 —— 加上这条正向断言，"0 条"不再含义不明。）
    #[test]
    fn backfill_returns_failure_count_too() {
        let db = seed();
        // 窗口取负 → 没有卡落在窗口内 → 一次尝试都没有
        let (done, failed) = backfill_embeddings(&db, -1).expect("回填");
        assert_eq!(
            (done, failed),
            (0, 0),
            "无卡可回填时应为 done=0 且 failed=0（不是含义模糊的单个 0）"
        );
    }

    fn seed() -> crate::db::Db {
        let db = open_in_memory().expect("内存库");
        migrate(&db.conn.lock()).expect("迁移");
        // 用 insert_knowledge 写层级（依赖 code alloc，需 path 存在 → alloc_code 会建 path）
        let m1 = KnowledgeMeta { title: "Rust 所有权".into(), summary: "内存安全核心".into(), body_md: "正文 A".into() };
        let m2 = KnowledgeMeta { title: "借用检查器".into(), summary: "编译期规则".into(), body_md: "正文 B".into() };
        let m3 = KnowledgeMeta { title: "生命周期标注".into(), summary: "借用范围".into(), body_md: "正文 C".into() };
        let r1 = insert_knowledge(&db, "kmp-selftest", None, &m1).expect("插入顶层");
        let r2 = insert_knowledge(&db, "kmp-selftest", Some(r1), &m2).expect("插入子1");
        let r3 = insert_knowledge(&db, "kmp-selftest", Some(r1), &m3).expect("插入子2");
        assert!(r1 > 0 && r2 > 0 && r3 > 0);
        db
    }

 /// 2026-10-21 · ISCED-29 改造后的骨架判据（/ m03015）。
    ///
    /// 这条同时守四件事，任何一件坏了都要红：
    /// ① 谱系节点**只来自 `knowledge.domains`**，不再来自 path 表；
    /// ② 「同批圈选兄弟链」（origin='related'）**已彻底消失** —— 它是 master 报的
    ///    「完全错误的分类」真凶（16 张材料卡与「MiniMax 订阅套餐」串成一条长链）；
    /// ③ 顶层卡（depth=0）由谱系节点兜住，所以图不会散成一堆没爹的浮点；
    /// ④ 真实 parent_id 的父子边照旧（追问卡 → 母卡）。
    #[test]
    fn graph_uses_isced_families_instead_of_path_categories() {
        let db = seed();
        let g = graph_get_inner(&db).expect("graph_get");
        let kns = g.nodes.iter().filter(|n| n.node_type == "knowledge").count();
        assert_eq!(kns, 3, "应有 3 个知识节点");

        // ① 一张卡都没标谱系 ⇒ 只有「未分类」一个谱系节点
        let cats: Vec<_> = g.nodes.iter().filter(|n| n.node_type == "category").collect();
        assert_eq!(cats.len(), 1, "无 domains 时只该有 1 个「未分类」谱系节点");
        assert_eq!(cats[0].title, "未分类");
        assert_eq!(cats[0].id, UNCLASSIFIED_ID);

        // ② 兄弟链必须消失
        assert_eq!(
            g.edges.iter().filter(|e| e.origin == "related").count(),
            0,
            "同批圈选兄弟链已删除，不该再产生 origin='related' 的边"
        );

        // ④ 真实父子边：r1 → r2、r1 → r3
        let card_parent = g
            .edges
            .iter()
            .filter(|e| e.origin == "card" && e.src > 0)
            .count();
        assert_eq!(card_parent, 2, "r1 → r2 / r1 → r3 两条父子边");

        // ③ 谱系兜住顶层卡：谱系 → r1（r2/r3 有真爹，不再重复挂谱系）
        let fam_edges: Vec<_> = g
            .edges
            .iter()
            .filter(|e| e.origin == "card" && e.src == UNCLASSIFIED_ID)
            .collect();
        assert_eq!(fam_edges.len(), 1, "只有顶层卡 r1 挂谱系");
        assert_eq!(fam_edges[0].dst, 1);
        let _ = derive_meta("", "", &[]);
    }

    /// 标了谱系的卡：按 ISCED 代号建谱系节点，名字用内嵌的 29 类清单翻译，
    /// 且**只画真有卡片的谱系**（29 个全画会在空处摆一圈孤点）。
    #[test]
    fn graph_draws_only_families_that_have_cards() {
        let db = seed();
        {
            let conn = db.conn.lock();
            conn.execute(
                "UPDATE knowledge SET domains=?1 WHERE id=?2",
                rusqlite::params![r#"["061"]"#, 1],
            )
            .expect("写 domains");
            conn.execute(
                "UPDATE knowledge SET domains=?1 WHERE id=?2",
                rusqlite::params![r#"["053"]"#, 2],
            )
            .expect("写 domains");
        }
        let g = graph_get_inner(&db).expect("graph_get");
        let mut cats: Vec<&str> = g
            .nodes
            .iter()
            .filter(|n| n.node_type == "category")
            .map(|n| n.title.as_str())
            .collect();
        cats.sort();
        // id=3 没标谱系 ⇒ 「未分类」桶也必须出现，否则那张卡会浮空
        // 顺序按 Unicode 升序：信(4FE1) < 未(672A) < 物(7269)
        assert_eq!(cats, vec!["信息与通信技术", "未分类", "物理科学"]);
        assert!(g.nodes.len() < 29, "只画用到的谱系，不该把 29 个全画出来");

        // 谱系节点的 id 必须与 knowledge 的正 id 永不相撞
        for n in g.nodes.iter().filter(|n| n.node_type == "category") {
            assert!(n.id < 0, "谱系节点必须用负 id，实际 {}", n.id);
            assert_ne!(n.id, 0, "不能用 0 当 id（前端 id===0 常被当假值）");
        }
    }

 /// ★ 2026-11-12 · ：
    /// **名词不再是图上的点**，卡直接挂到"往上走第一张已存在的卡"。
    ///
    /// 这条守 master 的原话：「只有 Python 下级的关键词卡，就直接把这个卡连接在
    /// 信息与通信技术这个最基础的节点上，中间的所有节点都不显示」。
    #[test]
    fn card_hangs_on_nearest_card_up_the_tree() {
        let db = seed();
        {
            let conn = db.conn.lock();
            // 造一条 061 / 软件工程 / 编程语言 / Python 的真分支
            let root = add_tree_node(&conn, 900, "061", None, "信息与通信技术", 1);
            let se = add_tree_node(&conn, 901, "061", Some(root), "软件工程", 2);
            let lang = add_tree_node(&conn, 902, "061", Some(se), "编程语言", 3);
            let py = add_tree_node(&conn, 903, "061", Some(lang), "Python", 4);
            let path: String = conn
                .query_row(
                    "SELECT path FROM domain_tree WHERE id=?1",
                    rusqlite::params![py],
                    |r| r.get(0),
                )
                .expect("path");
            assert!(path.ends_with("/Python"), "真实路径必须留下，实际 {path}");
            // r1 标 061 并住进 Python（r2/r3 是它的子卡，会跟着挂到它下面）
            conn.execute(
                "UPDATE knowledge SET keywords=?1, domains=?2, tree_node_id=?3 WHERE id=?4",
                rusqlite::params![r#"["Python"]"#, r#"["061"]"#, py, 1],
            )
            .expect("写卡");
        }
        let g = graph_get_inner(&db).expect("graph_get");

        // ① 图上不再有任何"名词点"
        let trees = g.nodes.iter().filter(|n| n.node_type == "tree").count();
        assert_eq!(trees, 0, "名词不该再是图上的点，实际 {trees} 个");

        // ② 该学科没有学科卡 ⇒ 卡挂到谱系兜底点（中间几层都被藏掉）
        let card = g.nodes.iter().find(|n| n.id == 1).expect("卡节点");
        assert_eq!(
            card.parent_id,
            Some(family_node_id("061")),
            "中间几层都被藏掉、又没有学科卡 ⇒ 挂谱系兜底点"
        );
        // ③ 真实路径不能丢（抽屉里要能查到）
        assert!(
            card.tree_path.ends_with("/Python"),
            "真实路径必须留在图上，实际 {}",
            card.tree_path
        );
        // ④ 它是单关键词卡
        assert_eq!(card.card_kind, "single");
    }

 /// ★ 2026-11-12 · 学科卡存在时，卡就直接挂学科卡（的正式形态）。
    #[test]
    fn card_hangs_on_subject_card_when_present() {
        let db = seed();
        {
            let conn = db.conn.lock();
            let root = add_tree_node(&conn, 910, "053", None, "物理科学", 1);
            let atom = add_tree_node(&conn, 911, "053", Some(root), "原子结构", 2);
            add_subject_card(&conn, "053", "物理科学");
            conn.execute(
                "UPDATE knowledge SET keywords=?1, domains=?2, tree_node_id=?3 WHERE id=?4",
                rusqlite::params![r#"["原子结构"]"#, r#"["053"]"#, atom, 1],
            )
            .expect("写卡");
        }
        let g = graph_get_inner(&db).expect("graph_get");

        let subject: Vec<&GraphNode> = g.nodes.iter().filter(|n| n.card_kind == "subject").collect();
        assert_eq!(subject.len(), 1, "该学科下真有卡 ⇒ 学科卡必须出现");
        assert_eq!(subject[0].title, "物理科学");
        let sid = subject[0].id;

        let card = g.nodes.iter().find(|n| n.id == 1).expect("卡节点");
        assert_eq!(card.parent_id, Some(sid), "有学科卡就挂学科卡");
        assert_eq!(card.depth, 1, "学科卡在第 0 层，卡在第 1 层");
        assert_eq!(subject[0].depth, 0);
        // 关键词卡与学科卡之间那条线，与普通卡间连线同样走 origin='card'
        let up: Vec<i64> = g
            .edges
            .iter()
            .filter(|e| e.origin == "card" && e.dst == 1)
            .map(|e| e.src)
            .collect();
        assert_eq!(up, vec![sid], "连线来源必须是学科卡，实际 {up:?}");
    }

 /// ★ 2026-11-12 · 学科卡只在「下面真有用户卡片」时上图（原话：
    /// 「只有用户有了某个学科点下的关键词卡时才会在图谱上显示对应最上级的学科点关键词卡」）。
    /// 这条要守住的是：29 张学科卡全在库里，但一个字都没圈的学科不能在图上冒出来。
    #[test]
    fn subject_card_stays_hidden_when_nothing_is_filed_under_it() {
        let db = seed();
        {
            let conn = db.conn.lock();
            // 两个学科都造好树根与学科卡：053 下面有卡，054 下面空着
            let root53 = add_tree_node(&conn, 930, "053", None, "物理科学", 1);
            let atom = add_tree_node(&conn, 931, "053", Some(root53), "原子结构", 2);
            add_subject_card(&conn, "053", "物理科学");
            add_tree_node(&conn, 940, "054", None, "数学与统计", 1);
            add_subject_card(&conn, "054", "数学与统计");
            conn.execute(
                "UPDATE knowledge SET keywords=?1, domains=?2, tree_node_id=?3 WHERE id=?4",
                rusqlite::params![r#"["原子结构"]"#, r#"["053"]"#, atom, 1],
            )
            .expect("写卡");
        }
        let g = graph_get_inner(&db).expect("graph_get");

        let subjects: Vec<&GraphNode> = g
            .nodes
            .iter()
            .filter(|n| n.card_kind == "subject")
            .collect();
        assert_eq!(
            subjects.len(),
            1,
            "该有一个学科卡（应用 053），实际 {subjects:?}",
            subjects = subjects.iter().map(|n| n.title.clone()).collect::<Vec<_>>()
        );
        assert_eq!(subjects[0].title, "物理科学");
        // 054 一张卡都没有 ⇒ 它的学科卡（与它的谱系点）都不该出现
        assert!(
            g.nodes.iter().all(|n| n.title != "数学与统计"),
            "空白学科不能上图"
        );
    }

    /// ★ 2026-11-12 · 有卡的两层之间**保留真实上下级**：上一层有卡就挂上一层。
    #[test]
    fn cards_keep_hierarchy_between_themselves() {
        let db = seed();
        {
            let conn = db.conn.lock();
            let root = add_tree_node(&conn, 920, "061", None, "信息与通信技术", 1);
            let se = add_tree_node(&conn, 921, "061", Some(root), "软件工程", 2);
            let lang = add_tree_node(&conn, 922, "061", Some(se), "编程语言", 3);
            let py = add_tree_node(&conn, 923, "061", Some(lang), "Python", 4);
            // r1 住编程语言，r2 住 Python ⇒ r2 该挂到 r1 上（编程语言有卡了）
            conn.execute(
                "UPDATE knowledge SET keywords=?1, domains=?2, tree_node_id=?3 WHERE id=?4",
                rusqlite::params![r#"["编程语言"]"#, r#"["061"]"#, lang, 1],
            )
            .expect("写卡1");
            conn.execute(
                "UPDATE knowledge SET keywords=?1, domains=?2, tree_node_id=?3 WHERE id=?4",
                rusqlite::params![r#"["Python"]"#, r#"["061"]"#, py, 2],
            )
            .expect("写卡2");
        }
        let g = graph_get_inner(&db).expect("graph_get");

        let lang_card = g.nodes.iter().find(|n| n.id == 1).expect("编程语言卡");
        let py_card = g.nodes.iter().find(|n| n.id == 2).expect("Python 卡");
        assert_eq!(
            py_card.parent_id,
            Some(lang_card.id),
            "上一层「编程语言」已经有卡 ⇒ Python 卡该挂在它下面"
        );
        assert_eq!(py_card.depth, lang_card.depth + 1, "层级 = 父卡 + 1");
        // 软件工程那层没卡 ⇒ 被藏掉，一个名词点都不该出现
        assert_eq!(g.nodes.iter().filter(|n| n.node_type == "tree").count(), 0);
    }

    /// 往 `knowledge` 里插一张学科卡（`path_key='subject'`），返回它的 id。
    fn add_subject_card(conn: &rusqlite::Connection, domain: &str, name: &str) -> i64 {
        conn.execute(
            "INSERT OR IGNORE INTO path(path_no, path_key, kind, label)
             VALUES ('ffff','subject','subject','学科卡')",
            [],
        )
        .expect("path");
        let pid: i64 = conn
            .query_row("SELECT id FROM path WHERE path_key='subject'", [], |r| r.get(0))
            .expect("path id");
        let code = crate::subject_cards::code_of(domain);
        conn.execute(
            "INSERT INTO knowledge(code, path_id, parent_id, depth, level_seq, title,
                                   summary, body_md, created_at, updated_at)
             VALUES (?1, ?2, NULL, 0, '', ?3, '', '', 0, 0)",
            rusqlite::params![code, pid, name],
        )
        .expect("学科卡");
        let kid = conn.last_insert_rowid();
        let tid: Option<i64> = conn
            .query_row(
                "SELECT id FROM domain_tree WHERE domain=?1 AND depth=1 LIMIT 1",
                rusqlite::params![domain],
                |r| r.get(0),
            )
            .ok();
        conn.execute(
            "UPDATE knowledge SET keywords=?1, domains=?2, tree_node_id=?3 WHERE id=?4",
            rusqlite::params![
                format!(r#"["{name}"]"#),
                format!(r#"["{domain}"]"#),
                tid.unwrap_or(0),
                kid
            ],
        )
        .expect("学科卡元数据");
        kid
    }

    /// 往 `domain_tree` 插一个名词，返回它的 id。
    fn add_tree_node(
        conn: &rusqlite::Connection,
        id: i64,
        domain: &str,
        parent: Option<i64>,
        name: &str,
        depth: i64,
    ) -> i64 {
        let path = match parent {
            None => format!("{domain}/{name}"),
            Some(p) => {
                let pth: String = conn
                    .query_row(
                        "SELECT path FROM domain_tree WHERE id=?1",
                        rusqlite::params![p],
                        |r| r.get(0),
                    )
                    .expect("父路径");
                format!("{pth}/{name}")
            }
        };
        conn.execute(
            "INSERT INTO domain_tree(id, domain, parent_id, name, depth, path, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'bundle')",
            rusqlite::params![id, domain, parent, name, depth, path],
        )
        .expect("插名词");
        id
    }

    /// 往 `knowledge` 里插一张普通卡（单关键词、住在 `tid` 那个名词下），返回 id。
    ///
 /// 的桥卡 / 相似连线测试都要自己控制关键词与学科，
    /// 不能靠 `insert_knowledge`（它自己分配编号，还带一堆默认值）。
    fn add_card(conn: &rusqlite::Connection, kw: &str, domain: &str, tid: i64) -> i64 {
        conn.execute(
            "INSERT OR IGNORE INTO path(path_no, path_key, kind, label)
             VALUES ('0001','capture:lasso','capture','圈选')",
            [],
        )
        .expect("path");
        let pid: i64 = conn
            .query_row("SELECT id FROM path WHERE path_key='capture:lasso'", [], |r| {
                r.get(0)
            })
            .expect("path id");
        let code = format!("c{}", conn.last_insert_rowid() + 1);
        conn.execute(
            "INSERT INTO knowledge(code, path_id, parent_id, depth, level_seq, title,
                                   summary, body_md, created_at, updated_at)
             VALUES (?1, ?2, NULL, 0, '', ?3, '', '', 0, 0)",
            rusqlite::params![code, pid, kw],
        )
        .expect("插卡");
        let kid = conn.last_insert_rowid();
        conn.execute(
            "UPDATE knowledge SET keywords=?1, domains=?2, tree_node_id=?3 WHERE id=?4",
            rusqlite::params![
                format!(r#"["{kw}"]"#),
                format!(r#"["{domain}"]"#),
                tid,
                kid
            ],
        )
        .expect("卡元数据");
        kid
    }

    /// 往 `knowledge` 里插一张桥卡（`path_key='bridge'`，两个关键词），返回 id。
    fn add_bridge_card(
        conn: &rusqlite::Connection,
        kw_a: &str,
        kw_b: &str,
        domain: &str,
    ) -> i64 {
        conn.execute(
            "INSERT OR IGNORE INTO path(path_no, path_key, kind, label)
             VALUES ('fffe','bridge','bridge','桥卡')",
            [],
        )
        .expect("bridge path");
        let pid: i64 = conn
            .query_row("SELECT id FROM path WHERE path_key='bridge'", [], |r| r.get(0))
            .expect("bridge path id");
        let code = format!("b{}", conn.last_insert_rowid() + 1);
        let title = crate::bridge_card::bridge_title(kw_a, kw_b);
        conn.execute(
            "INSERT INTO knowledge(code, path_id, parent_id, depth, level_seq, title,
                                   summary, body_md, created_at, updated_at)
             VALUES (?1, ?2, NULL, 0, '', ?3, ?, ?, 0, 0)",
            rusqlite::params![code, pid, title, "摘要", "正文"],
        )
        .expect("插桥卡");
        let kid = conn.last_insert_rowid();
        conn.execute(
            "UPDATE knowledge SET keywords=?1, domains=?2 WHERE id=?3",
            rusqlite::params![
                format!(r#"["{kw_a}","{kw_b}"]"#),
                format!(r#"["{domain}"]"#),
                kid
            ],
        )
        .expect("桥卡元数据");
        kid
    }

 /// 桥卡：（第 3 条「桥卡就是图谱上的一种连线」）。
    ///
    /// 三种情况必须都能红：
    /// ① 两端都在 ⇒ 桥卡**不出现在 nodes 里**，改出一根 `origin="bridge"` 的边，
    ///    `weight` = 桥卡 id（前端靠它点开卡片）；
    /// ② 端点被删 ⇒ 线画不出来，桥卡退化成普通节点，**不许消失**；
    /// ③ 桥卡的 `card_kind` 标成 `bridge`，别和普通卡混在一起。
    #[test]
    fn bridge_card_draws_as_a_line_and_degrades_when_an_endpoint_is_gone() {
        let db = seed();
        let (a, b, bridge) = {
            let conn = db.conn.lock();
            add_tree_node(&conn, 5001, "053", None, "物理科学", 1);
            let a = add_card(&conn, "滑移系统", "053", 5001);
            let b = add_card(&conn, "滑移方向", "053", 5001);
            let bridge = add_bridge_card(&conn, "滑移系统", "滑移方向", "053");
            (a, b, bridge)
        };

        let g = graph_get_inner(&db).unwrap();
        // ① 桥卡不作为节点出现
        assert!(
            !g.nodes.iter().any(|n| n.id == bridge),
            "桥卡不该画成点：{:?}",
            g.nodes.iter().map(|n| (n.id, &n.title)).collect::<Vec<_>>()
        );
        // ② 取而代之的是一根线，两端是 A/B，weight 里带着桥卡 id
        let line = g
            .edges
            .iter()
            .find(|e| e.origin == "bridge")
            .expect("必须有一根桥卡线");
        assert_eq!((line.src.min(line.dst), line.src.max(line.dst)), (a.min(b), a.max(b)));
        assert_eq!(line.weight, Some(bridge as f64), "weight 要带桥卡 id");

        // ③ 删掉端点 B ⇒ 线画不出来，桥卡必须退化成节点
        {
            let conn = db.conn.lock();
            conn.execute("DELETE FROM knowledge WHERE id=?1", rusqlite::params![b])
                .expect("删端点");
        }
        let g2 = graph_get_inner(&db).unwrap();
        let node = g2
            .nodes
            .iter()
            .find(|n| n.id == bridge)
            .expect("端点没了，桥卡要退化成节点，不能消失");
        assert_eq!(node.card_kind, "bridge");
        assert!(
            !g2.edges.iter().any(|e| e.origin == "bridge"),
            "端点没了就不该还有桥卡线"
        );
    }

 /// 相似连线：（「同一个学科的两个关键词卡相似度大于
    /// 一个固定的值时会自动生成一根线，这根线是最细的」）。
    ///
    /// 这里不依赖真模型：直接往 `keyword_embed` 里塞两个构造好的向量，
    /// 验 ① 超过阈值才有线 ② 跨学科不连 ③ 同词不连 ④ 阈值改了立刻生效。
    #[test]
    fn similar_edges_follow_threshold_and_same_domain_rule() {
        let db = seed();
        {
            let conn = db.conn.lock();
            add_tree_node(&conn, 5002, "053", None, "物理科学", 1);
            add_tree_node(&conn, 5003, "061", None, "信息与通信技术", 1);
        }
        let (a, b, c) = {
            let conn = db.conn.lock();
            let a = add_card(&conn, "滑移系统", "053", 5002);
            let b = add_card(&conn, "滑移方向", "053", 5002);
            let c = add_card(&conn, "提示词", "061", 5003);
            (a, b, c)
        };
        // 造向量：a 与 b 几乎同向（cos≈1），c 与它们正交（cos=0）
        {
            let conn = db.conn.lock();
            let put = |conn: &rusqlite::Connection, kw: &str, v: [f32; 4]| {
                conn.execute(
                    "INSERT OR REPLACE INTO keyword_embed(keyword, model, vec, dim)
                     VALUES (?1, ?2, ?3, 4)",
                    rusqlite::params![
                        kw,
                        crate::keyword_embed::MODEL_TAG,
                        crate::graph::bincode_pack(&v)
                    ],
                )
                .expect("插向量");
            };
            put(&conn, "滑移系统", [1.0, 0.0, 0.0, 0.0]);
            put(&conn, "滑移方向", [0.99, 0.1, 0.0, 0.0]);
            put(&conn, "提示词", [0.0, 0.0, 1.0, 0.0]);
        }

        let g = graph_get_inner(&db).unwrap();
        let sims: Vec<(i64, i64)> = g
            .edges
            .iter()
            .filter(|e| e.origin == "similar")
            .map(|e| (e.src.min(e.dst), e.src.max(e.dst)))
            .collect();
        assert!(
            sims.contains(&(a.min(b), a.max(b))),
            "同科且高度相似的两张卡之间必须有线，实际 {sims:?}"
        );
        assert!(
            !sims.iter().any(|(x, y)| *x == c || *y == c),
            "跨学科（061 的提示词）绝不能连到 053 的卡：{sims:?}"
        );
    }

 /// 同词不连（第 2 条）—— 库里真有两张「提示词」、两张「DeepSeek」，
    /// 若不特判，图上必然连出一根"自己连自己"的线。
    #[test]
    fn similar_edges_never_link_two_cards_with_the_same_keyword() {
        let db = seed();
        {
            let conn = db.conn.lock();
            add_tree_node(&conn, 5004, "061", None, "信息与通信技术", 1);
        }
        let (a, b) = {
            let conn = db.conn.lock();
            let a = add_card(&conn, "提示词", "061", 5004);
            let b = add_card(&conn, "提示词", "061", 5004);
            (a, b)
        };
        {
            let conn = db.conn.lock();
            conn.execute(
                "INSERT OR REPLACE INTO keyword_embed(keyword, model, vec, dim)
                 VALUES (?1, ?2, ?3, 4)",
                rusqlite::params![
                    "提示词",
                    crate::keyword_embed::MODEL_TAG,
                    crate::graph::bincode_pack(&[1.0f32, 0.0, 0.0, 0.0])
                ],
            )
            .expect("插向量");
        }
        let g = graph_get_inner(&db).unwrap();
        assert!(
            !g.edges
                .iter()
                .any(|e| e.origin == "similar" && ((e.src == a && e.dst == b) || (e.src == b && e.dst == a))),
            "同一个词的两张卡之间不能有相似线"
        );
    }

    /// ★ 2026-10-21 · 知识图谱地基：**共享关键词**建边（V15）。
    ///
    /// 这是四种边里唯一表达真实语义的一种，master 的整张图就靠它。
    /// 所以判据必须能红 —— 分别验：① 共享才连 ② 权重=共享数 ③ 归一化
    /// ④ 泛词不建边（否则整张图会织成毛球）⑤ frontmatter 侧的写入路径。
    #[test]
    fn keyword_edges_follow_shared_concepts() {
        let db = seed();
        let set = |id: i64, kws: &str| {
            let conn = db.conn.lock();
            conn.execute(
                "UPDATE knowledge SET keywords=?1 WHERE id=?2",
                rusqlite::params![kws, id],
            )
            .expect("写 keywords");
        };
        // r1/r2 共享 CPU；r3 只有自己的词 ⇒ 不该连 r1/r2
        set(1, r#"["CPU","缓存"]"#);
        set(2, r#"["cpu","内存"]"#);   // 小写 ⇒ 归一后与 CPU 同键
        set(3, r#"["凸透镜"]"#);

        let g = graph_get_inner(&db).expect("graph_get");

        let kw: Vec<_> = g.edges.iter().filter(|e| e.origin == "keyword").collect();
        assert_eq!(kw.len(), 1, "r1 与 r2 共享 CPU ⇒ 恰好 1 条 keyword 边（r3 不该有）");
        assert_eq!(kw[0].weight, Some(1.0), "只共享 CPU 一个概念 ⇒ 权重 1");
        assert_eq!(
            kw[0].shared_words.len(),
            1,
            "共享词应回传，供前端显示「因为 CPU」"
        );

        // 全角 ＣＰＵ 必须与小写 cpu 归一到同一个键
        set(3, r#"["ＣＰＵ"]"#);
        let g2 = graph_get_inner(&db).expect("graph_get");
        let kw2: Vec<_> = g2.edges.iter().filter(|e| e.origin == "keyword").collect();
        // r1(CPU,缓存) r2(cpu,内存) r3(ＣＰＵ) ⇒ 三者两两共享 CPU ⇒ 3 条
        assert_eq!(kw2.len(), 3, "全角/小写/大写应归一，3 张卡两两共享 CPU ⇒ 3 条边");
        let w: Vec<i64> = kw2
            .iter()
            .map(|e| e.weight.unwrap_or(0.0) as i64)
            .collect();
        assert!(w.iter().all(|x| *x == 1), "每对只共享 CPU 一个概念，权重都应是 1：{w:?}");
    }

    /// 泛词防线：一个词被 40+ 张卡共用时**不建边**（否则整张图织成毛球）。
    #[test]
    fn keyword_edges_skip_overused_terms() {
        let db = seed();
        {
            let conn = db.conn.lock();
            for id in 1..=3 {
                conn.execute(
                    "UPDATE knowledge SET keywords=?1 WHERE id=?2",
                    rusqlite::params![r#"["方法"]"#, id],
                )
                .expect("写 keywords");
            }
            // 再插 38 张，共用「方法」⇒ 41 > 40 阈值
            for i in 0..38 {
                conn.execute(
                    "INSERT INTO knowledge(code, path_id, title, summary, body_md, created_at, updated_at, keywords)
                     VALUES (?1, (SELECT id FROM path WHERE path_key='kmp-selftest'), ?2, 's', 'b', 1, 1, '[\"方法\"]')",
                    rusqlite::params![format!("kw-fanout-{i:02}"), format!("泛词卡{i}")],
                )
                .expect("插泛词卡");
            }
        }
        let g = graph_get_inner(&db).expect("graph_get");
        assert_eq!(
            g.edges.iter().filter(|e| e.origin == "keyword").count(),
            0,
            "41 张卡共用「方法」属泛词 ⇒ 一条 keyword 边都不该建"
        );
    }

    /// V16 · 2026-10-21：**同一学科**的卡对连线（`origin='domain'`）。
    ///
    /// 为什么直接测 `append_domain_edges` 而不测 `graph_get_inner`：
    /// 这段逻辑在 `graph_get_inner` 里被 `settings::domain_link_enabled()` 包着，
    /// 而那个开关读**进程级配置文件**（`KMP_SETTINGS_PATH` 是 env）——
    /// 在测试里改它就会和 settings 那 20 来个用例抢同一个锁，是本项目踩过的 flaky 来源。
    /// 拆成纯函数后，两条判据（同学科才连 / 已有关键词边不叠）都能直接断言。
    #[test]
    fn domain_edges_link_same_subject_cards() {
        let mut dom: std::collections::HashMap<String, Vec<i64>> = std::collections::HashMap::new();
        dom.insert("061".into(), vec![1, 2, 3]);
        dom.insert("053".into(), vec![4]); // 只有一张 ⇒ 不连
        let mut edges: Vec<GraphEdge> = Vec::new();
        append_domain_edges(&mut edges, &dom);

        assert_eq!(edges.len(), 3, "061 的 3 张卡两两连 ⇒ 恰好 3 条（053 只 1 张，不连）");
        assert!(edges.iter().all(|e| e.origin == "domain"));
        assert!(edges.iter().all(|e| e.rel_type == "same_domain"));
        // 显示名一律走内嵌 29 类清单，两端都给出中文名
        for e in &edges {
            assert_eq!(
                e.shared_words,
                vec!["信息与通信技术".to_string()],
                "谱系名必须来自内嵌 ISCED-29 清单"
            );
            assert_eq!(e.weight, Some(1.0));
        }
    }

    /// 每学科张数超上限（>6）就不连：否则「高等数学」这种全校公共课会把全图缝成一团。
    #[test]
    fn domain_edges_skip_overcrowded_subject() {
        let mut dom: std::collections::HashMap<String, Vec<i64>> = std::collections::HashMap::new();
        dom.insert("054".into(), (1..=7).collect(),);
        let mut edges: Vec<GraphEdge> = Vec::new();
        append_domain_edges(&mut edges, &dom);
        assert_eq!(edges.len(), 0, "7 张卡同谱系 ⇒ 超过上限 6，一条都不建（防毛球）");
    }

    /// 同一对卡已有 keyword 边时**不再叠** domain 边：两条线重合会让用户拖动时看到线莫名变粗。
    #[test]
    fn domain_edges_do_not_stack_on_keyword_edges() {
        let mut dom: std::collections::HashMap<String, Vec<i64>> = std::collections::HashMap::new();
        dom.insert("061".into(), vec![1, 2]);
        let mut edges: Vec<GraphEdge> = vec![GraphEdge {
            src: 2, // 故意反着写：判断必须与 src/dst 顺序无关
            dst: 1,
            rel_type: "shares_keyword".into(),
            origin: "keyword".into(),
            weight: Some(1.0),
            shared_words: vec!["大语言模型".into()],
        }];
        append_domain_edges(&mut edges, &dom);
        assert_eq!(edges.len(), 1, "已有 keyword 边 ⇒ 不叠 domain 边");
        assert_eq!(edges[0].origin, "keyword", "留下的必须是语义更强的 keyword 边");
    }

    /// `knowledge.domains` 落库后必须**原样进 GraphNode**，并且显示名由后端翻好。
    ///
    /// 这条同时守三件事：① 解析 `COALESCE(k.domains,'')` 的那一列没接错位
    /// （14 列解构，错一个位置就会把 domains 读成 kind_tags 之类）；
    /// ② 显示名查不到时**回落代号**而不是空 —— 空白会被用户当成"没学科"；
    /// ③ 2026-10-21 换 ISCED-29 之后，旧 4 位代号（0702/0812）已不在白名单，
    ///    它们必须**回落成代号本身**而不是被翻成某个错的中文名
    ///    （否则历史卡片会显示一个凭空捏造的学科 —— 那就是编造）。
    #[test]
    fn node_carries_domains_and_labels() {
        let db = seed();
        {
            let conn = db.conn.lock();
            conn.execute(
                "UPDATE knowledge SET domains=?1 WHERE id=?2",
                rusqlite::params![r#"["061","053"]"#, 1],
            )
            .expect("写 domains");
            conn.execute(
                "UPDATE knowledge SET domains=?1 WHERE id=?2",
                rusqlite::params![r#"[]"#, 2],
            )
            .expect("写空 domains");
        }
        let g = graph_get_inner(&db).expect("graph_get");
        let n1 = g.nodes.iter().find(|n| n.id == 1).expect("节点 1");
        // 后端对 domains 做过 sort+dedup（顺序稳定、两端同步比较方便）⇒ 期望按代号升序
        assert_eq!(
            n1.domains,
            vec!["053".to_string(), "061".to_string()],
            "domains 应原样回传且已排序去重"
        );
        assert_eq!(
            n1.domain_labels.len(),
            2,
            "display 名必须与代号一一对应（少一个就是解构错位）"
        );
        // 内嵌 ISCED-29 清单里有这两个窄域，必须翻成中文名，不能回落代号
        assert!(
            n1.domain_labels.iter().all(|s| s.chars().any(|c| !c.is_ascii_digit())),
            "学科名应翻成中文，实际 {:?}",
            n1.domain_labels
        );
        let n2 = g.nodes.iter().find(|n| n.id == 2).expect("节点 2");
        assert!(n2.domains.is_empty(), "空数组应解析成空 Vec，不是 [\"\"]");
        assert!(n2.domain_labels.is_empty());
    }

    /// 旧体系代号（V16 之前落的 4 位码）在换 ISCED-29 之后**不许被瞎翻译**，也不许原样显示。
    ///
    /// 旧做法是「查不到就回落成代号本身」，界面上会直接看到一个 `0812` ——
    /// 用户既不知道它是什么，也没法判断它对不对。现在一律当**未分类**：
    /// 卡进「未分类」桶，等 V17 迁移把库里的值翻译过来，或者下次重新圈选时由模型重判。
    /// 宁可显示"未分类"，也不显示一个没人看得懂、还可能被当成学科的代号。
    #[test]
    fn legacy_four_digit_domain_is_treated_as_unclassified() {
        let db = seed();
        {
            let conn = db.conn.lock();
            conn.execute(
                "UPDATE knowledge SET domains=?1 WHERE id=?2",
                rusqlite::params![r#"["0812"]"#, 1],
            )
            .expect("写旧代号");
        }
        let g = graph_get_inner(&db).expect("graph_get");
        let n1 = g.nodes.iter().find(|n| n.id == 1).expect("节点 1");
        assert!(
            n1.domains.is_empty(),
            "旧 4 位代号不在 29 类白名单，必须被丢弃，实际 {:?}",
            n1.domains
        );
        assert!(n1.domain_labels.is_empty(), "不该给旧代号编一个中文名");
        assert_eq!(n1.category_id, Some(UNCLASSIFIED_ID), "应归入「未分类」桶");
        assert_eq!(n1.path_label, "未分类");
    }

    /// 阶段 F-1：显式关系库（graph_edge confirmed）合并进 graph_get。
    #[test]
    fn edge_add_merges_explicit_edge() {
        let db = seed();
        // 顶层卡 r1=1，子卡 r2=2/r3=3；手动加 link 边 r1→r2
        edge_add_inner(&db, 1, 2, "link".into(), Some(0.9), None, Some("测试链接".into())).expect("加边");
        let g = graph_get_inner(&db).expect("graph_get");
        let exp = g.edges.iter().filter(|e| e.origin == "explicit").count();
        assert_eq!(exp, 1, "应有 1 条显式边");
        let e = g.edges.iter().find(|e| e.origin == "explicit").unwrap();
        assert_eq!(e.src, 1);
        assert_eq!(e.dst, 2);
        assert_eq!(e.rel_type, "link");
        // 幂等冲突：重复 add 不报错（ON CONFLICT UPDATE）
        edge_add_inner(&db, 1, 2, "link".into(), Some(0.5), None, None).expect("重复加边应幂等");
    }

    /// 阶段 F-2：边写入校验（闭集 / 自环 / support 缺 polarity / 节点不存在）。
    #[test]
    fn edge_validation_rejects_bad_input() {
        let db = seed();
        assert!(edge_add_inner(&db, 1, 2, "illegal".into(), None, None, None).is_err(), "非法 rel_type 应拒绝");
        assert!(edge_add_inner(&db, 1, 1, "link".into(), None, None, None).is_err(), "自环应拒绝");
        assert!(edge_add_inner(&db, 1, 2, "support".into(), None, None, None).is_err(), "support 缺 polarity 应拒绝");
        assert!(edge_add_inner(&db, 1, 2, "support".into(), None, Some("support".into()), None).is_ok(), "support 带 polarity 应通过");
        assert!(edge_add_inner(&db, 999, 2, "link".into(), None, None, None).is_err(), "不存在节点应拒绝");
    }

    /// 阶段 F-3：元数据保存（mastery ↔ got 兼容同步 + kind 落库）。
    #[test]
    fn meta_save_syncs_mastery_and_got() {
        let db = seed();
        {
            let conn = db.conn.lock();
            // got 初始 0
            let got0: i64 = conn.query_row("SELECT got FROM knowledge WHERE id=1", [], |r| r.get(0)).unwrap();
            assert_eq!(got0, 0);
        }
        graph_meta_save_inner(&db, 1, "concept,claim".into(), "mastered".into()).expect("存元数据");
        let (got, mastery, tags): (i64, String, String) = {
            let conn = db.conn.lock();
            conn.query_row(
                "SELECT got, mastery, kind_tags FROM knowledge WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap()
        };
        assert_eq!(got, 1, "mastered 应同步 got=1");
        assert_eq!(mastery, "mastered");
        assert_eq!(tags, "concept,claim");
        // 校验：非法 mastery / 非法 kind
        assert!(graph_meta_save_inner(&db, 1, "".into(), "bogus".into()).is_err());
        assert!(graph_meta_save_inner(&db, 1, "badkind".into(), "new".into()).is_err());
        // 审查 P1-1 回归：mastered 切回 learning 不清 got（保留已掌握记录语义）
        set_knowledge_flags(&db, 1, true, false).expect("置 got");
        graph_meta_save_inner(&db, 1, "concept".into(), "learning".into()).expect("切回进行中");
        let got_keep: i64 = db
            .conn
            .lock()
            .query_row("SELECT got FROM knowledge WHERE id=1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(got_keep, 1, "回退 learning 不应清零 got");
    }

    /// 2026-10-21 · 分类名字**不再取「path 里最早那张卡的标题」**。
    ///
    /// 那套兜底（label → 代表卡标题 → 「分类 N」）已经整段删除：它让「MiniMax 订阅套餐」
 /// 挂在了「固体材料的结构」下面，因为那张卡只是**最早被圈到**而已。
    /// 现在分类名只来自 ISCED-F 2013 的 29 类清单。
    #[test]
    fn category_title_comes_from_isced_not_from_first_card() {
        let db = seed();
        let g = graph_get_inner(&db).expect("graph_get");
        let cat = g.nodes.iter().find(|n| n.node_type == "category").expect("谱系节点");
        assert_eq!(cat.title, "未分类", "没标谱系的卡只能进「未分类」桶");
        assert_ne!(
            cat.title, "Rust 所有权",
            "谱系名绝不能是该 path 里最早那张卡的标题（那是 master 报的错误分类）"
        );
        // 知识节点的 path_label 现在与谱系名同源（前端抽屉里显示「分类：物理科学」）
        let kn = g.nodes.iter().find(|n| n.node_type == "knowledge").expect("知识节点");
        assert_eq!(kn.path_label, cat.title, "path_label 应与谱系名同源");
    }

    /// 谱系名来自静态国标，**不许被改**（改了就和 29 类清单对不上，同步到另一端也是错名字）。
    #[test]
    fn family_node_cannot_be_renamed() {
        let db = seed();
        let err = graph_rename_inner(&db, UNCLASSIFIED_ID, "我的分类".into())
            .expect_err("谱系节点改名必须被拒绝");
        assert!(err.contains("ISCED"), "错误信息应说明原因，实际: {err}");
        // 普通卡片改名照旧
        graph_rename_inner(&db, 1, "新标题".into()).expect("卡片改名");
        let g = graph_get_inner(&db).expect("graph_get");
        assert!(g.nodes.iter().any(|n| n.id == 1 && n.title == "新标题"));
    }

    /// 2026-09-23：`graph_node_body` 的**三段语义** —— 有正文 / 无正文 / 不存在，
    /// 后两者都必须返回空串而不是 Err（"没有正文"是正常状态，不该弹错误框）。
    #[test]
    fn node_body_returns_empty_for_missing_and_category() {
        let db = seed();
        // Exercise the database fallback without matching a real card in the user's vault.
        db.conn.lock().execute("UPDATE knowledge SET code='' WHERE id=1", []).unwrap();
        let b = graph_node_body_inner(&db, 1).expect("读正文");
        assert_eq!(b, "正文 A", "应读到 seed 写入的正文");
        assert_eq!(graph_node_body_inner(&db, -1).expect("分类节点"), "", "分类节点应返回空串");
        assert_eq!(graph_node_body_inner(&db, 99999).expect("不存在的 id"), "", "不存在应返回空串");
    }

    /// 阶段 F-4：存量基线过滤（graph_get 只看 id > baseline 的新卡）。
    #[test]
    fn baseline_filters_legacy_cards() {
        let db = seed();
        {
            // 模拟迁移后由 STAFF 修改 baseline=3（存量 1..=3 废弃；迁移已在 seed 时写入 baseline=0，这里 UPDATE）
            let conn = db.conn.lock();
            conn.execute("UPDATE meta SET value='3' WHERE key='baseline_knowledge_id'", [])
                .expect("更新 baseline");
        }
        // 新卡 id=4（顶层）
        let m4 = KnowledgeMeta { title: "新体系卡".into(), summary: "s".into(), body_md: "b".into() };
        let _r4 = insert_knowledge(&db, "kmp-selftest", None, &m4).expect("插新顶层");
        let g = graph_get_inner(&db).expect("graph_get");
        let kns = g.nodes.iter().filter(|n| n.node_type == "knowledge").count();
        assert_eq!(kns, 1, "baseline 后应只显示 1 张新卡（id=4）");
        assert_eq!(g.nodes.iter().filter(|n| n.node_type == "knowledge").next().map(|n| n.title.as_str()), Some("新体系卡"));
        // 旧卡（id<=3）不被展示但仍在库（不物理删除）
        let n: i64 = db.conn.lock().query_row("SELECT COUNT(*) FROM knowledge", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 4, "存量卡未被物理删除");
    }

    /// 阶段 G-1：AI 关系建议 confirm→suggested / judge→confirmed，均留痕 actor='judge'；非法类型拒绝。
    #[test]
    fn ai_relation_confirm_vs_judge() {
        let db = seed();
        let m = KnowledgeMeta { title: "借用检查器".into(), summary: "s".into(), body_md: "b".into() };
        let tgt = insert_knowledge(&db, "kmp-selftest", None, &m).unwrap();
        // confirm（confirmed=false）→ suggested
        crate::graph::insert_ai_relation(&db, 1, "借用检查器", "link", "related", false).expect("suggested");
        let (status, actor): (String, String) = {
            let conn = db.conn.lock();
            conn.query_row("SELECT status, actor FROM graph_edge WHERE rel_type='link' AND dst_id=?1", params![tgt], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
        };
        assert_eq!(status, "suggested");
        assert_eq!(actor, "judge");
        // 同型已存在 → 幂等跳过；清掉重插验证 judge 模式 → confirmed
        db.conn.lock().execute("DELETE FROM graph_edge", []).unwrap();
        crate::graph::insert_ai_relation(&db, 1, "借用检查器", "link", "related", true).expect("confirmed");
        let (status2, _): (String, String) = db
            .conn
            .lock()
            .query_row("SELECT status, actor FROM graph_edge WHERE rel_type='link'", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(status2, "confirmed");
        // 目标不存在 → 静默跳过（Ok 无副作用）
        crate::graph::insert_ai_relation(&db, 1, "不存在的标题", "link", "", false).expect("跳过无报错");
        // 非法类型拒绝
        assert!(crate::graph::insert_ai_relation(&db, 1, "借用检查器", "badtype", "", false).is_err());
    }

    /// 阶段 G-2：offline 语义相似批跑（本地向量计算，产 link suggested，actor='rule'）。
    #[test]
    fn offline_similar_links_suggest() {
        let db = seed();
        let mk = |t: &str| KnowledgeMeta { title: t.into(), summary: "s".into(), body_md: "b".into() };
        let a = insert_knowledge(&db, "emb-a", None, &mk("Goroutine 并发")).unwrap();
        let b = insert_knowledge(&db, "emb-b", None, &mk("Go 并发模型")).unwrap();
        {
            let conn = db.conn.lock();
            let (ca, cb): (String, String) = (
                conn.query_row("SELECT code FROM knowledge WHERE id=?1", params![a], |r| r.get(0)).unwrap(),
                conn.query_row("SELECT code FROM knowledge WHERE id=?1", params![b], |r| r.get(0)).unwrap(),
            );
            let now = chrono::Local::now().timestamp();
            conn.execute(
                "INSERT INTO unit_embed(code,model,vec,dim,updated_at) VALUES (?1,'bge-m3',?2,3,?3)",
                params![ca, bincode_pack(&[1.0f32, 0.0, 0.0]), now],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO unit_embed(code,model,vec,dim,updated_at) VALUES (?1,'bge-m3',?2,3,?3)",
                params![cb, bincode_pack(&[0.9f32, 0.1, 0.0]), now],
            )
            .unwrap();
        }
        let created = crate::graph::embed_similar_links(&db, 24 * 3600, 0.5).expect("相似批跑");
        assert_eq!(created, 1, "应产出 1 条语义相似 link 建议");
        let (status, actor): (String, String) = db
            .conn
            .lock()
            .query_row("SELECT status, actor FROM graph_edge WHERE rel_type='link'", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(status, "suggested", "offline 批跑产出待确认建议");
        assert_eq!(actor, "rule");
    }
}

#[cfg(test)]
mod unit_embed_backfill_tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::knowledge::{get_code, insert_knowledge, KnowledgeMeta};

    fn seed(tmp: &std::path::Path) -> (crate::db::Db, String) {
        let db = open_in_memory().expect("内存库");
        let meta = KnowledgeMeta {
            title: "Rust 所有权".into(),
            summary: "简介".into(),
            body_md: "正文".into(),
        };
        let kid = insert_knowledge(&db, "web:x", None, &meta).expect("知识行");
        let code = get_code(&db, kid).expect("编号");
        (db, code)
    }

 /// P2-2 回归守卫：registry 里**已算好**的向量必须搬进 `unit_embed`
    /// （零网络）。这是「语义召回」从长期失效变为可用的前提。
    #[test]
    fn backfill_moves_registry_vectors_into_unit_embed() {
        let tmp = std::env::temp_dir().join(format!("kmp-bf-{}", std::process::id()));
        let cards = tmp.join("cards");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&cards).expect("建目录");
        let (db, code) = seed(&tmp);

        // 走 vault_io::build_test_card（通道唯一性自检只豁免该 helper 内的裸写）
        crate::vault_io::build_test_card(
            &cards,
            "Rust所有权",
            &format!("---\ntitle: \"Rust 所有权\"\ncode: \"{code}\"\n---\n\n正文\n"),
        );
        let rp = tmp.join("card_dedup.json");
        std::fs::write(
            &rp,
            "{\"cards\":[{\"file\":\"Rust所有权.md\",\"title\":\"Rust 所有权\",\"embed\":[0.1,0.2,0.3]}]}",
        )
        .expect("写 registry");

        let (ok, skipped, total) =
            backfill_unit_embed_from(&rp, &cards, &db).expect("回填应成功");
        assert_eq!((ok, skipped, total), (1, 0, 1), "应回填 1 条、跳过 0、共 1 条");

        let conn = db.conn.lock();
        let (dim, model, blob): (i64, String, Vec<u8>) = conn
            .query_row(
                "SELECT dim, model, vec FROM unit_embed WHERE code=?1",
                params![code],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("unit_embed 应有该 code 的行");
        assert_eq!(dim, 3, "维度应取自向量长度");
        assert_eq!(model, "bge-m3", "模型标识应与既有写入一致");
        assert_eq!(blob.len(), 12, "3 个 f32 = 12 字节（小端打包）");
        drop(conn);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// 无 `code` 的存量卡、无向量的条目：一律**跳过并计数**，绝不模糊匹配。
    #[test]
    fn backfill_skips_missing_code_and_missing_embed() {
        let tmp = std::env::temp_dir().join(format!("kmp-bf2-{}", std::process::id()));
        let cards = tmp.join("cards");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&cards).expect("建目录");
        let (db, _code) = seed(&tmp);

        // 卡存在但无 code；另一条 registry 条目干脆没有 embed；第三条卡文件不存在
        crate::vault_io::build_test_card(&cards, "nocode", "---\ntitle: \"无编号\"\n---\n\n正文\n");
        let rp = tmp.join("card_dedup.json");
        std::fs::write(
            &rp,
            "{\"cards\":[\n\
             {\"file\":\"nocode.md\",\"title\":\"无编号\",\"embed\":[0.1,0.2]},\n\
             {\"file\":\"second.md\",\"title\":\"无向量\"},\n\
             {\"file\":\"missing.md\",\"title\":\"文件不存在\",\"embed\":[0.3,0.4]}]}",
        )
        .expect("写 registry");

        let (ok, skipped, total) =
            backfill_unit_embed_from(&rp, &cards, &db).expect("回填应成功");
        assert_eq!(ok, 0, "三条都不该回填");
        assert_eq!(skipped, 3, "无 code / 无向量 / 读不到卡 都应计入跳过");
        assert_eq!(total, 3);

        let n: i64 = db
            .conn
            .lock()
            .query_row("SELECT COUNT(*) FROM unit_embed", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "跳过的条目不得留下任何向量行（宁缺勿错挂）");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
