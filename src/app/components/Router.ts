// KMP app 主窗路由
//
// ★ 2026-10-20 结构改造（记忆库壳下线）：路由从「3 基础 + 学习区」变成 **5 条平级路由**
//   #/          主对话（2026-10-21 取代仪表盘；路由与 `nav-dashboard` 这个 id 都没变）
//   #/graph     图谱（可选 `?lens=<镜头>`，深链直达某镜头）
//   #/cards     卡片（可选 `?filter=` / `?q=` / `?study=1`，由 `CardList` 读写）
//   #/study     学习区
//   #/settings  设置
//   另有 `#/study/read` 阅读页（**不进** `BASE_ROUTES`：它需要文档参数才有意义，
//   无参数时渲染空态；让 PHASE0 ⑥ 去遍历一个必然为空的页面没有意义）。
//   —— 页签文案见 `PAGE_NAMES`；它由 `NAV_ITEMS` 自动生成，`#/study/read` 手动补。
//
// ⚠ 旧路由 `#/vault`（记忆库壳 + `?tab=graph|learn`）**已退场**，但**不 404**：
//   由 `normalizeLegacyHash()` 一次性归一化 → `#/graph` 或 `#/cards`。
//   为什么必须留：这些 hash 曾经被写进 URL（仪表盘下钻、卡片筛选、外部深链），
//   直接落进"该路由已下线"占位会让用户看到"点了统计卡却是空页面"。
//   归一化只改地址栏（`history.replaceState`，不堆历史），页面按新路由正常渲染。
//
// 已移除（原 6 个 legacy 路由 + 隐藏调试页）：
//   #/cards   → **以新语义回归**（顶层「卡片」模块 = 原记忆库「卡片」Tab 的全部内容）
//   #/weak    → 已删除（薄弱体系 2026-09-27 下线）
//   #/rec     → 复习体系 2026-10-20 下线，不再有对应页
//   #/review  → 同上（复习体系下线）
//   #/recall  → 改为常驻搜索栏（不再有独立页）
//   #/relations → 功能下线（联想展开不再保留 UI 入口）
//   #/debug   → 删除。依据：system_design_v2.md:294「任何页面不得出现日志/自检/调试入口」

import { NAV_ITEMS } from "./Sidebar";
import { MainChat } from "../pages/MainChat";
import { confirmCardLeave, hasCardDraft } from "../card-draft";
import { resumeLinkedCard } from "../learning";
import { closeCardDetail } from './CardDetail';
import { CardsPage } from "../pages/Cards";
import { GraphPage } from "../pages/Graph";
import { Settings } from "../pages/Settings";
import { Study } from "../pages/Study";
import { Reader } from "../pages/Reader";
import { log as log } from "../log";
import { t } from "../locale";

/** ⛔ 2026-10-22 已删除 `Phase4Page` 接口（原：
 *  `interface Phase4Page { triggerSelfTest(): Promise<Record<string, unknown>> }`）
 *  与配套的 `Router.runPhase4SelfTest()`。
 *
 *  为什么删：它是个**没有实现方的接口**。全项目 `src` 里没有任何页面实现过
 *  `triggerSelfTest()` —— 唯一实现者是已下线的复习页（`Review*.ts` 已无文件）。
 *  留着它的实际后果是：`runPhase4SelfTest()` 永远返回
 *  `{ok:false, reason:'当前页无 triggerSelfTest()'}`，而调用方（`selftest/index.ts`
 *  里的 `phase4-ui-selftest` 监听）**连触发都收不到**（Rust 侧没有任何地方 emit）。
 *  一个"永远失败且永远不跑"的入口比没有更糟：它让覆盖清单看起来覆盖了这一项。
 *
 *  ⚠ 若将来真要做"页面自检统一入口"，顺序必须是：**先有实现方** →
 *    再在自检侧接触发 → 最后接结果回收。三端齐了才算有覆盖。 */

/** 基础路由全集（不含 query）。
 *  PHASE0 ⑥ 按 `ROUTES` 逐条 navigate 并断言内容非空 ——
 *  新增顶层路由不登记，就等于它**没有任何遍历覆盖**（假绿）。 */
export const BASE_ROUTES = ['#/', '#/graph', '#/cards', '#/study', '#/settings'];

