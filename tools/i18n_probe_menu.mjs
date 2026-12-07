#!/usr/bin/env node
/**
 * 固定宽度菜单项的文字预算实测（P5 §8.3 的配套工具）。
 *
 * 为什么单独做一个：`kmp-ballmenu` 只有 212px，`.mi` 里还要塞 15px 图标 +
 * 8px 间距 + 右对齐的 `Alt+Space` 提示。能用多少 px 给文字，靠估算是算不准的
 * —— 字体回退、字距、CJK 全角都会改结果。这里直接用 Chrome 量。
 *
 * 用法：
 *   node tools/i18n_probe_menu.mjs            # 量当前 8 份字典
 *   node tools/i18n_probe_menu.mjs --cand     # 量候选短文案
 */

import { readFileSync, writeFileSync, unlinkSync, existsSync } from "node:fs";
import { createServer } from "node:http";
import { execFile } from "node:child_process";
import { join, dirname, extname } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = dirname(fileURLToPath(import.meta.url)).replace(/[\\/]tools$/, "");
const LOCALES = ["zh-CN", "en", "ja", "ko", "th", "de", "es", "fr"];

/** 候选：`ballmenu.togglePanel` 的短写法（含现有的，好对比）。 */
const CANDIDATES = {
  "zh-CN": ["打开/收起会话", "会话面板", "会话"],
  en: ["Open/close chat", "Chat panel", "Chat"],
  ko: ["대화 열기/닫기", "대화 패널", "대화 창", "대화"],
  th: ["เปิด/ปิดแชท", "แผงแชท", "หน้าต่างแชท", "แชท"],
  de: ["Chat öffnen/schließen", "Chatfenster", "Chat-Fenster", "Chat"],
  es: ["Abrir/cerrar el chat", "Panel de chat", "Panel del chat", "Chat"],
  fr: ["Volet de chat", "Fenêtre de chat", "Panneau", "Discussion", "Chat"],
  ja: ["チャットを開く/閉じる", "チャット画面", "チャット窓", "チャット"],
  def: [],
};

