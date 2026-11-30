import { defineConfig } from "vitest/config";

// 前端单测入口（2026-11-24 代码评审 M3：此前只有自研 selftest，没有 `pnpm test`）。
//
// `environment: "jsdom"` 是硬要求：`sanitizeHtml` 走 `DOMParser`，
// node 原生没有它 —— 换成 happy-dom 或 node 环境都会让净化器测试直接崩，
// 而"崩了"和"通过了"在 CI 上都是绿的（vitest 会把抛错记成 fail，别指望它自己发现）。
//
// 只收 `test/**/*.test.ts`：不扫 `src`，避免把将来写进来的探索性脚本当测试跑。
export default defineConfig({
  test: {
    environment: "jsdom",
    include: ["test/**/*.test.ts"],
  },
});
