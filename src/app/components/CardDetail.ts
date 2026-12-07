// 卡片详情面板（共享组件）
//
// 2026-09-24 结构改造：**从 CardList 抽出**。
// 为什么必须抽出：详情面板原来只存在于 `CardList.renderDetail`（private），
// 于是「别处想打开一张卡」只能各自重写 —— 这正是「6 处标题显示却打不开」的成因之一。
// 抽成共享模块后，卡片列表 / 常驻搜索栏 / 各处标题都调同一份实现（**不产生第二套**）。
//
// ★ 同时落地「字段分层」（master 痛点③）：
//   原实现是 `// frontmatter 全部键值` —— 无条件平铺 20+ 个键，
//   其中 `bbox`（内部坐标）/`code`（内部编码）/`ts`（毫秒戳）/`evidence_text`（OCR 乱码）
//   对用户完全没有意义。现在：**用户字段进主视图，内部字段折叠进「技术信息」**。

import { invoke } from "@tauri-apps/api/core";
// 版式跟着组件走：悬浮会话窗（panel.html）不引 styles.css，
// 卡片规则若只写在 styles.css 里，那边点开卡片就是一堆裸块。
import "./card-detail.css";
// ★ 2026-10-22（master 拍板「知识卡片重做 UI **全换**」）：
//   卡片的外壳（浮层 + 卡盒 + 关闭 + Esc）不再由本文件自己造，
//   统一走 `floating-card.ts`（读书页、卡片页、图谱、悬浮窗现在共用同一份）。
//   本文件只剩**内容**：标题下方关键词、元信息、正文 markdown。
import { openFloatCard, closeFloatCard } from "./floating-card";
import { bindImagePreview } from "../image-lightbox";
import { log as log } from "../log";
import { renderMarkdown, renderInlineMarkdown } from "../markdown";
// ★ 2026-11-14（用户反馈）：详情浮层里的关键词标签原先用**原生 `title`**，
//   浏览器会弹系统样式的小黄框，与整套深色浮层完全不搭 ⇒ 统一走自研浮层。
import { attachHoverTip } from "./HoverTip";
// ★ 2026-11-14：正文的「切分 + 重建」搬进 `card-body.ts` ——
//   显示与写回必须共用同一套行级判定，否则会出现"显示 A、写回 B"的漂移。
import {
  splitCardBody,
  rebuildCardBody,
  normalizeTitle,
  keywordsFromFrontmatter,
  isPendingLead,
} from "../card-body";
// ★ 2026-11-14（用户反馈）：类型信息（「圈选卡」/「术语卡」…）原先挂在卡片墙
//   整卡的原生 `title` 上 —— 浏览器系统样式的小黄框会与自研深色浮层重叠 ⇒ 挪到详情卡头。
import { typeBadge } from "../card-kind";
// ★ 2026-11-18「一模一样」批次（/m04984）：卡片区的卡与读书页的卡
//   必须是**同一张卡**，追问也必须走**同一份实现**。
//   `ask.ts` 文件头早就写明「两半都不属于阅读页 —— 卡片详情页也会追问」，
//   只是当时没接上；这里把它接上，不为卡片区另写一套。
import { askCard } from "../study/ask";
// ★ 2026-11-18「一模一样」批次：追问子卡清单走 `ipc.ts` 的封装，不在这里直接 invoke。
//   项目有一条硬纪律：**命令名只许出现在 `ipc.ts`** —— 各处直接 invoke 的话，
//   改名/换参数时 `audit_invoke_keys.py` 只能对账一半，另一半静默失效。
import { studyCardChildren } from "../study/ipc";
import { errText, t } from "../locale";

export interface CardDetailData {
  name: string;
  path: string;
  frontmatter: Record<string, unknown>;
  body: string;
}

/** 两组关键词合并去重（按归一后比较，保留先出现的写法，顺序不变）。 */
function mergeKeywords(a: string[], b: string[]): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const k of [...a, ...b]) {
    const t = (k ?? "").trim();
    const key = normalizeTitle(t);
    if (!t || !key || seen.has(key)) continue;
    seen.add(key);
    out.push(t);
  }
  return out;
}

/**
 * 给关键词标签挂上「点开这个词对应的概念卡」。
 *
 * ★ master 2026-10-21：「留成小标签，且**点击可以直接打开其生成的卡片**」。
 *
 * 桥接靠什么：圈选时模型给出的每个概念词，`concept::spawn_term_cards` 都会派生一张卡，
 * 那张卡的 `title` **就是这个词本身**、`origin == "term"`（见 `concept.rs`）。
 * 所以「词 → 卡」只用 `title` 精确相等来配对。
 *
 * ⚠ 两条纪律：
 *   ① **绝不做假按钮**：只有真的找到卡，才加 `--link` 修饰类（才 `cursor:pointer`、才可点）。
 *      找不到的词保持灰底静态标签 —— 用户不会点一个点了没反应的东西。
 *   ② 卡片列表里 **title 撞名是可能的**（同一个词被圈过两次会各派生一张卡）。
 *      这里取**第一张**（`list_cards` 的顺序稳定）而不是全弹一遍 —— 但会在日志里记下命中数，
 *      排查时能看出"这个词撞了几张卡"。
 */
