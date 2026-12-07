// UI Lab：度量脚本（注入到页面里跑，把结果写进 DOM，供 `--dump-dom` 取回）
//
// 存在的理由：让"UI 好不好"从主观变成**可计算的数**。
// 这里只测**可测的维度**（溢出、对比度、热区、可聚焦、间距栅格、字号档位、动效档位…），
// 不假装能测审美 —— 审美那一层由风格向量 + 人眼对比图负责（见方案 §0.8）。

// ★ 2026-09-27 批 A1：窗口尺寸的**真源**。
//   用 resolveJsonModule 直接读配置，避免"lab 里手抄一份尺寸、改了配置忘了同步"
//   这类**必然过期**的硬编码（本轮实测：球写 56、panel 写 420×620，两个都已过期）。
import { errText } from "../app/locale";
import tauriConf from "../../src-tauri/tauri.conf.json";

type M = Record<string, unknown>;

const out: M = {};

function srgb(c: number): number {
  const v = c / 255;
  return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
}

function parseColor(s: string): [number, number, number, number] | null {
  const m = s.match(/rgba?\(([^)]+)\)/);
  if (!m) return null;
  const p = m[1].split(",").map((x) => parseFloat(x.trim()));
  return [p[0] || 0, p[1] || 0, p[2] || 0, p.length > 3 ? p[3] : 1];
}

function luminance(rgb: [number, number, number]): number {
  return 0.2126 * srgb(rgb[0]) + 0.7152 * srgb(rgb[1]) + 0.0722 * srgb(rgb[2]);
}

/** 求某元素的**实际**背景色 = 从最近的祖先链取所有背景，按 alpha 逐层合成。
 *
 *  ★ 这里曾有一个会**算错对比度**的缺陷（Cycle 16 修）：旧实现是从内向外找第一个
 *    `alpha > 0.05` 的背景，然后**直接取其 RGB、丢掉 alpha**。
 *    后果：`rgba(220,38,38,0.06)` 这种 6% 的淡色底被当成**纯红 #dc2626**，
 *    于是同一个文字在"纯红"上和在"6% 淡红"上算出的对比度差了 10 倍。
 *    更隐蔽的是它按阈值开关：alpha 恰好 0.05 时被判为透明（跳到白色父级）、
 *    0.06 时被判为纯色 —— 同一族色值只差 1% 却有完全相反的结果。
 *    （实测触发：设置页失败行底色从 0.05 改成 0.06，全页对比度失败从 0 跳到 6。）
 *    正确做法是**合成**：把每一层按 `c*a + bg*(1-a)` 叠上去，底色取应用自身的白。 */
type BgResult =
  | { kind: "solid"; rgb: [number, number, number] }
  | { kind: "gradient"; stops: [number, number, number, number][] };

/** 从 `background-image` 里取出所有渐变色标（computed style 已把 var() 解析成 rgb）。
 *  ★ 2026-09-24 补：旧实现只认 `background-color`，完全看不到 `linear-gradient`，
 *    于是渐变背景元素（btn-primary / brand-logo / avatar / chat-avatar / 面板头部）
 *    被当成"白底"，白字被算成 1:1 假失败 —— 实际是白字落在浅青/浅蓝渐变上，
 *    真实对比度仅 1.25~3.7:1，仍是**真·WCAG 失败**，只是被量错了量级。 */
function parseGradient(s: string): [number, number, number, number][] | null {
  if (!/gradient\(/.test(s)) return null;
  const colors: [number, number, number, number][] = [];
  const re = /rgba?\([^)]+\)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(s))) {
    const c = parseColor(m[0]);
    if (c) colors.push(c);
  }
  return colors.length ? colors : null;
}

/** 求某元素文字背后**实际可见**的背景。
 *  · 渐变是**不透明**的，会盖住祖先层的背景，且文字可能落在渐变任意色标上 ——
 *    故返回全部色标，由调用方取对比度最差的一档（保守，绝不漏报真实失败）。
 *  · 半透明色标按元素自身 background-color 合成。
 *  · 合成顺序：从最外层祖先向元素自身逐层叠加（外层先、内层最后→在内层之上），
 *    才符合"元素自身背景盖在祖先背景之上"的绘制事实。 */
function effectiveBg(el: Element): BgResult {
  const layers: [number, number, number, number][] = []; // 内层 -> 外层，仅收 alpha>0
  let e: Element | null = el;
  while (e) {
    const cs = getComputedStyle(e);
    const grad = parseGradient(cs.backgroundImage);
    if (grad && grad.length) {
      const base = parseColor(cs.backgroundColor) || [255, 255, 255, 1];
      const stops = grad.map((stop) => {
        if (stop[3] >= 1) return stop;
        const a = stop[3];
        return [
          stop[0] * a + base[0] * (1 - a),
          stop[1] * a + base[1] * (1 - a),
          stop[2] * a + base[2] * (1 - a),
          1,
        ] as [number, number, number, number];
      });
      return { kind: "gradient", stops };
    }
    const c = parseColor(cs.backgroundColor);
    if (c && c[3] > 0) layers.push(c);
    e = e.parentElement;
  }
  let bg: [number, number, number] = [255, 255, 255];
  for (let i = layers.length - 1; i >= 0; i--) {
    const c = layers[i];
    const a = c[3];
    bg = [
      c[0] * a + bg[0] * (1 - a),
      c[1] * a + bg[1] * (1 - a),
      c[2] * a + bg[2] * (1 - a),
    ];
  }
  return { kind: "solid", rgb: bg };
}

function contrast(fg: [number, number, number], bg: [number, number, number]): number {
  const l1 = luminance(fg);
  const l2 = luminance(bg);
  const hi = Math.max(l1, l2);
  const lo = Math.min(l1, l2);
  return (hi + 0.05) / (lo + 0.05);
}

/** 元素最近的**层叠上下文根**（C25）。
 *
 *  ★ 为什么需要"是不是同一层"这个概念：文字重叠的判定卡在"两个文字在不同层"上 ——
 *    覆盖式浮层（抽屉/详情面板）盖住底下的内容，是**设计如此**，不该报重叠。
 *    早先我用"命中的最上层元素是不是两者之一的祖先"来近似，结果在一个真实场景失手：
 *    节点标签(SVG text，pointer-events:none) 与 抽屉里的字段标签(HTML label) 重叠时，
 *    命中测试返回的是抽屉的 label 本身，于是被判成"同一层、真重叠" —— 假阳性。
 *    正确概念是 CSS 的**层叠上下文**：不在同一个层叠上下文里的两个元素，
 *    无论矩形怎么相交，都不会画在同一层上。按 CSS 规则判定：
 *    定位元素带 z-index、opacity<1、有 transform/filter、isolation:isolate 等都会新建层叠上下文。 */
function stackingRoot(el: Element): Element {
  let e: Element | null = el.parentElement;
  while (e && e !== document.documentElement) {
    const cs = getComputedStyle(e);
    if (
      (cs.position !== "static" && cs.zIndex !== "auto") ||
      cs.isolation === "isolate" ||
      cs.position === "fixed" ||
      (cs.opacity !== "" && cs.opacity !== "1") ||
      (cs.transform !== "" && cs.transform !== "none") ||
      (cs.filter !== "" && cs.filter !== "none")
    ) {
      return e;
    }
    e = e.parentElement;
  }
  return document.documentElement;
}

