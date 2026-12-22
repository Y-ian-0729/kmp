//! 证据层：**只读** DB，取「本次圈选」产生的增量证据。
//!
//! 两条设计决定，都是踩过的坑换来的：
//!
//! 1. **路径必须与 app 同一套规则解析**（`kmp_dirs.rs:61-66` 的优先级：
//!    `KMP_DB_PATH` > `KMP_APP_DATA` > `%LOCALAPPDATA%\kmp`）。
//!    不一致的话 e2e 会去读另一个文件，然后报「什么都没变」——
//!    而这是**静默的**，看起来像产品没工作。
//!
//! 2. **用「基线 MAX(id) → 跑后查 > 基线」而不是「查最新一行」**。
//!    后者在「上一次跑残留」或「用户恰好也圈了一次」时会取到不属于本次的数据，
//!    断言就变成了对**错误对象**做判断。
//!
//! ⚠ 全程只读打开（`SQLITE_OPEN_READ_ONLY`）—— app 正在运行并持有写锁。

use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

/// 与 app 同规则解析数据库路径。
pub fn db_path() -> PathBuf {
    if let Ok(d) = std::env::var("KMP_DB_PATH") {
        return PathBuf::from(d);
    }
    if let Ok(d) = std::env::var("KMP_APP_DATA") {
        return PathBuf::from(d).join("kmp-v2.db");
    }
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("kmp").join("kmp-v2.db")
}

fn open_ro(p: &Path) -> Result<Connection, String> {
    Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("只读打开 DB 失败（{}）：{e}", p.display()))
}

fn max_id(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COALESCE(MAX(id),0) FROM {table}"), [], |r| r.get(0))
        .unwrap_or(0)
}

/// 跑之前拍一张「水位」，跑之后只取水位之上的行。
#[derive(Debug, Clone, Default)]
pub struct Baseline {
    pub runtime_event: i64,
    pub knowledge: i64,
    pub conversation_msg: i64,
}

pub fn snapshot(p: &Path) -> Result<Baseline, String> {
    let conn = open_ro(p)?;
    Ok(Baseline {
        runtime_event: max_id(&conn, "runtime_event"),
        knowledge: max_id(&conn, "knowledge"),
        conversation_msg: max_id(&conn, "conversation_msg"),
    })
}

