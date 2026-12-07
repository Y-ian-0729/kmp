// 「学习区保真渲染自检」——批3 · 前端回填（T_dom）
//          + 批5 · 公式渲染回填（ExplainCard）
//          + 批7 · 阅读页回填（溢出 / 抽屉降级 / 出卡 / 点击幂等）
//          + 重构步骤 2′ · 自动检出的绘制块热区也删除：出卡探针改用**套索**驱动
//          + 批 1b · 锚点/点读探针**全部删除**：可点交互只剩「绘制块热区」
//
// ── 为什么判定在 Rust、渲染在前端 ─────────────────────────────
// 判据1 要回答的是"**渲染有没有丢原文**"。若 T_ref 与 T_dom 出自同一个库，
// 库自身的解析缺陷会在两边同时出现而互相抵消，命中率照样 100%（假绿）。
// 所以：前端只负责**渲染并回填**（T_dom + 页数/表格数/图片数 + 阅读页数据），
// Rust 侧独立提取 T_ref 并做判定。本文件**不做任何判定**。
//
// ── 回填的字段（与 `study/mod.rs::run_study_selftest` 的读取一一对应）──
//   rows[]  name   文档名（与 SampleDoc.name 对齐 —— 这是两边对齐的唯一键）
//           text   渲染后 DOM 的 textContent（图片为空串）
//           pages  PDF 页数（判据2）
//           tables / images  docx 的 table/img 数（判据3）
//           imgOk  图片是否解码出像素（判据4）
//           error  渲染抛错时的信息（**必须回填**：不回填的话 Rust 只会看到"text 为空"，
//                  把"渲染崩了"误判成"渲染成空态"，两者的修法完全不同）
//   formula 批5：卡片公式探针（`.katex` 计数 / 图片公式按钮）
//   reader  批7 起：阅读页探针（见 `probeReader` 的文件内注释）
//
// ── 两轮删除的口径（§0.5 的通用原则：只有"它守的东西本身消失了"才删）──────
// 批 1b：「文字切分 → 锚点 → 可点单元」整条链删除 ⇒ 它的探针（映射抽样 / 锚点点击 /
//        重挂幂等 / 叠加层默认态 / 图片单元）守的都是**锚点自己的性质**，一并删掉。
// 重构步骤 2′：过渡期那条「自动检出的绘制块热区」（`this.regions` ← `detectInkRegions`）
//        也整条删除 ⇒ 热区几何 / 热区点击的探针一并删掉（守的对象消失了）。
// ⚠ 但**卡片类判据**（三段式 / 溯源 / 追问入口）的**语义没变** ⇒ 按
//   §0.5 第 3 条把数据源换成**套索探针产出的那张卡**（不是删判据）。
//   （第三轮删除：24d3cc8「下线复习体系、已掌握状态与置信度」把「加入复习」按钮与
//    「已掌握」状态本身删了 ⇒ 守它们的那两条判据随之消失，理由见下。）
// 第三轮：`card_join_review_sets_due` / `study_mastered_updates_stats` 连同
//   `study_join_review`、`card_set_mastered` 命令与 ExplainCard 的两个按钮一起删除。
// ── 批7 为什么必须**在离屏宿主里实例化真组件** ──────────────────────────
// 阅读页判据的输入之一是渲染结果（T_dom + DOM 几何），Rust 侧根本没有它 ⇒ 只能前端测。
// 但"前端测"不等于"前端判"：本文件只**收集数据**，`reader_*` 那几条仍在 Rust 里判
// （否则两处漂移时会"绿着报错"，批3 文件头同一理由）。
// 用**真 `Reader` 组件**（而不是在探针里另写一遍渲染 + 建层 + 点击）是硬要求：
// 另写一遍就等于测了一份平行实现，生产组件坏掉时探针照样绿。

import { errText, t } from "../app/locale";
import { isSidebarNarrow, SIDEBAR_COLLAPSED_KEY } from "../app/components/Sidebar";
// W2-2 · 2026-10-03：学习区**列表页** `Study.ts` 的运行时探针（此前它 G3 零覆盖）。
//   同 T37 的口径：import **生产类本身**，不另写一份平行实现 —— 平行实现测的是自己。
import { Study } from "../app/pages/Study";
import {
  studyAnnotLoad,
  studyAnnotSave,
  studyCardByCode,
  studyDocBytes,
  studyOfflineClear,
  studyPageBitmaps,
  studyRegionExplain,
  studySampleDocs,
  studyUiSelftestResult,
  type SampleDoc,
} from "../app/study/ipc";
// 需求 C · 批 C1：「全量制作页面位图」任务（探针跑的是**生产同一个入口**）
import {
  bitmapJobBusyFor,
  bitmapJobIdle,
  bitmapJobQueued,
  bitmapJobRasterProof,
  bitmapJobRuns,
  bitmapJobSnapshot,
  requestBitmapJob,
  shouldBackfillBitmaps,
  shouldOfferBitmapFill,
} from "../app/study/bitmap-job";
import {
  AnnotStore,
  type AnnotPage,
  type Lasso,
  type Stroke,
} from "../app/study/annot/annot-store";
// A 系列 9a：命中测试的**唯一**实现（自检按与生产同一条路径取它，不自己再写一份）
import {
  distanceToPolygon,
  pickLassoAt,
  pointInPolygon,
  polygonArea,
  tapTolerance,
} from "../app/study/annot/hit";
import { INK_CANVAS_CLASS } from "../app/study/annot/ink-layer";
// 2026-11-18 ·「圈选永久保留」修复的守门人：显示圈选的**偏好**（默认开 + 按人持久化）。
// 守的是"关掉显示时画布真的干净、再打开真的回来、而按钮写的是同一份偏好"。
// ⚠ 只读 `annotPrefs()`：开关是**点按钮**改的（走 `setAnnotPrefs`），探针不直接写偏好
//   —— 直接写就绕过了按钮那条路，等于没测用户真正会做的动作。
import { annotPrefs } from "../app/study/annot/annot-prefs";
// ★ 2026-11-18 · B 步：全局圈选 → 书页痕迹的界面半边。
//   探针要走**生产同一条**入口（`onTraceCaptured`/`onTraceCard`），
//   而不是自己在测试里复算一遍坐标 —— 否则测的是"探针的算法"，不是线上那条路。
import {
  onTraceCaptured,
  onTraceCard,
  onTraceFailed,
  setTraceGateForSelfTest,
  checkVerdict,
  type TraceVerdict,
} from "../app/study/trace-link";
// ⚠ 批 2：`pageJpegForStore` 已从 `./render` 桶里摘掉（界面线程不再做"渲一页给任务用"
//   这件事，渲染搬进了 `store-raster.worker.ts`）⇒ 这里也不许再导入它。
import { pdfWasmUrl, renderDoc } from "../app/study/render";
// ⚠ 从**具体模块**导入而不是从 `./render` 桶导入：本探针要证明的就是
//   `flow.ts` 里那个 `sanitizeHtml` 本体。走桶导入多一层 re-export，
//   万一有人把它挪走或加包装，探针会跟着变而察觉不到。
import { sanitizeHtml } from "../app/study/render/flow";
// 批 5：主线程长任务观测（「打开不卡」「加工期间不卡」两组判据的唯一观测面）
import { jankReset, jankSelfCheck, jankStats } from "../app/jank";
// ⚠ 重构步骤 2′：`TEXT_LAYER_CLASS` 的导入随"区域层在文字层之上"那条探针一起删除
//   —— 它量的就是热区层与文字层的 DOM 顺序，热区层已经不存在了。
// ⚠ 2026-11-18：`PREVIEW_IMG_CLASS` 的导入随"书里画圈 ⇒ 出带图卡 ⇒ 量预览图"那段探针
//   一起删除 —— 书内画圈路线已删，出卡改由「点已有痕迹」触发，不再经过带图卡那条路。
import {
  ExplainCard,
  LATEX_BTN_CLASS,
} from "../app/study/ExplainCard";
// 2026-10-22：`isDrawerLayout` 已随右栏/抽屉一并删除（卡片改成浮层）。
import { HTML_DOC_PAGE, Reader } from "../app/pages/Reader";
// 浮层几何判据（G5②）要亲手开一张卡来量 ⇒ 直接用生产同一个函数。
import { openFloatCard } from "../app/components/floating-card";
import { log as log } from "../app/log";
import { phase0Log } from "./util";

const HOST_ID = "study-doc-selftest-host";

/**
 * 离屏宿主。
 *
 * 为什么必须**挂进 document**（不能只用 `document.createElement` 不插入）：
 *   · 图片的 `naturalWidth` 需要真的走一次解码；
 *   · pdf.js 的文本层要用 `getComputedStyle` / 画布度量算字号；
 *   · 批7 的 `Reader.applyLayout()` 要读 `clientWidth` —— 不在文档里就恒为 0。
 *   挂在文档里（哪怕离屏）这三样才成立。样式见 `styles.css` 的 `.study-doc__selftest-host`。
 */
function host(): HTMLElement {
  let el = document.getElementById(HOST_ID);
  if (!el) {
    el = document.createElement("div");
    el.id = HOST_ID;
    el.className = "study-doc__selftest-host";
    document.body.appendChild(el);
  }
  return el;
}

/**
 * 批5 · 公式渲染探针（S5-1 / S5-3）。
 *
 * ── 为什么用**真组件**（`ExplainCard`）而不是直接 `renderMarkdown` ──
 * 判据问的是"卡片里的公式渲染了吗"，不是"markdown 库能不能渲染公式"。
 * 用真组件顺带把"按钮只在图片公式上出现"一并覆盖，且渲染路径与生产**完全一致**。
 *
 * ── 只回填数据，判定在 Rust ──
 * 与批3/批4 同分工。这里数出 `.katex` / 代码块内公式 / 裸 HTML 是否成元素，
 * 由 Rust（`card_math_rendered`）决定达标与否。
 */
function probeFormula(): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  try {
    // ① 文字卡：行内 + 独立行公式 + 代码块里的 `$` + 裸 HTML 载荷。
    //    代码块故意放"价格 $5 到 $10"：它必须**不**被排版（否则中文里含金额的段落全变公式）。
    const textCard = new ExplainCard({
      title: "公式渲染探针",
      unitKind: "text",
      bodyMd: [
        "行内公式 $x^2$ 与独立行公式：",
        "",
        "$$E=mc^2$$",
        "",
        "代码块里的美元号不应被排版：",
        "",
        "```",
        "价格 $5 到 $10 元",
        "```",
        "",
        '裸 HTML 载荷：<img src=x onerror="window.__kmpXss=1">',
      ].join("\n"),
    });
    host().appendChild(textCard.el);

    out.katexCount = textCard.el.querySelectorAll(".katex").length;
    out.katexDisplayCount = textCard.el.querySelectorAll(".katex-display").length;
    out.katexInCode = textCard.el.querySelectorAll("pre .katex, code .katex").length;
    // html:false 的两条外部证据：没有真 <img> 元素、且载荷以转义文本形式仍可见。
    out.rawImgCreated = textCard.el.querySelector("img") !== null;
    out.rawHtmlEscaped = (textCard.el.textContent ?? "").includes("<img");
    out.textCardHasButton = textCard.el.querySelector(`.${LATEX_BTN_CLASS}`) !== null;

    // ② 图片公式卡：**必须**带「转为 LaTeX」按钮且可点（S5-3）。
    //    探针**不点**按钮 —— 点击会真的走一次转换命令，那是 S5-4 的活，另测。
    const imgCard = new ExplainCard({
      title: "图片公式探针",
      unitKind: "image-formula",
      imagePath: "",
      bodyMd: "这张图里是一段公式。",
    });
    host().appendChild(imgCard.el);
    out.imageCardHasButton = imgCard.hasLatexButton;
    out.imageCardButtonEnabled = imgCard.latexButtonEnabled;
  } catch (e) {
    out.error = errText(e);
  }
  return out;
}

/**
 * ★ `sanitizeHtml` **行为**探针（`render/flow.ts`）—— 此前**零行为覆盖**。
 *
 * ── 为什么这条边界必须有**行为**覆盖（而不只是判据里的「字面量在不在」）─────
 * `sanitizeHtml` 是**用户从网络带来的 HTML 进入 DOM 前的最后一道关**，
 * 而 CSP 是 `script-src 'self' 'unsafe-inline'` ⇒ 注入的 `<script>` **真的会执行**
 * （该文件自己的注释写着这一点）。判据能证明「`DROP_TAGS` 里有 `FORM`」，
 * **证明不了「喂进去一个 `<form>` 它真的不见了」**——这是两件事（D50 的主面）。
 *
 * ── 为什么用**重新解析后的结构**断，而不是「输出里有没有这个串」────────────
 * ⭐ 实测（真 Chrome + 生产 `flow.ts` 本体，25 条载荷）：
 *   喂 `<scr<script>ipt>alert(1)</script>`，输出是
 *   `<scr<script>ipt&gt;window.__pwned=1</scr<script>`
 *   —— **字面上仍然含 `<script`**，但**重新解析后是 0 个 script 元素**
 *   （净化器走的是 `body.innerHTML` 往返，文本里的 `<` 被转义成 `&lt;`）。
 * ⇒ 若按「输出里含不含 `script`」来断，这条会**误红**，而且红得很有道理。
 * ⇒ 所以一律「**净化 → 重新解析 → 数结构**」。
 *
 * ── 为什么这份危险清单**不复用** `flow.ts` 的 `DROP_TAGS` ────────────────────
 * 复用的话，产品把某一项从清单里删掉时**探针也跟着删** ⇒ 判据当场失效。
 * 两份清单各写各的，删一边才会红。**（这一条是被「判据自证」逼出来的，不是预防性设计。）**
 */
const SANITIZE_DANGER_TAGS = [
  "SCRIPT",
  "STYLE",
  "LINK",
  "IFRAME",
  "OBJECT",
  "EMBED",
  "BASE",
  "META",
  "FORM",
];

/** 25 条载荷：`tag_*` 九条**每个危险标签一条**（Rust 侧按名字点名，缺一条即红）；
 *  末七条是 2026-11-24 评审 S3 点名、旧实现全部漏过的向量（`srcdoc`/`formaction`/
 *  `srcset`/`data:` 协议/SVG 两种形态/大写 `ON*`）。 */
const SANITIZE_CASES: [string, string][] = [
  ["tag_script", "<p>ok</p><script>window.__pwned=1</script>"],
  ["tag_style", "<style>body{display:none}</style><p>t</p>"],
  ["tag_link", '<link rel="stylesheet" href="https://evil.example/x.css">'],
  ["tag_iframe", '<iframe src="https://evil.example/"></iframe>'],
  ["tag_object", '<object data="x.swf"></object>'],
  ["tag_embed", '<embed src="x.swf">'],
  ["tag_base", '<base href="https://evil.example/">'],
  ["tag_meta", '<meta http-equiv="refresh" content="0;url=https://evil.example/">'],
  ["tag_form", '<form action="https://evil.example/"><input name="a"></form>'],
  ["on_error", '<img src="x" onerror="window.__pwned=1">'],
  ["on_click", '<div onclick="window.__pwned=1">t</div>'],
  // ⚠ 混淆形态：属性值里塞**制表符 + 大小写混合**。净化器先
  //   `replace(/\s+/g,"")` 再 `toLowerCase()`，所以这一条真的会被清掉。
  ["jsurl_href_obfusc", '<a href="  JaVa\tScRiPt:alert(1)">c</a>'],
  ["jsurl_href", '<a href="javascript:alert(1)">c</a>'],
  ["jsurl_src", '<img src="javascript:alert(1)">'],
  ["jsurl_xlink", '<svg><a xlink:href="javascript:alert(1)"><text>x</text></a></svg>'],
  // 经典正则净化绕过：`<scr<script>ipt>`。DOMParser 解析 + innerHTML 往返之后失效。
  ["split_script", "<scr<script>ipt>window.__pwned=1</script>"],
  ["nested_script", "<div><span><script>window.__pwned=1</script></span></div>"],
  // ★ 2026-11-24（代码评审 S3）：旧实现只删 `javascript:` 黑名单，以下七条全部漏过。
  ["srcdoc", '<iframe srcdoc="<script>window.__pwned=1<\/script>"></iframe>'],
  ["formaction", '<button formaction="javascript:alert(1)">x</button>'],
  ["srcset", '<img srcset="x.png 1x, javascript:alert(1) 2x" src="a.png">'],
  ["data_href", '<a href="data:text/html,<b>x</b>">c</a>'],
  ["svg_script", "<svg><script>window.__pwned=1<\/script></svg>"],
  ["svg_foreign", '<svg><foreignObject><iframe src="https://evil.example/"></iframe></foreignObject></svg>'],
  ["on_upper", '<div ONCLICK="window.__pwned=1">t</div>'],
  // ⚠ 良性对照：**必须留着**，否则「全删了」也能满足「残余为 0」⇒ 假绿。
  ["benign", '<p>hello <b>world</b></p><a href="https://example.com">L</a><img alt="cap" src="a.png">'],
];

/** 净化**之后**重新解析，数还剩多少危险结构。 */
function scanSanitized(html: string): { tags: number; handlers: number; jsUrls: number } {
  const doc = new DOMParser().parseFromString(html, "text/html");
  let tags = 0;
  let handlers = 0;
  let jsUrls = 0;
  for (const el of Array.from(doc.body.querySelectorAll("*"))) {
    if (SANITIZE_DANGER_TAGS.includes(el.tagName)) tags += 1;
    for (const a of Array.from(el.attributes)) {
      const n = a.name.toLowerCase();
      if (n.startsWith("on")) handlers += 1;
      if (
        (n === "href" || n === "src" || n === "xlink:href") &&
        a.value.replace(/\s+/g, "").toLowerCase().startsWith("javascript:")
      ) {
        jsUrls += 1;
      }
    }
  }
  return { tags, handlers, jsUrls };
}

/**
 * 跑一遍全部载荷，**只回填事实**，判定在 Rust（与本文件既有分工一致）。
 *
 * ⚠ 期望值不是我猜的：25 条载荷在**真 Chrome**里跑**生产 `flow.ts` 本体**实测得到
 *   （`vite` 打包真源 → `--headless=new --dump-dom`），
 *   实测 `25/25` 残余 `0/0/0`、全部幂等、良性保留 `P,B,A,IMG` + 文本 `hello worldL`；
 *   另加两条对照：`img[src]=data:image/png` **必须保留**（页图内联靠它）、
 *   `<font><marquee>` **必须保住正文**（不整块删，只展开）。
 */
function probeSanitize(): Record<string, unknown> {
  const out: Record<string, unknown> = { ready: false, caseCount: 0, caseNames: [] as string[] };
  const dirty: string[] = [];
  const nonIdem: string[] = [];
  let tags = 0;
  let handlers = 0;
  let jsUrls = 0;
  try {
    out.ready = true;
    out.caseCount = SANITIZE_CASES.length;
    out.caseNames = SANITIZE_CASES.map((c) => c[0]);
    for (const [name, src] of SANITIZE_CASES) {
      const clean = sanitizeHtml(src);
      const r = scanSanitized(clean);
      tags += r.tags;
      handlers += r.handlers;
      jsUrls += r.jsUrls;
      if (r.tags + r.handlers + r.jsUrls > 0) {
        dirty.push(`${name}(${r.tags}/${r.handlers}/${r.jsUrls})`);
      }
      // 幂等：再净一次应当逐字不变。不变才说明「删干净了」而不是「删到一半还在动」。
      if (sanitizeHtml(clean) !== clean) nonIdem.push(name);
      if (name === "benign") {
        const d = new DOMParser().parseFromString(clean, "text/html");
        out.benignTags = Array.from(d.body.querySelectorAll("*"))
          .map((e) => e.tagName)
          .join(",");
        out.benignText = d.body.textContent ?? "";
      }
    }
    out.residualTags = tags;
    out.residualHandlers = handlers;
    out.residualJsUrls = jsUrls;
    out.dirtyCases = dirty;
    out.nonIdempotent = nonIdem;
  } catch (e) {
    out.error = errText(e);
  }
  return out;
}

/** 轮询等待（点击出卡是异步的：`openCard` 要 await 一次 IPC）。 */
function waitFor(pred: () => boolean, ms = 8000): Promise<boolean> {
  return new Promise((resolve) => {
    const t0 = Date.now();
    const tick = () => {
      if (pred()) return resolve(true);
      if (Date.now() - t0 > ms) return resolve(false);
      setTimeout(tick, 50);
    };
    tick();
  });
}

/**
 * 找出 `root` 里**最宽**的几个后代（`scrollWidth` 降序）。
 *
 * 为什么需要它：`reader_no_overflow` 失败时只回填了 `1121 > 576` 两个数字，
 * 排查时无从下手（可能是 PDF 页、`<pre>`、长表格、也可能是叠加层自己撑的）。
 *
 * 为什么是"前 5 个"而不是"最宽的那一个"：溢出链上**每一层都等于最终宽度**
 * （父容器 `overflow: visible` 时 `scrollWidth` 会把子元素的溢出算进来），
 * 只取一个会永远命中祖先（`.reader__doc-scroll`），看不到真正的源头。
 * 取一串才能看出"从哪一层开始变宽"。
 */
function widestIn(root: HTMLElement): Record<string, unknown>[] {
  const all = Array.from(root.querySelectorAll<HTMLElement>("*"));
  const measured = all.map((el) => {
    let depth = 0;
    let cur: Node | null = el;
    while (cur && cur !== root) {
      depth += 1;
      cur = cur.parentNode;
    }
    return {
      tag: el.tagName.toLowerCase(),
      cls: String(el.className ?? "").slice(0, 60),
      scrollWidth: el.scrollWidth,
      offsetWidth: el.offsetWidth,
      depth,
    };
  });
  measured.sort((a, b) => b.scrollWidth - a.scrollWidth || b.depth - a.depth);
  return measured.slice(0, 5);
}

/**
 * 卡片探针：量**书里点开的那张卡**是不是卡片区那张卡（2026-11-18「一模一样」批次）。
 *
 * ── 判据换了，因为卡换了 ──────────────────────────────────────────────
 * 旧的简化卡（`.study-card`：首屏一句 + 展开详解 + 依据按钮 + 自己的追问框）已从
 * 读书页删除。现在书里点开的就是卡片区那张详情卡（`.detail-panel`）。
 * 于是"三段式在不在""展开按钮点了有没有用""依据能不能跳回原文"这三件事**机制不存在了**，
 * 继续断它们只会恒红。取而代之断的是**新契约**（/m04984）：
 *   ① 卡是卡片区那一套（`.detail-panel`）—— 不是别的卡；
 *   ② 书里**没有**「展开详解」、**没有**「依据」跳回（master 明确「不留」）；
 *   ③ 但有「编辑」与「追问」—— 这两件正是 master 要的"一模一样"；
 *   ④ 正文非空、类型标签在、制作时间在。
 *
 * ── 为什么不点「追问」 ────────────────────────────────────────────────
 * 追问会真的走一次模型调用（联网），违反硬约束 6。这里只回填"入口在不在"。
 * 追问**产物**的形态由离线 G2 单测守。
 *
 * ── 为什么不点「编辑」再存 ────────────────────────────────────────────
 * 保存会改写用户记忆库里的 `.md`。自检不碰真卡：这里只断"按钮在且可点"。
 */
