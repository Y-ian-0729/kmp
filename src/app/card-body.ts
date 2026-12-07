// 卡片正文的「切分 + 重建」—— 纯函数，无 DOM 依赖。
//
// ── 为什么单独成文件 ────────────────────────────────────────────────────────
// 这两件事必须**共用同一套行级判定**：
//   · 切分：界面上显示哪几块（结论 / 说明 / 要点 / 原文引用 / 图 / 记录时间）
//   · 重建：保存时把用户改过的「说明正文」写回原文件
// 如果两处各写一套，迟早出现「界面上显示的是 A、写回文件的是 B」——
// 那是最恶心的一种漂移：用户改了、存了、刷新一看内容不对，还查不出原因。
//
// ★ 2026-11-14：为了让「重建」能**保字节**，切分改成**行级分类**（而不是先 join 再正则）。
//   原来的做法是把整段 body join 成字符串再 `.replace(<details>…</details>)` ——
//   那样就丢了行号，没法把用户改的那一块原样塞回去。

/** 一行在卡片正文里的角色。 */
type LineRole =
  /** `> **一句话结论**：…` */
  | 'lead'
  /** `> **关键词**：…` */
  | 'keywords'
  /** `## 要点` 小节标题 */
  | 'pointsTitle'
  /** 要点小节里的条目 */
  | 'point'
  /** `> 原文引用：…` */
  | 'quote'
  /** `![…](_assets/xxx.png)`（相对路径的卡内图片） */
  | 'image'
  /** `> 记录于 …` */
  | 'recorded'
  /** `<details>…</details>` 整块（机器信息） */
  | 'details'
  /** `<!-- … -->` 整块（自动写卡注释） */
  | 'comment'
  /** 独立的 `---` 分隔线 */
  | 'hr'
  /** 正文开头那行 `# 标题`（且与面板标题一致 ⇒ 不重复显示） */
  | 'titleHeading'
  /** 说明正文（**唯一可编辑的一块**） */
  | 'prose'
  /** 空行 */
  | 'blank';

/** 标题比对用：去空白 + 全角转半角 + 小写（与后端 `concept::normalize` 同口径）。 */
export function normalizeTitle(s: string): string {
  return (s ?? "")
    .replace(/\s+/g, "")
    .replace(/[！-～]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xfee0))
    .toLowerCase();
}

/**
 * 把 `> **关键词**：a · b · c` 里那串文字切成词。
 *
 * 分隔符：后端用 ` · `（见 `card_writer.rs` 的 `keywords.join(" · ")`），
 * 但存量卡也可能是 `,` `，` `、` `;` `；` —— 全都当分隔符，**容错不猜**。
 * 去重按归一后比较（`CPU`/`cpu` 是同一个词，但保留第一次出现的写法）。
 */
