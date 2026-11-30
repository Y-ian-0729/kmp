// 「自检公共工具」—— 由 main.ts 拆出（审计整改台账 97-I）。
// 拆分方式：**按行切片**，代码未重写；接线收在 selftest/index.ts。
// 只放**与具体阶段无关**的东西：日志桥、睡眠、轮询。
// 抽出来的理由：这三样原先散在 main.ts 中段，任何阶段模块都要用。

import { invoke } from "@tauri-apps/api/core";

export async function phase0Log(point: string): Promise<void> {
    await invoke('phase0_log', { point }).catch(() => {});
}

export function sleep(ms: number): Promise<void> {
    return new Promise((r) => setTimeout(r, ms));
}

/** 轮询等待条件满足（最多 timeoutMs，每 intervalMs 一次）；超时返回当前值。
    用于 query_recall 等嵌入冷启动耗时不可控的异步渲染（phase1 ⑧）。 */
export function pollFor<T>(get: () => T, intervalMs: number, timeoutMs: number): Promise<T> {
    const truthy = (v: T): boolean => {
        if (v === undefined || v === null || v === false) return false;
        if (typeof v === 'number') return v > 0;
        if (typeof v === 'string') return v.length > 0;
        if (Array.isArray(v)) return (v as unknown[]).length > 0;
        return true;
    };
    return new Promise((resolve) => {
        const start = Date.now();
        const tick = () => {
            const v = get();
            if (truthy(v) || Date.now() - start >= timeoutMs) { resolve(v); return; }
            setTimeout(tick, intervalMs);
        };
        tick();
    });
}


/** 取 `src[open]`（一个 `{`）起、括号配对的块体（不含最外层大括号）。
 *  只做最小必要的字符串跳过（' " ` 三种引号内不数括号）——
 *  目的是拿到**catch 块本身**，而不是"catch 之后 N 个字符"。 */
export function jsBlockBody(src: string, open: number): string {
    let depth = 0;
    let quote = '';
    for (let i = open; i < src.length; i++) {
        const ch = src[i];
        if (quote) {
            if (ch === quote && src[i - 1] !== '\\') quote = '';
            continue;
        }
        if (ch === '"' || ch === "'" || ch === '`') { quote = ch; continue; }
        if (ch === '{') depth++;
        else if (ch === '}') { depth--; if (depth === 0) return src.slice(open + 1, i); }
    }
    return src.slice(open + 1);
}

/** 静态扫描用：剥掉行注释与块注释。
 *  ★ 为什么与块体提取配对出现：**注释会挡住匹配** —— 实测有 catch 块里明明调了 UI，
 *  但中间夹了 3 行注释，把调用挤出了固定字符窗口 → 误报"无 UI"（Cycle 30 踩到）。
 *  注意：本函数注释里**不能出现块注释的结束符**。 */
export function stripComments(s: string): string {
    return s.replace(/\/\*[\s\S]*?\*\//g, '').replace(/\/\/[^\n]*/g, '');
}
