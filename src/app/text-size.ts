import { t } from './locale';

const key = 'kmp.text-size';
const options = [14, 16, 18, 20];

export function initTextSize(): number {
  const size = Number(localStorage.getItem(key));
  const current = options.includes(size) ? size : 16;
  document.documentElement.style.setProperty('--ui-text-size', current + 'px');
  return current;
}

export function textSizeControl(): HTMLElement {
  const label = document.createElement('label');
  label.className = 'text-size';
  label.append(t('learn.size'));
  const size = document.createElement('select');
  for (const px of options) size.append(new Option(px + ' px', String(px)));
  size.value = String(initTextSize());
  const preview = document.createElement('span');
  preview.textContent = t('learn.sample');
  size.onchange = () => {
    localStorage.setItem(key, size.value);
    initTextSize();
  };
  label.append(size, preview);
  return label;
}
