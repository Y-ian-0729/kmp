// KMP 学习区 · 流式文本渲染器：md / html / txt（批3）
//
// 三种格式合在一个文件里，因为它们的共同点是"**没有版式可言**"：
// 屏幕上看到的就是文字与它自身的标记结构，没有页边距、没有分页、没有嵌入对象。
// 真正有版式的两种（pdf / docx）各自单独成文件，见 pdf.ts / docx.ts。
//
// ⚠ `.md` 必须复用 `app/markdown.ts` 的**唯一实例**，且**不得**打开 `html: true`。
//   那条安全底线（防 `onerror` 类载荷）是批3 指令 §八.2 点名要求的。

import { renderMarkdown } from "../../markdown";
import { studyDocImageDataUrl } from "../ipc";

export type FlowKind = "md" | "html" | "txt";

export interface FlowRenderOutcome {
  kind: FlowKind;
  text: string;
}

/**
 * `docPath` = 这份文档在磁盘上的绝对路径（`Reader.ts` 传的就是它）。
 *
 * 它只服务一件事：把正文里 `<img>` 的**相对路径**换成能显示的 `data:` URL。
 * 不给（或给空串）时正文照常渲染，图片保持原来的样子 —— 也就是"和修复前一样"，
 * 不会因为缺一个参数就整篇打不开。
 */
export function renderFlow(
  container: HTMLElement,
  source: string,
  kind: FlowKind,
  docPath?: string,
): FlowRenderOutcome {
  if (kind === "md") {
    const el = document.createElement("div");
    el.className = "study-doc__flow study-doc__md";
    // renderMarkdown 内部是 markdown-it 的默认预设：`html: false`（不解析裸 HTML）、
    // `linkify: true`。表格/列表/代码块/标题层级都在默认预设里，无需额外配置。
    el.innerHTML = renderMarkdown(source);
    // 批 S4-7 · 口径1：把图片的 alt 画成可见说明（见 `revealImageAlts`）。
    revealImageAlts(el);
    container.appendChild(el);
    // 图片换地址是**后台**做的事：文字已经可读了，不必等图。
    void resolveDocImages(el, docPath);
    return { kind, text: container.textContent ?? "" };
  }

  if (kind === "html") {
    const el = document.createElement("div");
    el.className = "study-doc__flow study-doc__html";
    el.innerHTML = sanitizeHtml(source);
    container.appendChild(el);
    void resolveDocImages(el, docPath);
    return { kind, text: container.textContent ?? "" };
  }

  // txt：**原样**。用 textContent（不是 innerHTML）—— 否则正文里的 `<` 会被当标签吃掉，
  // 而"原样"正是本格式唯一的承诺。空行与缩进由 CSS `white-space: pre-wrap` 保住。
  const pre = document.createElement("pre");
  pre.className = "study-doc__flow study-doc__txt";
  pre.textContent = source;
  container.appendChild(pre);
  return { kind, text: container.textContent ?? "" };
}

