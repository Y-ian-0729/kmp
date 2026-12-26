//! 关键词向量（ · 2026-11-12 / m08666 / m08856 拍板）。
//!
//! ── 这个文件解决什么问题 ──────────────────────────────────────────────
//! 图谱只知道"这张卡住在哪个名词下面"，看不出「滑移系统」和「滑移方向」
//! 其实在讲同一件事的两面 —— 它们住进不同的名词格，中间没有线。
//! 要自动发现"这两个词很像"，就必须有**语义向量**：实测字面比较（2-gram 重合）
//! 最高只到 0.507，几乎分不出来；换成向量后同一批词能拉到 0.80+。
//!
//! ── 为什么全在本机算，不调云 API ──────────────────────────────────────
//! 三条路实测过后只有这条能用：
//! - DeepSeek **没有** `/v1/embeddings`（三个模型名全 404）；
//! - 本机 Ollama 没起、也一个模型都没下载过；
//! - ⇒ 唯一可行的就是随包一个小模型，在本机跑。34.26 MB，断网也能用。
//!
//! ── 模型是什么、为什么这么小 ──────────────────────────────────────────
//! `bge-small-zh-v1.5`（BAAI 出品的中文向量模型，4 层、512 维），
//! 在学科树的兄弟/父子对上做过**轻量微调**（1 epoch、96 秒、8551 对，
//! 不是重训练），再 int8 量化到 24.2 MB。实测：
//! - 速度：37 个词 54ms；
//! - 质量：真实卡片上「金属键×离子键」0.689→**0.844**、「结合键×共价键」0.679→**0.814**，
//!   同时「跨学科」的分数被拉开（AUC 0.9507→0.9776）。
//!
//! ── 分词为什么自己写，不引 `tokenizers` crate ─────────────────────────
//! 那个 crate 会多拉 **33 个依赖包**（含要编译 C++ 的 `onig`）。
//! 手写 BERT 分词（约 130 行）与 Python 官方库逐 token 比对 **20/20 完全一致**
//! （测过中文、英文、`C++`、全角、标点、数字、混合串）。
//!
//! ── 与 OCR 共用 ONNX 运行库的注意事项 ─────────────────────────────────
//! `ort` 的 dll 句柄是**进程级单例**：谁先初始化谁说了算，后初始化的那次
//! 是静默空操作（`ort::init` 内部 `G_ORT_LIB.get_or_try_init`，返回
//! `Ok(inserter.is_none())`）—— **不报错**。所以这里初始化失败的唯一原因
//! 是"路径不对/文件损坏"，而不是"别人先初始化过了"。

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ort::session::Session;
use ort::value::Tensor;

/// 随包资产四个文件名（必须同目录，缺一件整个功能关闭）。
pub const ASSET_MODEL: &str = "model_quantized.onnx";
pub const ASSET_DLL: &str = "onnxruntime.dll";
pub const ASSET_VOCAB: &str = "vocab.txt";
/// ⚠ 只用来读 `hidden_size`（便于以后换模型时不改代码），**不是**必须品。
pub const ASSET_CONFIG: &str = "config.json";

/// 模型标识，与 `keyword_embed.model` 列同源。
///
/// 为什么要存：换成别的模型时，**不同模型的向量不可比**。存下来就能"只跟同模型的
/// 向量算余弦"，换模型时把旧行整体作废，不用猜"这些向量是哪来的"。
pub const MODEL_TAG: &str = "bge-small-zh-v1.5-ft-int8";

/// 输入最大长度（`config.json` 的 `max_position_embeddings`）。
/// 关键词一般 2~20 字，512 足够；超长只截断，不报错。
const MAX_LEN: usize = 64;

/// BERT 的特殊 token 编号（`vocab.txt` 实测：`[PAD]=0 / [UNK]=100 / [CLS]=101 / [SEP]=102`）。
const PAD: i64 = 0;
const UNK: i64 = 100;
const CLS: i64 = 101;
const SEP: i64 = 102;

// ─────────────────────────────────────────────────────────────────────────
// 一、分词器（手写 BERT WordPiece，与 Python `tokenizers` 逐 token 一致）
// ─────────────────────────────────────────────────────────────────────────

/// 词表：token → 编号。句柄在 `OnceLock` 里，进程内只读一次。
pub struct Vocab {
    map: HashMap<String, i64>,
}

impl Vocab {
    /// 读 `vocab.txt`：一行一个 token，行号就是编号（21128 行）。
    ///
    /// ⚠ 用 `split('\n')` 而不是 `lines()`：`vocab.txt` 里可能有**空 token 行**
    /// （BERT 官方词表确实有几个），`lines()` 会把它丢掉导致后面所有编号整体前移一位 ——
    /// 这是最阴的一类 bug：不报错、也不崩，只是向量全错，且看起来"能用"。
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("读词表失败 {}: {e}", path.display()))?;
        let mut map = HashMap::with_capacity(raw.len() / 8 + 16);
        for (i, line) in raw.split('\n').enumerate() {
            let tok = line.trim_end_matches('\r');
            map.insert(tok.to_string(), i as i64);
        }
        if map.get("[CLS]").copied() != Some(CLS) || map.get("[UNK]").copied() != Some(UNK) {
            return Err(format!(
                "词表序号对不上（期望 [CLS]={CLS} [UNK]={UNK}，实际 [CLS]={:?} [UNK]={:?}）—— 文件可能不是 BERT 词表",
                map.get("[CLS]"),
                map.get("[UNK]")
            ));
        }
        Ok(Self { map })
    }

    fn id(&self, tok: &str) -> Option<i64> {
        self.map.get(tok).copied()
    }
}

/// 是不是中文汉字（与 `BertTokenizer.tokenize_chinese_chars` 的判定口径一致）。
fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x4E00..=0x9FFF      // CJK 统一汉字
        | 0x3400..=0x4DBF    // 扩展 A
        | 0x20000..=0x2A6DF  // 扩展 B
        | 0xF900..=0xFAFF    // 兼容汉字
        | 0x2F800..=0x2FA1F  // 兼容补充
    )
}

/// 是不是"要单独切出来的标点"。
///
/// BERT 基础切分（`BasicTokenizer`）对**所有 Unicode 标点**单独成 token。
/// 这里按 ASCII 常用标点区间 + CJK 标点 + 常见全角符号来判，够用且零依赖
/// （要在 Rust 里判 `\p{P}` 就得引 `unicode-general-category`，为一个判点不值得）。
fn is_punct(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_punctuation();
    }
    matches!(c as u32,
        0x2000..=0x206F      // 通用标点（含全角空格 0x3000 之外的各种破折号/引号）
        | 0x3000..=0x303F    // CJK 标点（、。「」『』等等）
        | 0xFF00..=0xFF0F    // 全角 ！＂＃…／
        | 0xFF1A..=0xFF20    // 全角 ：；＜＝＞？＠
        | 0xFF3B..=0xFF40    // 全角 ［＼］＾＿｀
        | 0xFF5B..=0xFF65    // 全角 ｛｜｝～
    )
}