/** 某个点是否被**别的**元素盖住（`allow` 里的元素及其祖先/后代不算"别的"）。 */
function pointCoversOthers(x: number, y: number, allow: Element[]): boolean {
  if (x < 0 || y < 0 || x > window.innerWidth || y > window.innerHeight) return false;
  const top = document.elementFromPoint(x, y);
  if (!top) return false;
  for (const el of allow) {
    if (top === el || el.contains(top) || top.contains(el)) return false;
  }
  return true;
}

/** 文本元素是否被**别的不透明元素盖住**（C22）。
 *
 *  ★ 为什么必须判：`getBoundingClientRect` 是**几何**量，与绘制顺序无关 ——
 *    一个覆盖式面板（抽屉/浮层/详情面板）盖住列表时，被盖的文字矩形依然存在，
 *    于是被判成"重叠"。实测卡片页详情面板一打开就报 **38 处文字重叠**，
 *    而真相是"面板合法地盖在列表上"，属于纯粹的假阳性。
 *    （这类几何与绘制的落差与之前那几条同源：**测的东西和看的东西不是一回事**。）
 *
 *  判法：取文字中心点做命中测试 —— 命中的若是它自己/祖先/后代，说明它没被盖住。
 *  `pointer-events: none` 的元素（如 SVG 标签）命中测试拿不到它，无法判断，
 *  此时按"未遮挡"处理（保守：宁可多报，也不要把真重叠吞掉）。 */
function isOccluded(el: Element, r: DOMRect): boolean {
  const cs = getComputedStyle(el);
  if (cs.pointerEvents === "none") return false;
  const cx = r.left + r.width / 2;
  const cy = r.top + r.height / 2;
  if (cx < 0 || cy < 0 || cx > window.innerWidth || cy > window.innerHeight) return false;
  const top = document.elementFromPoint(cx, cy);
  if (!top) return false;
  if (top === el || el.contains(top) || top.contains(el)) return false;
  return true;
}

/** 度量台自己注入的节点（id 以 __ 开头的：__winframe 参考框、__uimetrics 结果节点）。
 *  ★ 必须排除。踩过的坑：参考框是按"真实窗口尺寸"画的，还带一行
 *    「真实窗口 56×56（框外内容会被裁掉）」的说明文字 —— 不排除就会把这行字
 *    算成正文（球的 fontSizeLevels 从 1 变 2）以及框的溢出算成页面溢出
 *    （球/浮窗/面板的 overflow 从 0 变 2）。度量台污染自己的测量，是最坏的一类假数据。 */
function isLabNode(el: Element): boolean {
  let e: Element | null = el;
  while (e) {
    if (e.id && e.id.indexOf("__") === 0) return true;
    e = e.parentElement;
  }
  return false;
}

