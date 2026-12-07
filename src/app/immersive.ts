// 沉浸式阅读（2026-11-14 批 7 · master 拍板「真全屏」）
//
// 用户点工具栏最右边那个「⛶」之后，发生三件事：
//   ① 真的把窗口切成全屏（Windows 标题栏消失、窗口铺满屏幕）—— 走 Tauri 的 setFullscreen；
//   ② 给 <html> 打一个 data-immersive="on" 的记号，样式表据此把侧栏、顶栏、
//      文件名那行全部收起来，只留一张纸；
//   ③ 在页面顶部浮一条小字告诉用户怎么退出。
//
// ── 为什么必须检测"窗口自己退出了全屏" ─────────────────────────────────────
// 用户除了点我们的按钮，还可能按系统的方式退出（Alt+Tab 到别的窗口、任务栏还原、
// 某些笔记本的功能键）。那些路我们拦不到，但**样式必须跟着退** —— 否则会出现
// "窗口已经变回普通大小，侧栏却还藏着"这种半截状态，用户只能重开文档才能救回来。
// 所以这里听窗口尺寸变化，每次都比一次"现在到底是不是全屏"，不一致就把记号摘掉。
//
// ── master 拍板「不记」────────────────────────────────────────────────────
// 注意这里**刻意不写任何持久化**（不写 settings.json、不写 localStorage）：
// 每次打开文档都是普通窗口，想全屏就自己点一下。所以没有任何"上次的状态"要恢复，
// 也就不存在"一进文档就莫名其妙全屏"这种吓人的行为。

import { getCurrentWindow } from '@tauri-apps/api/window';
import { log } from './log';
import { t } from './locale';

const ATTR = 'data-immersive';
/** 浮在最上面那条"按 Esc 退出"的提示，进沉浸态时出现，2.6 秒后自己淡掉。 */
const HINT_CLASS = 'kmp-immersive-hint';
const HINT_MS = 2600;

let hintTimer: number | null = null;
let escHandler: ((e: KeyboardEvent) => void) | null = null;
let unlistenResize: (() => void) | null = null;
let busy = false;
let onChangeCb: ((on: boolean) => void) | null = null;

/** 现在是不是沉浸态（以 <html> 上的记号为唯一真相）。 */
export function isImmersive(): boolean {
  return document.documentElement.getAttribute(ATTR) === 'on';
}

/**
 * 登记"状态变了"的回调 —— 工具栏按钮靠它切换图标与按下态。
 * 只留一个订阅者（阅读页只有一个），重复调用直接覆盖，不会越叠越多。
 */
export function onImmersiveChange(cb: ((on: boolean) => void) | null): void {
  onChangeCb = cb;
}

function showHint(): void {
  removeHint();
  const el = document.createElement('div');
  el.className = HINT_CLASS;
  el.setAttribute('role', 'status');
  // 说人话：告诉用户"现在怎么退"，而不是只说"已进入全屏"。
  el.textContent = t('immersive.showHint.01');
  document.body.appendChild(el);
  hintTimer = window.setTimeout(removeHint, HINT_MS);
}

function removeHint(): void {
  if (hintTimer !== null) {
    window.clearTimeout(hintTimer);
    hintTimer = null;
  }
  document.querySelectorAll(`.${HINT_CLASS}`).forEach((n) => n.remove());
}

