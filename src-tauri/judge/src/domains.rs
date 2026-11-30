// KMP 学科清单（ISCED-F 2013 · narrow fields · 第二层 29 个类别）
//
// ── 为什么换成 ISCED-F 2013 ────────────────────────────────────────────────
// 之前用的是 GB/T 13745 的 117 个中国一级学科。问题不是"不权威"，而是
// **粒度太细**：117 个类落到 14 万词的词库上，尾部类别只有 1,400 多条边，
// 一张卡判到哪一类几乎不可复现；而图谱是按类别分谱系的，类别越多、枝越碎。
// master 拍板（m03097）：只保留 ISCED-F 2013 第二层的 29 个类别，
// 意思是**以后无论圈多少张卡，图谱里最多只有 29 个谱系**。
//
// ── 这 29 个是什么、出处 ──────────────────────────────────────────────────
// ISCED-F 2013（UNESCO 国际教育标准分类·领域）分三层：
//   11 个 broad fields（2 位）/ 29 个 narrow fields（3 位）/ 约 80 个 detailed（4 位）。
// 官方口径原文（欧盟统计局 Statistics Explained · ISCED 词条）：
//   "ISCED-F 2013 contains 11 broad fields (2 digits), 29 narrow fields (3 digits)
//    and about 80 detailed fields (4 digits)."
// 具体 29 条英文名取自 GitHub `EuropeanUniversityFoundation/isced_php`
// 的 `data/isced.php`（ISCED-F 2013 全量表），并补齐它漏掉的 broad 10「Services」
// 一支（101–104，见 `my-language-skills/pressbooks-metadata-isced` 的 narrow.txt）。
// 中文名是按 ISCED 释义自译的 —— 官方只有英文，没有权威中文版；
// 这里只作为**界面显示**用，判定与存储一律用**代号**（名字改了不影响已存的卡）。
//
// ── 为什么内嵌成常量，而不是运行时查词库 ──────────────────────────────────
// 学科清单是**静态国际标准**（29 条，几年才变一次），内嵌一份既省一次查询，
// 也让 Windows / Android 两端行为完全一致 —— 不依赖"词库文件在不在"。
//
// ★ 2026-10-23 更正（master m00450「待定2：把词库带上安卓」）：
//   上面这段原先写的是「安卓上词库文件不存在」。那句话从 2026-10-23 起**不再成立**：
//   现在 `kmp-wn.db` 随 APK 打包、首次启动由 `MainActivity.ensureWordnetDb()`
//   从 assets 拷到 App 私有目录，Rust 侧 `kmp_dirs::wordnet_db_path()` 的安卓分支
//   会去那儿找 ⇒ 安卓端也能用词库给学科兜底了。
//   但**这份内嵌清单仍然保留、仍然是白名单的唯一真源**，理由变了：
//   ① `is_valid_domain()` 要在词库**还没就绪**（首帧/拷贝失败/老版本 App）时也能判，
//      不能让"学科是否合法"这件事取决于一个可缺失的文件；
//   ② 词库的 `domain` 表是给"词→类别投票"和显示名用的，判定白名单一旦跟着它走，
//      换库就等于换规则，两端又会分叉。
//
// ── 为什么放在 judge crate 而不是 app crate ────────────────────────────────
// 用这份清单的是 `index_prompt_block()`（判读问话模板），它住在 judge crate 里，
// 依赖方向是 app → judge，反不过来。放这里两端都够得着。
//
// ── 实测背书 ───────────────────────────────────────────────────────────────
// 用这份 29 类清单问过 16 张真实圈选截图（各问 2 次，`_scratch/isced_model_test.json`）：
//   · 32 次回答的代号 **32/32 全部落在清单内**，零越界；
//   · 同一张卡问两次，**14/16 判成同一类（88%）**；
//   · 耗时 613 / 968 / 1426 ms（min / median / max）。
// 所以它是**白名单**，不是建议 —— 越界的代号在 app 侧会被丢掉（落到"未分类"）。

/// 学科代号 → 学科名（查不到 = None，绝不返回假名字）。
pub fn domain_name(code: &str) -> Option<&'static str> {
    let c = code.trim();
    ISCED_FIELDS
        .iter()
        .find(|(k, _, _)| *k == c)
        .map(|(_, zh, _)| *zh)
}

