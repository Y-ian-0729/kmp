// 常驻搜索栏（scheme-b-main.html demo 结构）
//
// 圆角药丸输入框，左侧搜索图标，placeholder 与 demo 一致。
// 数据源：`query_recall`（与原 RecallSearch 页同一个后端命令）。
// 结果点击 → `openCardDetail` 打开共享卡片详情。

import { invoke } from "@tauri-apps/api/core";
import { setIcon } from "../icons";
import { openCardDetail } from "./CardDetail";
import { log as log } from "../log";
import { t, tn } from "../locale";

interface RecallHit {
  file: string;
  title: string;
  snippet?: string;
  basis?: string[];
}
interface RecallResult {
  hits: RecallHit[];
}

const DEBOUNCE_MS = 300;

/**
 * 全站唯一的常驻搜索栏实例（`main.ts` 建壳时 new 一次）。
 *
 * ★ 2026-11-19（master「图谱区的功能键按钮与搜索框放在同一行」）：
 *   图谱页那四颗按钮要**搬进搜索栏这一行** —— 而搜索栏是 `main.ts` 建壳时
 *   挂在 `.app-main` 上的常驻节点，图谱页拿不到它的实例，只有 `#kmp-searchbar`
 *   这个 id。**用 id 反查再往里塞 DOM 是不行的**（谁会往里塞、塞完谁负责摘走，
 *   没有唯一出处，切页必残留）。所以这里留一个模块级引用 + 一个取插槽的函数：
 *   页面调 `getSearchBarActions()` 拿插槽，插槽的生命周期归搜索栏（页面只管增删
 *   自己的子节点），搜索栏被隐藏/重建也不会把页面的按钮带走。
 */
const barRef: { current: SearchBar | null } = { current: null };

export class SearchBar {
  private root: HTMLElement;
  private input!: HTMLInputElement;
  private clearBtn!: HTMLButtonElement;
  private resultsEl!: HTMLElement;
  private actionsEl!: HTMLElement;
  private timer: number | null = null;
  private seq = 0;

  constructor() {
    this.root = document.createElement('div');
    this.root.className = 'search-bar';
    this.root.id = 'kmp-searchbar';
    this.render();
    // 全站只有这一条常驻搜索栏 ⇒ 记下实例，供页面取「右侧插槽」。
    // 赋给持有器的**属性**而非裸变量：ESLint 的 no-this-alias 只拦后者。
    barRef.current = this;
  }

  /** 挂在顶栏之下、内容之上 */
  mount(parent: HTMLElement) {
    parent.appendChild(this.root);
  }

  /** 设置页隐藏；其余页面显示（由 Router 或 hashchange 驱动） */
  setVisible(v: boolean) {
    this.root.hidden = !v;
    if (!v) this.hideResults();
  }

  /** 右侧插槽（页面把「和搜索框同一行」的按钮挂这里）。
   *
   *  ⚠ 只给页面**增删自己的子节点**用，不要替换插槽本身 ——
   *    插槽是搜索栏的常驻节点，换掉它会让上一个页面留下的按钮失去锚点。 */
  getActionsSlot(): HTMLElement {
    return this.actionsEl;
  }

  /** 搜索框收窄 / 还原（只图谱页用，见 `setSearchBarCompact`）。
   *
   *  ⚠ 只切一个类名，宽度写在 CSS 里；将来要调宽度改样式表就行，不用回来改代码。 */
  setCompact(on: boolean) {
    this.root.classList.toggle('search-bar--compact', on);
  }

