/**
 * 真分页：把「一整篇连续排版的正文」切成**一页一页固定宽高的纸**（阶段 1A）。
 *
 * ── 为什么必须真分页，而不是"加个页边距假装是纸"──────────────────────────
 * 连续流排版有两个致命性质：① 正文宽度跟着窗口变 ⇒ 换个窗口宽就整篇重排，
 * 上一批的笔迹（按页内比例存）会压到别处；② 没有"页"的概念 ⇒ 跳转只能按
 * 整篇比例算，与分页格式（PDF / Word）的快照口径不一致。
 * 切成固定宽高的页之后，这两件事同时消失：**页宽恒定 = 排版恒定 = 笔迹恒定**。
 *
 * ── 为什么"搬"而不是"复制"──────────────────────────────────────────────
 * 项目有一条硬判据：正文容器的 `textContent` 字数必须**守恒**
 * （`src/selftest/study.ts` 的 `docTextLen` / `docTextLenAfterRemovingInk`）。
 * 所以切页时必须把节点**移动**到下一页，一个字都不许复制、也不许丢。
 *
 * ── 允许切断 vs 不许切断 ────────────────────────────────────────────────
 * master 裁决「段落可以跨页切断」（否则一段长文会顶着一大块空白）。
 * 但只对**行内内容**开切（p / h1-h6 / li / blockquote…）；
 * `<pre>`（代码，切断会破缩进语义）、表格、图片、公式**整块挪走**，
 * 宁可留白也不把一块不可分的东西劈成两半。
 */

/** 一页的固定几何（CSS px）。**写进页盒内联样式，不跟窗口变**。 */
export interface PagedGeometry {
  pageWidth: number;
  pageHeight: number;
  /** 页内左右留白 */
  padX: number;
  /** 页内上下留白 */
  padY: number;
}

/** 分页结果。 */
export interface PagedResult {
  pages: number;
  /** 页盒（已挂在 host 上，`data-page` 从 1 起）。 */
  pageEls: HTMLElement[];
}

/** 页盒的类名。与 `render/lazy.ts::PAGE_CLASS` 同一个（批注层靠它认页）。 */
export const PAGE_CLASS = "study-doc__page";
/** 页内正文容器。 */
export const BODY_CLASS = "study-pg__body";

/** 页边距：按页宽的百分比算，换个页宽也保持同样的"观感比例"。 */
export function defaultGeometry(pageWidth: number, pageHeight: number): PagedGeometry {
  const padX = Math.max(24, Math.round(pageWidth * 0.085));
  const padY = Math.max(24, Math.round(pageWidth * 0.09));
  return { pageWidth, pageHeight, padX, padY };
}

/**
 * 可以按行切断的块。判据见 `canSplit`：**只切断纯行内内容**。
 */
const SPLIT_TAGS = new Set([
  "P",
  "H1",
  "H2",
  "H3",
  "H4",
  "H5",
  "H6",
  "LI",
  "BLOCKQUOTE",
  "DT",
  "DD",
  "FIGCAPTION",
  "PRE",
]);

/** 出现在块里的这些东西 ⇒ 这个块不许切（切了会破结构或破语义）。 */
const NO_SPLIT_INSIDE = "table, img, svg, canvas, iframe, video, audio, hr, ul, ol, dl, div, blockquote, figure, math";

/** `pre` 是**按行**切的：切点要吸到换行符上，否则一行代码会被劈成两半。
 *
 * ⚠ 一篇没有任何换行的 `pre`（比如整篇 txt 只有一段）不许因此变成"不可切"——
 *   那样它会整块被推到下一页，下一页又装不下，最后落到"空页硬放"，
 *   结果是整篇挤在一页里被裁掉（文字还在，但看不见）。没有换行就按字符切，
 *   `white-space: pre-wrap` 本来就会自动折行，折行处切是安全的。 */
function snapToLine(text: string, offset: number): number {
  if (offset <= 0) return 0;
  const idx = text.lastIndexOf("\n", offset - 1);
  return idx < 0 ? offset : idx + 1;
}

/** 拼出这棵子树的纯文字（与 `textNodesOf` 的顺序完全一致）。 */
function flatText(nodes: Text[]): string {
  let s = "";
  for (const n of nodes) s += n.data;
  return s;
}

