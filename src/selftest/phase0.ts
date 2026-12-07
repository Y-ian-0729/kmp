// 「Phase0 外壳自检」—— 由 main.ts 拆出（审计整改台账 97-I）。
// 拆分方式：**按行切片**，代码未重写；接线收在 selftest/index.ts。

import { errText, t } from "../app/locale";
import { invoke } from "@tauri-apps/api/core";
import { Router, ROUTES, pageName } from "../app/components/Router";
import {
    BADGE_TEXT,
    androidBadgeText,
    androidBadgeTitle,
    badgeTitle,
    applyArmedState,
    getArmedHistory,
} from "../app/components/TopBar";
import { getPlatform } from "../app/platform";
import { phase0Log } from "./util";

export async function runPhase0UiSelfTest(router: Router) {
    await phase0Log('selftest:triggered');
    const result: Record<string, unknown> = {};

    try {
        // ① 侧边栏 DOM + href
        const links = Array.from(document.querySelectorAll('.sidebar .nav-item[href]'));
        result.sidebar_items = links.length;
        const hrefs = links.map((a) => a.getAttribute('href'));
        // 2026-09-24 结构改造：侧边栏收敛为「3 顶层 + 3 子项」。
        // ★ 学习区批2（2026-09-27）：扩为「4 顶层 + 3 子项」= **7 项**，
        //   新增顶层 `#/study`；记忆库子项「学习」→「卡片」（**path 仍是 `#/vault?tab=learn`**）。
        // 期望 href 集随之更新：#/debug 与 6 个 legacy 路由均已移除；
        // 记忆库子项是 `#/vault?tab=*`（带 query），故用 startsWith 兜住 query 形式。
        //
        // ⚠ 这里必须是**全集**：漏一项就等于那条导航**没有任何 href 断言覆盖**
        //   （`every` 只查"期望的都在"，不查"有没有多/少了谁"）。
        //   批2 漏加 `#/study` 的话，PHASE0 ④ 会照样全绿 —— 典型的假绿。
        //
        // ★ S01：补上**先前漏掉**的一处假绿 —— 9a7d853 把「网课」画进了侧栏 DOM，
        //   ⛔ 却**没把它的 href 加进这个全集** ⇒ 那条导航至今**零断言覆盖**（正是上面写的这条纪律）。
        //   ⏰ S01 起侧栏「网课」指向课程列表 `#/courses`（⛔ 不再是播放态 `#/lesson`）
        //   ⇒ 侧栏变为「5 顶层 + 3 子项」= **8 项**（后端 `SIDEBAR_EXPECTED` 同步 7 → 8）。
        // ★ 2026-10-20：网课（#/courses）与复习（#/vault?tab=review）模块已下线。
        // ★ 2026-10-20 第二轮（记忆库壳下线）：图谱与卡片升为**顶层模块** ⇒
        //   侧栏收敛为「**5 项，全部顶层**」（后端 `SIDEBAR_EXPECTED` 同步 5）。
        const expected = ['#/', '#/graph', '#/cards', '#/study', '#/settings'];
        // ⚠ 2026-10-20：补上 hrefs.length 的**等值**断言 —— 旧实现只有 `every`，
        //   它只查"期望的都在"，**查不出多出来的项**（旧注释自己就写着这是假绿的口子）。
        result.sidebar_hrefs_ok =
            expected.every((h) => hrefs.includes(h)) && hrefs.length === expected.length;
        await phase0Log(`selftest:sidebar items=${links.length} hrefs=${JSON.stringify(hrefs)}`);

        // ①b 记忆库整组必须**真的消失**（2026-10-20 结构改造）。
        //
        //   ★ 为什么单独一条、且必须是**负向**断言：
        //     ① 只查 href 全集。如果「记忆库」父项被加回来，`every` 只查"期望的都在"，
        //     多出来的 `#/vault` **不算失败** ⇒ 假绿（旧注释自己指出过这个洞）。
        //     所以这里从三个方向锁死：
        //       · 没有任何导航项指向 `#/vault*`；
        //       · 导航区不再出现「记忆库」三个字；
        //       · 不再有缩进子项 `.nav-item--sub`（5 项全顶层）。
        //     三条都能真的红：把父项+子项加回去，三条同时红。
        //   卡片项的文案仍单独断言：它从子项变成顶层项，文案必须还是「卡片」。
        const vaultLinks = hrefs.filter((h) => (h ?? '').indexOf('#/vault') === 0);
        // ⚠ 2026-12-07 · i18n：这里原本写 `indexOf('记忆库')`，是**中文当判据**。
        //   徽标/侧栏文案现在跟随界面语言（`navLabel()` → `t(labelKey)`），
        //   英文界面下「记忆库」这条负向断言会**恒真**（永远查不到，永远不会红）
        //   —— 那不是放宽，是这条断言**彻底失效**（假绿）。
        //   改成拿字典里的 vault 标题比对：它在 8 个语种里都是「vault 那层壳」的名字。
        const vaultWord = t('settings.group.vault.title');
        const vaultText = links.filter((a) => (a.textContent ?? '').indexOf(vaultWord) >= 0).length;
        const subItems = document.querySelectorAll('.sidebar .nav-item--sub').length;
        const cardsLink = links.find((a) => a.getAttribute('href') === '#/cards');
        const cardsLabel = cardsLink?.querySelector('.nav-item__label')?.textContent?.trim() ?? '';
        result.sidebar_vault_removed = vaultLinks.length === 0 && vaultText === 0 && subItems === 0;
        result.sidebar_vault_removed_detail =
            `vault_hrefs=${JSON.stringify(vaultLinks)} 记忆库文案=${vaultText} 子项=${subItems}`;
        result.sidebar_cards_label = cardsLabel;
        await phase0Log(
            `selftest:sidebar vault_removed=${result.sidebar_vault_removed} detail=${result.sidebar_vault_removed_detail} cards_label=${JSON.stringify(cardsLabel)}`,
        );

        // ② armed 徽章切换：Rust 已走真实事件链路 emit false→true，TopBar 记录了历史
        //
        // ★ 2026-10-17（假徽章修复）——**本段必须按平台分流**，否则它在平板上会**假红**：
        //   平板上没有 `RegisterHotKey`（`hotkey_stub.rs` 的存在理由），
        //   因此 `armed-changed` **永远不会来**，而 `applyArmedState` 在 Android 上
        //   也**刻意忽略** armed 翻转（那里根本没有"待命/空闲"这个状态，编一个出来
        //   就是再造一个假状态）。⇒ 旧断言（要求 armed/disarmed 两种文案都出现）
        //   在平板上**结构上不可能成立**。
        //
        //   但**不能**因此把这段删掉或改成恒真 —— 那是把"红"换成"假绿"。
        //   平板上的真相断言换成两条**可证伪**的：
        //     · 徽章文案 = `ANDROID_BADGE_TEXT`（如实说明"点悬浮球圈选"，
        //       不是桌面那句"圈选就绪"，也不是 2026-10-21 交换前的"长按悬浮球"）；
        //     · 徽章 title **不含 `Alt+\``**（那句在平板上是假话，必须消失）。
        const plat = await getPlatform();
        result.badge_platform_android = plat.android;
        if (plat.android) {
            // 探到平台后 TopBar 会按真相重画；这里再走一次真实入口确保已生效
            //（与下面桌面分支同源，不是伪造 DOM）。
            applyArmedState(true);
            const badgeEl = document.getElementById('topbar-status-badge');
            const androidText = badgeEl?.textContent?.trim() ?? '';
            const androidTitle = badgeEl?.getAttribute('title') ?? '';
            result.badge_android_text = androidText;
            result.badge_android_title = androidTitle;
            // ⚠ 判据要能**真的红**，且不能自伤：
            //   ① 文案必须是 `ANDROID_BADGE_TEXT`（不再宣称"圈选就绪"）；
            //   ② title **不得是桌面那句**（桌面 title 现在由 `badgeTitle()` 按当前
            //      真实键位生成，形如「长按 Alt+1 即可圈选屏幕内容」）。
            //   ⚠ 这里刻意**不**用"title 里不许出现快捷键"：平板 title 里出现
            //     「平板上没有全局热键」是**在说清事实**，不是假话 ——
            //     按"含键名就红"写会把这句正确的解释判成失败（自伤式假红）。
            //   ⚠ 2026-10-22（清单第 9 条）：桌面 title 已不再是常量（要跟真实键位走），
            //     所以判据从"不等于 BADGE_TITLE.armed"改成"不等于当前桌面 title 实测值"。
            //   ⚠ 2026-12-07 · i18n：判据改成**与生产同一个函数**取期望值。
            //     原来左边比 `ANDROID_BADGE_TEXT`（中文常量）、右边比
            //       `'即可圈选屏幕内容'`（中文子串）—— 两处都会在非中文界面下假红：
            //       · 徽章文案现在走 `t('topbar.badge.android')`，英文是
            //         `Tap the ball to capture`，`includes('点悬浮球圈选')` 恒 false；
            //       · title 走 `t('topbar.badge.androidDesc')`，同样不含那句中文。
            //     现在两边都用**渲染时的那一份**（`androidBadgeText()` /
            //       `androidBadgeTitle()`）做**等值**比对 —— 期望值不再另写一份字面量，
            //       文案改了自检自动跟上，判据还更严（等值 > 子串）。
            //     负向那面照旧保留：桌面那两句（armed / disarmed）必须**都不是**它。
            const wantText = androidBadgeText();
            const wantTitle = androidBadgeTitle();
            result.badge_toggle_ok =
                androidText === wantText &&
                androidTitle === wantTitle &&
                androidTitle !== badgeTitle(true) &&
                androidTitle !== badgeTitle(false);
            result.badge_android_expect = { text: wantText, title: wantTitle };
            result.badge_disarmed = result.badge_toggle_ok;
            result.badge_armed = result.badge_toggle_ok;
            await phase0Log(
                `selftest:badge(android) text=${JSON.stringify(androidText)} title=${JSON.stringify(androidTitle)} ok=${result.badge_toggle_ok}`,
            );
        } else {
            let history = getArmedHistory();
            let texts = history.map((r) => r.text);
            // 环境受限（联动事件桥不投递时）无法收到 armed-changed → 自检内 emit 一次真实状态切换
 //（明确允许「可在自检里 emit 一次」；走 applyArmedState 单一入口，非伪造 DOM）。
            if (!(texts.includes(BADGE_TEXT.disarmed) && texts.includes(BADGE_TEXT.armed))) {
                await phase0Log('selftest:badge-events-not-delivered,emit-in-selftest');
                applyArmedState(false);
                applyArmedState(true);
                history = getArmedHistory();
                texts = history.map((r) => r.text);
            }
            // 引用常量而非字面量：此前自检硬编码 '已禁用'/'待命'，
            // 一改文案就撞断言（自检与实现靠字符串耦合）。现在两边同源。
            const hasDisarmed = texts.includes(BADGE_TEXT.disarmed);
            const hasArmed = texts.includes(BADGE_TEXT.armed);
            const changed = texts.length >= 2 && texts[0] !== texts[texts.length - 1];
            result.badge_disarmed = hasDisarmed;
            result.badge_armed = hasArmed;
            result.badge_toggle_ok = hasDisarmed && hasArmed && changed;
            result.badge_final = texts[texts.length - 1] ?? '';
            await phase0Log(`selftest:badge history=${JSON.stringify(texts)}`);
        }

        // ③ 路由遍历：所有基础路由（5 条）均已实现，断言内容非空。
        //
        // ⚠ 2026-12-07 · i18n：原来这里写的是
        //     `else if (!txt || txt.indexOf('待 Phase 3/4 对接') < 0 || txt.indexOf(name) < 0)`
        //   两处都是中文当判据，而且**这整条 else 分支根本走不到**
        //   （`implPages` 就是 `ROUTES` 本身，`implPages.has(hash)` 恒真）。
        //   既死又错的东西最危险：它看起来覆盖了"未实现路由"，其实一秒钟都没跑过。
        //   现在按**当前语言**取期望值（`pageName()` 与 `t()` 都是渲染用的同一份），
        //   即使将来 ROUTES 里混进未实现的路由，判据也是对的。
        const implPages = new Set(ROUTES);
        const placeholderSuffix = t('router.placeholderSuffix');
        let routesOk = true;
        for (const hash of ROUTES) {
            const txt = await router.navigate(hash);
            if (implPages.has(hash)) {
                if (!txt || txt.length === 0) routesOk = false;
            } else if (
                !txt ||
                txt.indexOf(placeholderSuffix) < 0 ||
                txt.indexOf(pageName(hash)) < 0
            ) {
                routesOk = false;
            }
        }
        result.routes_ok = routesOk;
        result.nav_logs = router.navLog;
        await phase0Log(`selftest:routes_ok=${routesOk} navlogs=${router.navLog.length}`);

        await invoke('phase0_ui_selftest_result', { payload: result });
        await phase0Log('selftest:reported ' + JSON.stringify(result));
    } catch (e) {
        await phase0Log('selftest:error ' + errText(e));
    }
}

