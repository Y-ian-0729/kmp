// KMP 圈选落库（原「搜索背景采集」，圈选改造 B4 后只剩骨架）
//
// 历史：这里曾负责由探针的 `search_context` 合成 10 字段「搜索背景」——
//   网址 / 网站 / 项目名 / 项目简介 / 位置 / 窗口名 / 进程 / 外扩 120px 周围文字 / 上下段，
//   再拼成【搜索背景】块注进判读 prompt。
// 2026-10-20 master 拍板整体删除：「不需要再获取网址、窗口名、项目名、上下文这些东西了」。
//
// 现在只留落库骨架（`CaptureMeta`），原因不是还有谁读这些值，而是：
//   · `context_block` 行必须存在 —— `PersistedCard.context_block_id` 与 obs 的 `persist`
//     打点都依赖它；停写会让 id 变成无效值，属于「悄悄改契约」；
//   · `degradation` 是探针档位归因的唯一痕迹（0:uia / 2:ocr / 3:minimal）；
//   · `auto_expanded` 决定面板上圈选条的角色（selection / selection_ctx）。
//
// ⚠ 表结构与历史行全部原样保留：不 DROP、不清洗、不迁移。
//   `context_block` 的其余列对新行一律留 NULL（`surrounding_text` 走 DEFAULT ''）。

use rusqlite::params;

use crate::db::Db;
use crate::probe::ContextPacket;

/// 圈选元信息（落库骨架；**不含任何背景内容**）。
#[derive(Debug, Clone, Default)]
pub struct CaptureMeta {
    /// 固定 `lasso`：背景采集下线后不再区分 web / file / app。
    pub source_type: String,
    /// 毫秒 epoch（全项目统一毫秒口径）。
    pub captured_at: i64,
    /// 圈选是否自动扩展（面板据此区分 selection / selection_ctx）。
    pub auto_expanded: bool,
    /// 探针降级档位（0:uia / 2:ocr / 3:minimal，取证用）。
    pub degradation: String,
}

impl CaptureMeta {
    /// 由探针包 + 圈选标记合成（不读任何背景字段）。
    pub fn from_probe(p: &ContextPacket, auto_expanded: bool) -> Self {
        Self {
            source_type: LASSO_SOURCE_TYPE.to_string(),
            captured_at: p.ts.unwrap_or_else(|| chrono::Local::now().timestamp_millis()),
            auto_expanded,
            degradation: p.degradation.clone().unwrap_or_default(),
        }
    }
}

/// `context_block.source_type` 的固定值。
pub const LASSO_SOURCE_TYPE: &str = "lasso";

/// 新卡的编号分组键（`path.path_key`）。
///
/// 背景下线后没有「来自哪个网站/应用」可用了 ⇒ 统一挂到一个固定桶。
/// 先例：`rebuild.rs` 用 `vault:rebuild`。
///
/// ⚠ 代价如实记账：新卡编号前缀**不再体现来源**。旧卡的 `web:…` / `desktop:…` 行
///   与其 `path_no` 全部保持不动、不迁移 —— 这是「不采集背景」的直接代价，不是 bug。
pub const LASSO_PATH_KEY: &str = "capture:lasso";

// ── 落库（T02：元信息与圈选几何写库；knowledge_id 由知识行提供）──

/// 落库 context_block（1 知识 ↔ 1 上下文，INSERT OR REPLACE 幂等）。返回行 id。
///
/// 只写三列：背景列一律留 NULL。`surrounding_text` 是唯一 `NOT NULL` 的文本列，
/// 但它带 `DEFAULT ''` ⇒ **省列**即可，不要显式写 NULL（会撞约束）。
pub fn save_context_block(db: &Db, knowledge_id: i64, meta: &CaptureMeta) -> Result<i64, String> {
    {
        let conn = db.conn.lock();
        conn.execute(
            "INSERT OR REPLACE INTO context_block (knowledge_id, source_type, captured_at)
             VALUES (?1,?2,?3)",
            params![knowledge_id, meta.source_type.clone(), meta.captured_at],
        )
        .map_err(|e| format!("context_block 落库失败: {}", e))?;
        Ok(conn.last_insert_rowid())
    }
}

