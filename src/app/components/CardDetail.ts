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
import "./card-reading.css";
import { chooseCard } from "../card-matches";
import { confirmCardLeave, hasCardDraft, saveCardFile, watchCardDraft } from "../card-draft";
import { cardToast, openCardDelete } from "../card-menu";
import { hasSource, returnToSource, locateInGraph, practiceRecall } from "../learning";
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
 *   ② 若出现同名卡片，展示来源和摘要供用户选择。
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

  // 按归一标题建索引：key -> 命中行（保持原顺序供用户选择）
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
      chooseCard(word, target, (path, title) => {
        if (onOpen) return onOpen(path, title);
        const host = chip.closest('.kmp-float')?.parentElement;
        if (host) void openCardDetail(host, path, title);
      });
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

interface CardEditingCtl {
  editing: boolean;
  saving: boolean;
  cancel?: () => void;
  unwatch?: () => void;
}

interface CardMountHooks {
  onSaved?: (path: string) => void;
  onAskOpen?: (code: string, title: string) => void;
  editingCtl: CardEditingCtl;
}

function mountCardContent(
  shell: CardShell,
  detail: CardDetailData,
  onOpen?: (path: string, title: string) => void,
  hooks?: CardMountHooks
): void {
  // 正文只拆**一次**：结论 / 关键词 / 剩余正文 / 原文四样共用同一份切分结果。
  let titleText = detail.frontmatter['title']?.toString() ?? detail.name;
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
  let savedProse = prose;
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
  const code = String(fm['code'] ?? '').trim();
  const actions = document.createElement('div');
  actions.className = 'card-reading-actions';
  const action = (label: string, run: () => void) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = label;
    button.addEventListener('click', run);
    actions.append(button);
    return button;
  };
  const answer = () => [!isPendingLead(lead) && lead, savedProse, ...points].filter(Boolean).join('\n\n');
  const practice = action(t('cardsUI.quiz'), () => practiceRecall(titleText, answer()));
  practice.hidden = !answer();
  if (code && document.getElementById('app-content')) {
    const source = action(t('cardsUI.source'), () => { void returnToSource(code); });
    source.hidden = true;
    void hasSource(code).then(ok => { source.hidden = !ok; }).catch(() => {});
    const graph = shell.card.closest('[data-module="graph"]');
    if (graph || location.hash !== '#/graph?focus=' + encodeURIComponent(code)) {
      action(t('cardsUI.graph'), () => {
        if (graph) graph.dispatchEvent(new CustomEvent('kmp-graph-locate', { detail: code }));
        else locateInGraph(code);
      });
    }
  }
  body.append(actions);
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
    const error = document.createElement('div');
    error.className = 'detail-panel__err';
    error.setAttribute('role', 'alert');
    error.hidden = true;
    titleInput.after(error);

    const remove = document.createElement('button');
    remove.type = 'button';
    remove.className = 'detail-panel__edit-btn card-reading-delete';
    remove.textContent = t('cardmenu.openMenuAt.02');
    remove.addEventListener('click', () => {
      void openCardDelete({ path: detail.path, title: titleText, name: detail.name }, () => {
        const host = shell.card.closest('.kmp-float')?.parentElement;
        if (host) closeCardDetail(host);
      });
    });
    footLeft.append(remove);

    let unregister = () => {};
    const setEditing = (on: boolean): void => {
      if (hooks) hooks.editingCtl.editing = on;
      if (titleEl) titleEl.hidden = on;
      titleInput.hidden = !on;
      text.hidden = on;
      proseInput.hidden = !on;
      actions.hidden = editBtn.hidden = remove.hidden = on;
      cancelBtn.hidden = saveBtn.hidden = !on;
      error.hidden = true;
      titleInput.removeAttribute('aria-invalid');
      shell.card.classList.toggle('is-editing', on);
      if (on) {
        titleInput.focus();
        titleInput.select();
      } else {
        unregister();
        editBtn.focus({ preventScroll: true });
      }
    };

    const dirty = (): boolean => titleInput.value !== titleText || proseInput.value !== savedProse;
    const discard = () => {
      titleInput.value = titleText;
      proseInput.value = savedProse;
      setEditing(false);
    };
    const save = async (): Promise<boolean> => {
      if (saveBtn.disabled) return false;
      const next = titleInput.value.trim();
      error.hidden = true;
      titleInput.removeAttribute('aria-invalid');
      if (!next) {
        error.hidden = false;
        error.textContent = t('cardmenu.openCardEditor.10');
        titleInput.setAttribute('aria-invalid', 'true');
        titleInput.focus();
        return false;
      }
      if (!dirty()) {
        discard();
        return true;
      }
      if (hooks) hooks.editingCtl.saving = true;
      saveBtn.disabled = cancelBtn.disabled = titleInput.readOnly = proseInput.readOnly = true;
      saveBtn.textContent = t('carddetail.mountCardContent.14');
      try {
        const newBody = rebuildCardBody(detail.body, titleText, next, proseInput.value);
        if (!(await saveCardFile(detail, next, newBody))) return false;
        detail.body = newBody.trim();
        detail.frontmatter.title = next;
        titleText = titleInput.value = next;
        savedProse = proseInput.value = splitCardBody(detail.body, next).prose;
        if (titleEl) titleEl.textContent = next;
        text.innerHTML = renderMarkdown(savedProse);
        practice.hidden = !answer();
        setEditing(false);
        hooks?.onSaved?.(detail.path);
        cardToast(t('cardmenu.openCardEditor.11'));
        return true;
      } catch (e) {
        error.hidden = false;
        error.textContent = t('carddetail.mountCardContent.16', { e: errText(e) });
        return false;
      } finally {
        if (hooks) hooks.editingCtl.saving = false;
        saveBtn.disabled = cancelBtn.disabled = titleInput.readOnly = proseInput.readOnly = false;
        saveBtn.textContent = t('carddetail.mountCardContent.11');
      }
    };
    const cancel = () => {
      if (saveBtn.disabled) return;
      if (dirty()) void confirmCardLeave();
      else discard();
    };
    if (hooks) hooks.editingCtl.cancel = cancel;
    editBtn.addEventListener('click', async () => {
      if (hasCardDraft() && !(await confirmCardLeave())) return;
      unregister = watchCardDraft({
        owner: shell.card, title: titleText, dirty: () => saveBtn.disabled || dirty(),
        saving: () => saveBtn.disabled, save, discard,
      });
      if (hooks) hooks.editingCtl.unwatch = unregister;
      setEditing(true);
    });
    cancelBtn.addEventListener('click', cancel);
    saveBtn.addEventListener('click', () => void save());
    shell.card.addEventListener('keydown', event => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's' && !event.isComposing && !saveBtn.hidden) {
        event.preventDefault();
        void save();
      }
    });
  }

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
  mountAskArea(shell, detail, hooks?.onAskOpen);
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
  const note = document.createElement('div');
  note.className = 'card-reading-hint';
  note.textContent = t('cardsUI.askHint');
  wrap.append(note, row);

  // 错误说明（只在真出错时出现；平时是 hidden，不占位）
  const errEl = document.createElement('div');
  errEl.className = 'detail-panel__ask-err';
  errEl.setAttribute('role', 'alert');
  errEl.hidden = true;
  wrap.appendChild(errEl);

  // ── ② 已问过的卡标题列表 ──────────────────────────────────────────
  const listBox = document.createElement('div');
  listBox.className = 'detail-panel__ask-list';
  listBox.hidden = true;
  const listHd = document.createElement('div');
  listHd.className = 'detail-panel__ask-hd';
  listHd.setAttribute('role', 'status');
  const listUl = document.createElement('ul');
  listUl.className = 'detail-panel__ask-items';
  listBox.appendChild(listHd);
  listBox.appendChild(listUl);
  wrap.appendChild(listBox);

  shell.body.appendChild(wrap);

  type Followup = { code: string; title: string };
  let children: Followup[] = [];
  let request = 0;
  const reloadList = async (added?: Followup): Promise<void> => {
    const token = ++request;
    try {
      const rows = await studyCardChildren(code);
      if (token !== request) return;
      children = rows;
    } catch (e) {
      if (token !== request) return;
      log(`[card-detail] 追问清单读取失败 code=${code}: ${String(e)}`);
    }
    if (added?.code && !children.some(row => row.code === added.code)) children = [added, ...children];
    listUl.replaceChildren();
    listBox.hidden = !children.length;
    listHd.textContent = t('carddetail.reloadList.01', { length: children.length });
    for (const row of children) {
      const item = document.createElement('li');
      item.className = 'detail-panel__ask-item';
      const open = document.createElement('button');
      open.type = 'button';
      open.className = 'detail-panel__ask-open';
      open.textContent = row.title.trim() || t('carddetail.reloadList.02');
      open.dataset.code = row.code;
      attachHoverTip(open, { text: t('carddetail.reloadList.03'), always: true });
      open.addEventListener('click', event => {
        event.stopPropagation();
        if (onOpen) onOpen(row.code, row.title);
        else {
          const host = shell.card.closest('.kmp-float')?.parentElement;
          if (host) void openCardDetailByCode(host, row.code, row.title);
        }
      });
      item.append(open);
      listUl.append(item);
    }
  };

  const submit = async (): Promise<void> => {
    if (btn.disabled) return;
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
      // Keep the parent open. If the index is still catching up, expose the saved reply immediately.
      await reloadList({ code: reply.code, title: reply.title || q });
      if (shell.card.isConnected) cardToast(t('cardmenu.openCardEditor.11'));
      window.dispatchEvent(new CustomEvent('kmp-card-changed', { detail: { code: reply.code } }));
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
    if (ev.key === 'Enter' && !ev.isComposing && ev.keyCode !== 229 && !ev.repeat) {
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
interface CardNavigation {
  onSaved?: (path: string) => void;
  onOpen?: (code: string, title: string) => void;
  onClose?: () => void;
  trail?: { path: string; title: string; scroll: number }[];
  scroll?: number;
}

const loading = new WeakMap<HTMLElement, object>();

// 全局搜索、图谱点选和卡内跳转共用同一浮层和加载记录。
function detailHost(host: HTMLElement): HTMLElement {
  return host.querySelector<HTMLElement>('.vault-section--cards, .page-vault[data-module="graph"]') ?? host;
}

export function renderCardDetail(
  host: HTMLElement,
  detail: CardDetailData,
  opts: CardNavigation = {},
): HTMLElement {
  const previous = host.querySelector<HTMLElement>('.detail-panel');
  if (previous && hasCardDraft()) {
    void confirmCardLeave().then(leave => {
      if (leave && previous.isConnected) renderCardDetail(host, detail, opts);
    });
    return previous;
  }
  loading.delete(host);
  const titleText = detail.frontmatter['title']?.toString() ?? detail.name;

  // 关键词与标题都要先拆出来（关键词要排在卡头，正文里不再重复）
  const { keywords } = splitCardBody(detail.body, titleText);
  const kwAll = mergeKeywords(keywords, keywordsFromFrontmatter(detail.frontmatter));

  // ★ 2026-11-14：编辑态的开关。
  //   浮层的 Esc 监听挂在 document 上（capture 阶段）⇒ 想让"编辑态下 Esc = 取消编辑"
  //   而不是"关掉卡片"，只能由外壳在关闭前问一句。
  const editingCtl: CardEditingCtl = { editing: false, saving: false };

  const handle = openFloatCard(host, {
    title: titleText,
    // 关键词放在**卡头标题下面**那一排（原来是标题与正文之间的独立一行）。
    tags: kwAll,
    dialogLabel: t('carddetail.handle.01'),
    canClose: (reason) => {
      if (editingCtl.saving) return false;
      if (editingCtl.editing && reason === 'escape') {
        editingCtl.cancel?.();
        return false;
      }
      if (editingCtl.editing && hasCardDraft()) {
        void confirmCardLeave().then(leave => {
          if (leave && handle.layer.isConnected) handle.close();
        });
        return false;
      }
      return true;
    },
    // 关闭后通知调用方（读书页要据此擦掉 `Reader.float` 那个记牌，见 `opts.onClose` 的注释）。
    onClose: () => {
      loading.delete(host);
      editingCtl.unwatch?.();
      host.dispatchEvent(new CustomEvent('kmp-card-detail', { detail: null }));
      opts.onClose?.();
    },
  });
  // `data-name` 保留：自检与日志按它认"现在这张卡是哪张"。
  handle.card.dataset.name = detail.name;
  handle.card.dataset.path = detail.path;
  host.dispatchEvent(new CustomEvent('kmp-card-detail', {
    detail: String(detail.frontmatter.code ?? '').trim(),
  }));
  handle.card.classList.add('card-reading');
  const trail = opts.trail ?? [];
  const parent = trail[trail.length - 1];
  if (parent) {
    const back = document.createElement('button');
    back.type = 'button';
    back.className = 'card-reading-back';
    back.textContent = t('cardsUI.back', { title: parent.title });
    back.addEventListener('click', () => {
      void openCardDetail(host, parent.path, parent.title, {
        ...opts, trail: trail.slice(0, -1), scroll: parent.scroll,
      });
    });
    handle.head.querySelector('.kmp-float__hi')?.prepend(back);
  }
  const next = (): CardNavigation => ({
    ...opts,
    trail: [...trail, {
      path: detail.path,
      title: String(detail.frontmatter.title ?? detail.name),
      scroll: handle.body.scrollTop,
    }],
    scroll: 0,
  });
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
    (path, title) => void openCardDetail(host, path, title, next()),
    {
      onSaved: opts.onSaved,
      editingCtl,
      onAskOpen: opts.onOpen ?? ((code, title) => void openCardDetailByCode(host, code, title, next())),
    },
  );
  handle.body.scrollTop = opts.scroll ?? 0;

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

export async function openCardDetail(
  host: HTMLElement, cardPath: string, fallbackTitle = '', options?: CardNavigation,
): Promise<void> {
  host = detailHost(host);
  const request = {};
  loading.set(host, request);
  await loadDetail(host, cardPath, fallbackTitle, request, options);
}

async function loadDetail(
  host: HTMLElement, cardPath: string, fallbackTitle: string, request: object, options?: CardNavigation,
): Promise<boolean> {
  const connected = host.isConnected;
  const current = () => loading.get(host) === request && (!connected || host.isConnected);
  try {
    if (hasCardDraft() && !(await confirmCardLeave())) return false;
    if (!current()) return false;
    const detail = await invoke<CardDetailData>('get_card', { cardPath });
    if (!current() || hasCardDraft()) return false;
    renderCardDetail(host, detail, options);
    return true;
  } catch (e) {
    if (!current()) return false;
    const message = t('carddetail.openCardDetail.01', { fallbackTitle, e: errText(e) });
    if (host.querySelector('.detail-panel') || hasCardDraft()) {
      cardToast(message, 'err');
      return false;
    }
    loading.delete(host);
    host.dispatchEvent(new CustomEvent('kmp-card-detail', { detail: null }));
    const handle = openFloatCard(host, {
      title: fallbackTitle || t('carddetail.handle.02'), dialogLabel: t('carddetail.handle.03'),
    });
    const err = document.createElement('div');
    err.className = 'cardlist-error';
    err.textContent = message;
    handle.body.appendChild(err);
    return false;
  }
}

/** 一次打开可以包含等待桥卡落盘的多次查询。后续搜索、换卡和关闭都会使整次操作失效。 */
export function beginCardLookup(container: HTMLElement) {
  const host = detailHost(container);
  const request = {};
  loading.set(host, request);
  const connected = host.isConnected;
  const current = () => loading.get(host) === request && (!connected || host.isConnected);
  async function open(code: string, fallbackTitle = '', options?: CardNavigation) {
    if (!code || !current()) return null;
    try {
      const rows = await invoke<{ code?: string; path: string; title: string }[]>('list_cards', {
        includeStudy: true,
        includeSubject: true,
      });
      if (!current()) return null;
      const hit = rows.find(row => row.code === code);
      if (!hit) return null;
      const opened = await loadDetail(host, hit.path, hit.title || fallbackTitle, request, options);
      return opened ? { path: hit.path, title: hit.title } : null;
    } catch (e) {
      if (current()) {
        loading.delete(host);
        if (!host.querySelector('.detail-panel')) {
          host.dispatchEvent(new CustomEvent('kmp-card-detail', { detail: null }));
        }
        cardToast(t('carddetail.openCardDetail.01', { fallbackTitle, e: errText(e) }), 'err');
      }
      log(`[card-detail] code 解析失败 code=${code}: ${String(e)}`);
      return null;
    }
  }
  return { open, current };
}

export async function openCardDetailByCode(
  host: HTMLElement, code: string, fallbackTitle = '', options?: CardNavigation,
): Promise<{ path: string; title: string } | null> {
  if (!code) return null;
  return beginCardLookup(host).open(code, fallbackTitle, options);
}

export function closeCardDetail(host: HTMLElement): void {
  loading.delete(host);
  loading.delete(detailHost(host));
  const panel = host.querySelector('.detail-panel');
  if (panel && hasCardDraft()) {
    void confirmCardLeave().then(leave => {
      if (leave && panel.isConnected) closeFloatCard(host);
    });
    return;
  }
  closeFloatCard(host);
}
