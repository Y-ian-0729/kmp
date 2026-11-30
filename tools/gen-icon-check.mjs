#!/usr/bin/env node
/**
 * 图标资产一致性门禁（批 A2 · G2）
 *
 * 为什么需要它：2026-09-27 的报障根因就是「手改漏文件」——
 *   `icon.svg` 是 09-15 加的，而全套 PNG/ICO 是 09-13 铺的，**两者早就不同源**，
 *   于是"改了图标源文件但应用图标没变"这种问题**没有任何信号**。
 *
 * 本脚本做两件事：
 *   ① 采样各尺寸资产的**背景主色**，与 `icon.svg` 里声明的渐变端色比距离 —— 超阈值即失败；
 *   ② 交叉校验 `icon.ico` 的 32px 帧与 `32x32.png` 主色一致 —— 防"只改了 png 忘了 ico"。
 *
 * ── 采样方法（踩过坑，别改回去）─────────────────────────────
 * 第一版用「中心 40% 区域平均色」，**结果全 FAIL**。原因是这个图标中心就是
 * 一簇**白色节点**（中心圆 r=92/1024），测到的是"青 + 白"的混合色 `#70d3cc`，
 * 与纯渐变 `#0fa6a4→#2dd4bf` 的距离必然超标 —— 典型的**测的东西不是要看的东西**。
 * 现在改为：只保留**高饱和**像素（背景是饱和青，白色节点饱和度≈0 被剔除）再取均值。
 * 这个方法跨尺寸稳定（16px 也不会因为采样窗太小而抖）。
 *
 * 用法：
 *   node tools/gen-icon-check.mjs            # 校验
 *   node tools/gen-icon-check.mjs --dump     # 额外打印采样明细
 *
 * 退出码：0 = 通过；1 = 有资产与源不一致（逐条列出）。
 */
import { readFileSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import sharp from "sharp";

const HERE = dirname(fileURLToPath(import.meta.url));
const APP = resolve(HERE, "..");
const ICONS = resolve(APP, "src-tauri/icons");

/** 允许的最大偏离（加权 RGB 距离 / 3，量级与 ΔE 相近）。纯渐变正常应 < 10。 */
const DELTA_MAX = 16;
/** 饱和像素阈值：低于此值视为白色节点/描边，剔除。 */
const SAT_MIN = 0.30;

/** 取「高饱和像素」的平均色 = 背景主色。 */
async function backgroundAverage(input) {
  const { data, info } = await sharp(input)
    .removeAlpha()
    .raw()
    .toBuffer({ resolveWithObject: true });
  const ch = info.channels;
  const n = info.width * info.height;
  let r = 0, g = 0, b = 0, kept = 0;
  for (let i = 0; i < n; i++) {
    const R = data[i * ch], G = data[i * ch + 1], B = data[i * ch + 2];
    const mx = Math.max(R, G, B), mn = Math.min(R, G, B);
    const sat = mx === 0 ? 0 : (mx - mn) / mx;
    if (sat < SAT_MIN) continue; // 白色/近白 → 是节点，不是背景
    r += R; g += G; b += B; kept++;
  }
  if (kept === 0) throw new Error("没有采到任何饱和像素（图标可能整张都是白色？）");
  return {
    r: Math.round(r / kept),
    g: Math.round(g / kept),
    b: Math.round(b / kept),
    w: info.width,
    h: info.height,
    kept,
    total: n,
  };
}

const hex = ({ r, g, b }) =>
  "#" + [r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("");

/** 从 icon.svg 里读出渐变端色 —— 断言"资产与源一致"必须**从源取色**，不能写死。 */
function gradientStopsFromSvg() {
  const svg = readFileSync(resolve(ICONS, "icon.svg"), "utf8");
  const stops = [...svg.matchAll(/<stop[^>]*stop-color="(#[0-9a-fA-F]{6})"/g)].map((m) =>
    m[1].toLowerCase()
  );
  if (stops.length < 2) throw new Error("icon.svg 里读不到两个渐变端色");
  return stops;
}

const rgbOf = (h) => ({
  r: parseInt(h.slice(1, 3), 16),
  g: parseInt(h.slice(3, 5), 16),
  b: parseInt(h.slice(5, 7), 16),
});

/** 加权 RGB 距离（人眼对绿最敏感、蓝最不敏感），除以 3 使其量级接近 ΔE。 */
function colorDistance(a, b) {
  const dr = a.r - b.r, dg = a.g - b.g, db = a.b - b.b;
  return Math.sqrt(2 * dr * dr + 4 * dg * dg + 3 * db * db) / 3;
}

/** 采样色到「渐变线段」的最近距离：背景是两端色之间的插值，应落在线段附近。 */
function distanceToSegment(p, a, b) {
  const vx = b.r - a.r, vy = b.g - a.g, vz = b.b - a.b;
  const wx = p.r - a.r, wy = p.g - a.g, wz = p.b - a.b;
  const len2 = vx * vx + vy * vy + vz * vz;
  const t = len2 === 0 ? 0 : Math.max(0, Math.min(1, (wx * vx + wy * vy + wz * vz) / len2));
  const dr = wx - t * vx, dg = wy - t * vy, db = wz - t * vz;
  return Math.sqrt(2 * dr * dr + 4 * dg * dg + 3 * db * db) / 3;
}

/** 读 ICO 里宽度最接近 32 的那一帧。 */
function icoFrameNear32(file) {
  const buf = readFileSync(file);
  const count = buf.readUInt16LE(4);
  if (count < 1) throw new Error("icon.ico 里没有图像条目");
  let best = null;
  for (let i = 0; i < count; i++) {
    const o = 6 + i * 16;
    const w = buf[o] || 256;
    const size = buf.readUInt32LE(o + 8);
    const offset = buf.readUInt32LE(o + 12);
    const score = Math.abs(w - 32);
    if (!best || score < best.score) best = { w, size, offset, score };
  }
  const slice = buf.subarray(best.offset, best.offset + best.size);
  if (slice[0] !== 0x89 || slice[1] !== 0x50) {
    throw new Error(`icon.ico 的 ${best.w}px 帧不是 PNG 格式，无法采样`);
  }
  return { buffer: slice, w: best.w };
}

const dump = process.argv.includes("--dump");
const stops = gradientStopsFromSvg();
const [c0, c1] = stops.map(rgbOf);
console.log(`[icon-check] icon.svg 渐变端色: ${stops[0]} → ${stops[1]}`);

const failures = [];

// ── 0) icon.svg 必须用的就是品牌令牌色 ────────────────────────────────────
//
// 为什么必须有这一条：下面的①只是「资产 vs svg 同源」，它**管不住 svg 本身是什么颜色**
// —— 把 svg 改回深绿再重生成，① 照样全绿。而用户的要求是「与主窗口的绿色保持一致」，
// 所以必须拿 **tokens.css 的令牌值**当基准。这才是那条需求的可证伪形式。
// （破坏验证：把 icon.svg 的 stop 改成 #16a34a → 这里立刻 FAIL。）
try {
  const tokens = readFileSync(resolve(APP, "src/tokens.css"), "utf8");
  const tokenOf = (name) => {
    const m = tokens.match(new RegExp(`${name}\\s*:\\s*(#[0-9a-fA-F]{6})`));
    if (!m) throw new Error(`tokens.css 里读不到 ${name}`);
    return m[1].toLowerCase();
  };
  const brandA = tokenOf("--color-accent");
  const brandB = tokenOf("--color-accent-light");
  const okA = stops.includes(brandA);
  const okB = stops.includes(brandB);
  console.log(
    `[icon-check] 品牌令牌 color-accent=${brandA} / color-accent-light=${brandB} → 图标含这两个色: ${okA && okB ? "OK" : "FAIL"}`
  );
  if (!okA || !okB) {
    failures.push(
      `icon.svg 的渐变端色与 tokens.css 品牌令牌不一致：图标=[${stops.join(", ")}]，令牌=[${brandA}, ${brandB}]`
    );
  }
} catch (e) {
  failures.push(`品牌令牌校验失败: ${e.message}`);
}

for (const name of ["32x32.png", "64x64.png", "128x128.png", "128x128@2x.png", "icon.png"]) {
  const file = resolve(ICONS, name);
  let avg;
  try {
    avg = await backgroundAverage(file);
  } catch (e) {
    failures.push(`${name}: 采样失败 ${e.message}`);
    continue;
  }
  const d = distanceToSegment(avg, c0, c1);
  const ok = d <= DELTA_MAX;
  console.log(
    `[icon-check] ${name.padEnd(16)} ${avg.w}x${avg.h} 背景色=${hex(avg)} 距品牌渐变=${d.toFixed(1)} 饱和像素=${avg.kept}/${avg.total} ${ok ? "OK" : "FAIL"}`
  );
  if (!ok) failures.push(`${name}: 背景色 ${hex(avg)} 偏离品牌渐变 ${d.toFixed(1)} > ${DELTA_MAX}`);
}

try {
  const frame = icoFrameNear32(resolve(ICONS, "icon.ico"));
  const icoAvg = await backgroundAverage(frame.buffer);
  const pngAvg = await backgroundAverage(resolve(ICONS, "32x32.png"));
  const d = colorDistance(icoAvg, pngAvg);
  const ok = d <= DELTA_MAX;
  console.log(
    `[icon-check] icon.ico ${frame.w}px 帧 背景色=${hex(icoAvg)} vs 32x32.png=${hex(pngAvg)} 距离=${d.toFixed(1)} ${ok ? "OK" : "FAIL"}`
  );
  if (!ok) {
    failures.push(
      `icon.ico 与 32x32.png 主色不一致（距离=${d.toFixed(1)}）—— 可能只重生成了一部分资产`
    );
  }
} catch (e) {
  failures.push(`icon.ico 校验失败: ${e.message}`);
}

if (dump) console.log("[icon-check] （--dump 模式，仅打印）");

if (failures.length) {
  console.error("\n[icon-check] 不通过：");
  for (const f of failures) console.error("  - " + f);
  console.error(
    "\n修法：改完 src-tauri/icons/icon.svg 后跑 `pnpm icons`（= npx tauri icon src-tauri/icons/icon.svg）重新生成全套。"
  );
  process.exit(1);
}
console.log("\n[icon-check] 全部通过：资产与 icon.svg 同源，且 ico 与 png 一致。");