/// 落库 selection（lasso_points / bbox / scroll_offset / screenshot；knowledge_id 幂等替换）。返回行 id。
pub fn save_selection(
    db: &Db,
    knowledge_id: i64,
    points: &[(i32, i32)],
    bbox: (i32, i32, i32, i32),
    scroll_offset: (i64, i64),
    screenshot_path: Option<&str>,
    auto_expanded: bool,
) -> Result<i64, String> {
    let pts_json = serde_json::to_string(points).unwrap_or_else(|_| "[]".into());
    let bbox_txt = format!("({},{},{},{})", bbox.0, bbox.1, bbox.2, bbox.3);
    let flag = if auto_expanded { 1i64 } else { 0 };
    {
        let conn = db.conn.lock();
        conn.execute(
            // 第 24 轮 · 批4④：**只写路径**，不再写 `screenshot` BLOB
            // —— 同一张图存两份是这轮查出来的存储债（76.3 MB + 75.5 MB）。
            "INSERT OR REPLACE INTO selection
             (knowledge_id, lasso_points, bbox, scroll_offset, screenshot_path, auto_expanded)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![knowledge_id, pts_json, bbox_txt, scroll_offset.1, screenshot_path, flag],
        )
        .map_err(|e| format!("selection 落库失败: {}", e))?;
        Ok(conn.last_insert_rowid())
    }
}

// ── T02/T04 桥：编号分配 + 知识行 + selection + context_block 一次落库（生产接线）──

/// 落库结果（T02-OBS：三个真实 id 供 persist 打点取证）。
#[derive(Debug, Clone)]
pub struct PersistedCard {
    pub knowledge_id: i64,
    pub selection_id: i64,
    pub context_block_id: i64,
    pub code: String,
    /// 与 SQLite `knowledge.title` **同源**的标题（最终方案 A-1）：
    /// 写卡线程用它当 frontmatter 的 `title`，于是 DB 与 Vault 不再各算一套。
    pub title: String,
    /// 本次是否**新建**了 `knowledge` 行（最终方案批 B · P0-1a）。
    ///
    /// `false` = 内容指纹命中既有行 ⇒ **复用**那张卡：没有新行，调用方也**不得**投递写卡
    /// 命令（投了卡线程的 L1 会拦住、不会写出第二个 `.md`，但那条「已投递写卡」日志会谎报）。
    pub is_new: bool,
}

/// 落库一条知识行（指令七十六 T04 重写：复用 knowledge DAO，写满 title/summary/body_md + 毫秒时间）。
/// 返回 (kid, code, title)；parent 暂传 None（层级入口由 knowledge::insert_knowledge 提供，UI 接入放下一轮）。
///
/// **最终方案 A-1**：`title` 必须**透传出去** —— 它是 DB 与 Vault 的唯一标题来源
/// （`knowledge::derive_meta` 已经做对了，此前只是没被写卡路径消费）。
fn insert_knowledge_row(
    db: &Db,
    path_key: &str,
    verdict: &str,
    answer: &str,
    key_points: &[String],
    evidence: &str,
    card_title: Option<&str>,
) -> Result<(i64, String, String), String> {
    // 第 27 轮：把**圈选原文**也带进标题推导（「圈选了什么，标题就是什么」）——
    // 只在原文本来就干净时才会被采纳，脏的自动落到下一级。
    // 第 28 轮：`card_title` 是**第一级**（模型显式给的标题，Q1-B）—— 只有它才能
    // 从 UIA 那种「整块文本」里认出用户真正圈的那个词（如 `pnpm build`）。
    let meta = crate::knowledge::derive_meta_ex(answer, verdict, key_points, card_title, key_points, evidence);
    let kid = crate::knowledge::insert_knowledge(db, path_key, None, &meta)?;
    // 取回 code（persist 结果需要真实编号）
    let code = crate::knowledge::get_code(db, kid)?;
    log(&format!(
        "[T04] knowledge 落库 kid={kid} code={code} title={} summary_len={} body_chars={}",
        meta.title,
        meta.summary.chars().count(),
        meta.body_md.chars().count()
    ));
    Ok((kid, code, meta.title.clone()))
}

