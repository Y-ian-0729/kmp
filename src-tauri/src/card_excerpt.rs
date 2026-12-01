// card_excerpt.rs —— 卡片「摘要层」抽取（卡片列表用）
//
// ★ 为什么单独成文件（而不是塞进 vault_io.rs）：这套抽取口径有**两个消费者**——
//   ① 后端 `vault_io::list_cards`（列表卡要显示「一句话结论 / 关键词 / 要点数」）；
//   ② 前端 `app/components/CardDetail.ts` 的 `splitCardBody`（详情面板按 markdown 分段渲染）。
//   两边各写一遍必然漂移：改了一处，另一处还按旧规则切，于是
//   「列表里那句话」和「点开看到的那句话」会不一样 —— 而且**不报错**，只是悄悄不一致。
//   本模块是**后端唯一实现**；前端仍按同一份约定自行拆解正文
//   （详情面板要渲染完整 markdown，不能只拿一句结论），
//   所以两边的匹配规则必须逐字相同 —— 见文末的测试与前端 `splitCardBody` 的交叉引用。
//
// ★ 为什么不引入正则 crate：`regex` 不在依赖表里，而这里的规则只有固定的几种行型
//   （`> **一句话结论**：…` / `> **关键词**：…`），手写前缀匹配更快、更可控，也不用为
//   两条规则给整个后端加一个依赖。
//
// ★ 抽取规则与卡片模板的对应（见 `card_writer.rs` 的 `build_card_md`）：
//   正文前三段固定是 `# 标题` / `> **关键词**：a · b · c` / `> **一句话结论**：…`，
//   后面才是正文、要点（`## 要点` 下的一串 `- `）、原文引用与圈选截图。

/// 掌握状态的历史字面值 —— **不能当成一句话结论**。
///
/// 为什么需要这张表：存量卡里 `verdict` 字段被写成了状态值（实测有 `verdict: "已懂"`），
/// 那是写卡时的历史 bug（状态写进了结论位）。若直接把它当摘要显示，
/// 列表里就会出现一张摘要写着「已懂」的卡 —— 比什么都不显示还糟。
pub const STATUS_LITERALS: [&str; 5] = ["已懂", "了解中", "已掌握", "薄弱", "待复习"];

