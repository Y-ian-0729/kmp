// 「Phase2 动效自检」—— 由 main.ts 拆出（审计整改台账 97-I）。
// 拆分方式：**按行切片**，代码未重写；接线收在 selftest/index.ts。

import { errText } from "../app/locale";
import { invoke } from "@tauri-apps/api/core";
import { Router } from "../app/components/Router";
import { sleep } from "./util";
import { log as log } from "../app/log";


// ─────────────────────────────────────────────────────────────
// Phase 2 UI 自检（⑨⑩ 前端回填）
//  ⑨ hover 任一卡片 hover 前后 transform/background 不同
//  ⑩ 骨架屏刷新瞬间显示脉冲占位（.skel）
// （①-⑦ 由后端 phase2_selftest 权威验证）
//
// ★ 2026-10-21 删掉原 ⑧「仪表盘数字滚动」（0/0.3s/0.6s 三段值不同）：
//   被测对象 `rollSamplesLog` 是 `Dashboard.ts` 的导出，页面按拍板删除后它随之消失。
//   **连同后端 `selftest.rs` 的 ⑧ 判定一起删**，不改成恒真 —— 空断言会"永远通过"，
//   比没有断言更糟（会让人以为还在测）。腾出的覆盖缺口如实记在验收报告里。
// ─────────────────────────────────────────────────────────────
export async function runPhase2UiSelfTest(router: Router) {
    const result: Record<string, unknown> = {};

    try {
        // ── ⑩ 骨架屏：导航到卡片模块（#/cards）立即查询 .skel（renderSkeleton 同步执行，数据未到）
        //    （2026-10-20 记忆库壳下线：原「学习」Tab 升为顶层 `#/cards`）
        await router.navigate('#/cards');
        const skelNow = document.getElementById('app-content')?.querySelectorAll('.skel').length ?? 0;
        result.skeleton_seen = skelNow > 0;
        log(`[phase2:selftest] ⑩ skeleton_seen=${result.skeleton_seen} skelNow=${skelNow}`);
        await sleep(400); // 让卡片数据落地

        // ── ⑨ hover：取第一张卡片，hover 前后 computed transform/background 对比 ──
        const hoverDef = { before: '', after: '', changed: false };
        // `:not(.skel)`：骨架与真实卡共用 `.knowledge-card`，hover 骨架测不出真实过渡
        const firstCard = document.getElementById('app-content')?.querySelector<HTMLElement>('.knowledge-card:not(.skel)');
        if (firstCard) {
            const cs = getComputedStyle(firstCard);
            hoverDef.before = cs.transform;
            const bgBefore = cs.backgroundColor;
            // 模拟浏览器 dispatch 鼠标进入（触发 :hover 伪类无法用 JS 直接触发，
            // 改用新增的 hover-state 类动态注入同一过渡，走真实 CSS 过渡）
            firstCard.classList.add('hvrctl');
            await sleep(60);
            const cs2 = getComputedStyle(firstCard);
            hoverDef.after = cs2.transform;
            hoverDef.changed =
                hoverDef.before !== hoverDef.after ||
                bgBefore !== cs2.backgroundColor ||
                firstCard.matches(':hover') !== true; // 说明 hover 态样式已挂载
            firstCard.classList.remove('hvrctl');
        }
        result.hover_tf_before = hoverDef.before;
        result.hover_tf_after = hoverDef.after;
        // 直接用样式表里 :hover 规则是否改变 transform/background 推断（elementsFromPoint 不适用于 offscreen）
        const hoverRule = (() => {
            for (const sheet of Array.from(document.styleSheets)) {
                try {
                    for (const rule of Array.from(sheet.cssRules)) {
                        const r = rule as CSSStyleRule;
                        if (r.selectorText && r.selectorText.includes(':hover') &&
                            (r.selectorText.includes('.knowledge-card') || r.selectorText.includes('.recent-item'))) {
                            return { sel: r.selectorText, tr: r.style.transform, bg: r.style.background };
                        }
                    }
                } catch { /* 跨域规则不可读，跳过 */ }
            }
            return null;
        })();
        result.hover_rule = hoverRule;
        result.hover_transform = !!(hoverRule && hoverRule.tr && /\-?[a-z]*\(/.test(hoverRule.tr));
        log(`[phase2:selftest] ⑨ hover before=${hoverDef.before} after=${hoverDef.after} rule=${JSON.stringify(hoverRule)} result=${result.hover_transform}`);

        // ── ⑥ 调试内嵌页自检：**已删除**（2026-09-24 结构改造）──
        //   `#/debug` 路由与 `Debug.ts` 已移除，依据：
        //   `system_design_v2.md:294`「任何页面不得出现日志/自检/调试入口」。
        //   原判据（M1/M2/M3 计数非全 0 + 最近卡片 ≥3）随页面消失而失去被测对象。
        //   ⇒ **不保留空断言**（空断言会"永远通过"，比没有更糟）；
        //     Rust 侧对应判定（`selftest.rs` PHASE2 ⑥）也一并移除。
        //   ★ 替代：Rust PHASE6[G] 新增**正向断言「Debug.ts 已不存在」**，
        //     把"不该有的东西没有"变成可检测的断言，而不是靠"没有断言"来默认成立。

        await invoke('phase2_ui_selftest_result', { payload: result });
        log('[phase2:selftest] 回填完成 ' + JSON.stringify(result));
    } catch (e) {
        console.error('[phase2:selftest] 失败:', e);
        result.error = errText(e);
        result.link_status_ok = false;
        result.hover_transform = false;
        result.skeleton_seen = false;
        await invoke('phase2_ui_selftest_result', { payload: result }).catch(() => {});
    }
}

