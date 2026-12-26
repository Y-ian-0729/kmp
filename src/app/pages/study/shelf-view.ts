// KMP 学习区 · 书架视图层
//
// ── 这个文件负责什么 ──────────────────────────────────────────────
// 「把一堆 StudyDocEntry + 一份 ShelfData 画成书架」这件事本身。
// 它**不碰 IPC**（数据来自调用方），也**不碰路由**（点开一本由调用方决定），
// 因此可以脱离 Tauri 单独跑 —— 这是能给它写测试的前提。
//
// 分层理由：`pages/Study.ts` 已经 661 行，再往里塞分组、拖拽、批量选择、
// 覆盖封面这套东西会变成 2000 行的怪兽，而它本来只管「导入 / 打开」两条流程。
//
// ── 为什么分组是「用户自建」而不是学科 ────────────────────────────
// 学科（`kmp_judge::domains`）是判读结果，白名单三位代号，用户改不了；
// 书架要的是**用户自己的收纳方式**（「这学期的」「待看的」），两者不是一回事。
// 书架分组存在 `study-shelf.json`（Rust 侧 `study::shelf`），键是内容哈希。
//
// ── 阅读状态为什么分「未开始 / 在读 / 已读完」而不是「加工完成」 ──
// 「加工完成」（位图做全）是**机器视角**，用户关心的是「我读到哪了」。
// 加工状态降级成封面角标（可读 / 未加工 / 失败），筛选条只管阅读状态。
//
// ── 排序里为什么「最后阅读时间」单独处理空值 ──────────────────────
// 没读过的书 `lastReadAt = 0`。若直接参与比较，倒序时它们会排到**最前面**，
// 书架打开后满屏都是没碰过的书 —— 恰好是用户最不想要的那个顺序。
// 所以空值恒排最后，不随升降序翻转。

import { createIcon } from '../../icons';
import type { ShelfData, ShelfEntry, ShelfGroup, StudyDocEntry } from '../../types';
// 守卫样式随本模块走（与 `CardDetail.ts` / `floating-card.ts` 同一惯例）：
// 谁渲染这套 DOM，谁负责把它的规则带进来。
import './shelf.css';
import { currentLocale, t } from '../../locale';

export type SortMode = 'added' | 'read' | 'name' | 'size' | 'pages';
export type SortDir = 'desc' | 'asc';
export type CardSize = 's' | 'm' | 'l';
export type CoverMode = 'auto' | 'first' | 'custom';
export type ProgressStyle = 'pages' | 'percent' | 'off';
export type GroupMode = 'group' | 'none';
export type ReadState = 'unread' | 'reading' | 'done';

/**
 * 书架筛选条上的档位。
 *
 * ⚠ 只筛**阅读状态**，不筛加工状态（原型的 `#segStatus` 五档里那个「失败」档
 *   在 v4 被用户砍掉了，失败的信号只剩封面上的红角标）。
 *   `failed` 保留在枚举里是为了让「只看失败的」以后能加回来时不改结构。
 */
export type ShelfFilter = 'all' | 'reading' | 'done' | 'unread' | 'failed';

// ⚠ 必须是**函数**而不是模块级常量：模块级常量在 import 那一刻求值，
// 那时 loadLocale() 还没跑完，	() 只能拿到中文 —— 界面已是英文、
// 筛选条还写着「全部」。（与 Settings.ts 的 searchPrivacyNotice() 同一原因。）
export function shelfFilterLabel(f: ShelfFilter): string {
  switch (f) {
    case 'all':
      return t('shelf.SHELF_FILTER_LABEL.01');
    case 'reading':
      return t('shelf.SHELF_FILTER_LABEL.02');
    case 'done':
      return t('shelf.SHELF_FILTER_LABEL.03');
    case 'unread':
      return t('shelf.SHELF_FILTER_LABEL.04');
    case 'failed':
      return t('shelf.SHELF_FILTER_LABEL.05');
  }
}

/** 书架的显示偏好。持久化由调用方负责（settings.json 的 `study_shelf` 键）。 */
export interface ShelfSettings {
  group: GroupMode;
  sort: SortMode;
  dir: SortDir;
  size: CardSize;
  cover: CoverMode;
  progress: ProgressStyle;
  showBuiltin: boolean;
  showPages: boolean;
}

export { DEFAULT_SHELF_SETTINGS } from '../../study/shelf-prefs';

// 2026-11-19：`formatShortName`（格式短名，如「纯文本」）与 `humanSize`（「3.2 KB」）
// 在这张卡上**已经不需要了** —— 方案 B 把格式角标和大小行一起去掉（master
// 「我想要简单一点，现在过于繁琐了」）。两者全文已无调用方，随本次一起删；
// 将来别处要显示大小时从 `study/format-meta.ts` 那一族里取，别在这儿复活。

/** 相对时间；`0` 表示「从未」—— 调用方自己决定要不要显示这行字。 */
export function relativeTime(ms: number, now = Date.now()): string {
  if (!ms) return '';
  const diff = now - ms;
  if (diff < 0) return t('shelf.relativeTime.01');
  const min = Math.floor(diff / 60000);
  if (min < 1) return t('shelf.relativeTime.02');
  if (min < 60) return t('shelf.relativeTime.03', { min: min });
  const hour = Math.floor(min / 60);
  if (hour < 24) return t('shelf.relativeTime.04', { hour: hour });
  const day = Math.floor(hour / 24);
  if (day < 30) return t('shelf.relativeTime.05', { day: day });
  const month = Math.floor(day / 30);
  if (month < 12) return t('shelf.relativeTime.06', { month: month });
  return t('shelf.relativeTime.07', { p1: Math.floor(month / 12) });
}

/**
 * 加工状态 —— **机器视角**：这本书的位图做全了没有。
 *
 * ⚠ 与阅读状态分开是刻意的。合成一个枚举会得到「加工完成」这种
 *   用户根本不关心的档位，而用户要的「已读完」反而没地方放。
 */
export function processState(d: StudyDocEntry): 'ready' | 'processing' | 'failed' | 'waiting' {
  // 非 PDF 走当场渲染，没有"预处理"这回事，永远算就绪。
  if (d.format !== 'pdf') return 'ready';
  if (d.totalPages > 0 && d.pagesCached >= d.totalPages) return 'ready';
  if (d.pagesCached > 0) return 'processing';
  // totalPages === 0 且没有缓存页：从没开始过（而不是失败）。
  // 真正的"失败"由任务总线单独喂进来（`failedKeys`），不在这里猜。
  return 'waiting';
}

/** 阅读状态 —— **用户视角**：我读到哪了。 */
export function readState(d: StudyDocEntry): ReadState {
  if (d.totalPages > 0 && d.readPages >= d.totalPages) return 'done';
  if (d.readPages > 0 || d.lastReadAt > 0) return 'reading';
  return 'unread';
}

/** 同 shelfFilterLabel：函数而不是常量，理由见上。 */
export function readStateLabel(st: ReadState): string {
  switch (st) {
    case 'unread':
      return t('shelf.READ_STATE_LABEL.01');
    case 'reading':
      return t('shelf.READ_STATE_LABEL.02');
    case 'done':
      return t('shelf.READ_STATE_LABEL.03');
  }
}

/** 进度条的正文（视设置显示页数或百分比）。 */
export function progressText(d: StudyDocEntry, style: ProgressStyle): string {
  if (style === 'off') return '';
  if (style === 'percent') return `${d.readPercent}%`;
  if (d.totalPages > 0) return t('shelf.progressText.01', { readPages: d.readPages, totalPages: d.totalPages });
  return d.readPages > 0 ? t('shelf.progressText.02', { readPages: d.readPages }) : '';
}

/**
 * 封面底部那一行（原型 `readLabel`）：拆成左右两段。
 *
 * 原型是 `<em>读到</em><b>231 / 699 页</b>` 两个节点、`space-between` 顶到两头，
 * 左边是状态词、右边是数字。之前把它拼成一整句塞进一个节点，图里就成了
 * 「读到 231 / 699 页」挤在一起——两段式才是原型的样子。
 */
