import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { Settings } from '../src/app/pages/Settings';

vi.mock('@tauri-apps/api/core', async load => ({
  ...await load<typeof import('@tauri-apps/api/core')>(),
  invoke: vi.fn().mockResolvedValue({}),
}));

let root: HTMLElement;
let page: Settings | null;
let offline: boolean;
const get = <T extends HTMLElement = HTMLElement>(selector: string) => root.querySelector<T>(selector)!;
const search = () => get<HTMLInputElement>('#settings-search');
const type = (value: string) => {
  search().value = value;
  search().dispatchEvent(new Event('input'));
};
function key(key: string, options: KeyboardEventInit = {}) {
  const e = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key, ...options });
  document.activeElement!.dispatchEvent(e);
  return e.defaultPrevented;
}
const ready = () => vi.waitFor(() => expect(get('#settings-field-judge_api_key')).not.toBeNull());

beforeEach(() => {
  vi.clearAllMocks();
  offline = false;
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener: vi.fn() }));
  vi.mocked(invoke).mockImplementation(async (cmd: string) => {
    if (cmd === 'get_settings') {
      if (offline) throw new Error('暂时无法读取');
      return { judge_provider: 'deepseek', search_provider: 'bocha', vault_path: 'test-vault' };
    }
    if (cmd === 'platform_info') return { android: false, desktop: true };
    if (cmd === 'key_help_targets' || cmd === 'study_trash_list') return [];
    if (cmd === 'settings_thinking_hint') return { enabled: true };
    return {};
  });
  root = document.createElement('div');
  document.body.append(root);
});
afterEach(() => {
  page?.unmount();
  page = null;
  root.remove();
  vi.unstubAllGlobals();
});

describe('设置导航', () => {
  it('搜索可直接跳到控件，中文输入法确认不跳焦点，清空后恢复页面', async () => {
    page = new Settings(root);
    await ready();
    expect(key('f', { ctrlKey: true })).toBe(true);
    expect(document.activeElement).toBe(search());
    type('提问服务密钥');
    expect(key('Enter', { isComposing: true })).toBe(false);
    expect(document.activeElement).toBe(search());
    key('Enter');
    expect(document.activeElement).toBe(get('#settings-field-judge_api_key'));
    key('f', { ctrlKey: true });
    key('Escape');
    expect(search().value).toBe('');
    expect(get('[data-group="vault"]').hidden).toBe(false);
  });

  it('无结果时可直接跳到其他分类，不把检索词留在顶部', async () => {
    page = new Settings(root);
    await ready();
    type('no-such-setting-552');
    expect(get('.settings-noresult').hidden).toBe(false);
    get<HTMLButtonElement>('.settings-shortcuts button:last-child').click();
    expect(search().value).toBe('');
    expect(get('.settings-noresult').hidden).toBe(true);
    expect(document.activeElement).toBe(get('.settings-maint'));
  });

  it('读取失败可原地重试，连点不重复请求，离开设置释放 Ctrl+F', async () => {
    offline = true;
    page = new Settings(root);
    const retry = () => get<HTMLButtonElement>('#settings-body .settings-error__diag');
    await vi.waitFor(() => expect(retry()).not.toBeNull());
    expect(get('#settings-field-judge_api_key')).toBeNull();
    offline = false;
    const button = retry();
    button.click();
    button.click();
    await ready();
    expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'get_settings')).toHaveLength(2);
    page.unmount();
    page = null;
    expect(key('f', { ctrlKey: true })).toBe(false);
  });
});
