// KMP · 外观（深色 / 浅色）—— 2026-11-14 批 5-A
//
// ── 为什么单独一个文件 ────────────────────────────────────────────────
// 主题不是一个页面的偏好，而是**整窗**的：主窗、设置页、书架、阅读页、
// 甚至弹出的球窗（ball.html）都吃同一份。分散在各自页面里必然出现
// "阅读页是深色、设置页还是浅色"这种情形。
//
// ── 三态而不是两态 ────────────────────────────────────────────────────
// 'system' = 跟随系统。这不是"多给一个选项"，而是默认值：
// 用户换了系统深色通常期待应用跟着变，而**多数人不会专门进来设置**。
// 一旦他手动选了浅色/深色，就变成那个固定值，不再跟随。
//
// ── 为什么不是 localStorage ───────────────────────────────────────────
// 与书架、笔盒同一理由：换台机器、重装应用，外观应该是他调过的那样。
// 所以走 `settings.json` 的 `study_appearance`。
//
// ── 落点 ─────────────────────────────────────────────────────────────
// 在 `document.documentElement` 上打 `data-theme="dark"`（浅色时**摘掉属性**
// 而不是写 "light"）—— `tokens.css` 里只有 `:root[data-theme="dark"]`
// 一个块，浅色就是默认的 `:root`。写 "light" 的话就有两个真值来源，
// 以后加第三个主题时会开始互相打架。

import { log } from './log';
import { APPEARANCE_HINT_KEY } from './theme-hint';

/** settings.json 里的键名（与 Rust `settings.rs` 的 `SETTINGS_WHITELIST` 对应）。 */
const SETTINGS_KEY = 'study_appearance';

export type ThemeChoice = 'system' | 'light' | 'dark';
export type ResolvedTheme = 'light' | 'dark';

const CHOICES: readonly ThemeChoice[] = ['system', 'light', 'dark'];

export interface AppearancePrefs {
  theme: ThemeChoice;
}

export const DEFAULT_APPEARANCE: AppearancePrefs = { theme: 'system' };

/** 当前系统的深浅（读不到 media query 时按浅色，与旧行为一致）。 */
function systemTheme(): ResolvedTheme {
  try {
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    return mq?.matches ? 'dark' : 'light';
  } catch {
    return 'light';
  }
}

/** 用户选了"跟随系统"时，真正要用的那一档。 */
export function resolveTheme(choice: ThemeChoice): ResolvedTheme {
  if (choice === 'dark') return 'dark';
  if (choice === 'light') return 'light';
  return systemTheme();
}

/**
 * 后端给的对象 → 前端强类型。
 *
 * 与书架/笔盒同一口径：**任何一格坏了只回落该格**，不整体报错。
 * 认不出的字样一律当 'system' —— 那是"我不知道你想要什么，就按系统来"，
 * 比默认浅色更不容易让夜间用户被闪到。
 */
export function fromStored(raw: unknown): AppearancePrefs {
  const o = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const t = typeof o.theme === 'string' ? (o.theme as ThemeChoice) : DEFAULT_APPEARANCE.theme;
  return { theme: CHOICES.includes(t) ? t : DEFAULT_APPEARANCE.theme };
}

export function toStored(p: AppearancePrefs): { theme: string } {
  return { theme: p.theme };
}

// ── 单例与订阅 ──────────────────────────────────────────────────────

let current: AppearancePrefs = { ...DEFAULT_APPEARANCE };
let loaded = false;
let loading: Promise<AppearancePrefs> | null = null;
const listeners = new Set<(p: AppearancePrefs) => void>();
let mediaHooked = false;

export function appearancePrefs(): AppearancePrefs {
  return current;
}

/** 订阅变化（含"跟随系统"下系统自己变了）。返回退订函数。 */
export function subscribeAppearance(fn: (p: AppearancePrefs) => void): () => void {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}

function emit(): void {
  const snap = { ...current };
  for (const fn of listeners) {
    try {
      fn(snap);
    } catch (e) {
      log(`[ui:appearance] 外观订阅者抛错 ${String(e)}`);
    }
  }
}

/**
 * 把主题落到 DOM 上。**幂等** —— 重复调用只是重复写同一个值。
 *
 * 为什么摘属性而不是写 "light"：见文件头。浅色就是 `:root` 的默认值。
 */
