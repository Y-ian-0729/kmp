//! （注：本文件是 TypeScript，上面这行不是 Rust 文档注释，只是块注释开头）
//
// KMP 学习区 · **段落锚点的唯一实现**（批 2-C，2026-11-13）
//
// ── 为什么要单独一个文件 ────────────────────────────────────────────────────
// 有**两处**要用它：
//   ① 位置记忆（`Reader.captureAnchor` / `restoreReadPosition`）——
//      "上次读到这一段，帮我滚回去"；
//   ② 书签（`Reader.addBookmark` / `jumpTo`）——"我在这一段夹了书签，带我回去"。
// 这两件事在坐标上是**同一件事**（见 `shelf.rs` 与 `bookmark.rs` 里那段
// "为什么不写两套口径"的注释）。原来它埋在 `Reader.ts` 里当私有函数，
// 书签要用的那一刻就必须把它搬出来 —— 复制一份是这轮明令禁止的做法：
// 复制出来的两份"找锚点"算法，一份改了另一份没改，症状是
// **书签能跳回、位置记忆跳不回**（或反过来），而且两边代码都"看起来对"。
//
// ── 算法为什么是"事后按原文找"而不是 XPath / 段落 id ────────────────────────
// 渲染器有 13 种（pdf / docx / md / html / epub / sheet / slides / code / …），
// 在渲染阶段埋 id 要改 13 个渲染器，且会污染渲染输出（那些输出还要过 XSS 清洗）。
// 改成"拿一小段原文去正文里捞"：渲染器一行都不用改，且天然跨格式。
//
// ── ★ 只取首个命中是错的（2026-11-13 真机探针抓出）──────────────────────────
// 同一段话在文档里出现多次很常见：页眉页脚、模板句、目录里的同名条目。
// 实测 60 段同款文字里"只取第一个命中"会把用户送回**全文顶部**（错得离谱）；
// 先收集全部命中、再由调用方按"离目标比例最近"挑一个，才回得去原来那段。
//
// ── ★ 先用整段原文找，找不到才退短前缀 ───────────────────────────────────
// 长锚点里往往带着能区分身份的字（段落编号、人名、公式后面那一小截）。
// 实测：带「（段落编号 28）」的锚点用整段找只命中 1 段；只取前 24 字则 60 段全中。
// 但整段找不到的情况也真实存在（原始 HTML 用标签把文字切开了、`**导数**`
// 这类内联标记、空白规范化不一致）⇒ 退到前 24 字模糊匹配，靠比例兜底。

/** 段落锚点取多少个字。与后端 `shelf::MAX_ANCHOR_CHARS`（160）对齐。 */
export const ANCHOR_CHARS = 60;

/** 模糊匹配时用前多少个字。太短会命中一大片，太长则失去"容错"的意义。 */
const FUZZY_PREFIX = 24;

/** 用一段文字去正文里捞命中的元素（同一元素只记一次）。 */
export function collectHits(host: HTMLElement, key: string): HTMLElement[] {
  const walker = document.createTreeWalker(host, NodeFilter.SHOW_TEXT);
  const hits: HTMLElement[] = [];
  let node = walker.nextNode();
  while (node) {
    const text = (node.textContent ?? '').replace(/\s+/g, ' ');
    if (text.includes(key)) {
      const el = node.parentElement;
      if (el && !hits.includes(el)) hits.push(el);
    }
    node = walker.nextNode();
  }
  return hits;
}

/**
 * 在正文里找一段原文（锚点定位）。返回**全部**命中，由调用方挑一个。
 *
 * 返回空数组 = 没找到（调用方该退回"按比例"定位，不是报错）。
 */
export function findAnchorInDom(host: HTMLElement, anchor: string): HTMLElement[] {
  const needle = anchor.replace(/\s+/g, ' ').trim();
  if (needle.length < 4) return [];
  const exact = collectHits(host, needle);
  if (exact.length > 0) return exact;
  return collectHits(host, needle.slice(0, FUZZY_PREFIX));
}

/**
 * 从多个命中里挑"离目标比例最近"的那一个。
 *
 * `landingOf(el)` 返回"选它之后滚动条会停在哪"，`want` 是"按整篇比例算出的目标落点"。
 * ⚠ 这两个值必须是**同一把尺子**（都换算成滚动条位置）。2026-11-13 踩过：
 *   拿"元素离文档顶部多远"去比"滚动条该停在哪"，两者相差整整一个准星高度
 *   （容器顶边到 1/3 屏高，实测 207px）⇒ 选中了隔壁那段，恢复位置每次偏 1/3 屏。
 */