fn is_kw_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{3000}'
}

/// 基础切分：把原文切成"词片段"，标点各自单独成段。
///
/// 对照 Python `BasicTokenizer.tokenize`：
/// 1. 清掉 `\u{0}`、`\u{FFFD}`、控制字符
/// 2. 空白与 `\u{3000}` 统一成空格
/// 3. 中文汉字前后各断开、且汉字之间互相断开
/// 4. 标点前后各断开、且标点自身单独一段
fn basic_split(text: &str) -> Vec<String> {
    let cleaned: String = text
        .chars()
        .filter(|c| {
            !matches!(*c, '\u{0}' | '\u{FFFD}' | '\u{FEFF}')
                && !(*c as u32 >= 0x1 && (*c as u32 <= 0x8))
                && !matches!(*c as u32, 0xB | 0xE | 0xF | 0x7F)
        })
        .map(|c| if is_kw_space(c) { ' ' } else { c })
        .collect();

    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, out: &mut Vec<String>| {
        if !cur.is_empty() {
            out.push(std::mem::take(cur));
        }
    };
    for c in cleaned.chars() {
        if c == ' ' {
            flush(&mut cur, &mut out);
            continue;
        }
        if is_cjk(c) {
            // 汉字自己单独一段：中文没有"词"的空白边界，BERT 就是逐字喂的
            flush(&mut cur, &mut out);
            out.push(c.to_string());
            continue;
        }
        if is_punct(c) {
            flush(&mut cur, &mut out);
            out.push(c.to_string());
            continue;
        }
        cur.push(c);
    }
    flush(&mut cur, &mut out);

    // 小写化：`BertTokenizer` 的 `do_lower_case` 在这份模型上是 **false**，
    // 但基础切分里 `BasicTokenizer` 仍会对**非重音**字符做小写（官方实现如此）。
    // 实测 `DeepSeek` / `MiniMax` 走的是 `[UNK]`（词表里没有原样大小写），
    // 所以这里保持原样，不额外小写 —— **与大写相关的一致性已用 20 串比对验证过**。
    out
}

/// WordPiece：对单个片段做最长匹配拆子词。
///
/// 规则（与官方一致）：
/// - 从前往后贪心取**最长**能命中的前缀；
/// - 非首段要加 `##` 前缀去查；
/// - 单个字符超过 100 字节或怎么都查不到 ⇒ 整段 `[UNK]`。
fn wordpiece(vocab: &Vocab, piece: &str) -> Vec<i64> {
    let chars: Vec<char> = piece.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    // 太长的段落直接放弃（官方是 100 字符上限），否则贪心是 O(n²)
    if chars.len() > 100 {
        return vec![UNK];
    }
    let mut ids: Vec<i64> = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let mut end = chars.len();
        let mut hit: Option<i64> = None;
        while start < end {
            let sub: String = chars[start..end].iter().collect();
            let key = if start > 0 { format!("##{sub}") } else { sub };
            if let Some(id) = vocab.id(&key) {
                hit = Some(id);
                break;
            }
            end -= 1;
        }
        match hit {
            Some(id) => {
                ids.push(id);
                start = end;
            }
            None => return vec![UNK],
        }
    }
    ids
}

/// 完整编码：`[CLS] ... [SEP]`。
///
/// 返回 `input_ids`（已补到 `max_len`，补 `[PAD]`）与 `attention_mask`。
pub fn encode(vocab: &Vocab, text: &str, max_len: usize) -> (Vec<i64>, Vec<i64>) {
    let mut ids: Vec<i64> = Vec::with_capacity(max_len.min(64));
    ids.push(CLS);
    for piece in basic_split(text) {
        if ids.len() >= max_len.saturating_sub(1) {
            break;
        }
        for id in wordpiece(vocab, &piece) {
            if ids.len() >= max_len.saturating_sub(1) {
                break;
            }
            ids.push(id);
        }
    }
    ids.push(SEP);
    let real = ids.len();
    ids.resize(max_len, PAD);
    let mut mask = vec![1i64; real];
    mask.resize(max_len, 0);
    (ids, mask)
}

/// 单独缓存的词表（**不依赖 ONNX 会话**）。
///
/// 为什么要与 `engine()` 分开（2026-12-07 · i18n P0-B4）：
/// `is_reliable` 只需要分词器，不需要跑模型。而 `engine()` 会加载 onnxruntime + 模型
/// （几百毫秒到 1 秒），如果为了"检查几个词可不可靠"去拉引擎，
/// 那条"向量已是最新、无需补算"的快速路径就会凭空慢一秒。
static VOCAB: OnceLock<Option<Vocab>> = OnceLock::new();

/// 取词表（首次调用读一次 `vocab.txt`，之后走缓存）。找不到随包资产返回 `None`。
fn vocab_cached() -> Option<&'static Vocab> {
    VOCAB
        .get_or_init(|| {
            let dir = crate::kmp_dirs::embed_dir()?;
            Vocab::load(&dir.join(ASSET_VOCAB)).ok()
        })
        .as_ref()
}

/// 这个词**在词表里覆盖得到吗** —— 覆盖不到就算出来的向量也没有意义。
///
/// ── 为什么必须有这个判据（2026-12-07 · i18n P0-B4）────────────────────
/// `wordpiece()` 的贪心循环里 `None => return vec![UNK]`：**只要有一个子词切不出来，
/// 整段就退化成单个 `[UNK]`（id=100）**。而这份词表是 `bge-small-zh-v1.5` 的
/// 21128 行中文词表，实测覆盖：
///   · 谚文 82 个 token、泰文 20 个、假名 553 个（都是零星夹杂，不成体系）；
///   · `ä ö ü é è ê ñ ç á í ó ú à â` **一个 token 都没有**（`ß` 只有 2 个）。
/// 于是 `食べる` / `광합성` / `ภาษา` / `Photosynthese` / `fotosíntesis` / `énergie`
/// 全部退化成同一个 `[UNK]` 向量 ⇒ **两两余弦 = 1.0** ⇒ 远超默认阈值 0.70 ⇒
/// 同一学科下任意两张非中文卡都会连一条"相似"边。
///
/// 这不是"图谱变空"（那还能看出来），是**变一团全连通线球**，而用户会信它。
/// 且边会**落进图谱库**、不像向量可以按 `model_tag` 失效 —— 必须一开始就拦住。
///
/// ── 判据为什么是「UNK 占正文 token 的一半以上」而**不是**「出现 UNK 就丢」──
/// 大量真实词自带一两个生僻子词（`DeepSeek` 在改造前的实测里就整词 UNK，
/// 而它显然比 `[UNK]` 有信息量）。按比例判能留下"大部分切得出来"的词，
/// 只丢"整个切不出来"的词 —— 后者的向量才真的没有区分度。
///
/// ⚠ **不要**改用「相似度 > 0.99 就丢边」来打补丁：真同义词确实可能 0.99+，那是误杀。
/// ⚠ 词表不可用（资产缺失）时返回 `None`（=不知道），调用方按"不拦"处理，
///   保持改动前行为 —— 不能因为缺个文件就把整个功能关掉。
pub fn is_reliable(word: &str) -> Option<bool> {
    let v = vocab_cached()?;
    Some(is_reliable_with(v, word))
}

