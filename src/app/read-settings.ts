import { invoke } from '@tauri-apps/api/core';

type Settings = Record<string, unknown>;
let pending: Promise<Settings> | undefined;

// 仅合并同一轮同步发起的只读请求。下一轮即使上一份仍在传输，也重新读取，
// 防止保存设置、窗口重新激活后拿到旧值。
export function readSettings(force = false): Promise<Settings> {
  if (force) return invoke('get_settings');
  if (!pending) {
    pending = invoke<Settings>('get_settings');
    queueMicrotask(() => { pending = undefined; });
  }
  return pending;
}