async function probeCard(reader: Reader, docFormat: string): Promise<Record<string, unknown>> {
  const out: Record<string, unknown> = {};
  out.docFormat = docFormat;
  const items = reader.floatEl?.querySelectorAll<HTMLElement>(".reader__card-item") ?? [];
  const item = items.length > 0 ? items[items.length - 1] : null;
  // 书里那张卡的根：卡片区同一套 `.detail-panel`。
  const card = item?.querySelector<HTMLElement>(".detail-panel") ?? null;
  if (!card) {
    out.error = "没有卡片（点击未出卡，或出来的不是卡片区那一套 .detail-panel）";
    return out;
  }
  out.code = reader.lastCard?.code ?? "";
  out.usesSharedCard = true;
  out.titleText = (card.querySelector(".detail-panel__title")?.textContent ?? "").trim();
  out.leadText = (card.querySelector(".detail-panel__lead")?.textContent ?? "").trim();
  out.bodyTextLen = (card.querySelector(".detail-panel__body-text")?.textContent ?? "").trim().length;
  out.hasKindBadge = card.querySelector(".detail-panel__kind") !== null;
  out.hasStamp = card.querySelector(".detail-panel__stamp") !== null;
  // ③ 要有的：编辑与追问。
  out.hasEditBtn = card.querySelector(".detail-panel__edit-btn") !== null;
  out.hasAskInput = card.querySelector(".detail-panel__ask-input") !== null;
  out.hasAskBtn = card.querySelector(".detail-panel__ask-btn") !== null;
  // ② 不该有的：旧简化卡的两件。
  //   断"没有"只能靠**整张卡里**搜这两个类名 —— 别只搜 `.study-card`，
  //   那样"卡换成 detail-panel 但里面偷偷留了个展开按钮"会假绿。
  out.hasExpandButton = card.querySelector(".study-card__expand") !== null;
  out.hasCiteBtn = card.querySelector(".study-card__cite") !== null;
  out.hasOldCardBox = card.querySelector(".study-card") !== null;
  // 点「编辑」→ 标题变成输入框（只验这一步，不保存：保存会改用户真卡）。
  const editBtn = card.querySelector<HTMLButtonElement>(".detail-panel__edit-btn");
  out.editEntered = false;
  if (editBtn) {
    editBtn.click();
    const ti = card.querySelector<HTMLInputElement>(".detail-panel__title-input");
    out.editEntered = ti !== null && !ti.hidden;
    // 立刻退出编辑态，别把浮层留在编辑中（会影响后面的探针与收尾）。
    //
    // ⚠ 2026-12-07 · i18n：两颗按钮**共用同一个 class**（`detail-panel__edit-btn`），
    //   原来靠 `textContent === "取消"` 区分 —— 那是拿中文字面量当判据，
    //   英文界面（`Cancel`）/日语（`キャンセル`）下 `find()` 直接返回 undefined，
    //   于是 `editCancelled` 恒 false ⇒ 自检假红，而且**取消动作根本没执行**
    //   ⇒ 会把"浮层还停在编辑态"污染到后面的探针。
    //   改成拿字典里同一个 key（`CardDetail.ts:457` 渲染用的就是它）。
    const cancelText = t("carddetail.mountCardContent.09").trim();
    const cancelBtn = [...card.querySelectorAll<HTMLButtonElement>(".detail-panel__edit-btn")]
      .find((b) => (b.textContent ?? "").trim() === cancelText);
    cancelBtn?.click();
    out.editCancelled = !!(cancelBtn && !(card.querySelector<HTMLInputElement>(".detail-panel__title-input")?.hidden ?? false));
  }
  return out;
}

/** 两条笔迹逐字段相等（含 `width` 与每个点）—— 判据 `annot_persist_roundtrip` 的比对基。 */
function strokesEqual(a: Stroke[], b: Stroke[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const x = a[i];
    const y = b[i];
    if (
      x.id !== y.id ||
      x.tool !== y.tool ||
      x.color !== y.color ||
      x.width !== y.width ||
      x.points.length !== y.points.length
    ) {
      return false;
    }
    for (let k = 0; k < x.points.length; k += 1) {
      if (x.points[k][0] !== y.points[k][0] || x.points[k][1] !== y.points[k][1]) return false;
    }
  }
  return true;
}

/**
 * 重构步骤 3 · 手写批注探针（回填事实，判定在 Rust）。
 *
 * ── 为什么走**真命令** + **真组件** ──────────────────────────────────
 *   · ① / ② / ③ 直接调 `studyAnnotLoad` 再和内存态逐字段比 —— 若 `flush` 里
 *     没真的走 `studyAnnotSave`，读回的是空模板 ⇒ 断言当场红（测的是落盘，不是内存）。
 *   · ④ / ⑤ 查的是 **Readader 真挂出来的那张 canvas**（不是探针自造的），
 *     否则"生产层忘了挂"时探针照样绿（与批7 文件头同一条纪律）。
 *
 * ── 为什么 ④ 要"拆掉再量一次" ────────────────────────────────────────
 * 「批注层不得产生文本节点」是一条**结构**约束。只断"画布 textContent 为空"不够 ——
 * 那对一个"往 canvas 里塞文本"的实现也成立（`canvas.textContent` 一赋值就有）。
 * 于是量两次：`doc.textContent.length` 在层存在时 = 拆掉 ink canvas 之后，
 * 说明**批注层对容器文本的贡献恰好是 0**。给它塞一个文本节点即红。
 */
async function probeAnnot(docPath: string, reader: Reader): Promise<Record<string, unknown>> {
  const out: Record<string, unknown> = {};
  const PAGE = 1;
  const line = (y: number): [number, number][] => [
    [0.1, y],
    [0.5, y],
  ];
  try {
    const store = new AnnotStore(docPath);

    // ── ① 往返一致：写 3 条 → 落盘 → 读回逐字段相等（含 width）──
    await store.resetPage(PAGE);
    await store.addStroke(PAGE, line(0.1), { width: 0.005 });
    await store.addStroke(PAGE, line(0.3), { width: 0.006 });
    await store.addStroke(PAGE, line(0.5), { width: 0.007 });
    out.rtAdded = store.strokes(PAGE).length;
    const raw = await studyAnnotLoad(docPath, PAGE);
    const loaded = JSON.parse(raw) as AnnotPage;
    out.rtLoaded = loaded.strokes.length;
    out.docKey = loaded.docKey;
    out.rtDeepEqual = strokesEqual(loaded.strokes, store.strokes(PAGE));
    out.rtWidths = loaded.strokes.map((s) => s.width);

    // ── ② 撤销：加 3 条 → 撤销 1 次 → 剩 2 条且**末条消失**（落盘也是 2 条）──
    await store.resetPage(PAGE);
    await store.addStroke(PAGE, line(0.1));
    await store.addStroke(PAGE, line(0.3));
    const lastId = await store.addStroke(PAGE, line(0.5));
    out.undoBefore = store.strokes(PAGE).length;
    const undone = await store.undo();
    const after = store.strokes(PAGE);
    out.undoApplied = undone;
    out.undoAfter = after.length;
    out.undoLastGone = !after.some((s) => s.id === lastId);
    const raw2 = JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage;
    out.undoPersisted = raw2.strokes.length;

    // ── ③ 橡皮：命中第 2 条 → 该条从**落盘 JSON** 里消失，另两条还在 ──
    // 几何注意：这条线只有 2 个顶点（1 段），而落点正好压在这段上，
    // ⇒ 整段被抹掉 ⇒ 这一条**整条消失**。这是挖段算法在"两点线"上的必然结果，
    // 不是"退回老实现"：见 ③b 用多点线证明只挖中间。
    await store.resetPage(PAGE);
    await store.addStroke(PAGE, line(0.1));
    const midId = await store.addStroke(PAGE, line(0.3));
    await store.addStroke(PAGE, line(0.5));
    const erased = await store.eraseAt(PAGE, 0.3, 0.3, 0.02);
    out.eraserTargetId = midId;
    out.eraserChanged = erased.changed;
    out.eraserCarved = erased.carved;
    out.eraserRemovedPoints = erased.removedPoints;
    const raw3 = JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage;
    out.eraserPersistedIds = raw3.strokes.map((s) => s.id);
    out.eraserGone = !raw3.strokes.some((s) => s.id === midId);
    out.eraserKeptOthers = raw3.strokes.length === 2;

    // ── ③b 橡皮挖段：一条 5 顶点的长线，压住正中间 ⇒ 只去掉中间那一段，
    //        两头各留一段（**这才是"擦多少去多少"**）。
    // 能红：`eraseAt` 退回"命中就整条删"⇒ `eraserCarvePieces` 变成 0（整条没了）；
    //
    // 若 `piecesFor` 判据写成"点"而不是"段" ⇒ 保留段里会多出擦除半径边上的悬空短点。
    await store.resetPage(PAGE);
    const long: [number, number][] = [
      [0.1, 0.7],
      [0.2, 0.7],
      [0.3, 0.7],
      [0.4, 0.7],
      [0.5, 0.7],
    ];
    const longId = await store.addStroke(PAGE, long, { width: 0.005 });
    const carve = await store.eraseAt(PAGE, 0.3, 0.7, 0.02);
    const raw4 = JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage;
    out.eraserCarveId = longId;
    out.eraserCarveChanged = carve.changed;
    out.eraserCarvePieces = raw4.strokes.length;
    out.eraserCarveKeptFirstId = raw4.strokes[0]?.id === longId;
    out.eraserCarveTotalPoints = raw4.strokes.reduce((a, s) => a + s.points.length, 0);
    out.eraserCarveRemovedPoints = carve.removedPoints;
    // 两段都不许跨过被擦的区域：左段最大 x ≤ 0.2、右段最小 x ≥ 0.4。
    // ⚠ 不能用 `points.at(-1)`：本项目的 TS lib 目标是 ES2020，`.at` 不在其中。
    const leftPts = raw4.strokes[0]?.points ?? [];
    out.eraserCarveLeftMaxX =
      leftPts.length > 0 ? leftPts[leftPts.length - 1][0] : -1;
    out.eraserCarveRightMinX = raw4.strokes[1]?.points?.[0]?.[0] ?? -1;
    // 两段的 id 必须不同（同一页两条笔迹同 id 会让"按 id 找一条"全线认错）。
    out.eraserCarveDistinctIds =
      raw4.strokes.length === 2 && raw4.strokes[0].id !== raw4.strokes[1].id;

    // ── ④ / ⑤ 批注层本体（查 Reader 真挂出来的 canvas）──
    const doc = reader.docEl ?? reader.el.querySelector<HTMLElement>(".study-doc");
    if (doc) {
      const ink = Array.from(doc.querySelectorAll<HTMLCanvasElement>(`.${INK_CANVAS_CLASS}`));
      out.inkCanvasCount = ink.length;
      out.inkCanvasClass = ink[0]?.className ?? "";
      const pageCanvas = doc.querySelector<HTMLCanvasElement>(".study-doc__canvas");
      out.pageCanvasClass = pageCanvas?.className ?? "";
      out.pageCanvasCount = doc.querySelectorAll(".study-doc__canvas").length;
      // 铁律②的**主断言**：两个类名集合必须不相交（同一张 canvas 不许同时属于两边）。
      // 它不依赖"页像素 canvas 是否存在" —— 那份依赖是 flaky 的来源，见 mod.rs 注释。
      out.canvasClassOverlap = ink.filter((c) =>
        c.classList.contains("study-doc__canvas"),
      ).length;
      out.foreignCanvasClasses = Array.from(doc.querySelectorAll<HTMLCanvasElement>("canvas"))
        .filter(
          (c) => c.className !== INK_CANVAS_CLASS && c.className !== "study-doc__canvas",
        )
        .map((c) => c.className);

      // 铁律①：批注层对容器文本的贡献必须为 0 —— 量两次（层在 / 层拆）。
      out.docTextLen = (doc.textContent ?? "").length;
      out.inkSubtreeTextLen = ink.reduce((a, c) => a + (c.textContent ?? "").length, 0);
      out.inkChildNodeCount = ink.reduce((a, c) => a + c.childNodes.length, 0);
      const detached = ink.map((c) => {
        const p = c.parentNode;
        p?.removeChild(c);
        return [p, c] as [Node | null, HTMLCanvasElement];
      });
      out.docTextLenAfterRemovingInk = (doc.textContent ?? "").length;
      for (const [p, c] of detached) if (p) p.appendChild(c);
    } else {
      out.error = "取不到文档容器（无法探批注层）";
    }

    // ── ④ A 系列 9a：「删除圈选」——只删圈、不碰卡片、且**入撤销栈** ────────
    // 四件事各自可证伪：`removeLasso` 改成空实现 ⇒ rmGone 假；忘了 `snapshot`
    // ⇒ rmUndoBack 假；删完没落盘 ⇒ rmPersisted 不为 0；id 已不在还返回 true
    // ⇒ rmSecond 为真。（"卡片文件仍在"这一条留到 9d —— 那时才有真卡的 code 可用。）
    await store.resetPage(PAGE);
    const sqPoly: [number, number][] = [
      [0.2, 0.2],
      [0.6, 0.2],
      [0.6, 0.6],
      [0.2, 0.6],
    ];
    const rmId = await store.addLasso(PAGE, sqPoly);
    await store.setLassoCard(PAGE, rmId, "anchor-9a", "code-9a");
    out.rmBefore = store.lassos(PAGE).length;
    out.rmApplied = await store.removeLasso(PAGE, rmId);
    out.rmAfter = store.lassos(PAGE).length;
    out.rmGone = !store.lassos(PAGE).some((l) => l.id === rmId);
    out.rmPersisted = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
    // ⚠ `rmSecond` 必须在 `undo` **之前**测：`undo` 会把圈**恢复**回来（那正是下一句要证的），
    //   而"对已不在的 id 再删"要求圈**真的不在**。实测踩过：放在 undo 之后 ⇒ 圈已经回来了
    //   ⇒ 删除成功 ⇒ 恒返回 true ⇒ 判据假红（而它是 5 轮稳定红，说明判据确定、是期望值错了）。
    out.rmSecond = await store.removeLasso(PAGE, rmId);
    out.rmUndoApplied = await store.undo();
    out.rmUndoBack = store.lassos(PAGE).some((l) => l.id === rmId);
  } catch (e) {
    out.error = errText(e);
  }
  return out;
}

/**
 * 正文**内容**宽度（2026-10-22 起**已无判据使用**，保留仅作诊断工具）。
 *
 * 它当年是「宽度锁死」判据唯一的观测面：同一份 md 在右栏与抽屉两种形态下
 * `.reader__doc` 的宽度必须相同（手写/套索坐标是**容器内比例**，宽度一变笔迹就错位）。
 * 右栏与抽屉都删除之后，「宽度锁死」这个不变量本身不再成立（正文现在就该随窗口变），
 * 所以 `html_layout_width_is_locked` 判据已删。函数留着是因为它仍是"正文现在多宽"
 * 最直接的量法，排查排版问题时若要用到不必重新写 —— 但**没有任何断言依赖它**。
 *
 * ⚠ 若 lint 报未使用，说明真的没人用了：那时删掉即可，不要为了留它而加断言。
 */
function docContentWidth(reader: Reader): number {
  const el = reader.docEl;
  if (!el) return 0;
  return Math.round(el.getBoundingClientRect().width);
}
void docContentWidth;

/**
 * 某个页盒的**页号**（批注按页号落盘）。
 *
 * 阶段 1B 之后 docx 也是多页的：图可能落在第 2 页上。探针若还把批注页号写死成 1，
 * 就会出现「圈画在第 2 页、却去读第 1 页」⇒ `lassoCount(1) === 0` ⇒ 假红。
 * 拿不到 `data-page` 时退回 `HTML_DOC_PAGE`（连续流文档的老语义）。
 */
function pageNoOf(pageEl: HTMLElement): number {
  const n = Number.parseInt(pageEl.dataset.page ?? "", 10);
  return Number.isFinite(n) && n > 0 ? n : HTML_DOC_PAGE;
}

/**
 * 元素外接矩形 → **文档容器内比例**多边形（四角，外扩 `pad` 个屏幕 px）。
 *
 * 为什么用元素矩形而不是手写死坐标：探针要圈的是"那一个 `.katex` / 那一张 `<img>`"，
 * 它的位置由渲染结果决定（换了夹具或改了排版就变）。按几何现算才不会"探针圈歪了
 * 而判据看起来像产品坏了"。外扩 `pad` 是为了让四角稳稳落在元素外沿之外。
 */
function rectPolygon(root: HTMLElement, el: Element, pad: number): [number, number][] {
  const dr = root.getBoundingClientRect();
  const r = el.getBoundingClientRect();
  const w = dr.width || 1;
  const h = dr.height || 1;
  const nx = (v: number): number => Math.min(1, Math.max(0, (v - dr.left) / w));
  const ny = (v: number): number => Math.min(1, Math.max(0, (v - dr.top) / h));
  return [
    [nx(r.left - pad), ny(r.top - pad)],
    [nx(r.right + pad), ny(r.top - pad)],
    [nx(r.right + pad), ny(r.bottom + pad)],
    [nx(r.left - pad), ny(r.bottom + pad)],
  ];
}

/**
 * 2026-11-18 ·「书内痕迹」探针的**取景器**：找一段**纯文字段落**当痕迹落点。
 *
 * ── 为什么不再有"合成画圈"（`dispatchLasso` 已删）────────────────────────
 * master 拍板「彻底删」掉书里自己画圈出卡那条路线（`Reader.openLassoCard` 整链），
 * 书里的痕迹从此只由**全局圈选**（默认 Alt+1）写入。所以探针也**不能**再派发
 * `pointerdown/move/up` 去"画"一个圈 —— 那会走到一个已经不存在的入口（假绿或崩）。
 *
 * 取而代之：探针自己把痕迹**写进批注侧车**（`studyAnnotSave`，与生产同一条命令），
 * 再开一个阅读页把它读出来 —— 这正好等于用户"上次圈过、这次打开书"的场景。
 *
 * ── 为什么取"纯文字段落" ────────────────────────────────────────────────
 * 痕迹要挂一张**真实存在**的卡（`cardCode`），而卡是探针用生产同一条命令
 * `studyRegionExplain(htmlText=…)` 现造的。文字载荷最稳：不用渲染位图、不用等
 * 视觉通道；同一段文字重复 explain 会互相绞卡（`region_stub_active` 的预清理），
 * 所以三条痕迹**各用不同的段落**（见 `used` 去重）。
 */
function textTraceTarget(
  reader: Reader,
  used?: Set<string>,
): {
  pageEl: HTMLElement;
  canvas: HTMLCanvasElement;
  blockEl: HTMLElement;
  page: number;
  poly: [number, number][];
  text: string;
} | null {
  const docEl = reader.docEl ?? reader.el.querySelector<HTMLElement>(".study-doc");
  if (!docEl) return null;
  const pages = Array.from(docEl.querySelectorAll<HTMLElement>(".study-doc__page"));
  const hosts = pages.length > 0 ? pages : [docEl];
  for (const pageEl of hosts) {
    const canvas = pageEl.querySelector<HTMLCanvasElement>(`.${INK_CANVAS_CLASS}`);
    if (!canvas) continue;
    const pr = pageEl.getBoundingClientRect();
    if (pr.width <= 0 || pr.height <= 0) continue;
    const blocks = Array.from(
      pageEl.querySelectorAll<HTMLElement>("p, li, td, th, h1, h2, h3, h4, h5, h6"),
    );
    for (const el of blocks) {
      if (el.querySelector("img, svg, .katex")) continue;
      const text = (el.textContent ?? "").replace(/\s+/g, " ").trim();
      if (text.length < 8) continue;
      // 三条痕迹必须落在**不同段落**上：同段文字重复 explain 会触发后端"同 anchor
      // 预清理"，把上一条的卡文件绞没（实测 CARD_FILE_NOT_FOUND）。
      if (used?.has(text)) continue;
      const r = el.getBoundingClientRect();
      if (r.width < 24 || r.height < 6) continue;
      if (r.top < pr.top - 2 || r.bottom > pr.bottom + 2) continue;
      if (r.left < pr.left - 2 || r.right > pr.right + 2) continue;
      return {
        pageEl,
        canvas,
        blockEl: el,
        page: pageNoOf(pageEl),
        poly: rectPolygon(pageEl, el, 4),
        text,
      };
    }
  }
  return null;
}

/**
 * 多边形 → 页内比例的 bbox（`{x,y,w,h}`，都归一化到 [0,1]）。
 *
 * 用途：把"圈住的那一块"换算成后端要的像素矩形（`studyRegionExplain` 的
 * `x/y/w/h` 是**页内像素**，不是比例）。
 */
function polyBBox(poly: [number, number][]): { x: number; y: number; w: number; h: number } {
  let minX = 1;
  let maxX = 0;
  let minY = 1;
  let maxY = 0;
  for (const p of poly) {
    minX = Math.min(minX, p[0]);
    maxX = Math.max(maxX, p[0]);
    minY = Math.min(minY, p[1]);
    maxY = Math.max(maxY, p[1]);
  }
  return { x: minX, y: minY, w: Math.max(0, maxX - minX), h: Math.max(0, maxY - minY) };
}

/**
 * 多边形 → 一个**落在它里面**的屏幕点（取 bbox 中心）。
 *
 * ⚠ 用途是"点一下这条痕迹"，所以点必须真的落在多边形内、且离边线足够远 ——
 * `pickLassoAt` 带容差，边线附近也能命中，但中心最稳（四条边都远）。
 */
function polyCenterClient(
  pageEl: HTMLElement,
  poly: [number, number][],
): { x: number; y: number } {
  const r = pageEl.getBoundingClientRect();
  let minX = 1;
  let maxX = 0;
  let minY = 1;
  let maxY = 0;
  for (const p of poly) {
    minX = Math.min(minX, p[0]);
    maxX = Math.max(maxX, p[0]);
    minY = Math.min(minY, p[1]);
    maxY = Math.max(maxY, p[1]);
  }
  return {
    x: r.left + ((minX + maxX) / 2) * r.width,
    y: r.top + ((minY + maxY) / 2) * r.height,
  };
}

/**
 * 把某条痕迹所在的那张纸**滚进视口**，再算出该点它的屏幕坐标。
 *
 * ── 为什么必须先滚 ──────────────────────────────────────────────────────
 * 痕迹可能落在文档很后面的一页上（探针的三条痕迹各在不同段落，自然也可能
 * 不在同一页）。`polyCenterClient` 直接用 `getBoundingClientRect()` 换算，
 * 页在视口外时会得到一个**离谱的坐标**（实测 top=17623、left=-19988）——
 * 然后把"点击点"派发到屏幕外。
 *
 * ⚠ 这种情况不是"断言太严"，而是**探针走了用户走不到的路**：用户只能点
 * 他看得见的那一页。所以先 `scrollIntoView` 让它真的可见，再取坐标；
 * 顺便把滚动容器横向归零（被别处 `scrollIntoView` 带偏过 ⇒ 整页会跑到
 * 视口左边外面，实测 `scrollLeft` 非 0 时 left 直接是 -19988）。
 */
async function pagePointInView(
  pageEl: HTMLElement,
  poly: [number, number][],
): Promise<{ x: number; y: number; scrolled: boolean }> {
  // ★ 真正的滚动容器是 `#app-content`（`.reader__doc-scroll` 是 `overflow-y: clip`
  //   且 `overflow-x: visible`，它自己不发 scroll 事件、也滚不动，见 styles.css 那段
  //   长注释）。选错容器 ⇒ 归零无效，整页仍会跑到视口外面。
  const scroller =
    pageEl.closest<HTMLElement>("#app-content") ??
    document.getElementById("app-content") ??
    null;
  const moved =
    scroller != null && (scroller.scrollLeft !== 0 || scroller.scrollTop !== 0);
  if (scroller) {
    // 横向归零：只要横向偏了，整页就会在视口左边外面（点不到、也看不见）
    scroller.scrollLeft = 0;
  }
  pageEl.scrollIntoView({ block: "center", inline: "nearest" });
  await delay(120);
  if (scroller) scroller.scrollLeft = 0;
  await delay(40);
  const p = polyCenterClient(pageEl, poly);
  return { x: p.x, y: p.y, scrolled: moved };
}

/**
 * 派发一次**右键**（`contextmenu`），走 `Reader.regionContextHandler` 那条真实路径。
 *
 * ── 为什么用 `contextmenu` 而不是 `pointerdown` ──────────────────────────
 * 产品里"删除圈选"挂在右键上（`document.addEventListener('contextmenu', …)`）。
 * 探针若直接调 `showContextMenu`，那么"右键 → 命中 → 弹菜单"这段接线断了也测不出来
 * （假绿）。这里派发**真事件**，让它冒泡到 document。
 *
 * ⚠ 派发目标必须是**画布底下的正文元素**（与 `dispatchDocClick` 同理）：查看态画布是
 * `pointer-events: none`，真实用户的右键落在文字上。
 */