export interface ReadingLabel {
  /** 左边那个词：「读到」/「已读完」。没有就返回空串（只画进度条）。 */
  label: string;
  /** 右边的数字：「231 / 699 页」或「38%」。 */
  text: string;
  /** 0..100，用来定进度条宽度。 */
  pct: number | null;
  done: boolean;
}

export function readLabel(d: StudyDocEntry, style: ProgressStyle): ReadingLabel {
  const done = readState(d) === 'done';
  const pct = d.totalPages > 0 ? Math.round((d.readPages / d.totalPages) * 100) : d.readPercent;
  const text =
    style === 'percent'
      ? `${Math.round(pct)}%`
      : d.totalPages > 0
        ? t('shelf.text.01', { readPages: d.readPages, totalPages: d.totalPages })
        : d.readPages > 0
          ? t('shelf.text.02', { readPages: d.readPages })
          : '';
  return { label: done ? t('shelf.readLabel.01') : t('shelf.readLabel.02'), text: style === 'off' ? '' : text, pct, done };
}

/**
 * 排序。
 *
 * ⚠ 「最后阅读时间」的空值处理见文件头注释：空值恒排最后，不受 `dir` 影响。
 * ⚠ 其余模式都用 `name` 作为**最终并列打破规则**，否则同大小/同页数的书
 *   每次排序后顺序都可能抖动（`Array.prototype.sort` 在 V8 上虽然稳定，
 *   但数据一换就不可能同序），用户会以为"排序没生效"。
 */
export function sortDocs(docs: StudyDocEntry[], mode: SortMode, dir: SortDir): StudyDocEntry[] {
  const sign = dir === 'asc' ? 1 : -1;
  // 排序顺序跟**当前界面语言**，不写死中文拼音序：
  // 德语要 'de' 才会把 ä 排成 a，不给就落成码位序（ä 跑到 z 后面）。
  const byName = (a: StudyDocEntry, b: StudyDocEntry) => a.name.localeCompare(b.name, currentLocale());
  const list = docs.slice();
  list.sort((a, b) => {
    if (mode === 'read') {
      const an = a.lastReadAt > 0 ? 1 : 0;
      const bn = b.lastReadAt > 0 ? 1 : 0;
      // 读过的排在没读过的前面（与升降序无关）
      if (an !== bn) return bn - an;
      if (an === 0 && bn === 0) return byName(a, b);
      if (a.lastReadAt !== b.lastReadAt) return (a.lastReadAt - b.lastReadAt) * sign;
      return byName(a, b);
    }
    let r = 0;
    if (mode === 'name') r = byName(a, b) * sign;
    else if (mode === 'size') r = (a.bytes - b.bytes) * sign;
    else if (mode === 'pages') r = (a.totalPages - b.totalPages) * sign;
    else r = (a.createdAt - b.createdAt) * sign;
    return r !== 0 ? r : byName(a, b);
  });
  return list;
}

/** 一个书架分组（渲染用）：`null` 的 `group` 表示「未分组」那一桶。 */
export interface ShelfBucket {
  key: string;
  name: string;
  group: ShelfGroup | null;
  docs: StudyDocEntry[];
}

/**
 * 把文档分到桶里。
 *
 * ⚠ 空分组**也要出桶**：否则"新建了分组却看不到它"（要等拖进来第一本书才出现），
 *   用户根本没处把书拖过去 —— 死循环。
 * ⚠ 「未分组」桶**只在有书时**出现：没拖过分组的用户不该看到一个空桶。
 */
export function bucketDocs(
  docs: StudyDocEntry[],
  shelf: ShelfData | null,
  mode: GroupMode,
): ShelfBucket[] {
  if (mode === 'none') {
    return docs.length > 0 ? [{ key: 'all', name: '', group: null, docs }] : [];
  }
  const groups = shelf?.groups ?? [];
  const byId = new Map<string, ShelfBucket>();
  const buckets: ShelfBucket[] = groups.map((g) => {
    const b: ShelfBucket = { key: g.id, name: g.name, group: g, docs: [] };
    byId.set(g.id, b);
    return b;
  });
  const loose: ShelfBucket = { key: 'none', name: t('shelf.loose.01'), group: null, docs: [] };
  for (const d of docs) {
    // ⚠ 必须用 `docKey` 查，不能用 `path`（2026-11-13 修的真 bug）：
    //   登记簿 `ShelfData.entries` 的键是文档标识（sha1 十六进制串），
    //   不是路径。以前这里写的是 `shelf?.entries[d.path]` ⇒ 永远 undefined
    //   ⇒ 书永远显示在「未分组」，拖进分组也当没拖（从书架 v4 起就是坏的）。
    const gid = entryOf(d, shelf)?.groupId ?? null;
    const b = gid ? byId.get(gid) : undefined;
    if (b) b.docs.push(d);
    else loose.docs.push(d);
  }
  if (loose.docs.length > 0) buckets.push(loose);
  return buckets;
}

/** 书架视图需要的全部回调。全部可选 —— 没接的按钮不渲染（而不是点了没反应）。 */
export interface ShelfViewHooks {
  onOpen: (d: StudyDocEntry) => void;
  onCreateGroup: () => void;
  onRenameGroup: (g: ShelfGroup) => void;
  onDeleteGroup: (g: ShelfGroup) => void;
  /** 拖动结束：`toIndex` 是目标分组在列表里的**最终位置**。 */
  onReorderGroups: (ids: string[]) => void;
  onMoveDoc: (docPath: string, groupId: string | null) => void;
  onToggleCollapse: (key: string) => void;
  onUpload: () => void;
  onClearFilters: () => void;
  /** 单本删除（`alsoOffline` 由确认对话框决定，这里传 null 表示还没问）。 */
  onDeleteDoc: (d: StudyDocEntry, alsoOffline: boolean) => void;
  /**
   * 清理离线数据面板的状态（没有就是没打开过）。
   *
   * ⚠ 状态由调用方持有、本模块只负责画 —— 因为"打开面板 -> 拉影响面 -> 重画"
   *   这条链要跨一次 IPC，而视图层不碰 IPC（见文件头的分层说明）。
   */
  /**
   * 卡片操作区下方的**额外内容槽**（可选）。
   *
   * 为什么是插槽而不是回调：清理离线数据的三段式面板必须写在 Study.ts 里
   * （守门测试扫的就是那个文件），而它的样式与位置只有这里知道。
   */
  extraFor?: (d: StudyDocEntry) => HTMLElement | null;

  // ── 多选（B9）──────────────────────────────────────────────────
  //
  // ⚠ 多选态下**点卡片是选中**，不是打开。这个分流必须在视图层做：
  //   视图层才知道现在是不是多选态，而"点了没反应"是最难查的一类 bug ——
  //   原型里 `if (S.bulk) { toggleSelect(d.id); return; }` 就是同一个意思。

  /** 点卡片。多选态下调用方转成"选中/取消选中"。 */
  onToggleSelect?: (d: StudyDocEntry) => void;
  /** 一次选中/取消一整组（组头的小复选框）。 */
  onSelectGroup?: (docs: StudyDocEntry[], select: boolean) => void;

  // ── 加工操作（B10）─────────────────────────────────────────────
  //
  // 原型 `.book__acts` 的三个动作。为什么放在视图层发回调而不是直接调 IPC：
  // 视图层不碰 IPC（文件头的分层纪律），且这三个动作都要先改 `jobPhase`
  // 再重画，状态在调用方手里。

  /** 「补齐离线数据 / 继续加工」：把整本位图做完（幂等 + 排队在 bitmap-job 里）。 */
  onFillBitmaps?: (d: StudyDocEntry) => void;
  /** 「取消制作」：停掉正在跑的批量加工。 */
  onCancelJob?: (d: StudyDocEntry) => void;
  /**
   * 「标签」：打开标签编辑面板（2026-11-14 批 5-B）。
   *
   * 为什么放动作区而不是标签 chip 上：chip 是**显示**（扫书架用），
   * 做成可点的按钮会让用户以为"点标签 = 打开这本书"。
   * 编辑入口放右下角动作区，与「补齐离线数据」同一行，语义清楚。
   */
  onEditTags?: (d: StudyDocEntry) => void;
  /** 内置样例在批量删除时必须被挡掉 —— 由调用方说清"有几本选不了"。 */

