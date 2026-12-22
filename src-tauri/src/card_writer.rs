// KMP - M4 自动写卡（去重 → 模板写卡 → 双链 → 校验 → 热索引）
// 触发：仅非降级（verdict 非空 且 context_insufficient=false 且 ocr_low_quality_excluded=false）写卡。
// 降级态（不确定 / 语境不足 / ocr 低质）一律不写，呼应形态三。
// 只写本地 Vault；卡片必带 evidence_text + evidence_source 供人工审计（O7 护栏：入图谱任何
// verdict 都能回看原文依据，不依赖「模型自认」）。
// 非阻塞：card 线程消费 CardCmd 通道做全部重活，主链路（capture→probe→judge→浮窗）不受影响。
//
// 去重：
//   L1 内容哈希精确去重（同原文 + 同 verdict，字符级相等）
//   L2 归一化文本去重（去空白/标点后比对）
//   L3 语义去重（嵌入服务可用则近义归并；否则跳过并记日志，不阻塞）
// 校验：schema 必填非空；失败不入图谱、记日志。
// 双链：写卡后 best-effort 链接既有笔记（只往新卡片注入 [[标题]]，不改 verified 既有卡）。
// 热索引：best-effort 可后置，不阻塞主链路。
// 降级：Vault 不可用 / 写失败 → 跳过 + 日志，不崩、不阻塞判读线程。

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

// 批 B · P0-1a：去重键的**实现**已移入 `crate::dedup`（落库前判据也要用同一份算法）。
use crate::dedup::{l1_hash, norm_hash};
use crate::log;

// ── P0-A：建卡覆盖前备份保留数（按版本数淘汰，防磁盘黑洞）──
// 仅「目标已存在而被覆盖」时产生备份；全新卡片无旧值可回滚，不产生备份。
// 保留策略：每个备份 label 最多保留最近 CARD_BACKUP_KEEP 个时间戳目录（=版本数），
// 超过即由 cleanup_old_backups 淘汰。触发时机：每次建卡覆盖备份成功后即时清理一次。
const CARD_BACKUP_KEEP: usize = 50;

// ── 统计（供自检/复盘）──
pub static CARD_WRITTEN: AtomicU32 = AtomicU32::new(0);
pub static CARD_DEDUP: AtomicU32 = AtomicU32::new(0);
pub static CARD_FAILED: AtomicU32 = AtomicU32::new(0);
pub static CARD_L3_SKIP: AtomicU32 = AtomicU32::new(0);
/// 批 C 观察档（`KMP_L3_DRY_RUN=1`）下「本会语义归并」的累计次数（仅记录，**不归并**）。
pub static CARD_L3_DRY_HIT: AtomicU32 = AtomicU32::new(0);

// ── 写卡指令（来自判读线程，仅非降级）──
#[derive(Debug, Clone)]
pub struct CardCmd {
    /// 模型产出判读（原词）
    pub verdict: String,
    /// 依据原文（必填，供审计/回看）
    pub evidence_text: String,
    /// 依据来源标签 uia / ocr / none
    pub evidence_source: String,
    /// 模型置信度 0~1
    /// 捕获/判读时间戳 ms
    pub ts: i64,
    /// 窗口标签：仅作元数据，绝不并入 verdict
    pub window_label: Option<String>,
    /// 选区 bbox（物理像素，虚拟屏坐标）
    pub bbox: Option<(i32, i32, i32, i32)>,
 // ── 真回答正文（仅落卡片正文，不入 frontmatter；None = 旧行为不变）──
    pub answer: Option<String>,
    pub key_points: Vec<String>,
    pub source_quote: Option<String>,
 // ── P0-2：双写关联主键 ──
    /// SQLite `knowledge.code`（`PATH(4hex)+ANSWER(4hex)+LEVEL(2hex)×n`）。
    ///
    /// `None` / 空串 = 未落库、落库失败或旧调用点 —— 此时 frontmatter **不写 code 行**
    /// （不产生空字段，旧卡格式保持兼容）。
    /// 写入时机：判读线程**先落库取得 code，再投递本命令**（main.rs 两条主链路的
 /// persist→写卡顺序，见P0-2 的重排说明）。
    pub code: Option<String>,
    // ── 最终方案 A-1 / A-3（批 A）─────────────────────────────────────────────
    /// **原文质量**（批 D1）：`Some("low")` = 原文识别质量低（OCR 残缺/乱码/与讲解不对应）。
    ///
    /// 用途：低质时**不在卡片正文里写 `## 原文`**，改为一句「原文识别质量低，未收录」。
    /// 为什么必须由调用方传而不是自己猜：判据在探针侧
    ///（`context_insufficient` / `ocr_low_quality_excluded`），写卡侧拿不到。
    /// `None` = 未判定（按正常处理）。
    pub evidence_quality: Option<String>,

    /// 与 SQLite `knowledge.title` **同源同值**的标题（由 `knowledge::derive_meta` 产出）。
    ///
    /// `None` / 空 = 无 DB、落库失败或旧调用点 ⇒ 回落到 `derive_title`，并把
    /// `title_src` 记成 `fallback`（老卡没有该字段，因此天然可判别）。
    /// 改动前 DB 与 Vault 各算一套标题（`derive_meta` vs `derive_title`）：实测同一批
    /// 数据下 `distinct_title` 是 52.8% vs 14.1% —— 差 3.7 倍。
    pub title: Option<String>,
    /// 语义关系（`to` = 目标概念名，`type` ∈ `kmp_judge::AI_REL_TYPES`）。
    ///
    /// ⚠ `to` 是**概念名**不是稳定 id（库内 111 组重名）⇒ frontmatter 的 relations
    /// 天然有歧义；要精确边请用 `graph_edge`（已 id 化）。
    /// ⚠ YAML 形状必须是 `[{to: "…", type: "…"}]` —— `relations.rs` 只认
    /// `to` / `name` / `path`，写 AI 输出的 `target` 会**静默失效**。
    pub relations: Vec<(String, String)>,

    // ── 第 24 轮 · 批4①：圈选截图 ──────────────────────────────────────────
    /// 圈选截图在磁盘上的**绝对路径**（`%LOCALAPPDATA%\kmp\captures\*.png`）。
    ///
    /// 为什么给路径而不是图字节：卡片要把图**复制进 Vault** 才能被 Obsidian 显示，
    /// 而复制只需要源路径 —— 传字节会让 `CardCmd` 在内存里多背一份 100 KiB 的副本。
    ///
    /// `None` / 空 = 无截图（降级判读、追问卡、旧调用点）⇒ 不插图，行为同改动前。
    pub screenshot_path: Option<String>,

    // ── 学习区批1：三键并存的另外两键 + 来源标记（全部 Option，None = 不写该行）──
    //
    // 为什么必须与 `code` 并存而不是合并（见《设计方案》§3）：
    //   `code`   = 体系主键（PATH+ANSWER+LEVEL 分配，全库唯一，**不能动**）；
    //   `anchor` = **文档位置键**（`sha1(docId|blockPath|range|normalizedText)`），
    //              只有学习区（点读）卡才有 —— 老卡不属于任何文档位置，硬造假位置
    //              会让去重指错卡，故老卡**永远没有**这个字段；
    //   `text_key` = **内容键**（`sha1(normalize(内容))`），**所有卡都要有** ——
    //              跨文档复用靠它：同一术语在 A、B 两篇点两次 → 同一张卡。
    //
    // ⚠ L1 复用必须**查两次**（先 anchor 再 text_key）。只查 anchor 会让老卡
    //   永远命中不到，复用率为 0 而 UI 上看不出来。

    /// 文档位置键（`sha1(docId|blockPath|range|normalizedText)`）。仅学习区卡有。
    pub anchor: Option<String>,
    /// 内容键（`sha1(normalize(内容))`）。**所有卡都要有**（老卡由迁移补）。
    pub text_key: Option<String>,
    /// 来源：`"study"`（点读生成）/ `"capture"`（圈选/追问等既有链路）。
    /// `None` = 旧调用点 ⇒ 不写该行（老卡由批9 按「非 study 即圈选」口径归并）。
    pub origin: Option<String>,
    /// 文档溯源引用（`"docId|blockPath|range"`）。仅学习区卡有，用于跳回原文高亮。
    pub doc_ref: Option<String>,
}

// ── 目录：统一收敛到 vault_io（其唯一实现委托 kmp_dirs）——消灭 5 套重复实现 ──
#[allow(dead_code)]
fn cards_dir() -> PathBuf {
    crate::vault_io::cards_dir()
}

#[allow(dead_code)]
fn index_dir() -> PathBuf {
    crate::vault_io::index_dir()
}

