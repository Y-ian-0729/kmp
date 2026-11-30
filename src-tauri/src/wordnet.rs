// KMP · 词库（WordNet 精简库）接入层
//
// ── 这个模块现在负责什么 ──────────────────────────────────────────────────
// 2026-10-21 之后（master 拍板 m02862 / m03015 / m03097），本模块**只剩一件事**：
//   **给一张卡（或一个词）定学科类别**，用 ISCED-F 2013 第二层的 29 个类别之一。
//
// 它**不再**做「补同义词 / 补上位词 / 把长术语翻译成短词」那套扩展 ——
// 那套是上一版 `expand_concept()` 干的，实测会把「参考面的变化」这张卡
// 从 1 个关键词（`参考面`）撑到 5 个（多了 `基准面` 同义派生、`塑性变形` 上位派生），
// master 的原话是「我根本就没有其他关键词」。**关键词只认模型从圈选里看到的原词**，
// 所以派生逻辑已整块删除，不要加回来。
//
// 定类别的两条路（master 拍板：「模型判为主 + 词库校验兜底」）：
//   ① 主路：模型在判读时直接给 `card_domain`（整张卡一个，见 `judge::domains`）；
//   ② 兜底：模型没给 / 给的代号不在白名单里 ⇒ 拿这张卡的关键词逐个查词库，
//      统计票数取最多的那个（`vote_class`）。票数打平时按关键词顺序取先出现的，
//      不做随机、不做加权 —— 打平本身就是信息量不足，多绕一层只会更难解释。
//
// ── 词库里的类别是怎么来的（不是运行时算的）────────────────────────────────
// `vocab.isced` 列：每个词一个 ISCED 3 位代号，**造库时离线算好**
// （`wordnet/tools/s16_build_isced_db.py`）。算法：把全量词库 `ai_rel` 的
// 「同义/上下位/同类/相关」四类边按权重 3/2/2/1 累计到 117 个旧学科代号上，
// 再用 `LEGACY_TO_ISCED` 映射到 29 类，取票数最多的那个当主类。
// 实测覆盖 141,567 / 142,252 = **99.5%**；留一验证准确率 **96.4%**
// （`_scratch/probe_map_offline.py`、`_scratch/word_class_29.json`）。
//
// ⚠ 为什么不运行时按边算：出货库为省体积砍掉了「相关」边（占全库一半），
//   运行时只有 58.7% 的词能算出类别；离线算能把「相关」也算进去，覆盖到 99.5%。
//   这条是体积累计出来的结论，不是口味问题。
//
// ── 为什么单独开一个只读连接 ─────────────────────────────────────────────
// App 主库（kmp-v2.db）是 24 表的业务库，词库是另一个 36 MB 的文件。两者
// schema 完全不同，硬塞进同一个 Db 会污染迁移。所以这里用**独立只读连接**，
// 打开失败一律返回 None（词库功能静默关闭，绝不阻塞主链路）。
//
// ── 手机端现在也有了（2026-10-23 起）─────────────────────────────────────
// 原先这里写的是「Android 上 resource_dir() 返回 `asset://localhost/` URI，
// sqlite 打不开 ⇒ 安卓返回 None」（m01448 拍板：手机端暂不随包带字典）。
// 那个结论**到今天仍然对** —— 原地读 APK 里的资源确实不行。
//
// ★ 但 master m00450 拍板「把词库带上安卓」，所以换了一条路：
//   ① APK 打包时 `bundle.resources` 里的 `resources/kmp-wn.db` 会落进 assets；
//   ② `MainActivity.ensureWordnetDb()`（`android-app/MainActivity.kt`，在
//      `super.onCreate` **之前**跑）把它流式拷到 App 私有目录 `dataDir/kmp-wn.db`；
//   ③ 本文件的 `open()` 照旧只吃"一个真实文件路径"，什么都不用改；
//   ④ `kmp_dirs::wordnet_db_path()` 的安卓分支现在返回那个路径（文件不存在仍返回 None）。
//
// ⚠ 「文件不存在仍返回 None」这条降级必须保留：拷贝失败 / 老版本 App 没拷过时，
//   功能退回「只用模型给的 card_domain」，不报错、不留假按钮。

