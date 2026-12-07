// KMP 平板 · 跨应用圈选 → 出卡：界面侧接单口（2026-10-20 · 第 4 步 4c）
//
// ── 这条链是干什么的 ──────────────────────────────────────────────────
// 用户在**别的 App 里**点一下悬浮球（2026-10-21 交换后：单点圈选 / 长按开面板）
// → 系统截一张屏 → 悬浮层上手绘圈 → 点「出卡」。
// 那三样东西（截图、笔画、屏幕尺寸）都攥在**安卓侧**（Kotlin），
// 而真正会判读、会写卡的是**后端**（Rust）。中间缺一段转交 —— 本文件就是那段。
//
// ── 为什么走「安卓 → 界面 → 后端」而不是让安卓直接喊后端 ──────────────
// 安卓喊后端的底层桥（JNI）在本仓库已被删掉（`lib.rs:61-64` 注释记录了那次决定），
// 而 `WebBridge.kt` 里「Kotlin 抓 WebView 引用 + evaluateJavascript」这条路
// **早就在跑**（悬浮球短按打开面板 `__kmpOpenPanel` 就是它，平板实测可用）。
// 所以这里不新打底层桥，只顺着已经验证过的通道走：
//   Kotlin --WebBridge.eval--> 本文件 --invoke--> Rust
//
// ── 为什么本文件不 import `main.ts` ───────────────────────────────────
// 提示条（`showAppNotice`）住在 `main.ts`，而 `main.ts` 要挂本文件提供的接单函数。
// 若这里反过来 import `main.ts` 就成环了（ESM 能跑，但打包顺序一变就可能拿到 undefined）。
// ⇒ 提示出口由 `main.ts` **注入**进来（`notify` 参数），本文件只管逻辑。
//
// ── 为什么不用第三方 toast ────────────────────────────────────────────
// `main.ts` 已有 3 秒自散的提示条（`showAppNotice`），够用；为一条提示引一个库
// 会让平板包多一个变数，而本项目对"多一个变数"的代价有明确记录。

import { captureRegionExplain } from './study/ipc';
import { log } from './log';
import { errText, t } from "./locale";

/** 安卓侧递上来的那一坨（键名由 Kotlin 侧 `CaptureService` 决定，两边必须一致）。 */
interface CapturePayload {
  /** 截图在磁盘上的绝对路径（安卓 `getExternalFilesDir(null)/captures/…png`）。 */
  path?: string;
  /**
   * 截图**被切掉的顶部像素**（状态栏高度，物理像素；0 = 这次没裁）。
   *
   * ── 为什么必须一路传下去（2026-11-20 · 包3「永久落位」）────────────────
   * 截图是「内容区」，而 WebView 因 `enableEdgeToEdge()` 铺满整屏 ⇒ 两者的 y 原点
   * 差了正好一个状态栏。书页痕迹是按 CSS 坐标画的，少了这个补偿就会**整体上移**
   * （平板实测差 98 物理像素 ≈ 43 CSS 像素），表现为"圈的是这行、痕迹画在上一行"。
   * 后端 `capture_region_explain` 会把它加回每个点的 y，界面侧不用管。
   *
   * 缺省（老版本 Kotlin 不带这个键）按 0 处理 —— 与"没裁"同义，不会凭空平移。
   */
  contentTop?: number;
  /** 每一笔的像素坐标：`[[[x,y],[x,y],…], …]`。 */
  strokes?: [number, number][][];
}

/** 提示出口（由 `main.ts` 注入；不注入就只打日志，不假装提示过）。 */
export type CaptureNotice = (text: string) => void;

/**
 * 解析安卓递上来的载荷。**失败必须给出人话**，不许静默当成"没圈到"。
 */
function parsePayload(raw: string): CapturePayload {
  let obj: unknown;
  try {
    obj = JSON.parse(raw);
  } catch (e) {
    throw new Error(t('capbridge.parsePayload.01', { e: errText(e) }));
  }
  if (!obj || typeof obj !== 'object') {
    throw new Error(t('capbridge.parsePayload.02'));
  }
  const p = obj as CapturePayload;
  if (typeof p.path !== 'string' || p.path.trim() === '') {
    throw new Error(t('capbridge.parsePayload.03'));
  }
  if (!Array.isArray(p.strokes) || p.strokes.length === 0) {
    throw new Error(t('capbridge.parsePayload.04'));
  }
  return p;
}

/**
 * 安卓侧点「出卡」后调到这里。
 *
 * ⚠ 本函数**不吞异常**：判读失败（没网 / 没配 key / 视觉判读关着）必须变成一句
 *   用户看得见的话。静默失败在本项目里是头号敌人 —— 用户会以为"点了没反应"，
 *   然后反复点，反复扣费。
 *
 * ── 2026-10-21 改版：本文件**不再负责**"正在判读…"与"卡片已生成"两条提示 ──
 * master 拍板「圈选后的体验要与电脑端一致」后，后端 `capture_region_explain`
 * 改成「接单即开会话小窗 + 后台逐字流」：小窗里的「正在判读…」由后端 emit
 * `t03-panel-judging` 触发，判读内容与「卡片已生成」由 `popup-chunk` /
 * `t03-knowledge-saved` 驱动。若这里再飘一遍提示条，用户会**同时**看到
 * 小窗里的逐字流和一条重复的浮条 —— 那是噪音，不是信息。
 * ⇒ 本文件只保留一件事：**校验失败**时把原因说出来（那时小窗根本没开，
 *   用户唯一能看到的就是这条提示）。
 *
 * @param raw    安卓侧递上来的 JSON 字符串
 * @param notify 提示出口（`main.ts` 的 `showAppNotice`）
 */
export function handleCaptureSubmit(raw: string, notify: CaptureNotice): void {
  let payload: CapturePayload;
  try {
    payload = parsePayload(raw);
  } catch (e) {
    log(`[ui:capture] 载荷解析失败：${String(e)}`);
    notify(t('capbridge.handleCaptureSubmit.01', { p1: String(e instanceof Error ? e.message : e) }));
    return;
  }

  const path = payload.path as string;
  const strokes = payload.strokes as [number, number][][];
  // `contentTop` 是"截图被切掉的顶部像素"。老版本 Kotlin 不带这个键 ⇒ 按 0 处理
  // （与"没裁"同义）。非数字/负数也按 0 —— 宁可不补偿，也不凭空平移。
  const contentTop =
    typeof payload.contentTop === 'number' && Number.isFinite(payload.contentTop) && payload.contentTop > 0
      ? payload.contentTop
      : 0;
  log(`[ui:capture] 收到圈选：${strokes.length} 笔 path=${path} 顶部补偿=${contentTop}px`);

  // 返回值是"接了几块"（`number`），不是卡片数组 —— 卡片由后端后台线程出，
  // 走会话小窗的逐字流 + `t03-knowledge-saved`，与本函数无关。
  void captureRegionExplain(path, strokes, contentTop)
    .then((n) => {
      log(`[ui:capture] 后端接单 ${n} 块，判读已转后台（进度见会话小窗）`);
    })
    .catch((e: unknown) => {
      const msg = e instanceof Error ? e.message : errText(e);
      log(`[ui:capture] 圈选没能接单：${msg}`);
      // 后端把原因写在错误串里（如"视觉判读已关闭"、"读不到圈选截图"、
      // "这次圈选没有可出卡的区域"），原样透出来 —— 转译一遍反而会把关键信息丢掉。
      notify(t('capbridge.handleCaptureSubmit.02', { msg: msg }));
    });
}
