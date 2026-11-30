// ESLint 扁平配置（台账 8.3 第 25 项）
//
// ★ 引入策略：**先量后开**。
//
// 台账原话是"交出一个红了 60 条的门禁比没有门禁更糟 —— 它会训练人忽略它"，
// 这与本项目反复吃到的那条一致：**会喊狼来了的守卫等于没有守卫**。
// 所以先把 `typescript-eslint/recommended` 跑一遍，按规则统计违规数，再决定开哪些：
//
//   实测（引入时，src 下 22 个文件）：
//     no-console                          97   ← 其中 console.log 68 处、warn/error 29 处
//     @typescript-eslint/no-explicit-any  14
//     @typescript-eslint/no-unused-vars    4   ← 全是 `_` 前缀的"有意不用"参数
//     prefer-const                         3
//   处置：
//     · console.log 68 处**收进 `src/app/log.ts` 的唯一出口**（生产静默、开发照常），
//       于是 `no-console` 可以只放行 warn/error 并**成为门禁**；
//     · no-unused-vars 的 4 条用**规则自带的** `argsIgnorePattern: ^_` 约定即可（不是放宽，
//       是把项目既有的 `_` 约定告诉规则）；
//     · 其余（any 14 / prefer-const 3）**本批修掉**，修完 `recommended` 全绿。
//
// 门禁命令：`pnpm lint`
import tseslint from "typescript-eslint";

export default tseslint.config(
  {
    ignores: [
      "dist/**",
      "node_modules/**",
      "src-tauri/**",
      "tools/**",
      "lab/**", // 顶层 lab/ 是无头采集的注入脚本（纯 JS 脚手架），不进这部门禁
    ],
  },
  ...tseslint.configs.recommended,
  {
    files: ["src/**/*.ts"],
    rules: {
      // console.log 已收敛到 src/app/log.ts；这条门禁保证它不会再长回来。
      // warn/error 放行 —— 它们是真正要保留的告警（而 log() 在生产是静默的）。
      "no-console": ["error", { allow: ["warn", "error"] }],
      // `_` 前缀 = "有意不用"的既有约定（与 tsc 的 noUnusedParameters 意图一致）
      "@typescript-eslint/no-unused-vars": [
        "error",
        { argsIgnorePattern: "^_", varsIgnorePattern: "^_", caughtErrorsIgnorePattern: "^_" },
      ],
      // 几条"当前 0 违规"的收紧项，一并设为门禁
      eqeqeq: ["error", "smart"],
      "no-var": "error",
      "prefer-const": "error",
      "no-throw-literal": "error",
      "no-self-compare": "error",
      "no-constant-binary-expression": "error",
    },
  },
  {
    // `src/app/log.ts` 是**唯一被批准的 console.log 出口** —— 其余 68 处全部收敛到这里。
    // 豁免它正是这条门禁能成立的前提（否则门禁自己就得违反自己）。
    files: ["src/app/log.ts"],
    rules: { "no-console": "off" },
  },
  {
    // lab 模块是度量台/桩：它需要 console 打夹具与推进日志（且不进生产构建）
    files: ["src/lab/**/*.ts"],
    rules: { "no-console": "off" },
  },
);