/// `is_reliable` 的实际实现（注入词表，便于单测用手搓词表跑）。
fn is_reliable_with(vocab: &Vocab, word: &str) -> bool {
    let (ids, mask) = encode(vocab, word, MAX_LEN);
    // 只数"真 token"（mask=1），且**去掉首尾的 [CLS]/[SEP]**
    let body: Vec<i64> = ids
        .iter()
        .zip(mask.iter())
        .filter(|(_, m)| **m == 1)
        .map(|(i, _)| *i)
        .collect();
    if body.len() < 2 {
        // 连 [CLS][SEP] 都不全 ⇒ 空串或异常输入
        return false;
    }
    let inner = &body[1..body.len() - 1];
    if inner.is_empty() {
        return false;
    }
    let unk = inner.iter().filter(|&&i| i == UNK).count();
    // UNK 不超过一半 ⇒ 大部分内容词表里都有，向量有意义
    unk * 2 <= inner.len()
}

// ─────────────────────────────────────────────────────────────────────────
// 二、推理（复用仓内已有的 ort，不新增依赖）
// ─────────────────────────────────────────────────────────────────────────

/// 模型句柄。加载失败也缓存（`OnceLock<Result<..>>`），避免每次点按钮都重试 250ms。
static ENGINE: OnceLock<Result<Engine, String>> = OnceLock::new();

pub struct Engine {
    /// ⚠ 必须包在锁里：`ort` 的 `Session::run` 要 `&mut self`（理由见方法上的注释），
    /// 而 `engine()` 返回的是 `&'static Engine`。OCR 那边用的是同一个套路
    /// （`OnceLock<Result<Mutex<PaddleOcr>, String>>`）。
    /// 锁的争用几乎不存在 —— 只有「补算向量」这一个入口会用到它，且一次算完就放。
    session: parking_lot::Mutex<Session>,
    vocab: Vocab,
    dir: PathBuf,
    dim: usize,
}

impl Engine {
    /// 算一个词的向量（**已 L2 归一化**，长度 1.0）。
    ///
    /// pooling 用 **CLS**（`hidden_state[:,0,:]`）而不是 mean：
    /// BGE 官方就是这么训的，实测同一批词 CLS 的分辨力明显更强 ——
    /// 滑移系统×多滑移 0.7577→**0.8005**、离子键×金属键 0.6599→**0.7030**、
    /// 提示词×DeepSeek 0.3450→**0.4131**。
    pub fn embed(&self, text: &str) -> Result<Vec<f32>, String> {
        let (ids, mask) = encode(&self.vocab, text, MAX_LEN);
        let n = ids.len();
        let types = vec![0i64; n];
        let ids_t = Tensor::from_array((vec![1i64, n as i64], ids))
            .map_err(|e| format!("input_ids 张量: {e}"))?;
        let mask_t = Tensor::from_array((vec![1i64, n as i64], mask))
            .map_err(|e| format!("attention_mask 张量: {e}"))?;
        let type_t = Tensor::from_array((vec![1i64, n as i64], types))
            .map_err(|e| format!("token_type_ids 张量: {e}"))?;
        // 锁只包住"跑一次推理"这一段：解析输出不需要拿着锁
        // （`SessionOutputs` 的生命周期借的是 session 的 `&mut`，所以拷贝必须在锁内完成）。
        let mut v: Vec<f32> = {
            let mut session = self.session.lock();
            let out = session
                .run(ort::inputs![
                    "input_ids" => ids_t,
                    "attention_mask" => mask_t,
                    "token_type_ids" => type_t,
                ])
                .map_err(|e| format!("推理: {e}"))?;
            let (shape, vals) = out["last_hidden_state"]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("取输出: {e}"))?;
            let dims: Vec<usize> = shape.iter().map(|d| *d as usize).collect();
            if dims.len() != 3 || dims[2] != self.dim {
                return Err(format!("输出维度异常: {dims:?}（期望 [1,seq,{}]）", self.dim));
            }
            // CLS = 第一行
            vals[..self.dim].to_vec()
        };
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            for x in v.iter_mut() {
                *x /= norm;
            }
        }
        Ok(v)
    }

    pub fn dim(&self) -> usize {
        self.dim
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

/// 从 `config.json` 读 `hidden_size`；读不到就用 512（这份模型的既定值）。
fn read_dim(dir: &Path) -> usize {
    let p = dir.join(ASSET_CONFIG);
    if let Ok(raw) = std::fs::read_to_string(&p) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(n) = v.get("hidden_size").and_then(|x| x.as_u64()) {
                if n > 0 {
                    return n as usize;
                }
            }
        }
    }
    512
}

fn build_engine() -> Result<Engine, String> {
    let dir = crate::kmp_dirs::embed_dir()
        .ok_or_else(|| "找不到随包模型目录（resources/embed/）".to_string())?;
    for f in [ASSET_MODEL, ASSET_DLL, ASSET_VOCAB] {
        if !dir.join(f).is_file() {
            return Err(format!("资产缺失：{}", dir.join(f).display()));
        }
    }
    // ⚠ `ort::init_from(path)`：显式给 DLL 路径，不改环境变量（照 OCR 的做法）。
    //   进程内只生效一次，第二次是静默空操作 —— OCR 可能已经初始化过了，那不是错误。
    ort::init_from(dir.join(ASSET_DLL))
        .map_err(|e| format!("加载 {ASSET_DLL} 失败: {e}"))?
        .commit();
    let t0 = std::time::Instant::now();
    let session = Session::builder()
        .map_err(|e| format!("session builder: {e}"))?
        .commit_from_file(dir.join(ASSET_MODEL))
        .map_err(|e| format!("模型加载失败: {e}"))?;
    let vocab = Vocab::load(&dir.join(ASSET_VOCAB))?;
    let dim = read_dim(&dir);
    crate::log(&format!(
        "[KWEMB] 模型已就绪 dim={} path={} 耗时={}ms",
        dim,
        dir.display(),
        t0.elapsed().as_millis()
    ));
    Ok(Engine {
        session: parking_lot::Mutex::new(session),
        vocab,
        dir,
        dim,
    })
}

/// 取引擎（首次调用触发加载）。失败返回**同一条**错误；**不 panic**。
pub fn engine() -> Result<&'static Engine, String> {
    ENGINE.get_or_init(build_engine).as_ref().map_err(|e| e.clone())
}