export function applyThemeToDom(p: AppearancePrefs = current): void {
  try {
    const root = document.documentElement;
    const want = resolveTheme(p.theme);
    if (want === 'dark') root.setAttribute('data-theme', 'dark');
    else root.removeAttribute('data-theme');
    // ★ 2026-11-24 · 启动页在**首帧**就要定色（`boot-splash.ts`），而真值在
    //   settings.json（异步 IPC）。这里落一份**影子副本**给首帧用：它只是
    //   「上一轮实际生效过的值」，绝不作为真值来源 —— 之后 `applyThemeToDom`
    //   仍会按存储值重写。写失败（隐私模式/配额）静默退回系统主题。
    try {
      window.localStorage.setItem(APPEARANCE_HINT_KEY, want);
    } catch {
      /* 影子副本写不进去不影响任何功能：启动页会退回按系统主题取色 */
    }
  } catch (e) {
    // DOM 还没就绪（极少见）不该让整个应用起不来 —— 只记日志。
    log(`[ui:appearance] 主题落到 DOM 失败 ${String(e)}`);
  }
}

/**
 * 挂上系统主题变化的监听（只挂一次）。
 *
 * 只在选择是 'system' 时才真的响应 —— 用户明确选了深色，系统变浅不该改他。
 * 不挂这个监听的话，"跟随系统"实际只在启动那一刻跟随一次，
 * 白天开着应用到晚上它不会自己变暗。
 */
function hookSystemWatcher(): void {
  if (mediaHooked) return;
  mediaHooked = true;
  try {
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    const onChange = () => {
      if (current.theme !== 'system') return;
      applyThemeToDom(current);
      emit();
    };
    if (typeof mq.addEventListener === 'function') mq.addEventListener('change', onChange);
    else if (typeof mq.addListener === 'function') mq.addListener(onChange);
  } catch (e) {
    log(`[ui:appearance] 系统主题监听挂不上（只影响跟随系统）${String(e)}`);
  }
}

/**
 * 从 settings.json 读一次（并发合并，重复调用只打一次 IPC）。
 * 读失败**不抛**：回落默认（跟随系统）并记日志。
 */
export function loadAppearance(force = false): Promise<AppearancePrefs> {
  if (loaded && !force) return Promise.resolve(current);
  if (loading) return loading;

  loading = (async () => {
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      const all = await invoke<Record<string, unknown>>('get_settings');
      current = fromStored(all?.[SETTINGS_KEY]);
      loaded = true;
      log(`[ui:appearance] 外观已读 ${JSON.stringify(current)}`);
    } catch (e) {
      log(`[ui:appearance] 外观读取失败，按跟随系统 ${String(e)}`);
      current = { ...DEFAULT_APPEARANCE };
    } finally {
      loading = null;
    }
    hookSystemWatcher();
    applyThemeToDom(current);
    return current;
  })();

  return loading;
}

let saveTimer: ReturnType<typeof setTimeout> | null = null;
let pendingSave: AppearancePrefs | null = null;

/**
 * 改主题：**内存立即生效 + 立刻落到 DOM + 广播**，写盘合并到 250ms 后。
 *
 * 为什么先落 DOM 再写盘：主题是"点一下就要看到"的东西，
 * 等一次 IPC 往返是肉眼可见的延迟（用户会以为没点上而再点一次）。
 */
export function setAppearance(patch: Partial<AppearancePrefs>): AppearancePrefs {
  current = { ...current, ...patch };
  applyThemeToDom(current);
  emit();
  pendingSave = current;
  if (saveTimer) clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    saveTimer = null;
    const snap = pendingSave;
    pendingSave = null;
    if (snap) void persist(snap);
  }, 250);
  return current;
}

/** 立刻把还没写出去的那份推给后端（离开设置页时调一次）。 */
export async function flushAppearance(): Promise<void> {
  if (saveTimer) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }
  const snap = pendingSave;
  pendingSave = null;
  if (snap) await persist(snap);
}

async function persist(p: AppearancePrefs): Promise<void> {
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    await invoke('update_settings', { settingName: SETTINGS_KEY, value: toStored(p) });
    log(`[ui:appearance] 外观已保存 ${JSON.stringify(toStored(p))}`);
  } catch (e) {
    // 不回滚界面：主题自己弹回去比没存上更费解。但必须留痕。
    log(`[ui:appearance] 外观保存失败 ${String(e)}`);
    throw e;
  }
}

/** 测试 / 换用户时清空单例。 */
export function resetAppearance(): void {
  current = { ...DEFAULT_APPEARANCE };
  loaded = false;
  loading = null;
  listeners.clear();
  if (saveTimer) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }
  pendingSave = null;
}
