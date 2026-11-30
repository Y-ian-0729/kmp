//! 去重键的**唯一实现** + 落库前判据（最终方案 · 批 B · P0-1a）。
//!
//! ## 为什么要有这个模块
//!
//! 去重键（L1 精确 / L2 归一化）原先只有一份实现，藏在 `card_writer.rs` 内部，
//! 且只服务于**写卡线程**。而落库发生在更早的一步：
//!
//! ```text
//! 判读 → [T04] 落库(SQLite) → 投递 CardCmd → 写卡线程: validate → L1/L2 去重 → 写 .md
//!                                    ↑ 去重在这里，太晚了
//! ```
//!
//! ⇒ 同一段原文圈两次 = **DB 两行 + Vault 一个文件**（实测 793 vs 512，差 281）。
//! 「事实源 = 本 Vault」因此不成立：从 Vault 重建会丢那 281 条。
//!
//! 现在键的实现在这里，**写卡线程与落库前判据共用同一份**。哈希算法一旦分叉，
//! 「复用哪张卡」与「跳过哪次写文件」就会指向不同的卡，而两边都不报错。
//!
//! ## 职责边界
//!
//! 只做「内容指纹 + 查重/登记」，**不碰 Vault、不碰 `CardCmd`、不解析卡片**。
//! 落盘仍是 `card_writer` 的职责，本模块不写任何文件。
//!
//! ## 锁纪律
//!
//! `decide` / `mark` 各自**取锁放锁**（`parking_lot::Mutex` 不可重入，持锁期间再取
//! 会挂死且不报错）。**严禁**在调用方已持有 `db.conn` 的期间调它们；
//! 也**不要**把二者与 `knowledge::insert_knowledge` 包进同一个外层事务
//! （后者内部先 `code::alloc_code` → `with_tx` 再自己 `db.conn.lock()`，会死锁）。

use crate::db::Db;
use sha1::{Digest, Sha1};
use std::hash::{Hash, Hasher};

/// `DefaultHasher::new()` 使用固定 seed，跨进程/跨运行确定性一致
/// （`SipHasher13` 的 key 为全零常量，不是随机种子）—— 这是把哈希持久化到磁盘的前提。
pub(crate) fn stable_hash(v: &(impl Hash + ?Sized)) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

/// L1 精确指纹：`(原文, "\u{1}", verdict)`。
///
/// 分隔符不是装饰：元组哈希会把各字段顺序拼进同一个流，
/// 不加分隔时 `("ab","c")` 与 `("a","bc")` 会撞同一个值。
pub fn l1_hash(evidence: &str, verdict: &str) -> u64 {
    stable_hash(&(evidence, "\u{1}", verdict))
}

/// L2 归一化：只留字母/数字并统一小写（去空白、标点、符号），CJK 保留。
///
/// ⚠ 已知代价：`"A+B"` 与 `"AB"` 会判为同一张卡。这是**刻意**的（同一个知识点的
/// 两种写法），但会被误合并 —— 故 `decide` 命中 L2 时在调用方留日志供抽查。
pub fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// L2 归一化指纹：分隔符 `"\u{2}"`（与 L1 不同，两种指纹之间也不会互撞）。
pub fn norm_hash(evidence: &str, verdict: &str) -> u64 {
    stable_hash(&(normalize(evidence), "\u{2}", normalize(verdict)))
}

/// 16 位小写十六进制。
///
/// **为什么存文本而不是 INTEGER**：`u64` 的最高位会让 `as i64` 变成负数，
/// 而 SQLite 的 `INTEGER` 是有符号 64 位 —— 存进去再读回来虽然位模式一致，
/// 但任何一次「顺手 abs / 比较为零」都会出错。文本表示没有这个陷阱，且能直接肉眼比对。
pub fn hash_hex(h: u64) -> String {
    format!("{h:016x}")
}

// ── 内容键 text_key（学习区批1）──────────────────────────────────────────────
//
// 为什么另起一套摘要，而不是复用上面的 `stable_hash`：
//   `l1_hash` / `norm_hash` 是**进程内去重**用的指纹，`stable_hash` 是
//   `DefaultHasher`（SipHash13）—— 它的输出只在本工具链内自洽（`l1_hash` 已用
//   `GOLDEN_L1` 常量把"换实现即炸"钉死）。而 `text_key` 会**写进卡片 frontmatter
//   并被跨运行反查**（L1 复用命中），它是磁盘上的长期契约 ⇒ 用一个**规范算法**。
//
// SHA-1 的碰撞弱点在这里不构成威胁：用途是内容寻址/去重，不是签名。

