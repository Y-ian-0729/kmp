// 「Phase5 打磨自检」—— 由 main.ts 拆出（审计整改台账 97-I）。
// 拆分方式：**按行切片**，代码未重写；接线收在 selftest/index.ts。
//
// 2026-09-24 结构改造：页面集从 **9 页 → 5 条路由**（记忆库收敛为 3 个 Tab）。
//   · `Debug.ts` / `Relations.ts` 已删除 ⇒ 移除其 `?raw` 导入与相关子检查；
//   · `#/cards` → 记忆库「学习」Tab；`#/rec` `#/review` → 「复习」Tab；
//   ★ 2026-09-27：`#/weak`（薄弱知识）随薄弱体系下线，不再有对应页面。
//   · `#/recall` → 常驻搜索栏（不再是页面，故 A1/C1 的 recall 分支移除）；
//   · ★ 判据里的**耦合计数**（原「6 列表页」「9 页合计 ≥30」「抽 5 页」「measure ≥6」）
//     改为**按新页面集推导**或**断言该出的都出了** —— 不再写死魔数。
//     理由：写死魔数会在页面集变化时**静默失真**（要么假通过、要么假失败），
//     而假通过比假失败更危险（项目有过先例：在骨架元素上读出"完美递增的延迟"）。

import { errText } from "../app/locale";
import { invoke } from "@tauri-apps/api/core";
import { Router } from "../app/components/Router";
import { readStaggerDelays } from "../app/stagger";
import { pollFor, phase0Log, jsBlockBody, stripComments } from "./util";
import stylesRaw from "../styles.css?raw";
import r5MainChat from '../app/pages/MainChat.ts?raw';
import r5CardList from '../app/pages/CardList.ts?raw';
import r5Settings from '../app/pages/Settings.ts?raw';
import { log as log } from "../app/log";

// ─────────────────────────────────────────────────────────────
// UI Phase 5 打磨自检（KMP_PHASE5_SELFTEST=1 → main.rs emit phase5-ui-selftest）
// 4 段 11 判定全部在真实 DOM + 源码静态扫描上执行，绝不 console.log 自证：
//  ① A1 stagger 6 列表 transition-delay 递增（DOM 实测） / A2 reduced-motion 全局收敛（CSS 文本扫描）
//  ② B1 tabbable 合计≥3×页数 / B2 :focus-visible / B3 aria-current / B4 键盘 Enter/Space 触发
//  ③ C1 各路由三态覆盖 / C2 catch 块内显式 UI（源码 ?raw 静态扫描）
//  ④ D1 pageLoadMs 合法 / D2 该出 page-load measure 的页都出了
// 结果回填 phase5_ui_selftest_result，Rust 侧逐项判定落盘 selftest_output.json。
// ─────────────────────────────────────────────────────────────
function p5Sleep(ms: number): Promise<void> {
    return new Promise((r) => setTimeout(r, ms));
}

function p5Content(): HTMLElement {
    return document.getElementById('app-content') as HTMLElement;
}

// 页面集（2026-10-21：首页由仪表盘换成主对话）：**4 条平级路由** —— 主对话 / 图谱 / 卡片 / 设置。
// ⚠ 为什么不含 `#/study`：它要上传文档才有内容，B1/C1 在这种页上只会测出"没有可交互元素"
//   与"没有三态"（假红）；学习区有独立自检 `selftest/study.ts` 覆盖。
//
// ★ 首页的度量名从 `dashboard` 改成 `mainchat`：名字要与被测页面一致，否则
//   D2 的期望名单会与实际 measure 名各说各话（这条自检本身就是查"名不对齐"的）。
const P5_ROUTES: [string, string][] = [
    ['mainchat', '#/'],
    ['graph', '#/graph'],
    ['cards', '#/cards'],
    ['settings', '#/settings'],
];

// 有 stagger 列表的路由（三元组：page / route / selector）。
// ★ 一律 `:not(.skel)`（Cycle 32）：这些列表的**骨架元素与真实项共用类名**
//   （`.knowledge-card skel`），
//   且骨架同样被 `staggerEnter()` 赋了 [0,40,80] 的延迟 ——
//   不过滤的话 A1 会**在骨架上读出完美递增的延迟**，得到"通过"而非验证。
//
// ★ 2026-10-21：首页条的 selector 从 `.stats-grid .stat-card` 改成空态的示例问法 chip
//   （`.mainchat-sample`）。它是主对话页唯一一组"固定 ≥2 个同级元素、且由
//   `staggerEnter()` 错峰入场"的列表 —— 统计卡已随仪表盘删除。
const P5_LIST_SELECTORS: [string, string, string][] = [
    ['mainchat', '#/', '.mainchat-sample'],
    ['cards', '#/cards', '.knowledge-card:not(.skel)'],
];

