//! 主对话首页（`#/`）的两个后端动作：**只回答、不落库** 与 **显式落卡**。
//!
//! ── 为什么不复用 `study_ask` / `panel_ask` ─────────────────────────────────
//! 那两条链路都是「答完即落库、落在某张父卡下面」：
//!   · `study::explain::study_ask`：必须先有一张卡（`knowledge::id_by_code`），
//!     答完无条件 `insert_knowledge("study:ask", Some(root), …)` 并写 .md；
//!   · `panel_ask`：同样 `insert_knowledge("panel:followup", card_parent, …)`，
//!     而且结果只往悬浮面板窗（`kmp-panel`）发事件。
//! 主对话要的是「**先只回答，用户点一下才存**」——语义不同，硬复用会把每一句闲聊
//! 都变成一张卡，把知识库灌满噪音。所以这里把「会答」和「会存」拆成两个命令。
//!
//! ── 为什么「退出应用就清空」不用写任何清理代码 ────────────────────────────
//! 本轮对话**一个字节都不落盘**：历史由前端内存持有，每次请求把历史当参数传上来。
//! 于是关掉应用 ⇒ 进程内存没了 ⇒ 下次打开天然是空的。
//! 落成卡片的那些才是持久化的（走 SQLite + Vault），它们本来就不属于「会话」。
//!
//! ── 与圈选同一套回答规范 ──────────────────────────────────────────────────
//! `ask` 走的是 `PromptKind::Ask` 模板（内含 `ANSWER_STYLE_SPEC` 十二条），与
//! `study_ask` / 面板追问**逐字同源**；这一点是硬要求 —— 三处各写一份模板，
//! 「公式要包 `$`」这类细节必然漂移，症状就是卡片上的公式变成一行代码。

use crate::card_writer::CardCmd;
use crate::knowledge;
use futures_util::future::{AbortHandle, AbortRegistration, Abortable};
use futures_util::StreamExt;
use serde::Serialize;
use std::thread;
use tauri::Emitter;

// WebView2 拦截系统拖放，DOM 收不到 File。仅允许主窗口一次性消费刚刚拖入的图片。
// 拖放发生时不读盘，避免学习区导入文档时额外加载图片。
use std::{path::PathBuf, sync::Mutex, time::Instant};

static DROP_IMAGE: Mutex<Option<(PathBuf, Instant)>> = Mutex::new(None);

pub fn remember_drop(paths: &[PathBuf]) {
    let image = paths.iter().find(|p| {
        p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
        })
    });
    if let Ok(mut last) = DROP_IMAGE.lock() {
        *last = image.map(|p| (p.clone(), Instant::now()));
    }
}

fn take_drop(path: &str) -> Result<PathBuf, ()> {
    let mut last = DROP_IMAGE.lock().map_err(|_| ())?;
    match last.take() {
        Some((file, when)) if when.elapsed().as_secs() < 15 && file.to_string_lossy() == path => Ok(file),
        _ => Err(()),
    }
}

fn read_dropped_image(file: PathBuf) -> Result<Vec<u8>, ()> {
    use std::io::Read;
    const LIMIT: u64 = 32 * 1024 * 1024;
    let file = std::fs::File::open(file).map_err(|_| ())?;
    let meta = file.metadata().map_err(|_| ())?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(LIMIT + 1).read_to_end(&mut bytes).map_err(|_| ())?;
    if bytes.len() as u64 > LIMIT || !matches!(
        image::guess_format(&bytes),
        Ok(image::ImageFormat::Jpeg | image::ImageFormat::Png | image::ImageFormat::WebP
            | image::ImageFormat::Gif | image::ImageFormat::Bmp)
    ) {
        return Err(());
    }
    Ok(bytes)
}

#[tauri::command]
pub async fn mainchat_drop_image(window: tauri::Window, path: String) -> Result<tauri::ipc::Response, ()> {
    if window.label() != "app" {
        return Err(());
    }
    let file = take_drop(&path)?;
    let bytes = tauri::async_runtime::spawn_blocking(move || read_dropped_image(file))
        .await.map_err(|_| ())??;
    Ok(tauri::ipc::Response::new(bytes))
}

/// 主对话落卡用的固定体系桶。
///
/// `path_key` 是自由字符串，`code::alloc_code` 的 `alloc_top` 会
/// `INSERT OR IGNORE INTO path(path_no, path_key)` 自动登记 ⇒ **零迁移**。
/// 既有同类先例：`capture:lasso`（context.rs）、`vault:rebuild`（rebuild.rs）。
const PATH_KEY: &str = "chat:main";

/// 只有图片、没有文字时用的兜底问题。
///
/// 空问题直接送去模型会得到一段复述图片的空话；给一句明确的问法更稳。
const IMAGE_ONLY_QUESTION: &str = "请说说这张图里的内容。";

// 主窗口同一时刻只有一次提问。单独取消这一轮，不能触发全局取消影响小窗。
static ACTIVE: std::sync::Mutex<Option<(u64, AbortHandle)>> = std::sync::Mutex::new(None);

fn cancel_round(active: &mut Option<(u64, AbortHandle)>, round: u64) {
    if active.as_ref().is_some_and(|(id, _)| *id == round) {
        if let Some((_, handle)) = active.take() {
            handle.abort();
        }
    }
}