/// 代号是否合法（29 个之一）。模型回了中文名、`0812` 这类旧代号、或自造码，
/// 一律判 false —— 调用方应落到"未分类"，绝不猜一个最近的类别顶上。
pub fn is_valid_domain(code: &str) -> bool {
    let c = code.trim();
    !c.is_empty() && ISCED_FIELDS.iter().any(|(k, _, _)| *k == c)
}

/// 问话用的一份紧凑清单：`011 教育；021 艺术；…`（单行，约 400 字）。
///
/// 为什么是单行紧凑串而不是多行列表：上一版 117 类的单行串实测
/// prompt_tokens 约 1080、模型 18/18 都选对了代号；多行列表会白白多吃
/// 一倍 token 且没有精度收益。29 类更短，这里连英文名都不带 ——
/// 中文名足够模型对上，带英文会把清单撑到 3 倍长而实测零收益。
pub fn domain_catalog() -> &'static str {
    DOMAIN_CATALOG.get_or_init(|| {
        ISCED_FIELDS
            .iter()
            .map(|(k, zh, _)| format!("{k} {zh}"))
            .collect::<Vec<_>>()
            .join("；")
    })
}

use std::sync::OnceLock;
static DOMAIN_CATALOG: OnceLock<String> = OnceLock::new();

/// ISCED-F 2013 第二层（narrow fields）全部 29 个类别。
///
/// 三元组 = (3 位代号, 中文名, 英文原名)。顺序按代号升序，**不要重排**：
/// `domain_catalog()` 的输出会进 prompt，稳定顺序才能命中 prompt cache。
///
/// 注：`001/002/003`（基础课程 / 识字与算术 / 个人技能）与 `092`（社会福利）
/// 在现有 14 万词词库里**一个词都归不进去**（词库语料偏理工与社科），
/// 但**保留**在清单里 —— ISCED 的 29 类是完整的一套，少一个就不再是它；
/// 而且模型判卡时用得到（比如一张讲"学习方法"的卡就该落 003）。
pub const ISCED_FIELDS: &[(&str, &str, &str)] = &[
    ("001", "基础课程", "Basic programmes and qualifications"),
    ("002", "识字与算术", "Literacy and numeracy"),
    ("003", "个人技能与发展", "Personal skills and development"),
    ("011", "教育", "Education"),
    ("021", "艺术", "Arts"),
    ("022", "人文", "Humanities (except languages)"),
    ("023", "语言", "Languages"),
    ("031", "社会与行为科学", "Social and behavioural sciences"),
    ("032", "新闻与信息", "Journalism and information"),
    ("041", "商业与管理", "Business and administration"),
    ("042", "法律", "Law"),
    ("051", "生物科学", "Biological and related sciences"),
    ("052", "环境", "Environment"),
    ("053", "物理科学", "Physical sciences"),
    ("054", "数学与统计", "Mathematics and statistics"),
    ("061", "信息与通信技术", "Information and Communication Technologies (ICTs)"),
    ("071", "工程与工程行业", "Engineering and engineering trades"),
    ("072", "制造与加工", "Manufacturing and processing"),
    ("073", "建筑与建造", "Architecture and construction"),
    ("081", "农业", "Agriculture"),
    ("082", "林业", "Forestry"),
    ("083", "渔业", "Fisheries"),
    ("084", "兽医", "Veterinary"),
    ("091", "健康", "Health"),
    ("092", "社会福利", "Welfare"),
    ("101", "个人服务", "Personal services"),
    ("102", "卫生与职业健康服务", "Hygiene and occupational health services"),
    ("103", "安全服务", "Security services"),
    ("104", "运输服务", "Transport services"),
];