/**
 * 解析 `location.hash` —— **全项目唯一的 hash 解析入口**（批 B2）。
 *
 * 为什么必须收口：改动前各处自己 `hash.split('?')` / `new URLSearchParams(q)`，
 * 于是「同一个 hash 在不同页面被解析成不同东西」是必然的（`Vault` 读 `tab`/`lens`、
 * `CardList` 读 `q`、`Review` 读 `name`，各有各的写法）。
 * 现在统一从这里取，新增参数只需在一个地方认。
 *
 * 返回 `{ base, params }`：`base` 是 `#/cards` 这样的基础路由，`params` 是查询串。
 */
export function parseHash(hash?: string): { base: string; params: URLSearchParams } {
  const raw = hash ?? (window.location.hash || '#/');
  const qi = raw.indexOf('?');
  const base = (qi >= 0 ? raw.slice(0, qi) : raw) || '#/';
  const query = qi >= 0 ? raw.slice(qi + 1) : '';
  return { base, params: new URLSearchParams(query) };
}

/**
 * 构造带查询串的 hash（供下钻跳转用）。
 *
 * ⚠ 用 `history.replaceState` 写入（见 `CardList.setFilter`）而不是直接赋值 `location.hash`：
 * 后者会**往历史里堆一条**，用户点三下筛选就要按四次后退才能回去。
 */
export function buildHash(base: string, params: Record<string, string | undefined>): string {
  const qs = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== '') qs.set(k, v);
  }
  const q = qs.toString();
  return q ? `${base}?${q}` : base;
}

/**
 * 旧 `#/vault` 深链归一化（2026-10-20 记忆库壳下线）。
 *
 * 返回 `null` = 不是旧链接、无需归一化。
 *
 * 映射规则（**只搬该页真正认识的那个参数**，其余丢掉 —— 把 `filter` 带到图谱页
 * 只会留下一个没人读的无用参数，看着像生效了其实没有）：
 *   · `?tab=learn`（含 `filter` / `q` / `study`）→ `#/cards?…`（卡片页原样认这些键）
 *   · `?tab=graph` / 无 `tab` / 只有 `lens`      → `#/graph?lens=…`
 */
export function normalizeLegacyHash(raw?: string): string | null {
  const { base, params } = parseHash(raw);
  if (base !== '#/vault') return null;

  if (params.get('tab') === 'learn') {
    const keep = new URLSearchParams(params);
    keep.delete('tab');
    return buildHash('#/cards', Object.fromEntries(keep.entries()));
  }
  return buildHash('#/graph', { lens: params.get('lens') ?? undefined });
}

/**
 * 路由 → 页签文案。**唯一来源是 `NAV_ITEMS`**（侧栏文案）。
 * 这样顶栏标题与侧栏不可能不一致（历史上这里曾是与侧栏并列的第二份手写表，
 * 新增路由时忘了同步 ⇒ 侧栏写「学习区」、顶栏写「仪表盘」）。
 *
 * ⚠ 2026-12-07 · i18n P1：这里存的是**中文快照**（`item.label`），
 *   不是当前语言。界面渲染走 `pageName(hash)`；`PAGE_NAMES` 保留给
 *   `phase0.ts:137` 那类"把路由名当值表读"的自检 —— 自检断言的是
 *   「5 条路由都有名字」，与语言无关，所以不需要跟着切。
 *   新增页面时**两处都要加**（`NAV_TREE` 一项 + 这里的子路由），
 *   漏了会退回 `nav.unknown`，不会静默变中文。
 */
const GLOBAL_PAGE_NAMES: Record<string, string> = {};
for (const item of NAV_ITEMS) {
  GLOBAL_PAGE_NAMES[item.path] = item.label;
}
// `#/study/read` 不在导航里（它是阅读页的子路由），必须手动补 ——
// 否则 `render()` 取到的 name 是「未知页面」，占位文案会变成「未知页面 · 该路由已下线」。
GLOBAL_PAGE_NAMES['#/study/read'] = '阅读'; // i18n-keep：PAGE_NAMES 是 phase0 读的值表

/** 子路由的 key 表（`PAGE_NAMES` 只管中文快照，这里管翻译）。 */
const PAGE_NAME_KEYS: Record<string, string> = {};
for (const item of NAV_ITEMS) {
  PAGE_NAME_KEYS[item.path] = item.labelKey;
}
PAGE_NAME_KEYS['#/study/read'] = 'nav.read';