function dispatchContextMenu(el: HTMLElement, x: number, y: number): void {
  el.dispatchEvent(
    new MouseEvent("contextmenu", {
      clientX: x,
      clientY: y,
      bubbles: true,
      cancelable: true,
    }),
  );
}

/**
 * 重构步骤 4 · 套索探针（回填事实，判定在 Rust）。
 *
 * ── 为什么走**合成指针事件**（而不是直接调 `openLassoCard`）──────────────
 * 与 `probeReader` 里"点击必须走真 DOM 事件（`el.click()`）"同一条纪律：
 * 若直接调 `openLassoCard`，那么"指针 → 多边形采集 → 出卡"这一段绑坏了也照样出卡
 * （假绿）。这里派发 `pointerdown/move/up` 到**真挂出来的 canvas** 上，
 * 走的就是用户那条路径（`InkLayer.onPointer*` → `Reader.openLassoCard`）。
 *
 * ── 回填的四块 ────────────────────────────────────────────────────────
 *   `lassoCards{Before,After,Again}` / `lassoGrew` → `lasso_click_explains` / `lasso_same_region_short_circuits`
 *   `lassoCard{Code,ImagePath}`                    → `lasso_click_explains`
 *   `lassoPersisted` / `lassoCardAnchorFilled`     → `lasso_click_explains`（圈子落盘 + 回填）
 */
/**
 * 数一块手写层 canvas 上有多少**画了东西**的像素（2026-11-18 · 圈选永久保留修复）。
 *
 * ── 为什么必须数像素，"看得见"没有别的可断言面 ────────────────────────────
 * 这次修的 bug 是"圈画完就消失了"，而当时**所有**既有判据都是绿的：圈数、落盘、
 * 卡码回填、菜单弹出全对。唯一错的是**屏幕上没有那条线**（实测 1200 → 0）。
 * 只断"数据还在"永远抓不到它 ⇒ 必须有"画面上有像素"这个直接的观测面。
 *
 * ⚠ 采样步长 4：一页 960px 宽、dpr=1 时也有近百万像素，逐点读会把自检拖慢；
 *   圈是 1.2 CSS px 的线，步长 4 仍能稳定采到几千个点（实测圈线 ~1200–1400）。
 */
function countInkPixels(canvas: HTMLCanvasElement): number {
  const ctx = canvas.getContext("2d");
  if (!ctx) return -1;
  const w = canvas.width;
  const h = canvas.height;
  if (w <= 0 || h <= 0) return -1;
  let img: ImageData;
  try {
    img = ctx.getImageData(0, 0, w, h);
  } catch (e) {
    // 被污染的画布（理论上不会：手写层只画矢量，从不贴外部图）⇒ 明确返回 -1 而不是 0，
    // 否则"读不到"会被判成"画布是空的"，两种故障混成一条。
    log(`[selftest] countInkPixels getImageData 失败：${String(e)}`);
    return -1;
  }
  const d = img.data;
  let n = 0;
  for (let i = 3; i < d.length; i += 4 * 4) {
    if (d[i] !== 0) n += 1;
  }
  return n;
}

/**
 * 派发一次**文档级 click**（2026-11-18 · 走用户真实那条路）。
 *
 * ── 为什么不能用 `dispatchTap` 打画布 ─────────────────────────────────────
 * 查看态下画布是 `pointer-events: none`（故意的：不挡选字与滚动）⇒ 真实用户点
 * 圈时事件落在**文字/图片**上，由 `Reader.regionClickHandler`（document 级）
 * 反查坐标。而在探针里对画布派发合成事件会**绕开** `pointer-events`（合成事件
 * 不看命中测试），直接进 `InkLayer.onPointerUp` 那条"套索分支"——那条路**不经过**
 * `showRegions`，于是"显示圈选关掉就点不到"这个 bug 被测成绿（2026-11-14 起
 * 66 条全绿、功能却在真机上死掉，根因就是这一条）。
 * ⇒ 必须把 click 打在**画布底下的正文元素**上，让它冒泡到 document。
 */
function dispatchDocClick(el: HTMLElement, x: number, y: number): void {
  el.dispatchEvent(
    new MouseEvent("click", {
      clientX: x,
      clientY: y,
      bubbles: true,
      cancelable: true,
    }),
  );
}

// ═══════════════════════════════════════════════════════════════════════════
// T28 · 手写层**手势区分**探针（T23 P0#1：多指归属 + `pointerType` 过滤）
// ═══════════════════════════════════════════════════════════════════════════
//
// ── 桌面合成事件能模拟 `pointerType` / 多指吗 ─────────────────────────────
// **能。** `PointerEvent` 构造器的 `pointerType` / `isPrimary` / `pointerId` 三个成员
// 都是可传的。多指 = 换 `pointerId` + 第二根设 `isPrimary: false`。
//
// ⚠ `isPrimary` 的**规范默认值是 `false`** ⇒ 探针里凡是派发 pointerdown 的地方
//   都必须显式传它，否则会被 `ink-layer.ts` 的多指过滤挡掉。
//   本探针开头的"观测臂"（`inkObserved`）把这三个量**如实打印出来**，用来钉死这条假设。

/** 派发**单个**指针事件；T28 要区分的三个量（id / type / primary）全部显式给。 */
function firePointer(
  canvas: HTMLCanvasElement,
  pageEl: HTMLElement,
  spec: { pointerId: number; pointerType: string; isPrimary: boolean },
  type: string,
  p: [number, number],
): void {
  const r = pageEl.getBoundingClientRect();
  canvas.dispatchEvent(
    new PointerEvent(type, {
      bubbles: true,
      cancelable: true,
      clientX: r.left + p[0] * r.width,
      clientY: r.top + p[1] * r.height,
      pointerId: spec.pointerId,
      pointerType: spec.pointerType,
      isPrimary: spec.isPrimary,
    }),
  );
}

/** 合成一次完整的"画一笔"（down → move… → up）。顶点取得够开 ⇒ 每个点都会留下。 */
function dispatchStroke(
  canvas: HTMLCanvasElement,
  pageEl: HTMLElement,
  spec: { pointerId: number; pointerType: string; isPrimary: boolean },
  poly: [number, number][],
): void {
  firePointer(canvas, pageEl, spec, "pointerdown", poly[0]);
  for (let i = 1; i < poly.length; i += 1) firePointer(canvas, pageEl, spec, "pointermove", poly[i]);
  firePointer(canvas, pageEl, spec, "pointerup", poly[poly.length - 1]);
}

/** 读一页的落盘笔迹条数（读不到返回 -1 ⇒ 判据会红，不会假绿）。 */
async function loadStrokeCount(docPath: string, page: number): Promise<number> {
  try {
    const p = JSON.parse(await studyAnnotLoad(docPath, page)) as AnnotPage;
    return p.strokes.length;
  } catch {
    return -1;
  }
}

/** 读最后一笔（探针用）。 */
async function lastStrokeOf(docPath: string, page: number): Promise<Stroke | null> {
  try {
    const p = JSON.parse(await studyAnnotLoad(docPath, page)) as AnnotPage;
    return p.strokes.length > 0 ? p.strokes[p.strokes.length - 1] : null;
  } catch {
    return null;
  }
}

/** 轮询到落盘笔迹数 == `want`（或超时）。返回最终读到的数。 */
async function waitStrokeCount(
  docPath: string,
  page: number,
  want: number,
  ms = 3000,
): Promise<number> {
  const t0 = Date.now();
  let n = await loadStrokeCount(docPath, page);
  while (n !== want && Date.now() - t0 < ms) {
    await delay(150);
    n = await loadStrokeCount(docPath, page);
  }
  return n;
}

/**
 * T28 · 手势区分探针。三个臂，**各自带前置锚点**（防"链路整体挂掉 ⇒ 结果不变恒真"）。
 *
 * ── 为什么用**独立 Reader** ──────────────────────────────────────────────
 * 同 9d / C1 两段：主探针的 `pdfReader` 有自己的面板与模式状态，后面还要接着跑
 * `probeCard`。这里另起一个 Reader、跑完在 `finally` 里**还原侧车磁盘态** ——
 * 侧车按 doc_key 内容寻址，是**跨探针共享**的磁盘状态，不回滚就会污染别人。
 */
async function probeInkGesture(docPath: string): Promise<Record<string, unknown>> {
  const out: Record<string, unknown> = {};
  const PAGE = 1;
  const cell = document.createElement("div");
  cell.className = "study-reader-probe-cell";
  cell.style.width = "960px";
  cell.style.overflow = "hidden";
  host().appendChild(cell);
  const before = await studyAnnotLoad(docPath, PAGE);
  let r: Reader | null = null;
  try {
    r = new Reader(cell, docPath);
    await r.ready;
    // ⚠ T43 第二批：docPath 已随套索探针换成 docx ⇒ 早期 docx 没有页盒，墨迹层挂在
    //   docEl 下；**阶段 1B 起 docx 也是一页一页的纸**，墨迹层挂在**每张纸上**。
    //   因此坐标基准必须是"canvas 所在的那张纸"，不能用 docEl（那是整篇两页的高度，
    //   拿它算比例会把点射到纸外 ⇒ 一笔都落不下来，实测红）。
    const docHostEl = r.docEl ?? r.el.querySelector<HTMLElement>(".study-doc");
    const canvas = docHostEl?.querySelector<HTMLCanvasElement>(`.${INK_CANVAS_CLASS}`) ?? null;
    const pageEl =
      (canvas?.closest?.(".study-doc__page") as HTMLElement | null) ?? docHostEl;
    if (!pageEl || !canvas) {
      out.inkDiag = "取不到首页手写层 canvas";
      return out;
    }

    // ── 观测臂：合成事件里 `pointerType` / `isPrimary` 到底有没有传进去 ──
    const seen: string[] = [];
    const obs = (ev: Event): void => {
      const p = ev as PointerEvent;
      seen.push(`${p.type}:${p.pointerType}:${p.isPrimary ? "P" : "-"}:${p.pointerId}`);
    };
    canvas.addEventListener("pointerdown", obs, true);
    canvas.addEventListener("pointerup", obs, true);

    // 清空本页（`finally` 里整体还原）
    await r.resetAnnot(PAGE);
    out.inkStrokeBase = await waitStrokeCount(docPath, PAGE, 0, 2000);
    r.setInkMode("pen");

    // 顶点间距 0.1 页宽（≈72 CSS px）≫ `THIN_PX=2` ⇒ 每个采样点都留下 ⇒ 点数 = 顶点数。
    const P3: [number, number][] = [
      [0.2, 0.2],
      [0.3, 0.3],
      [0.4, 0.4],
    ];

    // ── ① 单指对照臂（同时是"链路活着"的锚点）──
    dispatchStroke(canvas, pageEl, { pointerId: 11, pointerType: "pen", isPrimary: true }, P3);
    out.inkSingleStrokeCount = await waitStrokeCount(
      docPath,
      PAGE,
      (out.inkStrokeBase as number) + 1,
      3000,
    );
    const single = await lastStrokeOf(docPath, PAGE);
    out.inkSinglePointCount = single ? single.points.length : -1;

    // ── ② 多指：主指针画到一半，**非主指针**插进来 down，主指针继续到抬手 ──
    // 期望：落盘仍是 **1 笔**、点数 **4**（A,B,C,E）、首点仍是**主指针**的 down 点 A。
    // 无守卫时：第二根 down 会重建 `live` ⇒ 只剩 [D,E] 两个点、首点变成 D。
    const P1 = { pointerId: 21, pointerType: "pen", isPrimary: true };
    const P2 = { pointerId: 22, pointerType: "touch", isPrimary: false };
    const A: [number, number] = [0.2, 0.2];
    const B: [number, number] = [0.3, 0.3];
    const C: [number, number] = [0.4, 0.4];
    const E: [number, number] = [0.5, 0.5];
    const D: [number, number] = [0.7, 0.7];
    firePointer(canvas, pageEl, P1, "pointerdown", A);
    firePointer(canvas, pageEl, P1, "pointermove", B);
    firePointer(canvas, pageEl, P1, "pointermove", C);
    firePointer(canvas, pageEl, P2, "pointerdown", D); // ← 非主指针插队（不该改变任何东西）
    firePointer(canvas, pageEl, P1, "pointermove", E);
    firePointer(canvas, pageEl, P1, "pointerup", E);
    out.inkMultiStrokeCount = await waitStrokeCount(
      docPath,
      PAGE,
      (out.inkSingleStrokeCount as number) + 1,
      3000,
    );
    const multi = await lastStrokeOf(docPath, PAGE);
    out.inkMultiPointCount = multi ? multi.points.length : -1;
    out.inkMultiFirstIsPrimaryDown = multi
      ? Math.hypot(multi.points[0][0] - A[0], multi.points[0][1] - A[1]) < 0.02
      : false;

    // ── ③ touch 序列（pen 模式）⇒ 不该落盘；随后补一笔 pen ⇒ **必须 +1** ──
    // 那条 pen 对照臂是**必需的**：没有它，"touch 没落盘"在链路整体挂掉时也成立（恒真）。
    const T = { pointerId: 31, pointerType: "touch", isPrimary: true };
    firePointer(canvas, pageEl, T, "pointerdown", A);
    firePointer(canvas, pageEl, T, "pointermove", B);
    firePointer(canvas, pageEl, T, "pointerup", B);
    await delay(900);
    out.inkTouchStrokeCount = await loadStrokeCount(docPath, PAGE);
    dispatchStroke(canvas, pageEl, { pointerId: 41, pointerType: "pen", isPrimary: true }, P3);
    out.inkPostTouchPenCount = await waitStrokeCount(
      docPath,
      PAGE,
      (out.inkTouchStrokeCount as number) + 1,
      3000,
    );

    out.inkObserved = seen.slice(0, 24).join(" ");
    canvas.removeEventListener("pointerdown", obs, true);
    canvas.removeEventListener("pointerup", obs, true);
  } catch (e) {
    out.inkDiag = errText(e);
  } finally {
    r?.unmount();
    cell.remove();
    try {
      await studyAnnotSave(docPath, PAGE, before);
    } catch (e) {
      out.inkRestoreError = errText(e);
    }
  }
  return out;
}

