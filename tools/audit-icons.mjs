#!/usr/bin/env node
/**
 * 「图标—动作」台账扫描器（批 B3）
 *
 * ── 它解决什么 ────────────────────────────────────────────────────────
 * 用户报障「大量应用内的图标功能还未真正实现」。查下来发现：界面上有一批
 * **画出来但没接线**的按钮（`.action-btn` / 各种图标按钮），点了没反应，
 * 有的还会冒泡成"打开详情"。
 *
 * 为什么这类问题能长期存在：**它们没有任何信号**。
 *   · 编译过（按钮就是个 DOM 元素）；
 *   · 单测过（没人测"点了会怎样"）；
 *   · 测量台全绿（有内容、尺寸正常、颜色合规、不重叠）。
 * ⇒ 只有"人肉逐个点一遍"才发现得了 —— 而人是会漏的。
 *
 * 本脚本把"有没有接线"变成**可扫描的事实**：对每个按钮创建点，
 * 往后找它有没有 `addEventListener('click'`；没有就报 MISSING。
 *
 * ── 用法 ──────────────────────────────────────────────────────────────
 *   node tools/audit-icons.mjs            # 打印台账（人读）
 *   node tools/audit-icons.mjs --write    # 写进 docs/图标动作台账.md
 *   node tools/audit-icons.mjs --check    # 门禁：有未接线且不在豁免表里 → 退出码 1
 *
 * ── 已知局限（诚实写出来）─────────────────────────────────────────────
 * 它是**文本扫描**，不是 AST 分析：
 *   · 通过 `innerHTML` 批量生成按钮、再统一委托（事件委托）的写法会被误报；
 *   · 因此有 `ALLOWLIST` 豁免表 —— 豁免必须**写清理由**，不是静默放过。
 * 判据宁松勿严：误报会训练出"无视告警"的习惯（本项目已有教训）。
 */
import { readFileSync, readdirSync, statSync, writeFileSync, existsSync, mkdirSync } from "node:fs";
import { resolve, dirname, relative } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const APP = resolve(HERE, "..");
const SRC = resolve(APP, "src");

/**
 * 豁免表：文件相对路径 → 理由。
 * **每条都必须写理由** —— 没有理由的豁免等于把门禁关掉。
 */
const ALLOWLIST = {
  "app/pages/Settings.ts":
    "设置页的保存/应用按钮是**按字段循环生成**的（`save.addEventListener` 在循环体内），" +
    "静态扫描看到的是同一个创建点，但每个实例都绑了 handler。属扫描局限，非缺陷。",
  "app/components/TopBar.ts":
    "`createIconBtn()` 是**按钮工厂**（返回元素，由调用方绑 handler）。" +
    "扫描器看的是工厂内部的创建点，所以必然报未接线。" +
    "⚠ 这个豁免**有代价**：它同时放过了「工厂调用方没绑 handler」的情况 —— " +
    "2026-09-27 就是靠这条扫描发现了 `createIconBtn('bell'/'more')` 两个真死控件（已删）。" +
    "所以新增 `createIconBtn(...)` 调用时**必须人工确认调用方绑了 handler**。",
  "lab/mock-core.ts": "实验室夹具，不是产品界面。",
  "lab/measure.ts": "实验室度量脚本，不是产品界面。",
  "lab/advance.js": "实验室注入脚本，不是产品界面。",
  "selftest/phase5.ts": "自检脚本里对按钮做的是**读取/断言**，不是产品交互。",
};

const IGNORE_DIRS = new Set(["node_modules", "dist", ".git", "lab", "selftest"]);

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    if (IGNORE_DIRS.has(name)) continue;
    const p = resolve(dir, name);
    const st = statSync(p);
    if (st.isDirectory()) walk(p, out);
    else if (name.endsWith(".ts") && !name.endsWith(".d.ts")) out.push(p);
  }
  return out;
}