function measure(): M {
  const all = Array.from(document.querySelectorAll<HTMLElement>("*")).filter(
    (el) => !isLabNode(el)
  );
  const vis = all.filter((el) => {
    const cs = getComputedStyle(el);
    return cs.display !== "none" && cs.visibility !== "hidden";
  });

  // ① 溢出 / 截断
  //
  // 注意：**溢出数值本身不够用**。首轮发现"溢出从 5 变 8"时无法定位是谁在溢出，
  // 只能靠猜。这里同时记录**样本**（选择器 + 尺寸 + 方向），让修复有据可依。
  let overflow = 0;
  const overflowSamples: string[] = [];
  const desc = (el: Element): string => {
    const cls = (el.className && typeof el.className === "string")
      ? "." + el.className.trim().split(/\s+/).slice(0, 2).join(".")
      : "";
    const id = el.id ? "#" + el.id : "";
    return el.tagName.toLowerCase() + id + cls;
  };
  for (const el of vis) {
    const cs = getComputedStyle(el);
    if (cs.overflowX === "auto" || cs.overflowX === "scroll") continue;
    if (cs.overflowY === "auto" || cs.overflowY === "scroll") continue;
    const dx = el.scrollWidth - el.clientWidth;
    const dy = el.scrollHeight - el.clientHeight;
    if (dx > 1 || dy > 1) {
      if (el.clientWidth > 0) {
        overflow += 1;
        if (overflowSamples.length < 10) {
          const dir = dx > 1 && dy > 1 ? "xy" : dx > 1 ? "x" : "y";
          overflowSamples.push(
            `${desc(el)} [${dir} +${Math.max(dx, dy)}px] (${el.clientWidth}x${el.clientHeight})`
          );
        }
      }
    }
  }
  out.overflow = overflow;
  out.overflowSamples = overflowSamples;

  // ② 对比度（只看真正有文字的元素）
  let contrastFail = 0;
  let contrastChecked = 0;
  let worst = 99;
  // 同样的教训：**只有数字不够用**。记录不达标样本（选择器 + 前景/背景 + 比值 + 所需比值），
  // 否则「23 处不达标」根本不知道改哪儿。
  const contrastSamples: string[] = [];
  for (const el of vis) {
    const txt = (el.textContent || "").trim();
    if (!txt) continue;
    if (el.children.length > 0 && !Array.from(el.childNodes).some((n) => n.nodeType === 3 && (n.textContent || "").trim())) continue;
    const cs = getComputedStyle(el);
    const fg = parseColor(cs.color);
    if (!fg) continue;
    const bgR = effectiveBg(el);
    let r: number;
    let bgRgb: [number, number, number];
    if (bgR.kind === "gradient") {
      // 渐变背景：文字可能落在任意色标上，取对比度最差一档（保守）
      let worst = 99;
      let worstRgb: [number, number, number] = [255, 255, 255];
      for (const stop of bgR.stops) {
        const cr = contrast([fg[0], fg[1], fg[2]], [stop[0], stop[1], stop[2]]);
        if (cr < worst) {
          worst = cr;
          worstRgb = [stop[0], stop[1], stop[2]];
        }
      }
      r = worst;
      bgRgb = worstRgb;
    } else {
      r = contrast([fg[0], fg[1], fg[2]], bgR.rgb);
      bgRgb = bgR.rgb;
    }
    contrastChecked += 1;
    if (r < worst) worst = r;
    const size = parseFloat(cs.fontSize);
    const bold = parseInt(cs.fontWeight, 10) >= 700;
    const need = size >= 24 || (size >= 18.66 && bold) ? 3 : 4.5;
    if (r < need) {
      contrastFail += 1;
      if (contrastSamples.length < 12) {
        const cls = (el.className && typeof el.className === "string")
          ? "." + el.className.trim().split(/\s+/).slice(0, 2).join(".")
          : "";
        contrastSamples.push(
          `${desc(el)}${cls ? "" : ""} ${Math.round(r * 100) / 100}:1 < ${need} ` +
            `fg=${cs.color} bg=rgb(${bgRgb.join(",")}) size=${size}px "${txt.slice(0, 14)}"`
        );
      }
    }
  }
  out.contrastChecked = contrastChecked;
  out.contrastFail = contrastFail;
  out.contrastWorst = Math.round(worst * 100) / 100;
  out.contrastSamples = contrastSamples;

  // ③ 热区 & 可聚焦
  const sel = 'button, a[href], input, select, textarea, [role="button"], [tabindex]';
  const inter = Array.from(document.querySelectorAll<HTMLElement>(sel)).filter(
    (el) => getComputedStyle(el).display !== "none" && !isLabNode(el)
  );
  let tiny = 0;
  // 带样本：此前只记数量，导致「知道有 4 个却不知道是哪 4 个」只能盲改。
  const tinySamples: string[] = [];
  for (const el of inter) {
    const r = el.getBoundingClientRect();
    if (r.width > 0 && (r.width < 32 || r.height < 32)) {
      tiny += 1;
      if (tinySamples.length < 12) {
        const cls = (el.className || "").toString().trim().replace(/\s+/g, ".");
        const txt = (el.textContent || "").trim().replace(/\s+/g, " ").slice(0, 24);
        tinySamples.push(
          `<${el.tagName.toLowerCase()}${cls ? "." + cls : ""}> ` +
            `${Math.round(r.width)}x${Math.round(r.height)}` +
            ` @${Math.round(r.left)},${Math.round(r.top)}` +
            (txt ? ` "${txt}"` : " (空文本)")
        );
      }
    }
  }
  out.interactiveCount = inter.length;

  // ③-b 无障碍名称（C26）：可交互元素有没有"名字"。
  //
  // 为什么加：屏幕阅读器读按钮时读的是**可访问名称**；一个只有 `×` 图标、
  // 没有 aria-label / title 的按钮，读屏只会念"按钮"。这类缺陷**不影响任何视觉指标** ——
  // 溢出 0、对比度达标、热区够大，但盲人用户完全用不了 —— 所以必须单独立项。
  // 判定顺序按 WAI-ARIA 的实际优先级近似：aria-labelledby → aria-label →
  //   label[for]/包裹 label（表单控件）→ 文本内容 → title。
  // 单独计 `a11yPlaceholderOnly`：只有 placeholder 没有别的名字 ——
  //   placeholder 是**提示**不是**名称**（WCAG 不认），但比完全没有好，故分开报。
  const nameOf = (el: HTMLElement): { name: string; via: string } => {
    const lb = el.getAttribute("aria-labelledby");
    if (lb) {
      const t = lb.split(/\s+/)
        .map((id) => (document.getElementById(id)?.textContent || "").trim())
        .join(" ").trim();
      if (t) return { name: t, via: "aria-labelledby" };
    }
    const al = (el.getAttribute("aria-label") || "").trim();
    if (al) return { name: al, via: "aria-label" };
    const tag = el.tagName.toLowerCase();
    if (tag === "input" || tag === "select" || tag === "textarea") {
      const id = el.id;
      if (id) {
        const l = document.querySelector(`label[for="${CSS.escape(id)}"]`);
        const t = (l?.textContent || "").trim();
        if (t) return { name: t, via: "label[for]" };
      }
      const wrap = el.closest("label");
      const wt = (wrap?.textContent || "").trim();
      if (wt) return { name: wt, via: "包裹 label" };
    }
    const txt = (el.textContent || "").trim();
    if (txt) return { name: txt, via: "文本内容" };
    const ti = (el.getAttribute("title") || "").trim();
    if (ti) return { name: ti, via: "title" };
    const ph = (el.getAttribute("placeholder") || "").trim();
    if (ph) return { name: ph, via: "仅 placeholder" };
    return { name: "", via: "" };
  };
  let a11yNoName = 0;
  let a11yPlaceholderOnly = 0;
  const a11ySamples: string[] = [];
  const a11yPlaceholderSamples: string[] = [];
  for (const el of inter) {
    const { name, via } = nameOf(el);
    const cls = (el.getAttribute("class") || "").split(/\s+/)[0] || "";
    const where = `<${el.tagName.toLowerCase()}${cls ? "." + cls : ""}>`;
    if (!name) {
      a11yNoName += 1;
      if (a11ySamples.length < 12) a11ySamples.push(`${where} 无任何可访问名称`);
    } else if (via === "仅 placeholder") {
      a11yPlaceholderOnly += 1;
      if (a11yPlaceholderSamples.length < 8) a11ySamples.push(`${where} 只有 placeholder（"${name}"）`);
    }
  }
  out.a11yNoName = a11yNoName;
  out.a11yPlaceholderOnly = a11yPlaceholderOnly;
  out.a11ySamples = a11ySamples;
  out.a11yPlaceholderSamples = a11yPlaceholderSamples;
  out.tinyTargets = tiny;
  out.tinySamples = tinySamples;

  // 有 click 监听 / onclick 属性但不可聚焦（★ D5，2026-10-11 订正）
  //
  // 🔴 订正前：判据是 `el.hasAttribute("onclick")` —— 只认**内联 HTML 属性**。
  //   实测全仓 `src/**/*.ts` 里 `.onclick =` 赋值 **0 处**（唯二命中是
  //   `selftest/study.ts` 的 XSS 夹具与 `public/第一版实物.html` 静态演示），
  //   于是这个指标**结构上恒为 0**：它看不见任何用 `addEventListener("click", …)`
  //   写出来的不可聚焦热区，却仍被 `compare.py` 当硬门禁 ⇒ 「怎么改都不红」。
  //
  // ✅ 订正后：取**两个来源的并集**
  //   ① 内联 `onclick` 属性（保留 —— 静态 HTML 仍可能这么写）；
  //   ② `lab/inject/clickcensus.js` 在应用代码之前打的 addEventListener 补丁
  //      所记录的「当前仍挂在文档上、带 click 监听的元素」。
  //      为什么必须打补丁：监听**无法从 DOM 读出来**
  //      （`getEventListeners` 是 DevTools 专有，`--dump-dom` 下不存在）。
  //
  // ★ 判「可聚焦」用 `el.tabIndex >= 0`，不再用 `hasAttribute("tabindex")`：
  //   `tabindex="-1"` 的元素**在可编程聚焦范围内但 Tab 键到不了**，不该算已可达。
  //   （实测全仓 `tabindex="-1"` 命中 0 处 ⇒ 该差异目前不改变读数，但判据要是对的。）
  const unfocusable = new Set<HTMLElement>();
  for (const el of vis) {
    if (el.hasAttribute("onclick")) unfocusable.add(el);
  }
  const census = (window as unknown as { __kmpClickCensus?: () => Element[] })
    .__kmpClickCensus;
  if (typeof census === "function") {
    for (const node of census()) {
      if (node.nodeType === 1) unfocusable.add(node as HTMLElement);
    }
  }
  let unfocusableClickable = 0;
  const unfocusableSamples: string[] = [];
  for (const el of unfocusable) {
    if (isLabNode(el)) continue;
    const cs = getComputedStyle(el);
    if (cs.display === "none" || cs.visibility === "hidden") continue;
    const tag = el.tagName.toLowerCase();
    if (tag === "button" || tag === "input" || tag === "select" || tag === "textarea") {
      continue;
    }
    if (tag === "a" && el.hasAttribute("href")) continue;
    if (el.tabIndex >= 0) continue;
    unfocusableClickable += 1;
    if (unfocusableSamples.length < 12) {
      const cls = (el.className || "").toString().trim().replace(/\s+/g, ".");
      const txt = (el.textContent || "").trim().replace(/\s+/g, " ").slice(0, 24);
      unfocusableSamples.push(
        `<${tag}${cls ? "." + cls : ""}> tabIndex=${el.tabIndex}` + (txt ? ` "${txt}"` : " (空文本)")
      );
    }
  }
  out.unfocusableClickable = unfocusableClickable;
  out.unfocusableSamples = unfocusableSamples;

  // ④ 字号档位
  const sizes = new Set<string>();
  for (const el of vis) {
    if (!(el.textContent || "").trim()) continue;
    const fs = getComputedStyle(el).fontSize;
    sizes.add(fs);
  }
  const nums = Array.from(sizes)
    .map((s) => parseFloat(s))
    .sort((a, b) => a - b);
  out.fontSizeLevels = nums.length;
  out.fontSizes = nums.map((n) => Math.round(n * 10) / 10);

  // ⑤ 间距栅格命中率（4px 主栅格）
  //
  // 口径（重要，别当成"调参数让数字好看"）：
  //   设计规则是「**≥4px 的间距必须落在 4px 栅格上**」。1–3px 不属于栅格体系，
  //   它们是描边与极细分隔的专用值（hairline），单独计数、不混进命中率 ——
  //   否则度量会去惩罚合法的 1px 边框，那就变成了指标游戏。
  //   同时仍然统计 ≥4px 的越界值（spacingOffGrid），它必须为 0。
  let hit = 0;
  let total = 0;
  let hairline = 0;
  let offGrid = 0;
  // 同 ③ 的教训：只记数量无法定位。这里把越界值连同元素一起记下来。
  const offGridSamples: string[] = [];
  const HAIRLINE_COUNTS = new Set<number>();
  // ★ C20：`margin-*: auto` 会被浏览器解析成**具体像素**（在 flex 容器里是剩余空间），
  //   getComputedStyle 拿到的是 282.172px / 307px 这种值 —— 它们不是设计间距，
  //   却是"≥4px 且不在栅格上"，于是被误报成越界。实测 vault-tree 因此虚报 16 处、
  //   栅格命中率假跌到 89.9%。
  //   判据用**间距刻度的量级**：设计间距最大也就 --space-7 = 48px，
  //   超过 64px 的值只可能是布局算出来的（auto / 百分比 / flex 剩余）。
  //   被排除的值单独记数，不静默丢弃 —— 否则"排除"与"没有"又分不清了。
  const SPACING_SANE_MAX = 64;
  const ignoredLarge: string[] = [];
  for (const el of vis) {
    const cs = getComputedStyle(el);
    for (const v of [cs.paddingTop, cs.paddingRight, cs.paddingBottom, cs.paddingLeft,
      cs.marginTop, cs.marginRight, cs.marginBottom, cs.marginLeft]) {
      const n = parseFloat(v || "0");
      if (!isFinite(n) || n === 0) continue;
      if (Math.abs(n) > SPACING_SANE_MAX) {
        if (ignoredLarge.length < 6) {
          const cls = (el.className || "").toString().trim().replace(/\s+/g, ".");
          ignoredLarge.push(`<${el.tagName.toLowerCase()}${cls ? "." + cls : ""}> ${v}`);
        }
        continue;
      }
      const onGrid = Math.abs(n % 4) < 0.51 || Math.abs(4 - (n % 4)) < 0.51;
      if (n < 4 && !onGrid) {
        hairline += 1;      // 1/2/3px：描边类微调，不算栅格缺陷
        HAIRLINE_COUNTS.add(n);
        continue;
      }
      total += 1;
      if (onGrid) hit += 1;
      else {
        offGrid += 1;
        if (offGridSamples.length < 12) {
          const cls = (el.className || "").toString().trim().replace(/\s+/g, ".");
          offGridSamples.push(
            `<${el.tagName.toLowerCase()}${cls ? "." + cls : ""}> ${v}`
          );
        }
      }
    }
  }
  out.spacingGridHit = total ? Math.round((hit / total) * 1000) / 10 : 100;
  out.spacingChecked = total;
  out.spacingOffGrid = offGrid;   // 目标：0
  out.spacingHairline = hairline;
  out.spacingOffGridSamples = offGridSamples;
  out.spacingHairlineValues = Array.from(HAIRLINE_COUNTS).sort((a, b) => a - b);
  out.spacingComputedIgnored = ignoredLarge;

  // ⑥ 圆角 / 阴影 / 动效档位
  const radii = new Set<string>();
  const shadows = new Set<string>();
  const durs = new Set<string>();
  for (const el of vis) {
    const cs = getComputedStyle(el);
    const r = parseFloat(cs.borderRadius || "0");
    if (r > 0) radii.add(String(Math.round(r)));
    if (cs.boxShadow && cs.boxShadow !== "none") shadows.add(cs.boxShadow);
    const d = cs.transitionDuration || "0s";
    d.split(",").forEach((x) => {
      const n = parseFloat(x);
      if (n > 0) durs.add(x.trim());
    });
  }
  out.radiusLevels = radii.size;
  out.shadowLevels = shadows.size;
  out.motionDurations = Array.from(durs).sort();
  out.motionDurationLevels = durs.size;

  // ⑥b 动效档位（**从样式表读**，不依赖运行时）
  // 为什么另测这一项：截图前我们冻结了 CSS 动画/过渡以保证确定性，
  // 于是 getComputedStyle 里的 transitionDuration 全变 0 —— 光凭运行时就把这项度量丢了。
  // 改为直接解析 CSSOM 里**声明**的 transition/animation 时长，冻结运行时也不受影响。
  // 先把设计令牌的实际值取出来，用于还原 CSSOM 里出现的 var(--dur-*) / var(--ease-*)
  // 否则令牌化之后声明的时长全是 var(...)，正则匹配不到数字 → 度量会误报成"只有 1 档"。
  const tokVals: Record<string, string> = {};
  try {
    const rs = getComputedStyle(document.documentElement);
    for (const name of [
      "--dur-fast", "--dur-base", "--dur-slow", "--dur-ambient",
      "--ease-out", "--ease-in-out",
    ]) {
      const v = rs.getPropertyValue(name).trim();
      if (v) tokVals[name] = v;
    }
  } catch {
    /* 取不到就退化为不还原，度量仍可用但会偏低 */
  }
  const resolveVars = (s: string): string =>
    s.replace(/var\(\s*(--[a-z0-9-]+)\s*\)/g, (m, n) => tokVals[n] ?? m);

  const declared = new Set<string>();
  const easings = new Set<string>();
  try {
    for (const sheet of Array.from(document.styleSheets)) {
      let rules: CSSRuleList | null = null;
      try {
        rules = sheet.cssRules;
      } catch {
        continue; // 跨源样式表读不到，跳过
      }
      if (!rules) continue;
      for (const rule of Array.from(rules)) {
        const st = (rule as CSSStyleRule).style;
        if (!st) continue;
        for (const prop of ["transition", "transition-duration", "animation", "animation-duration"]) {
          const raw = st.getPropertyValue(prop);
          if (!raw) continue;
          const v = resolveVars(raw);   // 令牌化后必须还原，否则匹配不到数字
          v.split(",").forEach((part) => {
            const m = part.match(/(\d+(?:\.\d+)?)\s*(ms|s)\b/);
            if (m) declared.add(m[2] === "ms" ? `${m[1]}ms` : `${parseFloat(m[1]) * 1000}ms`);
          });
        }
        // 缓动**不**从 CSSOM 简写读：含 var() 的简写是 pending-substitution，
        // getPropertyValue 只会回默认值 ease（实测误报成"只有 1 种缓动"）。
        // 改从元素 computed style 读，并跳过未启用过渡/动画的元素
        // （未启用的元素 computed 值也是默认 ease，会把噪音算进来）。
      }
    }
  } catch {
    /* 读不到就留空，不因此失败 */
  }
  // 缓动（运行时 computed，冻结只改时长不改缓动）
  //
  // 关键：**不能按逗号切**。cubic-bezier(0.16, 1, 0.3, 1) 自带逗号，
  // 按逗号 split 会把它切成 4 个碎片，于是"1 种缓动"被误报成 5 种（实测踩到）。
  // 必须按函数整体提取。
  const easeRe = /cubic-bezier\([^)]*\)|steps\([^)]*\)|linear|ease-in-out|ease-out|ease-in|ease/g;
  const pushEase = (s: string) => {
    if (!s) return;
    const found = s.match(easeRe);
    if (found) found.forEach((x) => easings.add(x));
  };
  for (const el of vis) {
    const cs = getComputedStyle(el);
    if (cs.transitionProperty && cs.transitionProperty !== "none") {
      pushEase(cs.transitionTimingFunction);
    }
    if (cs.animationName && cs.animationName !== "none") {
      pushEase(cs.animationTimingFunction);
    }
  }
  out.declaredMotionDurations = Array.from(declared).sort(
    (a, b) => parseFloat(a) - parseFloat(b)
  );
  out.declaredMotionLevels = declared.size;
  out.declaredEasings = Array.from(easings).sort();
  out.declaredEasingLevels = easings.size;

  // ⑦ 视觉层级（字号+字重 组合数）
  const hier = new Set<string>();
  for (const el of vis) {
    if (!(el.textContent || "").trim()) continue;
    const cs = getComputedStyle(el);
    hier.add(`${parseFloat(cs.fontSize)}/${cs.fontWeight}`);
  }
  out.hierarchyLevels = hier.size;

  // ⑧ 边框依赖度：用 border 分隔 vs 用间距分隔
  let bordered = 0;
  for (const el of vis) {
    const cs = getComputedStyle(el);
    const w = parseFloat(cs.borderBottomWidth || "0");
    if (w > 0 && el.clientWidth > 100) bordered += 1;
  }
  out.borderSeparators = bordered;

  // ⑨ 数据缺陷守卫（C18）：页面上可见的**技术性坏文本**。
  //
  // 为什么必须有：这类缺陷**不会让度量变差** —— 报错页照样 0 溢出、0 小热区、
  // 100% 栅格，于是它会被当成"这页没问题"混过去。实测两次踩到：
  //   · 建议页渲染「加载失败：…reading 'toFixed'」（get_recommendations 夹具缺 priority）
  //   · 学习页字段全 undefined（learn_* 夹具给的是 CardRow，后端是 LearnItem）
  //     （2026-10-22 补：学习页与 `learn.rs` 均已删除，这条史料的对应页面不存在了，
  //      但守卫本身照留 —— 它守的是"结构漏到界面上"这种失效方式，与具体页面无关。）
  // 两者在 c15/c16 的度量里都表现为"干净页面"。凡是"静默失效"，都必须有可见计数器。
  //
  // ★ Cycle 39 收紧判据：**只认技术标记，不认中文措辞**。
  //   原判据里有 `加载失败|加载中失败`，这有两个问题：
  //   ① **漏**：错误态的中文措辞各页不同（实测有「检索失败」「展开失败」「保存失败」），
  //      只认"加载失败"就等于漏掉了别的写法；而 C18 那个洞本可以靠 `TypeError` 抓住
  //      （完整报错是 `TypeError: Cannot read properties of undefined (reading 'toFixed')`）。
  //   ② **误报**：`加载失败：文件不存在` 这类是**我们故意写的**错误态文案，
  //      不该被算成"页面处于半成品状态" —— 否则每加一个错误态采集目标就要报一次假警。
  //   ⇒ 判据改为"是否泄漏了运行时内部信息"：undefined / NaN / TypeError / [object Object] …
  //     这既**更强**（任何措辞下都抓得住），又**无误报**（错误态是我们写的，不含这些）。
  const BROKEN = /(undefined|NaN|TypeError|Failed to fetch|is not a function|Cannot read propert|\[object Object\])/;
  let broken = 0;
  const brokenSamples: string[] = [];
  for (const el of vis) {
    // 只看**自身文本**（排除子元素），否则祖先会把整页文本都算一遍
    let own = "";
    for (let i = 0; i < el.childNodes.length; i++) {
      const n = el.childNodes[i];
      if (n.nodeType === 3) own += (n.textContent || "");
    }
    own = own.trim();
    if (!own || !BROKEN.test(own) || isLabNode(el)) continue;
    broken += 1;
    if (brokenSamples.length < 8) {
      const cls = (el.className || "").toString().trim().replace(/\s+/g, ".");
      brokenSamples.push(`<${el.tagName.toLowerCase()}${cls ? "." + cls : ""}> "${own.slice(0, 60)}"`);
    }
  }
  out.brokenText = broken;
  out.brokenTextSamples = brokenSamples;

  // ※ 「空盒子」守卫（Cycle 30）：**有可见外观却没有内容**的容器。
  //
  // 为什么必须有：现有度量族对这类缺陷**集体失明** ——
  //   · `brokenText` 只看文本（它根本没文本）；
  //   · 对比度只看**有文字**的元素；
  //   · 溢出 / 小热区 / 栅格 只看尺寸与位置；
  //   · 文字重叠要求"两个都有文字"。
  // 实测两次踩到**同一族**：
  //   · U17：weak 页底部常驻的 `.weak-toast` 在空文本时渲染成**空绿胶囊**
  //     （该页与那条 toast 已随薄弱体系于 2026-09-27 下线，这条留给同类问题作参照）；
  //   · C30：设置页保存成功后 `showError('', true)` 让 `#settings-error`
  //     变成**带底色的空胶囊**（用 DOM 探测确认：无 `hidden`、`textContent` 为空）。
  // 两者都"看起来没问题"，量出来也全是绿的 —— 又一个静默失效。
  //
  // 判据刻意保守（宁可漏报不要误报，否则又是一条会被无视的告警）：
  //   可见 + 有外观（背景 alpha/边框/阴影任一）+ **自身无文本 + 无任何子元素**。
  //   「有任何子元素就放过」是为了不把装饰性容器误判进来；
  //   命名上明显是装饰的（skel / divider / dot / spacer …）直接豁免。
  //
  // ⚠️ 首次实现漏了一类**必然误报**：`<input>` 这类**内容由属性而非子节点承载**的元素
  //    （input/textarea/select/img/svg/…）天生没有 textContent、也没有子元素，
  //    于是设置页 15 个输入框全被算成"空盒子"。
  //    排除表必须同时覆盖**元素自身**（不只是后代）；并且带 `aria-label`/`title`
  //    的元素对用户并非"空"，也一并放过。
  // ⚠️ 第二次误报：边界只认空格/连字符，认不出 BEM 的 `__` ——
  //    `vault-timeline__dot` 是时间轴的**装饰圆点**（本就该为空），
  //    却因 `__dot` 前面是下划线而没匹配上，一页虚报 36 个。
  //    边界字符集改成 `[\s_-]`。
  const EMPTY_OK = /(^|[\s_-])(skel|divider|sep|separator|spacer|dot|grain|noise|handle|grip|thumb|track|rail|stick)($|[\s_-])/i;
  /** 内容由属性/自绘承载、天生没有子节点的元素（自身即"有内容"） */
  const SELF_CONTENT = new Set([
    "input", "textarea", "select", "button", "img", "svg", "canvas", "video", "audio",
    "iframe", "progress", "meter", "hr", "br", "option", "optgroup", "area", "embed",
    "object", "source", "track", "col", "map", "slot",
    // 表格结构：**空的单元格是正常渲染**（设置页底部事件表的「详情」列就是空 <td>），
    // 实测漏掉这一族会稳定报 2 个误报 —— 误报比漏报更糟（会训练出无视告警的习惯）。
    "td", "th", "tr", "thead", "tbody", "tfoot", "colgroup", "table",
  ]);
  let emptyBoxes = 0;
  const emptyBoxSamples: string[] = [];
  for (const el of vis) {
    if (isLabNode(el)) continue;
    if (el.getAttribute("aria-hidden") === "true") continue;
    if (SELF_CONTENT.has(el.tagName.toLowerCase())) continue;
    if ((el.getAttribute("aria-label") || "").trim()) continue;
    if ((el.getAttribute("title") || "").trim()) continue;
    const cls = (el.className && typeof el.className === "string") ? el.className : "";
    if (EMPTY_OK.test(cls)) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 6 || r.height < 6) continue;   // 隐藏元素（display:none）尺寸为 0，天然被排除
    const cs = getComputedStyle(el);
    if (parseFloat(cs.opacity || "1") <= 0.02) continue;
    const bg = parseColor(cs.backgroundColor);
    const bgA = bg ? bg[3] : 0;
    const hasBorder = (["Top", "Right", "Bottom", "Left"] as const).some(
      (d) => parseFloat((cs as unknown as Record<string, string>)["border" + d + "Width"] || "0") > 0
    ) && cs.borderTopStyle !== "none";
    const hasShadow = !!cs.boxShadow && cs.boxShadow !== "none";
    if (bgA <= 0.05 && !hasBorder && !hasShadow) continue;
    if ((el.textContent || "").trim()) continue;  // 有文字 → 不是空盒子
    if (el.firstElementChild) continue;           // 有子元素 → 保守放过
    emptyBoxes += 1;
    if (emptyBoxSamples.length < 8) {
      emptyBoxSamples.push(
        `<${el.tagName.toLowerCase()}${cls.trim() ? "." + cls.trim().replace(/\s+/g, ".") : ""}>`
      );
    }
  }
  out.emptyBoxes = emptyBoxes;
  out.emptyBoxSamples = emptyBoxSamples;

  // ⑩' 悬浮球「可见状态图标数」（批 A1）
  //
  // 为什么需要这条：球的三态是**互斥**的 —— 任意时刻只该有一个图标可见。
  // 而改动前三个图标（K / 准星 / 三点）靠三条独立 `display` 规则切换，结构上
  // 允许"两个同时显示"，且**任何既有度量都看不见这种错**：
  //   · 它们都有内容 ⇒ 不是空盒子；· 都居中叠放 ⇒ 不溢出、不重叠（矩形相同）；
  //   · 都不含文字 ⇒ 对比度/坏文本都不管。
  // ⇒ 于是"两个图标叠在一起"是**全绿**的。这条度量把它变成可判定的数。
  //
  // 判据：`.ball-state` 里 `opacity > 0.5` 的个数。正常恒为 **1**。
  // 非球窗口没有 `.ball-state` ⇒ 得 0，由 EXPECT 只对 `win:ball-*` 断言，不影响其他页。
  {
    const states = Array.from(document.querySelectorAll<HTMLElement>(".ball-state"));
    let visibleIcons = 0;
    const visibleRoles: string[] = [];
    for (const el of states) {
      const cs = getComputedStyle(el);
      if (parseFloat(cs.opacity || "0") > 0.5) {
        visibleIcons += 1;
        visibleRoles.push(el.dataset.role || el.className);
      }
    }
    out.ballStateCount = states.length;
    out.ballStateIcons = visibleIcons;
    out.ballStateRoles = visibleRoles;
    out.ballDataState =
      (document.getElementById("ball") as HTMLElement | null)?.dataset.state ?? "";
  }

  // ⑩'' 「假数据探针」：页面上的数字类元素里，有几个是**非空且非 0/—** 的（批 B1）
  //
  // 为什么需要：假数据的**特征就是"空库时还有数"**。
  //   改动前仪表盘的「连续 7 天」「18 张到期」「预计 25 分钟」、侧边栏的「482」
  //   在任何库上都显示同一串数字 —— 而所有既有度量（溢出/对比度/坏文本/空盒子）
  //   对它们**全绿**：它们有文字、尺寸正常、颜色合规。
  //   ⇒ 于是"界面在编造数据"这件事**没有任何可计算的信号**。
  //
  // 判据：扫已知的"数字位"（`.stat-value` / `[data-statnum]` / `[data-stat]` /
  //   `.badge-mini` / `.streak-title` / `.start-desc` / `.start-time` / `.trend-note`），
  //   取其中的**数字**；返回非零数字的个数与样本。
  //   **空库场景下这个数必须为 0** —— 那才是"没有假数据"的可证伪形式。
  {
    // ⚠ 选择器必须只命中**数值位**，不能命中容器：
    //   第一版把 `.stat-card`（整张卡）也算进来，于是标签文案「7 日新增」里的 7
    //   被当成一个"非零数字" ⇒ 空库场景误报 1 处。
    //   容器与数值的区分正是这条度量的关键：**容器文本里混着标签，标签里带数字**。
    const NUM_SEL = [
      ".stat-value",
      "[data-statnum]",
      ".badge-mini",
      ".streak-title",
      ".start-desc",
      ".start-time",
      ".trend-note",
      // `.overview-stat-value` 2026-10-22 起已不存在（学习概览从「总卡数」大数字
      // 改成每日新增柱状图，见 master 清单第 6 条）。留着它不会报错，但会让人以为
      // 那条度量还在管概览 —— 顺手换成真正的新数值位：
      //   `.overview-note` 是「共 N 张 · 近 14 天新增 M 张」这句备注，它**确实**带数字，
      //   空库时必须为 0，正是这条度量要盯的东西。
      //   `.daily-chart__tick` 是日期刻度（10-22），**故意不选** —— 日期不是数据，
      //   把它算进来会让空库永远红。
      ".overview-note",
    ].join(",");
    const nums: string[] = [];
    const seen = new Set<Element>();
    for (const el of Array.from(document.querySelectorAll<HTMLElement>(NUM_SEL))) {
      if (isLabNode(el) || seen.has(el)) continue;
      seen.add(el);
      const txt = (el.textContent || "").trim();
      // 抽出文本里的数字（「连续 4 天」→ 4；「预计 12 分钟」→ 12）
      const m = txt.match(/\d+/g);
      if (!m) continue;
      for (const d of m) {
        if (Number(d) !== 0) nums.push(`${desc(el)}=${d}`);
      }
    }
    out.nonZeroNumbers = nums.length;
    out.nonZeroNumberSamples = nums.slice(0, 10);
  }

  // ⑩'' 下钻凭证（批 B2）：从 hash 里读出当前 filter 键。
  //
  // 为什么断言 hash 而不是列表条数：条数受夹具与排序影响，而**跳转有没有发生、
  // 参数对不对**是这次改动的核心契约。条数与统计值同口径由 CardList.matchesFilter
  // 与 get_stats 的实现一致性保证（两边都写清了口径）。
  {
    const h = location.hash || "";
    const m = h.match(/[?&]filter=([a-zA-Z0-9]+)/);
    out.drilldownFilter = m ? m[1] : "";
    out.drilldownHash = h;
  }

  // ⑩ 文本重叠（C20）：统计"自带文字、无元素子节点"的叶子之间**矩形相交**的对数。
  //
  // 为什么加：图谱页的节点标签互相压在一起，但溢出=0、小热区=0、对比度=0 ——
  // 所有既有度量都是绿的。**"两个文字叠在一起"是绝大多数度量都看不见的缺陷**，
  // 而它几乎必然是缺陷（合法重叠如浮层、徽章会盖住文字，但那时被盖的那个
  // 会被算作父级的文本而非自己的叶子文本，这里只看自身文本节点，故噪音很低）。
  const leaves: { r: DOMRect; el: Element; label: string }[] = [];
  let occludedCount = 0;
  for (const el of vis) {
    let own = "";
    let hasElChild = false;
    for (let i = 0; i < el.childNodes.length; i++) {
      const n = el.childNodes[i];
      if (n.nodeType === 3) own += (n.textContent || "");
      else if (n.nodeType === 1) hasElChild = true;
    }
    own = own.trim();
    if (!own || hasElChild) continue;
    // 不可见的不算：opacity:0 的文字压不到任何东西（图谱页的"次要标签"就是这样，
    // 悬停才显现）。不排除的话会把"设计上有意隐藏"误报成重叠。
    if (parseFloat(getComputedStyle(el).opacity || "1") === 0) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.height < 1) continue;
    if (isOccluded(el, r)) {
      occludedCount += 1;
      continue;
    }
    const cls = (el.className || "").toString().trim().split(/\s+/)[0] || el.tagName.toLowerCase();
    leaves.push({ r, el, label: `${cls}"${own.slice(0, 14)}"` });
  }
  let overlapPairs = 0;
  let offscreenPairs = 0;
  const overlapSamples: string[] = [];
  for (let i = 0; i < leaves.length; i++) {
    for (let j = i + 1; j < leaves.length; j++) {
      const a = leaves[i].r;
      const b = leaves[j].r;
      // 重叠区的四边
      let x0 = Math.max(a.left, b.left);
      let x1 = Math.min(a.right, b.right);
      let y0 = Math.max(a.top, b.top);
      let y1 = Math.min(a.bottom, b.bottom);
      if (x1 - x0 <= 0 || y1 - y0 <= 0) continue;
      // ★ 先裁到视口：看不到的地方不算视觉缺陷。
      //   实测踩到：卡片页详情面板里 `overflow-y:auto` 的内容矩形会延伸到面板可视区之外
      //   （y≈650~720，而视口只有 600 高），列表也在屏幕外 ——
      //   两处都看不见，却被算成 7 处"重叠"。诊断证据是 `elementFromPoint` 返回 null
      //   （命中测试在视口外无效），而重叠点坐标恰好落在视口下方。
      //   本度量是**视口**度量（与截图一致）；首屏以下由 `--bottom` 单独采集覆盖。
      const vy0 = Math.max(y0, 0);
      const vy1 = Math.min(y1, window.innerHeight);
      const vx0 = Math.max(x0, 0);
      const vx1 = Math.min(x1, window.innerWidth);
      if ((vx1 - vx0) * (vy1 - vy0) < 12) {
        offscreenPairs += 1;
        continue;
      }
      x0 = vx0; x1 = vx1; y0 = vy0; y1 = vy1;
      // 再判"是否同一绘制层"：不同层叠上下文里的两个元素不会被画在同一层上，
      // 矩形相交也不构成视觉重叠（覆盖式浮层盖住底下的内容是设计如此）。
      if (stackingRoot(leaves[i].el) !== stackingRoot(leaves[j].el)) continue;
      // 最后判遮挡：重叠区中心若被别的（不透明的）元素盖住，这处重叠在视觉上不存在。
      const cx = (x0 + x1) / 2;
      const cy = (y0 + y1) / 2;
      if (pointCoversOthers(cx, cy, [leaves[i].el, leaves[j].el])) continue;
      overlapPairs += 1;
      if (overlapSamples.length < 10) {
        overlapSamples.push(`${leaves[i].label} ∩ ${leaves[j].label} (${Math.round(x1 - x0)}x${Math.round(y1 - y0)}px)`);
      }
    }
  }
  out.textOverlapPairs = overlapPairs;
  out.textOverlapSamples = overlapSamples;
  // 落在视口外的重叠对数单列（不静默丢弃）
  out.textOverlapOffscreen = offscreenPairs;
  // ★ 必须给出分母：否则"重叠对数 = 0"既可能是"真没有"，也可能是"这个度量根本没筛到任何叶子"
  //   （第一次跑就是 0，正是因为这条才发现漏了 SVG 元素 —— 见下面的注释）。
  out.textLeafCount = leaves.length;
  // 被浮层盖住的文字单列（不静默丢弃 —— "排除了多少"本身是信息）
  out.textOccludedCount = occludedCount;

  // ⑪ 实际渲染出来的类名集合（C21）。
  //
  // 为什么记这个：静态扫描分不清"死选择器"和"由字符串拼接生成、静态看不见的类名"
  // （`'vault-force__edge--' + e.origin`、`e.ok ? 'evt-ok' : 'evt-fail'` …）。
  // 把每页**真实渲染后**出现过的类名并起来，就是一份权威的"在用清单"：
  // 一个类名只要在任一页面的真实 DOM 里出现过，它就不是死选择器。
  // —— 运行时证据优先于静态推断（这是本项目反复吃到的一条）。
  const classSet = new Set<string>();
  for (const el of vis) {
    const cn = (el.getAttribute && el.getAttribute("class")) || "";
    for (const c of cn.split(/\s+/)) {
      if (c) classSet.add(c);
    }
  }
  out.classNames = Array.from(classSet).sort();

  // ⑫ IPC 调用记录 + 自检结果（C27）。
  //
  // 为什么加：前端 7 套自检把结论经 `invoke("xxx_selftest_result", payload)` 回填，
  // 而无头环境里 Rust 不在场、桩原先把这句丢掉 → **自检结果不可读**。
  // 现在桩会记录每次 invoke，这里取回来：
  //   · `invokeCommands`  — 本次页面到底调了哪些命令（能发现"页面根本没调后端"这类问题）
  //   · `selftestReports` — 自检回填的载荷（**这就是"自检跑了吗、报了什么"的答案**）
  const logFn = (window as unknown as { __labInvokeLog?: () => { cmd: string; args: unknown }[] })
    .__labInvokeLog;
  if (typeof logFn === "function") {
    const calls = logFn() || [];
    out.invokeCount = calls.length;
    out.invokeCommands = Array.from(new Set(calls.map((c) => c.cmd))).sort();
    const reports = calls.filter((c) => /selftest_result$/.test(c.cmd));
    out.selftestReports = reports.map((c) => {
      let s = "";
      try {
        s = JSON.stringify(c.args);
      } catch {
        s = String(c.args);
      }
      return `${c.cmd}: ${s.length > 1500 ? s.slice(0, 1500) + "…(截断)" : s}`;
    });
    // `phase0_log` 的载荷就是自检自己的**进度轨迹**（`selftest:xxx`）。
    // 自检没回填结果时，这条轨迹能直接指出"停在哪一步"。
    out.logMessages = calls
      .filter((c) => c.cmd === "phase0_log")
      .map((c) => {
        const a = c.args as { point?: string } | undefined;
        return String(a?.point ?? JSON.stringify(c.args));
      });
  }

  out.title = document.title;
  out.path = location.hash || "#/";
  out.bodyTextLength = (document.body.innerText || "").length;
  // ★ 视口必须**每一页都记**（原先只在 drawWindowFrame 里对三个窗口页记）。
  //   为什么关键：实测 Edge 无头下 --dump-dom 的视口 ≠ --screenshot 的视口
  //   （宽 −26、高 −93，且宽度有 496px 下限）。若不记录，就无从发现
  //   "度量数与截图不同源" 这件事 —— 详见 shoot.py 的补偿逻辑。
  out.viewport = `${window.innerWidth}x${window.innerHeight}`;
  return out;
}

