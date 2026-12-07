import { defineConfig, type Plugin } from "vite";
import { resolve } from "path";
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "fs";

/**
 * pdf.js v6 的**图像解码资产**，必须由宿主提供，否则**整页空白**。
 *
 * ── 为什么这件事非做不可（2026-09-29 真文档实测）──────────────────────────
 * pdfjs-dist 6.x 把 JBIG2 **与 CCITT G4** 合并进同一个解码器
 *（worker 里 `class JBig2CCITTFaxImage extends WasmImage`，`_filename = "jbig2.wasm"`），
 * 资产从 `wasmUrl` 取。宿主不给 ⇒ 取 wasm 404 → 退 JS 兜底也 404 →
 * `throw new Jbig2Error(...)` → `getOperatorList` **跳过该 XObject**，只留一条 warning。
 * 症状是整页渲染成空白，与“原件本来就没内容”**完全无法区分**。
 * 实测 699 页扫描书：**628 个 CCITT 页全白 / 71 个 JPEG 页正常**。
 *
 * ── 为什么只发这两个 `.js`，不发 `.wasm` ──────────────────────────────────
 * `pdf.ts` 里 `useWasm: false` 强制走**纯 JS 兜底**，于是**不必**在 CSP 上开
 * `'wasm-unsafe-eval'`（CSP 只增不减）。这两个文件就是 pdf.js 为无 wasm 环境发的，
 * 是当前模式下**全部**会被加载的资产 —— 发 `.wasm` 会变成死文件。
 * ⚠ 若哪天把 `useWasm` 改回 true，则必须同时：① 这里补发对应的 `.wasm`；
 *   ② 在 `tauri.conf.json` 的 script-src 里加 `'wasm-unsafe-eval'`。
 *   只改一处 ⇒ 退回“整页空白”，而构建、tsc、自检**全绿**。
 *
 * 路径与 `src/app/study/render/pdf.ts::pdfWasmUrl()` 一一对应（该目录必须以 `/` 结尾）。
 */
const PDF_WASM_DIR = "wasm";
const PDF_WASM_FILES = ["jbig2_nowasm_fallback.js", "openjpeg_nowasm_fallback.js"];

function pdfWasmAssets(): Plugin {
  const src = resolve(__dirname, "node_modules/pdfjs-dist", PDF_WASM_DIR);
  return {
    name: "kmp-pdf-wasm-assets",
    // ── 产物：写进 `dist/wasm/`（与 `pdfWasmUrl()` 的取值同源）──────────────
    writeBundle(options) {
      const dst = resolve(options.dir ?? resolve(__dirname, "dist"), PDF_WASM_DIR);
      mkdirSync(dst, { recursive: true });
      for (const f of PDF_WASM_FILES) copyFileSync(resolve(src, f), resolve(dst, f));
    },
    // ── 开发服务器：同一份文件按同一路径送 ─────────────────────────────────
    // 为什么 dev 也要给：少了它，`pnpm dev` 下 PDF 会“整页空白”而 build 后正常 ——
    // 那种“只在开发态复现”的假象会让人往错误的方向查很久。
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const url = (req.url ?? "").split("?")[0];
        const prefix = `/${PDF_WASM_DIR}/`;
        if (!url.startsWith(prefix)) return next();
        const name = url.slice(prefix.length);
        if (!PDF_WASM_FILES.includes(name)) return next();
        res.setHeader("Content-Type", "text/javascript");
        res.end(readFileSync(resolve(src, name)));
      });
    },
  };
}