async function probeLasso(docPath: string, reader: Reader): Promise<Record<string, unknown>> {
  const out: Record<string, unknown> = {};
  // ⚠ 阶段 1B：docx 从"整篇一页"变成"一页一页的纸"，图可能落在第 2 页上。
  //   所以批注页号**不能再写死 1** —— 先取目标图所在的页，再定 PAGE（见下面
  //   `docxImageTarget` 之后那一行赋值）。拿不到页号时才退回 `HTML_DOC_PAGE`。
  let PAGE = HTML_DOC_PAGE;
  try {
    // ── 造场景：把痕迹**写进批注侧车**（与生产同一条 `studyAnnotSave`）──────
    // 书里已经不能自己画圈了（`Reader.openLassoCard` 整链已删），所以探针也不
    // 再派发指针事件去"画"一个圈 —— 那会走进一个不存在的入口。
    // 现在的场景等于用户真实的那条路：**上次用 Alt+1 圈过，这次打开书**。
    const usedText = new Set<string>();
    const t1 = textTraceTarget(reader, usedText);
    if (!t1) {
      out.error = "这份夹具里找不到可圈的文字段落（全是图/公式），无法造痕迹场景";
      return out;
    }
    usedText.add(t1.text);
    PAGE = t1.page;
    // 让重复跑 G3 时基线一致（上一轮可能已在这页留过痕迹/卡）。
    await reader.resetAnnot(PAGE);
    const pr = t1.pageEl.getBoundingClientRect();
    const canvas = t1.canvas;
    out.lassoDiag =
      `mode=${reader.inkModeNow} canvas=${!!canvas} ` +
      `pageRect=${Math.round(pr.left)},${Math.round(pr.top)},${Math.round(pr.width)}x${Math.round(pr.height)} ` +
      `pts=${t1.poly.length} text=${t1.text.slice(0, 16)}`;

    // 用**生产同一条命令**给这段文字造一张真卡（自检期走替身，不联网）。
    const b = polyBBox(t1.poly);
    const card = await studyRegionExplain(
      docPath,
      PAGE,
      b.x * pr.width,
      b.y * pr.height,
      b.w * pr.width,
      b.h * pr.height,
      "",
      null,
      t1.text,
      null,
    );
    out.traceCardCode = card.code ?? "";
    out.traceCardTitle = card.title ?? "";

    // 另外两条痕迹：一条卡被移出记忆库（`zz-missing`）、一条当时没出卡（null 卡号）。
    const t2 = textTraceTarget(reader, usedText);
    if (t2) usedText.add(t2.text);
    const t3 = t2 ? textTraceTarget(reader, usedText) : null;
    const beforeSeed = await studyAnnotLoad(docPath, PAGE);
    const seedPage = JSON.parse(beforeSeed) as AnnotPage;
    const now = Date.now();
    seedPage.lassos = [
      {
        id: "l_selftest_trace",
        polygon: t1.poly,
        createdAt: now,
        // 真实卡必须带 anchor：`study_card_by_code` 只按 code 找 .md，
        // 但落盘态与生产一致才好排查。
        cardAnchor: `anchor-selftest-${PAGE}`,
        cardCode: card.code ?? null,
      },
    ];
    if (t2) {
      seedPage.lassos.push({
        id: "l_selftest_trace_missing",
        polygon: t2.poly,
        createdAt: now + 1,
        cardAnchor: "anchor-selftest-missing",
        cardCode: "zz-missing",
      });
    }
    if (t3) {
      seedPage.lassos.push({
        id: "l_selftest_trace_nocode",
        polygon: t3.poly,
        createdAt: now + 2,
        cardAnchor: null,
        cardCode: null,
      });
    }
    await studyAnnotSave(docPath, PAGE, JSON.stringify(seedPage));
    out.traceSeedCount = seedPage.lassos.length;
    out.traceSeedOk = seedPage.lassos.length >= 2;
    if (!t2 || !t3) {
      out.traceSeedDiag = `本页只找到 ${seedPage.lassos.length} 段可圈文字（缺卡/缺卡号两条痕迹的断言会跳过）`;
    }

    // ── ① 痕迹回显：重进文档 ⇒ 圈就在屏幕上（这一步不给任何提示、不带任何模式）──
    // `AnnotStore.load` 是"缓存优先"，而痕迹是**绕过 store 直接写盘**的
    // （探针用 `studyAnnotSave`，生产用后端的全局圈选链路）⇒ 必须先 `reloadAnnot`
    // 丢掉旧副本，否则读到的是写之前那一份。这正好也是生产要面对的同一条坑。
    await reader.reloadAnnot(PAGE);
    const echoOk = await waitFor(() => reader.lassoCount(PAGE) >= 3, 4000);
    out.traceEcho = echoOk;
    out.traceEchoCount = reader.lassoCount(PAGE);
    out.traceDefaultPref = annotPrefs().showRegions;
    out.traceDefaultAnchors = reader.el.classList.contains("reader--show-anchors");
    // ★ 数像素：这个 bug 里圈数/落盘/卡码全对，唯一错的是"屏幕上没线"（实测 1200→0）。
    out.traceDefaultPixels = countInkPixels(canvas);

    const menuNow = (): boolean =>
      reader.el.querySelector('[data-role="region-menu"]') !== null;
    const ctxNow = (): HTMLElement | null =>
      document.querySelector<HTMLElement>(".kmp-ctxmenu");
    // 关菜单：派发一次"落在菜单外"的 pointerdown。
    // ⚠ **不许用 Escape**：`floating-card.ts` 给每张浮层都在 document 上注册了 Esc，
    //   派发全局 Esc 会顺手把卡片一起关掉（实测导致 `card_layered_and_cited` 连锁红）。
    const closeCtx = (): void => {
      document.body.dispatchEvent(
        new PointerEvent("pointerdown", {
          bubbles: true,
          cancelable: true,
          isPrimary: true,
          pointerId: 1,
          pointerType: "mouse",
        }),
      );
    };

    // ── ② 关掉「显示圈选」⇒ 看不见、也点不到；开回来 ⇒ 一切复原 ──────────
    {
      const btn = reader.el.querySelector<HTMLButtonElement>(".reader__toggle");
      out.traceHasToggle = btn !== null;
      const p1 = await pagePointInView(t1.pageEl, t1.poly);
      btn?.click();
      await delay(80);
      out.traceOffPixels = countInkPixels(canvas);
      dispatchDocClick(t1.pageEl, p1.x, p1.y);
      out.traceOffOpened = await waitFor(
        () => (reader.floatEl?.querySelectorAll<HTMLElement>(".reader__card-item").length ?? 0) > 0,
        800,
      );
      out.traceOffPref = annotPrefs().showRegions;
      btn?.click();
      await delay(80);
      out.traceOnPixels = countInkPixels(canvas);
      out.traceOnPref = annotPrefs().showRegions;
    }

    // ── ③ 点**卡已丢失**的那条痕迹 ⇒ 提示"按 Alt+1 重新圈"，且**不出卡** ────
    // 生产里这条提示的收口是 `Reader.handleOpenCardError`（`CARD_FILE_NOT_FOUND` 分支）。
    //
    // ⚠ 2026-12-07 · i18n：期望文案从字典取，不再写 `"按 Alt+1"` 中文字面量。
    //   英文界面下那句是 `… press Alt+1 to capture this area again`，
    //   `includes("按 Alt+1")` 恒 false ⇒ 自检假红（而且是"文案正确却报错"这种最气人的红）。
    //   ⚠ 别退回"只查快捷键全不出现"那种弱判据：ja/ko/th 的句子里 `Alt+1` 还在，
    //     但"按"字没了 —— 那会变成恒真。整句等值才是原来那条判据的真实语义。
    //   `reader.handleOpenCardError.01` 是这个分支**唯一**会显示的句子（同函数 `:5558`），
    //   所以整句等值不会误伤其它提示。
    if (t2) {
      const p2 = await pagePointInView(t2.pageEl, t2.poly);
      const cardsBefore = reader.cards;
      const missingExpected = t("reader.handleOpenCardError.01");
      dispatchDocClick(t2.pageEl, p2.x, p2.y);
      const hinted = await waitFor(
        () => (reader.noticeEl?.textContent ?? "").includes(missingExpected),
        5000,
      );
      out.missingHintAlt1 = hinted;
      out.missingPanelMsg = reader.noticeEl?.textContent ?? "";
      out.missingExpected = missingExpected;
      out.missingNoNewCard = reader.cards === cardsBefore;
    }

    // ── ④ 点**没有卡号**的那条痕迹 ⇒ 提示"没有关联卡片" ────────────────────
    //
    // ⚠ 2026-12-07 · i18n：同上，期望文案取自 `reader.openCardByCode.01`
    //   （`Reader.openCardByCode` 里 `!code` 分支唯一显示的那句）。
    if (t3) {
      // 同上：必须用 `t3` 自己的页盒。
      const p3 = await pagePointInView(t3.pageEl, t3.poly);
      const nocodeExpected = t("reader.openCardByCode.01");
      dispatchDocClick(t3.pageEl, p3.x, p3.y);
      const hinted = await waitFor(
        () => (reader.noticeEl?.textContent ?? "").includes(nocodeExpected),
        5000,
      );
      out.nocodeHint = hinted;
      out.nocodePanelMsg = reader.noticeEl?.textContent ?? "";
      out.nocodeExpected = nocodeExpected;
    }

    // ── ⑤ 右键**卡已丢失**的那条痕迹 ⇒ 只弹一项「删除圈选」，点它 ⇒ 圈没了、卡还在 ──
    // 用 `t2`（本身就是"卡不在"的那条）来测删除：删的是圈，不该碰卡文件。
    if (t2) {
      // ⚠ 每条痕迹有**自己的**页盒：`poly` 是相对它那张纸的比例，拿 t1 的页去换算
      //   会点到别的页（甚至算出一个离谱的坐标）—— 这一步必须用 `t2.pageEl`。
      const p2 = await pagePointInView(t2.pageEl, t2.poly);
      out.rightClickAt = `${Math.round(p2.x)},${Math.round(p2.y)}`;
      out.rightScrolled = p2.scrolled;
      const prr = t2.pageEl.getBoundingClientRect();
      out.rightPageRect =
        `${Math.round(prr.left)},${Math.round(prr.top)},` +
        `${Math.round(prr.width)}x${Math.round(prr.height)}`;
      dispatchContextMenu(t2.pageEl, p2.x, p2.y);
      const rightOpened = await waitFor(() => ctxNow() !== null, 1500);
      const ctx = rightOpened ? ctxNow() : null;
      out.rightMenuOpen = ctx !== null;
      out.rightMenuItems = ctx
        ? Array.from(ctx.querySelectorAll<HTMLElement>(".kmp-ctxmenu__item")).map(
            (b) => (b.textContent ?? "").trim(),
          )
        : [];
      if (ctx) {
        const mr = ctx.getBoundingClientRect();
        out.rightMenuRect =
          `${Math.round(mr.left)},${Math.round(mr.top)},` +
          `${Math.round(mr.width)}x${Math.round(mr.height)}`;
        // 菜单没量到尺寸（display:none / 被移出文档）时 `rect` 全 0，
        // 减出来会是"天文数字偏移" —— 那不是"跑飞"，得分开报，不然查错方向。
        out.rightMenuMeasurable = mr.width > 0 && mr.height > 0;
        out.rightMenuDx = Math.round(mr.left - p2.x);
        out.rightMenuDy = Math.round(mr.top - p2.y);
        // ── 菜单该出现在哪：贴着点击点、被视口夹住 ────────────────────────
        //
        // ⚠ 自检期的阅读页装在一个**不在可见区域**的格子里（`host()` 是测量用的
        //   隐藏容器），所以"点击点"的 client 坐标会是负数（实测 -19539,-509）。
        //   那时菜单**必然**被打到视口边缘（`ContextMenu` 的 `EDGE_GAP` 夹紧），
        //   拿"菜单 - 点击点"去断"跑飞"是**错的断言** —— 它断的是一个用户在
        //   屏幕上根本做不到的点击。
        //
        //   所以这里断的是 `ContextMenu` 真正的契约：
        //     ① 菜单rect = clamp(点击点)（±1px 取整误差）；
        //     ② 点击点**本身在视口内**时，才额外要求"贴着点击点"（±24 的翻转余量）。
        const vw = window.innerWidth;
        const vh = window.innerHeight;
        const EDGE = 8;
        const clampX = Math.max(EDGE, Math.min(p2.x, Math.max(EDGE, vw - mr.width - EDGE)));
        const clampY = Math.max(EDGE, Math.min(p2.y, Math.max(EDGE, vh - mr.height - EDGE)));
        out.rightMenuExpected = `${Math.round(clampX)},${Math.round(clampY)}`;
        out.rightMenuPlacedAtClick =
          Math.abs(mr.left - clampX) <= 1 && Math.abs(mr.top - clampY) <= 1;
        out.rightClickInView = p2.x >= 0 && p2.y >= 0 && p2.x <= vw && p2.y <= vh;
        const docEl = reader.el.querySelector(".study-doc");
        // ★ 硬约束：菜单**不得**在 `.study-doc` 子树内（会毁掉容器文本度量）
        out.rightMenuInDoc = docEl ? docEl.contains(ctx) : false;
      }
      // 点那一项（`ContextMenu` 的项是 `button`，先 `hide` 再执行 handler）。
      const item = ctx?.querySelector<HTMLButtonElement>(".kmp-ctxmenu__item") ?? null;
      out.rightMenuHasItem = item !== null;
      item?.click();
      await delay(400);
      closeCtx();
      out.deletedFromScreen = reader.lassoCount(PAGE) === (t3 ? 2 : 1);
      const diskAfter = JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage;
      out.deletedOnDisk = !diskAfter.lassos.some((l) => l.id === "l_selftest_trace_missing");
      // 删圈**不许**动卡：这张卡本来就不存在（`zz-missing`），所以这里改验真卡 ——
      // 真卡还在盘上，说明"删圈"这条路根本不碰记忆库。
      try {
        await studyCardByCode(out.traceCardCode as string);
        out.deletedCardStillThere = true;
      } catch (e) {
        out.deletedCardStillThere = false;
        out.deletedCardError = errText(e);
      }
    }

    // ── ⑥ 点**有卡**的那条痕迹 ⇒ 直接在浮层里开卡（不再有「打开/删除圈选」菜单）──
    {
      const p1 = await pagePointInView(t1.pageEl, t1.poly);
      out.clickCardsBefore = reader.cards;
      out.clickTapLassosBefore = reader.lassoCount(PAGE);
      dispatchDocClick(t1.pageEl, p1.x, p1.y);
      const code = (out.traceCardCode as string) || "";
      const q = `[data-unit-id="${code.replace(/"/g, '\\"')}"]`;
      const opened = await waitFor(() => {
        const item = reader.floatEl?.querySelector<HTMLElement>(q);
        return (
          item != null && (item.querySelector(".detail-panel__title")?.textContent ?? "").trim() !== ""
        );
      }, 8000);
      out.clickOpened = opened;
      out.clickCardIsOurCard = opened;
      const item = reader.floatEl?.querySelector<HTMLElement>(q);
      out.clickCardTitle = item?.querySelector<HTMLElement>(".detail-panel__title")?.textContent ?? "";
      out.clickCardsAfter = reader.cards;
      out.clickTapLassosAfter = reader.lassoCount(PAGE);
      // ★ 这一次点击**不许**再弹出旧菜单（`RegionMenu` 已整条删除）
      out.clickMenuLeaked = menuNow();
      // 再点一次（卡已在浮层）⇒ 走 0 IPC 快路径，卡片数不增（幂等）
      dispatchDocClick(t1.pageEl, p1.x, p1.y);
      await delay(300);
      out.clickAgainCards = reader.cards;
      out.clickAgainLassos = reader.lassoCount(PAGE);

      // ── ⑥b ★ 2026-11-19（master 报的真 bug）：**关掉卡之后再点同一条痕迹** ──
      // 症状：关掉后点同一条没反应，必须先点别的痕迹再回来。
      // 根因：`Reader.float` 这个"现在开着哪张卡"的记牌没人擦 —— 浮层关闭发生在
      //   `floating-card.ts` 里，外面收不到通知 ⇒ 记牌一直指着那张已经被
      //   `layer.remove()` 摘掉的旧浮层。再点同一条时，快路径在**脱离文档的旧子树**里
      //   仍然查得到 `[data-unit-id]` ⇒ "以为卡还开着" ⇒ 直接 return。
      // 这条判据就是那个症状本身：关 → 再点 → 必须重新开出来。
      {
        const code = (out.traceCardCode as string) || "";
        const q = `[data-unit-id="${code.replace(/"/g, '\\"')}"]`;
        out.reopenFloatWasOpen = reader.floatEl !== null;
        // 模拟用户点 ×（走浮层自己的关闭路径，与 Esc / 点空白同一个 `doClose`）
        const closeBtn = reader.floatEl?.querySelector<HTMLElement>(".detail-panel__close") ?? null;
        out.reopenHasCloseBtn = closeBtn !== null;
        closeBtn?.click();
        await delay(400);
        out.reopenFloatGoneAfterClose = reader.floatEl === null;
        // 关掉之后立刻点同一条痕迹 —— 必须重新打开（这就是 master 报的那一步）
        const pr = await pagePointInView(t1.pageEl, t1.poly);
        dispatchDocClick(t1.pageEl, pr.x, pr.y);
        out.reopenOpened = await waitFor(() => {
          const it = reader.floatEl?.querySelector<HTMLElement>(q);
          return (
            it != null && (it.querySelector(".detail-panel__title")?.textContent ?? "").trim() !== ""
          );
        }, 8000);
        out.reopenCards = reader.cards;
        // 关掉后 `panelState` 不许再报 `'card'`（记牌没擦的症状之一）
        const closeBtn2 = reader.floatEl?.querySelector<HTMLElement>(".detail-panel__close") ?? null;
        closeBtn2?.click();
        await delay(400);
        out.reopenPanelStateAfterClose = reader.panelState;
        // 收尾：把卡开回来，后面的段要看见"有卡"的状态
        dispatchDocClick(t1.pageEl, pr.x, pr.y);
        await waitFor(() => reader.floatEl?.querySelector<HTMLElement>(q) != null, 8000);
      }
    }

    // ── ⑦ 重进文档（第二个 Reader）⇒ 痕迹还在、点一下还能开卡 ──────────────
    {
      const cell2 = document.createElement("div");
      cell2.className = "study-reader-probe-cell";
      cell2.style.width = "960px";
      cell2.style.overflow = "hidden";
      host().appendChild(cell2);
      let r2: Reader | null = null;
      try {
        r2 = new Reader(cell2, docPath);
        await r2.ready;
        out.reloadEcho = await waitFor(() => r2!.lassoCount(PAGE) >= 1, 4000);
        out.reloadCount = r2.lassoCount(PAGE);
        const pageEl2 = r2.el.querySelector<HTMLElement>(`.study-doc__page[data-page="${PAGE}"]`);
        const canvas2 = pageEl2?.querySelector<HTMLCanvasElement>(`.${INK_CANVAS_CLASS}`) ?? null;
        out.reloadPixels = canvas2 ? countInkPixels(canvas2) : -1;
        // 侧车里那条圈的 `cardCode` 必须还在（"圈一次永久固定" = 圈↔卡 绑定没断）
        const p2 = JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage;
        out.reloadDiskCount = p2.lassos.length;
        out.reloadCardCode = p2.lassos.find((l) => l.cardCode && l.cardCode !== "zz-missing")?.cardCode ?? "";
        if (pageEl2 && canvas2) {
          const pp = polyCenterClient(pageEl2, t1.poly);
          const code = (out.traceCardCode as string) || "";
          const q = `[data-unit-id="${code.replace(/"/g, '\\"')}"]`;
          dispatchDocClick(pageEl2, pp.x, pp.y);
          out.reloadOpened = await waitFor(
            () => {
              const it = r2!.floatEl?.querySelector<HTMLElement>(q);
              return (
                it != null && (it.querySelector(".detail-panel__title")?.textContent ?? "").trim() !== ""
              );
            },
            8000,
          );
          out.reloadMenuLeaked = r2.el.querySelector('[data-role="region-menu"]') !== null;
        }
      } catch (e) {
        out.reloadError = errText(e);
      } finally {
        r2?.unmount();
        cell2.remove();
      }
    }

    // ── 还原磁盘态（本探针写进去的三条痕迹要撤掉，别污染后面的探针）──────
    try {
      await studyAnnotSave(docPath, PAGE, beforeSeed);
      const backAgain = JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage;
      out.traceRestoredCount = backAgain.lassos.length;
      out.traceStateClean =
        backAgain.lassos.length === (JSON.parse(beforeSeed) as AnnotPage).lassos.length;
    } catch (e) {
      out.traceRestoreError = errText(e);
    }

    // ── ★ B 步：全局圈选（Alt+1）落回书页（走生产同一条入口）──────────────
    // 这一段守的是本步新加的唯一能力：**屏幕圈选剪到书上时，书页自动多出一圈
    // 和剪的一样的痕迹，并且绑着那张卡**。四个分支各守一条纪律：
    //   ① 正常落：窗口在前台、圈在一块区域里、没滚动 ⇒ 落
    //   ② 滚过 ⇒ 不落（偏移的线比没有更糟）
    //   ③ 没卡号（判读失败）⇒ 不落，别留一条"点了没反应"的空线
    //   ④ 圈到书外（覆盖率不够）⇒ 不落
    try {
      // ⚠ 先把阅读页的批注缓存和磁盘对齐，再开始量基线。
      //   上面那段「还原磁盘态」只写了盘（`studyAnnotSave(beforeSeed)`），
      //   而 `Reader` 的 `AnnotStore.load` 是**缓存优先**的 —— 不重载的话，
      //   下面 `gBase`（盘上条数）和 `reader.lassoCount()`（缓存条数）根本不是同一份数据：
      //   前者 0、后者还挂着上一段留下的 2~3 条 ⇒ `lassoCount > gBase` 一开始就成立，
      //   「痕迹真的落下来了」这条断言会**恒真假绿**，而后面按 code 找落下来的那条又找不到。
      await reader.reloadAnnot(PAGE);
      // 上面的几段用过临时 `Reader`（重进/假圈那些场景），它们卸载时会把全局的
      // "痕迹接收口"清空 ⇒ 主阅读页虽还活着却收不到事件（表现为"圈了书却没有线"）。
      // 这一步把它重新登记回来。生产里没这个问题：同一时刻只有一个阅读页。
      reader.reactivateTraceTargetForSelfTest();
      const beforeG = JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage;
      const gBase = beforeG.lassos.length;
      const prevPref = annotPrefs().showRegions;
      let seqNo = 9000;

      // 取页盒在**屏幕坐标**里的矩形（`getBoundingClientRect` 就是视口坐标，
      // 而自检期阅读页在离屏容器里 ⇒ 坐标是负的，这正是"用户屏幕上做不到的点击"
      // 那种坑；这里只需要它自洽，不需要它落在真实屏幕里）。
      const pageRect = (): { left: number; top: number; w: number; h: number } => {
        const r = t1.pageEl.getBoundingClientRect();
        return { left: r.left, top: r.top, w: r.width, h: r.height };
      };
      // 把页内比例多边形换成"视口 CSS 坐标"（trace-link 收到的就是这个口径）。
      const toViewport = (poly: [number, number][]): [number, number][] => {
        const r = pageRect();
        return poly.map(([x, y]) => [r.left + x * r.w, r.top + y * r.h]);
      };
      // 自检替身：geometries 一律"可落"，位置原点 0、缩放 1 ⇒ 输入坐标原样进 prepare。
      //
      // ⚠ 2026-11-18 第二轮：这里只替"缩放/窗口位置"两件事。
      //   判定本身（书窗在不在前台、圈内取点是否过半）**不走替身** —— 探针把
      //   主程序会送来的 `verdict` 直接塞进事件里，走的就是生产那条路。
      setTraceGateForSelfTest(async () => ({
        ok: true,
        why: "",
        scale: 1,
        originX: 0,
        originY: 0,
      }));
      // 主程序在正常情况下会送来的判定：书窗在前台、圈内 5 点全中、没有取不到的点。
      const okVerdict = (over?: Partial<TraceVerdict>): TraceVerdict => ({
        appForeground: true,
        samples: 5,
        hits: 5,
        unknown: null,
        picks: [],
        ...over,
      });

      // ① 正常落：等编号到了才落，落完屏幕与侧车都得有
      {
        const seq = ++seqNo;
        const poly = t1.poly;
        // 先把"现在到底有没有焦点"记下来：这一步是判据 `trace_lands_despite_focus_race`
        // 的证据 —— 自检期阅读页在离屏容器里，`document.hasFocus()` 通常就是 false，
        // 而旧实现正是拿它当门 ⇒ 会漏；新实现不认它。
        out.globalFocusAtSend = document.hasFocus();
        await onTraceCaptured({
          seq,
          points: toViewport(poly),
          x: 0,
          y: 0,
          w: 0,
          h: 0,
          scrollX: 0,
          scrollY: 0,
          imagePath: "",
          verdict: okVerdict(),
        });
        await onTraceCard({ seq, code: (out.traceCardCode as string) || "", title: "自检", isNew: true });
        const afterA = JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage;
        out.globalLandCount = afterA.lassos.length;
        out.globalLanded = await waitFor(() => reader.lassoCount(PAGE) > gBase, 4000);
        out.globalLandPixels = canvas ? countInkPixels(canvas) : -1;
        const landed = afterA.lassos.find((l) => l.cardCode === ((out.traceCardCode as string) || ""));
        out.globalLandCode = landed?.cardCode ?? "";
        // 形状必须真的**和圈的一样**：逐个顶点比对归一化坐标（量化到 0.001）
        out.globalShapeDiff = landed
          ? Math.max(
              ...landed.polygon.map(([x, y], i) =>
                Math.max(Math.abs(x - poly[i][0]), Math.abs(y - poly[i][1])),
              ),
            )
          : -1;
        // 点它照样开卡（落下来的痕迹必须是"能用的"，不是画着看的）
        const pg = polyCenterClient(t1.pageEl, poly);
        dispatchDocClick(t1.pageEl, pg.x, pg.y);
        out.globalOpenOk = await waitFor(
          () => (reader.floatEl?.querySelectorAll(".reader__card-item").length ?? 0) > 0,
          4000,
        );
        // 撤销要能撤掉它（与手画痕迹同一条撤销栈）
        await reader.undoInkForSelfTest();
        await delay(300);
        out.globalUndoOk = reader.lassoCount(PAGE) === gBase;
        // 把这一条清掉，后面的分支从一个干净状态开始
        const clean = JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage;
        clean.lassos = clean.lassos.filter((l) => l.cardCode !== ((out.traceCardCode as string) || ""));
        await studyAnnotSave(docPath, PAGE, JSON.stringify(clean));
        await reader.reloadAnnot(PAGE);
      }

      // 三种"不落"的情形开始前，先记下提示条此刻的文案：
      // 判据只认"这一段里**新冒出**的提示"，否则上面各段留下的旧文案会把这条判据砸成假红。
      const vetoNoticeBefore = (reader.noticeEl?.textContent ?? "").trim();

      // ② 滚过 ⇒ 不落
      {
        const seq = ++seqNo;
        const before = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        await onTraceCaptured({
          seq,
          points: toViewport(t1.poly),
          x: 0,
          y: 0,
          w: 0,
          h: 0,
          scrollX: 0,
          scrollY: 37,
          imagePath: "",
          verdict: okVerdict({ hits: 3 }),
        });
        await onTraceCard({ seq, code: (out.traceCardCode as string) || "", title: "自检", isNew: true });
        await delay(300);
        const after = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        out.globalScrolledLanded = after !== before;
      }

      // ③ 没卡号 ⇒ 不落
      {
        const seq = ++seqNo;
        const before = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        await onTraceCaptured({
          seq,
          points: toViewport(t1.poly),
          x: 0,
          y: 0,
          w: 0,
          h: 0,
          scrollX: 0,
          scrollY: 0,
          imagePath: "",
          verdict: okVerdict(),
        });
        await onTraceFailed({ seq, why: "自检：模拟判读失败" });
        await onTraceCard({ seq, code: "", title: "自检", isNew: true });
        await delay(300);
        const after = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        out.globalNoCardLanded = after !== before;
      }

      // ④ 圈到书外（覆盖率不够）⇒ 不落
      {
        const seq = ++seqNo;
        const before = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        const r = pageRect();
        // 一块完全落在纸上方的区域（只压到下沿一点点，覆盖率远低于 80%）
        const outside: [number, number][] = [
          [r.left + r.w * 0.2, r.top - r.h * 0.5],
          [r.left + r.w * 0.8, r.top - r.h * 0.5],
          [r.left + r.w * 0.8, r.top + r.h * 0.05],
          [r.left + r.w * 0.2, r.top + r.h * 0.05],
        ];
        await onTraceCaptured({
          seq,
          points: outside,
          x: 0,
          y: 0,
          w: 0,
          h: 0,
          scrollX: 0,
          scrollY: 0,
          imagePath: "",
          verdict: okVerdict(),
        });
        await onTraceCard({ seq, code: (out.traceCardCode as string) || "", title: "自检", isNew: true });
        await delay(300);
        const after = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        out.globalOutsideLanded = after !== before;
      }

      // ⑤ 主程序说"书窗不在前台" ⇒ 不落（真机上判读浮窗抢焦点就长这样）
      {
        const seq = ++seqNo;
        const before = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        await onTraceCaptured({
          seq,
          points: toViewport(t1.poly),
          x: 0,
          y: 0,
          w: 0,
          h: 0,
          scrollX: 0,
          scrollY: 0,
          imagePath: "",
          verdict: okVerdict({ appForeground: false }),
        });
        await onTraceCard({ seq, code: (out.traceCardCode as string) || "", title: "自检", isNew: true });
        await delay(300);
        const after = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        out.globalNotForegroundLanded = after !== before;
      }

      // ⑥ 圈内多数点不指向书窗 ⇒ 不落（"圈到别人窗口上"）
      {
        const seq = ++seqNo;
        const before = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        await onTraceCaptured({
          seq,
          points: toViewport(t1.poly),
          x: 0,
          y: 0,
          w: 0,
          h: 0,
          scrollX: 0,
          scrollY: 0,
          imagePath: "",
          verdict: okVerdict({ hits: 2 }),
        });
        await onTraceCard({ seq, code: (out.traceCardCode as string) || "", title: "自检", isNew: true });
        await delay(300);
        const after = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        out.globalMinorityLanded = after !== before;
      }

      // ⑦ 有一个取样点问不出结果 ⇒ 整体不落（宁缺勿歪）
      {
        const seq = ++seqNo;
        const before = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        await onTraceCaptured({
          seq,
          points: toViewport(t1.poly),
          x: 0,
          y: 0,
          w: 0,
          h: 0,
          scrollX: 0,
          scrollY: 0,
          imagePath: "",
          verdict: okVerdict({ hits: 4, unknown: [10, 20] }),
        });
        await onTraceCard({ seq, code: (out.traceCardCode as string) || "", title: "自检", isNew: true });
        await delay(300);
        const after = (JSON.parse(await studyAnnotLoad(docPath, PAGE)) as AnnotPage).lassos.length;
        out.globalUnknownLanded = after !== before;
      }

      // ⑧ 规则表：六种输入逐条比对"该放行 / 该否决"
      //
      // ⚠ 测的是**生产同一个函数**（`checkVerdict`），不是另抄一份规则表 ——
      //   否则哪天有人把规则改松了，判据还绿着，歪线就回到了用户书上。
      {
        try {
          const cases: { name: string; v: TraceVerdict | undefined; pass: boolean }[] = [
            { name: "全对", v: okVerdict(), pass: true },
            { name: "不在前台", v: okVerdict({ appForeground: false }), pass: false },
            { name: "圈内不过半", v: okVerdict({ hits: 2 }), pass: false },
            { name: "有点取不到", v: okVerdict({ hits: 4, unknown: [3, 4] }), pass: false },
            { name: "取样不足", v: okVerdict({ samples: 2, hits: 2 }), pass: false },
            { name: "没送判定", v: undefined, pass: false },
          ];
          const fails: string[] = [];
          for (const c of cases) {
            const why = checkVerdict(c.v);
            const gotPass = why === "";
            if (gotPass !== c.pass) {
              fails.push(`${c.name}（期望${c.pass ? "放行" : "否决"}，实际${gotPass ? "放行" : `否决：${why}`}）`);
            }
          }
          out.verdictRuleCases = cases.length;
          out.verdictRuleFails = fails.join("、");
        } catch (e) {
          out.verdictRulesError = errText(e);
        }
      }

      // ②③④ 三种"不落"的情形跑完后，把这一段里**新冒出**的提示文案交出去：
      // 纪律是"拿不准就不落、且不弹提示"（只写后台日志）—— 弹了就是错。
      {
        const now = (reader.noticeEl?.textContent ?? "").trim();
        out.globalVetoNotice = now !== vetoNoticeBefore ? now : "";
      }

      // 收尾：恢复真实 gate、偏好与磁盘态
      setTraceGateForSelfTest(null);
      annotPrefs();
      void prevPref;
      await studyAnnotSave(docPath, PAGE, beforeSeed);
      await reader.reloadAnnot(PAGE);
    } catch (e) {
      out.globalTraceError = errText(e);
      setTraceGateForSelfTest(null);
    }

    // ── T28 · 手写层手势区分（多指归属 + `pointerType` 过滤）────────────
    // 放在最后：它用**独立 Reader** + 自己的 `resetAnnot`，与上面各段互不干扰。
    Object.assign(out, await probeInkGesture(docPath));
  } catch (e) {
    out.error = errText(e);
  }
  return out;
}