/** C1 允许的三态类选择器。
 *  ★ 2026-09-24 真机自检暴露：原选择器只认 **单连字符** 命名（`-empty` / `-error`），
 *    而项目里同时存在 **双下划线** 命名（BEM 的 `__`）：`vault-graph__skel` /
 *    `vault-graph__error` / `vault-topic__empty` / `kmp-rel__empty`。
 *    ⇒ 图谱页**确实画了三态**（`Graph.ts` 挂载期即 `vault-graph__skel`），
 *      却因选择器不认命名而报 `NONE` —— **误报**。
 *    这也是「默认 Tab 从 overview 改成 graph」后才显形的：原先 `#/vault` 渲染的是
 *    Dashboard（用精确类 `skel`）⇒ 恰好绕过该缺陷。
 */
const P5_STATE_SEL =
    '.skel, [class$="-empty"], [class$="-error"], [class$="__empty"], [class$="__error"], [class$="__skel"], .settings-error';

// 2026-09-24 结构改造：原 `p5RelationsExpand` / `p5RecallSearch` / `p5RecallNoMatch`
// 三个辅助函数已删除 —— 它们操作的目标（`#rel-select` / `#recall-input` / `.recall-item`）
// 随「联想展开下线」与「检索改为常驻搜索栏」一并消失。
// 检索的通路验证移到 phase1 ⑧（改测搜索栏本体）。

/** 读取某容器首个三态类的类名（联合类取含 empty/error/skel 的那个） */
function p5StateOf(el: HTMLElement): string {
    const f = el.querySelector(P5_STATE_SEL);
    if (!f) return '';
    const cls = typeof f.className === 'string' ? f.className : '';
    const hit = cls.split(/\s+/).filter((c) => /empty|error|skel/.test(c))[0];
    return hit || 'yes';
}

/** A2：CSS 文本扫描 reduced-motion 块内所有 transition/animation-duration ≤0.01ms */
function p5ReducedMotionScan(): { ok: boolean; detail: string } {
    const idx = stylesRaw.indexOf('prefers-reduced-motion');
    if (idx < 0) return { ok: false, detail: 'reduce-block-missing' };
    const open = stylesRaw.indexOf('{', idx);
    let depth = 0;
    let end = open;
    for (let i = open; i < stylesRaw.length; i++) {
        if (stylesRaw[i] === '{') depth++;
        else if (stylesRaw[i] === '}') { depth--; if (depth === 0) { end = i; break; } }
    }
    const block = stylesRaw.slice(open + 1, end);
    const parseMs = (t: string): number => {
        const v = t.trim().replace('!important', '').trim();
        if (v === 'none') return 0;
        const n = parseFloat(v);
        return v.indexOf('ms') >= 0 ? n : n * 1000;
    };
    let tdOk = false;
    let adOk = false;
    let found = 0;
    const re = /([\w-]+-duration)\s*:\s*([^;]+);/g;
    let mm: RegExpExecArray | null;
    while ((mm = re.exec(block)) !== null) {
        const name = mm[1];
        if (name !== 'transition-duration' && name !== 'animation-duration') continue;
        found++;
        const val = parseMs(mm[2]);
        if (name === 'transition-duration') tdOk = tdOk || val <= 0.01;
        else adOk = adOk || val <= 0.01;
    }
    const ok = found >= 2 && tdOk && adOk;
    return { ok, detail: `durDecls=${found} td=${tdOk} ad=${adOk}` };
}