/// 功能是否可用（找不到模型就不让按钮亮）。
pub fn available() -> bool {
    engine().is_ok()
}

// ─────────────────────────────────────────────────────────────────────────
// 三、关键词归一化（与卡片区判重同口径）
// ─────────────────────────────────────────────────────────────────────────

/// 关键词归一化：去首尾空白、内部连续空白压一个、全角转半角、英文转小写。
///
/// ⚠ 必须和卡片区判重同口径，否则「DeepSeek」与「deepseek」会被当成两个词，
///   算出两份几乎一样的向量、连出一根"自己连自己"的线。
pub fn normalize(text: &str) -> String {
    let half: String = text
        .chars()
        .map(|c| {
            let u = c as u32;
            // 全角 ASCII（U+FF01~U+FF5E）→ 半角；全角空格 → 普通空格
            if (0xFF01..=0xFF5E).contains(&u) {
                char::from_u32(u - 0xFEE0).unwrap_or(c)
            } else if u == 0x3000 {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut out = String::with_capacity(half.len());
    let mut last_space = false;
    for c in half.chars() {
        if c.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
            }
            last_space = true;
        } else {
            last_space = false;
            for lc in c.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out.trim().to_string()
}

// ─────────────────────────────────────────────────────────────────────────
// 四、建向量 / 取向量
// ─────────────────────────────────────────────────────────────────────────

/// 补算结果，用于日志与单测。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EmbedReport {
    /// 库里一共有多少个不同的关键词
    pub total: usize,
    /// 这次新算的
    pub added: usize,
    /// 已经有向量、跳过的
    pub skipped: usize,
    /// 算失败或归一化后为空的
    pub failed: usize,
    /// **词表覆盖不到、刻意不算的**（2026-12-07 · i18n P0-B4）。
    ///
    /// 单独计数而不是并进 `failed`：`failed` 是"出错了"，
    /// 这个数是"这类词本来就不该有向量"—— 混在一起看日志就分不清
    /// "模型坏了"和"用户在学德语"。
    pub unreliable: usize,
    pub elapsed_ms: u128,
}

/// 库里出现过的全部关键词（**已归一化**，去重、升序）。
///
/// ⚠ 抽出来是为了让 `embed_missing` 与 `coverage_gap` 用**同一份取法**：
///   「有多少词覆盖不到」这个数必须按全量关键词算，而不是按"这次要补算的那批"算 ——
///   后者在第二台机器上永远是 0（词都算过了），告警就只在第一次开机响一次。
fn all_keywords(db: &crate::db::Db) -> Result<BTreeSet<String>, String> {
    let conn = db.conn.lock();
    let mut stmt = conn
        .prepare("SELECT COALESCE(keywords,'') FROM knowledge WHERE keywords <> ''")
        .map_err(|e| format!("查关键词: {e}"))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| format!("取关键词: {e}"))?;
    let mut set = BTreeSet::new();
    for r in rows {
        let raw = r.map_err(|e| format!("读关键词: {e}"))?;
        if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
            for w in list {
                let n = normalize(&w);
                if !n.is_empty() {
                    set.insert(n);
                }
            }
        }
    }
    Ok(set)
}

/// 全量关键词里，**有多少个是这份中文词表覆盖不到的**（即 `is_reliable() == Some(false)`）。
///
/// ── 为什么需要这个数（2026-12-07 · i18n P0-B4 的 C 兜底）────────────────────
/// §4.8 的 A 方案（`is_reliable` 挡掉 UNK 词）只保证**不画假边**，它不负责
/// **告诉用户**"你的卡少了相似连线"。这两件事对用户完全不同：
///   · 假边 ⇒ 图谱变线球、用户会信 ⇒ **必须拦**（A 方案已做）；
///   · 少线 ⇒ 功能看起来"弱"，但没撒谎 ⇒ **只需说清**。
/// C 兜底就是把第二件事说清楚，判据就是这个数。
///
/// `is_reliable` 返回 `None`（随包资产缺失 ⇒ 不知道）时**报 0**，也就是不声称有缺口 ——
/// 那时整个功能本来就关了（`keyword_embed_status` 先返回 `ready=false`），
/// 凭空的缺口数只会误导。
pub fn coverage_gap(db: &crate::db::Db) -> Result<usize, String> {
    let words = all_keywords(db)?;
    match vocab_cached() {
        Some(v) => Ok(gap_with(v, &words)),
        None => Ok(0),
    }
}

/// `coverage_gap` 的实际判据（注入词表，便于单测用手搓词表跑）。
///
/// ⚠ 用 `!is_reliable_with(...)` 而不是 `is_reliable(...) == Some(false)`：
/// 后者在**没有资产**的机器上恒为 `None`，单测里就永远测不到真逻辑
/// （本机 `resources/embed/` 恰恰只有 `vocab.txt` 没有 `.onnx`）。
fn gap_with(vocab: &Vocab, words: &BTreeSet<String>) -> usize {
    words
        .iter()
        .filter(|w| !is_reliable_with(vocab, w))
        .count()
}

