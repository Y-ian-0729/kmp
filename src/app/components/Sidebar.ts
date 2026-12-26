// KMP app 主窗侧边栏
//
// 主导航（2026-10-21 起：**4 项全部顶层**，无分组、无子项、无徽标）
//   主对话 / 图谱 / 卡片 / 学习区
// 系统
//   设置
// Footer: U · 学习者
//
// ★ 2026-10-21：**「仪表盘」整页删除，由「主对话」取代它成为首页**（master 拍板）。
//   路由仍是 `#/`、自检探针取的元素 id 仍是 `nav-dashboard`（`navIdFor` 里的历史特判），
//   改的只是文案与图标（`dashboard` → `message`）。
//
// ★ 2026-10-20 结构改造：**删掉「记忆库」父项**，图谱与卡片升为独立模块。
//
//   改造前的结构是「仪表盘 → 记忆库（父项，点击落地概览页）→ 图谱/卡片（两个子 Tab）
//   → 学习区 → 设置」，7 项里 2 项缩进；旧注释自己就记着「学习区被夹在父项与子项之间，
//   读起来像记忆库的一部分」—— 那正是这次要根治的别扭。
//
//   master 裁决：记忆库这层壳不要了。
//   ⇒ 侧栏 7 → **5 项，全部顶层**；`#/vault` 整条路由退场
//     （旧深链由 `Router.normalizeLegacyHash` 归一化到 `#/graph` / `#/cards`）；
//   ⇒ 总卡数徽标一并删除：它在卡片页与仪表盘各有一份**真实**读数，
//     侧栏再复制一份只会多一处会漂的数字（且要多打一次 `get_stats`）。
//   ⇒ 记忆库概览页（`VaultOverview`）随之删除 —— 它只挂在父项上，没有别的入口。

import { createIcon, setIcon, type IconName } from '../icons';
import { t } from '../locale';
import { studyDocsList } from '../study/ipc';
import { loadShelfSettings } from '../study/shelf-prefs';

/** 叶子导航项（可直接点击跳转）。⚠ 本文件已无分组概念，全部是叶子项。 */
export interface NavLeaf {
  path: string;
  icon: IconName;
  label: string;
  /**
   * 文案 key（2026-12-07 · i18n P1）。
   *
   * ⚠ `label` 保留为**中文真源的快照**，不是给界面用的：`phase0.ts:137` 把
   * `PAGE_NAMES[hash]` 当值表读来做自检断言，`Router` 建表时也只要一次字符串。
   * 界面渲染一律走 `navLabel(item)`（= `t(item.labelKey)`），
   * 这样「文案改了但 key 没改」不会悄悄退回中文。
   */
  labelKey: string;
}

/** 取某项的**当前语言**文案（渲染唯一出口）。 */
export function navLabel(item: NavLeaf): string {
  return t(item.labelKey);
}

/**
 * 导航树（渲染顺序即此顺序）。
 *
 * ⚠ 这里是**唯一**的「路由 → 侧栏文案」来源：`Router` 用它建 `PAGE_NAMES`
 * （顶栏标题同源），自检用它断言 href 全集 —— 别在别处再抄一份。
 */
export const NAV_TREE: NavLeaf[] = [
  { path: '#/', icon: 'message', label: '主对话', labelKey: 'nav.mainchat' }, // i18n-keep：label 是 phase0 自检的比对快照
  { path: '#/graph', icon: 'atlas', label: '图谱', labelKey: 'nav.graph' }, // i18n-keep：同上
  { path: '#/cards', icon: 'cards', label: '卡片', labelKey: 'nav.cards' }, // i18n-keep：同上
  { path: '#/study', icon: 'learn', label: '学习区', labelKey: 'nav.study' }, // i18n-keep：同上
  { path: '#/settings', icon: 'settings', label: '设置', labelKey: 'nav.settings' }, // i18n-keep：同上
];

/**
 * 扁平化的全部导航项（内容与 `NAV_TREE` 相同）。
 * 保留这个导出是因为 `Router` 与自检都按「扁平全集」消费；
 * 分组概念删掉后它不再是 flatMap 的产物，而是同一份列表的副本。
 */
export const NAV_ITEMS: NavLeaf[] = NAV_TREE.slice();

/** 「系统」区容纳的路径（其余都归「主导航」）。只影响分区渲染，不影响顺序。 */
const SYSTEM_PATHS = new Set<string>(['#/settings']);