/**
 * 把 md 图片的 `alt` 渲染成**可见说明**（批 S4-7 · 监督者裁定 口径1）。
 *
 * ── 为什么必须画出来（这不是"锦上添花"）─────────────────────────────
 * `parse::extract_text`（T_ref）把 `![alt](src)` 的 **alt 留在正文里** ——
 * 它是作者写的图注，是原文的一部分。而 markdown-it 把 alt 渲染成 `<img alt=…>`
 * 的**属性**：属性不是文本节点，T_dom 里根本没有它 ⇒
 * T_ref 有、T_dom 无，`study_hit_rate[*]`（片段命中率，门槛 99/100）会掉。
 * "两侧都留"（T_ref 留 + 渲染侧画出来）才口径一致，这正是口径1 的由来。
 *
 * ── 批 1b：两个 `data-*` 标记已摘掉（它们只服务已删的锚点链）──────────
 * 原来容器与说明各带一个标记（`data-figure` / `data-img-alt`），供
 * `anchors/overlay.ts` 按 `<img>` 的相对顺序绑图片单元、也供自检定位。
 * 点读锚点与图片单元已随批 1b 删除 ⇒ 标记没有消费者了。
 * **画图注这件事本身必须保留** —— 去掉它 T_dom 就少了 alt 那段字，`study_hit_rate` 当场红。
 * 所以这里只摘标记，容器/说明的结构与 `alt` 的摘除都原样不动。
 *
 * ── 关于样式类（2026-11-13 变更，master 拍板「方案A」）──────────────────
 * 原来容器与说明都是**裸 `<span>`**，理由是 UI 契约 §六「不新造一套排版」。
 * 那条契约在当时是对的：学习区那时连"正文该多大、段间该留多少空"都没有，
 * 图注跟着正文走是唯一自洽的做法。
 *
 * 现在 md/html 有了自己的语义排版（styles.css 的 `.study-doc__md` 一节），
 * 图注必须能和正文区分开 —— 否则作者写的"图 1：斜率随温度变化"会跟正文
 * 连成一段，看不出它是图片说明。所以给容器与说明各挂一个类：
 *   `.study-doc__fig` / `.study-doc__fig-cap`
 *
 * ⚠ 挂类**不改变文本节点**，T_dom 的字一个不多一个不少 ⇒ 判据1（片段命中率
 *   99/100）不受影响。这条是硬约束，改这里时不要往 fig/cap 里塞额外文字。
 *
 * ⚠ 只处理 **md**：html 的 alt 是属性、且不进 T_ref（零宽图元，见 `parse.rs`），
 *   若在这里也画出来，T_dom 会多出 T_ref 没有的字 ⇒ 判据1 反向掉。docx 同理。
 */
function revealImageAlts(root: HTMLElement): void {
  for (const img of Array.from(root.querySelectorAll("img"))) {
    const alt = (img.getAttribute("alt") ?? "").trim();
    if (alt === "") continue;
    const fig = document.createElement("span");
    fig.className = "study-doc__fig";
    img.replaceWith(fig);
    fig.appendChild(img);
    const cap = document.createElement("span");
    cap.className = "study-doc__fig-cap";
    cap.textContent = alt;
    fig.appendChild(cap);
    // ⚠ 必须把 `alt` 从 `<img>` 上**摘掉**（批 S4-7 实测修正，肉眼可见的缺陷）──
    //   图片**加载失败**时浏览器会把 `alt` 当兜底文字画在图片位置上，与上面那段说明
    //   **同时出现** ⇒ 同一句图注在屏幕上**连排两遍**。
    //   这不是理论风险：md/html 内嵌图的 `src` 曾是文档里的相对路径，webview 里取不到。
    //   2026-11-13 起 `resolveDocImages` 会把能读到的图换成 `data:` URL（多数图不再坏），
    //   但**读不到的仍然存在**（图不在文档目录、超过 8MB、不是真图片）⇒ 这道保险必须留着。
    //   摘掉之后两种情形都只出现一次说明；判据1 不受影响 —— alt 文本仍以说明节点的
    //   形式留在 T_dom 里，仍是**一次**。
    img.removeAttribute("alt");
  }
}

