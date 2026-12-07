// KMP 学习区 · 回收站状态仓（2026-11-13 · · 第 1 批 A）
//
// ── 这一层为什么存在 ────────────────────────────────────────────────
// `ipc.ts` 只是薄封装。回收站这边要管三件"时机"相关的事：
//   ① 设置页「维护」区一展开就要一份清单 —— 同一时刻可能有别人也在拉
//      （刷新按钮连点），并发要合并成一个请求。
//   ② 恢复/彻底删/清空之后，**清单、体积、书架**三处都会变，
//      散在各个按钮里各刷各的必然漏一个。全部收在这一层。
//   ③ 1 GB 提醒要有统一口径 —— 判断"该不该提醒"只能有一处实现。
//
// ── 为什么没有"自动清理" ─────────────────────────────────────────────
// master 2026-11-13 拍板「永不自动删，只在超过 1 GB 时提醒」。
// 所以本文件**没有**任何定时器、没有启动时清理、没有"删太旧的"。
// 想加的人请先读 `src-tauri/src/study/trash.rs` 文件头三条不许越的线。

import type { TrashEntry } from "../types";
import {
  studyTrashEmpty,
  studyTrashList,
  studyTrashPurge,
  studyTrashRestore,
  studyTrashSize,
} from "./ipc";
import { t } from '../locale';

/** 提醒阈值：超过这个体积，设置页显示一句「回收站有点大了」。**只提醒，不删**。 */
export const TRASH_WARN_BYTES = 1024 * 1024 * 1024; // 1 GB

/** 本会话缓存的清单。`null` = 还没拉过。 */
let cache: TrashEntry[] | null = null;
/** 正在飞的那次拉取（并发进入的人共用它）。 */
let inflight: Promise<TrashEntry[]> | null = null;

/**
 * 拉一次回收站清单（带缓存与并发合并）。
 *
 * `force` = 无视缓存重新拉（恢复/彻底删/清空之后必须传 `true`，
 * 否则界面还画着刚被删掉的那条）。
 */
export function loadTrash(force = false): Promise<TrashEntry[]> {
  if (!force && cache) {
    return Promise.resolve(cache);
  }
  if (inflight) {
    return inflight;
  }
  inflight = studyTrashList()
    .then((list) => {
      cache = list;
      return list;
    })
    .catch((e) => {
      // ⚠ 拉不到**不许**伪造一份空清单：界面会显示"回收站是空的"，
      //   而真相是"读失败"。空只作为降级显示，由调用方自己决定怎么提示。
      cache = null;
      throw e;
    })
    .finally(() => {
      inflight = null;
    });
  return inflight;
}

/** 把缓存改成"空回收站"（后端报错时调用方想降级渲染时用）。 */
export function trashOrEmpty(): TrashEntry[] {
  return cache ?? [];
}

/** 回收站里现在有几条（`null` = 还没拉过）。 */
export function trashCount(): number | null {
  return cache ? cache.length : null;
}

/** 回收站现在占多少字节（`null` = 还没拉过）。走了清单缓存，不额外问后端。 */
export function trashBytes(): number | null {
  if (!cache) {
    return null;
  }
  return cache.reduce((n, e) => n + (Number.isFinite(e.bytes) ? e.bytes : 0), 0);
}

/**
 * 该不该提醒"回收站有点大了"。
 *
 * 三态而不是布尔：`null` = 还没拉过清单，**不许**当成"没超"（那会让
 * 用户在真的超了的时候看不到提醒）。调用方要把 `null` 当"暂时不知道"处理。
 */
export function shouldWarnTrash(): boolean | null {
  const b = trashBytes();
  if (b === null) {
    return null;
  }
  return b > TRASH_WARN_BYTES;
}

/** 后端报的回收站总体积（设置页首次进来时对一次，防止缓存与实际不符）。 */
export async function refreshTrashSize(): Promise<number> {
  return studyTrashSize();
}

/**
 * 恢复一条。成功时**顺手更新缓存**（把这条摘掉），调用方不用再 `loadTrash(true)`。
 *
 * 返回值里 `renamed` / `shelfRestored` 都要如实告诉用户：
 *   - `renamed: true` ⇒ 原位置有同名文件，恢复成了「原名 (恢复的)」
 *   - `shelfRestored: false` ⇒ 这本书本来就没什么可还的（没分过组、没读过）
 */
export async function restoreFromTrash(id: string): Promise<{
  path: string;
  renamed: boolean;
  shelfRestored: boolean;
}> {
  const out = await studyTrashRestore(id);
  if (cache) {
    cache = cache.filter((e) => e.id !== id);
  }
  return out;
}

/** 彻底删除一条（**不可恢复**）。成功时顺手从缓存里摘掉。 */
export async function purgeFromTrash(id: string): Promise<number> {
  const freed = await studyTrashPurge(id);
  if (cache) {
    cache = cache.filter((e) => e.id !== id);
  }
  return freed;
}

/** 清空回收站（**不可恢复**）。 */
export async function emptyTrash(): Promise<{ count: number; freedBytes: number }> {
  const out = await studyTrashEmpty();
  cache = [];
  return out;
}

/** 清空本会话缓存（测试/切库用）。 */
export function resetTrashCache(): void {
  cache = null;
  inflight = null;
}

/**
 * 把字节数说成人话（`1.2 GB` / `345 MB` / `12 KB`）。
 *
 * 为什么不用 `toFixed(1)` 一刀切：几百字节的东西显示成 `0.0 KB` 看着像坏了。
 */
export function humanBytes(n: number): string {
  if (!Number.isFinite(n) || n < 0) {
    return "—";
  }
  if (n < 1024) {
    return `${Math.round(n)} B`;
  }
  const kb = n / 1024;
  if (kb < 1024) {
    return `${Math.round(kb)} KB`;
  }
  const mb = kb / 1024;
  if (mb < 1024) {
    return `${mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB`;
  }
  const gb = mb / 1024;
  return `${gb.toFixed(2)} GB`;
}

/**
 * 把删除时间说成人话（`今天 14:03` / `昨天 09:12` / `3 天前` / `2026-10-08`）。
 *
 * 为什么不用 `toLocaleString()`：那个输出随系统语言变，截图对不上。
 */
export function humanWhen(ms: number, now = Date.now()): string {
  if (!Number.isFinite(ms) || ms <= 0) {
    return "—";
  }
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) {
    return "—";
  }
  const pad = (v: number) => String(v).padStart(2, "0");
  const hm = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  const a = new Date(now);
  const sameDay =
    a.getFullYear() === d.getFullYear() &&
    a.getMonth() === d.getMonth() &&
    a.getDate() === d.getDate();
  if (sameDay) {
    return t('trashstore.humanWhen.01', { hm: hm });
  }
  const y = new Date(now - 24 * 60 * 60 * 1000);
  const isYesterday =
    y.getFullYear() === d.getFullYear() &&
    y.getMonth() === d.getMonth() &&
    y.getDate() === d.getDate();
  if (isYesterday) {
    return t('trashstore.humanWhen.02', { hm: hm });
  }
  const days = Math.floor((now - ms) / (24 * 60 * 60 * 1000));
  if (days >= 2 && days <= 6) {
    return t('trashstore.humanWhen.03', { days: days });
  }
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}
