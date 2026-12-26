import { invoke } from "@tauri-apps/api/core";
import { createIcon, setIcon, type IconName } from "../icons";
import { openCardDetail } from "./card-lookup";
import { NAV_ITEMS, navLabel } from "./Sidebar";
import { log } from "../log";
import { t, tn } from "../locale";

interface RecallHit {
  file: string;
  title: string;
  snippet?: string;
  basis?: string[];
}

const barRef: { current?: SearchBar } = {};

// 图谱保留工具栏内的搜索框。其它页面在原地打开检索窗口，共用请求和键盘逻辑。
export class SearchBar {
  private root = document.createElement('div');
  private wrap = document.createElement('div');
  private input = document.createElement('input');
  private clearBtn = document.createElement('button');
  private results = document.createElement('div');
  private actions = document.createElement('div');
  private dialog = document.createElement('dialog');
  private timer?: number;
  private seq = 0;
  private active = -1;
  private graphText = '';

  constructor() {
    barRef.current = this;
    this.root.className = 'search-bar';
    this.root.id = 'kmp-searchbar';
    this.wrap.className = 'search-input-wrap';
    this.actions.className = 'search-bar__actions';
    this.actions.id = 'kmp-searchbar-actions';
    this.results.className = 'searchbar__results';
    this.results.id = 'quick-options';
    this.results.setAttribute('role', 'listbox');
    this.results.setAttribute('aria-label', t('shell.find'));
    this.results.hidden = true;
    const input = this.input;
    input.className = 'search-input';
    input.id = 'kmp-searchbar-input';
    input.placeholder = t('searchbar.placeholder');
    input.autocomplete = 'off';
    input.inputMode = 'search';
    input.enterKeyHint = 'search';
    input.autocapitalize = 'off';
    input.spellcheck = false;
    input.setAttribute('role', 'combobox');
    input.setAttribute('aria-autocomplete', 'list');
    input.setAttribute('aria-controls', this.results.id);
    input.setAttribute('aria-expanded', 'false');
    input.setAttribute('aria-label', t('searchbar.aria'));
    const clear = this.clearBtn;
    clear.type = 'button';
    clear.className = 'card-toolbar__clear';
    clear.setAttribute('aria-label', t('searchbar.clear'));
    clear.title = t('searchbar.clear');
    setIcon(clear, 'close');
    clear.hidden = true;
    clear.onclick = () => {
      input.value = '';
      if (document.activeElement === input) this.refresh();
      else input.focus();
    };
    this.wrap.append(createIcon('search', 'search-icon'), input, clear);
    this.root.append(this.wrap, this.actions, this.results);
    this.dialog.className = 'quick-find';
    this.dialog.setAttribute('aria-label', t('shell.find'));
    const close = document.createElement('button');
    close.type = 'button';
    close.className = 'quick-find__close';
    close.setAttribute('aria-label', t('panel.cancel'));
    close.textContent = 'Esc';
    close.onclick = () => this.close();
    this.dialog.append(close);
    this.dialog.addEventListener('cancel', e => { e.preventDefault(); this.close(); });
    this.dialog.addEventListener('click', e => {
      if (e.target !== this.dialog) return;
      const r = this.dialog.getBoundingClientRect();
      if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) this.close();
    });
    input.addEventListener('input', e => {
      if ((e as InputEvent).isComposing) this.reset();
      else this.refresh();
    });
    input.addEventListener('compositionend', () => this.refresh());
    input.addEventListener('focus', () => { if (this.results.hidden) this.refresh(); });
    input.addEventListener('keydown', e => this.onKey(e));
    window.addEventListener('kmp-find', () => this.open());
    window.addEventListener('keydown', e => {
      if (!this.root.isConnected || e.defaultPrevented || e.isComposing || e.altKey || e.shiftKey || e.repeat) return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        this.open();
      }
    });
    const dismiss = (e: Event) => {
      if (this.dialog.open || this.results.hidden) return;
      const target = e.target as Node;
      if (!this.wrap.contains(target) && !this.results.contains(target)) this.reset();
    };
    document.addEventListener('pointerdown', dismiss);
    document.addEventListener('focusin', dismiss);
  }

  mount(parent: HTMLElement) { parent.append(this.root, this.dialog); }
  getActionsSlot() { return this.actions; }
  setCompact(on: boolean) { this.root.classList.toggle('search-bar--compact', on); }

  setVisible(visible: boolean) {
    this.close();
    this.root.hidden = !visible;
  }

  private open() {
    if (!this.root.isConnected) return;
    if (!this.dialog.open && document.querySelector('dialog[open], [aria-modal="true"]:not([hidden]), .kmp-modal-mask, .img-lb')) return;
    if (this.root.hidden && !this.dialog.open) {
      this.graphText = this.input.value;
      this.input.value = '';
      this.input.placeholder = t('shell.findHint');
      this.input.setAttribute('aria-label', this.input.placeholder);
      this.dialog.prepend(this.wrap);
      this.dialog.append(this.results);
      this.dialog.showModal();
    }
    if (document.activeElement === this.input && this.results.hidden) this.refresh();
    this.input.focus();
    this.input.select();
  }

  private close() {
    this.reset();
    if (!this.dialog.open) return;
    this.dialog.close();
    this.root.prepend(this.wrap);
    this.root.append(this.results);
    this.input.placeholder = t('searchbar.placeholder');
    this.input.setAttribute('aria-label', t('searchbar.aria'));
    this.input.value = this.graphText;
    this.clearBtn.hidden = !this.graphText.trim();
  }

  private reset() {
    ++this.seq;
    window.clearTimeout(this.timer);
    this.timer = undefined;
    this.results.hidden = true;
    this.results.replaceChildren();
    this.active = -1;
    this.input.removeAttribute('aria-activedescendant');
    this.input.setAttribute('aria-expanded', 'false');
    this.input.removeAttribute('aria-busy');
    this.clearBtn.hidden = !this.input.value.trim();
  }

  private onKey(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    const items = this.results.querySelectorAll<HTMLElement>('[role=option]');
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      if (!this.dialog.open) {
        this.input.value = '';
        this.input.blur();
      }
      this.close();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      if (!items.length) return;
      e.preventDefault();
      e.stopPropagation();
      const down = e.key === 'ArrowDown';
      this.active = this.active < 0 ? (down ? 0 : items.length - 1) :
        (this.active + (down ? 1 : -1) + items.length) % items.length;
      items.forEach((el, i) => el.setAttribute('aria-selected', String(i === this.active)));
      const item = items[this.active];
      this.input.setAttribute('aria-activedescendant', item.id);
      item.scrollIntoView?.({ block: 'nearest' });
    } else if (e.key === 'Enter' && !e.repeat) {
      e.preventDefault();
      e.stopPropagation();
      if (items.length) items[Math.max(0, this.active)].click();
      else if (this.input.value.trim()) this.refresh(true);
    }
  }

  private option(icon: IconName, title: string, hint: string, act: () => void) {
    const el = document.createElement('div');
    el.className = 'searchbar__item';
    el.id = 'quick-option-' + this.results.childElementCount;
    el.setAttribute('role', 'option');
    el.setAttribute('aria-selected', 'false');
    const label = document.createElement('span');
    label.className = 'searchbar__item-title';
    label.textContent = title;
    const basis = document.createElement('span');
    basis.className = 'searchbar__item-basis';
    basis.textContent = hint;
    el.append(createIcon(icon), label, basis);
    el.addEventListener('click', () => { this.close(); act(); });
    this.results.append(el);
    return el;
  }

  private refresh(immediate = false) {
    this.reset();
    const q = this.input.value.trim();
    if (!q && !this.dialog.open) return;
    this.input.setAttribute('aria-expanded', 'true');
    this.results.hidden = false;
    this.results.scrollTop = 0;
    if (this.dialog.open) {
      for (const entry of NAV_ITEMS) {
        const name = navLabel(entry);
        if (!q || name.toLowerCase().includes(q.toLowerCase())) {
          this.option(entry.icon, name, '↵', () => { location.hash = entry.path; });
        }
      }
    }
    if (!q) return;
    const status = document.createElement('div');
    status.className = 'searchbar__hd';
    status.setAttribute('role', 'status');
    status.textContent = t('shell.finding');
    this.results.append(status);
    this.input.setAttribute('aria-busy', 'true');
    const seq = this.seq;
    this.timer = window.setTimeout(() => void this.run(q, seq, status), immediate ? 0 : 240);
  }

  private async run(q: string, seq: number, status: HTMLElement) {
    try {
      const r = await invoke<{ hits: RecallHit[] }>('query_recall', {
        evidence: q, verdict: '', ts: Date.now(), windowLabel: null,
      });
      if (seq !== this.seq) return;
      const hits = r?.hits ?? [];
      if (!hits.length) {
        status.className = 'searchbar__empty';
        status.textContent = t('searchbar.empty', { q });
        return;
      }
      status.textContent = tn('searchbar.hits', hits.length, { n: hits.length });
      for (const h of hits) {
        const details = (h.basis ?? []).join(' · ') || t('searchbar.basisFallback');
        const item = this.option('cards', h.title, details, () => {
          const host = document.getElementById('app-content') ?? document.body;
          void openCardDetail(host, h.file, h.title);
        });
        item.setAttribute('aria-label', t('searchbar.openCard', { title: h.title }));
      }
    } catch (e) {
      if (seq !== this.seq) return;
      log('[searchbar] query_recall ' + String(e));
      status.className = 'searchbar__empty';
      status.textContent = t('searchbar.failed');
      const retry = document.createElement('button');
      retry.type = 'button';
      retry.textContent = t('panelUI.retry');
      retry.onclick = () => { this.input.focus(); this.refresh(true); };
      status.append(retry);
    } finally {
      if (seq === this.seq) this.input.removeAttribute('aria-busy');
    }
  }
}

export function getSearchBarActions(): HTMLElement | null {
  return barRef.current?.getActionsSlot() ?? null;
}

export function setSearchBarCompact(on: boolean): void {
  barRef.current?.setCompact(on);
}
