import { invoke } from '@tauri-apps/api/core';
import { confirmCardLeave, hasCardDraft } from '../card-draft';
import { cardToast } from '../card-dialog';
import { errText, t } from '../locale';
import { log } from '../log';
import { openFloatCard, closeFloatCard } from './floating-card';
import type { CardDetailData } from './CardDetail';

export interface CardNavigation {
  onSaved?: (path: string) => void;
  onOpen?: (code: string, title: string) => void;
  onClose?: () => void;
  onBrowse?: (card: HTMLElement, path: string) => void;
  trail?: { path: string; title: string; scroll: number }[];
  scroll?: number;
}

export const loading = new WeakMap<HTMLElement, object>();

// 全局搜索、图谱点选和卡内跳转共用同一浮层和加载记录。
function detailHost(host: HTMLElement): HTMLElement {
  return host.querySelector<HTMLElement>('.vault-section--cards, .page-vault[data-module="graph"]') ?? host;
}

export async function openCardDetail(
  host: HTMLElement, cardPath: string, fallbackTitle = '', options?: CardNavigation,
): Promise<void> {
  host = detailHost(host);
  const request = {};
  loading.set(host, request);
  await loadDetail(host, cardPath, fallbackTitle, request, options);
}

async function loadDetail(
  host: HTMLElement, cardPath: string, fallbackTitle: string, request: object, options?: CardNavigation,
): Promise<boolean> {
  const connected = host.isConnected;
  const current = () => loading.get(host) === request && (!connected || host.isConnected);
  try {
    if (hasCardDraft() && !(await confirmCardLeave())) return false;
    if (!current()) return false;
    const [detail, { renderCardDetail }] = await Promise.all([
      invoke<CardDetailData>('get_card', { cardPath }), import('./CardDetail'),
    ]);
    if (!current() || hasCardDraft()) return false;
    renderCardDetail(host, detail, options);
    return true;
  } catch (e) {
    if (!current()) return false;
    const message = t('carddetail.openCardDetail.01', { fallbackTitle, e: errText(e) });
    if (host.querySelector('.detail-panel') || hasCardDraft()) {
      cardToast(message, 'err');
      return false;
    }
    loading.delete(host);
    host.dispatchEvent(new CustomEvent('kmp-card-detail', { detail: null }));
    const handle = openFloatCard(host, {
      title: fallbackTitle || t('carddetail.handle.02'), dialogLabel: t('carddetail.handle.03'),
      onClose: () => loading.delete(host),
    });
    const err = document.createElement('div');
    err.className = 'cardlist-error';
    err.setAttribute('role', 'alert');
    err.textContent = message;
    const retry = document.createElement('button');
    retry.type = 'button';
    retry.className = 'card-detail-retry';
    retry.textContent = t('cardsUI.retry');
    retry.onclick = async () => {
      if (!handle.card.isConnected || retry.disabled) return;
      retry.disabled = true;
      retry.textContent = t('cardsUI.loading');
      await openCardDetail(host, cardPath, fallbackTitle, options);
      if (!handle.card.isConnected) return;
      retry.disabled = false;
      retry.textContent = t('cardsUI.retry');
      retry.focus();
    };
    handle.body.append(err, retry);
    return false;
  }
}

/** 一次打开可以包含等待桥卡落盘的多次查询。后续搜索、换卡和关闭都会使整次操作失效。 */
export function beginCardLookup(container: HTMLElement) {
  const host = detailHost(container);
  const request = {};
  loading.set(host, request);
  const connected = host.isConnected;
  const current = () => loading.get(host) === request && (!connected || host.isConnected);
  async function open(code: string, fallbackTitle = '', options?: CardNavigation) {
    if (!code || !current()) return null;
    try {
      const rows = await invoke<{ code?: string; path: string; title: string }[]>('list_cards', {
        includeStudy: true,
        includeSubject: true,
      });
      if (!current()) return null;
      const hit = rows.find(row => row.code === code);
      if (!hit) return null;
      const opened = await loadDetail(host, hit.path, hit.title || fallbackTitle, request, options);
      return opened ? { path: hit.path, title: hit.title } : null;
    } catch (e) {
      if (current()) {
        loading.delete(host);
        if (!host.querySelector('.detail-panel')) {
          host.dispatchEvent(new CustomEvent('kmp-card-detail', { detail: null }));
        }
        cardToast(t('carddetail.openCardDetail.01', { fallbackTitle, e: errText(e) }), 'err');
      }
      log(`[card-detail] code 解析失败 code=${code}: ${String(e)}`);
      return null;
    }
  }
  return { open, current };
}

export async function openCardDetailByCode(
  host: HTMLElement, code: string, fallbackTitle = '', options?: CardNavigation,
): Promise<{ path: string; title: string } | null> {
  if (!code) return null;
  return beginCardLookup(host).open(code, fallbackTitle, options);
}

export function closeCardDetail(host: HTMLElement): void {
  loading.delete(host);
  loading.delete(detailHost(host));
  const panel = host.querySelector('.detail-panel');
  if (panel && hasCardDraft()) {
    void confirmCardLeave().then(leave => {
      if (leave && panel.isConnected) closeFloatCard(host);
    });
    return;
  }
  closeFloatCard(host);
}