/** C2：静态扫描 9 页源码，每个 catch 块内是否含显式 UI 操作。
 *
 * ★ Cycle 30 修正了四处**假阴性/假阳性**（原判据是"catch 后 220 字符内是否出现
 *   `appendChild|textContent=|innerHTML=|.error=|.hidden=`"）：
 *   ① **固定字符窗口本身是错的** —— 实测注释就能把 UI 调用挤出窗口
 *      （weak 页 catch 里明明调了 `this.toast(...)`，中间 3 行注释 → 误报"无 UI"；
 *      settings 页修好之后又因为新加的注释再次超窗）。
 *      ⇒ 改为**按大括号配对取出 catch 块体**（`jsBlockBody`），不再有任意窗口。
 *   ② **注释会挡住匹配** ⇒ 匹配前先剥掉行注释与块注释。
 *      ⚠️ 本块注释里**不能出现块注释的结束符**（实测直接把后面的代码变成裸文本，
 *      报一串 `';' expected`）—— 与"模板串里写反引号"同族的坑。
 *   ③ **认不出项目自己的 UI 助手** —— `this.toast(` / `this.showError(` 是常规做法，
 *      却一个 token 都不含。⇒ 加进 UI_RE。
 *   ④ **分不清"注销用的 catch"** —— dashboard 的 `unmount()` 里注销监听失败
 *      本来就该静默（页面正在销毁，没有 UI 可更新）→ 误报。
 *      ⇒ 引入**显式豁免标记** `catch-no-ui:`：确实不需要 UI 的 catch 必须在块内
 *      写明理由。这样"不需要 UI"从一个**沉默的默认**变成**可见的声明**
 *      —— 与"禁止态条款会衰减、必做态不会"同理：豁免必须留痕，否则无法审计。 */
