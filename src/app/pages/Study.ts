// KMP 学习区页 #/study
//
// ── 批2 → 批7 的演进 ──────────────────────────────────────────────
//   批2：只做「入口存在且不崩」（占位内容）。
//   批7：**真实化** —— 上传区（拖拽 + 文件选择）+ 文档卡片网格 + 解析进度；
//        点卡片进阅读页 `#/study/read?doc=<路径>`。
//   2026-11-11 书架改造：**去掉上传大框与状态筛选条**，改成小说 App 式书架
//        （用户自建分组 + 4:5 封面卡片 + 封面上的阅读进度条 + 批量操作）。
//
// ── 为什么列表里**必须**同时列内置样例 ────────────────────────────
// 只列用户导入的文档，首次进入就是一张空页 —— 而"空页"与"功能坏了"长得
// 一模一样（批3 文件头同一条教训）。内置样例带 `builtin=true`，分组显示，
// 用户不会误以为那是自己传的；同时它让"上传 → 阅读"这条链路**首次进入就能走通**。
//
// ── 为什么拖拽用 Tauri 的 `onDragDropEvent` 而不是 DOM 的 `drop` ──────
// Tauri 的 webview 默认**吞掉**文件拖拽（它把落下的文件交给 Rust 侧，
// DOM 收不到 `drop` 的 `dataTransfer.files`）。所以拖拽路径必须走
// `study_doc_import_path`（Rust 拿到的是真实路径，拷一份进学习区目录）。
// 而 `<input type="file">` 拿不到真实路径 ⇒ 只能读字节 → base64 → `study_doc_import`。
// 两条路都留着：拖拽是主路（省一次内存里的 base64），选择框是兜底
// （自检/无拖拽环境下也能导入）。
//
// ── 上传大框为什么删掉（2026-11-11）─────────────────────────────────
// 原型里那个整块的虚线框占了首屏三分之一，而它提供的两个动作
// （选文件 / 拖进来）顶栏一个按钮 + 全屏拖拽遮罩就能全覆盖。
// 功能一个没删，只是不再常驻一张大纸。
//
// ── 导入目录为什么必须是**稳定目录** ───────────────────────────────
// 落 `%TEMP%` 的后果不是"多占点空间"：系统清临时目录后，卡片 frontmatter 里的
// `doc_ref` 指向一份不存在的文件 ⇒ 溯源跳回永远打不开，界面上只显示"渲染失败"。
// 目录由 Rust `study::user_docs_dir()` 决定（`app_data_dir()/study-docs`）。

import { buildHash } from '../components/Router';
import { errText, statSep, t } from "../locale";
import { createIcon } from '../icons';
import { resetTrashCache } from '../study/trash-store';
import {
  studyCoverThumb,
  studyDocCoverClear,
  studyDocCoverSet,
  studyDocDelete,
  studyDocImport,
  studyDocImportPath,
  studyDocsList,
  studyMediaDataUrl,
  studyOfflineClear,
  studyOfflineStats,
} from '../study/ipc';
import {
  activeBitmapDocId,
  bitmapJobBusyFor,
  bitmapJobQueued,
  bitmapJobSnapshot,
  cancelBitmapJob,
  requestBitmapJob,
  subscribeBitmapJob,
} from '../study/bitmap-job';
import {
  createGroup,
  deleteGroup,
  loadAllTags,
  loadShelf,
  moveDoc,
  orderGroups,
  renameGroup,
  setDocTags,
  shelfOrEmpty,
} from '../study/shelf-store';
// ⚠ 重构步骤 2′：「制作智能学习文档」（`study/ocr-job.ts`）+ 它的档位/范围/取消/进度
//   面板整块删除（计划 D11「取消制作」）。
// ⚠ 2026-09-30 需求 C：**制作回来了，但只有一件事** —— 把整本页面位图做全，
//   供阅读页直接读盘、不必现场渲染。执行器换成 `study/bitmap-job.ts`，
//   入口有三个（导入后 / 打开时 / 卡片按钮）⇒ 这里重新订阅任务总线，显示进度与产出摘要。
import type { OfflineStatsDto } from '../study/ipc';
import type { SearchOutcome, ShelfData, ShelfGroup, StudyDocEntry } from '../types';
// ── 批 3：正文全文搜索 ──────────────────────────────────────────────────
// 只借这几个出口，不直接碰 IPC —— 去抖、迟到结果防覆盖、索引状态记忆都在 store 里。
import {
  ensureIndexed,
  hashForHit,
  resetSearchCache,
  searchNow,
} from '../study/search-store';
import { log } from '../log';
import {
  DEFAULT_SHELF_SETTINGS,
  renderShelf,
  shelfFilterLabel,
  syncShelfSelection,
  tagTone,
  type ShelfFilter,
  type ShelfSettings,
  type ShelfViewHooks,
} from './study/shelf-view';
import { ShelfDrawer } from './study/ShelfDrawer';
import { showContextMenu } from '../components/ContextMenu';
import { flushShelfSettings, loadShelfSettings, subscribeShelfSettings } from '../study/shelf-prefs';
import { ACCEPT_EXTENSIONS, supportedHint } from '../study/format-meta';

// ── 批 5-B：标签的两个上限 ─────────────────────────────────────────────
//
// ⚠ 这两个数**必须与后端 `shelf.rs` 的 `MAX_TAGS_PER_DOC` / `MAX_TAG_CHARS` 一致**。
//   后端是唯一真正的裁判（它会再收口一次并返回收口后的那份），
//   这里只是为了让用户在输入时就看到上限，而不是保存后才被告知超了。
//   两处不一致的后果：前端放行 → 后端拒绝 → 用户看到"保存失败"却不知道为什么。
export const MAX_TAGS_PER_DOC = 12;
export const MAX_TAG_INPUT_CHARS = 16;

/** `ArrayBuffer` → base64（分块，避免 `String.fromCharCode` 参数过多爆栈）。 */
function toBase64(buf: ArrayBuffer): string {
  const bytes = new Uint8Array(buf);
  let bin = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(bin);
}

/** 把一个 `OfflineStatsDto` 念成人话（"3 页位图 / 1.2 MB"）。 */
function humanStats(s: OfflineStatsDto): string {
  const parts: string[] = [];
  if (s.bitmapPages > 0) parts.push(t('study.humanStats.01', { bitmapPages: s.bitmapPages }));
  if (s.ocrPages > 0) parts.push(t('study.humanStats.02', { ocrPages: s.ocrPages }));
  const bytes = s.bitmapBytes + s.ocrBytes;
  parts.push(bytes > 0 ? t('study.humanStats.03', { p1: formatBytes(bytes) }) : t('study.humanStats.04'));
  return parts.join(statSep());
}