/**
 * 把正文里 `<img>` 的**相对路径**换成能显示的 `data:` URL（2026-11-13 · 方案A 配套）。
 *
 * ── 不做这一步会怎样 ────────────────────────────────────────────────────
 * `<img src="图片.png">` 里的相对路径是**文档作者写的那一刻成立的**，而在 webview 里
 * 相对路径的基准是应用自己的页面地址，不是文档所在目录 ⇒ 取不到 ⇒ 必然裂图。
 * 这是批 S4-7 就登记下来的遗留项，不是新问题。
 *
 * ── 为什么必须一条条来、且必须容错 ──────────────────────────────────────
 * ① 每张图都要真去磁盘读一次（后端转 base64 回传），并发太多只是把磁盘压满，
 *    换不来更快的首屏 —— 所以**串行**。串行还有一个好处：一旦文档被删，后面的
 *    请求会立刻全部失败，而不是一起挂起。
 * ② **任何一张失败都不许抛出去**：一张读取失败的图不该让整篇文章白屏。
 *    失败时就保持原样（那张图不显示，文字照常读）。
 * ③ 整个过程是**后台**的（调用方 `void` 掉它）：文字先给用户看，图慢慢补。
 *
 * ── 只换"看起来像本地相对路径"的 src ────────────────────────────────────
 * `http:` / `https:` / `data:` / `#` 开头的一律跳过：
 *   · 远程图在 CSP `img-src 'self' data:` 下本来就被拦（换了也没用，只是白跑一次 IPC）；
 *   · `data:` 已经是能显示的形态，再"解析"一次就成了对 base64 串拼路径。
 */
async function resolveDocImages(root: HTMLElement, docPath?: string): Promise<void> {
  const doc = (docPath ?? "").trim();
  if (doc === "") return;
  for (const img of Array.from(root.querySelectorAll("img"))) {
    if (!img.isConnected) continue; // 渲染竞态：容器已被换掉就别再往里写
    const src = (img.getAttribute("src") ?? "").trim();
    if (src === "") continue;
    const lower = src.toLowerCase();
    if (
      lower.startsWith("data:") ||
      lower.startsWith("http:") ||
      lower.startsWith("https:") ||
      lower.startsWith("//") ||
      lower.startsWith("#")
    ) {
      continue;
    }
    try {
      const url = await studyDocImageDataUrl(doc, src);
      img.setAttribute("src", url);
    } catch (err) {
      // 保持原样 = 这张图不显示（和修复前一样），文字不受影响。
      console.warn("[学习区] 正文图片读不到，保持不显示：", src, err);
    }
  }
}

/**
 * 会被整块删掉的元素。
 *
 * 为什么 `style` 也在里面（这一条最容易被当成"过度处理"）：
 *   导入的 `.html` 里若带 `<style>body{...}</style>`，那段规则是**全局**的 ——
 *   它会改掉整个应用的排版，直接违反批3 UI 契约「不得出现会改变原文排版的全局规则」。
 *   而"把 <style> 的内容重写成只作用于本容器"需要一套 CSS 选择器改写器，
 *   批3 的范围不含它，且改写本身就是"应用替用户重做一份"。
 *   ⇒ 选择**删掉**，并在交付证据里显式记为偏差。
 *
 * 为什么 `script` 必须删：CSP 是 `script-src 'self' 'unsafe-inline'` ——
 *   `unsafe-inline` 意味着**注入的 `<script>` 会真的执行**。用户的文档完全可能
 *   来自网络，这是一个真实的注入面，不是理论风险。
 */
const DROP_TAGS = new Set([
  "SCRIPT",
  "STYLE",
  "LINK",
  "IFRAME",
  "OBJECT",
  "EMBED",
  "BASE",
  "META",
  "FORM",
]);

/**
 * 允许保留的标签（**白名单**）。
 *
 * 为什么从「黑名单」翻过来：黑名单要穷举所有危险形态，漏一个就是缺口 ——
 * `srcdoc` / `formaction` / `srcset` / SVG 命名空间下的 `<script>` 都是这么漏的
 * （2026-11-24 代码评审 S3 点名了这四个）。白名单反过来：只声明「认可什么」，
 * 没认可的一律不进结果，新增的怪标签默认被挡在外面。
 *
 * 覆盖面取舍：常见排版标签 + 旧式 `FONT`/`CENTER`/`STRIKE` 都留着（导入的
 * `.html`/epub 大量用它们，删了会掉文字）；`INPUT`/`BUTTON`/`SELECT`/`TEXTAREA`
 * 一律不进 —— 阅读页不需要表单控件，而控件正是 `formaction` 这类属性的宿主。
 */
