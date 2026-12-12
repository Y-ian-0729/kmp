// KMP 学科名词树（2026-11-11 · ）
//
// 解决什么问题：
//   图谱此前只有 3 层 —— 学科（ISCED 29 类）→ 卡片 → 追问卡。`graph.rs` 把
//   所有 depth=0 的卡一律合成挂到学科节点下（`eff_parent = fam_id`），于是
// "大部分卡都直接连在学科的下级"，图看着平、联系牵强（报的）。
//
// 新做法（master 拍板）：
//   · 骨架是**一棵产品自带的学科名词树**（`resources/domain-tree.json`，
//     29 个学科 / 4661 个节点，随安装包出货）。树上**只有真实专业名词**，
//     除第一层是学科名外，其余每个节点都是名词，父子严格包含。
//   · 卡片是肉：每张卡落位到某个名词格，图上深度 = 名词深度 + 1。
//   · 树在这一层**只是一张表**（`domain_tree`）；"哪张卡住哪个格"存在
//     `knowledge.tree_node_id`。
//
// 与 `graph_topic.rs` 的区别（别搞混）：
//   `graph_topic` 是"用户手动给一个概念名 → AI 去搜相关卡 → 画一张以该概念为中心的图"，
//   一次只围绕一个概念；本文件是"全库卡自动分到一棵静态树里"，是骨架不是视图。
//
// 铁律（改这个文件前先读）：
// ① 树是**随包固定内容**，运行时**绝不做网络请求、绝不现造**（
//      "打开应用就应该有"，不许出现"正在准备学科树，约 5 分钟"）。
//   ② 重灌树**绝不能连累卡片**：`knowledge.tree_node_id` 故意不设外键，重灌时
//      只把这列归 0（= 待落位），卡片一张不动。
//   ③ 找不到树文件**不是错误**：记一条日志、功能关闭、其余全部照常。

use std::path::Path;

use rusqlite::params;

use crate::db::Db;

/// 图上树节点的 id 段基址：树节点 id = `-(TREE_ID_BASE + domain_tree.id)`。
///
/// 为什么要错开：`graph.rs` 里谱系节点占用 `FAMILY_ID_BASE = 1_000_000` 段
/// （`-(1_000_000 + 科代号数字)`），知识节点是正 id。给树单开 2_000_000 段，
/// 三个来源永远不会撞号。
pub const TREE_ID_BASE: i64 = 2_000_000;

/// `knowledge.tree_node_id` 的哨兵：**待落位**（新卡、或树换了版本被重置）。
pub const TREE_PENDING: i64 = 0;

/// `knowledge.tree_node_id` 的哨兵：**不参与**（动作类追问卡，如"帮我生成一个生活类比"）。
///
/// 为什么动作卡要排除：实测把它硬塞进树会出丑 ——
/// 「出 3 道练习题」被挂到「经典力学/牛顿运动定律」、「帮我生成一个生活类比」
/// 被挂到「量子力学/叠加原理」。它们不是知识概念，是操作指令。
pub const TREE_EXCLUDED: i64 = -1;

/// `meta` 表里记随包树版本（内容哈希前 8 位）的键。
pub const META_VERSION_KEY: &str = "domain_tree_version";

/// 一次灌树的结果（给日志和设置页状态用）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadReport {
    /// 随包树里的学科个数（合法 3 位代号）。
    pub domains: usize,
    /// 树里的名词节点总数（含 29 个学科根）。
    pub nodes: usize,
    /// 本次真正写入的行数；树没变、直接跳过时为 0。
    pub inserted: usize,
    /// 因为唯一键已存在而跳过的行数（同一份树灌第二遍时等于 nodes）。
    pub skipped: usize,
    /// 本次是否因为"版本变了"而清空重灌。
    pub reseeded: bool,
}

/// 随包树 JSON 的节点形状：`{"name":"名词","children":[...]}`。
#[derive(serde::Deserialize)]
struct JsonNode {
    name: String,
    #[serde(default)]
    children: Vec<JsonNode>,
}

/// 随包树 JSON 的学科条目：`{"name":"基础课程","tree":{...}}`。
#[derive(serde::Deserialize)]
struct JsonDomain {
    name: String,
    tree: Option<JsonNode>,
}

/// 算内容指纹（FNV-1a 64 位，取前 8 位十六进制）。
///
/// 为什么不用更"正规"的哈希算法：这里只需要"内容变了没有"这一个比特的信息，
/// 不值得为它引一个依赖；FNV-1a 十行就够，且对 172KB 的文件一毫秒跑完。
fn content_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")[..8].to_string()
}

/// 读当前库里记的树版本（没有 = 空串）。
fn stored_version(conn: &rusqlite::Connection) -> String {
    conn.query_row(
        "SELECT value FROM meta WHERE key=?1",
        params![META_VERSION_KEY],
        |r| r.get::<_, String>(0),
    )
    .unwrap_or_default()
}

fn write_version(conn: &rusqlite::Connection, v: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO meta(key,value) VALUES (?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![META_VERSION_KEY, v],
    )?;
    Ok(())
}

/// 数当前表里有多少行（状态查询用，也用于"树在库里但版本键丢了"的兜底）。
pub fn count_nodes(db: &Db) -> i64 {
    let conn = db.conn.lock();
    conn.query_row("SELECT COUNT(*) FROM domain_tree", [], |r| r.get(0))
        .unwrap_or(0)
}

/// 数当前表里有多少个学科（`depth = 1` 的根）。
pub fn count_domains(db: &Db) -> i64 {
    let conn = db.conn.lock();
    conn.query_row("SELECT COUNT(*) FROM domain_tree WHERE depth = 1", [], |r| {
        r.get(0)
    })
    .unwrap_or(0)
}

