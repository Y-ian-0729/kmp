/**
 * `sanitizeHtml` 的**行为**回归网（`src/app/study/render/flow.ts`）。
 *
 * 为什么要有这份东西（2026-11-24 代码评审 S3 / M3）：
 *   ① S3 —— 旧实现是**黑名单**（删危险标签 + 删 `on*` + 删 `javascript:`），
 *      漏掉 `srcdoc` / `formaction` / `srcset` / `data:` 协议 / SVG 命名空间；
 *   ② M3 —— 前端原先只有自研 selftest（要真机 + 环境变量才跑），
 *      纯函数级的回归只能靠端到端自检，定位成本高。
 *   这条测试把"喂什么必须变干净"钉在 `pnpm test` 里，不需要起 App。
 *
 * ⚠ 载荷清单**不复用** `src/selftest/study.ts::SANITIZE_CASES`：
 *   复用的话，被测清单被删掉一条时测试也跟着少一条 ⇒ **判据自己失效**。
 *   两份各写各的，删一边才会红。（这条纪律来自 selftest 的原注释，不是新发明。）
 */
import { describe, expect, it } from "vitest";
import { sanitizeHtml } from "../src/app/study/render/flow";

const DANGER_TAGS = ["SCRIPT", "STYLE", "LINK", "IFRAME", "OBJECT", "EMBED", "BASE", "META", "FORM"];

/** 重新解析后数结构 —— 不按"输出里有没有这个串"断（`innerHTML` 往返会把 `<` 转义，按串断会假红）。 */
function scan(html: string): { tags: number; handlers: number; jsUrls: number } {
  const doc = new DOMParser().parseFromString(html, "text/html");
  let tags = 0;
  let handlers = 0;
  let jsUrls = 0;
  for (const el of Array.from(doc.body.querySelectorAll("*"))) {
    if (DANGER_TAGS.includes(el.tagName)) tags += 1;
    for (const a of Array.from(el.attributes)) {
      const n = a.name.toLowerCase();
      if (n.startsWith("on")) handlers += 1;
      if (
        (n === "href" || n === "src" || n === "xlink:href") &&
        a.value.replace(/[\u0000-\u0020]+/g, "").toLowerCase().startsWith("javascript:")
      ) {
        jsUrls += 1;
      }
    }
  }
  return { tags, handlers, jsUrls };
}

/** 危险载荷：每条净完之后残余必须是 0。 */
const ATTACKS: [string, string][] = [
  ["script", "<p>ok</p><script>window.__pwned=1</script>"],
  ["style", "<style>body{display:none}</style><p>t</p>"],
  ["link", '<link rel="stylesheet" href="https://evil.example/x.css">'],
  ["iframe", '<iframe src="https://evil.example/"></iframe>'],
  ["object", '<object data="x.swf"></object>'],
  ["embed", '<embed src="x.swf">'],
  ["base", '<base href="https://evil.example/">'],
  ["meta_refresh", '<meta http-equiv="refresh" content="0;url=https://evil.example/">'],
  ["form", '<form action="https://evil.example/"><input name="a"></form>'],
  ["onerror", '<img src="x" onerror="window.__pwned=1">'],
  ["onclick", '<div onclick="window.__pwned=1">t</div>'],
  ["on_upper", '<div ONCLICK="window.__pwned=1">t</div>'],
  ["js_href_obfuscated", '<a href="  JaVa\tScRiPt:alert(1)">c</a>'],
  ["js_href", '<a href="javascript:alert(1)">c</a>'],
  ["js_src", '<img src="javascript:alert(1)">'],
  ["js_xlink", '<svg><a xlink:href="javascript:alert(1)"><text>x</text></a></svg>'],
  ["split_tag", "<scr<script>ipt>window.__pwned=1</script>"],
  ["nested", "<div><span><script>window.__pwned=1</script></span></div>"],
  // ↓ 2026-11-24 评审 S3 点名的五类：旧实现全放过去了
  ["srcdoc", '<iframe srcdoc="<script>window.__pwned=1</script>"></iframe>'],
  ["formaction", '<button formaction="javascript:alert(1)">x</button>'],
  ["srcset", '<img srcset="x.png 1x, javascript:alert(1) 2x" src="a.png">'],
  ["data_href", '<a href="data:text/html,<b>x</b>">c</a>'],
  ["svg_script", "<svg><script>window.__pwned=1</script></svg>"],
  ["svg_foreign", '<svg><foreignObject><iframe src="https://evil.example/"></iframe></foreignObject></svg>'],
  ["style_expression", '<div style="width:expression(alert(1))">t</div>'],
];

