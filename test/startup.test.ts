import { describe, expect, it, vi } from 'vitest';
import { readSettings } from '../src/app/read-settings';
import { Router } from '../src/app/components/Router';

const state = vi.hoisted(() => {
  let resolve!: () => void;
  const promise = new Promise<void>(done => { resolve = done; });
  return {
    invoke: vi.fn(),
    mount: vi.fn(),
    unmount: vi.fn(),
    gate: { promise, resolve },
  };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: state.invoke }));
vi.mock('../src/app/components/Sidebar', () => ({ NAV_ITEMS: [] }));
vi.mock('../src/app/components/card-lookup', () => ({ closeCardDetail: vi.fn() }));
vi.mock('../src/app/learning', () => ({ resumeLinkedCard: vi.fn() }));
vi.mock('../src/app/pages/MainChat', () => ({
  MainChat: class {
    constructor(private host: HTMLElement) {}
    resume() {}
    appendQuote(text: string) { this.host.append(text); }
  },
}));
vi.mock('../src/app/pages/Cards', async () => {
  await state.gate.promise;
  return {
    CardsPage: class {
      constructor(root: HTMLElement) { state.mount(); root.append('cards'); }
      unmount = state.unmount;
    },
  };
});

describe('主窗口启动与切换', () => {
  it('只合并同时发起的读取，失败、主动刷新和下一轮均重新获取', async () => {
    state.invoke.mockRejectedValueOnce(new Error('read')).mockResolvedValue({ hotkey: 'Alt+1' });
    const first = readSettings();
    expect(readSettings()).toBe(first);
    await expect(first).rejects.toThrow('read');
    const a = readSettings();
    const b = readSettings(true);
    expect(a).not.toBe(b);
    expect(await a).toEqual({ hotkey: 'Alt+1' });
    await readSettings();
    expect(state.invoke).toHaveBeenCalledTimes(4);
  });

  it('模块未加载完就返回聊天时不挂载旧页面，旧深链与引用仍可用', async () => {
    const host = document.createElement('main');
    document.body.append(host);
    history.replaceState(null, '', '#/cards');
    const router = new Router(host);
    await router.quote('Q');
    state.gate.resolve();
    await vi.dynamicImportSettled();
    expect(state.mount).not.toHaveBeenCalled();
    expect(router.active.page).toBe('mainchat');
    expect(host.textContent).toBe('Q');

    expect(await router.navigate('#/vault?tab=learn&q=light')).toBe('cards');
    expect(host.dataset.route).toBe('#/cards?q=light');
    expect(state.mount).toHaveBeenCalledTimes(1);
    await router.quote('A');
    expect(host.textContent).toBe('QA');
    expect(state.unmount).toHaveBeenCalledTimes(1);
    host.remove();
  });
});