/** 探针里的小睡（**不是**任务循环的驱动方式 —— 那里严禁定时器，见 `bitmap-job.ts` 文件头）。 */
function delay(ms: number): Promise<void> {
  return new Promise((r) => setTimeout(r, ms));
}

/**
 * 需求 C · 批 C1/C2 · 「全量制作页面位图」探针。
 *
 * ── 为什么必须跑**真任务**，而不是探针自己写一遍循环 ────────────────────────
 * 判据问的是"导入之后有没有把整本的位图做全"。若探针自己 for 一遍
 * 「渲染 → 编码 → 落盘」，那测的就是一份**平行实现** —— `bitmap-job.ts`
 * 的循环坏掉（页序不从 1 起、跳过表失效、收尾没 finish）探针照样绿。
 * ⇒ 这里调的是**生产代码走的那个入口** `requestBitmapJob()`（导入后 / 打开时 /
 *   卡片按钮三处都调它）。批 C2 之前它调的是 `startBitmapJob()`，那等于绕过幂等层
 *   直接起任务 —— 而幂等层恰恰最容易写错、也最难发现（写错了界面完全正常）。
 *
 * ── 回填的两类事实，来源**刻意分开** ──────────────────────────────────────
 *   · "到底新写了哪几页" —— 取**后端清单的前后差集**，不采信任务自己的记账
 *     （自报的 tally 与磁盘不一致，正是要抓的那类缺陷）；
 *   · 摘要文案 / 页区间 / 终态 —— 只有前端知道 ⇒ 由任务快照给。
 *
 * ⚠ 它会**真的写盘**（把夹具 PDF 的位图补齐）⇒ 放在 `probeReader` 的**最后**：
 *   前面几条探针（批注 / 套索 / 卡片）的数据都已经回填进 `out` 了；
 *   而 `docs[]` 里的 `paintedPages` 是渲染完成那一刻记下的，不会被这次写入改变。
 *   自检期间 `KMP_STUDY_PAGES_ROOT` 已隔离 ⇒ 写自检目录，不碰用户真实缓存。
 */
async function probeBitmapJob(docPath: string): Promise<Record<string, unknown>> {
  const out: Record<string, unknown> = {};
  try {
    out.docPath = docPath;
    // ⚠ 先等**先前那一轮任务**收尾：`probeReader` 打开这份夹具时就会触发一次"补起"
    //   （批 C2 的 Q1-B），而它与这里用的是**同一份**夹具 ⇒ 不等干净，
    //   下面取的 `runs0` 会把那一轮的启动算进基线，`runsAfterIdle` 就成了 0 而不是 1。
    await bitmapJobIdle();
    out.runsBeforeBaseline = bitmapJobRuns();
    // ⚠ 先清掉这份夹具的离线数据 —— 否则这条判据**只在冷跑那一轮成立**：
    //   夹具 PDF 是同一份文件，第二轮起它的位图已全在盘上 ⇒ 任务全程走"跳过"、
    //   `writtenPages` 恒空 ⇒ 判据退化成"清单里有没有页"，落盘这条路根本没被走到。
    //   （实测：不清就 43 通过 / 1 失败，红在"一页都没新写"。）
    //   这本来就是产品里那条路径：Q3-A 定了"清理离线数据后不自动重做、用户点「补齐」"
    //   ⇒ 这台探针走的正是"清完再补齐"。
    //   自检期间 `KMP_STUDY_PAGES_ROOT` / `OCR_ROOT` / `ANNOT_ROOT` 都已隔离
    //   ⇒ 清的只是自检目录。批注侧车被一并清掉**不影响任何判据**：批注/套索探针的
    //   事实早已回填进 `out`，Rust 侧读的是回填 JSON，不读那份侧车文件。
    await studyOfflineClear(docPath);
    const before = new Set((await studyPageBitmaps(docPath)).pages);
    // 留痕：清完之后盘上还剩几页（正常是 0；不为 0 说明有别的写者在并发落盘）
    out.pagesOnDiskAfterClear = before.size;

    // ── ① 幂等 + 队列占位（批 C2 的核心接线）───────────────────────────
    // 生产里三个入口会**同时**触发（导入完立刻打开那份文档），这一条测的就是那个形态。
    // 连调三次，轮数必须只 +1；而"忙"必须在**第一次调用的同步返回点**就可见
    // —— `startBitmapJob` 的第一个 `await studyDocBytes()` 之前设不上 `active`，
    //    挡住那段空档的是 `starting` 占位。
    // ⚠ 批 5：从这里开始量主线程停顿 —— 覆盖「整本加工期间界面有没有被占住」。
    //   这是本次整改最核心的一条承诺（master: 「可以接受加工久，但绝对不能卡」），
    //   而它此前**没有任何观测面**：加工搬没搬进 Worker，用户看不出区别全在于此。
    jankReset();
    const runs0 = bitmapJobRuns();
    requestBitmapJob(docPath);
    out.busyAfterFirst = bitmapJobBusyFor(docPath);
    requestBitmapJob(docPath);
    requestBitmapJob(docPath);
    out.runsAfterTriple = bitmapJobRuns() - runs0;
    out.queuedAfterTriple = bitmapJobQueued(docPath);
    // 正在做 A 时请求 B ⇒ B 必须**排队**（不是 throw，也不是被丢掉）
    const ghost = `${docPath}.ghost.pdf`;
    requestBitmapJob(ghost);
    out.ghostQueued = bitmapJobQueued(ghost);

    // ── ② 等**本轮**任务真的起来 ────────────────────────────────────────
    // 判据用**轮数**，不用"快照非空"：`current` 是**不清空**的（保留最后一次终态），
    // 所以冷跑时 `probeReader` 触发的那一轮会留下一个 done 快照 ⇒ "非空"当场成立，
    // 而那时本轮任务连句柄都还没开 ⇒ `pageJpegForStore` 拿不到像素。
    // （实测：冷跑 45 通过 / 1 失败，唯一红的就是这一条。）
    // `runs += 1` 在 `startBitmapJob` 里发生在 `openJobDoc` **之后**，且与
    // `setFromState` 同处一个没有 await 的同步块 ⇒ 观测到轮数 +1 时，句柄已开、
    // 快照也已经是本轮的。
    let waited = 0;
    while (bitmapJobRuns() - runs0 === 0 && waited < 4000) {
      await delay(10);
      waited += 10;
    }
    out.startWaitedMs = waited;
    const snap0 = bitmapJobSnapshot();
    out.from = snap0?.from ?? -1;
    out.to = snap0?.to ?? -1;

    await bitmapJobIdle();
    out.runsAfterIdle = bitmapJobRuns() - runs0;
    // 批 5：整本加工期间的界面停顿（判据 `bitmap_job_does_not_block_the_ui`）。
    // 天花板取 500 ms 总量：整本 699 页里允许有零星几次（进度回写、落盘 IPC、
    // 列表刷新），但**不许**回到"每页一次 60–100 ms"那种形态 —— 那是 699 × 70 ms。
    out.jankWhileRunning = await jankStats();

    // ── ③ 渲染尺度：读**后台线程自己留下的**痕迹 ─────────────────────────
    // 批 2 之前这里是在界面线程再渲一页（`pageJpegForStore`），趁任务句柄还开着量长边。
    // 现在界面线程**不解析 PDF、不建画布**（渲染全在 Worker 里）⇒ 那条路已经不存在了；
    // 若还照旧调它，量到的是"探针自己渲的一页"，与生产路径无关 ——
    // 那种断言会"怎么改都不红"，正是要避免的假绿。
    // 现在量的是**后台线程报回来的第一张图**（`RasterProof`）：产地、尺寸、编码都在里面。
    const proof = bitmapJobRasterProof();
    if (proof) {
      out.srcLong = Math.max(proof.width, proof.height);
      out.srcB64Len = proof.b64Len;
      out.srcIsJpeg = proof.isJpeg;
      out.srcPage = proof.page;
    } else {
      out.srcError = "后台线程没留下渲染痕迹（这一趟全走跳过？）";
    }

    const snap = bitmapJobSnapshot();
    out.phase = snap?.phase ?? "";
    out.done = snap?.done ?? -1;
    out.total = snap?.total ?? -1;
    out.summary = snap?.summary ?? "";
    out.label = snap?.label ?? "";
    out.jobError = snap?.error ?? "";

    const after = (await studyPageBitmaps(docPath)).pages;
    out.allPages = after;
    out.writtenPages = after.filter((p) => !before.has(p));
  } catch (e) {
    out.error = errText(e);
  }
  return out;
}

/**
 * 需求 C · 批 C2 · 「该不该补做位图」的两条**纯函数**判据。
 *
 * ── 为什么单列一条 ──────────────────────────────────────────────────
 * 这两条决定"什么时候自动起任务"：
 *   · `shouldBackfillBitmaps` —— 阅读页打开时（判错 ⇒ 打开变慢，或永远不补）；
 *   · `shouldOfferBitmapFill` —— 卡片按钮显不显示（判错 ⇒ 该出现时不出现）。
 * 两者失效的症状都只是"某个数字不对"，看不出是 bug ⇒ 用真值表钉死。
 */
function probeFillRules(): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  const b = (v: boolean): string => (v ? "1" : "0");
  out.backfill = [
    `0/0=${b(shouldBackfillBitmaps(0, 0))}`,
    `0/3=${b(shouldBackfillBitmaps(0, 3))}`,
    `2/3=${b(shouldBackfillBitmaps(2, 3))}`,
    `3/3=${b(shouldBackfillBitmaps(3, 3))}`,
    `4/3=${b(shouldBackfillBitmaps(4, 3))}`,
    `3/0=${b(shouldBackfillBitmaps(3, 0))}`,
  ].join(",");
  const o = (c: number, bi: boolean, busy: boolean, q: boolean): string =>
    `${c}${b(bi)}${b(busy)}${b(q)}=${b(shouldOfferBitmapFill(c, bi, busy, q))}`;
  out.offer = [
    o(0, false, false, false),
    o(0, true, false, false),
    o(0, false, true, false),
    o(0, false, false, true),
    o(5, false, false, false),
    o(5, false, true, false),
  ].join(",");
  return out;
}

/**
 * A 系列 9a · 套索**命中测试**的真值表（纯函数，零副作用）。
 *
 * ── 为什么断真值表 ────────────────────────────────────────────────────
 * `pointInPolygon` 的边界行为、`distanceToPolygon` 的**闭合**、`pickLassoAt` 的
 * "重叠取面积最小"，三件事判错的症状都是"点了没反应"或"弹错圈"，看界面看不出来。
 * 全部用 1/0 串钉死，任一侧改语义当场红。
 */
function probeHitRules(): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  const sq = (x0: number, y0: number, x1: number, y1: number): [number, number][] => [
    [x0, y0],
    [x1, y0],
    [x1, y1],
    [x0, y1],
  ];
  const b = (v: boolean): string => (v ? "1" : "0");
  const big = sq(0.1, 0.1, 0.9, 0.9);
  const small = sq(0.3, 0.3, 0.5, 0.5);
  const mk = (id: string, poly: [number, number][]): Lasso => ({
    id,
    polygon: poly,
    createdAt: 0,
    cardAnchor: null,
    cardCode: null,
  });

  out.inside = [
    `center=${b(pointInPolygon(big, 0.5, 0.5))}`,
    `outside=${b(pointInPolygon(big, 0.05, 0.5))}`,
    `empty=${b(pointInPolygon([], 0.5, 0.5))}`,
  ].join(",");
  out.area = [
    `big=${polygonArea(big).toFixed(4)}`,
    `small=${polygonArea(small).toFixed(4)}`,
    `degenerate=${polygonArea([
      [0, 0],
      [1, 1],
    ]).toFixed(4)}`,
  ].join(",");
  // ⚠ `leftEdge` 是**闭合**的判据：`big` 的点列不闭合时缺的正是左边那条边
  //   ⇒ 不闭合时最近边变成上/下边（0.4），闭合才对（0.02）。
  out.dist = [
    `onEdge=${distanceToPolygon(big, 0.5, 0.1).toFixed(4)}`,
    `outside004=${distanceToPolygon(big, 0.5, 0.06).toFixed(4)}`,
    `leftEdge=${distanceToPolygon(big, 0.08, 0.5).toFixed(4)}`,
  ].join(",");
  out.pick = [
    `overlapTakesSmall=${pickLassoAt([mk("big", big), mk("small", small)], 0.4, 0.4, 0)?.id ?? "none"}`,
    `missIsNone=${pickLassoAt([mk("big", big)], 0.5, 0.02, 0)?.id ?? "none"}`,
    `tolHits=${pickLassoAt([mk("big", big)], 0.5, 0.06, 0.05)?.id ?? "none"}`,
  ].join(",");

  // ── C3 三条反例修复的运行时真值表（新增键，不动上面四组）──────────────
  //
  // 【为什么单列一条】上面 `out.pick` 等四组在 C3 之前就存在，**一条都不能改**
  //   （C 档只许新增判据）。而 C3 修的三件事（自交圈 / 退化圈 / 非有限坐标）
  //   此前**只有 `cargo test` 覆盖、没有运行时覆盖** ⇒ 改坏 `hit.ts` 时
  //   `cargo test` 会红、**门禁照样绿**。本组补的就是这个缺口。
  //
  // 【每个用例的判别力都实测过】把 `hit.ts` 回退到修复前（`02e4caf`）跑同一份
  //   探针，6 个用例**全部翻转**：
  //     nan.dist        0.5000 → Infinity   ← 修复前拿"剩余段"算出幻影距离，错命中
  //     nan.dist1       NaN     → Infinity
  //     nan.inside      true    → 0
  //     degen.pick      degen   → big        ← 退化圈白拿"最具体"
  //     bow.area        0.0100  → 0.4250     ← 幻影面积
  //     bow.pick        bow     → mid        ← 自交圈白拿"最具体"
  //   另有 5 条**两边相同**的（degen.area / degen.pickAlone / bow.insidePt /
  //   mid.insidePt / mid.area）：它们**不是判别**，是**回归护栏**，
  //   钉住"脏圈仍可被选中"这类不能被修坏的安全性质。
  //
  // ⚠ `degen.pickAlone=degen` 是**安全底线**：退化圈只在「没有正常圈竞争」时
  //   兜底。若哪天有人把兜底也删了，用户就**再也点不到、也删不掉**那个脏圈。
  // ⚠ `bow.insidePt` / `mid.insidePt` 是**反恒真护栏**：证明查询点 (0.45,0.60)
  //   真的**同时**落在两个圈内部。若哪天改了坐标而点跑到圈外，
  //   `bow.pick` 会因为"bow 根本没命中"而恒等于 `big` ⇒ 判据变成恒真。
  //   （v1 就是这么翻车的：查询点 (0.4,0.5) 落在蝴蝶结**腰部**＝自交区＝外部。）
  const degen: [number, number][] = [
    [0.4, 0.5],
    [0.5, 0.5],
    [0.6, 0.5],
  ]; // 三点共线 ⇒ 代数面积恰为 0
  const bowtie: [number, number][] = [
    [0.3, 0.3],
    [0.7, 0.7],
    [0.3, 0.7],
    [0.75, 0.3],
  ]; // 非对称蝴蝶结：代数面积 0.01 ≪ even-odd 真实覆盖 0.0853（包围盒是 0.18，别拿它当覆盖）
  // 四种口径（W4 提出错数，本机 2026-10-02 复算，两法互校到 4 位小数一致）：
  //   鞋带（代数相消）= 0.0100 ← C3 修复前的幻影面积 ｜ even-odd 真实覆盖 = 0.0853
  //   包围盒            = 0.1800 ｜ Σ|cross|/2 = 0.4250（期望串逐字钉的值）
  // ⚠ 本行此前写「真实覆盖 **0.17**」—— 0.17 是**包围盒**（0.18）四舍五入来的，
  //   不是覆盖面积。那个错数**沿着注释一路传到了总监巡检与派单**（W4 02:2x 更正过）。
  // 对照圈面积 0.04，**夹在**幻影面积 0.01 与保守上界 0.425 **之间**
  // ⇒ 「取面积最小」这个竞选在修复前后会翻转，判据才有判别力。
  const mid = sq(0.4, 0.45, 0.6, 0.65);
  const nanPoly: [number, number][] = [
    [NaN, 0],
    [1, 0],
    [1, 1],
  ];
  out.c3 = [
    `nan.dist=${distanceToPolygon(nanPoly, 0.5, 0.5)}`,
    `nan.dist1=${distanceToPolygon([[NaN, 0]], 0.5, 0.5)}`,
    `nan.inside=${b(pointInPolygon(nanPoly, 0.5, 0.5))}`,
    `degen.area=${polygonArea(degen).toFixed(6)}`,
    `degen.pick=${pickLassoAt([mk("degen", degen), mk("big", big)], 0.5, 0.5, 0.05)?.id ?? "none"}`,
    `degen.pickAlone=${pickLassoAt([mk("degen", degen)], 0.5, 0.5, 0.05)?.id ?? "none"}`,
    `bow.area=${polygonArea(bowtie).toFixed(4)}`,
    `bow.insidePt=${b(pointInPolygon(bowtie, 0.45, 0.6))}`,
    `mid.insidePt=${b(pointInPolygon(mid, 0.45, 0.6))}`,
    `bow.pick=${pickLassoAt([mk("bow", bowtie), mk("mid", mid)], 0.45, 0.6, 0.02)?.id ?? "none"}`,
    `mid.area=${polygonArea(mid).toFixed(4)}`,
  ].join(",");

  // ── 反例 3：命中容差必须**各向异性**（新增键，不动上面任何一组）──────────
  //
  // 【病灶】比例空间里 1 单位 x = 页宽 px、1 单位 y = 页高 px。
  //   旧实现只按 `cssW` 折**一个**标量、x/y 共用 ⇒ A4（比例 1.414）上
  //   **纵向容差被放大 41%** ⇒ 竖着贴着圈外沿点一下也会误命中。
  //
  // 【为什么折算公式用 `tapTolerance` 而不是在这里重算一遍】
  //   `ink-layer.ts::pickRegionAt` 调的就是它 —— 探针与生产**同一份**。
  //   两处各写一份的话，分叉的症状是"点得中/点不中"这种看不出原因的差异。
  //
  // 【判别力实测】6 项里 3 项在修复前后不同：
  //   bandLo/bandMid/bandHi（旧=big、新=none）——「错放大带」`(tolY, tolX]` 整条作废
  // 另外 3 项**两边相同**，是回归护栏：
  //   aboveBand  带外仍不命中（别把范围扩大到离谱）
  //   insideTol  带内仍命中（**别收紧过头**，否则点自己圈上都弹不出菜单）
  //   sideOk     横向容差没被改小（`dx=0.0045 < tolX` 仍命中）
  const A4 = { w: 800, h: 800 * 1.414 };
  const tolAniso = tapTolerance(A4.w, A4.h, 0.004, 4);
  const tapAt = (lx: number, ly: number) =>
    pickLassoAt([mk("big", big)], lx, ly, tolAniso)?.id ?? "none";
  const above = (dy: number) => tapAt(0.5, 0.1 - dy);
  out.tol = [
    `bandLo=${above(0.0036)}`,
    `bandMid=${above(0.004)}`,
    `bandHi=${above(0.0049)}`,
    `aboveBand=${above(0.0051)}`,
    `insideTol=${above(0.0025)}`,
    `sideOk=${tapAt(0.1 - 0.0045, 0.5)}`,
  ].join(",");
  return out;
}

/**
 * A 系列 9a · `pickLassoAt` **两条分支的差集**（标量 `tol` vs `{x, y}`）。
 *
 * ── 这条在钉什么 ────────────────────────────────────────────────────────
 * `hit.ts::pickLassoAt` 有两条分支：
 * ```text
 *   typeof tol === "number" ? distanceToPolygon(...) <= tol
 *                          : anisoDistanceToPolygon(..., tol.x, tol.y) <= 1
 * ```
 * `hit.ts` 的注释原来宣称两分支「逐位等价」（已实测证伪，见提交 `0e7401b`），
 * 现在改成「差集是三族」。**注释里的差集清单必须被钉住**，
 * 否则改了一侧而没人发现，注释就又变成一句没验证的话（D4 / D50）。
 *
 * ── 为什么这里是**穷举**而不是抽样 ──────────────────────────────────────
 * `poly.length` 是**离散**的（0/1/2/…），而「离边线多远」是**连续**的。
 * 连续量抽 40 万次都可能 0 次命中边界；离散量只要把取值档扫全就是**完备**的。
 * ⚠ 本探针**覆盖不到**第三族（`|d - t| ≲ 3 ulp` 的判定窗口）——
 *   自然数坐标落进 3 ulp 窗口的概率 ~1e-16 ⇒ 那一族在自然格里**恒为 0 格**。
 *   它由 `hit.ts` 注释里那份 72 万组 ulp 对拍负责，**这里不假装覆盖它**。
 *
 * ── 输出五件套（缺一不可，防「没回填 = 通过」）──────────────────────────
 *   cells            格数。有人偷偷少放一档形状 ⇒ 变 ⇒ 红。
 *   scalarHits / anisoHits  两列各自的命中数。任一格行为变了至少动一个 ⇒ 红。
 *   diffCount        差集格数。
 *   diffs            差集**逐格列出**（形状/场景/探针点/容差/标量>各向异性）。
 *                    不只报个数：值变了（`L>null` 变成 `big>null`）同样红。
 *   ⚠ `diffCount` 与 `diffs` 的条目数**互相印证**，防手滑把串截断成一小段还全绿。
 *
 * ⚠ 唯一的 `export` 是为了**外部实测**：造红要拿「实测干净值」当夹具，
 *   而重写一份等价实现去测等于没测（测的是复制品）。⇒ 实测直接 import 这个函数本体。
 *   本模块**只增不改**的纪律不受影响：这一行是**新增**函数的首行，不改任何既有行。
 */
