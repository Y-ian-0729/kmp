// KMP 学习区 · 书架状态仓（2026-11-11 · B1）
//
// ── 这一层为什么存在 ────────────────────────────────────────────────
// `ipc.ts` 只是薄封装（一命令一函数，不管时机）。书架有三件事需要"时机"：
//   ① 阅读进度是**滚动事件**驱动的 —— 每滚一下调一次 invoke 会把 IPC 打满，
//      必须**合并写**（200 ms 一次，滚动停下立刻补一次）。
//   ② 读操作会被多处同时发起（列表页首次进来、阅读页返回、分组建完）——
//      并发拉取要合并成一个请求。
//   ③ 后端那份 json 是**单一真相**，前端不能各页各存一份 ——
//      否则「阅读页写了进度、列表页还是旧数字」。
//
// ── 为什么不放 localStorage ─────────────────────────────────────────
// 分组/进度是**用户数据**（换了库、清了浏览器缓存也该在），
// 且要跟 `study-shelf.json` 一致。localStorage 只适合纯显示偏好
// （见 `Settings.ts` 里那句「档位存在 localStorage（不走 settings.json）」）。
// 显示偏好（怎么排序、卡片多大）走 `settings.json` 的 `study_shelf` 键。

import type { ReadingPos, ShelfData } from "../types";
import { log } from "../log";
import {
  studyDocGroupCreate,
  studyDocGroupDelete,
  studyDocGroupOrder,
  studyDocGroupRename,
  studyDocShelfGet,
  studyDocMove,
  // 2026-11-14 批 5-B：标签
  studyDocTagsAll,
  studyDocTagsSet,
  studyDocReadPos,
  studyDocReadPosGet,
} from "./ipc";

/** 进度合并写的间隔（ms）。 */
const FLUSH_MS = 200;

/**
 * 一份还没写出去的阅读位置。
 *
 * 2026-11-13（L2）起多了五个可选字段：页内偏移 / 段落锚点 / 缩放 / 工具 / 笔色。
 * 它们是**可选的**：只有页码的文档（PDF/Word/幻灯片）不用填，
 * 没有页码的文档（md/网页/纯文本/电子书）靠 `offset` + `anchor` 定位。
 */
interface PendingPos {
  page: number;
  farthest: number;
  offset?: number;
  anchor?: string;
  zoom?: number;
  tool?: string;
  inkColor?: string;
}

/** 已排好的合并写定时器。 */
interface FlushTimer {
  id: ReturnType<typeof setTimeout> | null;
}

// 本会话缓存的整份书架。`null` = 还没拉过。
let cache: ShelfData | null = null;
// 正在飞的那次拉取（并发进入的人共用它，不许重复调用后端）。
let inflight: Promise<ShelfData> | null = null;

// 每个 docKey 一条待写记录；同一本书连滚 20 下只写最后一次。
const pending = new Map<string, PendingPos>();
const timers = new Map<string, FlushTimer>();

/**
 * 拉一次书架（带缓存与并发合并）。
 *
 * `force` = 无视缓存重新拉（分组建完、删完这种"刚刚变过"的场景用）。
 */
export function loadShelf(force = false): Promise<ShelfData> {
  if (!force && cache) {
    return Promise.resolve(cache);
  }
  if (inflight) {
    return inflight;
  }
  inflight = studyDocShelfGet()
    .then((d) => {
      cache = d;
      return d;
    })
    .catch((e) => {
      // ⚠ 拉不到**不许**伪造一份空的：界面会显示"你一个分组都没有"，
      //   而真相是"读失败"。空只作为**降级显示**用，且由调用方自己决定怎么提示。
      cache = null;
      throw e;
    })
    .finally(() => {
      inflight = null;
    });
  return inflight;
}

/** 把缓存改成"空书架"（后端报错时调用方想降级渲染时用）。 */
export function shelfOrEmpty(): ShelfData {
  return cache ?? { schema: 1, groups: [], entries: {} };
}

/**
 * 取一本书的完整路条（打开阅读页时调一次，**异步**）。
 *
 * ★ 2026-11-13（1-B）：这里**取代**了原来的 `readPosOf`（同步、只返回页码）。
 * 为什么不留着它当"快路径"：留着就会有两套读位置的口径，而其中一套
 * （只认页码）对 md/网页/纯文本/电子书**恒为 0** —— 谁不小心用了它，
 * 症状就是"这几类文档又开始记不住位置"，且 tsc 全绿、看不出问题。
 * 少一个入口，就少一次这种回归。
 *
 * 拉不到**不抛错**、返回 `null`：位置记不住不该让用户打不开书。
 * 调用方拿到 `null` 就当"这本书没有路条"，从头开始看。
 */