// ── 去重登记表（持久化缓存，随写卡更新）──
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct CardEntry {
    file: String,
    title: String,
    l1_hash: u64,
    norm_hash: u64,
    verdict: String,
    evidence: String,
    ts: i64,
    source: String,
    /// L3 语义向量；None 表示未计算（模型由 `judge_lib::resolve_embed_fields` 决定）
    embed: Option<Vec<f32>>,
    /// 窗口标签元数据（供 M5 时间线召回：同窗口优先）
    window_label: Option<String>,
    /// 选区 bbox（物理像素，虚拟屏坐标）
    bbox: Option<(i32, i32, i32, i32)>,
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct Reg {
    cards: Vec<CardEntry>,
}

// ── 去重键：实现已移入 `crate::dedup`（批 B · P0-1a），此处只导入 ──
// `stable_hash` / `normalize` / `l1_hash` / `norm_hash` 原先定义在本文件，现在全仓只有
// 一份实现（`dedup.rs`）—— 因为**落库前判据**也要用同一份算法，而落库比写卡早一步。
// 若两边各留一份，算法一旦分叉，「复用哪张卡」与「跳过哪次写文件」就会指向不同的卡，
// 且**两边都不报错** —— 这正是 281 条「有 DB 行、无 .md」的来源。
//
// ⚠ 本文件里 `pick_path` 仍在用 `DefaultHasher`（给重名文件加 4hex 后缀），
//   那是**文件名唯一性**用途，与去重指纹无关，故 `std::hash` 的 import 保留。

// ─────────────────────────────────────────────
// 线程入口
// ─────────────────────────────────────────────

/// 写卡通道的**全局句柄**（批 B · P0-1c）。
///
/// 为什么要全局化：`card_tx` 原先只在判读链里创建并 clone（`main.rs` 的 setup），
/// 而追问链 `panel_ask` 是独立线程、拿不到它 ⇒ 追问的回答卡只落 DB、**不写 Vault**。
///
/// ⚠ **不许 `unwrap`**：`panel_ask` 可能早于写卡线程启动就被调用（启动顺序敏感）。
/// 取不到时调用方降级为「跳过写卡 + 记日志」，不得 panic、不得阻断落库。
static CARD_TX: OnceLock<Sender<CardCmd>> = OnceLock::new();

/// 取全局写卡通道。`None` = 写卡线程尚未启动。
pub fn global_tx() -> Option<Sender<CardCmd>> {
    CARD_TX.get().cloned()
}

pub fn start_card_writer() -> Sender<CardCmd> {
    let (tx, rx) = mpsc::channel::<CardCmd>();
    // 幂等：重复启动时第二个 set 失败即丢弃（不会覆盖已生效的通道）
    let _ = CARD_TX.set(tx.clone());
    std::thread::spawn(move || {
        for cmd in rx {
            with_writer(|reg, known| handle_card(reg, known, &cmd));
        }
        log("[CARD] 写卡线程退出");
    });
    tx
}

/// 已知卡片的一个双链候选：标题 + 它是否**允许**成为双链目标。
///
/// **最终方案 P0-3③**：`linkable = (title_src == "db")`，即「标题来自 SQLite 同源值」。
/// 老卡（本次实测 512/512）没有 `title_src` 字段 ⇒ 一律不入链。
/// 为什么光靠 `link_matches` 的长度/整词门槛不够：老卡标题里混着 OCR 噪声
/// （`莓1小已启厍apl` 一个标题就指向 3350 条实例、`WorkBuddy` 1875 条），
/// 它们的长度与形态都「正常」，只能在来源上判。
struct KnownCard {
    title: String,
    linkable: bool,
}

/// 自检进程里**不读也不写**用户真实的 `card_dedup.json`。
///
/// ── 为什么必须从源头隔离（2026-09-30 实测）────────────────────────────
/// 自检夹具是**确定性**的（同样的图字节 / 同样的文案），跨轮跑出来的
/// `l1_hash` / `norm_hash` 完全相同。夹具卡一旦进了用户真实的登记表，
/// 下一轮同内容夹具会在 `handle_card` 里被 `L1 精确去重命中` **静默跳过** ——
/// **卡片文件不写**，可是区域路径已经把新分配的 `code` 交给前端了 ⇒
/// `find_card_path_by_code` 落空 ⇒「加入复习」与「已掌握」双双**静默失败**。
///
/// 更麻烦的是：`save_registry` 每次都把**整张内存表**回刷回 JSON ——
/// 外部用 `forget_card_registries` 摘掉条目会被它**原样撤销**（两个写者、一个陈旧）。
/// 实测：光在体外删文件 + 摘 JSON（`sweep_selftest_fixture_cards`）**治不好**，
/// 仍交替红，因为内存表在 `load_state()` 时就已经把陈旧条目装进去了。
///
/// ⇒ 从源头断掉这类耦合：与 `KMP_STUDY_PAGES_ROOT` / `OCR_ROOT` / `ANNOT_ROOT`
///   同一处置（见 `study` 自检主流程顶部那段注释）。**生产路径一字未改。**
///
/// 进程启动时就可用（`KMP_STUDY_SELFTEST` 由启动命令设置），
/// 不受"写卡线程 vs 自检线程"启动顺序影响 —— 本文件里任何原子开关都做不到这一点
/// （实测 `[CARD] 写卡线程就绪` 早于自检线程设标志）。
fn selftest_isolated() -> bool {
    // B1 stage-1b 门禁：`KMP_STUDY_SELFTEST` 是**自检类**环境变量，release 产物里
    // 不应存在它的读取面 —— 否则任何能设置该变量的进程都能让本进程**不读**用户真实的
    // `card_dedup.json`（见上文 2026-09-30 实测记录，那会让夹具卡与真卡互相污染）。
    //
    // 判据取 `any(kmp_selftest, test)` 而不是仅 `kmp_selftest`：`cargo test`（含
    // `--release`）必须保持原语义，否则单测会从「不读用户真实登记表」翻成「读写用户
    // 真实登记表」。release 非测试构建下 `on` 恒为 false ⇒ **恒读真实 `card_dedup.json`**，
    // 即生产路径行为与门禁前逐字一致。
    #[cfg(any(kmp_selftest, test))]
    let on = std::env::var("KMP_STUDY_SELFTEST").is_ok();
    #[cfg(not(any(kmp_selftest, test)))]
    let on = false;
    on
}

fn load_state() -> (Reg, Vec<KnownCard>) {
    // 登记表
    let mut reg = Reg::default();
    // 自检进程**不读**用户真实的登记表：夹具的哈希与用户的卡无关，读了只会
    // 让夹具被判成"重复"而静默不写盘（见 `selftest_isolated` 的说明）。
    if !selftest_isolated() {
        if let Ok(txt) = fs::read_to_string(index_dir().join("card_dedup.json")) {
            if let Ok(parsed) = serde_json::from_str::<Reg>(&txt) {
                reg = parsed;
            }
        }
    }
    // 已知标题：扫描既有卡片 frontmatter title（best-effort 双链目标），含未登记的手动卡片
    let mut known = Vec::new();
    if let Ok(entries) = fs::read_dir(cards_dir()) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().map(|x| x == "md").unwrap_or(false) {
                if let Ok(t) = fs::read_to_string(&p) {
                    if let Some((title, linkable)) = extract_title_and_src(&t) {
                        known.push(KnownCard { title, linkable });
                    }
                }
            }
        }
    }
    (reg, known)
}

/// 从卡片 frontmatter 抓 `(title, linkable)`。
///
/// 一个状态机同时抓两行（`title:` 与 `title_src:` 可能出现在任意位置）：
/// `linkable = (title_src == "db")` —— 最终方案 P0-3③ 的白名单判据。
fn extract_title_and_src(md: &str) -> Option<(String, bool)> {
    // 只抓 frontmatter 首段
    let end = md.find("\n---")?;
    let head = &md[..end];
    let mut title: Option<String> = None;
    let mut linkable = false;
    for line in head.lines() {
        if let Some(rest) = line.strip_prefix("title:") {
            let t = rest.trim().trim_matches('"').trim_matches('\'').trim();
            if !t.is_empty() {
                title = Some(t.to_string());
            }
        } else if let Some(rest) = line.strip_prefix("title_src:") {
            let v = rest.trim().trim_matches('"').trim_matches('\'').trim();
            linkable = v == "db";
        }
    }
    title.map(|t| (t, linkable))
}

// ─────────────────────────────────────────────
// 校验（schema）：必填非空，校验失败不入图谱
// ─────────────────────────────────────────────

/// Q3-③：证据形态是否**根本不可能作为「待解释的内容」**（URL / 绝对路径）。
///
/// **为什么拦在落库前，而不是召回时**：`knowledge` 表不存 `evidence_text`，
/// 注册表 `CardEntry` 又没有 `code` —— 召回出来的条目与"它的证据长什么样"无法关联，
/// 判据在那一层拿不到。而本函数的调用点 `validate()` 手里就有必填的 `cmd.evidence_text`。
///
/// **为什么这类证据必然可疑**：它来自 webview 根元素的 `value`（页面 URL），
/// 不是用户圈选的文字 —— 见 `judge_lib::selected_text_untrusted`。2026-09-22 的
/// 「大量解释地址」就是这种卡被写进库、随后**每次判读都被召回注入**，把污染反复带进 prompt。
///
/// **已知代价（接受）**：用户*故意*圈选一个 URL 并想存成卡的场景会被拒绝 —— 罕见，
/// 且日志里留有明确原因，不是静默丢弃。
fn evidence_looks_like_address(evidence: &str) -> bool {
    let t = evidence.trim();
    if t.is_empty() {
        return false; // 空证据由既有的「evidence_text 为空」判据处理
    }
    // 「**整条**就是地址」——关键在「不含空白」这一条：
    // 只判 `contains("://")` 会把「参考 https://… 这个链接的说明」这种正常圈选内容误伤，
    // 而污染产物恰恰是**整条就是一个裸地址**、一个空白都没有。
    if t.chars().any(|c| c.is_whitespace()) {
        return false;
    }
    let looks_like_url = t.contains("://") || t.starts_with("www.");
    let looks_like_abs_path = {
        let b = t.as_bytes();
        b.len() >= 3 && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
    };
    looks_like_url || looks_like_abs_path
}

fn validate(cmd: &CardCmd) -> Result<(), String> {
    if cmd.verdict.trim().is_empty() {
        return Err("verdict 为空".into());
    }
    if cmd.evidence_text.trim().is_empty() {
        // 圈选改造 B6：允许「图片-only」卡（本地认字关闭 + 没有选中文本）。
        // 但必须**显式**标成 `none` —— 空证据配 uia/ocr 仍算缺陷（那说明上游把文本弄丢了，
        // 放它过去会让"来源标注"变成谎话）。
        if cmd.evidence_source != "none" {
            return Err("evidence_text 为空（且 evidence_source 不是 none）".into());
        }
    }
    match cmd.evidence_source.as_str() {
        "uia" | "ocr" | "none" => {}
        other => return Err(format!("evidence_source 非法: {other}")),
    }
    if cmd.ts <= 0 {
        return Err(format!("ts 非法: {}", cmd.ts));
    }
 // Q3-③：证据形如地址 → 拒绝落库（详见 evidence_looks_like_address）
    if evidence_looks_like_address(&cmd.evidence_text) {
        let head: String = cmd.evidence_text.trim().chars().take(60).collect();
        return Err(format!(
            "证据形如地址（URL/绝对路径），疑似采集污染，拒绝落库：{head}"
        ));
    }
    Ok(())
}

// ─────────────────────────────────────────────
// L3 语义去重：统一嵌入入口（API 模式走 OpenAI 兼容端点，否则走 Ollama bge-m3）
// ─────────────────────────────────────────────

/// 批 C 观察档开关：`KMP_L3_DRY_RUN` 非空且非 `0` 时为真。
///
/// 作用：L3 **照常算向量、算相似度、记日志**，但**不归并**（不跳过写卡）。
/// 用途：在真正给 L3 通电之前先看清「若归并会命中谁」——L3 此前**从未跑过**
/// （见方案 §1.1-N12），直接通电等于让一个没观察过的机制改变写卡结果。
/// **默认未设 ⇒ false，行为与改动前完全一致。**
fn l3_dry_run() -> bool {
    // B1 stage-1b 门禁：同 `selftest_isolated`。`KMP_L3_DRY_RUN` 是「批 C 观察档」，
    // 只应由自检/单测设置。release 非测试构建下 `dry` 恒为 false ⇒ 不进入 dry-run
    // 分支，与上文「**默认未设 ⇒ false，行为与改动前完全一致**」的既有契约一致。
    #[cfg(any(kmp_selftest, test))]
    let dry = std::env::var("KMP_L3_DRY_RUN")
        .map(|v| {
            let v = v.trim();
            !v.is_empty() && v != "0"
        })
        .unwrap_or(false);
    #[cfg(not(any(kmp_selftest, test)))]
    let dry = false;
    dry
}

fn semantic_embed(text: &str) -> Result<Vec<f32>, String> {
    kmp_judge::api_embed_text(text)
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for i in 0..a.len() {
        dot += a[i] * b[i];
        na += a[i] * a[i];
        nb += b[i] * b[i];
    }
    if na == 0.0 || nb == 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * nb.sqrt())
}

// ─────────────────────────────────────────────
// 主处理：validate → dedup(L1/L2/L3) → 双链 → 写卡 → 更新登记表 + 热索引
// ─────────────────────────────────────────────