export function probeLassoBranchDiff(): Record<string, unknown> {
  // 12 档形状：**故意造病态的**，不只正多边形 ——
  // 1 点 / 2 点 / 重合 / 共线 / 自交 / 全同 x 这些正是差集藏身的地方。
  const shapes: [string, [number, number][]][] = [
    ["0点", []],
    ["1点", [[0.5, 0.5]]],
    ["2点", [[0.2, 0.2], [0.8, 0.8]]],
    ["2点重合", [[0.5, 0.5], [0.5, 0.5]]],
    ["2点相距远", [[0.1, 0.1], [0.9, 0.9]]],
    ["3点共线", [[0.2, 0.2], [0.5, 0.5], [0.8, 0.8]]],
    ["3点正三角", [[0.5, 0.2], [0.8, 0.8], [0.2, 0.8]]],
    ["3点重合", [[0.5, 0.5], [0.5, 0.5], [0.5, 0.5]]],
    ["4点正方", [[0.3, 0.3], [0.7, 0.3], [0.7, 0.7], [0.3, 0.7]]],
    ["5点自交", [[0.2, 0.2], [0.8, 0.8], [0.2, 0.8], [0.8, 0.2], [0.5, 0.5]]],
    ["4点全同x", [[0.5, 0.2], [0.5, 0.8], [0.5, 0.5], [0.5, 0.3]]],
    [
      "6点密集",
      Array.from(
        { length: 6 },
        (_, i) => [0.5 + 0.001 * Math.cos(i), 0.5 + 0.001 * Math.sin(i)] as [number, number],
      ),
    ],
  ];
  const points: [string, number, number][] = [
    ["中心", 0.5, 0.5],
    ["角上", 0.3, 0.3],
    ["角旁", 0.3, 0.302],
    ["斜边中点", 0.35, 0.35],
    ["边中点", 0.2, 0.4],
    ["远", 0.05, 0.95],
    ["顶点", 0.2, 0.2],
  ];
  // 容差：产品真实量级两个 + 0 + **负数**。
  // ⚠ 为什么必须带**负数**：实现里那道哨兵是 `!(tolX > 0) || !(tolY > 0)`，
  //   它挡的其实是**负数**——容差 = 0 时就算没有哨兵也会自然落成 NaN/Infinity
  //   （`(y-cy)/0` ⇒ NaN 或 Inf ⇒ `d < best` 判 false ⇒ 该段被跳过），
  //   **哨兵并不吃劲**；而容差为负时 `(y-cy)/(-1)` 是有限值 ⇒ 归一距离可能 ≤ 1
  //   ⇒ **会命中**。⇒ 只测 0 等于没测那道哨兵（造红实测发现的洞，已补）。
  const tols: [string, number][] = [
    ["0.05", 0.05],
    ["0.005", 0.005],
    ["0", 0],
    ["-0.05", -0.05],
  ];
  const big: [number, number][] = [
    [0.3, 0.3],
    [0.7, 0.3],
    [0.7, 0.7],
    [0.3, 0.7],
  ];
  const mk = (id: string, poly: [number, number][]): Lasso => ({
    id,
    polygon: poly,
    createdAt: 0,
    cardAnchor: null,
    cardCode: null,
  });
  const out: Record<string, unknown> = {};
  const diffs: string[] = [];
  let cells = 0;
  let scalarHits = 0;
  let anisoHits = 0;
  // 两个场景维度：
  //  ① 圈集合 —— 退化兜底（`fallback`）路径会不会分叉
  //  ② **容差符号** —— 同号（各向同性）vs **异号**（专断那道哨兵）
  //
  // ⚠⚠ 为什么必须有**异号**这一档（造红实测替本判据发现的洞，已补）：
  //   实现里的哨兵是 `!(tolX > 0) || !(tolY > 0)`。同号容差下它**完全不可观测** ——
  //     · `tolX = tolY = 0`   ⇒ 就算删掉哨兵，`(y-cy)/0` 也是 `NaN`/`Infinity`，
  //                             而 `if (d < best)` 对 `NaN` 判 false ⇒ 结果照样 `Infinity`；
  //     · `tolX = tolY < 0`   ⇒ 两半哨兵**都**触发 ⇒ 删掉哪一半都还是 `Infinity`。
  //   ⇒ 只跑同号容差，**那道哨兵一次都没被验到**，而「容差为 0 ⇒ 不命中」这族
  //     其实是**除零**造成的、**不是**哨兵造成的（注释别记错账）。
  //   哨兵真正**吃劲**的场景只有一个：**两轴异号**（除法商是有限值 ⇒ 否则会误命中）。
  //   ⇒ 补 `异号y`（`{x: t, y: -t}`，专断 tolY 那一半）与 `异号x`（`{x: -t, y: t}`）。
  //   ⚠ 这两档在**生产里不可达**（`tapTolerance` 恒给正值），是**纯对抗性**探针；
  //     它们的唯一作用就是让那道哨兵**可被观测**，从而被钉住。
  const scenes: [string, (poly: [number, number][]) => Lasso[], (t: number) => { x: number; y: number }][] = [
    ["同号单圈", (poly) => [mk("L", poly)], (t) => ({ x: t, y: t })],
    ["同号+退化", (poly) => [mk("deg", poly), mk("big", big)], (t) => ({ x: t, y: t })],
    ["异号y", (poly) => [mk("L", poly)], (t) => ({ x: t, y: -t })],
    ["异号x", (poly) => [mk("L", poly)], (t) => ({ x: -t, y: t })],
  ];
  for (const poly of shapes) {
    for (const pt of points) {
      for (const tol of tols) {
        for (const scene of scenes) {
          const list = scene[1](poly[1]);
          const s = pickLassoAt(list, pt[1], pt[2], tol[1]);
          const spec = scene[2](tol[1]);
          const a = pickLassoAt(list, pt[1], pt[2], spec);
          const sid = s === null ? "none" : s.id;
          const aid = a === null ? "none" : a.id;
          cells += 1;
          if (sid !== "none") scalarHits += 1;
          if (aid !== "none") anisoHits += 1;
          if (sid !== aid) diffs.push(`${poly[0]}/${scene[0]}/${pt[0]}/t${tol[0]}/${sid}>${aid}`);
        }
      }
    }
  }
  out.cells = cells;
  out.scalarHits = scalarHits;
  out.anisoHits = anisoHits;
  out.diffCount = diffs.length;
  out.diffs = diffs.join(";");
  return out;
}

/**
 * 批 C1 · **P1 退化圈漏档**的行为探针（2026-10-02，总监指派）。
 *
 * ── 它钉的是哪一处 ────────────────────────────────────────────────────
 * `pickLassoAt` 的「未命中」那条路原本是**一个裸 `continue`**，
 * 位置在退化计数**之前** ⇒ 最极端的退化圈（`poly.length === 1`）在**各向异性分支**下
 * 恒 `near === false` ⇒ 每次都被丢掉，而退化计数**一次都没被加过**
 * ⇒ **日志不响、现象全无**（D6 要求的「显性化」漏了最该显性化的一族）。
 * 修法**只补痕迹**：`best` / `fallback` 的选择逐字未改。
 *
 * ── 为什么判据必须**同时**钉「不误报」的一面 ──────────────────────────
 * 只钉「该响的时候响了」⇒ 把 `degenerateMiss` 无脑写成 `+1` 也能全绿。
 * ⇒ 这里专门放了**非退化圈未命中**与**非退化圈命中**两档，它们**必须零日志**。
 *
 * ── 为什么用「捕获 `console.warn`」而不是别的办法 ─────────────────────
 * 这次要钉的**就是那条日志**。返回值在改前改后**完全相同**（命中语义没动），
 * ⇒ 任何只观测返回值的判据都会**恒绿**，等于没钉。
 * ⚠ 捕获范围只认 `[ui:hit]` 前缀：自检期间别的模块也在打日志，不过滤会串台
 *   （本仓库已有过一次「摘要串台挂到别的文档上」的同款事故）。
 *
 * ── 输出 ──────────────────────────────────────────────────────────────
 * `cases` 每项 `名字/选中结果/兜底日志数/漏档日志数`，以 `;` 连接 ⇒ 值变了就红。
 * `casesCount` 独立给出，防手滑把串截断成一小段还全绿（同 `diffCount`/`diffs` 的互印）。
 */
