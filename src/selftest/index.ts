// 「自检接线（唯一入口）」—— 由 main.ts 拆出（审计整改台账 97-I）。
// 拆分方式：**按行切片**，代码未重写；接线收在 selftest/index.ts。
// ★ 为什么接线要单独成模块：触发路径有**三条**（事件监听 / invoke 轮询兜底 /
//   启动时同步读 active 标志），三条都容易各自漏掉一个阶段。
//   收在这里之后，main.ts 只需要调用下面两个函数，
//   新增阶段时改动面从「main.ts 里三处」变成「本文件一处」。

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Router } from "../app/components/Router";
import { phase0Log } from "./util";
import { runPhase0UiSelfTest } from "./phase0";
import { runPhase1UiSelfTest } from "./phase1";
import { runPhase2UiSelfTest } from "./phase2";
import { runPhase5SelfTest } from "./phase5";
import { runSettings63SelfTest } from "./settings63";
import { runStudySelfTest } from "./study";

let uiSelfTestRan = false;
let phase2UiSelfTestRan = false;
let phase5SelfTestRan = false;
let settings63SelfTestRan = false;
let studySelfTestRan = false;
function triggerUiSelfTest(router: Router) {
    if (uiSelfTestRan) return;
    uiSelfTestRan = true;
    void runPhase0UiSelfTest(router);
}
function triggerPhase2UiSelfTest(router: Router) {
    if (phase2UiSelfTestRan) return;
    phase2UiSelfTestRan = true;
    void runPhase2UiSelfTest(router);
}
function triggerPhase5SelfTest(router: Router) {
    if (phase5SelfTestRan) return;
    phase5SelfTestRan = true;
    // Relations 页 A1/B4 门内种子开关（见 Relations.ts isPhase5Selftest）：仅自检进程置位，
    // 生产浏览该 dataset 恒为 off → 真图路径不受影响。
    document.documentElement.dataset.phase5Selftest = '1';
    void runPhase5SelfTest(router);
}

function triggerSettings63SelfTest(router: Router) {
    if (settings63SelfTestRan) return;
    settings63SelfTestRan = true;
    void runSettings63SelfTest(router);
}

/** 学习区批3 保真渲染自检触发（KMP_STUDY_SELFTEST=1）。不依赖 Router：
 *  它渲染的是样例文档，与当前路由无关（离屏宿主挂在 body 上）。 */
function triggerStudySelfTest() {
    if (studySelfTestRan) return;
    studySelfTestRan = true;
    void runStudySelfTest();
}

let phase1UiSelfTestRan = false;
function triggerPhase1UiSelfTest(router: Router) {
    if (phase1UiSelfTestRan) return;
    phase1UiSelfTestRan = true;
    void runPhase1UiSelfTest(router);
}

/** 触发路径 ①：事件监听（主）。Rust 端 emit 即驱动；
 *  各 trigger 自带 once-guard，与轮询兜底双触发也不会跑两轮。 */
