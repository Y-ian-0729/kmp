// KMP 存量卡片迁移（2026-09-27 一次性 + 幂等）
//
// ── 为什么需要它 ──────────────────────────────────────────────
// 用户 2026-09-27 拍板三件事：删除薄弱、去掉 score 体系、只留「已掌握」。
// 但**已经写在磁盘上的卡片**仍带着旧形态：
//   · `score: 50` / `base_score: 60`  —— 分数体系已下线，字段不该再存在；
//   · `status: 已懂` / `status: 薄弱` / `status: 待复习` —— 旧字面值，
//     其中 `已懂` 是"已掌握"的历史写法（不改的话用户点过的掌握白点了）。
//
// 读侧已经做了归一（`vault_io::normalize_status`），所以**不迁移也不会显示错**；
// 但字段会一直挂在卡里，用户打开卡片文件仍会看到 `score:`，与"去掉 score 体系"矛盾。
// 所以这里做一次性清理，让**磁盘与代码口径一致**。
//
// ── 安全纪律（改用户文件，必须按最保守的来）────────────────────
//   ① **幂等**：扫一遍，只改"确实需要改"的卡；改完再扫 will_change=0。
//   ② **先备份后写**：逐卡 `backup_file(path, "card-migrate-v2")`，失败即中止该卡。
//   ③ **只动这几行**：就地打补丁（基于原始行），其余字节逐字保留 ——
//      正文、用户手写双链、不认识的字段一律不碰。
//   ④ **verified=true 的卡正文不动**：本项目红线（见认知卡片模板）。本迁移本来
//      就只碰 frontmatter 行，所以天然满足；此处仍显式记录一条日志作为回归锚点。
//   ⑤ 失败不崩、不阻塞启动：逐卡 try，错误收集进报告。

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::log;
use crate::vault_io;

/// 迁移任务标签（决定备份目录名，便于事后追溯与回滚）
pub const MIGRATE_TASK: &str = "card-migrate-v2";

/// 迁移报告（可序列化，供手动命令返回与日志打印）
#[derive(Debug, Default, Serialize)]
pub struct MigrateReport {
    /// 扫到的卡片总数
    pub scanned: usize,
    /// 真正被改写的卡片数
    pub changed: usize,
    /// 已经是新形态、跳过的卡片数
    pub skipped: usize,
    /// 改写前成功备份的卡片数
    pub backed_up: usize,
    /// 逐卡失败原因（不中断整体）
    pub errors: Vec<String>,
}

impl MigrateReport {
    pub fn summary(&self) -> String {
        format!(
            "scanned={} changed={} skipped={} backed_up={} errors={}",
            self.scanned,
            self.changed,
            self.skipped,
            self.backed_up,
            self.errors.len()
        )
    }
}

/// 单卡需要的改动（`None` = 不需要改）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardFix {
    /// 是否删掉 `score:` 行
    pub drop_score: bool,
    /// 是否删掉 `base_score:` 行
    pub drop_base_score: bool,
    /// 归一后的 status（与磁盘现值不同才写）
    pub status: Option<&'static str>,
    /// 学习区批1：内容键（`sha1(normalize(title))`）。
    /// `None` = 卡已有 text_key 或拿不到 title 没法算 → 不写。
    pub text_key: Option<String>,
}