#[tauri::command]
pub fn mainchat_cancel(round: u64) {
    cancel_round(&mut ACTIVE.lock().unwrap_or_else(|e| e.into_inner()), round);
}

/// 前端流式事件名（发往主窗口 `app`）。
///
/// 用独立事件名而不是复用 `panel-chunk`：面板窗口也监听后者，
/// 复用会让主对话的字同时出现在悬浮面板里。
const EV_CHUNK: &str = "mainchat-chunk";
const EV_DONE: &str = "mainchat-done";
const EV_NOTE: &str = "mainchat-note";

// ────────────────────────────────────────────────────────────────────────────
// 动作①：问一句（只生成，不存）
// ────────────────────────────────────────────────────────────────────────────

/// 主对话提问。立即返回，正文通过 `mainchat-chunk` 逐段推送，
/// 收尾（成功或失败）发一条 `mainchat-done`。
///
/// * `question`      本轮问题（可以是空串，此时必须带图）。
/// * `history`       之前所有轮次 `[{role:"user"|"assistant", content:"…"}]`。
///                   裁剪只在后端发生（`trim_history_default`），前端不做。
/// * `image_data_url` 粘贴进来的图片（`data:image/png;base64,…`），可空。
#[tauri::command]
pub fn mainchat_ask(
    app: tauri::AppHandle,
    round: u64,
    question: String,
    history: serde_json::Value,
    image_data_url: Option<String>,
) -> Result<(), String> {
    let q = question.trim().to_string();
    let has_img = image_data_url
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if q.is_empty() && !has_img {
        // 不静默：前端拿到这个 Err 会直接把话显示在输入框下方。
        return Err("先输入问题，或者贴一张图再发。".into());
    }
    let question = if q.is_empty() {
        IMAGE_ONLY_QUESTION.to_string()
    } else {
        q
    };

    // 前端先分配编号，首个事件早于 invoke 返回时也能准确归属。
    let (handle, registration) = AbortHandle::new_pair();
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, previous)) = active.replace((round, handle.clone())) {
        previous.abort();
    }
    drop(active);
    thread::spawn(move || {
        run_ask(
            app,
            question,
            history,
            image_data_url,
            round,
            handle,
            registration,
        );
    });
    Ok(())
}

