// KMP · 老内核兜底：把 pdf.js 6.3 需要的「新语言能力」补上
//
// ── 一句话 ────────────────────────────────────────────────────────────────
// pdf.js 6.3.289 是按「2025 年的浏览器」写的。平板上的 WebView 是 Chromium 116
// （2023 年），缺了 25 样它要用的全局能力 ⇒ PDF 一加载就炸，整条链不可用。
// 本文件把这些能力补齐，**只在真的缺的时候补**，有的一律一个字节不碰。
//
// ── 为什么不是「升级 WebView 就好了」──────────────────────────────────────
// 这台平板的 WebView 版本由系统/厂商决定，用户改不了；而项目要求「平板功能与电脑
// 对齐」。等系统升级 = 把功能挂在别人手里。补齐是可控的那条路。
//
// ── 为什么必须做成一个「两边共用」的模块 ──────────────────────────────────
// 两个地方都要跑 pdf.js，而且**各有独立的全局环境**：
//   ① 主页面             —— `pdf.ts::loadPdfjs()`
//   ② 学习区加工后台线程  —— `store-raster.worker.ts::loadPdfjs()`
// Worker 的全局跟主页面**不是同一个**，主页面补的补丁**进不去**。
// 实测症状（真机，Chromium 116）：
//   worker 一起手就 `Uncaught ReferenceError: Iterator is not defined`，
//   然后 pdf.js 退到「假 worker」又缺 `Promise.try` ⇒ getDocument **永久 pending**
//   （不是崩，是卡住，最难查的那种）。
// ⇒ 必须同一份实现、两处各调一次。
//
// ── 补什么、为什么是这 25 样（不是拍脑袋抄的）────────────────────────────
// 清单是在平板真机上一层层试出来的：先补 2 样能 import、再补到 8 样 render 时炸在
// `getOrInsertComputed`、补到 25 样整本渲染成功（3 页 / 3.4 KB 样例，非白像素 6.6%
// ⇒ 真的画出了内容，不是白屏）。少一样都不行，多一样不必。
//
// ── 三条纪律 ─────────────────────────────────────────────────────────────
// ① **只补缺的**：每一样都先 `typeof … !== 'function'` 判断，有就不动。
//    新内核上调用本函数等于什么都没做（所以桌面端、将来的新平板都不受影响）。
// ② **补用 Object.defineProperty（配 configurable）而不是直接等号赋值**：
//    与规范里这些内建方法的属性特征一致，别人再 defines 也不会失败。
// ③ **单样失败不中断整体**：某个属性在个别内核上是 non-configurable，那一样补不上
//    —— 如实记进返回值（调用方会打进日志），继续补后面的。**绝不假装成功**。

/** 补完之后实际生效的名字（给调用方打日志用；空数组 = 内核本来就够用）。 */
export type PolyfillReport = string[];

const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';

/** 给某个对象上定义方法（不覆盖已有的；不可配置时静默跳过并如实返回 false）。 */
function defineFn(target: object, name: string, fn: unknown): boolean {
  const t = target as Record<string, unknown>;
  if (typeof t[name] === 'function') return false; // 已经有了 ⇒ 一个字节不碰
  try {
    Object.defineProperty(target, name, {
      value: fn,
      writable: true,
      enumerable: false,
      configurable: true,
    });
    return true;
  } catch {
    // non-configurable / 冻结对象：补不上就是补不上，交给调用方如实报
    return false;
  }
}

/** 给某个普通对象上定义静态方法（同上）。 */
function defineStatic(target: object, name: string, fn: unknown): boolean {
  return defineFn(target, name, fn);
}

/**
 * 装一样、装上了就记账。
 *
 * ★ 2026-11-24（代码评审 🟢 nit · 本次自查）：原来每个装点写成
 *   `defineFn(...) && applied.push('X')` 这种短路表达式语句 —— 语义没错，
 *   但 ESLint 的 `no-unused-expressions` 会把 18 处全判成错误，`pnpm lint`
 *   从"本来只有一条基线红"变成 19 条，等于把项目的门禁弄脏了。
 *   改成普通函数调用后，既没有 lint 报错，读起来也更直白：
 *   先装，装上了（返回 true）才记账。
 */
function install(list: PolyfillReport, name: string, fn: () => boolean): void {
  if (fn()) list.push(name);
}