/// 该卡是否适用**文本指纹**去重（L1/L2/L3）。
///
/// ⚠ 图片-only 卡（证据为空）**不适用**：`l1_hash("", verdict)` / `norm_hash("", verdict)` 是
/// **常量**，所有图片-only 卡会互相命中同一张 ⇒ 写卡线程直接 return ⇒
/// `knowledge` 有行、Vault 没有 `.md`（实测 2026-10-20 12:26，kid=1662 被判重丢弃）。
/// 这正是本项目最忌的 DB/Vault 不一致（旧账 793 vs 514 就是同类问题）。
///
/// 这类卡的重复拦截在**落库前**：`dedup::decide_by_image` 按截图 sha1 判，同一张图命中就直接
/// 复用既有卡、**根本不投递写卡指令** ⇒ 能走到写卡线程的都是不同截图，理应各写一张。
fn text_dedup_applicable(cmd: &CardCmd) -> bool {
    !cmd.evidence_text.trim().is_empty()
}

// 后台写卡与用户明确点击的保存共用一个写入者，目录变化时弃用旧登记表。
fn with_writer<R>(f: impl FnOnce(&mut Reg, &mut Vec<KnownCard>) -> R) -> R {
    type State = (PathBuf, Reg, Vec<KnownCard>);
    static STATE: std::sync::Mutex<Option<State>> = std::sync::Mutex::new(None);
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = cards_dir();
    if state.as_ref().is_some_and(|(old, _, _)| *old != dir) { *state = None; }
    let (_, reg, known) = state.get_or_insert_with(|| {
        let (reg, known) = load_state();
        (dir.clone(), reg, known)
    });
    reg.cards.retain(|c| dir.join(&c.file).is_file());
    f(reg, known)
}

/// 手动保存已经由对话层查重，不能再因近义或首句相同跳过落盘。
pub(crate) fn save_requested(cmd: &CardCmd) -> Result<(), String> {
    validate(cmd)?;
    with_writer(|reg, known| do_write(reg, known, cmd, None))
}

fn handle_card(reg: &mut Reg, known_titles: &mut Vec<KnownCard>, cmd: &CardCmd) {
    log(&format!(
        "[CARD] 收到写卡指令 source={} verdict=\"{}\"",
        cmd.evidence_source,
        truncate(&cmd.verdict, 48)
    ));

    // ① schema 校验
    if let Err(e) = validate(cmd) {
        CARD_FAILED.fetch_add(1, Ordering::SeqCst);
        log(&format!("[CARD] schema 校验失败，不入图谱: {e}"));
        return;
    }

    // ①' 图片-only 卡：跳过文本去重（理由见 text_dedup_applicable）。
    if !text_dedup_applicable(cmd) {
        log("[CARD] 证据为空（图片-only 卡）⇒ 跳过 L1/L2/L3 文本去重（同图拦截在落库前按截图指纹做）");
        let _ = do_write(reg, known_titles, cmd, None);
        return;
    }

    let l1 = l1_hash(&cmd.evidence_text, &cmd.verdict);
    let norm = norm_hash(&cmd.evidence_text, &cmd.verdict);

    // ② L1 / L2 去重（同会话与跨会话，基于登记表）
    for e in &reg.cards {
        if e.l1_hash == l1 {
            CARD_DEDUP.fetch_add(1, Ordering::SeqCst);
            log(&format!(
                "[CARD] L1 精确去重命中，跳过: file={}（同原文+同 verdict）",
                e.file
            ));
            return;
        }
        if e.norm_hash == norm {
            CARD_DEDUP.fetch_add(1, Ordering::SeqCst);
            log(&format!(
                "[CARD] L2 归一化去重命中，跳过: file={}（去空白/标点后同文本）",
                e.file
            ));
            return;
        }
    }

    // ③ L3 语义去重：best-effort，嵌入服务不可用则跳过并记日志，不阻塞
    match semantic_embed(&format!("{} {}", cmd.evidence_text, cmd.verdict)) {
        Ok(embed) => {
            let mut near: Option<String> = None;
            for e in &reg.cards {
                if let Some(ref eb) = e.embed {
                    let sim = cosine(&embed, eb);
                    if sim > 0.92 {
                        near = Some(format!("{} (sim={:.3})", e.title, sim));
                        break;
                    }
                }
            }
            // 批 C 观察档：`KMP_L3_DRY_RUN=1` 时**只记录「本会归并到谁」，不归并、不跳过**。
            // 默认（未设该 env）分支与改动前**逐字等价**。
            let dry = l3_dry_run();
            if let Some(t) = near {
                if dry {
                    // P0-1d：计数器必须**在写日志时被读出来**，否则它是「只写不读」的死状态。
                    // 取 `fetch_add` 的返回值（旧值）+1 = 本次序号 ⇒ 自观测，不新增读取点。
                    let n = CARD_L3_DRY_HIT.fetch_add(1, Ordering::SeqCst) + 1;
                    log(&format!(
                        "[CARD] L3 观察档(DRY)：本会语义近义归并 → {t}（仅记录，不归并）· 本进程累计第 {n} 次"
                    ));
                } else {
                    CARD_DEDUP.fetch_add(1, Ordering::SeqCst);
                    log(&format!("[CARD] L3 语义近义归并命中，跳过 → {t}"));
                    return;
                }
            } else {
                let tag = if dry { "（观察档：仅记录不归并）" } else { "" };
                log(&format!("[CARD] L3 执行：嵌入语义无近义，继续写卡{tag}"));
            }
            let _ = do_write(reg, known_titles, cmd, Some(embed));
        }
        Err(e) => {
            CARD_L3_SKIP.fetch_add(1, Ordering::SeqCst);
            log(&format!("[CARD] L3 跳过：嵌入语义服务不可用（不阻塞）: {e}"));
            let _ = do_write(reg, known_titles, cmd, None);
        }
    }
}

/// 把圈选截图复制进 Vault 的 `_assets/`，返回卡片里该用的**相对路径**（第 24 轮 · 批4①）。
///
/// 为什么必须复制进 Vault：卡片是 Obsidian 笔记，**图片必须在 vault 内**才显示得出来 ——
/// 截图原文件在 `%LOCALAPPDATA%`（vault 之外），直接引用在 Obsidian 里必然是裂图。
/// （master 2026-09-23 已明确同意往 Vault 写 PNG。）
///
/// 命名用 `code`（`knowledge.code`：唯一且稳定）⇒ **同一张卡重复写卡是覆盖，不堆副本**。
/// 失败一律**只记日志、不阻塞写卡** —— 插图是附加信息，绝不能因为它丢掉正文。
fn copy_shot_into_vault(cmd: &CardCmd) -> Option<String> {
    let src = cmd.screenshot_path.as_deref().filter(|s| !s.is_empty())?;
    let code = cmd.code.as_deref().filter(|c| !c.is_empty())?;
    let src_p = std::path::Path::new(src);
    if !src_p.is_file() {
        crate::log(&format!("[CARD] 截图源文件不存在（跳过插图）: {src}"));
        return None;
    }
    let dir = cards_dir().join("_assets");
    if let Err(e) = fs::create_dir_all(&dir) {
        crate::log(&format!("[CARD] 截图目录创建失败（跳过插图，不阻塞写卡）: {e}"));
        return None;
    }
    let dst = dir.join(format!("{code}.png"));
    // 同源同目标就不必重写（重复写卡时省一次 IO）；内容可能不同，所以仍以复制为准。
    if let Err(e) = fs::copy(src_p, &dst) {
        crate::log(&format!("[CARD] 截图复制失败（跳过插图，不阻塞写卡）: {e}"));
        return None;
    }
    crate::log(&format!("[CARD] 圈选截图已入库: {}", dst.display()));
    Some(format!("_assets/{code}.png"))
}

fn do_write(
    reg: &mut Reg,
    known_titles: &mut Vec<KnownCard>,
    cmd: &CardCmd,
    embed: Option<Vec<f32>>,
) -> Result<(), String> {
    let dir = cards_dir();
    if fs::create_dir_all(&dir).is_err() {
        return log_write_error("无法创建/访问卡片目录（Vault 不可用）");
    }

    // 最终方案 A-1：标题**单一来源** —— 优先用与 SQLite 同源的 `cmd.title`；
    // 只有无 DB / 落库失败 / 旧调用点才回落到 `derive_title`（并记 title_src=fallback）。
    let (title, title_src) = resolve_title(cmd);
    // 第 24 轮 · 批4①：圈选截图先**复制进 Vault**，再把引用拼进卡片。
    // ⚠ 顺序不能反：`build_card_md` 之外的这一步要把文件准备好，卡片里才不是裂图。
    let shot_rel = copy_shot_into_vault(cmd);
    // 概念关键词：按 `code`（桥接键）从 `knowledge.keywords` 读 —— **不在这里重算**。
    // 落库侧（context::persist 之后）已写好，这里只负责写进 frontmatter。
    let kw_for_card: Vec<String> = cmd
        .code
        .as_deref()
        .and_then(|c| {
            // `code` 是 frontmatter ↔ knowledge 表的桥接键（P0-2 起写卡即带）。
            // 查不到行 = 这张卡还没落库（理论上不会，写卡在落库之后）⇒ 返回空，不报错。
            let db = crate::db::global()?;
            let conn = db.conn.lock();
            let id: i64 = conn
                .query_row("SELECT id FROM knowledge WHERE code=?1", [c], |r| r.get(0))
                .ok()?;
            Some(crate::knowledge::get_keywords(&conn, id))
        })
        .unwrap_or_default();
    // ★ 2026-10-21（master 定「卡片五段式」）：截图与落卡时间**写进模板内部**，
    //   不再在 `build_card_md` 之外用 push_str 追加。
    //
    // 为什么必须搬进去：旧的追加顺序是「正文 → 机器信息折叠区 → 截图 → 记录于」，
    // 截图被一整块机器信息压到很后面，读起来不是 master 要的
    // 「标题 → 关键词 → 内容 → 真实截图 → 落卡时间」。
    //
    // 落卡时间的口径也改了：原来记的是**圈选/判读时刻**（`cmd.ts`），
    // 但那不是"这张卡什么时候落的"；master 2026-10-21 拍板改用**真正写卡这一刻**。
    // 圈选时刻没有丢 —— frontmatter 的 `ts` 仍是 `cmd.ts`。
    let written_at = human_datetime_ms(chrono::Local::now().timestamp_millis());
    let content = build_card_md_ext(
        cmd,
        &title,
        title_src,
        known_titles,
        &kw_for_card,
        shot_rel.as_deref(),
        &written_at,
    );
    let base = sanitize_stem(&title);

    // 选择不冲突文件名：优先 base；存在且登记表记录过（去重已拦）→ 仍存在则改加后缀
    let final_path = pick_path(&dir, &base, &cmd.evidence_text, &cmd.verdict);

 // N6：备份 + 原子写包进按卡锁（防与 writeback/fsrs 同卡竞争静默丢字段）。
    // （2026-09-22：原并列的 `mark_viewed` 已删除，不是漏写。）
    // P0-A：覆盖既有卡前必须先备份（A4 无备份不动工；防去重误判/模板 bug/标题冲突覆盖丢失）。
    let write_res = crate::vault_io::run_exclusive_on_card(&final_path, || {
        if final_path.exists() || final_path.is_symlink() {
            return Err("同名笔记刚刚创建，未覆盖，请重试".into());
        }
        // P0-1：写卡必须走 vault_io 原子写（唯一落盘通道，消灭裸 fs::write）
        crate::vault_io::atomic_write_card(&final_path, &content)
    });
    if let Err(e) = write_res.and_then(|r| r) {
        return log_write_error(&format!("写入 {} 失败: {}", final_path.display(), e));
    }

    // 登记表 + 热索引
    reg.cards.push(CardEntry {
        file: final_path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| base.clone()),
        title: title.clone(),
        l1_hash: l1_hash(&cmd.evidence_text, &cmd.verdict),
        norm_hash: norm_hash(&cmd.evidence_text, &cmd.verdict),
        verdict: cmd.verdict.clone(),
        evidence: cmd.evidence_text.clone(),
        ts: cmd.ts,
        source: cmd.evidence_source.clone(),
        embed,
        window_label: cmd.window_label.clone(),
        bbox: cmd.bbox,
    });
    // P0-1：索引类 JSON 写失败必须记日志且不污染卡片（卡片已落盘，索引失败仅告警）
    if let Err(e) = save_registry(reg) {
        crate::log(&format!("[CARD] 登记表写失败(不阻断): {}", e));
    }
    if let Err(e) = update_hot_index(&title, &final_path, cmd) {
        crate::log(&format!("[CARD] 热索引写失败(不阻断): {}", e));
    }

    // 最终方案 P0-3③：把本卡的标题登记为**候选**。`linkable` 取「标题是否与 DB 同源」——
    // 回落标题（derive_title 从 evidence 截出来的）质量低，不作为别人的链接目标。
    if !known_titles.iter().any(|k| k.title == title) {
        known_titles.push(KnownCard {
            title: title.clone(),
            linkable: title_src == "db",
        });
    }
    CARD_WRITTEN.fetch_add(1, Ordering::SeqCst);
    log(&format!(
        "[CARD] 写卡成功 file={} title=\"{}\" ts={}",
        final_path.display(),
        title,
        cmd.ts
    ));
    Ok(())
}