use std::collections::HashMap;
use std::path::Path;

/// 一个词在词库里的样子。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LexEntry {
    /// 该词是否在词库里出现过
    pub known: bool,
    /// 出度（当源头词的关系条数）
    pub deg: i64,
    /// ISCED-F 2013 第二层类别代号（3 位，如 `071`）。查不到 = None。
    ///
    /// 来源是造库时离线算好的 `vocab.isced` 列（见模块头）。旧版库没有这一列，
    /// 此时恒为 None —— 调用方应落到「未分类」，**绝不猜一个最近的类别顶上**。
    pub class: Option<String>,
}

/// 词库句柄（独立只读连接）。
///
/// `conn` 用 parking_lot::Mutex 包着，和主库 `db::Db` 同一套并发口径。
/// 但类别查询**不走 conn** —— 词表连类别一起常驻内存，圈选时零查询开销。
pub struct Wordnet {
    conn: parking_lot::Mutex<rusqlite::Connection>,
    /// 词表常驻内存：键是 `normalize(lemma)`（全角转半角 + 小写 + 去空白）。
    /// 实测 14.2 万词载入约 130 ms，换来建图时零查询开销。
    vocab: HashMap<String, LexEntry>,
    /// 词库里出现的标准写法（与 vocab 同键），用于把模型写的大小写纠正过来。
    forms: HashMap<String, String>,
}

impl Wordnet {
    /// 打开词库。文件不存在 / 打不开 / 表不全 ⇒ 返回 None（功能静默关闭）。
    pub fn open(path: &Path) -> Option<Self> {
        if !path.exists() {
            return None;
        }
        let conn = rusqlite::Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .ok()?;
        // 只读连接不需要 WAL；busy_timeout 防止偶发被别的进程锁住
        let _ = conn.busy_timeout(std::time::Duration::from_millis(1000));

        // 表不全（旧版本库 / 坏库）当作没有
        let ok: i64 = conn
            .query_row(
                "select count(*) from sqlite_master where type='table' \
                 and name in ('vocab','rel','domain')",
                [],
                |r| r.get(0),
            )
            .ok()?;
        if ok != 3 {
            return None;
        }

        // `isced` 列是 V17（2026-10-21）才有的。旧库没有它 ⇒ 类别全为 None，
        // 功能降级但**不报错**（升级词库前的过渡期必须能跑）。
        let has_isced: i64 = conn
            .query_row(
                "select count(*) from pragma_table_info('vocab') where name='isced'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let sql = if has_isced > 0 {
            "select lemma, deg, coalesce(isced,'') from vocab"
        } else {
            "select lemma, deg, '' from vocab"
        };

        let mut vocab: HashMap<String, LexEntry> = HashMap::new();
        let mut forms: HashMap<String, String> = HashMap::new();
        {
            let mut stmt = conn.prepare(sql).ok()?;
            let rows = stmt
                .query_map([], |r| {
                    let lemma: String = r.get(0)?;
                    let deg: i64 = r.get(1)?;
                    let isced: String = r.get(2)?;
                    Ok((lemma, deg, isced))
                })
                .ok()?;
            for (lemma, deg, isced) in rows.flatten() {
                let n = normalize(&lemma);
                if n.is_empty() {
                    continue;
                }
                let e = LexEntry {
                    known: true,
                    deg,
                    class: if isced.trim().is_empty() {
                        None
                    } else {
                        Some(isced.trim().to_string())
                    },
                };
                // 同一归一词出现多次时保留度数最大的（防御坏数据）
                let better = match vocab.get(&n) {
                    Some(old) => deg > old.deg,
                    None => true,
                };
                if better {
                    vocab.insert(n.clone(), e);
                    forms.insert(n, lemma);
                }
            }
        }

        Some(Wordnet {
            conn: parking_lot::Mutex::new(conn),
            vocab,
            forms,
        })
    }