  private render() {
    const wrap = document.createElement('div');
    wrap.className = 'search-input-wrap';

    const icon = document.createElement('span');
    icon.className = 'search-icon';
    icon.setAttribute('aria-hidden', 'true');
    setIcon(icon, 'search');
    wrap.appendChild(icon);

    this.input = document.createElement('input');
    this.input.className = 'search-input';
    this.input.id = 'kmp-searchbar-input';
    this.input.type = 'text';
    this.input.placeholder = t('searchbar.placeholder');
    this.input.autocomplete = 'off';
    // 平板键盘适配（T41）：搜索框弹「搜索」键盘（而非全键盘），关首字母大写与拼写红线。
    // 只动输入形态，不动任何业务逻辑；桌面无感。
    this.input.inputMode = 'search';
    this.input.setAttribute('enterkeyhint', 'search');
    // ⚠ autocapitalize 走 setAttribute：Chromium 下 IDL 赋值 `input.autocapitalize='off'`
    //   反射读回不稳定（探针实测读不回 'off'），内容属性才是权威。
    this.input.setAttribute('autocapitalize', 'off');
    this.input.spellcheck = false;
    this.input.setAttribute('aria-label', t('searchbar.aria'));
    wrap.appendChild(this.input);

    // 可点的「清除」（T41 · 与 CardList 的 card-toolbar__clear 保持一致：同一类名 ⇒ 同一视觉语言）。
    // 绝对定位贴药丸右缘，样式见 styles.css 的 #kmp-searchbar 段。
    this.clearBtn = document.createElement('button');
    this.clearBtn.type = 'button';
    this.clearBtn.className = 'card-toolbar__clear';
    this.clearBtn.setAttribute('aria-label', t('searchbar.clear'));
    this.clearBtn.title = t('searchbar.clear');
    setIcon(this.clearBtn, 'close');
    this.clearBtn.hidden = true;
    this.clearBtn.addEventListener('click', () => {
      this.clearInput();
      this.input.focus();
    });
    wrap.appendChild(this.clearBtn);

    this.root.appendChild(wrap);

    // 右侧插槽：默认空（其余页面就是一条普通的搜索栏，和以前长得一模一样）。
    // 有意**不用 `hidden`** —— 空插槽宽度为 0，用 `display:none` 反而要多管一份状态；
    // `flex: 0 0 auto` + 没有子节点时宽 0，天然不留痕。
    this.actionsEl = document.createElement('div');
    this.actionsEl.className = 'search-bar__actions';
    this.actionsEl.id = 'kmp-searchbar-actions';
    this.root.appendChild(this.actionsEl);

    this.resultsEl = document.createElement('div');
    this.resultsEl.className = 'searchbar__results';
    this.resultsEl.hidden = true;
    this.root.appendChild(this.resultsEl);

    this.input.addEventListener('input', () => this.onInput());
    this.input.addEventListener('focus', () => { if (this.input.value.trim()) void this.run(); });
    this.input.addEventListener('keydown', (e) => {
      // Esc 清空（桌面习惯保留）。实现**只调 clearInput()** —— 与「清除」按钮同一条路径
      //（T41 铁律：单一出处；两个入口各写一份迟早漂移）。
      if (e.key === 'Escape') { this.clearInput(); this.input.blur(); }
    });
    // Ctrl+K 聚焦
    window.addEventListener('keydown', (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        this.input.focus();
        this.input.select();
      }
    });
    // 点击别处收起结果
    document.addEventListener('click', (e) => {
      if (!this.root.contains(e.target as Node)) this.hideResults();
    });
  }

  private onInput() {
    ++this.seq;
    this.syncClearVisible();
    if (this.timer !== null) window.clearTimeout(this.timer);
    const v = this.input.value.trim();
    if (!v) { this.hideResults(); return; }
    this.timer = window.setTimeout(() => void this.run(), DEBOUNCE_MS);
  }

  /** 清空输入 + 收起结果 ——「清除」按钮与 Esc 共用的**唯一**实现（T41 单一出处）。 */
  private clearInput() {
    this.input.value = '';
    this.hideResults();
    this.syncClearVisible();
  }

  /** 「清除」按钮显隐：有内容才显示（与 CardList 的 `clearEl.hidden = !this.query` 同一口径，取 trim）。 */
  private syncClearVisible() {
    this.clearBtn.hidden = this.input.value.trim() === '';
  }

  private hideResults() {
    ++this.seq;
    if (this.timer !== null) window.clearTimeout(this.timer);
    this.timer = null;
    this.resultsEl.hidden = true;
    this.resultsEl.textContent = '';
  }

  private async run() {
    const q = this.input.value.trim();
    if (!q) { this.hideResults(); return; }
    const my = ++this.seq;
    try {
      const r = await invoke<RecallResult>('query_recall', {
        evidence: q,
        verdict: '',
        ts: Date.now(),
        windowLabel: null,
      });
      if (my !== this.seq) return;
      this.renderResults(r?.hits ?? [], q);
    } catch (e) {
      if (my !== this.seq) return;
      log(`[searchbar] query_recall 失败: ${String(e)}`);
      this.resultsEl.textContent = '';
      const err = document.createElement('div');
      err.className = 'searchbar__empty';
      err.textContent = t('searchbar.failed');
      this.resultsEl.appendChild(err);
      this.resultsEl.hidden = false;
    }
  }

  private renderResults(hits: RecallHit[], q: string) {
    this.resultsEl.textContent = '';
    const hd = document.createElement('div');
    hd.className = 'searchbar__hd';
    // `searchbar.hits` 是复数 key：en/de/es/fr 有 `_one` / `_other`，
    // zh/ja/ko/th 只有 `other` ⇒ 统一走 `tn()`，各语言的 CLDR 规则自己选类别。
    hd.textContent = hits.length ? tn('searchbar.hits', hits.length, { n: hits.length }) : '';
    if (hits.length) this.resultsEl.appendChild(hd);

    if (!hits.length) {
      const empty = document.createElement('div');
      empty.className = 'searchbar__empty';
      empty.textContent = t('searchbar.empty', { q });
      this.resultsEl.appendChild(empty);
    } else {
      for (const h of hits) {
        const item = document.createElement('div');
        item.className = 'searchbar__item';
        // ⚠ 局部变量不能叫 `t`：本文件要调 `t()` 取文案，同名会遮蔽 import。
        const titleEl = document.createElement('span');
        titleEl.className = 'searchbar__item-title';
        titleEl.textContent = h.title;
        item.appendChild(titleEl);
        const basis = document.createElement('span');
        basis.className = 'searchbar__item-basis';
        basis.textContent = (h.basis ?? []).join(' + ') || t('searchbar.basisFallback');
        item.appendChild(basis);
        // ★ 2026-10-11（D5）：整条结果可点，但此前**键盘够不到**（Tab 停不上来
        //   ⇒ 键盘用户完全用不了搜索结果的"打开"）。补房子的四件套，口径见
        //   Dashboard.ts:405-414 与 Review.ts:230-234：
        //   tabIndex + role=button + aria-label + keydown(Enter/Space)。
        //   ⛔ 不加焦点环样式：全局 `:focus-visible`（styles.css:1019）已覆盖，
        //     且鼠标点击**不出**环（房子 B2 约定）。
        //   ⛔ 子元素只有 span，没有嵌套按钮 ⇒ 不存在"子按钮触发父动作"问题。
        item.tabIndex = 0;
        item.setAttribute('role', 'button');
        item.setAttribute('aria-label', t('searchbar.openCard', { title: h.title }));
        const openHit = () => void this.openHit(h);
        item.addEventListener('click', openHit);
        item.addEventListener('keydown', (e) => {
          if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); openHit(); }
        });
        this.resultsEl.appendChild(item);
      }
    }
    this.resultsEl.hidden = false;
  }

  private async openHit(h: RecallHit) {
    this.hideResults();
    const host = document.getElementById('app-content') ?? document.body;
    await openCardDetail(host, h.file, h.title);
  }
}