/// 把随包树灌进库。**幂等**：同一份内容灌第二遍不会新增行、也不会动卡片。
///
/// 三种情况：
/// 1. 库里没有树 / 内容哈希变了 ⇒ 清空 `domain_tree` 重灌，并把所有卡的
///    `tree_node_id` 归 0（等落位队列重挂）。**卡片一张不删**。
/// 2. 内容哈希一样且表里有行 ⇒ 直接跳过，`inserted = 0`。
/// 3. 文件读不到 / JSON 坏 ⇒ 返回 Err，调用方记日志后关闭功能（本函数不动库）。
pub fn load_bundled(db: &Db, path: &Path) -> Result<LoadReport, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取学科树失败（{}）: {e}", path.display()))?;
    let version = content_hash(&bytes);
    let doc: std::collections::BTreeMap<String, JsonDomain> =
        serde_json::from_slice(&bytes).map_err(|e| format!("学科树 JSON 解析失败: {e}"))?;

    let mut conn = db.conn.lock();

    // 情况 2：内容没变且表里确实有货 ⇒ 一遍都不重灌。
    let have = conn
        .query_row("SELECT COUNT(*) FROM domain_tree", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0);
    if have > 0 && stored_version(&conn) == version {
        let domains = conn
            .query_row("SELECT COUNT(*) FROM domain_tree WHERE depth = 1", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0);
        return Ok(LoadReport {
            domains: domains as usize,
            nodes: have as usize,
            inserted: 0,
            skipped: have as usize,
            reseeded: false,
        });
    }

    // 情况 1：清空重灌。⚠ 只清树、只把卡的落位标记归 0，绝不碰卡片本体。
    let reseeded = have > 0;
    let tx = conn
        .transaction()
        .map_err(|e| format!("学科树重灌事务开启失败: {e}"))?;
    tx.execute("DELETE FROM domain_tree", [])
        .map_err(|e| format!("清空学科树失败: {e}"))?;
    if reseeded {
        // ⚠ 只有原先真的落过位才需要归 0；首次建树时全库本来就是 0。
        tx.execute(
            "UPDATE knowledge SET tree_node_id = ?1 WHERE tree_node_id > 0",
            params![TREE_PENDING],
        )
        .map_err(|e| format!("重置卡片落位标记失败: {e}"))?;
    }

    let mut rep = LoadReport::default();
    rep.reseeded = reseeded;
    {
        let mut ins = tx
            .prepare(
                "INSERT OR IGNORE INTO domain_tree(domain, parent_id, name, depth, path, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'bundle')",
            )
            .map_err(|e| format!("学科树插入语句准备失败: {e}"))?;

        for (code, tag) in doc.iter() {
            // 代号必须是 29 类白名单里的 —— 树文件被谁手工改坏了也不许进脏数据。
            if !kmp_judge::domains::is_valid_domain(code) {
                continue;
            }
            let root = match &tag.tree {
                Some(t) => t,
                None => continue,
            };
            // 用学科名而不是 tag.name？两者一致（造树时就写的一样），取 tag.name 更权威，
            // 因为它是 `domains.rs` 里的官方中文名。根节点名统一用官方名，防止两份数据打架。
            let root_name = kmp_judge::domains::domain_name(code).unwrap_or(&tag.name);
            // 栈元素 = (节点, 父 id, 深度, 父路径, 强制名)。深度用 1 起步：第 1 层就是学科根。
            // 用显式栈而不是递归：树最深 6 层，递归也安全，但显式栈让"路径拼接"
            // 和"父 id 回填"在一处看得清，也顺手带上父路径省一次查库。
            let mut stack: Vec<(&JsonNode, Option<i64>, i64, String, Option<String>)> = Vec::new();
            stack.push((root, None, 1i64, code.to_string(), Some(root_name.to_string())));
            while let Some((node, parent_id, depth, parent_path, forced_name)) = stack.pop() {
                let name = match forced_name {
                    Some(n) => n,
                    None => {
                        let n = node.name.trim();
                        if n.is_empty() {
                            continue;
                        }
                        n.to_string()
                    }
                };
                // 路径用 `/` 拼，根是「代号/学科名」。唯一键 (domain, path) 靠它。
                let path = format!("{parent_path}/{name}");
                // ⚠ rusqlite 0.32 里 `Statement::execute` 直接返回受影响行数，
                //   没有 `Statement::changes()`（那是 Connection 上的方法）。
                let changed = ins
                    .execute(params![code, parent_id, name, depth, path])
                    .map_err(|e| format!("学科树写入失败（{path}）: {e}"))?;
                if changed > 0 {
                    rep.inserted += 1;
                } else {
                    rep.skipped += 1;
                }
                rep.nodes += 1;
                if depth == 1 {
                    rep.domains += 1;
                }
                // 刚插入的行拿 id 作子节点的父 id。
                let my_id: i64 = tx
                    .query_row(
                        "SELECT id FROM domain_tree WHERE domain=?1 AND path=?2",
                        params![code, path],
                        |r| r.get(0),
                    )
                    .map_err(|e| format!("读节点 id 失败（{path}）: {e}"))?;
                // 子节点入栈（倒序入、正序出，让树的插入顺序与文件顺序一致，日志更好读）
                for c in node.children.iter().rev() {
                    stack.push((c, Some(my_id), depth + 1, path.clone(), None));
                }
            }
        }
        drop(ins);
    }

    write_version(&tx, &version).map_err(|e| format!("写树版本失败: {e}"))?;

    // 情况 3 的兜底：树文件里一个合法学科都没有 ⇒ 别把库清成空的。
    if rep.nodes == 0 {
        tx.execute("DELETE FROM domain_tree", [])
            .map_err(|e| format!("回滚空树失败: {e}"))?;
        return Err("学科树文件里没有任何合法的学科节点".to_string());
    }

    tx.commit()
        .map_err(|e| format!("学科树提交失败: {e}"))?;
    Ok(rep)
}

/// 启动入口：找树 → 灌库 → 打日志。**永不返回 Err**（失败只关功能，不影响启动）。
///
/// 返回 `Some(报告)` = 这次真的处理了；`None` = 文件找不到或解析失败（已记日志）。
pub fn bootstrap(db: &Db) -> Option<LoadReport> {
    let path = match crate::kmp_dirs::domain_tree_path() {
        Some(p) => p,
        None => {
            crate::log("[TREE] 未找到随包学科树（resources/domain-tree.json），学科树功能关闭");
            return None;
        }
    };
    let t0 = std::time::Instant::now();
    match load_bundled(db, &path) {
        Ok(rep) => {
            if rep.inserted == 0 && !rep.reseeded {
                crate::log(&format!(
                    "[TREE] 随包树未变化，跳过重灌 学科={} 节点={} path={}",
                    rep.domains,
                    rep.nodes,
                    path.display()
                ));
            } else {
                crate::log(&format!(
                    "[TREE] 随包树已载入 学科={} 节点={} 新增={} 跳过={} 重灌={} 耗时={}ms path={}",
                    rep.domains,
                    rep.nodes,
                    rep.inserted,
                    rep.skipped,
                    rep.reseeded,
                    t0.elapsed().as_millis(),
                    path.display()
                ));
            }
            Some(rep)
        }
        Err(e) => {
            crate::log(&format!("[TREE] 学科树载入失败，功能关闭: {e}"));
            None
        }
    }
}

// ─────────────────────────────────────────────────────────────
// 卡片落位（阶段 3）
// ─────────────────────────────────────────────────────────────
//
// 一张卡怎么住进树里：
//   ① 先定学科（卡自带合法代号就免问，否则让 AI 从 29 类里挑一个）；
//   ② 再把该学科那棵树整段喂给 AI，让它「先自检档位、再报并列项、最后给路径」；
//   ③ 按它给的路径落库，路径上缺的中间层一并新建。
//
// 为什么不本地查表比对：实测 25 个真实关键词与 4778 个树名词**字面只撞 3 个**，
// 靠字符串匹配等于自欺欺人。AI 是"理解着挂"，必须走模型。

