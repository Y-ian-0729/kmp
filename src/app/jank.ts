/**
 * 主线程长任务观测（阶段：开卷卡顿整改 · 批 5「可验证性」）。
 *
 * ── 为什么需要这个文件 ────────────────────────────────────────────────────
 * 这次整改的全部结论都是**时间**（打开 1.3 s 后开工、连跑 8 分 14 秒、每页
 * 60–100 ms 顿挫），而全库此前 `longtask` / `PerformanceObserver` 一处都没有
 * （2026-10-22 grep 实测 0 处，只命中那两句注释）。
 *
 * 没有观测面的后果是：任何一条"打开更快了""不卡了"的说法都**无法被证伪**。
 * 改回旧写法（打开时开工、一次建全文字层）照样让 `tsc` / `eslint` / 审计脚本
 * 全绿 —— 用户重新经历顿挫，而所有判据都说好。
 *
 * ── 口径（刻意只记一件事）────────────────────────────────────────────────
 * 只记「主线程连续被占满 ≥ 50 ms 的任务」—— 浏览器的 Long Tasks API 就是这个定义，
 * 它恰好是"界面顿一下、点了没反应"的物理量。不记滚动帧率（离屏宿主里量不准）、
 * 不记 FPS（合成器行为与窗口是否前台有关，不可复现）。
 *
 * ── 为什么不常开 ──────────────────────────────────────────────────────────
 * 观测器只在**自检**里按需启动（`jankStart()`）。产品路径上不装：它本身不贵，
 * 但一条常驻的观测器等于在用户的每个进程里多留一个缓冲区，而它**不改善任何体验**。
 * 要它是因为判据需要它，不是因为用户需要它。
 */

/** 一次长任务（毫秒）。 */
export interface JankEntry {
  /** `performance.now()` 时间基准下的开始时刻。 */
  start: number;
  /** 持续时长（≥50 ms，浏览器的门槛）。 */
  duration: number;
}

export interface JankStats {
  /** 观测器能不能用。`false` 时下面的数字**全部无意义**，不许当成"不卡"。 */
  supported: boolean;
  /** 观察到的长任务条数（≥50 ms）。 */
  count: number;
  /** 其中超过 100 ms 的条数 —— 「顿一下」与「明显卡住」的分界。 */
  count100: number;
  /** 最长一条（ms）；没有则为 0。 */
  max: number;
  /** 所有长任务累计（ms）。 */
  total: number;
  /** 最长的三条，便于排查（升序无关，按发生顺序）。 */
  worst: JankEntry[];
}

/** 环形缓冲上限：自检窗口只有几秒，200 条足够，且不会在长跑里吃掉内存。 */
const MAX_ENTRIES = 200;

let observer: PerformanceObserver | null = null;
let entries: JankEntry[] = [];
let supported = false;
let started = false;

function isLongTaskSupported(): boolean {
  try {
    const list = (
      PerformanceObserver as unknown as { supportedEntryTypes?: readonly string[] }
    ).supportedEntryTypes;
    return Array.isArray(list) ? list.includes('longtask') : false;
  } catch {
    return false;
  }
}

/**
 * 启动观测（幂等）。**必须在被测动作之前**调用。
 *
 * 不支持的宿主不会抛错，只是 `supported` 保持 false —— 由判据去如实报"测不了"，
 * 而不是把 0 条当成"不卡"（那是本项目最忌讳的假绿）。
 */
export function jankStart(): void {
  if (started) return;
  started = true;
  if (typeof PerformanceObserver === 'undefined') return;
  if (!isLongTaskSupported()) return;
  try {
    observer = new PerformanceObserver((list) => {
      for (const e of list.getEntries()) {
        if (entries.length >= MAX_ENTRIES) entries.shift();
        entries.push({ start: e.startTime, duration: e.duration });
      }
    });
    observer.observe({ entryTypes: ['longtask'] });
    supported = true;
  } catch {
    observer = null;
    supported = false;
  }
}