fn run_ask(
    app: tauri::AppHandle,
    question: String,
    history: serde_json::Value,
    image_data_url: Option<String>,
    round: u64,
    handle: AbortHandle,
    registration: AbortRegistration,
) {
    if handle.is_aborted() {
        return;
    }

    // ① 历史解析 + 裁剪（裁剪唯一发生点）
    let trimmed = {
        let mut msgs: Vec<(String, String)> = Vec::new();
        if let Some(arr) = history.as_array() {
            for h in arr.iter().skip(arr.len().saturating_sub(200)) {
                let role = h
                    .get("role")
                    .and_then(|v| v.as_str())
                    .unwrap_or("user")
                    .to_string();
                let content = h
                    .get("content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if content.trim().is_empty() {
                    continue;
                }
                msgs.push((role, content));
            }
        }
        msgs.push(("user".to_string(), question.clone()));
        kmp_judge::trim_history_default(&msgs)
    };

    // ② 请求带图时必须能实际发送图片，不能悄悄改为纯文本。
    let image_url = match image_data_url.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            let result = if !kmp_judge::is_api_mode() || !kmp_judge::judge_vision_enabled() {
                Err("当前提问服务未启用看图。请更换支持看图的服务或移除图片。".into())
            } else {
                normalize_vision_data_url(raw)
            };
            match result {
                Ok(u) => Some(u),
                Err(reason) => {
                    let _ = app.emit_to(
                        "app",
                        EV_DONE,
                        serde_json::json!({
                            "round": round, "ok": false, "reason": reason,
                        }),
                    );
                    return;
                }
            }
        }
        _ => None,
    };

    // ③ 上下文包：问题走 focus，背景资料走 background（与 ask_prompt 同一分工）
    let mut pkt = kmp_judge::JudgeContextPacket {
        focus: Some(kmp_judge::FocusInfo {
            selected_text: Some(question.clone()),
            ..Default::default()
        }),
        image_data_url: image_url.clone(),
        // ★ master 清单第 2 条（2026-10-22）：**首页这里必须打开卡片元数据开关**。
        //
        // 症状：首页问出来的问题存成卡片后，在知识图谱里**分不了类、也没有关键词边**；
        //   同样一张卡如果是圈选来的，就有学科、有关键词。
        //
        // 根因：主对话走 `PromptKind::Ask` 分支，那里挂的是 `suggestion_prompt_block()`，
        //   只要求 `card_title`/`relations`/`followups` —— **压根没让模型给
        //   `card_domain`（学科代号）和 `terms`（关键词）**。于是 `mainchat_save_card`
        //   里能拿到的元数据只有标题，`set_keywords`/`set_domains` 从未被调用。
        //
        // 为什么做成开关而不是直接改 `Ask` 分支：`Ask` 是共用分支，面板追问、
        //   `study_ask`、圈选后的追问都走它；那些场景要么已经有卡（元数据早落过了），
        //   要么根本不落卡。全局加会把每次追问都拖长一段"填表"说明。
        want_card_meta: true,
        // i18n §10.4：判读 prompt 第 9 条按界面语言注入（见 settings::ui_locale）
        locale: crate::settings::ui_locale(),
        ..Default::default()
    };

    // ④ 联网检索（设置里没开就自动跳过，run_search 自己会返回 disabled）
    let mut search_note = String::new();
    let q_for_search = crate::websearch::extract_query(&question, None);
    if !q_for_search.trim().is_empty() && !handle.is_aborted() {
        let out = crate::websearch::run_search(&q_for_search);
        if handle.is_aborted() {
            return;
        }
        if out.path != "disabled" {
            if let Some(block) = &out.block {
                pkt.background = Some(block.clone());
                search_note = format!("已联网检索 · {} 条来源", out.snippets.len());
            } else if out.path == "not_configured" {
                // 「没填检索 Key」的 reason 本身已经是完整的一句话
                // （见 websearch::missing_search_key_message：哪一家 / 跳过了什么 / 怎么办）。
                // 再套一层「本次未联网（…）」会变成括号里塞一整个句子，
                // 而且"本次未联网"和 reason 里那句"跳过了联网"说重了。
                // 这里原样交给用户，其余异常路径仍按老样子加括号。
                // `strip_no_key_mark`：reason 里带着给程序看的 ASCII 标记，展示前摘掉。
                search_note = kmp_judge::strip_no_key_mark(&out.reason).to_string();
            } else {
                search_note = format!(
                    "本次未联网（{}）",
                    kmp_judge::strip_no_key_mark(&out.reason)
                );
            }
            let _ = app.emit_to(
                "app",
                EV_NOTE,
                serde_json::json!({
                    "round": round,
                    "kind": "search",
                    "path": out.path,
                    "text": search_note,
                }),
            );
        }
    }

    // ⑤ 相关记忆（与圈选判读同一个函数、同一个口径）
    if handle.is_aborted() {
        return;
    }
    crate::attach_memory(&mut pkt, &question);
    pkt.bg_link = crate::settings::answer_bg_link();

    // ⑥ 组装 prompt。历史末条是 user ⇒ 自动走 PromptKind::Ask 追问模板。
    let budgeted =
        kmp_judge::model_stream_prompt_budgeted(&pkt, &trimmed, kmp_judge::PROMPT_MAX_CHARS);
    if !budgeted.degraded.is_empty() {
        crate::log(&format!(
            "[MAINCHAT][budget] 已降级：{}",
            budgeted.degraded_text()
        ));
    }
    if budgeted.over_hard {
        let msg = format!(
            "这次对话的上下文太大了（{} 字，上限 {}），已跳过本次提问。可以点右上角清除按钮开一段新的对话。",
            budgeted.chars,
            kmp_judge::PROMPT_HARD_MAX_CHARS
        );
        crate::evt::push("mainchat", "prompt_too_long", false, 0, &msg);
        let _ = app.emit_to(
            "app",
            EV_DONE,
            serde_json::json!({ "round": round, "ok": false, "reason": msg }),
        );
        return;
    }
    let prompt = budgeted.prompt;
    crate::log(&format!(
        "[MAINCHAT][start] round={round} prompt_chars={} 图={} 历史条数={} 检索={}",
        prompt.chars().count(),
        if image_url.is_some() { "带图" } else { "无图" },
        trimmed.len(),
        search_note
    ));

    // ⑦ 用户自行决定是否重试，避免连接中断后悄悄产生第二次费用。
    let rt = crate::kmp_runtime();
    let generate = async move {
        let mut full = String::new();
        let mut got_done = false;
        let mut err_hint = String::new();
        let mut stream = kmp_judge::stream_chat(prompt, image_url).await;
        while let Some(chunk) = stream.next().await {
            if chunk.is_error || chunk.done {
                got_done = !chunk.is_error && chunk.source.as_deref() != Some("interrupted");
                if chunk.is_error || kmp_judge::is_no_key_error(&chunk.text) {
                    err_hint = chunk.text;
                }
                break;
            }
            full.push_str(&chunk.text);
            let _ = app.emit_to(
                "app",
                EV_CHUNK,
                serde_json::json!({ "round": round, "text": chunk.text, "done": false }),
            );
        }
        let no_key = kmp_judge::is_no_key_error(&err_hint);

        // ⑧ 收尾：把「干净正文 + 要点」一并交回前端，落卡时原样回传
        if !got_done || full.trim().is_empty() || !err_hint.is_empty() {
            // 「还没填 Key」要**单独成句**（2026-12-02）。
            //
            // 为什么不能套下面那个通用模板：那句模板的后半截是「可以重试一次，
            // 或换个问法」。而这里的真实原因是"缺配置"，换任何问法都还是同一个结果 ——
            // 照着提示做只会白等一轮。缺配置就把话说到底：缺谁的、去哪儿补。
            // 判读层给的整句已经包含这两点（`missing_key_message`），直接用，不再包一层。
            let reason = if no_key {
                // 标记要摘掉再给用户：它是给程序看的，不是给人看的。
                kmp_judge::strip_no_key_mark(&err_hint).to_string()
            } else if !err_hint.is_empty() {
                format!("这次没答上来（{err_hint}）。可以重试一次，或换个问法。")
            } else if !got_done {
                "回答中断了，已显示的内容会保留。可以修改问题或重新回答。".to_string()
            } else {
                "这次没有生成有效回答（没有记录任何东西），请换个问法重试。".to_string()
            };
            crate::evt::fail("mainchat", "ask_failed", 0, &reason);
            // `errCode` / `errField`：让前端不必再去猜"这句话里有没有某个词"。
            // 缺 Key 时给出「跳哪一行」，其余失败码留空（前端按旧逻辑只显示文字）。
            let err_code = if no_key { "no_key" } else { "" };
            let err_field = if no_key {
                kmp_judge::no_key_field(&err_hint).unwrap_or("judge_api_key")
            } else {
                ""
            };
            let _ = app.emit_to(
                "app",
                EV_DONE,
                serde_json::json!({
                    "round": round,
                    "ok": false,
                    "reason": reason,
                    "errCode": err_code,
                    "errField": err_field,
                }),
            );
            return;
        }

        let (clean, sugg) = kmp_judge::parse_ai_suggestions(&full);
        let answer = if clean.trim().is_empty() {
            full.trim().to_string()
        } else {
            clean
        };
        let key_points = sugg.as_ref().map(|s| s.index.clone()).unwrap_or_default();
        let followups = sugg
            .as_ref()
            .map(|s| s.followups.clone())
            .unwrap_or_default();
        // ★ master 清单第 2 条：把学科代号与关键词也一并交给前端，
        //   用户点「记录为知识卡片」时原样回传，落卡时写进库。
        //   为什么不在这里直接落库：主对话「先只回答、用户点了才存」是硬语义，
        //   这里连卡都还没建，没有 knowledge_id 可写。
        let terms: Vec<String> = sugg
            .as_ref()
            .map(|s| {
                s.terms
                    .iter()
                    .map(|t| t.term.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let card_domain = sugg
            .as_ref()
            .map(|s| s.card_domain.trim().to_string())
            .unwrap_or_default();
        crate::log(&format!(
            "[MAINCHAT][done] round={round} answer_chars={} points={} terms={} domain={}",
            answer.chars().count(),
            key_points.len(),
            terms.len(),
            if card_domain.is_empty() { "—" } else { card_domain.as_str() }
        ));
        let _ = app.emit_to(
            "app",
            EV_DONE,
            serde_json::json!({
                "round": round,
                "ok": true,
                "answer": answer,
                "keyPoints": key_points,
                "followups": followups,
                "terms": terms,
                "cardDomain": card_domain,
            }),
        );
    };
    rt.spawn(Abortable::new(generate, registration));
}

// ────────────────────────────────────────────────────────────────────────────
// 动作②：记录为知识卡片（只有用户点了才执行）
// ────────────────────────────────────────────────────────────────────────────

/// 落卡结果。
#[derive(Debug, Serialize)]
pub struct SavedCard {
    pub knowledge_id: i64,
    pub code: String,
    pub title: String,
    /// true = 命中既有卡（同一问同一答点第二次），没有新建第二张。
    pub reused: bool,
    pub image_missing: bool,
}

// 写卡线程会尽量保留文字。图片另行核对，避免把只保存文字报成全部成功。
fn saved_image_exists(card: &std::path::Path, code: &str) -> bool {
    let asset = format!("_assets/{code}.png");
    card.parent().is_some_and(|dir| dir.join(&asset).is_file())
        && std::fs::read_to_string(card).is_ok_and(|text| text.contains(&asset))
}

/// 把一轮「问 + 答」记成一张知识卡片。
///
/// 标题取**用户的问题**（这正是 `pick_card_title` 里「圈选了什么，标题就是什么」那条
/// 既有权重最高的规则），正文是模型的回答，要点进 `### 要点` 段。
/// `origin` 留空 —— 不能写 `"study"`，否则 `vault_io::is_study_origin` 会把它
/// 从卡片页的默认口径里过滤掉，用户会以为「存了但没存上」。
#[tauri::command(async)]
pub fn mainchat_save_card(
    question: String,
    answer: String,
    key_points: Option<Vec<String>>,
    image_data_url: Option<String>,
    terms: Option<Vec<String>>,
    card_domain: Option<String>,
) -> Result<SavedCard, String> {
    let q = question.trim().to_string();
    let a = answer.trim().to_string();
    if a.is_empty() {
        return Err("这条回答是空的，没有可记录的内容。".into());
    }
    let db = crate::db::global().ok_or_else(|| "数据库还没准备好，暂时记不了卡片".to_string())?;

    let evidence = if q.is_empty() {
        IMAGE_ONLY_QUESTION.to_string()
    } else {
        q
    };
    let points = key_points.unwrap_or_default();
    let verdict = first_sentence(&a);
    let image = image_data_url.as_deref().filter(|s| !s.trim().is_empty());

    // 双击、重试串行处理。按全文查重，不能把首句相同的不同回答合并。
    static SAVE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _save = SAVE.lock().unwrap_or_else(|e| e.into_inner());
    let existing = crate::dedup::decide(db, &evidence, &a)?;
    let retry = match existing {
        crate::dedup::Decision::Reuse { kid, code, title } => {
            if let Some(path) = crate::vault_io::find_card_path_by_code(&code) {
                return Ok(SavedCard {
                    knowledge_id: kid,
                    image_missing: image.is_some() && !saved_image_exists(&path, &code),
                    code,
                    title,
                    reused: true,
                });
            }
            Some((kid, code))
        }
        crate::dedup::Decision::New => None,
    };

    let title_hint = clean_question_title(&evidence);
    let meta = knowledge::derive_meta_ex(
        &a,
        &verdict,
        &points,
        title_hint.as_deref(),
        &points,
        &evidence,
    );

    let (kid, code) = if let Some(existing) = retry {
        existing
    } else {
        let kid = knowledge::insert_knowledge(db, PATH_KEY, None, &meta)?;
        let code = knowledge::get_code(db, kid)?;
        crate::dedup::mark(db, kid, &evidence, &a)?;
        (kid, code)
    };

    apply_card_meta(db, kid, terms, card_domain);

    // 截图：先落一份临时 png（`capture_` 前缀 ⇒ 进既有清理体系），
    // 写卡线程 `copy_shot_into_vault` 再把它复制进 Vault 的 `_assets/`。
    let shot_path = image.and_then(|raw| match write_shot_png(raw) {
        Ok(p) => Some(p),
        Err(e) => {
            crate::log(&format!("[MAINCHAT][save] 截图落盘失败（卡片不带图）：{e}"));
            None
        }
    });

    let cmd = CardCmd {
        verdict: verdict.clone(),
        evidence_text: evidence.clone(),
        evidence_source: "none".into(),
        ts: chrono::Local::now().timestamp_millis(),
        window_label: None,
        bbox: None,
        answer: Some(a.clone()),
        key_points: points.clone(),
        source_quote: None,
        code: Some(code.clone()),
        evidence_quality: None,
        title: Some(meta.title.clone()),
        relations: Vec::new(),
        screenshot_path: shot_path,
        anchor: None,
        text_key: None,
        origin: None,
        doc_ref: None,
    };
    crate::card_writer::save_requested(&cmd)
        .map_err(|e| format!("笔记文件未保存，请检查记忆库后重试: {e}"))?;

    crate::log(&format!(
        "[MAINCHAT][save] 新建卡 kid={kid} code={code} title={}",
        meta.title
    ));
    Ok(SavedCard {
        knowledge_id: kid,
        image_missing: image.is_some()
            && !crate::vault_io::find_card_path_by_code(&code)
                .is_some_and(|path| saved_image_exists(&path, &code)),
        code,
        title: meta.title,
        reused: false,
    })
}

// ────────────────────────────────────────────────────────────────────────────
// 小工具
// ────────────────────────────────────────────────────────────────────────────

/// 把模型给的关键词与学科写进这张卡（**卡片能否在知识图谱里连边分类，全靠这一步**）。
///
/// ★ master 清单第 2 条（2026-10-22）：首页问出来的卡，落库后在知识图谱里
///   分不了类、也没有关键词边 —— 因为主对话这条链路**从来没写过这两列**。
///   圈选那条链路（`lib.rs` 里 `persist_card_and_selection` 之后）一直有。
///
/// 规则必须与圈选侧**逐字同源**，否则同一张卡换个来源就少一半信息：
///   · 关键词：只收**模型给出的原词**，只做归一化去重，**不做同义/上位词派生**
/// （/ m02969 / m03015 拍板，`expand_concept` 已整块删除）；
///   · 学科：**一张卡只挂一个谱系**。模型给的代号在 29 类白名单里 ⇒ 用它；
///     否则落未分类（**绝不猜一个最近的顶上**）；
///   · **空数组也要写**：去重命中复用既有行时，不写就会残留上一轮的关键词/学科。
///
/// 抽成独立函数只为了能被单测直接调用 —— 它是纯的（只依赖 db 与入参），
/// 而落卡那一段夹着截图、写卡线程、去重，没法在单测里整条跑。
fn apply_card_meta(
    db: &crate::db::Db,
    kid: i64,
    terms: Option<Vec<String>>,
    card_domain: Option<String>,
) {
    apply_model_meta(db, kid, terms, card_domain, "[MAINCHAT][save]");
}

/// `apply_card_meta` 的**带标签版本**：同一套规则，日志前缀由调用方给。
///
/// ★ 2026-10-23（/ m00184）：平板圈选与服务区追问出来的卡在知识图谱里
///   全是「未分类」，根因是 `study/explain.rs` 那两条链**从来没写过这两列**。
///   补救时**不许再抄一份逻辑** —— 抄一份就必然跟这里漂移，而 master 的要求是
///   「规则要和 windows 一模一样」（他要做云同步，两张卡换个来源就必须同形）。
///   ⇒ 把规则收敛到这一个函数，圈选侧（`lib.rs`）那一段内联实现是历史上的第一份、
///     行文保持原样不动，新接入的两条链（区域卡 / 追问卡）都调这里，日志前缀 `[TERMS]`
///     与圈选侧对齐，出问题时 grep 一个词就全捞得到。
pub(crate) fn apply_model_meta(
    db: &crate::db::Db,
    kid: i64,
    terms: Option<Vec<String>>,
    card_domain: Option<String>,
    tag: &str,
) {
    let mut terms_now: Vec<String> = terms
        .unwrap_or_default()
        .into_iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    // 跨概念去重（归一后），保序 —— 模型两个概念可能给同一个词
    {
        let mut seen = std::collections::HashSet::new();
        terms_now.retain(|k| {
            let n = crate::concept::normalize(k);
            !n.is_empty() && seen.insert(n)
        });
    }
    if let Err(e) = crate::knowledge::set_keywords(db, kid, &terms_now) {
        crate::log(&format!("{tag} 关键词写入失败 kid={kid} err={e}"));
    } else {
        crate::log(&format!("{tag} 关键词落库 kid={kid} terms={terms_now:?}"));
    }

    let domain_raw = card_domain.unwrap_or_default().trim().to_string();
    // 学科只认模型给的 `card_domain`：给了且在 29 类白名单里就用，否则落未分类。
    // （词库兜底已随 wordnet 模块移除；此前词库文件本就不随源码分发，
    //   实际运行时 global() 恒为 None，行为与现在完全一致。）
    let from_model = kmp_judge::domains::is_valid_domain(&domain_raw);
    let domains_now: Vec<String> = if from_model {
        vec![domain_raw.clone()]
    } else {
        if !domain_raw.is_empty() {
            crate::log(&format!(
                "{tag} card_domain 不在 29 类白名单 kid={kid} 值={domain_raw:?} ⇒ 落未分类"
            ));
        }
        Vec::new()
    };
    if let Err(e) = crate::knowledge::set_domains(db, kid, &domains_now) {
        crate::log(&format!("{tag} 学科写入失败 kid={kid} err={e}"));
    } else {
        crate::log(&format!(
            "{tag} 学科落库 kid={kid} domains={domains_now:?} 来源={}",
            if from_model {
                "模型"
            } else if domain_raw.is_empty() {
                "未分类(模型没给)"
            } else {
                "未分类(模型判错)"
            }
        ));
    }
}

/// 取首句作为「一句话结论」。口径与 `card_writer::build_card_md` 的 `lead_block`
/// 一致（按 `。！？\n` 切），否则卡片顶部结论与 frontmatter 的 `verdict` 会打架。
fn first_sentence(text: &str) -> String {
    let t = text.trim();
    let first = t.split(['。', '！', '？', '\n']).next().unwrap_or("").trim();
    let base = if first.is_empty() { t } else { first };
    let s: String = base.chars().take(80).collect();
    if s.trim().is_empty() {
        "主对话记录".to_string()
    } else {
        s
    }
}

/// 把问题整理成能当标题的样子：去掉句末问号，截到上限。
///
/// `kmp_judge::clean_card_title` 会把含 `？` 的串判为不合格（那是给「圈选原文」
/// 用的规则：带句末标点的原文通常是一整段而不是标题）。主对话的标题就是问题本身，
/// 所以这里先剥标点再交给它，做不到就退回让它自己挑要点。
///
/// ── 截断上限按文字类型分档（2026-12-07 · i18n P0-B3）───────────────
/// 原来写死 `take(16)`。16 个汉字是很长的问题，16 个**字符**的德语/西语问题
/// 往往才刚说完主语（`Warum ist die` = 14 字符）—— 截出来是个半句，
/// 比不截还难看。所以：含汉字仍 16；其它文字放到 40，
/// 与 `kmp_judge::CARD_TITLE_MAX_CHARS_LATIN` 同口径，否则截到 40 也会被
/// `clean_card_title` 按 20 拒掉（那才是真正的坑：截了却仍不合格）。
fn clean_question_title(q: &str) -> Option<String> {
    let t = q
        .trim()
        .trim_end_matches(['?', '？', '。', '！', '!', '…', '.', ' '])
        .trim();
    if t.is_empty() {
        return None;
    }
    let has_hanzi = t
        .chars()
        .any(|c| matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF));
    let cap = if has_hanzi {
        16
    } else {
        kmp_judge::CARD_TITLE_MAX_CHARS_LATIN
    };
    let s: String = t.chars().take(cap).collect();
    kmp_judge::clean_card_title(&s)
}

/// 前端粘贴的 `data:image/…;base64,…` → 视觉预算内（最长边 1024 / JPEG 82）的 data URL。
fn normalize_vision_data_url(data_url: &str) -> Result<String, String> {
    use base64::Engine as _;
    let bytes = decode_data_url(data_url)?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("图片解码失败: {e}"))?;
    let (w, h) = (img.width(), img.height());
    let max_side = w.max(h);
    let img = if max_side > kmp_judge::VISION_MAX_SIDE {
        let scale = kmp_judge::VISION_MAX_SIDE as f32 / max_side as f32;
        let nw = ((w as f32 * scale).round() as u32).max(1);
        let nh = ((h as f32 * scale).round() as u32).max(1);
        image::DynamicImage::ImageRgba8(image::imageops::resize(
            &img,
            nw,
            nh,
            image::imageops::FilterType::Triangle,
        ))
    } else {
        img
    };
    let mut buf: Vec<u8> = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(
        &mut buf,
        kmp_judge::VISION_JPEG_QUALITY,
    );
    img.write_with_encoder(enc)
        .map_err(|e| format!("图片编码失败: {e}"))?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&buf)
    ))
}