function loadDict(code) {
  const src = readFileSync(join(ROOT, "src/app/i18n", `${code}.ts`), "utf8");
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

const MIME = { ".html": "text/html; charset=utf-8", ".css": "text/css; charset=utf-8", ".js": "text/javascript; charset=utf-8" };

function startServer() {
  const server = createServer((req, res) => {
    const p = decodeURIComponent((req.url || "/").split("?")[0]);
    if (p === "/locale-boot.js" || p === "/theme-boot.js") {
      const f = join(ROOT, "public", p.slice(1));
      if (existsSync(f)) { res.writeHead(200, { "content-type": MIME[".js"] }); res.end(readFileSync(f)); return; }
    }
    if (p.startsWith("/src/") && p.endsWith(".ts")) { res.writeHead(404); res.end("x"); return; }
    const f = join(ROOT, p);
    if (!f.startsWith(ROOT) || !existsSync(f)) { res.writeHead(404); res.end("404"); return; }
    res.writeHead(200, { "content-type": MIME[extname(f).toLowerCase()] || "application/octet-stream" });
    res.end(readFileSync(f));
  });
  return new Promise((r) => server.listen(0, "127.0.0.1", () => r({ server, port: server.address().port })));
}

const CHROME = [
  "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
  "C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe",
  "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
].find((p) => existsSync(p));

const html = `<!doctype html><html><head><meta charset="utf-8">
<link rel="stylesheet" href="/src/tokens.css">
<style>html,body{margin:0;background:#fff}#menu{position:fixed;inset:8px;box-sizing:border-box;display:flex;flex-direction:column;padding:4px;background:#fff;border:1px solid #ccc}
.mi{display:flex;align-items:center;gap:8px;width:100%;height:34px;white-space:nowrap;padding:0 8px;box-sizing:border-box;border:none;background:transparent;font-family:var(--font-sans);font-size:14px;text-align:left}
.mi svg{width:15px;height:15px;flex:none}.mi>span{white-space:nowrap}.mi .hint{margin-left:auto;font-size:11px;flex:none}</style>
</head><body>
<pre id="out">pending</pre>
<div id="stage" style="position:fixed;left:0;top:0;width:212px;height:172px;overflow:hidden"></div>
<script>
const CAND = ${JSON.stringify(CANDIDATES)};
const LOCALES = ${JSON.stringify(LOCALES)};
const FX = {
  "zh-CN": '"Microsoft YaHei", system-ui, sans-serif',
  en: 'system-ui, -apple-system, "Segoe UI", sans-serif',
  ja: '"Yu Gothic UI", "Meiryo", "Microsoft YaHei", system-ui, sans-serif',
  ko: '"Malgun Gothic", "Microsoft YaHei", system-ui, sans-serif',
  th: '"Leelawadee UI", "Tahoma", system-ui, sans-serif',
  de: 'system-ui, -apple-system, "Segoe UI", sans-serif',
  es: 'system-ui, -apple-system, "Segoe UI", sans-serif',
  fr: 'system-ui, -apple-system, "Segoe UI", sans-serif',
};
const stage = document.getElementById("stage");
const rows = [];
for (const loc of LOCALES) {
  // ⚠ 容器必须是 position:relative，菜单用 absolute —— 用 fixed 的话
  //   inset:8px 是相对**视口**算的，212px 的盒子根本不参与，
  //   量出来的「可用宽」会是视口宽（第一版就踩了这个：报 645px）。
  // ⚠ 这段在模板串里，注释中不能用反引号。
  const box = document.createElement("div");
  box.style.cssText = "position:fixed;left:0;top:0;width:212px;height:172px;overflow:hidden";
  const menu = document.createElement("div");
  menu.style.cssText = "position:absolute;inset:8px;box-sizing:border-box;display:flex;flex-direction:column;padding:4px;background:#fff;border:1px solid #ccc;font-family:" + FX[loc];
  document.body.appendChild(box); box.appendChild(menu);
  for (const text of CAND[loc]) {
    const b = document.createElement("button");
    b.className = "mi";
    b.innerHTML = '<svg viewBox="0 0 24 24"></svg><span></span><span class="hint">Alt+Space</span>';
    b.querySelector("span").textContent = text;
    menu.appendChild(b);
    const span = b.querySelector("span");
    const cs = getComputedStyle(b);
    rows.push({
      locale: loc,
      text,
      item: b.clientWidth,
      over: b.scrollWidth - b.clientWidth,
      textW: Math.round(span.getBoundingClientRect().width * 10) / 10,
      fontPx: cs.fontSize,
    });
    b.remove();
  }
  box.remove();
}
document.getElementById("out").textContent = "R:" + JSON.stringify(rows);
</script></body></html>`;

const { server, port } = await startServer();
const hp = join(ROOT, "__probe.html");
writeFileSync(hp, html, "utf8");
let rows;
try {
  const dom = await new Promise((res, rej) => {
    execFile(CHROME, ["--headless=new", "--disable-gpu", "--no-sandbox", "--hide-scrollbars",
      "--force-device-scale-factor=1", "--virtual-time-budget=5000", "--dump-dom",
      `http://127.0.0.1:${port}/__probe.html`], { maxBuffer: 32 * 1024 * 1024 },
      (e, o) => (e ? rej(e) : res(o)));
  });
  const m = /R:(\[[\s\S]*?\])<\/pre>/.exec(dom);
  if (!m) { console.error(dom.slice(0, 800)); process.exit(3); }
  rows = JSON.parse(m[1]);
} finally {
  try { unlinkSync(hp); } catch { /* */ }
  server.close();
}

const byLoc = {};
for (const r of rows) (byLoc[r.locale] ||= []).push(r);

for (const loc of LOCALES) {
  console.log(`\n${loc}  (可用文字宽 ≈ ${Math.round(byLoc[loc][0].item - 15 - 8 - 8 * 2 - 52)}px)`);
  for (const r of byLoc[loc]) {
    const mark = r.over > 0 ? `✗ 溢出 ${r.over}px` : "✓";
    console.log(`  ${mark.padEnd(12)} 文字 ${String(r.textW).padStart(6)}px  「${r.text}」`);
  }
}