/// 取某条知识行的**圈选截图**，返回可直接塞进 `<img src>` 的 data URL（第 24 轮 · 批4②）。
///
/// 为什么返回 data URL 而不是走 asset 协议：
///   · asset 协议要往 capability 里加**文件系统作用域**，那是一处新的安全面；
///   · 本命令只在用户**主动查看自己刚圈的那段**时被调用，一张 100 KiB 的 PNG
///     转 base64 约 133 KiB，量级可接受。
/// ⇒ 先落地「零配置、零新权限面」的版本；将来若真的出现多图长会话，再换 asset 协议。
///
/// 取图顺序：**磁盘文件优先**（`selection.screenshot_path`），回落 **BLOB**
/// （`selection.screenshot`，既有 790 行都靠它）—— 兼容存量，不需要迁移。
///
/// ⚠ 找不到就返回 `None`（前端静默不显示），**不报错** —— 截图是附加信息，
///   不能因为它让会话面板报错。
#[tauri::command]
pub fn selection_screenshot(knowledge_id: i64) -> Option<String> {
    let db = crate::db::global()?;
    let (path, blob): (Option<String>, Option<Vec<u8>>) = {
        let conn = db.conn.lock();
        // `screenshot_path` 列可能不存在（旧库未迁移）⇒ 整条查询失败就退到只查 BLOB。
        // ⚠ 这条 fallback **必须真的存在**，不能只写在注释里：
        //   `screenshot_path` 是 V12 才加的列，而 V12 要等 app 重启才跑 ——
        //   在那之前这条查询会整条失败（`no such column`），若直接 `.ok()?`
        //   就会静默取不到图。（初版就是「注释说会退、代码没退」，已修。）
        match conn.query_row(
            "SELECT COALESCE(screenshot_path,''), screenshot FROM selection \
             WHERE knowledge_id=?1 ORDER BY id DESC LIMIT 1",
            [knowledge_id],
            |r| Ok((r.get::<_, String>(0).ok().filter(|s| !s.is_empty()), r.get(1).ok())),
        ) {
            Ok(v) => v,
            Err(_) => conn
                .query_row(
                    "SELECT screenshot FROM selection WHERE knowledge_id=?1 ORDER BY id DESC LIMIT 1",
                    [knowledge_id],
                    |r| Ok((None, r.get(0).ok())),
                )
                .unwrap_or((None, None)),
        }
    };
    let bytes = match path {
        Some(p) => std::fs::read(&p).ok().or(blob)?,
        None => blob?,
    };
    if bytes.is_empty() {
        return None;
    }
    crate::log(&format!(
        "[SHOT] 取回圈选截图 kid={knowledge_id} bytes={}",
        bytes.len()
    ));
    Some(format!(
        "data:image/png;base64,{}",
        kmp_judge::dpapi::b64_encode(&bytes)
    ))
}

/// T02 桥（非降级判读后调用）：
/// 分配编号 → 落 knowledge 行（title/summary/body_md 满字段）→ 落 context_block → 落 selection。
/// 任何一步失败 → Err；调用方记录日志并跳过（不中断搜索）。
/// T04：新增 answer/key_points 入参（正文落库素材，替代窗口标题/空正文）。
///
/// 圈选改造 B4：`bg` 换成 `meta`（不再有任何背景内容），函数名同步去掉 "background"。
pub fn persist_card_and_selection(
    db: &Db,
    meta: &CaptureMeta,
    verdict: &str,
    // 判读依据原文。**必须与 `CardCmd::evidence_text` 同一个串** ——
    // 它同时是落库前去重指纹（批 B · P0-1a）与写卡线程 L1/L2 指纹的输入。
    evidence: &str,
    answer: &str,
    key_points: &[String],
    ts: i64,
    points: &[(i32, i32)],
    bbox: (i32, i32, i32, i32),
    scroll: (i64, i64),
    image_path: Option<&str>,
    // 第 28 轮 · Q1-B 接线：模型给的**卡片标题**（`[KMP_SUGGEST]` 里的 `card_title`）。
    // `None` = 模型没给 / 回落块（另一套 JSON 协议）⇒ `derive_meta_ex` 的四级优先照常回落。
    card_title: Option<&str>,
) -> Result<PersistedCard, String> {
    let r = persist_inner(
        db, meta, verdict, evidence, answer, key_points, ts, points, bbox, scroll, image_path,
        card_title,
    );
    if let Some(sid) = crate::capture::current_session() {
        match &r {
            Ok(pc) => crate::obs::log_kv(
                &sid,
                "persist",
                &[
                    ("ok", "true"),
                    ("knowledge_id", &pc.knowledge_id.to_string()),
                    ("selection_id", &pc.selection_id.to_string()),
                    ("context_block_id", &pc.context_block_id.to_string()),
                ],
            ),
            Err(e) => crate::obs::log_kv(&sid, "persist", &[("ok", "false"), ("error", e)]),
        }
    }
    r
}

