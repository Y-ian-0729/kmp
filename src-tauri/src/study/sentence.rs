// KMP 学习区 · 分句器（批4 · 决策1：单一实现）
//
// ── 为什么要有这个文件 ────────────────────────────────────────────────
// `context.rs` 里已经有一份分句规则（圈选背景切分用，`split_sentence_or_fixed`），
// 批4 的锚点层（L1 块 / 兜底句）也要分句。**同一语义两份实现必然漂移** ——
// 今天规则一致，改一处忘另一处之后，"同一段文字在圈选上下文里和在锚点层里
// 被切成不同句"这种事不会有任何断言发现。所以规则提到这里做单一实现，
// `context.rs` 改成薄封装调用它。
//
// ── 与 `context.rs` 原版的唯一区别 ────────────────────────────────────
// 这里返回**字符区间** `(start, end)`，原版返回 `Vec<String>`。
// 原版流程是「按字符下标切段 → `seg.trim()` → `truncate(t, 500)`」。
// 区间版把 trim 提前到区间上（`push_trimmed`），字符串由调用方按区间切。
// 两者等价的前提是 trim 只依赖字符本身（`char::is_whitespace`，与 `str::trim`
// 同一谓词），不依赖切段的边界 —— 这一点由本文件末的一致性断言钉住。
//
// ── 判据为什么把"偏移"交给这里而不是让调用方自己数 ────────────────────
// 锚点层的 `anchor` 是**位置键**，位置错了锚点就锚在别的字上，而且不会报错
// （只是点哪都不对）。让切分器直接产出下标，调用方拿不到"数错"的机会。

/// 分句的几何：返回 `(start, end)` 字符区间（`end` 不含），区间内已去掉两端空白。
///
/// 规则（与 `context.rs` 原版逐条一致，顺序也一致）：
///   段长 ≥ 20 且命中句读（`.。！!？?；;`）→ 切；
///   段长 ≥ 120 → 强制切（兜底，防止无标点的长串吞掉整篇）。
///
/// 注意 `len` 用的是**未 trim 前**的长度（`i - start + 1`）—— 这是原版行为，
/// 不是笔误：trim 后的长度会让"前后各带空白的 18 字 + 句号"变成不切。
pub fn sentence_ranges(s: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = s.chars().collect();
    let punct = ['.', '。', '！', '!', '？', '?', '；', ';'];
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        let len = i - start + 1;
        if (punct.contains(&chars[i]) && len >= 20) || len >= 120 {
            push_trimmed(&chars, start, i + 1, &mut out);
            start = i + 1;
        }
        i += 1;
    }
    if start < chars.len() {
        push_trimmed(&chars, start, chars.len(), &mut out);
    }
    out
}

/// 把 `[a, b)` 两端空白裁掉后入列（裁完为空则不入列）—— 等价于原版的
/// `let t = seg.trim(); if !t.is_empty() { push(t) }`。
fn push_trimmed(chars: &[char], a: usize, b: usize, out: &mut Vec<(usize, usize)>) {
    let (a, b) = trim_range(chars, a, b);
    if a < b {
        out.push((a, b));
    }
}

/// 把 `[a, b)` 两端空白裁掉，返回裁剪后的区间。
///
/// 公开出来是因为 L1 块切分（`fallback::blocks`）要按行裁空白，
/// 而"什么算空白"必须与分句器**同一把尺子** —— 两边各写一份 `trim` 的话，
/// 全角空格（U+3000）这种边界字符很容易只在一边被处理。
pub fn trim_range(chars: &[char], mut a: usize, mut b: usize) -> (usize, usize) {
    while a < b && chars[a].is_whitespace() {
        a += 1;
    }
    while b > a && chars[b - 1].is_whitespace() {
        b -= 1;
    }
    (a, b)
}