/// 旧体系（GB/T 13745 的 117 个一级学科）→ 新的 ISCED 29 类。
///
/// 为什么需要这张表：库里已经有按旧代号存过的卡片（`knowledge.domains`
/// 里是 `["0805"]` 这种），换体系时必须在**数据库升级**里就地翻译，
/// 否则老卡会挂到一个不存在的类别上、图谱里凭空多出难看的孤立枝。
///
/// 这张表同时是**重新造词库时**的映射依据（`wordnet/tools/s16_build_isced_db.py`
/// 里有一份 Python 副本，单测 `legacy_map_covers_ship_domains` 守着两边一致）。
///
/// 覆盖度：117 个旧代号**全部有去处**，一个不漏（`_scratch/probe_map29.py` 实测）。
/// 取舍原则：
///   · 材料/机械/力学/电气等工程学科 → 071（ISCED 没有"材料科学"，归工程最贴）
///   · 计算机/软件/网络/智能 → 061
///   · 数学/统计/系统科学 → 054；物理/化学/天文/地物/海洋 → 053
///   · 地理/生态/环境科学/安全科学 → 052；生物 → 051
///   · 管理/经济/工商/公管 → 041（理论经济学 0201 归 031，它是社会科学）
///   · 军事学全系列 → 103（安全服务）；公安学 → 103；体育学 → 101
pub const LEGACY_TO_ISCED: &[(&str, &str)] = &[
    ("0101", "022"),
    ("0201", "031"),
    ("0202", "031"),
    ("0301", "042"),
    ("0302", "031"),
    ("0303", "031"),
    ("0304", "031"),
    ("0305", "031"),
    ("0306", "103"),
    ("0307", "031"),
    ("0308", "042"),
    ("0401", "011"),
    ("0402", "031"),
    ("0403", "101"),
    ("0501", "023"),
    ("0502", "023"),
    ("0503", "032"),
    ("0601", "022"),
    ("0602", "022"),
    ("0603", "022"),
    ("0701", "054"),
    ("0702", "053"),
    ("0703", "053"),
    ("0704", "053"),
    ("0705", "052"),
    ("0706", "053"),
    ("0707", "053"),
    ("0708", "053"),
    ("0709", "053"),
    ("0710", "051"),
    ("0711", "054"),
    ("0712", "022"),
    ("0713", "052"),
    ("0714", "054"),
    ("0801", "071"),
    ("0802", "071"),
    ("0803", "071"),
    ("0804", "071"),
    ("0805", "071"),
    ("0806", "072"),
    ("0807", "071"),
    ("0808", "071"),
    ("0809", "071"),
    ("0810", "071"),
    ("0811", "071"),
    ("0812", "061"),
    ("0813", "073"),
    ("0814", "073"),
    ("0815", "073"),
    ("0816", "073"),
    ("0817", "072"),
    ("0818", "072"),
    ("0819", "072"),
    ("0820", "072"),
    ("0821", "072"),
    ("0822", "072"),
    ("0823", "104"),
    ("0824", "071"),
    ("0825", "071"),
    ("0826", "071"),
    ("0827", "071"),
    ("0828", "071"),
    ("0829", "072"),
    ("0830", "052"),
    ("0831", "071"),
    ("0832", "072"),
    ("0833", "073"),
    ("0834", "073"),
    ("0835", "061"),
    ("0836", "051"),
    ("0837", "102"),
    ("0838", "103"),
    ("0839", "061"),
    ("0854", "061"),
    ("0901", "081"),
    ("0902", "081"),
    ("0903", "081"),
    ("0904", "081"),
    ("0905", "081"),
    ("0906", "084"),
    ("0907", "082"),
    ("0908", "083"),
    ("0909", "081"),
    ("1001", "091"),
    ("1002", "091"),
    ("1003", "091"),
    ("1004", "091"),
    ("1005", "091"),
    ("1006", "091"),
    ("1007", "091"),
    ("1008", "091"),
    ("1009", "091"),
    ("1010", "091"),
    ("1011", "091"),
    ("1101", "103"),
    ("1102", "103"),
    ("1103", "103"),
    ("1104", "103"),
    ("1105", "103"),
    ("1106", "103"),
    ("1107", "103"),
    ("1108", "103"),
    ("1109", "103"),
    ("1110", "103"),
    ("1201", "041"),
    ("1202", "041"),
    ("1203", "041"),
    ("1204", "041"),
    ("1205", "032"),
    ("1301", "021"),
    ("1401", "071"),
    ("1402", "103"),
    ("1403", "021"),
    ("1404", "073"),
    ("1405", "061"),
    ("1406", "071"),
    ("1407", "031"),
];