  /**
   * 「取首页」封面（2026-11-17）：把这本书第 1 页的缩略图挂到这张 `<img>` 上。
   *
   * ── 为什么是"挂图"而不是"给我一个 data URL" ──────────────────────────
   * 视图层不碰 IPC（文件头的分层纪律），而取图是异步的。若做成"调用方先把
   * 图准备好再整块重画"，每本书的图各到一张就要重画一次书架（28 本 ⇒ 28 次
   * 整块重建），滚动位置和动画都会抖。
   * 传一个 `<img>` 进去，调用方拿到图后直接 `img.src = ...` —— 一次重画都不用。
   *
   * ⚠ 取不到时**必须**调 `onFail(原因)`，由视图层把原因写在封面上。
   *   静默留一张渐变底等于告诉用户"取首页"成功了（本项目最忌讳的）。
   */
  attachCoverImage?: (
    d: StudyDocEntry,
    img: HTMLImageElement,
    onFail: (reason: CoverFailReason) => void,
  ) => void;

  /**
   * 「自定义封面」（2026-11-17 · master「自定义封面要切实实现」）。
   *
   * 与 `attachCoverImage` 分开而不是合并成一个 `attachAnyCover`：
   * 两条路的**数据源完全不同** —— 取首页走 `study_cover_thumb`（缩略图管道），
   * 自定义走 `study_media_data_url`（读 `media` 目录里的那份副本）。
   * 合并会逼视图层判断"现在该走哪条"，而那正是调用方手里才有的信息。
   */
  attachCustomCover?: (
    d: StudyDocEntry,
    img: HTMLImageElement,
    onFail: (reason: CoverFailReason) => void,
  ) => void;

  /**
   * 在封面上右键（或平板长按）时，请调用方弹菜单（2026-11-17）。
   *
   * 视图层**只负责把坐标送出去**：菜单里放什么、点完做什么（选图、清封面、
   * 调 IPC、刷新）全是调用方的事 —— 那才是持有 IPC 与会话状态的一层。
   * 若在这里直接建 `MenuItem[]`，视图层就得 import 掉半个 `ipc.ts`。
   */
  onCoverMenu?: (d: StudyDocEntry, x: number, y: number) => void;

  /**
   * 在书卡上右键（或平板长按）时，请调用方弹菜单（2026-11-17 布局优化）。
   *
   * ── 为什么把「加标签」「清理离线」从卡面挪进这里 ─────────────────────
   * 书架一屏 7 本，每本底下平铺两个按钮 = 一屏 14 个按钮，把书卡撑高 40px，
   * 而且绝大多数时候没人点。这两件事都是**偶尔做一次**的整理动作，
   * 收进右键菜单后卡面只剩「书名 / 大小 / 进度」，扫书架时视线不被按钮打断。
   * 代价：平板上要长按 0.5 秒才发现（与 `card-menu.ts` 同一口径）。
   *
   * ⚠ 与 `onCoverMenu` 分开：封面右键 = 改封面，卡面右键 = 这本"书"的事。
   *   两个菜单挂在不同的 DOM 上，互不抢事件。
   */
  onCardMenu?: (d: StudyDocEntry, x: number, y: number) => void;
}

/**
 * 「取首页」取不到的原因（与后端 `study_cover_thumb` 的 `reason` 一一对应）。
 *
 * 为什么要枚举而不是一个 `string`：这四种情况用户能做的事完全不同 ——
 * 「还没加工」该去点补齐，「文件不在了」该重新导入，「图读不出来」该重做，
 * 合成一句"取不到"就等于不告诉原因。
 */
export type CoverFailReason = 'doc_missing' | 'no_page' | 'read_failed' | 'decode_failed';

export interface ShelfViewState {
  docs: StudyDocEntry[];
  shelf: ShelfData | null;
  settings: ShelfSettings;
  collapsed: Set<string>;
  /** 加工失败的书（path 集合）。由任务总线喂进来，见 `processState` 的说明。 */
  failedPaths: Set<string>;
  /** 多选模式（顶栏「多选」按钮切换）。 */
  bulk?: boolean;
  /** 已选文档的 path 集合（只在 `bulk` 时有意义）。 */
  selected?: Set<string>;
  /** 筛选档位。不传 = 不筛（预览脚手架与历史调用点不受影响）。 */
  filter?: ShelfFilter;
  /** 搜索词（按文件名，大小写不敏感）。空串 = 不筛。 */
  query?: string;
  /**
   * 标签筛选（2026-11-14 批 5-B）。`null` / 不传 = 不按标签筛。
   *
   * 与 `filter`（在读/未读/加工失败）是**叠加**关系，不是互斥 ——
   * 用户想找的是"在读的、而且标了期末的"。
   */
  tagFilter?: string | null;
}

/**
 * 画书架。
 *
 * 每次调用都**整块重建** `host` 的子树。这不是偷懒：书架的输入（分组、设置、
 * 文档清单）任何一项变化都会改变分组拓扑，增量 diff 省下的那点开销远不如
 * 多写一套 diff 逻辑带来的 bug 风险。
 */
export function renderShelf(host: HTMLElement, state: ShelfViewState, hooks: ShelfViewHooks): { count: number; total: number } {
  host.textContent = '';
  const { docs, shelf, settings } = state;
  // 第一层：设置里的「显示内置样例」
  const shown = settings.showBuiltin ? docs : docs.filter((d) => !d.builtin);

  // ⚠ 顺序很重要：**先判断"真的没书"**，再判断"筛没了"。
  //   反过来会出现"书架有 8 本书，但筛选条选了『在读』→ 提示『把文件拖进来』"，
  //   用户会以为书丢了。
  if (shown.length === 0) {
    host.appendChild(emptyState(docs.length === 0 ? 'empty' : 'empty-nobuiltin', state, hooks));
    return { count: 0, total: 0 };
  }

  const filtered = applyFilter(shown, state);
  if (filtered.length === 0) {
    host.appendChild(emptyState('filtered', state, hooks));
    return { count: 0, total: shown.length };
  }

  const sorted = sortDocs(filtered, settings.sort, settings.dir);
  const buckets = bucketDocs(sorted, shelf, settings.group);
  // 拖动重排要拿到**全部分组**（含空组），否则空组永远挪不动位置。
  const allIds = (shelf?.groups ?? []).map((g) => g.id);
  for (const b of buckets) {
    host.appendChild(groupNode(b, state, hooks, allIds));
  }
  return { count: filtered.length, total: shown.length };
}

/** 选择不影响排序或封面。只修改有变化的卡片与复选框，保留焦点和已加载的图片。 */
export function syncShelfSelection(host: HTMLElement, selected: Set<string>): void {
  for (const group of host.querySelectorAll<HTMLElement>('.shelf-group')) {
    const cards = group.querySelectorAll<HTMLElement>('.book--selectable');
    let picked = 0;
    for (const card of cards) {
      const on = selected.has(card.dataset.docPath!);
      if (on) picked++;
      if (on === card.classList.contains('book--selected')) continue;
      card.classList.toggle('book--selected', on);
      card.querySelector('.book__hit')?.setAttribute('aria-pressed', String(on));
    }
    const check = group.querySelector<HTMLInputElement>('.shelf-group__check');
    if (check) {
      check.checked = picked > 0 && picked === cards.length;
      check.indeterminate = picked > 0 && picked < cards.length;
    }
  }
}

/**
 * 筛选条 + 搜索词。
 *
 * ⚠ 两件事叠着做（先筛状态、再筛词），而不是"有搜索词就不看筛选条"：
 *   用户会同时开着「在读」和搜索框找一个正在读的书，这时要他先把筛选条关掉
 *   才能搜 —— 纯属给操作加台阶。
 */
