// 圈选快捷键的「录制」能力 —— **一份实现，两处入口**。
//
// ★ 2026-10-22（master 清单第 9 条）：首页顶栏新增了一个「圈选键提示」按钮，
//   点它能**当场录制**快捷键，不必先跳到设置页。而设置页早就有同款录制。
//   如果两边各写一份，必然分叉（这个项目里"同一件事两份实现"已经出过多次问题：
//   默认快捷键就曾同时散落在 hotkey.rs 注册语句、托盘 tooltip、设置页输入框三处）。
//   ⇒ 把这段逻辑收进本模块，`Settings.ts` 与 `TopBar.ts` 都只调这一个函数。
//
// ⚠ 本模块**只管键名拼装 + 暂停/恢复全局热键 + 超时兜底**，不碰任何 DOM。
//   "按钮文字怎么变""提示显示在哪"由调用方通过 hooks 决定 —— 两处 UI 形状不同。

import { invoke } from "@tauri-apps/api/core";
import { log as logFn } from "./log";
import { errText, t } from "./locale";

/**
 * `KeyboardEvent.code` → 后端 `hotkey::key_name_to_vk` 认识的键名。
 *
 * 为什么用 `code` 而不是 `key`：`code` 是**物理键位**，与键盘布局无关，
 * 命名（`Backquote` / `BracketLeft` / `Digit1`…）也与后端键名表天然对齐。
 * 用 `key` 的话，非 US 布局下同一个物理键会得到完全不同的字符，录出来的热键是错的。
 *
 * 单一来源：本表只管「前端能录到哪些键」，能不能解析由后端 `key_name_to_vk` 说了算 ——
 * 它不认的键名这里录了也会在「应用」时被拒绝并给出提示。
 */
export const HOTKEY_CODE_MAP: Record<string, string> = {
  Backquote: 'Backquote', Minus: 'Minus', Equal: 'Equal',
  BracketLeft: 'BracketLeft', BracketRight: 'BracketRight', Backslash: 'Backslash',
  Semicolon: 'Semicolon', Quote: 'Quote', Comma: 'Comma', Period: 'Period', Slash: 'Slash',
  Space: 'Space', Enter: 'Enter', NumpadEnter: 'Enter',
  Tab: 'Tab', Backspace: 'Backspace', Delete: 'Delete',
  F1: 'F1', F2: 'F2', F3: 'F3', F4: 'F4', F5: 'F5', F6: 'F6',
  F7: 'F7', F8: 'F8', F9: 'F9', F10: 'F10', F11: 'F11', F12: 'F12',
};

/** 从键盘事件取主键名；纯修饰键或不支持的键返回 null（继续等用户按）。 */
export function hotkeyMainKey(e: KeyboardEvent): string | null {
  const c = e.code;
  if (!c) return null;
  if (c.length === 4 && c.startsWith('Key')) return c.slice(3).toUpperCase();
  if (/^Digit[0-9]$/.test(c)) return c.slice(5);
  return HOTKEY_CODE_MAP[c] ?? null;
}

/** 状态回调的三态（与设置页原有的语义色一致：ok / err / pending）。 */
export type RecordKind = 'ok' | 'err' | 'pending';

export interface RecordHooks {
  /** 录制过程中的提示（"请按下组合键…" / 缺修饰键 / 已录到 / 已取消 / 失败） */
  onStatus(text: string, kind: RecordKind): void;
  /** 录到了合法组合键。调用方自己决定"填进输入框"还是"直接生效"。 */
  onCombo(combo: string): void;
  /**
   * 录制**真正结束**时调用一次（成功 / 取消 / 超时 / 失败都会调）。
   *
   * ⚠ 为什么需要它：调用方普遍要把按钮从「按组合键…」复原成「录制」。
   *   只在 `onCombo` 里复原的话，用户按 Esc 取消或超时后按钮会**永远卡在录制态**
   *   —— 这是"按钮看着还在等，实际早就不收键"的假状态，比报错更难查。
   *   放在这里统一调用，正是为了避免每个调用方各写一遍收尾。
   */
  onEnd(): void;
}

export interface RecordSession {
  /** 主动取消（等同按 Esc）：恢复原热键并回调 onStatus。 */
  cancel(): void;
}

