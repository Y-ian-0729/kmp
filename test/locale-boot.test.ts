/**
 * 首帧定语言（`public/locale-boot.js`）的回归网。
 *
 * ── 为什么值得单独测 ──────────────────────────────────────────────────
 * 这段代码只在"模块脚本还没跑"的瞬间运行，平时不可能手动观察到；而它一旦
 * 失效，症状是**切过语言的用户每次启动都先用错语言排一次版**——不影响功能，
 * 但很难查，且只在冷启动出现。用假 DOM 把几种输入跑一遍，比等用户报告便宜。
 *
 * 与 `test/theme-boot.test.ts` 同一范式：读源码 → `new Function(SRC)()` →
 * 断言它对假 `document.documentElement` 做了什么。
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { beforeEach, describe, expect, it, vi } from "vitest";

const SRC = readFileSync(resolve(process.cwd(), "public/locale-boot.js"), "utf8");
const KEY = "kmp.locale.hint";

interface FakeRoot {
  attrs: Record<string, string>;
  setAttribute(k: string, v: string): void;
}

function run(opts: {
  hint?: string | null;
  languages?: string[];
  language?: string;
  throwOnGet?: boolean;
  noNavigator?: boolean;
}) {
  const root: FakeRoot = {
    attrs: {},
    setAttribute(k: string, v: string) {
      this.attrs[k] = v;
    },
  };
  const store: Record<string, string> = {};
  if (opts.hint != null) store[KEY] = opts.hint;

  const navigator: Record<string, unknown> = {};
  if (opts.languages) navigator.languages = opts.languages;
  if (opts.language) navigator.language = opts.language;

  const win: Record<string, unknown> = {
    localStorage: {
      getItem(k: string) {
        if (opts.throwOnGet) throw new Error("SecurityError");
        return k in store ? store[k] : null;
      },
    },
  };
  if (!opts.noNavigator) win.navigator = navigator;

  vi.stubGlobal("window", win);
  vi.stubGlobal("document", { documentElement: root });

  // 文件是 IIFE，直接求值即可（不经过模块系统，与浏览器执行方式一致）。
  new Function(SRC)();
  return root;
}

describe("首帧定语言", () => {
  beforeEach(() => {
    vi.unstubAllGlobals();
  });

  it("影子副本里有 en → 直接上 en，不看 navigator", () => {
    const root = run({ hint: "en", languages: ["ja-JP"] });
    expect(root.attrs.lang).toBe("en");
    expect(root.attrs["data-locale"]).toBe("en");
  });

  it("影子副本里有 zh-CN → 上 zh-CN", () => {
    const root = run({ hint: "zh-CN", languages: ["de-DE"] });
    expect(root.attrs.lang).toBe("zh-CN");
  });

  it("影子副本是认不出的值（旧版本写入的脏数据）→ 忽略它，按 navigator 走", () => {
    const root = run({ hint: "klingon", languages: ["fr-FR"] });
    expect(root.attrs.lang).toBe("fr");
  });

  it("没有记录 + navigator 是 ja-JP → ja", () => {
    const root = run({ languages: ["ja-JP"] });
    expect(root.attrs.lang).toBe("ja");
  });

  it("没有记录 + navigator 是 zh-TW（繁体）→ 落 zh-CN（繁体方案未提供，回落简体）", () => {
    const root = run({ languages: ["zh-TW"] });
    expect(root.attrs.lang).toBe("zh-CN");
  });

  it("没有记录 + navigator 是 zh-Hant-HK → 仍落 zh-CN", () => {
    const root = run({ languages: ["zh-Hant-HK"] });
    expect(root.attrs.lang).toBe("zh-CN");
  });

  it("没有记录 + navigator 是 pt-BR（不支持）→ en", () => {
    const root = run({ languages: ["pt-BR"] });
    expect(root.attrs.lang).toBe("en");
  });

  it("没有 languages 数组、只有 language → 用它", () => {
    const root = run({ language: "ko-KR" });
    expect(root.attrs.lang).toBe("ko");
  });

  it("languages 为空数组 → 退回 language", () => {
    const root = run({ languages: [], language: "th-TH" });
    expect(root.attrs.lang).toBe("th");
  });

  it("localStorage 抛错（隐私模式）→ 不崩，按 navigator 走", () => {
    const root = run({ throwOnGet: true, languages: ["es-ES"] });
    expect(root.attrs.lang).toBe("es");
  });

  it("完全没有 navigator → 不崩，落 en", () => {
    const root = run({ noNavigator: true });
    expect(root.attrs.lang).toBe("en");
  });

  it("语言与 data-locale 必须同时写（断行靠 lang、样式钩子靠 data-locale）", () => {
    const root = run({ languages: ["th-TH"] });
    expect(root.attrs.lang).toBe("th");
    expect(root.attrs["data-locale"]).toBe("th");
  });
});
