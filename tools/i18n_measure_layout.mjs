#!/usr/bin/env node
/**
 * 固定尺寸窗口的「最长串实测」—— 方案 §8.3 / P5 验收。
 *
 * ── 为什么需要它 ──────────────────────────────────────────────────────
 * `kmp-panel` 是 380×560、`kmp-ballmenu` 是 212×172，两个都**不可缩放**。
 * 德语/法语比中文长 2~3 倍，泰语能到 4 倍。这些窗口里放不下时不会报错：
 * `ballmenu` 的 `.mi` 是 `white-space: nowrap` + 容器 `overflow: hidden`
 * ⇒ 文字**直接被裁掉**，用户看到 `Fenster im Vordergr`。
 * 靠肉眼在 8 语种里找这种截断，一定会漏。
 *
 * ── 怎么测的 ─────────────────────────────────────────────────────────
 * 起一个最小静态服务（不跑 vite —— 这里只需要 HTML + CSS + 字典），
 * 用 Chrome headless 打开一个测试页，把 panel/ballmenu/ball 三个入口塞进
 * **精确尺寸**的 iframe，按每份字典把 `data-i18n*` 填上，再逐元素比对
 * `scrollWidth - clientWidth` / `scrollHeight - clientHeight`。
 *
 * `overflow: auto|scroll` 的容器跳过 —— 那是有意横滑的（`.chips-bar`），
 * 溢出是设计，不是缺陷。
 *
 * 用法：
 *   node tools/i18n_measure_layout.mjs            # 全部 8 语种 × 3 窗口
 *   node tools/i18n_measure_layout.mjs --locale de
 *   node tools/i18n_measure_layout.mjs --json     # 机器可读
 */

import { readFileSync, existsSync } from "node:fs";
import { createServer } from "node:http";
import { execFile } from "node:child_process";
import { join, extname, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = dirname(fileURLToPath(import.meta.url)).replace(/[\\/]tools$/, "");
const LOCALES = ["zh-CN", "en", "ja", "ko", "th", "de", "es", "fr"];

/**
 * 三个自绘窗口的尺寸 —— **从 `src-tauri/tauri.conf.json` 读**，不手抄。
 *
 * 手抄必然过期：`src/lab/measure.ts` 的注释记过同一件事（"球写 56、
 * panel 写 420×620，两个都已过期"）。本轮改 ballmenu 宽度时，
 * 手抄的版本会继续拿 212 去量，报出一堆假溢出。
 */
function windowsFromConf() {
  const conf = JSON.parse(readFileSync(join(ROOT, "src-tauri/tauri.conf.json"), "utf8"));
  const want = [
    { label: "kmp-panel", file: "panel.html" },
    { label: "kmp-ballmenu", file: "ballmenu.html" },
    { label: "kmp-ball", file: "ball.html" },
  ];
  return want.map((w) => {
    const c = conf.app.windows.find((x) => x.label === w.label);
    if (!c) throw new Error(`tauri.conf.json 里没有窗口 ${w.label}`);
    return { name: w.label, file: w.file, w: c.width, h: c.height };
  });
}
const WINDOWS = windowsFromConf();

// ── 字典解析（与 tools/i18n_quality.mjs 同一套正则，别再写第三份）──────
function loadDict(code) {
  const p = join(ROOT, "src/app/i18n", `${code}.ts`);
  const src = readFileSync(p, "utf8");
  const out = {};
  const re = /^\s*'([A-Za-z0-9_.-]+)':/gm;
  const marks = [];
  let m;
  while ((m = re.exec(src))) marks.push({ k: m[1], end: re.lastIndex });
  for (let i = 0; i < marks.length; i++) {
    const seg = src.slice(marks[i].end, i + 1 < marks.length ? src.indexOf(`'${marks[i + 1].k}':`) : src.length);
    const vm = /^\s*'((?:[^'\\]|\\.)*)'/.exec(seg);
    if (vm) out[marks[i].k] = vm[1].replace(/\\n/g, "\n").replace(/\\'/g, "'").replace(/\\\\/g, "\\");
  }
  return out;
}