/**
 * 装上全部兜底。**幂等**：反复调用只会在第一次真的补东西。
 *
 * @returns 这一次实际补上的名字；空数组 = 内核本来就够用。
 */
export function installEs2025Polyfills(): PolyfillReport {
  const applied: PolyfillReport = [];
  const g = globalThis as unknown as Record<string, unknown>;

  // ── 1. Iterator（ES2025）—— 这一样是「致命项」──────────────────────────
  // pdf.js 在**模块求值期**就执行 `Iterator.prototype.join` 那条判断，
  // `Iterator` 本身不存在 ⇒ 抛 ReferenceError ⇒ 同一 chunk 后面的代码**全都不执行**。
  // 这就是当初「平板主壳完全空白」的根因（后来把 pdf.js 改成动态 import 才隔离掉）。
  if (typeof g.Iterator === 'undefined') {
    // 规范里 `Iterator` 是个抽象类：`new Iterator()` 会抛。这里给个空类，
    // 只为了「能读 `.prototype`」和「能被 extends」——pdf.js 只做这两件事。
    g.Iterator = class Iterator {};
    applied.push('Iterator');
  }
  const IterCtor = g.Iterator as { prototype: object } | undefined;
  if (IterCtor && IterCtor.prototype) {
    // pdf.js 自己也会补 `join`，但它那行在 `Iterator` 存在的前提下才跑得到。
    // 这里补一份保证「即使某天它不补了也还能用」。`[...this]` 要求 this 可迭代，
    // pdf.js 传给它的都是真迭代器（或者已经被它自己 `from` 过的对象）。
    install(applied, 'Iterator.prototype.join', () =>
      defineFn(IterCtor.prototype, 'join', function (this: Iterable<unknown>, sep?: string) {
        return [...this].join(sep === undefined ? ',' : sep);
      }),
    );
  }

  // ── 2. Promise.withResolvers / Promise.try（ES2024 / ES2025）────────────
  // pdf.js 正文里 `withResolvers` 用了 27 处、`Promise.try` 4 处（6.3.289 实测计数）。
  // ⚠ 特别注意：pdf.js 的 `legacy/` 构建**也没有**补 withResolvers（搜赋值语句 0 命中），
  //   所以「换 legacy 构建」并不能省掉这一样 —— 那条路我们因此没选。
  install(applied, 'Promise.withResolvers', () =>
    defineStatic(Promise, 'withResolvers', function <T>() {
      let resolve!: (v: T | PromiseLike<T>) => void;
      let reject!: (e: unknown) => void;
      const promise = new Promise<T>((res, rej) => {
        resolve = res;
        reject = rej;
      });
      return { promise, resolve, reject };
    }),
  );

  install(applied, 'Promise.try', () =>
    defineStatic(Promise, 'try', function <T>(fn: (...a: unknown[]) => T, ...args: unknown[]) {
      return new Promise<T>((resolve) => resolve(fn(...args)));
    }),
  );

  // ── 3. Uint8Array 的 base64 / hex 编解码（ES2026）──────────────────────
  // pdf.js 用它做「内联数据 ↔ 字节」的互转（内嵌字体、图像流）。
  // 这里自己实现，**不依赖 btoa/atob**：Worker 里有，但老内核上 atob 对二进制
  // 字符串的处理会踩「超出 Latin-1」的坑，自己算更稳。
  const U8P = Uint8Array.prototype as unknown as Record<string, unknown>;
  const U8C = Uint8Array as unknown as Record<string, unknown>;

  install(applied, 'Uint8Array.prototype.toHex', () =>
    defineFn(U8P, 'toHex', function (this: Uint8Array) {
      let s = '';
      for (let i = 0; i < this.length; i++) s += this[i].toString(16).padStart(2, '0');
      return s;
    }),
  );

  install(applied, 'Uint8Array.fromHex', () =>
    defineStatic(U8C, 'fromHex', function (hex: string) {
      const n = hex.length >> 1;
      const a = new Uint8Array(n);
      for (let i = 0; i < n; i++) {
        // ★ 2026-11-24（代码评审 🟢 nit）：原来用 `hex.substr(i*2, 2)`。
        // `String.prototype.substr` 早已列入废弃（Annex B），新内核里虽还留着，
        // 但项目其他地方的风格都是 `slice` —— 统一掉，免得以后被 lint 揪出来。
        a[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
      }
      return a;
    }),
  );

  install(applied, 'Uint8Array.prototype.toBase64', () =>
    defineFn(U8P, 'toBase64', function (this: Uint8Array, opts?: { omitPadding?: boolean }) {
      const omit = !!(opts && opts.omitPadding);
      let s = '';
      for (let i = 0; i < this.length; i += 3) {
        const b0 = this[i];
        const b1 = this[i + 1];
        const b2 = this[i + 2];
        s += B64[b0 >> 2] + B64[((b0 & 3) << 4) | ((b1 || 0) >> 4)];
        s += b1 === undefined ? '=' : B64[((b1 & 15) << 2) | ((b2 || 0) >> 6)];
        s += b2 === undefined ? '=' : B64[b2 & 63];
      }
      return omit ? s.replace(/=+$/, '') : s;
    }),
  );

  install(applied, 'Uint8Array.fromBase64', () =>
    defineStatic(U8C, 'fromBase64', function (str: string) {
      const s = str.replace(/[^A-Za-z0-9+/]/g, '');
      const a = new Uint8Array((s.length * 3) >> 2);
      let p = 0;
      for (let i = 0; i < s.length; i += 4) {
        const c0 = B64.indexOf(s[i]);
        const c1 = B64.indexOf(s[i + 1]);
        const c2 = B64.indexOf(s[i + 2]);
        const c3 = B64.indexOf(s[i + 3]);
        a[p++] = (c0 << 2) | (c1 >> 4);
        if (c2 >= 0) a[p++] = ((c1 & 15) << 4) | (c2 >> 2);
        if (c3 >= 0) a[p++] = ((c2 & 3) << 6) | c3;
      }
      return a.subarray(0, p);
    }),
  );

  // ── 4. Map / WeakMap 的 getOrInsert(Computed)（ES2026）─────────────────
  // ⚠ 这一组是**渲染阶段**的炸点，不是加载阶段：只补前 8 样时，
  //   真机报的是 `TypeError: …getOrInsertComputed is not a function`，
  //   堆栈落在 `getOptionalContentConfig`（PDF 的可选内容图层）⇒ 页面画到一半炸。
  //   `getOrInsertComputed` 在 pdf.js 里用了 17 处，`getOrInsert` 也是 17 处。
  const mkGetOrInsert = (proto: object | undefined, computed: boolean): boolean => {
    if (!proto) return false;
    const name = computed ? 'getOrInsertComputed' : 'getOrInsert';
    return defineFn(proto, name, function (
      this: Map<unknown, unknown>,
      k: unknown,
      v: unknown,
    ) {
      if (this.has(k)) return this.get(k);
      const val = computed && typeof v === 'function' ? (v as (x: unknown) => unknown)(k) : v;
      this.set(k, val);
      return val;
    });
  };
  install(applied, 'Map.prototype.getOrInsert', () => mkGetOrInsert(Map.prototype, false));
  install(applied, 'Map.prototype.getOrInsertComputed', () => mkGetOrInsert(Map.prototype, true));
  install(applied, 'WeakMap.prototype.getOrInsert', () => mkGetOrInsert(WeakMap.prototype, false));
  install(applied, 'WeakMap.prototype.getOrInsertComputed', () =>
    mkGetOrInsert(WeakMap.prototype, true),
  );

  // ── 5. Set 的七个集合运算（ES2025）────────────────────────────────────
  const setOps: Array<[string, (self: Set<unknown>, other: Set<unknown>) => unknown]> = [
    ['union', (a, b) => {
      const r = new Set(a);
      for (const x of b) r.add(x);
      return r;
    }],
    ['intersection', (a, b) => {
      const r = new Set<unknown>();
      for (const x of a) if (b.has(x)) r.add(x);
      return r;
    }],
    ['difference', (a, b) => {
      const r = new Set<unknown>();
      for (const x of a) if (!b.has(x)) r.add(x);
      return r;
    }],
    ['symmetricDifference', (a, b) => {
      const r = new Set<unknown>();
      for (const x of a) if (!b.has(x)) r.add(x);
      for (const x of b) if (!a.has(x)) r.add(x);
      return r;
    }],
    ['isSubsetOf', (a, b) => {
      for (const x of a) if (!b.has(x)) return false;
      return true;
    }],
    ['isSupersetOf', (a, b) => {
      for (const x of b) if (!a.has(x)) return false;
      return true;
    }],
    ['isDisjointFrom', (a, b) => {
      for (const x of a) if (b.has(x)) return false;
      return true;
    }],
  ];
  for (const [name, impl] of setOps) {
    install(applied, `Set.prototype.${name}`, () =>
      defineFn(Set.prototype, name, function (this: Set<unknown>, other: Set<unknown>) {
        return impl(this, other);
      }),
    );
  }

  // ── 6. Map.groupBy / Object.groupBy（ES2024）──────────────────────────
  install(applied, 'Map.groupBy', () =>
    defineStatic(Map, 'groupBy', function (items: Iterable<unknown>, fn: (v: unknown, i: number) => unknown) {
      const m = new Map<unknown, unknown[]>();
      let i = 0;
      for (const it of items) {
        const k = fn(it, i++);
        const bucket = m.get(k);
        if (bucket) bucket.push(it);
        else m.set(k, [it]);
      }
      return m;
    }),
  );

  install(applied, 'Object.groupBy', () =>
    defineStatic(Object, 'groupBy', function (items: Iterable<unknown>, fn: (v: unknown, i: number) => unknown) {
      const o: Record<string, unknown[]> = Object.create(null);
      let i = 0;
      for (const it of items) {
        const k = String(fn(it, i++));
        (o[k] || (o[k] = [])).push(it);
      }
      return o;
    }),
  );

  // ── 7. 剩下四样零碎（都在 pdf.js 正文里出现过）────────────────────────
  install(applied, 'Math.sumPrecise', () =>
    defineStatic(Math, 'sumPrecise', function (arr: Iterable<number>) {
      // ★ 2026-11-24（代码评审 🟡 important）：原来是普通累加 `s += x`，
      // 与规范语义不符 —— `Math.sumPrecise` 存在的**唯一理由**就是消除浮点累加误差
      // （`[0.1,0.2,0.3]` 规范结果恰好 0.6，普通累加是 0.6000000000000001）。
      // 名不副实比不提供更危险：调用方以为拿到了精确值，实际拿到的是有误差的值。
      //
      // 现在用 Neumaier 补偿求和：多一个补偿项 c，代价是每步两次加一次比较，
      // 结果对常见量级已经是"精确和"，与规范行为一致。
      // 真要逐位一致需要 BigInt 定点转换（几十行），pdf.js 用不到那么严 —— 这里不做。
      let s = 0;
      let c = 0;
      for (const x of arr) {
        const t = s + x;
        // 两个分支分别处理"和的绝对值变大"与"变小"，这就是 Neumaier 比 Kahan 稳的地方。
        c += Math.abs(s) >= Math.abs(x) ? (s - t) + x : (x - t) + s;
        s = t;
      }
      // 补偿量没能再进位的部分（如 ±Infinity、NaN）直接加回，避免改变语义。
      return Number.isFinite(s) ? s + c : s;
    }),
  );

  install(applied, 'Error.isError', () =>
    defineStatic(Error, 'isError', function (e: unknown) {
      return e instanceof Error;
    }),
  );

  install(applied, 'URL.parse', () =>
    defineStatic(URL, 'parse', function (u: string, base?: string) {
      try {
        return new URL(u, base);
      } catch {
        return null;
      }
    }),
  );

  install(applied, 'RegExp.escape', () =>
    defineStatic(RegExp, 'escape', function (s: unknown) {
      return String(s).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    }),
  );

  return applied;
}

/**
 * 装完之后再验一遍：pdf.js 的**最低门槛**到底过了没有。
 *
 * 为什么不直接信任 `installEs2025Polyfills()`：它有可能「补不上」
 * （个别内建属性在定制内核上是 non-configurable）。那种情况下必须**抛**，
 * 让上层显示人话错误，而不是等 pdf.js 在模块求值期抛一个看不懂的 ReferenceError。
 *
 * @returns 空数组 = 门槛已过；否则是还缺的名字。
 */
export function missingPdfEngineGlobals(): string[] {
  const missing: string[] = [];
  if (typeof (globalThis as unknown as { Iterator?: unknown }).Iterator === 'undefined') {
    missing.push('Iterator');
  }
  if (typeof (Promise as unknown as { withResolvers?: unknown }).withResolvers !== 'function') {
    missing.push('Promise.withResolvers');
  }
  return missing;
}
