/**
 * 启动画面（`src/app/boot-splash.ts`）的行为回归网 —— 2026-11-24。
 *
 * 为什么需要它：
 *   启动页是**纯前端的一次性时序**（首帧挂载 → 3s / 跳过 / Esc 关闭），
 *   端到端自检里它**根本看不见**：自检用 `dispatchEvent` 直接把事件打到
 *   目标元素上，绕过命中测试 ⇒ 覆盖层挡不挡谁都测不出来。
 *   所以把「会不会挂」「关得掉吗」「偏好记不记得住」放进 `pnpm test`。
 *
 * ⚠ 每条都配一条**反向对照**（「关掉后确实不出现」），否则「从来不挂」
 *   也能让「挂上了」的断言全绿 —— 这是评审里点名的判据自伤形态。
 */
import { beforeEach, describe, expect, it, vi } from "vitest";

const HINT_KEY = "kmp.appearance.hint";
const OFF_KEY = "kmp.boot.splash";

/** 每个用例都要重新求值模块：`installed` 是模块级幂等标志。 */
async function freshModule() {
  vi.resetModules();
  return await import("../src/app/boot-splash");
}

/** 等条件成立（真实计时，不用假时钟：这里测的就是真实时序）。 */
async function until(fn: () => boolean, ms = 2000) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    if (fn()) return true;
    await new Promise((r) => setTimeout(r, 25));
  }
  return fn();
}

const splash = () => document.querySelector(".kmp-splash");

beforeEach(() => {
  document.body.innerHTML = "";
  document.documentElement.removeAttribute("data-theme");
  localStorage.clear();
});

describe("启动画面的偏好开关", () => {
  it("默认开启；关闭后存 off；再开启清键", async () => {
    const m = await freshModule();
    expect(m.isBootSplashEnabled()).toBe(true);

    m.setBootSplashEnabled(false);
    expect(localStorage.getItem(OFF_KEY)).toBe("off");
    expect(m.isBootSplashEnabled()).toBe(false);

    m.setBootSplashEnabled(true);
    expect(localStorage.getItem(OFF_KEY)).toBe(null);
    expect(m.isBootSplashEnabled()).toBe(true);
  });
});

describe("启动画面的挂载与关闭", () => {
  it("默认挂载，点「跳过」后移除", async () => {
    const m = await freshModule();
    m.installBootSplash();
    expect(splash()).not.toBeNull();

    const skip = document.querySelector<HTMLButtonElement>(".kmp-splash__skip");
    expect(skip?.textContent).toMatch(/跳过/);
    skip!.click();

    // 淡出 480ms + 收尾 60ms —— 700ms 足够，2s 是上限。
    expect(await until(() => splash() === null, 2000)).toBe(true);
  });

  it("Esc 只关自己：打在启动页内生效", async () => {
    const m = await freshModule();
    m.installBootSplash();
    const root = splash()!;

    root.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(await until(() => splash() === null, 2000)).toBe(true);
  });

  it("Esc 不再挂 window 捕获阶段：打在 window 上不生效（防止吃掉别处的按键）", async () => {
    const m = await freshModule();
    m.installBootSplash();

    // 直接派发给 window：监听器挂在启动页节点上，收不到。
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    // ⚠ 必须等过「淡出 480ms + 收尾 60ms」再断言：那之前即使真的在关，
    //   元素也还在 DOM 里 ⇒ 早断言会让这条用例**恒真**（实测：把监听改回
    //   `window.addEventListener(..., true)` 仍然绿，白测一轮）。
    await new Promise((r) => setTimeout(r, 800));
    expect(splash()).not.toBeNull();
    expect(splash()!.classList.contains("is-leaving")).toBe(false);
  });

  it("偏好关闭时不挂载（反向对照）", async () => {
    const m = await freshModule();
    m.setBootSplashEnabled(false);
    m.installBootSplash();
    expect(splash()).toBeNull();
  });
});

describe("启动画面的首帧定色", () => {
  it("影子副本优先于系统主题（副本 dark + 系统浅色 ⇒ dark）", async () => {
    localStorage.setItem(HINT_KEY, "dark");
    const m = await freshModule();
    m.installBootSplash();
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
  });

  it("副本为 light 时摘掉属性（系统深色也不改）", async () => {
    localStorage.setItem(HINT_KEY, "light");
    const m = await freshModule();
    m.installBootSplash();
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
  });

  it("偏好关掉启动页时**仍然**定色（否则先闪一屏白）", async () => {
    localStorage.setItem(HINT_KEY, "dark");
    const m = await freshModule();
    m.setBootSplashEnabled(false);
    m.installBootSplash();
    expect(splash()).toBeNull();
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
  });
});