/** 录制超时（毫秒）。用户走神时不能让全局热键一直处于注销状态。 */
export const RECORD_TIMEOUT_MS = 10_000;

/**
 * 开始录制组合键。
 *
 * ⚠ 为什么必须先 `suspend_hotkey`：`RegisterHotKey` 是**全局抢占**。用户按下当前
 *   快捷键时，按键根本到不了页面，浏览器事件里收不到 —— 不注销就永远录不到
 *   「恰好等于当前热键」的组合（默认的 Alt+1 就是这个情况）。
 *
 * ⚠ 为什么录到 / 取消就**立刻** `resume_hotkey`，而不是等用户点「应用」：
 *   否则「暂停窗口」一直开着，用户的圈选快捷键静默失效，而界面上看不出异常。
 *
 * ⚠ 失败必须显式说出来：`suspend_hotkey` 失败时**不能**假装进入录制态
 *   （那时按键照旧被全局热键吃掉，用户会以为键盘坏了）。
 *
 * @returns 会话句柄；`suspend_hotkey` 失败时返回 null（已通过 onStatus 报告过）。
 */
export async function beginHotkeyRecord(
  hooks: RecordHooks,
  timeoutMs = RECORD_TIMEOUT_MS,
): Promise<RecordSession | null> {
  let finished = false;
  // 定时器 id 用盒子装：它在 `cleanup` 里被读、在 `suspend_hotkey` 成功之后才被写，
  // 声明与赋值天然分离 ⇒ 写成 `let` 会被 eslint 的 prefer-const 判为"应改 const"。
  // 用盒子比加 eslint 豁免更干净，也不改变语义。
  const timerBox: { id?: number } = {};
  // 会话句柄先声明，让 onKey / finish 能互相引用（二者互为闭包）
  const session: RecordSession = { cancel: () => {} };

  const cleanup = () => {
    window.removeEventListener('keydown', onKey, true);
    if (timerBox.id !== undefined) window.clearTimeout(timerBox.id);
  };

  const finish = async (msg: string, kind: RecordKind) => {
    if (finished) return;
    finished = true;
    cleanup();
    // 无论成功还是取消，都必须恢复原热键 —— 见函数头注释
    try {
      await invoke('resume_hotkey');
      hooks.onStatus(msg, kind);
    } catch (e) {
      hooks.onStatus(t('hotkey.finish.01') + errText(e) + t('hotkey.finish.02'), 'err');
    } finally {
      // 无论上面成败，录制都已结束，调用方必须能复原自己的按钮
      hooks.onEnd();
    }
  };

  session.cancel = () => {
    void finish(t('hotkey.beginHotkeyRecord.01'), 'pending');
  };

  const onKey = (e: KeyboardEvent) => {
    // 录制期间吞掉按键：否则 Esc 会触发「关闭浮窗」、空格会滚动页面
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
      session.cancel();
      return;
    }
    const main = hotkeyMainKey(e);
    if (!main) return; // 纯修饰键 / 不支持的键：忽略，继续等
    const parts: string[] = [];
    if (e.ctrlKey) parts.push('Ctrl');
    if (e.altKey) parts.push('Alt');
    if (e.shiftKey) parts.push('Shift');
    if (e.metaKey) parts.push('Win');
    if (parts.length === 0) {
      // 不结束录制：让用户直接重按，而不是退出后重来一遍
      hooks.onStatus(
        t('hotkey.onKey.02', { key: main }),
        'err',
      );
      return;
    }
    const combo = [...parts, main].join('+');
    // 先结束（恢复原热键、摘监听），再把结果交给调用方 —— 顺序反了会出现
    // 「输入框已更新、但原热键还停用」的中间态。
    void finish(t('hotkey.onKey.02') + combo, 'ok').then(() => hooks.onCombo(combo));
  };

  try {
    await invoke('suspend_hotkey');
  } catch (e) {
    logFn(t('hotkey.beginHotkeyRecord.02') + errText(e));
    hooks.onStatus(t('hotkey.beginHotkeyRecord.03') + errText(e), 'err');
    return null;
  }

  hooks.onStatus(
    t('hotkey.beginHotkeyRecord.04'),
    'pending',
  );
  window.addEventListener('keydown', onKey, true);
  // 超时自动取消：防止用户走神后热键一直处于注销状态
  timerBox.id = window.setTimeout(() => void finish(t('hotkey.beginHotkeyRecord.05'), 'pending'), timeoutMs);
  logFn(t('hotkey.beginHotkeyRecord.06'));
  return session;
}