/// 去掉行内 markdown 标记（`**粗**` / `*斜*` / `` `码` ``）。
///
/// 只去标记、不动文字本身：摘要是给人读的，`**` 露在界面上是噪声。
pub fn strip_inline_markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        // `**` / `__` 成对 → 去两端的标记，留内容
        //
        // ⚠ 必须成对地找**闭合的双标记**：只找"下一个同字符"会漏掉闭合标记的第二个字符，
        //   于是一个 `*` 会漏到结果里（实测 "**粗体**" → "粗体*"）。
        if (c == '*' || c == '_') && i + 1 < chars.len() && chars[i + 1] == c {
            let mut j = i + 2;
            let mut close = None;
            while j + 1 < chars.len() {
                if chars[j] == c && chars[j + 1] == c {
                    close = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(j) = close {
                let inner: String = chars[i + 2..j].iter().collect();
                out.push_str(inner.trim());
                i = j + 2;
                continue;
            }
        }
        if c == '`' {
            if let Some(j) = (i + 1..chars.len()).find(|&j| chars[j] == '`') {
                let inner: String = chars[i + 1..j].iter().collect();
                out.push_str(inner.trim());
                i = j + 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out.trim().to_string()
}

/// 把 `> **标签**：值` 这种行拆成 `Some(值)`。
///
/// 行型：`> **一句话结论**：xxx` / `> **关键词**：a · b · c`
/// （前端 `splitCardBody` 用的是同一条正则 `^>\s*\*\*(…)\*\*[：:]\s*(.+)$`）。
fn tagged_line<'a>(line: &'a str, tag: &str) -> Option<&'a str> {
    let t = line.trim();
    let rest = t.strip_prefix('>')?.trim_start();
    let after_tag = rest.strip_prefix("**")?;
    let after_tag = after_tag.strip_prefix(tag)?;
    let after_tag = after_tag.strip_prefix("**")?.trim_start();
    // 值前面必须真的有一个冒号（中文或英文），否则 `**关键词**` 单独一行不算
    let value = after_tag
        .strip_prefix('：')
        .or_else(|| after_tag.strip_prefix(':'))?
        .trim();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// 正文里的「一句话结论」行（`> **一句话结论**：…`）。
pub fn lead_from_body(body: &str) -> Option<String> {
    for line in body.lines() {
        if let Some(v) = tagged_line(line, "一句话结论") {
            let s = strip_inline_markdown(v);
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

/// 正文里的「关键词」行（`> **关键词**：a · b · c`）。
pub fn keywords_from_body(body: &str) -> Vec<String> {
    for line in body.lines() {
        if let Some(v) = tagged_line(line, "关键词") {
            return split_keywords(v);
        }
    }
    Vec::new()
}

/// 按分隔符切关键词串。
///
/// 分隔符与前端 `splitKeywordText` 一致：后端写卡用 ` · `，存量卡可能是
/// `,` `，` `、` `;` `；` `|` —— 全都当分隔符，**容错不猜**。
fn split_keywords(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split(|c: char| {
        matches!(c, '·' | ',' | '，' | '、' | ';' | '；' | '|' | '\n')
    }) {
        let k = part.trim().trim_matches(|c| c == '*' || c == '_' || c == '"' || c == '\'');
        if k.is_empty() {
            continue;
        }
        if !out.iter().any(|x| normalize(x) == normalize(k)) {
            out.push(k.to_string());
        }
    }
    out
}

/// frontmatter 的 `keywords` 值 → 关键词数组。
///
/// ⚠ 后端 `yaml_scalar` **没有数组分支**：`keywords: ["a","b"]` 会被解析成
///   **一整个字符串** `["a","b"]`，不是数组。所以这里必须自己剥掉方括号与引号再切。
///   （前端 `keywordsFromFrontmatter` 处理的是同一件事 —— 两处口径必须一致。）
pub fn keywords_from_frontmatter(raw: &str) -> Vec<String> {
    let s = raw.trim();
    if s.is_empty() {
        return Vec::new();
    }
    let inner = s
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .unwrap_or(s);
    split_keywords(inner)
}

/// 关键词归一（去空白 + 全角转半角 + 小写），用于去重比较。
///
/// 与前端 `CardDetail.normalizeTitle` 同口径（`concept::normalize` 家族）。
fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| {
            if ('\u{FF01}'..='\u{FF5E}').contains(&c) {
                char::from_u32(c as u32 - 0xFEE0).unwrap_or(c)
            } else {
                c
            }
        })
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// 正文里「要点」段的条目数（`## 要点` 之后的一串 `- ` / `* ` / `+ `）。
///
/// 为什么单独数：列表卡上不显示要点内容（太长），但**要显示"这张卡有 3 条要点"**——
/// 这是"内容是否丰富"最省字的信号，而它只值一个整数。
///
/// ⚠ 只数**紧跟在标题后的那一段连续列表**：要点段下面还有「原文引用」和
///   `<details>` 机器信息区（里面也有 `- 时间戳 ts：…` 这样的列表项）。
///   不在"遇到第一个非列表行"处停下，会把 3 条要点数成 6 条。
pub fn points_count(body: &str) -> usize {
    let mut in_points = false;
    let mut n = 0usize;
    let mut started = false;
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with('#') {
            // 进入 / 离开「要点」段
            in_points = t.trim_start_matches('#').trim() == "要点";
            started = false;
            continue;
        }
        if !in_points {
            continue;
        }
        if t.is_empty() {
            continue;
        }
        if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
            n += 1;
            started = true;
            continue;
        }
        // 第一个非列表行 ⇒ 要点段到此为止
        if started {
            break;
        }
    }
    n
}

/// 正文里有没有内嵌图片（`![…](_assets/xxx.png)`）。
pub fn has_image(body: &str) -> bool {
    body.contains("![")
}

/// 正文里**第一张图片**的相对路径（`![圈选截图](_assets/00000000.png)` → `_assets/00000000.png`）。
///
/// 为什么需要它：卡片列表的"大卡封面"要一张能直接贴上去的图，而正文里的图片是
/// **相对路径**（WebView 会解析到应用资源根，一直是裂图）。后端把相对路径带出来，
/// 前端再用已有的 `card_asset_data_url` 转成 data URL —— 那个命令已经在，
/// 且**只对 Vault 内的相对路径生效**（越界读文件被 `assert_in_vault` 挡住）。
///
/// 取不到（没有图 / 格式怪）⇒ 空串（前端按"无图"处理，不编占位图）。
pub fn first_image(body: &str) -> String {
    let Some(start) = body.find("![") else {
        return String::new();
    };
    let after = &body[start + 2..];
    let Some(open) = after.find("](") else {
        return String::new();
    };
    let rest = &after[open + 2..];
    let Some(close) = rest.find(')') else {
        return String::new();
    };
    let rel = rest[..close].trim();
    // 只收**相对路径**（不含协议头、不是 data URL）—— 外链图片不该走后端的文件读取。
    if rel.is_empty() || rel.contains("://") || rel.starts_with("data:") {
        return String::new();
    }
    rel.to_string()
}

/// 卡片的「图谱家族」种类。
///
/// ⚠ 与图谱**同一套口径**（`graph.rs` 的 `card_kind_of`）：
///   · `subject` 学科卡（应用自带 29 张）→ 青绿
///   · `multi`   带 ≥2 个关键词的卡（多关键词卡 / 桥卡）→ 紫
///   · `single`  单关键词卡（最常见）→ 橙
/// 图谱里「学科 / 单关键词 / 多关键词」三色，卡片区沿用同一套 ——
/// 同一张卡在两处是同一个颜色，用户不需要记两套语言。
///
/// 本函数额外区分两种图谱里不存在的卡：
///   · `bridge` 桥卡（图谱里它是**边**不是节点）→ 归到紫这一族，与多关键词卡一致；
///   · `study`  点读卡（学习区链路，图谱里不出现）→ 蓝色，与术语卡的橙区分开。
pub fn kind_of(origin: &str, kw_count: usize) -> &'static str {
    let o = origin.trim().to_ascii_lowercase();
    if o == "subject" {
        return "subject";
    }
    if o == "bridge" {
        return "bridge";
    }
    if o == "study" {
        return "study";
    }
    if kw_count >= 2 {
        "multi"
    } else {
        "single"
    }
}

/// 卡片摘要（一句话结论）—— **三级兜底**。
///
/// ① 正文里 `> **一句话结论**：…` 这一行（**首选**：它就是写卡时模型给的那句，
///    也是详情面板青色块里显示的那句，列表与详情天然一致）；
/// ② frontmatter 的 `verdict`（前提：不是状态字面值、长度 ≥ 6）；
/// ③ 正文第一段像样的段落（去掉标题 / 引用 / 折叠块 / 注释后的第一段）。
///
/// 三级都取不到 ⇒ 空串（前端按空处理，**不编内容**）。
pub fn lead_of(body: &str, verdict: &str) -> String {
    if let Some(l) = lead_from_body(body) {
        return l;
    }
    let v = verdict.trim().trim_matches('"');
    if v.len() >= 6 && !STATUS_LITERALS.contains(&v) {
        return strip_inline_markdown(v);
    }
    first_paragraph(body)
}

/// 正文第一段"像样的段落"（兜底用）。
fn first_paragraph(body: &str) -> String {
    let mut buf: Vec<String> = Vec::new();
    for line in body.lines() {
        let t = line.trim();
        if t.is_empty() {
            if !buf.is_empty() {
                break;
            }
            continue;
        }
        if t.starts_with('#')
            || t.starts_with('>')
            || t.starts_with("---")
            || t.starts_with('<')
            || t.starts_with("<!--")
            || t.starts_with("```")
        {
            continue;
        }
        buf.push(t.to_string());
    }
    let joined = buf.join(" ");
    let s = strip_inline_markdown(&joined);
    if s.chars().count() > 120 {
        let cut: String = s.chars().take(120).collect();
        format!("{}…", cut.trim_end())
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &str = "---\ntitle: \"DeepSeek 开放平台\"\nverdict: \"已懂\"\nkeywords: [\"deepseek\",\"开放平台\"]\n---\n\n# DeepSeek 开放平台\n\n> **关键词**：deepseek · 开放平台\n\n> **一句话结论**：圈选的是 **deepseek 开放平台**，它是 DeepSeek 面向开发者提供的 API 接入入口。\n\n正文段落。\n\n---\n\n## 要点\n\n- 平台是什么\n- 核心用途\n- 与网页版的区别\n\n> 原文引用：deepseek 开放平台\n\n![圈选截图](_assets/00000000.png)\n";

    #[test]
    fn lead_comes_from_body_not_verdict() {
        // frontmatter 的 verdict 是历史脏值「已懂」⇒ 必须被忽略
        assert_eq!(
            lead_of(REAL, "已懂"),
            "圈选的是 deepseek 开放平台，它是 DeepSeek 面向开发者提供的 API 接入入口。"
        );
    }

    #[test]
    fn verdict_used_only_when_it_is_a_real_sentence() {
        let body = "# 标题\n\n正文。\n";
        assert_eq!(
            lead_of(body, "把软件安装配置到目标环境并使其正常运行的过程"),
            "把软件安装配置到目标环境并使其正常运行的过程"
        );
        // 状态字面值一律不当结论
        assert_eq!(lead_of(body, "已掌握"), "正文。");
    }

    #[test]
    fn keywords_merge_body_and_frontmatter() {
        let body_kw = keywords_from_body(REAL);
        assert_eq!(body_kw, vec!["deepseek", "开放平台"]);
        let fm_kw = keywords_from_frontmatter("[\"deepseek\",\"开放平台\"]");
        assert_eq!(fm_kw, vec!["deepseek", "开放平台"]);
        // 单引号 / 无方括号 / 逗号分隔，都要能切
        assert_eq!(
            keywords_from_frontmatter("'a','b'"),
            vec!["a".to_string(), "b".to_string()]
        );
        assert_eq!(
            keywords_from_frontmatter("a, b"),
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[test]
    fn points_and_image() {
        assert_eq!(points_count(REAL), 3);
        assert!(has_image(REAL));
        assert!(!has_image("# 标题\n\n只有正文\n"));
    }

    #[test]
    fn first_image_is_relative_path_only() {
        assert_eq!(first_image(REAL), "_assets/00000000.png");
        // 没有图 ⇒ 空串（前端按"无图"处理，不编占位图）
        assert_eq!(first_image("# 标题\n\n只有正文\n"), "");
        // 外链 / data URL 不走后端的文件读取通道
        assert_eq!(first_image("![x](https://a.com/b.png)"), "");
        assert_eq!(first_image("![x](data:image/png;base64,AAA)"), "");
    }

    #[test]
    fn points_stop_at_first_non_list_line() {
        // 要点段下面的「原文引用」与 <details> 机器信息区里也有 `- xxx` 列表项 ——
        // 不在第一个非列表行处停下，3 条要点会被数成 6 条（实测踩过）。
        let body = "# t\n\n## 要点\n\n- 一\n- 二\n- 三\n\n> 原文引用：xxx\n\n---\n<details>\n<summary>机器信息</summary>\n\n- 时间戳 ts：`1`\n- 证据来源：none\n\n</details>\n";
        assert_eq!(points_count(body), 3);
    }

    #[test]
    fn kind_matches_graph_families() {
        assert_eq!(kind_of("", 2), "multi");
        assert_eq!(kind_of("", 1), "single");
        assert_eq!(kind_of("term", 1), "single");
        assert_eq!(kind_of("subject", 1), "subject");
        assert_eq!(kind_of("bridge", 2), "bridge");
        assert_eq!(kind_of("study", 1), "study");
    }

    #[test]
    fn markdown_markers_are_stripped() {
        assert_eq!(strip_inline_markdown("**粗体**与 `代码`"), "粗体与 代码");
        // ⚠ 代码/加粗**外侧**的空格保留：详情面板那边是 markdown 渲染，
        //   `**粗体** 与` 也会渲染成「粗体 与」—— 两边必须一模一样。
        assert_eq!(strip_inline_markdown("圈选的是 **A**，它是 B"), "圈选的是 A，它是 B");
    }
}
