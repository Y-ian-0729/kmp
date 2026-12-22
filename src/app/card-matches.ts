import { openModal } from './card-dialog';
import { t } from './locale';

export type CardMatch = {
  path: string;
  title?: string;
  origin?: string;
  created?: string;
  lead?: string;
};

/** A file path identifies the card even when title and source are identical. */
export function chooseCard(word: string, matches: CardMatch[], open: (path: string, title: string) => void): void {
  if (!matches.length) return;
  if (matches.length === 1) {
    open(matches[0].path, matches[0].title || word);
    return;
  }
  const list = document.createElement('div');
  list.className = 'card-matches';
  const dialog = openModal({
    title: t('cardsUI.matches', { word, n: matches.length }),
    content: list,
    actions: [{ label: t('cardmenu.openCardEditor.08'), run: () => true }],
  });
  for (const match of matches) {
    const item = document.createElement('button');
    item.type = 'button';
    item.textContent = match.lead || match.title || word;
    const hint = document.createElement('small');
    hint.textContent = [match.created, match.path].filter(Boolean).join(' · ');
    item.append(hint);
    item.addEventListener('click', () => {
      dialog.close();
      open(match.path, match.title || word);
    });
    list.append(item);
  }
  list.querySelector('button')?.focus();
}