function applyFilter(docs: StudyDocEntry[], state: ShelfViewState): StudyDocEntry[] {
  const filter = state.filter ?? 'all';
  const q = (state.query ?? '').trim().toLowerCase();
  const tag = state.tagFilter ?? null;
  if (filter === 'all' && !q && !tag) return docs;
  return docs.filter((d) => {
    if (q && !d.name.toLowerCase().includes(q)) return false;
    // 标签筛选（2026-11-14 批 5-B）：查的是**按文档键存的**登记簿，
    // 不是按路径 —— 那个坑见 `bucketDocs` 上方那段注释。
    // 查表统一走 `entryOf`（它就是那唯一一处 `entries[d.docKey]`）。
    if (tag) {
      const tags = entryOf(d, state.shelf)?.tags ?? [];
      if (!tags.includes(tag)) return false;
    }
    if (filter === 'all') return true;
    if (filter === 'failed') return state.failedPaths.has(d.path);
    return readState(d) === filter;
  });
}

function emptyState(
  kind: 'empty' | 'empty-nobuiltin' | 'filtered',
  state: ShelfViewState,
  hooks: ShelfViewHooks,
): HTMLElement {
  const box = document.createElement('div');
  box.className = 'shelf-empty';
  const icon = createIcon('book', 'shelf-empty__icon');
  box.appendChild(icon);
  const title = document.createElement('p');
  title.className = 'shelf-empty__title';
  const hint = document.createElement('p');
  hint.className = 'shelf-empty__hint';
  if (kind === 'empty-nobuiltin') {
    title.textContent = t('shelf.emptyState.01');
    hint.textContent = t('shelf.emptyState.02');
  } else if (kind === 'filtered') {
    // ⚠ 这一档必须与"还没有文档"分开：否则筛选把书全挡掉了，
    //   用户看到"把文件拖进来"会以为文档丢了。给一个清空筛选的出口。
    const q = (state.query ?? '').trim();
    title.textContent = q ? t('shelf.emptyState.03', { q: q }) : t('shelf.emptyState.04');
    hint.textContent = q ? t('shelf.emptyState.05') : t('shelf.emptyState.06');
  } else {
    title.textContent = t('shelf.emptyState.07');
    hint.textContent = t('shelf.emptyState.08');
  }
  box.appendChild(title);
  box.appendChild(hint);
  const clear = kind === 'filtered';
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'btn-primary shelf-empty__cta';
  btn.dataset.action = clear ? 'clear-filters' : 'upload';
  btn.append(createIcon(clear ? 'close' : 'plus', 'icon'),
    clear ? t('study.paintFilebar.02') : t('shelf.emptyState.09'));
  btn.addEventListener('click', clear ? hooks.onClearFilters : hooks.onUpload);
  box.appendChild(btn);
  return box;
}

function groupNode(
  b: ShelfBucket,
  state: ShelfViewState,
  hooks: ShelfViewHooks,
  allIds: string[],
): HTMLElement {
  const { settings, collapsed, failedPaths } = state;
  const wrap = document.createElement('section');
  wrap.className = 'shelf-group';
  if (b.group) {
    wrap.dataset.groupId = b.group.id;
    wrap.draggable = true;
  } else {
    wrap.dataset.groupId = '';
    wrap.classList.add('shelf-group--loose');
  }
  if (collapsed.has(b.key)) wrap.classList.add('shelf-group--collapsed');

  // ── 组头 ──
  if (b.name) {
    const head = document.createElement('div');
    head.className = 'shelf-group__head';

    if (b.group) {
      const grip = createIcon('grip', 'shelf-group__grip');
      grip.title = t('shelf.groupNode.01');
      head.appendChild(grip);
    }

    const chev = createIcon('chevron', 'shelf-group__chevron');
    const name = document.createElement('h2');
    name.className = 'shelf-group__name';
    const toggle = document.createElement('button');
    toggle.type = 'button';
    toggle.className = 'shelf-group__toggle';
    toggle.setAttribute('aria-expanded', String(!collapsed.has(b.key)));
    toggle.append(chev, b.name);
    name.appendChild(toggle);
    head.appendChild(name);

    const count = document.createElement('span');
    count.className = 'shelf-group__count';
    count.textContent = String(b.docs.length);
    head.appendChild(count);

    // 组名右侧那条细线（原型 `.group__rule`）—— 没有它，组头就是"漂浮的几个字"，
    // 分组之间的边界看不出来。放在计数后面、工具按钮前面，撑满剩余宽度。
    const rule = document.createElement('span');
    rule.className = 'shelf-group__rule';
    head.appendChild(rule);

    // 多选态下组头多一个复选框：一次勾选这一组全部（原型没有，但批量删 30 本
    // 时逐张点 30 次太蠢；而"全选"是全局的，管不到单组）。
    if (state.bulk && hooks.onSelectGroup && b.docs.length > 0) {
      const deletable = b.docs.filter((d) => !d.builtin);
      const allOn = deletable.length > 0 && deletable.every((d) => state.selected?.has(d.path));
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.className = 'shelf-group__check';
      box.checked = allOn;
      box.indeterminate = !allOn && deletable.some(d => state.selected?.has(d.path));
      box.disabled = deletable.length === 0 || collapsed.has(b.key);
      box.title = t('shelf.groupNode.02');
      box.setAttribute('aria-label', t('shelf.groupNode.03', { name: b.name }));
      box.addEventListener('click', (ev) => ev.stopPropagation());
      box.addEventListener('change', () => hooks.onSelectGroup!(deletable, box.checked));
      head.insertBefore(box, name);
    }

    head.addEventListener('click', (ev) => {
      if ((ev.target as HTMLElement).closest('.shelf-group__tools')) return;
      const closed = wrap.classList.toggle('shelf-group--collapsed');
      toggle.setAttribute('aria-expanded', String(!closed));
      const check = head.querySelector<HTMLInputElement>('.shelf-group__check');
      if (check) check.disabled = closed || !b.docs.some(d => !d.builtin);
      hooks.onToggleCollapse(b.key);
    });

    if (b.group) {
      const tools = document.createElement('div');
      tools.className = 'shelf-group__tools';

      const rename = iconButton('edit', t('shelf.rename.01'), () => hooks.onRenameGroup(b.group!));
      const del = iconButton('trash', t('shelf.del.01'), () => hooks.onDeleteGroup(b.group!));
      tools.appendChild(rename);
      tools.appendChild(del);
      head.appendChild(tools);

      bindGroupDrag(wrap, b.group.id, allIds, hooks);
    }
    wrap.appendChild(head);
  }

  // ── 组体 ──
  const body = document.createElement('div');
  body.className = 'shelf-group__body';
  body.dataset.size = settings.size;
  if (b.docs.length === 0) {
    const hint = document.createElement('p');
    hint.className = 'shelf-group__empty';
    hint.textContent = t('shelf.groupNode.04');
    body.appendChild(hint);
  } else {
    for (const d of b.docs) {
      body.appendChild(
        bookNode(d, state, hooks, b.group?.id ?? null, failedPaths.has(d.path), hooks.extraFor?.(d) ?? null),
      );
    }
  }
  wrap.appendChild(body);

  if (b.group) bindDropTarget(body, b.group.id, hooks);
  return wrap;
}

/** 一个 36×36 的图标按钮（与顶栏 `.icon-btn` 同一套视觉）。 */
function iconButton(
  icon: 'edit' | 'trash' | 'close',
  label: string,
  onClick: () => void,
): HTMLButtonElement {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'icon-btn icon-btn--mini';
  btn.title = label;
  btn.setAttribute('aria-label', label);
  btn.appendChild(createIcon(icon, 'icon'));
  btn.addEventListener('click', (ev) => {
    ev.stopPropagation();
    onClick();
  });
  return btn;
}

/**
 * 卡片底部那句"现在到底在干什么"（原型 `noteFor`）。
 *
 * 为什么非要有这一行：进度环只说"37%"，不说"还差 231 页、点补齐会接着做"。
 * 用户盯着一个不动的 37% 时，唯一能做的判断就是"它是不是卡住了"。
 */