export function installSelfTestListeners(router: Router): void {
    listen('phase0-ui-selftest', () => triggerUiSelfTest(router));
    // Phase1 UI 自检触发（指令五十一 · ⑤⑦⑧ 前端回填）——同样事件主 + invoke 轮询兜底
    listen('phase1-ui-selftest', () => triggerPhase1UiSelfTest(router));
    // Phase2 UI 自检触发（指令五十二 · ⑥⑧⑨⑩ 前端回填）——同上
    listen('phase2-ui-selftest', () => triggerPhase2UiSelfTest(router));
    // ⛔ 2026-10-22 **已删除** Phase4 UI 自检事件监听（原 `listen('phase4-ui-selftest',
    //   () => router.runPhase4SelfTest())`）。
    //
    // 为什么删：这条链路**三端全断**，留着就是"看起来有覆盖、其实是空的"。
    //   ① 触发端：全项目 Rust 侧**没有任何地方 emit `phase4-ui-selftest`**
    //      （grep `ui-selftest"` 只有 phase0/1/2/5/settings63/study 六个）；
    //   ② 执行端：`Router.runPhase4SelfTest()` 调**当前活动页**的 `triggerSelfTest()`，
    //      而全项目 `src` 里没有任何页面实现过这个方法 ——
    //      它唯一的历史实现者是已下线的复习页（`Review*.ts` 已无文件）；
    //   ③ 回填端：`phase4_ui_selftest_result` 命令还在（`selftest.rs:141`），
    //      但**前端从未调用它**，且 `PHASE4_UI_RESULT` 这个槽位
    //      **没有任何 getter 去读** —— 就算有人回填，也没人看得见。
    //   ⇒ 三步都空，触发成功也只会返回 `{ok:false, reason:'当前页无 triggerSelfTest()'}`。
    //   ⚠ 覆盖缺口：Phase4 那条"页面自检统一入口"的能力**现在没有替代品**。
    //      将来若要，正确做法是**先有实现方**（某页实现 triggerSelfTest），
    //      再从 Rust 端 emit + 回收，三端一起接；只接一头就是这次要清理的假覆盖。
    // Phase5 UI 自检触发（指令六十 · 4 段 11 判定）——Rust 端 KMP_PHASE5_SELFTEST emit 即驱动；
    // 必须走带 guard 的 triggerPhase5SelfTest（与 poll 兜底同入口），否则事件桥 + invoke 轮询双触发造成两轮并发竞争
    listen('phase5-ui-selftest', () => {
        void phase0Log('evt:phase5-selftest-received');
        triggerPhase5SelfTest(router);
    });
    // Settings UI 自检触发（指令六十三 · 前端 DOM 回填）—— Rust 端 KMP_SETTINGS63_SELFTEST emit 即驱动
    listen('settings63-ui-selftest', () => {
        void phase0Log('evt:settings63-selftest-received');
        triggerSettings63SelfTest(router);
    });
    // 学习区批3 保真渲染自检触发 —— Rust 端 KMP_STUDY_SELFTEST emit `study-ui-selftest` 即驱动。
    // 事件桥不投递时由 pollSelfTestActive / syncSelfTestFlags 读 `study_selftest_active` 兜底。
    listen('study-ui-selftest', () => {
        void phase0Log('evt:study-selftest-received');
        triggerStudySelfTest();
    });
    // 诊断：确认 armed-changed 事件是否能到达 app 窗前端
    listen('armed-changed', () => phase0Log('evt:armed-changed-received'));
}

/** 触发路径 ③：启动时同步读后端 active 标志（最可靠，不依赖事件桥）。
 *  加超时壳隔离单命令挂起（invoke 异常则回退 false，不阻塞外壳）。 */
export async function syncSelfTestFlags(router: Router): Promise<void> {
    // 同步启动健性触发（最可靠）：不起依赖事件桥，直接读后端 Phase5 active 标志。
    // 加超时壳隔离单命令挂起（若 invoke 异常则回退 false 不阻塞外壳）。
    const p5cmd = (name: string) => Promise.race([
        invoke<boolean>(name).catch(() => false),
        new Promise<boolean>((r) => setTimeout(() => r(false), 2000)),
    ]);
    const p2a = await p5cmd('phase2_selftest_active'); // 基线：已知良好命令
    const p5a = await p5cmd('phase5_selftest_active');
    const s63a = await p5cmd('settings63_selftest_active');
    const sta = await p5cmd('study_selftest_active');
    await phase0Log('phase5:sync p2=' + p2a + ' p5=' + p5a + ' s63=' + s63a + ' st=' + sta);
    if (p5a) triggerPhase5SelfTest(router);
    if (s63a) triggerSettings63SelfTest(router);
    if (sta) triggerStudySelfTest();
}

/** 触发路径 ②：invoke 轮询兜底（规避非交互会话事件桥不投递）。 */
export async function pollSelfTestActive(router: Router) {
    for (let i = 0; i < 160; i++) {
        if (uiSelfTestRan && phase1UiSelfTestRan && phase2UiSelfTestRan && phase5SelfTestRan && settings63SelfTestRan && studySelfTestRan) return;
        try {
            if (!uiSelfTestRan && await invoke<boolean>('phase0_selftest_active')) {
                triggerUiSelfTest(router);
            }
            if (!phase1UiSelfTestRan && await invoke<boolean>('phase1_selftest_active')) {
                triggerPhase1UiSelfTest(router);
            }
            if (!phase2UiSelfTestRan && await invoke<boolean>('phase2_selftest_active')) {
                triggerPhase2UiSelfTest(router);
            }
            if (!phase5SelfTestRan && await invoke<boolean>('phase5_selftest_active')) {
                triggerPhase5SelfTest(router);
            }
            if (!settings63SelfTestRan && await invoke<boolean>('settings63_selftest_active')) {
                triggerSettings63SelfTest(router);
            }
            if (!studySelfTestRan && await invoke<boolean>('study_selftest_active')) {
                triggerStudySelfTest();
            }
            if (uiSelfTestRan && phase1UiSelfTestRan && phase2UiSelfTestRan && phase5SelfTestRan && settings63SelfTestRan && studySelfTestRan) return;
        } catch {
            /* invoke 暂不可用则继续轮询 */
        }
        await new Promise((r) => setTimeout(r, 300));
    }
}