/**
 * ── 参赛交付版：前端产物混淆（2026-10-23）────────────────────────────────
 *
 * 为什么要它：Tauri 的 `frontendDist` 是把整个 `dist/` 原样塞进 exe 的，
 * 任何人用解压工具就能把 `assets/index-*.js` 抽出来读。Rust 侧已经 `strip=true`，
 * 但前端 = 全部业务逻辑（判读提示词、调用参数、界面流程）明文摆着 —— 评委
 * 只要打开一看就知道原理，谈不上"防轻易逆向"。这一步把可读名字与字符串常量打散。
 *
 * ★ 只混淆**我们自己写的** chunk，三条硬排除（排除条件都写死成可核对的判据）：
 *   1. `pdf.worker*` / `pdf-*` —— pdf.js 的 worker 与主库，几百 KB，且它依赖
 *      `Function.prototype.toString` / 动态 import 的模块路径，混淆会**直接坏**。
 *   2. `katex` 相关 —— 公式排版库靠正则匹配类名，改名后排版错位。
 *   3. `.mjs` 与 `wasm/` 下 —— 那是 pdf.js 的资产，不属于我们的代码。
 *
 * ★ 参数取"能明显提高阅读成本、但不动控制流"的一档：
 *   `controlFlowFlattening` / `deadCodeInjection` / `selfDefending` **全部关闭**。
 *   前两个会把代码规模放大 3~5 倍（本项目 index chunk 380 KB → 近 2 MB，
 *   冷启动肉眼可见变慢）；`selfDefending` 一旦格式化就自毁，属于"自己给自己
 *   埋雷"。`debugProtection` 在 WebView2 里会拖慢首屏，也不开。
 *
 * ⚠ 关掉的办法：构建时设 `KMP_NO_OBFUSCATE=1`（排障用，交付包不许关）。
 */
const OBFUSCATE_EXCLUDE = [/^pdf[.-]/, /^pdf\.worker/, /katex/i, /\.mjs$/];

function kmpObfuscate(enabled: boolean): Plugin {
  return {
    name: "kmp-obfuscate",
    // apply 返回 false 时 Vite 完全不加载这个插件 ⇒ 日常 `pnpm build` / `pnpm dev`
    // 行为一字不变（不动开发速度，也不让排障变难）。
    apply: enabled ? "build" : false,
    // enforce: "post" ⇒ 等其它插件（含 pdfWasmAssets 的 writeBundle）都写完再动手
    enforce: "post",
    async writeBundle(options, bundle) {
      if (process.env.KMP_NO_OBFUSCATE) {
        console.log("[kmp-obfuscate] KMP_NO_OBFUSCATE 已设，跳过混淆");
        return;
      }
      const JavaScriptObfuscator = (await import("javascript-obfuscator")).default;
      const outDir = options.dir ?? resolve(__dirname, "dist");
      const assetsDir = resolve(outDir, "assets");
      let names: string[];
      try {
        names = readdirSync(assetsDir);
      } catch {
        console.log("[kmp-obfuscate] 没有 assets 目录，跳过");
        return;
      }
      let done = 0;
      for (const name of names) {
        if (!name.endsWith(".js")) continue;
        if (OBFUSCATE_EXCLUDE.some((re) => re.test(name))) continue;
        const abs = resolve(assetsDir, name);
        const code = readFileSync(abs, "utf8");
        const result = JavaScriptObfuscator.obfuscate(code, {
          compact: true,
          // 字符串进数组并按 base64 编码 —— 这是"看不见明文提示词/参数名"的主要来源
          stringArray: true,
          stringArrayEncoding: ["base64"],
          stringArrayThreshold: 0.75,
          stringArrayRotate: true,
          stringArrayShuffle: true,
          splitStrings: true,
          splitStringsChunkLength: 8,
          // 标识符改十六进制名
          identifierNamesGenerator: "hexadecimal",
          renameGlobals: false,
          // 下面三项刻意关闭，理由见上方注释
          controlFlowFlattening: false,
          deadCodeInjection: false,
          selfDefending: false,
          debugProtection: false,
          disableConsoleOutput: false,
          target: "browser",
        });
        writeFileSync(abs, result.getObfuscatedCode(), "utf8");
        done++;
      }
      console.log(`[kmp-obfuscate] 已混淆 ${done} 个前端 chunk`);
    },
  };
}