/** 真实窗口尺寸 —— **从 `tauri.conf.json` 派生，不再手抄**。
 *
 *  ★ 2026-09-27 批 A1：这张表原先硬编码，且**已经过期**：
 *      `ball.html` 写 56×56（真实是 72，本轮改成 80）、
 *      `panel.html` 写 420×620（真实是 380×560）。
 *    后果很隐蔽：参考框画错 ⇒ 采集图上那句「框外内容会被裁掉」是**错的**，
 *    而它恰恰是判断"悬浮球投影被裁"的唯一手段 —— 拿一个错的尺子去量，
 *    要么放过真问题、要么制造假问题。
 *
 *  硬编码尺寸属于「断言写死了会变的量」（本项目反假绿铁律第 3 条）。
 *  这里改为**直接读配置**：窗口尺寸只有一个真源，改了自动跟随。
 *
 *  无头浏览器有**最小窗口宽度**（约 500px），因此窗口类页面（球/浮窗/面板）
 *  在 lab 里必然被放在更大的视口里渲染 —— 位置看起来会偏。
 *  参考框的作用是让每次采集都能一眼看出**内容是否会被真实窗口裁掉**。 */
const REAL_WINDOW: Record<string, [number, number]> = (() => {
  const out: Record<string, [number, number]> = {};
  // tauri.conf.json 的 app.windows[] 每项形如 { url: "ball.html?win=ball", width, height }
  const wins = (tauriConf as { app?: { windows?: Array<Record<string, unknown>> } }).app?.windows ?? [];
  for (const w of wins) {
    const url = typeof w.url === "string" ? w.url : "";
    const file = url.split("?")[0];
    const width = typeof w.width === "number" ? w.width : 0;
    const height = typeof w.height === "number" ? w.height : 0;
    if (file && width > 0 && height > 0) out[file.toLowerCase()] = [width, height];
  }
  return out;
})();