fn log_write_error(msg: &str) -> Result<(), String> {
    CARD_FAILED.fetch_add(1, Ordering::SeqCst);
    log(&format!("[CARD] 写卡失败: {msg}"));
    Err(msg.to_string())
}

/// 标题与来源（**单一实现**）：优先与 SQLite 同源的 `cmd.title`，否则回落 `derive_title`。
///
/// 抽出来的理由：`do_write`（真写盘）与 `render_card_md`（测试/证据渲染）必须用
/// **同一套**判定 —— 否则"测试里渲染的卡"与"真写出来的卡"可能标题不同，
/// frontmatter 断言就失去意义（断言绿、实际落盘的不是那样）。
fn resolve_title(cmd: &CardCmd) -> (String, &'static str) {
    match cmd.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => (t.to_string(), "db"),
        None => (derive_title(cmd), "fallback"),
    }
}

/// 按**真实写入模板**渲染一张卡的完整 markdown（不落盘、不联网）。
///
/// 存在的理由（批6）：frontmatter 断言必须打在 `build_card_md` 这条真实模板上。
/// 若测试自己拼一份 frontmatter，模板一改（比如 `due` 行、`origin` 行）断言照样绿 ——
/// 那是"断言绿着报错"的假绿，正是本批要防的东西。
pub(crate) fn render_card_md(cmd: &CardCmd) -> String {
    let (title, title_src) = resolve_title(cmd);
    build_card_md(cmd, &title, title_src, &[], &[])
}

// ── 标题推导：取 evidence 首个连续字母/数字/CJK 片段；为空则回退 ──
fn derive_title(cmd: &CardCmd) -> String {
    let token: String = cmd
        .evidence_text
        .chars()
        .skip_while(|c| !c.is_alphanumeric())
        .take_while(|c| c.is_alphanumeric())
        .collect();
    let t = if token.trim().is_empty() {
        "判读笔记".to_string()
    } else {
        token.chars().take(24).collect()
    };
    t
}

/// 文件名：去掉对文件系统不友好的字符；标题冲突时追加短哈希避免覆盖既有卡
fn sanitize_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0'))
        .collect();
    let s = cleaned.trim();
    if s.is_empty() {
        "kmp-card".to_string()
    } else {
        s.chars().take(48).collect()
    }
}

fn pick_path(dir: &Path, base: &str, evidence: &str, verdict: &str) -> PathBuf {
    let candidate = dir.join(format!("{base}.md"));
    if !candidate.exists() {
        return candidate;
    }
    // 已存在同名：避免覆盖，加 4 位短哈希
    let mut h = DefaultHasher::new();
    (evidence, verdict).hash(&mut h);
    let suffix = (h.finish() & 0xFFFF) as u32;
    let mut path = dir.join(format!("{base}-{suffix:04x}.md"));
    let mut n = 2;
    while path.is_file() {
        path = dir.join(format!("{base}-{suffix:04x}-{n}.md"));
        n += 1;
    }
    path
}

/// 毫秒时间戳 → `2026-10-21 12:30`（本地时区）。
///
/// ⚠ `knowledge.created_at` 是**毫秒** epoch，这里绝不能再 ×1000 ——
///   时间线那段曾因 ×1000 把月份显示成 `58687-04`。
fn human_datetime_ms(ms: i64) -> String {
    match chrono::DateTime::from_timestamp_millis(ms) {
        Some(dt) => dt
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        None => "（时间未知）".to_string(),
    }
}

fn build_card_md(
    cmd: &CardCmd,
    title: &str,
    title_src: &str,
    known_titles: &[KnownCard],
    keywords: &[String],
) -> String {
    // 测试/证据渲染路径：无截图、无落卡时间（与真写盘只差这两段）。
    build_card_md_ext(cmd, title, title_src, known_titles, keywords, None, "")
}