    /// 词表大小（自检/日志用）。
    pub fn vocab_len(&self) -> usize {
        self.vocab.len()
    }

    /// 查一个词在不在词库、出度多少（大小写/全角不敏感）。
    pub fn lookup(&self, word: &str) -> LexEntry {
        let n = normalize(word);
        if n.is_empty() {
            return LexEntry::default();
        }
        self.vocab.get(&n).cloned().unwrap_or_default()
    }

    /// 词库里的**标准写法**（把用户/模型写的大小写、全半角纠正过来）。
    /// 查不到返回 None —— 绝不拿原词硬凑。
    pub fn canonical_form(&self, word: &str) -> Option<String> {
        self.forms.get(&normalize(word)).cloned()
    }

    /// 一个词的 ISCED 类别代号（查不到 = None，不猜）。
    pub fn class_of(&self, word: &str) -> Option<String> {
        self.lookup(word).class
    }

    /// 一批词投票出**一个**类别（master 拍板：「票数最多的」）。
    ///
    /// 用途：模型没给 `card_domain` 时，拿这张卡的关键词去词库兜底。
    /// 规则刻意简单：只数**查得到类别**的词，票数最多者胜；
    /// 打平时按传入顺序取先出现的（关键词本身就是按重要性排过序的）。
    /// 一个都查不到 ⇒ None（调用方落到「未分类」）。
    pub fn vote_class(&self, words: &[String]) -> Option<String> {
        let mut order: Vec<String> = Vec::new();
        let mut count: HashMap<String, usize> = HashMap::new();
        for w in words {
            let Some(c) = self.class_of(w) else { continue };
            let n = count.entry(c.clone()).or_insert(0);
            if *n == 0 {
                order.push(c);
            }
            *n += 1;
        }
        // 按出现顺序找最大票（不用 sort：稳定性在这里是可读性，不是性能）
        let mut best: Option<(&String, usize)> = None;
        for c in &order {
            let v = count.get(c).copied().unwrap_or(0);
            if best.map(|(_, bv)| v > bv).unwrap_or(true) {
                best = Some((c, v));
            }
        }
        best.map(|(c, _)| c.clone())
    }

    /// 类别代号 → 类别名。
    ///
    /// 先查词库的 `domain` 表（造库时写进去的 29 类），查不到再退回
    /// judge crate 里的内嵌常量 `ISCED_FIELDS` —— 手机上没词库文件时，
    /// 名称照样显示得出来（那份常量是编进二进制的）。
    pub fn domain_name(&self, code: &str) -> Option<String> {
        let c = code.trim();
        if c.is_empty() {
            return None;
        }
        let conn = self.conn.lock();
        if let Ok(v) = conn.query_row(
            "select name from domain where code = ?1",
            rusqlite::params![c],
            |r| r.get::<_, String>(0),
        ) {
            return Some(v);
        }
        kmp_judge::domains::domain_name(c).map(|s| s.to_string())
    }

    /// 词库 `domain` 表里的类别清单（造库后是 29 类）。
    pub fn domain_list(&self) -> Vec<(String, String)> {
        let conn = self.conn.lock();
        let mut out = Vec::new();
        if let Ok(mut stmt) = conn.prepare("select code, name from domain order by code") {
            if let Ok(rows) =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            {
                for row in rows.flatten() {
                    out.push(row);
                }
            }
        }
        out
    }
}