/// 一次批量落位的结果（给日志和设置页状态用）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlaceReport {
    /// 成功落位的卡片数。
    pub placed: usize,
    /// 被判定为动作卡、标记为"不参与"的卡片数。
    pub excluded: usize,
    /// 调用失败或返回不可用的卡片数（保持待落位，下次再试）。
    pub failed: usize,
    /// 这次落位过程中新建的树节点数（AI 补出来的中间层）。
    pub created_nodes: usize,
}

/// 动作类追问卡的标题前缀 —— 命中的卡**不进树**。
///
/// 为什么必须排除：实测把它们硬塞进树会出丑 ——「出 3 道练习题」被挂到
/// 「经典力学/牛顿运动定律」、「帮我生成一个生活类比」被挂到「量子力学/叠加原理」。
/// 它们不是知识概念，是"让 AI 干活"的指令，没有学科归属可言。
const ACTION_PREFIXES: &[&str] = &[
    "帮我", "请帮", "请给", "请出", "请用", "请举", "请再", "请解释", "请说明", "请比较",
    "出 ", "出几", "出3", "出三", "生成", "举一", "举几", "再举", "再来", "展开讲讲",
    "换一种", "详细说", "通俗", "用大白话", "举个例子", "画个",
];

/// 标题是不是动作指令（而不是一个知识概念）。
pub fn is_action_title(title: &str) -> bool {
    let t = title.trim();
    if t.is_empty() {
        return false;
    }
    // 长度也很能说明问题：真正的知识概念名极少超过 24 个字，指令句常常更长。
    if ACTION_PREFIXES.iter().any(|p| t.starts_with(p)) {
        return true;
    }
    // "……练习题""……例子""……类比" 结尾的，几乎都是让 AI 干活的。
    const ACTION_SUFFIXES: &[&str] = &["练习题", "习题", "例子", "类比", "总结一下", "再讲一遍"];
    ACTION_SUFFIXES.iter().any(|s| t.ends_with(s))
}

/// 从模型回复里抠出第一个 JSON 对象（模型的嘴不严，常带前言后语）。
fn extract_json(raw: &str) -> Result<serde_json::Value, String> {
    let s = raw.find('{').ok_or_else(|| format!("模型回复里没有 JSON: {}", head(raw)))?;
    let e = raw.rfind('}').ok_or_else(|| format!("模型回复 JSON 不完整: {}", head(raw)))?;
    if e <= s {
        return Err(format!("模型回复 JSON 残缺: {}", head(raw)));
    }
    serde_json::from_str(&raw[s..=e]).map_err(|err| format!("模型回复 JSON 解析失败（{err}）: {}", head(raw)))
}

/// 日志里截一段短文本，避免把整个模型回复刷进日志。
fn head(s: &str) -> String {
    let t: String = s.chars().take(80).collect();
    t.replace('\n', " ")
}

/// 调模型。走 `openai_complete` / `ollama_complete` 而不是判读入口 ——
/// 判读入口会把响应解析成判读结论，这里要的是自由文本（与 `graph_topic.rs` 同理由）。
fn call_model(prompt: &str) -> Result<String, String> {
    if kmp_judge::is_api_mode() {
        let cfg = kmp_judge::OpenAICfg::default();
        kmp_judge::openai_complete(prompt, &cfg, None)
    } else {
        let cfg = kmp_judge::OllamaCfg::default();
        kmp_judge::ollama_complete(prompt, &cfg)
    }
}

/// 把某个学科的树渲染成"缩进文本"，喂给落位 prompt。
///
/// 用缩进而不用 JSON：同样的信息，缩进文本的 token 数约为 JSON 的六成，
/// 而模型看缩进比看嵌套括号更不容易数错层。
fn tree_text(conn: &rusqlite::Connection, domain: &str) -> Result<String, String> {
    let mut stmt = conn
        .prepare(
            "SELECT name, depth FROM domain_tree WHERE domain=?1 ORDER BY depth, id",
        )
        .map_err(|e| format!("学科树读取语句准备失败: {e}"))?;
    let rows = stmt
        .query_map(params![domain], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })
        .map_err(|e| format!("学科树读取失败: {e}"))?;
    let mut out = String::new();
    for row in rows {
        let (name, depth) = row.map_err(|e| format!("学科树行读取失败: {e}"))?;
        // 第 1 层是学科根，不缩进；每深一层缩两个空格。
        let indent = "  ".repeat((depth - 1).max(0) as usize);
        out.push_str(&indent);
        out.push_str(&name);
        out.push('\n');
    }
    if out.is_empty() {
        return Err(format!("学科 {domain} 在库里没有任何树节点"));
    }
    Ok(out)
}

/// 第一步：定学科。卡自带合法代号就直接用，否则让 AI 从 29 类里挑一个。
fn decide_domain(card_domain: &str, title: &str, summary: &str) -> Result<String, String> {
    if kmp_judge::domains::is_valid_domain(card_domain) {
        return Ok(card_domain.to_string());
    }
    let prompt = format!(
        "从下面这门学科清单里，给这张卡片选**唯一一个**最贴切的学科代号。只输出 JSON：{{\"domain\":\"三位代号\"}}\n\n学科清单：{}\n\n卡片标题：{}\n卡片摘要：{}",
        kmp_judge::domains::domain_catalog(),
        title,
        summary.chars().take(120).collect::<String>()
    );
    let raw = call_model(&prompt)?;
    let v = extract_json(&raw)?;
    let code = v
        .get("domain")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !kmp_judge::domains::is_valid_domain(&code) {
        return Err(format!("模型给的学科代号不可用: {code}"));
    }
    Ok(code)
}