/// `sha1(s)` 的 40 位小写十六进制。
pub fn sha1_hex(s: &str) -> String {
    sha1_bytes_hex(s.as_bytes())
}

/// `sha1(bytes)` 的 40 位小写十六进制。
///
/// 为什么要有**字节**版（批5）：图片公式转 LaTeX 的缓存键必须是 `sha1(图片字节)`
/// （开工指令 §八.3 —— 键取图片内容，同一张公式图换一篇文档仍然命中）。
/// 若在这里另写一份摘要循环，就出现了第二套实现；`sha1_hex` 改为转调本函数，
/// 保证全仓只有一条摘要路径。
pub fn sha1_bytes_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut h = Sha1::new();
    h.update(bytes);
    let out = h.finalize();
    let mut hex = String::with_capacity(40);
    for b in out.iter() {
        // 写入 String 不会失败；显式忽略以避开 unwrap（本模块的既有纪律）
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

/// 内容键（**所有卡都要有**）：`sha1(normalize(title))`。
///
/// 与 `l1_hash` 的分工：`l1_hash` 含 verdict（同原文不同判读算两张卡）；
/// `text_key` 只认内容本身 —— 「跨文档复用」（同一术语在 A、B 两篇点两次 → 同一张卡）
/// 靠的就是它。归一用本模块的 `normalize`，**不另写一份**（算法分叉是本模块存在的理由）。
pub fn text_key_from_title(title: &str) -> String {
    sha1_hex(&normalize(title))
}

/// 落库前判据的结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// 库中无同内容行 ⇒ 正常新建。
    New,
    /// 命中既有行 ⇒ **复用**：不新建 `knowledge` 行、不写第二个 `.md`。
    Reuse { kid: i64, code: String, title: String },
}