async function linkKeywordChips(
  kwBox: HTMLElement,
  cardPath: string,
  onOpen?: (path: string, title: string) => void
): Promise<void> {
  type Row = { title?: string; path: string; origin?: string };
  let rows: Row[];
  try {
 // 关键词标签要能连到学科卡（点它会打开学科说明），所以放行。
    rows = await invoke<Row[]>('list_cards', { includeStudy: true, includeSubject: true });
  } catch (e) {
    log(`[card-detail] 关键词标签查卡失败（保持静态）: ${String(e)}`);
    return;
  }
  if (!Array.isArray(rows) || !rows.length) return;

  // 按归一标题建索引：key -> 命中行（保持原顺序，取第一张）
  const byTitle = new Map<string, Row[]>();
  for (const r of rows) {
    const key = normalizeTitle(String(r.title ?? ''));
    if (!key) continue;
    if (!byTitle.has(key)) byTitle.set(key, []);
    byTitle.get(key)!.push(r);
  }

  for (const chip of Array.from(kwBox.querySelectorAll<HTMLElement>('.detail-panel__kw-chip'))) {
    const word = chip.dataset['keyword'] ?? '';
    const hits = byTitle.get(normalizeTitle(word)) ?? [];
    // 自己这张卡不算（点自己的标签不该"打开自己"）
    const target = hits.filter((r) => r.path !== cardPath);
    if (!target.length) continue;
    if (target.length > 1) {
      log(`[card-detail] 关键词「${word}」命中 ${target.length} 张卡，取第一张: ${target[0].path}`);
    }
    const first = target[0];
    chip.classList.add('detail-panel__kw-chip--link');
    chip.setAttribute('role', 'button');
    chip.setAttribute('tabindex', '0');
    // ★ 2026-11-14（用户反馈）：**不再用原生 `title`**。
    //   原生 title 是浏览器系统样式的小黄框，与整套深色浮层不搭 ⇒ 统一走自研浮层。
    attachHoverTip(chip, {
      text: t('carddetail.linkKeywordChips.01', { word: word }),
      always: true,
    });
    const open = (ev: Event) => {
      ev.preventDefault();
      ev.stopPropagation();
      // ★ 2026-11-13（分栏阅读区）：把"打开某张卡"做成可注入的回调。
      //   浮层版点了开一张浮层卡；分栏阅读区版点了应当**换掉阅读区里的内容**
      //   （阅读区位置固定是 Superhuman 式分栏的核心 —— 空间一致性）。
      if (onOpen) {
        onOpen(first.path, first.title ?? word);
        return;
      }
      // ★ 2026-10-22：宿主的找法改了。
      //   改动前卡片是 `host > .detail-panel`（一层），所以 `.detail-panel` 的父就是 host。
      //   现在卡片外面多了一层浮层：`host > .kmp-float > .detail-panel`，
      //   取 `.detail-panel` 的父会拿到**浮层根**，于是新卡被开进旧浮层里 ——
      //   `openFloatCard` 会先关掉宿主内的浮层，宿主却是浮层自身 ⇒ 视觉上"点了没反应"。
      //   正确宿主 = 浮层根的父元素。
      const host = chip.closest('.kmp-float')?.parentElement as HTMLElement | null;
      if (!host) return;
      void openCardDetail(host, first.path, word);
    };
    chip.addEventListener('click', open);
    chip.addEventListener('keydown', (ev) => {
      const ke = ev as KeyboardEvent;
      if (ke.key === 'Enter' || ke.key === ' ') open(ke);
    });
  }
}

// ★ 批 D2（2026-09-27）：`BODY_EXPAND_THRESHOLD`（500 字截断 + 展开按钮）**已删除**。
// 改动前它把正文截断到 500 字再给一个「展开」按钮 —— 而正文是**渲染后的 markdown**，
// 按字符数截断会把一个 `<p>`/`<ul>` 从中间切断，渲染出一段坏 HTML。
// 现在正文完整渲染、由 `details` 负责"原文"的收起；阅读长度交给 CSS 的阅读宽度限制。

/**
 * 用户字段白名单 —— **只有这些进主视图**。
 * 判据：一个非开发者看到它，能不能理解、能不能用上。
 *
 * ★ 2026-09-27：删掉 `score`（分数体系已下线，卡里不再有该字段）。
 *
 * ★ 2026-10-21（master：「空隙过于多」「现在的太丑了」）：
 *   删掉 `title` —— 面板顶部的大标题**就是** frontmatter 的 title，
 *   再列一行 `title  参考面` 等于把同一个词写两遍（旧版还有第三遍：正文里的 `# 参考面`）。
 *   字段本身留在卡片文件里，一个都没删，只是不在这一栏重复。
 *
 * ★ 2026-11-14（卡片内容改版）：`USER_FIELDS` **整个常量下线**。
 *   它列的那几个字段（status / created / updated / due / last_review）全是**系统内部状态**，
 *   界面上不该出现 —— 详情最显眼的位置摆一张内部状态表，是"简陋感"的一大来源。
 *   卡片文件里的字段一个都没删，要查直接打开 .md。
 */

/**
 * 内部字段里**尤其**不该出现的（用于自检与文档，不改行为）。
 *
 * ★ 2026-09-27：把 `score` / `base_score` 补进来。它们已从体系里下线，
 * 但**存量卡**在迁移跑完前仍可能带着 —— 那时它们会落进「技术信息」，
 * 并在这里被标成"junk"，视觉上明确提示"这是开发期字段"。
 */
export const JUNK_FIELDS = [
  'bbox', 'code', 'ts', 'evidence_text', 'evidence_source',
  'l1_hash', 'norm_hash', 'score', 'base_score',
];

/**
 * 一张卡的「壳」—— 关键词标签在哪、元信息与正文在哪。
 *
 * ★ 为什么要抽象成壳：卡片区有两种读法（浮层 / 分栏阅读区），
 *   但**卡片内容本身只有一份实现**。抽出壳之后，两边共用 `mountCardContent`，
 *   不会出现"浮层里有关键词、阅读区里没有"这种漂移。
 */
export interface CardShell {
  /** 外壳（浮层卡盒 / 分栏阅读区），用于挂 `data-name` 等 */
  card: HTMLElement;
  /** 关键词标签所在的容器（可为 null —— 浮层里由 openFloatCard 建） */
  tagsBox: HTMLElement | null;
  /** 元信息 / 结论 / 正文所在的容器 */
  body: HTMLElement;
  /** 卡脚（浮层的底部条）——「制作于 …」放这里 */
  foot?: HTMLElement | null;
  /** 卡头（浮层里由 openFloatCard 建）—— 标题输入框要插在这里 */
  head?: HTMLElement | null;
}