/// 旧代号 → 新代号。查不到（不是旧体系、也不是新代号）返回 None。
pub fn migrate_legacy_code(code: &str) -> Option<&'static str> {
    let c = code.trim();
    if c.is_empty() {
        return None;
    }
    if is_valid_domain(c) {
        return ISCED_FIELDS
            .iter()
            .find(|(k, _, _)| *k == c)
            .map(|(k, _, _)| *k);
    }
    LEGACY_TO_ISCED
        .iter()
        .find(|(k, _)| *k == c)
        .map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_29_fields() {
        assert_eq!(
            ISCED_FIELDS.len(),
            29,
            "ISCED-F 2013 第二层必须是 29 个类别（官方口径：11 broad / 29 narrow / 约 80 detailed）"
        );
    }

    #[test]
    fn codes_are_three_digit_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for (code, zh, en) in ISCED_FIELDS {
            assert_eq!(code.len(), 3, "代号必须是 3 位：{code}");
            assert!(
                code.chars().all(|c| c.is_ascii_digit()),
                "代号必须全是数字：{code}"
            );
            assert!(!zh.trim().is_empty(), "中文名不能为空：{code}");
            assert!(!en.trim().is_empty(), "英文名不能为空：{code}");
            assert!(seen.insert(*code), "代号重复：{code}");
        }
    }

    #[test]
    fn codes_are_sorted_for_prompt_cache() {
        // 顺序会进 prompt；乱序会让每次编译后的 prompt 前缀不同，
        // 白白打掉 prompt cache（实测一次圈选 prompt_tokens 约 1080）。
        let codes: Vec<&str> = ISCED_FIELDS.iter().map(|(c, _, _)| *c).collect();
        let mut sorted = codes.clone();
        sorted.sort_unstable();
        assert_eq!(codes, sorted, "ISCED_FIELDS 必须按代号升序排列");
    }

    #[test]
    fn domain_name_lookup() {
        assert_eq!(domain_name("053"), Some("物理科学"));
        assert_eq!(domain_name("061"), Some("信息与通信技术"));
        assert_eq!(domain_name(" 061 "), Some("信息与通信技术"));
        // 旧体系代号与新代号不同，查不到就是查不到，绝不返回假名字
        assert_eq!(domain_name("0812"), None);
        assert_eq!(domain_name("9999"), None);
        assert_eq!(domain_name(""), None);
    }

    #[test]
    fn is_valid_domain_is_a_strict_whitelist() {
        assert!(is_valid_domain("053"));
        assert!(is_valid_domain(" 001 "));
        // 旧代号不合法（必须走 migrate_legacy_code）
        assert!(!is_valid_domain("0812"));
        // 中文名不合法（模型偶尔会回中文名，宁可落未分类也不猜）
        assert!(!is_valid_domain("物理科学"));
        // "053 物理科学" 也不合法（模型偶尔把名字拼在后面）
        assert!(!is_valid_domain("053 物理科学"));
        assert!(!is_valid_domain(""));
    }

    #[test]
    fn catalog_contains_every_code_once() {
        let cat = domain_catalog();
        for (code, zh, _) in ISCED_FIELDS {
            let needle = format!("{code} {zh}");
            assert_eq!(
                cat.matches(&needle).count(),
                1,
                "清单里必须恰好出现一次：{needle}"
            );
        }
        assert_eq!(cat.matches('；').count(), 28, "29 项之间应有 28 个分号");
        // 单行（不能有换行，否则会撑爆 prompt 的行结构）
        assert!(!cat.contains('\n'), "清单必须是单行");
        assert!(
            cat.chars().count() < 600,
            "清单太长会挤占正文预算：{} 字",
            cat.chars().count()
        );
    }

    #[test]
    fn legacy_map_covers_all_117_and_targets_are_valid() {
        assert_eq!(LEGACY_TO_ISCED.len(), 117, "GB/T 13745 的 117 个一级学科都应有去处");
        let mut seen = std::collections::HashSet::new();
        for (from, to) in LEGACY_TO_ISCED {
            assert_eq!(from.len(), 4, "旧代号必须是 4 位：{from}");
            assert!(seen.insert(*from), "旧代号重复：{from}");
            assert!(
                is_valid_domain(to),
                "映射目标必须是 29 类之一：{from} → {to}"
            );
        }
    }

    #[test]
    fn migrate_legacy_code_both_directions() {
        // 旧 → 新
        assert_eq!(migrate_legacy_code("0805"), Some("071"));
        assert_eq!(migrate_legacy_code("0812"), Some("061"));
        assert_eq!(migrate_legacy_code("0703"), Some("053"));
        // 新代号原样返回（幂等，重复跑升级不会越跑越歪）
        assert_eq!(migrate_legacy_code("053"), Some("053"));
        assert_eq!(migrate_legacy_code(" 061 "), Some("061"));
        // 认不出来就 None，不猜
        assert_eq!(migrate_legacy_code(""), None);
        assert_eq!(migrate_legacy_code("9999"), None);
        assert_eq!(migrate_legacy_code("物理科学"), None);
    }
}
