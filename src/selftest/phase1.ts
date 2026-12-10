// 「Phase1 主流程自检」—— 由 main.ts 拆出（审计整改台账 97-I）。
// 拆分方式：**按行切片**，代码未重写；接线收在 selftest/index.ts。

import { errText, t } from "../app/locale";
import { invoke } from "@tauri-apps/api/core";
import { Router } from "../app/components/Router";
import { sleep, pollFor } from "./util";
import { log as devLog } from "../app/log";

// ── 自检探针用到的最小结构（台账 8.3 #25：把 `any` 换成"只声明真正读到的字段"）──
//
// 为什么要这么做而不是继续用 `any`：`any` 会让**读取一个不存在的字段**也算合法，
// 而自检恰恰是"校验字段值对不对"的地方 —— 用 `any` 等于把探针本身变成不可检查的。
// 只声明读到的字段，既保留了"后端多给字段也无所谓"的宽松，又能让拼错字段名当场报错。
type CardProbe = { title?: string };
type RecallProbe = { hits: unknown[] };

// ─────────────────────────────────────────────────────────────
// Phase 2/3 UI 自检（⑤⑥⑦⑧ 前端回填）
//  ⑤ 主对话首页空态在位（2026-10-21 起取代仪表盘统计卡 + 流水线：两者页面已删除）
//  ⑥ 卡片列表卡数 = list_cards N
//  ⑦ 详情面板 Esc 关闭（hash 保持）
//  ⑧ 召回搜索 query_recall 真触发（真命中 + 无匹配两态）
// ─────────────────────────────────────────────────────────────
export async function runPhase1UiSelfTest(router: Router) {
    const result: Record<string, unknown> = {};
    const log = (s: string) => devLog(`[phase1:selftest] ${s}`);

    try {
        // ── ⑤ 主对话首页：切到 #/ 断言空态骨架在位（2026-10-21 起取代仪表盘）──
        //
        // ★ 为什么整条换掉而不是改改数字：原 ⑤ 的两半 **被测对象都被删了** ——
        //   · 「5 张 StatCard 与 get_stats 对齐」→ 统计卡随 Dashboard.ts 删除；
        //   · 「Pipeline 步骤切换」→ `advancePipeline()` 是 Dashboard 的实例方法，页面没了它就不存在。
        //   保留任何一半都会变成"永远红"（假失败）或"改成恒真"（假绿），两者都不接受。
        //   ⇒ 换成**同类但不依赖被删页面**的正向断言：首页该有的三样东西真的在 DOM 里。
        //     它能红：MainChat.ts 若没渲染（或路由没接上），下面任一选择器就取不到。
        await router.navigate('#/');
        await sleep(800); // 等 Router 建实例 + 首帧渲染（本页无网络请求，无需更长）
        const dashRoot = document.getElementById('app-content');
        const mcGreet = dashRoot?.querySelector('.mainchat-greet') ?? null;
        const mcComposer = dashRoot?.querySelector('.mainchat-composer') ?? null;
        const mcInput = dashRoot?.querySelector('.mainchat-input') as HTMLTextAreaElement | null;
        const mcSamples = dashRoot?.querySelectorAll('.mainchat-sample').length ?? 0;
        // 输入框必须**可输入且当前为空**（空态就是空态，不能预填内容冒充示例）
        const mcInputClean = !!mcInput && !mcInput.disabled && mcInput.value === '';
        const mainchat5 = !!mcGreet && !!mcComposer && mcSamples >= 2 && mcInputClean;
        result.mainchat5 = mainchat5;
        result.mainchat_samples = mcSamples;
        log(`⑤ mainchat5=${mainchat5} greet=${!!mcGreet} composer=${!!mcComposer} samples=${mcSamples} inputClean=${mcInputClean}`);

        // ── ⑥ 卡片列表：切到卡片模块（#/cards）自检栅格数 = list_cards N ──
        //    （2026-10-20 记忆库壳下线：原「学习」Tab 升为顶层 `#/cards`）
        //
        // ★ 2026-09-27 修正一处**时序写死的断言**（隔离单跑时 2/2 恒红）：
        //   原判据是 `navigate → sleep(300) → 数卡片`。但学习 Tab 的 CardList 必须等
        //   `list_cards` **读完 526 个 md 文件**才会 `renderGrid()`，300ms 远不够
        //   ⇒ `cardlist=0` 而 `fs=526`（紧接的第 ⑦ 项立刻就能找到卡片，正说明只是"还没画完"）。
        //   这是"断言写死了会变的量"（耗时随机器负载 / 库大小 / 索引冷暖变）——
        //   与第 41 轮那条过期计数断言同族。之所以早先"偶尔绿"，是因为同一进程里
        //   先跑过别的 phase、`card_index` 已是热缓存；**隔离单跑**必然冷。
        //   ⇒ 改为**轮询等 DOM 落地**（上限 8s），判据本身（数 == list_cards 长度 且 >0）不变；
        //     若始终不落地，循环超时后仍按原判据报红 —— 断言依然可红（铁律①）。
        await router.navigate('#/cards');
        const cardsEl = document.getElementById('app-content');
 // ★ 2026-11-19（「默认显示所有卡片包括点读卡」）：**必须传
        //   `includeStudy: true`**。卡片页的 `load()` 现在恒拉全量，若这里仍用默认
        //   （= false，后端不返回点读卡），两边口径就差一个点读卡数 ⇒ 这条断言会
        //   报"栅格数 ≠ list_cards 长度"的假红，看起来像卡片页坏了。
        //   ⚠ 判据本身（数 == list_cards 长度 且 >0）不变，仍可红。
        const listCards = await invoke<CardProbe[]>('list_cards', { includeStudy: true }).catch(
            () => []
        );
        // `:not(.skel)`：CardList 的骨架是 `.knowledge-card skel`，与真实项共用类名
        // —— 不过滤就可能拿"6 个骨架 == 6 张卡"凑出 cardlist_ok=true（Cycle 32）。
        const countCards = (): number =>
            cardsEl?.querySelectorAll('.knowledge-card:not(.skel)').length ?? 0;
        const gridDeadline = Date.now() + 8000;
        let cardCount = countCards();
        while (!(cardCount > 0 && cardCount === listCards.length) && Date.now() < gridDeadline) {
            await sleep(200);
            cardCount = countCards();
        }
        const cardlist_ok = cardCount === listCards.length && cardCount > 0;
        result.cardlist_count = cardCount;
        result.cardlist_ok = cardlist_ok;
        log(`⑥ cardlist cardCount=${cardCount} fs=${listCards.length} ok=${cardlist_ok}`);

        // ── ⑦ 详情面板：点第一张卡 → 面板出现 → Esc 关闭 → DOM 消失且 hash=#/cards ──
        const firstCard = cardsEl?.querySelector<HTMLElement>('.knowledge-card:not(.skel)');
        let selected: string | null = null;
        let detail_esc_closed = false;
        if (firstCard) {
            (firstCard as HTMLElement).click();
            await sleep(250); // 等 get_card 异步 + 渲染
            const panel = cardsEl?.querySelector('.detail-panel');
            selected = panel?.getAttribute('data-name') ?? null;
            result.selected_card = selected;
            const fmRows = cardsEl?.querySelectorAll('.detail-panel .fm-row').length ?? 0;
            result.detail_fm_rows = fmRows;
            window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
            await sleep(80);
            detail_esc_closed = !cardsEl?.querySelector('.detail-panel') &&
                                window.location.hash === '#/cards';
            log(`⑦ detail panel→esc: selected=${selected} fmRows=${fmRows} esc_closed=${detail_esc_closed}`);
        }
        result.detail_esc_closed = detail_esc_closed;

        // ── ⑧ 检索：2026-09-24 结构改造后检索为**常驻搜索栏**（不再是独立页）。
        //    改测搜索栏本体：输入 → 结果面板出现 → 点结果开卡片详情。
        //
        // ★ 2026-10-21：不再切回 `#/` —— 主对话页已按拍板**隐藏搜索栏**
        //   （首页有自己的输入框，两条输入框叠在一起会分不清该在哪个里打字）。
        //
        // ★ 2026-11-13：也不再用 `#/cards` —— 卡片页按用户反馈**隐藏了这条跨库检索栏**
        //   （卡片页工具栏里已有一条"在本页筛选"的搜索框，两个搜索框叠着分不清）。
        //   改用 `#/graph`：图谱页保留这条栏，检索行为与原来完全一致。
        await router.navigate('#/graph');
        await sleep(300);
        // ⚠ 2026-09-24：搜索栏**不在 `#app-content` 内** —— 它是 app-content 的**兄弟节点**
        //   （挂在 `.app-main` 下、内容之上）。故这里按 id 直取全局。
        const recallInput = document.getElementById('kmp-searchbar-input') as HTMLInputElement | null;
        let recall_ok = false;
        let recall_nomatch = false;
        let recall_hits = 0;
        let recall_query = '';
        const recall_degraded = '';

        // recall 命中的是 card_dedup.json 注册表（非 Vault 文件名）。探测一个确实命中注册表
        // 的真实词：把最可能命中的候选（注册表常见 title + 真实卡 title）放前，命中即 break，
        // 避免对多个候选各触发一次慢嵌入而拖垮整个前端自检（bge-m3 冷启动数秒/次）。
        // ★ 2026-11-19：同样要 `includeStudy: true` —— 取候选词用的是"卡片区里会出现的
        //   那些卡"，口径必须和卡片页一致（否则点读卡的标题永远选不到）。
        const realCards = await invoke<CardProbe[]>('list_cards', { includeStudy: true }).catch(
            () => []
        );
        const candidates: string[] = ['Rust', 'useEffect', '依赖'];
        for (const c of realCards) {
            const t = (c?.title ?? '').toString();
            if (t && !candidates.includes(t)) candidates.push(t);
        }
        candidates.push('React', '删除'); // 兜底常见词
        let chosen = '';
        for (const cand of candidates) {
            try {
                const probe = await invoke<RecallProbe>( 'query_recall', {
                    evidence: cand,
                    verdict: '',
                    ts: Math.floor(Date.now() / 1000),
                    windowLabel: null,
                });
                if (probe.hits.length > 0) { chosen = cand; break; }
            } catch { /* 单候选失败忽略，继续探测 */ }
        }

        if (recallInput) {
            if (chosen) {
                // ① 真命中：设置命中词并触发 input → 防抖 300ms + query_recall 嵌入（冷启动数秒，轮询等结果）
                recall_query = chosen;
                recallInput.value = chosen;
                recallInput.dispatchEvent(new Event('input', { bubbles: true }));
                const hitEls = await pollFor(() =>
                    document.getElementById('kmp-searchbar')?.querySelectorAll('.searchbar__item').length ?? 0, 300, 20000);
                recall_hits = hitEls;
                const hasHit = hitEls > 0;

                // ② 无匹配：输入**必然零命中**的串，轮询等显式空态
                //
                // ★ 探测串必须是**纯 ASCII 无意义串**，不能用中文（Cycle 29 修正）。
                //   后端分词 tokenize（recall.rs:114）对中文取**相邻二字**，
                //   匹配是"任一 token 出现在卡文本中即命中"的**松 OR**。
                //   于是像 `不存在` 会被拆成 不存 / 存在 —— 而"存在"是近乎通用的中文二字词，
                //   几乎必然命中某张卡（实测：夹具卡 2 的 verdict 就含"存在"）
                //   → 空态永不出现 → 这条断言**恒假**。
                //   而断言本身的意图（"无命中 → 应显示显式空态"）是对的，
                //   错的是"用中文串当无命中样本"这个前提 —— 换 ASCII 无意义串后，
                //   断言**变严格**（仍要求空态出现），不是放宽。
                recallInput.value = 'zzq-nonexistent-token-zzq';
                recallInput.dispatchEvent(new Event('input', { bubbles: true }));
                const emptyEl = await pollFor(() =>
                    document.getElementById('kmp-searchbar')?.querySelector('.searchbar__empty'), 300, 20000);
                // ⚠ 文案改了：原独立页是精确的 `无匹配卡片`，搜索栏为了给出上下文
                //   渲染成 `无匹配卡片：<查询串>` ⇒ 用**前缀**匹配（仍要求以它开头，不放宽到 contains）。
                //
                // ⚠ 2026-12-07 · i18n：前缀改成**从字典取**，不再写中文字面量 ——
                //   英文界面下空态是 `No matching cards: zzq-…`，
                //   拿 `startsWith('无匹配卡片')` 判会**恒 false**（假红）。
                //   仍走"整句 = `t(key, {q})` 逐字相等"的**最强**判法：
                //   空态结构（`无匹配卡片：<q>`）与查询串回显一起被钉住，
                //   比原来的前缀匹配更严 —— 换成 contains 才是放宽。
                const emptyExpected = t('searchbar.empty', { q: recallInput.value.trim() });
                recall_nomatch = !!(emptyEl && (emptyEl.textContent ?? '') === emptyExpected);
                result.recall_nomatch_expected = emptyExpected;

                recall_ok = hasHit && recall_nomatch;
            }
            log(`⑧ recall query=${chosen} hits=${recall_hits} nomatch=${recall_nomatch} ok=${recall_ok}`);
        }
        result.recall_query = recall_query;
        result.recall_hits = recall_hits;
        result.recall_ok = recall_ok;
        result.recall_nomatch = recall_nomatch;
        result.recall_nomatch_checked = recall_nomatch;
        result.recall_degraded = recall_degraded;

        // ── ⑨ 图谱页顶栏：功能键与搜索框同一行 / 搜索框收窄 / 画布顶上不压任何常驻行 ──
        //
 // ★ 2026-11-19（原话：「将图谱区的功能键按钮与搜索框放在同一行，
        //   搜索框不需要这么长，其他关于连线数量的字全部删去」；
        //   随后 m08103「我不想要这一部分」→ m08156「可以有，但是不要占这么多空间」
        //   → m08157「a」定案：**平时完全不要那一行**，只有临时话要说时才在画布左上角浮出）。
        //   这一条专测那几件事**同时成立**，缺一条都红：
        //     ① 按钮真的挂在搜索栏里（不是"看着像同一行"——两个独立横带叠上去也能视觉对齐）；
        //     ② 按钮中心线与搜索输入框中心线差 ≤2px（真同一行，不是上下两行）；
        //     ③ 搜索框被收窄（宽度 ≤360px，原来是最宽 560px）；
        //     ④ 图谱页里**不再有常驻统计行**（`.vault-graph__stat` 一个都不该存在）；
        //     ⑤ 画布顶端紧贴图谱容器顶（缝 ≤1px）—— 这条才是"那 54px 真的还回来了"
        //        的度量：没有 ④ 的常驻行、也没有 12px 的兄弟间距；
        //     ⑥ 空闲时左上角那条临时提示是**藏着的**（不然等于换个地方又常驻一行）；
        //     ⑦ 离开图谱页后搜索栏不留残骸（按钮摘掉、收窄还原）—— "谁开的谁关"。
        //   ⚠ ⑦ 必须在**真的切走**之后再量，只在图谱页里量等于没测。
        const gBar = document.getElementById('kmp-searchbar');
        const gSlot = document.getElementById('kmp-searchbar-actions');
        const gInput = document.getElementById('kmp-searchbar-input');
        const gRect = (el: Element | null): DOMRect | null =>
            el ? (el as HTMLElement).getBoundingClientRect() : null;
        // ① 按钮在搜索栏里（且是挂在插槽内的，不是散落）
        const gBtns = gSlot ? gSlot.querySelectorAll('button').length : 0;
        const gInBar = !!gBar && !!gSlot && gBtns >= 4;
        // ② 同一行：按钮组中心 y 与输入框中心 y 的差
        const grp = gSlot ? gSlot.querySelector<HTMLElement>('.vault-graph__actions') : null;
        const gr = gRect(grp);
        const ir = gRect(gInput);
        const gRowDy = gr && ir ? Math.round((gr.top + gr.height / 2) - (ir.top + ir.height / 2)) : -1;
        const gSameRow = gRowDy >= 0 && Math.abs(gRowDy) <= 2;
        // ③ 搜索框收窄
        const gInputW = ir ? Math.round(ir.width) : -1;
        const gCompact = gInputW > 0 && gInputW <= 360;
        // ④⑤⑥ 画布顶上不压东西
        //
        // ⚠ 必须先等图谱**真的画出来**再量：还没加载时页面上连画布都没有，
        //   "没有统计行"当然成立 —— 那样这几条断言就是"因为还没画所以通过"，等于没测。
        //   判据是画布里出现了 canvas（`renderGraph()` 落地）。
        await pollFor(() => !!document.querySelector('.vault-graph__content canvas'), 200, 15000);
        const gWrap = document.querySelector('.vault-graph');
        const gContent = document.querySelector('.vault-graph__content');
        const wr = gRect(gWrap);
        const cr = gRect(gContent);
        // ④ 常驻统计行彻底没了（连元素都不该存在，不是"有但空着"）
        const gNoStatRow = document.querySelector('.vault-graph__stat') === null;
        // ⑤ 画布顶 = 容器顶（扣掉容器自己的上内距后应当是 0）
        const gCanvasGap = wr && cr ? Math.round(cr.top - wr.top) : -1;
        const gFlush = gCanvasGap >= 0 && gCanvasGap <= 1;
        // ⑥ 空闲时那条临时提示藏着（有元素但 `hidden` 才对；没有元素也算藏着）
        const gToast = document.querySelector<HTMLElement>('.vault-graph__toast');
        const gToastIdle = !gToast || gToast.hidden === true;
        const graphTopBar = gInBar && gSameRow && gCompact && gNoStatRow && gFlush && gToastIdle;

        // ⑦ 切走后不留残骸：搜索栏在别的页面是隐藏的，这里切到设置页（轻页，加载快）再量。
        //   ⚠ 不用 `#/cards`：那一页要读完整个卡片库才渲染，会把本段拖成十几秒。
        await router.navigate('#/settings');
        await sleep(400);
        const aBar = document.getElementById('kmp-searchbar');
        const aSlotBtns = document.getElementById('kmp-searchbar-actions')?.querySelectorAll('button').length ?? -1;
        const gResidueFree = aSlotBtns === 0 && !!aBar && !aBar.classList.contains('search-bar--compact');
        const graphCleanup = gResidueFree;

        result.graph_topbar = graphTopBar;
        result.graph_topbar_detail =
            `inBar=${gInBar}(btns=${gBtns}) sameRow=${gSameRow}(dy=${gRowDy}) compact=${gCompact}(w=${gInputW}) ` +
            `noStatRow=${gNoStatRow} flush=${gFlush}(gap=${gCanvasGap}px) toastIdle=${gToastIdle}`;
        result.graph_cleanup = graphCleanup;
        result.graph_cleanup_detail = `afterLeave slotBtns=${aSlotBtns} compactClass=${aBar?.classList.contains('search-bar--compact') ?? 'no-bar'}`;
        log(`⑨ graph_topbar=${graphTopBar} ${result.graph_topbar_detail}`);
        log(`⑨ graph_cleanup=${graphCleanup} ${result.graph_cleanup_detail}`);

        // ── ⑩ 卡片区分类：五格文字逐字 + 逐格点数真的对得上 + 「全部」含点读卡 ──
        //
 // ★ 2026-11-19（原话：「在卡片区的这些分类改一下：全部、圈选卡、
        //   关系卡（这个就是现在的桥卡，改一个名字）、点读卡。默认显示所有卡片包括点读卡，
        //   只有用户点击其他类别才会单独显示那个类别的卡」；
        //   m08617 补两条：「1、加第五个，名词卡（也就是术语卡）2、不要7日新增了」）。
        //
        //   这一条专门防四类"看着对、其实错"：
        //     ① 文字对不对 —— 逐字比对，防止「桥卡」漏改、防止「术语」「名词」混着用；
        //     ② 顺序对不对 —— master 报的顺序就是用户认地方的顺序，乱序也算错；
        //     ③ **每格的数字是不是真的那一类** —— 光看文字对不够：全部写 59、圈选卡也写 59
        //        这种（matchesFilter 全 return true）文字全对但功能是坏的。所以把每一格的
        //        数字和后端按 origin 现算的期望值一个个比；
        //     ④ 五格**互斥、不重不漏** —— 「全部」张数 == 其余四格之和；
        //     ⑤ 「全部」里**真的含点读卡** —— 这条是 m08530 的核心诉求，也是最容易漏的：
        //        文字改了、格子也在，但后端还按 include_study=false 给数据 ⇒ 点读卡永远
        //        不在「全部」里，界面上看不出来。验法见下方 ⑤ 的注释（用后端契约，
        //        而不是"库里恰好有几张"，后者在隔离样例库上是永远红的假失败）。
        //   ⚠ 另外还断"没有第 6 格"（「含点读卡」那个开关必须真的没了，不是藏起来）。
        await router.navigate('#/cards');
        const chipDeadline = Date.now() + 8000;
        // ⚠ 必须排除第二行（语言子分类）—— 它也是 `.filter-chip`，只是挂在
        //   `.card-toolbar__chips--sub` 上。`hidden` 不影响 `querySelectorAll` 命中，
        //   不排除的话这里会数到 9 个，① ② ⑥ 全部假红。
        const chipEls = (): HTMLElement[] =>
            Array.from(
                document.querySelectorAll<HTMLElement>(
                    '#app-content .filter-chips:not(.card-toolbar__chips--sub) .filter-chip'
                )
            );
        while (chipEls().length === 0 && Date.now() < chipDeadline) await sleep(200);
        const chips = chipEls();
        const chipTexts = chips.map((el) => (el.textContent ?? '').trim());
        // ① 逐字 + ② 顺序：「全部 59」这种，标签与数字之间是一个空格
        //   ⛔ 期望值必须从字典取（与 `CardList.ts` 的 `filterLabel()` 同一批 key），
        //      绝不能写死中文 —— 写死之后英文界面下这条判据会假红，
        //      而假红比漏测更糟：下一个人会直接把它注释掉。
        //   顺序是 master 报的认知顺序，与 `FILTER_KEYS` 一致。
        const wantLabels = [
            t('cardlist.FILTER_LABEL.01'),
            t('cardlist.FILTER_LABEL.02'),
            t('cardlist.FILTER_LABEL.03'),
            t('cardlist.FILTER_LABEL.04'),
            t('cardlist.FILTER_LABEL.05'),
        ];
        const chipLabels = chipTexts.map((t) => t.replace(/\s+\d+$/, ''));
        const chipNums = chipTexts.map((t) => {
            const m = /\s(\d+)$/.exec(t);
            return m ? Number(m[1]) : -1;
        });
        const cLabelsOk = chipLabels.length === wantLabels.length &&
            wantLabels.every((w, i) => chipLabels[i] === w);
        // ③ 每格数字 == 后端按 origin 现算的期望值
        //    （这里用同一份 includeStudy:true 的数据自己数，不依赖被删掉的旧统计命令）
        const allCards = await invoke<{ origin?: string }[]>('list_cards', {
            includeStudy: true,
            includeLang: true,
        }).catch(() => []);
        const cntOf = (pred: (o: string) => boolean): number =>
            allCards.filter((c) => pred(String(c?.origin ?? '').trim().toLowerCase())).length;
        // 桶与 `CardList.ts` 的 `matchesFilter()` 逐字一致：
        //   concept = 空 / capture / term（2026-12-10 合并项），其余精确比。
        const wantNums = [
            allCards.length,
            cntOf((o) => o === '' || o === 'capture' || o === 'term'),
            cntOf((o) => o === 'bridge'),
            cntOf((o) => o === 'study'),
            cntOf((o) => o === 'lang'),
        ];
        const cNumsOk = chipNums.length === wantNums.length &&
            wantNums.every((w, i) => chipNums[i] === w);
        // ④ 五格**互斥、不重不漏**：「全部」张数 == 其余四格之和。
        //   这条是**恒可测**的（不需要库里有任何一类卡），而且正好抓两种真病：
        //     · `matchesFilter` 每格都 `return true` ⇒ 四格之和远超「全部」；
        //     · 某一类被漏掉（比如 term 忘了加分支）⇒ 之和少于「全部」。
        const cPartitionOk =
            wantNums[0] === wantNums[1] + wantNums[2] + wantNums[3] + wantNums[4];
        // ⑤ 「全部」真的含点读卡 —— 用**后端契约**验，而不是"库里恰好有几张"：
        //   同一次自检里再拉一遍 `includeStudy: false`，两次数量的差必须**正好等于**
        //   点读卡的张数。这样写有两个好处：
        //     · 库里有 0 张点读卡时它退化成 0 == 0（不会假红）—— 自检用的隔离样例库里
        //       就没有点读卡，把"必须 >0"写死会变成永远红的假失败；
        //     · 库里有 N 张点读卡时它是**真的验**：如果前端哪天又把 `includeStudy`
        //       传回 false（这正是 m08530 要修的病），两次数量差就是 0 而点读卡数是 N，
        //       这条立刻红。
        //   ⚠ 前提是 `include_study` 只影响点读卡、不影响别的类（后端 `is_study_origin`
        //     的唯一判据就是 origin==study），这个前提由后端单测守着。
        //   ⚠ 两次调用都要 `includeLang: true`，否则语言卡也被差掉，差值不等于点读卡数。
        const noStudyCards = await invoke<unknown[]>('list_cards', {
            includeStudy: false,
            includeLang: true,
        }).catch(() => null);
        const cStudyContract =
            Array.isArray(noStudyCards) &&
            allCards.length - noStudyCards.length === wantNums[3];
        // ⑥ 没有第 6 格（「含点读卡」开关真的删了，不是隐藏）
        const cNoExtraChip = chips.length === 5;
        const cardChips = cLabelsOk && cNumsOk && cPartitionOk && cStudyContract && cNoExtraChip;
        result.card_chips = cardChips;
        result.card_chips_detail =
            `labels=${JSON.stringify(chipLabels)} nums=${JSON.stringify(chipNums)}` +
            ` wantNums=${JSON.stringify(wantNums)} labelsOk=${cLabelsOk} numsOk=${cNumsOk}` +
            ` partitionOk=${cPartitionOk} studyContract=${cStudyContract}` +
            `(with=${allCards.length},without=${Array.isArray(noStudyCards) ? noStudyCards.length : 'null'},study=${wantNums[3]})` +
            ` noExtraChip=${cNoExtraChip}(n=${chips.length})`;
        log(`⑩ card_chips=${cardChips} ${result.card_chips_detail}`);

        // 回填到 Rust（phase1_selftest 轮询该 slot 判定 ⑤-⑩）
        await invoke('phase1_ui_selftest_result', { payload: result });
        log('回填完成 ' + JSON.stringify(result));
    } catch (e) {
        console.error('[phase1:selftest] 失败:', e);
        result.error = errText(e);
        result.mainchat5 = false;
        result.cardlist_ok = false;
        result.detail_esc_closed = false;
        result.recall_ok = false;
        // ★ 2026-11-19：⑨ 的两条也要显式置 false —— 不写的话异常路径下这两个键
        //   根本不存在，Rust 侧 `okv()` 取不到会当 false 处理（结果是对的），
        //   但 detail 里会留下空白，排查时分不清"没跑到"还是"跑到一半炸了"。
        result.graph_topbar = false;
        result.graph_cleanup = false;
        result.graph_topbar_detail = `异常中断：${errText(e)}`;
        result.graph_cleanup_detail = `异常中断：${errText(e)}`;
        // ⑩ 同理。
        result.card_chips = false;
        result.card_chips_detail = `异常中断：${errText(e)}`;
        await invoke('phase1_ui_selftest_result', { payload: result }).catch(() => {});
    }
}