// ── 最小静态服务 ───────────────────────────────────────────────────────
const MIME = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
};

function startServer() {
  const server = createServer((req, res) => {
    let p = decodeURIComponent((req.url || "/").split("?")[0]);
    if (p === "/") p = "/index.html";
    // vite 的 public/ 在运行时挂在根上，这里手工映射两个 boot 脚本。
    if (p === "/locale-boot.js" || p === "/theme-boot.js") {
      const f = join(ROOT, "public", p.slice(1));
      if (existsSync(f)) {
        res.writeHead(200, { "content-type": MIME[".js"] });
        res.end(readFileSync(f));
        return;
      }
    }
    // 模块脚本（/src/**.ts）这里不编译，直接 404 —— 布局测量不需要它们的运行时。
    if (p.startsWith("/src/") && p.endsWith(".ts")) {
      res.writeHead(404, { "content-type": "text/plain" });
      res.end("not compiled in layout lab");
      return;
    }
    const f = join(ROOT, p);
    if (!f.startsWith(ROOT) || !existsSync(f)) {
      res.writeHead(404, { "content-type": "text/plain" });
      res.end("404");
      return;
    }
    res.writeHead(200, { "content-type": MIME[extname(f).toLowerCase()] || "application/octet-stream" });
    res.end(readFileSync(f));
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => resolve({ server, port: server.address().port }));
  });
}

// ── 测试页 ─────────────────────────────────────────────────────────────
function harnessHtml(windows, dicts) {
  return `<!doctype html>
<html><head><meta charset="utf-8"><title>layout measure</title>
<style>html,body{margin:0;padding:0;background:#fff}iframe{border:0;display:block}</style>
</head><body>
<pre id="out">pending</pre>
<div id="stage"></div>
<script>
const WINDOWS = ${JSON.stringify(windows)};
const DICTS = ${JSON.stringify(dicts)};
const LOCALES = ${JSON.stringify(LOCALES)};

function applyDict(doc, dict) {
  const set = (attr, prop) => {
    for (const el of doc.querySelectorAll("[" + attr + "]")) {
      const k = el.getAttribute(attr);
      const v = dict[k];
      if (v !== undefined) el[prop] = v;
    }
  };
  set("data-i18n", "textContent");
  set("data-i18n-title", "title");
  set("data-i18n-aria", "aria-label");
  set("data-i18n-placeholder", "placeholder");
}

/** 溢出：跳过有意横滑/可滚动的容器。 */
function measure(doc) {
  const hits = [];
  for (const el of doc.querySelectorAll("body *")) {
    const cs = doc.defaultView.getComputedStyle(el);
    if (cs.overflowX === "auto" || cs.overflowX === "scroll") continue;
    if (cs.overflowY === "auto" || cs.overflowY === "scroll") continue;
    if (cs.display === "none" || cs.visibility === "hidden") continue;
    const dx = el.scrollWidth - el.clientWidth;
    const dy = el.scrollHeight - el.clientHeight;
    if (el.clientWidth > 0 && dx > 1) hits.push({ el: describe(el), dir: "x", over: dx, box: el.clientWidth + "x" + el.clientHeight });
    else if (el.clientHeight > 0 && dy > 1) hits.push({ el: describe(el), dir: "y", over: dy, box: el.clientWidth + "x" + el.clientHeight });
  }
  return hits;
}
function describe(el) {
  let s = el.tagName.toLowerCase();
  if (el.id) s += "#" + el.id;
  if (el.className && typeof el.className === "string") s += "." + el.className.trim().split(/\\s+/).join(".");
  const key = el.getAttribute("data-i18n");
  if (key) s += "[" + key + "]";
  const txt = (el.textContent || "").trim().replace(/\\s+/g, " ");
  if (txt) s += " \\"" + (txt.length > 40 ? txt.slice(0, 40) + "…" : txt) + "\\"";
  return s;
}

function loadFrame(win, locale, dict) {
  return new Promise((resolve) => {
    const f = document.createElement("iframe");
    f.width = win.w; f.height = win.h;
    f.style.width = win.w + "px"; f.style.height = win.h + "px";
    f.src = "/" + win.file + "?lab=1";
    f.onload = () => {
      const doc = f.contentDocument;
      try {
        doc.documentElement.setAttribute("lang", locale);
        doc.documentElement.setAttribute("data-locale", locale);
        applyDict(doc, dict);
      } catch (e) { /* 忽略 */ }
      // 一次强制回流后再量，否则拿到的是填字之前的布局。
      void doc.body.offsetHeight;
      resolve({ win: win.name, locale, hits: measure(doc) });
      f.remove();
    };
    document.getElementById("stage").appendChild(f);
  });
}

(async () => {
  const out = [];
  for (const locale of LOCALES) {
    const dict = DICTS[locale] || {};
    for (const win of WINDOWS) out.push(await loadFrame(win, locale, dict));
  }
  document.getElementById("out").textContent = "RESULT:" + JSON.stringify(out);
})();
</script>
</body></html>`;
}