/** 供自检/调试：当前从配置读到的窗口尺寸表。 */
export function realWindowSizes(): Record<string, [number, number]> {
  return { ...REAL_WINDOW };
}

function drawWindowFrame(m: M) {
  const file = (location.pathname.split("/").pop() || "index.html").toLowerCase();
  const size = REAL_WINDOW[file];
  if (!size) return;
  // 幂等：run() 会被调度多次，不先删就会出现 2~3 个重影框（截图难看，
  // 而且每个框都往 DOM 里塞一行说明文字）。
  const stale = document.getElementById("__winframe");
  if (stale) stale.remove();
  const [w, h] = size;
  const box = document.createElement("div");
  box.id = "__winframe";
  // 关键：框必须**以视口中心对齐**。真实运行时视口就等于窗口尺寸，
  // 窗口内的 fixed 居中元素（悬浮球就是 left/top:50% + translate(-50%,-50%)）
  // 位于视口正中 —— 所以把框画在视口中心，才能正确表达"框外即被裁掉"。
  box.style.cssText = [
    "position:fixed",
    `left:calc(50% - ${w / 2}px)`,
    `top:calc(50% - ${h / 2}px)`,
    `width:${w}px`, `height:${h}px`,
    "border:1px dashed rgba(220,38,38,0.75)",
    "box-sizing:border-box", "pointer-events:none", "z-index:2147483647",
  ].join(";");
  const tag = document.createElement("div");
  tag.textContent = `真实窗口 ${w}×${h}（框外内容会被裁掉）`;
  tag.style.cssText =
    "position:absolute;left:0;top:100%;font:11px/1.4 monospace;color:#dc2626;white-space:nowrap";
  box.appendChild(tag);
  document.body.appendChild(box);
  m.realWindow = `${w}x${h}`;
}