/** 只改样式记号 + 快捷键，不碰窗口（窗口那半由 enter/exit 负责，失败时也要能同步回来）。 */
function applyDom(on: boolean): void {
  const root = document.documentElement;
  if (on) root.setAttribute(ATTR, 'on');
  else root.removeAttribute(ATTR);

  if (on) {
    if (!escHandler) {
      // Esc 只做一件事：退出沉浸。**不去抢**别的 Esc（目录面板、笔盒那些各有各的处理）——
      // 它们先注册，事件到 document 时已经先跑过了；这里只负责"没有别的东西要关"的那一下。
      escHandler = (e: KeyboardEvent) => {
        if (e.key !== 'Escape') return;
        if (!isImmersive()) return;
        // 面板/浮层开着时不抢：那一下 Esc 应该先关面板（用户的心理顺序就是这样）。
        if (document.querySelector('.reader__inkbox-panel:not([hidden]), .reader__nav-panel, .kmp-nav-panel')) return;
        e.preventDefault();
        void exit();
      };
      document.addEventListener('keydown', escHandler);
    }
    showHint();
  } else {
    removeHint();
    if (escHandler) {
      document.removeEventListener('keydown', escHandler);
      escHandler = null;
    }
  }
  onChangeCb?.(on);
}

/** 问窗口要一次真话：现在到底全屏没有。取不到就按"不是"处理（宁可多退一次样式）。 */
async function askWindow(): Promise<boolean> {
  try {
    return await getCurrentWindow().isFullscreen();
  } catch (e) {
    log(`[ui:immersive] 读全屏状态失败：${String(e)}`);
    return false;
  }
}

/**
 * 窗口尺寸一变就重新对一次账。
 *
 * 为什么用 `onResized` 而不是定时轮询：轮询常驻一个 timer，是"平时什么都不做却在耗电"
 * 的典型；而窗口从全屏退回普通尺寸**必然**伴随一次 resize，正好是我们要的那个信号。
 */
async function watchWindow(): Promise<void> {
  if (unlistenResize) return;
  try {
    unlistenResize = await getCurrentWindow().onResized(() => {
      if (busy) return;
      void (async () => {
        const real = await askWindow();
        if (!real && isImmersive()) applyDom(false);
      })();
    });
  } catch (e) {
    // 听不到窗口事件不代表功能坏了：按钮自己那条路仍然可用。
    log(`[ui:immersive] 挂窗口尺寸监听失败：${String(e)}`);
  }
}

/** 进沉浸态。失败（比如权限没开）会在底部提示条说人话，并保持原样不变。 */
export async function enter(): Promise<boolean> {
  if (busy || isImmersive()) return isImmersive();
  busy = true;
  try {
    await getCurrentWindow().setFullscreen(true);
    applyDom(true);
    await watchWindow();
    return true;
  } catch (e) {
    log(`[ui:immersive] 进入全屏失败：${String(e)}`);
    throw e;
  } finally {
    busy = false;
  }
}

/** 退沉浸态（Esc / 再点按钮 / 离开阅读页 三条路共用这一个出口）。 */
export async function exit(): Promise<boolean> {
  if (busy) return isImmersive();
  busy = true;
  try {
    await getCurrentWindow().setFullscreen(false);
  } catch (e) {
    // 窗口没退成功也要把样式退掉：留一个"窗口正常、界面却少了一半"的状态更糟。
    log(`[ui:immersive] 退出全屏失败：${String(e)}`);
  } finally {
    applyDom(false);
    busy = false;
  }
  return false;
}

export async function toggle(): Promise<boolean> {
  if (isImmersive()) return exit();
  return enter();
}

/**
 * 离开阅读页时无条件收尾（供 `Reader.unmount()` 调）。
 *
 * 为什么必须做：全屏是**窗口级**状态，不是页面级。用户在沉浸态直接点侧栏去别的页面时，
 * 侧栏在沉浸态里是藏着的 —— 他其实会点我方的"返回"或不走侧栏。不管走哪条，
 * 只要离开阅读页还留在全屏，别的页面就会变成"没有侧栏、没有顶栏"的裸页。
 */
export async function dispose(): Promise<void> {
  if (unlistenResize) {
    try {
      unlistenResize();
    } catch {
      /* 摘不掉也不影响正确性，最多多一次空回调 */
    }
    unlistenResize = null;
  }
  onChangeCb = null;
  if (isImmersive()) await exit();
  else applyDom(false);
}