function formatBytes(n: number): string {
  if (n >= 1024 * 1024 * 1024) return `${(n / (1024 * 1024 * 1024)).toFixed(1)} GB`;
  if (n >= 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
  if (n >= 1024) return `${Math.round(n / 1024)} KB`;
  return `${n} B`;
}

/**
 * 状态栏那句话**顺带**要交代的结构化事实（★ 2026-12-07 · i18n）。
 *
 * ── 为什么必须有这一层 ────────────────────────────────────────────────
 * 状态文案是**翻译过的句子**（8 个语种各写各的），而自检探针以前拿**中文正则**
 * 去文案里抠「已导入 N 份 / 第 N 份起失败 / 还没完成」这几个数
 * （`selftest/study.ts::probeStudyImportPartial`）⇒ 换成英文/日语界面就
 * 一个数都读不出来 ⇒ Rust 判据 `study_import_partial_failure_is_honest` 判红，
 * 而**产品本身是诚实的**。那是判据在量"文案长什么样"，不是在量"数字对不对"。
 *
 * 分工：文案照旧给人看（该翻译就翻译），这些事实写进同一元素的 `data-*`，
 * 判据只读结构化字段 —— 两边都不将就，也不再随语种漂移。
 */
interface StatusFacts {
  /** 本次已经**真的**导进去几份（部分成功那条分支用）。 */
  imported?: number;
  /** 从第几份开始失败（1 基，与用户看到的「第 N 份起失败」同口径）。 */
  failedFrom?: number;
  /**
   * true = 这次导入**压根没开始**，被「上一次还没完成」挡在门外了。
   * 它正是 `busy` 泄漏的**唯一**可观测痕迹（泄漏后这张页面再也不接受导入）。
   */
  busyRejected?: boolean;
}

/** 顶栏图标按钮里的文字（原型 `.icon-btn` 是「图标 + 文字」的方形按钮）。 */
function labelSpan(text: string): HTMLSpanElement {
  const span = document.createElement('span');
  span.textContent = text;
  return span;
}

export class Study {
  private root: HTMLElement;
  private el: HTMLElement;
  /** 书架容器（分组 + 卡片全渲染在这里） */
  private shelfEl: HTMLElement | null = null;
  private statusEl: HTMLElement | null = null;
  /** 全屏拖拽遮罩 */
  private dragMask: HTMLElement | null = null;
  /** 拖拽监听句柄（`unmount` 必须摘掉：它是**全局**的，留着会在别的页也触发） */
  private unlisten: (() => void) | null = null;
  private disposed = false;
  /** 导入进行中标志：并发导入会让"进度"文案互相覆盖，也容易撞同名文件 */
  private busy = false;
  /**
   * 任务总线的退订句柄。
   * ⚠ 总线是**模块级**的：不退订，回调会一直打在这张已经拆掉的页面上；
   *   而 `refresh()` 会**重建全部卡片** ⇒ 每次刷新前必须先摘上一批（否则每刷一次多攒 N 个订阅）。
   */
  private untrack: Array<() => void> = [];
  /**
   * 每张卡片**上一次画出来的任务阶段**。
   * 只用来判断"这一轮是不是刚从 running 变成终态" ⇒ 那时才重拉清单
   * （`pagesCached` 变了，「补齐」按钮该消失）。否则每次 `emit()` 都要重拉一次列表。
   */
  private jobPhase = new Map<string, string>();

  // ── 书架状态 ──
  private docs: StudyDocEntry[] = [];
  private shelf: ShelfData = shelfOrEmpty();
  private shelfSettings: ShelfSettings = { ...DEFAULT_SHELF_SETTINGS };
  private collapsed = new Set<string>();
  /** 加工失败的书（path 集合），由任务总线喂进来 */
  private failed = new Set<string>();
  /** 多选模式 */
  private bulk = false;
  private selected = new Set<string>();
  /** 筛选档位（阅读状态）与搜索词 —— 都只影响显示，不改任何数据。 */
  private filter: ShelfFilter = 'all';
  private query = '';
  /** 搜索框的防抖句柄（每敲一个字就整块重绘书架会闪，且长书架上很卡）。 */
  private searchTimer: ReturnType<typeof setTimeout> | null = null;
  /** 书架设置抽屉（`unmount` 必须 dispose）。 */
  private drawer: ShelfDrawer | null = null;
  /** 设置订阅的退订句柄（模块级单例，不退订会一直打在这张拆掉的页面上）。 */
  private offPrefs: (() => void) | null = null;
  /** 面包屑那一行（`只看：xxx`），随时更新。 */
  private filebarEl: HTMLElement | null = null;
  /** 右下角那句「排序 · 共 N 本」（2026-11-17 从面包屑行搬过来的）。 */
  private countEl: HTMLElement | null = null;
  /**
   * 「取首页」的封面图缓存（2026-11-17）。
   *
   * ── 为什么必须缓存 ────────────────────────────────────────────────────
   * 书架每次 `paintShelf()` 都整块重建 DOM（改筛选、切排序、拖一次分组都算），
   * 28 本书就是 28 次 IPC。后端每次要现解码+缩放+编码（实测 ≈18 ms/本），
   * 28 本 ≈500 ms —— 而且这些活全在后端线程上，期间书架是空白的。
   * 缓存之后同一本书在同一次会话里只算一次。
   *
   * ── 缓存的东西与 key ──────────────────────────────────────────────────
   * key 用 `docKey`（内容哈希），**不用 path**：同一份文件换个位置还是同一本，
   * 而 path 改名会让缓存全废。value 是 `Promise` 而不是 `string` ——
   * 这样同一本书被连续画两次时，第二次直接复用**还没回来的那次请求**，
   * 不会并发发两遍（书架上切换筛选很容易触发）。
   *
   * ⚠ 上限 200 条，超了整张清掉。理由：这个软件的定位是个人知识库，
   *   书架超过 200 本已经不是"一屏扫过去"的场景了；而每条 ≈30 KB，
   *   200 条 ≈6 MB，正适合当上限。清掉不是错误处理，只是让内存不死涨。
   */
  private coverCache = new Map<string, Promise<string | null>>();
  /**
   * 每本书上一次"取不到首页"的具体原因。
   *
   * 为什么要单独存：`coverCache` 里失败会存成 `null`，`null` 说不出是哪一种失败，
   * 而封面角上要写的是「没有首页图」还是「文件不在了」—— 两者用户该做的事不同。
   */
  private coverFailReasons = new Map<string, 'doc_missing' | 'no_page' | 'read_failed' | 'decode_failed'>();
  /**
   * 自定义封面的 data URL 缓存（2026-11-17 晚）。
   *
   * ⚠ 与 `coverCache` **分开一张表**，键也多加了一层 `coverFile`：
   *   「取首页」的键是文档身份（图会随加工进度变），自定义封面的键是**那张图本身**
   *   （换了图就该重新取）。合成一张表的话，用户换完封面要等其他书缓存过期才看到新图。
   *   值同样是 `Promise<string | null>`，理由同上：同一张图不并发取两遍。
   */
  private customCoverCache = new Map<string, Promise<string | null>>();
  /** 封面缓存条目上限（见 `coverCache` 的说明）。 */
  private static readonly COVER_CACHE_MAX = 200;
  // ── 批 3：正文搜索结果 ──
  /**
   * 最近一次正文搜索的结果。
   *
   * `null` = 还没搜过（或搜索框已清空）。
   * ⚠ **不要**用 `hits.length === 0` 判断"没找到" —— 还要看 `indexedDocs`：
   *   一份都没建索引时，搜什么都返回 0 条，但用户该做的是"建索引"而不是"换个词"。
   */
  private searchOutcome: SearchOutcome | null = null;
  /** 正文搜索报的错（与"没找到"是两回事，必须分开显示）。 */
  private searchErr: string | null = null;
  /** 放正文结果的容器（搜索框为空时整块隐藏）。 */
  private searchBodyEl: HTMLElement | null = null;
  /** 这一轮搜索是否还在路上（用来显示"正在找…"而不是一闪而过的空结果）。 */
  private searchBusy = false;
  // ── 批 5-B：标签 ──
  /**
   * 当前选中的标签筛选（`null` = 不按标签筛）。
   *
   * 只影响显示，不改任何数据 —— 与 `filter` / `query` 同一个角色。
   * 与那两个是**叠加**关系：用户会想找"在读的、标了期末的"。
   */
  private tagFilter: string | null = null;
  /** 全局标签清单（`[标签, 用得几本]`）。`null` = 还没拉过 / 拉失败了。 */
  private allTags: [string, number][] | null = null;
  /** 标签筛选条容器（标签清单变化时只重画这一块，不重画整个书架）。 */
  private tagbarEl: HTMLElement | null = null;
  constructor(container: HTMLElement) {
    this.root = container;
    this.el = document.createElement('div');
    this.el.className = 'page page-study';
    this.root.appendChild(this.el);
    this.render();
  }

  private render(): void {
    this.el.innerHTML = '';

    // ── 顶栏：搜索框 + 上传 + 分组 + 多选 + 设置 ──
    // ★ 2026-11-12（master 拍板「左侧的学习区可以删去，和顶部的有点重复了」）：
    //   这里原本还有一个 `<h1 class="page-title">学习区</h1>`，已删除。
    //   原因：全局顶栏（TopBar）已经在左上角显示当前页名「学习区」，
    //   页面里再放一个同名的 H1 就是同一个词在一屏出现两遍。
    //   ⚠ 删的是**视觉标题**，页名没有丢：`Router.PAGE_NAMES` 仍把
    //     `#/study` 映射到「学习区」，全局顶栏据此显示，自检 phase0 也据此断言。
    //   ⚠ 删掉标题后搜索框要自己撑开（原来是靠 `.study-bar__spacer` 把它挤到左边
    //     靠 max-width 兜底），这段仍保留 —— 见 shelf.css 的 `.study-bar__search`。
    const bar = document.createElement('div');
    bar.className = 'study-bar';

    // ── 搜索框（原型 `#search`）──
    const search = document.createElement('label');
    search.className = 'study-bar__search';
    search.appendChild(createIcon('search', 'icon'));
    const searchInput = document.createElement('input');
    searchInput.type = 'search';
    // ★ 2026-11-13（批 3）：从「搜索文档名」改成「搜索文档名或正文」。
    //   旧 placeholder 是在还没有正文索引时写的，现在两者都能搜，
    //   还留旧文案等于把新功能藏起来（用户不会去敲一个他以为不存在的功能）。
    searchInput.placeholder = t('study.render.01');
    searchInput.setAttribute('aria-label', t('study.render.02'));
    searchInput.value = this.query;
    searchInput.enterKeyHint = 'search';
    searchInput.addEventListener('input', event => {
      this.cancelSearchTimer();
      if ((event as InputEvent).isComposing) return;
      if (!searchInput.value.trim()) this.applyQuery('');
      else this.searchTimer = setTimeout(() => this.applyQuery(searchInput.value), 180);
    });
    searchInput.addEventListener('keydown', e => {
      if (e.isComposing || e.keyCode === 229 || document.querySelector('dialog[open]')) return;
      if (e.key === 'Escape' && searchInput.value) searchInput.value = '';
      else if (e.key !== 'Enter') return;
      e.preventDefault();
      e.stopPropagation();
      this.applyQuery(searchInput.value);
    });
    search.appendChild(searchInput);
    bar.appendChild(search);

    const spacer = document.createElement('div');
    spacer.className = 'study-bar__spacer';
    bar.appendChild(spacer);

    const upload = document.createElement('button');
    upload.type = 'button';
    upload.className = 'btn-primary study-bar__upload';
    upload.dataset.action = 'upload';
    // 原型里主按钮**没有图标**（1068-1072 行就是一行字）。
    upload.textContent = t('study.render.03');
    bar.appendChild(upload);

    const input = document.createElement('input');
    input.type = 'file';
    input.multiple = true;
    // 2026-11-12 格式扩展：`accept` 只当"筛子"，不是白名单。
    //   ① 拖拽那条路（`onDragDropEvent`）根本不经过这个 input，所以它拦不住任何真正的导入；
    //   ② 文件框里用户切到"所有文件"仍能选到 `.doc/.xls` 这类**认得出但读不全**的格式，
    //      Rust 侧 `detect_format` 会判成 word/sheet/slides，阅读页给出"另存为"的说明卡，
    //      而不是把二进制当文本吐出一屏乱码 —— 所以不必在这里把它们藏起来。
    input.accept = ACCEPT_EXTENSIONS;
    input.title = supportedHint();
    input.hidden = true;
    input.addEventListener('change', () => {
      const files = Array.from(input.files ?? []);
      input.value = '';
      void this.importFiles(files);
    });
    upload.addEventListener('click', () => input.click());
    bar.appendChild(input);

    const newGroup = document.createElement('button');
    newGroup.type = 'button';
    newGroup.className = 'icon-btn';
    newGroup.title = t('study.render.04');
    newGroup.setAttribute('aria-label', t('study.render.05'));
    newGroup.dataset.action = 'new-group';
    newGroup.appendChild(createIcon('folder-plus', 'icon'));
    newGroup.appendChild(labelSpan(t('study.render.06')));
    newGroup.addEventListener('click', () => void this.promptCreateGroup());
    bar.appendChild(newGroup);

    // 顺序照原型：上传文档 → 新建分组 → 多选 → 设置（1080 行的 btnBulk 在 1073 的 btnNewGroup 之后）
    const bulkBtn = document.createElement('button');
    bulkBtn.type = 'button';
    bulkBtn.className = 'icon-btn';
    bulkBtn.title = t('study.render.07');
    bulkBtn.setAttribute('aria-label', t('study.render.08'));
    bulkBtn.dataset.action = 'bulk';
    bulkBtn.setAttribute('aria-pressed', 'false');
    bulkBtn.appendChild(createIcon('check-list', 'icon'));
    bulkBtn.appendChild(labelSpan(t('study.render.09')));
    bulkBtn.addEventListener('click', () => this.toggleBulk());
    bar.appendChild(bulkBtn);

    // ── 书架设置（原型 `#btnSettings` → `#drawer`）──
    const settingsBtn = document.createElement('button');
    settingsBtn.type = 'button';
    settingsBtn.className = 'icon-btn';
    settingsBtn.title = t('study.render.10');
    settingsBtn.setAttribute('aria-label', t('study.render.11'));
    settingsBtn.dataset.action = 'shelf-settings';
    settingsBtn.appendChild(createIcon('settings', 'icon'));
    settingsBtn.appendChild(labelSpan(t('study.render.12')));
    settingsBtn.addEventListener('click', () => this.drawer?.open());
    bar.appendChild(settingsBtn);

    this.el.appendChild(bar);

    // ── 面包屑 / 排序提示行（原型 `.filebar`）──
    // 原型的这一行只在**有筛选条件**时才有内容（「只看：搜索「xxx」」+ 排序提示）。
    // 没有条件时靠 CSS `:empty` 整行收起来，不占位。原型的图里书架上方就是
    // 一条细线直接接分组，没有额外的胶囊行 —— 所以那一行不要再加回来。
    const filebar = document.createElement('div');
    filebar.className = 'shelf-filebar';
    this.el.appendChild(filebar);
    this.filebarEl = filebar;

    // ── 批 3：正文搜索结果区（搜索框为空时整块隐藏）──
    // 放在面包屑下面、书架上面：用户敲完词，眼睛先看到"正文里在哪"，
    // 再往下才是按名字筛剩的那几本。
    const searchBodyBox = document.createElement('div');
    searchBodyBox.className = 'shelf-search';
    searchBodyBox.hidden = true;
    this.el.appendChild(searchBodyBox);
    this.searchBodyEl = searchBodyBox;

    // ── 批 5-B：标签筛选条（一个标签都没打过时整行收起）──
    // 放在正文结果下面、状态行上面：它是"缩小范围"的第三层
    // （搜索词 → 状态胶囊 → 标签），顺着视线往下就对了。
    // ⚠ 收起的判据是"一个标签都没有"而不是"没选中"：打过标签之后
    //   这一行常在，用户才能一键切来切去。
    const tagbar = document.createElement('div');
    tagbar.className = 'shelf-tagbar';
    tagbar.hidden = true;
    this.el.appendChild(tagbar);
    this.tagbarEl = tagbar;

    // ── 状态行（导入进度 / 错误）──
    const status = document.createElement('p');
    status.className = 'study-status';
    status.setAttribute('role', 'status');
    status.hidden = true;
    this.el.appendChild(status);
    this.statusEl = status;

    // ── 书架 ──
    const shelf = document.createElement('div');
    shelf.className = 'shelf';
    this.el.appendChild(shelf);
    this.shelfEl = shelf;

    // ── 右下角「排序 · 共 N 本」（2026-11-17）──
    // 从上面那条细行搬过来的：它是参考信息，不该占一整个横条的高度。
    // `position: fixed`（见 shelf.css），所以放在页面 DOM 的哪里都不影响布局；
    // 放这里只是为了它跟着 `.page-study` 一起被路由拆掉。
    const count = document.createElement('p');
    count.className = 'shelf-count';
    count.hidden = true;
    this.el.appendChild(count);
    this.countEl = count;

    // ── 全屏拖拽遮罩 ──
    // 原型 `.dragmask`：整屏淡青底 + 一圈 3px 青绿虚线边，中间只有「图标 + 大标题 + 一行小字」。
    // 不要做成"半透明底 + 居中胶囊卡片"—— 那是另一种风格，与原型不同形。
    const mask = document.createElement('div');
    mask.className = 'study-dragmask';
    mask.hidden = true;
    const maskInner = document.createElement('div');
    maskInner.className = 'study-dragmask__inner';
    maskInner.appendChild(createIcon('plus', 'study-dragmask__icon'));
    const maskTitle = document.createElement('p');
    maskTitle.className = 'study-dragmask__title';
    maskTitle.textContent = t('study.render.13');
    maskInner.appendChild(maskTitle);
    const maskText = document.createElement('p');
    maskText.className = 'study-dragmask__text';
    maskText.textContent = t('study.render.14');
    maskInner.appendChild(maskText);
    mask.appendChild(maskInner);
    this.el.appendChild(mask);
    this.dragMask = mask;

    // ── 书架设置抽屉 ──
    // 挂在 `this.el` 里（虽然它是 fixed 定位）：路由切走时 `unmount` 会跟着拆掉，
    // 不会像"挂到 document.body 上的浮层"那样变成孤儿节点。
    this.drawer?.dispose();
    this.drawer = new ShelfDrawer(this.el, {
      onError: (msg) => this.setStatus(msg, 'error'),
    });
    this.drawer.syncFrom(this.shelfSettings);

    // 设置是模块级单例：别的入口改了它（或首次从盘里读回来），这里要跟着重画。
    this.offPrefs?.();
    this.offPrefs = subscribeShelfSettings((s) => {
      if (this.disposed) return;
      this.shelfSettings = s;
      this.paintShelf();
    });

    // 拖拽反馈：`onDragDropEvent` 的 enter/over/leave 决定是否显示遮罩。
    void this.bindDragDrop();

    void this.refresh();
  }

  /** 拉取清单 + 书架，然后重绘。 */
  private async refresh(): Promise<void> {
    if (!this.shelfEl || this.disposed) return;
    // 卡片要全部重建 ⇒ 先把上一批的订阅摘掉（见 `untrack` 的说明）
    for (const off of this.untrack) off();
    this.untrack = [];

    try {
      this.docs = await studyDocsList();
      if (this.disposed) return;
      if (this.el.isConnected) window.dispatchEvent(new CustomEvent('kmp-shelf-updated', { detail: this.docs }));
    } catch (e) {
      if (this.disposed) return;
      // 拉不到清单必须**可见**：否则书架空着，与"真的一份文档都没有"同形。
      this.shelfEl.textContent = '';
      const p = document.createElement('p');
      p.className = 'empty empty--err';
      p.setAttribute('role', 'alert');
      p.textContent = t('study.refresh.01', { e: errText(e) });
      this.shelfEl.appendChild(p);
      const retry = document.createElement('button');
      retry.type = 'button';
      retry.className = 'btn-primary shelf-retry';
      retry.textContent = t('panelUI.retry');
      retry.addEventListener('click', () => {
        retry.disabled = true;
        void this.refresh();
      });
      this.shelfEl.appendChild(retry);
      log(`[ui:study] 清单失败 ${String(e)}`);
 // ★ 2026-11-12（拍板的 F 项）：失败也要把任务订阅接回来。
      //   上面刚把 `untrack` 清空，而 `subscribeJobs()` 原来只写在成功路径末尾
      //   ⇒ 清单只要失败一次，这本书之后所有「制作」进度就**永远不再更新**，
      //   连进度条都不会出现，看起来像功能坏了。
      //   订阅本身不依赖清单内容，接回来之后下一份任务结束还会再 `refresh()` 重试。
      this.subscribeJobs();
      return;
    }

    // 书架设置（怎么排序、卡片多大）也在这里拉一次：拉失败会回落默认值，
    // 不会挡住书架本身（详见 `shelf-prefs.ts` 的文件头）。
    this.shelfSettings = await loadShelfSettings();
    if (this.disposed) return;
    this.drawer?.syncFrom(this.shelfSettings);

    try {
      this.shelf = await loadShelf();
    } catch (e) {
      // 分组读不到不该让整个书架空掉：降级成"一堆未分组的书"，
      // 但要在状态行说清楚，否则用户会以为自己建的分组全没了。
      this.shelf = shelfOrEmpty();
      this.setStatus(t('study.refresh.02', { e: errText(e) }), 'error');
      log(`[ui:study] 书架读失败 ${String(e)}`);
    }

    if (this.disposed) return;
    this.paintShelf();
    // 标签清单与书架是两条链：标签拉不到不影响看书，
    // 但**不能假装没有标签**（`loadTags` 里失败会把 `allTags` 留在 null）。
    void this.loadTags();
    this.subscribeJobs();
    log(`[ui:study] 清单 ${this.docs.length} 份 分组 ${this.shelf.groups.length} 个`);
  }

  /**
   * 把一本书的「首页缩略图」挂到封面的 `<img>` 上（2026-11-17）。
   *
   * 失败时调 `onFail(原因)`，让视图层把原因写在封面上 —— **绝不静默留白**。
   * 静默留一张渐变底 = 用户点了「取首页」却看到「自动生成」的样子，
   * 会判定这个功能坏了（而真正的原因可能是"这本还没加工"）。
   */
  private async attachCover(
    d: StudyDocEntry,
    img: HTMLImageElement,
    onFail: (reason: 'doc_missing' | 'no_page' | 'read_failed' | 'decode_failed') => void,
  ): Promise<void> {
    const url = await this.coverUrlFor(d, onFail);
    if (url === null) return;
    // 卡片可能已经被重画掉（用户在等图的 100 ms 里切了筛选）：
    // 这时候给一个脱离文档的 `<img>` 设 src 是白费，直接放弃。
    if (!img.isConnected) return;
    img.src = url;
  }

  /**
   * 取（或复用）一本书的封面图 data URL。`null` 表示取不到（原因已经交给 `onFail`）。
   *
   * ⚠ 缓存里既可能存"成功的 URL"，也可能存"失败的 null"。后者同样要缓存：
   *   一本没加工过的书每次重画都去问一遍 IPC，等于每次切筛选都白等一次往返。
   *   它会随着用户点「补齐离线数据」而失效吗？——**会**，见 `dropCoverCache`。
   */
  private coverUrlFor(
    d: StudyDocEntry,
    onFail: (reason: 'doc_missing' | 'no_page' | 'read_failed' | 'decode_failed') => void,
  ): Promise<string | null> {
    const key = d.docKey || d.path;
    const hit = this.coverCache.get(key);
    if (hit) {
      // 复用已有结果，但**失败原因仍要说一次** —— 否则缓存命中那次封面
      // 只有渐变、没有原因，同一本书两次显示长得不一样。
      return hit.then((url) => {
        if (url === null) onFail(this.coverFailReasons.get(key) ?? 'read_failed');
        return url;
      });
    }
    const p = studyCoverThumb(d.path)
      .then((r) => {
        if (r.ok && r.data_url) return r.data_url;
        this.coverFailReasons.set(key, r.reason === 'ok' ? 'read_failed' : r.reason);
        return null;
      })
      .catch((e) => {
        // IPC 本身出错（后端崩了/命令没注册）：与"文件读不出来"是两回事，
        // 但对用户来说都是"这张图现在拿不到"，记 read_failed 并打日志。
        log(`[ui:study] 取首页封面失败 ${d.name}: ${String(e)}`);
        this.coverFailReasons.set(key, 'read_failed');
        return null;
      });
    if (this.coverCache.size >= Study.COVER_CACHE_MAX) {
      // 超上限就整张清掉（含失败记录）。不清会一路涨到几百 MB。
      this.coverCache.clear();
      this.coverFailReasons.clear();
    }
    this.coverCache.set(key, p);
    return p.then((url) => {
      if (url === null) onFail(this.coverFailReasons.get(key) ?? 'read_failed');
      return url;
    });
  }

  /**
   * 丢掉一本书的封面缓存（或全部）。
   *
   * 什么时候必须丢：这本书的页面位图**刚刚变了**（点「补齐」做完、重做、删了离线数据）。
   * 不丢的症状：用户点完「补齐」，封面还写着「没有首页图」，得重启软件才对 ——
   * 而那正是最让人怀疑"是不是没做成"的时刻。
   */
  private dropCoverCache(docKey?: string): void {
    if (docKey) {
      this.coverCache.delete(docKey);
      this.coverFailReasons.delete(docKey);
    } else {
      this.coverCache.clear();
      this.coverFailReasons.clear();
    }
  }

  // ── 自定义封面（2026-11-17 晚 · master「自定义封面要切实实现」）─────────

  /**
   * 把这本书的自定义封面图挂到 `img` 上。
   *
   * 取图走 `studyMediaDataUrl` —— 那个命令会把路径 `canonicalize` 后校验确实在
   * `media` 目录内。**不能**直接把 `coverFile` 当 URL 用：`coverFile` 是文件系统
   * 绝对路径（`D:\...\media\ab12.jpg`），webview 加载不了，硬拼 `file://` 又绕过了
   * 那层校验（手改 json 就能让它去读任意文件）。
   *
   * 失败时调 `onFail('read_failed')`：图可能被用户从 `media` 里手动删掉了。
   * 视图层收到后什么都不画（与「自动生成」一样），但这本会被记进缓存不再重试。
   */
  private async attachCustomCover(
    d: StudyDocEntry,
    img: HTMLImageElement,
    onFail: (reason: 'doc_missing' | 'no_page' | 'read_failed' | 'decode_failed') => void,
  ): Promise<void> {
    const path = d.coverFile;
    if (!path) return;
    const hit = this.customCoverCache.get(path);
    let p = hit;
    if (!p) {
      p = studyMediaDataUrl(path)
        .then((url) => (url ? url : null))
        .catch((e) => {
          log(`[ui:study] 自定义封面取不到 ${d.name}: ${String(e)}`);
          return null;
        });
      if (this.customCoverCache.size >= Study.COVER_CACHE_MAX) {
        this.customCoverCache.clear();
      }
      this.customCoverCache.set(path, p);
    }
    const url = await p;
    if (url === null) {
      onFail('read_failed');
      return;
    }
    // 与 `attachCover` 同理：等图的这段时间里卡片可能已被重画掉。
    if (!img.isConnected) return;
    img.src = url;
  }

  /**
   * 在封面上右键（或平板长按）时弹菜单。
   *
   * 菜单只有两项，且「恢复自动封面」**只在这本真的设过图时才出现** ——
   * 永远摆一个点了没反应的项，用户会怀疑是不是坏了。
   */
  private openCoverMenu(d: StudyDocEntry, x: number, y: number): void {
    const items = [
      {
        label: t('study.items.01'),
        onSelect: () => void this.pickCoverImage(d),
      },
    ];
    if (d.coverFile) {
      items.push({
        label: t('study.openCoverMenu.01'),
        onSelect: () => void this.clearCover(d),
      });
    }
    showContextMenu(x, y, items);
  }

  /**
   * 在书卡上右键（或平板长按）时弹菜单 —— 2026-11-17 布局优化。
   *
   * ── 从卡面搬进来的两件事 ──────────────────────────────────────────
   * 「加标签」和「清理离线」以前是每本书底下平铺的两颗按钮：一屏 7 本
   * ⇒ 14 颗按钮、卡面白高约 40px，而它们都是**偶尔做一次**的整理动作。
   * 搬进这里之后卡面只剩书名 / 大小 / 进度 / 标签 chip。
   *
   * ── 为什么「清理离线」按状态换文案 ────────────────────────────────
   * 面板打开着的时候，这一项必须变成「收起清理面板」—— 否则用户会把
   * 已经打开的清理面板当成"点了没反应"（面板在卡片下方，屏幕上可能看不见）。
   *
   * ⚠ 内置样例（`d.builtin`）没有可清的离线缓存，也不允许打标签以外的整理，
   *   所以对它们只给「加标签」（文档里写明「用户可能拿样例练手」）。
   */
  private openCardMenu(d: StudyDocEntry, x: number, y: number): void {
    const items: { label: string; onSelect: () => void }[] = [];

    const tagCount = this.countTags(d);
    items.push({
      label: tagCount > 0 ? t('study.openCardMenu.01', { tagCount: tagCount }) : t('study.openCardMenu.02'),
      onSelect: () => this.openTagEditor(d),
    });

    const open = this.offlinePanelState.get(d.path)?.open === true;
    if (!d.builtin) {
      items.push({
        label: open ? t('study.openCardMenu.03') : t('study.openCardMenu.04'),
        onSelect: () => void this.toggleOfflinePanel(d),
      });
    }

    showContextMenu(x, y, items);
  }

  /** 这本书现在挂了几个标签（菜单标题里显示数量用）。 */
  private countTags(d: StudyDocEntry): number {
    return this.shelf.entries[d.docKey]?.tags?.length ?? 0;
  }

  /**
   * 选一张本地图片当这本书的封面。
   *
   * ── 为什么用隐藏的 `<input type="file">` 而不是 Tauri 的文件对话框 ──────
   * 本项目**没有装** `plugin-dialog`（`package.json` 里确认过）。为了选一张封面图
   * 引入一个插件不划算，而 `<input type="file">` 在 WebView2 里就是打开系统选图框，
   * 拿到的是 `File` 对象（走内存 → base64，不碰路径）。项目里已有同一做法的先例
   * （`study/annot/imagebox.ts` 的 `pickFile`）。
   *
   * ⚠ `input.value = ''` 必须在 `click()` 之前：不清空的话，用户第一次选了 A.jpg，
   *   再想选 A.jpg 一次，`change` 不会触发（浏览器认为值没变）—— 看起来就是"点了没反应"。
   */
  private pickCoverImage(d: StudyDocEntry): Promise<void> {
    return new Promise<void>((resolve) => {
      const input = document.createElement('input');
      input.type = 'file';
      input.accept = 'image/*';
      input.style.display = 'none';
      document.body.appendChild(input);
      const done = () => {
        input.remove();
        resolve();
      };
      input.addEventListener('change', () => {
        const file = input.files?.[0] ?? null;
        if (!file) {
          done();
          return;
        }
        const reader = new FileReader();
        reader.addEventListener('error', () => {
          this.setStatus(t('study.pickCoverImage.01', { p1: String(reader.error) }), 'error');
          done();
        });
        reader.addEventListener('load', () => {
          const dataUrl = typeof reader.result === 'string' ? reader.result : '';
          if (!dataUrl) {
            this.setStatus(t('study.pickCoverImage.02'), 'error');
            done();
            return;
          }
          void studyDocCoverSet(d.path, dataUrl)
            .then(() => {
              // 换完立刻清缓存再重画：不清的话卡片还挂着上一张图，
              // 用户会以为"没换成"而再点一次。
              this.customCoverCache.clear();
              this.dropCoverCache(d.docKey);
              this.setStatus(t('study.pickCoverImage.03', { name: d.name }), 'info');
              return this.refresh();
            })
            .catch((e) => {
              this.setStatus(t('study.pickCoverImage.04', { e: errText(e) }), 'error');
            })
            .finally(done);
        });
        reader.readAsDataURL(file);
      });
      // 用户按取消：`change` 不触发，只能靠 `cancel`（Chromium 113+ 支持）。
      // 不支持时 `input` 会一直挂在 body 上（隐藏的、无害），下次调用会再建一个。
      input.addEventListener('cancel', () => done());
      input.value = '';
      input.click();
    });
  }

  /** 清掉这本书的自定义封面，回到「自动生成」。 */
  private async clearCover(d: StudyDocEntry): Promise<void> {
    try {
      await studyDocCoverClear(d.path);
      this.customCoverCache.clear();
      this.dropCoverCache(d.docKey);
      this.setStatus(t('study.clearCover.01', { name: d.name }), 'info');
      await this.refresh();
    } catch (e) {
      this.setStatus(t('study.clearCover.02', { e: errText(e) }), 'error');
    }
  }

  /** 只重画书架（不动订阅）。 */
  private paintShelf(): void {
    if (!this.shelfEl) return;
    this.paintResume();
    const hooks: ShelfViewHooks = {
      onOpen: (d) => this.open(d),
      onUpload: () => this.el.querySelector<HTMLInputElement>('.study-bar input[type="file"]')?.click(),
      onClearFilters: () => this.clearShelfFilters(),
      onCreateGroup: () => void this.promptCreateGroup(),
      onRenameGroup: (g) => void this.promptRenameGroup(g),
      onDeleteGroup: (g) => void this.confirmDeleteGroup(g),
      onReorderGroups: (ids) => void this.reorder(ids),
      onMoveDoc: (docPath, groupId) => void this.moveDocTo(docPath, groupId),
      onToggleCollapse: (key) => this.toggleCollapse(key),
      onDeleteDoc: (d, alsoOffline) => void this.confirmDeleteDoc(d, alsoOffline),
      // 清理离线数据的入口：**只在面板已打开时**才往卡面里挂。
      // 2026-11-17 布局优化前它是一颗常驻按钮（加上「加标签」一屏 14 个按钮，
      // 把书卡撑高 40px）。现在入口在卡面右键菜单里（见 `openCardMenu`），
      // 卡面只在**用户确实点了清理**之后才长出那块三段式面板。
      extraFor: (d) => {
        if (d.builtin) return null;
        const st = this.offlinePanelState.get(d.path);
        return st?.open ? this.offlineEntry(d) : null;
      },
      // 多选：点卡片 = 选中/取消选中（分流在视图层，见 `bookNode` 的注释）
      onToggleSelect: (d) => this.toggleSelect(d),
      onSelectGroup: (list, on) => this.selectMany(list, on),
      // 加工操作（B10）：这两个只是把请求递进 bitmap-job 的队列，界面跟着总线走。
      onFillBitmaps: (d) => this.fillBitmaps(d),
      onCancelJob: (d) => this.cancelJob(d),
      // 批 5-B：标签编辑面板
      onEditTags: (d) => this.openTagEditor(d),
      // 2026-11-17：「取首页」封面真的去取图（以前只写了个没人用的 data-cover 属性）
      attachCoverImage: (d, img, onFail) => void this.attachCover(d, img, onFail),
      // 2026-11-17 晚：自定义封面（master「自定义封面要切实实现」）
      attachCustomCover: (d, img, onFail) => void this.attachCustomCover(d, img, onFail),
      onCoverMenu: (d, x, y) => this.openCoverMenu(d, x, y),
      // 2026-11-17 布局优化：卡面右键 / 平板长按 → 加标签、清理离线
      onCardMenu: (d, x, y) => this.openCardMenu(d, x, y),
    };
    const results = renderShelf(
      this.shelfEl,
      {
        docs: this.docs,
        shelf: this.shelf,
        settings: this.shelfSettings,
        collapsed: this.collapsed,
        failedPaths: this.failed,
        bulk: this.bulk,
        selected: this.selected,
        filter: this.filter,
        query: this.query,
        tagFilter: this.tagFilter,
      },
      hooks,
    );
    this.paintFilebar(results);
    this.paintBulkBar();
    this.paintTagbar();
  }

  private paintResume(): void {
    this.el.querySelector('.resume-reading')?.remove();
    if (this.bulk || this.query.trim() || this.tagFilter || this.filter !== 'all') return;
    const docs = this.docs.filter(d => this.shelfSettings.showBuiltin || !d.builtin);
    const doc = docs.sort((a,b) => b.lastReadAt - a.lastReadAt)[0];
    if (!doc) return;
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'resume-reading';
    const cover = document.createElement('span');
    cover.className = 'book-spine';
    cover.append(createIcon('book', 'icon'));
    const info = document.createElement('span');
    info.className = 'book-info';
    const title = document.createElement('strong');
    title.textContent = doc.name;
    title.title = doc.name;
    const status = document.createElement('span');
    status.textContent = doc.lastReadPage
      ? t('learn.stopped', { n: doc.lastReadPage })
      : doc.format.toUpperCase();
    if (doc.readPages > doc.lastReadPage) {
      status.append(' · ' + t('learn.furthest', { n: doc.readPages }));
    }
    info.append(t(doc.lastReadAt ? 'learn.recent' : 'learn.start'), title, status);
    const go = document.createElement('span');
    go.className = 'resume-action';
    go.textContent = t(doc.lastReadAt ? 'learn.resume' : 'learn.read');
    button.append(cover, info, go);
    button.addEventListener('click', () => this.open(doc));
    this.el.prepend(button);
  }

  // ── 批 5-B：标签 ───────────────────────────────────────────────────

  /** 拉一次全局标签清单（用于筛选条）。失败时**不装作没有标签**。 */
  private async loadTags(): Promise<void> {
    try {
      const all = await loadAllTags();
      this.allTags = all;
    } catch (e) {
      // 拉不到就保持 `null` —— 筛选条据此说「暂时读不到标签」，
      // 而不是把这一行收起来冒充「一个标签都没打过」。
      this.allTags = null;
      log(`[ui:study] 标签清单读取失败 ${String(e)}`);
    }
    this.paintTagbar();
  }

  /**
   * 重画标签筛选条。
   *
   * 三种状态必须分开（与正文搜索同一条纪律）：
   * - `allTags === null` 且还没拉过 ⇒ 不画（首帧）；
   * - 拉成功了但一个标签都没有 ⇒ 整行收起，不占位；
   * - 拉失败 ⇒ 只画一行灰字说明，**不许收起**（收起会让用户以为没标签）。
   */
  private paintTagbar(): void {
    const host = this.tagbarEl;
    if (!host) return;
    host.textContent = '';

    const all = this.allTags;
    if (all === null) {
      host.hidden = true;
      return;
    }
    if (all.length === 0) {
      host.hidden = true;
      if (this.tagFilter) this.tagFilter = null;
      return;
    }
    host.hidden = false;

    const label = document.createElement('span');
    label.className = 'shelf-tagbar__label';
    label.textContent = t('study.paintTagbar.01');
    host.appendChild(label);

    const chips = document.createElement('div');
    chips.className = 'shelf-tagbar__chips';

    const mk = (text: string, active: boolean, onClick: () => void, tone: number | null): void => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'shelf-tagbar__chip';
      b.textContent = text;
      b.setAttribute('aria-pressed', active ? 'true' : 'false');
      if (tone !== null) b.dataset.tone = String(tone);
      if (active) b.classList.add('is-on');
      const index = chips.childElementCount;
      b.addEventListener('click', () => {
        onClick();
        host.querySelectorAll<HTMLButtonElement>('.shelf-tagbar__chip')[index]?.focus({ preventScroll: true });
      });
      chips.appendChild(b);
    };

    mk(t('study.paintTagbar.02'), this.tagFilter === null, () => {
      this.tagFilter = null;
      this.paintShelf();
    }, null);

    for (const [tag, count] of all) {
      const active = this.tagFilter === tag;
      mk(t('study.renderTagBar.07', { tag: tag, count: count }), active, () => {
        // 再点一次同一个标签 = 取消筛选（用户不用去点「全部」）。
        this.tagFilter = active ? null : tag;
        this.paintShelf();
      }, tagTone(tag));
    }

    host.appendChild(chips);
  }

  /**
   * 打开某份文档的标签编辑面板。
   *
   * 为什么用自绘面板而不是 `window.prompt`（分组那边用的是 prompt）：
   * 标签是**多值**，一次要改一排，prompt 只能输一个字符串，
   * 用它就得规定"用逗号分隔"—— 而标签里本来就可能带标点。
   *
   * 交互：一个输入框 + 回车/点「加上」追加；已加的标签是一排可点掉的 chip；
   * 保存时才一次 `study_doc_tags_set`（后端是整体替换语义）。
   */
  private openTagEditor(d: StudyDocEntry): void {
    const cur = [...(this.shelf.entries[d.docKey]?.tags ?? [])];
    const draft: string[] = [...cur];

    const overlay = document.createElement('div');
    overlay.className = 'tag-editor';

    const box = document.createElement('div');
    box.className = 'tag-editor__box';
    overlay.appendChild(box);

    const title = document.createElement('p');
    title.className = 'tag-editor__title';
    title.textContent = t('study.openTagEditor.01', { name: d.name });
    box.appendChild(title);

    const hint = document.createElement('p');
    hint.className = 'tag-editor__hint';
    hint.textContent = t('study.openTagEditor.02');
    box.appendChild(hint);

    const list = document.createElement('div');
    list.className = 'tag-editor__list';
    box.appendChild(list);

    const err = document.createElement('p');
    err.className = 'tag-editor__err';
    err.hidden = true;
    box.appendChild(err);

    const row = document.createElement('div');
    row.className = 'tag-editor__row';
    const input = document.createElement('input');
    input.type = 'text';
    input.className = 'tag-editor__input';
    input.placeholder = t('study.openTagEditor.03');
    input.maxLength = MAX_TAG_INPUT_CHARS;
    row.appendChild(input);
    const addBtn = document.createElement('button');
    addBtn.type = 'button';
    addBtn.className = 'btn-ghost tag-editor__add';
    addBtn.textContent = t('study.openTagEditor.04');
    row.appendChild(addBtn);
    box.appendChild(row);

    const actions = document.createElement('div');
    actions.className = 'tag-editor__actions';
    const cancel = document.createElement('button');
    cancel.type = 'button';
    cancel.className = 'btn-ghost';
    cancel.textContent = t('study.openTagEditor.05');
    const save = document.createElement('button');
    save.type = 'button';
    save.className = 'btn-primary';
    save.textContent = t('study.openTagEditor.06');
    actions.append(cancel, save);
    box.appendChild(actions);

    const paintList = (): void => {
      list.textContent = '';
      if (draft.length === 0) {
        const empty = document.createElement('p');
        empty.className = 'tag-editor__empty';
        empty.textContent = t('study.paintList.01');
        list.appendChild(empty);
        return;
      }
      for (const tg of draft) {
        const chip = document.createElement('button');
        chip.type = 'button';
        chip.className = 'book__tag tag-editor__chip';
        chip.dataset.tone = String(tagTone(tg));
        chip.title = t('study.paintList.02');
        chip.textContent = `${tg} ✕`;
        chip.addEventListener('click', () => {
          const i = draft.indexOf(tg);
          if (i >= 0) draft.splice(i, 1);
          paintList();
        });
        list.appendChild(chip);
      }
    };

    const showErr = (msg: string): void => {
      err.textContent = msg;
      err.hidden = false;
    };

    const addNow = (): void => {
      const v = input.value.trim();
      if (!v) return;
      if (draft.includes(v)) {
        showErr(t('study.addNow.01', { v: v }));
        return;
      }
      if (draft.length >= MAX_TAGS_PER_DOC) {
        showErr(t('study.addNow.02', { MAX_TAGS_PER_DOC: MAX_TAGS_PER_DOC }));
        return;
      }
      draft.push(v);
      input.value = '';
      err.hidden = true;
      paintList();
    };

    addBtn.addEventListener('click', addNow);
    input.addEventListener('keydown', (ev) => {
      if (ev.key === 'Enter') {
        ev.preventDefault();
        addNow();
      }
    });

    const close = (): void => {
      overlay.remove();
      document.removeEventListener('keydown', onKey, true);
    };
    const onKey = (ev: KeyboardEvent): void => {
      if (ev.key === 'Escape') {
        ev.preventDefault();
        close();
      }
    };
    document.addEventListener('keydown', onKey, true);

    cancel.addEventListener('click', close);
    overlay.addEventListener('click', (ev) => {
      if (ev.target === overlay) close();
    });

    save.addEventListener('click', () => {
      save.disabled = true;
      save.textContent = t('study.openTagEditor.07');
      void setDocTags(d.path, draft)
        .then((clean) => {
          // 后端会再收口一次（去重、截断、压空白）⇒ 用返回的那份刷新本地，
          // 否则界面上的可能与真正存下来的不一致。
          const e = this.shelf.entries[d.docKey];
          if (e) e.tags = clean;
          close();
          this.paintShelf();
          void this.loadTags();
          this.setStatus(t('study.openTagEditor.08', { name: d.name, p1: clean.length > 0 ? clean.join('、') : t('study.openTagEditor.12') }), 'info');
        })
        .catch((e) => {
          save.disabled = false;
          save.textContent = t('study.openTagEditor.10');
          showErr(t('study.openTagEditor.11', { e: errText(e) }));
          log(`[ui:study] 标签保存失败 ${d.name} ${String(e)}`);
        });
    });

    paintList();
    this.el.appendChild(overlay);
    input.focus();
  }

  // ── 批 3：正文搜索（数据层在 `study/search-store.ts`）──────────────────

  private cancelSearchTimer(): void {
    if (this.searchTimer !== null) clearTimeout(this.searchTimer);
    this.searchTimer = null;
  }

  private clearShelfFilters(): void {
    this.filter = 'all';
    this.tagFilter = null;
    const input = this.el.querySelector<HTMLInputElement>('.study-bar__search input');
    if (input) input.value = '';
    this.applyQuery('', true);
    input?.focus({ preventScroll: true });
  }

  private applyQuery(value: string, force = false): void {
    this.cancelSearchTimer();
    if (!force && value === this.query) return;
    this.query = value;
    this.paintShelf();
    if (value.trim()) this.runBodySearch(value);
    else {
      this.searchOutcome = null;
      this.searchErr = null;
      this.searchBusy = false;
      this.paintSearchBody();
    }
  }

  /**
   * 跑一次正文搜索。
   *
   * 为什么要 `searchBusy`：后端在库大时可能几十毫秒才回，中间这段时间
   * 结果区是空的。不显示"正在找…"的话，用户会以为已经搜完了、什么都没有。
   */
  private runBodySearch(q: string): void {
    this.searchBusy = true;
    this.searchErr = null;
    this.paintSearchBody();
    // 书架输入框已经防抖过一次。清空、切走时，迟到的结果也不应再写回。
    searchNow(q, null, (out, err) => {
      if (this.disposed || q !== this.query) return;
      this.searchBusy = false;
      this.searchOutcome = out;
      this.searchErr = err;
      this.paintSearchBody();
    });
  }

  /** 重画正文搜索结果区。 */
  private paintSearchBody(): void {
    const host = this.searchBodyEl;
    if (!host) return;
    // 页面可能已经切走了：搜索是异步的，回来时这张页面可能已经不在路由上。
    // 不挡的话会把结果画进一棵已经摘下来的 DOM（看不见，但会一直占着内存）。
    if (this.disposed) return;
    host.textContent = '';

    // 搜索框为空 ⇒ 整块收起来（不占位、不留白）。
    if (this.query.trim() === '') {
      host.hidden = true;
      return;
    }
    host.hidden = false;

    const head = document.createElement('div');
    head.className = 'shelf-search__head';

    // ① 后端报错：原样显示错误，**绝不**折成"没找到"。
    if (this.searchErr) {
      const note = document.createElement('p');
      note.className = 'shelf-search__note shelf-search__note--err';
      note.textContent = t('study.paintSearchBody.01', { searchErr: this.searchErr });
      host.appendChild(note);
      return;
    }

    // ② 还在路上
    if (this.searchBusy) {
      const note = document.createElement('p');
      note.className = 'shelf-search__note';
      note.textContent = t('study.paintSearchBody.02', { p1: this.query.trim() });
      host.appendChild(note);
      return;
    }

    const out = this.searchOutcome;
    if (!out) return;

    const q = this.query.trim();
    const hits = out.hits;

    // ③ 一份都没建索引：这是与"没找到"完全不同的结论，必须分开说。
    if (out.indexedDocs === 0) {
      const note = document.createElement('p');
      note.className = 'shelf-search__note';
      note.textContent =
        t('study.paintSearchBody.03');
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'btn-ghost shelf-search__build';
      btn.dataset.action = 'build-index';
      btn.textContent = t('study.paintSearchBody.04');
      btn.addEventListener('click', () => void this.buildIndexAndRetry(btn));
      note.appendChild(btn);
      host.appendChild(head);
      host.appendChild(note);
      return;
    }

    // ④ 真没搜到
    if (hits.length === 0) {
      const note = document.createElement('p');
      note.className = 'shelf-search__note';
      note.textContent = out.indexedDocs > 0
        ? t('study.paintSearchBody.05', { q: q, indexedDocs: out.indexedDocs })
        : t('study.paintSearchBody.06', { q: q });
      host.appendChild(note);
      return;
    }

    // ⑤ 有结果
    const title = document.createElement('p');
    title.className = 'shelf-search__title';
    title.textContent = out.truncated
      ? t('study.paintSearchBody.07', { total: out.total, length: hits.length, tookMs: out.tookMs })
      : t('study.paintSearchBody.08', { total: out.total, tookMs: out.tookMs });
    head.appendChild(title);
    host.appendChild(head);

    const list = document.createElement('div');
    list.className = 'shelf-search__list';
    for (const hit of hits) {
      const row = document.createElement('button');
      row.type = 'button';
      row.className = 'shelf-search__hit';
      row.title = t('study.paintSearchBody.09');

      const name = document.createElement('span');
      name.className = 'shelf-search__hit-name';
      name.textContent = hit.name;
      row.appendChild(name);

      const where = document.createElement('span');
      where.className = 'shelf-search__hit-where';
      where.textContent = hit.page > 0 ? t('study.paintSearchBody.10', { page: hit.page }) : t('study.paintSearchBody.11');
      row.appendChild(where);

      const snip = document.createElement('span');
      snip.className = 'shelf-search__hit-snippet';
      snip.textContent = hit.snippet;
      row.appendChild(snip);

      row.addEventListener('click', () => {
        window.location.hash = hashForHit(hit);
      });
      list.appendChild(row);
    }
    host.appendChild(list);
  }

  /**
   * 点「建立正文索引」：建完索引后按同一个词重搜。
   *
   * 按钮点下去会变成「正在建立…」并禁用 —— 建索引是几十到几百毫秒的事，
   * 不给反馈的话用户会以为没点上、连点好几次。
   */
  private async buildIndexAndRetry(btn: HTMLButtonElement): Promise<void> {
    btn.disabled = true;
    btn.textContent = t('study.buildIndexAndRetry.01');
    try {
      const built = await ensureIndexed();
      log(`[ui:study] 正文索引建好 ${built} 份`);
      if (this.disposed) return;
      resetSearchCache();
      if (this.query.trim()) this.runBodySearch(this.query);
    } catch (e) {
      this.searchBusy = false;
      this.searchErr = errText(e);
      this.paintSearchBody();
    }
  }

  /** 筛选时显示匹配数量，右下角始终按整个书架统计。 */
  private paintFilebar(results: { count: number; total: number }): void {
    const host = this.filebarEl;
    if (!host) return;
    host.textContent = '';

    const bits: string[] = [];
    const q = this.query.trim();
    if (q) bits.push(t('study.paintFilebar.01', { q: q }));
    if (this.filter !== 'all') bits.push(shelfFilterLabel(this.filter));
    // 批 5-B：标签筛选也要写进面包屑 —— 标签条有自己的「全部」按钮，
    // 但用户从分组视图滑回来时不一定看得到那一行（它可能滚上去了）。
    if (this.tagFilter) bits.push(`#${this.tagFilter}`);
    if (bits.length > 0) {
      const crumb = document.createElement('button');
      crumb.type = 'button';
      crumb.className = 'shelf-filebar__crumb';
      crumb.title = t('study.paintFilebar.02');
      crumb.appendChild(createIcon('close', 'icon'));
      const span = document.createElement('span');
      span.textContent = t('study.paintFilebar.03', { p1: bits.join(' / ') });
      crumb.appendChild(span);
      crumb.setAttribute('aria-label', crumb.title + ' · ' + span.textContent);
      crumb.addEventListener('click', () => this.clearShelfFilters());
      const count = document.createElement('span');
      count.className = 'shelf-filebar__info';
      count.setAttribute('role', 'status');
      count.textContent = t('study.matches', results);
      host.append(crumb, count);
    }
    this.paintShelfCount(results.total);
  }

  /**
   * 右下角那句「导入时间 倒序 · 共 N 本」（2026-11-17）。
   *
   * 单独一个方法而不是塞进 `paintFilebar`：它俩的更新时机不同 ——
   * 面包屑跟着"筛选条件"变，统计字跟着"排序/总数"变，但两者在
   * `paintShelf()` 里都会走一遍，所以直接由 `paintFilebar()` 顺带调。
   */
  private paintShelfCount(total: number): void {
    const host = this.countEl;
    if (!host) return;
    const SORT_TEXT: Record<string, string> = {
      added: t('study.SORT_TEXT.01'),
      read: t('study.SORT_TEXT.02'),
      name: t('study.SORT_TEXT.03'),
      size: t('study.SORT_TEXT.04'),
      pages: t('study.SORT_TEXT.05'),
    };
    host.textContent = t('study.paintShelfCount.01', { p1: SORT_TEXT[this.shelfSettings.sort] ?? t('study.paintShelfCount.02'), p2: this.shelfSettings.dir === 'asc' ? t('study.paintShelfCount.03') : t('study.paintShelfCount.04'), length: total });
    // 书架空着时不显示：那时候页面上是「还没有书」的大空态，
    // 右下角再飘一句「共 0 本」是重复且多余的。
    host.hidden = total === 0 || this.bulk;
  }

  // ── 分组操作 ────────────────────────────────────────────────────
  //
  // ⚠ 这里用 `window.prompt` / `window.confirm` 而不是自绘抽屉：
  //   项目里已经有 `Settings.ts` 的 `window.confirm(SEARCH_PRIVACY_NOTICE)` 先例，
  //   自绘弹层要处理焦点陷阱 / Esc / 点外关闭，为一个"改个名字"不值得。
  //   真正的对话框以后可以替换，接口（`promptCreateGroup` 等）不用动。

  private async promptCreateGroup(): Promise<void> {
    const name = window.prompt(t('study.name.01'), '');
    if (name === null) return;
    const trimmed = name.trim();
    if (!trimmed) return;
    try {
      await createGroup(trimmed);
      this.shelf = shelfOrEmpty();
      await this.reloadShelf();
      this.setStatus(t('study.promptCreateGroup.01', { trimmed: trimmed }), 'info');
    } catch (e) {
      this.setStatus(t('study.promptCreateGroup.02', { e: errText(e) }), 'error');
    }
  }

  private async promptRenameGroup(g: ShelfGroup): Promise<void> {
    const name = window.prompt(t('study.name.02'), g.name);
    if (name === null) return;
    const trimmed = name.trim();
    if (!trimmed || trimmed === g.name) return;
    try {
      await renameGroup(g.id, trimmed);
      await this.reloadShelf();
    } catch (e) {
      this.setStatus(t('study.promptRenameGroup.01', { e: errText(e) }), 'error');
    }
  }

  private async confirmDeleteGroup(g: ShelfGroup): Promise<void> {
    const ok = window.confirm(
      t('study.ok.01', { name: g.name }),
    );
    if (!ok) return;
    try {
      const moved = await deleteGroup(g.id);
      await this.reloadShelf();
      this.setStatus(
        moved > 0 ? t('study.confirmDeleteGroup.01', { name: g.name, moved: moved }) : t('study.confirmDeleteGroup.02', { name: g.name }),
        'info',
      );
    } catch (e) {
      this.setStatus(t('study.confirmDeleteGroup.03', { e: errText(e) }), 'error');
    }
  }

  private async reorder(ids: string[]): Promise<void> {
    try {
      await orderGroups(ids);
      await this.reloadShelf();
    } catch (e) {
      this.setStatus(t('study.reorder.01', { e: errText(e) }), 'error');
      await this.reloadShelf();
    }
  }

  private async moveDocTo(docPath: string, groupId: string | null): Promise<void> {
    try {
      await moveDoc(docPath, groupId);
      await this.reloadShelf();
    } catch (e) {
      this.setStatus(t('study.moveDocTo.01', { e: errText(e) }), 'error');
    }
  }

  private toggleCollapse(key: string): void {
    if (this.collapsed.has(key)) this.collapsed.delete(key);
    else this.collapsed.add(key);
    if (this.bulk) this.paintBulkBar();
  }

  /** 强制重拉书架并重画（分组操作后调用）。 */
  private async reloadShelf(): Promise<void> {
    try {
      this.shelf = await loadShelf(true);
    } catch (e) {
      log(`[ui:study] 书架重拉失败 ${String(e)}`);
    }
    this.paintShelf();
  }

  // ── 删除 ────────────────────────────────────────────────────────

  private async confirmDeleteDoc(d: StudyDocEntry, alsoOffline: boolean): Promise<void> {
    // 2026-11-13 起：删除 = **移进回收站**，不再是直接抹掉。
    // 所以文案改成如实说"能找回"，并且告诉用户去哪儿找（设置 → 维护 → 回收站）。
    // ⚠ 仍然必须说清"离线页面缓存清了就真没了" —— 那部分不进回收站（几百 MB 位图），
    //   是这条提示里唯一不可恢复的东西，不能含糊。
    const tail = alsoOffline
      ? t('study.tail.01')
      : t('study.tail.02');
    const ok = window.confirm(
      t('study.ok.02', { name: d.name, tail: tail }),
    );
    if (!ok) return;
    try {
      await this.deleteDoc(d, alsoOffline);
      this.selected.delete(d.path);
      // 这一份的回收站清单已经变了 ⇒ 冷一次，下次进设置页重新问后端。
      resetTrashCache();
      await this.refresh();
      this.setStatus(t('study.confirmDeleteDoc.01', { name: d.name }), 'info');
    } catch (e) {
      this.setStatus(t('study.confirmDeleteDoc.02', { e: errText(e) }), 'error');
    }
  }

  /** 真正的删除调用。`alsoOffline` 决定是否连离线页面缓存一起清。 */
  private async deleteDoc(d: StudyDocEntry, alsoOffline: boolean): Promise<void> {
    await studyDocDelete(d.path, alsoOffline);
    // 缓存已经跟着删了 ⇒ 这一份的面板再点开会显示 0 字节，留着只会误导。
    if (alsoOffline) this.offlinePanelState.delete(d.path);
  }

  // ── 清理离线数据（三段式）────────────────────────────────────────
  //
  // ⚠ 本项目所有改写磁盘的 UI 都是这条纪律：**先给影响面，再执行**。
  //   守门测试 `study_offline_clear_guard_tests` 钉死三件事：
  //   ① 唯一的那次删除必须排在影响面统计**之后**；
  //   ② 删除只能挂在「点了才执行」的确认按钮上，不能一点即删；
  //   ③ 按钮文案里必须有「确认」，用户在看数字时就该知道这是删除。
  //
  // 为什么不用对话框确认（像删除文档那样）而要在卡片里展开一块面板：
  //   影响面是**几个数字**（多少页位图、多少字节），`window.confirm` 只能给一句
  //   话，用户看不到"到底能腾出多少"。数字得摆在那儿，他才有依据点下去。

  /** 每份文档的清理面板状态（只在打开过之后存在）。 */
  private offlinePanelState = new Map<
    string,
    { open: boolean; stats: OfflineStatsDto | null; err: string; last: string }
  >();

  /**
   * 卡片操作区里那块「清理离线数据」：
   * 收起时是一个「清理离线」按钮，展开后是「影响面 → 确认清理」两段。
   *
   * ⚠ 这段 DOM 必须留在 Study.ts（不能挪进 shelf-view.ts）：
   *   `study_offline_clear_guard_tests` 用 `include_str!` 扫的就是本文件，
   *   它要确认「确认清理」这几个字与那次删除出现在**同一处**。
   *   挪走不会报错，只会让这条纪律静默失效。
   */
  private offlineEntry(d: StudyDocEntry): HTMLElement {
    const wrap = document.createElement('div');
    wrap.className = 'book__clean-wrap';
    const st = this.offlinePanelState.get(d.path);

    const openBtn = document.createElement('button');
    openBtn.type = 'button';
    openBtn.className = 'book__clean';
    openBtn.title = t('study.offlineEntry.01');
    openBtn.textContent = st?.open ? t('study.offlineEntry.02') : t('study.offlineEntry.03');
    openBtn.dataset.action = 'clean-offline';
    openBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      void this.toggleOfflinePanel(d);
    });
    wrap.appendChild(openBtn);

    if (!st?.open) return wrap;

    const box = document.createElement('div');
    box.className = 'book__clean-panel';

    const note = document.createElement('p');
    note.className = 'book__clean-note';
    if (st.err) {
      note.classList.add('book__clean-note--err');
      note.textContent = st.err;
    } else if (st.stats) {
      note.textContent = humanStats(st.stats);
    } else {
      note.textContent = t('study.offlineEntry.04');
    }
    box.appendChild(note);

    const promise = document.createElement('p');
    promise.className = 'book__clean-note';
    // 这句话是给用户看的承诺，也是守门测试钉住的锚点（Q3-a 第二条纪律）
    promise.textContent = t('study.offlineEntry.05');
    box.appendChild(promise);

    if (st.last) {
      const done = document.createElement('p');
      done.className = 'book__clean-note book__clean-note--ok';
      done.textContent = st.last;
      box.appendChild(done);
    }

    // 首次渲染时面板里还没有影响面：说清"点一下会先算账"，
    // 而不是放一个点下去就删的按钮（那正是判据要拦的东西）。
    if (st.stats) {
      // 统计结果到了 ⇒ 由这里画出「确认清理」。
 // ★ 2026-11-12（拍板的 F 项）：以前确认按钮是
      //   `toggleOfflinePanel()` 算完统计后**事后往 DOM 里塞**的
      //   （`querySelector` 找 `.book__clean-panel`，找不到就 `if (panel)` 什么都不做），
      //   而那段时间里书架只要重绘一次（切换筛选、来一条任务进度、开关搜索……），
      //   按钮就永远不出现了 —— 用户只看得到「正在统计占用…」一直转。
      //   现在走正规通道：统计结果存进 `offlinePanelState`，由 `paintShelf()` 重画。
      box.appendChild(this.offlineConfirm(d));
    } else {
      const hint = document.createElement('p');
      hint.className = 'book__clean-note';
      hint.textContent = t('study.offlineEntry.06');
      box.appendChild(hint);
    }

    wrap.appendChild(box);
    return wrap;
  }

  private async toggleOfflinePanel(d: StudyDocEntry): Promise<void> {
    const cur = this.offlinePanelState.get(d.path);
    if (cur?.open) {
      this.offlinePanelState.set(d.path, { ...cur, open: false });
      this.paintShelf();
      return;
    }
    this.offlinePanelState.set(d.path, { open: true, stats: null, err: '', last: cur?.last ?? '' });
    this.paintShelf();
    this.setStatus(t('study.toggleOfflinePanel.01', { name: d.name }), 'progress');
    try {
      // 影响面：**执行之前**把「会删掉多少」摆到用户眼前。
      // 这个数字只算一次，确认按钮用的就是这一份结果 ——
      // 面板打开到点确认之间缓存又多了几页，差额会一并清掉，不会漏。
      const before = await studyOfflineStats(d.path);
      this.offlinePanelState.set(d.path, {
        open: true,
        stats: before,
        err: '',
        last: cur?.last ?? '',
      });
      this.paintShelf();
      this.setStatus('', 'info');
    } catch (e) {
      this.offlinePanelState.set(d.path, {
        open: true,
        stats: null,
        err: t('study.toggleOfflinePanel.02', { e: errText(e) }),
        last: '',
      });
      this.paintShelf();
      log(`[ui:study] 离线占用读取失败 ${String(e)}`);
    }
  }

  /**
   * 「确认清理」那颗按钮（只在统计结果到齐后出现）。
   *
   * ⚠ 这一段必须留在 `Study.ts`、并且**排在 `toggleOfflinePanel()` 之后**：
   *   `study_offline_clear_guard_tests` 用 `include_str!` 扫本文件，要求
   *   「统计占用」那句调用出现在「执行删除」那句调用之前、
   *   且删除那一行**上方 40 行内**必须有 `.addEventListener('click'`。
   *   挪走或提前都不会报错，只会让这条纪律静默失效。
   *   （注意：本注释里刻意不写那两句调用的完整写法，否则会被判成"多了一个删除入口"。）
   */
  private offlineConfirm(d: StudyDocEntry): HTMLElement {
    const st = this.offlinePanelState.get(d.path);

    const confirm = document.createElement('button');
    confirm.type = 'button';
    confirm.className = 'book__clean-confirm';
    // 文案得让用户在看数字时就明白按下去是删除，而不是「刷新统计」。
    confirm.textContent = t('study.offlineConfirm.01');
    confirm.disabled =
      !st?.stats ||
      (st.stats.bitmapPages + st.stats.ocrPages === 0 &&
        st.stats.bitmapBytes + st.stats.ocrBytes === 0);
    confirm.addEventListener('click', async (ev) => {
      ev.stopPropagation();
      this.setStatus(t('study.offlineConfirm.02', { name: d.name }), 'progress');
      try {
        // 执行：只清位图/OCR 缓存。**卡片不会被删** —— 卡片是用户的知识资产，
        // 缓存只是派生数据，两者混在一起删等于替用户做决定。
        const freed = await studyOfflineClear(d.path);
        this.offlinePanelState.set(d.path, {
          open: false,
          stats: null,
          err: '',
          last: t('study.offlineConfirm.03', { p1: humanStats(freed) }),
        });
        this.setStatus(t('study.offlineConfirm.04', { name: d.name, p1: humanStats(freed) }), 'info');
        // 缓存没了 ⇒ 这份文档回到「未加工」，角标与进度要重算。
        // ⚠ 封面缓存也必须作废：位图被清掉了，「取首页」现在真的取不到了。
        //   不作废的话封面还挂着刚被删掉那张图的 data URL，看起来像"缓存没删干净"。
        this.dropCoverCache(d.docKey);
        await this.refresh();
      } catch (e) {
        this.offlinePanelState.set(d.path, {
          open: false,
          stats: null,
          err: '',
          last: '',
        });
        this.setStatus(t('study.offlineConfirm.05', { e: errText(e) }), 'error');
        this.paintShelf();
      }
    });
    return confirm;
  }

  // ── 多选 ────────────────────────────────────────────────────────

  /**
   * 点一张卡片。
   *
   * ⚠ 内置样例（`builtin`）不给选：它是每次启动由 `write_fixtures()` 重新生成的
   *   只读夹具，删不掉（后端 `study_doc_delete` 第三道闸会拒）。让它在多选里可点
   *   只会造出"选了 5 本，删了 3 本，还有 2 本没动静"的困惑。
   */
  private toggleSelect(d: StudyDocEntry): void {
    if (d.builtin) {
      this.setStatus(t('study.toggleSelect.01', { name: d.name }), 'info');
      return;
    }
    this.selectMany([d], !this.selected.has(d.path));
  }

  private selectMany(list: StudyDocEntry[], on?: boolean): void {
    for (const d of list) {
      if (d.builtin) continue;
      if (on ?? !this.selected.has(d.path)) this.selected.add(d.path);
      else this.selected.delete(d.path);
    }
    if (this.shelfEl) syncShelfSelection(this.shelfEl, this.selected);
    const count = this.el.querySelector('.shelf-bulk__count');
    if (count) count.textContent = t('study.paintBulkBar.01', { p1: this.selected.size });
    const del = this.el.querySelector<HTMLButtonElement>('.shelf-bulk .btn-danger');
    if (del) del.disabled = this.selected.size === 0;
  }

  private visibleDocs(): StudyDocEntry[] {
    if (!this.shelfEl) return [];
    // Match the rendered shelf, including tag filters and collapsed groups.
    const paths = new Set(Array.from(
      this.shelfEl.querySelectorAll<HTMLElement>('[data-doc-path]'),
    ).filter(el => !el.closest('.shelf-group--collapsed')).map(el => el.dataset.docPath));
    return this.docs.filter(d => !d.builtin && paths.has(d.path));
  }

  private toggleBulk(): void {
    this.bulk = !this.bulk;
    if (!this.bulk) this.selected.clear();
    const btn = this.el.querySelector<HTMLButtonElement>('[data-action="bulk"]');
    btn?.classList.toggle('active', this.bulk);
    btn?.setAttribute('aria-pressed', String(this.bulk));
    this.paintShelf();
    if (!this.bulk) btn?.focus({ preventScroll: true });
  }

  private paintBulkBar(): void {
    const old = this.el.querySelector('.shelf-bulk');
    old?.remove();
    if (!this.bulk) return;
    // 先剔除已收起或筛掉的文档，防止批量删除波及看不见的项。
    const visible = this.visibleDocs();
    const paths = new Set(visible.map(d => d.path));
    const before = this.selected.size;
    for (const path of this.selected) if (!paths.has(path)) this.selected.delete(path);
    if (before !== this.selected.size && this.shelfEl) syncShelfSelection(this.shelfEl, this.selected);
    const bar = document.createElement('div');
    bar.className = 'shelf-bulk';
    const count = document.createElement('span');
    count.className = 'shelf-bulk__count';
    count.setAttribute('role', 'status');
    count.textContent = t('study.paintBulkBar.01', { p1: this.selected.size });
    bar.appendChild(count);

    // 只对"当前看得见的"生效：全选所有（含被筛选挡掉的）会让用户删掉
    // 他根本没看到的书 —— 这是最不该发生的批量误操作。
    const all = document.createElement('button');
    all.type = 'button';
    all.className = 'btn-primary btn-plain shelf-bulk__mini';
    all.textContent = t('study.paintBulkBar.02');
    all.disabled = visible.length === 0;
    all.addEventListener('click', () => this.selectMany(visible, true));
    bar.appendChild(all);

    const invert = document.createElement('button');
    invert.type = 'button';
    invert.className = 'btn-primary btn-plain shelf-bulk__mini';
    invert.textContent = t('study.paintBulkBar.03');
    invert.disabled = visible.length === 0;
    invert.addEventListener('click', () => this.selectMany(visible));
    bar.appendChild(invert);

    const spacer = document.createElement('div');
    spacer.className = 'shelf-bulk__spacer';
    bar.appendChild(spacer);

    const del = document.createElement('button');
    del.type = 'button';
    del.className = 'btn-primary btn-danger';
    del.disabled = this.selected.size === 0;
    del.textContent = t('study.paintBulkBar.04');
    del.addEventListener('click', () => void this.deleteSelected());
    bar.appendChild(del);

    const exit = document.createElement('button');
    exit.type = 'button';
    exit.className = 'btn-primary btn-plain';
    exit.textContent = t('study.paintBulkBar.05');
    exit.addEventListener('click', () => this.toggleBulk());
    bar.appendChild(exit);

    this.el.appendChild(bar);
  }

  private async deleteSelected(): Promise<void> {
    const targets = this.visibleDocs().filter(d => this.selected.has(d.path));
    const n = targets.length;
    if (n === 0) return;
    // 与单本删除同一个口径：先说清"能找回 / 哪部分找不回"，再执行。
    // 批量场景下"顺手清缓存"最常见的动机就是腾空间，所以离线缓存那句不能省。
    const ok = window.confirm(
      t('study.ok.03', { n: n }) +
        t('study.ok.04'),
    );
    if (!ok) return;
    let done = 0;
    const failures: string[] = [];
    for (const d of targets) {
      try {
        await studyDocDelete(d.path, false);
        done++;
      } catch (e) {
        failures.push(t('study.bulkDelete.07', { name: d.name, err: errText(e) }));
      }
    }
    this.selected.clear();
    // 批量删完回收站清单必然变了 ⇒ 冷掉缓存，下次进设置页重新问后端。
    resetTrashCache();
    await this.refresh();
    if (failures.length === 0) {
      this.setStatus(t('study.deleteSelected.01', { done: done }), 'info');
    } else {
      this.setStatus(t('study.deleteSelected.02', { done: done, length: failures.length, p1: failures[0] }), 'error');
    }
  }

  // ── 加工操作（B10）─────────────────────────────────────────────

  /**
   * 「补齐离线数据 / 继续加工」。
   *
   * `requestBitmapJob` 自带两条保护：同一份文档不会重复起、多份会排队
   * （见 `study/bitmap-job.ts`）⇒ 这里连点几下也不会造出几个并发的任务。
   */
  private fillBitmaps(d: StudyDocEntry): void {
    requestBitmapJob(d.path);
    this.setStatus(t('study.fillBitmaps.01', { name: d.name }), 'progress');
  }

  /** 「取消制作」：停掉这本书的这一轮批量加工（已经做好的页不会回滚）。 */
  private cancelJob(d: StudyDocEntry): void {
 // ★ 2026-11-12（拍板的 F 项）：只停用户点的这本。
    //   以前这里无参、无返回值，界面却无条件写「已请求停止「这本书」」——
    //   后台在跑另一本时，那句话就是假的（还把另一本掐了）。
    const r = cancelBitmapJob(d.path);
    if (r === 'cancelled') {
      this.setStatus(t('study.cancelJob.01', { name: d.name }), 'info');
      return;
    }
    if (r === 'mismatch') {
      const running = activeBitmapDocId();
      const who = running ? this.docs.find((x) => x.path === running)?.name ?? t('study.who.01') : t('study.who.02');
      this.setStatus(
        t('study.cancelJob.02', { name: d.name, who: who }),
        'info',
      );
      return;
    }
    this.setStatus(t('study.cancelJob.03', { name: d.name }), 'info');
  }

  // ── 加工任务订阅 ────────────────────────────────────────────────

  /**
   * 订阅任务总线，维护 `failed` 集合与「刚完成任务」的重绘。
   *
   * 原来这里是逐卡片建订阅（每张卡片一个 untrack），改成**一条总线订阅**
   * 统一维护集合：书架是整块重绘的，逐卡片订阅每次重绘都要重建 N 条，
   * 而总线本身就是模块级单例，一条就够。
   */
  private subscribeJobs(): void {
    const off = subscribeBitmapJob((v) => {
      // 总线在"没有任务在跑"时会广播 null（见 bitmap-job.ts 的 snapshot 契约）
      if (this.disposed || !v) return;
      const prev = this.jobPhase.get(v.docId);
      this.jobPhase.set(v.docId, v.phase);
      if (v.phase === 'failed') {
        this.failed.add(v.docId);
      } else if (v.phase === 'done') {
        this.failed.delete(v.docId);
      }
      // 只有"刚跑完"才重拉清单（pagesCached 变了，角标该更新）
      if (prev === 'running' && v.phase !== 'running') {
        // ── 2026-11-17：位图刚变过，封面缓存必须作废 ─────────────────────
        // 用户点「补齐离线数据」做完第 1 页之后，封面该从「没有首页图」变成真图。
        // 不作废的症状：他点完补齐，封面照旧写着「没有首页图」，得重启才对 ——
        // 而那正是最让人怀疑"是不是根本没做成"的时刻。
        // 这里整张清（不按 docKey 精确删）：任务完成是低频事件，
        // 而精确删要先拿 path 反查 docKey，为省几百毫秒的重复计算写一层映射不值。
        this.dropCoverCache();
        void this.refresh();
        return;
      }
      if (prev !== v.phase) this.paintShelf();
    });
    this.untrack.push(off);
  }

  // ── 打开 / 导入 ────────────────────────────────────────────────

  /**
   * 打开一份文档。
   *
   * ── 为什么"正在加工"直接拦下（而不是让用户进去看空页）──────
   * 位图还没做全时进阅读页，会一边滚一边现场渲染：首屏要多等好几秒，
   * 而且滚过去的页是空的 —— 用户会以为文档坏了。
   *
   * ⇒ 判据只看"这份文档现在有没有活在路上"（`bitmapJobBusyFor` / `bitmapJobQueued`）。
   *   刷新页面、换台机器都不会把在跑的任务变成"没在跑"，因为任务状态在模块级单例里
   *   （与路由无关），卡片上那份进度条读的是同一个来源。
   *   **不拦**已经是成品的文档（`pagesCached` 满、或本来就没有可加工的页）。
   */
  private open(d: StudyDocEntry): void {
    if (bitmapJobBusyFor(d.path) || bitmapJobQueued(d.path)) {
      // 不跳转、不留白：把"为什么进不去、能等什么"写在用户看得见的地方
      const snap = bitmapJobSnapshot();
      const mine = snap && snap.docId === d.path ? snap : null;
      const where = bitmapJobQueued(d.path) && !bitmapJobBusyFor(d.path)
        ? t('study.where.01')
        : (mine?.label ?? t('study.where.02'));
      this.setStatus(t('study.open.01', { name: d.name, where: where }), 'progress');
      return;
    }
    // ── 跨进程闸门（批 2）───────────────────────────────────────────────
    // 上面那两句看的是**本进程内存里**有没有活。内存是空的并不等于"做完了"：
    // 用户重启应用、或上一次做到一半关窗（10-03 两次实测就是这样），内存里什么都没有，
    // 而盘上只有 300 页 —— 放进去就是一本缺页的书。所以还要看清单里的 `prepComplete`。
    //
    // 只有 PDF 需要这道闸：md/docx/html/txt/image 走的是当场渲染（40–60 ms 那条路），
    // 本来就没有"预处理"这回事。
    if (d.format === 'pdf' && !d.prepComplete) {
      // 没见过清单/没做完 ⇒ 顺手把加工请求递上去（幂等）。
      // 这样"老文档第一次进来"只需等这一次，之后永久是成品。
      requestBitmapJob(d.path);
      this.setStatus(
        t('study.open.02', { name: d.name, pagesCached: d.pagesCached, p1: d.totalPages > 0 ? ` / ${d.totalPages}` : '' }),
        'progress',
      );
      return;
    }
    window.location.hash = buildHash('#/study/read', { doc: d.path });
  }

  /** `<input type="file">` 路径：只有字节，走 base64 导入。 */
  private async importFiles(files: File[]): Promise<void> {
    if (files.length === 0) return;
    if (this.busy) {
      this.setStatus(t('study.importFiles.01'), 'progress', { busyRejected: true });
      return;
    }
    this.busy = true;
    // ⚠ 静默失效防护（C-桌面端-01 · P2 批）：`imported` 原来声明在 `try` **内部**
    //   ⇒ 导入中途抛错时，失败分支与 `finally` **谁都拿不到**已经导进去的那几份。
    const imported: StudyDocEntry[] = [];
    /** 已经成功导进去的份数（失败文案要用它说清"到第几份为止"）。 */
    let done = 0;
    try {
      for (let i = 0; i < files.length; i++) {
        const f = files[i];
        this.setStatus(t('study.importFiles.02', { name: f.name, p1: i + 1, length: files.length }), 'progress');
        const buf = await f.arrayBuffer();
        imported.push(await studyDocImport(f.name, toBase64(buf)));
        done = i + 1;
      }
      this.setStatus(t('study.importFiles.03', { length: files.length }), 'progress');
    } catch (e) {
      // ⚠ 原来这里**一律**说「导入失败」，而前 `done` 份**已经落进清单**了
      //   （`finally` 里的 `refresh` 会把它们显示出来）⇒
      //   **报错内容与真实结果相反**：用户以为一份都没导进去，实际清单里多了几份。
      if (imported.length > 0) {
        this.setStatus(
          t('study.importFiles.04', { length: imported.length, p1: done + 1, e: errText(e) }),
          'error',
          { imported: imported.length, failedFrom: done + 1 },
        );
      } else {
        this.setStatus(t('study.importFiles.05', { e: errText(e) }), 'error');
      }
      log(`[ui:study] 导入失败（已成功 ${imported.length}/${files.length}） ${String(e)}`);
    } finally {
      // 需求 C（Q1-B）：**上传时就把整本位图做完**，不等用户翻到那一页才现场渲。
      // 幂等 + 排队都在 `bitmap-job.ts` 里 ⇒ 多份文档不会并发、同一份不会重复起。
      // ⚠ 放在 `finally`：**部分成功的那几份也要做** —— 原来这个循环在 `try` 里，
      //   抛错就被跳过 ⇒ 那几份永远缺离线位图，而界面上看不出任何区别。
      for (const d of imported) requestBitmapJob(d.path);
      this.busy = false;
      await this.refresh();
    }
  }

  /** Tauri 拖拽路径：拿到真实路径，走 `study_doc_import_path`。 */
  private async bindDragDrop(): Promise<void> {
    try {
      const { getCurrentWebview } = await import('@tauri-apps/api/webview');
      const un = await getCurrentWebview().onDragDropEvent((ev) => {
        if (this.disposed) return;
        const tp = ev.payload.type;
        if (tp === 'enter' || tp === 'over') {
          if (this.dragMask) this.dragMask.hidden = false;
          return;
        }
        if (tp === 'leave') {
          if (this.dragMask) this.dragMask.hidden = true;
          return;
        }
        if (tp === 'drop') {
          if (this.dragMask) this.dragMask.hidden = true;
          void this.importPaths(ev.payload.paths);
        }
      });
      if (this.disposed) {
        un();
        return;
      }
      this.unlisten = un;
    } catch (e) {
      // 非 Tauri 环境（vite dev / 自检宿主）没有这个 API —— 不是错误，选择框仍可用。
      log(`[ui:study] 拖拽不可用（走文件选择框）：${String(e)}`);
    }
  }

  private async importPaths(paths: string[]): Promise<void> {
    if (paths.length === 0) return;
    if (this.busy) {
      this.setStatus(t('study.importPaths.01'), 'progress', { busyRejected: true });
      return;
    }
    this.busy = true;
    // ⚠ 与 `importFiles` 同形同纪律（判据 `study_import_honesty_tests` 要求两条路径一致）：
    //   `imported` 声明在 `try` 之外，位图补做放 `finally`。
    const imported: StudyDocEntry[] = [];
    let done = 0;
    try {
      for (let i = 0; i < paths.length; i++) {
        this.setStatus(t('study.importPaths.02', { p1: paths[i], p2: i + 1, length: paths.length }), 'progress');
        imported.push(await studyDocImportPath(paths[i]));
        done = i + 1;
      }
      this.setStatus(t('study.importPaths.03', { length: paths.length }), 'progress');
    } catch (e) {
      // ⚠ 部分成功必须**如实说**（同 `importFiles`）：前 `done` 份已经在清单里了。
      if (imported.length > 0) {
        this.setStatus(
          t('study.importPaths.04', { length: imported.length, p1: done + 1, e: errText(e) }),
          'error',
          { imported: imported.length, failedFrom: done + 1 },
        );
      } else {
        this.setStatus(t('study.importPaths.05', { e: errText(e) }), 'error');
      }
      log(`[ui:study] 拖拽导入失败（已成功 ${imported.length}/${paths.length}） ${String(e)}`);
    } finally {
      // 拖拽导入也是"上传"，同样要把位图做完；放 `finally` 覆盖部分成功的场景。
      for (const d of imported) requestBitmapJob(d.path);
      this.busy = false;
      await this.refresh();
    }
  }

  /**
   * 写状态栏。
   *
   * ⚠ `facts` 只给**自检**读（`data-*`），不参与任何界面文案 —— 文案仍然
   *   走 `t()` 翻译。理由见 `StatusFacts` 的注释：判据不许再去文案里抠数字。
   */
  private setStatus(
    text: string,
    kind: 'progress' | 'error' | 'info',
    facts?: StatusFacts,
  ): void {
    if (!this.statusEl) return;
    this.statusEl.hidden = false;
    this.statusEl.className =
      kind === 'error' ? 'study-status study-status--error' : 'study-status';
    this.statusEl.dataset.kind = kind;
    // ⚠ 三条**每次都要写**（没传就删掉）：否则上一次导入留下的
    //   `data-imported` 会挂在下一条（完全不相干的）文案上，
    //   判据读到的就是上一条的幽灵数据。
    const ds = this.statusEl.dataset;
    const put = (name: string, v: number | boolean | undefined): void => {
      if (v === undefined) delete ds[name];
      else ds[name] = String(v);
    };
    put('imported', facts?.imported);
    put('failedFrom', facts?.failedFrom);
    put('busyRejected', facts?.busyRejected);
    this.statusEl.textContent = text;
  }

  /** 路由切走时清理（`Router.cleanupPage` 调它）。 */
  unmount(): void {
    this.disposed = true;
    // 抽屉与设置订阅都是"活得比路由久"的东西：不拆就会一直挂在这张拆掉的页面上。
    this.drawer?.dispose();
    this.drawer = null;
    this.offPrefs?.();
    this.offPrefs = null;
    this.cancelSearchTimer();
    // 用户可能刚调完设置就切页：把还在 250ms 合并窗口里的那次改动推出去。
    void flushShelfSettings();
    this.unlisten?.();
    this.unlisten = null;
    // 任务总线是**模块级**的：不退订，回调会一直打在这张已经拆掉的页面上
    for (const off of this.untrack) off();
    this.untrack = [];
  }
}
