/* 对照台的装配：往两个**真实**窗口里注入语言模式的内容。
 *
 * 这个文件只做三件事：
 *   1. 等真实窗口加载完，把 `cards.css` 注入进它的文档；
 *   2. 往 `#msgs` 里放「圈选条 → 加载 → 语言卡」；
 *   3. 往菜单里插「语言学习」一项。
 *
 * 刻意**不**做的：不复制窗口样式、不模拟面板的 JS 行为（滚动、输入、流式）。
 * 那属于产品代码，demo 假装它有，只会让评审误判「已经能用了」。
 */
import { card, loading, selection } from "./render.js";
import { WORD, WORD_HOMOPHONE, SENTENCE, PASSAGE, EDGE, SEARCHES } from "./data.js";

/* ── 注入进 iframe 的样式 ─────────────────────────────────────────
 * iframe 与父页同源（同一个静态服务器），所以能直接操作 contentDocument。
 * 卡片样式做成 <link> 而不是内联字符串：浏览器会缓存，切卡时不重复解析。 */
function injectStyles(doc) {
  if (doc.querySelector('link[data-lang-demo]')) return;
  const link = doc.createElement("link");
  link.rel = "stylesheet";
  link.href = "/lang-demo/cards.css";
  link.setAttribute("data-lang-demo", "");
  doc.head.append(link);
}

/* ── 等 iframe 就绪 ───────────────────────────────────────────────
 * 判据由调用方给（面板等 `#msgs`、菜单等 `#menu`）——
 * 上一版写死等 `#msgs`，结果菜单那条 promise 永远不 resolve，
 * 「语言学习」一项静默没插进去，而页面上看不出来任何异常。
 *
 * 若在 load 事件之后才挂监听就会永远等不到（缓存命中时 load 可能已触发过），
 * 所以先检查一次，再挂 once 监听，最后留一个轮询兜底。 */
function whenReady(frame, selector) {
  return new Promise((resolve) => {
    const ok = () => Boolean(frame.contentDocument?.querySelector(selector));
    let tries = 0;
    let timer = 0;
    /* 同一个 promise 只兑现一次；后续的 load / 轮询直接返回。 */
    let settled = false;
    const settle = () => {
      if (settled) return;
      settled = true;
      clearInterval(timer);
      frame.removeEventListener("load", check);
      resolve(ok() ? frame.contentDocument : null);
    };
    const check = () => {
      if (ok()) settle();
    };
    frame.addEventListener("load", check);
    timer = setInterval(() => {
      tries += 1;
      if (ok() || tries > 60) settle();
    }, 100);
    check();
  });
}

/* 圈选来源的用户可读名。
 * `uia:selection` / `ocr:low` 这些是**内部字段值**，不该出现在界面上 ——
 * 用户看到「uia:selection」只会困惑。这里只翻成人话，不改变任何逻辑。 */
const SOURCE_ZH = {
  "uia:selection": "选区",
  "uia:value": "输入框",
  "uia:text": "整页文字",
  "ocr:low": "识别（低质量）",
};

function sourceLabel(src) {
  return SOURCE_ZH[src] || null;
}

/* ── 面板：注入一张卡 ──────────────────────────────────────────────
 * 每次都把 `#msgs` 清空再注入：对照台一次只看一档，
 * 堆着上一张卡会让「气泡内边距对不对」变得看不出来。 */