export async function readPosFull(docPath: string): Promise<ReadingPos | null> {
  if (!docPath) {
    return null;
  }
  try {
    return await studyDocReadPosGet(docPath);
  } catch (e) {
    console.warn("[ui:shelf] 读取完整路条失败，按无记录处理", docPath, e);
    log(`[ui:shelf] 读取完整路条失败 ${docPath} ${String(e)}`);
    return null;
  }
}

/** 造一个新分组的本地壳（后端返回 id 之前先乐观显示用）。 */
export function makeGroup(id: string, name: string) {
  return { id, name };
}

/**
 * 新建分组。成功时**顺手更新缓存**，调用方不用再 `loadShelf(true)`。
 */
export async function createGroup(name: string): Promise<string> {
  const id = await studyDocGroupCreate(name);
  if (cache) {
    cache = { ...cache, groups: [...cache.groups, makeGroup(id, name.trim())] };
  }
  return id;
}

/** 分组改名（同步改缓存里的名字）。 */
export async function renameGroup(groupId: string, name: string): Promise<void> {
  await studyDocGroupRename(groupId, name);
  if (cache) {
    cache = {
      ...cache,
      groups: cache.groups.map((g) =>
        g.id === groupId ? { ...g, name: name.trim() } : g,
      ),
    };
  }
}

/**
 * 删除分组。返回退回未分组的书数（**书不会被删**）。
 *
 * 缓存里同步做两件事：删分组、把指向它的 entry 的 `groupId` 置 `null`，
 * 否则界面会出现"书还挂在一个已不存在的分组上"。
 */
export async function deleteGroup(groupId: string): Promise<number> {
  const moved = await studyDocGroupDelete(groupId);
  if (cache) {
    const entries: ShelfData["entries"] = {};
    for (const [k, e] of Object.entries(cache.entries)) {
      entries[k] = e.groupId === groupId ? { ...e, groupId: null } : e;
    }
    cache = {
      ...cache,
      groups: cache.groups.filter((g) => g.id !== groupId),
      entries,
    };
  }
  return moved;
}

/**
 * 重排分组。**乐观更新**：先改缓存（界面立刻动），再发请求；失败则回滚。
 *
 * 拖动排序必须乐观 —— 等一次 IPC 往返（几十 ms）才动，手感是"拖完停一下才跳过去"。
 */
export async function orderGroups(ids: string[]): Promise<void> {
  const before = cache;
  if (cache) {
    const byId = new Map(cache.groups.map((g) => [g.id, g]));
    const next = ids.map((id) => byId.get(id)).filter(Boolean) as ShelfData["groups"];
    // 没被提到的分组按原顺序接在后面（与后端契约一致）
    for (const g of cache.groups) {
      if (!ids.includes(g.id)) next.push(g);
    }
    cache = { ...cache, groups: next };
  }
  try {
    await studyDocGroupOrder(ids);
  } catch (e) {
    cache = before;
    throw e;
  }
}

/**
 * 把书移到某分组（`null` = 未分组）。
 *
 * ⚠ 参数是**路径**不是文档键（2026-11-13 改的口径，见 `ipc.ts::studyDocMove`）。
 * 因此这里**不再顺手改缓存**：缓存 `entries` 是按文档键存的，拿路径查不到；
 * 以前那种"改缓存然后再靠界面刷新"的写法在换口径之后会静默不改任何东西。
 * 调用方（`Study.ts::moveDocTo`）本来就会 `reloadShelf()` 重拉一次，以服务端为准。
 */
export async function moveDoc(docPath: string, groupId: string | null): Promise<void> {
  await studyDocMove(docPath, groupId);
}

/**
 * **整个换掉一本书的标签**（2026-11-14 批 5-B），返回后端收口之后的那份。
 *
 * 参数是**路径**不是文档键（与 `moveDoc` 同一个口径）。
 * 这里同样**不改缓存**：缓存按文档键存，拿路径查不到 ——
 * 调用方拿到返回值后自己走 `loadShelf(true)` 重拉，以服务端为准。
 *
 * 为什么返回值必须传回去：后端会丢空标签、去重、截断超长标签。
 * 前端如果拿"用户输的那份"重画，界面就会显示一个存档里并不存在的标签。
 */
export async function setDocTags(docPath: string, tags: string[]): Promise<string[]> {
  return studyDocTagsSet(docPath, tags);
}