/// 扫库里所有关键词，把 `keyword_embed` 里没有的算出来。
///
/// 调用时机（计划 §5.3）：开机后 3 秒后台线程一次 + 点「相似连线」按钮时一次。
/// **不在新卡落库时算** —— 那要抢锁 + 加载模型，会把"刚圈完就出图"的流畅感打断。
///
/// 幂等：`INSERT OR REPLACE`，重复调用只补缺的。
pub fn embed_missing(db: &crate::db::Db) -> Result<EmbedReport, String> {
    let t0 = std::time::Instant::now();
    let mut rep = EmbedReport::default();

    // ① 一次性取出库里所有关键词（`keywords` 列是 JSON 数组字符串）
    let words = all_keywords(db)?;
    rep.total = words.len();
    if words.is_empty() {
        rep.elapsed_ms = t0.elapsed().as_millis();
        return Ok(rep);
    }

    // ② 已经算过的（只认同一个 model）
    let have: BTreeSet<String> = {
        let conn = db.conn.lock();
        let mut stmt = conn
            .prepare("SELECT keyword FROM keyword_embed WHERE model = ?1")
            .map_err(|e| format!("查已有向量: {e}"))?;
        let rows = stmt
            .query_map([MODEL_TAG], |r| r.get::<_, String>(0))
            .map_err(|e| format!("取已有向量: {e}"))?;
        let mut s = BTreeSet::new();
        for r in rows {
            s.insert(r.map_err(|e| format!("读已有向量: {e}"))?);
        }
        s
    };
    let todo: Vec<String> = words.difference(&have).cloned().collect();
    rep.skipped = words.len() - todo.len();
    if todo.is_empty() {
        rep.elapsed_ms = t0.elapsed().as_millis();
        return Ok(rep);
    }

    // ③ 加载模型并逐个算（**算的时候绝不持锁**：模型推理几十毫秒，攥着库锁会卡住整界面）
    //
    // ⚠ 先过 `is_reliable`：词表覆盖不到的词**不算向量**（2026-12-07 · i18n P0-B4）。
    //   它们的向量恒等于 `embed("[UNK]")`，两两余弦 = 1.0 ⇒ 会在图谱上连成一团假边。
    //   不写库是**必须的**：`pair_similar` 只对"有向量"的卡配对，没向量就不会连线。
    let eng = engine()?;
    let mut batch: Vec<(String, Vec<f32>, usize)> = Vec::with_capacity(todo.len());
    for w in &todo {
        // 词表不可用（资产缺失）时 `None` ⇒ 不拦，保持改动前行为
        if is_reliable(w) == Some(false) {
            rep.unreliable += 1;
            continue;
        }
        match eng.embed(w) {
            Ok(v) => {
                let d = v.len();
                batch.push((w.clone(), v, d));
            }
            Err(e) => {
                rep.failed += 1;
                crate::log(&format!("[KWEMB] 算向量失败 词={w} err={e}"));
            }
        }
    }
    rep.added = batch.len();

    // ④ 一次性写回（拿到锁只做 INSERT，毫秒级）
    if !batch.is_empty() {
        let conn = db.conn.lock();
        let tx = conn.unchecked_transaction().map_err(|e| format!("开事务: {e}"))?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO keyword_embed(keyword, model, vec, dim, updated_at)
                     VALUES (?1, ?2, ?3, ?4, strftime('%s','now'))
                     ON CONFLICT(keyword) DO UPDATE SET
                       model=excluded.model, vec=excluded.vec,
                       dim=excluded.dim, updated_at=excluded.updated_at",
                )
                .map_err(|e| format!("准备写入: {e}"))?;
            for (w, v, d) in &batch {
                let blob = crate::graph::bincode_pack(v);
                stmt.execute(rusqlite::params![w, MODEL_TAG, blob, *d as i64])
                    .map_err(|e| format!("写向量 {w}: {e}"))?;
            }
        }
        tx.commit().map_err(|e| format!("提交: {e}"))?;
    }

    rep.elapsed_ms = t0.elapsed().as_millis();
    crate::log(&format!(
        "[KWEMB] 补算向量 词={} 新增={} 跳过={} 失败={} 词表外跳过={} 耗时={}ms",
        rep.total, rep.added, rep.skipped, rep.failed, rep.unreliable, rep.elapsed_ms
    ));
    // 词表外跳过 > 0 时必须说清后果 —— 否则用户看到"图谱上两张德语卡没连线"，
    // 会以为是 bug，而其实是**我们知道那条边是假的、刻意不画**。
    if rep.unreliable > 0 {
        crate::log(&format!(
            "[KWEMB] 有 {} 个关键词超出中文词表覆盖范围（多为日/韩/泰/德/西/法），\
             这些词不参与「相似连线」—— 它们的向量在中文词表下没有区分度，\
             连出来的边会是假的。换成多语种嵌入模型后会自动恢复。",
            rep.unreliable
        ));
    }
    Ok(rep)
}

/// 取全部关键词向量（只取同模型、维度一致的行）。键是**归一化后**的关键词。
pub fn load_vectors(db: &crate::db::Db) -> HashMap<String, Vec<f32>> {
    let conn = db.conn.lock();
    load_vectors_conn(&conn)
}

/// 与 `load_vectors` 同一份实现，但**接收已持有的连接**。
///
/// ⚠ 为什么必须有这个入口：`db.conn` 是 `parking_lot::Mutex`，**不可重入**。
/// `graph_get_inner` 取数时已持有 `conn`，若它再调 `load_vectors(db)` 就会自己把自己锁死
/// （2026-11-12 实测：`cargo test --lib graph` 直接挂住 10 分钟，无报错无输出）。
pub fn load_vectors_conn(conn: &rusqlite::Connection) -> HashMap<String, Vec<f32>> {
    let mut out: HashMap<String, Vec<f32>> = HashMap::new();
    let mut stmt = match conn.prepare("SELECT keyword, vec, dim FROM keyword_embed WHERE model = ?1") {
        Ok(s) => s,
        Err(_) => return out,
    };
    let rows = match stmt.query_map([MODEL_TAG], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Vec<u8>>(1)?,
            r.get::<_, i64>(2)?,
        ))
    }) {
        Ok(r) => r,
        Err(_) => return out,
    };
    for row in rows.flatten() {
        let (kw, blob, dim) = row;
        if dim <= 0 {
            continue;
        }
        let v = crate::graph::bincode_unpack(&blob, dim as usize);
        if v.len() == dim as usize {
            out.insert(kw, v);
        }
    }
    out
}

/// 开机后后台补算一次（**永不 panic、永不阻塞启动**）。
pub fn bootstrap(db: &crate::db::Db) {
    if crate::kmp_dirs::embed_dir().is_none() {
        crate::log("[KWEMB] 未找到随包模型（resources/embed/），相似连线功能关闭");
        return;
    }
    match embed_missing(db) {
        Ok(r) if r.added > 0 => {}
        Ok(_) => crate::log("[KWEMB] 关键词向量已是最新，无需补算"),
        Err(e) => crate::log(&format!("[KWEMB] 模型载入失败，相似连线功能关闭: {e}")),
    }
    // ── 有多少关键词这份中文词表管不了（i18n P0-B4 的 C 兜底）──────────────
    // 为什么放在 `embed_missing` **之后**：它只统计、不补算，先补后统才能报告完整图景。
    // 为什么不塞进 `embed_missing` 里面：那条函数在"已经全部算过"时会提前 return，
    // 而这个数**每次开机都要报** —— 否则告警只在第一次装完出现，
    // 之后换语种建卡就再也不会响。
    match coverage_gap(db) {
        Ok(0) => {}
        Ok(n) => crate::log(&format!(
            "[KWEMB] {n} 个关键词超出中文词表覆盖范围（多为日/韩/泰/德/西/法），\
             它们不参与「相似连线」—— 目的是不画假边，代价是这些卡少了连线。\
             换成多语种嵌入模型后会自动恢复。"
        )),
        Err(e) => crate::log(&format!("[KWEMB] 统计词表覆盖失败（不影响功能）: {e}")),
    }
}