/// 把一个 data URL 解码，并按「截图」的命名规矩存进 captures 目录。
///
/// 为什么必须用 `capture_` 前缀：`capture::prune_captures` 只清
/// `capture_*.png`（别的文件一律不碰），前缀不对就会**永远残留**在用户磁盘上。
fn write_shot_png(data_url: &str) -> Result<String, String> {
    let bytes = decode_data_url(data_url)?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("图片解码失败: {e}"))?;
    let dir = crate::kmp_dirs::screenshots_dir();
    crate::kmp_dirs::ensure_dir(&dir);
    let name = format!(
        "capture_mainchat_{}.png",
        chrono::Local::now().timestamp_millis()
    );
    let path = dir.join(name);
    img.save_with_format(&path, image::ImageFormat::Png)
        .map_err(|e| format!("截图写入失败: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

/// `data:image/…;base64,…` → 原始字节。写法与 `clipboard_img` 逐字同源，
/// 保证两个入口对「什么样的串算图片」判断一致。
fn decode_data_url(data_url: &str) -> Result<Vec<u8>, String> {
    use base64::Engine as _;
    let s = data_url.trim();
    let comma = s
        .find(',')
        .ok_or_else(|| "图片数据格式不对（缺少 base64 部分）".to_string())?;
    if !s[..comma].starts_with("data:image/") {
        return Err("只支持图片".into());
    }
    let b64: String = s[comma + 1..]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.as_bytes())
        .map_err(|e| format!("图片数据解码失败: {e}"))?;
    if bytes.is_empty() {
        return Err("图片数据是空的".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    #[test]
    fn drag_is_one_shot_and_restricted_to_the_dropped_image() {
        let files = ["notes.pdf".into(), "photo.PNG".into()];
        super::remember_drop(&files);
        assert!(super::take_drop("other.png").is_err());
        super::remember_drop(&files);
        assert_eq!(super::take_drop("photo.PNG").unwrap(), files[1]);
        assert!(super::take_drop("photo.PNG").is_err());
        super::remember_drop(&files[..1]);
        assert!(super::take_drop("notes.pdf").is_err());
        assert!(super::read_dropped_image(std::path::PathBuf::from("Cargo.toml")).is_err());
    }

    use super::*;

    #[test]
    fn late_cancel_does_not_stop_the_next_question() {
        let (handle, _registration) = AbortHandle::new_pair();
        let mut active = Some((12, handle.clone()));
        cancel_round(&mut active, 11);
        assert!(!handle.is_aborted());
        cancel_round(&mut active, 12);
        assert!(handle.is_aborted());
        assert!(active.is_none());
    }

    /// 问题当标题：句末问号要剥掉，否则 `clean_card_title` 一律判不合格，
    /// 用户会看到卡片标题变成「叶子绿」之类的要点而不是他自己的问题。
    #[test]
    fn question_title_strips_trailing_marks() {
        assert_eq!(
            clean_question_title("为什么树叶是绿色的？").as_deref(),
            Some("为什么树叶是绿色的")
        );
        assert_eq!(
            clean_question_title("TCP 三次握手为什么不是两次?").as_deref(),
            Some("TCP 三次握手为什么不是两次")
        );
    }

    /// 超长问题截到 16 字；纯标点/空串返回 None（交给要点兜底）。
    #[test]
    fn question_title_truncates_and_rejects_empty() {
        let long = "为什么说梯度下降在凸函数上一定能收敛到全局最优解而不是局部最优";
        let t = clean_question_title(long).expect("应当截出一个标题");
        assert!(t.chars().count() <= 16, "标题应 ≤16 字，实际 {t}");
        assert!(clean_question_title("？？？").is_none());
        assert!(clean_question_title("   ").is_none());
    }

    /// 非中文问题也要截出**完整**标题，不能截成半句（2026-12-07 · i18n P0-B3）。
    ///
    /// 原来写死 `take(16)`：`Warum ist die Photosynthese grün` 前 16 字符只有
    /// `Warum ist die Ph` —— 一个断词。中文 16 个汉字是完整的问题，拉丁 16 个
    /// **字符**才两三个词，同一刀切不成立。
    ///
    /// ⚠ 截断上限必须与 `kmp_judge::CARD_TITLE_MAX_CHARS_LATIN` **一致**：
    ///   截到 40 却仍被 `clean_card_title` 按 20 拒，是本条要防的第二类坑
    ///   （截了，但等于没截）。
    #[test]
    fn question_title_keeps_whole_words_in_latin_scripts() {
        let cases: &[(&str, &str)] = &[
            (
                "Warum ist die Photosynthese grün?",
                "Warum ist die Photosynthese grün",
            ),
            (
                "¿Por qué las hojas son verdes?",
                "¿Por qué las hojas son verdes",
            ),
            (
                "Pourquoi les feuilles sont-elles vertes ?",
                "Pourquoi les feuilles sont-elles vertes",
            ),
            ("Why are leaves green?", "Why are leaves green"),
        ];
        for (q, want) in cases {
            assert_eq!(
                clean_question_title(q).as_deref(),
                Some(*want),
                "问题「{q}」的标题不对"
            );
        }
        // 中文仍 16 字上限
        let long_zh = "为什么说梯度下降在凸函数上一定能收敛到全局最优解而不是局部最优";
        let t = clean_question_title(long_zh).expect("应当截出一个标题");
        assert!(t.chars().count() <= 16, "中文标题应 ≤16 字，实际 {t}");
    }

    #[test]
    fn first_sentence_splits_on_cjk_punctuation() {
        assert_eq!(first_sentence("树叶是绿的。因为叶绿素。"), "树叶是绿的");
        assert_eq!(first_sentence("第一行\n第二行"), "第一行");
        assert_eq!(first_sentence(""), "主对话记录");
    }

    /// 非图片 payload 必须被拒绝 —— 否则会拿一段垃圾字节去 `image::load_from_memory`，
    /// 报出来的错误用户看不懂。
    #[test]
    fn decode_data_url_rejects_non_image() {
        assert!(decode_data_url("data:text/plain;base64,aGk=").is_err());
        assert!(decode_data_url("oops").is_err());
        assert!(decode_data_url("data:image/png;base64,").is_err());
    }

    // ── 清单第 2 条：首页落卡必须带上关键词与学科 ────────────────────────────

    /// 在内存库里插一张卡，返回 (db, kid)。
    fn one_card() -> (crate::db::Db, i64) {
        let db = crate::db::open_in_memory().expect("内存库");
        let meta = knowledge::KnowledgeMeta {
            title: "为什么树叶是绿色的".into(),
            summary: "叶绿素反射绿光".into(),
            body_md: "因为叶绿素吸收红光蓝光、反射绿光。".into(),
        };
        let kid = knowledge::insert_knowledge(&db, PATH_KEY, None, &meta).expect("插卡");
        (db, kid)
    }

    fn read_meta(db: &crate::db::Db, kid: i64) -> (Vec<String>, Vec<String>) {
        let conn = db.conn.lock();
        (
            knowledge::get_keywords(&conn, kid),
            knowledge::get_domains(&conn, kid),
        )
    }

    /// 模型给了合法学科 + 关键词 ⇒ 两列都真的写进库。
    ///
    /// 这条断言防的是**"传了但从没落库"**：`mainchat_save_card` 一开始就拿到
    /// `terms`/`card_domain` 两个参数，但它们是 2026-10-22 才新加的 ——
    /// 在此之前首页存出来的卡在图谱里是孤立点、学科是「未分类」，
    /// 而界面上一切正常，用户只会觉得「图谱怎么这么空」。
    #[test]
    fn apply_card_meta_writes_terms_and_model_domain() {
        let (db, kid) = one_card();
        apply_card_meta(
            &db,
            kid,
            Some(vec!["叶绿素".into(), "光合作用".into(), "  ".into()]),
            Some("051".into()),
        );
        let (terms, domains) = read_meta(&db, kid);
        assert_eq!(terms, vec!["叶绿素", "光合作用"], "空串应被过滤，顺序保持模型给的顺序");
        assert_eq!(domains, vec!["051"], "模型给的合法代号应原样落库");
    }

    /// 模型给了一个**不在 29 类白名单里**的代号 ⇒ 丢弃，落成空数组「未分类」。
    ///
    /// **绝不能**变成「猜一个最近的顶上」：那会让图谱里每张卡都挂错谱系，
    /// 比「未分类」难查得多（错的比缺的更难发现）。
    #[test]
    fn apply_card_meta_rejects_unknown_domain_instead_of_guessing() {
        let (db, kid) = one_card();
        apply_card_meta(&db, kid, Some(vec!["叶绿素".into()]), Some("999".into()));
        let (_, domains) = read_meta(&db, kid);
        assert!(domains.is_empty(), "非法代号 999 不得落库，实际 {domains:?}");
    }

    /// 关键词归一化去重：模型把同一个概念写成两种形态时只留一个。
    #[test]
    fn apply_card_meta_dedups_terms_after_normalize() {
        let (db, kid) = one_card();
        apply_card_meta(
            &db,
            kid,
            Some(vec!["叶绿素".into(), "叶绿素".into(), "光合作用".into()]),
            None,
        );
        let (terms, _) = read_meta(&db, kid);
        assert_eq!(terms, vec!["叶绿素", "光合作用"], "重复项应被去掉");
    }

    /// **空数组也要写**：同一行被去重复用时，不写就会残留上一轮的值。
    /// 这条断言的形态就是「先写有值，再用空值覆盖，读回必须是空」。
    #[test]
    fn apply_card_meta_clears_stale_values_when_input_is_empty() {
        let (db, kid) = one_card();
        apply_card_meta(&db, kid, Some(vec!["叶绿素".into()]), Some("051".into()));
        assert_eq!(read_meta(&db, kid).0, vec!["叶绿素"]);

        apply_card_meta(&db, kid, None, None);
        let (terms, domains) = read_meta(&db, kid);
        assert!(terms.is_empty(), "复用行必须被清空，否则会残留上一轮关键词：{terms:?}");
        assert!(domains.is_empty(), "复用行必须被清空，否则会残留上一轮学科：{domains:?}");
    }
}