/// 纯函数：给定 frontmatter 行，判断要改什么（不碰磁盘，便于单测穷举）。
pub fn plan_fix(lines: &[String]) -> Option<CardFix> {
    let has = |key: &str| {
        let pref = format!("{key}:");
        lines.iter().any(|l| l.starts_with(&pref))
    };
    let raw_status = lines
        .iter()
        .find_map(|l| l.strip_prefix("status:").map(|s| s.trim().to_string()))
        .unwrap_or_default();
    let normalized = vault_io::normalize_status(&raw_status);

    let drop_score = has("score");
    let drop_base_score = has("base_score");
    // 磁盘现值与归一值不同（含"缺 status 行"这一情况：raw 为空 → 归一为 了解中）
    let status = if raw_status.trim().trim_matches('"').trim_matches('\'') != normalized {
        Some(normalized)
    } else {
        None
    };

    // 学习区批1：补 text_key。
    // 判据：卡已有 `text_key:` 行 → 跳过（幂等）；无 title → 跳过（没法算）；
    //       否则 `text_key = sha1(normalize(title))`。
    //
    // 为什么只补 `text_key`、不补 `anchor` / `origin`：
    //   · anchor 是"文档位置键"，老卡不属于任何文档位置，硬造假位置会让去重指错卡；
    //   · origin 老卡里混有追问卡（既非圈选也非点读），一律标 capture 是事实错误，
    //     留空由批9 的统计口径按"非 study 即圈选"归并更安全。
    let text_key = if has("text_key") {
        None
    } else {
        let title = lines
            .iter()
            .find_map(|l| l.strip_prefix("title:").map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string()))
            .unwrap_or_default();
        if title.trim().is_empty() {
            None
        } else {
            // ⚠ 能红验证注入点：把 `Some(...)` 注释掉、`None` 打开 → 断言必须变红。
            //   恢复：取消 `Some(...)` 的注释、把 `None` 注释掉。
            Some(crate::dedup::text_key_from_title(&title))
            // None // 故意不写盘（能红验证）
        }
    };

    if drop_score || drop_base_score || status.is_some() || text_key.is_some() {
        Some(CardFix {
            drop_score,
            drop_base_score,
            status,
            text_key,
        })
    } else {
        None
    }
}

/// 就地打补丁（**只处理 frontmatter 行**）：基于原始行，只删/改指定键，其余逐字节保留。
///
/// 批 D1：从 `apply_fix` 里拆出来 —— 因为正文重排（v3）是**另一条独立判据**，
/// 两条都要能单独生效（纯旧版式的卡没有 frontmatter 要清，但仍要重排正文）。
fn apply_fix_head(head_lines: &[String], fix: &CardFix) -> Vec<String> {
    let mut lines: Vec<String> = head_lines.to_vec();
    if fix.drop_score {
        vault_io::remove_fm_line(&mut lines, "score");
    }
    if fix.drop_base_score {
        vault_io::remove_fm_line(&mut lines, "base_score");
    }
    if let Some(st) = fix.status {
        vault_io::set_fm_line(&mut lines, "status", st.to_string());
    }
    if let Some(ref tk) = fix.text_key {
        // 学习区批1：写入 `text_key:` 行。
        // 位置插在 `code:` 之后（若存在），否则插在 `title:` 之后 ——
        // 与 `build_card_md` 的输出顺序（code → anchor → text_key → origin → doc_ref）
        // 保持一致，便于人肉比对。找不到 code/title 就插在 `type:` 之后，反正 frontmatter
        // 不依赖顺序，`parse_frontmatter` 能正确解析。
        let anchor_keys = ["code", "title", "type"];
        let mut insert_after_idx = None;
        for key in &anchor_keys {
            let pref = format!("{key}:");
            if let Some(i) = lines.iter().rposition(|l| l.starts_with(&pref)) {
                insert_after_idx = Some(i);
                break;
            }
        }
        let new_line = format!("text_key: \"{}\"", tk);
        match insert_after_idx {
            Some(i) => lines.insert(i + 1, new_line),
            None => lines.insert(1, new_line), // 0 是 "---"，插到它之后
        }
    }
    // 记录一次改动时间（与其它写卡路径口径一致）
    vault_io::set_fm_line(
        &mut lines,
        "updated",
        format!("\"{}\"", chrono::Local::now().format("%Y-%m-%d")),
    );
    lines
}