function run() {
  let m: M = {};
  try {
    m = measure();
    drawWindowFrame(m);
  } catch (e) {
    m = { error: errText(e) };
  }
  // ★ 幂等：本函数会被调度 3 次（DOMContentLoaded / load / 定时），
  //   原先每次都 `appendChild` 一个新的同 id `<pre>` —— 于是 DOM 里有 3 份度量，
  //   而 shoot.py 的 `re.search` 取到的是**最早**那份（页面刚出来、异步数据可能还没到），
  //   等于用"半成品状态"的读数当结论。改为先删旧节点，保证**最后一次**生效。
  const old = document.getElementById("__uimetrics");
  if (old) old.remove();
  const pre = document.createElement("pre");
  pre.id = "__uimetrics";
  pre.style.display = "none";
  pre.textContent = JSON.stringify(m);
  document.body.appendChild(pre);
}

// 页面渲染有异步加载，稍等再测。
//
// ★ C27：改成**按进度多次取数、以最后一次为准**（`run()` 里的 `<pre>` 是幂等的，会先删旧节点）。
//   为什么：此前只在 ~1.2/1.5s 取数，而截图是在 `--virtual-time-budget=6000` 的**末尾**拍的 ——
//   两者时机不一致。实测踩到：事件触发的自检要遍历 9 个路由并做最长 20s×2 的轮询，
//   1.2s 时还没跑完，于是 metrics 里"自检没有回填"，看起来像自检坏了，其实只是**取得太早**。
//
// ★ `?labmeasure=<ms>` 可以把取数时刻整体推迟（配合 shoot.py 里该目标的虚拟时间预算）。
//   自检类目标需要它：phase1 的两段 `pollFor(..., 300, 20000)` 合起来要 ~40s 虚拟时间，
//   默认 5.6s 根本到不了回填那一步。**放大预算还不够，取数时刻也得跟着推迟** ——
//   否则预算再大，你量到的仍是"跑到一半"的状态。
const _measureParams = new URLSearchParams(location.search || "");
const _measureAt = parseInt(_measureParams.get("labmeasure") || "", 10);
const _explicit = Number.isFinite(_measureAt) && _measureAt > 0;
const _schedule = _explicit ? [_measureAt, _measureAt + 1500, _measureAt + 3000]
                            : [1200, 2000, 3200, 4800, 5600];
_schedule.forEach((ms) => setTimeout(run, ms));
// ★ `load` / `DOMContentLoaded` 的兜底取数**只在默认调度下加**（Cycle 40 修正）。
//
//   它们的存在意义是"数据晚到时补一次"。但它们是**无条件**加进来的，
//   于是会**盖掉显式指定的 `labmeasure`** —— 幂等策略是"后写的生效"，
//   而 `load + 2400ms` 完全可能晚于 `labmeasure`。
//   实测踩到：弱项页的 toast 只活 3 秒（~300ms 出现、~3300ms 消失），
//   显式 `labmeasure=2500` 明明取到了 toast，最终落盘的却是 `load+2400`（≈3300）
//   那一刻的快照 —— **toast 已经消失**，于是"这个目标采到了 toast"变成一句空话
//   （靠 Cycle 40 新加的 `EXPECT_CLASS` 才被照出来）。
//   ⇒ 显式指定取数时刻就**不要再有别的取数时刻**，否则那个参数就是骗人的。
if (!_explicit) {
  window.addEventListener("load", () => setTimeout(run, 2400));
  document.addEventListener("DOMContentLoaded", () => setTimeout(run, 2400));
}