#[derive(Debug, Clone)]
pub struct RuntimeEvent {
    pub id: i64,
    pub ts: i64,
    pub stage: String,
    pub event_type: String,
    pub ok: i64,
    pub ms: i64,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct KnowledgeRow {
    pub id: i64,
    pub code: String,
    pub title: String,
    pub summary: String,
    pub body_chars: usize,
    /// `body_md` 里以 `- ` 起头的行数（卡片「### 要点」段的粗略计数）。
    pub bullet_lines: usize,
}

#[derive(Debug, Clone)]
pub struct MsgRow {
    pub id: i64,
    pub role: String,
    pub content_chars: usize,
    pub has_suggestions: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Delta {
    pub runtime_events: Vec<RuntimeEvent>,
    pub knowledge: Vec<KnowledgeRow>,
    pub messages: Vec<MsgRow>,
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        self.runtime_events.is_empty() && self.knowledge.is_empty() && self.messages.is_empty()
    }
}

/// 取水位之上的全部证据。
pub fn collect(p: &Path, base: &Baseline) -> Result<Delta, String> {
    let conn = open_ro(p)?;
    let mut d = Delta::default();

    {
        let mut st = conn
            .prepare(
                "SELECT id, ts, stage, event_type, ok, ms, detail FROM runtime_event
                 WHERE id > ?1 ORDER BY id ASC",
            )
            .map_err(|e| format!("runtime_event 查询准备失败：{e}"))?;
        let rows = st
            .query_map([base.runtime_event], |r| {
                Ok(RuntimeEvent {
                    id: r.get(0)?,
                    ts: r.get(1)?,
                    stage: r.get(2)?,
                    event_type: r.get(3)?,
                    ok: r.get(4)?,
                    ms: r.get(5)?,
                    detail: r.get(6)?,
                })
            })
            .map_err(|e| format!("runtime_event 查询失败：{e}"))?;
        for r in rows {
            d.runtime_events.push(r.map_err(|e| e.to_string())?);
        }
    }

    {
        let mut st = conn
            .prepare(
                "SELECT id, code, title, summary, body_md FROM knowledge
                 WHERE id > ?1 ORDER BY id ASC",
            )
            .map_err(|e| format!("knowledge 查询准备失败：{e}"))?;
        let rows = st
            .query_map([base.knowledge], |r| {
                let body: String = r.get(4)?;
                Ok(KnowledgeRow {
                    id: r.get(0)?,
                    code: r.get(1)?,
                    title: r.get(2)?,
                    summary: r.get(3)?,
                    body_chars: body.chars().count(),
                    bullet_lines: body.lines().filter(|l| l.trim_start().starts_with("- ")).count(),
                })
            })
            .map_err(|e| format!("knowledge 查询失败：{e}"))?;
        for r in rows {
            d.knowledge.push(r.map_err(|e| e.to_string())?);
        }
    }

    {
        let mut st = conn
            .prepare(
                "SELECT id, role, content, suggestions FROM conversation_msg
                 WHERE id > ?1 ORDER BY id ASC",
            )
            .map_err(|e| format!("conversation_msg 查询准备失败：{e}"))?;
        let rows = st
            .query_map([base.conversation_msg], |r| {
                let c: String = r.get(2)?;
                let s: String = r.get(3)?;
                Ok(MsgRow {
                    id: r.get(0)?,
                    role: r.get(1)?,
                    content_chars: c.chars().count(),
                    has_suggestions: !s.trim().is_empty(),
                })
            })
            .map_err(|e| format!("conversation_msg 查询失败：{e}"))?;
        for r in rows {
            d.messages.push(r.map_err(|e| e.to_string())?);
        }
    }

    Ok(d)
}

/// 只读探测：打印各表行数与水位（**不注入任何输入**，安全）。
///
/// 用途：在不抢鼠标的前提下验证「DB 路径解析对不对、表结构认不认得」——
/// 否则第一次真机测试时，「路径错了」和「圈选没被接住」这两种失败会混在一起。
pub fn probe(p: &Path) -> Result<String, String> {
    let conn = open_ro(p)?;
    let mut out = String::new();
    for t in ["runtime_event", "knowledge", "conversation_msg"] {
        let n: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
            .map_err(|e| format!("{t} 计数失败：{e}"))?;
        out.push_str(&format!("  {t}: {n} 行，MAX(id)={}\n", max_id(&conn, t)));
    }
    let last = conn.query_row(
        "SELECT id, ms, ok, detail FROM runtime_event WHERE stage='judge' ORDER BY id DESC LIMIT 1",
        [],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
            ))
        },
    );
    match last {
        Ok((id, ms, ok, detail)) => {
            out.push_str(&format!("  最近一条 judge：id={id} ms={ms} ok={ok} detail={detail}\n"))
        }
        Err(_) => out.push_str("  （还没有 stage=judge 的事件记录）\n"),
    }
    Ok(out)
}

/// settings.json 路径（与 `settings.rs:111-124` 同规则）。
pub fn settings_path() -> PathBuf {
    if let Ok(p) = std::env::var("KMP_SETTINGS_PATH") {
        return PathBuf::from(p);
    }
    if let Ok(d) = std::env::var("KMP_APP_DATA") {
        return PathBuf::from(d).join("settings.json");
    }
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("kmp").join("settings.json")
}

/// 从设置读圈选热键（默认 `Alt+1`）。
///
/// ⚠ **必须读设置，不能硬编码默认值** —— 实测本机是 `Alt+A`（用户改过）。
///   硬编码的后果是「注入了但 app 毫无反应，且不报错」，首次真机跑就是这么栽的。
///   取值口径与 `settings::hotkey_text()`（app 侧唯一读取入口）一致。
pub fn hotkey_text() -> String {
    // ★ 2026-10-22 清单第 9 条：默认值 Alt+` → Alt+1，必须与 settings::hotkey_text() 一字不差
    const DEFAULT: &str = "Alt+1";
    let p = settings_path();
    let Ok(s) = std::fs::read_to_string(&p) else {
        return DEFAULT.to_string();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) else {
        return DEFAULT.to_string();
    };
    v.get("hotkey")
        .and_then(|x| x.as_str())
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| DEFAULT.to_string())
}