/**
 * 全局标签清单（`[标签, 用得几本]`，后端已按次数降序 + 名字升序排好）。
 *
 * 拉不到时**抛出去**而不是折成空数组：空数组在界面上显示为「还没有标签」，
 * 而真相是"读失败了" —— 这两件事必须让用户分得清（同 `loadBookmarks` 的纪律）。
 */
export async function loadAllTags(): Promise<[string, number][]> {
  return studyDocTagsAll();
}

/**
 * 记一次阅读位置（**合并写**）。
 *
 * 滚动事件里调它，200 ms 内多次只发一次；`flushDocPos` 可以立刻补发。
 * `farthest` 传"本次会话读到过的最远页"，后端会与已存值取 max。
 *
 * L2 的五个字段是可选的：只有页码的文档不传；没有页码的文档靠
 * `offset`（比例）+ `anchor`（段落原文）定位。**同一份文档连续调用时，
 * 新值覆盖旧值，但"没传"不等于"清空"** —— 前端某次算不出锚点时不传即可，
 * 不许顺手把之前存的好锚点擦掉。
 */
export function noteReadPos(
  docPath: string,
  page: number,
  farthest: number,
  extra: {
    offset?: number;
    anchor?: string;
    zoom?: number;
    tool?: string;
    inkColor?: string;
  } = {},
): void {
  if (!docPath) {
    return;
  }
  const prev = pending.get(docPath);
  pending.set(docPath, {
    page,
    farthest: Math.max(farthest, prev?.farthest ?? 0, page),
    // 没传的字段沿用上一次待写的值；上一次也没有就留空（后端理解成"不改"）
    offset: extra.offset ?? prev?.offset,
    anchor: extra.anchor || prev?.anchor,
    zoom: extra.zoom ?? prev?.zoom,
    tool: extra.tool ?? prev?.tool,
    inkColor: extra.inkColor ?? prev?.inkColor,
  });
  const t = timers.get(docPath);
  if (t?.id != null) {
    return;
  }
  const slot: FlushTimer = { id: null };
  slot.id = setTimeout(() => {
    slot.id = null;
    timers.delete(docPath);
    void flushDocPos(docPath);
  }, FLUSH_MS);
  timers.set(docPath, slot);
}

/**
 * 立刻把某本书的待写位置发出去（退出阅读页、切路由、关窗前都要调）。
 *
 * 返回的 Promise 在**网络请求完成**后才落地 —— 调用方 `await` 它，
 * 才能保证"关掉阅读页时进度真的存住了"。
 */
export async function flushDocPos(docPath: string): Promise<void> {
  const t = timers.get(docPath);
  if (t?.id != null) {
    clearTimeout(t.id);
  }
  timers.delete(docPath);
  const p = pending.get(docPath);
  if (!p) {
    return;
  }
  pending.delete(docPath);
  try {
    await studyDocReadPos(docPath, p.page, p.farthest, {
      offset: p.offset,
      anchor: p.anchor,
      zoom: p.zoom,
      tool: p.tool,
      inkColor: p.inkColor,
    });
    // 这里**故意不更新 `cache.entries`**：缓存的键是文档标识，而手里只有路径。
    // 以前是拿路径当键往缓存里塞一条 —— 写进一个永远不会被读到的位置，
    // 看起来"成功了"，实际什么都没生效。位置记忆的读取走 `readPosFull`
    // （直连后端），列表页的进度由它自己重拉时刷新，不需要这条假更新。
  } catch (e) {
    // 写失败**不重试**、不弹窗：进度是"锦上添花"，一次失败不该打断阅读。
    // 但失败必须**进程序日志**，否则会像 2026-11-13 那样坏了几周没人发现：
    // 当时只 warn 一句、界面上一切正常，后端其实一次都没收到过。
    console.warn("[ui:shelf] 阅读位置写失败", docPath, e);
    log(`[ui:shelf] 阅读位置写失败 ${docPath} ${String(e)}`);
  }
}

/** 把所有待写的都发出去（关窗/离开学习区时用）。 */
export async function flushAll(): Promise<void> {
  const keys = [...pending.keys()];
  await Promise.all(keys.map((k) => flushDocPos(k)));
}

/** 清空本会话缓存（测试/切库用）。 */
export function resetShelfCache(): void {
  cache = null;
  inflight = null;
  for (const t of timers.values()) {
    if (t.id != null) {
      clearTimeout(t.id);
    }
  }
  timers.clear();
  pending.clear();
}