/**
 * 取「搜索栏右侧插槽」——页面把想与搜索框同行的按钮挂进来。
 *
 * 返回 null 的两种情形，调用方都必须能忍（按"没有插槽"降级到自己的容器里）：
 *   · 搜索栏还没建（`main.ts` 建壳之前）；
 *   · 将来真把搜索栏换掉/忘了 `mount`。
 * ⇒ ⛔ 不要写成 `!` 断言后直接用，那会在启动顺序一变时变成一次空指针白屏。
 */
export function getSearchBarActions(): HTMLElement | null {
  return barRef.current ? barRef.current.getActionsSlot() : null;
}

/**
 * 搜索框「紧凑模式」开关（目前只有图谱页用）。
 *
 * ★ 2026-11-19（「搜索框不需要这么长」）：
 *   只把**图谱页**的搜索框收窄 —— 其余页面的搜索框宽度保持不变。
 *   为什么用类名而不是在图谱页里直接改 `style.maxWidth`：内联样式会盖过
 *   所有 CSS 规则，将来谁想调宽度都得先去改代码里的魔数；类名则集中在这里一条规则里。
 *   ⛔ 谁开的谁关：调用方（`GraphPage`）切页时必须传 `false` 回来，否则这条
 *      收窄规则会跟着整条常驻搜索栏留到别的页面去。
 */
export function setSearchBarCompact(on: boolean): void {
  if (!barRef.current) return;
  barRef.current.setCompact(on);
}