const ALLOWED_TAGS = new Set([
  "DIV", "SPAN", "P", "BR", "HR", "SECTION", "ARTICLE", "HEADER", "FOOTER", "MAIN", "ASIDE", "NAV",
  "H1", "H2", "H3", "H4", "H5", "H6",
  "UL", "OL", "LI", "DL", "DT", "DD",
  "TABLE", "THEAD", "TBODY", "TFOOT", "TR", "TD", "TH", "CAPTION", "COLGROUP", "COL",
  "A", "IMG", "FIGURE", "FIGCAPTION", "BLOCKQUOTE", "PRE", "CODE",
  "EM", "STRONG", "B", "I", "U", "S", "STRIKE", "SUB", "SUP", "MARK", "SMALL", "BIG",
  "FONT", "CENTER", "TT", "ABBR", "CITE", "Q", "TIME", "DFN", "KBD", "SAMP", "VAR", "INS", "DEL",
  "RUBY", "RT", "RP", "BDI", "BDO", "WBR", "DETAILS", "SUMMARY",
]);

/**
 * 允许保留的属性（**白名单**，跨标签通用）。
 *
 * ⚠ 刻意不在表里的：`srcdoc` / `formaction` / `srcset` / `ping` / `action` /
 *   `target` / `xlink:href` / 一切 `on*`。它们不是"忘了删"，是**默认就不收** ——
 *   新增攻击面不需要改这里，只有确认真要用某个属性时才加。
 */
const ALLOWED_ATTRS = new Set([
  "href", "src", "alt", "title", "class", "id", "lang", "dir", "style",
  "width", "height", "colspan", "rowspan", "start", "reversed", "value", "type",
  "datetime", "cite", "align", "valign", "border", "cellpadding", "cellspacing", "color", "face", "size",
]);

/** 允许的 URL 协议（**白名单**）。不在表里的 scheme（`data:`/`blob:`/`vbscript:`…）一律判不安全。 */
const ALLOWED_SCHEMES = new Set(["http", "https", "mailto", "tel"]);

/** HTML 命名空间。非此命名空间的元素（SVG / MathML）整块丢，见下方 ①。 */
const HTML_NS = "http://www.w3.org/1999/xhtml";

/**
 * 这个 URL 能不能留。
 *
 * 先**剥掉全部控制字符与空白**再判 —— 否则 `java	script:`、` javascript:`
 * 这类混淆会让"前缀是不是 javascript:"判不出来（旧实现只 `\s+`，挡不住 ` `）。
 * 无 scheme（相对路径、`#锚点`）一律放行。
 */
function isSafeUrl(raw: string, allowDataImage: boolean): boolean {
  const s = raw.replace(/[\u0000-\u0020\u007f]+/g, "").toLowerCase();
  if (s === "" || s.startsWith("#")) return true;
  const m = /^([a-z][a-z0-9+.-]*):/.exec(s);
  if (m === null) return true;
  const scheme = m[1];
  if (ALLOWED_SCHEMES.has(scheme)) return true;
  if (allowDataImage) {
    // ⚠ 刻意**不放行** `data:image/svg+xml` —— SVG 里能带脚本，等于把洞留回来。
    //   `img[src]` 走 data 是必需能力：学习区把页图裁出来后就是 data URL 内联的。
    return /^data:image\/(png|jpe?g|gif|webp|bmp);base64,/.test(s);
  }
  return false;
}