// ── 全局句柄（与 `db::global()` 同一套写法）──────────────────────────────
//
// 为什么用 `OnceLock<Option<Wordnet>>` 而不是 `OnceLock<Wordnet>`：
//   「词库缺失」是**合法且会被缓存**的状态（安卓、或用户删了文件）。
//   用 Option 包住 ⇒ 首次尝试失败后不再每次圈选都去 stat 一遍磁盘，
//   语义也直白：`global()` 返回 None 就是「这台机器没词库，按无词库跑」。
static GLOBAL_WN: std::sync::OnceLock<Option<Wordnet>> = std::sync::OnceLock::new();

/// 启动期调用一次：按路径打开词库并挂成全局句柄。
///
/// 返回 `true` = 词库可用；`false` = 文件不在/坏了/表不全（**功能静默关闭**）。
/// 重复调用只会返回第一次的结果（`OnceLock` 语义），不会换库。
pub fn init_global(path: Option<&Path>) -> bool {
    let slot = GLOBAL_WN.get_or_init(|| match path {
        Some(p) => Wordnet::open(p),
        None => None,
    });
    let ok = slot.is_some();
    if ok {
        let n = slot.as_ref().map(|w| w.vocab_len()).unwrap_or(0);
        let with_class = slot
            .as_ref()
            .map(|w| {
                w.vocab
                    .values()
                    .filter(|e| e.class.is_some())
                    .count()
            })
            .unwrap_or(0);
        crate::log(&format!(
            "[WORDNET] 词库已就绪 词表={} 有类别={} path={}",
            n,
            with_class,
            path.map(|p| p.display().to_string()).unwrap_or_default()
        ));
        if with_class == 0 {
            // 旧库（没有 isced 列）→ 兜底定类这件事整体失效。
            // 这条日志是唯一线索，不能不记。
            crate::log(
                "[WORDNET] 词库没有 isced 列 ⇒ 学科兜底不可用（仍可用模型给的 card_domain）",
            );
        }
    } else {
        // 这条日志是「词库为什么没生效」的唯一线索，不能不记。
        // 2026-10-23 起安卓端**也算异常**了：词库随包带、启动时拷到私有目录，
        // 正常情况这里不该出声。真出声了，去看 `[KMPWordnet]` 那条 Kotlin 日志
        // （拷贝失败/半截库/路径不一致），或者 app 是没重装的老版本。
        crate::log(&format!(
            "[WORDNET] 词库不可用 ⇒ 学科只能靠模型判（不影响关键词与连图）path={}",
            path.map(|p| p.display().to_string()).unwrap_or_else(|| "—".into())
        ));
    }
    ok
}

/// 取全局词库句柄（未初始化 / 不可用都返回 None → 调用方**静默跳过**，绝不 panic）。
pub fn global() -> Option<&'static Wordnet> {
    GLOBAL_WN.get().and_then(|o| o.as_ref())
}