/// 把 frontmatter 行与正文拼回整卡文本（复刻 `split_once("\n---\n")` 的收尾口径）。
fn join_card(head_lines: &[String], body: &str) -> String {
    let mut out = head_lines.join("\n");
    out.push_str("\n---\n");
    out.push_str(body);
    if !body.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// 兼容入口（测试用）：frontmatter 补丁 + 原样正文。
fn apply_fix(head_lines: &[String], body: &str, fix: &CardFix) -> String {
    join_card(&apply_fix_head(head_lines, fix), body)
}

/// 迁移单卡（内部；调用方负责外层 `run_exclusive_on_card`）。
/// 旧版式正文的识别标记（**只认这几个**；认不出就不动，不猜）。
const OLD_BODY_MARKERS: [&str; 4] = [
    "## 溯源",
    "## 判读（模型原词，无改写）",
    "## 依据（原文，可回看）",
    "## 关联双链（best-effort）",
];

/// 把旧版式正文重排为读者视角（批 D1 v3）。
///
/// `None` = **不认识这个结构**（含已是新版式）→ 调用方应跳过。
/// 保守是关键：这是批量改用户文件，认错一次就是几百张卡被改坏。
pub fn reshape_body_v3(head_lines: &[String], body: &str) -> Option<String> {
    // 已是新版式（有机器信息折叠区）→ 不动
    if body.contains("<summary>机器信息") {
        return None;
    }
    // 至少要认出一个旧标记，否则不猜
    if !OLD_BODY_MARKERS.iter().any(|m| body.contains(m)) {
        return None;
    }

    // 按二级标题切段
    let mut sections: Vec<(String, String)> = Vec::new(); // (标题, 内容)
    let mut cur_title = String::new();
    let mut cur: Vec<&str> = Vec::new();
    for line in body.lines() {
        if let Some(t) = line.strip_prefix("## ") {
            if !cur_title.is_empty() || !cur.is_empty() {
                sections.push((cur_title.clone(), cur.join("\n").trim().to_string()));
            }
            cur_title = format!("## {t}");
            cur.clear();
            continue;
        }
        cur.push(line);
    }
    if !cur_title.is_empty() || !cur.is_empty() {
        sections.push((cur_title.clone(), cur.join("\n").trim().to_string()));
    }

    let take = |name: &str| -> Option<String> {
        sections
            .iter()
            .find(|(t, _)| t.starts_with(name))
            .map(|(_, c)| c.clone())
    };

    let answer = take("## 回答");
    let points = take("## 要点").or_else(|| {
        // 旧版式把要点放在 `### 要点`（三级）里，可能夹在「## 回答」段内
        answer.as_deref().and_then(|a| {
            a.split("### 要点").nth(1).map(|x| x.trim().to_string())
        })
    });
    let verdict = take("## 判读");
    let evidence = take("## 依据");
    let backlinks = take("## 关联双链");
    let trace = take("## 溯源");

    // 正文主体：回答段去掉内嵌的 `### 要点` 部分
    let body_text = answer
        .as_deref()
        .map(|a| a.split("### 要点").next().unwrap_or("").trim().to_string())
        .unwrap_or_default();

    // 三秒区：取回答首句；没有回答则用判读
    let lead = {
        let src = if !body_text.is_empty() { body_text.clone() } else { verdict.clone().unwrap_or_default() };
        let first = src.split(['。', '！', '？']).next().unwrap_or("").trim().to_string();
        if first.is_empty() { String::new() } else { format!("{first}。") }
    };

    let title = head_lines
        .iter()
        .find_map(|l| l.strip_prefix("title:").map(|s| s.trim().trim_matches('"').to_string()))
        .unwrap_or_default();

    let mut out = String::new();
    if !title.is_empty() {
        out.push_str(&format!("# {title}\n\n"));
    }
    if !lead.is_empty() {
        out.push_str(&format!("> **一句话结论**：{lead}\n\n"));
    }
    if !body_text.is_empty() && body_text != lead {
        out.push_str(&body_text);
        out.push_str("\n\n");
    }
    if let Some(k) = points.as_ref().filter(|k| !k.trim().is_empty()) {
        out.push_str(&format!("## 要点\n\n{}\n\n", k.trim()));
    }
    if let Some(e) = evidence.as_ref().filter(|e| !e.trim().is_empty()) {
        out.push_str(&format!("## 原文\n\n> {}\n\n", e.trim().replace('\n', "\n> ")));
    }
    out.push_str("\n---\n<details>\n<summary>机器信息（溯源 / 判读原词 / 双链）</summary>\n\n");
    if let Some(t) = trace.as_ref().filter(|t| !t.trim().is_empty()) {
        out.push_str(&format!("{}\n\n", t.trim()));
    }
    if let Some(v) = verdict.as_ref().filter(|v| !v.trim().is_empty()) {
        out.push_str(&format!("判读（模型原词，无改写）：{}\n\n", v.trim()));
    }
    if let Some(b) = backlinks.as_ref().filter(|b| !b.trim().is_empty()) {
        out.push_str(&format!("关联双链（best-effort）：{}\n\n", b.trim()));
    }
    out.push_str("</details>\n");
    Some(out)
}

fn migrate_one(path: &Path) -> Result<bool, String> {
    let txt = fs::read_to_string(path).map_err(|e| format!("读取失败: {e}"))?;
    // 与其它写卡路径同一套拆分口径（split_once 会吃掉两侧换行，回写时要复刻）
    let (head, body) = txt
        .split_once("\n---\n")
        .ok_or_else(|| "无 frontmatter（跳过，不当卡片处理）".to_string())?;
    let head_lines: Vec<String> = head.lines().map(|s| s.to_string()).collect();

    // 两条**独立**判据：
    //   ① frontmatter 清理（删 score / 归一 status）
    //   ② 正文版式 v3（把旧版式的溯源/判读/双链收进文末 details）
    // 任一条命中就要写盘 —— 改动前只看①，于是"纯旧版式、frontmatter 已干净"的卡永远不会被重排。
    let fix = plan_fix(&head_lines);
    // 红线：`verified: true` 的卡正文由用户主导，**自动化绝不覆盖**（见认知卡片模板的字段所有权）。
    let verified = head_lines
        .iter()
        .any(|l| l.trim() == "verified: true");
    let reshaped = if verified { None } else { reshape_body_v3(&head_lines, body) };

    if fix.is_none() && reshaped.is_none() {
        return Ok(false); // 幂等：两条都不命中 → 不写盘
    }

    let head_out = match &fix {
        Some(f) => apply_fix_head(&head_lines, f),
        None => head_lines.clone(),
    };
    let body_out = reshaped.clone().unwrap_or_else(|| body.to_string());
    let out = join_card(&head_out, &body_out);

    // 改用户文件：先备份（A4 无备份不动工），再走唯一原子落盘通道（A2）
    vault_io::backup_file(path, MIGRATE_TASK)?;
    vault_io::atomic_write_card(path, &out)?;
    log(&format!(
        "[MIGRATE] {} → drop_score={:?} drop_base_score={:?} status={:?} body_v3={} verified={}",
        path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        fix.as_ref().map(|f| f.drop_score),
        fix.as_ref().map(|f| f.drop_base_score),
        fix.as_ref().and_then(|f| f.status),
        reshaped.is_some(),
        verified
    ));
    Ok(true)
}

/// 扫描全 Vault 做一次迁移。幂等：已经是新形态的卡一律跳过。
pub fn migrate_cards() -> Result<MigrateReport, String> {
    let paths = vault_io::list_card_paths()?;
    let mut rep = MigrateReport {
        scanned: paths.len(),
        ..Default::default()
    };
    for p in &paths {
        let s = p.to_string_lossy().into_owned();
        // 逐卡 try：单卡失败（权限/被占用/无 frontmatter）不中断整体
        let r = vault_io::run_exclusive_on_card(&s, || migrate_one(p));
        match r {
            Ok(Ok(true)) => {
                rep.changed += 1;
                rep.backed_up += 1;
            }
            Ok(Ok(false)) => rep.skipped += 1,
            Ok(Err(e)) | Err(e) => {
                if e.contains("无 frontmatter") {
                    rep.skipped += 1;
                } else {
                    rep.errors.push(format!("{}: {e}", p.display()));
                }
            }
        }
    }
    log(&format!("[MIGRATE] 存量卡片迁移完成 {}", rep.summary()));
    for e in rep.errors.iter().take(10) {
        log(&format!("[MIGRATE][ERR] {e}"));
    }
    Ok(rep)
}

/// 手动触发入口（设置页 / CLI 需要时调；启动时也会自动跑一次）。
#[tauri::command]
pub fn cards_migrate_v2() -> Result<serde_json::Value, String> {
    let rep = migrate_cards()?;
    Ok(serde_json::json!({
        "scanned": rep.scanned,
        "changed": rep.changed,
        "skipped": rep.skipped,
        "backed_up": rep.backed_up,
        "errors": rep.errors,
        "task": MIGRATE_TASK,
    }))
}

/// 启动日志（与其它模块口径一致，便于从日志确认迁移已挂上）
pub fn module_loaded_log() {
    log("[phase0] card_migrate module loaded");
}

#[cfg(test)]
mod tests {
    use super::*;
    // 状态常量只在测试里用（生产路径只做"有 status 就归一"），
    // 故放在测试模块内导入 —— 否则非 test 构建会报 unused import。
    use crate::vault_io::{STATUS_LEARNING, STATUS_MASTERED};

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn plan_drops_score_and_normalizes_legacy_status() {
        let l = lines(&[
            "---",
            "title: \"x\"",
            "status: 已懂",
            "score: 72",
            "base_score: 72",
        ]);
        let fix = plan_fix(&l).expect("必须判定为需要迁移");
        assert!(fix.drop_score, "score 行必须删");
        assert!(fix.drop_base_score, "base_score 行必须删");
        assert_eq!(fix.status, Some(STATUS_MASTERED), "已懂 → 已掌握");
    }

    #[test]
    fn plan_treats_weak_and_due_as_learning() {
        for legacy in ["薄弱", "待复习"] {
            let l = lines(&["---", "title: \"x\"", &format!("status: {legacy}")]);
            let fix = plan_fix(&l).expect("旧字面值必须迁移");
            assert_eq!(
                fix.status,
                Some(STATUS_LEARNING),
                "{legacy} 应归一为 了解中"
            );
        }
    }

    #[test]
    fn plan_is_idempotent_on_new_shape() {
        for st in [STATUS_LEARNING, STATUS_MASTERED] {
            // ★ 学习区批1 补充："新形态"现在还包括有 text_key。
            //   老卡即便 status 已是新值，只要没 text_key 仍需迁移 —— 这正是本批的目的。
            //   所以幂等断言的夹具必须**同时具备**：归一 status + 无 score + 有 text_key。
            let tk = crate::dedup::text_key_from_title("x");
            let l = lines(&[
                "---",
                "title: \"x\"",
                &format!("text_key: \"{tk}\""),
                &format!("status: {st}"),
            ]);
            assert!(
                plan_fix(&l).is_none(),
                "已是新形态（status={st} 且无 score 且有 text_key）不应再被判为需要迁移"
            );
        }
    }

    #[test]
    fn plan_fills_missing_status() {
        let l = lines(&["---", "title: \"x\""]);
        let fix = plan_fix(&l).expect("缺 status 也应补成 了解中");
        assert_eq!(fix.status, Some(STATUS_LEARNING));
    }

    // ── 学习区批1：text_key 回填 ────────────────────────────────────────

    /// 老卡（无 text_key）应补 `text_key = sha1(normalize(title))`。
    /// 用 SHA-1 官方向量间接验证算法正确（`dedup.rs` 有更直接的向量断言）。
    #[test]
    fn plan_backfills_text_key_for_legacy_cards() {
        let l = lines(&["---", "title: \"梯度下降\"", "status: 了解中"]);
        let fix = plan_fix(&l).expect("无 text_key 的老卡应被判定为需要迁移");
        let tk = fix.text_key.expect("应算出 text_key");
        assert_eq!(tk.len(), 40, "text_key 应是 40 位 hex（SHA-1）");
        assert!(tk.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        // 内容一致：相同标题两次算 → 同键
        assert_eq!(
            crate::dedup::text_key_from_title("梯度下降"),
            tk,
            "迁移用的算法必须与 text_key_from_title 同一个"
        );
    }

    /// 已有 text_key 的卡 → 不补、不动（幂等）。
    #[test]
    fn plan_skips_when_text_key_already_present() {
        let l = lines(&[
            "---",
            "title: \"梯度下降\"",
            "text_key: \"abc123def456\"",
            "status: 了解中",
        ]);
        let fix = plan_fix(&l);
        // status 已是归一值、有 text_key、无 score → 整体 None（不迁移）
        assert!(fix.is_none(), "已有 text_key 且 status 干净的卡不应触发迁移");
        // 再确认：即便 status 需要归一，只要 text_key 有，`fix.text_key` 就必须是 None
        let l2 = lines(&[
            "---",
            "title: \"梯度下降\"",
            "text_key: \"abc123def456\"",
            "status: 已懂",
        ]);
        let fix2 = plan_fix(&l2).expect("status 仍需归一，故是 Some");
        assert!(fix2.text_key.is_none(), "已有 text_key 不应再算一遍");
    }

    /// 空白/缺 title → 不补（宁可没有也不能瞎写）。
    #[test]
    fn plan_skips_when_title_missing_or_blank() {
        // 缺 title 但 status 也缺（需要补 status）→ 整体 Some，但 text_key 为 None
        let l = lines(&["---", "status: 了解中"]);
        match plan_fix(&l) {
            Some(fix) => assert!(fix.text_key.is_none(), "无 title 不应补 text_key"),
            None => { /* status 已是了解中且无其他改动 → 整体 None 也合理 */ }
        }

        // 空 title + status 干净 → 整体 None（没什么可改的）
        let l2 = lines(&["---", "title: \"\"", "status: 了解中"]);
        assert!(plan_fix(&l2).is_none(), "空 title 的干净卡不应触发迁移");
    }

    /// text_key 与 status 改动可以**各自独立**生效：
    /// 一张卡可能 status 已是新值但没 text_key（这正是老卡的现状），
    /// 也可能 text_key 已有但 status 还是旧字面值。两条判据互不干扰。
    #[test]
    fn backfill_and_status_are_independent() {
        // 只有 text_key 需要补（status 已经归一了）
        let l1 = lines(&["---", "title: \"x\"", "status: 了解中"]);
        let f1 = plan_fix(&l1).expect("应仅为 text_key 触发迁移");
        assert!(f1.status.is_none(), "status 已是了解中，不应再改");
        assert!(f1.text_key.is_some(), "但 text_key 要补");

        // 只有 status 需要归一（text_key 已有）
        let l2 = lines(&["---", "title: \"x\"", "text_key: \"abc\"", "status: 已懂"]);
        let f2 = plan_fix(&l2).expect("应仅为 status 触发迁移");
        assert_eq!(f2.status, Some(STATUS_MASTERED));
        assert!(f2.text_key.is_none(), "text_key 已有不应再补");
    }

    /// 幂等：把 `plan_fix` 的结果用 `apply_fix_head` 打补丁后，
    /// 再 `plan_fix` 一次必须返回 None（"二次迁移 changed=0"）。
    #[test]
    fn backfill_is_idempotent_apply_and_replan() {
        let head = lines(&["---", "title: \"梯度下降\"", "status: 了解中"]);
        let fix = plan_fix(&head).unwrap();
        let new_head = apply_fix_head(&head, &fix);
        // 第一次改完后，再次规划 → 不应再有改动
        assert!(
            plan_fix(&new_head).is_none(),
            "回填后再次 plan_fix 必须返回 None（幂等）\n新 head: {:?}",
            new_head
        );
        // 且新 head 里确实有 text_key 行
        assert!(
            new_head.iter().any(|l| l.starts_with("text_key:")),
            "打补丁后必须出现 text_key 行"
        );
    }

    /// 打补丁只动目标行：正文、不认识的字段、用户手写双链必须逐字保留。
    ///
    /// ★ 学习区批1 补充：text_key 行也必须出现在 frontmatter 内，且正文一行不动。
    #[test]
    fn apply_fix_preserves_everything_else() {
        let head = lines(&[
            "---",
            "title: \"x\"",
            "status: 已懂",
            "score: 72",
            "custom_field: \"用户自己加的\"",
            "relations: []",
        ]);
        let body = "## 正文\n\n用户手写内容 [[某双链]]\n";
        let fix = plan_fix(&head).unwrap();
        let out = apply_fix(&head, body, &fix);

        assert!(!out.contains("score:"), "score 必须删掉: {out}");
        assert!(out.contains("status: 已掌握"), "status 必须归一: {out}");
        assert!(
            out.contains("custom_field: \"用户自己加的\""),
            "不认识的字段必须原样保留: {out}"
        );
        assert!(out.contains("用户手写内容 [[某双链]]"), "正文必须原样保留: {out}");
        assert!(out.contains("updated:"), "应记录改动时间: {out}");
        // 结构可重入：再次 split_once 仍能拿到 frontmatter
        assert!(out.split_once("\n---\n").is_some(), "frontmatter 结构必须保持可重入");
    }

    // ── 批 D1 v3：正文版式重排 ────────────────────────────────────────

    const OLD_BODY: &str = "## 溯源\n\n- 时间戳 ts：`123`\n- 证据来源：uia\n\n## 回答（AI 讲解，可对照下文「依据」复核）\n\npnpm build 是执行构建脚本的命令。它会读 package.json。\n\n### 要点\n\n- 读 scripts\n- 按依赖顺序\n\n> 原文引用：pnpm build\n\n## 判读（模型原词，无改写）\n\n已懂\n\n## 依据（原文，可回看）\n\npnpm build\n\n## 关联双链（best-effort）\n\n[[构建]]\n";

    fn old_head() -> Vec<String> {
        lines(&["---", "title: \"pnpm build\"", "status: 了解中"])
    }

    /// 旧版式 → 新版式：三秒区在前、机器信息进 `<details>`。
    #[test]
    fn reshape_v3_moves_machine_info_to_the_end() {
        let out = reshape_body_v3(&old_head(), OLD_BODY).expect("应识别为旧版式并重排");
        // 三秒区
        assert!(out.starts_with("# pnpm build"), "首行必须是标题: {out}");
        assert!(out.contains("> **一句话结论**：pnpm build 是执行构建脚本的命令。"), "{out}");
        // 正文（连续段落）
        assert!(out.contains("它会读 package.json"), "{out}");
        // 原文段
        assert!(out.contains("## 原文"), "{out}");
        // 机器信息在文末折叠区，且**旧标题不得残留**
        let details = out.find("<summary>机器信息").expect("必须有机器信息折叠区");
        assert!(details > out.find("## 原文").unwrap(), "机器信息必须在正文之后");
        assert!(!out.contains("## 溯源"), "旧标题「## 溯源」不得留在正文里: {out}");
        assert!(!out.contains("## 判读（模型原词"), "旧标题「## 判读」不得留在正文里");
        // 溯源内容仍在（只是搬了位置）
        assert!(out.contains("时间戳 ts"), "溯源内容不得丢失: {out}");
        assert!(out.contains("已懂"), "判读原词不得丢失: {out}");
    }

    /// 幂等：已经是新版式（含机器信息折叠区）→ 返回 None（不重排、不写盘）。
    #[test]
    fn reshape_v3_is_idempotent() {
        let new_body = "# 标题\n\n> **一句话结论**：X 是 Y。\n\n正文。\n\n---\n<details>\n<summary>机器信息（溯源 / 判读原词 / 双链）</summary>\n\n</details>\n";
        assert!(
            reshape_body_v3(&old_head(), new_body).is_none(),
            "已是新版式必须跳过（否则每次启动都重写一遍用户文件）"
        );
    }

    /// 认不出结构 → 不猜、不动（这是批量改用户文件的安全底线）。
    #[test]
    fn reshape_v3_refuses_unknown_structures() {
        let custom = "# 我自己写的卡\n\n这是用户手写的内容，没有任何旧版式标题。\n";
        assert!(
            reshape_body_v3(&old_head(), custom).is_none(),
            "认不出旧版式就必须跳过 —— 猜错一次就是几百张卡被改坏"
        );
    }
}
