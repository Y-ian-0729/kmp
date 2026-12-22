import { invoke } from '@tauri-apps/api/core';
import { openModal } from './card-dialog';
import { t } from './locale';

interface CardDraft {
  owner: HTMLElement;
  title: string;
  dirty: () => boolean;
  saving: () => boolean;
  save: () => Promise<boolean>;
  discard: () => void;
}

let active: CardDraft | undefined;
let asking = false;

/** The floating detail and the full-file editor share one editing session. */
export function watchCardDraft(draft: CardDraft): () => void {
  active = draft;
  return () => {
    if (active === draft) active = undefined;
  };
}

export function hasCardDraft(): boolean {
  if (active && !active.owner.isConnected) active = undefined;
  return !!active?.dirty();
}

export function confirmCardLeave(): Promise<boolean> {
  if (asking || active?.saving()) return Promise.resolve(false);
  if (!hasCardDraft() || !active) return Promise.resolve(true);
  const draft = active;
  asking = true;
  return new Promise(resolve => {
    const content = document.createElement('div');
    content.className = 'card-confirm__title';
    content.textContent = draft.title;
    let leave = false;
    let save = false;
    openModal({
      title: t('cardsUI.unsaved'),
      compact: true,
      content,
      actions: [
        { label: t('cardsUI.stay'), primary: true, run: () => true },
        { label: t('cardsUI.saveLeave'), run: () => { save = true; } },
        { label: t('cardsUI.discard'), danger: true, run: () => { leave = true; } },
      ],
      onClose: () => {
        // Dismiss this dialog before saving so validation or a conflict opens
        // directly in the editor with its original selection still available.
        if (save) {
          void draft.save().then(resolve, () => resolve(false)).finally(() => { asking = false; });
          return;
        }
        if (leave) draft.discard();
        asking = false;
        resolve(leave);
      },
    });
  });
}

interface CardFile {
  path: string;
  body: string;
  frontmatter: Record<string, unknown>;
}

/** Shared by the title/prose editor and the raw file editor. */
export async function saveCardFile(original: CardFile, title: string, body: string): Promise<boolean> {
  const expectedTitle = String(original.frontmatter.title ?? '');
  try {
    await invoke('card_save', {
      cardPath: original.path, title, body, expectedBody: original.body, expectedTitle,
    });
    window.dispatchEvent(new CustomEvent('kmp-card-changed', { detail: { path: original.path } }));
    return true;
  } catch (error) {
    if (!String(error).includes('[CARD_CONFLICT]')) throw error;
  }

  const latest = await invoke<CardFile>('get_card', { cardPath: original.path });
  const columns = document.createElement('div');
  columns.className = 'card-compare';
  function version(label: string, value: string): HTMLTextAreaElement {
    const column = document.createElement('label');
    column.textContent = label;
    const area = document.createElement('textarea');
    area.value = value;
    area.readOnly = true;
    column.append(area);
    columns.append(column);
    return area;
  }
  version(t('cardsUI.onDisk'), String(latest.frontmatter.title ?? '') + '\n\n' + latest.body);
  const mine = version(t('cardsUI.mine'), title + '\n\n' + body);
  openModal({
    title: t('cardsUI.conflict'),
    desc: t('cardsUI.copyHint'),
    content: columns,
    actions: [
      { label: t('cardsUI.stay'), run: () => true },
      { label: t('cardsUI.copy'), primary: true, run: async () => {
        mine.focus();
        mine.select();
        await navigator.clipboard.writeText(mine.value);
      } },
    ],
  });
  return false;
}