type ProcessState = ReturnType<typeof processState>;

/**
 * 「取首页」取不到时的处理（2026-11-17 晚 · master 改口）。
 *
 * ── 为什么这里**什么都不画**了 ─────────────────────────────────────────
 * 上一版会把「没有首页图」四个字贴在封面中央，理由是"用户选了取首页却看到一张
 * 渐变，会以为功能坏了"。master 的实际观感正相反：**一半的书带这行字，整排书架
 * 像出了故障**。他要的是"取不到就跟自动配图一样"。
 *
 * 这也是更站得住的设计：封面是**书的门面**，不该当错误面板用。
 * 真正需要知道"为什么取不到"的场景（想知道该不该去补齐离线数据），
 * 卡片下方本来就有加工进度的说明（`noteFor`），那里说得比封面上清楚得多。
 *
 * ⚠ 保留 `CoverFailReason` 与 `onFail` 回调：调用方（`Study.ts`）要靠它
 *   **记住"这本取不到"**，否则每次刷新书架都会重新付一次取图的开销。
 *   也就是说"原因"仍然在传递，只是不再画在脸上。
 */
function showCoverFail(_art: HTMLElement, _reason: CoverFailReason): void {
  // 故意留空。见上面的注释：封面不承载错误文案。
}

function noteFor(d: StudyDocEntry, pstate: ProcessState): string {
  const total = d.totalPages || 0;
  const cached = d.pagesCached || 0;
  if (pstate === 'failed') {
    return total > 0 ? t('shelf.noteFor.01', { cached: cached, total: total }) : t('shelf.noteFor.02');
  }
  if (pstate === 'processing') {
    return total > 0 ? t('shelf.noteFor.03', { cached: cached, total: total }) : t('shelf.noteFor.04');
  }
  if (pstate === 'waiting') {
    // waiting = 页是齐的，只是还没做过扫描件判定之类的前置
    return t('shelf.noteFor.05');
  }
  if (cached < total) {
    return t('shelf.noteFor.06', { p1: total - cached });
  }
  return '';
}