export function splitKeywordText(raw: string): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const part of raw.split(/[·,，、;；|]/)) {
    const k = part.trim().replace(/^[`*_"']+|[`*_"']+$/g, "").trim();
    if (!k) continue;
    const key = normalizeTitle(k);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    out.push(k);
  }
  return out;
}

/**
 * 从 frontmatter 里读关键词（卡片模板把它同时写进了 frontmatter 和正文，两处都是来源）。
 *
 * ⚠ 后端 `yaml_scalar` **没有数组分支**：`keywords: ["a","b"]` 会被解析成
 *   **一整个字符串** `["a","b"]`，不是数组。所以这里必须自己容错：
 *   数组就取数组；字符串就剥掉 `[` `]` 和引号再按逗号切。
 */
export function keywordsFromFrontmatter(fm: Record<string, unknown>): string[] {
  const v = fm['keywords'];
  if (v === undefined || v === null) return [];
  if (Array.isArray(v)) return v.map((x) => String(x).trim()).filter(Boolean);
  const s = String(v).trim();
  if (!s) return [];
  const inner = /^\[(.*)\]$/s.exec(s);
  return splitKeywordText(inner ? inner[1] : s);
}

/**
 * 这句话是不是**后端自动补建的占位结论**（而不是用户/模型的真解释）。
 *
 * ── 它为什么必须在这里、而不是各显示处自己写一遍 ──────────────────────
 * 「一句话结论」有三个消费方：卡片墙（`CardList.ts`）、详情面板
 * （`CardDetail.ts`）、以及搜索索引。三处若各写一份正则，迟早有一处漏掉，
 * 于是同一张卡在列表里显示「解释待补充」、点开却显示整句 —— 用户看到的是
 * 两个互相矛盾的界面。
 *
 * ── 判据为什么是**中文** ──────────────────────────────────────────────
 * 这不是"拿中文当判据"的错：那句话是**写入磁盘的数据**，不是界面文案 ——
 * 生产者固定在 `src-tauri/src/term_cards.rs:156` 与 `:281`
 * （`format!("{}：由多关键词卡片自动补建，解释待补充。", …)`），
 * 无论界面切到哪个语种，落进 `.md` 的都是这串中文。
 * ⇒ 判**数据**用生产者的字面量是对的；显示时再换成当前语种的句子（见下）。
 *
 * ⚠ 兼容更早的存量卡：`term_cards.rs:294` 的注释记着老口径只写
 *   `{词}：解释待补充。` ⇒ 两个尾巴都要认。
 */
export function isPendingLead(lead: string): boolean {
  return /解释待补充[。.]?\s*$/.test((lead ?? '').trim());
}

/** 卡片正文切分的结果。 */
export interface CardParts {
  /** 一句话结论 */
  lead: string;
  /** 关键词 */
  keywords: string[];
  /** 说明正文 —— **唯一可编辑的一块** */
  prose: string;
  /** 「## 要点」里的条目 */
  points: string[];
  /** 原文引用 */
  quote: string;
  /** 正文里第一张卡内图片的相对路径（`_assets/xxx.png`） */
  imageRel: string;
  /** 「> 记录于 2026-11-13 11:25」 */
  recordedAt: string;
  /** 恒为空（保留字段名，调方与文档仍引用它） */
  origin: string;
  /**
   * 说明正文在**原始正文行数组**里的行号（升序）。
   *
   * 写回时按这些行号替换 ⇒ 其余行（结论 / 关键词 / 要点 / 原文引用 / 图 /
   * 记录时间 / 机器信息 / 注释）**一个字节都不动**。
   */
  proseLines: number[];
}

/**
 * 逐行判定每行在卡片正文里的角色。
 *
 * 顺序**必须**与老实现一致，否则切出来的块会变：
 *   details/comment 整块 → 一句话结论 → 关键词 → 要点小节 → 原文引用 → 记录于
 *   → 卡内图片 → `---` → `# 标题` → 空行 → 说明正文。
 */
export function classifyCardLines(body: string, title = ''): LineRole[] {
  const lines = (body ?? '').split('\n');
  const roles: LineRole[] = [];
  const wantTitle = normalizeTitle(title);
  let inDetails = false;
  let inComment = false;
  let inPoints = false;

  for (const line of lines) {
    const t = line.trim();

    // ── 整块：机器信息 / 自动写卡注释 ────────────────────────────────
    if (inDetails) {
      roles.push('details');
      if (/^<\/details\s*>/i.test(t)) inDetails = false;
      continue;
    }
    if (inComment) {
      roles.push('comment');
      if (t.includes('-->')) inComment = false;
      continue;
    }
    if (/^<details\b/i.test(t)) {
      roles.push('details');
      inDetails = true;
      continue;
    }
    if (/^<!--/.test(t)) {
      roles.push('comment');
      inComment = true;
      continue;
    }

    // ── 三秒区 ──────────────────────────────────────────────────────
    if (/^>\s*\*\*一句话结论\*\*[：:]/.test(t)) {
      roles.push('lead');
      continue;
    }
    if (/^>\s*\*\*关键词\*\*[：:]/.test(t)) {
      roles.push('keywords');
      continue;
    }

    // ── 要点小节（标题 + 它下面的 bullet）──────────────────────────
    // 标题本身不吃掉（只吃它下面的 bullet），这点与老实现一致。
    if (/^#{1,6}\s*要点\s*$/.test(t)) {
      roles.push('pointsTitle');
      inPoints = true;
      continue;
    }
    if (inPoints) {
      if (/^[-*+]\s+/.test(t)) {
        roles.push('point');
        continue;
      }
      if (t === '') {
        roles.push('blank');
        continue;
      }
      inPoints = false; // 遇到别的行 ⇒ 要点段结束（这一行继续往下判）
    }

    if (/^>\s*原文引用[：:]/.test(t)) {
      roles.push('quote');
      continue;
    }
    if (/^>\s*记录于\s*/.test(t)) {
      roles.push('recorded');
      continue;
    }

    const im = t.match(/^!\[([^\]]*)\]\(([^)]+)\)$/);
    if (im && !/^(https?:|data:|asset:|tauri:)/i.test(im[2])) {
      roles.push('image');
      continue;
    }

    if (/^---+\s*$/.test(t)) {
      roles.push('hr');
      continue;
    }

    // 正文开头那行 `# 标题` 与面板顶部大标题重复 ⇒ 只在**两者一致**时剥掉；
    // 不一致（用户手改过正文标题）就原样留在正文里 —— 不猜、不丢。
    const h1 = t.match(/^#\s+(.+)$/);
    if (h1) {
      roles.push(wantTitle && normalizeTitle(h1[1]) === wantTitle ? 'titleHeading' : 'prose');
      continue;
    }

    if (t === '') {
      roles.push('blank');
      continue;
    }
    roles.push('prose');
  }

  return roles;
}

/**
 * 按卡片版式把正文拆成各段。
 *
 * 为什么要在前端再拆一次（而不是让后端分开存）：
 *   卡片是 **markdown 文件**，格式必须自解释（用户会直接打开它）；
 *   前端只是按同一套约定**呈现**它。拆不出来就原样渲染 —— 不猜、不丢内容。
 */
