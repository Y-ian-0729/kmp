// KMP 学习区 · **笔盒偏好**（2026-11-14 批 4）
//
// ── 这一层管什么 ────────────────────────────────────────────────────────
//   · 当前用哪支笔（普通笔 / 荧光笔）、什么颜色、多粗；
//   · 这份偏好**跨文档、跨会话**记住（存 `settings.json` 的 `study_ink` 一格）；
//   · 校验：任何一格坏了只回落该格默认值，**绝不整体报错**（照抄 `shelf-prefs.ts` 的纪律）。
//
// ── 为什么不像倍率那样按文档各记各的 ────────────────────────────────────
// 倍率是"这本书排版多宽"的属性（每本书不一样才对）；
// 笔是**人的习惯**（我习惯用红色细笔，换哪本书都一样）。
// 按文档记的后果是：新开一本书发现笔变成黑的，用户以为自己设置丢了。
//
// ── 为什么存 settings.json 而不是 localStorage ──────────────────────────
// 同一台机器上换账号/换窗口时，笔盒应该跟着人走。`settings.json` 是已有的
// 唯一跨窗口持久化（读走 `get_settings`、写走 `update_settings`，白名单里要加一格）。

import { log } from '../../log';
import { t } from '../../locale';

/** settings.json 里的键名（与 Rust `settings.rs::SETTINGS_WHITELIST` 对应）。 */
const SETTINGS_KEY = 'study_ink';

/** 会落盘的工具（橡皮是操作，不需要"记住"）。 */
export type InkPrefTool = 'pen' | 'marker';

/** 三档粗细（相对页宽比例）。与工具栏 UI 一一对应。 */
export type InkPrefSize = 'thin' | 'mid' | 'thick';

export interface InkPrefs {
  /** 当前选中的笔具。 */
  tool: InkPrefTool;
  /** 普通笔颜色（`#rrggbb`）。 */
  penColor: string;
  /** 荧光笔颜色（`#rrggbb`）。 */
  markerColor: string;
  /** 普通笔粗细档。 */
  penSize: InkPrefSize;
  /** 荧光笔粗细档。 */
  markerSize: InkPrefSize;
  /**
   * 橡皮粗细档（批 6-④，master：「橡皮也要显示粗细」）。
   *
   * 与笔分开记的理由和"荧光笔与普通笔分开记"同源：橡皮的合适大小由
   * **要擦掉什么**决定（擦一个错字 vs 擦掉一整行草稿），跟笔写多粗无关。
   */
  eraserSize: InkPrefSize;
}

/**
 * 笔盒色板（UI 直接用这个数组渲染，所以**颜色只在这里定义一次**）。
 *
 * ── 为什么是这 6 个 ────────────────────────────────────────────────────
 * 前 3 个是"批注三原色"（黑要读、红要标错、蓝要补充），后 3 个是常见强调色。
 * 再多就变成"选颜色花的时间比写字长"，而这不是一个画图软件。
 */
export const PEN_COLORS: readonly string[] = [
  '#111827', // 近黑：正常批注
  '#dc2626', // 红：这是错的 / 重点
  '#2563eb', // 蓝：我的补充
  '#16a34a', // 绿：已理解
  '#9333ea', // 紫：待查
  '#ea580c', // 橙：对比
];

/**
 * 荧光笔色板（**独立于**普通笔色板）。
 *
 * 荧光笔的取色逻辑与普通笔不同：它要"半透明压在白纸上还能透出黑字"，
 * 所以只能取高明度的色（深色荧光笔 = 一块黑胶布）。
 */
export const MARKER_COLORS: readonly string[] = [
  '#fbbf24', // 黄（最经典的记号笔色）
  '#34d399', // 绿
  '#60a5fa', // 蓝
  '#f472b6', // 粉
  '#fb923c', // 橙
  '#a78bfa', // 紫
];

/** 三档粗细对应的**页宽比例**（页宽 700px 时约 1.4 / 2.1 / 3.5 px）。 */
export const SIZE_RATIO: Record<InkPrefSize, number> = {
  thin: 0.002,
  mid: 0.003,
  thick: 0.005,
};

