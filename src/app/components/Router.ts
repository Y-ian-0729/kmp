import { NAV_ITEMS } from "./Sidebar";
import { MainChat } from "../pages/MainChat";
import { confirmCardLeave, hasCardDraft } from "../card-draft";
import { resumeLinkedCard } from "../learning";
import { closeCardDetail } from "./card-lookup";
import { log } from "../log";
import { t } from "../locale";

// 阅读页依赖文档参数，不在自检遍历的顶层导航里。
export const BASE_ROUTES = NAV_ITEMS.map(item => item.path);
export const ROUTES = BASE_ROUTES.slice();

export function parseHash(hash?: string): { base: string; params: URLSearchParams } {
  const raw = hash ?? (window.location.hash || '#/');
  const qi = raw.indexOf('?');
  const base = (qi >= 0 ? raw.slice(0, qi) : raw) || '#/';
  const query = qi >= 0 ? raw.slice(qi + 1) : '';
  return { base, params: new URLSearchParams(query) };
}

export function buildHash(base: string, params: Record<string, string | undefined>): string {
  const qs = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== '') qs.set(k, v);
  }
  const q = qs.toString();
  return q ? `${base}?${q}` : base;
}

// 兼容已保存的旧版记忆库深链。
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

// PAGE_NAMES 保留自检用的中文快照，界面通过 pageName 取当前语言。
export const PAGE_NAMES: Record<string, string> = { '#/study/read': '阅读' }; // i18n-keep
const PAGE_NAME_KEYS: Record<string, string> = { '#/study/read': 'nav.read' };
for (const item of NAV_ITEMS) {
  PAGE_NAMES[item.path] = item.label;
  PAGE_NAME_KEYS[item.path] = item.labelKey;
}

export function pageName(...hashes: string[]): string {
  for (const h of hashes) {
    const key = PAGE_NAME_KEYS[h];
    if (key) return t(key);
  }
  return t('nav.unknown');
}

interface Page {
  page: string;
  inst?: { unmount(): void };
}

export class Router {
  private chat?: { host: HTMLDivElement; instance: MainChat };
  private deciding = false;
  private revision = 0;
  private ready: Promise<void>;
  public navLog: string[] = [];
  public active: Page = { page: '' };

  constructor(private contentEl: HTMLElement) {
    window.addEventListener('hashchange', event => {
      if (event.newURL === location.href && !this.deciding) {
        this.ready = this.change(new URL(event.oldURL).hash || '#/');
      }
    });
    this.ready = this.render();
  }

  private async change(previous: string) {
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
    await this.render();
  }

  async quote(text: string): Promise<void> {
    if (!text.trim() || this.deciding) return;
    if (this.active.page !== 'mainchat') {
      if (hasCardDraft() && !await confirmCardLeave()) return;
      history.pushState(null, '', '#/');
      this.ready = this.render();
    }
    this.chat?.instance.appendQuote(text);
  }

  // 解析模块与挂载分开。快速切页时，过期的导入不能再触发构造、监听或写入 DOM。
  private async load(hash: string, focus: string | null): Promise<() => Page> {
    const root = this.contentEl;
    switch (hash) {
      case '#/graph': {
        const { GraphPage } = await import('../pages/Graph');
        return () => {
          const host = document.createElement('div');
          host.className = 'page page-vault';
          host.dataset.module = 'graph';
          root.append(host);
          return { page: 'graph', inst: new GraphPage(host, focus) };
        };
      }
      case '#/cards': {
        const { CardsPage } = await import('../pages/Cards');
        return () => ({ page: 'cards', inst: new CardsPage(root) });
      }
      case '#/study': {
        const { Study } = await import('../pages/Study');
        return () => ({ page: 'study', inst: new Study(root) });
      }
      case '#/study/read': {
        const { Reader } = await import('../pages/Reader');
        return () => ({ page: 'reader', inst: new Reader(root) });
      }
      case '#/settings': {
        const { Settings } = await import('../pages/Settings');
        return () => ({
          page: 'settings',
          inst: new Settings(root, {
            focus: focus ?? undefined,
            hasSession: () => this.chat?.instance.hasSession() ?? false,
          }),
        });
      }
      default:
        return () => {
          root.textContent = pageName(hash) + t('router.placeholderSuffix');
          return { page: hash.replace('#/', '') };
        };
    }
  }