/// 第二步：让 AI 在树里给这个词找位置，返回从学科根**下一层**开始的路径。
///
/// 三问自检是照实测定下来的（8/10 判准，2 个可接受）：
///   ① 这个词属于哪一档（大分支 / 技术领域 / 具体技术 / 具体实现）；
///   ② 它该和树里哪几个名词**并列**；
///   ③ 再给从学科根往下的完整路径，缺的中间层一起给出。
/// 少了这三问，模型一律往最深处塞（`Python` 被塞进「Web服务器」下）。
fn decide_path(term: &str, tree: &str) -> Result<Vec<String>, String> {
    let prompt = format!(
        "下面是一棵学科名词树（缩进表示层级，第一行是学科名）：\n{tree}\n\
         现在要把一个名词「{term}」放进这棵树里。请先在内心回答三问，再给结论：\n\
         ① 它在现实中属于哪一档：大分支 / 技术领域 / 具体技术 / 具体实现？\n\
         ② 它应该和树里哪几个已有名词并列？（照着上面的树列出来）\n\
         ③ 从学科名往下的完整路径是什么？缺的中间层请一并给出名字。\n\
         只输出 JSON：{{\"path\":[\"第一层名词\",\"第二层名词\"],\"new\":[\"需要新建的名词\"]}}\n\
         要求：path 不包含学科名本身；path 里已有的层原样照抄树里的写法；\n\
         如果树里本来就有这个词，path 直接指向它，new 留空数组。"
    );
    let raw = call_model(&prompt)?;
    let v = extract_json(&raw)?;
    let path = v
        .get("path")
        .and_then(|x| x.as_array())
        .ok_or_else(|| format!("模型没给 path: {}", head(&raw)))?;
    let names: Vec<String> = path
        .iter()
        .filter_map(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if names.is_empty() {
        return Err("模型给了空路径".to_string());
    }
    Ok(names)
}

/// 收拾落位过程中留下的「空壳」名词节点，返回删掉的个数。
///
/// 为什么需要：落位时若模型给了一条和随包树不一致的路径（比如把「化学键」
/// 说成在「经典力学」下面），就会在树里多长出一个同名节点。卡片之后可能被
/// 重新落位到随包树上，那个多出来的节点就**既没有卡、也没有子节点** ——
/// 它不该留在库里污染下次的树文本（模型会看到两个「化学键」而更迷惑）。
///
/// 只删 `source='ai'` 且「没有卡住在它上面、也没有子节点」的，反复直到删不动：
/// 随包的 4661 个节点一个都不会被碰。
fn prune_orphan_ai(conn: &rusqlite::Connection) -> usize {
    let mut removed = 0usize;
    loop {
        let ids: Vec<i64> = {
            let mut stmt = match conn.prepare(
                "SELECT t.id FROM domain_tree t
                 WHERE t.source='ai'
                   AND NOT EXISTS (SELECT 1 FROM domain_tree c WHERE c.parent_id = t.id)
                   AND NOT EXISTS (SELECT 1 FROM knowledge k WHERE k.tree_node_id = t.id)",
            ) {
                Ok(s) => s,
                Err(_) => break,
            };
            let it = match stmt.query_map([], |r| r.get::<_, i64>(0)) {
                Ok(it) => it,
                Err(_) => break,
            };
            it.filter_map(|x| x.ok()).collect()
        };
        if ids.is_empty() {
            break;
        }
        for id in ids {
            if conn
                .execute("DELETE FROM domain_tree WHERE id=?1", params![id])
                .is_ok()
            {
                removed += 1;
            }
        }
    }
    if removed > 0 {
        crate::log(&format!("[TREE] 清理空壳名词 {removed} 个"));
    }
    removed
}

/// 收拾「同一学科里同名节点有多个」的历史遗留。
///
/// 为什么需要：`upsert_path` 是**修好之后**才会复用同名节点的（2026-11-11 试跑踩出来的）。
/// 修好之前那一次落位已经在库里留下了 13 组重名（「化学键」×3、「模型部署」×3 …）。
/// 这些多出来的节点上**还挂着卡**，所以 `prune_orphan_ai` 不敢删它们 —— 必须先把卡
/// 挪到「该留的那一个」上，再删空壳。
///
/// 谁是「该留的那一个」：`source='bundle'` 的随包节点优先（树是骨架）；都在 AI 建的
/// 里面挑层级最浅的那个（最浅的那个最可能是正经位置）。
///
/// 删完之后整棵树会重算一遍层级和路径（`depth` / `path`），因为被挪动过的子树原来
/// 那些数字已经不对了 —— 分层画图、卡片深度都吃这两列。
fn merge_duplicate_ai(conn: &rusqlite::Connection) -> usize {
    // 1) 找出所有重名组
    let groups: Vec<(String, String)> = {
        let mut stmt = match conn.prepare(
            "SELECT domain, name FROM domain_tree GROUP BY domain, name HAVING COUNT(*) > 1",
        ) {
            Ok(s) => s,
            Err(_) => return 0,
        };
        let it = match stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            Ok(it) => it,
            Err(_) => return 0,
        };
        it.filter_map(|x| x.ok()).collect()
    };
    if groups.is_empty() {
        return 0;
    }

    let mut merged = 0usize;
    for (domain, name) in groups {
        // 2) 挑要留的那个
        let keeper: Option<i64> = conn
            .query_row(
                "SELECT id FROM domain_tree WHERE domain=?1 AND name=?2
                 ORDER BY CASE WHEN source='bundle' THEN 0 ELSE 1 END, depth, id LIMIT 1",
                params![&domain, &name],
                |r| r.get(0),
            )
            .ok();
        let keeper = match keeper {
            Some(v) => v,
            None => continue,
        };
        // 3) 其余的：卡挪过来、子节点改挂过来、然后删掉
        let losers: Vec<i64> = {
            let mut stmt = match conn.prepare(
                "SELECT id FROM domain_tree WHERE domain=?1 AND name=?2 AND id<>?3",
            ) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let it = match stmt.query_map(params![&domain, &name, keeper], |r| r.get::<_, i64>(0)) {
                Ok(it) => it,
                Err(_) => continue,
            };
            it.filter_map(|x| x.ok()).collect()
        };
        for lose in losers {
            let _ = conn.execute(
                "UPDATE knowledge SET tree_node_id=?1 WHERE tree_node_id=?2",
                params![keeper, lose],
            );
            let _ = conn.execute(
                "UPDATE domain_tree SET parent_id=?1 WHERE parent_id=?2",
                params![keeper, lose],
            );
            if conn
                .execute("DELETE FROM domain_tree WHERE id=?1", params![lose])
                .is_ok()
            {
                merged += 1;
            }
        }
    }

    if merged > 0 {
        // 4) 重算全树的 depth / path（先都改成临时唯一值，避免 path 唯一键半路打架）
        let _ = conn.execute("UPDATE domain_tree SET path = '~fix/' || id", []);
        // 按 id 顺序从根往下推：根（parent_id IS NULL）深度 1
        let _ = conn.execute(
            "UPDATE domain_tree SET depth = 1 WHERE parent_id IS NULL",
            [],
        );
        let mut guard = 0;
        loop {
            // 一轮把「父节点已经算好、自己还没算」的全部推下去
            let changed = conn
                .execute(
                    "UPDATE domain_tree SET depth = (SELECT p.depth + 1 FROM domain_tree p WHERE p.id = domain_tree.parent_id)
                     WHERE parent_id IS NOT NULL
                       AND EXISTS (SELECT 1 FROM domain_tree p WHERE p.id = domain_tree.parent_id AND p.depth > 0)
                       AND (depth IS NULL OR depth <> (SELECT p.depth + 1 FROM domain_tree p WHERE p.id = domain_tree.parent_id))",
                    [],
                )
                .unwrap_or(0);
            guard += 1;
            if changed == 0 || guard > 32 {
                break;
            }
        }
        // 用递归 CTE 一次性拼出每行的真实路径（SQLite 支持 WITH RECURSIVE）
        let _ = conn.execute(
            "WITH RECURSIVE t(id, path) AS (
                 SELECT id, domain || '/' || name FROM domain_tree WHERE parent_id IS NULL
                 UNION ALL
                 SELECT c.id, t.path || '/' || c.name FROM domain_tree c JOIN t ON c.parent_id = t.id
             )
             UPDATE domain_tree SET path = (SELECT path FROM t WHERE t.id = domain_tree.id)
             WHERE EXISTS (SELECT 1 FROM t WHERE t.id = domain_tree.id)",
            [],
        );
        crate::log(&format!("[TREE] 合并同名节点 {merged} 个，已重算层级与路径"));
    }
    merged
}