export const PAGE_NAMES: Record<string, string> = GLOBAL_PAGE_NAMES;

/**
 * 取某路由在**当前语言**下的页签名。查不到 = `nav.unknown`。
 * ⚠ 这是渲染唯一出口：`TopBar` 与占位页都走它，别再直接读 `PAGE_NAMES`。
 *
 * 接受两段（`rawHash` 原样、`hash` 去掉 `?` 之后）：`#/settings?focus=keys`
 * 这种必须靠第二段才命中，而 `#/vault?tab=learn` 归一化前的老地址两段都不命中
 * ⇒ 得到「未知页面」，正是要的。
 */
export function pageName(...hashes: string[]): string {
  for (const h of hashes) {
    const key = PAGE_NAME_KEYS[h];
    if (key) return t(key);
  }
  return t('nav.unknown');
}

export const ROUTES: string[] = BASE_ROUTES.slice();

/** 活动页面组件实例的联合类型（供自检探查） */
type PageInst = MainChat | CardsPage | GraphPage | Settings | Study | Reader;

export class Router {
  private contentEl: HTMLElement;
  private chat?: { host: HTMLDivElement; instance: MainChat };
  private deciding = false;
  /** 记录自检遍历到的历史 hash，供 UI 自检断言路由都切换过 */
  public navLog: string[] = [];
  /** 活动页面组件实例（供自检探查） */
  public active: { page: string; inst?: PageInst } = { page: '' };

  constructor(contentEl: HTMLElement) {
    this.contentEl = contentEl;
    window.addEventListener('hashchange', event => {
      if (event.newURL !== location.href) return;
      void this.change(new URL(event.oldURL).hash || '#/');
    });
    this.render();
  }

  private async change(previous: string) {
    if (this.deciding) return;
    if (hasCardDraft()) {
      this.deciding = true;
      try {
        if (!await confirmCardLeave()) {
          history.replaceState(history.state, '', previous);
          return;
        }
      } finally {
        this.deciding = false;
      }
    }
    this.render();
  }

  async quote(text: string): Promise<void> {
    if (!text.trim() || this.deciding) return;
    if (this.active.page !== 'mainchat') {
      if (hasCardDraft() && !await confirmCardLeave()) return;
      history.pushState(null, '', '#/');
      this.render();
    }
    this.chat?.instance.appendQuote(text);
  }

