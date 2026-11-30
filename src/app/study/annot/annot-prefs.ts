// KMP 学习区 · **批注显示偏好**（2026-11-18「圈选永久保留」修复）
//
// ── 这一层管什么 ────────────────────────────────────────────────────────
//   · 屏幕上要不要把**已经圈过的区域**显示出来（也就是「显示圈选」那颗按钮的状态）；
//   · 这份偏好**跨文档、跨会话**记住（存 `settings.json` 的 `study_annot` 一格）。
//
// ── 为什么必须落盘（这是本轮修复的核心）────────────────────────────────
// 2026-11-14 的批 6-③ 把这个开关做成了**只存在内存里**的私有字段：
// 每次打开一本书都回到「隐藏」，于是用户画完圈、松手、切个页、或者明天再开，
// 圈就"不见了" —— 而磁盘上它一条都没丢。用户的结论只能有一个：
// **「圈选没有永久保留」**。
//
// 圈选这个功能的意义就是「圈过的位置永远看得见、点得回去」。
// 一个**默认关、且记不住**的显示开关，等于把它做成了一次性的。
// ⇒ 默认 **开**（master m00649 拍板「1 开」），并且按**人**记（拍板「2 按人」）。
//
// ── 为什么单开一格 `study_annot`（拍板「4 新开一格」）────────────────────
// `study_ink` 记的是"用什么笔写"（手感偏好），这一格记的是"要不要把圈显示出来"
// （看东西的习惯）。混在一起的话，将来任一方加字段都要动同一个归一化函数、
// 同一组后端单测，而它们改坏的后果完全不同（笔盒坏 = 写不出字；
// 显示坏 = 圈看不见 —— 后者正是这次要根治的病）。
//
// ── 为什么存 settings.json 而不是 localStorage ──────────────────────────
// 与笔盒同理：`settings.json` 是已有的唯一跨窗口持久化
// （读走 `get_settings`、写走 `update_settings`，白名单里要加一格）。

import { log } from '../../log';

/** settings.json 里的键名（与 Rust `settings.rs::SETTINGS_WHITELIST` 对应）。 */
const SETTINGS_KEY = 'study_annot';

export interface AnnotPrefs {
  /**
   * 是否显示已存的圈选痕迹。
   *
   * 它同时管两件事（少一件都会露馅）：
   *   · 画不画 —— 关掉时手写层跳过所有 `lassos`，屏幕上只有原文；
   *   · 点不点得到 —— 关掉时 `hitRegionAt()` 直接返回 `null`
   *     （屏幕上没有圈却点出「打开/删除」菜单，比不隐藏更让人摸不着头脑）。
   */
  showRegions: boolean;
}

/**
 * 出厂默认：**显示**。
 *
 * ⚠ 这不是审美选择。默认 `false` 正是「圈画完就消失 / 明天打开又消失」的直接原因；
 * 反过来，默认 `true` 的最坏后果只是"用户看到自己画过的圈"——那是他本来就想要的东西。
 */
export const DEFAULT_ANNOT_PREFS: AnnotPrefs = {
  showRegions: true,
};

/**
 * 把磁盘上读到的任意东西收敛成一份合法偏好。
 *
 * 纪律与 `ink-prefs.ts::fromStored` 一致：**任何一格坏了只回落该格**。
 * 这份数据是纯显示偏好，最坏后果应该是"圈按出厂默认显示"，而不是"阅读页打不开"。
 *
 * ⚠ 认不出的值一律回落 `true`（显示），不是 `false`：
 * 圈**看不见**就是这次要根治的病，所以往"看得见"那一侧兜 ——
 * 万一用户手改坏了 settings.json，结果应该是"圈还在"，而不是"圈又消失了"。
 */
export function fromStored(raw: unknown): AnnotPrefs {
  const o = (raw ?? {}) as Record<string, unknown>;
  return {
    showRegions: typeof o.showRegions === 'boolean' ? o.showRegions : DEFAULT_ANNOT_PREFS.showRegions,
  };
}

// ── 模块级单例（同 `ink-prefs.ts`：一份内存态 + 订阅广播）─────────────

let current: AnnotPrefs = { ...DEFAULT_ANNOT_PREFS };
let loaded = false;
let loading: Promise<void> | null = null;
let persistTimer: number | null = null;
const listeners = new Set<(p: AnnotPrefs) => void>();

function emit(): void {
  for (const fn of listeners) {
    try {
      fn(current);
    } catch (e) {
      log(`[ui:annot] 批注显示偏好订阅者抛错（已忽略，不影响其他订阅者）${String(e)}`);
    }
  }
}

/** 读当前偏好（同步，永远有值）。 */
export function annotPrefs(): AnnotPrefs {
  return current;
}

/**
 * 订阅偏好变化。**调用方必须在 unmount 退订**（返回的函数）。
 *
 * 不退订的后果不是崩溃，而是"关掉的阅读页仍然在改已卸载的 DOM"。
 */
export function subscribeAnnotPrefs(fn: (p: AnnotPrefs) => void): () => void {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}

/**
 * 从 settings.json 读一次（失败不抛，回落默认并记日志）。
 *
 * ⚠ 阅读页**必须在建手写层之前** await 它（`Reader.renderDoc` 里已接线）。
 *   先建层再读偏好的话，新层会先按默认画一遍、读到偏好后再改一遍 ⇒
 *   屏幕上的圈"闪一下"。本轮的目标是零屏闪。
 */
export async function loadAnnotPrefs(force = false): Promise<void> {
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
      // 读不到就用默认（显示）—— 圈绝不能因为设置文件读不出来而消失。
      log(`[ui:annot] 批注显示偏好读取失败，按默认（显示圈）处理：${String(e)}`);
      current = { ...DEFAULT_ANNOT_PREFS };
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
  // 250ms 合并：连点按钮不会连发好几次，没必要每次都写盘。
  persistTimer = window.setTimeout(() => {
    persistTimer = null;
    void (async () => {
      try {
        const { invoke } = await import('@tauri-apps/api/core');
        await invoke('update_settings', { settingName: SETTINGS_KEY, value: current });
      } catch (e) {
        // ⚠ 写失败**不回滚界面**：用户刚按的开关要留着，否则他会以为点错了。
        //   代价是这次修改在下次启动后丢失 —— 那也比"点了没反应"好。
        log(`[ui:annot] 批注显示偏好写盘失败（本次修改重启后会丢）：${String(e)}`);
      }
    })();
  }, 250);
}

/**
 * 改偏好：**内存立即生效 + 广播**，写盘合并到 250ms 后。
 *
 * 为什么不先写盘再改界面：写盘是异步的，等它回来再改界面会让按钮有"卡一下"的手感。
 */
export function setAnnotPrefs(patch: Partial<AnnotPrefs>): void {
  current = fromStored({ ...current, ...patch });
  emit();
  persist();
}

/** 立刻把挂起的写盘落下去（切页面/卸载时调用）。 */
export function flushAnnotPrefs(): void {
  if (persistTimer === null) return;
  window.clearTimeout(persistTimer);
  persistTimer = null;
  void (async () => {
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      await invoke('update_settings', { settingName: SETTINGS_KEY, value: current });
    } catch (e) {
      log(`[ui:annot] 批注显示偏好落盘失败：${String(e)}`);
    }
  })();
}

/** 恢复默认（设置页「恢复默认」按钮用）。 */
export function resetAnnotPrefs(): void {
  current = { ...DEFAULT_ANNOT_PREFS };
  emit();
  persist();
}