function bookNode(
  d: StudyDocEntry,
  state: ShelfViewState,
  hooks: ShelfViewHooks,
  groupId: string | null,
  failed: boolean,
  extra?: HTMLElement | null,
): HTMLElement {
  const { settings } = state;
  const rstate = readState(d);
  const pstate = failed ? 'failed' : processState(d);

  const bulk = state.bulk === true;
  const picked = bulk && (state.selected?.has(d.path) ?? false);

  const el = document.createElement('article');
  el.className = 'book';
  el.dataset.docPath = d.path;
  el.dataset.readState = rstate;
  // 多选态下不让拖：拖动会把"点一下选中"变成"拖走换组"，
  // 而这时候用户的意图一定是选，不是整理分组。
  el.draggable = !bulk;
  if (bulk && !d.builtin) {
    el.classList.add('book--selectable');
    if (picked) el.classList.add('book--selected');
  }

  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'book__hit';
  // ⚠ 点击分流：多选态下点卡片 = 选中/取消选中，**不打开**。
  //   这是原型 `if (S.bulk) { toggleSelect(d.id); return; }` 的同一件事，
  //   之前缺了这一段 ⇒ 多选按钮点开以后，点哪本书都只是打开，永远选不中。
  if (bulk && !d.builtin) btn.setAttribute('aria-pressed', String(picked));
  btn.addEventListener('click', () => {
    if (state.bulk) hooks.onToggleSelect?.(d);
    else hooks.onOpen(d);
  });

  // ── 封面 ──
  const cover = document.createElement('div');
  cover.className = 'book__cover';
  const tone = hashTone(d.name);
  cover.dataset.cover = settings.cover;

  const art = document.createElement('div');
  art.className = 'book__cover-art';
  // 封面配色由文件名哈希决定 —— 同一本书永远是同一个颜色，
  // 用户能靠颜色在满屏卡片里认出它（每次刷新都换色等于没有辨识度）。
  art.dataset.tone = tone.name;
  // 浅底那几档要换成深色字，否则白字压在浅青底上看不清。
  art.dataset.dark = tone.dark ? '1' : '0';

  // ── 封面图（两种来源：「取首页」/「自定义」，2026-11-17）────────────────
  //
  // ── 为什么「取首页」以前是坏的 ────────────────────────────────────────
  // 旧代码只做了 `cover.dataset.cover = settings.cover` 一句，而 CSS 里
  // **没有任何 `[data-cover]` 选择器** —— 三档画出来一模一样。
  // 不是"取图失败"，是**这个功能从来没实现过**。
  //
  // ── 为什么图是异步挂上去的 ────────────────────────────────────────────
  // 取图是 IPC（视图层不碰），28 本书各到一张就重画一次会把滚动位置抖掉。
  // 这里先把空 `<img>` 放好，调用方拿到图后自己 `img.src = ...`。
  //
  // ── 取不到怎么办（2026-11-17 晚 · master 改口）────────────────────────
  // **什么都不显示**：封面退回「自动生成」那张浅纸渐变，与 auto 档一模一样。
  // 不写「没有首页图」、不加角标 —— 封面是书的门面，不是错误面板。
  // 失败原因仍然通过 `onFail` 传给调用方（它要靠这个记住"别再重试了"）。
  const coverMode = settings.cover;
  // 优先级：**自己选过的图 > 抽屉里的档位**。
  //
  // 为什么自定义图盖过「取首页」：用户为这一本亲自挑了一张图，那是比一个全局
  // 下拉框更强的意图；让下拉框把它盖掉，等于"选了图却看不见"，他只会觉得坏了。
  // 反过来（下拉框赢）也没法解释：那这个菜单就等于没生效过。
  const wantCustom = !!d.coverFile && !!hooks.attachCustomCover;
  const wantFirst = !wantCustom && coverMode === 'first' && !!hooks.attachCoverImage;
  if (wantFirst || wantCustom) {
    const img = document.createElement('img');
    img.className = 'book__cover-img';
    img.alt = '';
    img.decoding = 'async';
    // 图还没到之前**不占可见性**：`opacity: 0` 由 CSS 给，
    // 加载完加 `is-loaded` 才淡入。这样"没图"与"图在路上"长得不一样。
    img.addEventListener('load', () => {
      img.classList.add('is-loaded');
      art.classList.add('has-photo');
    });
    img.addEventListener('error', () => {
      // 图坏了（data URL 被截断、路径失效之类）：把空 `<img>` 摘掉退回渐变，
      // 不能让一个空框冒充封面。
      img.remove();
      art.classList.remove('has-photo');
      showCoverFail(art, 'decode_failed');
    });
    art.appendChild(img);
    if (wantCustom) {
      hooks.attachCustomCover?.(d, img, (reason) => showCoverFail(art, reason));
    } else {
      hooks.attachCoverImage?.(d, img, (reason) => showCoverFail(art, reason));
    }
  }

  // ── 角标行（2026-11-19 简化 · master「我想要简单一点，现在过于繁琐了」· 拍板方案 B）──
  //
  // 以前左边一颗胶囊（「可读」/「未加工」/「失败」/「38%」）、右边一个格式名
  // （「纯文本」「PDF」）。去掉的三处在当时都有理由，但都是**重复信息**：
  //   ① 「可读」—— 每本书都是这个值，八本顶着八个「可读」等于什么都没说；
  //   ② 格式名 —— 卡片下面的文件名后缀本来就写着（.txt / .pdf），同一件事说两遍；
  //   ③ 「未加工」—— 用户要知道的不是"它没加工"，是"我该点哪儿"，
  //      而那颗「补齐离线数据」按钮就在卡片最底下（见 acts 段），不用在这儿先报一遍。
  //
  // 所以角标现在只在**真的有事要说**时出现：加工中（百分比 + 转圈环）、失败（红字）。
  // ready 与 waiting 都不画 —— 一张干净的书封只有书名。
  // ⚠ 别把格式角标加回来：它是 master 点名去掉的三处之一。
  const top = document.createElement('div');
  top.className = 'book__cover-top';

  const total = Math.max(d.totalPages, d.pagesCached);
  const pct = total > 0 ? Math.round((d.pagesCached / total) * 100) : null;

  if (pstate === 'processing') {
    // 加工中：左边角标显示百分比，右边挂一个转圈圆环。
    // 圆环本身不带数字，所以百分比必须同时出现在角标里。
    // 2026-11-19 起右边不再有格式名（master 点名去掉），圆环靠 `margin-left: auto` 自己顶右。
    const badge = document.createElement('span');
    badge.className = 'book__badge book__badge--processing';
    badge.textContent = pct === null ? t('shelf.bookNode.01') : `${pct}%`;
    top.appendChild(badge);

    const ring = document.createElement('span');
    ring.className = 'book__ring book__ring--spin';
    ring.title = t('shelf.bookNode.02', { pagesCached: d.pagesCached, p1: d.totalPages || '?', p2: pct === null ? '' : t('shelf.bookNode.08', { pct: pct }) });
    ring.innerHTML =
      '<svg viewBox="0 0 22 22" aria-hidden="true">' +
      '<circle class="track" cx="11" cy="11" r="8"></circle>' +
      '<circle class="bar" cx="11" cy="11" r="8" stroke-dasharray="50.3" stroke-dashoffset="' +
      (pct === null ? '36' : String(50.3 - (50.3 * Math.max(0, Math.min(100, pct))) / 100)) +
      '"></circle></svg>';
    top.appendChild(ring);
  } else if (pstate === 'failed') {
    // 失败是唯一必须当场说的状态：它不会自己好，而且要让人知道重试入口在哪。
    const badge = document.createElement('span');
    badge.className = 'book__badge book__badge--failed';
    badge.appendChild(createIcon('alert', 'icon'));
    badge.appendChild(document.createTextNode(t('shelf.bookNode.03')));
    top.appendChild(badge);
  }
  // ready / waiting：什么都不画（理由见本段开头的注释）。
  // 但 `art` 上那颗 `.book__cover-top` 仍然挂上去：它是 `justify-content:
  // space-between` 布局的第一行，抽掉会让书名顶到最上面、封面重心跑掉。
  art.appendChild(top);

  const title = document.createElement('p');
  title.className = 'book__cover-title';
  title.textContent = d.name.replace(/\.[^.]+$/, '');
  art.appendChild(title);
  cover.appendChild(art);

  // ── 右键 / 长按封面 → 换封面（2026-11-17 · master「自定义封面要切实实现」）──
  //
  // ── 为什么挂在 `cover` 上而不是整张卡片 `el` 上 ──────────────────────
  // 整张卡片右键是「书」的菜单（打开/删除/分组…），而这里要的是「封面」的动作。
  // 挂在封面上，用户指着封面右键 = 改封面，指哪儿改哪儿；而且将来卡片的右键
  // 菜单上线时，两个菜单不会抢同一个事件。
  //
  // ── 为什么要 `preventDefault` ────────────────────────────────────────
  // 不拦掉的话 WebView 会弹它自己的系统菜单（刷新/检查元素那一套），
  // 盖在我们的菜单上面。`ContextMenu.ts` 文件头写明这一步由调用方做。
  //
  // ── 为什么长按也认 ──────────────────────────────────────────────────
  // 平板没有右键（master 主用桌面，但同一套界面在平板上是通的）。
  // 长按 500ms / 移动超过 12px 就取消 —— 与 `card-menu.ts` 同一组常量口径，
  // 只是那边是卡片、这边是封面，不值得为一个手势再引一个共享模块。
  if (hooks.onCoverMenu) {
    cover.addEventListener('contextmenu', (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      hooks.onCoverMenu?.(d, ev.clientX, ev.clientY);
    });
    let pressTimer: number | undefined;
    let startX = 0;
    let startY = 0;
    const cancelPress = () => {
      if (pressTimer !== undefined) {
        clearTimeout(pressTimer);
        pressTimer = undefined;
      }
    };
    cover.addEventListener('pointerdown', (ev) => {
      // 只认触摸：鼠标那一路已经由 `contextmenu` 接住了（否则右击会弹两次）。
      if (ev.pointerType !== 'touch') return;
      startX = ev.clientX;
      startY = ev.clientY;
      cancelPress();
      pressTimer = window.setTimeout(() => {
        pressTimer = undefined;
        hooks.onCoverMenu?.(d, startX, startY);
      }, 500);
    });
    cover.addEventListener('pointermove', (ev) => {
      if (pressTimer === undefined) return;
      if (Math.abs(ev.clientX - startX) > 12 || Math.abs(ev.clientY - startY) > 12) {
        cancelPress();
      }
    });
    cover.addEventListener('pointerup', cancelPress);
    cover.addEventListener('pointercancel', cancelPress);
  }

  // ── 封面底部：读到 231 / 699 页 + 3px 进度条（原型 `.book__reading`）──
  // 已读完显示「已读完」，其它显示「读到」；未开始的书不显示这一条。
  if (settings.progress !== 'off' && rstate !== 'unread') {
    const reading = document.createElement('div');
    reading.className = 'book__reading';
    const rl = readLabel(d, settings.progress);
    if (rl.label) {
      const lab = document.createElement('span');
      lab.className = rl.done ? 'book__reading-label book__reading-label--done' : 'book__reading-label';
      const em = document.createElement('em');
      em.textContent = rl.label;
      lab.appendChild(em);
      if (rl.text) {
        const b = document.createElement('b');
        b.textContent = rl.text;
        lab.appendChild(b);
      }
      reading.appendChild(lab);
    }
    const bar = document.createElement('div');
    bar.className = 'book__bar';
    const fill = document.createElement('i');
    fill.style.width = `${Math.max(rl.done ? 100 : 2, Math.min(100, rl.pct ?? 0))}%`;
    bar.appendChild(fill);
    reading.appendChild(bar);
    cover.appendChild(reading);
  }

  // 勾选圈只是**提示**，不是独立控件：真按钮是整张卡片。
  // 给圆圈单独挂 click 会造出"点圆选一次、点卡又选一次"的双触发。
  if (bulk && !d.builtin) {
    const pick = document.createElement('span');
    pick.className = 'book__pick';
    pick.setAttribute('aria-hidden', 'true');
    pick.appendChild(createIcon('check', 'icon'));
    cover.appendChild(pick);
  }

  // 删除按钮只给用户导入的文档：内置样例是每次启动重新生成的只读夹具。
  // 挂在封面右上角（见 CSS 注释），多选态下不显示 —— 那时候的删除走批量条。
  if (!d.builtin && !bulk) {
    const del = document.createElement('button');
    del.type = 'button';
    del.className = 'book__del icon-btn icon-btn--mini';
    // Shift+点 = 连离线页面缓存一起清。为什么用修饰键而不是再塞一个按钮：
    // 卡面上已经挤了格式角标、进度条、标题尾，第二个删除按钮会让"点哪个会删"
    // 变得更危险；而清缓存是低频动作，藏在修饰键里正好（确认框里还会再问一次）。
    del.title = t('shelf.bookNode.04');
    del.setAttribute('aria-label', t('shelf.bookNode.05'));
    del.appendChild(createIcon('trash', 'icon'));
    del.addEventListener('click', (ev) => {
      ev.stopPropagation();
      hooks.onDeleteDoc(d, ev.shiftKey);
    });
    cover.appendChild(del);
  }
  btn.appendChild(cover);

  // ── 封面下的文字区（2026-11-19 简化 · 方案 B）──────────────────────────
  //
  // 原来这里两行：书名 + 「3.2 KB · 699 页 · 内置 · 1 小时前」。
  // 书名**在这儿是重复的** —— 封面上本来就印着（`book__cover-title`），
  // 唯一差别是下面这行带文件后缀 `.txt`。一张卡上同一个名字写两遍，
  // 是 master 说「过于繁琐」的第一条。
  //
  // 现在只留一件事：**上次读是什么时候**。它回答的是"我该从哪本接着读"，
  // 是书架唯一一件封面看不出来的信息；大小、页数都不影响这个决定。
  // 没有这个值时整行不画（不占位、不留空行）。
  //
  // ⚠ 封面用了首页图（`has-photo`）时，CSS 会把封面上的书名藏起来 ——
  //    那不是丢字：首页图本身就是那本书的封面，书名印在图里（见 shelf.css:710）。
  const meta = document.createElement('div');
  meta.className = 'book__meta';
  // 什么时候才占这一行：按「最后阅读时间」排序、或这本书正在读。
  // 这个条件不是我拍的，是 2026-11-17 布局优化时定下的 —— 否则每张卡都挂
  // 一行灰字，书架会变得很吵；而按名字/大小排序时，时间根本不是用户在看的东西。
  const showTime = d.lastReadAt > 0 && (settings.sort === 'read' || rstate === 'reading');
  if (showTime) {
    const sub = document.createElement('p');
    sub.className = 'book__sub';
    sub.textContent = relativeTime(d.lastReadAt);
    meta.appendChild(sub);
  }

  // ── 批 5-B：标签 chips（2026-11-14）──
  //
  // 位置：书名、大小行**之后**，加工说明之前。
  // 为什么不放在封面上：封面上已经有格式角标、进度条、删除 ✕、多选勾；
  // 再压一排标签会盖住书封的画。而名字下面这行本来就窄、只放得下短词。
  //
  // 为什么不在这里绑定点击：标签本身不是按钮（点了不会有"打开这本书"之外的
  // 合理行为 —— 想按标签筛上面有筛选行）。做成按钮反而让用户以为它可点。
  const tags = tagsOf(d, state);
  if (tags.length > 0) {
    const tagBox = document.createElement('div');
    tagBox.className = 'book__tags';
    for (const t of tags) {
      const chip = document.createElement('span');
      chip.className = 'book__tag';
      chip.textContent = t;
      // 颜色按名字哈希分配：同一标签在任何书上都同色，用户才能靠颜色扫书架。
      // 随机色会让同一个「期末」在 5 本书上是 5 个颜色，反而更乱。
      chip.dataset.tone = String(tagTone(t));
      tagBox.appendChild(chip);
    }
    meta.appendChild(tagBox);
  }

  // ── 加工说明（原型 `.book__note`）──
  // 加工状态不是 ready 的书，都要让用户知道"下一步能干什么"。
  // 说明写在书名下面、按钮上面；按钮在加工区里（`.book__acts`）。
  if (!d.builtin && pstate !== 'ready') {
    const note = noteFor(d, pstate);
    if (note) {
      const noteEl = document.createElement('p');
      noteEl.className = pstate === 'failed' ? 'book__note book__note--err' : 'book__note book__note--warn';
      noteEl.textContent = note;
      meta.appendChild(noteEl);
    }
  }

  // ── 动作按钮（原型 `.book__acts`：卡片最底下那一行）──
  const acts = document.createElement('div');
  acts.className = 'book__acts';
  if (!d.builtin && pstate !== 'ready') {
    const full = total > 0 && d.pagesCached >= d.totalPages;
    if (pstate === 'processing') {
      const cancel = document.createElement('button');
      cancel.type = 'button';
      cancel.className = 'book__act book__act--stop';
      cancel.textContent = t('shelf.bookNode.06');
      cancel.addEventListener('click', (ev) => {
        ev.stopPropagation();
        hooks.onCancelJob?.(d);
      });
      acts.appendChild(cancel);
    } else if (!full) {
      const fill = document.createElement('button');
      fill.type = 'button';
      fill.className = 'book__act book__act--go';
      // 一页都没做叫「补齐离线数据」，做到一半叫「继续加工」——
      // 同一件事两种叫法，用户才知道"它是在开始还是在接着干"。
      fill.textContent = d.pagesCached > 0 ? t('shelf.bookNode.07') : t('shelf.bookNode.08');
      fill.addEventListener('click', (ev) => {
        ev.stopPropagation();
        hooks.onFillBitmaps?.(d);
      });
      acts.appendChild(fill);
    }
  }
  // ── 「加标签」在 2026-11-17 布局优化里挪走了 ──────────────────────────
  // 原来这里有一颗常驻的「加标签 / 标签 N」按钮。它和「清理离线」一起把卡面
  // 撑高了约 40px，而一屏 7 本 × 2 个按钮 = 14 个按钮，绝大多数时候没人点。
  // 现在两件事都收进**卡面右键菜单**（平板长按），入口在 `onCardMenu`。
  // 标签仍然照旧显示：书名下面那排 `.book__tag` chip 没动。
  if (extra) acts.appendChild(extra);
  if (acts.childElementCount > 0) meta.appendChild(acts);

  btn.appendChild(meta);
  el.appendChild(btn);

  // ── 拖动 ──
  el.addEventListener('dragstart', (ev) => {
    if (bulk) {
      ev.preventDefault();
      return;
    }
    el.classList.add('book--dragging');
    ev.dataTransfer?.setData('text/kmp-doc', d.path);
    if (ev.dataTransfer) ev.dataTransfer.effectAllowed = 'move';
    dragPayload = { kind: 'doc', docPath: d.path, fromGroup: groupId };
  });
  el.addEventListener('dragend', () => {
    el.classList.remove('book--dragging');
    dragPayload = null;
    clearDropHints();
  });

  // ── 卡面右键 / 平板长按 → 这本书的菜单（2026-11-17 布局优化）──
  //
  // 与封面上那个 `onCoverMenu` 分开：封面右键是「改这张图」，卡面右键是
  // 「这本书的整理动作」（加标签 / 清理离线）。两个菜单挂在不同的 DOM 上：
  // 封面的 `contextmenu` 里已经 `stopPropagation()`，不会冒泡到这里来。
  //
  // 长按那一路与封面完全同口径（500ms / 移动超过 12px 取消），理由也相同：
  // 平板没有右键，而这两件事在平板上照样得能做。
  if (hooks.onCardMenu) {
    el.addEventListener('contextmenu', (ev) => {
      // 多选态下不弹：那时候点哪本都是在选，弹菜单会把选择打断。
      if (bulk) return;
      ev.preventDefault();
      ev.stopPropagation();
      hooks.onCardMenu?.(d, ev.clientX, ev.clientY);
    });
    let cardPressTimer: number | undefined;
    let cardStartX = 0;
    let cardStartY = 0;
    const cancelCardPress = () => {
      if (cardPressTimer !== undefined) {
        clearTimeout(cardPressTimer);
        cardPressTimer = undefined;
      }
    };
    el.addEventListener('pointerdown', (ev) => {
      if (ev.pointerType !== 'touch' || bulk) return;
      cardStartX = ev.clientX;
      cardStartY = ev.clientY;
      cancelCardPress();
      cardPressTimer = window.setTimeout(() => {
        cardPressTimer = undefined;
        hooks.onCardMenu?.(d, cardStartX, cardStartY);
      }, 500);
    });
    el.addEventListener('pointermove', (ev) => {
      if (cardPressTimer === undefined) return;
      if (Math.abs(ev.clientX - cardStartX) > 12 || Math.abs(ev.clientY - cardStartY) > 12) {
        cancelCardPress();
      }
    });
    el.addEventListener('pointerup', cancelCardPress);
    el.addEventListener('pointercancel', cancelCardPress);
  }

  return el;
}

