/**
 * 前端调试日志的**唯一出口**（台账 8.3 第 25 项）。
 *
 * ## 为什么要有这个文件
 *
 * 全仓原有 **68 处 `console.log`**（22 个文件）。台账对它的判断是：
 * "需逐处判断哪些是自检依赖，盲删会静默破坏自检断言"。
 * 逐处核对后的结论是：
 *
 * - **自检断言不依赖 console** —— 自检结论一律走 `invoke('*_ui_selftest_result')` 回填，
 *   `console.log` 只是**给人看的排障线索**（`phase1.ts` 里那个本地 `log()` 包装也是这个用途）；
 * - 但直接删掉会**丢掉唯一的排障入口**（无头采集时靠 `--enable-logging` 抓这些行定位问题）。
 *
 * 所以既不能删、也不能留着过不了 `no-console` 门禁 —— 收进一个出口：
 * **开发/实验台照常输出，生产构建静默**。
 *
 * ## 生产者要注意的
 *
 * - 生产环境（`import.meta.env.DEV === false`）**不会输出任何东西**；
 *   需要"在用户那儿也能看到"的信息，走 UI（如设置页的「运行日志」抽屉）或 `phase0Log`（落后端日志文件）。
 * - 需要**保留**的告警/错误用 `console.warn` / `console.error`（`no-console` 已放行这两类）。
 */
export function log(...args: unknown[]): void {
    if (import.meta.env.DEV) {
        console.log(...args);
    }
}