/// 归一化：去空白 + 全角转半角 + 小写。
/// 与 `graph::normalize_kw` / `concept::normalize` **必须同口径**（三处一致）。
pub fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| {
            let u = c as u32;
            if (0xFF01..=0xFF5E).contains(&u) {
                char::from_u32(u - 0xFEE0).unwrap_or(c)
            } else {
                c
            }
        })
        .flat_map(|c| c.to_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// 极简临时目录（不引入新依赖）。
    mod tempdir_lite {
        use std::path::{Path, PathBuf};
        pub struct TempDir(PathBuf);
        impl TempDir {
            pub fn new() -> std::io::Result<Self> {
                let mut p = std::env::temp_dir();
                let n = format!(
                    "kmp_wn_test_{}_{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0)
                );
                p.push(n);
                std::fs::create_dir_all(&p)?;
                Ok(TempDir(p))
            }
            pub fn path(&self) -> &Path {
                &self.0
            }
        }
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    /// 造一个临时小词库（不依赖真实 36MB 文件，单测可离线跑）。
    /// `with_isced=false` 用来模拟**升级前**的旧库（没有 isced 列）。
    fn fixture_with(with_isced: bool) -> (tempdir_lite::TempDir, PathBuf) {
        let dir = tempdir_lite::TempDir::new().unwrap();
        let p = dir.path().join("wn.db");
        let c = rusqlite::Connection::open(&p).unwrap();
        let vocab_sql = if with_isced {
            "create table vocab(lemma text primary key, deg integer not null default 0,
                                isced text);"
        } else {
            "create table vocab(lemma text primary key, deg integer not null default 0);"
        };
        c.execute_batch(&format!(
            "{vocab_sql}
             create table rel(src text not null, dst text not null, rel_type text not null,
                              direction text not null default '', domain text,
                              confidence real not null default 0.7);
             create table domain(code text primary key, name text not null,
                                 parent text, level integer not null);"
        ))
        .unwrap();
        if with_isced {
            c.execute(
                "insert into vocab(lemma,deg,isced) values
                 ('参考面',1,'071'),('结合键',9,'053'),('离子键',35,'053'),
                 ('共价键',39,'053'),('金属间化合物',20,'071'),('熵',80,'053'),
                 ('数据库',50,'061'),('没有类别的词',4,null),('LLM',1,'061')",
                [],
            )
            .unwrap();
            c.execute(
                "insert into domain(code,name,parent,level) values
                 ('053','物理科学','05',2),('061','信息与通信技术','06',2),
                 ('071','工程与工程行业','07',2)",
                [],
            )
            .unwrap();
        } else {
            c.execute(
                "insert into vocab(lemma,deg) values ('参考面',1),('离子键',35)",
                [],
            )
            .unwrap();
        }
        drop(c);
        (dir, p)
    }

    fn fixture() -> (tempdir_lite::TempDir, PathBuf) {
        fixture_with(true)
    }

    fn wn() -> (tempdir_lite::TempDir, Wordnet) {
        let (d, p) = fixture();
        let w = Wordnet::open(&p).expect("应能打开 fixture 词库");
        (d, w)
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn opens_fixture_and_reads_vocab() {
        let (_d, w) = wn();
        assert_eq!(w.vocab_len(), 9);
        assert!(w.lookup("参考面").known);
        assert!(!w.lookup("查无此词").known);
    }

    #[test]
    fn lookup_is_case_insensitive() {
        let (_d, w) = wn();
        assert!(w.lookup("llm").known, "小写也要查得到 LLM");
        assert_eq!(w.canonical_form("llm"), Some("LLM".to_string()));
        assert_eq!(w.canonical_form("没这个词"), None);
    }

    #[test]
    fn missing_file_returns_none_not_panic() {
        assert!(Wordnet::open(Path::new("D:/definitely/not/here/wn.db")).is_none());
    }

    #[test]
    fn corrupt_or_incomplete_db_returns_none() {
        let dir = tempdir_lite::TempDir::new().unwrap();
        let p = dir.path().join("broken.db");
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute_batch("create table vocab(lemma text primary key);")
            .unwrap();
        drop(c);
        assert!(Wordnet::open(&p).is_none(), "表不全的库必须静默拒绝");
    }

    #[test]
    fn class_of_reads_offline_column() {
        let (_d, w) = wn();
        assert_eq!(w.class_of("参考面"), Some("071".to_string()));
        assert_eq!(w.class_of("离子键"), Some("053".to_string()));
        assert_eq!(w.class_of("没有类别的词"), None, "空 isced 就是 None，不猜");
        assert_eq!(w.class_of("查无此词"), None);
    }

    #[test]
    fn old_db_without_isced_column_still_opens_and_degrades() {
        let (_d, p) = fixture_with(false);
        let w = Wordnet::open(&p).expect("旧库也必须能打开（升级过渡期不能崩）");
        assert_eq!(w.vocab_len(), 2);
        assert!(w.lookup("离子键").known, "词表照常可用");
        assert_eq!(w.class_of("离子键"), None, "没有 isced 列 ⇒ 类别一律 None");
    }

    #[test]
    fn vote_class_takes_the_mode() {
        let (_d, w) = wn();
        // 053 两票（结合键/离子键）、071 一票（金属间化合物）⇒ 053
        assert_eq!(
            w.vote_class(&s(&["结合键", "离子键", "金属间化合物"])),
            Some("053".to_string())
        );
        // 一个能查到类别的都没有 ⇒ None（不是空串、不是瞎猜）
        assert_eq!(w.vote_class(&s(&["查无此词", "也没有"])), None);
        assert_eq!(w.vote_class(&[]), None);
    }

    #[test]
    fn vote_class_is_deterministic_on_ties() {
        let (_d, w) = wn();
        // 071 一票（参考面）+ 053 一票（离子键）⇒ 打平，取先出现的
        assert_eq!(
            w.vote_class(&s(&["参考面", "离子键"])),
            Some("071".to_string())
        );
        // 换个顺序就是另一个答案 —— 这是刻意的（关键词本身按重要性排序）
        assert_eq!(
            w.vote_class(&s(&["离子键", "参考面"])),
            Some("053".to_string())
        );
    }

    #[test]
    fn vote_class_ignores_words_without_class() {
        let (_d, w) = wn();
        // 没有类别的词不投票，不会把票数摊薄导致并列
        assert_eq!(
            w.vote_class(&s(&["没有类别的词", "查无此词", "离子键"])),
            Some("053".to_string())
        );
    }

    #[test]
    fn domain_name_falls_back_to_builtin_constant() {
        let (_d, w) = wn();
        // 词库 domain 表里有
        assert_eq!(w.domain_name("053"), Some("物理科学".to_string()));
        // 词库表里没有，但内嵌常量里有（手机上就是这个路径）
        assert_eq!(w.domain_name("091"), Some("健康".to_string()));
        // 两边都没有 ⇒ None，绝不返回假名字
        assert_eq!(w.domain_name("999"), None);
        assert_eq!(w.domain_name(""), None);
    }

    #[test]
    fn domain_list_follows_the_db() {
        let (_d, w) = wn();
        let list = w.domain_list();
        assert_eq!(list.len(), 3, "fixture 里只放了 3 类");
        assert_eq!(list[0].0, "053");
    }

    #[test]
    fn normalize_matches_graph_rule() {
        assert_eq!(normalize("  CPU  "), "cpu");
        assert_eq!(normalize("ＣＰＵ"), "cpu", "全角要转半角");
        assert_eq!(normalize("离子 键"), "离子键");
        assert_eq!(normalize(""), "");
    }

    #[test]
    fn legacy_expand_concept_is_gone() {
        // 回归守卫：派生逻辑已被整块删除（master m02862：只取圈选里现成的词）。
        // 这条测试不是"测某个函数"，而是钉住"它不许回来" —— 谁把它加回来
        // 就必须先改这条断言，也就必须重新过一遍 master 的拍板。
        //
        // 具体症状（删之前实测过）：圈「参考面的变化」→ 卡片关键词变成
        // ["参考面","基准面","切变量","塑性变形","滑移方向"]，
        // 其中「基准面」是词库同义派生、「塑性变形」是上位派生。
        let src = include_str!("wordnet.rs");
        // 用 concat! 拼出被禁的名字：直接写成一个完整字面量会让
        // include_str! 把**本条断言自己**也匹配上（自证失败，永远红）。
        // 同理，注释里也不许出现那个完整拼写 —— 第一版就是被下面这句
        // 注释打红的（注释也算源码文本）。
        let banned_expand = concat!("fn expand", "_concept");
        let banned_synonym = concat!("fn synonym", "_hint");
        assert!(
            !src.contains(banned_expand),
            "expand_concept 必须保持删除状态：它会往关键词里塞词库派生词"
        );
        assert!(
            !src.contains(banned_synonym),
            "同义替换也必须保持删除状态（同样属于派生）"
        );
    }
}
