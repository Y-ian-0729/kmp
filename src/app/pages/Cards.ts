import { CardList } from "./CardList";

export class CardsPage {
  private list: CardList;

  constructor(container: HTMLElement) {
    const wrap = document.createElement('div');
    wrap.className = 'page page-vault';
    wrap.dataset.module = 'cards';
    const host = document.createElement('div');
    host.className = 'vault-section vault-section--cards';
    wrap.append(host);
    container.replaceChildren(wrap);
    this.list = new CardList(host);
  }

  unmount() {
    this.list.unmount();
  }
}