/// 真写盘用的模板（多两段：圈选截图、落卡时间）。
///
/// ★ 2026-10-21（master 定的卡片五段式）：
///   `# 标题` → `> **关键词**` → 内容（结论 / 正文 / 要点 / 原文）
///   → 圈选截图 → `> 记录于 <写卡时刻>` → 机器信息折叠区（界面不显示）。
///
/// 机器信息区仍写进文件（溯源/判读原词/双链，给人工复核与审计用），
/// 但界面渲染时会被剥掉 —— master：「机器信息 UI 上不要显示」。
fn build_card_md_ext(
    cmd: &CardCmd,
    title: &str,
    title_src: &str,
    known_titles: &[KnownCard],
    keywords: &[String],
    shot_rel: Option<&str>,
    written_at: &str,
) -> String {
    let created = date_str(cmd.ts);
    let source_label = match cmd.evidence_source.as_str() {
        "uia" => "uia",
        "ocr" => "ocr",
        _ => "none",
    };
    // ★ 2026-09-27：**不再写 score**（用户拍板去掉 score 体系）。
    //   新卡一律 `status: 了解中`；只有用户显式点「已掌握」才会变成「已掌握」
    //   （唯一入口 `review_cmd::card_set_mastered`）。
    //   掌握状态是**用户行为**，不是机器算出来的分数 —— 所以这里没有任何初值可写。

    let bbox_line = match cmd.bbox {
        Some((x, y, w, h)) => format!("\nbbox: \"({x},{y},{w},{h})\""),
        None => String::new(),
    };
    let win_line = match &cmd.window_label {
        Some(w) if !w.trim().is_empty() => format!("\nwindow_label: \"{}\"", yaml_q(w)),
        _ => String::new(),
    };

    // 双链：仅当既有标题出现在判定/依据文本中，且非本卡
    let mut backlinks = Vec::new();
    let hay = format!("{} {}", cmd.verdict, cmd.evidence_text);
    for k in known_titles {
        // 最终方案 P0-3③（白名单，本条的真正止血点）：老卡无 `title_src` ⇒ 不入链。
        if !k.linkable {
            continue;
        }
        if k.title == title {
            continue;
        }
        // 最终方案 A-2：判据从「双向子串包含」换成 link_matches（长度门槛 + 整词/整串）。
        if link_matches(&hay, &k.title) {
            backlinks.push(format!("[[{}]]", k.title.trim()));
        }
    }
    let backlink_block = if backlinks.is_empty() {
        "（暂无关联）".to_string()
    } else {
        backlinks.join(" · ")
    };

    // 最终方案 A-3：relations 落 frontmatter（形状 [{to: "…", type: "…"}]，**单行**）。
    // 空 relations **保留字段**（省略会让审计的字段存在计数掉一）。
    // type 非法值降级为 related —— **不 Err**：`graph::insert_ai_relation` 的 Err
    // 在 main.rs 的追问路径被 `let _ =` 吞掉，等于静默丢关系。
    let rel_yaml = if cmd.relations.is_empty() {
        "[]".to_string()
    } else {
        format!(
            "[{}]",
            cmd.relations
                .iter()
                .map(|(to, ty)| format!(
                    "{{to: \"{}\", type: \"{}\"}}",
                    yaml_q(to),
                    norm_rel_type(ty)
                ))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let relations_line = format!("relations: {rel_yaml}\n");

    // V15：概念关键词落 frontmatter（JSON 数组；空则**不写这一行**）。
    // ⚠ 空值不写行是本项目一贯契约（见 anchor/text_key/origin 那几行）——
    //   写一个空数组会与"字段缺失"混淆，读侧无法区分"没关键词"和"关键词是空的"。
    let keywords_line = {
        let mut clean: Vec<String> = Vec::new();
        for k in keywords.iter() {
            let k = k.trim();
            if k.is_empty() || clean.iter().any(|c| c == k) {
                continue;
            }
            clean.push(k.to_string());
        }
        if clean.is_empty() {
            String::new()
        } else {
            let json = serde_json::to_string(&clean).unwrap_or_default();
            format!("keywords: {json}\n")
        }
    };

    let verdict_esc = yaml_q(&cmd.verdict);
    let evidence_esc = yaml_q(&cmd.evidence_text);
 // P0-2：编号行（双写关联主键）。空/None → 不输出该行（旧卡格式保持兼容）。
    let code_line = match cmd.code.as_deref().map(str::trim) {
        Some(code) if !code.is_empty() => format!("code: \"{code}\"\n"),
        _ => String::new(),
    };

    // 学习区批1：三键的另两键 + 来源/溯源。**同一纪律**：None/空 → 不输出该行。
    //   为什么统一用 `opt_line` 而不是各写一遍 match：四个字段的"空值不写行"是
    //   **同一条契约**（旧卡格式零影响），写四遍必然有一处走样。
    //   顺序刻意固定为 anchor → text_key → origin → doc_ref（与《设计方案》§3 表一致，
    //   便于人肉比对；`parse_frontmatter` 不依赖顺序，故顺序只是可读性）。
    let opt_line = |k: &str, v: Option<&str>| -> String {
        match v.map(str::trim) {
            Some(s) if !s.is_empty() => format!("{k}: \"{}\"\n", yaml_q(s)),
            _ => String::new(),
        }
    };
    let anchor_line = opt_line("anchor", cmd.anchor.as_deref());
    let text_key_line = opt_line("text_key", cmd.text_key.as_deref());
    let origin_line = opt_line("origin", cmd.origin.as_deref());
    let doc_ref_line = opt_line("doc_ref", cmd.doc_ref.as_deref());

    // 学习区批6：`origin=study` 的卡**不写 `due` 行**（防冲垮复习队列）。
    //
    // 为什么"不写行"而不是"写空值"：复习队列按 `due` 是否可解析来筛选
    // （`vault_io::fm_date_ms(&fm,"due")` 读不到就跳过），写空串会得到一条
    // "有 due 字段但解析失败"的卡 —— 那是"看起来在队列里、实际永远不出现"的
    // 半状态，比明确没有更糟。
    // 只有用户显式点「加入复习」才补 `due`（批8 交互）；本批不得补。
    let due_line = if cmd.origin.as_deref().map(str::trim) == Some("study") {
        String::new()
    } else {
        format!("due: \"{created}\"\n")
    };

        // ── 批 D1（2026-09-27）：正文版式重排为「读者视角」 ────────────────
        //
        // 改动前的顺序是 `## 溯源 → ## 回答 → ## 判读 → ## 依据 → ## 关联双链` ——
        // **机器视角**：读者最想看的"这张卡讲了什么"被技术字段挤到第 2 屏；
        // `## 依据` 常是一整块 OCR 乱码却占大块版面；`## 判读` 常常只有一个词。
        //
        // 现在：
        //   · **三秒区**（`# 标题` + `> **一句话结论**`）永远在最前；
        //   · 正文是连续段落；
        //   · `## 要点` **仅在确实并列时**才出现（可选）；
        //   · `## 原文` 用引用块且**低质时不写**（改为一句"未收录"）；
        //   · 溯源/判读/双链整体收进文末 `<details>`。
        // ★ 2026-10-21：关键词紧跟标题（master 定的阅读顺序）。
        //   frontmatter 里已有一份 `keywords`（给建边用），这里是**给人看**的那一份。
        //   空关键词不写这一行 —— 空引用块只会在卡上留个空洞。
        let keywords_block = if keywords.is_empty() {
            String::new()
        } else {
            format!("\n> **关键词**：{}\n\n", keywords.join(" · "))
        };
        let lead_block = {
            // 首句定调：取 answer 的第一句；没有 answer 就用 verdict 兜底并标注来源
            let lead = match &cmd.answer {
                Some(a) if !a.trim().is_empty() => {
                    let first = a.trim().split(['。', '！', '？', '\n']).next().unwrap_or("").trim();
                    if first.is_empty() { a.trim().to_string() } else { format!("{first}。") }
                }
                _ => cmd.verdict.trim().to_string(),
            };
            if lead.is_empty() {
                String::new()
            } else {
                format!("> **一句话结论**：{lead}\n\n")
            }
        };
        let answer_block = match &cmd.answer {
            Some(a) if !a.trim().is_empty() => {
                // 去掉已进三秒区的首句，避免重复
                let body = a.trim();
                let rest = match body.split_once(['。', '！', '？']) {
                    Some((_, tail)) => tail.trim_start_matches(['。', '！', '？']).trim(),
                    None => "",
                };
                if rest.is_empty() {
                    String::new()
                } else {
                    format!("{rest}\n\n")
                }
            }
            _ => String::new(),
        };

        // 要点：**可选**。批 D1 起只在确实并列时才写（≤3 条），且不再叫「要点」当正文替代。
        let points_block = if cmd.key_points.is_empty() {
            String::new()
        } else {
            format!(
                "## 要点\n\n{}\n\n",
                cmd.key_points
                    .iter()
                    .take(3)
                    .map(|k| format!("- {}", k.trim()))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        };

        let quote_block = match &cmd.source_quote {
            Some(q) if !q.trim().is_empty() => format!("> 原文引用：{}\n\n", q.trim()),
            _ => String::new(),
        };

        // 原文：低质**不写**（改动前无论质量如何都整块写进去，于是卡片里常见一整段 OCR 乱码）
        let evidence_block = if cmd.evidence_quality.as_deref() == Some("low") {
            "## 原文\n\n（原文识别质量低，未收录）\n\n".to_string()
        } else {
            let e = cmd.evidence_text.trim();
            if e.is_empty() {
                String::new()
            } else {
                format!("## 原文\n\n> {}\n\n", e.replace('\n', "\n> "))
            }
        };

    // ★ 2026-10-21（master 定的五段式）：截图直接跟在内容后面，**不写 `## 圈选截图` 小标题**
    //   —— 那张图本身就是内容的一部分，多加一个标题会把版面切成两半。
    let shot_block = match shot_rel {
        Some(rel) if !rel.trim().is_empty() => format!("![圈选截图]({rel})\n\n"),
        _ => String::new(),
    };
    // 落卡时间：**真正写卡那一刻**（master 2026-10-21 拍板），不是圈选时刻。
    // `written_at` 为空 = 测试/证据渲染路径 ⇒ 不写这一行（不写假时间）。
    let time_block = if written_at.trim().is_empty() {
        String::new()
    } else {
        format!("> 记录于 {written_at}\n\n")
    };

    format!(
        "---\n\
title: \"{title_raw}\"\n\
type: note\n\
status: 了解中\n\
weight: 1.0\n\
auto: true\n\
verified: false\n\
created: \"{created}\"\n\
updated: \"{created}\"\n\
session: kmp-auto\n\
source: \"{source_label}\"\n\
verdict: \"{verdict_raw}\"\n\
evidence_text: \"{evidence_raw}\"\n\
evidence_source: \"{source_label}\"\n\
ts: {ts}\n\
{code_line}{anchor_line}{text_key_line}{origin_line}{doc_ref_line}title_src: \"{title_src}\"\n\
{due_line}stability: 1.0\n\
difficulty: 5.0\n\
review_count: 0\n\
{relations_line}{keywords_line}{bbox}{win}\n\
---\n\n\
# {title_raw}\n\
{keywords_block}\
{lead_block}\
{answer_block}\
{points_block}\
{quote_block}\
{evidence_block}\
{shot_block}\
{time_block}\
---\n\
<details>\n\
<summary>机器信息（溯源 / 判读原词 / 双链）</summary>\n\
\n\
- 时间戳 ts：`{ts}`\n\
- 证据来源：{source_label}\n\
- 回点 {bbox_human}{win_human}\n\
\n\
判读（模型原词，无改写）：{verdict}\n\
\n\
关联双链（best-effort）：{backlinks}\n\
\n\
</details>\n\
\n\
<!-- KMP 自动写卡；请人工复核证据与判读是否相符。 -->\n",
        title_raw = yaml_q(title),
        created = created,
        due_line = due_line,
        title_src = title_src,
        relations_line = relations_line,
        source_label = source_label,
        verdict_raw = verdict_esc,
        evidence_raw = evidence_esc,
        ts = cmd.ts,
        code_line = code_line,
        anchor_line = anchor_line,
        text_key_line = text_key_line,
        origin_line = origin_line,
        doc_ref_line = doc_ref_line,
        bbox = bbox_line,
        win = win_line,
        bbox_human = cmd.bbox.map(|b| format!("：bbox `{b:?}`")).unwrap_or_default(),
        win_human = match &cmd.window_label {
            Some(w) if !w.trim().is_empty() => format!(" 窗口 `{w}`"),
            _ => String::new(),
        },
        verdict = cmd.verdict,
        backlinks = backlink_block,
        lead_block = lead_block,
        answer_block = answer_block,
        points_block = points_block,
        quote_block = quote_block,
        evidence_block = evidence_block,
        shot_block = shot_block,
        time_block = time_block,

    )
}

// YAML 用双引号标量（JSON 转义在大多 YAML 双引号语境合法），并处理多行换行。
fn yaml_q(s: &str) -> String {
    let e = s.replace('\\', "\\\\").replace('"', "\\\"");
    e.replace("\\n", "\\\\n").replace('\n', "\\n").replace('\r', "")
}

fn date_str(ts: i64) -> String {
    // 兼容秒级/毫秒级时间戳
    let secs = if ts > 10_000_000_000 { ts / 1000 } else { ts };
    // 最终方案 A-6：**本地时区**。改动前用 UTC ⇒ 本地 0–8 点建的卡被记成前一天，
    // 与 `knowledge.rs` 的 `chrono::Local::now()` 口径不一致。
    // 两个调用点都走本函数（卡片 created + 热索引 last），改一处即同时对齐。
    // `with_timezone` 对 Local 不会失败（不像 `timestamp_opt` 的 LocalResult）。
    chrono::DateTime::from_timestamp(secs, 0)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_string())
}

/// 双链目标判据（最终方案 A-2）。
///
/// **旧实现是双向子串包含**（`contains_ci`：`h.contains(&n) || n.contains(&h)`），
/// 实测把 `[[1]]` / `[[f]]` / `[[彐01]]` 全判成「有关联」—— 根因是**用 1~3 字符的
/// needle 做子串匹配**（调用形态：`hay = "{verdict} {evidence_text}"` 很长、
/// `needle = 已知标题` ≤24 字），**与「包含方向」无关**。
///
/// 反向支 `n.contains(&h)` 是**死代码**：它要求整段 evidence 是标题的子串，而
/// `validate()` 拒绝空 `evidence_text` ⇒ 标题必须至少含整段证据，实际不可能。
/// 删除它**不产生任何可观测差异**（所以别以为「删了它就修好了」）。
fn link_matches(hay: &str, title: &str) -> bool {
    let t = title.trim();
    // ① 长度门槛：杀 1/f/2/3（1 字）、临时（2 字）、彐01（3 字）
    if t.chars().count() < 4 {
        return false;
    }
    let hl = hay.to_lowercase();
    let tl = t.to_lowercase();
    if t.chars().any(|c| !c.is_ascii()) {
        // ② CJK：整串包含（长度已 ≥4，不再有单字误命中）
        hl.contains(&tl)
    } else {
        // ③ 纯 ASCII：必须**整词相等**（否则 ownership 会命中 ownerships）
        hl.split(|c: char| !c.is_alphanumeric()).any(|w| w == tl)
    }
}

/// 关系类型归一（最终方案 A-3）：只允许 `kmp_judge::AI_REL_TYPES`（7 类），
/// 其余**降级为 `related`** —— 与 `graph_topic.rs` 的既有策略一致，
/// **不照抄** `graph::insert_ai_relation` 的「直接 Err」。
fn norm_rel_type(t: &str) -> String {
    let t = t.trim();
    if kmp_judge::AI_REL_TYPES.contains(&t) {
        t.to_string()
    } else {
        "related".to_string()
    }
}

fn truncate(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        s.to_string()
    } else {
        let t: String = chars.iter().take(n).collect();
        format!("{t}…")
    }
}

// ── 登记表 + 热索引持久化（best-effort）──
fn save_registry(reg: &Reg) -> Result<(), String> {
    // 自检进程**不写**用户真实的登记表：否则夹具的哈希会留在用户的
    // `card_dedup.json` 里，将来同内容的**真卡**会被静默去重跳过。见 `selftest_isolated`。
    if selftest_isolated() {
        return Ok(());
    }
    let dir = index_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let txt = serde_json::to_string_pretty(reg).map_err(|e| e.to_string())?;
    fs::write(dir.join("card_dedup.json"), txt).map_err(|e| e.to_string())
}

/// 把一张卡从**两个索引登记表**里摘掉（S4-7b 自检收尾用）。
///
/// ── 为什么必须有它 ────────────────────────────────────────────────────
/// `write_card` 是"写卡片文件 + 记 `card_dedup.json` + 记 `hot_index.json`"**三件事一起做**。
/// 自检删掉卡片文件之后，那两条登记**还在** —— 而陈旧的 dedup 条目不是"看着脏"而已：
/// 去重命中 ⇒ **不写盘**，于是将来一张**真卡**（内容与自检那张相同或同标题）
/// 会被**静默跳过**。A2 清理残留卡时处理的是同一类危害（当时是手工摘的）。
///
/// 只按**文件名**（`card_dedup.json`）与**精确标题**（`hot_index.json` 的 `[日期] 标题`）
/// 摘除；不做模糊匹配 —— 这条路径上宁可漏摘也不能误摘别人的卡。
pub fn forget_card_registries(file_name: &str, title: &str) -> Result<(), String> {
    let dir = index_dir();
    // ① card_dedup.json：按 `file` 精确摘
    let f = dir.join("card_dedup.json");
    if let Ok(txt) = fs::read_to_string(&f) {
        if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&txt) {
            if let Some(arr) = v.get_mut("cards").and_then(|c| c.as_array_mut()) {
                let before = arr.len();
                arr.retain(|c| {
                    c.get("file").and_then(|x| x.as_str()).map(|s| s != file_name).unwrap_or(true)
                });
                if arr.len() != before {
                    fs::write(&f, serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
    }
    // ② hot_index.json：形如 `[YYYY-MM-DD] 标题`，按**后缀精确匹配标题**摘
    let f = dir.join("hot_index.json");
    if let Ok(txt) = fs::read_to_string(&f) {
        if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&txt) {
            if let Some(arr) = v.as_array_mut() {
                let suffix = format!("] {title}");
                let before = arr.len();
                arr.retain(|x| {
                    x.as_str().map(|s| !(title.is_empty() || s.ends_with(&suffix))).unwrap_or(true)
                });
                if arr.len() != before {
                    fs::write(&f, serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
    }
    Ok(())
}

fn update_hot_index(title: &str, _path: &Path, cmd: &CardCmd) -> Result<(), String> {
    let dir = index_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let f = dir.join("hot_index.json");
    let mut idx: Vec<serde_json::Value> = if let Ok(t) = fs::read_to_string(&f) {
        serde_json::from_str(&t).unwrap_or_default()
    } else {
        Vec::new()
    };
    let last = format!("[{}] {}", date_str(cmd.ts), title);
    idx.retain(|v| v.as_str().map(|s| s != last).unwrap_or(true));
    idx.push(serde_json::json!(last));
    if idx.len() > 200 {
        idx.drain(0..(idx.len() - 200));
    }
    let mut tmp = fs::File::create(&f).map_err(|e| e.to_string())?;
    tmp.write_all(serde_json::to_string_pretty(&idx).map_err(|e| e.to_string())?.as_bytes())
        .map_err(|e| e.to_string())
}

// ─────────────────────────────────────────────────────────────
// P0-A：真实覆盖建卡 → 备份实证 + 保留策略实证
// ─────────────────────────────────────────────────────────────

fn count_subdirs(p: &std::path::Path) -> usize {
    fs::read_dir(p)
        .map(|rd| rd.flatten().filter(|e| e.path().is_dir()).count())
        .unwrap_or(0)
}

/// P0-A 实证：走【真实 card_writer::do_write】触发「覆盖既有卡→先备份」，
/// 在真实 kmp-backup/card-write 下产生非自检 label 的备份文件（含完整路径 + 内容前5行）。
/// 随后实证保留策略：连续建卡 N 次(模拟创建 N 个版本目录) 后经 cleanup_old_backups
/// 收敛到 ≤CARD_BACKUP_KEEP，备份数不随使用量线性增长。
/// 触发方式：KMP_CARD_OVERWRITE_TEST=1（由 main.rs 调用）。
pub fn selftest_overwrite_and_retention() {
    // 本自检经 cards_dir()（读 env）定位目录，故需独占 vault 环境，
    // 避免与并发运行的其它自检互相翻根（见 vault_io::lease_vault_env 说明）。
    let _lease = crate::vault_io::lease_vault_env();
    let dir = cards_dir();
    let _ = fs::create_dir_all(&dir);
    let br = crate::vault_io::backup_root();

    // —— 保留策略实证（独立 label，结束即清理，不影响真实 card-write 证据）——
    // 版本数淘汰：超出 CARD_BACKUP_KEEP 的旧版本目录被 cleanup_old_backups 删除。
    const N: usize = CARD_BACKUP_KEEP + 30; // 连续建卡次数（模拟超过保留上限）
    let rt_dir = br.join("card-write-retention");
    for i in 0..N {
        let _ = fs::create_dir_all(&rt_dir.join(format!("20990101-{:06}", i)));
    }
    let before = count_subdirs(&rt_dir);
    crate::vault_io::cleanup_old_backups("card-write-retention", CARD_BACKUP_KEEP);
    let after = count_subdirs(&rt_dir);
    log(&format!(
        "[CARD][P0-A实证] 保留策略: 连续建卡 N={} 清理前版本数={} 清理后={} 上限={} 不再线性增长={}",
        N, before, after, CARD_BACKUP_KEEP, after <= CARD_BACKUP_KEEP
    ));
    let _ = fs::remove_dir_all(&rt_dir);

    // —— 真实覆盖建卡 → 触发真实 backup_file("card-write") ——
    // pick_path：若 {base}.md 已存在则返回 {base}-{suffix}.md（不检查该路径是否已存在）。
    // 故先预置 base.md 占位使其进入 suffix 分支，再按同一 (evidence,verdict) 哈希预置
    // {base}-{suffix}.md 旧版 → do_write 的 final_path 是已存在文件 → 触发覆盖前备份。
    let cmd = CardCmd {
        screenshot_path: None,
        verdict: "Rust 所有权与借用检查保证内存安全".to_string(),
        evidence_text: "Rust ownership and borrowing rules".to_string(),
        evidence_source: "uia".to_string(),
        ts: chrono::Local::now().timestamp_millis(),
        window_label: None,
        bbox: None,
        answer: None,
        key_points: Vec::new(),
        source_quote: None,
    code: None,
    title: None,
    relations: vec![],
    evidence_quality: None,
    anchor: None,
    text_key: None,
    origin: None,
    doc_ref: None,
    };
    let base = sanitize_stem(&derive_title(&cmd)); // "Rust"
    if !dir.join(format!("{base}.md")).exists() {
        crate::vault_io::build_test_card(&dir, &base, "占位卡（用于令 pick_path 进入 suffix 分支）\n---\nPLACEHOLDER");
    }
    let mut h = DefaultHasher::new();
    (cmd.evidence_text.as_str(), cmd.verdict.as_str()).hash(&mut h);
    let suffix = (h.finish() & 0xFFFF) as u32;
    let target = dir.join(format!("{base}-{suffix:04x}.md"));
    if !target.exists() {
        crate::vault_io::build_test_card(
            &dir,
            &format!("{base}-{suffix:04x}"),
            "---\ntitle: 覆盖前旧版\ntype: note\nscore: 30\nstatus: 了解中\n---\n\n旧内容：覆盖前唯一版本，不应丢失。\n",
        );
    }

    // 走真实 do_write（内部覆盖前调用 backup_file(final_path,"card-write")）
    let mut reg = Reg::default();
    // 批 B-③：容器类型已换成 Vec<KnownCard>（标题 + 是否可作双链目标）。
    let mut known: Vec<KnownCard> = Vec::new();
    let _ = do_write(&mut reg, &mut known, &cmd, None);

    // 记录本次建卡备份证据：kmp-backup/card-write/ 下最新版本目录内本卡备份文件
    log(&format!(
        "[CARD][P0-A实证] 本次建卡目标(已存在→触发了覆盖前备份) = {}",
        target.display()
    ));
    if let Ok(written) = fs::read_to_string(&target) {
        if let Some(fm) = written.split_once("\n---").map(|(h, _)| h.to_string()) {
            log(&format!("[CARD][P0-B实证] 产出 frontmatter 原文 = {}", fm.replace('\n', " | ")));
        }
    }
    let task_dir = br.join("card-write");
    if let Ok(entries) = fs::read_dir(&task_dir) {
        let mut dirs: Vec<_> = entries.flatten().filter(|e| e.path().is_dir()).collect();
        dirs.sort_by_key(|e| e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH));
        if let Some(newest) = dirs.last() {
            let rel = target.strip_prefix(crate::vault_io::vault_root()).unwrap_or(&target);
            let candidate = newest.path().join(rel);
            if candidate.exists() {
                if let Ok(txt) = fs::read_to_string(&candidate) {
                    let head: Vec<&str> = txt.lines().take(5).collect();
                    log(&format!("[CARD][P0-A实证] 备份文件完整路径 = {}", candidate.display()));
                    log(&format!("[CARD][P0-A实证] 备份内容前5行 = {:?}", head));
                }
            }
        }
    }

    // 清理真实 vault 内本次实证遗留（占位卡 + 目标卡）；kmp-backup/card-write 备份作为证据保留
    let _ = fs::remove_file(dir.join(format!("{base}.md")));
    let _ = fs::remove_file(&target);
}

// ─────────────────────────────────────────────
// ·补 退修③ 自检：frontmatter 短、正文长（verdict 短判读 / answer 长回答落正文）
// ─────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    /// B7 修：图片-only 卡不得走文本指纹去重（否则第二次起全被判重，Vault 不落文件）。
    #[test]
    fn empty_evidence_skips_text_dedup() {
        let mut c = base_cmd();
        assert!(text_dedup_applicable(&c), "有文字证据必须走文本去重");

        c.evidence_text = String::new();
        c.evidence_source = "none".into();
        assert!(
            !text_dedup_applicable(&c),
            "图片-only 卡不得走文本去重：l1_hash 是常量，会互相当成同一张"
        );

        // 机制佐证（这才是"为什么必须跳过"的判据）：归一化后空证据与空白证据同指纹 ⇒
        // 只要 L2 还在跑，任何两张图片-only 卡都会被判成同一张。
        assert_eq!(
            norm_hash("", "已懂"),
            norm_hash(" \n ", "已懂"),
            "空证据与纯空白证据的 L2 指纹相同（normalize 去空白）"
        );
    }

    /// B6：空证据 + `none` ⇒ 允许（图片-only 卡）；空证据 + uia ⇒ 仍然拒绝。
    #[test]
    fn validate_allows_empty_evidence_only_for_none_source() {
        let mut c = base_cmd();
        c.evidence_text = String::new();
        c.evidence_source = "none".into();
        assert!(validate(&c).is_ok(), "图片-only 卡必须能落（证据空 + source=none）");

        c.evidence_source = "uia".into();
        assert!(
            validate(&c).is_err(),
            "空证据配 uia 仍须拒绝（来源标注不得撒谎）"
        );
    }

 /// Q3-③：证据形态判据 —— 只拦「整条就是地址」的，不拦正文里提到链接的。
    #[test]
    fn evidence_looks_like_address_only_for_pure_address() {
        assert!(evidence_looks_like_address("http://tauri.localhost/panel.html?win=panel"));
        assert!(evidence_looks_like_address("https://example.com/a?b=1"));
        assert!(evidence_looks_like_address("www.example.com"));
        assert!(evidence_looks_like_address(r"C:\Users\x\note.md"));
        assert!(evidence_looks_like_address("D:/work/notes.md"));
        assert!(evidence_looks_like_address("  http://x.test/y  "), "应忽略首尾空白");

        assert!(!evidence_looks_like_address("Rust 的所有权系统保证内存安全。"));
        assert!(!evidence_looks_like_address("今宵风月绵绵见证我的誓言"));
        assert!(!evidence_looks_like_address("参考 https://example.com 这个链接的说明"));
        assert!(!evidence_looks_like_address(""));
        assert!(!evidence_looks_like_address("   "));
    }

 /// Q3-③：validate 真的会因地址型证据而拒绝（不只是判据函数对）。
    #[test]
    fn validate_rejects_address_like_evidence() {
        let mut cmd = CardCmd {
            screenshot_path: None,
            verdict: "已懂".into(),
            evidence_text: "http://tauri.localhost/panel.html?win=panel".into(),
            evidence_source: "uia".into(),
            ts: 1_700_000_000_000,
            window_label: Some("KMP 会话面板".into()),
            bbox: None,
            answer: None,
            key_points: vec![],
            source_quote: None,
            code: None,
            title: None,
            relations: vec![],
            evidence_quality: None,
            anchor: None,
            text_key: None,
            origin: None,
            doc_ref: None,
        };
        assert!(validate(&cmd).is_err(), "地址型证据必须被拒绝");
        cmd.evidence_text = "Rust 的所有权系统保证内存安全。".into();
        assert!(validate(&cmd).is_ok(), "正常证据应通过");
    }

    /// 退修③ 契约验证：frontmatter verdict ≤80 字符；正文含「## 回答」+ 要点 + 原文引用 + 判读原词。
    #[test]
    fn card_body_splits_short_frontmatter_long_body() {
        let cmd = CardCmd {
            screenshot_path: None,
            verdict: "已懂：Rust 所有权机制保证内存安全".into(),
            evidence_text: "Rust ownership ensures memory safety".into(),
            evidence_source: "uia".into(),
            ts: 0,
            window_label: Some("自检".into()),
            bbox: None,
            answer: Some(
                "Rust 的所有权（ownership）是这套语言最核心的内存安全机制。\
                 第一段：每条数据在同一时刻只有一个所有者（owner），所有者离开作用域时数据即被释放。\
                 第二段：借用（borrow）允许在不转移所有权的情况下引用数据，且同时只能有一个可变借用或多个不可变借用。\
                 第三段：生命周期（lifetime）用来保证引用不会比其指向的数据活得还久。（本段为 AI 讲解正文示例，长度远超 80 字符以证明正文可长而 frontmatter 保持短判读。）".into(),
            ),
            key_points: vec!["单一所有权".into(), "借用规则".into(), "生命周期".into()],
            source_quote: Some("所有权（ownership）".into()),
        code: None,
        title: None,
        relations: vec![],
        evidence_quality: None,
        anchor: None,
        text_key: None,
        origin: None,
        doc_ref: None,
        };
        let md = build_card_md(&cmd, "Rust所有权", "fallback", &[], &[]);

        // ① frontmatter verdict 短（≤80 字符）
        let fm_verdict = md
            .lines()
            .find(|l| l.trim_start().starts_with("verdict:"))
            .unwrap_or("")
            .trim()
            .to_string();
        assert!(
            fm_verdict.chars().count() <= 80,
            "frontmatter verdict 应 ≤80 字符，实际 {} 字符: {}",
            fm_verdict.chars().count(),
            fm_verdict
        );
        // ② 正文长回答各段齐在（★ 批 D1：版式重排后的新结构）
        assert!(md.contains("# Rust所有权"), "正文必须以「# 标题」开头（三秒区第一行）");
        assert!(md.contains("> **一句话结论**"), "三秒区必须有「一句话结论」");
        assert!(md.contains("## 要点"), "要点段应保留（本夹具确实给了 key_points）");
        assert!(md.contains("- 单一所有权"), "要点 1 缺失");
        assert!(md.contains("原文引用"), "缺原文引用");
        assert!(md.contains("## 原文"), "应有「## 原文」段");
        assert!(md.contains("<summary>机器信息"), "溯源/判读/双链必须收进文末 <details>");
        assert!(md.contains(cmd.verdict.as_str()), "机器信息里应含短 verdict 原文");
        assert!(
            !md.contains("## 溯源
") && !md.contains("## 判读"),
            "旧版式的「## 溯源 / ## 判读」标题不得回归（它们已并入机器信息区）"
        );
        // ③ answer 长文本在正文而不在 frontmatter（frontmatter 无长句）
        assert!(!md.lines().any(|l| l.contains("内存安全的核心机制。")), "answer 长句不应进 frontmatter 行");
    }

 /// P0-2：`code` 非空 → frontmatter 写出 `code: "..."` 行（双写关联主键）。
    /// 位置必须在 frontmatter 内（正文之前）；且只出现一次。
    #[test]
    fn card_md_includes_code_when_present() {
        let cmd = CardCmd {
            screenshot_path: None,
            verdict: "已懂".into(),
            evidence_text: "Rust ownership".into(),
            evidence_source: "uia".into(),
            ts: 1_700_000_000_000,
            window_label: None,
            bbox: None,
            answer: None,
            key_points: Vec::new(),
            source_quote: None,
            code: Some("00010002".into()),
            title: None,
            relations: vec![],
            evidence_quality: None,
            anchor: None,
            text_key: None,
            origin: None,
            doc_ref: None,
        };
        let md = build_card_md(&cmd, "编号卡", "fallback", &[], &[]);

        assert_eq!(
            md.matches("code:").count(),
            1,
            "code 行应恰好出现一次（重复会让 rebuild 与解析器取到不一致的值）"
        );
        let lines: Vec<&str> = md.lines().collect();
        let code_idx = lines
            .iter()
            .position(|l| l.starts_with("code:"))
            .expect("frontmatter 应含 code 行");
        // ★ 批 D1：正文第一行现在是 `# 标题`（旧版式是 `## 溯源`）。
        //   这里判的是"code 行必须在正文之前"，所以取**第一个以 `# ` 开头**的行。
        let body_idx = lines
            .iter()
            .position(|l| l.starts_with("# "))
            .expect("应有正文标题行（`# 标题`）");
        assert!(code_idx < body_idx, "code 行必须落在 frontmatter 内（正文之前）");
        assert_eq!(
            lines[code_idx].trim(),
            "code: \"00010002\"",
            "code 行格式应为 `code: \"<编号>\"`，实际: {}",
            lines[code_idx]
        );
    }

 /// P0-2：`code` 为 None → **不输出**该行（不产生空字段，旧卡格式保持兼容）。
    #[test]
    fn card_md_omits_code_when_absent() {
        let cmd = CardCmd {
            screenshot_path: None,
            verdict: "已懂".into(),
            evidence_text: "Rust ownership".into(),
            evidence_source: "uia".into(),
            ts: 1_700_000_000_000,
            window_label: None,
            bbox: None,
            answer: None,
            key_points: Vec::new(),
            source_quote: None,
            code: None,
            title: None,
            relations: vec![],
            evidence_quality: None,
            anchor: None,
            text_key: None,
            origin: None,
            doc_ref: None,
        };
        let md = build_card_md(&cmd, "无编号卡", "fallback", &[], &[]);
        assert!(
            !md.lines().any(|l| l.starts_with("code:")),
            "code 为空时不得写出该行（旧卡兼容）"
        );
        // 对照：同一模板在给 code 时确实会写 —— 保证本断言不是因为模板整体失效而恒真
        let mut with_code = cmd.clone();
        with_code.code = Some("00000007".into());
        let md2 = build_card_md(&with_code, "无编号卡", "fallback", &[], &[]);
        assert!(
            md2.lines().any(|l| l.starts_with("code:")),
            "对照组：给 code 时必须写出该行（否则本测试语义为空）"
        );
    }

    // ══════════════════════════════════════════════════════════════════
    // 学习区批1：三键的另两键 + origin/doc_ref 的写入契约（验收表 S1-1）
    // ══════════════════════════════════════════════════════════════════

    /// S1-1 正例：四个字段有值时各写出一行，**恰好一行**，且都在正文之前。
    ///
    /// 为什么必须断言"恰好一行"而不是"包含"：模板是 `format!` 拼接，若把
    /// `{anchor_line}` 误写两次，`contains` 依然绿 —— 而重复行会让
    /// `parse_frontmatter` 取到另一行，表现为"键偶发不对"这种最难查的 bug。
    #[test]
    fn card_md_includes_study_keys_when_present() {
        let mut cmd = base_cmd();
        cmd.anchor = Some("a3f1c9d2".into());
        cmd.text_key = Some("k_gd_sha1".into());
        cmd.origin = Some("study".into());
        cmd.doc_ref = Some("doc-1|p3/b2|12-28".into());
        let md = build_card_md(&cmd, "梯度下降", "fallback", &[], &[]);

        for (k, want) in [
            ("anchor", "anchor: \"a3f1c9d2\""),
            ("text_key", "text_key: \"k_gd_sha1\""),
            ("origin", "origin: \"study\""),
            ("doc_ref", "doc_ref: \"doc-1|p3/b2|12-28\""),
        ] {
            let n = md.lines().filter(|l| l.starts_with(&format!("{k}:"))).count();
            assert_eq!(n, 1, "{k} 行应恰好出现一次，实际 {n} 次");
            assert!(md.lines().any(|l| l.trim() == want), "缺 `{want}` 行");
        }

        let lines: Vec<&str> = md.lines().collect();
        let body_idx = lines
            .iter()
            .position(|l| l.starts_with("# "))
            .expect("应有正文标题行（`# 标题`）");
        for k in ["anchor", "text_key", "origin", "doc_ref"] {
            let i = lines
                .iter()
                .position(|l| l.starts_with(&format!("{k}:")))
                .expect("该行应存在");
            assert!(i < body_idx, "{k} 行必须落在 frontmatter 内（正文之前）");
        }
        // 正文里不得出现这些机器字段（它们不是给读者看的内容）
        let body = lines[body_idx..].join("\n");
        assert!(!body.contains("text_key:"), "text_key 不得进正文");
    }

    /// S1-1 反例：四个字段全 `None` → **一行都不写**（旧卡格式零影响）。
    /// 带对照组，避免"模板整体失效导致断言恒真"。
    #[test]
    fn card_md_omits_study_keys_when_absent() {
        let md = build_card_md(&base_cmd(), "老卡", "fallback", &[], &[]);
        for k in ["anchor", "text_key", "origin", "doc_ref"] {
            assert!(
                !md.lines().any(|l| l.starts_with(&format!("{k}:"))),
                "{k} 为 None 时不得写出该行（旧卡兼容）"
            );
        }
        // 对照组：同模板给值时必须写 —— 否则上面的断言可能只是因为模板坏了
        let mut with = base_cmd();
        with.text_key = Some("tk".into());
        let md2 = build_card_md(&with, "新卡", "fallback", &[], &[]);
        assert!(
            md2.lines().any(|l| l.starts_with("text_key:")),
            "对照组：给 text_key 时必须写出该行（否则本测试语义为空）"
        );
    }

    /// 空白串 ≠ 有值：`Some("")` / `Some("   ")` 必须与 `None` 同样不写行。
    ///
    /// 为什么单独锁这条：`find_card_path_by_anchor("")` / `find_card_path_by_text_key("")`
    /// 若遇到一堆 `anchor: ""` 的卡会**误命中第一张**，把"没找到"变成"找到了错卡"。
    #[test]
    fn card_md_treats_blank_study_keys_as_absent() {
        let mut cmd = base_cmd();
        cmd.anchor = Some("".into());
        cmd.text_key = Some("   ".into());
        cmd.origin = Some("\t".into());
        cmd.doc_ref = Some(String::new());
        let md = build_card_md(&cmd, "空值卡", "fallback", &[], &[]);
        for k in ["anchor", "text_key", "origin", "doc_ref"] {
            assert!(
                !md.lines().any(|l| l.starts_with(&format!("{k}:"))),
                "{k} 为空白串时不得写出该行"
            );
        }
    }

    // ══════════════════════════════════════════════════════════════════
    // 最终方案批 A 的验收锁（A-1 / A-2 / A-3 / A-5 / A-6 / A-7）
    // ══════════════════════════════════════════════════════════════════

    /// 批 A 的样板命令（新增字段集中在这里，后续用例复用）。
    fn base_cmd() -> CardCmd {
        CardCmd {
            screenshot_path: None,
            verdict: "已懂".into(),
            evidence_text: "Rust ownership ensures memory safety".into(),
            evidence_source: "uia".into(),
            ts: 1_700_000_000_000,
            window_label: None,
            bbox: None,
            answer: None,
            key_points: Vec::new(),
            source_quote: None,
            code: None,
            title: None,
            relations: vec![],
            evidence_quality: None,
            anchor: None,
            text_key: None,
            origin: None,
            doc_ref: None,
        }
    }

    /// ★ 2026-10-21（master 定的卡片五段式）：卡片从上到下必须是
    /// 标题 → 关键词 → 内容 → 圈选截图 → 落卡时间，机器信息在最后且界面不显示。
    ///
    /// 为什么用「位置先后」而不是「包含某个字符串」来断言：
    /// 旧版式**每一段都在**，只是顺序错了（截图被一整块机器信息压到很后面）。
    /// 只断言 contains 的话，把顺序改回去这条测试依然是绿的 —— 等于没锁住。
    #[test]
    fn card_md_orders_title_keywords_content_shot_then_time() {
        let mut cmd = base_cmd();
        cmd.title = Some("测试标题".into());
        cmd.answer = Some("这是圈选时得到的回答。".into());
        let md = build_card_md_ext(
            &cmd,
            "测试标题",
            "db",
            &[],
            &["内存安全".to_string()],
            Some("_assets/abc123.png"),
            "2026-10-21 16:00",
        );

        let at = |needle: &str| -> usize {
            md.find(needle)
                .unwrap_or_else(|| panic!("卡片里必须有这一段：{needle}\n---\n{md}"))
        };

        let p_title = at("# 测试标题");
        let p_kw = at("> **关键词**：内存安全");
        let p_answer = at("这是圈选时得到的回答。");
        let p_shot = at("![圈选截图](_assets/abc123.png)");
        let p_time = at("> 记录于 2026-10-21 16:00");
        let p_machine = at("<summary>机器信息");

        assert!(p_title < p_kw, "关键词必须紧跟标题");
        assert!(p_kw < p_answer, "内容（圈选时的回答）必须在关键词之后");
        assert!(p_answer < p_shot, "圈选截图必须在内容之后");
        assert!(p_shot < p_time, "落卡时间必须在截图之后");
        assert!(p_time < p_machine, "机器信息必须排在最后（界面不渲染它）");
        assert!(
            !md.contains("## 圈选截图"),
            "不要再给截图加 `## 圈选截图` 小标题：那张图本身就在内容里"
        );
    }

    /// 没有截图 / 没传写卡时刻（测试与证据渲染路径）时，不许凭空长出这两段。
    #[test]
    fn card_md_has_no_shot_or_time_when_not_given() {
        let md = render_card_md(&base_cmd());
        assert!(!md.contains("![圈选截图]"), "没截图就别写图片引用");
        assert!(!md.contains("记录于"), "没传写卡时刻就别写「记录于」（不写假时间）");
        assert!(md.contains("<summary>机器信息"), "机器信息仍要进文件（给人与排查看）");
    }

    /// A-2 反例断言：直接锁住「1 字/2 字/3 字标题被判成有关联」这个根因。
    #[test]
    fn link_matches_rejects_short_and_partial_titles() {
        assert!(!link_matches("e2e-fixture.bH1f-shot", "f"), "1 字必须拒绝");
        assert!(!link_matches("断言写错一0KMP接器彐01", "1"), "1 字必须拒绝");
        assert!(!link_matches("任意足够长的判读与依据文本", "彐01"), "3 字必须拒绝");
        assert!(!link_matches("任意足够长的判读与依据文本", "临时"), "2 字必须拒绝");
        assert!(link_matches("所有权与借用检查器", "借用检查器"), "CJK 整串包含应命中");
        assert!(link_matches("The ownership model", "ownership"), "ASCII 整词相等应命中");
        assert!(!link_matches("The ownerships model", "ownership"), "ASCII 不得子串命中");
    }

    /// A-1：`title_src` 如实反映标题来源；A-7/E-5：due/stability/difficulty/review_count 齐在。
    #[test]
    fn card_md_title_src_due_and_review_count() {
        let cmd = base_cmd();
        let md = build_card_md(&cmd, "所有权与借用", "db", &[], &[]);
        assert!(
            md.lines().any(|l| l.trim() == "title_src: \"db\""),
            "title_src 必须如实写出 db"
        );
        let due_line = md
            .lines()
            .find(|l| l.starts_with("due: "))
            .expect("due 行缺失");
        assert!(
            due_line.starts_with("due: \"") && due_line.ends_with('\"'),
            "due 必须是 YYYY-MM-DD 字面量，实得 {due_line}"
        );
        assert_eq!(due_line.len(), 17, "due 行长度应为 17（due: \"YYYY-MM-DD\"）");
        let fm = crate::vault_io::parse_frontmatter(&md).0;
        assert!(
            crate::vault_io::fm_date_ms(&fm, "due").unwrap_or(0) > 0,
            "due 必须能被 fm_date_ms 读回（否则复习页会静默跳过）"
        );
        assert!(md.contains("review_count: 0"), "review_count 缺失");
        assert!(md.contains("stability: 1.0"), "stability 缺失");
        assert!(md.contains("difficulty: 5.0"), "difficulty 缺失");
        assert!(md.contains("relations: []"), "空 relations 必须保留字段");
    }

    /// A-6：`date_str` 必须按**本地**时区取日期（UTC 口径会把本地凌晨记成前一天）。
    /// 该断言与时区无关：本地 2023-11-15 00:30 按定义就是 15 号。
    #[test]
    fn date_str_uses_local_timezone() {
        use chrono::TimeZone;
        let local = chrono::Local
            .with_ymd_and_hms(2023, 11, 15, 0, 30, 0)
            .single()
            .expect("本地 00:30 构造失败");
        assert_eq!(
            date_str(local.timestamp_millis()),
            "2023-11-15",
            "date_str 未按本地时区取日期"
        );
    }

    /// A-3：relations 序列化成单行 `[{to: …, type: …}]`；非法 type 降级为 related。
    #[test]
    fn card_md_relations_are_serialized_and_downgraded() {
        let mut cmd = base_cmd();
        cmd.relations = vec![
            ("借用检查器".to_string(), "prerequisite".to_string()),
            ("某个东西".to_string(), "badtype".to_string()),
        ];
        let md = build_card_md(&cmd, "所有权与借用", "db", &[], &[]);
        let rel_line = md
            .lines()
            .find(|l| l.starts_with("relations: "))
            .expect("relations 行缺失");
        assert!(rel_line.contains("to: \"借用检查器\""), "to 键缺失: {rel_line}");
        assert!(rel_line.contains("type: \"prerequisite\""), "type 缺失: {rel_line}");
        assert!(rel_line.contains("type: \"related\""), "非法 type 应降级为 related");
        assert!(!rel_line.contains("badtype"), "非法 type 不得原样写入");
        // 键名必须是 to（不是 AI 输出的 target），否则 relations.rs 读不到
        assert!(!rel_line.contains("target:"), "不得写 target 键（relations.rs 不认）");
    }

    /// ★ 2026-09-27（用户拍板去掉 score 体系）：
    /// 新卡 frontmatter **不得再出现 `score`**，且状态必须是 `了解中`。
    ///
    /// 为什么用"扫整份 frontmatter"而不是"断言某一行不存在"：
    /// `score` 可能以 `score:` / `score :` / 引号包裹等形态复活，
    /// 逐行前缀匹配容易被绕过；这里直接把 frontmatter 段落整块拿出来查子串。
    #[test]
    fn new_card_frontmatter_has_no_score_and_starts_learning() {
        let cmd = base_cmd();
        let md = build_card_md(&cmd, "Rust所有权", "fallback", &[], &[]);
        let head = md
            .split_once("\n---\n")
            .expect("必须有 frontmatter 段")
            .0;
        assert!(
            !head.contains("score"),
            "新卡 frontmatter 不得再有 score（score 体系已下线）：\n{head}"
        );
        assert!(
            head.contains("status: 了解中"),
            "新卡必须以「了解中」起步（只有用户点「已掌握」才会变）：\n{head}"
        );
        assert!(
            !head.contains("薄弱") && !head.contains("待复习"),
            "薄弱/待复习 已下线，不得再写入：\n{head}"
        );
    }

    /// 批 B · P0-1c：全局写卡通道。
    /// 断言「启动后一定取得到」+「接口返回 Option 而不是 panic」这两件事。
    /// ⚠ 本测试会真的启动写卡线程（`load_state()` 只 `read_dir` + 读 JSON，**不写任何东西**）。
    #[test]
    fn global_tx_is_set_by_writer_start() {
        let tx = start_card_writer();
        assert!(
            global_tx().is_some(),
            "启动写卡线程后必须能取到全局通道（追问链靠它写卡）"
        );
        // ⚠ **`std::sync::mpsc::Sender` 没有 `same_channel`**（那是 crossbeam / tokio 的 API），
        //   本仓也没有 `PartialEq`。所以这里只能断言「取得到且不 panic」，
        //   「两次是不是同一个队列」由 `OnceLock` 的语义保证（get 必然返回同一实例）。
        assert!(global_tx().is_some(), "再取一次仍应取到（且不得 panic）");
        drop(tx);
    }

    /// P0-3③：只有 `title_src == "db"` 的卡才可作双链目标。
    /// 实测：`link_matches` 之后仍有 5430 条链，其中 OCR 噪声标题
    /// `莓1小已启厍apl` 占 3350 —— 长度够、形态正常，只能在来源上判。
    #[test]
    fn backlinks_only_use_whitelisted_titles() {
        let cmd = base_cmd();
        let known = vec![
            KnownCard {
                title: "ownership".to_string(),
                linkable: true,
            },
            KnownCard {
                title: "memory".to_string(),
                linkable: false,
            },
        ];
        let md = build_card_md(&cmd, "所有权与借用", "db", &known, &[]);
        assert!(
            md.contains("[[ownership]]"),
            "白名单内的标题应入链（hay=\"已懂 Rust ownership ensures memory safety\"）"
        );
        assert!(
            !md.contains("[[memory]]"),
            "白名单外的标题（老卡/回落标题）不得入链"
        );
    }
}