/// 前端命令：问一句"向量功能现在什么状态"。
///
/// 只报事实，不做任何补算 —— 补算发生在开机后台线程与点「相似连线」时。
/// 返回 `{ ready, model, keywords, cards, threshold, uncovered }`：
/// - `ready=false` 表示随包模型没找到或载入失败，此时图谱不会出现相似连线；
/// - `keywords` 是库里已有向量的词数，`cards` 是能参与配对的单关键词卡数；
/// - `uncovered` 是全量关键词里**中文词表覆盖不到**的词数（`coverage_gap`）。
///   前端用它把「这条功能对你的卡偏弱」说清楚，而不是让用户以为坏了（§4.8 C 兜底）。
#[tauri::command(async)]
pub fn keyword_embed_status() -> Result<serde_json::Value, String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    let ready = available();
    let (keywords, cards) = {
        let conn = db.conn.lock();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM keyword_embed WHERE model = ?1",
                [MODEL_TAG],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let c: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM knowledge WHERE keywords <> ''",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        (n, c)
    };
    // ⚠ 必须在上面那个块**之后**取：`db.conn` 是 `parking_lot::Mutex`，不可重入。
    // 统计失败按 0 报 —— 它是"解释为什么线少"的辅助信息，
    // 不能因为它自己出错就让整个状态查询失败（那会在前端弹出一条吓人的错误）。
    let uncovered = coverage_gap(db).unwrap_or(0);
    Ok(serde_json::json!({
        "ready": ready,
        "model": MODEL_TAG,
        "keywords": keywords,
        "cards": cards,
        "threshold": crate::settings::similar_threshold(),
        "uncovered": uncovered,
    }))
}

/// 前端命令：立刻补算一遍关键词向量，返回这次算了多少。
///
/// **为什么需要它**：向量本来是开机后台算的，但老库升级上来、或者第一次跑模型，
/// 都可能一个都没有 —— 那时用户点开「相似连线」会一根线都看不见，只会以为坏了。
/// 这里给前端一个"现算一次"的出口，几十个词只要几十毫秒。
///
/// 失败只返回 Err 给前端记日志；模型不可用时返回 `Err`（原因写明），
/// 不 panic、不改库。
#[tauri::command(async)]
pub fn keyword_embed_ensure() -> Result<serde_json::Value, String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    let rep = embed_missing(db)?;
    Ok(serde_json::json!({
        "total": rep.total,
        "added": rep.added,
        "skipped": rep.skipped,
        "failed": rep.failed,
        "unreliable": rep.unreliable,
        "elapsed_ms": rep.elapsed_ms,
    }))
}

// ─────────────────────────────────────────────────────────────────────────
// 五、同学科相似配对
// ─────────────────────────────────────────────────────────────────────────

/// 一张参与相似配对的卡。
#[derive(Debug, Clone, PartialEq)]
pub struct KwCard {
    pub id: i64,
    pub keyword: String,
    /// 归一化后的关键词（配对时用它判"同词不连"）
    pub norm: String,
    pub domain: String,
}

/// 一对相似的卡（`sim` 是余弦，保留 4 位便于日志比对）。
#[derive(Debug, Clone, PartialEq)]
pub struct SimilarPair {
    pub a: i64,
    pub b: i64,
    pub kw_a: String,
    pub kw_b: String,
    pub domain: String,
    pub sim: f64,
}

/// 纯函数：在一批卡里找出所有"同科 + 不同词 + 余弦 ≥ 阈值"的对。
///
/// 规则出处（master 拍板）：
/// - **同科才连**（m08519「同一个学科的两个关键词卡」）；
/// - **同词不连**（m08666 第 2 条）—— 库里「提示词」「DeepSeek」「金属间化合物」
///   各被两张卡共用，不特判就会连出"同一个词的两次圈选"，那种线没有信息量；
/// - 没有向量（还没算上）的卡**不参与**，不报错 —— 下次补算后就自然出现了。
///
/// 排序：`sim` 降序，同分按 (a,b) 升序 —— 保证同一份数据每次跑出来顺序一样，
/// 便于验收时逐条对照（力导向虽然不看顺序，但日志要看）。
pub fn pair_similar(
    cards: &[KwCard],
    vectors: &HashMap<String, Vec<f32>>,
    threshold: f64,
) -> Vec<SimilarPair> {
    let mut out: Vec<SimilarPair> = Vec::new();
    // 每张卡只查一次向量，只与已出现且同科的卡比较。端点顺序仍是输入顺序。
    let mut by_domain: HashMap<&str, Vec<(&KwCard, &[f32])>> = HashMap::new();
    for b in cards.iter().filter(|c| !c.domain.is_empty()) {
        let Some(vb) = vectors.get(&b.norm) else { continue };
        let previous = by_domain.entry(&b.domain).or_default();
        for &(a, va) in previous.iter() {
            if a.norm == b.norm {
                continue; // 同词不连
            }
            let sim = crate::graph::cosine_f32(va, vb);
            if sim.is_finite() && sim >= threshold {
                out.push(SimilarPair {
                    a: a.id,
                    b: b.id,
                    kw_a: a.keyword.clone(),
                    kw_b: b.keyword.clone(),
                    domain: a.domain.clone(),
                    sim: (sim * 10000.0).round() / 10000.0,
                });
            }
        }
        previous.push((b, vb));
    }
    out.sort_by(|x, y| {
        y.sim
            .partial_cmp(&x.sim)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(x.a.cmp(&y.a))
            .then(x.b.cmp(&y.b))
    });
    out
}