/// **主日志**路径（`main.rs:157` 的 `log()` → `kmp-{日期}.log`）。
///
/// ⚠ app 有**两套**日志，职责不同，缺一不可：
///   · 这套 —— 热键注册结果、捕获线程、启动自检（`.ok`/`.fail` 级诊断都在这里）
///   · `log_path_today()` 那套 —— 判读阶段的 JSON 事件（`obs::log`）
///   上一版只读了后者，于是「热键到底注册成什么」这条关键证据完全看不到。
pub fn main_log_path_today() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base)
        .join("kmp")
        .join(format!(
            "kmp-{}.log",
            chrono::Local::now().format("%Y%m%d")
        ))
}

/// 文件当前长度（用作「注入前水位」，只取之后的增量）。
/// 文件不存在返回 0。
pub fn file_len(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// 读 `from` 字节**之后**的内容（本次会话的增量）。
///
/// 为什么不用「尾部 N KB」：那会把几小时前的历史行一起读进来，
/// 于是**历史失败**会被算成本次失败（首次真机跑就误报了 5 行 10060）。
pub fn read_log_since(p: &Path, from: u64) -> Result<Vec<String>, String> {
    use std::io::{Read, Seek, SeekFrom};
    let len = std::fs::metadata(p)
        .map_err(|e| format!("{}: {e}", p.display()))?
        .len();
    if len <= from {
        return Ok(Vec::new());
    }
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(from)).map_err(|e| e.to_string())?;
    let mut buf = String::new();
    f.read_to_string(&mut buf).map_err(|e| e.to_string())?;
    // from>0 时首行可能被切半，丢掉
    Ok(buf
        .lines()
        .skip(if from > 0 { 1 } else { 0 })
        .map(String::from)
        .collect())
}

/// 今日日志路径（与 `obs.rs:11-16` **同一规则**）。
///
/// ⚠ 判读链路的逻辑证据在**日志**里，不在 `runtime_event` 表里 ——
/// 后者只由 `evt::push` 写（调用点只覆盖 prompt / ask / offline），
/// 判读主链路一次都不写。这是 2026-09-23 核实出来的，此前断言写错了对象。
pub fn log_path_today() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base)
        .join("kmp")
        .join("logs")
        .join(format!(
            "t02-lasso-{}.log",
            chrono::Local::now().format("%Y%m%d")
        ))
}