/** 一个"按钮创建点"：行号 + 该处上下文（用于生成可读的描述）。 */
function findButtonSites(text) {
  const lines = text.split("\n");
  const sites = [];
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    if (/createElement\(["']button["']\)/.test(l)) {
      sites.push({ line: i + 1, kind: "createElement('button')", text: l.trim() });
    }
  }
  return sites;
}

/**
 * 从创建点往后找 handler。
 * 窗口取 60 行：项目里的按钮大多是"创建 → 设类名 → 设文本 → 绑事件"，
 * 60 行足够覆盖；再大就会把**下一个按钮**的 handler 误算成本按钮的。
 */
const HANDLER_WINDOW = 60;

function hasHandler(lines, fromLine) {
  const end = Math.min(lines.length, fromLine + HANDLER_WINDOW);
  for (let i = fromLine; i < end; i++) {
    const l = lines[i];
    if (/addEventListener\(\s*["']click["']/.test(l)) return true;
    // 换行写法：addEventListener(\n  "click",
    if (/addEventListener\($/.test(l.trim()) && /["']click["']/.test(lines[i + 1] ?? "")) return true;
    // 事件委托：容器上绑 click，由子元素冒泡（`closest` / `dataset.` 判定）
    if (/addEventListener\(\s*["']click["']/.test(l) && /closest\(/.test(l)) return true;
  }
  return false;
}

const wantWrite = process.argv.includes("--write");
const wantCheck = process.argv.includes("--check");

const files = walk(SRC);
const rows = [];
let missing = 0;

for (const file of files) {
  const rel = relative(SRC, file).replace(/\\/g, "/");
  const text = readFileSync(file, "utf8");
  const lines = text.split("\n");
  for (const site of findButtonSites(text)) {
    const ok = hasHandler(lines, site.line);
    const waived = Object.prototype.hasOwnProperty.call(ALLOWLIST, rel);
    if (!ok && !waived) missing += 1;
    rows.push({
      file: rel,
      line: site.line,
      ok,
      waived,
      reason: waived ? ALLOWLIST[rel] : "",
      snippet: site.text.slice(0, 80),
    });
  }
}

const md = [];
md.push("# KMP 图标—动作台账");
md.push("");
md.push("> 由 `node tools/audit-icons.mjs --write` 生成，**不要手改**。");
md.push(">");
md.push("> 判据：每个 `createElement('button')` 创建点，往后 60 行内必须能找到");
md.push("> `addEventListener('click'`（或事件委托）。找不到 = 画了但没接线。");
md.push(">");
md.push("> **为什么要有这个台账**：这类缺陷没有任何既有信号 —— 编译过、单测过、");
md.push("> 测量台全绿（有内容、尺寸正常、颜色合规、不重叠），只有人肉逐个点才发现得了。");
md.push("");
md.push(`扫描范围：\`src/**/*.ts\`（跳过 lab / selftest），共 ${files.length} 个文件、${rows.length} 个按钮创建点。`);
md.push("");
md.push(`**未接线且未豁免：${missing} 处**`);
md.push("");
md.push("| 文件 | 行 | 状态 | 说明 |");
md.push("|---|---|---|---|");
for (const r of rows) {
  const state = r.ok ? "✅ 有 handler" : r.waived ? "➖ 已豁免" : "❌ **未接线**";
  md.push(`| \`${r.file}\` | ${r.line} | ${state} | ${r.reason || r.snippet} |`);
}
md.push("");
md.push("## 豁免表（每条必须写理由）");
md.push("");
for (const [f, why] of Object.entries(ALLOWLIST)) {
  md.push(`- \`${f}\` —— ${why}`);
}
md.push("");
const doc = md.join("\n");

if (wantWrite) {
  const docsDir = resolve(APP, "docs");
  if (!existsSync(docsDir)) mkdirSync(docsDir, { recursive: true });
  const out = resolve(docsDir, "图标动作台账.md");
  writeFileSync(out, doc, "utf8");
  console.log(`[audit-icons] 已写入 ${out}`);
}

if (wantCheck) {
  console.log(`[audit-icons] 扫描 ${files.length} 个文件 / ${rows.length} 个按钮创建点`);
  if (missing > 0) {
    console.error(`[audit-icons] ❌ 有 ${missing} 处按钮未接线且未豁免：`);
    for (const r of rows.filter((x) => !x.ok && !x.waived)) {
      console.error(`  - ${r.file}:${r.line}  ${r.snippet}`);
    }
    console.error(
      "\n修法二选一：① 补 addEventListener('click')；② 删掉这个按钮（做不到就删，别留假控件）。" +
        "\n若确属扫描局限（如事件委托），把它加进 tools/audit-icons.mjs 的 ALLOWLIST 并写清理由。"
    );
    process.exit(1);
  }
  console.log("[audit-icons] ✅ 全部按钮都有接线或已豁免");
} else if (!wantWrite) {
  console.log(doc);
}