/**
 * 编辑态的开关。
 *
 * ★ 为什么要有这个"外部句柄"：浮层的 Esc 监听在 `document` 上（capture 阶段），
 *   比卡片内部任何监听都早触发 ⇒ 编辑态下想让 Esc =「取消编辑」而不是「关掉卡片」，
 *   只能由浮层外壳在关闭前问一句"现在能不能关"。
 */
export interface CardEditingCtl {
  /** 当前是否处于编辑态 */
  editing: boolean;
  /** 退出编辑态（丢弃未保存的修改） */
  cancel: () => void;
}

/** 内容装配时需要外部配合的几件事。 */
export interface CardMountHooks {
  /** 保存成功后：调用方刷新自己的列表（标题变了，列表要跟着变） */
  onSaved?: (path: string) => void;
  /** 保存成功后：重画这张卡（浮层版会把整张卡重开一次） */
  rerender?: () => void;
  /** 编辑态开关（浮层用它决定 Esc 的行为） */
  editingCtl?: CardEditingCtl;
}

/**
 * 把一张卡的**内容**填进壳里 —— 浮层与分栏阅读区共用这一份实现。
 *
 * 装进去的东西：用户字段（status/created/updated/due/last_review）、
 * 一句话结论、正文 markdown、正文里的图片、可点的关键词标签。
 */