/** 这一块能不能按行切。 */
function canSplit(el: Element): boolean {
  if (!SPLIT_TAGS.has(el.tagName)) return false;
  if (el.querySelector(NO_SPLIT_INSIDE)) return false;
  return textNodesOf(el).some((t) => t.data.trim() !== "");
}

/** 这棵子树里的文字节点（文档顺序）。 */
function textNodesOf(root: Node): Text[] {
  const out: Text[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let n = walker.nextNode();
  while (n) {
    out.push(n as Text);
    n = walker.nextNode();
  }
  return out;
}

/**
 * 把 `range` 调到"从这一块的开头到第 `offset` 个字符"。
 * 返回 `false` = 这一块里没有那么多字符。
 */
function rangeAt(nodes: Text[], offset: number, range: Range): boolean {
  if (nodes.length === 0 || offset <= 0) return false;
  let seen = 0;
  for (const n of nodes) {
    const end = seen + n.data.length;
    if (offset <= end) {
      range.setStart(nodes[0], 0);
      range.setEnd(n, offset - seen);
      return true;
    }
    seen = end;
  }
  return false;
}

/**
 * 二分找出"最多保留多少字符，这一块的**底边**还不会超过 `limitBottom`"。
 *
 * 为什么用 `Range.getClientRects()` 而不是"按行高除一下"：
 * 一行里可能混着标题字号的 `<code>`、上下标、行内公式 —— 行高不是一个常量。
 * 让浏览器自己算每一行的真实矩形，是唯一不会在长文档上慢慢偏掉的做法。
 */
function findFittingOffset(el: HTMLElement, limitBottom: number): number {
  const nodes = textNodesOf(el);
  const total = nodes.reduce((s, n) => s + n.data.length, 0);
  if (total < 2) return 0;
  const range = document.createRange();
  let lo = 1;
  let hi = total - 1;
  let best = 0;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (!rangeAt(nodes, mid, range)) break;
    const rect = range.getBoundingClientRect();
    if (rect.bottom <= limitBottom) {
      best = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return best;
}

/**
 * 在第 `offset` 个字符处把 `el` 切成两半：**`el` 原地留下前半**，返回后半（游离）。
 *
 * ⚠ 文字节点的**总长度不变**：前半 `[0, offset)`、后半 `[offset, end)`。
 *   这就是"`docTextLen` 守恒"在切页这件事上的全部含义。
 */
function cutAt(el: HTMLElement, offset: number): HTMLElement {
  const tail = el.cloneNode(true) as HTMLElement;
  const headNodes = textNodesOf(el);
  const tailNodes = textNodesOf(tail);
  if (headNodes.length !== tailNodes.length) {
    // 结构对不上（理论上不该发生）⇒ 宁可整块挪走，也不冒险丢字。
    return el;
  }
  let seen = 0;
  for (let i = 0; i < headNodes.length; i += 1) {
    const h = headNodes[i];
    const t = tailNodes[i];
    const start = seen;
    const end = start + h.data.length;
    seen = end;
    if (end <= offset) {
      t.data = "";
    } else if (start >= offset) {
      h.data = "";
    } else {
      const local = offset - start;
      h.data = h.data.slice(0, local);
      t.data = t.data.slice(local);
    }
  }
  return tail;
}

/**
 * 二分找出"最多保留多少个字符，这段**纯文字**的底边还不会超过 `limitBottom`"。
 *
 * 为什么单独写一个（而不是复用 `findFittingOffset`）：
 * `txt` 这类文档的正文是**一个裸的文字节点**（`<pre>` 里没有元素子节点），
 * 而 `findFittingOffset` 走的是"遍历子树里的文字节点再按累计偏移定位"，
 * 对单个节点也能用，但没必要绕那一圈 —— 这里直接把 Range 落在同一个节点上，
 * 二分的每一步都少一次 TreeWalker。
 */
function fittingOffsetInText(node: Text, limitBottom: number): number {
  const total = node.data.length;
  if (total < 2) return 0;
  const range = document.createRange();
  let lo = 1;
  let hi = total - 1;
  let best = 0;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    range.setStart(node, 0);
    range.setEnd(node, mid);
    const rect = range.getBoundingClientRect();
    if (rect.bottom <= limitBottom) {
      best = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return best;
}

/**
 * 在第 `offset` 个字符处把**裸文字节点**切成两半：原地留前半，返回后半（游离）。
 *
 * ⚠ 这是 `txt` 能真分页的关键。`txt` 的正文是 `<pre>` 里的**一个文字节点**，
 *   它既不是元素、也没有子节点，`canSplit` 对它永远答"不能切"
 *   ⇒ 全文会被当成不可分的一块，装不下就落到"空页硬放"，
 *   结果是**整篇挤在第一页里被裁掉**（文字都还在 DOM 里、搜索也搜得到，
 *   但用户往下滚是空白，看起来就是"文档只有一页"）。
 */
function cutTextAt(node: Text, offset: number): Text {
  const orig = node.data;
  const tail = document.createTextNode(orig.slice(offset));
  node.data = orig.slice(0, offset);
  return tail;
}

/**
 * 这个元素是不是"空壳"：切页把一个块的后半切走之后，留下来的元素可能一个字都没有，
 * **但它照样占高度** —— 那一片就是用户看到的"大片空白"。
 *
 * ⚠ `\u200b` 是 `code.ts` 给空行补的零宽空格（不补的话空行高度会塌成 0），
 *   它不算内容；`\u00a0` 同理。判"空"必须把它们一起去掉再比。
 * ⚠ 里面有图片/画布/公式/表格的元素不算空壳 —— 它们没有文字但有内容。
 */
function isHollow(el: Element): boolean {
  if (el.querySelector("img, svg, canvas, video, audio, iframe, math, table")) return false;
  const t = (el.textContent ?? "").replace(/[\u200b\u00a0\s]/g, "");
  return t === "";
}

/**
 * 把 `root` 底下"空壳"的块级子元素删干净。
 *
 * ── 为什么必须有这一步（2026-11-16 的"py 文件打开有大片空白"）──────────────
 * 代码块（`pre.study-doc__code`）的结构是"一个 `span.study-doc__code-line` 一行"。
 * `cutAt` 按**字符**切：前半留下 `[0, offset)` 的文字，后半拿 `[offset, end)`。
 * 于是前半里"切点之后那一百多行"文字被清空了，可它们的 `span` 还在，且每行
 * 因为有零宽空格仍然 19.2px 高 ⇒ 半个页面的高度被这些空行占着：
 * 实测 218 行 × 19.2 = **4211px**（一页只有 1077px 可用），
 * 症状就是"代码只显示几十行，下面一大片空白，翻页还是空白"。
 * 只有把空壳删掉，页高才是真的内容高度。
 */
function pruneHollow(root: HTMLElement): void {
  for (const k of Array.from(root.children)) {
    if (isHollow(k)) {
      k.remove();
    } else if (k.children.length > 0) {
      pruneHollow(k as HTMLElement);
    }
  }
}

/**
 * 代码块按**整行**切（行是 `span.study-doc__code-line`）。
 *
 * ── 为什么不走按字符切 ─────────────────────────────────────────────────
 * 代码块里行与行之间**没有换行符**（每行是一个 `span`，靠 `display:block` 分行），
 * 所以 `snapToLine` 找不到 `\n`、只能按原字符切 ⇒ 一行代码会被劈到两页上：
 * 上一页末尾半行、下一页开头半行，读代码时最容易断在这里。
 * 按行元素切既不会劈行，也不会留下空壳。
 */
function splitCodePre(pre: HTMLElement, limitBottom: number): HTMLElement | null {
  const rows = Array.from(pre.children).filter((c) =>
    c.classList.contains("study-doc__code-line"),
  );
  if (rows.length === 0) return null;
  // ⚠ 比的是"行的底边"，但页里真正占地方的是**整块 pre 的盒**：它自己还有
  //   下内边距 + 下边框（实测 13 + 1 = 14px）。不减掉这 14px，最后一行看着
  //   在页内，整块 pre 却比页高 —— 表现为 `scrollHeight` 比 `clientHeight`
  //   多出 5px，页底那一条边框被裁掉。5px 肉眼几乎看不出，但"每页都多 5px"
  //   是这套排版里唯一还在漏的地方，留着以后会被当成新 bug 反复查。
  const cs = getComputedStyle(pre);
  const padB = parseFloat(cs.paddingBottom) || 0;
  const bordB = parseFloat(cs.borderBottomWidth) || 0;
  const margB = parseFloat(cs.marginBottom) || 0;
  const limit = limitBottom - padB - bordB - margB;
  const cut = rows.findIndex((r) => r.getBoundingClientRect().bottom > limit);
  // 第一行就放不下（或全都放得下）⇒ 交给上层"整块挪页"，别造出一页只有角标的纸
  if (cut <= 0) return null;
  const tail = pre.cloneNode(false) as HTMLElement;
  const badge = pre.querySelector(":scope > .study-doc__code-lang");
  if (badge) tail.appendChild(badge.cloneNode(true));
  for (const r of rows.slice(cut)) tail.appendChild(r);
  return tail;
}

/** 正文容器溢出没有（`overflow: hidden` + 定高 ⇒ 比 `clientHeight` 就知道）。 */
function overflows(body: HTMLElement): boolean {
  return body.scrollHeight > body.clientHeight + 1;
}

/** 一个节点的**底边**在视口里的位置。文字节点用 Range，元素用矩形。 */
function bottomOf(n: Node): number {
  if (n.nodeType === Node.TEXT_NODE) {
    const t = n as Text;
    if (t.data.length === 0) return 0;
    const r = document.createRange();
    r.selectNodeContents(t);
    return r.getBoundingClientRect().bottom;
  }
  if (n.nodeType === Node.ELEMENT_NODE) {
    return (n as Element).getBoundingClientRect().bottom;
  }
  return 0;
}

/**
 * 表格按**行**切：`thead` 复制一份到下一页（翻页后仍知道每列是什么），
 * `tbody` 的行按"第一行越界的那个"分给下一页。
 *
 * 为什么不把表整块挪走：一张 60 行的成绩表有 1600+ px 高，而一页只有 1100 px
 * 可用 —— 整块挪走的下一步就是"下一页也装不下"，最后落到空页硬放、被裁掉
 * 一大半（实测溢出 610 px）。表格按行切是唯一能真的读完它的方式。
 */
function splitTable(table: HTMLElement, limitBottom: number): HTMLElement | null {
  const bodySects = Array.from(table.children).filter((c) => c.tagName === "TBODY");
  if (bodySects.length === 0) return null;
  const tail = table.cloneNode(false) as HTMLElement;
  // 表头（以及任何不是 tbody 的行容器）整份复制到下一页
  for (const c of Array.from(table.children)) {
    if (c.tagName === "TBODY") continue;
    if (c.querySelector("tr")) tail.appendChild(c.cloneNode(true));
  }
  let movedRows = 0;
  let keptRows = 0;
  for (const sect of bodySects) {
    const rows = Array.from(sect.children).filter((c) => c.tagName === "TR");
    const cut = rows.findIndex((r) => r.getBoundingClientRect().bottom > limitBottom);
    if (cut < 0) {
      keptRows += rows.length;
      continue;
    }
    keptRows += cut;
    const tailSect = sect.cloneNode(false) as Element;
    for (const r of rows.slice(cut)) tailSect.appendChild(r);
    if (tailSect.childNodes.length > 0) {
      tail.appendChild(tailSect);
      movedRows += tailSect.childNodes.length;
    }
  }
  // 一行身体都没留下（表在第一行就放不下）⇒ 整张表挪下一页，别造出一页只有表头的纸
  if (movedRows === 0 || keptRows === 0) return null;
  return tail;
}

/**
 * 在**任意深度**找一个合适的切点，把 `node` 的"后半部分"作为游离的尾巴返回。
 *
 * ── 为什么不能只在顶层切 ────────────────────────────────────────────────
 * 各渲染器的产物都是"包装层套包装层"：表格是
 * `section.study-doc__sheet > div.study-doc__sheet-scroll > table > tbody > tr`。
 * 顶层那个 `section` 既不是段落（不能按字切）也没有多条兄弟（不能整块挪），
 * 若只在顶层做判断，一张长表格就永远切不开 —— 正是"溢出 610 px"的真因。
 * 所以要一层层往下钻：谁底边越界，就在谁身上切；它自己切不动就再往里钻。
 *
 * @returns 后半部分（已从 `node` 里被**搬走**，因此字数守恒）；`null` = 切不动
 */
function splitDeep(node: Element, limitBottom: number): Node | null {
  const kids = Array.from(node.childNodes);
  const limit = Math.round(limitBottom);

  // ⓪ 代码块：按**行元素**切（`span.study-doc__code-line`）。
  //    必须排在 `canSplit` 前面：`PRE` 也在 `SPLIT_TAGS` 里，若先走通用的
  //    按字切，代码块里的行之间没有换行符 ⇒ 会把一行代码劈到两页、还会留下
  //    上百个空壳行把整页高度占满（就是"大片空白"那一次）。
  if (node.tagName === "PRE" && node.querySelector(":scope > .study-doc__code-line")) {
    return splitCodePre(node as HTMLElement, limit);
  }

  // ① 优先复用"整块能按行切"的能力（段落 / 标题 / 列表项 / 纯文本 pre）
  if (canSplit(node)) {
    // ⚠ 判据必须用**页面的底线**（`limitBottom`），不能用这一块自己的底边 ——
    //   块已经溢出到页外时，它自己的底边在页底之下，"刚好放得下"就会算成
    //   "整块都放得下"。这一条写错过一次，症状是 md 第 1 页底部 28px 被裁。
    const mb = parseFloat(getComputedStyle(node).marginBottom) || 0;
    let keep = findFittingOffset(node as HTMLElement, limitBottom - mb);
    if (node.tagName === "PRE" && keep > 0) {
      keep = snapToLine(flatText(textNodesOf(node)), keep);
    }
    if (keep > 0) {
      const tail = cutAt(node as HTMLElement, keep);
      if (tail !== (node as HTMLElement)) {
        // `cutAt` 会把"切点之后"的文字从元素里抽走，但那些行的**元素壳还在**
        // （代码块最明显：每行一个 span，清空文字后仍是 19.2px 高）。
        // 不删它们，这一页下半截就被空气占满了。
        pruneHollow(node as HTMLElement);
        return tail;
      }
    }
  }

  // ② 表格：按行切 + 表头复制
  if (node.tagName === "TABLE") {
    return splitTable(node as HTMLElement, limit);
  }

  // ③ 容器：找出第一个越界的孩子，先钻进去切它；切不动就把整块搬走
  let idx = -1;
  for (let i = 0; i < kids.length; i += 1) {
    if (Math.round(bottomOf(kids[i])) > limit) {
      idx = i;
      break;
    }
  }
  if (idx < 0) return null;

  const child = kids[idx];
  let innerTail: Node | null = null;
  if (child.nodeType === Node.TEXT_NODE) {
    const tn = child as Text;
    let keep = fittingOffsetInText(tn, limit);
    if (keep > 0) {
      if (node.tagName === "PRE") keep = snapToLine(tn.data, keep);
      innerTail = cutTextAt(tn, keep);
    }
  } else if (child.nodeType === Node.ELEMENT_NODE) {
    innerTail = splitDeep(child as Element, limit);
  }

  if (innerTail) {
    // 前半留在原地（含第 idx 个孩子被切剩的部分），后半连同后面的兄弟一起走
    const tail = node.cloneNode(false) as Element;
    tail.appendChild(innerTail);
    for (const after of kids.slice(idx + 1)) tail.appendChild(after);
    return tail;
  }

  // 孩子本身切不动 ⇒ 从它开始整块搬到下一页
  // ⚠ `idx === 0` 时必须放弃：否则"第一块就搬走"会让下一页再遇到同一个第一块，
  //   搬来搬去原地打转 —— 那种情况交给调用方走"整块挪页 / 空页硬放"。
  if (idx === 0) return null;
  const tail = node.cloneNode(false) as Element;
  for (const after of kids.slice(idx)) tail.appendChild(after);
  return tail;
}

/** 建一个页盒 + 页内正文容器（宽高**内联写死**）。
 *
 * `bodyClass` 是正文容器的样式身份（`study-doc__flow study-doc__md` 之类）。
 * 为什么把它挂在**正文容器本身**、而不是在里面再包一层：
 *   ① 包一层就等于每个页盒多一个节点，长文档 × 页数是白花的内存；
 *   ② 更要紧的是 `flow` 那层包装在分页时必须消失（它的子节点被搬到各页），
 *      若样式只挂在它身上，md 的标题字号、段落间距会**整篇失效** ——
 *      症状是"分页之后排版全乱了"，而代码上看不出哪里动了样式。
 */
function newPage(
  geometry: PagedGeometry,
  pageNo: number,
  bodyClass: string,
): { el: HTMLElement; body: HTMLElement } {
  const el = document.createElement("div");
  el.className = PAGE_CLASS;
  el.dataset.page = String(pageNo);
  el.style.width = `${geometry.pageWidth}px`;
  el.style.height = `${geometry.pageHeight}px`;
  // PDF 的页盒靠这个变量算文字层；文字页不建文字层，但变量留着不碍事
  // （批注层与「适合整页」都按 `--total-scale-factor` 读倍率）。
  el.style.setProperty("--total-scale-factor", "1");
  // 分页期间必须让浏览器**真排版**：`content-visibility: auto` 会把屏幕外的页
  // 跳过布局 ⇒ 那时 `scrollHeight` 量出来是"占位尺寸"，分页会算错。
  // 排完由调用方清掉这条内联覆盖，交还给 CSS。
  el.style.contentVisibility = "visible";

  const body = document.createElement("div");
  body.className = `${BODY_CLASS} ${bodyClass}`.trim();
  body.style.left = `${geometry.padX}px`;
  body.style.right = `${geometry.padX}px`;
  body.style.top = `${geometry.padY}px`;
  body.style.bottom = `${geometry.padY}px`;
  el.appendChild(body);
  return { el, body };
}

/**
 * 把 `flow` 里的内容切成页，挂到 `host` 上。
 *
 * @param host    `.study-doc`（页盒挂这里）
 * @param flow    已经排好版的正文（`.study-doc__flow`），**它的子节点会被搬走**
 * @param geometry 页的固定几何
 * @param bodyClass 正文容器的样式身份（`study-doc__flow study-doc__md` 之类）
 *
 * ⚠ 调用之后 `flow` 是个空壳，调用方负责把它从 DOM 里摘掉。
 */
export function paginateInto(
  host: HTMLElement,
  flow: HTMLElement,
  geometry: PagedGeometry,
  bodyClass: string,
): PagedResult {
  // ── 先按"存盘再读回"的规则归一化一次（这一步是裁字的真因，别删）──────────
  //
  // 阶段 1B 实测：同一份 docx，**现场排出来的**第 1 页有 22 个块、溢出 0；
  // 关掉再打开（读盘复原）同一页变成 26 个块、溢出 17px（最后一行被裁掉）。
  // 追到根上，两棵树的 HTML 字符串一模一样，但浏览器"解析同一段 HTML"与
  // "JS 直接建出来的 DOM"并不等价：
  //   · `<table>` 少了 `<tbody>`：JS 建的时候没有 tbody 这一层（4 个 TR 直接挂
  //     table），而读回来时浏览器**自动补一层 tbody**（多一个节点、多算 13px）；
  //   · `<p>` 里塞了块级元素（docx 图片段就是 `<p><div><img></div></p>`）：
  //     JS 建的时候允许这么套，读回来时浏览器会把 `<p>` 拆成两半再配平。
  // 于是"排的时候按 22 块算刚好装下"，"再看时是 26 块装不下" —— 差出来的
  // 那几个块的高度把最后一行挤出了页边界。
  //
  // 修法不是去猜每个格式会差在哪，而是**让现场排版先走一遍它将来要走的同一条
  // 路**：序列化成 HTML 再重新解析。这样 `paginateInto` 量到的树，与用户下次
  // 打开时 `paintSavedPage` 用 `innerHTML` 建出来的树，是同一种树。
  // 代价是首次排版多一次序列化/解析（毫秒级），换来"排一次看到的"与
  // "以后每次打开看到的"永远一致。
  const normalized = document.createElement("div");
  normalized.innerHTML = flow.innerHTML;
  const pending: Node[] = Array.from(normalized.childNodes);
  const pageEls: HTMLElement[] = [];
  let pageNo = 0;

  while (pending.length > 0) {
    pageNo += 1;
    const { el, body } = newPage(geometry, pageNo, bodyClass);
    host.appendChild(el);
    pageEls.push(el);

    let moved = 0;
    while (pending.length > 0) {
      const node = pending[0];
      body.appendChild(node);
      if (!overflows(body)) {
        pending.shift();
        moved += 1;
        continue;
      }

      // ── 溢出了：四种处理，顺序不能换 ──────────────────────────────────
      // ⓪ 是**裸文字节点**（txt 的 `<pre>` 里就是一整段文字）⇒ 按字符切；
      // ① 元素 ⇒ `splitDeep` 由深到浅找一个真能切的地方（段落按字、表格按行、
      //    包装层往里钻），后半留到下一页；
      // ② 切不动（图片 / 公式 / 单行高过一页）⇒ 整块挪到下一页（宁可留白）；
      // ③ 空页都放不下 ⇒ 硬放（否则同一块会在两页之间来回弹，死循环）。
      if (node.nodeType === Node.TEXT_NODE) {
        const tn = node as Text;
        const limit = body.getBoundingClientRect().bottom - 1;
        let keep = fittingOffsetInText(tn, limit);
        if (keep > 0) {
          // 吸到最近的一次换行（有的话）：`pre-wrap` 下按字符切虽然安全，
          // 但能切在行首就别切在行中间，读者翻页时看到的才是整行。
          if (tn.parentElement?.tagName === "PRE") {
            keep = snapToLine(tn.data, keep);
          }
          const tail = cutTextAt(tn, keep);
          pending.shift();
          pending.unshift(tail);
          moved += 1;
          break;
        }
      }

      if (node.nodeType === Node.ELEMENT_NODE) {
        const limit = body.getBoundingClientRect().bottom - 1;
        const tail = splitDeep(node as Element, limit);
        if (tail) {
          pending.shift();
          pending.unshift(tail);
          moved += 1;
          break;
        }
      }

      body.removeChild(node);
      if (moved === 0 && body.childNodes.length === 0) {
        // 空页都装不下：放进去（内容会被页边框裁掉，但**文字一个不少**，
        // 用户滚到这一页仍能选中、也能被搜索命中）。
        body.appendChild(node);
        pending.shift();
      }
      break;
    }
  }

  // 一页都没有（空文档）⇒ 也要给一张空纸，否则用户看到的是空白屏幕，
  // 分不清"文档是空的"和"渲染坏了"。
  if (pageEls.length === 0) {
    pageNo += 1;
    const { el } = newPage(geometry, pageNo, bodyClass);
    host.appendChild(el);
    pageEls.push(el);
  }

  // 排完了 ⇒ 把所有页盒的 `content-visibility` 交还给 CSS。
  // 为什么必须交还：长文档几十上百页，全开真排版会让滚动变卡（那是这条 CSS 存在的理由）；
  // 而留成 `visible` 又会让"屏幕外的页"照样参与布局 —— 一次性排完的代价可以接受，
  // 但滚动性能不能白丢。
  for (const el of pageEls) el.style.contentVisibility = "";

  return { pages: pageEls.length, pageEls };
}

/**
 * 从一段成品 HTML 恢复页盒（打开时的"秒开"路径）。
 *
 * 页几何**只认清单里的数**，不重新量窗口 —— 这正是"拉窗口正文不动"的实现方式。
 */
export function paintSavedPage(
  geometry: PagedGeometry,
  pageNo: number,
  html: string,
  bodyClass: string,
): HTMLElement {
  const { el, body } = newPage(geometry, pageNo, bodyClass);
  body.innerHTML = html;
  // 排完就交还给 CSS 的 `content-visibility: auto`（长文档滚动性能靠它）。
  el.style.contentVisibility = "";
  return el;
}

/** 页盒里正文容器的 innerHTML（存盘用）。 */
export function bodyHtmlOf(pageEl: HTMLElement): string {
  const body = pageEl.querySelector<HTMLElement>(`.${BODY_CLASS}`);
  return body?.innerHTML ?? "";
}