export function pickNearest(
  hits: HTMLElement[],
  landingOf: (el: HTMLElement) => number,
  want: number,
): HTMLElement | null {
  if (hits.length === 0) return null;
  if (hits.length === 1) return hits[0];
  let best = hits[0];
  let bestGap = Math.abs(landingOf(best) - want);
  for (const el of hits.slice(1)) {
    const gap = Math.abs(landingOf(el) - want);
    if (gap < bestGap) {
      best = el;
      bestGap = gap;
    }
  }
  return best;
}

/**
 * ★ 2026-11-15 批 12：命中元素**是不是整篇容器**。
 *
 * ── 踩的坑（这是"重开文档回到文首"的真因）────────────────────────────────
 * `collectHits` 是拿一段原文去正文里捞。但**连续滚动文档**（txt / md）的正文
 * 可能整个装在一个元素里：
 *
 *   · txt：`flow.ts` 用 `<pre class="study-doc__flow study-doc__txt">`
 *     把全文一次放进去 ⇒ 任何一个锚点都命中这**一个** pre；
 *   · md：段落通常各自成 `<p>`，但命中也可能落在最外层那个
 *     `.study-doc__flow.study-doc__md` 上（整篇一个容器）。
 *
 * 命中整篇容器时，`landingOf(el)` = "文档顶部对准星"= 一个负数或 0 ⇒
 * 恢复位置永远落在 `scrollTop = 0`，用户看到的就是"记忆失效、回到第一页"。
 * 而 `applyByAnchor` 里只要 `hits.length > 0` 就 `return true`，于是
 * **永远轮不到按比例兜底**——锚点从"精确定位"变成了"一票否决比例"。
 *
 * 判据取"高度接近整篇内容高"，而不是"是不是 `host` 的第一个孩子"：
 * 渲染器换一层包装（md 外面套一个 `.study-doc__flow`）就会让"第一个孩子"
 * 这个判据失效，而"这个盒子占满整篇"是**语义**上的事实。
 *
 * @param el   命中元素
 * @param host 正文容器（`.reader__doc` 里的那个 doc host）
 * @returns 命中等于整篇正文 ⇒ `true`（调用方必须丢弃它，退到按比例）
 */
export function isWholeDocument(el: HTMLElement, host: HTMLElement): boolean {
  if (el === host) return true;
  // `scrollHeight` 是内容真实高度（含溢出），`clientHeight` 在 host 上等于它
  // 自己的框高；两者取大的那个当"整篇高度"。
  const docH = Math.max(host.scrollHeight, host.clientHeight);
  if (docH <= 0) return false;
  const elH = el.getBoundingClientRect().height;
  // 0.9：留一格给"容器有内边距 / 有最后一个块的下边距"这类正常误差。
  return elH >= docH * 0.9;
}

/**
 * ★ 把"命中"过滤成**可用**的锚点落点（2026-11-15 批 12 新增）。
 *
 * 三个调用方（位置记忆、书签、搜索命中）**必须**用同一个过滤器，
 * 否则又会出现"书签跳得对、位置记忆跳回文首"这种各走一边的分叉。
 *
 * 过滤掉两类：
 *   ① 命中等于整篇容器（见 [`isWholeDocument`]）—— 它只会把人送到顶部；
 *   ② 落点与 `want` 相差超过 `tolerance` 的 —— 锚点应该"在比例指出的大概
 *      位置附近精确定位"，而不是把比例否掉。差太远说明这段原文在别处
 *      （页眉、目录、重复模板句），采纳它就是南辕北辙。
 *
 * @param hits       `findAnchorInDom` 的原始命中
 * @param host       正文容器（用于判"整篇容器"）
 * @param landingOf  选它之后滚动条会停在哪（必须与 `want` 同一把尺子）
 * @param want       按比例算出的目标落点
 * @param tolerance  允许的最大偏差（px）。不传 = 只做①，不做②
 */
export function usableHits(
  hits: HTMLElement[],
  host: HTMLElement,
  landingOf: (el: HTMLElement) => number,
  want: number,
  tolerance?: number,
): HTMLElement[] {
  const kept = hits.filter((el) => !isWholeDocument(el, host));
  if (tolerance === undefined) return kept;
  const tol = Math.abs(tolerance);
  return kept.filter((el) => Math.abs(landingOf(el) - want) <= tol);
}