// ── Chrome ────────────────────────────────────────────────────────────
const CHROME_CANDIDATES = [
  "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
  "C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe",
  "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
  "C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe",
];

function findChrome() {
  for (const p of CHROME_CANDIDATES) if (existsSync(p)) return p;
  return null;
}

function runHeadless(chrome, url) {
  return new Promise((resolve, reject) => {
    execFile(
      chrome,
      ["--headless=new", "--disable-gpu", "--no-sandbox", "--hide-scrollbars",
       "--force-device-scale-factor=1", "--virtual-time-budget=8000",
       "--dump-dom", url],
      { maxBuffer: 64 * 1024 * 1024 },
      (err, stdout) => (err ? reject(err) : resolve(stdout)),
    );
  });
}

// ── main ──────────────────────────────────────────────────────────────
const argv = process.argv.slice(2);
const onlyLocale = argv.includes("--locale") ? argv[argv.indexOf("--locale") + 1] : null;
const asJson = argv.includes("--json");

const chrome = findChrome();
if (!chrome) {
  console.error("[layout] 找不到 Chrome / Edge，无法实测。");
  process.exit(2);
}

const dicts = {};
for (const c of LOCALES) dicts[c] = loadDict(c);

const { server, port } = await startServer();
const html = harnessHtml(WINDOWS, dicts);
// 把测试页写进内存路由不方便，直接落到临时文件由静态服务带出去。
const harnessPath = join(ROOT, "__layout_lab.html");
const { writeFileSync, unlinkSync } = await import("node:fs");
writeFileSync(harnessPath, html, "utf8");

let results;
try {
  const dom = await runHeadless(chrome, `http://127.0.0.1:${port}/__layout_lab.html`);
  const m = /RESULT:(\[[\s\S]*?\])<\/pre>/.exec(dom);
  if (!m) {
    console.error("[layout] 没取到结果。DOM 片段：\n" + dom.slice(0, 1200));
    process.exit(3);
  }
  results = JSON.parse(m[1]);
} finally {
  try { unlinkSync(harnessPath); } catch { /* 无所谓 */ }
  server.close();
}

if (onlyLocale) results = results.filter((r) => r.locale === onlyLocale);

if (asJson) {
  console.log(JSON.stringify(results, null, 2));
} else {
  let bad = 0;
  for (const r of results) {
    if (r.hits.length === 0) continue;
    bad += r.hits.length;
    console.log(`\n✗ ${r.win} @ ${r.locale}  (${r.hits.length} 处溢出)`);
    for (const h of r.hits.slice(0, 6)) {
      console.log(`    ${h.dir}+${h.over}px  box=${h.box}  ${h.el}`);
    }
  }
  console.log(`\n[i18n:layout] ${results.length} 组（窗口×语种），溢出 ${bad} 处`);
  process.exit(bad === 0 ? 0 : 1);
}
