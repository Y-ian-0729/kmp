import { expect, it, vi, afterEach, beforeEach } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { Settings } from '../src/app/pages/Settings';

vi.mock('@tauri-apps/api/core', async (load) => ({
  ...await load<typeof import('@tauri-apps/api/core')>(),
  invoke: vi.fn().mockResolvedValue({}),
}));

function maintenance() {
  const root = document.createElement('div');
  const page = Object.assign(Object.create(Settings.prototype), {
    root, values: { vault_path: 'A' },
    renderTrashBlock: () => document.createElement('div'),
    renderAboutBlock: () => document.createElement('div'),
  });
  root.append(page.renderMaintenanceBlock());
  const find = (key: string) => root.querySelector<HTMLButtonElement>(`[data-maint="${key}"]`);
  return { page, find };
}

beforeEach(() => { vi.clearAllMocks(); });
afterEach(() => { vi.restoreAllMocks(); vi.clearAllMocks(); });

it('预演只读，显示整份报告，确认后只写一次', async () => {
  vi.mocked(invoke).mockResolvedValue('报告和警告');
  const { find } = maintenance();
  const preview = find('rebuild-dry')!;
  preview.click();
  preview.click();
  expect(preview.disabled).toBe(true);
  await vi.waitFor(() => expect(find('out')?.textContent).toBe('报告和警告'));
  expect(invoke).toHaveBeenCalledTimes(1);
  expect(invoke).toHaveBeenCalledWith('kmp_rebuild_index', { dryRun: true });
  const confirm = vi.spyOn(window, 'confirm').mockReturnValueOnce(false).mockReturnValue(true);
  const apply = find('rebuild-apply')!;
  apply.click();
  expect(invoke).toHaveBeenCalledTimes(1);
  apply.click();
  apply.click();
  expect(confirm).toHaveBeenCalledTimes(2);
  expect(invoke).toHaveBeenCalledTimes(2);
  expect(invoke).toHaveBeenLastCalledWith('kmp_rebuild_index', { dryRun: false });
});

it('切换记忆库后不能沿用旧预演，导出失败显示文件名', async () => {
  const { page, find } = maintenance();
  vi.mocked(invoke).mockResolvedValueOnce('报告')
    .mockResolvedValueOnce({ dir: 'temp', files: 1, categories: 1, errors: ['failed.md'] });
  find('rebuild-dry')!.click();
  await vi.waitFor(() => expect(find('rebuild-apply')).toBeTruthy());
  page.values.vault_path = 'B';
  find('rebuild-apply')!.click();
  expect(invoke).toHaveBeenCalledTimes(1);
  find('export')!.click();
  await vi.waitFor(() => expect(find('out')?.textContent).toContain('failed.md'));
  expect(find('out')?.className).toContain('--err');
});