function showCase(doc, key) {
  const msgs = doc.getElementById("msgs");
  if (!msgs) return;
  msgs.replaceChildren();

  /* 真实面板加载时会自己往 #msgs 里塞一条欢迎语，清掉。 */
  const pick = (k) => {
    switch (k) {
      case "word": return { data: WORD, search: SEARCHES.word, source: "uia:selection" };
      case "homophone": return { data: WORD_HOMOPHONE, search: SEARCHES.homophone, source: "uia:selection" };
      case "sentence": return { data: SENTENCE, search: SEARCHES.sentence, source: "uia:selection" };
      case "passage": return { data: PASSAGE, search: SEARCHES.passage, source: "uia:selection" };
      case "noPhonetic": return { data: EDGE.noPhonetic, search: SEARCHES.noPhonetic, source: "uia:selection" };
      case "lowOcr": return { data: EDGE.lowOcr, search: SEARCHES.lowOcr, source: "ocr:low" };
      default: return null;
    }
  };

  if (key === "loading") {
    msgs.append(selection(SEARCHES.word, sourceLabel("uia:selection")));
    msgs.append(loading("查词典中"));
    requestAnimationFrame(() => requestAnimationFrame(growToFit));
    return;
  }

  const spec = pick(key);
  if (!spec) return;

  /* 圈选条：长文只显示前 60 字 + 省略号 —— 整段原文贴一遍会把卡片挤出屏幕，
     而用户刚圈完，他知道自己圈了什么。 */
  const shown =
    spec.search.length > 60 ? spec.search.slice(0, 60).trimEnd() + "…" : spec.search;
  msgs.append(selection(shown, sourceLabel(spec.source)));
  msgs.append(card(spec.data, { onAction: (label) => console.info("[lang-demo] 动作:", label) }));

  /* 内容换了高度也变了，量一次。等一帧让排版落定再量，
     否则量到的是插入前的 scrollHeight。 */
  requestAnimationFrame(() => requestAnimationFrame(growToFit));
}

/* ── 菜单：插入「语言学习」一项 ───────────────────────────────────
 * 位置在「新对话」下面、分隔线上方。
 *
 * ⚠ 这里**故意不调窗口高度**：菜单窗写死 212×172，多一项就会溢出。
 *   对照台把溢出如实露出来，让评审看到「必须同步改 tauri.conf.json」这件事。
 *   若在这里用 CSS 把内容压小去凑高度，问题就被藏起来了 —— 上线才会发现。 */
function patchMenu(doc) {
  if (doc.querySelector('[data-lang-menu]')) return;
  const menu = doc.getElementById("menu");
  if (!menu) return;

  const sep = menu.querySelector(".sep");
  const btn = doc.createElement("button");
  btn.className = "mi";
  btn.type = "button";
  btn.setAttribute("role", "menuitem");
  btn.setAttribute("data-lang-menu", "");
  btn.innerHTML =
    '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 5h10M9 3v2M6.5 5c0 4 3 7 7 8M12 5c0 4-3 7-7 8M14 19l4-9 4 9M15.5 16h5"/></svg>' +
    '<span>语言学习</span>' +
    '<span class="hint">开</span>';
  /* 插在「新对话」之后，保持「操作类在上、设置类在下」的现有分组 */
  const newchat = menu.querySelector('[data-action="newchat"]');
  if (newchat) newchat.after(btn);
  else if (sep) sep.before(btn);
  else menu.append(btn);
}

/* ── 启动 ────────────────────────────────────────────────────────── */
const panelFrame = document.getElementById("panel");
const menuBefore = document.getElementById("menuBefore");
const menuAfter = document.getElementById("menuAfter");

/* 面板宽度：真实窗口可拖（340~800），这里直接改 iframe 宽度。
 *
 * 高度不写死 560：真实窗口是 560 起步、可拖高，而一张词条卡往往比 560 长。
 * 若这里固定 560，评审只能看到被 `#msgs` 裁掉一半的卡，误以为版式有问题。
 * 所以按「内容实际需要多高」给 —— 面板内部 `#msgs` 是 flex:1 + 滚动，
 * 外层给多少它就长多少，正好是产品里拖高窗口的效果。 */
function setWidth(w) {
  panelFrame.style.width = w + "px";
  panelFrame.parentElement.style.width = w + "px";
  growToFit();
}

/* 让 iframe 高度贴合其内容：量 `#card` 的 scrollHeight 再补回去。 */
function growToFit() {
  const doc = panelFrame.contentDocument;
  const cardEl = doc?.getElementById("card");
  if (!cardEl) return;
  /* `#card` 是 `position: fixed; inset: 0` ⇒ 它永远等于窗口大小，
     量不到内容高度。真正的高度来源是 `#msgs` 的 scrollHeight
     加上头部、chips 栏、输入区这三块固定高度的兄弟。 */
  const msgs = doc.getElementById("msgs");
  if (!msgs) return;
  let chromeH = 0;
  for (const el of cardEl.children) {
    if (el === msgs) continue;
    const cs = doc.defaultView.getComputedStyle(el);
    if (cs.display === "none" || cs.position === "fixed") continue;
    chromeH += el.getBoundingClientRect().height;
  }
  const need = Math.max(560, msgs.scrollHeight + chromeH + 2);
  panelFrame.style.height = need + "px";
}

