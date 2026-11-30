/**
 * 首帧定色（`public/theme-boot.js`）的回归网。
 *
 * ── 为什么值得单独测 ──────────────────────────────────────────────────
 * 这段代码只在"样式表还没到"的瞬间运行，平时不可能手动观察到；而它一旦
 * 失效，症状是**深色主题用户每次启动都闪一屏白**——不影响功能，但很难查，
 * 且只有在冷启动时出现。用假 DOM 把三种输入跑一遍，比等用户报告便宜。
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { beforeEach, describe, expect, it, vi } from "vitest";

const SRC = readFileSync(
  resolve(process.cwd(), "public/theme-boot.js"),
  "utf8",
);

interface FakeRoot {
  attrs: Record<string, string>;
  style: Record<string, string>;
  setAttribute(k: string, v: string): void;
}

function run(opts: { hint?: string | null; prefersDark?: boolean; throwOnGet?: boolean }) {
  const root: FakeRoot = {
    attrs: {},
    style: {},
    setAttribute(k: string, v: string) {
      this.attrs[k] = v;
    },
  };
  const store: Record<string, string> = {};
  if (opts.hint != null) store["kmp.appearance.hint"] = opts.hint;

  const win = {
    localStorage: {
      getItem(k: string) {
        if (opts.throwOnGet) throw new Error("SecurityError");
        return k in store ? store[k] : null;
      },
    },
    matchMedia: (q: string) => ({ matches: !!opts.prefersDark && q.includes("dark") }),
  };

  vi.stubGlobal("window", win);
  vi.stubGlobal("document", { documentElement: root });

  // 文件是 IIFE，直接求值即可（不经过模块系统，保持与浏览器一致的执行方式）。
  new Function(SRC)();
  return root;
}

describe("首帧定色", () => {
  beforeEach(() => {
    vi.unstubAllGlobals();
  });

  it("有 dark 影子副本 → 立刻上深色，不等样式表", () => {
    const root = run({ hint: "dark", prefersDark: false });
    expect(root.attrs["data-theme"]).toBe("dark");
    expect(root.style.background).toBe("#101617");
  });

  it("有 light 影子副本 → 即使系统是深色也保持浅色（用户选择优先）", () => {
    const root = run({ hint: "light", prefersDark: true });
    expect(root.attrs["data-theme"]).toBeUndefined();
    expect(root.style.background).toBe("#f3f7f7");
  });

  it("没有记录 → 跟随系统深色", () => {
    const root = run({ hint: null, prefersDark: true });
    expect(root.attrs["data-theme"]).toBe("dark");
    expect(root.style.background).toBe("#101617");
  });

  it("没有记录且系统是浅色 → 保持浅色", () => {
    const root = run({ hint: null, prefersDark: false });
    expect(root.attrs["data-theme"]).toBeUndefined();
    expect(root.style.background).toBe("#f3f7f7");
  });

  it("localStorage 抛错（隐私模式）→ 不崩，退回系统主题", () => {
    const root = run({ throwOnGet: true, prefersDark: true });
    expect(root.attrs["data-theme"]).toBe("dark");
  });
});