fn persist_inner(
    db: &Db,
    meta: &CaptureMeta,
    verdict: &str,
    evidence: &str,
    answer: &str,
    key_points: &[String],
    _ts: i64,
    points: &[(i32, i32)],
    bbox: (i32, i32, i32, i32),
    scroll: (i64, i64),
    image_path: Option<&str>,
    card_title: Option<&str>,
) -> Result<PersistedCard, String> {
    let path_key = LASSO_PATH_KEY;
    // ── 批 B · P0-1a：**内容指纹前移到落库之前** ───────────────────────────────
    // 改动前：去重只在写卡线程（L1/L2 命中即 return），而落库更早一步
    // ⇒ 同一段原文圈两次 = DB 两行 + Vault 一个文件（实测 793 vs 512，差 281）
    // ⇒ 「事实源 = 本 Vault」不成立（从 Vault 重建会丢那 281 条）。
    // 现在先在库里查一次指纹，命中则**复用既有卡**（不新建行、不写第二个 .md）。
    //
    // ⚠ 锁：`dedup::decide` / `dedup::mark` 各自取放锁，与 `insert_knowledge_row`
    //   （内部经 `code::alloc_code` → `with_tx` 再自取 `db.conn`）是**三次串行加锁**。
    //   绝不能包进同一个外层事务 —— `parking_lot::Mutex` 不可重入，会挂死且不报错。
    // 圈选改造 B6：文字证据为空（本地认字关闭 + 无选中文本）时改用**图片指纹**去重，
    // 否则同一块图重复圈会出多张卡（`decide` 对空证据按契约直接返回 New）。
    let image_hash: Option<String> = if evidence.trim().is_empty() {
        image_path.and_then(crate::dedup::image_key)
    } else {
        None
    };
    let decision = match &image_hash {
        Some(h) => {
            log(&format!("[DEDUP] evidence 为空 ⇒ 改按截图指纹去重 sha1={h}"));
            crate::dedup::decide_by_image(db, h)?
        }
        None => crate::dedup::decide(db, evidence, verdict)?,
    };
    match decision {
        crate::dedup::Decision::Reuse { kid, code, title } => {
            // 复用分支下的位次互换（口径 §Q2 的裁定，已核对 DDL）：
            //   · `context_block` 有 UNIQUE(knowledge_id) + `INSERT OR REPLACE`
            //     ⇒ 本次采集元信息**顶掉**上一次（同内容卡，差异无信息量，接受）；
            //   · `selection` 无 UNIQUE，虽写的是 `INSERT OR REPLACE` 但无可冲突键
            //     ⇒ 实际是**追加** ⇒ 圈选史一条不丢（UI 取 `ORDER BY id DESC LIMIT 1`）。
            let cb_id = save_context_block(db, kid, meta)?;
            let sel_id = save_selection(
                db,
                kid,
                points,
                bbox,
                scroll,
                image_path, // 第 24 轮 · 批4④：直接给路径，落库侧不再读图字节
                meta.auto_expanded,
            )?;
            log(&format!(
                "[T02] 内容去重复用既有卡 kid={kid} code={code} sel={sel_id} cb={cb_id}\
                 （不新建行、不写新卡；context_block 已被本次覆盖）"
            ));
            return Ok(PersistedCard {
                knowledge_id: kid,
                selection_id: sel_id,
                context_block_id: cb_id,
                code,
                title,
                is_new: false,
            });
        }
        crate::dedup::Decision::New => {}
    }

    // T04：编号 + 满字段元信息（title/summary/body_md）统一在 knowledge DAO 内完成
    let (kid, code, title) =
        insert_knowledge_row(db, path_key, verdict, answer, key_points, evidence, card_title)?;
    let cb_id = save_context_block(db, kid, meta)?;
    let sel_id = save_selection(db, kid, points, bbox, scroll, image_path, meta.auto_expanded)?;
    log(&format!(
        "[T02] 落库完成 kid={} sel={} cb={} code={} path_key={} scroll=({},{}) points={}",
        kid,
        sel_id,
        cb_id,
        code,
        path_key,
        scroll.0,
        scroll.1,
        points.len()
    ));
    // 批 B · P0-1a（下半场）：把本次指纹登记到新行上，下次同内容即可命中。
    // 失败**不阻断落库** —— 该行退化为「老行语义」（指纹为 NULL，下次不命中）
    // ⇒ 最多多写一张卡，不会写错卡（与 `card_writer` 的 L1/L2 兜底同一取向）。
    if let Err(e) = crate::dedup::mark(db, kid, evidence, verdict) {
        log(&format!("[T02] 去重键登记失败（仅告警，不阻断）kid={kid}: {e}"));
    }
    if let Some(h) = &image_hash {
        if let Err(e) = crate::dedup::mark_image(db, kid, h) {
            log(&format!("[T02] 图片指纹登记失败（仅告警，不阻断）kid={kid}: {e}"));
        }
    }

    // 2026-10-20：复习模块（含 FSRS 排期种子）已下线 —— 新卡不再写任何 due/调度字段。
    Ok(PersistedCard {
        knowledge_id: kid,
        selection_id: sel_id,
        context_block_id: cb_id,
        code,
        title,
        is_new: true,
    })
}