function mountCardContent(
  shell: CardShell,
  detail: CardDetailData,
  onOpen?: (path: string, title: string) => void,
  hooks?: CardMountHooks
): void {
  // 正文只拆**一次**：结论 / 关键词 / 剩余正文 / 原文四样共用同一份切分结果。
  const titleText = detail.frontmatter['title']?.toString() ?? detail.name;
  const {
    lead,
    keywords: bodyKw,
    prose,
    points,
    quote,
    imageRel,
    recordedAt,
    origin,
  } = splitCardBody(detail.body, titleText);
  // 关键词两处合并（正文行 + frontmatter）：任一处有就不丢。
  const kwAll = mergeKeywords(bodyKw, keywordsFromFrontmatter(detail.frontmatter));

  // ── 关键词小标签的"能不能点"──────────────────────────────────────────
  //
  // 数据来源是**两处合并**：正文里那行 `> **关键词**：…` 与 frontmatter 的 `keywords`。
  // 两处正常是同一份，但存量卡可能只有其中一处 ⇒ 合并去重，任一处有就不丢。
  //
  // 拍板改成浮层之后，可点的标签由 `openFloatCard` 建在卡头里（含 `data-keyword`），
  // 这里只负责**异步补问一句"哪个词真有对应概念卡"**，有就加 `--link` 类。
  if (kwAll.length && shell.tagsBox) {
    void linkKeywordChips(shell.tagsBox, detail.path, onOpen);
  }

  // ★ 2026-11-14（卡片内容改版）：**「用户字段」键值表整块下线**。
  //   原来这里在正文最上方渲染一张 `status / created / updated / due` 的中英文键值表。
  //   那是**系统内部状态**（"了解中"是内部状态词、`due` 是复习体系残留），
  //   用户看不懂也不需要 —— 它却占着详情最显眼的位置。
  //   字段仍在卡片文件里，一个都没删；只是不再摆到界面上。
  //   要查原始字段：直接打开那个 .md 文件。

  // ── 卡头：类型小字（「圈选卡」/「术语卡」…）────────────────────────────
  //
  // ★ 2026-11-14（用户反馈）：类型信息原先挂在**卡片墙整卡的原生 `title`** 上。
  //   那条路走不通（系统样式 + 与自研浮层重叠 + 标题重复一遍）⇒ 挪到这里。
  //
  // 为什么详情浮层是对的地方：
  //   · 卡片墙是**扫读**的地方，一行小字会挤掉本来就窄的列表列；
  //   · 详情浮层是**专门来看这张卡**的地方，"这张卡是怎么来的"在这里才有用；
  //   · 研究文档《cards-visual-research》早就把"类型 → 详情头一行小字"列为落位。
  //
  // 数据来自 frontmatter 的 `origin`（后端写卡时落盘，`get_card` 原样回传）。
  // ⚠ 注意**不是** `splitCardBody` 返回的 `origin` —— 那个字段恒为空，
  //   它是「原文（可回看）」的遗留名，与卡片类型无关。
  const originTag = String(detail.frontmatter['origin'] ?? '').trim();
  {
    const kindEl = document.createElement('div');
    kindEl.className = 'detail-panel__kind';
    kindEl.textContent = typeBadge(originTag);
    // 放在标题下面、关键词标签行上面 —— 先说"这是什么卡"，再说它讲什么。
    const titleEl0 = shell.head?.querySelector<HTMLElement>('.detail-panel__title');
    if (titleEl0?.parentElement) {
      titleEl0.parentElement.insertBefore(kindEl, titleEl0.nextSibling);
    } else {
      shell.head?.appendChild(kindEl);
    }
  }

  // ── 正文：**真正渲染 markdown**（批 D2）────────────────────────────
  //
  // ★ 改动前这里是 `text.textContent = detail.body` —— 把整段 markdown 当**纯文本**
  //   平铺，于是用户看到的是 `## 溯源`、`**加粗**`、`- 时间戳 ts：\`123\`` 这类原始标记。
  //   这是"卡片排版不利于观看"最直接的一条。
  //
  //   现在按卡片版式（批 D1 定的结构）**分区渲染**：
  //     三秒区（标题 + 一句话结论）→ 正文（markdown）→ 原文（折叠）→ 元信息（折叠）。
  //   渲染走 `app/markdown.ts` 的**唯一入口**，与会话流式渲染同一实例、同一选项。
  //
  //   ⚠ 安全：`renderMarkdown` 用 `html:false`。卡片正文是**用户可编辑内容**，
  //     允许裸 HTML 就等于允许 `onerror` 类载荷（CSP 的 unsafe-inline 拦不住）。
  //
  // ★ 2026-10-22：正文不再自己建容器 —— 浮层的卡身（`handle.body`）就是那个可滚区。
  //   给它补上 `.detail-panel__body` 类，正文的字体/行高规则照旧生效。
  const body = shell.body;
  body.classList.add('detail-panel__body');

  if (lead) {
    const leadEl = document.createElement('div');
    leadEl.className = 'detail-panel__lead';
    // ★ 2026-10-21：原来这里是 `textContent = lead` —— 模型的第一句常写成
    //   `**参考面的变化**指的是…`，于是面板上**直接露出两颗星号**（实测真卡）。
    //   改用行内渲染（与全项目同一个 md 实例），加粗正常生效、纯文本照旧。
    //   ⚠ 只走 `renderInlineMarkdown`（html:false），不引第二条渲染路径。
    //
    // ★ 2026-12-07 · i18n：**自动补建的占位结论也在这里换语种**。
    //   上一批只改了卡片墙（`CardList.ts`），详情面板漏了 —— 于是英文界面里
    //   列表上是一枚英文小标签、点开却是整句中文（数据里写的就是中文）。
    //   同一张卡在两个界面上说两种话，比两处都露中文更糟（用户会以为点错了卡）。
    //   判别走 `card-body.ts::isPendingLead`，与卡片墙**同一份判据**。
    const leadPending = isPendingLead(lead);
    leadEl.innerHTML = renderInlineMarkdown(
      leadPending ? t('cardlist.autoBuilt.01') : lead,
    );
    leadEl.dataset.role = leadPending ? 'card-lead-pending' : 'card-lead';
    body.appendChild(leadEl);
  }

  // ── 说明段（markdown）────────────────────────────────────────────────
  const text = document.createElement('div');
  text.className = 'detail-panel__body-text';
  text.dataset.role = 'card-body';
  text.innerHTML = renderMarkdown(prose);
  body.appendChild(text);

  // ── 可编辑区：标题 + 说明正文（其余一律只读）─────────────────────────
  //
  // ★ 2026-11-14（用户要求）：「卡片里的标题和正文内容可编辑，其他部分不能更改
  //   （关键词、日期、图片、提示词部分）」。
  //   ⇒ 只有两处能改：
  //     ① 标题     → frontmatter 的 `title`，同时正文首行 `# 标题` 跟着改
  //     ② 说明正文 → 模型写的那几段解释
  //   关键词 / 一句话结论 / 要点 / 原文引用 / 圈选截图 / 记录时间 / 机器信息
  //   **全部只读** —— 它们是"这张卡从哪来、判读成了什么"的证据，
  //   改了就不是这张卡了。
  //
  // 为什么用 `<input>` / `<textarea>` 而不是 `contenteditable`：
  //   contenteditable 的光标定位、撤销栈、粘贴纯文本、读屏播报都得自己收拾；
  //   原生控件的行为是浏览器保证的（Tab 顺序、无障碍、移动端键盘全都免费）。
  const titleEl = shell.head?.querySelector<HTMLElement>('.detail-panel__title') ?? null;

  const titleInput = document.createElement('input');
  titleInput.type = 'text';
  titleInput.className = 'detail-panel__title-input';
  titleInput.value = titleText;
  titleInput.setAttribute('aria-label', t('carddetail.mountCardContent.01'));
  titleInput.hidden = true;
  if (titleEl?.parentElement) titleEl.parentElement.insertBefore(titleInput, titleEl);
  else shell.head?.appendChild(titleInput);

  const proseInput = document.createElement('textarea');
  proseInput.className = 'detail-panel__prose-input';
  proseInput.value = prose;
  proseInput.setAttribute('aria-label', t('carddetail.mountCardContent.02'));
  proseInput.rows = 8;
  proseInput.hidden = true;
  body.insertBefore(proseInput, text);

  // ── 要点区：左侧要点列表 + 右侧一张缩小的圈选图 ───────────────────────
  //
  // ★ 2026-11-14（用户反馈）：「证据」不该单开一节 —— 要点和圈选图放**同一个区域**，
  //   要点的位置不动，圈选图缩小后放到右侧（160px）。
  if (points.length || imageRel) {
    const sec = document.createElement('div');
    sec.className = 'detail-panel__points';

    const hd = document.createElement('div');
    hd.className = 'detail-panel__sec';
    hd.textContent = points.length ? t('carddetail.mountCardContent.03', { length: points.length }) : t('carddetail.mountCardContent.04');
    sec.appendChild(hd);

    const grid = document.createElement('div');
    // 有图才分两栏 —— 没图的卡不该空占右边 160px
    grid.className = imageRel
      ? 'detail-panel__points-grid has-thumb'
      : 'detail-panel__points-grid';

    if (points.length) {
      const ul = document.createElement('ul');
      ul.className = 'detail-panel__pts';
      for (const p of points) {
        const li = document.createElement('li');
        li.textContent = p;
        ul.appendChild(li);
      }
      grid.appendChild(ul);
    }

    if (imageRel) {
      const fig = document.createElement('figure');
      fig.className = 'detail-panel__thumb';
      const img = document.createElement('img');
      img.alt = '';
      img.decoding = 'async';
      img.src = imageRel; // 相对路径 → mountCardImages 异步换成 data URL
      fig.appendChild(img);
      const cap = document.createElement('figcaption');
      // 有原文就显示原文（那才是"我圈到的那句话"），没有就说明这是圈选区域
      cap.textContent = quote ? t('carddetail.mountCardContent.05', { quote: quote }) : t('carddetail.mountCardContent.06');
      fig.appendChild(cap);
      grid.appendChild(fig);
      // 相对路径 → data URL + 点开预览（异步，失败静默）
      void mountCardImages(fig, detail.path);
    }

    sec.appendChild(grid);
    body.appendChild(sec);
  }

  // ── 制作时间（卡脚）───────────────────────────────────────────────────
  //
  // ★ 2026-11-14：用户定的结构最后一段是「卡片制作时间，字号小一点」。
  //   优先用正文里的「记录于 …」（精确到分），没有就退回 frontmatter 的 created。
  const fm = detail.frontmatter;
  const created = String(fm['created'] ?? '').trim();
  const when = recordedAt || created;

  // ── 卡脚：左「编辑 / 取消」，右「制作于 / 保存」───────────────────────
  //
  // 制作时间是**只读信息**（用户改不了，也不该改）⇒ 它和「保存」并排放在右边，
  // 进编辑态也不消失 —— 用户能对照着看"这张卡是什么时候做的"。
  let setEditing: (on: boolean) => void = () => {};
  if (shell.foot) {
    const footLeft = document.createElement('div');
    footLeft.className = 'detail-panel__foot-left';
    const footRight = document.createElement('div');
    footRight.className = 'detail-panel__foot-right';

    const editBtn = document.createElement('button');
    editBtn.type = 'button';
    editBtn.className = 'detail-panel__edit-btn';
    editBtn.textContent = t('carddetail.mountCardContent.07');
    editBtn.title = t('carddetail.mountCardContent.08');

    const cancelBtn = document.createElement('button');
    cancelBtn.type = 'button';
    cancelBtn.className = 'detail-panel__edit-btn';
    cancelBtn.textContent = t('carddetail.mountCardContent.09');
    cancelBtn.title = t('carddetail.mountCardContent.10');
    cancelBtn.hidden = true;

    const saveBtn = document.createElement('button');
    saveBtn.type = 'button';
    saveBtn.className = 'detail-panel__save-btn';
    saveBtn.textContent = t('carddetail.mountCardContent.11');
    saveBtn.title = t('carddetail.mountCardContent.12');
    saveBtn.hidden = true;

    footLeft.appendChild(editBtn);
    footLeft.appendChild(cancelBtn);

    if (when) {
      const stamp = document.createElement('div');
      stamp.className = 'detail-panel__stamp';
      stamp.textContent = t('carddetail.mountCardContent.13', { when: when });
      footRight.appendChild(stamp);
    }
    // 「保存」放**最右**（主动作在视觉终点）；制作时间在它左边当只读旁注。
    footRight.appendChild(saveBtn);

    shell.foot.appendChild(footLeft);
    shell.foot.appendChild(footRight);

    // ── 编辑态开关 ──────────────────────────────────────────────────
    setEditing = (on: boolean): void => {
      if (hooks?.editingCtl) hooks.editingCtl.editing = on;
      if (titleEl) titleEl.hidden = on;
      titleInput.hidden = !on;
      text.hidden = on;
      proseInput.hidden = !on;
      editBtn.hidden = on;
      cancelBtn.hidden = !on;
      saveBtn.hidden = !on;
      if (on) {
        titleInput.focus();
        titleInput.select();
      }
    };

    const enterEdit = (): void => setEditing(true);
    const cancelEdit = (): void => {
      // 丢弃未保存的修改：把输入框里的内容还原成原值
      titleInput.value = titleText;
      proseInput.value = prose;
      setEditing(false);
    };
    if (hooks?.editingCtl) hooks.editingCtl.cancel = cancelEdit;

    editBtn.addEventListener('click', enterEdit);
    cancelBtn.addEventListener('click', cancelEdit);

    saveBtn.addEventListener('click', () => {
      void (async () => {
        const nt = (titleInput.value ?? '').trim();
        if (!nt) {
          log('[card-detail] 标题不能为空，未保存');
          titleInput.focus();
          return;
        }
        const np = proseInput.value ?? '';
        saveBtn.disabled = true;
        saveBtn.textContent = t('carddetail.mountCardContent.14');
        try {
          // 只替换「说明正文」与标题两处，其余行一个字节不动（见 card-body.ts）
          const newBody = rebuildCardBody(detail.body, titleText, nt, np);
          await invoke('card_save', { cardPath: detail.path, title: nt, body: newBody });
          log(`[card-detail] 已保存 card=${detail.name} title=${nt}`);
          hooks?.onSaved?.(detail.path);
          hooks?.rerender?.();
        } catch (e) {
          log(`[card-detail] 保存失败: ${String(e)}`);
          saveBtn.disabled = false;
          saveBtn.textContent = t('carddetail.mountCardContent.15');
          // 失败必须**说出来** —— 静默失败最让人抓狂（用户以为存了，其实没存）
          let err = shell.card.querySelector<HTMLElement>('.detail-panel__err');
          if (!err) {
            err = document.createElement('div');
            err.className = 'detail-panel__err';
            shell.card.appendChild(err);
          }
          err.textContent = t('carddetail.mountCardContent.16', { e: errText(e) });
        }
      })();
    });
  }

  // ★ 2026-10-21（master 拍板）：**「原文（可回看）」折叠块下线**。
  //   原文已经是正文的一部分（不抽走），这里再折一次等于把同一段字藏两遍。
  //   `origin` 仍由 `splitCardBody` 返回（恒为空），调方与文档不用改名字。
  if (origin) {
    const det = document.createElement('details');
    det.className = 'detail-panel__origin';
    const sum = document.createElement('summary');
    sum.className = 'detail-panel__origin-hd';
    sum.textContent = t('carddetail.mountCardContent.17');
    det.appendChild(sum);
    const pre = document.createElement('div');
    pre.className = 'detail-panel__origin-bd';
    pre.innerHTML = renderMarkdown(origin);
    det.appendChild(pre);
    body.appendChild(det);
  }

 // ── 追问区（★ 2026-11-18「一模一样」批次 · ）──────────────
  //
  // 为什么追加在**最下方**：master 的原话是「都只在卡片最下方显示追问的卡片标题」。
  // 为什么放在 `mountCardContent` 里而不是 `renderCardDetail` 里：
  //   读书页的卡与卡片区的卡必须**是同一张卡**（这正是本批次的全部目的）。
  //   只要有一处把追问单独实现，就会出现"面板里能追问、书里不能"这种
  //   「两处各留一套」——`ask.ts` 文件头早就把这条教训写下了。
  mountAskArea(shell, detail, onOpen);
}