/// 按路径把节点补进树，返回叶子节点 id。路径上已有的层直接复用，缺的新建。
///
/// 传进来的 `names` 是"学科根之下"的层，函数自己补上第 1 层学科根。
///
/// ★ 2026-11-11（实测踩出来的）：随包的树里**同一学科内名词不重名**（灌树时就已去重），
/// 所以「这个名词在这一科里已经存在、只是挂在别的父节点下」时必须**直接复用那个节点**，
/// 不能再建一个新的。首次试跑时没这条规则，结果「化学键」在物理科学下长了三份
/// （原子与分子物理下是随包的、凝聚态物理和经典力学下是新建的），
/// 「滑移系统」「模型部署」「提示词」同理。⇒ 先按 (父,名) 找，找不到再按 (学科,名) 找。
fn upsert_path(
    conn: &rusqlite::Connection,
    domain: &str,
    names: &[String],
) -> Result<(i64, usize), String> {
    let root_name = kmp_judge::domains::domain_name(domain).unwrap_or(domain);
    // 第 1 层：学科根。树灌好了就一定有；万一没有（例如被手工删了）顺手补上。
    let mut parent_id: i64 = match conn.query_row(
        "SELECT id FROM domain_tree WHERE domain=?1 AND depth=1",
        params![domain],
        |r| r.get(0),
    ) {
        Ok(v) => v,
        Err(_) => {
            conn.execute(
                "INSERT OR IGNORE INTO domain_tree(domain, parent_id, name, depth, path, source)
                 VALUES (?1, NULL, ?2, 1, ?3, 'ai')",
                params![domain, root_name, format!("{domain}/{root_name}")],
            )
            .map_err(|e| format!("补建学科根失败: {e}"))?;
            conn.query_row(
                "SELECT id FROM domain_tree WHERE domain=?1 AND depth=1",
                params![domain],
                |r| r.get(0),
            )
            .map_err(|e| format!("读学科根 id 失败: {e}"))?
        }
    };
    let mut parent_path = format!("{domain}/{root_name}");
    let mut created = 0usize;
    for name in names {
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM domain_tree WHERE domain=?1 AND parent_id=?2 AND name=?3",
                params![domain, parent_id, name],
                |r| r.get(0),
            )
            .ok()
            // ★ 同一学科里已经有同名名词（只是挂在别的父节点下）⇒ 复用它，
            //   不再新建。这一条保证「一个学科里一个名词只出现一次」。
            //   **随包的节点优先**（`source='bundle'`）：树是骨架，AI 临时造的那个只是
            //   上一次落位的中间产物，不该顶替随包的正牌名词。
            .or_else(|| {
                conn.query_row(
                    "SELECT id FROM domain_tree WHERE domain=?1 AND name=?2
                     ORDER BY CASE WHEN source='bundle' THEN 0 ELSE 1 END, depth LIMIT 1",
                    params![domain, name],
                    |r| r.get(0),
                )
                .ok()
            });
        let id = match existing {
            Some(id) => id,
            None => {
                let path = format!("{parent_path}/{name}");
                conn.execute(
                    "INSERT OR IGNORE INTO domain_tree(domain, parent_id, name, depth, path, source)
                     VALUES (?1, ?2, ?3, (SELECT depth+1 FROM domain_tree WHERE id=?2), ?4, 'ai')",
                    params![domain, parent_id, name, path],
                )
                .map_err(|e| format!("新建名词节点失败（{path}）: {e}"))?;
                let id: i64 = conn
                    .query_row(
                        "SELECT id FROM domain_tree WHERE domain=?1 AND path=?2",
                        params![domain, path],
                        |r| r.get(0),
                    )
                    .map_err(|e| format!("回读新建节点失败（{path}）: {e}"))?;
                created += 1;
                parent_path = path;
                id
            }
        };
        if existing.is_some() {
            // 命中已有层：把 parent_path 同步成它的真实路径，后续子层才拼得对。
            parent_path = conn
                .query_row(
                    "SELECT path FROM domain_tree WHERE id=?1",
                    params![id],
                    |r| r.get::<_, String>(0),
                )
                .unwrap_or(parent_path);
        }
        parent_id = id;
    }
    Ok((parent_id, created))
}

/// 一张卡落位（内部用）。返回 `(tree_node_id, 新建节点数)`；被排除时返回 `(TREE_EXCLUDED, 0)`。
fn place_one(conn: &rusqlite::Connection, kid: i64) -> Result<(i64, usize), String> {
    let (title, summary, keywords, domain): (String, String, String, String) = conn
        .query_row(
            "SELECT COALESCE(title,''), COALESCE(summary,''), COALESCE(keywords,''),
                    COALESCE(domains,'')
             FROM knowledge WHERE id=?1",
            params![kid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|e| format!("读卡片失败（id={kid}）: {e}"))?;

    // 动作卡：不参与，直接打标记。
    if is_action_title(&title) {
        return Ok((TREE_EXCLUDED, 0));
    }

    // 多关键词卡：不落树（master 的规则 —— 它只连它那几张词卡，不占树位置）。
    //
    // ★ 2026-11-11（试跑发现）：这里原来返回 Err，结果这两张卡**永远停在"待落位"**，
    //   每次启动都白跑一遍、设置页那一行数字也永远降不到 0。
    //   它不是失败，是"按规则不参与" ⇒ 和动作卡一样打 TREE_EXCLUDED。
    let kw_list: Vec<String> = serde_json::from_str::<Vec<String>>(&keywords).unwrap_or_default();
    if kw_list.len() >= 2 {
        return Ok((TREE_EXCLUDED, 0));
    }
    // 用来落位的词：优先用第一个关键词，没有就用标题。
    let term = kw_list
        .first()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| title.trim().to_string());
    if term.is_empty() {
        return Err("卡片既没关键词也没标题，无法落位".to_string());
    }

    // 卡片自带的 domains 是 JSON 数组（可能为空数组）。
    let dom_list: Vec<String> = serde_json::from_str::<Vec<String>>(&domain).unwrap_or_default();
    let card_domain = dom_list.first().cloned().unwrap_or_default();

    let code = decide_domain(&card_domain, &title, &summary)?;
    let tree = tree_text(conn, &code)?;
    let path = decide_path(&term, &tree)?;
    let (leaf, created) = upsert_path(conn, &code, &path)?;
    Ok((leaf, created))
}