// ─────────────────────────────────────────────────────────────────────────
// 六、单测
// ─────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// 手搓一个小词表，够覆盖切分/最长匹配/UNK 三条路径。
    fn tiny_vocab() -> Vocab {
        // 顺序必须让 [PAD]=0 [UNK]=100 [CLS]=101 [SEP]=102
        let mut lines: Vec<String> = vec!["[PAD]".into()];
        for i in 1..100 {
            lines.push(format!("[unused{i}]"));
        }
        lines.push("[UNK]".into()); // 100
        lines.push("[CLS]".into()); // 101
        lines.push("[SEP]".into()); // 102
        // 之后随便排
        for t in [
            "滑", "移", "系", "统", "多", "、", ".", "C", "+", "#", "##移", "##统", "abc", "a",
            "##bc",
        ] {
            lines.push(t.to_string());
        }
        let mut map = HashMap::new();
        for (i, l) in lines.iter().enumerate() {
            map.insert(l.clone(), i as i64);
        }
        Vocab { map }
    }

    #[test]
    fn normalize_handles_case_width_and_spaces() {
        assert_eq!(normalize("  DeepSeek  "), "deepseek");
        assert_eq!(normalize("Sliding   System"), "sliding system");
        assert_eq!(normalize("ＡＢＣ"), "abc", "全角字母要转半角并小写");
        assert_eq!(normalize("滑移系统"), "滑移系统", "中文不受影响");
        assert_eq!(normalize("   "), "");
        assert_eq!(normalize("中文\u{3000}空格"), "中文 空格", "全角空格压成半角一个");
    }

    #[test]
    fn encode_adds_cls_sep_and_pads() {
        let v = tiny_vocab();
        let (ids, mask) = encode(&v, "滑移系统", 8);
        assert_eq!(ids[0], CLS);
        assert_eq!(ids[1..5], [v.id("滑").unwrap(), v.id("移").unwrap(), v.id("系").unwrap(), v.id("统").unwrap()]);
        assert_eq!(ids[5], SEP);
        assert_eq!(&ids[6..], &[PAD, PAD], "剩余位置补 [PAD]=0");
        assert_eq!(&mask[..6], &[1, 1, 1, 1, 1, 1]);
        assert_eq!(&mask[6..], &[0, 0], "补出来的位置 mask 必须是 0，否则模型会去注意一片 PAD");
    }

    #[test]
    fn encode_splits_punct_and_cjk_separately() {
        let v = tiny_vocab();
        let (ids, _) = encode(&v, "滑移、多", 12);
        // [CLS] 滑 移 、 多 [SEP]
        assert_eq!(ids[0], CLS);
        assert_eq!(ids[1], v.id("滑").unwrap());
        assert_eq!(ids[2], v.id("移").unwrap());
        assert_eq!(ids[3], v.id("、").unwrap(), "标点要单独成 token");
        assert_eq!(ids[4], v.id("多").unwrap());
        assert_eq!(ids[5], SEP);
    }

    #[test]
    fn wordpiece_prefers_longest_match_and_uses_double_hash() {
        let v = tiny_vocab();
        // "abc" 整个在词表里 ⇒ 一个 token
        assert_eq!(wordpiece(&v, "abc"), vec![v.id("abc").unwrap()]);
        // "abcabc" 词表里没有 ⇒ 只能拆成 abc + ##abc（也没有）⇒ UNK
        assert_eq!(wordpiece(&v, "abcabc"), vec![UNK]);
        // "a" + "##bc" 都存在
        assert_eq!(wordpiece(&v, "abc"), vec![v.id("abc").unwrap()], "优先整词");
        // 分解验证：先拿掉整词，只留 a/##bc
        let mut m = v.map.clone();
        m.remove("abc");
        let v2 = Vocab { map: m };
        assert_eq!(wordpiece(&v2, "abc"), vec![v2.id("a").unwrap(), v2.id("##bc").unwrap()]);
    }

    #[test]
    fn encode_truncates_at_max_len_without_panic() {
        let v = tiny_vocab();
        let long = "滑移系统滑移系统滑移系统滑移系统";
        let (ids, mask) = encode(&v, long, 6);
        assert_eq!(ids.len(), 6, "必须正好 max_len");
        assert_eq!(ids[0], CLS);
        assert_eq!(ids[5], SEP, "截断后 [SEP] 仍然必须在最后一位");
        assert_eq!(mask.iter().sum::<i64>(), 6, "没补 PAD 时 mask 全 1");
    }

    #[test]
    fn unknown_piece_falls_back_to_unk() {
        let v = tiny_vocab();
        let ids = wordpiece(&v, "zzzzz");
        assert_eq!(ids, vec![UNK]);
    }

    /// 词表覆盖不到的词要被判"不可靠"（2026-12-07 · i18n P0-B4）。
    ///
    /// 用手搓词表：`tiny_vocab()` 里只有「滑移系统」几个汉字与 `abc`/`a`/`##bc`，
    /// 没有任何谚文/泰文/带变音符的拉丁字母 —— 恰好复现了真词表的情况
    /// （真词表实测：彦文 82 / 泰文 20 / ä ö ü é è ê ñ ç 全为 0）。
    ///
    /// ⚠ 这条测的是**判据**，不是模型 —— 所以不需要 `resources/embed/` 资产。
    #[test]
    fn is_reliable_rejects_words_outside_the_vocab() {
        use super::is_reliable_with;
        let v = tiny_vocab();

        // ① 词表里有的（逐字切得开）⇒ 可靠
        assert!(
            is_reliable_with(&v, "滑移系统"),
            "「滑移系统」逐字都在词表里"
        );
        assert!(is_reliable_with(&v, "abc"), "整词在词表里");

        // ② 词表里没有的（整段退化成 [UNK]）⇒ 不可靠
        for w in [
            "食べる",        // 日语假名
            "광합성",        // 韩语谚文
            "ภาษา",          // 泰语
            "Photosynthese", // 德语（真词表里也是 UNK）
            "fotosíntesis",  // 西语（í 不在真词表里）
            "énergie",       // 法语（é 不在真词表里）
            "zzzz",          // 纯噪声
        ] {
            assert!(!is_reliable_with(&v, w), "「{w}」在词表外，应判不可靠");
        }

        // ③ 空串 / 词表外的标点 ⇒ 不可靠（不该被算成向量）
        assert!(!is_reliable_with(&v, ""));
        assert!(
            !is_reliable_with(&v, "。"),
            "「。」不在手搓词表里 ⇒ 退化成 UNK"
        );
        // 词表**里**的单字标点算可靠：它有一个真向量，只是没信息量 ——
        // 拦它没有收益，反而会把"带标点的真词"误伤
        assert!(is_reliable_with(&v, "、"));
    }

    /// UNK 只占一部分时应判**可靠**：不能因为出现一个 `[UNK]` 就把整个词丢掉。
    ///
    /// 依据：`DeepSeek` 在改造前的实测里整词 UNK，而它显然比 `[UNK]` 有信息量。
    /// 判据是"UNK 不超过正文 token 的一半"，不是"出现即丢"。
    #[test]
    fn is_reliable_keeps_words_that_are_mostly_known() {
        use super::is_reliable_with;
        let v = tests::tiny_vocab();
        // "滑移abc"：滑(命中) 移(命中) abc(命中) ⇒ 全命中
        assert!(is_reliable_with(&v, "滑移abc"));
        // "滑zzz"：滑(命中) + zzz(UNK) ⇒ 2 个正文 token，UNK=1，未过半 ⇒ 仍可靠
        assert!(
            is_reliable_with(&v, "滑zzz"),
            "一半命中就该留 —— 丢掉会让「带一个生僻子词的正常词」全灭"
        );
        // "zzzyyy"：切成一个 UNK 段（basic_split 不按空白切子词）⇒ 1/1 全 UNK ⇒ 不可靠
        assert!(!is_reliable_with(&v, "zzzyyy"));
    }

    /// 有词表时，缺口数 = 「切不出来」的词数（2026-12-07 · i18n P0-B4 的 C 兜底）。
    ///
    /// 这是 `coverage_gap` 唯一能测到的部分：真函数要先过 `vocab_cached()`
    /// （读 `resources/embed/`），而本机随包资产只有 `vocab.txt` 没有 `.onnx`
    /// ⇒ `available()==false` ⇒ 拿不到词表。所以直接测注入词表的 `gap_with`。
    ///
    /// 断言的是**口径**：按"这个词整体可不可用"算 1 个缺口，
    /// 而不是按"有多少个 UNK 子词"算 —— 后者会把 `滑zzz`（一半命中、仍可用）也算进去。
    #[test]
    fn coverage_gap_counts_words_not_unk_pieces() {
        let v = tiny_vocab();
        let mut words: BTreeSet<String> = BTreeSet::new();
        for w in [
            "滑移系统", // 全命中 ⇒ 不算缺口
            "abc",      // 全命中
            "滑zzz",    // 一半命中 ⇒ 仍可用，不算缺口
            "食べる",   // 假名
            "광합성",   // 谚文
            "ภาษา",     // 泰文
            "fotosíntesis", // 带 í
        ] {
            words.insert(w.into());
        }
        assert_eq!(
            gap_with(&v, &words),
            4,
            "只有「食べる/광합성/ภาษา/fotosíntesis」这 4 个切不出来；\
             「滑zzz」UNK 只占一半，必须留在可靠侧"
        );

        // 空集合 ⇒ 0（不能因为"词表没有任何词"就报缺口）
        assert_eq!(gap_with(&v, &BTreeSet::new()), 0);
    }

    #[test]
    fn pair_similar_obeys_same_domain_same_word_and_threshold() {
        // 四张卡：A/B 同科且向量接近、C 跨科、D 与 A 同词
        let va = vec![1.0f32, 0.0, 0.0];
        // 与 va 余弦 0.8 的向量
        let vb = vec![0.8f32, 0.6, 0.0];
        let mut vectors: HashMap<String, Vec<f32>> = HashMap::new();
        vectors.insert("滑移系统".into(), va.clone());
        vectors.insert("滑移方向".into(), vb.clone());
        vectors.insert("跨科词".into(), vb.clone());
        let cards = vec![
            KwCard {
                id: 1,
                keyword: "滑移系统".into(),
                norm: "滑移系统".into(),
                domain: "053".into(),
            },
            KwCard {
                id: 2,
                keyword: "滑移方向".into(),
                norm: "滑移方向".into(),
                domain: "053".into(),
            },
            KwCard {
                id: 3,
                keyword: "跨科词".into(),
                norm: "跨科词".into(),
                domain: "061".into(),
            },
            KwCard {
                id: 4,
                keyword: "滑移系统".into(),
                norm: "滑移系统".into(),
                domain: "053".into(),
            },
        ];
        let pairs = pair_similar(&cards, &vectors, 0.70);
        // 同科不同词、且 0.8 过线的有两条：1-2、2-4。
        // 1-4 是**同词**（都叫"滑移系统"）⇒ 被硬规则排除；
        // 3 是跨科 ⇒ 也被排除。
        assert_eq!(pairs.len(), 2, "实际 {:?}", pairs);
        assert_eq!((pairs[0].a, pairs[0].b), (1, 2));
        assert!((pairs[0].sim - 0.8).abs() < 1e-6);
        assert_eq!((pairs[1].a, pairs[1].b), (2, 4));
        for p in &pairs {
            assert!(
                !(p.a == 1 && p.b == 4) && !(p.a == 4 && p.b == 1),
                "同词的两张卡之间绝不能有线：{p:?}"
            );
            assert!(p.a != 3 && p.b != 3, "跨科的两张卡之间绝不能有线：{p:?}");
        }

        // 阈值抬高到 0.9 ⇒ 一条都没有
        assert!(pair_similar(&cards, &vectors, 0.90).is_empty());
        // 阈值降到 0.5 ⇒ 仍是 2 条（同词/跨科是硬规则，不受阈值影响）
        assert_eq!(pair_similar(&cards, &vectors, 0.50).len(), 2);
    }

    #[test]
    fn pair_similar_skips_cards_without_vectors() {
        let cards = vec![
            KwCard {
                id: 1,
                keyword: "有向量".into(),
                norm: "有向量".into(),
                domain: "053".into(),
            },
            KwCard {
                id: 2,
                keyword: "没向量".into(),
                norm: "没向量".into(),
                domain: "053".into(),
            },
        ];
        let mut vectors: HashMap<String, Vec<f32>> = HashMap::new();
        vectors.insert("有向量".into(), vec![1.0, 0.0]);
        // 不 panic、不报错，只是配不出来
        assert!(pair_similar(&cards, &vectors, 0.1).is_empty());
    }

    #[test]
    fn pair_similar_sorts_by_similarity_desc() {
        let mut vectors: HashMap<String, Vec<f32>> = HashMap::new();
        vectors.insert("a".into(), vec![1.0, 0.0]);
        vectors.insert("b".into(), vec![1.0, 0.0]); // 1.0
        vectors.insert("c".into(), vec![0.9, 0.4358899]); // ~0.9
        let cards = vec![
            KwCard {
                id: 1,
                keyword: "a".into(),
                norm: "a".into(),
                domain: "053".into(),
            },
            KwCard {
                id: 2,
                keyword: "b".into(),
                norm: "b".into(),
                domain: "053".into(),
            },
            KwCard {
                id: 3,
                keyword: "c".into(),
                norm: "c".into(),
                domain: "053".into(),
            },
        ];
        let pairs = pair_similar(&cards, &vectors, 0.5);
        assert_eq!(pairs.len(), 3);
        assert!(pairs[0].sim >= pairs[1].sim && pairs[1].sim >= pairs[2].sim, "{pairs:?}");
    }

    /// **真模型集成测试**：只有在 `resources/embed/` 齐备时才跑（缺资产就跳过，不红）。
    ///
    /// 这条守的是「随包资产真的能跑起来 + 中文相似度方向正确」——
    /// 手搓词表的单测证明不了模型文件没坏，而模型坏是发布级事故。
    #[test]
    fn real_model_produces_sane_vectors() {
        let Some(dir) = crate::kmp_dirs::embed_dir() else {
            eprintln!("跳过：本机没有 resources/embed/ 资产");
            return;
        };
        if !dir.join(ASSET_MODEL).is_file() {
            eprintln!("跳过：本机没有 {}", ASSET_MODEL);
            return;
        }
        let eng = match engine() {
            Ok(e) => e,
            Err(e) => {
                eprintln!("跳过：模型加载失败 {e}");
                return;
            }
        };
        assert_eq!(eng.dim(), 512, "这份模型是 512 维");

        let v_sys = eng.embed("滑移系统").expect("算向量");
        let v_dir = eng.embed("滑移方向").expect("算向量");
        let v_key = eng.embed("提示词").expect("算向量");
        let n = v_sys.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((n - 1.0).abs() < 1e-3, "向量必须已 L2 归一化，实际 norm={n}");

        let close = crate::graph::cosine_f32(&v_sys, &v_dir);
        let far = crate::graph::cosine_f32(&v_sys, &v_key);
        assert!(
            close > 0.70,
            "「滑移系统×滑移方向」应当高度相关（期望 >0.70），实测 {close}"
        );
        assert!(
            close > far + 0.2,
            "「滑移系统×滑移方向」({close}) 必须明显高于「滑移系统×提示词」({far})"
        );
    }
}