/**
 * 卡片最下方的追问区：一个输入框 + 一个「追问」按钮 + 已经问过的卡标题列表。
 *
 * ── 三个元素的位置（拍板）──────────────────────────────
 *   ① 追问入口（输入框 + 按钮）——固定在卡片底部，永远在；
 *   ② 「追问过 N 条」小标题 + 标题列表 —— 排在入口**下面**（这才是"最下方"）。
 *   列表点一下就打开那张追问卡（走 `onOpen`，与关键词 chip 同一条路）。
 *
 * ── 为什么列表要**再查一次库**，而不是从追问返回值里攒 ──────────────────
 * 卡片可能是**别人追问过很久之后**才被打开的（关掉程序重开也算）。
 * 只靠"这次会话里问过什么"攒，重开一张卡后列表就空了 ——
 * 而用户看到的会是"我明明追问过，它说没有"。
 *
 * ── 失败怎么处理（不许静默，也不许弹假按钮）────────────────────────────
 *   · 取列表失败 ⇒ 该区块**整块不出现**（没有追问入口就谈不上列表），
 *     只写一行日志。绝不显示"追问失败"这种与用户无关的报错条。
 *   · 追问本身失败 ⇒ 在输入框下面说一句真话（含错误原因），按钮恢复可点。
 */