function p5CatchScan(): { ok: boolean; detail: string; total: number; okBlocks: number } {
    const srcs: [string, string][] = [
        // 2026-09-24 结构改造：Debug / Relations 已删除；RecallSearch 不再是页面（检索改为搜索栏）。
        // 2026-10-21：首页由 Dashboard 换成 MainChat（原 `r5Dashboard` 的扫描对象同步换掉）。
        ['mainchat', r5MainChat], ['cards', r5CardList],
        ['settings', r5Settings],
    ];
    // ★ 2026-09-24 真机自检暴露：原 RE 只硬编码了 `toast(` / `showError(` 两个助手名，
    //   而 Settings 页用的是 `this.showMaint(...)` / `this.showHotkeyOut(...)` ⇒ **误报 4 处**
    //   （那 4 个 catch 里**都有**显式 UI 调用）。
    //   ⇒ 改为匹配项目的**命名约定** `show<大写开头>`，而不是逐个枚举助手名 ——
    //     与 C2 注释里第 ③ 条（「认不出项目自己的 UI 助手」）是同一类问题的彻底修法：
    //     枚举永远会漏，认约定才收敛。
    // ★ 2026-09-27：再补一类**误报**（实测 dashboard@502）——
    //   Dashboard 的错误态走 `this.renderError()`（渲染 `.dash-error` 区块），
    //   而 RE 只认 `show<大写>` 约定，认不出 `render<大写>` ⇒ 该 catch 被误报"无 UI"。
    //   项目里 UI 助手的命名约定有**两支**：`show*`（提示条/弹层）与 `render*`（整块重渲染）。
    //   ⇒ 两支都要认（仍是"认约定"而非"枚举名字"，不会随时间漏）。
    const UI_RE = /appendChild|textContent\s*=|innerHTML\s*=|\.error\s*=|\.hidden\s*=|\.toast\s*\(|\bshow[A-Z]\w*\s*\(|\brender[A-Z]\w*\s*\(/;
    let total = 0;
    let okBlocks = 0;
    let waived = 0;
    const fails: string[] = [];
    for (const [name, src] of srcs) {
        const re = /\bcatch\b\s*(?:\([^)]*\))?\s*\{/g;
        let m: RegExpExecArray | null;
        while ((m = re.exec(src)) !== null) {
            total++;
            const body = jsBlockBody(src, m.index + m[0].length - 1);
            // 豁免在**原文**上判（标记本身写在注释里）；UI 在**剥注释后**判
            if (body.indexOf('catch-no-ui:') >= 0) { okBlocks++; waived++; continue; }
            if (UI_RE.test(stripComments(body))) okBlocks++;
            else fails.push(`${name}@${src.slice(0, m.index).split('\n').length}`);
        }
    }
    return {
        ok: fails.length === 0 && total > 0,
        detail: `catch=${total} ok=${okBlocks}(含豁免 ${waived}) fails=${fails.join(',') || 'none'}`,
        total, okBlocks,
    };
}

export async function runPhase5SelfTest(router: Router): Promise<void> {
    const res: Record<string, unknown> = {};
    let _phaseErr = '';
    log('[PHASE5][selftest] ===== runPhase5SelfTest 开始 ====');
    void phase0Log('phase5:run-start');
    try {

    // ── ①-A1：有 stagger 列表的路由，transition-delay 递增（DOM 实测）──
    const a1Detail: string[] = [];
    let a1 = true;
    for (const [page, route, sel] of P5_LIST_SELECTORS) {
        await router.navigate(route);
        await p5Sleep(500); // 等数据 + staggerEnter 完成
        await p5Sleep(150); // 过渡安定
        // 数据渲染完成后 staggerEnter 一次性写入 delay（只增不删），轮询等项出现再判定，
        // 避免样本拍在加载中骨架/数据未落地导致误读 FAIL[]（弱项建表 ~600ms 等）
        const delays = await pollFor(() => readStaggerDelays(p5Content(), sel, 3) ?? [], 300, 8000);
        const ok = delays.length >= 2 && delays.slice(1).every((d, i) => d - delays[i] > 0);
        if (!ok) a1 = false;
        a1Detail.push(`${page}=${ok ? 'ok' : 'FAIL'}[${delays.join(',')}]`);
        log(`[PHASE5][①-A1] ${page} ${sel} -> ${delays.join(',')} ok=${ok}`);
    }
    res['A1'] = a1;
    res['A1_detail'] = 'stagger: ' + a1Detail.join(' | ');

    // ── ①-A2：reduced-motion 全局收敛（CSS 文本扫描）──
    const a2 = p5ReducedMotionScan();
    res['A2'] = a2.ok;
    res['A2_detail'] = 'reduced-motion: ' + a2.detail;
    log(`[PHASE5][①-A2] ${a2.ok} ${a2.detail}`);

    // ── ②-B1：各路由合计 button/input/[role=button] ≥ 3×页数 ──
    //   ★ 阈值按页数推导（原为写死的 30，对应 9 页 ≈ 3.3/页）。
    //     页面集变化时**自动跟随**，不再需要手工重算魔数。
    const B1_PER_PAGE = 3;
    let b1Sum = 0;
    const b1Detail: string[] = [];
    for (const [page, route] of P5_ROUTES) {
        await router.navigate(route);
        // 数据落地依赖后端逐页 invoke（弱项建表 ~600ms + 突发队列），固定长等待最稳：
        // 让每页数据渲染完成后一次性清点，避免样本拍在加载中骨架（0 按钮）上。
        await p5Sleep(2500);
        const n = p5Content().querySelectorAll('button, input, [role="button"]').length;
        b1Sum += n;
        b1Detail.push(`${page}=${n}`);
        log(`[PHASE5][②-B1] ${page} buttons=${n}`);
    }
    const b1 = b1Sum >= B1_PER_PAGE * P5_ROUTES.length;
    res['B1'] = b1;
    res['B1_detail'] = 'tabbable sum=' + b1Sum + ' [' + b1Detail.join(',') + ']';
    log(`[PHASE5][②-B1] sum=${b1Sum} PASS=${b1}`);

    // ── ②-B2：styles.css 含 :focus-visible 选择器 ──
    const b2 = stylesRaw.indexOf(':focus-visible') >= 0 && /:focus-visible\s*\{/.test(stylesRaw);
    res['B2'] = b2;
    res['B2_detail'] = 'focus-visible in styles.css: ' + b2;
    log(`[PHASE5][②-B2] ${b2}`);

    // ── ②-B3：Sidebar 当前路由 aria-current=page ──
    await router.navigate('#/');
    await p5Sleep(300);
    // 2026-10-20 记忆库壳下线：`#nav-vault` 已不存在 ⇒ 改取「仪表盘」与「图谱」两个顶层锚点：
    // 当前在 `#/` ⇒ 前者应为 page、后者应为 false（正好也验证了"兄弟项不会同时 active"）。
    const navDash = document.getElementById('nav-dashboard');
    const navGraph = document.getElementById('nav-graph');
    const b3 = !!navDash && navDash.getAttribute('aria-current') === 'page' &&
               !!navGraph && navGraph.getAttribute('aria-current') === 'false';
    res['B3'] = b3;
    res['B3_detail'] = `#nav-dashboard aria-current=${navDash?.getAttribute('aria-current')} / #nav-graph=${navGraph?.getAttribute('aria-current')}`;
    log(`[PHASE5][②-B3] ${b3} dash=${navDash?.getAttribute('aria-current')} graph=${navGraph?.getAttribute('aria-current')}`);

    // ── ②-B4：键盘模拟 Enter/Space 触发（抽 3 条路由）──
    //   2026-09-24 结构改造：原 5 页 → 3 条（#/weak 与 #/relations 已并入/下线）；2026-10-20 复习下线 ⇒ 2 条。
    const b4Pages: [string, string][] = [
        ['#/cards', '.knowledge-card'],
        // ★ 2026-11-16：设置页改成即时保存后，每行那个「保存」按钮整批删掉了
        //   （`.settings-row__save` 全页 0 个，见 Settings.selfTest 的 noSaveBtn 判据）。
        //   键盘可达性改成测「开关」—— 它是这一页最主要的可聚焦控件，
        //   而且 role=switch 本来就该能用键盘操作（真实用户会 Tab 到它再按空格）。
        ['#/settings', '.settings-switch[role="switch"]'],
    ];
    let b4 = true;
    const b4Detail: string[] = [];
    for (const [route, sel] of b4Pages) {
        await router.navigate(route);
        // 等目标元素渲染：卡片骨架屏（.knowledge-card.skel）未挂 keydown 监听，须等真实格出现再测；
        // 其余页数据落地即渲染（弱项索引 ~600ms），统一轮询避免样本拍在加载中 → no-el/FAIL 误报
        const targetSel = sel === '.knowledge-card' ? '.knowledge-card:not(.skel)' : sel;
        const el = await pollFor(() => p5Content().querySelector<HTMLElement>(targetSel), 300, 8000);
        if (!el) { b4 = false; b4Detail.push(route.replace('#/', '') + '=no-el'); continue; }
        el.focus();
        const focused = document.activeElement === el;
        el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
        el.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
        await p5Sleep(350);
        let activated: boolean;
        if (sel === '.knowledge-card') {
            // keydown 触发 openDetail → 面板或内联错误条出现即算通路生效；后端 get_card 有排队，轮询等结果
            let seen = false;
            for (let i = 0; i < 16 && !seen; i++) {
                seen = !!p5Content().querySelector('.detail-panel') ||
                       !!p5Content().querySelector('.cardlist-error');
                if (!seen) await p5Sleep(200);
            }
            activated = seen;
        } else if (el instanceof HTMLButtonElement) {
            activated = focused; // 原生 button 由 UA 键盘激活，selftest 断言可聚焦 + keydown 生效无抛错
        } else {
            activated = focused;
        }
        if (!activated) b4 = false;
        b4Detail.push(route.replace('#/', '') + '=' + (activated ? 'ok' : 'FAIL'));
        log(`[PHASE5][②-B4] ${route} ${sel} focus=${focused} act=${activated} actEl=${document.activeElement?.tagName}`);
        if (sel === '.knowledge-card' && p5Content().querySelector('.detail-panel')) {
            window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
            await p5Sleep(120);
        }
    }
    res['B4'] = b4;
    res['B4_detail'] = 'keyboard-trigger: ' + b4Detail.join(' | ');
    log(`[PHASE5][②-B4] PASS=${b4} [${b4Detail.join('|')}]`);

    // ── ②-B5：装饰性 svg/emoji aria-hidden 覆盖 ≥80%（在 #/ 页：sidebar + dashboard 图标共存）──
    await router.navigate('#/');
    await p5Sleep(400);
    const deco = Array.from(document.querySelectorAll<HTMLElement>('[class*="__icon"]'));
    const decoHidden = deco.filter((e) => e.getAttribute('aria-hidden') === 'true').length;
    const b5 = deco.length > 0 && decoHidden / deco.length >= 0.8;
    res['B5'] = b5;
    res['B5_detail'] = `aria-hidden 装饰=${decoHidden}/${deco.length}=${deco.length ? ((decoHidden / deco.length) * 100).toFixed(0) : 0}%`;
    log(`[PHASE5][②-B5] ${decoHidden}/${deco.length} PASS=${b5}`);

    // ── ③-C1：各路由边界态覆盖（允许 .empty/.skel/.xxx-empty/.xxx-error/settings-error）──
    let c1 = true;
    const c1Detail: string[] = [];
    for (const [page, route] of P5_ROUTES) {
        await router.navigate(route);
        let state = p5StateOf(p5Content()); // 挂载期 skel
        await p5Sleep(400); state = state || p5StateOf(p5Content());
        c1Detail.push(`${page}=${state || 'NONE'}`);
        if (!state) c1 = false;
        log(`[PHASE5][③-C1] ${page} state=${state || 'NONE'}`);
    }
    res['C1'] = c1;
    res['C1_detail'] = '三态覆盖: ' + c1Detail.join(' ');
    log(`[PHASE5][③-C1] PASS=${c1} [${c1Detail.join(',')}]`);

    // ── ③-C2：catch 块显式 UI（静态扫描源码；页面集见 p5CatchScan）──
    const c2 = p5CatchScan();
    res['C2'] = c2.ok;
    res['C2_detail'] = 'catch-block UI: ' + c2.detail;
    log(`[PHASE5][③-C2] PASS=${c2.ok} ${c2.detail}`);

    // ── ④-D1：page-load 数据集（root.dataset.pageLoadMs 合法 >0 且 <5000）──
    await router.navigate('#/'); // 末次 markPageLoad 写入 dataset
    await p5Sleep(600);
    const plv = parseFloat(document.documentElement.dataset.pageLoadMs || '');
    const d1 = plv > 0 && plv < 5000;
    res['D1'] = d1;
    res['D1_detail'] = 'pageLoadMs=' + (document.documentElement.dataset.pageLoadMs || 'missing');
    log(`[PHASE5][④-D1] pageLoadMs=${document.documentElement.dataset.pageLoadMs} PASS=${d1}`);

    // ── ④-D2：该出 page-load measure 的页都出了 ──
    //   ★ 原判据是「count ≥6」—— 写死魔数，页面集一变就**静默失真**。
    //     改为断言「新页面集里每个会打埋点的页，其 measure 都出现过」：
    //     更有意义（测的是"埋点有没有断"），且随页面集自动跟随。
    //     ★ 2026-09-24 真机自检暴露：原先我按「哪些页有 mark」列了 `learn`，
    //       但 `learn-page-load` 只在 **loadMode() 之后**产出（要**点一个学习模式**），
    //       而本自检只做路由导航 ⇒ **不该期望它**（实测 missing=[learn]）。
    //       ⇒ 改为按「本自检**实际走到**的页」列，（2026-10-20 复习模块下线，去掉她的三个埋点）。
    //       ⚠ 已知覆盖缺口：`learn-page-load` 因此**未被本自检覆盖**
    //         （要覆盖需在自检里点一次学习模式卡，属可选增强）。
    //         ★ 2026-10-22：这个缺口已**永久消失** —— 学习模式入口与产出
    //           `learn-page-load` 的 `Learn.ts` 一并删除，全项目再无该埋点。
    //           此句留作史料，别照它去找 `.vault-learn__card`。
    const EXPECTED_PAGE_LOADS = ['mainchat', 'cardlist'];
    const meas = performance.getEntriesByType('measure').filter((m) => m.name.indexOf('page-load') >= 0);
    const measNames = meas.map((m) => m.name);
    const missing = EXPECTED_PAGE_LOADS.filter((p) => !measNames.some((n) => n.indexOf(p) >= 0));
    const d2 = missing.length === 0;
    res['D2'] = d2;
    res['D2_detail'] = 'measure count=' + meas.length + ' missing=[' + missing.join(',') + '] names=[' + measNames.join(',') + ']';
    log(`[PHASE5][④-D2] measure=${meas.length} PASS=${d2}`);

    // 回填 Rust（phase5_selftest 轮询 slot 判定 11 项）——finally 兜底：异常也回填已完成判定 + _error 供定位
    } catch (e) {
        _phaseErr = errText(e);
        console.error('[PHASE5][selftest] 异常发生，回填部分结果:', e);
    } finally {
        res['_error'] = _phaseErr || 'none';
        log('[PHASE5][selftest] 回填 keys=' + JSON.stringify(Object.keys(res)) + ' error=' + res['_error']);
        void phase0Log('phase5:invoke error=' + _phaseErr);
        try { await invoke('phase5_ui_selftest_result', { payload: res }); }
        catch (e) { console.error('[PHASE5][selftest] 回填失败:', e); }
    }
}

