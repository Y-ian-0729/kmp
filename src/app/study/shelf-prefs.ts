import { readSettings } from '../read-settings';

// KMP 学习区 · 书架设置（2026-11-11 · B8）
//
// ── 这一层为什么单独存在 ────────────────────────────────────────────
// 书架的显示偏好（怎么排序、卡片多大、封面怎么来、进度条显示什么）
// 是**跨页面共享**的：`Study.ts` 要用它排版书架，`SettingsDrawer` 要读它回显，
// 顶栏面包屑要拿它说「导入时间 倒序」。三处各拿一份必然走神。
// 所以：模块级单例 + 订阅广播，谁要谁订阅（与 `bitmap-job.ts` 的总线同一套路）。
//
// ── 为什么存 settings.json 而不是 localStorage ──────────────────────
// `study_shelf` 是**跟着库走的显示偏好**：用户换台机器、重装应用，
// 书架的样子应该是他自己调过的那样，而不是出厂默认。
// （localStorage 只适合"这个窗口我临时调一下"的东西，见 `Settings.ts`
//   里那句「档位存在 localStorage（不走 settings.json）」。）
//
// ── 为什么要"本地立即生效 + 后台写盘" ───────────────────────────────
// 用户拖一下"卡片大小"就要看到书立刻变大；等一次 IPC 往返再重排，
// 手感是"卡了一下"。所以：改 → 立刻改内存并广播 → 后台 `update_settings`。
// 写失败只记日志 + 保留内存值（他还能继续用），不回滚界面 ——
// 回滚等于"我刚点的设置自己弹回去了"，比没存上更费解。

import type { ShelfSettings } from '../pages/study/shelf-view';
import { log } from '../log';

/** settings.json 里的键名（与 Rust `settings.rs` 的 `SETTLE_WHITELIST` 对应）。 */
const SETTINGS_KEY = 'study_shelf';

export const DEFAULT_SHELF_SETTINGS: ShelfSettings = {
  group: 'group',
  sort: 'added',
  dir: 'desc',
  size: 'm',
  cover: 'auto',
  progress: 'pages',
  showBuiltin: true,
  showPages: true,
};

/** 一份存储形态（字段名与 Rust 侧 `normalize_shelf_settings` 完全一致）。 */
export interface StoredShelfSettings {
  group: string;
  sort: string;
  dir: string;
  size: string;
  cover: string;
  progress: string;
  showBuiltin: boolean;
  showPages: boolean;
}

/** `setShelfSettings` 接受的补丁：只改你给的那几格，其余保持不变。 */
export type ShelfSettingsPatch = Partial<ShelfSettings>;

const SORTS = ['added', 'read', 'name', 'size', 'pages'];
const DIRS = ['desc', 'asc'];
const SIZES = ['s', 'm', 'l'];
const COVERS = ['auto', 'first', 'custom'];
const PROGRESS = ['pages', 'percent', 'off'];
const GROUPS = ['group', 'none'];

/**
 * 后端给的对象 → 前端强类型设置。
 *
 * ⚠ 这里**再校验一遍**而不是信任后端：后端 `normalize_shelf_settings` 已经校验过，
 *   但 `get_settings` 的返回值是 `Record<string, unknown>`，TS 看不见字段类型。
 *   万一将来有人改了后端的值集合而忘了改这里，用户看到的就是"选了个不存在的档"。
 *   校验失败一律回落默认，与后端同一口径：坏值不报错。
 */
export function fromStored(raw: unknown): ShelfSettings {
  const o = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const pick = <T extends string>(allowed: readonly T[], v: unknown, dflt: T): T =>
    typeof v === 'string' && (allowed as readonly string[]).includes(v) ? (v as T) : dflt;
  const flag = (v: unknown, dflt: boolean): boolean => (typeof v === 'boolean' ? v : dflt);
  // ── `custom` 静默迁成 `auto`（2026-11-17 晚）────────────────────────────
  // 「自定义封面」改成了**每本书各自设**（在书架上右键封面），不再是全局下拉框里的
  // 一档。留一个选了却什么都不影响的档位，就是本项目最忌讳的"假控件"。
  // 老存档里存着的 `custom` 一律读成 `auto`：那批用户本来也没真的设过图
  // （这一档以前是"暂未开放"的空壳），所以迁成 `auto` 不会丢掉任何他做过的选择。
  // `COVERS` 里仍保留 `custom`：后端 `SHELF_COVERS` 也还认它，两边都不能在
  // 读取老文件时报错。
  const coverRaw = pick(
    COVERS as readonly ShelfSettings['cover'][],
    o.cover,
    DEFAULT_SHELF_SETTINGS.cover,
  );
  const cover: ShelfSettings['cover'] = coverRaw === 'custom' ? 'auto' : coverRaw;

  return {
    group: pick(GROUPS as readonly ShelfSettings['group'][], o.group, DEFAULT_SHELF_SETTINGS.group),
    sort: pick(SORTS as readonly ShelfSettings['sort'][], o.sort, DEFAULT_SHELF_SETTINGS.sort),
    dir: pick(DIRS as readonly ShelfSettings['dir'][], o.dir, DEFAULT_SHELF_SETTINGS.dir),
    size: pick(SIZES as readonly ShelfSettings['size'][], o.size, DEFAULT_SHELF_SETTINGS.size),
    cover,
    progress: pick(
      PROGRESS as readonly ShelfSettings['progress'][],
      o.progress,
      DEFAULT_SHELF_SETTINGS.progress,
    ),
    showBuiltin: flag(o.showBuiltin, DEFAULT_SHELF_SETTINGS.showBuiltin),
    showPages: flag(o.showPages, DEFAULT_SHELF_SETTINGS.showPages),
  };
}