  private async render(): Promise<void> {
    const revision = ++this.revision;
    const normalized = normalizeLegacyHash();
    if (normalized) {
      try {
        history.replaceState(null, '', normalized);
      } catch (error) {
        log('[ui:nav] legacy replaceState', error);
      }
    }
    const rawHash = normalized ?? (location.hash || '#/');
    const { base: hash, params } = parseHash(rawHash);
    const root = this.contentEl;
    if (this.active.page) closeCardDetail(root);
    if (this.active.page !== 'mainchat') this.active.inst?.unmount();
    this.active = { page: '' };
    root.replaceChildren();
    root.scrollTop = 0;
    root.dataset.route = rawHash;
    root.removeAttribute('aria-busy');
    document.getElementById('app-root')?.classList.add('workspace');

    if (hash === '#/') {
      // 主对话同步挂载，离开只拆下宿主，保留草稿和仍在生成的回答。
      if (this.chat) {
        root.append(this.chat.host);
        this.chat.instance.resume();
      } else {
        const host = document.createElement('div');
        host.className = 'chat-host';
        root.append(host);
        this.chat = { host, instance: new MainChat(host) };
      }
      this.active = { page: 'mainchat', inst: this.chat.instance };
    } else {
      root.setAttribute('aria-busy', 'true');
      // 本地模块通常在一帧内完成。较慢的设备上才显示载入状态，避免切页时白屏。
      const loading = window.setTimeout(() => {
        if (revision !== this.revision) return;
        const status = document.createElement('div');
        status.className = 'route-status';
        status.setAttribute('role', 'status');
        status.textContent = t('shell.loading', { page: pageName(hash) });
        root.replaceChildren(status);
      }, 140);
      const url = location.href;
      try {
        const mount = await this.load(hash, params.get('focus'));
        if (revision !== this.revision || url !== location.href) return;
        root.querySelector('.route-status')?.remove();
        this.active = mount();
      } catch (error) {
        if (revision !== this.revision || url !== location.href) return;
        console.error('[ui:nav]', hash, error);
        const message = document.createElement('div');
        message.className = 'route-status route-status--error';
        message.setAttribute('role', 'alert');
        message.textContent = t('shell.failed', { page: pageName(hash) });
        const retry = document.createElement('button');
        retry.textContent = t('cardsUI.retry');
        retry.onclick = () => { this.ready = this.render(); };
        message.append(retry);
        root.replaceChildren(message);
        return;
      } finally {
        window.clearTimeout(loading);
        if (revision === this.revision) root.removeAttribute('aria-busy');
      }
    }
    this.navLog.push(hash);
    log('[ui:nav] route=' + hash);
    // 兼容 replaceState 不触发 hashchange 的场景。
    window.dispatchEvent(new CustomEvent('kmp-route', { detail: { hash } }));
    resumeLinkedCard(rawHash);
  }

  async navigate(hash: string): Promise<string> {
    const target = normalizeLegacyHash(hash) ?? hash;
    const before = location.href;
    if (location.hash !== target) location.hash = target;
    if (before !== location.href) {
      await new Promise<void>(resolve => window.addEventListener('hashchange', () => resolve(), { once: true }));
    } else if (this.contentEl.dataset.route !== location.hash && !this.deciding) {
      this.ready = this.change(this.contentEl.dataset.route ?? '#/');
    }
    await this.ready;
    return this.contentEl.textContent ?? '';
  }
}