/// 落库前在同一把锁内查一次内容指纹（P0-1a 的核心）。
///
/// **为什么不按 `baseline_knowledge_id` 过滤**（这是对方案 A 的一处收敛）：
/// 老行在 V10 之后 `l1_hash`/`norm_hash` 均为 `NULL`，`= ?` 天然不命中 ⇒
/// 「老行不参与去重」已经由 NULL 表达得足够好。若再叠一层 `id > baseline`，
/// 则 `baseline` 一旦过期（`knowledge.rs` 里那次「清库没重置 baseline ⇒
/// 第一张新卡被静默漏掉」的血证）会让去重**静默失效** —— 而去重失效的表现是
/// 「281 重新长大」，不是报错。少一个静默失效源比多一层保险更值。
///
/// `evidence` 为空 ⇒ 直接返回 `New`：空串哈希虽然稳定，但 `validate()` 会拒卡
/// （`card_writer` 的 `evidence_text` 非空校验），去重语义在这里被透支没有意义。
pub fn decide(db: &Db, evidence: &str, verdict: &str) -> Result<Decision, String> {
    if evidence.trim().is_empty() {
        return Ok(Decision::New);
    }
    let l1 = hash_hex(l1_hash(evidence, verdict));
    let norm = hash_hex(norm_hash(evidence, verdict));
    let conn = db.conn.lock();
    // 两个**单列索引** + `OR` ⇒ SQLite 走 index-or-optimization（两个索引各扫一次再合并）。
    let hit: Option<(i64, String, String)> = conn
        .query_row(
            "SELECT id, code, title FROM knowledge
              WHERE l1_hash = ?1 OR norm_hash = ?2
              ORDER BY id DESC LIMIT 1",
            rusqlite::params![l1, norm],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .ok();
    drop(conn);
    Ok(match hit {
        Some((kid, code, title)) => Decision::Reuse { kid, code, title },
        None => Decision::New,
    })
}

/// 图片指纹（**图片-only 卡**的去重键）：`sha1(PNG 字节)`。
///
/// 为什么不复用 `l1_hash(evidence, verdict)`：图片-only 时 evidence 是空串，
/// 而 `decide` 对空证据直接返回 `New` —— 同一块图重复圈会出多张卡。
/// 指纹**不含 verdict**：同一张图的两次回答措辞必然不同，掺进去等于没有去重。
/// 读不到文件/空文件返回 `None`（调用方退回原行为，不阻断落库）。
pub fn image_key(png_path: &str) -> Option<String> {
    let bytes = std::fs::read(png_path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(sha1_bytes_hex(&bytes))
}

/// 图片去重判据（与 `decide` 同形状、同一把锁纪律：自己取放锁，不可重入）。
pub fn decide_by_image(db: &Db, image_hash: &str) -> Result<Decision, String> {
    if image_hash.trim().is_empty() {
        return Ok(Decision::New);
    }
    let conn = db.conn.lock();
    let hit: Option<(i64, String, String)> = conn
        .query_row(
            "SELECT id, code, title FROM knowledge WHERE image_hash = ?1 ORDER BY id DESC LIMIT 1",
            [image_hash],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
        )
        .ok();
    drop(conn);
    Ok(match hit {
        Some((kid, code, title)) => Decision::Reuse { kid, code, title },
        None => Decision::New,
    })
}

/// 登记图片指纹（`decide_by_image` 的下半场）。空指纹 = 无操作。
pub fn mark_image(db: &Db, kid: i64, image_hash: &str) -> Result<(), String> {
    if image_hash.trim().is_empty() {
        return Ok(());
    }
    let conn = db.conn.lock();
    conn.execute(
        "UPDATE knowledge SET image_hash = ?1 WHERE id = ?2",
        rusqlite::params![image_hash, kid],
    )
    .map_err(|e| format!("image_hash 登记失败: {e}"))?;
    Ok(())
}

/// 把本次内容指纹登记到刚插入的行上（`decide` 的下半场）。
///
/// 失败**不应阻断落库**：该行退化为「老行语义」（下次不命中）⇒ 最多多写一张卡，
/// 不会写错卡。调用方记日志即可。
pub fn mark(db: &Db, kid: i64, evidence: &str, verdict: &str) -> Result<(), String> {
    let l1 = hash_hex(l1_hash(evidence, verdict));
    let norm = hash_hex(norm_hash(evidence, verdict));
    let conn = db.conn.lock();
    let n = conn
        .execute(
            "UPDATE knowledge SET l1_hash=?1, norm_hash=?2 WHERE id=?3",
            rusqlite::params![l1, norm, kid],
        )
        .map_err(|e| format!("去重键写入失败: {e}"))?;
    if n == 0 {
        return Err(format!("去重键无匹配行 kid={kid}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    /// ⚠ **算法指纹**：这个常量存在的唯一目的是「后人换哈希实现时立刻炸」。
    /// 一旦它变了，磁盘上所有 `card_dedup.json` 与 `knowledge.l1_hash` 都会静默失效
    /// （表现为「去重不再命中」而不是报错）。**不要为了方便改它**；
    /// 真要换算法，必须同时给出旧值迁移方案。
    /// ⚠ 实测值（2026-09-23 首次运行本测试时，由 `cargo test` 的失败输出冻结）：
    ///
    /// ```text
    /// left: 3357908692213261821
    /// ```
    ///
    /// 它不是「大概对」的数 —— 它是本机 `DefaultHasher` 在
    /// `("a", "\u{1}", "b")` 上的逐位结果。任何人换掉哈希实现或分隔符，
    /// 这条断言立刻红，而**不是**等到线上发现「去重不再命中」。
    const GOLDEN_L1: u64 = 3357908692213261821;

    #[test]
    fn l1_hash_golden() {
        assert_eq!(
            l1_hash("a", "b"),
            GOLDEN_L1,
            "L1 哈希算法变了 ⇒ 老 library 的指纹全部作废"
        );
    }

    #[test]
    fn l1_hash_separator_prevents_collision() {
        assert_ne!(l1_hash("ab", "c"), l1_hash("a", "bc"), "缺分隔符会撞键");
        assert_ne!(l1_hash("a", "b"), l1_hash("b", "a"), "字段顺序必须参与哈希");
    }

    #[test]
    fn norm_hash_ignores_punctuation_case_and_space() {
        let a = norm_hash("所有权，与 借用!", "已懂");
        let b = norm_hash("所有权与借用", "已懂");
        assert_eq!(a, b, "L2 应忽略标点/空白/大小写");
        assert_ne!(
            l1_hash("所有权，与 借用!", "已懂"),
            l1_hash("所有权与借用", "已懂"),
            "L1 是精确指纹，不能忽略标点"
        );
    }

    #[test]
    fn hash_hex_is_16_lowercase_hex() {
        let s = hash_hex(l1_hash("a", "b"));
        assert_eq!(s.len(), 16);
        assert!(s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }

    // ── text_key（学习区批1）──────────────────────────────────────────────

    /// ⚠ **算法指纹**（与 `GOLDEN_L1` 同款纪律）：这些是 SHA-1 的**官方向量**
    /// （FIPS 180-1 / RFC 3174 的 `""`、`"abc"`、56 字节多块样例）。
    /// 一旦有人把 `sha1_hex` 换成别的摘要，磁盘上所有卡片的 `text_key` 立刻作废
    /// —— 表现是「L1 复用不再命中」而不是报错。这条断言就是那个报警器。
    #[test]
    fn sha1_hex_matches_official_vectors() {
        assert_eq!(sha1_hex(""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1_hex("abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            sha1_hex("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        // 40 位小写十六进制
        let s = sha1_hex("任意中文");
        assert_eq!(s.len(), 40);
        assert!(s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }

    /// `text_key` 认内容、不认写法：标点/空白/大小写差异必须同键
    /// （与 `norm_hash` 同口径，因为两者共用同一个 `normalize`）。
    #[test]
    fn text_key_ignores_punctuation_case_and_space() {
        assert_eq!(
            text_key_from_title("梯度下降"),
            text_key_from_title(" 梯度 下降！")
        );
        assert_eq!(
            text_key_from_title("Rust Ownership"),
            text_key_from_title("rust,ownership")
        );
        // 不同内容必须不同键
        assert_ne!(text_key_from_title("梯度下降"), text_key_from_title("链式法则"));
    }

    /// 建一行最小可用的 knowledge（path 行 + knowledge 行），返回 kid。
    fn seed_row(db: &Db, code: &str, title: &str) -> i64 {
        let conn = db.conn.lock();
        conn.execute(
            "INSERT OR IGNORE INTO path(path_no,path_key,kind,label,answer_seq,created_at)
             VALUES ('0001','test:probe','unknown','探针',0,1700000000000)",
            [],
        )
        .expect("path 插入");
        conn.execute(
            "INSERT INTO knowledge(code,path_id,title,summary,body_md,created_at,updated_at)
             VALUES (?1,(SELECT id FROM path WHERE path_key='test:probe'),?2,'s','b',1700000000000,1700000000000)",
            rusqlite::params![code, title],
        )
        .expect("knowledge 插入");
        conn.last_insert_rowid()
    }

    #[test]
    fn decide_reuse_and_mark() {
        let db = open_in_memory().expect("内存库");
        assert_eq!(decide(&db, "Rust 所有权", "已懂").unwrap(), Decision::New);
        let kid = seed_row(&db, "00010001", "所有权");
        mark(&db, kid, "Rust 所有权", "已懂").expect("登记指纹");

        match decide(&db, "Rust 所有权", "已懂").unwrap() {
            Decision::Reuse { kid: got, code, title } => {
                assert_eq!(got, kid);
                assert_eq!(code, "00010001");
                assert_eq!(title, "所有权");
            }
            other => panic!("应命中 L1，实得 {other:?}"),
        }
        // L2：标点/空白差异仍应命中同一张
        assert!(matches!(
            decide(&db, "Rust，所有权!", "已懂").unwrap(),
            Decision::Reuse { .. }
        ));
        // 换一个字 ⇒ 新卡
        assert_eq!(decide(&db, "Rust 所有权模型", "已懂").unwrap(), Decision::New);
        // verdict 变了也是另一张（L1 含 verdict）
        assert_eq!(decide(&db, "Rust 所有权", "没懂").unwrap(), Decision::New);
    }

    #[test]
    fn decide_ignores_legacy_null_hash() {
        let db = open_in_memory().expect("内存库");
        seed_row(&db, "00010001", "所有权"); // 未 mark ⇒ l1_hash/norm_hash 为 NULL
        assert_eq!(
            decide(&db, "Rust 所有权", "已懂").unwrap(),
            Decision::New,
            "老行（NULL 指纹）不得参与去重"
        );
    }

    /// B6：图片指纹同 sha1 ⇒ 第二次必须 Reuse（文字证据为空时的唯一去重路径）。
    #[test]
    fn decide_by_image_reuses_same_hash() {
        let db = open_in_memory().expect("内存库");
        let kid = seed_row(&db, "00010002", "截图卡");
        assert_eq!(
            decide_by_image(&db, "deadbeef").unwrap(),
            Decision::New,
            "未登记的指纹必须判 New"
        );
        mark_image(&db, kid, "deadbeef").expect("登记图片指纹");
        match decide_by_image(&db, "deadbeef").unwrap() {
            Decision::Reuse { kid: got, .. } => assert_eq!(got, kid),
            other => panic!("同指纹应 Reuse，实得 {other:?}"),
        }
        // 反向对照：换一个指纹不得命中（否则等于"永远复用第一张"）
        assert_eq!(decide_by_image(&db, "cafebabe").unwrap(), Decision::New);
        // 空指纹 = 不参与去重
        assert_eq!(decide_by_image(&db, "  ").unwrap(), Decision::New);
    }

    #[test]
    fn decide_treats_empty_evidence_as_new() {
        let db = open_in_memory().expect("内存库");
        assert_eq!(decide(&db, "", "已懂").unwrap(), Decision::New);
        assert_eq!(decide(&db, "   ", "已懂").unwrap(), Decision::New);
    }
}