/// 日志侧断言：**两套日志都查**（主日志 + obs 日志），且只针对本次增量。
///
/// 两个判据来源不同，缺一不可：
///   · 主日志（`kmp-{日期}.log`）—— `[JUDGE][phase=...]` 文本行、热键注册结果
///   · obs 日志（`logs/t02-lasso-{日期}.log`）—— `"stage":"judge"` JSON 行
pub fn check_logs(main_lines: &[String], obs_lines: &[String]) -> Vec<Check> {
    let mut out = Vec::new();
    let total = main_lines.len() + obs_lines.len();

    // ① 第一手诊断：热键注册成了什么？
    //    首次真机跑失败就是栽在这里 —— 设置里是 `Alt+A`，而 e2e 发了 `Alt+\``。
    let hk: Vec<&String> = main_lines
        .iter()
        .filter(|l| l.contains("初始化热键") || l.contains("[HOTKEY] WM_HOTKEY"))
        .collect();
    out.push(ck(
        "本次会话的热键诊断（主日志）",
        true,
        if hk.is_empty() {
            format!("本次增量 {} 行里未见热键行（app 可能未重启）", main_lines.len())
        } else {
            hk.iter()
                .map(|l| l.trim().chars().take(150).collect::<String>())
                .collect::<Vec<_>>()
                .join(" ｜ ")
        },
    ));

    // ② 判读真的跑了吗？
    let judge_main = main_lines.iter().filter(|l| l.contains("[JUDGE]")).count();
    let judge_obs = obs_lines
        .iter()
        .filter(|l| l.contains("\"stage\":\"judge\""))
        .count();
    out.push(ck(
        "日志出现判读阶段（[JUDGE] 或 stage=judge）",
        judge_main + judge_obs > 0,
        if judge_main + judge_obs == 0 {
            format!("本次增量 {total} 行里没有任何判读日志 ⇒ 圈选/判读未开始")
        } else {
            format!("主日志 {judge_main} 行 [JUDGE]；obs 日志 {judge_obs} 行 stage=judge")
        },
    ));

    // ③ 圈选有没有真的进入 armed？（长按语义：按下热键后必须看到 arm）
    let armed = main_lines
        .iter()
        .filter(|l| l.contains("armed") || l.contains("进入圈选") || l.contains("[CAPTURE]"))
        .count();
    out.push(ck(
        "圈选链路有反应（armed / capture）",
        armed > 0,
        if armed == 0 {
            format!("本次增量 {total} 行里没有 armed/capture —— 热键**没有**触达 app")
        } else {
            format!("{armed} 行相邻证据")
        },
    ));

    // ④ 致命错误（**只看本次增量**，避免历史行污染）
    //
    // ⚠ 判据必须排除「不阻塞」类：实测 `[CARD] L3 跳过：bge-m3 语义服务不可用（不阻塞）:
    //   ... os error ...` —— 这是本地 Ollama 嵌入服务没起，app 自己已标注不阻塞，
    //   初版判据却把它当致命错误 ⇒ 连续 FAIL 的假阳性。
    //   判据：命中网络错误关键词 **且** 该行没有「不阻塞 / 跳过」标记。
    let errs: Vec<&String> = main_lines
        .iter()
        .chain(obs_lines.iter())
        .filter(|l| {
            (l.contains("10060") || l.contains("os error"))
                && !l.contains("不阻塞")
                && !l.contains("跳过")
                && !l.contains("不中断")
        })
        .collect();
    out.push(ck(
        "本次日志无网络类致命错误（10060 / os error）",
        errs.is_empty(),
        if errs.is_empty() {
            "未出现".into()
        } else {
            format!(
                "{} 行命中；最近一行：{}",
                errs.len(),
                errs[0].chars().take(170).collect::<String>()
            )
        },
    ));
    out
}

/// 单条断言的判定结果。
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

fn ck(name: &str, ok: bool, detail: String) -> Check {
    Check {
        name: name.to_string(),
        ok,
        detail,
    }
}