function mountAskArea(
  shell: CardShell,
  detail: CardDetailData,
  onOpen?: (path: string, title: string) => void
): void {
  // 没有 code 就没有"卡"这个概念可追问 —— 直接不出现（不是隐藏一个假输入框）。
  const code = String(detail.frontmatter['code'] ?? '').trim();
  if (!code) return;

  const wrap = document.createElement('div');
  wrap.className = 'detail-panel__ask';

  // ── ① 入口行 ──────────────────────────────────────────────────────
  const row = document.createElement('div');
  row.className = 'detail-panel__ask-row';
  const input = document.createElement('input');
  input.type = 'text';
  input.className = 'detail-panel__ask-input';
  input.placeholder = t('carddetail.mountAskArea.01');
  input.setAttribute('aria-label', t('carddetail.mountAskArea.02'));
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'detail-panel__ask-btn';
  btn.textContent = t('carddetail.mountAskArea.03');
  row.appendChild(input);
  row.appendChild(btn);
  wrap.appendChild(row);

  // 错误说明（只在真出错时出现；平时是 hidden，不占位）
  const errEl = document.createElement('div');
  errEl.className = 'detail-panel__ask-err';
  errEl.hidden = true;
  wrap.appendChild(errEl);

  // ── ② 已问过的卡标题列表 ──────────────────────────────────────────
  const listBox = document.createElement('div');
  listBox.className = 'detail-panel__ask-list';
  listBox.hidden = true;
  const listHd = document.createElement('div');
  listHd.className = 'detail-panel__ask-hd';
  const listUl = document.createElement('ul');
  listUl.className = 'detail-panel__ask-items';
  listBox.appendChild(listHd);
  listBox.appendChild(listUl);
  wrap.appendChild(listBox);

  shell.body.appendChild(wrap);

  /** 重新拉一次追问清单并重画列表。 */
  const reloadList = async (): Promise<void> => {
    try {
      const rows = await studyCardChildren(code);
      listUl.textContent = '';
      if (rows.length === 0) {
        listBox.hidden = true;
        return;
      }
      listHd.textContent = t('carddetail.reloadList.01', { length: rows.length });
      for (const r of rows) {
        const li = document.createElement('li');
        li.className = 'detail-panel__ask-item';
        const a = document.createElement('button');
        a.type = 'button';
        a.className = 'detail-panel__ask-open';
        // 标题为空也要给个能认出来的字，否则列表里是一条空白且点不动的东西
        a.textContent = r.title.trim() || t('carddetail.reloadList.02');
        a.dataset.code = r.code;
        attachHoverTip(a, { text: t('carddetail.reloadList.03'), always: true });
        a.addEventListener('click', (ev) => {
          ev.preventDefault();
          ev.stopPropagation();
          // 打开追问卡 = 换掉当前这张（全项目所有开卡都是这个行为）
          if (onOpen) {
            onOpen(r.code, r.title);
            return;
          }
          // ⚠ 宿主必须是**浮层挂载的那个元素**，不能是 `shell.body`：
          //   往 body 里再开一张，新浮层会嵌在旧卡内部，页面上出现两张卡叠在一起，
          //   而 `openFloatCard` 的"先关掉宿主里已有的浮层"也找不到它们（不是直接的兄弟）。
          //   浮层根是 `.kmp-float`，它的父节点就是当初传进来的 host。
          const layer = shell.card.closest<HTMLElement>('.kmp-float');
          const host = layer?.parentElement ?? shell.body;
          void openCardDetailByCode(host, r.code, r.title);
        });
        li.appendChild(a);
        listUl.appendChild(li);
      }
      listBox.hidden = false;
    } catch (e) {
      // 清单是附加信息：查不到就整块不显示，不打扰用户
      log(`[card-detail] 追问清单读取失败 code=${code}: ${String(e)}`);
      listBox.hidden = true;
    }
  };

  const submit = async (): Promise<void> => {
    const q = input.value.trim();
    if (!q) {
      input.focus();
      return;
    }
    errEl.hidden = true;
    btn.disabled = true;
    btn.textContent = t('carddetail.submit.01');
    input.disabled = true;
    try {
      // 走**与读书页同一份**追问实现（`ask.ts`），不在这里另写一遍
      const reply = await askCard(code, q);
      input.value = '';
      log(`[card-detail] 追问成功 code=${code} 新卡=${reply.code}`);
      // 问完就把新卡画进列表（同时重新拉一次，保证顺序与库里一致）
      await reloadList();
      // 用户在卡片区问的这条，本身也是一张卡 —— 直接打开它，
      // 否则用户会以为"点了没反应"（新卡出现在列表里但屏幕上什么都没变）。
      if (onOpen && reply.code) onOpen(reply.code, reply.title);
    } catch (e) {
      log(`[card-detail] 追问失败 code=${code}: ${String(e)}`);
      errEl.textContent = t('carddetail.submit.02', { e: errText(e) });
      errEl.hidden = false;
    } finally {
      btn.disabled = false;
      btn.textContent = t('carddetail.submit.03');
      input.disabled = false;
    }
  };

  btn.addEventListener('click', () => void submit());
  input.addEventListener('keydown', (ev) => {
    // 输入框里按回车 = 提交（用户预期）。其余键不拦，交给输入框。
    if (ev.key === 'Enter' && !ev.isComposing) {
      ev.preventDefault();
      void submit();
    }
  });

  void reloadList();
}