/**
 * `style` 属性里出现这些就整条丢弃。
 *
 * 前三个是能**执行**或**引外链**的老引擎特性（原有限制）；
 * 后三个是 2026-11-24 第 1 轮评审 S-03 补的 —— 它们**不需要脚本**就能伪造界面：
 *   `style="position:fixed;inset:0;z-index:99999;background:#fff"`
 * 就能盖住整个应用，画一个假的设置/授权界面骗用户输入。脚本被 CSP 与净化器挡住了，
 * 但"看得见、点得到"的假界面不需要脚本。
 *
 * ⚠ **只拦这三类，且必须同时**（`position:fixed|sticky` + `inset*` / `z-index`）：
 *   单独一个都盖不住别的内容，拦多了就会误伤正常排版。
 *
 * ⚠ **刻意不拦 `transform`**（评审建议里列了它）：transform 不脱离文档流，
 *   自己盖不住别人（能移出去，但不会覆盖）；而 pdf.js 的文字层定位、
 *   `products.ts:812` 的离屏测量都依赖它 —— 拦它是拿主链路去换一个不成立的威胁。
 *
 * ⚠ **也刻意不动 `class` / `id`**（评审也点了这条）：删掉 `<style>`/`<link>` 之后
 *   外来 class 确实没有规则可匹配，但阅读页自己的文字层是否依赖 class 尚未验证，
 *   评审前不赌改动面。残余风险（外来 class 命中本应用样式造成布局破坏）记在这里，
 *   留待走"正文统一进 iframe 通道"时一并解决。
 */
function isSafeStyle(v: string): boolean {
  const s = v.toLowerCase();
  if (/expression\s*\(|javascript:|behaviou?r\s*:/.test(s)) return false;
  if (/position\s*:\s*(fixed|sticky)/.test(s)) return false;
  if (/(^|[;\s])inset(-[a-z-]+)?\s*:/.test(s)) return false;
  if (/(^|[;\s])z-index\s*:/.test(s)) return false;
  return true;
}

/**
 * HTML 净化：**允许列表**三层收敛（标签 / 属性 / 协议）。
 *
 * 用 `DOMParser` 而不是正则：正则匹配 HTML 是出了名的不可靠
 * （`<scr<script>ipt>`、属性里带 `>`、注释里带标签都会绕过）。
 * `DOMParser` 只解析、不执行 —— 所以先解析再遍历删，是安全的。
 *
 * 处理顺序（每一步都要能独立说清，否则排查时说不清是哪个分支放过去的）：
 *   ① 非 HTML 命名空间 → 整块删。SVG/MathML 的 `tagName` 是**小写**，
 *      `DROP_TAGS.has("script")` 判不出来，`<svg><script>` 正是从这儿过去的。
 *   ② `DROP_TAGS` 里的危险标签 → 整块删（连子树）。
 *   ③ 属性过白名单；URL 型属性再过协议白名单。
 *   ④ 标签不在 `ALLOWED_TAGS` → **展开保留文字**（不整块删，否则 `<font>`/`<marquee>`
 *      里的正文会连带消失；展开后子节点仍在快照里，会各自再过一遍 ①③④）。
 */
export function sanitizeHtml(src: string): string {
  const parsed = new DOMParser().parseFromString(src, "text/html");
  // 只取 body：`<head>` 里的 title/style/script 本来就不该进渲染结果
  const body = parsed.body;
  for (const el of Array.from(body.querySelectorAll("*"))) {
    if (el.namespaceURI !== HTML_NS) {
      el.remove();
      continue;
    }
    if (DROP_TAGS.has(el.tagName)) {
      el.remove();
      continue;
    }
    for (const attr of Array.from(el.attributes)) {
      const name = attr.name.toLowerCase();
      let keep = ALLOWED_ATTRS.has(name);
      if (keep && name === "style") keep = isSafeStyle(attr.value);
      // `img[src]` 是唯一允许 `data:image/*` 的位置（页图内联），其余一律只认 http(s)/mailto/tel。
      if (keep && (name === "href" || name === "src")) {
        keep = isSafeUrl(attr.value, name === "src" && el.tagName === "IMG");
      }
      if (!keep) el.removeAttribute(attr.name);
    }
    if (!ALLOWED_TAGS.has(el.tagName)) {
      const parent = el.parentNode;
      if (parent !== null) {
        while (el.firstChild !== null) parent.insertBefore(el.firstChild, el);
        parent.removeChild(el);
      }
    }
  }
  return body.innerHTML;
}
