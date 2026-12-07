// 「Settings63 自检」—— 由 main.ts 拆出（审计整改台账 97-I）。
// 拆分方式：**按行切片**，代码未重写；接线收在 selftest/index.ts。

import { errText } from "../app/locale";
import { invoke } from "@tauri-apps/api/core";
import { Router } from "../app/components/Router";
import { phase0Log } from "./util";
import { log as log } from "../app/log";

/** · Settings 页 DOM 自检：切到 #/settings → Settings.selfTest → 回填 Rust。 */
export async function runSettings63SelfTest(router: Router): Promise<void> {
    const res: Record<string, unknown> = {};
    log('[SETTINGS63][selftest] ===== runSettings63SelfTest 开始 ====');
    void phase0Log('settings63:run-start');
    try {
        // 等后端 selftest 完成 env 切换（KMP_SETTINGS_PATH → 临时配置）再挂载页面，
        // 保证 get_settings 读到的是临时配置（api_key 掩码态）而非首启默认
        await new Promise((r) => setTimeout(r, 2000));
        await router.navigate('#/settings');
        log('[SETTINGS63][selftest] 已切到 #/settings，等待渲染');
        await new Promise((r) => setTimeout(r, 3000)); // 等 get_settings(临时配置) + 12 字段渲染
        const sInst = router.active.inst as unknown as { selfTest?: () => Promise<Record<string, unknown>> } | undefined;
        if (sInst && typeof sInst.selfTest === 'function') {
            const r = await sInst.selfTest();
            Object.assign(res, r);
        } else {
            res['fields12'] = false;
            res['new5'] = false;
            res['provider6'] = false;
            res['apiPw'] = false;
            res['showBtn'] = false;
            res['skip_detail'] = 'Settings 页未挂载或无 selfTest()';
        }
        log('[SETTINGS63][selftest] DOM 判定: ' + JSON.stringify(res));
    } catch (e) {
        console.error('[SETTINGS63][selftest] 失败:', e);
        res['fields12'] = false;
        res['new5'] = false;
        res['provider6'] = false;
        res['apiPw'] = false;
        res['showBtn'] = false;
        res['error'] = errText(e);
    }
    await invoke('settings63_ui_selftest_result', { payload: res }).catch(() => {});
    void phase0Log('settings63:reported');
    log('[SETTINGS63][selftest] ===== 已回填 ====');
}