/// 按字符区间取文本。放在这里是为了让「区间」与「取值」永远成对出现 ——
/// 调用方各自写 `chars[a..b].iter().collect()` 时，把 `a..b` 写成 `a..=b`
/// 是个不会报错的 off-by-one。
pub fn slice(chars: &[char], r: (usize, usize)) -> String {
    chars[r.0..r.1].iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 原版算法（`context.rs` 迁出前的逐字拷贝）。
    ///
    /// 为什么要在这里留一份拷贝：一致性断言必须拿"迁出前的那份"当参照物。
    /// 若只测"新实现的输出符合我以为的规则"，那我把规则写错时断言照样绿 ——
    /// 它测的是我的理解，不是"行为没变"。
    fn legacy_split(s: &str) -> Vec<String> {
        let chars: Vec<char> = s.chars().collect();
        let punct = ['.', '。', '！', '!', '？', '?', '；', ';'];
        let mut out = Vec::new();
        let mut start = 0usize;
        let mut i = 0usize;
        while i < chars.len() {
            let len = i - start + 1;
            if (punct.contains(&chars[i]) && len >= 20) || len >= 120 {
                let seg: String = chars[start..=i].iter().collect();
                let t = seg.trim();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
                start = i + 1;
            }
            i += 1;
        }
        if start < chars.len() {
            let t: String = chars[start..].iter().collect();
            let t = t.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
        }
        out
    }

    fn new_split(s: &str) -> Vec<String> {
        let chars: Vec<char> = s.chars().collect();
        sentence_ranges(s).into_iter().map(|r| slice(&chars, r)).collect()
    }

    #[test]
    fn ranges_match_legacy_on_edge_cases() {
        let cases: Vec<String> = vec![
            // 空 / 全空白 / 极短
            String::new(),
            "   ".into(),
            "短句。".into(),
            // 段长刚好 20（临界：19 不切、20 切）
            format!("{}。", "字".repeat(19)),
            format!("{}。", "字".repeat(20)),
            // 段长刚好 120（临界：119 不切、120 切）
            "字".repeat(119),
            "字".repeat(120),
            "字".repeat(121),
            // 无标点长串（只有定长兜底能切）
            format!("{}{}", "甲".repeat(130), "乙".repeat(30)),
            // 前后带空白 + 句号（trim 语义）
            format!("   {}。   后续文字在这里补足长度。  ", "字".repeat(17)),
            // 半角标点
            "Hello world this is a sentence. And another one here!".into(),
            // 多段混合（含换行）
            "第一段开头。\n\n第二段。\n第三段结尾".into(),
            // 连续标点（切出空段 → 必须被丢弃）
            format!("{}。。{}", "字".repeat(20), "字".repeat(20)),
            // 末尾标点后无内容
            format!("{}。", "字".repeat(25)),
        ];
        for c in &cases {
            assert_eq!(
                new_split(c),
                legacy_split(c),
                "分句结果与原版不一致，输入={:?}",
                c.chars().take(40).collect::<String>()
            );
        }
    }

    #[test]
    fn ranges_are_absolute_char_offsets_into_source() {
        // 区间必须能直接在**原串**上切片（不是切片后的相对下标）
        let s = "前面有一段引言。这里是第二个句子，也够长了。尾巴";
        let chars: Vec<char> = s.chars().collect();
        for (a, b) in sentence_ranges(s) {
            let seg = slice(&chars, (a, b));
            assert!(!seg.is_empty());
            assert_eq!(seg, seg.trim(), "区间两端不应有空白");
            assert!(s.contains(&seg));
        }
    }

    #[test]
    fn empty_and_whitespace_only_yield_no_ranges() {
        assert!(sentence_ranges("").is_empty());
        assert!(sentence_ranges(" \t\r\n ").is_empty());
    }

    #[test]
    fn crlf_and_ideographic_space_are_trimmed() {
        // 全角空格 U+3000 也是 whitespace；CRLF 也要吃掉
        let s = "\u{3000}开头带全角空格的句子内容够长了。\r\n下一句在这里。\u{3000}";
        let chars: Vec<char> = s.chars().collect();
        for r in sentence_ranges(s) {
            let seg = slice(&chars, r);
            assert_eq!(seg, seg.trim());
            assert!(!seg.starts_with('\u{3000}'));
        }
    }

    /// G2 ③（开工指令 §四）：中英混排 / 含公式 / 含代码行 **不切碎、不丢字**。
    ///
    /// 为什么"不丢字"才是"不切碎"的判据：切碎的症状有两种 ——
    ///   · 把一句切两半（区间变多）：由 `ranges_match_legacy_on_edge_cases` 的逐字比对守着；
    ///   · 把某个字符**切没了**（区间之间出现缝隙）：这才是真正无法从覆盖率上看出来的那种
    ///     —— 锚点层拿到的偏移会指向不存在的字，而界面上只是"点上去解释不对"。
    /// 所以这里断言"每个非空白字符恰好落在一个区间里"。
    #[test]
    fn mixed_formula_and_code_lines_are_not_fragmented_or_dropped() {
        let cases = [
            // 中英混排 + 行内公式
            "模型输出为 $y = ax + b$ 其中斜率与截距都是待定参数需要学习。",
            // 含代码行（反引号里的 `.` 与括号）
            "调用 `fit(X, y)` 之后再读取 coef_ 属性即可得到权重系数值。",
            // 纯英文 + 行内公式（`.` 只在句末）
            "Loss is computed as L = (y - p)^2 and then minimised by gradient descent.",
        ];
        for s in cases {
            let chars: Vec<char> = s.chars().collect();
            let ranges = sentence_ranges(s);
            assert!(!ranges.is_empty(), "切不出任何句子：{s}");
            for w in ranges.windows(2) {
                assert!(w[0].1 <= w[1].0, "区间必须升序且不重叠：{ranges:?}");
            }
            let mut covered = vec![false; chars.len()];
            for (a, b) in &ranges {
                for i in *a..*b {
                    covered[i] = true;
                }
            }
            for (i, c) in chars.iter().enumerate() {
                if c.is_whitespace() {
                    continue;
                }
                assert!(covered[i], "字符 {i}（{c:?}）不在任何区间内 ⇒ 被切碎了：{s}");
            }
        }
    }
}