describe("sanitizeHtml", () => {
  it.each(ATTACKS)("净完没有残余：%s", (_name, src) => {
    const clean = sanitizeHtml(src);
    expect(scan(clean)).toEqual({ tags: 0, handlers: 0, jsUrls: 0 });
  });

  it.each(ATTACKS)("幂等：再净一次逐字不变（%s）", (_name, src) => {
    const once = sanitizeHtml(src);
    expect(sanitizeHtml(once)).toBe(once);
  });

  it("良性内容原样保留 —— 否则「全删了」也能满足残余为 0（假绿）", () => {
    const src = '<p>hello <b>world</b></p><a href="https://example.com">L</a><img alt="cap" src="a.png">';
    const clean = sanitizeHtml(src);
    const doc = new DOMParser().parseFromString(clean, "text/html");
    const tags = Array.from(doc.body.querySelectorAll("*")).map((e) => e.tagName);
    for (const t of ["P", "B", "A", "IMG"]) expect(tags).toContain(t);
    expect(doc.body.textContent).toBe("hello worldL");
  });

  it("`img[src]=data:image/*` 必须保留（页图裁完就是 data URL 内联的）", () => {
    const clean = sanitizeHtml('<img src="data:image/png;base64,iVBORw0KGgo=" alt="p">');
    expect(clean).toContain("data:image/png");
  });

  it("`data:image/svg+xml` 不放行 —— SVG 里能带脚本", () => {
    const clean = sanitizeHtml('<img src="data:image/svg+xml;base64,PHN2Zz4=" alt="p">');
    expect(clean).not.toContain("data:image/svg+xml");
  });

  // ── S-03（第 1 轮评审）：不许用样式伪造全屏界面 ────────────────────────
  it("能盖住整个应用的 style（fixed + inset + z-index）整条丢弃", () => {
    const clean = sanitizeHtml(
      '<div style="position:fixed;inset:0;z-index:99999;background:#fff">登录</div>',
    );
    expect(clean).not.toMatch(/position/i);
    expect(clean).not.toMatch(/inset/i);
    expect(clean).not.toMatch(/z-index/i);
    // 正文必须留着 —— 否则"全删了"也能满足上面三条
    expect(clean).toContain("登录");
  });

  it("`position:sticky` 与 `inset-*` 同样拒绝", () => {
    expect(sanitizeHtml('<div style="position:sticky;top:0">x</div>')).not.toMatch(/position/i);
    expect(sanitizeHtml('<div style="inset-inline-start:0">x</div>')).not.toMatch(/inset/i);
  });

  it("良性的内联样式仍然保留（收窄不是删除）", () => {
    const clean = sanitizeHtml('<span style="color:red;font-weight:bold">红字</span>');
    expect(clean).toContain("color:red");
    expect(clean).toContain("红字");
  });

  it("`transform` 刻意**不**拦 —— 它不脱离文档流，而 pdf.js 文字层依赖它", () => {
    const clean = sanitizeHtml('<div style="transform:translateY(4px)">x</div>');
    expect(clean).toContain("transform");
  });

  it("非白名单标签展开保留正文，不整块删（`<font>`/`<marquee>` 里是正文）", () => {
    const clean = sanitizeHtml("<font color=red><marquee>保留的正文</marquee></font>");
    expect(clean).toContain("保留的正文");
    expect(clean).not.toContain("marquee");
  });
});