export function splitCardBody(body: string, title = ''): CardParts {
  const raw = body ?? '';
  const lines = raw.split('\n');
  const roles = classifyCardLines(raw, title);

  let lead = '';
  let keywords: string[] = [];
  let quote = '';
  let recordedAt = '';
  let imageRel = '';
  const points: string[] = [];
  const proseLines: number[] = [];

  for (let i = 0; i < lines.length; i++) {
    const role = roles[i];
    const t = lines[i].trim();
    switch (role) {
      case 'lead': {
        const m = t.match(/^>\s*\*\*一句话结论\*\*[：:]\s*(.+)$/);
        if (m) lead = m[1].trim();
        break;
      }
      case 'keywords': {
        const mk = t.match(/^>\s*\*\*关键词\*\*[：:]\s*(.+)$/);
        if (mk) keywords = splitKeywordText(mk[1]);
        break;
      }
      case 'point': {
        const bm = t.match(/^[-*+]\s+(.+)$/);
        if (bm) points.push(bm[1].trim());
        break;
      }
      case 'quote': {
        const qm = t.match(/^>\s*原文引用[：:]\s*(.+)$/);
        if (qm) quote = qm[1].trim();
        break;
      }
      case 'recorded': {
        const rm = t.match(/^>\s*记录于\s*(.+)$/);
        if (rm) recordedAt = rm[1].trim();
        break;
      }
      case 'image': {
        const im = t.match(/^!\[([^\]]*)\]\(([^)]+)\)$/);
        if (im && !imageRel) imageRel = im[2].trim();
        break;
      }
      case 'prose': {
        proseLines.push(i);
        break;
      }
      default:
        break;
    }
  }

  // 说明正文的**展示文本**：取首尾 prose 行之间的整段，
  // 但只保留 prose 与空行（结构行不进正文，机器信息区与分隔线不显示）。
  const prose = buildProseText(lines, roles, proseLines);

  return { lead, keywords, prose, points, quote, imageRel, recordedAt, origin: '', proseLines };
}

/**
 * 组装说明正文的展示文本。
 *
 * 取「第一行 prose 到最后一行 prose」之间的跨度，滤掉结构行（机器信息 / 分隔线 /
 * 与标题重复的 `# 标题`），空行压成一个。**与老实现的输出一致**。
 */
function buildProseText(lines: string[], roles: LineRole[], proseLines: number[]): string {
  if (proseLines.length === 0) return '';
  const first = proseLines[0];
  const last = proseLines[proseLines.length - 1];
  const kept: string[] = [];
  for (let i = first; i <= last; i++) {
    const r = roles[i];
    if (r !== 'prose' && r !== 'blank') continue;
    kept.push(lines[i]);
  }
  return kept
    .join('\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

/**
 * 把改过的标题与说明正文**写回原始正文**。
 *
 * 纪律：
 *   · **只动两处** —— 说明正文（按行号替换）与正文开头那行 `# 标题`（跟着标题改）。
 *   · 其余行（结论 / 关键词 / 要点 / 原文引用 / 图片 / 记录时间 / 机器信息 / 注释）
 *     **一个字节都不动** —— 卡片文件是用户自己的 markdown，不能因为编辑一次就被重排。
 *   · 文件名**不改**（改名会断掉 DB / 图谱 / 锚点里的路径引用）。
 */
export function rebuildCardBody(
  body: string,
  oldTitle: string,
  newTitle: string,
  newProse: string
): string {
  const raw = body ?? '';
  const lines = raw.split('\n');
  const roles = classifyCardLines(raw, oldTitle);

  const proseIdx: number[] = [];
  for (let i = 0; i < roles.length; i++) {
    if (roles[i] === 'prose') proseIdx.push(i);
  }

  // 要删的行 = 全部 prose 行 + 夹在两个 prose 行之间的空行
  //（那些空行是段落之间的分隔；不删的话会留下一串空行）
  const remove = new Set<number>(proseIdx);
  for (let k = 0; k + 1 < proseIdx.length; k++) {
    for (let i = proseIdx[k] + 1; i < proseIdx[k + 1]; i++) {
      if (roles[i] === 'blank') remove.add(i);
    }
  }

  const newProseLines = (newProse ?? '').replace(/\r\n/g, '\n').split('\n');
  let out: string[] = [];
  let inserted = false;

  for (let i = 0; i < lines.length; i++) {
    // 标题行：跟着新标题走（否则正文里会留下一个和标题不一致的旧 `# 标题`）
    if (roles[i] === 'titleHeading') {
      out.push(`# ${newTitle}`);
      continue;
    }
    if (proseIdx.length > 0 && i === proseIdx[0]) {
      out.push(...newProseLines);
      inserted = true;
    }
    if (remove.has(i)) continue;
    out.push(lines[i]);
  }

  if (!inserted) {
    // 原来就没有说明正文（术语卡常见）⇒ 插在「结论 / 关键词」之后
    let anchor = -1;
    for (let i = 0; i < roles.length; i++) {
      if (roles[i] === 'lead' || roles[i] === 'keywords') anchor = i;
    }
    if (anchor < 0) {
      out = [...newProseLines, '', ...out];
    } else {
      const head = out.slice(0, anchor + 1);
      const tail = out.slice(anchor + 1);
      out = [...head, '', ...newProseLines, ...tail];
    }
  }

  return out.join('\n').replace(/\n{3,}/g, '\n\n');
}