export function probeLassoDegenerateMissLog(): Record<string, unknown> {
  const big: [number, number][] = [
    [0.3, 0.3],
    [0.7, 0.3],
    [0.7, 0.7],
    [0.3, 0.7],
  ];
  const mk = (id: string, poly: [number, number][]): Lasso => ({
    id,
    polygon: poly,
    createdAt: 0,
    cardAnchor: null,
    cardCode: null,
  });
  // [档名, 圈集合, 探针点, 容差]
  // ⚠ 容差一律用**各向异性** spec（`{x,y}`）：单点圈在**标量**容差下是命中的
  //   （走的是旧 `distanceToPolygon` 的单点分支），那样就测不到 P1 修的那条路了。
  //   两条「不误报」档则分别用标量与各向异性，证明与分支无关。
  const cases: [string, Lasso[], [number, number], number | { x: number; y: number }][] = [
    // ↓ P1 的正例：单点圈 + 各向异性 ⇒ 恒不命中且退化 ⇒ 必须有「漏档」日志
    ["单点-各向异性", [mk("L", [[0.5, 0.5]])], [0.5, 0.5], { x: 0.05, y: 0.05 }],
    // ↓ 同一档换个探针点（离得更远）：结论必须**不变**（它压根不看距离）
    ["单点-各向异性-远", [mk("L", [[0.5, 0.5]])], [0.05, 0.95], { x: 0.05, y: 0.05 }],
    // ↓ 两点共线：面积 0 ⇒ 退化，但它**能**命中（`pts` 有 1 段）⇒ 走「兜底」那条日志。
    //   ⚠ 我第一版在这里写的是「2 点共线……同样恒不命中」—— **实测打脸**（结果是 `L/h1`）。
    //   真值只有一条：**0 段**（也就是 `poly.length === 1`）才让
    //   `anisoDistanceToPolygon` 恒给 `Infinity`。1 段就有距离、就能命中。
    //   ⇒ 这一档的真正作用是**反证边界**：漏档只发生在「0 段」这一族，不是「所有退化圈」。
    ["2点共线-各向异性", [mk("L", [[0.2, 0.2], [0.8, 0.8]])], [0.5, 0.5], { x: 0.05, y: 0.05 }],
    // ↓ 退化圈 + 正常圈并存，且正常圈**命中** ⇒ 退化那个走 miss 路，仍须留痕
    ["单点+正常圈-命中正常", [mk("deg", [[0.5, 0.5]]), mk("big", big)], [0.5, 0.5], { x: 0.2, y: 0.2 }],
    // ↓ 改前就有的那条「兜底」日志：单点圈 + **标量**容差 + 探针点落在该点 ⇒ 命中
    ["单点-标量-命中", [mk("L", [[0.5, 0.5]])], [0.5, 0.5], 0.05],
    // ↓ 以下两条是**不误报**档：非退化圈 ⇒ 一条日志都不许有
    ["正常圈-未命中-各向异性", [mk("big", big)], [0.05, 0.95], { x: 0.05, y: 0.05 }],
    ["正常圈-命中", [mk("big", big)], [0.5, 0.5], 0.05],
    // ↓ 正常圈命中 + 另有单点圈未命中 ⇒ 只该有**漏档**那一条，不该有「兜底」那一条
    ["正常圈命中+单点未命中", [mk("big", big), mk("deg", [[0.02, 0.98]])], [0.5, 0.5], 0.2],
  ];
  const rows: string[] = [];
  for (const [name, list, pt, tol] of cases) {
    const logs: string[] = [];
    const orig = console.warn;
    console.warn = ((...args: unknown[]) => {
      logs.push(args.map((a) => String(a)).join(" "));
    }) as typeof console.warn;
    let picked: string;
    try {
      const r = pickLassoAt(list, pt[0], pt[1], tol);
      picked = r === null ? "none" : r.id;
    } finally {
      // ⚠ `finally` 里必须还原：探针抛异常时漏还原会污染后续所有用例
      console.warn = orig;
    }
    // 只认 `[ui:hit]` 前缀，且按文案分两类
    const mine = logs.filter((l) => l.startsWith("[ui:hit]"));
    const hit = mine.filter((l) => l.includes("只做兜底")).length;
    const miss = mine.filter((l) => l.includes("根本没被点到")).length;
    // 任何一条 `[ui:hit]` 日志若两类都不属于，说明**文案漂移**了 ⇒ 也要红
    const other = mine.length - hit - miss;
    rows.push(`${name}/${picked}/h${hit}/m${miss}/o${other}`);
  }
  // ⭐ 探针**自带**的反常识自检（随 payload 一起回填，Rust 侧也会断）：
  //   「不误报」那一面**必须**在探针里就断掉，不能只靠 Rust 侧 pin 整串。
  //   为什么：只 pin 整串的话，把 `degenerateMiss` 无脑写成 `+1` 也能让整串对上
  //   —— 那样「非退化圈误报」这件事根本不会让任何判据变红。
  // ⚠ 这里**按档名前缀**选「纯非退化」档：`正常圈命中+单点未命中` 也以「正常圈」开头，
  //   但它**故意**含一个未命中的单点退化圈 ⇒ **应该**有 `m1`。
  //   （我第一版用「以『正常圈』开头」来选，实测直接自检误报。）
  // ⚠⚠ 第二版我写成 `/^(正常圈-未命中|正常圈-命中)\//` —— **又错了一次**：
  //   档名真值是 `正常圈-未命中-各向异性`（中间有 `-各向异性`），
  //   正则要求名字后**紧接** `/` ⇒ 只匹配到 1 档，`count` 报 1 而非 2。
  //   ⚠ 而这种错**不会让任何其它判据变红**（`cases` 串照常正确）——
  //   所以「额外字段必须自己声明期望值」，不能指望它被别的断言捎带抓到。
  const pureNonDegenerate = rows.filter((r) => /^(正常圈-未命中|正常圈-命中)/.test(r));
  return {
    cases: rows.join(";"),
    casesCount: rows.length,
    pureNonDegenerateCount: pureNonDegenerate.length,
    // 纯非退化档必须一条日志都不出（0 = 零日志）
    pureNonDegenerateLogs: pureNonDegenerate
      .map((r) => (r.match(/\/h(\d+)\/m(\d+)\/o(\d+)$/) || []).slice(1).join(""))
      .join(";"),
    // 漏档只该发生在「0 段」那一族（单点圈）；2 点圈能命中，走 h1 不走 m
    missOnlySinglePoint: rows
      .filter((r) => /\/m[1-9]\d*\//.test(r))
      .every((r) => /^(单点|正常圈命中\+单点)/.test(r)),
  };
}

/**
 * 批7 起 · 阅读页探针。
 *
 * ── 回填的几块（Rust 侧对应阅读页类 G3 判据）────────────────────────
 *   docs[]    每份样例文档：`readerPath` / `pageCount` / `paintedPages` /
 *             `overflow`（+ 溢出时 `widest`）/ `pageWidth`
 *             → `reader_no_overflow` / `reader_lazy_path_is_lazy`
 *   layout    阈值函数 + 真实布局在 960px/760px 容器下的形态
 *             → `reader_drawer_downgrade`
 *   card      **套索**产出那张卡的交互（三段式 / 溯源 / 追问入口）
 *             → `card_layered_and_cited`
 *             （⚠ `card_join_review_sets_due` / `study_mastered_updates_stats` 两条
 *              随 24d3cc8「下线复习体系、已掌握状态与置信度」一起删除 —— 它们守的
 *              按钮与命令都不存在了，本探针也不再回填 `hasJoinButton`）
 *   kindVisibility  头部「种类图例」的默认态与开灯态 → `unit_kind_visible`
 *   annot     手写批注（往返 / 撤销 / 橡皮 / 批注层两条铁律）→ `annot_*`
 *   lasso     套索（合成指针画多边形 → 出卡 + 幂等 + 落盘回填）
 *             → `lasso_click_explains` / `lasso_same_region_short_circuits`
 *             / `reader_click_idempotent`
 *
 * ── 为什么"出卡"必须走**真指针事件**而不是直接调组件方法 ────────────────
 * 能红的点之一是"出卡入口的绑定坏了 ⇒ 必须红"。若探针直接调 `openLassoCard`，
 * 那条能红验证会**假绿**（绑定坏了照样出卡）。所以这里往**真挂出来的 canvas**
 * 上派发 `pointerdown/move/up`（见 `probeLasso`），走的就是用户那条路径
 * （`InkLayer.onPointer*` → `Reader.openLassoCard`）。
 * ⚠ 重构步骤 2′：这一条原来对的是**区域热区**的 `el.click()`；热区链删除之后改由
 *   套索承担**同一个语义** —— 绑定一断，`lassoCardsAfter` 就不增，判据当场红。
 *
 * ⚠ 2026-10-22：原来这一段的标题是"为什么容器宽度是写死的 960/760" ——
 *   那套判据量的是「可用宽 960 ⇒ 右栏、760 ⇒ 抽屉」。右栏与抽屉**都已删除**
 *   （master 拍板：卡片改成页面正中的浮层、一次一张），所以：
 *     · `isDrawerLayout` / `applyLayout` / `layoutMode` 三个符号不再存在 ⇒ 相关判据整块删；
 *     · 正文宽度不再是"锁死的 720"而是随窗口变化 ⇒ `contentWidth*` 三条判据一并删
 *       （**它们守的不变量本身消失了**，留着只会量到无关的差）；
 *     · 新增的替代判据：**卡片位在滚动容器之外且是 `position:fixed`**
 *       （即"卡片不随正文滚动"），见 G5③。
 */
async function probeReader(): Promise<Record<string, unknown>> {
  const out: Record<string, unknown> = {};
  const docs: Record<string, unknown>[] = [];
  const layout: Record<string, unknown> = {
    /**
     * 浮动卡片的几何判据（替代已删的抽屉/宽度三组）。
     *
     * `cardIsFixed`：浮层根的计算样式是 `position: fixed` ⇒ 不随正文滚动。
     * `cardOutsideScroller`：浮层根**不在** `.reader__doc-scroll` 里
     *   （在里面的 `fixed` 也会被 `overflow: clip` 裁掉，等于白设）。
     * 两条必须同时成立 —— 只断 `fixed` 的话，把浮层挂进滚动容器照样绿。
     */
    cardIsFixed: false,
    cardOutsideScroller: false,
    cardCoversViewport: false,
    cardDiag: "",
    /**
     * 工具栏吸顶（2026-10-22 · master 第 7 条「只钉工具栏，文件名让位给正文」；
     * 2026-11-19 · master 追加「把学习区的工具栏移动到紧贴上框，不要留空隙」）。
     *
     * `toolrailSticky`：`.reader__toolrail` 的 `position` 必须是 `sticky` 且 `top: 0`。
     * `toolrailInPage`：它必须是**页面（`.page-reader`）的直接子元素**、且排在
     *   `.page-reader__head` **之前** —— 页面第一行就是工具带，文件名行在它下面。
     *   （2026-11-19 前的旧口径是"正文滚动容器的直接子元素"，那时它吸顶后会停在
     *   y=76，距顶栏底还差 24px，正是用户看到的那道缝。）
     * `toolrailFlushTop`：**真的贴住了内容区顶边**（`railRect.top - appRect.top <= 1`）。
     *   这一条才是「不要留空隙」本身；只断前两条会出现"结构对、缝还在"。
     * `toolrailGapPx`：实测缝隙（整像素），红的时候一眼知道差多少。
     * `toolrailDiag`：`position` / `top` / 父节点类名 / gap，红的时候能看出错在哪一环。
     */
    toolrailSticky: false,
    toolrailInPage: false,
    toolrailFlushTop: false,
    toolrailGapPx: -1,
    toolrailDiag: "",
  };
  out.layout = layout;

  const cells: HTMLElement[] = [];
  const readers: Reader[] = [];

  // ── 批 5：打开一份文档到底卡不卡，必须有个能证伪的量 ─────────────────────
  //
  // 这次整改的全部结论都是**时间**（打开 1.3 s 后自动开工、连跑 8 分 14 秒、
  // 每页 60–100 ms 顿挫），而全库此前一处长任务观测都没有 ⇒ 任何"现在不卡了"
  // 的说法都无法被证伪，改回旧写法照样让 tsc / eslint / 审计脚本全绿。
  //
  // 口径：只量**主线程长任务**（连续占用 ≥50 ms）。不量帧率 —— 离屏宿主里
  // `scrollHeight == clientHeight` 滚不动，量出来的滚动指标不可复现
  // （见 `selftest` 里那条"离屏宿主量滚动性能不可靠"的既有结论）。
  //
  // 先自证"观测器真的能记到我亲手造的一次停顿"，否则下面那个 0 是假绿。
  {
    const sc = await jankSelfCheck();
    jankReset();
    out.jankSelfCheck = sc;
  }

  try {
    const samples: SampleDoc[] = await studySampleDocs();
    // 批 1b：`probed` 只按 **format** 索引。
    // 原来还有一份 `probedByName`（S5-6 的公式入口探针要按文档名点**具体某一份**）
    // 与 `perDoc`（映射抽样要按文档轮转取）—— 两者都已随锚点链删除。
    const probed: Record<string, Reader> = {};

    for (const d of samples) {
      // 图片没有文字层（T_ref 与 T_dom 都是空串），不参与判据1（与它同一口径）。
      if (d.format === "image") continue;

      const cell = document.createElement("div");
      cell.className = "study-reader-probe-cell";
      // 960 = 1200 主窗 − 240 侧栏 ⇒ 契约里的"可用宽 ≥900 ⇒ 右栏"那一档。
      cell.style.width = "960px";
      cell.style.overflow = "hidden";
      host().appendChild(cell);
      cells.push(cell);

      // `empty` 必须回填：0 字节 txt 的 Unit 数**本来就该是 0**。
      // 不回填的话 Rust 侧无法区分"空文档（正确）"与"夹具生成坏了（异常）"，
      // 只能把两者一起判红 —— 那是判据的缺陷，不是产品的缺陷。
      const row: Record<string, unknown> = { format: d.format, name: d.name, empty: d.empty };
      try {
        // ── 批 5：开卷期间的主线程停顿（逐份文档量）────────────────────────
        // 起点在 `new Reader(...)` **之前**：构造函数就 `void this.renderDoc(path)`，
        // 整条打开链（读元数据 / 建页盒 / 首屏像素）全在这一段里。
        jankReset();
        const reader = new Reader(cell, d.path);
        readers.push(reader);
        await reader.ready;
        // ⚠ 必须等一个宏任务之后再取（`jankStats()` 内部已经 await 了）：
        //   Long Tasks 条目是异步派发的，`ready` 刚 resolve 时最后一条常常还没到。
        const jank = await jankStats();
        row.jank = jank;

        // 走了哪条打开路径 —— 两条路的 DOM 几乎一样，不回填就只能靠二分排查
        row.readerPath = reader.readerPath;
        // 懒路径的**可断言**事实：页容器总数 vs 已经画出像素的页数。
        // "按需加载"若要成为判据，就必须能被数出来 —— 否则它只是文档里的一句话。
        row.pageCount = reader.el.querySelectorAll('.study-doc__page').length;
        row.paintedPages = reader.el.querySelectorAll(
          '.study-doc__page-img,.study-doc__canvas',
        ).length;
        const main = reader.el.querySelector(".reader__main") as HTMLElement | null;
        row.overflow = main
          ? { scrollWidth: main.scrollWidth, clientWidth: main.clientWidth }
          : { scrollWidth: 0, clientWidth: 0 };
        // 溢出时**必须指名是谁撑破的**：只给两个数字（1121/576）无法定位，
        // 而"谁最宽"在 DOM 里现成可查。判定仍在 Rust，这里只回填事实。
        if (main && main.scrollWidth > main.clientWidth) {
          row.widest = widestIn(main);
        }
        // PDF 的关键事实（排查溢出用；对非 pdf 恒为 0）：
        //   pageWidth —— 页面本体多宽（100% 时正好等于阅读栏可用宽；2026-11-14
        //   起 `fitScale` 不再乘 1.4 上限，所以它随容器走，不再是固定的 833px），
        //   溢出到底是不是它。
        row.pageWidth =
          (reader.el.querySelector(".study-doc__page") as HTMLElement | null)?.offsetWidth ?? 0;

        probed[d.format] = reader;
        // ── 2026-10-22：原来的「抽屉降级（S7-3）」整块删除 ──────────────────
        // 它把容器宽改到 760 再调 `applyLayout()` 量 `layoutMode` 与正文内容宽。
        // 抽屉已删（拍板 6「直接删掉」），`applyLayout`/`layoutMode`/`isDrawerLayout`
        // 也随之删除 ⇒ 这段代码在新契约下**没有可测的东西**。
        // 替代判据（浮层 `position:fixed` 且不在滚动容器里）在 G5③，见函数末尾。
      } catch (e) {
        row.error = errText(e);
      }
      docs.push(row);
    }

    // ── 缺陷1 的守门人：pdf.js 的图像解码资产**取得到吗**（2026-09-29）──────
    //
    // ── 为什么"资产"要单设一条断言 ─────────────────────────────────────────
    // pdfjs-dist 6.x 把 **JBIG2 与 CCITT G4** 的解码合并进同一个 wasm 解码器，
    // 资产由宿主提供（`getDocument({ wasmUrl, useWasm })`，见 `pdf.ts`）。
    // 不提供时的行为是**静默**的：取 wasm 404 → 退 JS 兜底也 404 →
    // `throw new Jbig2Error(...)` → `getOperatorList` **跳过该 XObject**，
    // 整页渲染成**空白**，只在控制台留一条 warning。
    // 而页数、文本层、锚点数、区域检测**全都正常** —— 实测 699 页扫描书里
    // **628 个 CCITT 页全白 / 71 个 JPEG 页正常**。
    // 换言之：这个失效模式**没有别的观测面**，不专门断它就只能靠人肉翻页发现。
    //
    // 判据用与生产**同一个函数**（`pdfWasmUrl()`）取 URL —— 自检自己拼一份 URL 的话，
    // 两边漂移时"自检绿 + 渲染空白"会同时成立。
    {
      const wasm: Record<string, unknown> = {};
      try {
        const base = pdfWasmUrl();
        wasm.url = base;
        const files: Record<string, unknown>[] = [];
        for (const f of ["jbig2_nowasm_fallback.js", "openjpeg_nowasm_fallback.js"]) {
          try {
            const res = await fetch(base + f);
            const buf = await res.arrayBuffer();
            files.push({
              file: f,
              ok: res.ok,
              status: res.status,
              contentType: res.headers.get("content-type") ?? "",
              bytes: buf.byteLength,
            });
          } catch (e) {
            files.push({ file: f, ok: false, error: errText(e) });
          }
        }
        wasm.files = files;
      } catch (e) {
        wasm.error = errText(e);
      }
      out.pdfWasm = wasm;
    }

    // ── 缺陷2 的另一半：单元「种类」在界面上是否**仍然可区分**（批 1b 收窄）──
    //
    // ⚠ 批 1b：这条判据原来的对象是**锚点上的 `data-unit-kind`**（不同 kind 的描边
    //   颜色必须不同）。锚点链已删 ⇒ 「锚点那一半」的守门对象**消失了**；
    //   按 §0.5 的通用原则（语义要保住、数据源可以换）收窄到唯一剩下的那一半 ——
    //   头部「种类图例」。守的性质不变：**种类之间确实不同**。
    //   ① 默认态仍然**无痕**（图例 `display: none`）—— 批4/批7 的硬契约，
    //      不许为了"看得见"把它破了；
    //   ② 打开「显示可点区域」后，**不同 kind 的颜色必须不同**
    //      （`styles.css` 的「种类可见化」一节按 `data-kind` 给出色值）。
    //
    // ⚠ `distinctColors` 用"颜色种数 == 图例项数"来断，而不是逐个比对字面色值：
    //   色值是 `styles.css` 的令牌，改配色不该让这条断言变红；它要守的是
    //   "**种类之间确实不同**"这个性质。
    {
      const md = probed["md"] ?? null;
      const rec: Record<string, unknown> = {};
      if (md) {
        const legend = (): HTMLElement | null =>
          md.el.querySelector<HTMLElement>(".reader__legend");
        const legendDisplay = (): string => {
          const l = legend();
          return l ? getComputedStyle(l).display : "?";
        };
        const items = (): HTMLElement[] =>
          Array.from(md.el.querySelectorAll<HTMLElement>(".reader__legend-item"));
        rec.defaultLegendDisplay = legendDisplay();
        rec.defaultItemCount = items().length;
        // ⚠ 2026-11-18 ·「圈选永久保留」修复把「显示圈选」的**默认改成了"开"**
        //   （master 拍板「1 开」：看不见圈正是本次要根治的病）。
        //   ⇒ 这颗按钮现在的语义变成"**关灯**"：点一下 = 隐藏，再点一下 = 恢复。
        //   本段的口径随之反转，字段名也改成 `off*`，免得后来人按旧名字误读。
        //   （旧口径是"默认隐藏 ⇒ 开灯 ⇒ 复原"，判据在 Rust 侧 `unit_kind_visible`。）
        // ⚠ 用 `el.click()` 而非合成鼠标事件：这是**顶栏里的普通按钮**，不与任何
        //   叠加层重叠 ⇒ 没有命中测试的可用性风险（`el.click()` 的老坑是点在**被覆盖**
        //   的元素上、绕过命中测试后"看起来点到了"）。
        const btn = md.el.querySelector<HTMLButtonElement>(".reader__toggle");
        btn?.click();
        await new Promise((r) => setTimeout(r, 60));
        rec.offLegendDisplay = legendDisplay();
        rec.offItemCount = items().length;
        btn?.click();
        await new Promise((r) => setTimeout(r, 60));
        rec.restoredLegendDisplay = legendDisplay();
        rec.restoredItemCount = items().length;
        // 图例项与配色在**可见态**采（默认态就是可见，点两次已复原到这里）。
        const its = items();
        rec.onItemCount = its.length;
        const colors = new Map<string, string>();
        for (const it of its) {
          const k = it.dataset.kind ?? "";
          const c = getComputedStyle(it).getPropertyValue("--anchor-kind-color").trim();
          if (k && c) colors.set(k, c);
        }
        rec.kindsSeen = [...colors.keys()].sort();
        rec.colors = Object.fromEntries([...colors.entries()].sort());
        rec.distinctColors = new Set(colors.values()).size;
        rec.toggleText = btn?.textContent ?? "";
      } else {
        rec.error = "md 的阅读页未渲染";
      }
      out.kindVisibility = rec;
    }
    // ── G5② · 卡片位不随正文滚动（2026-10-22 改成浮层几何判据）───────────────
    //
    // ── 为什么是**结构/几何**判据而不是"滚一下看位置变没变"（三次踩坑的结论）──
    // 想做的行为判据是"滚动正文后卡片位的 `top` 不变"。它**做不到可信**：
    //   ① 滚错元素：结构是 `.reader__main`（flex 外框）> `.reader__doc-scroll`
    //      （**滚动条在它身上**）> `.reader__doc`。滚 `.reader__main` 时 `scrollTop`
    //      恒为 0 ⇒ "位置没变"**恒真**。这个假绿是做能红时当场抓到的。
    //   ② 换成真滚动容器后**滚不动**：离屏宿主按内容高度铺开 ⇒ `scrollHeight == clientHeight`。
    //      钉了 cell / `.reader` / `.reader__main` / 滚动容器自己四处高度都无效。
    //  ⇒ 不做行为判据，改判**机理**：
    //
    // 2026-10-22 之前卡片位是右栏里的一个 `<aside>`，判据是"它不是滚动容器的后代"。
    // 现在卡片位是**浮层**（`position: fixed` 的 `.kmp-float`），所以判据变成三条：
    //   ① `position` 必须是 `fixed` —— 这才是"不随正文滚动"的直接机理；
    //   ② 不能是 `.reader__doc-scroll` 的后代 —— `fixed` 元素若落在 `overflow: clip`
    //      的滚动容器里会被**裁掉**，样式照样是 fixed ⇒ 只断 ① 会假绿；
    //   ③ 要覆盖可视区（`inset: 0`）—— 否则"页面正中"摆不住。
    //
    // ⚠ 前提：量之前必须**先开一张卡**（浮层是懒建的，没卡就没有可量的元素）。
    //   所以这里主动调 `appendCard` 造一张最小卡，量完立刻 `closeFloatCard` 收掉，
    //   不给后面的探针留副作用（后面几条探针各自重开 reader，互不影响）。
    {
      const reader = probed["md"];
      const layout = out.layout as Record<string, unknown>;
      const scroller = reader?.el.querySelector<HTMLElement>(".reader__doc-scroll") ?? null;
      const host = reader?.el ?? null;
      if (reader && host && scroller) {
        const layer = openFloatCard(host, { title: "自检夹具卡" });
        try {
          const cs = getComputedStyle(layer.layer);
          layout.cardIsFixed = cs.position === "fixed";
          layout.cardOutsideScroller = !scroller.contains(layer.layer);
          // 覆盖可视区：浮层根的宽高都必须 ≥ 视口（`inset:0` 的直接后果）。
          const r = layer.layer.getBoundingClientRect();
          layout.cardCoversViewport =
            r.width >= window.innerWidth - 1 && r.height >= window.innerHeight - 1;
          layout.cardDiag =
            `position=${cs.position} width=${Math.round(r.width)}/${window.innerWidth}` +
            ` height=${Math.round(r.height)}/${window.innerHeight}`;
        } finally {
          layer.close();
        }
      } else {
        layout.cardDiag = "取不到阅读页根或正文滚动容器";
      }
    }

    // ── G5③ · 工具栏吸顶（2026-10-22 · master 第 7 条；2026-11-19 改判据）──
    //
    // 为什么必须有这条：改造前工具栏挂在 `.page-reader__head`（正文滚动容器**之外**），
    // 滚到第二屏就再也看不见「笔 / 橡皮 / 套索 / 撤销」—— 而**所有既有度量都看不见这种错**：
    // 元素存在、尺寸正常、不溢出、对比度够、不重叠，截图停在首屏也全绿。
    //
    // ★ 2026-11-19 改判据（master：「把学习区的工具栏移动到紧贴上框，不要留空隙」）：
    //   工具栏从「`.reader__doc-scroll` 的第一个子元素」改成「`.page-reader` 的第一个
    //   子元素、排在文件名行之前」。改之前的实测：吸顶后停在 y=76，顶栏底是 52，
    //   中间那 24px 就是用户看到的那道缝（来自 `.app-content` 的上内距）。
    //   于是断言从「是滚动容器直接子元素」换成三条**几何与结构**都能查的事实：
    //   ① `position: sticky` + `top: 0`（还是靠它贴住）；
    //   ② 它是 `.page-reader` 的直接子元素、且排在 `.page-reader__head` 之前
    //      （页面第一行 = 工具带，文件名行让位到它下面）；
    //   ③ 视觉上真的贴住内容区顶边：`railRect.top - appRect.top <= 1`
    //      —— 这一条才是 master 那句话本身。少它就会出现"结构对、缝还在"。
    // ⚠ 不做"滚一下看 top 变没变"的行为判据：离屏宿主里 `scrollHeight == clientHeight`
    //   滚不动 ⇒ 「没变」恒真（卡片那条判据的三次踩坑已记过同一结论）。
    {
      const reader = probed["md"];
      const layout = out.layout as Record<string, unknown>;
      const rail =
        reader?.el.querySelector<HTMLElement>(".reader__toolrail") ?? null;
      if (rail) {
        const cs = getComputedStyle(rail);
        layout.toolrailSticky = cs.position === "sticky" && cs.top === "0px";
        const pageEl = reader?.el ?? null;
        const headEl =
          pageEl?.querySelector<HTMLElement>(".page-reader__head") ?? null;
        layout.toolrailInPage =
          !!pageEl &&
          rail.parentElement === pageEl &&
          !!headEl &&
          rail.compareDocumentPosition(headEl) ===
            Node.DOCUMENT_POSITION_FOLLOWING;
        // 贴住内容区顶边：`#app-content` 的 rect 顶就是内容区顶（顶栏底下那条线）。
        const appEl = pageEl?.parentElement ?? null;
        const railTop = rail.getBoundingClientRect().top;
        const appTop = appEl ? appEl.getBoundingClientRect().top : NaN;
        const gap = Number.isFinite(appTop) ? railTop - appTop : NaN;
        layout.toolrailFlushTop = Number.isFinite(gap) && gap <= 1;
        layout.toolrailGapPx = Number.isFinite(gap) ? Math.round(gap) : -1;
        layout.toolrailDiag =
          `position=${cs.position} top=${cs.top} parent=.${rail.parentElement?.className ?? "?"} gap=${Number.isFinite(gap) ? Math.round(gap) : "?"}px`;
      } else {
        layout.toolrailDiag = "取不到工具栏";
      }

      // ── 批 7（2026-11-14）· 图标带的两条硬约束 ──────────────────────────
      // 为什么要断言：这一版把工具栏从"文字胶囊 + 自动换行"改成"图标 + 单行"，
      // 而单行是**靠 CSS 撑住**的 —— 哪天有人给 `.reader__rail-row` 加了
      // `flex-wrap: wrap`，或者给某颗按钮忘了写 `data-tip`，
      // 页面上仍能看（按钮还在、还能点），但"永远单行"和"每颗图标都有说明"
      // 这两条承诺就悄悄失效了。所以必须在这里钉死。
      //
      // ⚠ 查的是 `.reader__rail-row` 而不是 `.reader__toolrail`：
      //   `.reader__toolrail` 现在是 `wrap`（为了 `.reader__notice` 能独占一行），
      //   真正要"不换行"的是里面那一条按钮行。查错对象会得到一个永远为假的断言。
      const row = rail?.querySelector<HTMLElement>(".reader__rail-row") ?? null;
      layout.railSingleRow = !!row && getComputedStyle(row).flexWrap === "nowrap";
      layout.railRowDiag = row
        ? `flexWrap=${getComputedStyle(row).flexWrap} children=${row.children.length}`
        : "取不到 .reader__rail-row";
      // 每颗按钮都要有非空的 `data-tip`。范围只取这一行里可见的按钮：
      // 笔盒面板里的色块也在 `rail` 里，但它们本来就带自己的说明，
      // 而且面板关掉时 `hidden` 了 —— 对"隐藏的东西"提要求没有意义。
      const tipBtns = row
        ? Array.from(row.querySelectorAll<HTMLElement>("button:not([hidden])"))
        : [];
      const missing = tipBtns.filter((b) => !(b.dataset.tip ?? "").trim());
      layout.railTips = tipBtns.length > 0 && missing.length === 0;
      layout.railTipsDiag =
        `buttons=${tipBtns.length} missing=${missing.length}` +
        (missing.length
          ? ` (${missing.map((b) => b.dataset.role || b.className).join(", ")})`
          : "");

      // ── ★ 2026-11-19（master 要求）：进文档后必须有一颗「返回学习区」 ──────
      //
      // 为什么要有这条判据：这颗按钮是**唯一不依赖左侧全局导航栏**的出口。
      // 沉浸态下侧栏整个藏起来，没有它就只能先退出沉浸再回书架。
      // 光"存在"还不够，还要钉两条容易悄悄坏掉的约束：
      //   ① 它必须钉在左段**外面**（不在 `.reader__rail-scroll` 里）。
      //      放进去的话，工具带往右滑一段之后它就被滑走了 —— 而它是
      //      "急着用必须立刻找到"的按钮，被滚走的症状是"我以为没有这个功能"。
      //      这条能变红的方式很实在：把它挪进 `left`（或把 `left` 的边界改掉）。
      //   ② 它必须带非空的 `data-tip`（图标没有文字，说明就是它唯一的名字）。
      //      `railTips` 那条已经覆盖了这一行里所有按钮，这里再单点一次是因为
      //      它坏了之后"整条 tips 判据"只会说"某颗缺"，不会告诉你缺的是哪颗
      //      —— 而缺一颗就等于这个功能对用户不存在。
      const backBtn = rail?.querySelector<HTMLElement>("[data-role='reader-back']") ?? null;
      const railScroll = rail?.querySelector<HTMLElement>(".reader__rail-scroll") ?? null;
      layout.railBackPresent = !!backBtn;
      layout.railBackTip = (backBtn?.dataset.tip ?? "").trim();
      layout.railBackOutside =
        !!backBtn && !!railScroll
          ? !railScroll.contains(backBtn)
          : false;
      layout.railBackFirst =
        !!backBtn && !!row
          ? (() => {
              const first = row.querySelector<HTMLElement>("button:not([hidden])");
              return !!first && first === backBtn;
            })()
          : false;
      layout.railBackDiag =
        `present=${layout.railBackPresent} outsideScroll=${layout.railBackOutside} ` +
        `first=${layout.railBackFirst} tip="${layout.railBackTip}"`;
    }

    // ── 重构步骤 3 · 手写批注探针 ─────────────────────────────────────────
    // 放在**最后**：④ 会临时把 ink canvas 拆掉再量一次容器文本（有副作用），
    // 前面几条都不该受影响，所以它必须是最后动 DOM 的那一个。
    //
    // ── T43 第一批 · 基底从 pdf 换到 docx ────────────────────────────────
    // 为什么能换：①②③ 与 9a 走的是 `AnnotStore`（纯落盘，不碰 DOM/渲染）；
    // ④⑤ 查的 canvas 首选 `reader.docEl`，而非 PDF 文档的墨迹层挂在
    // `docEl` 下（Reader.ts:1055 `docFormat!=='pdf'` ⇒ `mountInkForPage(doc, HTML_DOC_PAGE)`，
    // HTML_DOC_PAGE=1 与本探针的 PAGE=1 同页 ⇒ 套索探针的 resetAnnot(1)
    // 会顺手清掉本探针 9a 留下的圈，状态不串）。⑤ 的断言本来就写成
    // "页像素 canvas **若存在**才查类名"（mod.rs 防 flaky 那条）⇒ docx 无页 canvas 也成立。
    // 为什么该换：平板 WebView 渲染不出 PDF ⇒ 旧基底下这 5 条在平板恒因环境红（T27）。
    // 换基底后它们在平板被**真测**；探针挂掉时 mod.rs 的 error 守卫让 5 条全红（不假绿）。
    {
      const docxReader = probed["docx"];
      const docxDoc = samples.find((s) => s.format === "docx");
      out.annot =
        docxReader && docxDoc
          ? await probeAnnot(docxDoc.path, docxReader)
          : { error: "docx 阅读页或样例不存在，无法探批注" };
    }

    // ── 2026-11-18：HTML 套索内容类型分流探针**已删除** ──────────────────────
    // 它守的是"书里自己画圈时，圈到公式取 TeX、圈到图取字节"那条链路。书里自己
    // 画圈的路线按 master 拍板「彻底删」后，这条链路的入口没了 ⇒ 探针一并删除，
    // 配套的三条判据（`html_lasso_formula_takes_source` / `html_lasso_image_takes_bytes`
    // / 依赖前端探针的部分）也删。**后端 `study_region_explain` 的载荷不变量
    // （"pagePngB64 / htmlText / htmlImageB64 必须恰好一个"）仍然由纯后端的
    // `html_lasso_exactly_one_payload` 守着，没有失去覆盖。**

    // ── 重构步骤 4 · 套索探针 ────────────────────────────────────────────
    // 紧跟批注探针之后：它对首页的批注做 `resetAnnot`，所以必须排在批注探针**之后**
    // （否则会把批注探针刚写的笔迹清掉）。批注探针的事实已在上面回填完，互不影响。
    //
    // ── T43 第二批 · 基底 pdf→docx ─────────────────────────────────────
    // 套索走 docxImageTarget() 圈内嵌图 ⇒ 出的卡与 PDF 抠图卡同构（imagePath/
    // 视觉通道/image-formula）⇒ lasso 族判据零改动。⚠ probeCard 必须跟着换
    // （它读的就是本探针刚投进右栏的那张卡）—— 两块是机械耦合，同批换。
    {
      const docxReader = probed["docx"];
      const docxDoc = samples.find((s) => s.format === "docx");
      out.lasso =
        docxReader && docxDoc
          ? await probeLasso(docxDoc.path, docxReader)
          : { error: "docx 阅读页或样例不存在，无法探套索" };
    }

    // ── 批8 · 卡片交互（三段式 / 溯源高亮 / 追问入口）──
    // ⚠ 2026-11-18：出卡改由**点已有痕迹**驱动（书里不再自己画圈）⇒ 这一段必须
    //   排在套索探针**之后**：它读的是浮层里**已经被点开的那张卡**。
    // ⚠ T43 第二批：与套索探针同基底（docx）。S8-2 的 .hit 高亮依赖 `.study-doc__page`
    //   （jumpToRegion），html 文档没有页元素 ⇒ mod.rs 侧按 docFormat 分流（裁决 1），
    //   探针只负责**如实回填** docFormat + hit 计数。
    {
      const docxReader = probed["docx"];
      const docxDocFmt = samples.find((s) => s.format === "docx")?.format ?? "docx";
      out.card = docxReader
        ? await probeCard(docxReader, docxDocFmt)
        : { error: "docx 阅读页未渲染，无法探卡片交互" };
    }

    // ── 需求 C · 批 C1 · 全量位图任务（**必须是最后一条**：它会真的往盘上写位图）──
    {
      const pdfDoc = samples.find((s) => s.format === "pdf") ?? null;

      out.bitmapJob = pdfDoc
        ? await probeBitmapJob(pdfDoc.path)
        : { error: "样例里没有 pdf，无法探「制作页面位图」任务" };
      // 纯函数真值表（不碰 DOM、不碰磁盘）—— 它决定"什么时候自动起任务"
      out.fillRules = probeFillRules();
      // A 系列 9a：套索命中测试的真值表
      out.hitRules = probeHitRules();
    }
  } catch (e) {
    out.error = errText(e);
  } finally {
    for (const r of readers) r.unmount();
    for (const c of cells) c.remove();
  }

  out.docs = docs;
  return out;
}

/** 逐份渲染样例文档并把结果回填给 Rust。 */
/**
 * T33：**主壳侧栏**折叠探针。
 *
 * ⚠ 它测的是**主壳**的 `.sidebar`（`main.ts:49` 挂在 `.app-shell` 下），
 *   **不是**阅读页内部的东西 ⇒ 直接在 `document` 上取，不走 `Reader`。
 *
 * ── 为什么必须打桩 `innerWidth` 而不是直接 toggle class ────────────────
 * 直接切 class 测的是"我的手"，不是**产品那条自动分支**。
 * 这里把 `innerWidth` 打桩成窄值 + **派发真 `resize`** ⇒ 走的是运行时那条监听。
 * 打完再还原（含 `localStorage` 快照），**不留痕**。
 */
function probeSidebar(): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  try {
    const el = document.querySelector<HTMLElement>(".sidebar");
    out.found = el !== null;
    if (!el) return out;
    const toggle = el.querySelector<HTMLButtonElement>(".sidebar__toggle");
    out.toggleFound = toggle !== null;

    // ① 前置锚点：**当前（宽屏）下宽度确实该是 240，且此刻没收起** ——
    //    没有这一步，"窄屏变窄了"在功能全挂时也会成立（恒真）。
    const w0 = window.innerWidth;
    out.wideInnerWidth = w0;
    out.autoWideNarrow = isSidebarNarrow(w0);
    out.widthWide = Math.round(el.getBoundingClientRect().width);
    out.collapsedAtStart = el.classList.contains("sidebar--collapsed");

    // ② 窄屏：确保"没手动切过" ⇒ 走**自动**分支
    const saved = localStorage.getItem(SIDEBAR_COLLAPSED_KEY);
    localStorage.removeItem(SIDEBAR_COLLAPSED_KEY);
    const desc = Object.getOwnPropertyDescriptor(window, "innerWidth");
    Object.defineProperty(window, "innerWidth", { value: 1000, configurable: true });
    window.dispatchEvent(new Event("resize"));
    out.narrowAutoCollapsed = el.classList.contains("sidebar--collapsed");
    out.widthNarrow = Math.round(el.getBoundingClientRect().width);
    out.ariaExpandedNarrow = toggle?.getAttribute("aria-expanded") ?? "";

    // ③ 折叠后导航仍可用：按钮仍在（可见）且点它能展开回去
    out.toggleVisibleNarrow = !!toggle && toggle.getBoundingClientRect().width > 0;

    // ③-B 2026-10-22（master 清单第 4 条）：**收起态不许有一个子元素横向溢出窄条**。
    //
    // 为什么这条判据是必要的：上一版把折叠按钮留在品牌行里，[logo 36] + gap 12 +
    // [按钮 24] = 72px 塞进 56px 的窄条 —— class 加对了、`widthNarrow` 也是 56、
    // 按钮 `width > 0` 也成立，**上面每一条断言全绿**，但屏幕上就是挤出去了。
    // "变窄了"和"装得下"是两件事，必须分开量。
    //
    // 量法：取窄条内每个直接子元素（含品牌、折叠行、导航区、底部卡片）的
    // getBoundingClientRect，用**相对窄条左边缘**的 right 减去窄条可用宽度。
    // 不用 scrollWidth（在 overflow:visible 的 flex 容器上它不会长大，量不到溢出）。
    // 容差 1px：亚像素取整。
    {
      const box = el.getBoundingClientRect();
      const cs = getComputedStyle(el);
      const padL = parseFloat(cs.paddingLeft) || 0;
      const padR = parseFloat(cs.paddingRight) || 0;
      const avail = box.width - padL - padR;
      let worst = 0;
      let worstCls = "";
      for (const child of Array.from(el.children)) {
        const r = (child as HTMLElement).getBoundingClientRect();
        // 只算横向越界；纵向（滚动区内容超出）与本次无关
        const over = r.width > avail + 1 ? r.width - avail : 0;
        if (over > worst) {
          worst = over;
          worstCls = (child as HTMLElement).className || child.tagName;
        }
      }
      out.collapsedAvailWidth = Math.round(avail);
      out.collapsedOverflowPx = Math.round(worst);
      out.collapsedOverflowChild = worstCls;
      out.collapsedNoOverflow = worst <= 1;
    }

    toggle?.click();
    out.clickExpands = !el.classList.contains("sidebar--collapsed");
    out.widthAfterClick = Math.round(el.getBoundingClientRect().width);

    // ④ 手动覆盖自动：点过之后 localStorage 有值 ⇒ 再 resize 到宽屏也**不该自动改**
    Object.defineProperty(window, "innerWidth", { value: 1400, configurable: true });
    window.dispatchEvent(new Event("resize"));
    out.manualOverrideKeptExpanded = !el.classList.contains("sidebar--collapsed");

    // ⑤ aria-current 仍正确（收起与否都不该破坏它）
    out.ariaCurrentCount = document.querySelectorAll('.sidebar .nav-item[aria-current="page"]').length;
    out.ariaCurrentHref =
      document.querySelector('.sidebar .nav-item[aria-current="page"]')?.getAttribute("href") ?? "";

    // 还原（不留痕）
    if (desc) Object.defineProperty(window, "innerWidth", desc);
    if (saved === null) localStorage.removeItem(SIDEBAR_COLLAPSED_KEY);
    else localStorage.setItem(SIDEBAR_COLLAPSED_KEY, saved);
    window.dispatchEvent(new Event("resize"));
    out.widthRestored = Math.round(el.getBoundingClientRect().width);
  } catch (e) {
    out.error = errText(e);
  }
  return out;
}