/**
 * 三档粗细的显示名（UI 与无障碍标签共用）。
 *
 * **是函数不是常量** —— 模块级 Record 在 `import` 那一刻求值，那时 `loadLocale()`
 * 还没跑完，`t()` 只能拿到中文；界面已是英文、这三个字还是中文。
 */
export function sizeLabelOf(s: InkPrefSize): string {
  switch (s) {
    case 'thin':
      return t('inkprefs.SIZE_LABEL.01');
    case 'mid':
      return t('inkprefs.SIZE_LABEL.02');
    case 'thick':
      return t('inkprefs.SIZE_LABEL.03');
  }
}

export const DEFAULT_INK_PREFS: InkPrefs = {
  tool: 'pen',
  penColor: PEN_COLORS[0],
  markerColor: MARKER_COLORS[0],
  penSize: 'mid',
  markerSize: 'mid',
  eraserSize: 'mid',
};

const SIZES: readonly InkPrefSize[] = ['thin', 'mid', 'thick'];

/** `#rrggbb` 校验（大小写都收，统一转小写存）。 */
function isHexColor(v: unknown): v is string {
  return typeof v === 'string' && /^#[0-9a-fA-F]{6}$/.test(v);
}

function pickColor(v: unknown, palette: readonly string[], dflt: string): string {
  if (!isHexColor(v)) return dflt;
  const low = v.toLowerCase();
  // ⚠ 只收色板里有的色：手改 settings.json 塞进 `#000000` 会让荧光笔变成一块黑胶布，
  //   而且用户找不到"为什么我的荧光笔不透明"。自定义配色是以后的功能。
  return palette.includes(low) ? low : dflt;
}

function pickSize(v: unknown, dflt: InkPrefSize): InkPrefSize {
  return typeof v === 'string' && (SIZES as readonly string[]).includes(v)
    ? (v as InkPrefSize)
    : dflt;
}

/**
 * 把磁盘上读到的任意东西收敛成一份合法偏好。
 *
 * 纪律与 `shelf-prefs.ts::fromStored` 一致：**任何一格坏了只回落该格**。
 * 这份数据是纯显示偏好，最坏后果应该是"笔盒变回默认"，而不是"写字功能打不开"。
 */
export function fromStored(raw: unknown): InkPrefs {
  const o = (raw ?? {}) as Record<string, unknown>;
  return {
    tool: o.tool === 'marker' ? 'marker' : 'pen',
    penColor: pickColor(o.penColor, PEN_COLORS, DEFAULT_INK_PREFS.penColor),
    markerColor: pickColor(o.markerColor, MARKER_COLORS, DEFAULT_INK_PREFS.markerColor),
    penSize: pickSize(o.penSize, DEFAULT_INK_PREFS.penSize),
    markerSize: pickSize(o.markerSize, DEFAULT_INK_PREFS.markerSize),
    eraserSize: pickSize(o.eraserSize, DEFAULT_INK_PREFS.eraserSize),
  };
}

/** 当前偏好的**当前笔**颜色（UI 与落笔处共用，避免两处各写一个三元表达式）。 */
export function colorOf(p: InkPrefs): string {
  return p.tool === 'marker' ? p.markerColor : p.penColor;
}

/** 当前偏好的**当前笔**宽度（页宽比例）。 */
export function widthOf(p: InkPrefs): number {
  return SIZE_RATIO[p.tool === 'marker' ? p.markerSize : p.penSize];
}

/**
 * 橡皮的**命中半径**（页内比例）。
 *
 * ── 为什么不是直接返回 `SIZE_RATIO[eraserSize]` ──────────────────────
 * 笔的 `SIZE_RATIO` 是"线的粗细"（0.002 / 0.003 / 0.005 页宽），而橡皮要的是
 * "点它多近算擦到"。用线宽当命中半径等于"橡皮只有一根头发丝那么细" ——
 * 实测手感是"怎么擦都擦不掉"，用户会以为橡皮坏了。
 * 这里给 `SIZE_RATIO` 乘一个系数，让三档落在 0.006 / 0.010 / 0.016（页宽），
 * 页宽 700px 时约 4 / 7 / 11 px 半径 —— 细档能只擦掉一条线，粗档能一次抹掉一小片。
 */
