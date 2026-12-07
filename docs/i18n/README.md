# 翻译流水线（i18n P2）

四个脚本 + 两份数据。**顺序不能乱**：抽取是机械的（可 review 可回滚），翻译是语义的（错了只能靠人发现），混着做会让 diff 里分不清哪句是原文哪句是译文（方案 §7.3）。

```
① node tools/i18n_extract.mjs          抽字面量 → docs/i18n/backlog.md（只读，不改源码）
        ↓ 人 review「抽对了没」
② node tools/i18n_mt_prompt.mjs        产机翻 prompt（带术语表 + 约束）
        ↓ 贴给模型 → 得到 {"key": "译文"} 的 JSON
③ node tools/i18n_apply.mjs            写回 src/app/i18n/<lang>.ts
        ↓
④ node tools/i18n_quality.mjs --check  门禁（CI 里也跑这一条）
```

## 命令速查

| 我要做什么 | 命令 |
|---|---|
| 看还差多少 | `pnpm i18n:missing` |
| 看某个文件还剩哪些中文 | `node tools/i18n_extract.mjs --file app/pages/Settings.ts` |
| 重新生成待翻清单 | `pnpm i18n:extract` |
| 出德语机翻 prompt（只缺的） | `node tools/i18n_mt_prompt.mjs --chain de --limit 40` |
| 出全量重翻 prompt | `node tools/i18n_mt_prompt.mjs --chain en --all` |
| 回写译文（不覆盖已有） | `node tools/i18n_apply.mjs --chain de --in docs/i18n/batch/de-001.json` |
| 回写前先看会改什么 | 上面那条加 `--dry` |
| 只重翻三条指定 key | `node tools/i18n_mt_prompt.mjs --chain ja --keys nav.graph,topbar.panel` |
| 量固定尺寸窗口装不装得下 | `pnpm i18n:layout` |
| 体检 8 份 README | `pnpm audit:readme` |

## 门禁分工

| 脚本 | 管什么 | 抓不到就怎样 |
|---|---|---|
| `audit_i18n_keys.mjs` | **结构**：key 齐不齐、有没有引用不存在的 key、占位符跨语种一致 | 界面出现 `nav.setting`、德语界面冒一句中文 |
| `i18n_quality.mjs` | **内容**：残留中文、固定尺寸窗口超宽、复数缺类、术语漂移、空值 | 编译过、测试过、CI 全绿，界面上是 bug |
| `i18n_measure_layout.mjs` | **排版**：把 4 个入口塞进 `tauri.conf.json` 里的真实尺寸跑一遍 | `kmp-ballmenu` 里文字被 `overflow:hidden` 直接裁掉 |
| `audit_readme_locales.mjs` | **门口**：8 份 README 的切换器完整性、内部锚点、跨语种结构对齐 | 从德语页回不到法语页；某语种少翻一整节没人发现 |

前三个管**应用界面**，最后一个管**仓库门口** —— README 是还没装软件的人唯一能读的东西，它坏掉不会让任何测试变红，所以得单独盯。

`i18n_quality.mjs` 里的两条判据是**踩过才写对的**，改它们之前先看文件里那段注释：

- **日语豁免"残留中文"** —— 日文正文用汉字是正常书写，`設定`/`学習者` 是正确译文。第一版没豁免，485 条问题里 480 条是日语误报。
- **长度不拿中文当基准** —— 中文本来就短，`设置`（2 字）对 `Einstellungen`（13 字母），按倍数比得出的全是噪声。改成「固定尺寸窗口用绝对宽度预算 + 其余以 en 为锚」。

同一条豁免在 `i18n_mt_prompt.mjs --missing` 里也要有，因为那里判的是**另一件事**：
「译文与中文逐字相同 ⇒ 疑似漏翻」。日语里 `保存`/`要点`/`回答`/`支持`/`小·中·大`/`空`/`日`/`年`
本来就是这么写的，不豁免会报 26 条全假。**两道门禁判同一类误报时，豁免必须一起改** ——
只改一处，另一处就会每周提醒你一次"日语还没翻完"。

`i18n_measure_layout.mjs` 为什么不能靠 `i18n_quality.mjs` 的长度预算代替：预算只能看**单条文案**，
而截断是**整行**发生的。`kmp-ballmenu` 的一行是 `15px 图标 + 8px 间距 + 文字 + 右对齐的 Alt+Space`，
文字只有 95px —— 这个数取决于 fonts、图标、gap，写死进预算里第二天就错。
所以它真的用 Chrome headless 渲染、真的比 `scrollWidth > clientWidth`。
`--force-device-scale-factor=1` 是必须的：不指定时在高 DPI 机器上量出来的是缩放后的值。

## 分阶段

- P1 已完成：外壳 + 8 份字典 + 两道门禁。
- P2 已完成：上面这套工具链。
- P3 已完成：`i18n_extract.mjs` 报 0 条 —— 全仓源码与 4 个 HTML 入口的字面量已全部走字典（峰值 1346 条 / 52 文件）。
- P4 已完成：后端错误 code 化（`src-tauri/src/errs.rs` + `errText()`）、托盘与窗口标题（`src-tauri/src/ui_text.rs`）、日期/排序/千分位走 `Intl`。
- P5 已完成：布局实测 24 组 0 溢出。

`backlog.md` 是**生成物**，别手改，重跑 `pnpm i18n:extract` 即可。
现在它应该是空的 —— 空了不代表可以删，它是「下次有人往源码里塞中文」的那张网。

## 为什么 ② 抽出来单独一步

如果"让 AI 翻"是在聊天框里贴一段中文，那三件事就没人答得上：上次用的哪版术语表、同一批 key 换模型后风格为什么漂了、这句德文是按什么规则翻的。把 prompt 变成脚本输出，这三个问题一起消失，而且**术语表和约束是重跑一遍就生效的**（不用去翻历史对话）。

## 为什么 ③ 默认不覆盖

`i18n_mt_prompt.mjs --all` 敢全量出，`i18n_apply.mjs` 默认不覆盖已有译文——**两者不对称是故意的**。重新机翻一条人工复核过的句子，等于静默删掉一次人工工作，而且不报错，下次发现是在用户截图里。

## 目录里那些 `batch-*.json` 是什么

53 个，共约 420 KB。它们是 ② 那一步的**输入**，不是产物：每份记着「哪个源码文件、哪一条中文字面量、分配了什么 key、对应的 zh 真值」。

现在**不可再生**了 —— `i18n_gen_batch.mjs` 靠扫源码里的中文字面量来建表，而 P3 之后源码里已经没有中文字面量了，重跑只会得到空文件。所以它们留在这里唯一的作用是：将来要复核某句译文「当初是从哪句中文来的」，能翻到出处。

`i18n_apply.mjs` 的回写格式（`docs/i18n/batch/<lang>-001.json`）是另一套，那一层是真正的中间产物、用完即弃，没有入库。两者名字像但别混。

## 为什么以英文为中转

`zh-CN → en` 一步，`en → ja/ko/th/de/es/fr` 六步。不是英文更好，是训练数据里中文↔小语种的对齐远少于英文↔小语种，**直翻明显更差**（`docs/i18n/glossary.md` 原则②）。所以 `i18n_mt_prompt.mjs --chain de` 取的源文本是 `en.ts` 而不是 `zh-CN.ts`。