document.getElementById("widths").addEventListener("click", (e) => {
  const btn = e.target.closest("[data-w]");
  if (!btn) return;
  for (const b of document.querySelectorAll("#widths [data-w]")) {
    b.setAttribute("aria-pressed", String(b === btn));
  }
  setWidth(Number(btn.dataset.w));
});

document.getElementById("pick").addEventListener("click", (e) => {
  const btn = e.target.closest("[data-case]");
  if (!btn) return;
  for (const b of document.querySelectorAll("#pick [data-case]")) {
    b.setAttribute("aria-pressed", String(b === btn));
  }
  if (panelDoc) showCase(panelDoc, btn.dataset.case);
});

/* ── 主题 ─────────────────────────────────────────────────────────
 * 产品里 `src/app/appearance.ts` 会给根元素设 `data-theme="dark"`，
 * 令牌自动换值。对照台必须能切，否则深色下卡片对比度、边框可见性
 * 这些真正会出问题的地方永远看不到。
 *
 * 注意：iframe 里的真实窗口是**独立文档**，父页设属性管不到它，
 * 得逐个 iframe 文档设一遍。 */
function setTheme(theme) {
  const t = theme === "dark" ? "dark" : "light";
  for (const d of [document, panelDoc, menuBeforeDoc, menuAfterDoc]) {
    if (!d) continue;
    if (t === "dark") d.documentElement.setAttribute("data-theme", "dark");
    else d.documentElement.removeAttribute("data-theme");
  }
}

document.getElementById("theme").addEventListener("click", (e) => {
  const btn = e.currentTarget;
  const next = btn.getAttribute("aria-pressed") === "true" ? "light" : "dark";
  btn.setAttribute("aria-pressed", String(next === "dark"));
  setTheme(next);
});

let panelDoc = null;
let menuBeforeDoc = null;
let menuAfterDoc = null;

(async () => {
  /* 支持 `?case=sentence&w=340&theme=dark`：让截图与评审能直达某一档，
     不必手动点。参数非法时退回默认档，不报错。 */
  const params = new URLSearchParams(location.search);
  const wantCase = params.get("case");
  const wantW = Number(params.get("w")) || 380;
  const wantTheme = params.get("theme");

  setWidth(wantW);
  for (const b of document.querySelectorAll("#widths [data-w]")) {
    b.setAttribute("aria-pressed", String(Number(b.dataset.w) === wantW));
  }

  panelDoc = await whenReady(panelFrame, "#msgs");
  if (panelDoc) {
    injectStyles(panelDoc);
    const startCase =
      wantCase && document.querySelector(`#pick [data-case="${wantCase}"]`) ? wantCase : "word";
    for (const b of document.querySelectorAll("#pick [data-case]")) {
      b.setAttribute("aria-pressed", String(b.dataset.case === startCase));
    }
    showCase(panelDoc, startCase);
  }

  /* 菜单两态：左边保持原样，右边插入语言学习 */
  menuBeforeDoc = await whenReady(menuBefore, "#menu");
  if (menuBeforeDoc) injectStyles(menuBeforeDoc);

  menuAfterDoc = await whenReady(menuAfter, "#menu");
  if (menuAfterDoc) {
    injectStyles(menuAfterDoc);
    patchMenu(menuAfterDoc);
  }

  /* 菜单窗尺寸按 tauri.conf.json 写死，iframe 也要按真实尺寸给 ——
     这样「溢出被裁掉」的样子才和产品里一致。 */
  for (const f of [menuBefore, menuAfter]) {
    f.style.width = "212px";
    f.style.height = "172px";
  }

  if (wantTheme === "dark") {
    document.getElementById("theme").setAttribute("aria-pressed", "true");
    setTheme("dark");
  }

  document.documentElement.dataset.ready = "1";
})();