/** 应用结果：`ok` 为真才算真的换成了；`msg` 直接可拿去显示给用户。 */
export interface ApplyResult {
  ok: boolean;
  msg: string;
}

/**
 * 应用一个快捷键文本：先查冲突，再真正注册。
 *
 * ⚠ 两步都必须走：`check_hotkey_conflict` 只探测不动；`set_hotkey` 会**先注销再注册**
 *   —— 直接调后者失败的话，当前热键就没了（探测失败的场景下用户会突然发现快捷键失灵）。
 *   所以这里先预检，硬冲突直接返回，不惊动正在工作的热键。
 *
 * ⚠ `set_hotkey` 的回执里也带 `hard`：预检通过后被别的程序抢注这种极小概率也存在，
 *   必须按回执判断，不能"预检过了就当成功"。
 */
export async function applyHotkeyText(hk: string): Promise<ApplyResult> {
  const text = hk.trim();
  if (!text) return { ok: false, msg: t('hotkey.applyHotkeyText.01') };
  try {
    const conflict = await invoke<{ hard: boolean; soft: string | null }>('check_hotkey_conflict', {
      hotkey: text,
    });
    if (conflict.hard) {
      return { ok: false, msg: t('hotkey.applyHotkeyText.02') };
    }
    const r = await invoke<{ hard: boolean; soft: string | null }>('set_hotkey', { hotkey: text });
    if (r.hard) {
      // 后端很可能塞了准话（例如「这个组合已经是『圈选方式切换键』」）。
      // 以前这里写死成「注册失败：硬冲突（已被占用）」，用户分不清是被别的软件占了
      // 还是被自己另一把键占了 —— 后者只要换个键就能解决，前者要关别的软件。
      return { ok: false, msg: r.soft ?? t('hotkey.applyHotkeyText.03') };
    }
    return { ok: true, msg: t('hotkey.applyHotkeyText.04') + text + (r.soft ? t('hotkey.applyHotkeyText.05', { soft: r.soft }) : '') };
  } catch (e) {
    return { ok: false, msg: t('hotkey.applyHotkeyText.06') + errText(e) };
  }
}

/**
 * 应用「圈选方式切换」键（2026-11-19 · 方案 A）。
 *
 * 与 `applyHotkeyText` 是同一套两步走（先探测、再换键），差别只有两处：
 * ①最后调的是 `set_lasso_mode_hotkey`（后端写的是 `lasso_mode_hotkey` 那格设置）；
 * ②错误文案带上"换圈法"三个字 —— 设置页两块长得几乎一样，
 *   报错不写清是哪一块，用户会去改错输入框。
 *
 * ⚠ 预检仍用 `check_hotkey_conflict`：它只做"这个组合能不能注册"的探测，
 *   与是哪一路热键无关；而且后端探测时**两把都临时摘下**，
 *   所以「把换圈法键设成当前换圈法键」不会吃到自己造成的假硬冲突。
 */
export async function applyLassoModeHotkeyText(hk: string): Promise<ApplyResult> {
  const text = hk.trim();
  if (!text) return { ok: false, msg: t('hotkey.applyLassoModeHotkeyText.01') };
  try {
    const conflict = await invoke<{ hard: boolean; soft: string | null }>('check_hotkey_conflict', {
      hotkey: text,
    });
    if (conflict.hard) {
      return { ok: false, msg: t('hotkey.applyLassoModeHotkeyText.02') };
    }
    const r = await invoke<{ hard: boolean; soft: string | null }>('set_lasso_mode_hotkey', {
      hotkey: text,
    });
    if (r.hard) {
      // 后端在这一支里塞的是「与圈选快捷键相同」的准话，直接用它的文案。
      return { ok: false, msg: r.soft ?? t('hotkey.applyLassoModeHotkeyText.03') };
    }
    return { ok: true, msg: t('hotkey.applyLassoModeHotkeyText.04') + text + (r.soft ? t('hotkey.applyLassoModeHotkeyText.05', { soft: r.soft }) : '') };
  } catch (e) {
    return { ok: false, msg: t('hotkey.applyLassoModeHotkeyText.06') + errText(e) };
  }
}