/// 批量给"待落位"的卡找位置。**后台线程调用，串行，不阻塞界面。**
///
/// `limit` = 这轮最多处理几张（0 = 全部）。
pub fn place_pending(db: &Db, limit: usize) -> PlaceReport {
    let mut rep = PlaceReport::default();
    let ids: Vec<i64> = {
        let conn = db.conn.lock();
        // SQLite 里 `LIMIT -1` 等于"不设上限"，所以两条分支共用一句 SQL。
        let mut stmt = match conn.prepare(
            "SELECT id FROM knowledge WHERE COALESCE(tree_node_id,0)=?1 ORDER BY id LIMIT ?2",
        ) {
            Ok(s) => s,
            Err(_) => return rep,
        };
        let cap = if limit == 0 { -1i64 } else { limit as i64 };
        let collected: Vec<i64> = match stmt.query_map(params![TREE_PENDING, cap], |r| r.get::<_, i64>(0))
        {
            Ok(it) => it.filter_map(|x| x.ok()).collect(),
            Err(_) => return rep,
        };
        collected
    };
    let total = ids.len();
    if total == 0 {
        return rep;
    }
    // 开跑前先把上一轮留下的重名合并掉（修好 upsert_path 之前那一次落位留下的）。
    {
        let conn = db.conn.lock();
        merge_duplicate_ai(&conn);
        prune_orphan_ai(&conn);
    }
    crate::log(&format!("[TREE] 开始落位 待落位={total} 上限={}", if limit == 0 { "全部".to_string() } else { limit.to_string() }));

    for (i, kid) in ids.iter().enumerate() {
        // 每张卡单独拿一次锁：落位要发网络请求（1.5 秒级），绝不能攥着锁等模型。
        let outcome = {
            let guard = db.conn.lock();
            place_one(&guard, *kid)
        };
        match outcome {
            Ok((tid, created)) => {
                {
                    let guard = db.conn.lock();
                    let _ = guard.execute(
                        "UPDATE knowledge SET tree_node_id=?1 WHERE id=?2",
                        params![tid, kid],
                    );
                }
                rep.created_nodes += created;
                if tid == TREE_EXCLUDED {
                    rep.excluded += 1;
                } else {
                    rep.placed += 1;
                }
            }
            Err(e) => {
                // 多关键词卡不是错误，是"按规则不落"，别刷日志。
                if e != "多关键词卡不落树" {
                    crate::log(&format!("[TREE] 落位失败 kid={kid}: {e}"));
                    rep.failed += 1;
                }
            }
        }
        if (i + 1) % 10 == 0 {
            crate::log(&format!(
                "[TREE] 落位进度 {}/{} 已落={} 排除={} 失败={}",
                i + 1,
                total,
                rep.placed,
                rep.excluded,
                rep.failed
            ));
        }
    }
    crate::log(&format!(
        "[TREE] 落位完成 已落={} 排除={} 失败={} 新建名词={}",
        rep.placed, rep.excluded, rep.failed, rep.created_nodes
    ));
    rep
}

/// 状态查询：树有多少节点/学科，卡片落位情况。
pub fn status(db: &Db) -> (i64, i64, i64, i64) {
    let conn = db.conn.lock();
    let nodes = conn
        .query_row("SELECT COUNT(*) FROM domain_tree", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0);
    let domains = conn
        .query_row("SELECT COUNT(*) FROM domain_tree WHERE depth=1", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0);
    let placed = conn
        .query_row(
            "SELECT COUNT(*) FROM knowledge WHERE COALESCE(tree_node_id,0) > 0",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0);
    let pending = conn
        .query_row(
            "SELECT COUNT(*) FROM knowledge WHERE COALESCE(tree_node_id,0) = 0",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0);
    (nodes, domains, placed, pending)
}

// ─────────────────────────────────────────────────────────────
// 命令面（设置页 ↔ 前端）
// ─────────────────────────────────────────────────────────────

/// 学科树状态（设置页那一行字用）。
#[tauri::command]
pub fn domain_tree_status() -> Result<serde_json::Value, String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    let (nodes, domains, placed, pending) = status(db);
    let version = {
        let conn = db.conn.lock();
        stored_version(&conn)
    };
    Ok(serde_json::json!({
        "nodes": nodes,
        "domains": domains,
        "placed": placed,
        "pending": pending,
        "version": version,
    }))
}