/**
 * 侧栏折叠阈值（**主壳窗口**宽度口径）。
 *
 * ⚠ **为什么不直接复用 `Reader.DRAWER_BREAKPOINT`：不是同一个量。**
 *   · `Reader.DRAWER_BREAKPOINT = 900`（`Reader.ts:107`）量的是**阅读页容器**的可用宽度；
 *   · 本函数量的是**主壳窗口**宽度（`window.innerWidth`）。
 *   两者差一个「侧栏 240 + 内容区左右 padding 2×28」。
 * ⇒ 于是**按同一口径换算**出窗口阈值，而不是把 900 直接搬过来当窗口阈值用：
 *     900（阅读页需要的最小宽度） + 240（侧栏） + 56（内容区 padding） = 1196
 *   ⇒ 取整到主窗默认宽 **1200**：**默认 1200 不折叠**（桌面照旧），低于它才折叠（平板竖屏）。
 *
 * ⚠ 纯函数、无副作用 ⇒ **自检探针可以直接调它**（与 `Reader.isDrawerLayout` 同一范式：
 *   阈值只写一处，探针与运行时不会各写一个数）。
 */
export const SIDEBAR_COLLAPSE_BREAKPOINT = 1200;

/** 收窄到该宽度以下就该折叠（纯函数，探针可直调）。 */
export function isSidebarNarrow(winPx: number): boolean {
  return winPx < SIDEBAR_COLLAPSE_BREAKPOINT;
}

/** 折叠状态的持久化键（与浮窗几何同一惯例：存 localStorage）。 */
export const SIDEBAR_COLLAPSED_KEY = 'kmp.sidebar.collapsed';

/**
 * 「手动覆盖自动」的取值：手动切过就以手动为准，没切过就按宽度自动。
 * 返回 true = 折叠。
 */
export function resolveSidebarCollapsed(
  winPx: number,
  saved: string | null,
): boolean {
  if (saved === '1') return true;
  if (saved === '0') return false;
  return isSidebarNarrow(winPx);
}

/**
 * 导航锚点 id（可预测）—— 自检用它断言「当前路由的导航项 aria-current=page」。
 * 规则：`#/` → `nav-dashboard`（历史命名，别改：自检与 lab 探针按它取元素）；
 *      其余 → `nav-<去符号路径>`：`#/graph` → `nav-graph`、`#/cards` → `nav-cards`。
 */
export function navIdFor(path: string): string {
  if (path === '#/') return 'nav-dashboard';
  return 'nav-' + path.replace('#/', '').replace(/[^\w]/g, '');
}

function createNavItem(item: NavLeaf): HTMLAnchorElement {
  const a = document.createElement('a');
  a.className = 'nav-item';
  a.href = item.path;
  const text = navLabel(item);
  // `data-label` 是**给自检与 tooltip 用的当前语言文案**（不是 key）——
  //   自检按它断言「侧栏这一项写着什么」，切语言后应随之变化。
  a.dataset.label = text;
  a.setAttribute('aria-label', text);
  a.dataset.route = item.path;
  a.id = navIdFor(item.path);

  const icon = document.createElement('span');
  icon.className = 'nav-item__icon';
  icon.setAttribute('aria-hidden', 'true');
  setIcon(icon, item.icon);

  const label = document.createElement('span');
  label.className = 'nav-item__label';
  label.textContent = text;

  a.appendChild(icon);
  a.appendChild(label);
  return a;
}