/** 当前拖动中的东西。模块级是因为 HTML5 拖拽的 `dragstart` 与 `drop` 在不同元素上。 */
let dragPayload: { kind: 'doc'; docPath: string; fromGroup: string | null } | null = null;

function clearDropHints(): void {
  for (const el of document.querySelectorAll('.shelf-group--over')) {
    el.classList.remove('shelf-group--over');
  }
}

/** 让一个组体成为拖放目标（把书拖进去）。 */
function bindDropTarget(body: HTMLElement, groupId: string | null, hooks: ShelfViewHooks): void {
  const group = body.parentElement;
  const allow = (ev: DragEvent): boolean => {
    const t = ev.dataTransfer?.types ?? [];
    // `text/kmp-doc` 在 dragover 阶段可读（types 列表里有），但 firefox 会降到 text/plain
    return t.includes('text/kmp-doc') || t.includes('text/plain');
  };
  body.addEventListener('dragover', (ev) => {
    if (!dragPayload || dragPayload.kind !== 'doc') return;
    if (!allow(ev)) return;
    ev.preventDefault();
    if (ev.dataTransfer) ev.dataTransfer.dropEffect = 'move';
    group?.classList.add('shelf-group--over');
  });
  body.addEventListener('dragleave', (ev) => {
    if (ev.relatedTarget && body.contains(ev.relatedTarget as Node)) return;
    group?.classList.remove('shelf-group--over');
  });
  body.addEventListener('drop', (ev) => {
    if (!dragPayload || dragPayload.kind !== 'doc') return;
    ev.preventDefault();
    ev.stopPropagation();
    group?.classList.remove('shelf-group--over');
    const payload = dragPayload;
    dragPayload = null;
    if (payload.fromGroup === groupId) return;
    hooks.onMoveDoc(payload.docPath, groupId);
  });
}