/**
 * 把一张卡的详情渲染成**页面正中的悬浮卡**（master 2026-10-22 拍板「全换」）。
 *
 * 返回的是卡盒元素（`.kmp-float__card.detail-panel`），调用方通常不关心；
 * `Graph` 会再往它的卡头里插「编辑这张卡 / 元数据与关系」两个按钮。
 *
 * ⚠ `host.querySelector('.detail-panel')?.remove()` 那句**已删**：外壳的生命周期
 *   现在归 `openFloatCard` 管（它自己会先关掉宿主里已有的浮层）。手动 remove
 *   会留下一个已经脱离文档、但 Esc 监听仍挂在 `document` 上的僵尸闭包。
 */
export function renderCardDetail(
  host: HTMLElement,
  detail: CardDetailData,
  opts?: {
    onSaved?: (path: string) => void;
    /** 点「追问过的卡片标题」时由调用方接管开卡（读书页需要它来同步 `Reader.float`） */
    onOpen?: (code: string, title: string) => void;
    /**
     * 这张浮层被关掉（× / Esc / 点空白 / 被新的浮层顶替）之后要做的事。
     *
     * ★ 2026-11-19（master 报「关掉卡后点同一条痕迹打不开，要先点别的痕迹」）：
     *   读书页留着一个 `Reader.float` 记"现在开着哪张卡"，开卡时先用它走快路径。
     *   而关闭动作发生在**浮层内部**（`floating-card.ts` 的 `doClose`），外面收不到
     *   任何通知 ⇒ 记牌一直指着那张已经被移出文档的旧浮层。下次点同一条痕迹时，
     *   快路径在**脱离文档的旧子树**里仍然查得到 `[data-unit-id]`，于是"以为卡还开着"
     *   ⇒ 直接 return，屏幕上什么都不发生。
     *
     *   所以浮层关闭必须喊一声。`openFloatCard` 的 `onClose` 早就有（见
     *   `floating-card.ts` 的 `OpenFloatOptions`），只是这里一直没往下传。
     */
    onClose?: () => void;
  }
): HTMLElement {
  const titleText = detail.frontmatter['title']?.toString() ?? detail.name;

  // 关键词与标题都要先拆出来（关键词要排在卡头，正文里不再重复）
  const { keywords } = splitCardBody(detail.body, titleText);
  const kwAll = mergeKeywords(keywords, keywordsFromFrontmatter(detail.frontmatter));

  // ★ 2026-11-14：编辑态的开关。
  //   浮层的 Esc 监听挂在 document 上（capture 阶段）⇒ 想让"编辑态下 Esc = 取消编辑"
  //   而不是"关掉卡片"，只能由外壳在关闭前问一句。
  const editingCtl: CardEditingCtl = { editing: false, cancel: () => {} };

  const handle = openFloatCard(host, {
    title: titleText,
    // 关键词放在**卡头标题下面**那一排（原来是标题与正文之间的独立一行）。
    tags: kwAll,
    dialogLabel: t('carddetail.handle.01'),
    canClose: () => {
      if (editingCtl.editing) {
        editingCtl.cancel();
        return false;
      }
      return true;
    },
    // 关闭后通知调用方（读书页要据此擦掉 `Reader.float` 那个记牌，见 `opts.onClose` 的注释）。
    onClose: opts?.onClose,
  });
  // `data-name` 保留：自检与日志按它认"现在这张卡是哪张"。
  handle.card.dataset.name = detail.name;
  // 卡身定位标签：`CardList`/`Graph`/自检都按 `.detail-panel` 找当前打开的卡，
  // 卡盒上挂了 `.detail-panel` 类，所以那些查找一行都不用改。
  handle.body.dataset.role = 'card-detail-body';

  mountCardContent(
    {
      card: handle.card,
      tagsBox: handle.head.querySelector<HTMLElement>('[data-role="float-tags"]'),
      body: handle.body,
      foot: handle.foot,
      head: handle.head,
    },
    detail,
    undefined,
    {
      onSaved: opts?.onSaved,
      editingCtl,
      rerender: () => {
        void (async () => {
          try {
            const fresh = await invoke<CardDetailData>('get_card', { cardPath: detail.path });
            // 重开一张卡（`openFloatCard` 会先关掉旧的）
            renderCardDetail(host, fresh, opts);
          } catch (e) {
            log(`[card-detail] 重画失败: ${String(e)}`);
          }
        })();
      },
    }
  );

  // ★ 2026-10-21（master 拍板）：**「技术信息」整块下线**。
  //   改动前这里把 frontmatter 里除用户字段外的 20+ 个键平铺进一个折叠区
  //   （bbox / code / ts / l1_hash …）。它们的价值是"排查时能查"，而排查看的是**卡片文件本身**，
  //   不是界面 ⇒ 界面上不再给入口。字段仍在文件里，一个都没删。
  //
  //   保留 `JUNK_FIELDS` 导出：自检与文档仍在引用它（标注哪些键"对用户没有意义"）。

  // 关闭按钮的焦点在 `openFloatCard` 里已经给了（它会 `closeBtn.focus()`）。
  return handle.card;
}