/// 强制把所有卡片重新落位一遍（设置页按钮用）。
///
/// **只重置卡的落位标记，不删卡、不动树**；真正干活丢后台线程，前端轮询状态。
#[tauri::command]
pub fn domain_tree_rebuild() -> Result<usize, String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    let n: i64 = {
        let conn = db.conn.lock();
        // 先把上次遗留的空壳名词清掉：重算一遍时它们本就该消失，
        // 留着会让模型看到重复名词（实测「化学键」一度在物理科学下有三份）。
        // 顺序要紧：先合并同名（把卡挪到该留的那个上），再清空壳。
        merge_duplicate_ai(&conn);
        prune_orphan_ai(&conn);
        conn.execute(
            "UPDATE knowledge SET tree_node_id = ?1 WHERE tree_node_id > 0",
            params![TREE_PENDING],
        )
        .map_err(|e| format!("重置落位标记失败: {e}"))?;
        conn.query_row(
            "SELECT COUNT(*) FROM knowledge WHERE COALESCE(tree_node_id,0)=?1",
            params![TREE_PENDING],
            |r| r.get(0),
        )
        .unwrap_or(0)
    };
    crate::log(&format!("[TREE] 手动重建：已重置 {n} 张卡为待落位，后台开始重新落位"));
    let db_ref: &'static crate::db::Db = db;
    std::thread::spawn(move || {
        place_pending(db_ref, 0);
    });
    Ok(n as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    /// 造一份最小的树文件（2 个学科，共 5 个节点）。
    ///
    /// ── 为什么文件名里要带一个全局自增序号 ────────────────────────────────
    /// 原来只用 `kmp_tree_{tag}.json` 命名，而本模块有 5 个测试都用 tag `p`，
    /// 且每个测试结束都 `remove_file`。`cargo test` 默认**多线程并行**跑，
    /// 于是 A 测试删文件与 B 测试读文件撞在一起，B 读到空文件：
    ///
    ///     called `Result::unwrap()` on an `Err` value:
    ///     "学科树 JSON 解析失败: EOF while parsing a value at line 1 column 0"
    ///
    /// 这条在本地是**偶发**的（跟调度顺序有关，本机跑常绿），但在 CI 上稳定复现，
    /// 所以长期没人把它和"文件重名"联系起来。序号保证每次调用都是独立文件，
    /// 并行也就互不干扰；`remove_file` 各删各的，删不干净也不影响别人。
    fn write_tree(tag: &str, nodes: usize) -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut kids = String::new();
        for i in 1..=nodes {
            if i > 1 {
                kids.push(',');
            }
            kids.push_str(&format!(r#"{{"name":"{tag}名词{i}","children":[{{"name":"{tag}子{i}","children":[]}}]}}"#));
        }
        let body = format!(
            r#"{{"001":{{"name":"基础课程","tree":{{"name":"基础课程","children":[{kids}]}}}},
                 "061":{{"name":"信息与通信技术","tree":{{"name":"信息与通信技术","children":[{{"name":"软件工程","children":[{{"name":"编程语言","children":[]}}]}}]}}}}}}"#
        );
        let p = std::env::temp_dir().join(format!("kmp_tree_{tag}_{seq}.json"));
        std::fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn load_bundled_fills_table_and_is_idempotent() {
        let db = open_in_memory().unwrap();
        let p = write_tree("a", 2);
        let r1 = load_bundled(&db, &p).unwrap();
        assert_eq!(r1.domains, 2, "两个学科根");
        // 001 根 + 2*(名词+子) = 5；061 根 + 软件工程 + 编程语言 = 3 ⇒ 共 8
        assert_eq!(r1.nodes, 8);
        assert_eq!(r1.inserted, 8);
        assert!(!r1.reseeded);
        assert_eq!(count_nodes(&db), 8);
        assert_eq!(count_domains(&db), 2);

        // 第二遍：内容没变 ⇒ 一行都不写，库不变
        let r2 = load_bundled(&db, &p).unwrap();
        assert_eq!(r2.inserted, 0);
        assert_eq!(r2.nodes, 8);
        assert!(!r2.reseeded);
        assert_eq!(count_nodes(&db), 8);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn load_bundled_reseeds_when_content_changes_and_resets_cards() {
        let db = open_in_memory().unwrap();
        // 先放一张卡并假装它已落位
        {
            let conn = db.conn.lock();
            // ⚠ path 表的两列都是 NOT NULL UNIQUE（path_no / path_key），都得给值。
            conn.execute(
                "INSERT INTO path(id, path_no, path_key, kind, label)
                 VALUES (1, '0001', 'capture:lasso', 'capture', '圈选')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO knowledge(id, code, path_id, depth, level_seq, title, summary, body_md,
                    got, starred, created_at, updated_at, kind_tags, mastery, confidence, due,
                    review_interval, stability, difficulty, l1_hash, norm_hash, image_hash, tree_node_id)
                 VALUES (100, '00010000', 1, 0, 0, '原子结构', '', '', 0, 0, 1, 1, '', 'new', 0.5, 0, 0, 0.0, 0.0, '', '', '', 7)",
                [],
            )
            .unwrap();
        }
        let p1 = write_tree("b", 1);
        let r1 = load_bundled(&db, &p1).unwrap();
        assert!(r1.inserted > 0);

        // 换一份内容 ⇒ 重灌，且卡的落位标记被归 0，但卡片还在
        let p2 = write_tree("c", 3);
        let r2 = load_bundled(&db, &p2).unwrap();
        assert!(r2.reseeded, "版本变了必须重灌");
        let conn = db.conn.lock();
        let tid: i64 = conn
            .query_row("SELECT tree_node_id FROM knowledge WHERE id=100", [], |r| r.get(0))
            .unwrap();
        assert_eq!(tid, TREE_PENDING, "重灌后卡回到待落位");
        let still: i64 = conn
            .query_row("SELECT COUNT(*) FROM knowledge", [], |r| r.get(0))
            .unwrap();
        assert_eq!(still, 1, "重灌绝不能删卡");
        drop(conn);
        let _ = std::fs::remove_file(&p1);
        let _ = std::fs::remove_file(&p2);
    }

    #[test]
    fn load_bundled_rejects_empty_tree_without_wiping_db() {
        let db = open_in_memory().unwrap();
        let p = write_tree("d", 1);
        load_bundled(&db, &p).unwrap();
        let before = count_nodes(&db);
        // 一份"只有非法代号"的树
        let bad = std::env::temp_dir().join("kmp_tree_bad.json");
        std::fs::write(&bad, r#"{"999":{"name":"瞎编","tree":{"name":"瞎编","children":[]}}}"#).unwrap();
        assert!(load_bundled(&db, &bad).is_err(), "没有合法学科必须报错");
        assert_eq!(count_nodes(&db), before, "报错时绝不能把已有的树清掉");
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&bad);
    }

    /// 拿**真·随包树**跑一遍：确认 4661 个节点全部进库、没有一条路径撞唯一键。
    ///
    /// 这条测试的价值在于它验证的是"出货文件"本身，而不是我造的小样本 ——
    /// 树文件将来被换掉（加词/改结构）时，这里会第一时间报出来。
    #[test]
    fn real_bundled_tree_loads_cleanly() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/domain-tree.json");
        if !p.is_file() {
            // cargo test 在没带 resources 的机器上跑时不算失败。
            return;
        }
        let db = open_in_memory().unwrap();
        let rep = load_bundled(&db, &p).unwrap();
        assert_eq!(rep.domains, 29, "必须正好 29 个学科");
        assert!(rep.nodes > 4000, "随包树应有四千多节点，实际 {}", rep.nodes);
        assert_eq!(rep.skipped, 0, "首灌不该有被唯一键挡掉的重复路径");
        assert_eq!(count_nodes(&db) as usize, rep.nodes);
 // 同一个名词不许同时出现在两个学科（第 3 条）
        let dup: i64 = {
            let conn = db.conn.lock();
            conn.query_row(
                "SELECT COUNT(*) FROM (
                    SELECT name FROM domain_tree WHERE depth > 1
                    GROUP BY name HAVING COUNT(DISTINCT domain) > 1)",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(dup, 0, "跨学科重名必须为 0，实际 {dup} 个");
    }

    /// 动作卡判据：实测过会出丑的那两句必须被挡住，正常知识名词一个都不许误杀。
    #[test]
    fn action_titles_are_detected_without_killing_real_terms() {
        for t in [
            "帮我生成一个生活类比",
            "出 3 道练习题",
            "举一个例子",
            "再举几个例子",
            "用大白话讲讲",
        ] {
            assert!(is_action_title(t), "应当判为动作卡：{t}");
        }
        for t in [
            "原子结构",
            "滑移系统",
            "金属间化合物的分类与特征",
            "梯度下降和牛顿法差在哪",
            "MiniMax 订阅套餐",
            "DeepSeek",
        ] {
            assert!(!is_action_title(t), "不应当误判为动作卡：{t}");
        }
    }

    /// 路径落库：先建两层，再走一遍必须全部复用（created 为 0）。
    #[test]
    fn upsert_path_reuses_existing_layers_and_only_creates_missing_ones() {
        let db = open_in_memory().unwrap();
        let p = write_tree("p", 1);
        load_bundled(&db, &p).unwrap();
        let conn = db.conn.lock();

        // 完全沿用树里已有的一层：不能新建任何东西。
        let (leaf1, created1) =
            upsert_path(&conn, "061", &["软件工程".to_string(), "编程语言".to_string()]).unwrap();
        assert_eq!(created1, 0, "两层树里都有，不该新建");
        let depth1: i64 = conn
            .query_row("SELECT depth FROM domain_tree WHERE id=?1", params![leaf1], |r| r.get(0))
            .unwrap();
        assert_eq!(depth1, 3, "软件工程(2) → 编程语言(3)");

        // 加一个新词：只该新建 1 个，且挂在刚才那个节点下。
        let (leaf2, created2) =
            upsert_path(&conn, "061", &["软件工程".to_string(), "编程语言".to_string(), "Rust".to_string()])
                .unwrap();
        assert_eq!(created2, 1, "只该新建 Rust 一个");
        let (name2, depth2): (String, i64) = conn
            .query_row("SELECT name, depth FROM domain_tree WHERE id=?1", params![leaf2], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(name2, "Rust");
        assert_eq!(depth2, 4);

        // 第二次走同一条路：一个都不新建（幂等）。
        let (_, created3) =
            upsert_path(&conn, "061", &["软件工程".to_string(), "编程语言".to_string(), "Rust".to_string()])
                .unwrap();
        assert_eq!(created3, 0, "第二次必须完全复用");
        let _ = std::fs::remove_file(&p);
    }

    /// 同一学科里已经有同名名词时**必须复用**，不能长出第二份。
    ///
    /// 来自实测：首次试跑后「化学键」在物理科学下有三份（随包的 1 份 + 新建的 2 份），
    /// 模型下次读树文本会看到三个「化学键」而更迷惑。
    #[test]
    fn upsert_path_reuses_same_name_under_another_parent() {
        let db = open_in_memory().unwrap();
        let p = write_tree("p", 1);
        load_bundled(&db, &p).unwrap();
        let conn = db.conn.lock();

        // write_tree 里 061 有「软件工程 → 编程语言」。现在故意要把它挂到「计算机网络」下：
        // 「计算机网络」树里没有 ⇒ 新建 1 个；「编程语言」已存在 ⇒ 必须复用那一个。
        let (leaf, created) =
            upsert_path(&conn, "061", &["计算机网络".to_string(), "编程语言".to_string()]).unwrap();
        assert_eq!(created, 1, "只该新建「计算机网络」一个");
        let path: String = conn
            .query_row("SELECT path FROM domain_tree WHERE id=?1", params![leaf], |r| r.get(0))
            .unwrap();
        assert!(
            path.contains("软件工程/编程语言"),
            "必须指回随包那份，实际是 {path}"
        );
        let dup: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM domain_tree WHERE domain='061' AND name='编程语言'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dup, 1, "一个学科里同名名词只能有一个");
        drop(conn);
        let _ = std::fs::remove_file(&p);
    }

    /// 空壳清理：AI 建的、既没卡也没子节点的节点会被删；随包的、有卡的一个都不动。
    #[test]
    fn prune_removes_only_empty_ai_nodes() {
        let db = open_in_memory().unwrap();
        let p = write_tree("p", 1);
        load_bundled(&db, &p).unwrap();
        let conn = db.conn.lock();
        // 造一个 AI 空壳
        let (leaf, created) =
            upsert_path(&conn, "061", &["软件工程".to_string(), "编程语言".to_string(), "Go".to_string()])
                .unwrap();
        assert_eq!(created, 1);
        assert!(prune_orphan_ai(&conn) >= 1, "空壳 Go 应当被清掉");
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM domain_tree WHERE id=?1", params![leaf], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0, "空壳必须真的没了");
        // 随包的 8 个节点一个都不能少（它们虽然也没卡，但 source='bundle'）
        let bundle: i64 = conn
            .query_row("SELECT COUNT(*) FROM domain_tree WHERE source='bundle'", [], |r| r.get(0))
            .unwrap();
        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM domain_tree", [], |r| r.get(0))
            .unwrap();
        assert_eq!(bundle, total, "随包节点必须一个不少");
        drop(conn);
        let _ = std::fs::remove_file(&p);
    }

    /// 同名合并：AI 曾经建出的重复节点，卡要挪到该留的那一个上，重复节点删掉。
    ///
    /// 来自实测：修好 `upsert_path` 之前那次落位在库里留了 13 组重名，
    /// 而且这些重复节点**上面挂着卡**，`prune_orphan_ai` 不敢删。
    #[test]
    fn merge_moves_cards_to_keeper_and_deletes_duplicates() {
        let db = open_in_memory().unwrap();
        let p = write_tree("p", 1);
        load_bundled(&db, &p).unwrap();
        let conn = db.conn.lock();

        let keeper: i64 = conn
            .query_row(
                "SELECT id FROM domain_tree WHERE domain='061' AND name='编程语言'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        // 手动造一个同名重复节点（挂到 061 根下），并把一张卡挂在它上面
        conn.execute(
            "INSERT INTO domain_tree(domain, parent_id, name, depth, path, source)
             VALUES ('061', (SELECT id FROM domain_tree WHERE domain='061' AND depth=1), '编程语言', 2, '061/信息与通信技术/编程语言', 'ai')",
            [],
        )
        .unwrap();
        let dup: i64 = conn
            .query_row("SELECT MAX(id) FROM domain_tree WHERE name='编程语言'", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO path(id, path_no, path_key, kind, label)
             VALUES (1, '0001', 'capture:lasso', 'capture', '圈选')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO knowledge(id, code, path_id, depth, title, tree_node_id)
             VALUES (1, 'c1', 1, 0, '测试卡', ?1)",
            params![dup],
        )
        .unwrap();

        assert_eq!(merge_duplicate_ai(&conn), 1, "应当合并掉 1 个");
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM domain_tree WHERE name='编程语言'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 1, "同名只能剩一个");
        let moved: i64 = conn
            .query_row("SELECT tree_node_id FROM knowledge WHERE id=1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(moved, keeper, "卡必须挪到随包那个节点上");
        drop(conn);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn tree_node_id_helpers_never_collide_with_family_segment() {
        // 谱系段是 -(1_000_000 + 代号)；树段是 -(2_000_000 + 行号) ⇒ 两段不重叠。
        let fam_min = -(1_000_000 + 1);
        let fam_max = -(1_000_000 + 104);
        let t1 = -(TREE_ID_BASE + 1);
        assert!(t1 < fam_max && t1 < fam_min, "树节点 id 必须比任何谱系节点更小，避免撞号");
        // 两个哨兵都必须是"非正数里没有意义"的值：0 = 待落位、-1 = 不参与。
        assert_eq!(TREE_PENDING, 0);
        assert_eq!(TREE_EXCLUDED, -1);
        assert!(TREE_EXCLUDED < TREE_PENDING);
    }
}