fn log(msg: &str) {
    crate::log(msg);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{ContextPacket, OcrInfo};

    /// B4：探针包只剩「文本 + 档位」，元信息不该再从窗口/URL 里推任何东西。
    #[test]
    fn capture_meta_has_no_background_at_all() {
        let p = ContextPacket {
            bbox: Some(crate::probe::BBox { x: 10, y: 20, w: 100, h: 50 }),
            focus: None,
            ocr: Some(OcrInfo {
                text: Some("pnpm build".into()),
                low_quality: Some(false),
                ..Default::default()
            }),
            ts: Some(1788773804037),
            probe_ms: Some(42),
            error: None,
            degradation: Some("2:ocr".into()),
        };
        let m = CaptureMeta::from_probe(&p, true);
        assert_eq!(m.source_type, "lasso", "来源类型固定 lasso（不再有 web/file/app）");
        assert_eq!(m.captured_at, 1788773804037, "captured_at 必须用探针毫秒时间戳");
        assert!(m.auto_expanded, "auto_expanded 必须透传（面板据此分角色）");
        assert_eq!(m.degradation, "2:ocr", "档位必须透传（归因唯一痕迹）");
        assert_eq!(LASSO_PATH_KEY, "capture:lasso", "编号分组键是固定桶");
    }

    /// 落库：context_block 只剩骨架三列，背景列必须为 NULL；selection 照旧可写回。
    #[test]
    fn save_rows_roundtrip() {
        let db = crate::db::open_in_memory().expect("内存库");
        let kid = {
            let conn = db.conn.lock();
            conn.execute("INSERT INTO path(path_no, path_key) VALUES ('0000', 'capture:lasso')", [])
                .expect("path 插入失败");
            let path_id = conn.last_insert_rowid();
            conn.execute(
                "INSERT INTO knowledge(code, path_id, parent_id, depth) VALUES ('00000000', ?1, NULL, 0)",
                rusqlite::params![path_id],
            )
            .expect("知识行插入失败");
            conn.last_insert_rowid()
        };
        let meta = CaptureMeta {
            source_type: LASSO_SOURCE_TYPE.into(),
            captured_at: 1788773804037,
            auto_expanded: true,
            degradation: "3:minimal".into(),
        };
        save_context_block(&db, kid, &meta).expect("context_block 写回");
        save_selection(
            &db,
            kid,
            &[(10, 10), (110, 10)],
            (10, 10, 101, 101),
            (0, 48),
            Some("C:/tmp/shot.png"), // 第 24 轮 · 批4④：入参已从「图字节」改为「图路径字符串」
            true,
        )
        .expect("selection 写回");
        let conn = db.conn.lock();
        let (st, url, win, sur): (String, Option<String>, Option<String>, String) = conn
            .query_row(
                "SELECT source_type, url, window_title, surrounding_text FROM context_block WHERE knowledge_id=?1",
                params![kid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(st, "lasso");
        assert!(url.is_none(), "网址列必须留空（背景采集已下线）");
        assert!(win.is_none(), "窗口列必须留空（背景采集已下线）");
        assert_eq!(sur, "", "surrounding_text 必须走 DEFAULT ''（省列写入）");
        let (points, scroll, flag): (String, i64, i64) = conn
            .query_row(
                "SELECT lasso_points, scroll_offset, auto_expanded FROM selection WHERE knowledge_id=?1",
                params![kid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert!(points.contains("110"));
        assert_eq!(scroll, 48);
        assert_eq!(flag, 1);
    }
}
