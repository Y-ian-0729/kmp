import { defineConfig, type Plugin } from "vite";
import { resolve } from "path";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "fs";

// PDF.js 的 JBIG2/CCITT 与 JPEG 2000 解码器。useWasm=false 时仍需要这两个文件，
// 否则部分扫描页会空白。开发服务器和发布包都要匹配 pdfWasmUrl()。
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

// 只混淆业务代码。纯图标数据、语言字典和第三方库不含业务逻辑，逐串解码会拖慢
// 首屏和首次打开文档。Worker 由 Vite 单独编译，保留原有发布保护。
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
      let done = 0;
      for (const entry of Object.values(bundle)) {
        if (!entry.fileName.endsWith(".js")) continue;
        if (entry.type === "chunk") {
          const appCode = entry.moduleIds.some(id =>
            id.startsWith(resolve(__dirname, "src").replace(/\\/g, "/") + "/") &&
            !id.endsWith("/src/app/icon-data.ts") &&
            !/\/app\/i18n\/(zh-CN|en|ja|ko|th|de|es|fr)\.ts$/.test(id)
          );
          if (!appCode) continue;
        } else if (!entry.fileName.includes(".worker-") || entry.fileName.includes("pdf.worker-")) {
          continue;
        }
        const abs = resolve(outDir, entry.fileName);
        const code = readFileSync(abs, "utf8");
        const result = JavaScriptObfuscator.obfuscate(code, {
          compact: true,
          // 字符串进数组并按 base64 编码 —— 这是"看不见明文提示词/参数名"的主要来源
          stringArray: true,
          stringArrayEncoding: ["base64"],
          stringArrayThreshold: 1,
          stringArrayRotate: true,
          stringArrayShuffle: true,
          splitStrings: true,
          splitStringsChunkLength: 64,
          // 标识符保持混淆，缩短高频局部变量名，减少解析开销。
          identifierNamesGenerator: "mangled",
          renameGlobals: false,
          // 避免控制流重写和无用代码拖慢渲染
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
      ignored: ["**/src-tauri/target/**", "**/target/**", "**/.cache/**"],
    },
  },
  // 裸 build 供调试启动脚本使用，tauri build --debug 也保留自检。
  define: {
    __KMP_SELFTEST__: JSON.stringify(
      process.env.TAURI_ENV_DEBUG === "true" || mode !== "release"
    ),
  },
  envPrefix: ["VITE_", "TAURI_"],
  // PDF 光栅 Worker 使用动态 import，需要 ES 模块。
  worker: {
    format: "es",
  },
  build: {
    target: ["es2021", "chrome105", "safari15"],
    minify: !process.env.TAURI_DEBUG ? "esbuild" : false,
    sourcemap: !!process.env.TAURI_DEBUG,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.endsWith("/src/app/icon-data.ts")) return "icon-data";
          if (id.endsWith("/src/app/i18n/zh-CN.ts")) return "zh-CN";
          if (!id.includes("/node_modules/") || id.endsWith(".css")) return;
          const lib = id.split("/node_modules/").pop()!.split("/")[0];
          if (lib === "@tauri-apps") return "tauri";
          if (["markdown-it", "@vscode", "katex"].includes(lib)) return "markdown-libs";
          if (["xlsx", "pptx-preview", "docx-preview", "epubjs", "highlight.js", "jszip"].includes(lib)) {
            return "vendor-" + lib;
          }
        },
      },
      input: {
        index: resolve(__dirname, "index.html"),
        ball: resolve(__dirname, "ball.html"),
        ballmenu: resolve(__dirname, "ballmenu.html"),
        panel: resolve(__dirname, "panel.html"),
        // 设计对照页仅在显式要求时随生产包构建。
        ...(process.env.NODE_ENV === "production" && !process.env.KMP_KEEP_DEMO
          ? {}
          : {
              "vault-demo": resolve(__dirname, "vault-demo.html"),
              "popup-demo": resolve(__dirname, "popup-demo.html"),
              // 语言学习模式三档卡片的设计对照页（2026-12-07）。同属 demo，
              // 生产构建不收；`KMP_KEEP_DEMO=1 pnpm build` 才留。
              "lang-demo": resolve(__dirname, "lang-demo.html"),
            }),
      },
    },
  },
}));