export const ERASER_TOL_SCALE = 3.2;

export function eraserTolOf(p: InkPrefs): number {
  return SIZE_RATIO[p.eraserSize] * ERASER_TOL_SCALE;
}

// ── 模块级单例（同 `shelf-prefs.ts`：一份内存态 + 订阅广播）─────────────

let current: InkPrefs = { ...DEFAULT_INK_PREFS };
let loaded = false;
let loading: Promise<void> | null = null;
let persistTimer: number | null = null;
const listeners = new Set<(p: InkPrefs) => void>();

function emit(): void {
  for (const fn of listeners) {
    try {
      fn(current);
    } catch (e) {
      log(`[ui:ink] 笔盒偏好订阅者抛错（已忽略，不影响其他订阅者）${String(e)}`);
    }
  }
}

/** 读当前偏好（同步，永远有值）。 */
export function inkPrefs(): InkPrefs {
  return current;
}

/**
 * 订阅偏好变化。**调用方必须在 unmount 退订**（返回的函数）。
 *
 * 不退订的后果不是崩溃，而是"关掉的阅读页仍然在改已卸载的 DOM"——
 * 表现为切几本书之后工具栏上的笔盒图标开始乱闪。
 */
export function subscribeInkPrefs(fn: (p: InkPrefs) => void): () => void {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}

/** 从 settings.json 读一次（失败不抛，回落默认并记日志）。 */
export async function loadInkPrefs(force = false): Promise<void> {
  if (loaded && !force) return;
  if (loading) return loading;
  loading = (async () => {
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      const all = await invoke<Record<string, unknown>>('get_settings');
      const raw = all?.[SETTINGS_KEY];
      current = fromStored(raw);
      loaded = true;
    } catch (e) {
      // 读不到就用默认 —— 笔盒不该因为设置文件坏了而消失。
      log(`[ui:ink] 笔盒偏好读取失败，按默认设置处理：${String(e)}`);
      current = { ...DEFAULT_INK_PREFS };
      loaded = true;
    } finally {
      loading = null;
      emit();
    }
  })();
  return loading;
}

function persist(): void {
  if (persistTimer !== null) window.clearTimeout(persistTimer);
  // 250ms 合并：连续点色板会连发好几次，没必要每次都写盘。
  persistTimer = window.setTimeout(() => {
    persistTimer = null;
    void (async () => {
      try {
        const { invoke } = await import('@tauri-apps/api/core');
        await invoke('update_settings', { settingName: SETTINGS_KEY, value: current });
      } catch (e) {
        // ⚠ 写失败**不回滚界面**：用户刚点的颜色要留着，否则他会以为点错了。
        //   代价是这次修改在下次启动后丢失 —— 那也比"点了没反应"好。
        log(`[ui:ink] 笔盒偏好写盘失败（本次修改重启后会丢）：${String(e)}`);
      }
    })();
  }, 250);
}

/**
 * 改偏好：**内存立即生效 + 广播**，写盘合并到 250ms 后。
 *
 * 为什么不先写盘再改界面：写盘是异步的，等它回来再改界面会让点色板有"卡一下"的手感。
 */
export function setInkPrefs(patch: Partial<InkPrefs>): void {
  current = fromStored({ ...current, ...patch });
  emit();
  persist();
}

/** 立刻把挂起的写盘落下去（切页面/卸载时调用）。 */
export function flushInkPrefs(): void {
  if (persistTimer === null) return;
  window.clearTimeout(persistTimer);
  persistTimer = null;
  void (async () => {
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      await invoke('update_settings', { settingName: SETTINGS_KEY, value: current });
    } catch (e) {
      log(`[ui:ink] 笔盒偏好落盘失败：${String(e)}`);
    }
  })();
}

/** 恢复默认（设置页「恢复默认」按钮用）。 */
export function resetInkPrefs(): void {
  current = { ...DEFAULT_INK_PREFS };
  emit();
  persist();
}