/**
 * ★ W2-2 · 2026-10-03 · 学习区**列表页**（`Study.ts`）的运行时探针。
 *
 * ── 为什么是这一条（它守的是本页最坏的一种「静默失效」）──────────────────
 * `Study.ts` 的导入路径（`importPaths`）在**部分成功**时有两个只有用户能看见的后果：
 *   ① 失败文案必须**如实说**「已导入 N 份，第 N+1 份起失败」——
 *      原写法一律说「导入失败」，而前 N 份**已经在清单里**（`refresh` 会显示出来）
 *      ⇒ **报错内容与真实结果相反**；
 *   ② `busy` 必须在 **`finally`** 里释放 —— 它一旦泄漏，这张页面**从此再也不接受任何导入**，
 *      而用户只看到一行淡淡的「上一次导入还没完成，请稍候…」，永远等不到「稍候」结束。
 *  ① 已被 `study_import_honesty_tests`（`mod.rs` 的 `#[cfg(test)]`）用**读源码**钉住；
 *  ② **此前无人钉**，而它比 ① 更狠（① 一次误导，② 永久卡死）。
 *
 * ── ⭐ 为什么**不注入故障**，而是**用真路径造真故障** ────────────────────
 * 正常路径里异常分支根本不进 ⇒ 只跑正常路径的判据**恒绿**（D4），所以必须制造失败。
 * ⚠ 前三版都去拦 `window.__TAURI_INTERNALS__.invoke`，**四条路全被环境堵死**（逐字实测）：
 *   ① `internals.invoke = …`            → `Cannot assign to read only property 'invoke'`
 *   ② 复制描述符后 `defineProperty` 覆盖 → `Cannot redefine property: invoke`
 *   ③ `new Proxy(internals, {get})`     → **代理不变量**：目标上「不可写且不可配置」的
 *      自有数据属性，代理**必须**返回真实值 ⇒ 规范层面就不允许
 *   ④ 连 `window.__TAURI_INTERNALS__` 本身也是 `Cannot redefine property`（non-configurable）
 *   ⇒ **Tauri 刻意冻结了整条通道** ⇒ 拦 IPC 这条路**彻底不可行**（不是我们写错）。
 * ✅ 改用**真故障**：`importPaths([<一份真实样例路径>, <一个不存在的路径>])`
 *   —— 第 1 份**真的**导入成功（真 IPC、真落盘），第 2 份**真的**因文件不存在而失败。
 *   ⇒ 走的是**与用户完全相同**的那条代码路径，判据读的位置**就是**病灶的位置（D22）。
 * 📌 副作用收在隔离根里：自检本来就把学习区根指向 `%TEMP%/kmp-study-st`
 *   （基线日志「样例已生成 8 份于 …Temp\kmp-study-st\docs」可证），⛔ 不碰用户真目录。
 *
 * ── 只回填**事实**，判定在 Rust（批3/批4 同一分工）────────────────────────
 * 前端若自己判「文案是否诚实」，两处一漂移就会「绿着报错」。
 */
async function probeStudyImportPartial(realSamplePath: string): Promise<Record<string, unknown>> {
  const out: Record<string, unknown> = {};
  const cell = document.createElement("div");
  document.body.appendChild(cell);

  // ⚠ `importPaths` 是 `private`：TS 的 private 只是编译期约束，运行时是普通方法。
  //   探针用**类型断言**调它，而不是为了测试去改生产代码的可见性。
  //   ⚠ 这里**不能**写 `Study & { importPaths… }`：交叉类型里 `importPaths` 一边私有、
  //     一边公开 ⇒ TS 把它归约成 `never`（实测 TS2322/TS2339）。故只留一个独立接口。
  type StudyDriver = { importPaths(paths: string[]): Promise<void>; unmount(): void };
  let page: StudyDriver | null = null;

  // ⚠ 选择器要跟着产品走（2026-11-24 修判据漂移）：状态容器已从
  //   `.study-upload__progress / .study-upload__error` 改成 `Study.ts::setStatus()`
  //   写的那一个 `<p class="study-status">`（error 态额外挂 `--error` 修饰类）。
  //   旧类名在全仓 0 处 ⇒ 探针读到空串 ⇒ 判据红，而**产品其实是诚实的**。
  //
  // ★ 2026-12-07 · i18n：**数字不再从文案里抠**。
  //   原来这里用中文正则 `/已导入\s*(\d+)\s*份/`、`/第\s*(\d+)\s*份起失败/`、
  //   `/还没完成/` 去解析 `statusText` —— 而那三句都是**翻译过的句子**。
  //   英文界面的 `Imported 1; failed from number 2: …`、日语、韩语、德语…
  //   一个都匹配不上 ⇒ `partialCount / failFromIndex` 恒 null、
  //   `retryAccepted` 恒 true ⇒ Rust 判据在非中文界面**恒红**（假红），
  //   而产品在那些界面上同样诚实。
  //   现在 `Study.setStatus()` 把这三个事实**同时**写进 `data-imported /
  //   data-failed-from / data-busy-rejected`，判据只读结构化字段。
  const statusEl = (): HTMLElement | null => cell.querySelector<HTMLElement>('.study-status');
  const statusText = (): string => (statusEl()?.textContent ?? '').trim();
  const statusIsError = (): boolean => cell.querySelector('.study-status--error') !== null;
  /** 读 `setStatus()` 回填的数字；没有/不是数字一律 `null`（交给 Rust 判）。 */
  const statusNum = (name: string): number | null => {
    const raw = statusEl()?.dataset[name];
    if (raw === undefined || raw === '') return null;
    const n = Number(raw);
    return Number.isFinite(n) ? n : null;
  };
  const statusFlag = (name: string): boolean => statusEl()?.dataset[name] === 'true';
  const settle = async (ms: number): Promise<void> => {
    await new Promise((r) => setTimeout(r, ms));
  };

  try {
    if (!realSamplePath) {
      out.error = "没拿到真实样例路径 ⇒ 造不出真故障，本探针不适用";
      return out;
    }
    // 钉死的具体值：一个**确定不存在**的路径（带本轮唯一标记，避免撞上真文件）。
    const MISSING = "C:/kmp-w2-probe/definitely-missing-72e6407.txt";

    page = new Study(cell) as unknown as StudyDriver;
    await settle(400); // 让构造器里的 refresh() 走完（它 await 了 studyDocsList）

    // ① 真故障：第 1 份**真的**成功，第 2 份**真的**因文件不存在而失败
    await page.importPaths([realSamplePath, MISSING]);
    await settle(300);
    out.statusText = statusText();
    out.statusIsError = statusIsError();
    // 只回填**解析出来的数字**，判定在 Rust（前端不判「诚实」）
    out.partialCount = statusNum('imported');
    out.failFromIndex = statusNum('failedFrom');
    // 反恒真：状态栏里必须**真的**多了一条文案，否则「诚实」无从谈起。
    //
    // ⚠ 2026-12-07 · i18n：这条以前是 `/不存在|找不到|not found|No such|无法|失败|…/i`
    //   去匹配**文案**。非中文界面上文案里只剩 `{e}`，而 `{e}` 来自
    //   `std::fs::metadata` 的 Display —— 它是**操作系统**给的句子、跟着
    //   Windows 的 UI 语言走（zh-CN 上是「系统找不到指定的路径。 (os error 3)」，
    //   en-US 上是 `The system cannot find the path specified`）。
    //   同一份代码在两台机器上判出相反结论 ⇒ 判的东西根本不是"页面诚不诚实"。
    //   改成断**契约**：失败之后状态栏必须写出非空文案。那是产品自己的信号，
    //   与语种、与系统语言都无关。
    out.statusWritten = statusText().length > 0;

    // ② `busy` 必须已释放：再导一次（仍会失败，但**必须走到导入逻辑**）。
    //   若 `busy` 泄漏，这一步会被「上一次导入还没完成」挡在门外 ⇒ 那正是病灶本身。
    await page.importPaths([MISSING]);
    await settle(300);
    out.retryStatusText = statusText();
    // ⚠ 同理：原来断 `/还没完成/` 这句中文。改成读产品自己回填的
    //   `data-busy-rejected`——「被挡在门外」就是它，一个词都不用翻译。
    out.retryAccepted = !statusFlag('busyRejected');
  } catch (e) {
    out.error = errText(e);
  } finally {
    try {
      page?.unmount();
    } catch {
      /* 卸载失败不影响判据结论，但不许把异常带出去 */
    }
    cell.remove();
  }
  return out;
}

export async function runStudySelfTest(): Promise<void> {
  const rows: Record<string, unknown>[] = [];
  // 供 `probeStudyImportPartial` 用的**真实**样例路径（⛔ 探针不自己造路径）。
  let realSamplePath = '';
  try {
    const docs: SampleDoc[] = await studySampleDocs();
    realSamplePath = docs[0]?.path ?? '';
    log(`[study:selftest] 待渲染 ${docs.length} 份`);
    for (const d of docs) {
      const cell = document.createElement("div");
      cell.className = "study-doc__selftest-cell";
      cell.dataset.docName = d.name;
      host().appendChild(cell);

      const row: Record<string, unknown> = { name: d.name, format: d.format };
      try {
        const bytes = await studyDocBytes(d.path);
        // ⚠ 带上 `key`（文档路径）：`pagePngAtOcrScale` 要用渲染时留下的句柄，
        //   不带 key 就不登记句柄 ⇒ 下面 J5 的取整页图会拿到 null。
        const out = await renderDoc(cell, bytes, d.format, d.path);
        row.text = out.text;
        if (out.pages !== undefined) row.pages = out.pages;
        if (out.tables !== undefined) row.tables = out.tables;
        if (out.images !== undefined) row.images = out.images;
        // 重构步骤 6：docx 里收口成 KaTeX 的 OMML 公式数 → `docx_omml_renders_katex`
        if (out.math !== undefined) row.math = out.math;
        if (out.imgOk !== undefined) row.imgOk = out.imgOk;
        if (out.workerMode !== undefined) row.workerMode = out.workerMode;
        if (out.workerReason !== undefined) row.workerReason = out.workerReason;

      } catch (e) {
        row.error = errText(e);
      }

      // 日志只打长度与计数，不打正文 —— 正文上千字，打出来把日志冲得没法看。
      log(
        `[study:selftest] ${d.name} fmt=${d.format} ` +
          `textLen=${typeof row.text === "string" ? row.text.length : 0} ` +
          `pages=${row.pages ?? "-"} tables=${row.tables ?? "-"} ` +
          `images=${row.images ?? "-"} math=${row.math ?? "-"} imgOk=${row.imgOk ?? "-"} ` +
          `worker=${row.workerMode ?? "-"} ` +
          `err=${row.error ?? "-"}`,
      );
      rows.push(row);
    }
  } catch (e) {
    log(`[study:selftest] 取样例清单失败: ${String(e)}`);
  }

  // 批5：公式探针与文档渲染**互不依赖**（它只渲染卡片，不碰样例文档），
  // 所以放在 rows 之外单独回填；Rust 端读 `ui.formula`（`card_math_rendered` / `image_formula_latex_optin`）。
  const formula = probeFormula();
  log(
    `[study:selftest] formula katex=${formula.katexCount ?? "-"} display=${formula.katexDisplayCount ?? "-"} ` +
      `inCode=${formula.katexInCode ?? "-"} rawImg=${formula.rawImgCreated ?? "-"} ` +
      `textBtn=${formula.textCardHasButton ?? "-"} imgBtn=${formula.imageCardHasButton ?? "-"} ` +
      `err=${formula.error ?? "-"}`,
  );

  // 批7/批 1b：阅读页探针（阅读页类 G3 判据的原始数据）。放在最后 —— 它要渲染整份
  // 文档（含 pdf.js 逐页）并真的点一次区域，最耗时。
  const reader = await probeReader();
  log(
    `[study:selftest] reader docs=${Array.isArray(reader.docs) ? reader.docs.length : "-"} ` +
      `err=${reader.error ?? "-"}`,
  );
  // 批8/重构步骤 2′：卡片交互探针（三段式 / 溯源高亮 / 追问入口）—— 由**套索**驱动。
  {
    const card = (reader.card ?? {}) as Record<string, unknown>;
    log(
      `[study:selftest] card short=${typeof card.shortText === "string" ? card.shortText.length : "-"}字 ` +
        `detailHidden=${card.detailHiddenByDefault ?? "-"} cites=${card.citationCount ?? "-"} ` +
        `ask=${card.hasAskInput ?? "-"} ` +
        `hit=${card.hitBeforeCite ?? "-"}→${card.hitAfterCite ?? "-"}→${card.hitAfterTimeout ?? "-"} ` +
        `err=${card.error ?? "-"}`,
    );
  }
  // 重构步骤 3：手写批注探针（往返 / 撤销 / 橡皮 / 批注层两条铁律）。
  {
    const a = (reader.annot ?? {}) as Record<string, unknown>;
    log(
      `[study:selftest] annot rt=${a.rtAdded ?? "-"}→${a.rtLoaded ?? "-"} eq=${a.rtDeepEqual ?? "-"} ` +
        `undo=${a.undoBefore ?? "-"}→${a.undoAfter ?? "-"} persisted=${a.undoPersisted ?? "-"} ` +
        `eraserGone=${a.eraserGone ?? "-"} kept=${a.eraserKeptOthers ?? "-"} ` +
        `inkCanvas=${a.inkCanvasCount ?? "-"} class=${a.inkCanvasClass ?? "-"} ` +
        `docText=${a.docTextLen ?? "-"}/${a.docTextLenAfterRemovingInk ?? "-"} ` +
        `err=${a.error ?? "-"}`,
    );
  }
  // 2026-11-18：套索探针改成"预置落盘痕迹 + 点它出卡"，旧的画圈出卡字段已删除，
  //   这条日志改成打印新字段（留一条 trace 走廊，方便排查）。
  {
    const l = (reader.lasso ?? {}) as Record<string, unknown>;
    log(
      `[study:selftest] lasso diag=${l.lassoDiag ?? "-"} seed=${l.traceSeedCount ?? "-"} ` +
        `err=${l.error ?? "-"}`,
    );
  }
  // 需求 C · 批 C1/C2：全量位图任务探针（生产入口 / 幂等与排队 / 写盘 / 摘要 / 真值表）。
  {
    const b = (reader.bitmapJob ?? {}) as Record<string, unknown>;
    log(
      `[study:selftest] bitmapJob ${b.done ?? "-"}/${b.total ?? "-"} phase=${b.phase ?? "-"} ` +
        `written=${Array.isArray(b.writtenPages) ? (b.writtenPages as unknown[]).length : "-"} ` +
        `srcLong=${b.srcLong ?? "-"} summary=${b.summary ?? "-"} ` +
        `runs ${b.runsAfterTriple ?? "-"}→${b.runsAfterIdle ?? "-"} busy=${b.busyAfterFirst ?? "-"} ` +
        `queued=${b.queuedAfterTriple ?? "-"} ghost=${b.ghostQueued ?? "-"} ` +
        `err=${b.error ?? b.srcError ?? b.jobError ?? "-"}`,
    );
    const f = (reader.fillRules ?? {}) as Record<string, unknown>;
    log(`[study:selftest] bitmapFill backfill=${f.backfill ?? "-"} offer=${f.offer ?? "-"}`);
  }
  // 2026-11-18：痕迹永久保留 / 点一下就开卡 / 右键删除（书里不再自己画圈）。
  {
    const l = (reader.lasso ?? {}) as Record<string, unknown>;
    log(
      `[study:selftest] trace seed=${l.traceSeedCount ?? "-"} code=${l.traceCardCode ?? "-"} ` +
        `echo=${l.traceEcho ?? "-"} px=${l.traceDefaultPixels ?? "-"} ` +
        `open=${l.clickOpened ?? "-"} leak=${l.clickMenuLeaked ?? "-"} ` +
        `miss=${l.missingHintAlt1 ?? "-"} nocode=${l.nocodeHint ?? "-"} ` +
        `right=${JSON.stringify(l.rightMenuItems ?? [])} del=${l.deletedFromScreen ?? "-"}/${l.deletedOnDisk ?? "-"} ` +
        `off=${l.traceOffPixels ?? "-"}/${l.traceOffOpened ?? "-"} on=${l.traceOnPixels ?? "-"} ` +
        `reload=${l.reloadEcho ?? "-"}/${l.reloadPixels ?? "-"}/${l.reloadOpened ?? "-"} ` +
        `restore=${l.traceStateClean ?? "-"} err=${l.traceRestoreError ?? l.error ?? "-"}`,
    );
  }
  // A 系列 9a：命中测试真值表 + 「删除圈选」的四件事。
  {
    const h = (reader.hitRules ?? {}) as Record<string, unknown>;
    log(
      `[study:selftest] hitRules inside=${h.inside ?? "-"} area=${h.area ?? "-"} ` +
        `dist=${h.dist ?? "-"} pick=${h.pick ?? "-"}`,
    );
    const a = (reader.annot ?? {}) as Record<string, unknown>;
    log(
      `[study:selftest] rmLasso before=${a.rmBefore ?? "-"}→${a.rmAfter ?? "-"} applied=${a.rmApplied ?? "-"} ` +
        `gone=${a.rmGone ?? "-"} persisted=${a.rmPersisted ?? "-"} undo=${a.rmUndoApplied ?? "-"}/${a.rmUndoBack ?? "-"} ` +
        `second=${a.rmSecond ?? "-"}`,
    );
  }
  // ★ `sanitizeHtml` 行为探针：与文档渲染无关，纯函数、自包含，放最后不会互相干扰。
  //   ⚠ 这一行是**接线**：payload 少这个键，Rust 侧读不到 ⇒ 判据读到的会是「探针没回填」
  //     而不是「净化没生效」——两者修法完全不同，别混。
  const sanitize = probeSanitize();
  log(
    `[study:selftest] sanitize cases=${sanitize.caseCount ?? "-"} ` +
      `residual=${sanitize.residualTags ?? "-"}/${sanitize.residualHandlers ?? "-"}/${sanitize.residualJsUrls ?? "-"} ` +
      `dirty=${JSON.stringify(sanitize.dirtyCases ?? [])} nonIdem=${JSON.stringify(sanitize.nonIdempotent ?? [])} ` +
      `benignTags=${sanitize.benignTags ?? "-"} err=${sanitize.error ?? "-"}`,
  );

  // ★ `pickLassoAt` **两条分支的差集**：纯函数、自包含，可单独跑。
  //   ⚠ 这一行同样是**接线**：payload 少这个键，Rust 侧读到的会是「探针没回填」
  //     而不是「差集变了」——两者修法完全不同，别混。
  //   它与上面 `hitRules` 的分工：`hitRules` 钉**标量分支**的既有真值表（一个字不动），
  //   这里钉**两条分支的差集**（谁在哪一格上不一样）。两者互不覆盖、都要。
  const branchDiff = probeLassoBranchDiff();
  log(
    `[study:selftest] lassoBranchDiff cells=${branchDiff.cells ?? "-"} ` +
      `scalar=${branchDiff.scalarHits ?? "-"} aniso=${branchDiff.anisoHits ?? "-"} ` +
      `diffCount=${branchDiff.diffCount ?? "-"} err=${branchDiff.error ?? "-"}`,
  );

  // ★ **P1 退化圈漏档**（2026-10-02）：钉的是**那两条日志出不出现**，
  //   不是返回值（命中语义一个字没动 ⇒ 只观测返回值的判据会恒绿）。
  //   ⚠ 同样**必须挂进 payload**：少这个键，Rust 侧读到的是「探针没回填」
  //     而不是「漏档日志没了」——两者修法完全不同。
  const degenerateLog = probeLassoDegenerateMissLog();
  log(
    `[study:selftest] lassoDegenerateLog cases=${degenerateLog.casesCount ?? "-"} ` +
      `err=${degenerateLog.error ?? "-"}`,
  );

  // ★ W2-2：学习区列表页（`Study.ts`）导入部分失败的**运行时**事实。
  //   ⚠ 这一行同样是**接线**：payload 少这个键，Rust 侧读到的是「探针没回填」
  //     而不是「页面不诚实」——两者修法完全不同，别混。
  //
  // ⛔⛔ **超时 + 局部兜底**（实测得来的，第一版没有这两样就出了大事）：
  //   第一版探针挂在整条 payload 的**最后一个 await** 上，一挂就是 120s，
  //   Rust 侧报「前端回填超时」⇒ **71 条判据一起消失，只剩 1 条**（实测 0 通过 / 1 失败）。
  //   ⇒ 一个探针的故障，**绝不允许**表现成「别的东西不见了」（D13 的反面）。
  //   25s 上限是钉死的具体值：正常路径约 1s（两次注入 + 两次 settle 共 700ms）。
  const studyImport = await (async (): Promise<Record<string, unknown>> => {
    try {
      return await Promise.race([
        probeStudyImportPartial(realSamplePath),
        new Promise<Record<string, unknown>>((resolve) =>
          setTimeout(
            () => resolve({ error: "探针超时（>25s）⇒ 已放弃；这**不是**页面不诚实" }),
            25000,
          ),
        ),
      ]);
    } catch (e) {
      return { error: `探针调用点抛出：${errText(e)}` };
    }
  })();
  log(
    `[study:selftest] studyImport calls=${studyImport.importCalled ?? "-"} ` +
      `partial=${studyImport.partialCount ?? "-"} from=${studyImport.failFromIndex ?? "-"} ` +
      `isErr=${studyImport.statusIsError ?? "-"} retryCalls=${studyImport.retryImportCalls ?? "-"} ` +
      `err=${studyImport.error ?? "-"}`,
  );

  try {
    await studyUiSelftestResult({
      rows,
      formula,
      reader,
      sanitize,
      branchDiff,
      degenerateLog,
      studyImport,
      sidebar: probeSidebar(),
    });
    await phase0Log(`study:selftest-done rows=${rows.length}`);
  } catch (e) {
    log(`[study:selftest] 回填失败: ${String(e)}`);
  }
}
