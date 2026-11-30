/// <reference types="vite/client" />

// 指令六十 Phase5 自检：以 ?raw 引入 styles.css 与 9 页源码文本做静态扫描（C2 等），
// 需要一个全局环境声明，使 `*.ts?raw` / `*.css?raw` 导入被 TS 识别为字符串默认导出。
declare module '*?raw' {
  const src: string;
  export default src;
}
declare module '*.ts?raw' {
  const src: string;
  export default src;
}
declare module '*.css?raw' {
  const src: string;
  export default src;
}

// 学习区批3：PDF 降级链的级②要**动态 import** 这个 worker 模块，让 pdf.js
// 走 `#setupFakeWorker()`（不创建 Worker，因而不受 CSP 的 worker-src 约束）。
// 该文件在 pdfjs-dist 里没有随附 .d.ts，这里显式声明为"有副作用、无导出"的模块。
declare module 'pdfjs-dist/build/pdf.worker.mjs';

// ── B2（2026-10-11）自检前端面门禁 ──────────────────────────────────────
// vite.config.ts 的 `define` 会在构建期把 `__KMP_SELFTEST__` **文本替换**成
// 字面量 `true` / `false`（release 走 `vite build --mode release` ⇒ false）。
// 这里只给 TS 一个全局声明，避免 `Cannot find name '__KMP_SELFTEST__'`。
declare const __KMP_SELFTEST__: boolean;