/**
 * 让组头可以拖动换顺序。
 *
 * 判据是「鼠标横向位置落在哪两个组之间」在 `drop` 时算出目标位置 ——
 * 不用 `dragenter` 逐个累加，那种写法在快速拖动时会漏事件，顺序会错位。
 */
function bindGroupDrag(
  wrap: HTMLElement,
  groupId: string,
  allIds: string[],
  hooks: ShelfViewHooks,
): void {
  wrap.addEventListener('dragstart', (ev) => {
    // 书也在拖的时候不要抢：书的 dragstart 已经把 payload 设好了。
    if (dragPayload && dragPayload.kind === 'doc') return;
    wrap.classList.add('shelf-group--dragging');
    ev.dataTransfer?.setData('text/kmp-group', groupId);
    if (ev.dataTransfer) ev.dataTransfer.effectAllowed = 'move';
    dragPayload = null;
    dragGroupId = groupId;
  });
  wrap.addEventListener('dragend', () => {
    wrap.classList.remove('shelf-group--dragging');
    dragGroupId = null;
    clearGroupHints();
  });
  wrap.addEventListener('dragover', (ev) => {
    if (!dragGroupId || dragGroupId === groupId) return;
    ev.preventDefault();
    if (ev.dataTransfer) ev.dataTransfer.dropEffect = 'move';
  });
  wrap.addEventListener('drop', (ev) => {
    if (!dragGroupId || dragGroupId === groupId) return;
    ev.preventDefault();
    ev.stopPropagation();
    const from = dragGroupId;
    dragGroupId = null;
    clearGroupHints();
    const ids = allIds.slice();
    const fromIdx = ids.indexOf(from);
    const toIdx = ids.indexOf(groupId);
    if (fromIdx < 0 || toIdx < 0) return;
    ids.splice(fromIdx, 1);
    ids.splice(toIdx, 0, from);
    hooks.onReorderGroups(ids);
  });
}

let dragGroupId: string | null = null;

function clearGroupHints(): void {
  for (const el of document.querySelectorAll('.shelf-group--dragging')) {
    el.classList.remove('shelf-group--dragging');
  }
}

/**
 * 文件名 → 封面配色（6 档命名色）。
 *
 * 为什么是命名色而不是数字色号：`.book__cover-art[data-tone='teal']` 这一套
 * 是可读的命名，浅底档必须能标出来（`dark: false` 时文字换深色），
 * 用 0..7 的数字没法表达"这一档是浅底"。
 *
 * ★ 2026-11-17（master：「自动生成的封面也要优化，不要这么突兀，要有苹果的设计美学」，
 *   拍板「全部偏浅素雅」）：六档**全部改成浅纸色**，所以这里 8 项的 `dark` 现在
 *   全是 `false`。保留这个字段而不是删掉，是因为：
 *   ① `data-dark` 属性还在 DOM 上（CSS 里那些 `[data-dark='0']` 选择器还挂着），
 *      删字段就得连带删属性+选择器，改动面比收益大；
 *   ② 将来真要加一档深色（比如"夜间手账"主题），这里填 `true` 就能让那一档
 *      自动换成深字，不用再动渲染代码。
 *
 * 档位名沿用原型（teal/ink/teal2/slate/warm/rose），配色见 shelf.css：
 *   teal 浅青 / ink 浅藕（极淡灰紫）/ teal2 浅苔（淡灰绿）/
 *   slate 浅石板（冷灰）/ warm 浅沙（米白偏暖）/ rose 浅陶（淡灰粉陶）
 */
export interface CoverTone {
  name: 'teal' | 'ink' | 'teal2' | 'slate' | 'warm' | 'rose';
  /** 浅底档：文字要用深色，进度条轨道也要换。2026-11-17 起恒为 true 之外全是浅底。 */
  dark: boolean;
}

const TONES: CoverTone[] = [
  { name: 'teal', dark: false },
  { name: 'ink', dark: false },
  { name: 'teal', dark: false },
  { name: 'teal2', dark: false },
  { name: 'slate', dark: false },
  { name: 'warm', dark: false },
  { name: 'rose', dark: false },
  { name: 'ink', dark: false },
];

function hashTone(name: string): CoverTone {
  let h = 2166136261;
  for (let i = 0; i < name.length; i++) {
    h ^= name.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return TONES[Math.abs(h) % TONES.length];
}

/**
 * 按**文档键**取登记簿里那一行（`2026-11-14` 批 5-B 抽出）。
 *
 * ⚠ **这是全前端唯一一处按文档键查登记簿的地方。**
 *   守门测试 `bucket_docs_looks_up_by_doc_key_not_path` 会数
 *   `entries[d.docKey]` 在代码里出现的次数（必须是 1 次）。
 *   多出第二处的时间点，就是两处逻辑开始分叉的时间点 ——
 *   而分叉后的症状是"这本书有分组、筛选却筛不出来"，很难查。
 *
 * 为什么参数是 `ShelfData | null` 而不是把值传进来：调用点分布在
 * 三个不同的函数里（分组桶、标签 chips、筛选），每个函数拿到的
 * 是 `state.shelf` 还是局部 `shelf` 各有不同，传对象最省事。
 */
function entryOf(
  d: StudyDocEntry,
  shelf: ShelfData | null | undefined,
): ShelfEntry | undefined {
  return shelf?.entries[d.docKey];
}

/**
 * 取一本书的标签。
 *
 * 与 `entryOf` 是两层：`entryOf` 管"键对不对"，这里管"缺了当空数组"。
 * 分开的原因：`groupId` 缺了应当算「未分组」（`null` 有意义），
 * 而 `tags` 缺了就是"没打过标签"（空数组有意义）—— 两者的默认值不同，
 * 合在一个函数里迟早有一个被写成错的默认值。
 */
function tagsOf(d: StudyDocEntry, state: ShelfViewState): readonly string[] {
  return entryOf(d, state.shelf)?.tags ?? [];
}

/**
 * 标签色号的**档位数**（CSS 里 `.book__tag[data-tone="0..5"]` 六条规则）。
 *
 * 为什么六档而不是"随便取个颜色"：
 * - 颜色由**标签名哈希**决定 ⇒ 同一个「期末」在任何书上都同色，用户能靠颜色扫；
 * - 档位少而固定 ⇒ 六种颜色在深色主题下都能一次调好对比度，
 *   而随机色 / HSL 生成的话，总有几个颜色在白底或深底上糊掉。
 *
 * ⚠ 这段哈希算法**必须与 `hashTone` 保持一致**（同一个 FNV-1a 变体），
 *   两处各写一份的话，同一个标签会得到两种颜色 —— 一眼就能看出来但很难查。
 */
export function tagTone(tag: string): number {
  let h = 2166136261;
  for (let i = 0; i < tag.length; i++) {
    h ^= tag.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return Math.abs(h) % 6;
}