/**
 * 把卡片正文里的图片**换成能显示的 data URL**，并挂上「点开预览 / 复制」。
 *
 * 为什么必须换：卡片是 markdown 文件，`![圈选截图](_assets/xxx.png)` 是**相对路径**，
 * WebView 会按应用资源根解析 ⇒ 一直是裂图；CSP 只放行 `'self' data:`，
 * 不放宽安全边界的前提下只有 data URL 一条路（见后端 `card_asset_data_url`）。
 *
 * ⚠ 失败一律静默（图裂着比弹错误提示好）：只在开发态日志里留一行。
 */
async function mountCardImages(root: HTMLElement, cardPath: string): Promise<void> {
  const imgs = Array.from(root.querySelectorAll<HTMLImageElement>("img"));
  for (const img of imgs) {
    // 只处理"卡片自带"的相对路径；外链（http/data）原样保留。
    const raw = img.getAttribute("src") ?? "";
    if (!raw || /^(data:|https?:|blob:|asset:|tauri:)/i.test(raw)) {
      bindImagePreview(img);
      continue;
    }
    try {
      const url = await invoke<string>("card_asset_data_url", { cardPath, rel: raw });
      img.src = url;
      // 卡片正文没有专供 img 的样式规则（styles.css 里没有 `.detail-panel__body-text img`），
      // 不限制就会把面板撑破 ⇒ 就地给一条，免得为一个显示细节去改 19 万字节的样式表。
      img.style.maxWidth = "100%";
      img.style.height = "auto";
      img.style.borderRadius = "8px";
      bindImagePreview(img);
    } catch (e) {
      log(`[card-detail] 卡片图片读取失败 rel=${raw}: ${String(e)}`);
      img.style.display = "none"; // 裂图图标比空白更难看，也不说明任何事
    }
  }
}

export async function openCardDetail(host: HTMLElement, cardPath: string, fallbackTitle = ''): Promise<void> {
  try {
    const detail = await invoke<CardDetailData>('get_card', { cardPath });
    renderCardDetail(host, detail);
    log(`[card-detail] opened=${detail.name}`);
  } catch (e) {
    log(`[card-detail] 失败 ${fallbackTitle}: ${String(e)}`);
    // ★ 2026-10-22：失败时**用浮层报错**，而不是往 host 里 append 一个裸 div。
    //   改动前那句 `host.appendChild(err)` 在浮层模型下会把错误文字**焊在页面上**
    //   （没有任何关闭入口，也不会被下一次开卡清掉）。
    const handle = openFloatCard(host, { title: fallbackTitle || t('carddetail.handle.02'), dialogLabel: t('carddetail.handle.03') });
    const err = document.createElement('div');
    err.className = 'cardlist-error';
    err.textContent = t('carddetail.openCardDetail.01', { fallbackTitle: fallbackTitle, e: errText(e) });
    handle.body.appendChild(err);
  }
}

/**
 * 按知识 `code` 打开详情（调用方只持有 `knowledge.id`/`code` 时用）。
 *
 * 桥接键是 **frontmatter `code`**（项目约定）：先经 `list_cards` 把 code 解析成路径，
 * 再复用 `openCardDetail`（**同一份详情实现，不产生第二套**）。
 *
 * ⚠ 刻意**不**按 `title` 反查：标题唯一性无硬保证，撞名会**静默打开错卡**。
 */
export async function openCardDetailByCode(
  host: HTMLElement,
  code: string,
  fallbackTitle = ''
): Promise<{ path: string; title: string } | null> {
  if (!code) {
    log('[card-detail] 缺少 code，无法定位卡片（不猜）');
    return null;
  }
  try {
    // 批9：这里做的是 `code → path` 的桥接解析，**必须**含点读卡 ——
    // 否则学习区点开的卡片在卡片列表里"打不开"（列表默认口径不含它）。
 // 学科卡（origin=subject）默认不在列表里，但图谱点学科节点
    // 必须能按 code 找到它 ⇒ 这里显式放行。缺这一行，学科卡点了打不开。
    const rows = await invoke<{ code?: string; path: string; title: string }[]>('list_cards', {
      includeStudy: true,
      includeSubject: true,
    });
    const hit = rows.find((r) => (r.code ?? '') === code);
    if (!hit) {
      log(`[card-detail] code=${code} 未在卡片列表中找到（不静默打开别的卡）`);
      return null;
    }
    await openCardDetail(host, hit.path, hit.title || fallbackTitle);
    // 2026-10-21：把解析结果回给调用方 —— 图谱页要在同一个面板上挂「编辑这张卡」，
    // 需要 path。不返回就得让调用方自己再查一遍 list_cards（两处实现必然漂移）。
    return { path: hit.path, title: hit.title };
  } catch (e) {
    log(`[card-detail] code 解析失败 code=${code}: ${String(e)}`);
    return null;
  }
}

/**
 * 关掉宿主里当前那张卡。
 *
 * ★ 2026-10-22：改成走 `closeFloatCard`。必须这样，不能只 `panel.remove()` ——
 *   浮层的 Esc 监听挂在 `document` 上，DOM 移除不会把它摘掉（`floating-card.ts`
 *   文件头有这条前因）。
 */
export function closeCardDetail(host: HTMLElement): void {
  const panel = host.querySelector('.detail-panel');
  const name = panel?.getAttribute('data-name') ?? '';
  closeFloatCard(host);
  log(`[card-detail] closed=${name}`);
}