  render(): string {
    // ① 旧深链归一化：只改地址栏，不渲染占位页
    const normalized = normalizeLegacyHash();
    if (normalized) {
      try {
        history.replaceState(null, '', normalized);
        log(`[ui:nav] legacy → ${normalized}`);
      } catch (e) {
        // catch-no-ui: 归一化写地址栏失败不影响本次渲染 —— 下面直接按 normalized
        //   走路由分支，页面照旧到对的地方，只是地址栏停在旧值。
        log(`[ui:nav] legacy replaceState 失败（不影响渲染）: ${String(e)}`);
      }
    }

    const rawHash = normalized ?? (window.location.hash || '#/');
    // ⚠ 这里分两件事：
    //   · `hash` 只到 `?` 之前 —— 路由比对用的永远是"纯路径"，
    //     否则 `#/settings?focus=keys` 会掉进 else 分支变成占位页。
    //   · `params` 保留 query —— 设置页要按 `?focus=` 把用户送到指定的那一行
    //     （首页的「去配置」按钮就是靠它跳过来并高亮某个 Key 输入框的）。
    //   只切不用会变成"地址栏有参数、页面看不见"的假深链，所以两件事必须同步。
    const { base: hash, params } = parseHash(rawHash);
    // ⚠ 占位页的标题也要**当前语言**：`PAGE_NAMES[...] ?? '未知页面'` 那套写法会把
    //   中文写死在渲染路径上。`pageName()` 已经带了 rawHash → hash → `nav.unknown` 的回落，
    //   所以这里只要传两次 hash 就行。
    const name = pageName(rawHash, hash);
    this.cleanupPage();
    this.contentEl.textContent = '';
    this.contentEl.scrollTop = 0;
    this.contentEl.dataset.route = rawHash;
    document.getElementById('app-root')?.classList.toggle('workspace', hash !== '#/graph');

    if (hash === '#/') {
      // 首页：主对话（2026-10-21 取代仪表盘）。`page` 名同步改成 `mainchat`，
      // 自检按它判定"当前在首页"，别再叫 dashboard 以免与实际页面不符。
      if (this.chat) {
        this.contentEl.append(this.chat.host);
        this.chat.instance.resume();
      } else {
        const host = document.createElement('div');
        host.className = 'chat-host';
        this.contentEl.append(host);
        this.chat = { host, instance: new MainChat(host) };
      }
      this.active = { page: 'mainchat', inst: this.chat.instance };
    } else if (hash === '#/graph') {
      // 图谱：顶层模块（2026-10-20 前是记忆库的一个 Tab）。
      // 壳元素沿用 `.page .page-vault`：后者提供 flex 高度链（`GraphPage` 的 canvas 要它），
      // 它与 `.vault-graph` 属同一族内部命名，本批不改类名以免动布局。
      // （同类名 `.vault-learn` 已于 2026-10-22 随 `Learn.ts` 删除。）
      const host = document.createElement('div');
      host.className = 'page page-vault';
      host.dataset.module = 'graph';
      this.contentEl.appendChild(host);
      // 六镜已下线：`?lens=` 旧深链仍会被 normalizeLegacyHash 改写成 `#/graph`，
      // 但参数不再有意义 —— 一律落到同一张卡片网络。
      this.active = { page: 'graph', inst: new GraphPage(host, params.get('focus')) };
    } else if (hash === '#/cards') {
      // 卡片：顶层模块 = 原记忆库「卡片」Tab 的内容（学习入口 + 全部卡片）
      this.active = { page: 'cards', inst: new CardsPage(this.contentEl) };
    } else if (hash === '#/study') {
      this.active = { page: 'study', inst: new Study(this.contentEl) };
    } else if (hash === '#/study/read') {
      // 阅读页（不在 BASE_ROUTES —— 见文件头注释）
      this.active = { page: 'reader', inst: new Reader(this.contentEl) };
    } else if (hash === '#/settings') {
      // `?focus=` 让首页的「去配置」按钮能直接落到某一组/某一行上
      // （见 Settings 的 focus 处理）。传 undefined 表示"没指定"，页面照常从头渲染。
      this.active = {
        page: 'settings',
        inst: new Settings(this.contentEl, {
          focus: params.get('focus') ?? undefined,
          hasSession: () => this.chat?.instance.hasSession() ?? false,
        }),
      };
    } else {
      this.active = { page: hash.replace('#/', '') };
      this.contentEl.textContent = `${name}${t('router.placeholderSuffix')}`;
    }
    this.navLog.push(hash);
    log(`[ui:nav] route=${hash}`);
    // ★ 2026-10-20：把「渲染完成」作为外壳同步的**唯一**信号。
    //
    //   为什么不再让侧栏/顶栏各自听 `hashchange`：旧深链归一化用
    //   `history.replaceState` 改地址栏，而 **replaceState 不触发 hashchange**
    //   ⇒ 页面内容已是新路由，顶栏标题与侧栏高亮却停在旧路由
    //   （实测 `#/vault?tab=learn` 归一化到 `#/cards` 后标题显示「未知页面」）。
    //   监听本事件天然覆盖"归一化"这条路径，且触发次数 = 渲染次数（不会双触发）。
    window.dispatchEvent(new CustomEvent('kmp-route', { detail: { hash } }));
    resumeLinkedCard(rawHash);
    return hash;
  }

  /** 页面切换前清理上一页挂到 window 的事件监听（如 CardList 的 Esc keydown）。 */
  private cleanupPage() {
    if (this.active.page) closeCardDetail(this.contentEl);
    if (this.active.page === 'mainchat') {
      this.chat?.host.remove();
      return;
    }
    const prev = this.active.inst as unknown as { unmount?: () => void } | undefined;
    if (prev && typeof prev.unmount === 'function') {
      prev.unmount();
    }
  }

  /** 供自检：切换 hash 并等待渲染完成，返回该 hash 渲染后的占位文本。 */
  async navigate(hash: string): Promise<string> {
    const target = normalizeLegacyHash(hash) ?? hash;
    if (window.location.hash !== target) {
      window.location.hash = target;
      await new Promise((r) => setTimeout(r, 80));
    } else if (this.contentEl.dataset.route !== target && !this.deciding) {
      await this.change(this.contentEl.dataset.route ?? '#/');
    }
    return this.contentEl.textContent ?? '';
  }

}