export function renderSidebar(): HTMLElement {
  const sidebar = document.createElement('aside');
  sidebar.className = 'sidebar';
  sidebar.setAttribute('aria-label', t('sidebar.navAria'));
  const anchorEls: HTMLAnchorElement[] = [];

  // Brand
  const brand = document.createElement('div');
  brand.className = 'brand';
  // ⚠ 「KMP」是产品名，不翻；副标题是文案，翻。
  brand.innerHTML = `
    <div class="brand-logo">K</div>
    <div>
      <div class="brand-title">KMP</div>
      <div class="brand-subtitle"></div>
    </div>
  `;
  const brandSub = brand.querySelector('.brand-subtitle');
  if (brandSub) brandSub.textContent = t('sidebar.brandSubtitle');
  sidebar.appendChild(brand);

  // ── T33：窄屏折叠（窄条 + 可点按钮）─────────────────────────────────
  // 为什么必须有这个按钮：平板**没有键盘** ⇒ 必须有个可点的东西（不能只靠快捷键）；
  //   而品牌行是侧栏里唯一"始终可见"的位置（收起后导航 label 都藏了，它还在）。
  //
  // ★ 2026-10-22（master 清单第 4 条）：按钮**从品牌行末尾挪出来，单独占一行**。
  //   原位置的问题是可算出来的：收起态侧栏宽 56px、左右 padding 被清零 ⇒ 可用宽 56；
  //   而品牌行里是 [logo 36] + gap 12 + [按钮 24] = 72px > 56px，横向必然溢出。
  //   表现就是 logo 被挤、按钮贴边"擦"出去。挪成独立一行后两者不再抢同一行的宽度，
  //   而且展开态也顺带更好看（按钮居中在 logo 下方，不再挤在右上角）。
  const toggleRow = document.createElement('div');
  toggleRow.className = 'sidebar__toggle-row';
  const toggle = document.createElement('button');
  toggle.type = 'button';
  toggle.className = 'sidebar__toggle';
  toggle.setAttribute('aria-controls', 'app-sidebar');
  toggle.setAttribute('aria-label', t('sidebar.toggle'));
  toggle.innerHTML = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.7" aria-hidden="true"><rect x="2.5" y="4" width="19" height="16" rx="3"/><path d="M9 4v16m7-10-2 2 2 2"/></svg>';
  toggle.title = t('sidebar.toggleTitle');
  toggleRow.appendChild(toggle);
  sidebar.appendChild(toggleRow);
  sidebar.id = 'app-sidebar';
  {
    const saved = localStorage.getItem(SIDEBAR_COLLAPSED_KEY);
    const apply = (collapsed: boolean, persist: boolean) => {
      sidebar.classList.toggle('sidebar--collapsed', collapsed);
      toggle.setAttribute('aria-expanded', String(!collapsed));
      toggle.style.transform = collapsed ? 'scaleX(-1)' : '';
      if (persist) localStorage.setItem(SIDEBAR_COLLAPSED_KEY, collapsed ? '1' : '0');
    };
    apply(resolveSidebarCollapsed(window.innerWidth, saved), false);
    toggle.addEventListener('click', () => {
      // 手动切换 ⇒ 写入 localStorage ⇒ 从此**手动覆盖自动**
      apply(!sidebar.classList.contains('sidebar--collapsed'), true);
    });
    window.addEventListener('resize', () => {
      // 只有"没手动切过"时才随宽度自动收放（否则用户一转屏就被改回去 = 失控）
      if (localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === null) {
        apply(isSidebarNarrow(window.innerWidth), false);
      }
    });
  }

  // ── 分区渲染：主导航 / 系统 ───────────────────────────────────────
  // 两区结构保留（视觉上仍是"功能 / 设置"两段），但**每一项都是顶层项**：
  // 没有 `.nav-children` 缩进容器，也没有父项 → 子项的中间层。
  //
  // ⚠ 局部变量名用 `titleEl` 而不是 `t`：本函数要调 `t()` 取文案，
  //   而在函数体内声明 `const t` 会让 `t(...)` 变成"调用一个 div"（TDZ 直接抛）。
  const search = document.createElement('button');
  search.type = 'button';
  search.className = 'sidebar-find';
  search.title = t('shell.findHint');
  search.setAttribute('aria-label', search.title);
  search.setAttribute('aria-keyshortcuts', 'Control+k Meta+k');
  const label = document.createElement('span');
  label.textContent = t('shell.find');
  const shortcut = document.createElement('kbd');
  shortcut.textContent = 'Ctrl K';
  search.append(createIcon('search'), label, shortcut);
  search.onclick = () => window.dispatchEvent(new Event('kmp-find'));
  sidebar.append(search);

  const renderSection = (titleKey: string, items: NavLeaf[]): HTMLElement => {
    const section = document.createElement('nav');
    section.className = 'nav-section';
    section.setAttribute('aria-label', t(titleKey));
    const titleEl = document.createElement('div');
    titleEl.className = 'nav-title';
    titleEl.textContent = t(titleKey);
    section.appendChild(titleEl);

    const tree = document.createElement('ul');
    tree.className = 'nav-tree';
    for (const item of items) {
      const a = createNavItem(item);
      tree.appendChild(a);
      anchorEls.push(a);
    }
    section.appendChild(tree);
    return section;
  };

  sidebar.appendChild(
    renderSection('sidebar.sectionMain', NAV_ITEMS.filter((i) => !SYSTEM_PATHS.has(i.path))),
  );
  const recent = document.createElement('button');
  recent.className = 'recent-doc';
  recent.type = 'button';
  recent.hidden = true;
  sidebar.append(recent);
  let generation = 0;
  async function refreshRecent(base: string, books?: Awaited<ReturnType<typeof studyDocsList>>) {
    const id = ++generation;
    recent.hidden = true;
    if (base === '#/graph' || base === '#/study/read' || (base === '#/study' && !books)) return;
    try {
      const [docs, prefs] = await Promise.all([books ?? studyDocsList(), loadShelfSettings()]);
      if (generation !== id) return;
      let doc: (typeof docs)[number] | undefined;
      for (const book of docs) {
        if (book.lastReadAt > (doc?.lastReadAt ?? 0) && (!book.builtin || prefs.showBuiltin)) doc = book;
      }
      if (!doc) return;
      const name = document.createElement('strong');
      name.textContent = doc.name;
      const status = document.createElement('span');
      status.textContent = doc.lastReadPage ? t('study.paintSearchBody.10', { page: doc.lastReadPage }) : doc.format;
      const label = document.createElement('span');
      label.className = 'recent-doc__label';
      label.append(createIcon('book'), t('learn.recent'));
      recent.replaceChildren(label, name, status);
      recent.hidden = false;
      recent.title = doc.name;
      recent.onclick = async () => {
        const from = location.href;
        const jobs = await import('../study/bitmap-job').catch(() => null);
        if (generation !== id || from !== location.href) return;
        if (!jobs || jobs.bitmapJobBusyFor(doc.path) || jobs.bitmapJobQueued(doc.path) || (doc.format === 'pdf' && !doc.prepComplete)) {
          location.hash = '#/study';
        } else {
          location.hash = '#/study/read?doc=' + encodeURIComponent(doc.path);
        }
      };
    } catch {
      // A failed optional lookup should never replace the current page.
      if (generation === id) recent.hidden = true;
    }
  }
  sidebar.appendChild(
    renderSection('sidebar.sectionSystem', NAV_ITEMS.filter((i) => SYSTEM_PATHS.has(i.path))),
  );

  // Footer
  const footer = document.createElement('div');
  footer.className = 'sidebar-footer';
  // ★ 2026-09-27 批 B1：**删掉写死的「今日已学 18 分钟」**。
  //   改动前它是个常量文案，且**没有任何数据源**能算出"今日已学分钟数"
  //   （事件表只记了复习次数与判读耗时，没有"学习时长"这个概念）。
  //   按"取不到就不显示"的纪律：直接不显示，而不是编一个数。
  //   「学习者」保留 —— 它是用户名占位，不是数据。
  footer.innerHTML = `
    <div class="avatar">U</div>
    <div>
      <div class="sidebar-footer__name"></div>
    </div>
  `;
  const footerName = footer.querySelector('.sidebar-footer__name');
  if (footerName) footerName.textContent = t('sidebar.learner');
  sidebar.appendChild(footer);

  // Active sync
  //
  // ⚠ 2026-10-20：匹配规则简化成**纯等值比较**。
  //   改造前有 `?tab=` 那种带 query 的路由 ⇒ 需要"带 ? 的按全等、不带的按 base 比"。
  //   现在 5 条路由全是不带 query 的，参数（`?lens=` / `?filter=` / `?q=`）只是
  //   **页面内部的检索状态**，不该影响"当前在哪一项" ⇒ 一律按 base 比。
  const sync = () => {
    const base = ((window.location.hash || '#/').split('?')[0] || '#/') as string;
    for (const a of anchorEls) {
      const route = a.getAttribute('data-route') as string;
      const active = route === base || (base === '#/study/read' && route === '#/study');
      a.setAttribute('aria-current', active ? 'page' : 'false');
      a.classList.toggle('active', active);
    }
  };
  sync();
  // ⚠ 听 `kmp-route`（由 `Router.render()` 广播）而不是 `hashchange`：
  //   旧深链归一化走 `replaceState`，它**不触发 hashchange** ⇒ 只监听 hashchange
  //   会让高亮停在上一条路由上（页面内容却是新的）。
  window.addEventListener('kmp-route', () => {
    sync();
    void refreshRecent((location.hash || '#/').split('?')[0]);
  });
  window.addEventListener('kmp-shelf-updated', e => void refreshRecent('#/study', (e as CustomEvent).detail));
  (sidebar as unknown as { __ariaSync?: () => void }).__ariaSync = sync;

  return sidebar;
}