/**
 * 把「已产生但还在队列里」的条目**并入** `entries`。
 *
 * ⚠⚠ 这里有个把整组判据变成假绿的陷阱（2026-10-22 实测踩到）：
 *   `observer.takeRecords()` 会把队列**取空并返回**那些条目。若只调用它、
 *   不处理返回值，等于**把还没派发给回调的长任务全部丢掉**。
 *   症状极具欺骗性：`supported === true`、观测器建得成功、日志一切正常，
 *   而读数恒为 0 —— 于是"不卡"的结论其实是"什么都没记到"。
 *   （第一次真机跑就是这样：自造 130 ms 忙等，读到最长 0 ms，
 *     自证 `sawIt=false` 才把这个 bug 暴露出来。自证那一步的价值就在这。）
 */
function drainInto(): void {
  if (!observer) return;
  let recs: PerformanceEntryList;
  try {
    recs = observer.takeRecords();
  } catch {
    return;
  }
  for (const e of recs) {
    if (entries.length >= MAX_ENTRIES) entries.shift();
    entries.push({ start: e.startTime, duration: e.duration });
  }
}

/** 清空已记到的条目（不影响观测器本身）。 */
export function jankReset(): void {
  entries = [];
  // 这里**故意**把队列取空后丢掉：这是"清场"，上一段动作的尾巴不许漏进下一段
  // （与 `drainInto()` 相反 —— 那里是取空后必须收下）。
  try {
    observer?.takeRecords();
  } catch {
    /* 观测器已 disconnect 时忽略 */
  }
}

/**
 * 给出统计。调用前会把队列里的条目先收进来。
 *
 * ⚠ 必须 `await` 一次**宏任务**（`setTimeout 0`）之后再取：Long Tasks 的条目是
 *   异步派发的，刚 `await` 完动作立刻读，最后一条往往还没到 —— 那会让"刚好卡了
 *   一下"被读成 0。这个坑与 `store-raster.worker.ts` 里 `yieldMacrotask` 同源。
 */
export async function jankStats(): Promise<JankStats> {
  drainInto();
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  // 宏任务之间可能又派发了一批（比如上面那次 await 自己的收尾）⇒ 再并一次。
  drainInto();
  if (!supported) {
    return { supported: false, count: 0, count100: 0, max: 0, total: 0, worst: [] };
  }
  const count100 = entries.filter((e) => e.duration > 100).length;
  const total = entries.reduce((s, e) => s + e.duration, 0);
  const max = entries.reduce((m, e) => (e.duration > m ? e.duration : m), 0);
  const worst = [...entries].sort((a, b) => b.duration - a.duration).slice(0, 3);
  return { supported: true, count: entries.length, count100, max, total, worst };
}

/**
 * 观测器自检：故意占满主线程 >>100 ms 一次，看它能不能被记到。
 *
 * ── 为什么必须有这一步（否则整组判据是空的）──────────────────────────────
 * 「开书 0 次 >100 ms 停顿」这条断言有一个天然的假绿形态：**观测器根本没工作**
 * （条目没派发、API 不支持、时间基准不对），于是它永远读到 0 条。
 * 先证明"我能记到一次我知道自己造出来的停顿"，那条 0 才有意义。
 *
 * 代价：自检自己的这条 130 ms 忙等会进统计 ⇒ 调用方必须在**之后** `jankReset()`。
 */
export async function jankSelfCheck(): Promise<{ supported: boolean; sawIt: boolean; max: number }> {
  jankStart();
  if (!supported) return { supported: false, sawIt: false, max: 0 };
  jankReset();
  const t0 = performance.now();
  // 忙等：必须是同步占满主线程，`await` 会让出线程、形不成长任务。
  while (performance.now() - t0 < 130) {
    /* spin */
  }
  const s = await jankStats();
  return { supported: true, sawIt: s.count >= 1, max: s.max };
}
