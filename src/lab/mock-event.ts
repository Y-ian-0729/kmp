// UI Lab：事件通道桩。
//
// 无头环境没有 Rust 侧事件源。原来的做法是"订阅即成功、永不触发" —— 页面不会报错，
// 但也意味着**所有"要等事件才出现"的状态永远采不到**（实测：popup 的 streaming/done 两态、
// 面板的澄清条都属于这一类）。
//
// 现在改为：订阅真实登记，并暴露一个 **lab-only 投递入口** `__labEmit`，
// 由 lab 注入脚本按 URL 参数（`?labevents=[{"event":...,"payload":...}]`）调用。
// 这样"事件驱动"的状态也能被采集，而且**投递是显式的** —— 不会伪造出页面自己不会走到的状态。

export type UnlistenFn = () => void;

type Handler = (e: { payload: unknown; event: string }) => void;

const handlers = new Map<string, Set<Handler>>();

export async function listen<T>(
  event: string,
  handler: (e: { payload: T; event: string }) => void
): Promise<UnlistenFn> {
  if (!handlers.has(event)) handlers.set(event, new Set());
  handlers.get(event)!.add(handler as Handler);
  return () => {
    handlers.get(event)?.delete(handler as Handler);
  };
}

export async function once<T>(
  event: string,
  handler: (e: { payload: T; event: string }) => void
): Promise<UnlistenFn> {
  const off = await listen<T>(event, (e) => {
    off();
    handler(e);
  });
  return off;
}

export async function emit(_event: string, _payload?: unknown): Promise<void> {
  /* no-op：页面侧主动 emit 在 lab 里没有接收方 */
}

/** lab-only：把事件投递给已注册的处理器（供 `?labevents=` 驱动）。 */
declare global {
  interface Window {
    __labEmit?: (event: string, payload?: unknown) => number;
  }
}

if (typeof window !== "undefined") {
  window.__labEmit = (event: string, payload?: unknown): number => {
    const set = handlers.get(event);
    if (!set) return 0;
    let n = 0;
    set.forEach((h) => {
      try {
        h({ event, payload });
        n += 1;
      } catch (e) {
        console.error(`[lab] __labEmit(${event}) 处理器抛错:`, e);
      }
    });
    return n;
  };
}