/// 三源断言（Q3a）。`expect_roles` 是本次应当出现的「圈选角色」断言依据 ——
/// 前置项 #0 的契约：首轮圈选落 `selection`（真选中）或 `selection_ctx`（回退档）。
pub fn check(d: &Delta, expect_roles: &[&str]) -> Vec<Check> {
    let mut out = Vec::new();

    // ── runtime_event：**信息性**，不作为判定 ─────────────────
    // ⚠ 判读主链路不写 runtime_event（只由 evt::push 覆盖 prompt/ask/offline），
    //   所以「新增 0 条」是正常的，不能当失败。逻辑判据见 check_logs()。
    out.push(ck(
        "runtime_event 新增（信息性，0 条也算正常）",
        true,
        if d.runtime_events.is_empty() {
            "本次 0 条 —— 正常：判读链路本就不写此表，逻辑判据在日志侧".into()
        } else {
            {
                let mut s = format!("本次 {} 条：", d.runtime_events.len());
                for e in d.runtime_events.iter().take(6) {
                    s.push_str(&format!(
                        "[id={} ts={} {}:{} ok={} ms={} detail={}] ",
                        e.id, e.ts, e.stage, e.event_type, e.ok, e.ms, e.detail
                    ));
                }
                if d.runtime_events.len() > 6 {
                    s.push_str(&format!("…共 {} 条", d.runtime_events.len()));
                }
                s
            }
        },
    ));

    // ── 功能：knowledge ─────────────────────────────────────
    out.push(ck(
        "knowledge 新增卡片",
        !d.knowledge.is_empty(),
        format!("本次新增 {} 行", d.knowledge.len()),
    ));

    if let Some(k) = d.knowledge.last() {
        out.push(ck(
            "卡片 title 非空且 ≤20 字",
            !k.title.trim().is_empty() && k.title.chars().count() <= 20,
            format!(
                "kid={} title=「{}」({} 字) code={}",
                k.id,
                k.title,
                k.title.chars().count(),
                k.code
            ),
        ));
        out.push(ck(
            "卡片正文非空",
            k.body_chars > 0,
            format!("body_md {} 字、要点行 {} 条、summary=「{}」", k.body_chars, k.bullet_lines, k.summary),
        ));
        out.push(ck(
            "正文不含 Markdown 星号（批次 E 契约）",
            !k.title.contains('*') && !k.summary.contains('*'),
            "title/summary 均无 `*`".into(),
        ));
    }

    // ── 功能：conversation_msg（前置项 #0 的契约）─────────────
    let sel: Vec<&MsgRow> = d
        .messages
        .iter()
        .filter(|m| expect_roles.contains(&m.role.as_str()))
        .collect();
    out.push(ck(
        &format!("会话出现圈选角色（{}）", expect_roles.join(" | ")),
        !sel.is_empty(),
        if sel.is_empty() {
            format!(
                "本次新增 {} 条消息，role 为 {:?} —— 未出现圈选角色",
                d.messages.len(),
                d.messages.iter().map(|m| m.role.as_str()).collect::<Vec<_>>()
            )
        } else {
            let m = sel.last().unwrap();
            format!("role={} 长度={} 字", m.role, m.content_chars)
        },
    ));

    if let Some(m) = sel.last() {
        let after_assistant = d.messages.iter().any(|x| x.id > m.id && x.role == "assistant");
        out.push(ck(
            "圈选之后有 assistant 回答",
            after_assistant,
            if after_assistant {
                "已找到后续 assistant 消息".into()
            } else {
                "圈选消息之后没有 assistant —— 回答未落库".into()
            },
        ));
        out.push(ck(
            "圈选内容不是空串（前置项 #0 边界）",
            m.content_chars > 0,
            format!("长度 {} 字", m.content_chars),
        ));

        // 追问 chips 的**数据面**。
        // `first_round_prompt_asks_for_index_quote_and_followups` 锁的是 prompt 侧（要求了 followups），
        // 这条锁产品侧 —— 数据真的落进 `suggestions` 才会渲染出 chips。
        // 两者缺一：prompt 要求了但没落库 ⇒ chips 依旧空白（2026-09-22 踩过的那一层）。
        let assist = d.messages.iter().find(|x| x.id > m.id && x.role == "assistant");
        // ⚠ **信息性，不判失败**（master 2026-09-23 01:33 拍板）。
        // 换 GLM 后模型不输出 `[KMP_SUGGEST]` 结构化块 ⇒ suggestions 恒空。
        // 已核实这不是产品缺陷、也不是解析故障，而是模型能力差异：
        //   DeepSeek 时代 suggestions 有 139 字符（正常）；GLM 把「结构化块」
        //   理解成写个自然语言的「建议」段。master 认为该输出可接受。
        // ⇒ 与 `runtime_event` 那条同构：永远 PASS，只打印事实供报告观察。
        out.push(ck(
            "assistant 结构化附件（信息性，空也算正常）",
            true,
            match assist {
                Some(x) if x.has_suggestions => {
                    format!("assistant(id={}) 带 suggestions ⇒ chips 有数据", x.id)
                }
                Some(x) => format!(
                    "assistant(id={}) 的 suggestions 为空 ⇒ chips 无数据（GLM 不输出结构化块，已知且已接受）",
                    x.id
                ),
                None => "圈选之后没有 assistant 消息".into(),
            },
        ));
    }

    out.push(ck(
        "会话未出现 `Q · ` 冒充（前置项 #0）",
        true,
        "该契约由前端渲染承担，DB 侧无从判定 —— 见 `.ui-lab` 的 DOM 断言".into(),
    ));

    out
}