/** 前端强类型设置 → 存储形态（多余的字段不会出现，与后端 8 字段对齐）。 */
export function toStored(s: ShelfSettings): StoredShelfSettings {
  return {
    group: s.group,
    sort: s.sort,
    dir: s.dir,
    size: s.size,
    cover: s.cover,
    progress: s.progress,
    showBuiltin: s.showBuiltin,
    showPages: s.showPages,
  };
}

// ── 单例与订阅 ──────────────────────────────────────────────────────

let current: ShelfSettings = { ...DEFAULT_SHELF_SETTINGS };
let loaded = false;
let loading: Promise<ShelfSettings> | null = null;
const listeners = new Set<(s: ShelfSettings) => void>();

/** 当前设置（同步读；首次进来 `loadShelfSettings()` 之前是默认值）。 */
export function shelfSettings(): ShelfSettings {
  return current;
}

/**
 * 订阅变化。返回退订函数。
 *
 * ⚠ 调用方**必须**在 `unmount` 里退订：路由切走后回调还在跑，
 *   会去改一块已经不在文档里的 DOM（轻则无效，重则报错刷屏）。
 */
export function subscribeShelfSettings(fn: (s: ShelfSettings) => void): () => void {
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
      // 一个订阅者抛错不该让其他订阅者收不到 —— 但必须留痕，否则就是静默失效。
      log(`[ui:study] 书架设置订阅者抛错 ${String(e)}`);
    }
  }
}

/**
 * 从 settings.json 读一次（带并发合并，重复调用只打一次 IPC）。
 *
 * 读失败**不抛**：回落默认值并记日志。理由见文件头 ——
 * 书架设置坏了最坏后果是"按默认样子排"，不该让书架打不开。
 */
export function loadShelfSettings(force = false): Promise<ShelfSettings> {
  if (loaded && !force) return Promise.resolve(current);
  if (loading) return loading;

  loading = (async () => {
    try {
      const all = await readSettings(force);
      current = fromStored(all?.[SETTINGS_KEY]);
      loaded = true;
      log(`[ui:study] 书架设置已读 ${JSON.stringify(current)}`);
    } catch (e) {
      // 不设 loaded：下次进学习区再试一次（可能是 settings.json 正被别处写）。
      log(`[ui:study] 书架设置读取失败，回落默认 ${String(e)}`);
      current = { ...DEFAULT_SHELF_SETTINGS };
    } finally {
      loading = null;
    }
    return current;
  })();

  return loading;
}

/** 一台"最近一次写盘"的句柄，只用来做合并（用户连点三下大小只写一次盘）。 */
let saveTimer: ReturnType<typeof setTimeout> | null = null;
let pendingSave: ShelfSettings | null = null;

/**
 * 改书架设置：**内存立即生效并广播**，写盘合并到 250ms 后。
 *
 * 为什么合并：设置抽屉里点一下卡片大小就是一个 `change`，
 * 用户往下连着点四组（大小→封面→进度→开关）就是四次写盘，
 * 每次都 `atomic_write_generic` 一整份 settings.json，没必要。
 */
export function setShelfSettings(patch: Partial<ShelfSettings>): ShelfSettings {
  current = { ...current, ...patch };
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

/**
 * 立刻把还没写出去的那份推给后端。
 * `unmount` / 离开设置抽屉时调一次 —— 否则"改完立刻切页面"会丢掉最后一次改动。
 */
export async function flushShelfSettings(): Promise<void> {
  if (saveTimer) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }
  const snap = pendingSave;
  pendingSave = null;
  if (snap) await persist(snap);
}

async function persist(s: ShelfSettings): Promise<void> {
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    await invoke('update_settings', { settingName: SETTINGS_KEY, value: toStored(s) });
    log(`[ui:study] 书架设置已保存 ${JSON.stringify(toStored(s))}`);
  } catch (e) {
    // ⚠ 不回滚界面。理由见文件头：设置自己弹回去比没存上更费解。
    //   但必须把原因摆到用户看得见的地方（由调用方 `setStatus` 展示）。
    log(`[ui:study] 书架设置保存失败 ${String(e)}`);
    throw e;
  }
}

/** 测试 / 换用户时清空单例。 */
export function resetShelfSettings(): void {
  current = { ...DEFAULT_SHELF_SETTINGS };
  loaded = false;
  loading = null;
  listeners.clear();
  if (saveTimer) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }
  pendingSave = null;
}