export default defineConfig(({ mode }) => ({
  // pdf.js v6 的图像解码资产（JBIG2/CCITT G4）必须随产物发出去，见上面的注释。
  plugins: [pdfWasmAssets(), kmpObfuscate(mode === "release")],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    // 监督者（阶段 E）：watcher 排除 Rust 构建产物目录，避免监控 target 下被占用的 exe 触发 EBUSY 崩溃
    watch: {
      ignored: ["**/src-tauri/target/**", "**/target/**"],
    },
  },
  // ── B2（2026-10-11）自检前端面门禁（审计报告 §11.1 B2 / 决策 D1-a）──────
  //
  // `define` 在构建期把源码里的 `__KMP_SELFTEST__` **文本替换**成字面量
  // `true` / `false`，于是 `main.ts` 里那句
  //     if (__KMP_SELFTEST__) { selfTest = await import("./selftest"); }
  // 在 release 下变成 `if (false)`，被 Rollup 整块判死 ⇒
  // **整棵 selftest 子树都不打包**（含 3047 行的 `selftest/study.ts`），
  // 连 chunk 都不生成。
  //
  // ★ 判定源为什么是 `mode` 而不是别的：
  //   · `import.meta.env.DEV` ✗ —— 调试路径 `start-kmp.cmd:54` 执行的是
  //     `pnpm build`（production 模式）+ 裸 `cargo build`（debug）⇒
  //     用 DEV 判定会在**最需要自检的那条路径**上判成「生产」。
  //   · `TAURI_DEBUG` ✗ —— 实测 CLI 原生二进制里该串出现 **0 次**
  //     （PR #8057 已改名为 `TAURI_ENV_DEBUG`）⇒ 本文件 L489-490 读的是死变量。
  //   · `TAURI_ENV_DEBUG` ✗ —— 它只在 `tauri dev` / `tauri build --debug` 下由
  //     CLI 注入（上游 helpers/mod.rs `command_env(debug)`：仅 debug 时 insert）；
  //     而 `start-kmp.cmd:54` 是**裸 `pnpm build`，根本不经过 Tauri CLI**
  //     ⇒ 那条路径上它恒缺失，无法与 release 区分。
  //
  // ★ 默认**开**、release 显式关（`package.json` 的 `build:release`）的取舍：
  //   把「忘记设信号」的后果留在**开发侧**（自检照常可用，60+ 个既有脚本不受影响），
  //   而不是发布侧（自检静默混进产物）。发布路径已由 `tauri.conf.json` 的
  //   `beforeBuildCommand: "pnpm build:release"` 钉死 ⇒ 不会漏。
  //   ⚠ 残留：手工 `pnpm build && cargo build --release` 仍会开自检
  //     —— 这是刻意的方向选择（见上），已在审计报告 D6-a 记录为已知残留。
  define: {
    //
    // ★ 两个信号取「或」（2026-10-11 实测补正）：
    //   · `TAURI_ENV_DEBUG === "true"` —— 实测 `pnpm tauri build --debug` 的
    //     hook 环境里**有**这个变量（`pnpm tauri build` 没有）。
    //     少了它，`tauri build --debug` 会落成「Rust=debug(自检开) +
    //     前端=mode:release(自检关)」的不一致：`*_ui_ready` 仍会 invoke，
    //     但自检监听器不在 ⇒ phase1/2/5/review/settings63 的 UI 自检
    //     **永远收不到回填**（静默降级，不报错）。
    //   · `mode !== "release"` —— 覆盖不经 Tauri CLI 的裸 `pnpm build`
    //     （start-kmp.cmd:54），那条路径**没有任何 TAURI_ENV_***。
    //
    // 六条路径一致性（★ = 有该信号）：
    //   路径                      TAURI_ENV_DEBUG  mode        Rust  前端  一致
    //   start-kmp.cmd (裸 build)         —        production   debug  ON    ✓
    //   tauri dev                        ★true    development  debug  ON    ✓
    //   tauri build                      —        release      release OFF   ✓
    //   tauri build --debug              ★true    release      debug  ON    ✓
    //   pnpm build                       —        production   —      ON    ✓
    //   pnpm build:release               —        release      —      OFF   ✓
    __KMP_SELFTEST__: JSON.stringify(
      process.env.TAURI_ENV_DEBUG === "true" || mode !== "release"
    ),
  },
  envPrefix: ["VITE_", "TAURI_"],
  // ── 2026-10-22（开卷卡顿整改 · 批 2）：Worker 产物必须是 ES 模块格式 ──────
  //
  // `src/app/study/render/store-raster.worker.ts` 在后台线程里**动态 import**
  // 了 pdf.js（`pdfjs-dist/build/pdf.worker.mjs` + `pdfjs-dist`）。Vite 5 的
  // worker 默认按 `iife` 打包，而 iife/umd **不支持代码分割** ⇒ 真去打前端包时
  // 直接失败，报：
  //     [vite:worker-import-meta-url] Invalid value "iife" for option
  //     "output.format" - UMD and IIFE output formats are not supported for
  //     code-splitting builds.
  //
  // ⚠ 这个错误**只在 `pnpm build` 出现**：`tsc --noEmit`、`eslint`、三个审计脚本
  //   全绿，`pnpm dev` 也可能正常（dev 不打包 worker）⇒ 属于"最后一公里"才炸的坑。
  //
  // 选 `es` 而不是"把 worker 写成单文件不 import"：
  //   · pdf.js 只能靠动态 import 进 worker（`import.meta.url` 解析 wasm 资产路径
  //     也依赖模块语义）；
  //   · 界面线程那边起 worker 时本来就写了 `{type:"module"}` ⇒ 两边语义一致；
  //   · 拆出的公共 chunk 落在同源 `assets/` 下 ⇒ CSP 的 `default-src 'self'` 允许。
  worker: {
    format: "es",
  },
  build: {
    target: ["es2021", "chrome105", "safari15"],
    minify: !process.env.TAURI_DEBUG ? "esbuild" : false,
    sourcemap: !!process.env.TAURI_DEBUG,
    rollupOptions: {
      input: {
        index: resolve(__dirname, "index.html"),
        ball: resolve(__dirname, "ball.html"),
        ballmenu: resolve(__dirname, "ballmenu.html"),
        panel: resolve(__dirname, "panel.html"),
        // ⚠ demo 页是设计对照用的静态页，**不属于产品面**（第 1 轮评审 Q-05：
        //   它们被打进了 dist，评审时会被当成"发布产物里混着 demo"）。
        //   生产构建（`pnpm build` / `build:release` / Tauri 打包，NODE_ENV=production）
        //   不再收；要留就显式 `KMP_KEEP_DEMO=1 pnpm build`。
        ...(process.env.NODE_ENV === "production" && !process.env.KMP_KEEP_DEMO
          ? {}
          : {
              "vault-demo": resolve(__dirname, "vault-demo.html"),
              "popup-demo": resolve(__dirname, "popup-demo.html"),
              // 语言学习模式三档卡片的设计对照页（2026-12-07）。同属 demo，
              // 生产构建不收；`KMP_KEEP_DEMO=1 pnpm build` 才留。
              "lang-demo": resolve(__dirname, "lang-demo.html"),
            }),
        // ⛔ 第一版实物.html 放在 `public/` 下 ⇒ vite build 会自动把它拷到 dist 根、
        //   dev 也能直接访问（/第一版实物.html）⇒ ⛔ **不许列进 rollupOptions.input**
        //   （input 只收项目根的文件；列一个不存在的路径会让整个 build 失败）。
      },
    },
  },
}));
