// 简体中文文案 —— **唯一真源**（msgid = 中文）。
//
// ── 为什么中文这一份是「真源」而不是「八份之一」──────────────────────────
// 三条理由，都写在 `docs/design/i18n-多语种方案.md` §6.3 里：
//   ① 现有代码里已经是中文，把文案**逐字抄进来**、只换 key，
//      每个 PR 的 diff 就只有「抽出来」没有「改写」，review 成本最低；
//   ② `t()` 的回落链是 当前语种 → 本文件 → key，所以这份**必须全量**，
//      缺一条就意味着那个 key 会在界面上露脸；
//   ③ 译文出错时，对照物是这一份，不是英语。
//
// ── 纪律 ─────────────────────────────────────────────────────────────
// · **value 必须逐字等于原来代码里的那句中文**（含标点、含省略号 `…`）。
//   改写文案是另一件事，别夹在抽取里做，否则 diff 里就看不出哪句被改了。
// · **key 用扁平点号**，不嵌套：`grep 'nav.graph'` 能直接命中，
//   门禁脚本也不用递归。层级靠命名（`<区域>.<元素>[.<变体>]`）。
// · **占位符用 `{name}`**，不用 `${}`。德语动词后置、法语形容词后置，
//   拼接式译文没地方调语序。
// · 复数只在 en / de / es / fr 需要（`_one` / `_other` 后缀）；
//   zh / ja / ko / th 的 CLDR 只有 `other`，直接写不带后缀的 key。
//   本文件因此**不写** `_one` / `_other`。

const zhCN = {
  // ── 侧栏 / 路由（外壳）────────────────────────────────────────────
  'nav.mainchat': '主对话',
  'nav.graph': '图谱',
  'nav.cards': '卡片',
  'nav.study': '学习区',
  'nav.settings': '设置',
  /** `#/study/read` 不在导航里（阅读页的子路由），但顶栏标题要用它。 */
  'nav.read': '阅读',
  /** 路由表里查不到时的兜底标题（`Router.PAGE_NAMES` / `TopBar.UNKNOWN_TITLE` 共用）。 */
  'nav.unknown': '未知页面',
  /** 已下线路由的占位后缀，拼在页面名后面。 */
  'router.placeholderSuffix': ' · 该路由已下线（结构改造 2026-09-24）',

  // ── 侧栏静态文案（Sidebar）────────────────────────────────────────
  'sidebar.navAria': '主导航',
  'sidebar.brandSubtitle': '知识记忆伙伴',
  'sidebar.toggle': '折叠/展开侧栏',
  'sidebar.toggleTitle': '折叠 / 展开侧栏',
  'sidebar.sectionMain': '主导航',
  'sidebar.sectionSystem': '系统',
  'sidebar.learner': '学习者',

  // ── 顶栏（TopBar）──────────────────────────────────────────────────
  'topbar.badge.armed': '圈选就绪',
  'topbar.badge.disarmed': '空闲',
  /** Android：真实的圈选入口是「点悬浮球」，不是全局热键。 */
  'topbar.badge.android': '点悬浮球圈选',
  'topbar.badge.androidDesc':
    '点一下屏幕上的悬浮球即可圈选；长按悬浮球打开会话小窗（平板上没有全局热键）',
  'topbar.badgeTitle.hold': '长按 {key} 即可圈选屏幕内容',
  'topbar.badgeTitle.press': '按 {key} 激活圈选（当前不会响应长按）',
  'topbar.recording': '按下组合键…',
  'topbar.recordingTip':
    '正在录屏选快捷键：按下含 Ctrl / Alt / Shift / Win 的组合键；按 Esc 取消',
  'topbar.hotkeyTip': '圈选快捷键：{key}。点击可当场改成别的组合键（也可以去设置页改）',
  'topbar.recordingAria': '正在录制圈选快捷键',
  'topbar.hotkeyAria': '圈选快捷键 {key}，点击修改',
  'topbar.gridView': '网格视图',
  'topbar.listView': '列表视图',
  'topbar.panel': '会话面板',
  'topbar.clearChat': '清除当前对话',

  // ── 常驻搜索栏（SearchBar）─────────────────────────────────────────
  'searchbar.placeholder': '搜索知识卡片、概念或复习任务…',
  'searchbar.aria': '搜索知识卡片、概念或复习任务',
  'searchbar.clear': '清除搜索',
  'searchbar.failed': '检索失败（可稍后重试）',
  'searchbar.hits': '找到 {n} 条 · 点标题打开卡片',
  'searchbar.empty': '无匹配卡片：{q}',
  /** 命中依据为空时的兜底标签。 */
  'searchbar.basisFallback': '关键词',
  'searchbar.openCard': '打开卡片：{title}',

  // ── 应用内提示条（main.ts showAppNotice）───────────────────────────
  'notice.globalLasso': '圈选请用全局快捷键（默认 Alt+1），圈完会自动落成本页的痕迹',

  // ── 设置页 · 外观块 ────────────────────────────────────────────────
  'settings.appearance.title': '外观',
  'settings.appearance.groupAria': '外观主题',
  'settings.theme.system': '跟随系统',
  'settings.theme.systemDesc': '系统是浅色就用浅色，系统是深色就自动变深',
  'settings.theme.light': '浅色',
  'settings.theme.lightDesc': '始终使用浅色',
  'settings.theme.dark': '深色',
  'settings.theme.darkDesc': '始终使用深色（夜间护眼）',
  'settings.appearance.dark': '深色',
  'settings.appearance.light': '浅色',
  'settings.appearance.hintSystem':
    '跟随系统：你现在的系统是{real}，所以界面用{real}。系统换了会自动跟着变。',
  'settings.appearance.hintFixed': '已固定为{real}（不再跟随系统）。',
  'settings.appearance.saveWarn': '外观已切换，但没存下来（下次启动会回到旧样子）：{e}',

  // ── 设置页 · 语言块 ────────────────────────────────────────────────
  'settings.language.title': '语言',
  'settings.language.label': '界面语言',
  'settings.language.desc': '切换语言会重新加载窗口。请先保存重要的对话内容。',
  'settings.language.hintSystem': '跟随系统：你现在的系统语言是{name}，所以界面用{name}。',
  'settings.language.hintFixed': '已固定为{name}。',
  'settings.language.saveFail': '语言没存下来，已经退回原来的语言：{e}',
  /** 语言下拉里的「跟随系统」一项（其余项是各语言的自称，不翻译）。 */
  'settings.language.system': '跟随系统',

  // ── 会话面板（panel.html）──────────────────────────────────────────
  'panel.title': 'KMP 会话',
  'panel.headerTitle': 'KMP 学习助手',
  'panel.online': '在线',
  // 语言学习模式徽章（2026-12-07）：只在模式开启时出现在头部状态行里。
  // 用「语言学习」而不是「语言模式」：与悬浮球菜单里那一项**逐字一致**，
  // 用户才能把「我在菜单里点的那一项」和「面板上这个徽章」对上。
  'panel.taskLang': '语言学习',

  // ── 语言学习卡（2026-12-07 · 阶段 2）────────────────────────────────
  // 语域六值是**闭集**，与 Rust 的 REGISTER_LABELS 一一对应；少一个就会
  // 让那一种语域在界面上退回显示英文原值（t() 找不到 key 时返回 key）。
  'lang.register.formal': '书面用语',
  'lang.register.neutral': '中性',
  'lang.register.colloquial': '口头用语',
  'lang.register.slang': '俚语',
  'lang.register.archaic': '古旧说法',
  'lang.register.technical': '专业术语',
  // 音标行：`ipaBoth` 是英美音标相同时的合并标签。
  'lang.speakTitle': '朗读',
  'lang.speakSlow': '慢速朗读',
  'lang.ipaBoth': '英/美',
  // 词条卡分区。
  'lang.secMnemonic': '助记',
  'lang.mnemonicHookTag': '谐音',
  'lang.mnemonicAbsent': '这个词没有可靠的词源可拆，不给编造的助记。',
  'lang.secForms': '变形',
  'lang.secExamples': '例句',
  'lang.secCollocations': '搭配',
  'lang.secConfusables': '易混',
  // 句子卡。`evidence` / `variant` 结尾的全角空格是排版留白，别删。
  'lang.kindSentence': '句子',
  'lang.secTranslate': '译文',
  'lang.literal': '直译',
  'lang.idiomatic': '意译',
  'lang.evidence': '依据　',
  'lang.variant': '口语说法　',
  'lang.secPattern': '句式',
  // 长文对照。
  'lang.kindPassage': '长文对照',
  'lang.sentenceCount': '{n} 句',
  'lang.lookupTerm': '点开看释义',
  'lang.untranslated': '这一句没翻出来',
  'lang.retrySentence': '重试本句',
  'lang.secGlossary': '生词',
  'lang.glossHint': '存为词条',
  // 底部动作条。
  'lang.actSave': '存为语言卡',
  'lang.actReview': '加入复习',
  'lang.actRetry': '重查',
  'lang.actSplit': '拆成词条',
  'lang.actSaveAll': '全部存为语言卡',
  'lang.actSaveWords': '只存生词',
  'lang.actExport': '导出对照',
  // 加载态文案。
  'lang.loadingWord': '查词典中',
  'lang.loadingSentence': '正在翻译',
  'lang.loadingPassage': '正在逐句翻译',
  // 链路自身的状态（不是卡片内容）：动作未接线、响应解析失败、原因不明的失败、用户取消。
  'lang.notReady': '这个动作还没接上，先在本地看看卡片。',
  'lang.badPayload': '模型回的内容看不懂，重查一次试试。',
  'lang.unknownError': '这次没查出来，原因不明。',
  'lang.cancelled': '已取消。',
  'lang.speakFailed': '这台机器没有可用的英语语音，念不出来。',
  // 阶段 6（2026-12-08）：动作条真的会存卡/取队列了，每条失败都要说清楚。
  'lang.savedTo': '已存到 {path}',
  'lang.saveFailed': '存卡失败：{err}',
  'lang.noGlossary': '这段话没有生词，存整张对照卡就行。',
  'lang.savedWords': '已存 {n} 个生词。',
  'lang.savedWordsPartial': '存了 {ok} 个，{bad} 没存上。',
  'lang.exported': '对照已复制到剪贴板。',
  'lang.exportFailed': '复制失败：{err}',
  'lang.reviewEmpty': '今天没有到期的词。',
  'lang.reviewQueue': '今天有 {n} 个到期：',
  'lang.reviewMeta': '逾期 {over} 天 · 已复习 {count} 次',
  'lang.rerunFailed': '这次没跑起来：{err}',
  'lang.reviewFailed': '取复习队列失败：{err}',
  'lang.reviewOverdue': '逾期 {over} 天',
  // 复习界面（阶段 6）：正面看词、翻面看释义与例句、两档自评。
  'lang.reviewWordOnly': '这张不是词条卡，不参加复习。',
  'lang.reviewFlip': '看释义',
  'lang.reviewHide': '收起',
  'lang.reviewMnemonic': '助记',
  'lang.reviewRemembered': '记得',
  'lang.reviewForgot': '忘了',
  'lang.reviewNextLater': '记住了：{word} 下次间隔会更长。',
  'lang.reviewNextTomorrow': '没关系：{word} 明天再来。',
  'panel.drag': '拖动窗口',
  'panel.resize': '拖动调整大小',
  'panel.clear': '清空这个对话（知识卡和记录都还在，右键「取回上次会话」可找回）',
  'panel.clearAria': '清空对话',
  'panel.close': '关闭（会话保留）',
  'panel.moreOps': '更多操作',
  'panel.newChat': '新对话',
  'panel.restoreChat': '取回上次会话',
  'panel.pinWindow': '置顶窗口',
  'panel.chipsAria': '快捷操作',
  'panel.chip.explain': '解释这个概念',
  'panel.chip.analogy': '生成类比',
  'panel.chip.memorize': '帮我记忆',
  'panel.chip.quiz': '出 3 道练习题',
  'panel.chip.summary': '总结要点',
  'panel.chip.resources': '推荐资料',
  'panel.reviewChip': '今日复习',
  'panel.withContext': '结合背景',
  'panel.withContextTip': '本次追问允许回答展开背景关联',
  'panel.askAria': '继续提问',
  'panel.askPlaceholder': '随时问我学习问题…',
  'panel.micAria': '语音输入',
  'panel.sendAria': '发送',
  'panel.saved': '已存为知识卡',
  'panel.savedWithTitle': '已存为知识卡：{title}',
  'panel.openCardTitle': '点开这张知识卡',
  'panel.openCardAria': '打开知识卡：{title}',
  'panel.indexTitle': '要点索引（{n} 条 · 扫读用）',
  'panel.quoteFrom': '依据原文：「{quote}」',
  'panel.delete': '删除',
  'panel.confirmSelfOnly':
    '该知识有下级。是否【只删本级】（下级上提一层）？\n确定=只删本级；取消=进入级联确认',
  'panel.confirmCascade': '是否【连带下级全删】？\n确定=连下级一起删除；取消=放弃删除',
  'panel.justNow': '刚刚',
  'panel.shotAlt': '圈选截图',
  'panel.shotPreview': '点击预览 / 复制',
  'panel.verdictFailed': '本次判读未完成',
  'panel.onlineTag': '联网',
  'panel.offlineTag': '未联网',
  'panel.judging': '正在判读',
  'panel.cancelling': '正在取消',
  'panel.cancel': '取消',
  'panel.pin': '置顶窗口',
  'panel.unpin': '取消置顶',

  // ── 悬浮球菜单（ballmenu.html）─────────────────────────────────────
  'ballmenu.title': 'KMP 会话菜单',
  'ballmenu.togglePanel': '会话面板',
  'ballmenu.newChat': '新对话',
  // 语言学习模式（2026-12-07）：菜单项本身是**开关**，右侧 hint 显示开/关。
  // ⚠ 「语言学习」四个字在 170px 可用宽里很宽裕（实测需求 98px / 余量 +72px）。
  //   德语是压力最大的语种：原候选 `Sprachlernmodus` 只剩 8.7px 余量，已改用
  //   `Sprachlernen`（余量 33.6px）。将来改文案必须重跑
  //   `node tools/i18n_measure_layout.mjs --locale de`。
  'ballmenu.langMode': '语言学习',
  'ballmenu.langOn': '开',
  'ballmenu.langOff': '关',
  'ballmenu.settings': '设置',
  'ballmenu.quit': '退出 KMP',

  // ── 悬浮球（ball.html）—— 仅 `?labstate=1` 的开发预览条 ─────────────
  'ball.lab.idle': '空闲',
  'ball.lab.ready': '就绪',
  'ball.lab.thinking': '思考中',

  // ── 设置页 · 分组标题与说明 ──────────────────────────────────────
  'settings.group.keys.title': '服务密钥',
  'settings.group.keys.desc': '按所选服务填写密钥。只有需要网上搜索时才配置搜索服务。',
  'settings.group.vault.title': '记忆库',
  'settings.group.vault.desc': '卡片存在哪、提问时要不要自动想起相关卡片。',
  'settings.group.judge.title': '提问与看图',
  'settings.group.judge.desc': '圈选之后由哪个模型看图说话。换一家就要换 Key 和模型名。',
  'settings.group.search.title': '联网检索',
  'settings.group.search.desc': '回答时要不要去网上找资料。开关与 Key 必须同时配好，否则联网不生效。',
  'settings.group.capture.title': '圈选与悬浮球',
  'settings.group.capture.desc': '怎么圈、圈的时候画成什么样、桌面上那颗球要不要留。',
  'settings.group.answer.title': '回答与记忆',
  'settings.group.answer.desc': '答案怎么写、卡片之间怎么连线。',

  // ── 设置页 · 字段名 / 说明 / 单位 / 枚举选项 ───────────────────────
  'settings.field.judge_api_key.label': '提问服务密钥',
  'settings.field.judge_api_key.hint': '圈选判读、主对话、看图都用它。存进本机后只显示「已配置」，不会回填明文。',
  'settings.field.search_api_key.label': '搜索密钥（选填）',
  'settings.field.search_api_key.hint': '联网检索用它，与上面那把是两回事、互不通用。',
  'settings.field.vault_path.label': '记忆库路径',
  'settings.field.vault_path.hint': '卡片所在的文件夹。留空使用默认位置。更换后重启生效，每个位置单独保存记录。',
  'settings.field.auto_recall.label': '自动召回',
  'settings.field.auto_recall.hint': '提问时先把相关卡片找出来一起给模型看。关掉后只按你圈的内容答。',
  'settings.field.recall_top_k.label': '召回条数',
  'settings.field.recall_top_k.hint': '每次最多翻出几张相关卡片。条数多不一定更准，容易把不相关的也塞进去。',
  'settings.field.recall_top_k.unit': '条',
  'settings.field.judge_provider.label': '判读提供方',
  'settings.field.judge_provider.hint': '选一家会自动填好下面两个网址和模型名，你只要再填 Key。',
  'settings.field.judge_base_url.label': '接口地址',
  'settings.field.judge_base_url.hint': '一般不用改。上面选好提供方就会自动填。',
  'settings.field.judge_model_name.label': '模型名',
  'settings.field.judge_model_name.hint': '点右边「取清单」列出这一家账号里真实可用的模型，挑一个；自建中转站可以直接手写。',
  'settings.field.judge_vision_enabled.label': '看图判读',
  'settings.field.judge_vision_enabled.hint': '把圈住的那块截图发给模型看。关掉只发认出来的文字（图里的内容就看不到了）。',
  'settings.field.judge_disable_thinking.label': '关掉模型的思考过程',
  'settings.field.judge_disable_thinking.hint': '开着会先"想很久"再写答案，实测反而把正文截断、耗时翻倍。默认保持打开。',
  'settings.field.judge_timeout_ms.label': '判读超时',
  'settings.field.judge_timeout_ms.hint': '等模型回答最多等多久。网络慢时调大，但别超过一分钟。',
  'settings.field.judge_timeout_ms.unit': '毫秒',
  'settings.field.judge_retries.label': '判读重试次数',
  'settings.field.judge_retries.hint': '一次失败后再试几遍。重试太多会让一次圈选等很久。',
  'settings.field.judge_retries.unit': '次',
  'settings.field.judge_embedded_model_name.label': '嵌入模型',
  'settings.field.judge_embedded_model_name.hint': '用来把文字变成可比较的向量（找相似卡片时用）。一般不用改。',
  'settings.field.search_enabled.label': '联网检索',
  'settings.field.search_enabled.hint': '开启后，搜索服务商会收到检索词。短问题可能整句发送。',
  'settings.field.search_provider.label': '检索服务商',
  'settings.field.search_provider.hint': '两家 Key 互不通用：换服务商必须同时换 Key。',
  'settings.field.search_base_url.label': '检索接口地址',
  'settings.field.search_base_url.hint': '一般不用改。上面选好服务商会自动填。',
  'settings.field.search_top_k.label': '检索条数',
  'settings.field.search_top_k.hint': '每次取几条网页摘要。太多会挤占模型回答的篇幅。',
  'settings.field.search_top_k.unit': '条',
  'settings.field.search_timeout_ms.label': '检索超时',
  'settings.field.search_timeout_ms.hint': '检索最多等多久。超过就直接不联网继续回答，不会卡住。',
  'settings.field.search_timeout_ms.unit': '毫秒',
  'settings.field.lasso_mode.label': '圈选方式',
  'settings.field.lasso_mode.hint': '手绘最自由；矩形和椭圆适合框住表格里的一格。',
  'settings.field.lasso_mode.opt.free': '自定义（手绘）',
  'settings.field.lasso_mode.opt.rect': '矩形（拖角）',
  'settings.field.lasso_mode.opt.ellipse': '椭圆（拖角）',
  'settings.field.mask_style.label': '圈选描边样式',
  'settings.field.mask_style.hint': '圈的时候画什么颜色。深色/浅色内容上效果不一样，挑一个看得清的。',
  'settings.field.mask_style.opt.double': '双线（外深内白）',
  'settings.field.mask_style.opt.ants': '黑白虚线',
  'settings.field.mask_style.opt.hairline': '细白线',
  'settings.field.mask_style.opt.glow': '柔光蓝',
  'settings.field.mask_style.opt.marker': '荧光笔（宽黄带）',
  'settings.field.mask_style.opt.neon': '霓虹高亮线（亮芯 + 光边）',
  'settings.field.mask_style.opt.legacy': '旧样式（纯青 + 黑晕）',
  'settings.field.local_ocr_enabled.label': '本地认字',
  'settings.field.local_ocr_enabled.hint': '在本机把图里的字认出来（不联网）。关掉后图片内容只能靠模型看图。',
  'settings.field.ball_enabled.label': '桌面悬浮球',
  'settings.field.ball_enabled.hint': '桌面上那颗一直浮着的球。关掉后要圈选就用快捷键。',
  'settings.field.prompt_variant.label': '回答风格',
  'settings.field.prompt_variant.hint': '标准最完整；精简/骨架/极简越往后字数越少。',
  'settings.field.prompt_variant.opt.standard': '标准',
  'settings.field.prompt_variant.opt.concise': '精简',
  'settings.field.prompt_variant.opt.skeleton': '骨架',
  'settings.field.prompt_variant.opt.minimal': '极简',
  'settings.field.prompt_variant.opt.custom': '自定义模板',
  'settings.field.prompt_custom.label': '自定义模板',
  'settings.field.prompt_custom.hint': '只有上面选「自定义模板」时才生效。留空等于用标准版。',
  'settings.field.answer_bg_link.label': '引用背景的力度',
  'settings.field.answer_bg_link.hint': '回答要不要掺杂圈选以外的记忆。默认只在最后一段带一句。',
  'settings.field.answer_bg_link.opt.off': '完全不引用',
  'settings.field.answer_bg_link.opt.tail': '只在最后一段带一句',
  'settings.field.answer_bg_link.opt.strong': '允许正文里展开',
  'settings.field.relation_mode.label': '卡片之间的关系怎么生成',
  'settings.field.relation_mode.hint': '新卡片和老卡片之间的连线怎么产生。',
  'settings.field.relation_mode.opt.manual': '只手动',
  'settings.field.relation_mode.opt.confirm': '生成后等我确认',
  'settings.field.relation_mode.opt.judge': '生成后直接生效',
  'settings.field.relation_mode.opt.offline': '空闲时批量跑',
  'settings.field.domain_link_enabled.label': '按学科画谱系线',
  'settings.field.domain_link_enabled.hint': '把同属一个学科大类、但其实不相关的卡片也连起来。图会明显变密。',
  'settings.field.similar_threshold.label': '相似连线门槛',
  'settings.field.similar_threshold.hint': '0.30 ~ 0.99。越高越严（线少而准），越低越松（线多而杂）。默认 0.70。',

  // ── settings-ui.SEARCH_PROVIDER_NAMES ────────────────────────────────────────────────────

  // ── settings-ui.SEARCH_PRIVACY_NOTICE ────────────────────────────────────────────────────
  'settings-ui.SEARCH_PRIVACY_NOTICE.01': '联网搜索会让模型根据文字或图片生成检索词，再发给搜索服务商。短问题可能整句发送。网页摘要会交给模型参考，检索可能额外收费。关闭后将停止发起新的联网搜索。确认开启吗？',

  // ── settings-ui.ANDROID_NO_EFFECT ────────────────────────────────────────────────────
  'settings-ui.ANDROID_NO_EFFECT.01': '平板上没有这条本地认字链路（它只在 Windows 端圈选时使用），此项在平板上无效。',
  'settings-ui.ANDROID_NO_EFFECT.02': '平板上的悬浮球由系统层绘制（不是这个开关管的那颗），此项在平板上无效。圈选请用系统悬浮球。',

  // ── settings-ui.renderSkeleton ────────────────────────────────────────────────────
  'settings-ui.renderSkeleton.01': '设置',

  // ── settings-ui.renderToolbar ────────────────────────────────────────────────────
  'settings-ui.renderToolbar.01': '搜设置项（例如「Key」「超时」「圈选」）',
  'settings-ui.renderToolbar.02': '搜索设置项',
  'settings-ui.renderToolbar.03': '显示多少设置项',
  'settings-ui.renderToolbar.04': '常用',
  'settings-ui.renderToolbar.05': '只显示日常会调的项。技术参数（超时、重试、条数…）收在「全部」里。',
  'settings-ui.renderToolbar.06': '全部',
  'settings-ui.renderToolbar.07': '显示全部设置项，包括超时/重试/条数这类技术参数。',

  // ── settings-ui.applyVisibility ────────────────────────────────────────────────────
  'settings-ui.applyVisibility.01': '没有匹配「{f}」的设置项。换个词试试，比如「Key」「超时」「圈选」。',

  // ── settings-ui.renderLoadFailed ────────────────────────────────────────────────────
  'settings-ui.renderLoadFailed.01': '设置读取失败：{e}。下面没有内容，不代表你的设置是空的。',

  // ── settings-ui.renderModelTools ────────────────────────────────────────────────────
  'settings-ui.renderModelTools.01': '模型与 Key 助手',
  'settings-ui.renderModelTools.02': '下面三个按钮点了才会发网络请求：会把上面的 API Key（看图验证还会把一张两色小图）发给你填的那一家。只读，不会写入设置。',

  // ── settings-ui.listBtn ────────────────────────────────────────────────────
  'settings-ui.listBtn.01': '取模型清单',

  // ── settings-ui.renderModelTools ────────────────────────────────────────────────────
  'settings-ui.renderModelTools.03': '问这一家的 /models，把真实可用的模型名列出来',

  // ── settings-ui.keyBtn ────────────────────────────────────────────────────
  'settings-ui.keyBtn.01': '认出这把 Key 是哪家',

  // ── settings-ui.renderModelTools ────────────────────────────────────────────────────
  'settings-ui.renderModelTools.04': '拿这把 Key 依次问几家常见服务商，谁认它就把「判读提供方 / 接口地址」填好',

  // ── settings-ui.visBtn ────────────────────────────────────────────────────
  'settings-ui.visBtn.01': '验证能不能看图',

  // ── settings-ui.renderModelTools ────────────────────────────────────────────────────
  'settings-ui.renderModelTools.05': '发一张左红右蓝的小图，问模型左右分别是什么颜色；答对才算真能看图',

  // ── settings-ui.who ────────────────────────────────────────────────────
  'settings-ui.who.01': '未知服务商',

  // ── settings-ui.p ────────────────────────────────────────────────────
  'settings-ui.p.01': '当前选择了「{who}」。如果换过搜索服务，请填写新服务的密钥。',

  // ── settings-ui.paintKeyHelp ────────────────────────────────────────────────────
  'settings-ui.paintKeyHelp.01': '打开 {name} 的官网取 Key 页面',
  'settings-ui.paintKeyHelp.02': '去 {name} 取 Key',

  // ── settings-ui.buildControl ────────────────────────────────────────────────────
  'settings-ui.buildControl.01': '开',
  'settings-ui.buildControl.02': '关',
  'settings-ui.buildControl.03': '已取消开启联网检索',
  'settings-ui.buildControl.04': '（未设置）',
  'settings-ui.buildControl.05': '{val}（未知选项）',
  'settings-ui.buildControl.06': '手写模型名，例如 my-own-model',
  'settings-ui.buildControl.07': '已配置（密文存储）',
  'settings-ui.buildControl.08': '未配置（留空保持原值）',

  // ── settings-ui.show ────────────────────────────────────────────────────
  'settings-ui.show.01': '显示',

  // ── settings-ui.buildControl ────────────────────────────────────────────────────
  'settings-ui.buildControl.09': '隐藏',
  'settings-ui.buildControl.10': '显示',

  // ── settings-ui.getKey ────────────────────────────────────────────────────
  'settings-ui.getKey.01': '去取 Key',

  // ── settings-ui.buildControl ────────────────────────────────────────────────────
  'settings-ui.buildControl.11': '暂时取不到「{label}」对应服务商的官网地址，请手动搜索该服务商的控制台。',
  'settings-ui.buildControl.12': '已打开 {name} 的取 Key 页面：{url}',
  'settings-ui.buildControl.13': '选「自定义模板」后在这里写；留空等于用标准版',
  'settings-ui.buildControl.14': '允许 {min} ~ {max}',
  'settings-ui.buildControl.15': '允许 0.30 ~ 0.99',

  // ── settings-ui.buildModelPlaceholderOption ────────────────────────────────────────────────────
  'settings-ui.buildModelPlaceholderOption.01': '（未设置）',
  'settings-ui.buildModelPlaceholderOption.02': '{val}（清单里没有）',

  // ── settings-ui.fillModelOptions ────────────────────────────────────────────────────
  'settings-ui.fillModelOptions.01': '{id}（能看图）',
  'settings-ui.fillModelOptions.02': '这一家的清单里写了支持图片输入',
  'settings-ui.fillModelOptions.03': '这一家的清单里写了只支持文字',
  'settings-ui.fillModelOptions.04': '这一家的清单没有说明是否支持图片，点「验证能不能看图」亲自试',
  'settings-ui.fillModelOptions.05': '手动填写…',

  // ── settings-ui.renderGear ────────────────────────────────────────────────────
  'settings-ui.renderGear.01': '更多（恢复默认值 / 复制设置名）',
  'settings-ui.renderGear.02': '{label} 的更多操作',

  // ── settings-ui.reset ────────────────────────────────────────────────────
  'settings-ui.reset.01': '恢复默认值',

  // ── settings-ui.toggle ────────────────────────────────────────────────────
  'settings-ui.toggle.01': '显示说明',

  // ── settings-ui.paint ────────────────────────────────────────────────────
  'settings-ui.paint.01': '收起说明',
  'settings-ui.paint.02': '显示说明',

  // ── settings-ui.copy ────────────────────────────────────────────────────
  'settings-ui.copy.01': '复制设置名',

  // ── settings-ui.copyText ────────────────────────────────────────────────────
  'settings-ui.copyText.01': '已复制：{text}',
  'settings-ui.copyText.02': '复制失败，手动抄一下：{text}（{e}）',

  // ── settings-ui.resetField ────────────────────────────────────────────────────
  'settings-ui.resetField.01': '拿不到「{label}」的默认值：{e}',
  'settings-ui.resetField.02': '「{label}」的默认值 {defVal} 不是合法值，已放弃（这属于程序 bug，请报告）',
  'settings-ui.resetField.03': '「{label}」已恢复默认值',

  // ── settings-ui.refreshControl ────────────────────────────────────────────────────
  'settings-ui.refreshControl.01': '已配置（密文存储）',
  'settings-ui.refreshControl.02': '未配置（留空保持原值）',

  // ── settings-ui.paintSwitch ────────────────────────────────────────────────────
  'settings-ui.paintSwitch.01': '开',
  'settings-ui.paintSwitch.02': '关',

  // ── settings-ui.readControl ────────────────────────────────────────────────────
  'settings-ui.readControl.01': '这一项还没有选值，先选一个再改别的',
  'settings-ui.readControl.02': '模型名不能为空：要么从清单里挑一个，要么手写一个',
  'settings-ui.readControl.03': '先挑一个模型，或选「手动填写…」写一个',
  'settings-ui.readControl.04': '「{label}」要填整数（现在填的是「{v}」）',
  'settings-ui.readControl.05': '「{label}」要在 {min} ~ {max} {unit}之间（现在填的是 {n}）',
  'settings-ui.readControl.06': '「{label}」要填小数，例如 0.70（现在填的是「{v}」）',
  'settings-ui.readControl.07': '「{label}」要在 0.30 ~ 0.99 之间（现在填的是 {n}）',

  // ── settings-ui.writeValue ────────────────────────────────────────────────────
  'settings-ui.writeValue.01': '已配置（密文存储）',
  'settings-ui.writeValue.02': '显示',
  'settings-ui.writeValue.03': 'API Key 已保存',
  'settings-ui.writeValue.04': '已保存，但界面上没生效（{name}）：{linkErr}',
  'settings-ui.writeValue.05': '保存失败（{p1}）：{e}',

  // ── settings-ui.showUndoToast ────────────────────────────────────────────────────
  'settings-ui.showUndoToast.01': '已保存',

  // ── settings-ui.undo ────────────────────────────────────────────────────
  'settings-ui.undo.01': '撤销',
  'settings-ui.undo.02': '已撤销「{label}」',
  'settings-ui.undo.03': '撤销失败：「{label}」的旧值 {prevStr} 不是合法值',
  'settings-ui.undo.04': '已撤销「{label}」',

  // ── settings-ui.touch ────────────────────────────────────────────────────
  'settings-ui.touch.01': '「{label}」你自己改过，没有被自动覆盖',

  // ── settings-ui.applyPreset ────────────────────────────────────────────────────
  'settings-ui.applyPreset.01': '已选择「{who}」。请检查搜索密钥是否与新服务匹配。',

  // ── settings-ui.diag ────────────────────────────────────────────────────
  'settings-ui.diag.01': '导出诊断包',

  // ── settings-ui.showError ────────────────────────────────────────────────────
  'settings-ui.showError.01': '把最近的运行记录打包成一个文件，方便排查问题',

  // ── settings-ui.exportDiag ────────────────────────────────────────────────────
  'settings-ui.exportDiag.01': '导出中…',
  'settings-ui.exportDiag.02': '已导出',
  'settings-ui.exportDiag.03': '诊断包已导出到：{p}',
  'settings-ui.exportDiag.04': '导出诊断包',
  'settings-ui.exportDiag.05': '导出诊断包失败：{e}',

  // ── settings-ui.renderHotkeyBlock ────────────────────────────────────────────────────
  'settings-ui.renderHotkeyBlock.01': '圈选快捷键',
  'settings-ui.renderHotkeyBlock.02': '在任何地方按下它就能开始圈选。格式如 Alt+1 或 Ctrl+Shift+A；应用后立即生效（需避免与系统/常用软件冲突）。',
  'settings-ui.renderHotkeyBlock.03': '全局唤起快捷键',

  // ── settings-ui.rec ────────────────────────────────────────────────────
  'settings-ui.rec.01': '录制',

  // ── settings-ui.apply ────────────────────────────────────────────────────
  'settings-ui.apply.01': '应用',

  // ── settings-ui.renderLassoModeHotkeyBlock ────────────────────────────────────────────────────
  'settings-ui.renderLassoModeHotkeyBlock.01': '圈选方式切换键',
  'settings-ui.renderLassoModeHotkeyBlock.02': '按一下就在 椭圆 → 矩形 → 自定义（手绘） 之间轮换，换完下一次圈选立刻生效。默认 Alt+2；格式如 Alt+2 或 Ctrl+Shift+2；不能与上面的圈选快捷键相同。',
  'settings-ui.renderLassoModeHotkeyBlock.03': '圈选方式切换快捷键',

  // ── settings-ui.rec ────────────────────────────────────────────────────
  'settings-ui.rec.02': '录制',

  // ── settings-ui.apply ────────────────────────────────────────────────────
  'settings-ui.apply.02': '应用',

  // ── settings-ui.recordHotkey ────────────────────────────────────────────────────
  'settings-ui.recordHotkey.01': '按组合键…',

  // ── settings-ui.session ────────────────────────────────────────────────────
  'settings-ui.session.01': '已录到：',
  'settings-ui.session.02': '（点「应用」生效）',
  'settings-ui.session.03': '录制',

  // ── settings-ui.recordHotkey ────────────────────────────────────────────────────
  'settings-ui.recordHotkey.02': '录制',

  // ── settings-ui.applyLassoModeHotkey ────────────────────────────────────────────────────
  'settings-ui.applyLassoModeHotkey.01': '检测中…',

  // ── settings-ui.otherLabel ────────────────────────────────────────────────────
  'settings-ui.otherLabel.01': '圈选快捷键',
  'settings-ui.otherLabel.02': '圈选方式切换键',

  // ── settings-ui.hotkeyClashWith ────────────────────────────────────────────────────
  'settings-ui.hotkeyClashWith.01': '这个组合已经是「{otherLabel}」（{otherShown}），换一个组合，两者必须是不同的键',

  // ── settings-ui.recordLassoModeHotkey ────────────────────────────────────────────────────
  'settings-ui.recordLassoModeHotkey.01': '按组合键…',

  // ── settings-ui.session ────────────────────────────────────────────────────
  'settings-ui.session.04': '已录到：',
  'settings-ui.session.05': '（点「应用」生效）',
  'settings-ui.session.06': '录制',

  // ── settings-ui.recordLassoModeHotkey ────────────────────────────────────────────────────
  'settings-ui.recordLassoModeHotkey.02': '录制',

  // ── settings-ui.applyHotkey ────────────────────────────────────────────────────
  'settings-ui.applyHotkey.01': '检测中…',

  // ── settings-ui.title ────────────────────────────────────────────────────
  'settings-ui.title.01': '判读服务连接测试',
  'settings-ui.title.02': '检索服务连接测试',

  // ── settings-ui.renderTestBlock ────────────────────────────────────────────────────
  'settings-ui.renderTestBlock.01': '按上面「判读提供方 / 接口地址 / API Key / 模型名」的当前值探活；只读，不会写入设置。',
  'settings-ui.renderTestBlock.02': '按上面「检索服务商 / 接口地址 / 检索 API Key」的当前值试搜一次；只读，不会写入设置，也不消耗检索缓存。',

  // ── settings-ui.btn ────────────────────────────────────────────────────
  'settings-ui.btn.01': '测试连接',

  // ── settings-ui.runTestJudge ────────────────────────────────────────────────────
  'settings-ui.runTestJudge.01': '连接中…',
  'settings-ui.runTestJudge.02': '连上了（HTTP {http} · {ms}ms）{p1}',
  'settings-ui.runTestJudge.03': ' · 可用模型：',
  'settings-ui.runTestJudge.04': '没连上：HTTP {http} {p1}',
  'settings-ui.runTestJudge.05': '测试失败：{e}',

  // ── settings-ui.runTestSearch ────────────────────────────────────────────────────
  'settings-ui.runTestSearch.01': '正在试搜…',
  'settings-ui.runTestSearch.02': '搜到了 {results} 条（{ms}ms）{p1}',
  'settings-ui.runTestSearch.03': '没搜到：{p1}（{ms}ms）',
  'settings-ui.runTestSearch.04': '测试失败：{e}',

  // ── settings-ui.runListModels ────────────────────────────────────────────────────
  'settings-ui.runListModels.01': '正在问这一家的模型清单…',

  // ── settings-ui.msg ────────────────────────────────────────────────────
  'settings-ui.msg.01': '取不到清单：HTTP {http} {why}（{ms}ms）',
  'settings-ui.msg.02': '取不到清单：{why}（{ms}ms）',

  // ── settings-ui.runListModels ────────────────────────────────────────────────────
  'settings-ui.runListModels.02': '这一家连上了，但一个模型都没返回（{ms}ms）。可以直接手写模型名。',

  // ── settings-ui.bits ────────────────────────────────────────────────────
  'settings-ui.bits.01': '共 {length} 个（{ms}ms）',

  // ── settings-ui.runListModels ────────────────────────────────────────────────────
  'settings-ui.runListModels.03': '{canSee} 个标了能看图',
  'settings-ui.runListModels.04': '{noSay} 个这家没说，用「验证能不能看图」亲自试',
  'settings-ui.runListModels.05': '取到了：{p1}。已填进「模型名」下拉，挑一个。',
  'settings-ui.runListModels.06': '取清单失败：{e}',

  // ── settings-ui.runDetectKey ────────────────────────────────────────────────────
  'settings-ui.runDetectKey.01': '正在拿这把 Key 依次问几家服务商…',
  'settings-ui.runDetectKey.02': '{message}已填好「判读提供方 / 接口地址」但还没保存 —— 看一眼对不对，再挑个模型。',
  'settings-ui.runDetectKey.03': '认 Key 失败：{e}',

  // ── settings-ui.runTestVision ────────────────────────────────────────────────────
  'settings-ui.runTestVision.01': '正在发一张两色小图给模型看…',

  // ── settings-ui.ans ────────────────────────────────────────────────────
  'settings-ui.ans.01': '（它说：{answer}）',

  // ── settings-ui.runTestVision ────────────────────────────────────────────────────
  'settings-ui.runTestVision.02': '能看图：左右颜色都答对了 {ans}（{ms}ms）',
  'settings-ui.runTestVision.03': '看不了图：答得出话但没认出颜色 {ans}（{ms}ms）',
  'settings-ui.runTestVision.04': '这个模型不收图片：{p1}{ans}（{ms}ms）',
  'settings-ui.runTestVision.05': '还缺 Key 或模型名，没有发出请求',
  'settings-ui.runTestVision.06': '没验成：{p1}{ans}（{ms}ms）',
  'settings-ui.runTestVision.07': '验证失败：{e}',

  // ── settings-ui.why ────────────────────────────────────────────────────
  'settings-ui.why.01': '这一家没有"关掉思考"的开关，所以这个开关对它无效。',
  'settings-ui.why.02': '这一家的接口不支持关掉思考。',

  // ── settings-ui.renderMaintenanceBlock ────────────────────────────────────────────────────
  'settings-ui.renderMaintenanceBlock.01': '维护',
  'settings-ui.renderMaintenanceBlock.02': '知识导出会新建文件夹，仅保存 Markdown 笔记。请另行备份整个记忆库。重建前先预演，确认后才写入。',

  // ── settings-ui.exportBtn ────────────────────────────────────────────────────
  'settings-ui.exportBtn.01': '导出知识',

  // ── settings-ui.rebuildBtn ────────────────────────────────────────────────────
  'settings-ui.rebuildBtn.01': '重建索引（预演）',

  // ── settings-ui.runExport ────────────────────────────────────────────────────
  'settings-ui.runExport.01': '导出中…',
  'settings-ui.runExport.02': '导出完成：{categories} 个分类 / {files} 个文件\n目录：{dir}',
  'settings-ui.runExport.03': '导出失败：{e}',
  'settings-ui.runExport.04': '导出知识',

  // ── settings-ui.runRebuild ────────────────────────────────────────────────────
  'settings-ui.runRebuild.01': '（重建完成，但没有返回说明）',
  'settings-ui.runRebuild.02': '重建索引失败：{e}',

  // ── settings-ui.btn ────────────────────────────────────────────────────
  'settings-ui.btn.02': '确认写入（会改写记忆库里的卡片）',

  // ── settings-ui.showRebuildApply ────────────────────────────────────────────────────
  'settings-ui.showRebuildApply.01': '将按上面的预演结果改写记忆库里的卡片文件（会先做备份）。继续？',

  // ── settings-ui.renderTrashBlock ────────────────────────────────────────────────────
  'settings-ui.renderTrashBlock.01': '回收站',
  'settings-ui.renderTrashBlock.02': '在学习区删除的文档会先放到这里，不会自动清理 —— 想彻底腾出空间就自己清。',

  // ── settings-ui.stat ────────────────────────────────────────────────────
  'settings-ui.stat.01': '正在读取…',

  // ── settings-ui.refresh ────────────────────────────────────────────────────
  'settings-ui.refresh.01': '刷新',

  // ── settings-ui.empty ────────────────────────────────────────────────────
  'settings-ui.empty.01': '清空回收站',

  // ── settings-ui.paintTrash ────────────────────────────────────────────────────
  'settings-ui.paintTrash.01': '正在读取…',
  'settings-ui.paintTrash.02': '—（读取失败：{e}）',
  'settings-ui.paintTrash.03': '暂时读不到回收站清单，下面没有内容不等于回收站是空的。',
  'settings-ui.paintTrash.04': '回收站是空的。',
  'settings-ui.paintTrash.05': '共 {length} 份 · {p1}',
  'settings-ui.paintTrash.06': '（已经超过 1 GB 了：不会自动清，建议清一下）',

  // ── settings-ui.name ────────────────────────────────────────────────────
  'settings-ui.name.01': '（没有名字）',

  // ── settings-ui.restore ────────────────────────────────────────────────────
  'settings-ui.restore.01': '恢复',

  // ── settings-ui.purge ────────────────────────────────────────────────────
  'settings-ui.purge.01': '彻底删',

  // ── settings-ui.restoreTrashOne ────────────────────────────────────────────────────
  'settings-ui.restoreTrashOne.01': '把「{name}」放回记忆库？',
  'settings-ui.restoreTrashOne.02': '已恢复：{name}',
  'settings-ui.restoreTrashOne.03': '恢复失败：{e}',

  // ── settings-ui.purgeTrashOne ────────────────────────────────────────────────────
  'settings-ui.purgeTrashOne.01': '彻底删除「{name}」？\n\n这一步不可恢复。',
  'settings-ui.purgeTrashOne.02': '已彻底删除：{name}',
  'settings-ui.purgeTrashOne.03': '删除失败：{e}',

  // ── settings-ui.emptyTrash ────────────────────────────────────────────────────
  'settings-ui.emptyTrash.01': '清空回收站？\n\n里面所有文档都会被彻底删除，这一步不可恢复。',
  'settings-ui.emptyTrash.02': '已清空 {n} 份。',
  'settings-ui.emptyTrash.03': '清空失败：{e}',

  // ── settings-ui.renderAboutBlock ────────────────────────────────────────────────────
  'settings-ui.renderAboutBlock.01': '关于',

  // ── settings-ui.paintAbout ────────────────────────────────────────────────────
  'settings-ui.paintAbout.01': '—（读不到版本信息：{e}）',

  // ── settings-ui.rows ────────────────────────────────────────────────────
  'settings-ui.rows.01': '版本',
  'settings-ui.rows.02': '构建',
  'settings-ui.rows.03': '运行平台',
  'settings-ui.rows.04': '记忆库路径',
  'settings-ui.rows.05': '卡片数',
  'settings-ui.rows.06': '{p1} 张',
  'settings-ui.rows.07': '设置文件',
  'settings-ui.rows.08': '数据目录',
  'settings-ui.rows.09': '索引库',

  // ── settings-ui.selfTest ────────────────────────────────────────────────────

  // ── cardlist.FILTER_LABEL ────────────────────────────────────────────────────
  // ★ 2026-12-10（语言卡进卡片区 · 用户 m05060「A 方案 + 合并」）：
  //   `02` 从「圈选卡」改成「概念卡」（圈选 + 名词两类合并）；
  //   `03`/`04` 随之前移（关系卡 / 点读卡），`05` 从「点读卡」换成「语言」。
  //   ⚠ 五个 key 的**数量不变**，只是语义重排 —— 这样其余七份字典
  //     只需要改这五条的值，不用动 key 集合（`audit_i18n_keys` 第一条门禁）。
  'cardlist.FILTER_LABEL.01': '全部知识卡',
  'cardlist.FILTER_LABEL.02': '概念卡',
  'cardlist.FILTER_LABEL.03': '关系卡',
  'cardlist.FILTER_LABEL.04': '点读卡',
  'cardlist.FILTER_LABEL.05': '语言卡',

  // ── cardlist.LANG_KIND ───────────────────────────────────────────────────────
  // 语言卡的二级分类（选中「语言」才展开）。顺序即界面顺序。
  'cardlist.LANG_KIND.01': '全部',
  'cardlist.LANG_KIND.02': '单词',
  'cardlist.LANG_KIND.03': '句子',
  'cardlist.LANG_KIND.04': '长文',

  // ── cardlist.renderSkeleton ────────────────────────────────────────────────────
  'cardlist.renderSkeleton.01': '\n      <button type="button" class="cal__toggle" data-cal-toggle aria-expanded="false">\n        <span class="cal__toggle-icon" aria-hidden="true"></span>\n        <span class="cal__toggle-title" data-cal-title>日历</span>\n        <span class="cal__toggle-meta" data-cal-meta></span>\n        <span class="cal__chevron" aria-hidden="true">▾</span>\n      </button>\n      <div class="cal__panel" data-cal-panel hidden></div>\n    ',
  'cardlist.renderSkeleton.02': '筛选卡片…',
  'cardlist.renderSkeleton.03': '按标题、关键词或一句话结论筛选',
  'cardlist.renderSkeleton.04': '在卡片列表中筛选',
  'cardlist.renderSkeleton.05': '清除搜索',
  'cardlist.renderSkeleton.06': '清除搜索',
  'cardlist.renderSkeleton.07': '按状态筛选',
  'cardlist.renderSkeleton.08': '批量管理',
  'cardlist.renderSkeleton.09': '进入批量选择，可一次删除多张卡片（再点一次退出）',
  'cardlist.renderSkeleton.10': '全选可见',
  'cardlist.renderSkeleton.11': '删除所选',
  'cardlist.renderSkeleton.12': '退出批量',
  // ★ 2026-12-10：语言卡二级分类行的组名（`role=group` 的 aria-label）。
  //   不能复用 `.07`「按状态筛选」—— 那说的是第一行；读屏软件要能听出
  //   "这是另一组筛选"，否则两行会被读成同一组里的八个选项。
  'cardlist.renderSkeleton.13': '按语言卡类型筛选',

  // ── cardlist.load ────────────────────────────────────────────────────
  'cardlist.load.01': '加载失败：',

  // ── cardlist.dateLabel ────────────────────────────────────────────────────
  'cardlist.dateLabel.01': '{p1} 月 {p2} 日',

  // ── cardlist.renderCalendar ────────────────────────────────────────────────────
  'cardlist.renderCalendar.02': '已按 {p1}筛选',
  'cardlist.renderCalendar.03': '本月 {total} 张 · {days} 天有产出',
  'cardlist.renderCalendar.04': '上一月',
  'cardlist.renderCalendar.05': '上一月',
  'cardlist.renderCalendar.07': '下一月',
  'cardlist.renderCalendar.08': '下一月',
  'cardlist.renderCalendar.09': '回到本日',
  'cardlist.renderCalendar.10': '回到今天（{today}）并按今天筛选',

  // ── cardlist.rangeDefs ────────────────────────────────────────────────────
  'cardlist.rangeDefs.01': '今天',
  'cardlist.rangeDefs.02': '只看今天创建的卡片',
  'cardlist.rangeDefs.03': '近 7 天',
  'cardlist.rangeDefs.04': '按**创建日期**看最近 7 天',
  'cardlist.rangeDefs.05': '近 30 天',
  'cardlist.rangeDefs.06': '按**创建日期**看最近 30 天',
  'cardlist.rangeDefs.07': '本月',
  'cardlist.rangeDefs.08': '按创建日期看 {month}',

  // ── cardlist.renderCalendar ────────────────────────────────────────────────────
  'cardlist.renderCalendar.11': '全部日期',
  'cardlist.renderCalendar.12': '取消日期筛选',
  'cardlist.renderCalendar.13': '一',
  'cardlist.renderCalendar.14': '二',
  'cardlist.renderCalendar.15': '三',
  'cardlist.renderCalendar.16': '四',
  'cardlist.renderCalendar.17': '五',
  'cardlist.renderCalendar.18': '六',
  'cardlist.renderCalendar.19': '日',
  'cardlist.renderCalendar.20': '{date}：{count} 张',
  'cardlist.renderCalendar.21': '{date}：没有卡片',
  'cardlist.renderCalendar.22': '本月产出',
  'cardlist.renderCalendar.23': '本月还没有捕获卡片',
  'cardlist.renderCalendar.24': '{n} 张',

  // ── cardlist.syncBatchBtn ────────────────────────────────────────────────────
  'cardlist.syncBatchBtn.01': '退出批量',
  'cardlist.syncBatchBtn.02': '批量管理',
  'cardlist.syncBatchBtn.03': '退出批量选择，回到正常浏览',
  'cardlist.syncBatchBtn.04': '进入批量选择，可一次删除多张卡片（再点一次退出）',

  // ── cardlist.syncBatch ────────────────────────────────────────────────────
  'cardlist.syncBatch.01': '已选 {n} 张',
  'cardlist.syncBatch.02': '删除所选（{n}）',
  'cardlist.syncBatch.03': '删除所选',

  // ── cardlist.renderGrid ────────────────────────────────────────────────────
  'cardlist.renderGrid.01': '暂无卡片',
  'cardlist.renderGrid.02': '没有匹配的卡片',
  'cardlist.renderGrid.03': '关键词「{query}」',
  'cardlist.renderGrid.04': '筛选「{p1}」',
  'cardlist.renderGrid.05': '日期「{p1}」',
  'cardlist.renderGrid.06': '{p1} 没有命中任何一张（共 {p2} 张）。',
  'cardlist.renderGrid.07': '还没有捕获任何卡片（共 {p1} 张）。',
  'cardlist.renderGrid.08': '清除筛选',
  // ★ 2026-12-10：语言卡一张都没有时的空态。
  //   不能用 `.01`「暂无卡片」—— 那个格子里明明"知识卡一张都没少"，
  //   用户看到"暂无卡片"会以为整个库空了。这句要说清"从哪儿来"。
  'cardlist.renderGrid.09': '还没有语言卡。在语言学习模式里圈一个词，点「存为语言卡」就会出现在这里。',

  // ── cardlist.updatedLabel ────────────────────────────────────────────────────
  'cardlist.updatedLabel.01': '今天更新',
  'cardlist.updatedLabel.02': '{days} 天前更新',

  // ── cardlist.renderCard ────────────────────────────────────────────────────
  'cardlist.renderCard.01': '选择卡片：{title}',
  'cardlist.renderCard.02': '打开「{kw}」的卡片',
  'cardlist.renderCard.03': '关键词 · {length}',

  // ── cardlist.bare ────────────────────────────────────────────────────
  'cardlist.bare.01': '解释待补充',
  'cardlist.autoBuilt.01': '由多关键词卡片自动补建，解释待补充',

  // ── cardlist.openDetail ────────────────────────────────────────────────────
  'cardlist.openDetail.01': '详情加载失败（{title}）：{err}',

  // ── mainchat.PASTE_TITLE_DESKTOP ────────────────────────────────────────────────────
  'mainchat.PASTE_TITLE_DESKTOP.01': '复制一张图后按 Ctrl+V 粘贴（暂不支持拖文件进窗口）',

  // ── mainchat.PASTE_TITLE_ANDROID ────────────────────────────────────────────────────
  'mainchat.PASTE_TITLE_ANDROID.01': '先在别的应用里复制图片，再回到这个输入框长按 → 粘贴（暂不支持拖文件进窗口）',

  // ── mainchat.PASTE_TOAST_DESKTOP ────────────────────────────────────────────────────
  'mainchat.PASTE_TOAST_DESKTOP.01': '复制一张图，然后在这个输入框里按 Ctrl+V 粘贴',

  // ── mainchat.PASTE_TOAST_ANDROID ────────────────────────────────────────────────────
  'mainchat.PASTE_TOAST_ANDROID.01': '先在别的应用里复制图片，再回到这个输入框长按 → 粘贴',

  // ── mainchat.DROP_TOAST_DESKTOP ────────────────────────────────────────────────────
  'mainchat.DROP_TOAST_DESKTOP.01': '暂不支持拖文件，请复制图片后按 Ctrl+V 粘贴',

  // ── mainchat.DROP_TOAST_ANDROID ────────────────────────────────────────────────────
  'mainchat.DROP_TOAST_ANDROID.01': '暂不支持拖文件，请先在别的应用里复制图片，再回来粘贴',

  // ── mainchat.SAMPLES ────────────────────────────────────────────────────
  'mainchat.SAMPLES.01': '为什么树叶是绿色的？',
  'mainchat.SAMPLES.02': '梯度下降和牛顿法差在哪',
  'mainchat.SAMPLES.03': 'TCP 三次握手为什么不是两次',

  // ── mainchat.renderEmpty ────────────────────────────────────────────────────
  'mainchat.renderEmpty.01': '今天想学点什么？',
  'mainchat.renderEmpty.02': '随便问什么都行，答案就在下面；觉得值钱，一键存成卡片进图谱',

  // ── mainchat.renderComposer ────────────────────────────────────────────────────
  'mainchat.renderComposer.01': '问点什么…（回车发送，Shift+回车换行）',
  'mainchat.renderComposer.02': '继续问…（回车发送，Shift+回车换行）',
  'mainchat.renderComposer.03': '输入你的问题',
  'mainchat.renderComposer.04': '贴图',
  'mainchat.renderComposer.05': '发送',

  // ── mainchat.renderDock ────────────────────────────────────────────────────
  'mainchat.renderDock.01': '对话内容不会保存，关闭应用即清空 · 存成卡片的内容才会留下',

  // ── mainchat.refreshKeyStatus ────────────────────────────────────────────────────
  'mainchat.refreshKeyStatus.01': '[ui:mainchat] key_status 未返回可用状态：{p1}',

  // ── mainchat.renderKeyBanner ────────────────────────────────────────────────────
  'mainchat.renderKeyBanner.01': '{p1} 的 API Key',
  'mainchat.renderKeyBanner.02': '判读模型',
  'mainchat.renderKeyBanner.03': '没有它，提问、圈选判读、看图都用不了。',
  'mainchat.renderKeyBanner.04': '{p1} 的检索 API Key',
  'mainchat.renderKeyBanner.05': '联网检索',
  'mainchat.renderKeyBanner.06': '没有它，提问照常，但查不到网上的新信息。',
  'mainchat.renderKeyBanner.07': '还差 1 个 Key 就能全用上',
  'mainchat.renderKeyBanner.08': '还差 {length} 个 Key 就能全用上',
  'mainchat.renderKeyBanner.09': '去配置 {label}',

  // ── mainchat.who ────────────────────────────────────────────────────
  'mainchat.who.01': '判读模型',

  // ── mainchat.send ────────────────────────────────────────────────────
  'mainchat.send.01': '还没填 {who} 的 API Key，先把 Key 填上再提问',

  // ── mainchat.onDone ────────────────────────────────────────────────────
  'mainchat.onDone.01': '这次没答上来，请重试。',

  // ── mainchat.appendKeyJumpIfNeeded ────────────────────────────────────────────────────
  'mainchat.appendKeyJumpIfNeeded.01': '去设置填 Key',

  // ── mainchat.failAssistantBubble ────────────────────────────────────────────────────
  'mainchat.failAssistantBubble.01': '没能问出去：{reason}',

  // ── mainchat.renderSaveButton ────────────────────────────────────────────────────
  'mainchat.renderSaveButton.01': '记录为知识卡片',
  'mainchat.renderSaveButton.02': '已记录为知识卡片',
  'mainchat.renderSaveButton.03': '这张卡之前就记过了：{title}',
  'mainchat.renderSaveButton.04': '已存成卡片：{title}（在「卡片」和「图谱」里都能看到）',
  'mainchat.renderSaveButton.05': '[ui:mainchat] 落卡 ok kid={knowledge_id} code={code}',
  'mainchat.renderSaveButton.06': '没能存成卡片：{e}',

  // ── mainchat.renderCopyButton ────────────────────────────────────────────────────
  'mainchat.renderCopyButton.01': '复制',
  'mainchat.renderCopyButton.02': '回答已复制',
  'mainchat.renderCopyButton.03': '复制失败，可以手动选中文字复制',

  // ── mainchat.renderUserTurn ────────────────────────────────────────────────────
  'mainchat.renderUserTurn.01': '粘贴的图片',

  // ── mainchat.loadImage ────────────────────────────────────────────────────
  'mainchat.loadImage.01': '这张图读不出来，换一张试试',

  // ── mainchat.fileToDataUrl ────────────────────────────────────────────────────
  'mainchat.fileToDataUrl.01': '读取图片失败',

  // ── mainchat.renderAttach ────────────────────────────────────────────────────
  'mainchat.renderAttach.01': '待发送的图片',
  'mainchat.renderAttach.02': '移除这张图',

  // ── mainchat.openClearDialog ────────────────────────────────────────────────────
  'mainchat.openClearDialog.01': '当前还没有对话内容',
  'mainchat.openClearDialog.02': '清除当前对话？',
  'mainchat.openClearDialog.03': '这会把本窗口的对话内容全部清掉，AI 也不再记得上面聊过什么。',
  'mainchat.openClearDialog.04': '已存成知识卡片的不受影响，仍在卡片和图谱里',
  'mainchat.openClearDialog.05': '清除后无法撤销，请确认',
  'mainchat.openClearDialog.06': '取消',
  'mainchat.openClearDialog.07': '清除',

  // ── mainchat.clearAll ────────────────────────────────────────────────────
  'mainchat.clearAll.01': '对话已清除',

  // ── mainchat.unmount ────────────────────────────────────────────────────
  'mainchat.unmount.01': '[ui:mainchat] 已在非 Tauri 环境卸载',

  // ── cardmenu.openModal ────────────────────────────────────────────────────
  'cardmenu.openModal.01': '操作失败：{e}',

  // ── cardmenu.openCardEditor ────────────────────────────────────────────────────
  'cardmenu.openCardEditor.01': '打开失败：{e}',
  'cardmenu.openCardEditor.02': '标题',
  'cardmenu.openCardEditor.03': '（留空则不改标题）',
  'cardmenu.openCardEditor.04': '正文（Markdown）',
  'cardmenu.openCardEditor.05': '文件名保持不变（{name}.md）。修改前的版本会先备份到备份目录。',
  'cardmenu.openCardEditor.06': '编辑卡片',
  'cardmenu.openCardEditor.07': '只改标题与正文；frontmatter 的其余字段原样保留。',
  'cardmenu.openCardEditor.08': '取消',
  'cardmenu.openCardEditor.09': '保存',
  'cardmenu.openCardEditor.10': '标题不能为空',
  'cardmenu.openCardEditor.11': '已保存',
  'cardmenu.openCardEditor.12': '保存失败：{e}',

  // ── cardmenu.openCardDelete ────────────────────────────────────────────────────
  'cardmenu.openCardDelete.01': '无法读取删除影响面：{e}',

  // ── cardmenu.rows ────────────────────────────────────────────────────
  'cardmenu.rows.01': '卡片',
  'cardmenu.rows.02': '文件',

  // ── cardmenu.openCardDelete ────────────────────────────────────────────────────
  'cardmenu.openCardDelete.02': '知识行',
  'cardmenu.openCardDelete.03': '知识行',
  'cardmenu.openCardDelete.04': '无（这张卡没有对应的库记录）',
  'cardmenu.openCardDelete.05': '下级卡片',
  'cardmenu.openCardDelete.06': '{child_count} 张（删除后上提一层）',
  'cardmenu.openCardDelete.07': '这张卡关联着 {sessions} 条会话、{messages} 条消息，删除会一并移除。',
  'cardmenu.openCardDelete.08': '卡片文件会先备份。',
  'cardmenu.openCardDelete.09': '这张卡没有关联会话，删除只影响卡片文件与库记录。文件会先备份。',
  'cardmenu.openCardDelete.10': '删除卡片',
  'cardmenu.openCardDelete.11': '请先核对影响面。删除前会自动备份 .md 文件。',
  'cardmenu.openCardDelete.12': '取消',
  'cardmenu.openCardDelete.13': '确认删除',
  'cardmenu.openCardDelete.14': '已删除（文件已备份）',
  'cardmenu.openCardDelete.15': '文件已删除，但库记录未删：{db_error}',
  'cardmenu.openCardDelete.16': '已删除（这张卡没有库记录，文件已备份）',
  'cardmenu.openCardDelete.17': '已删除（文件已备份）',
  'cardmenu.openCardDelete.18': '删除失败：{e}',

  // ── cardmenu.openCardBatchDelete ────────────────────────────────────────────────────
  'cardmenu.openCardBatchDelete.01': '没有选中卡片',
  'cardmenu.openCardBatchDelete.02': '…还有 {p1} 张',
  'cardmenu.openCardBatchDelete.03': '共 {length} 张。每张卡的文件都会先备份，删除后可以从备份目录找回。',
  'cardmenu.openCardBatchDelete.04': '批量删除 {length} 张卡片',
  'cardmenu.openCardBatchDelete.05': '确认后逐张删除；中途失败的会单独列出，不影响已成功的。',
  'cardmenu.openCardBatchDelete.06': '取消',
  'cardmenu.openCardBatchDelete.07': '删除这 {length} 张',
  'cardmenu.openCardBatchDelete.08': '已删除 {ok} 张（文件已备份）',
  'cardmenu.openCardBatchDelete.09': '已删除 {ok} 张，{length} 张失败',

  // ── cardmenu.openMenuAt ────────────────────────────────────────────────────
  'cardmenu.openMenuAt.01': '编辑',
  'cardmenu.openMenuAt.02': '删除',

  // ── carddetail.linkKeywordChips ────────────────────────────────────────────────────
  'carddetail.linkKeywordChips.01': '打开「{word}」的卡片',

  // ── carddetail.mountCardContent ────────────────────────────────────────────────────
  'carddetail.mountCardContent.01': '卡片标题',
  'carddetail.mountCardContent.02': '说明正文',
  'carddetail.mountCardContent.03': '要点 · {length}',
  'carddetail.mountCardContent.04': '圈选',
  'carddetail.mountCardContent.05': '原文：{quote}',
  'carddetail.mountCardContent.06': '圈选区域',
  'carddetail.mountCardContent.07': '编辑',
  'carddetail.mountCardContent.08': '修改标题与说明正文（关键词、图片、时间等不可改）',
  'carddetail.mountCardContent.09': '取消',
  'carddetail.mountCardContent.10': '放弃修改',
  'carddetail.mountCardContent.11': '保存',
  'carddetail.mountCardContent.12': '保存标题与说明正文（写回卡片文件）',
  'carddetail.mountCardContent.13': '制作于 {when}',
  'carddetail.mountCardContent.14': '保存中…',
  'carddetail.mountCardContent.15': '保存',
  'carddetail.mountCardContent.16': '保存失败：{e}',
  'carddetail.mountCardContent.17': '原文（可回看）',

  // ── carddetail.mountAskArea ────────────────────────────────────────────────────
  'carddetail.mountAskArea.01': '接着问这张卡…',
  'carddetail.mountAskArea.02': '追问这张卡',
  'carddetail.mountAskArea.03': '追问',

  // ── carddetail.reloadList ────────────────────────────────────────────────────
  'carddetail.reloadList.01': '追问过 {length} 条',
  'carddetail.reloadList.02': '（无标题的追问）',
  'carddetail.reloadList.03': '打开这条追问的卡片',

  // ── carddetail.submit ────────────────────────────────────────────────────
  'carddetail.submit.01': '追问中…',
  'carddetail.submit.02': '追问失败：{e}',
  'carddetail.submit.03': '追问',

  // ── carddetail.handle ────────────────────────────────────────────────────
  'carddetail.handle.01': '知识卡片',
  'carddetail.handle.02': '卡片',
  'carddetail.handle.03': '卡片加载失败',

  // ── carddetail.openCardDetail ────────────────────────────────────────────────────
  'carddetail.openCardDetail.01': '详情加载失败（{fallbackTitle}）：{e}',

  // ── reader.FORMAT_LABEL ────────────────────────────────────────────────────
  'reader.FORMAT_LABEL.01': '固定版式',
  'reader.FORMAT_LABEL.02': '富文本',
  'reader.FORMAT_LABEL.03': '标记文本',
  'reader.FORMAT_LABEL.04': '网页',
  'reader.FORMAT_LABEL.05': '纯文本',
  'reader.FORMAT_LABEL.06': '图片',
  'reader.FORMAT_LABEL.07': 'Word 文档',
  'reader.FORMAT_LABEL.08': '表格',
  'reader.FORMAT_LABEL.09': '演示文稿',
  'reader.FORMAT_LABEL.10': '源码',
  'reader.FORMAT_LABEL.11': '电子书',
  'reader.FORMAT_LABEL.12': '数据文件',
  'reader.FORMAT_LABEL.13': '认不出的格式',

  // ── reader.COLOR_NAME ────────────────────────────────────────────────────
  'reader.COLOR_NAME.01': '墨黑',
  'reader.COLOR_NAME.02': '红',
  'reader.COLOR_NAME.03': '蓝',
  'reader.COLOR_NAME.04': '绿',
  'reader.COLOR_NAME.05': '紫',
  'reader.COLOR_NAME.06': '橙',
  'reader.COLOR_NAME.07': '琥珀黄',
  'reader.COLOR_NAME.08': '薄荷绿',
  'reader.COLOR_NAME.09': '天蓝',
  'reader.COLOR_NAME.10': '粉',
  'reader.COLOR_NAME.11': '亮橙',
  'reader.COLOR_NAME.12': '淡紫',
  'reader.COLOR_NAME.13': '深蓝',

  // ── reader.KINDS ────────────────────────────────────────────────────
  'reader.KINDS.01': '名词 / 术语',
  'reader.KINDS.02': '公式',
  'reader.KINDS.03': '图',
  'reader.KINDS.04': '题',
  'reader.KINDS.05': '句子（兜底）',

  // ── reader.renderEmpty ────────────────────────────────────────────────────
  'reader.renderEmpty.01': '\n      <h1 class="page-title">阅读</h1>\n      <p>还没选择要读的文档。请从学习区上传或打开一份文档后再进入本页。</p>\n    ',

  // ── reader.renderDoc ────────────────────────────────────────────────────
  'reader.renderDoc.01': '显示圈选 / 隐藏圈选',
  'reader.renderDoc.02': '显示圈选 / 隐藏圈选',
  'reader.renderDoc.03': '第 {page} 页、覆盖 {p1}%、{length} 个点',
  'reader.renderDoc.04': '这份文档没能渲染出来：{e}',

  // ── reader.restoreReadPosition ────────────────────────────────────────────────────
  'reader.restoreReadPosition.01': '没能跳回第 {wantPage} 页（这份文档还在加载），先从当前位置看',

  // ── reader.applySearchHit ────────────────────────────────────────────────────
  'reader.applySearchHit.01': '第 {page} 页还没画出来，稍等一下',
  'reader.applySearchHit.02': '（正在找「{hitQuery}」）',
  'reader.applySearchHit.03': '这一处的原文在这个版本里找不到了（文档可能改过）',
  'reader.applySearchHit.04': '：搜的是「{hitQuery}」',

  // ── reader.renderProductPages ────────────────────────────────────────────────────
  'reader.renderProductPages.01': '老批注已搬到新位置（{length} 页有内容）。',

  // ── reader.showNotPrepared ────────────────────────────────────────────────────
  'reader.showNotPrepared.01': '这个文件是空的（0 字节）—— 里面什么都没有，所以没有可显示的内容。',
  'reader.showNotPrepared.02': '这是一份扫描件 —— 没有可提取的文字层，所以页面上没有可点的文字。',
  'reader.showNotPrepared.03': '这份文档没有可提取的文字，暂时点不动。',
  'reader.showNotPrepared.04': '用工具栏的「套索」圈住想问的内容（一块图、一段式子都行）—— 圈完就会弹出一张解释卡。套索不依赖文字层，扫描页照样能用。',
  'reader.showNotPrepared.05': '（没能判断这份文档是不是扫描件：{degraded}）',

  // ── reader.appendCard ────────────────────────────────────────────────────
  'reader.appendCard.01': '这条痕迹没有关联卡片（当时没出卡，或卡已被移出记忆库）—— 按 Alt+1 重新圈这块内容就行。',

  // ── reader.mountInkForPage ────────────────────────────────────────────────────
  'reader.mountInkForPage.01': '第 {pageNo} 页写不上字（手写层没挂上）：{e}',

  // ── reader.mk ────────────────────────────────────────────────────
  'reader.mk.01': '已回到查看',

  // ── reader.buildAnnotToolbar ────────────────────────────────────────────────────
  'reader.buildAnnotToolbar.01': '笔（再点一下回到查看）',
  'reader.buildAnnotToolbar.02': '荧光笔（再点一下回到查看）',
  'reader.buildAnnotToolbar.03': '橡皮（再点一下回到查看）',
  'reader.buildAnnotToolbar.04': '撤销上一笔（Ctrl+Z）',
  'reader.buildAnnotToolbar.05': '撤销上一笔',
  'reader.buildAnnotToolbar.06': '删除圈选',

  // ── reader.buildInkBox ────────────────────────────────────────────────────
  'reader.buildInkBox.01': '笔盒：更多颜色和粗细',
  'reader.buildInkBox.02': '笔盒：更多颜色和粗细',
  'reader.buildInkBox.03': '笔盒（颜色和粗细）',

  // ── reader.paintInkBox ────────────────────────────────────────────────────
  'reader.paintInkBox.01': '橡皮粗细',
  'reader.paintInkBox.02': '橡皮粗细：{p1}',
  'reader.paintInkBox.03': '用颜色 {c}',
  'reader.paintInkBox.04': '{p1}粗细：{p2}',
  'reader.paintInkBox.05': '荧光笔',
  'reader.paintInkBox.06': '普通笔',
  'reader.paintInkBox.07': '换成普通笔',
  'reader.paintInkBox.08': '换成荧光笔',

  // ── reader.out ────────────────────────────────────────────────────
  'reader.out.01': '缩小 10%（Ctrl+滚轮也可以）',

  // ── reader.buildZoomControls ────────────────────────────────────────────────────
  'reader.buildZoomControls.01': '点一下回到适合宽度（100%）',
  'reader.buildZoomControls.02': '点一下回到适合宽度（100%）',
  'reader.buildZoomControls.03': '当前倍率，点一下回到适合宽度',

  // ── reader.inBtn ────────────────────────────────────────────────────
  'reader.inBtn.01': '放大 10%（Ctrl+滚轮也可以）',

  // ── reader.attachPinch ────────────────────────────────────────────────────
  'reader.attachPinch.01': '已经放到最大（300%）',
  'reader.attachPinch.02': '已经缩到最小（50%）',

  // ── reader.paintColorGroup ────────────────────────────────────────────────────
  'reader.paintColorGroup.01': '{p1}颜色：{name}',
  'reader.paintColorGroup.02': '荧光笔',
  'reader.paintColorGroup.03': '笔',
  'reader.paintColorGroup.04': '{p1}颜色 {name}',

  // ── reader.paintSizeGroup ────────────────────────────────────────────────────
  'reader.paintSizeGroup.01': '{p1}粗细：{p2}',
  'reader.paintSizeGroup.02': '橡皮',
  'reader.paintSizeGroup.03': '荧光笔',
  'reader.paintSizeGroup.04': '笔',
  'reader.paintSizeGroup.05': '粗细 {p1}',

  // ── reader.buildTextboxButton ────────────────────────────────────────────────────
  'reader.buildTextboxButton.01': '文本框（点一下在当前这页放一个，双击改文字）',
  'reader.buildTextboxButton.02': '添加文本框',

  // ── reader.createTextboxHere ────────────────────────────────────────────────────
  'reader.createTextboxHere.01': '文本框没能放上（{e}）',
  'reader.createTextboxHere.02': '已放上文本框 · 选中后可在小条里换外观',

  // ── reader.buildImageButton ────────────────────────────────────────────────────
  'reader.buildImageButton.01': '插入图片（选完可以在纸上拖动、拖角缩放、拖圆点旋转）',
  'reader.buildImageButton.02': '插入图片',

  // ── reader.insertImageHere ────────────────────────────────────────────────────
  'reader.insertImageHere.01': '图片没能插上（{e}）',

  // ── reader.buildPinButton ────────────────────────────────────────────────────
  'reader.buildPinButton.01': '标注钉点（点一下放一颗，点开写内容，长按拖动位置）',
  'reader.buildPinButton.02': '添加标注钉点',

  // ── reader.addPinHere ────────────────────────────────────────────────────
  'reader.addPinHere.01': '钉点没能放上（{e}）',

  // ── reader.buildFitButton ────────────────────────────────────────────────────
  'reader.buildFitButton.01': '适合整页（一眼看完整页）',
  'reader.buildFitButton.02': '适合整页',

  // ── reader.buildImmersiveButton ────────────────────────────────────────────────────
  'reader.buildImmersiveButton.01': '这台机器上没能切进全屏（窗口权限没开）',
  'reader.buildImmersiveButton.02': '退出沉浸（Esc）',
  'reader.buildImmersiveButton.03': '沉浸 / 全屏',
  'reader.buildImmersiveButton.04': '退出沉浸阅读',
  'reader.buildImmersiveButton.05': '进入沉浸阅读',

  // ── reader.paintImmersiveButton ────────────────────────────────────────────────────
  'reader.paintImmersiveButton.01': '退出沉浸（Esc）',
  'reader.paintImmersiveButton.02': '沉浸 / 全屏',
  'reader.paintImmersiveButton.03': '退出沉浸阅读',
  'reader.paintImmersiveButton.04': '进入沉浸阅读',

  // ── reader.nudgeZoom ────────────────────────────────────────────────────
  'reader.nudgeZoom.01': '已经放到最大（300%）',
  'reader.nudgeZoom.02': '已经缩到最小（50%）',

  // ── reader.resetZoom ────────────────────────────────────────────────────
  'reader.resetZoom.01': '现在就是适合宽度',

  // ── reader.zoomToFitPage ────────────────────────────────────────────────────
  'reader.zoomToFitPage.01': '这种格式没有固定页，按适合宽度显示',
  'reader.zoomToFitPage.02': '还没画出页面，稍等一下再试',

  // ── reader.applyFitPage ────────────────────────────────────────────────────
  'reader.applyFitPage.01': '量不到这一页的大小，先按适合宽度显示',
  'reader.applyFitPage.02': '适合整页需要 {p1}，已按 {p2} 显示',
  'reader.applyFitPage.03': '（倍率只能 {p1} – {p2}）',

  // ── reader.setZoom ────────────────────────────────────────────────────
  'reader.setZoom.01': '再放大就模糊了（这张图最多清晰到 {p1}）',
  'reader.setZoom.02': '已经是这张图最清晰的程度了（{p1}）',

  // ── reader.buildBookmarkButton ────────────────────────────────────────────────────
  'reader.buildBookmarkButton.01': '加书签 · 记住现在读到的位置（之后从「目录 → 书签」点回来）',
  'reader.buildBookmarkButton.02': '加书签：记住现在读到的位置',

  // ── reader.buildNavButton ────────────────────────────────────────────────────
  'reader.buildNavButton.01': '目录 / 缩略图',
  'reader.buildNavButton.02': '打开目录与缩略图',

  // ── reader.buildBackButton ────────────────────────────────────────────────────
  'reader.buildBackButton.01': '返回学习区（这本书记住读到哪一页）',
  'reader.buildBackButton.02': '返回学习区',

  // ── reader.jumpTo ────────────────────────────────────────────────────
  'reader.jumpTo.01': '第 {page} 页还没画出来，稍等一下再点',
  'reader.jumpTo.02': '第 {p1} 章还没准备好，稍等一下再点',

  // ── reader.bookmarkLabel ────────────────────────────────────────────────────
  'reader.bookmarkLabel.01': '第 {page} 页（约 {p1}%）',
  'reader.bookmarkLabel.02': '第 {page} 页',
  'reader.bookmarkLabel.03': '读到 {p1}% 附近',

  // ── reader.addBookmark ────────────────────────────────────────────────────
  'reader.addBookmark.01': '这一页还没画好，稍等一下再加书签',
  'reader.addBookmark.02': '没加书签',
  'reader.addBookmark.03': '已加书签：{p1}',
  'reader.addBookmark.04': '加书签失败：{e}',

  // ── reader.suggestBookmarkLabel ────────────────────────────────────────────────────
  'reader.suggestBookmarkLabel.01': '第 {page} 页（约 {p1}%）',
  'reader.suggestBookmarkLabel.02': '第 {page} 页',
  'reader.suggestBookmarkLabel.03': '读到 {p1}% 附近',

  // ── reader.askBookmarkLabel ────────────────────────────────────────────────────
  'reader.askBookmarkLabel.01': '加一条书签',
  'reader.askBookmarkLabel.02': '名字可以留空 —— 留空就用下面的默认名。',
  'reader.askBookmarkLabel.03': '书签名字（可留空）',
  'reader.askBookmarkLabel.04': '取消',
  'reader.askBookmarkLabel.05': '加书签',

  // ── reader.jumpToBookmark ────────────────────────────────────────────────────
  'reader.jumpToBookmark.01': '第 {page} 页还没画出来，稍等一下再点',

  // ── reader.removeBookmark ────────────────────────────────────────────────────
  'reader.removeBookmark.01': '已删掉书签「{p1}」',

  // ── reader.undoInk ────────────────────────────────────────────────────
  'reader.undoInk.01': '撤销失败：{e}',

  // ── reader.openCardByCode ────────────────────────────────────────────────────
  'reader.openCardByCode.01': '这条痕迹没有关联卡片（当时没出卡，或卡已被移出记忆库）—— 按 Alt+1 重新圈这块内容就行。',
  'reader.openCardByCode.02': '正在从记忆库取回这张卡…',

  // ── reader.handleOpenCardError ────────────────────────────────────────────────────
  'reader.handleOpenCardError.01': '这张卡已不在记忆库中 —— 按 Alt+1 重新圈这块内容就行。',
  'reader.handleOpenCardError.02': '打开这张卡失败：{msg}',

  // ── reader.removeRegionMarker ────────────────────────────────────────────────────
  'reader.removeRegionMarker.01': '已移除圈选 · 卡片还在记忆库里（按 Alt+1 重圈同一块可再取回）',
  'reader.removeRegionMarker.02': '这条圈选已经不在了（可能刚刚被删过）。',
  'reader.removeRegionMarker.03': '移除圈选失败：{e}',

  // ── reader.toggleRegions ────────────────────────────────────────────────────
  'reader.toggleRegions.01': '隐藏圈选痕迹',
  'reader.toggleRegions.02': '显示圈选痕迹',
  'reader.toggleRegions.03': '已显示圈选痕迹 · 点一下痕迹就能打开那张卡，右键可删除',
  'reader.toggleRegions.04': '已隐藏圈选痕迹（痕迹还在，再按一下就能看见）',

  // ── reader.applyRegionsPref ────────────────────────────────────────────────────
  'reader.applyRegionsPref.01': '隐藏圈选痕迹',
  'reader.applyRegionsPref.02': '显示圈选痕迹',

  // ── reader.setProgress ────────────────────────────────────────────────────
  'reader.setProgress.01': '按需加载：已显示 {done}/{total} 页 —— 现在就能读，',
  'reader.setProgress.02': '其余页滚动到时自动加载（不必等全部画完）',
  'reader.setProgress.03': '正在打开成品 —— 打开后滚到哪读到哪',
  'reader.setProgress.04': '正在渲染原文 {done}/{total} 页（{pct}%）—— 已渲好的页现在就能点',
  'reader.setProgress.05': '正在准备原文…',

  // ── reader.unmount ────────────────────────────────────────────────────
  'reader.unmount.01': '离开阅读页',

  // ── study.humanStats ────────────────────────────────────────────────────
  'study.humanStats.01': '{bitmapPages} 页位图',
  'study.humanStats.02': '{ocrPages} 页 OCR',
  'study.humanStats.03': '共 {p1}',
  'study.humanStats.04': '没有可清理的缓存',

  // ── study.render ────────────────────────────────────────────────────
  'study.render.01': '搜索文档名或正文',
  'study.render.02': '搜索文档名或正文',
  'study.render.03': '上传文档',
  'study.render.04': '新建分组',
  'study.render.05': '新建分组',
  'study.render.06': '新建分组',
  'study.render.07': '多选',
  'study.render.08': '多选',
  'study.render.09': '多选',
  'study.render.10': '设置',
  'study.render.11': '书架设置',
  'study.render.12': '设置',
  'study.render.13': '松开就把文档加进书架',
  'study.render.14': '支持 PDF、Markdown、图片',

  // ── study.refresh ────────────────────────────────────────────────────
  'study.refresh.01': '读取文档清单失败：{e}',
  'study.refresh.02': '分组读取失败（暂时按未分组显示）：{e}',

  // ── study.items ────────────────────────────────────────────────────
  'study.items.01': '换封面…',

  // ── study.openCoverMenu ────────────────────────────────────────────────────
  'study.openCoverMenu.01': '恢复自动封面',

  // ── study.openCardMenu ────────────────────────────────────────────────────
  'study.openCardMenu.01': '编辑标签（{tagCount}）…',
  'study.openCardMenu.02': '加标签…',
  'study.openCardMenu.03': '收起清理面板',
  'study.openCardMenu.04': '清理离线数据…',

  // ── study.pickCoverImage ────────────────────────────────────────────────────
  'study.pickCoverImage.01': '读不出这张图：{p1}',
  'study.pickCoverImage.02': '这张图读出来是空的，换一张试试。',
  'study.pickCoverImage.03': '已给《{name}》换封面。',
  'study.pickCoverImage.04': '换封面失败：{e}',

  // ── study.clearCover ────────────────────────────────────────────────────
  'study.clearCover.01': '已恢复《{name}》的自动封面。',
  'study.clearCover.02': '恢复自动封面失败：{e}',

  // ── study.paintTagbar ────────────────────────────────────────────────────
  'study.paintTagbar.01': '标签',
  'study.paintTagbar.02': '全部',

  // ── study.openTagEditor ────────────────────────────────────────────────────
  'study.openTagEditor.01': '「{name}」的标签',
  'study.openTagEditor.02': '标签用来跨分组标记同一类文档（比如「期末」「错题」）。分组只能有一个，标签可以有多个。',
  'study.openTagEditor.03': '打一个标签，回车加上',
  'study.openTagEditor.04': '加上',
  'study.openTagEditor.05': '取消',
  'study.openTagEditor.06': '保存',

  // ── study.paintList ────────────────────────────────────────────────────
  'study.paintList.01': '还没有标签。',
  'study.paintList.02': '点一下去掉这个标签',

  // ── study.addNow ────────────────────────────────────────────────────
  'study.addNow.01': '已经有「{v}」这个标签了。',
  'study.addNow.02': '一本书最多 {MAX_TAGS_PER_DOC} 个标签 —— 再多就扫不过来了。',

  // ── study.openTagEditor ────────────────────────────────────────────────────
  'study.openTagEditor.07': '保存中…',
  'study.openTagEditor.08': '已保存「{name}」的标签：{p1}',
  'study.openTagEditor.10': '保存',
  'study.openTagEditor.11': '保存失败：{e}',

  // ── study.paintSearchBody ────────────────────────────────────────────────────
  'study.paintSearchBody.01': '正文搜索失败：{searchErr}',
  'study.paintSearchBody.02': '正在正文里找「{p1}」…',
  'study.paintSearchBody.03': '还没有建立正文索引，所以搜索只看得到文件名。点右边「建立正文索引」开始（一次性，之后自动更新）。',
  'study.paintSearchBody.04': '建立正文索引',
  'study.paintSearchBody.05': '正文里没有找到「{q}」（已索引 {indexedDocs} 份文档）。',
  'study.paintSearchBody.06': '正文里没有找到「{q}」。',
  'study.paintSearchBody.07': '正文里找到 {total} 处，先显示前 {length} 处（用 {tookMs} 毫秒）',
  'study.paintSearchBody.08': '正文里找到 {total} 处（用 {tookMs} 毫秒）',
  'study.paintSearchBody.09': '打开并跳到这一处',
  'study.paintSearchBody.10': '第 {page} 页',
  'study.paintSearchBody.11': '正文',

  // ── study.buildIndexAndRetry ────────────────────────────────────────────────────
  'study.buildIndexAndRetry.01': '正在建立…',

  // ── study.paintFilebar ────────────────────────────────────────────────────
  'study.paintFilebar.01': '搜索「{q}」',
  'study.paintFilebar.02': '清除搜索与筛选',
  'study.paintFilebar.03': '只看：{p1}',

  // ── study.SORT_TEXT ────────────────────────────────────────────────────
  'study.SORT_TEXT.01': '导入时间',
  'study.SORT_TEXT.02': '最后阅读时间',
  'study.SORT_TEXT.03': '书名',
  'study.SORT_TEXT.04': '文件大小',
  'study.SORT_TEXT.05': '页数',

  // ── study.paintShelfCount ────────────────────────────────────────────────────
  'study.paintShelfCount.01': '{p1} {p2} · 共 {length} 本',

  // ── study.name ────────────────────────────────────────────────────
  'study.name.01': '新分组叫什么名字？（最多 24 个字）',

  // ── study.promptCreateGroup ────────────────────────────────────────────────────
  'study.promptCreateGroup.01': '已新建分组「{trimmed}」',
  'study.promptCreateGroup.02': '新建分组失败：{e}',

  // ── study.name ────────────────────────────────────────────────────
  'study.name.02': '重命名分组',

  // ── study.promptRenameGroup ────────────────────────────────────────────────────
  'study.promptRenameGroup.01': '重命名失败：{e}',

  // ── study.ok ────────────────────────────────────────────────────
  'study.ok.01': '删除分组「{name}」？\n\n分组里的文档**不会被删除**，它们会回到「未分组」。',

  // ── study.confirmDeleteGroup ────────────────────────────────────────────────────
  'study.confirmDeleteGroup.01': '已删除分组「{name}」，{moved} 份文档回到未分组',
  'study.confirmDeleteGroup.02': '已删除分组「{name}」',
  'study.confirmDeleteGroup.03': '删除分组失败：{e}',

  // ── study.reorder ────────────────────────────────────────────────────
  'study.reorder.01': '调整分组顺序失败：{e}',

  // ── study.moveDocTo ────────────────────────────────────────────────────
  'study.moveDocTo.01': '移动失败：{e}',

  // ── study.tail ────────────────────────────────────────────────────
  'study.tail.01': '（离线页面缓存会一并清掉，那部分**不进回收站**，下次打开要重新加工；知识卡保留。）',
  'study.tail.02': '（已生成的离线页面与知识卡都会留着。）',

  // ── study.ok ────────────────────────────────────────────────────
  'study.ok.02': '删除「{name}」？\n\n文件会移进回收站，之后可以在「设置 → 维护 → 回收站」里找回。\n{tail}',

  // ── study.confirmDeleteDoc ────────────────────────────────────────────────────
  'study.confirmDeleteDoc.01': '已移进回收站「{name}」',
  'study.confirmDeleteDoc.02': '删除失败：{e}',

  // ── study.offlineEntry ────────────────────────────────────────────────────
  'study.offlineEntry.01': '清理这份文档的离线页面缓存（不删文档、不删知识卡）',
  'study.offlineEntry.02': '收起',
  'study.offlineEntry.03': '清理离线',
  'study.offlineEntry.04': '正在统计占用…',
  'study.offlineEntry.05': '只清离线页面，已经出过的卡片不会被删。',
  'study.offlineEntry.06': '点「清理离线」会先统计占用，再让你确认。',

  // ── study.toggleOfflinePanel ────────────────────────────────────────────────────
  'study.toggleOfflinePanel.01': '正在统计「{name}」的离线占用…',
  'study.toggleOfflinePanel.02': '读取占用失败：{e}',

  // ── study.offlineConfirm ────────────────────────────────────────────────────
  'study.offlineConfirm.01': '确认清理',
  'study.offlineConfirm.02': '正在清理「{name}」的离线缓存…',
  'study.offlineConfirm.03': '已清理 {p1}',
  'study.offlineConfirm.04': '已清理「{name}」：{p1}',
  'study.offlineConfirm.05': '清理失败：{e}',

  // ── study.toggleSelect ────────────────────────────────────────────────────
  'study.toggleSelect.01': '「{name}」是内置样例，不能选（它删不掉）。',

  // ── study.paintBulkBar ────────────────────────────────────────────────────
  'study.paintBulkBar.01': '已选 {p1} 份',
  'study.paintBulkBar.02': '全选',
  'study.paintBulkBar.03': '反选',
  'study.paintBulkBar.04': '删除所选',
  'study.paintBulkBar.05': '退出多选',

  // ── study.ok ────────────────────────────────────────────────────
  'study.ok.03': '删除所选的 {n} 份文档？\n\n文件会移进回收站，之后可以在「设置 → 维护 → 回收站」里找回。',
  'study.ok.04': '\n（离线页面与知识卡默认保留；想连离线缓存一起清，请逐本删除。）',

  // ── study.deleteSelected ────────────────────────────────────────────────────
  'study.deleteSelected.01': '已移进回收站 {done} 份文档',
  'study.deleteSelected.02': '删除 {done} 份成功，{length} 份失败：{p1}',

  // ── study.fillBitmaps ────────────────────────────────────────────────────
  'study.fillBitmaps.01': '「{name}」已开始制作离线页面，做完会在卡片上显示。',

  // ── study.cancelJob ────────────────────────────────────────────────────
  'study.cancelJob.01': '已请求停止「{name}」的制作，已经做好的页会保留。',

  // ── study.who ────────────────────────────────────────────────────
  'study.who.01': '另一本书',
  'study.who.02': '另一本书',

  // ── study.cancelJob ────────────────────────────────────────────────────
  'study.cancelJob.02': '「{name}」现在没有在做，正在做的是「{who}」。要停它请到那张卡片上点「取消制作」。',
  'study.cancelJob.03': '「{name}」的制作已经结束了，没有什么可取消的。',

  // ── study.where ────────────────────────────────────────────────────
  'study.where.01': '还在排队（等前面那份做完）',
  'study.where.02': '正在加工',

  // ── study.open ────────────────────────────────────────────────────
  'study.open.01': '「{name}」{where}，做完就能打开 —— 现在进去会有页是空的。',
  'study.open.02': '「{name}」还没加工完（本机已有 {pagesCached}{p1} 页），正在准备 —— 做完就能打开，以后都不用等。',

  // ── study.importFiles ────────────────────────────────────────────────────
  'study.importFiles.01': '上一次导入还没完成，请稍候…',
  'study.importFiles.02': '正在导入 {name}（{p1}/{length}）…',
  'study.importFiles.03': '已导入 {length} 份文档。',
  'study.importFiles.04': '已导入 {length} 份，第 {p1} 份起失败：{e}',
  'study.importFiles.05': '导入失败：{e}',

  // ── study.importPaths ────────────────────────────────────────────────────
  'study.importPaths.01': '上一次导入还没完成，请稍候…',
  'study.importPaths.02': '正在导入 {p1}（{p2}/{length}）…',
  'study.importPaths.03': '已导入 {length} 份文档。',
  'study.importPaths.04': '已导入 {length} 份，第 {p1} 份起失败：{e}',
  'study.importPaths.05': '导入失败：{e}',

  // ── study.openTagEditor ────────────────────────────────────────────────────
  'study.openTagEditor.12': '（已清空）',

  // ── study.paintShelfCount ────────────────────────────────────────────────────
  'study.paintShelfCount.02': '导入时间',
  'study.paintShelfCount.03': '正序',
  'study.paintShelfCount.04': '倒序',

  // ── graph.REL_TYPES ────────────────────────────────────────────────────
  'graph.REL_TYPES.01': '父级',
  'graph.REL_TYPES.02': '子级',
  'graph.REL_TYPES.03': '相关',
  'graph.REL_TYPES.04': '拆解',
  'graph.REL_TYPES.05': '回答',
  'graph.REL_TYPES.06': '链接',
  'graph.REL_TYPES.07': '前置',
  'graph.REL_TYPES.08': '支持',
  'graph.REL_TYPES.09': '反驳',

  // ── graph.render ────────────────────────────────────────────────────
  'graph.render.01': '全部标签',
  'graph.render.02': '把"意思很接近的两张卡"用最淡的虚线连起来。\n只连同一个学科里的单关键词卡；相似度门槛可以在设置里改（默认 0.70）。\n点一根这样的线，会问你要不要生成一张"把两者联系起来"的卡片。',

  // ── graph.simText ────────────────────────────────────────────────────
  'graph.simText.01': '相似连线',

  // ── graph.render ────────────────────────────────────────────────────
  'graph.render.03': '重新读取图谱数据并重画，同时把画面缩放到刚好装下整张图。\n拖歪了、放大过头了、或者怀疑图没跟上最新改动，都点这一颗。\n只重新读数据，不会重新判断卡片该住哪个名词（那要点「重新绘制」）。',
  'graph.render.04': '刷新',
  'graph.render.05': '让所有卡片重新判断一次该住在学科树的哪个名词下面。\n会调用模型（每张卡一次请求，消耗少量 token），大约每张卡 1 秒。\n不会删除任何卡片，只是重新排位置。',

  // ── graph.redrawText ────────────────────────────────────────────────────
  'graph.redrawText.01': '重新绘制',

  // ── graph.load ────────────────────────────────────────────────────
  'graph.load.01': '加载图谱数据…',
  'graph.load.02': '加载图谱失败：',
  'graph.load.03': '加载失败',

  // ── graph.syncGhost ────────────────────────────────────────────────────
  'graph.syncGhost.01': '有 {n} 张卡只有记录、没有文件，已在图上隐藏 · 点这里看清单',

  // ── graph.showGhostList ────────────────────────────────────────────────────
  'graph.showGhostList.01': '下面这些卡数据库里有记录，但磁盘上没有卡片文件，所以点开是空的。已在图上隐藏，不影响其它卡片。',
  'graph.showGhostList.02': '（无标题 · #{id}）',
  'graph.showGhostList.03': '（还有 {p1} 张没列出来）',
  'graph.showGhostList.04': '原因：这些卡在建立时只写进了记录，卡片正文没有存下来，所以补不回来。想要它们，请重新圈选一次。',
  'graph.showGhostList.05': '有 {p1} 张卡只有记录、没有文件',
  'graph.showGhostList.06': '知道了',

  // ── graph.human ────────────────────────────────────────────────────
  'graph.human.01': '约 {p1} 分钟',
  'graph.human.02': '约 {secs} 秒',

  // ── graph.ok ────────────────────────────────────────────────────
  'graph.ok.01': '是否进行重新自动绘制？',
  'graph.ok.02': '这次要重新判断 {willDo} 张卡，{human}',
  'graph.ok.03': '这次要重新判断所有卡片，大约几十秒到一分钟',
  'graph.ok.04': '每张卡都会向当前模型请求一次。如果使用在线服务，卡片内容会发给服务商，可能产生费用。',
  'graph.ok.05': '不会删除任何卡片，只是让每张卡重新找一次位置。',
  'graph.ok.06': '开始绘制',

  // ── graph.old ────────────────────────────────────────────────────
  'graph.old.01': '重新绘制',

  // ── graph.runRedraw ────────────────────────────────────────────────────
  'graph.runRedraw.01': '绘制中…',
  'graph.runRedraw.02': '正在重新绘制…（可以继续看别的页面，这里会自己刷新）',
  'graph.runRedraw.03': '正在重新绘制…还剩 {pending} 张没排完（已排 {placed} 张）',
  'graph.runRedraw.04': '重新绘制失败：',

  // ── graph.old ────────────────────────────────────────────────────
  'graph.old.02': '相似连线',

  // ── graph.ensureVectors ────────────────────────────────────────────────────
  'graph.ensureVectors.01': '相似连线需要电脑上的向量模型，这台设备上没有，暂时用不了',
  'graph.ensureVectors.02': '算向量…',
  'graph.ensureVectors.03':
    '有 {n} 个关键词不在中文向量模型里，这些卡没有相似连线 —— 不是故障',

  // ── graph.ok ────────────────────────────────────────────────────
  'graph.ok.07': '是否探寻这两个词之间的联系？',
  'graph.ok.08': '「{ka}」与「{kb}」 · 相似度 {p1}',
  'graph.ok.09': '会调用一次模型写一张新卡片（消耗少量 token，大约几秒到十几秒）。',
  'graph.ok.10': '生成后它会成为图谱上的一根线，点那根线就能打开它。',
  'graph.ok.11': '相似度只是个参考，不是结论 —— 联系是否成立，由这张卡自己说清楚。',
  'graph.ok.12': '开始探寻',

  // ── graph.busy ────────────────────────────────────────────────────
  'graph.busy.01': '正在写这张卡片…',
  'graph.busy.02': '「{ka}」与「{kb}」的联系，通常几秒到十几秒',

  // ── graph.askBridge ────────────────────────────────────────────────────
  'graph.askBridge.01': '已生成「{ka} 与 {kb} 的联系」，图上多了一根线',
  'graph.askBridge.02': '「{ka} 与 {kb} 的联系」之前就有了，直接打开',
  'graph.askBridge.03': '没能写成这张卡片',

  // ── graph.confirmModal ────────────────────────────────────────────────────
  'graph.confirmModal.01': '取消',

  // ── graph.alertModal ────────────────────────────────────────────────────
  'graph.alertModal.01': '知道了',

  // ── graph.busyModal ────────────────────────────────────────────────────
  'graph.busyModal.01': '这一步要等模型把字写完，请不要关掉应用。',

  // ── graph.selectNode ────────────────────────────────────────────────────
  'graph.selectNode.01': '这个点已经不在最新数据里了，点「刷新」重画一次',

  // ── graph.openCardPanel ────────────────────────────────────────────────────
  'graph.openCardPanel.01': '这张卡没有编号，打不开',
  'graph.openCardPanel.02': '节点「{p1}」在数据库里没有卡片编号，所以定位不到对应的文件。这通常是升级前的老数据留下的，建议点「刷新」后重试；还不行就重新圈选一次。',
  'graph.openCardPanel.04': '这张桥卡还没写到磁盘上',
  'graph.openCardPanel.05': '卡片已经记下了，但文件还没落盘。等一两秒再点那条线试试。',
  'graph.openCardPanel.06': '这张卡只有记录，没有文件',
  'graph.openCardPanel.07': '「{p1}」在数据库里有记录，但磁盘上没有对应的卡片文件，所以打不开。它的正文当时没有存下来，补不回来 —— 想要它请重新圈选一次。其它卡片不受影响。',
  'graph.openCardPanel.09': '编辑这张卡',
  'graph.openCardPanel.10': '学科卡的说明由应用自带，不能修改',
  'graph.openCardPanel.11': '元数据与关系',

  // ── graph.renderDrawer ────────────────────────────────────────────────────
  'graph.renderDrawer.01': '谱系',
  'graph.renderDrawer.02': '元数据与关系',
  'graph.renderDrawer.03': '关闭详情',
  'graph.renderDrawer.04': '关闭',
  'graph.renderDrawer.05': '标题',
  'graph.renderDrawer.06': '摘要',
  'graph.renderDrawer.07': '在学科树里的位置',
  'graph.renderDrawer.08': '图上只画已经有卡片的那几层，中间还没有卡的名词是藏起来的。',
  'graph.renderDrawer.09': '概念关键词',
  'graph.renderDrawer.10': '这张卡还没有关键词（早期卡片未抽取）',
  'graph.renderDrawer.11': '谱系',
  'graph.renderDrawer.12': '元数据',
  'graph.renderDrawer.13': '关系',
  'graph.renderDrawer.14': '选择目标节点…',
  'graph.renderDrawer.15': 'polarity（support/rebut 必填）',
  'graph.renderDrawer.16': '添加关系',
  'graph.renderDrawer.17': '请先选择目标节点',
  'graph.renderDrawer.18': '添加关系失败：',

  // ── graph.renderRelations ────────────────────────────────────────────────────
  'graph.renderRelations.01': '暂无显式关系。可在下方添加，或采纳 AI 建议。',
  'graph.renderRelations.02': '关系权重（必须为正数，越大表示关联越强）',
  'graph.renderRelations.03': '关系权重',

  // ── graph.commitWeight ────────────────────────────────────────────────────
  'graph.commitWeight.01': '权重必须是正数',
  'graph.commitWeight.02': '权重更新失败：',

  // ── graph.renderRelations ────────────────────────────────────────────────────
  'graph.renderRelations.04': '删除',
  'graph.renderRelations.05': '删除关系失败：',

  // ── graph.renderDrawer ────────────────────────────────────────────────────
  'graph.renderDrawer.19': '正文（Markdown）',
  'graph.renderDrawer.20': '(无正文)',
  'graph.renderDrawer.21': '(读取正文失败，可留空保存或重开抽屉)',
  'graph.renderDrawer.22': '保存修改',
  'graph.renderDrawer.23': '标题不能为空',
  'graph.renderDrawer.24': '保存失败：',
  'graph.renderDrawer.25': '学科卡的说明由应用自带，不随圈选改变，也不能修改。',
  'graph.renderDrawer.26': '谱系名来自 ISCED-F 2013 标准，不能修改；点节点可在图上看到归属它的卡片。',

  // ── graph.openCardPanel ────────────────────────────────────────────────────
  'graph.openCardPanel.08': '（无标题）',

  // ── shelf.SHELF_FILTER_LABEL ────────────────────────────────────────────────────
  'shelf.SHELF_FILTER_LABEL.01': '全部',
  'shelf.SHELF_FILTER_LABEL.02': '在读',
  'shelf.SHELF_FILTER_LABEL.03': '已读完',
  'shelf.SHELF_FILTER_LABEL.04': '未开始',
  'shelf.SHELF_FILTER_LABEL.05': '失败',

  // ── shelf.relativeTime ────────────────────────────────────────────────────
  'shelf.relativeTime.01': '刚刚',
  'shelf.relativeTime.02': '刚刚',
  'shelf.relativeTime.03': '{min} 分钟前',
  'shelf.relativeTime.04': '{hour} 小时前',
  'shelf.relativeTime.05': '{day} 天前',
  'shelf.relativeTime.06': '{month} 个月前',
  'shelf.relativeTime.07': '{p1} 年前',

  // ── shelf.READ_STATE_LABEL ────────────────────────────────────────────────────
  'shelf.READ_STATE_LABEL.01': '未开始',
  'shelf.READ_STATE_LABEL.02': '在读',
  'shelf.READ_STATE_LABEL.03': '已读完',

  // ── shelf.progressText ────────────────────────────────────────────────────
  'shelf.progressText.01': '{readPages}/{totalPages} 页',
  'shelf.progressText.02': '{readPages} 页',

  // ── shelf.text ────────────────────────────────────────────────────
  'shelf.text.01': '{readPages} / {totalPages} 页',
  'shelf.text.02': '{readPages} 页',

  // ── shelf.readLabel ────────────────────────────────────────────────────
  'shelf.readLabel.01': '已读完',
  'shelf.readLabel.02': '读到',

  // ── shelf.loose ────────────────────────────────────────────────────
  'shelf.loose.01': '未分组',

  // ── shelf.emptyState ────────────────────────────────────────────────────
  'shelf.emptyState.01': '书架是空的',
  'shelf.emptyState.02': '内置样例在设置里被隐藏了，打开「显示内置样例」就能看到它们。',
  'shelf.emptyState.03': '没有匹配「{q}」的文档',
  'shelf.emptyState.04': '没有符合条件的文档',
  'shelf.emptyState.05': '换个词试试，或清空搜索框。',
  'shelf.emptyState.06': '换个筛选条件试试。',
  'shelf.emptyState.07': '还没有文档',
  'shelf.emptyState.08': '把文件拖进这个窗口，或点右上角的「上传文档」。',
  'shelf.emptyState.09': '上传第一份文档',

  // ── shelf.groupNode ────────────────────────────────────────────────────
  'shelf.groupNode.01': '拖动可调整分组顺序',
  'shelf.groupNode.02': '选中这一组的全部文档',
  'shelf.groupNode.03': '选中「{name}」里的全部文档',

  // ── shelf.rename ────────────────────────────────────────────────────
  'shelf.rename.01': '重命名分组',

  // ── shelf.del ────────────────────────────────────────────────────
  'shelf.del.01': '删除分组',

  // ── shelf.groupNode ────────────────────────────────────────────────────
  'shelf.groupNode.04': '把书拖到这里就归进这一组',

  // ── shelf.noteFor ────────────────────────────────────────────────────
  'shelf.noteFor.01': '上次做到 {cached}/{total} 页就停了，可以重试。',
  'shelf.noteFor.02': '加工失败了，可以重试。',
  'shelf.noteFor.03': '正在后台制作（{cached}/{total} 页），可以继续看书。',
  'shelf.noteFor.04': '正在后台制作，可以继续看书。',
  'shelf.noteFor.05': '还没准备好打开。',
  'shelf.noteFor.06': '还有 {p1} 页没做，点「补齐」会在后台接着做。',

  // ── shelf.bookNode ────────────────────────────────────────────────────
  'shelf.bookNode.01': '加工中',
  'shelf.bookNode.02': '离线页面已备 {pagesCached}/{p1} 页{p2}',
  'shelf.bookNode.03': '失败',
  'shelf.bookNode.04': '删除这份文档（按住 Shift 连离线缓存一起清）',
  'shelf.bookNode.05': '删除这份文档',
  'shelf.bookNode.06': '取消制作',
  'shelf.bookNode.07': '继续加工',
  'shelf.bookNode.08': '（{pct}%）',

  // ── shelfd.GROUP_OPTS ────────────────────────────────────────────────────
  'shelfd.GROUP_OPTS.01': '按分组',
  'shelfd.GROUP_OPTS.02': '不分组',

  // ── shelfd.SORT_OPTS ────────────────────────────────────────────────────
  'shelfd.SORT_OPTS.01': '导入时间',
  'shelfd.SORT_OPTS.02': '最后阅读时间',
  'shelfd.SORT_OPTS.03': '书名',
  'shelfd.SORT_OPTS.04': '文件大小',
  'shelfd.SORT_OPTS.05': '页数',

  // ── shelfd.DIR_OPTS ────────────────────────────────────────────────────
  'shelfd.DIR_OPTS.01': '倒序',
  'shelfd.DIR_OPTS.02': '正序',

  // ── shelfd.SIZE_OPTS ────────────────────────────────────────────────────
  'shelfd.SIZE_OPTS.01': '小',
  'shelfd.SIZE_OPTS.02': '中',
  'shelfd.SIZE_OPTS.03': '大',

  // ── shelfd.COVER_OPTS ────────────────────────────────────────────────────
  'shelfd.COVER_OPTS.01': '自动生成',
  'shelfd.COVER_OPTS.02': '取首页',

  // ── shelfd.PROGRESS_OPTS ────────────────────────────────────────────────────
  'shelfd.PROGRESS_OPTS.01': '按页数',
  'shelfd.PROGRESS_OPTS.02': '按百分比',
  'shelfd.PROGRESS_OPTS.03': '不显示',

  // ── shelfd.top ────────────────────────────────────────────────────
  'shelfd.top.01': '书架设置',

  // ── shelfd.build ────────────────────────────────────────────────────
  'shelfd.build.01': '书架设置',
  'shelfd.build.02': '关闭',
  'shelfd.build.03': '关闭书架设置',
  'shelfd.build.04': '分类',
  'shelfd.build.05': '分组由你自己建：点顶栏「新建分组」，把书拖到分组上就归过去了。',
  'shelfd.build.06': '分组名随便起，删分组不会删书（书会回到「未分组」）。',
  'shelfd.build.07': '排序',
  'shelfd.build.08': '选「最后阅读时间」时：读过的按最近一次排开，从没读过的**恒在最后**，不会插到中间。',
  'shelfd.build.09': '卡片大小',
  'shelfd.build.10': '封面来源',
  'shelfd.build.11': '「自动生成」按文件名稳定选一组浅色纸感底纹，导入瞬间就有封面，不读文档内容。',
  'shelfd.build.12': '「取首页」要等 PDF 第一页渲染出来，取不到就用「自动生成」那张顶上。',
  'shelfd.build.13': '想给某一本单独换一张图：在书架上**右键它的封面**（平板长按），不用在这里改。',
  'shelfd.build.14': '阅读进度',
  'shelfd.build.15': '封面底部一条细进度条。按页数显示「126 / 328 页」，按百分比显示「38%」。',
  'shelfd.build.16': '没读过的文档不画进度条。',
  'shelfd.build.17': '显示「内置样例」',
  'shelfd.build.18': 'KMP 自带的示例文档，只读，清理它没有意义。',

  // ── shelfd.drawerSaveError ────────────────────────────────────────────────────
  'shelfd.drawerSaveError.01': '书架设置没能保存（本次调整只在当前窗口生效）：{msg}',

  // ── navpanel.top ────────────────────────────────────────────────────
  'navpanel.top.01': '目录与缩略图',
  'navpanel.top.02': '目录',
  'navpanel.top.03': '关闭（Esc）',
  'navpanel.top.04': '关闭目录面板',
  'navpanel.top.05': '目录',
  'navpanel.top.06': '缩略图',
  'navpanel.top.07': '书签',

  // ── navpanel.refreshOutline ────────────────────────────────────────────────────
  'navpanel.refreshOutline.01': '正在读取目录…',
  'navpanel.refreshOutline.02': '目录读取失败：{e}',
  'navpanel.refreshOutline.03': '这份文档没有目录。',
  'navpanel.refreshOutline.04': '继续显示剩下的 {p1} 条',
  'navpanel.refreshOutline.05': '（这本文档的目录太长，只显示了前 {p1} 条，还有 {dropped} 条没显示）',

  // ── navpanel.refreshBookmarks ────────────────────────────────────────────────────
  'navpanel.refreshBookmarks.01': '书签读取失败：{e}',
  'navpanel.refreshBookmarks.02': '还没有书签。读到想记住的地方，点工具栏的「加书签」。',
  'navpanel.refreshBookmarks.03': '共 {length} 条书签，按在文档里出现的先后排列。',

  // ── navpanel.makeBookmarkRow ────────────────────────────────────────────────────
  'navpanel.makeBookmarkRow.01': '{label}（点一下跳过去）',
  'navpanel.makeBookmarkRow.02': '{shown}（点一下跳过去）',
  'navpanel.makeBookmarkRow.03': '改名',
  'navpanel.makeBookmarkRow.04': '给这条书签起个名字（留空 = 恢复按位置自动命名）',

  // ── navpanel.next ────────────────────────────────────────────────────
  'navpanel.next.01': '给这条书签起个名字（留空 = 按位置自动命名）',

  // ── navpanel.makeBookmarkRow ────────────────────────────────────────────────────
  'navpanel.makeBookmarkRow.05': '改名失败：{e}',
  'navpanel.makeBookmarkRow.06': '删除',
  'navpanel.makeBookmarkRow.07': '删掉这条书签',

  // ── navpanel.ok ────────────────────────────────────────────────────
  'navpanel.ok.01': '删掉这条书签「{shown}」？删了就找不回来了。',

  // ── navpanel.makeBookmarkRow ────────────────────────────────────────────────────
  'navpanel.makeBookmarkRow.08': '删除失败：{e}',

  // ── navpanel.buildThumbs ────────────────────────────────────────────────────
  'navpanel.buildThumbs.01': '这份文档没有「页」，所以没有缩略图。',
  'navpanel.buildThumbs.02': '还没数出页数，暂时没有缩略图。',
  'navpanel.buildThumbs.03': '这份文档共 {total} 页，页数太多，缩略图只显示前 {MAX_THUMBS} 页；后面的页请用页码或目录跳转。',
  'navpanel.buildThumbs.04': '第 {p} 页',
  'navpanel.buildThumbs.05': '跳到第 {p} 页',

  // ── navpanel.EMPTY_OUTLINE_NOTE ────────────────────────────────────────────────────
  'navpanel.EMPTY_OUTLINE_NOTE.01': '这份文档没有目录。',

  // ── hotkey.finish ────────────────────────────────────────────────────
  'hotkey.finish.01': '⚠ 恢复原快捷键失败：',
  'hotkey.finish.02': '（请再设置一次快捷键）',

  // ── hotkey.beginHotkeyRecord ────────────────────────────────────────────────────
  'hotkey.beginHotkeyRecord.01': '已取消录制（原快捷键未改动）',

  // ── hotkey.onKey ────────────────────────────────────────────────────
  'hotkey.onKey.01': '缺少修饰键：至少要有 Ctrl / Alt / Shift / Win 之一（例如 Alt+{key}）',
  'hotkey.onKey.02': '已录到：',

  // ── hotkey.beginHotkeyRecord ────────────────────────────────────────────────────
  'hotkey.beginHotkeyRecord.02': '[hotkey:record] suspend_hotkey 失败：',
  'hotkey.beginHotkeyRecord.03': '无法开始录制：',
  'hotkey.beginHotkeyRecord.04': '请按下要用的组合键（至少含 Ctrl / Alt / Shift / Win 之一）；按 Esc 取消',
  'hotkey.beginHotkeyRecord.05': '录制超时，已取消（原快捷键未改动）',
  'hotkey.beginHotkeyRecord.06': '[hotkey:record] 开始录制',

  // ── hotkey.applyHotkeyText ────────────────────────────────────────────────────
  'hotkey.applyHotkeyText.01': '请输入快捷键（如 Alt+1），或点「录制」直接按',
  'hotkey.applyHotkeyText.02': '硬冲突：该组合已被其他程序占用，请换一个',
  'hotkey.applyHotkeyText.03': '注册失败：硬冲突（已被占用）',
  'hotkey.applyHotkeyText.04': '已生效：',
  'hotkey.applyHotkeyText.05': '（注意：{soft}）',
  'hotkey.applyHotkeyText.06': '应用失败：',

  // ── hotkey.applyLassoModeHotkeyText ────────────────────────────────────────────────────
  'hotkey.applyLassoModeHotkeyText.01': '请输入快捷键（如 Alt+2），或点「录制」直接按',
  'hotkey.applyLassoModeHotkeyText.02': '硬冲突：该组合已被其他程序占用，请换一个',
  'hotkey.applyLassoModeHotkeyText.03': '注册失败：硬冲突（已被占用）',
  'hotkey.applyLassoModeHotkeyText.04': '已生效：',
  'hotkey.applyLassoModeHotkeyText.05': '（注意：{soft}）',
  'hotkey.applyLassoModeHotkeyText.06': '应用换圈法快捷键失败：',

  // ── trace.dropAllPending ────────────────────────────────────────────────────
  'trace.dropAllPending.01': '丢弃 {size} 条待定痕迹（{why}）',

  // ── trace.geom ────────────────────────────────────────────────────
  'trace.geom.01': '安卓上读不到屏幕缩放比（devicePixelRatio={dpr}）',
  'trace.geom.02': '拿不到窗口句柄（{e}）',
  'trace.geom.03': '拿不到窗口位置',
  'trace.geom.04': '查窗口缩放失败（{e}）',

  // ── trace.checkVerdict ────────────────────────────────────────────────────
  'trace.checkVerdict.01': '主程序没送判定结论（老版本后端？）',
  'trace.checkVerdict.02': '松手那一刻书窗不在前台',
  'trace.checkVerdict.03': '圈内只取到 {samples} 个点（至少要 {MIN_SAMPLES} 个，可能是圈太小）',
  'trace.checkVerdict.04': '圈内有取不到结果的点（{p1},{p2}）',
  'trace.checkVerdict.05': '圈内只有 {hits}/{samples} 个点是书窗（须过半）',

  // ── trace.onTraceCaptured ────────────────────────────────────────────────────
  'trace.onTraceCaptured.01': 'seq={seq} 不落痕迹：现在不在阅读页',
  'trace.onTraceCaptured.02': 'seq={seq} 不落痕迹：圈选中滚动过（scroll={scrollX},{scrollY}）',
  'trace.onTraceCaptured.03': 'seq={seq} 不落痕迹：轮廓点太少（{p1}）',
  'trace.onTraceCaptured.04': 'seq={seq} 不落痕迹：{verdictWhy}',
  'trace.onTraceCaptured.05': 'seq={seq} 不落痕迹：{why}',
  'trace.onTraceCaptured.06': 'seq={seq} 作废：紧接着又圈了一次（seq={seq2}）',

  // ── trace.timer ────────────────────────────────────────────────────
  'trace.timer.01': 'seq={seq} 超时丢弃：等了 {p1} 秒也没等到卡',

  // ── trace.onTraceCaptured ────────────────────────────────────────────────────
  'trace.onTraceCaptured.07': 'seq={seq} 已记下待落痕迹：{reason}（等编号）',

  // ── trace.onTraceCard ────────────────────────────────────────────────────
  'trace.onTraceCard.01': 'seq={seq} 不落痕迹：卡有了但没拿到编号',
  'trace.onTraceCard.02': 'seq={seq} 落痕迹：{p1} ⇒ code={code}',

  // ── trace.onTraceFailed ────────────────────────────────────────────────────
  'trace.onTraceFailed.01': 'seq={seq} 不落痕迹：{why}',

  // ── officetext.note ────────────────────────────────────────────────────
  'officetext.note.01': '这份文件是老格式，KMP 用纯前端方式把正文抽了出来。**排版、表格线、图片位置会丢失**，只能保证文字内容在。想看原本的样子，请用 Word/WPS 打开后「另存为」.docx 再拖进来。',

  // ── officetext.renderWordText ────────────────────────────────────────────────────
  'officetext.renderWordText.01': 'RTF 是纯文本的标记格式，正文是可靠的，但表格与图片会丢。想看到原本的样子，请另存为 .docx。',
  'officetext.renderWordText.02': 'ODT 是开放文档格式（zip + XML），正文是可靠的，但复杂表格与浮动图片会丢。想看到原本的样子，请另存为 .docx。',
  'officetext.renderWordText.03': '这是老版 Word 的二进制格式（.doc / .wps）。KMP 从字节里采样出正文：文字内容大体都在，但顺序可能与原文有出入，排版、表格线、图片位置都没有。',
  'officetext.renderWordText.04': '解析失败：{e}',
  'officetext.renderWordText.05': '「{fileName}」读不出正文',
  'officetext.renderWordText.06': '最快的办法：用 Word 或 WPS 打开它，「另存为」一份 .docx，再把新的拖进来 —— 那样能完整显示排版。',

  // ── officetext.note ────────────────────────────────────────────────────
  'officetext.note.02': '老版 PowerPoint 的 .ppt 是二进制格式，KMP 只能尽量抽出每页的文字，**版面、图片、动画都没有**。想看原本的样子，请用 PowerPoint/WPS 打开后「另存为」.pptx 再拖进来。',

  // ── officetext.renderOldSlides ────────────────────────────────────────────────────
  'officetext.renderOldSlides.01': 'ODP 是开放文档格式，正文是**可靠的**，但版面与图片会丢。想看完整排版请另存为 .pptx。',
  'officetext.renderOldSlides.02': '老版 PowerPoint 的 .ppt 是二进制格式，KMP 从字节里**采样**出文字：文字内容大体在，顺序与分页不保证，版面与图片完全没有。用 PowerPoint/WPS 打开后「另存为」.pptx，再拖进来就能看到完整幻灯片。',
  'officetext.renderOldSlides.03': '解析失败：{e}。',
  'officetext.renderOldSlides.04': '「{fileName}」读不出文字',
  'officetext.renderOldSlides.05': '用 PowerPoint 或 WPS 打开后「另存为」.pptx，再拖进来就能看到完整幻灯片。',

  // ── bitmapjob.labelOf ────────────────────────────────────────────────────
  'bitmapjob.labelOf.01': '已完成（{from}–{to} 页）',
  'bitmapjob.labelOf.02': '已取消（已做好的页保留，再点一次接着做）',
  'bitmapjob.labelOf.03': '失败：{p1}',
  'bitmapjob.labelOf.04': '原因未知',
  'bitmapjob.labelOf.05': '正在制作页面位图：{text_done}/{text_total} 页{pct}',

  // ── bitmapjob.startBitmapJob ────────────────────────────────────────────────────
  'bitmapjob.startBitmapJob.01': '这份文档已经在制作中了',
  'bitmapjob.startBitmapJob.02': '还有一个制作任务在跑（{docId}），请等它完成或先取消',
  'bitmapjob.startBitmapJob.03': '这份文档一页都没有（pages={pages}）',

  // ── bitmapjob.parts ────────────────────────────────────────────────────
  'bitmapjob.parts.01': '页面位图 {p1} 张',
  'bitmapjob.parts.02': '新存 {written}',
  'bitmapjob.parts.03': '已有 {cached}',
  'bitmapjob.parts.04': '失败 {failed}',

  // ── bitmapjob.summaryOf ────────────────────────────────────────────────────
  'bitmapjob.summaryOf.01': '本次（{from}–{to} 页）{p1}',

  // ── pdfr.assertPdfEngineCapable ────────────────────────────────────────────────────
  'pdfr.assertPdfEngineCapable.01': '当前系统 WebView 版本过低（缺少 {p1}，补丁也补不上），PDF 功能不可用。',
  'pdfr.assertPdfEngineCapable.02': '请把系统的「Android System WebView」/「Chrome」（桌面端为 WebView2）更新到最新版后重试。',

  // ── pdfr.loadPdfjs ────────────────────────────────────────────────────
  'pdfr.loadPdfjs.01': 'PDF 渲染模块（pdf.js）加载失败：{e}',

  // ── pdfr.probeSameOriginWorker ────────────────────────────────────────────────────
  'pdfr.probeSameOriginWorker.01': 'vite 未给出 worker URL（?url 导入为空）',
  'pdfr.probeSameOriginWorker.02': 'worker 被内联成 data: URL —— CSP 的 \'self\' 不允许 data: worker',
  'pdfr.probeSameOriginWorker.03': 'worker 是 blob: URL —— CSP 的 \'self\' 不允许 blob: worker',
  'pdfr.probeSameOriginWorker.04': 'new Worker 抛错（判定为 CSP 拦截）：{e}',
  'pdfr.probeSameOriginWorker.05': 'worker 资源取不到：HTTP {status}',
  'pdfr.probeSameOriginWorker.06': 'worker 资源 MIME 不是 JS：{p1}',
  'pdfr.probeSameOriginWorker.07': '(空)',
  'pdfr.probeSameOriginWorker.08': 'worker 资源 fetch 失败：{e}',
  'pdfr.probeSameOriginWorker.09': '同源 asset 可构造且可取到（{url}）—— CSP 无需放宽',

  // ── pdfr.paintCanvasInto ────────────────────────────────────────────────────
  'pdfr.paintCanvasInto.01': 'canvas 2d 上下文不可用，无法渲染 PDF 页面',

  // ── panelraw.top ────────────────────────────────────────────────────
  'panelraw.top.01': '当所有者离开作用域时，这个值会被自动释放。',
  'panelraw.top.02': '所有者的作用域结束时，值立刻被释放 —— 这就是 Rust 不需要垃圾回收器的原因。\n\n谁负责释放？把值想成一件物品，每个物品只对应**一把钥匙**，拿着钥匙的人就是所有者。\n\n和作用域就是这把钥匙的有效期：大括号结束的那一行，编译器会插入释放代码。\n\n和 Go / Java 的差别在哪？那些语言里，对象什么时候被回收由 GC 决定，回收时间不可控，扫堆时还会造成停顿。\n\n### 要点\n- 释放点 = 作用域结束，编译期确定\n- 与 GC 的差别：无停顿、无后台扫描',
  'panelraw.top.03': '已存为知识卡：所有者的作用域结束时，值会被立刻释放',
  'panelraw.top.04': '释放点 = 作用域结束，编译期确定',
  'panelraw.top.05': '与 GC 的差别：无停顿、无后台扫描',
  'panelraw.top.06': '代价：归属关系必须静态可判定',
  'panelraw.top.07': '当所有者离开作用域时，这个值会被自动释放。',
  'panelraw.top.08': '那借用和所有权的边界在哪？',
  'panelraw.top.09': '为什么编译器能自动推断生命周期？',

  // ── sheetr.renderSheet ────────────────────────────────────────────────────
  'sheetr.renderSheet.01': '「{fileName}」太大了，没有解析',
  'sheetr.renderSheet.02': '这份表格有 {p1} MB，超过阅读页 {p2} MB 的解析上限。',
  'sheetr.renderSheet.03': '表格解析是同步的，硬读会把界面卡住，所以这里主动停下。',
  'sheetr.renderSheet.04': '可以只留需要看的那张工作表另存一份再打开，或者用 Excel/WPS 直接看原文件。',
  'sheetr.renderSheet.05': '「{fileName}」打不开',
  'sheetr.renderSheet.06': '表格解析失败：{e}。常见原因是文件设了打开密码（加密的工作簿读不出来），或者文件本身损坏/只下载了一半。',
  'sheetr.renderSheet.07': '可以试试用 Excel/WPS 打开确认文件完好，另存一份未加密的 .xlsx 再拖进来。',
  'sheetr.renderSheet.08': '（这张表是空的）',
  'sheetr.renderSheet.09': '（这张表很大，只显示了前 {p1} 行 × {MAX_COLS} 列',
  'sheetr.renderSheet.10': '（最多 {p1} 个单元格）。这是界面的渲染上限，不是文件损坏。',
  'sheetr.renderSheet.11': '要看全表请在 Excel 里另存成 .csv 再拖进来。）',

  // ── netrender.top ────────────────────────────────────────────────────
  'netrender.top.01': 'canvas 2d 上下文不可用',

  // ── netrender.item ────────────────────────────────────────────────────
  'netrender.item.01': '（无标题）',
  'netrender.item.02': '（无标题）',

  // ── netrender.syncEmpty ────────────────────────────────────────────────────
  'netrender.syncEmpty.01': '<div class="kmp-net__empty-title">这里还没有节点</div><div class="kmp-net__empty-desc">去「学习区」圈选一段内容，或者用悬浮球抓一张卡片，图谱会自动长出来。</div>',

  // ── netrender.label ────────────────────────────────────────────────────
  'netrender.label.01': '这条线：因为 {p1}',
  'netrender.label.02': '这张卡：两个词的联系（点一下打开）',
  'netrender.label.03': '相似度 {sim}（点一下，问要不要聊聊）',
  'netrender.label.04': '这条线：同属 {p1}',

  // ── textdetect.map ────────────────────────────────────────────────────
  'textdetect.map.01': 'C 头文件',
  'textdetect.map.02': 'C++ 头文件',
  'textdetect.map.03': '批处理',
  'textdetect.map.04': '批处理',
  'textdetect.map.05': '汇编',
  'textdetect.map.06': '汇编',
  'textdetect.map.07': '环境变量',
  'textdetect.map.08': '配置',
  'textdetect.map.09': '配置',

  // ── textdetect.codeLanguageOf ────────────────────────────────────────────────────
  'textdetect.codeLanguageOf.01': '纯文本',

  // ── renderidx.FALLBACK_REASON ────────────────────────────────────────────────────
  'renderidx.FALLBACK_REASON.01': '这是 Word 的老式二进制格式（.doc / .wps）。KMP 会尽量抽出正文给你读，但版面、表格线、图片位置都拿不回来。',
  'renderidx.FALLBACK_REASON.02': '这份表格 KMP 没能解成网格。常见原因是文件设了打开密码，或者文件损坏/只下载了一半。',
  'renderidx.FALLBACK_REASON.03': '这份演示文稿 KMP 没能画出版面。常见原因是文件设了打开密码，或者文件损坏/只下载了一半。',
  'renderidx.FALLBACK_REASON.04': '按文件名和内容都判断不出这是什么格式。可能是扩展名写错了，也可能是 KMP 还不认识的格式。',

  // ── renderidx.buildFallbackNotice ────────────────────────────────────────────────────
  'renderidx.buildFallbackNotice.01': '这个文件（{p1}）打不开',
  'renderidx.buildFallbackNotice.02': '「{fileName}」打不开',
  'renderidx.buildFallbackNotice.03': '支持的格式：{SUPPORTED_HINT}。',

  // ── explain.LATEX_BTN_TEXT ────────────────────────────────────────────────────
  'explain.LATEX_BTN_TEXT.01': '识别图中的公式',

  // ── explain.LATEX_NOT_FORMULA_NOTE ────────────────────────────────────────────────────
  'explain.LATEX_NOT_FORMULA_NOTE.01': '未在图中识别到公式',

  // ── explain.setExpanded ────────────────────────────────────────────────────
  'explain.setExpanded.01': '收起',
  'explain.setExpanded.02': '展开详解',

  // ── explain.expandButton ────────────────────────────────────────────────────
  'explain.expandButton.01': '展开详解',

  // ── explain.appendCitations ────────────────────────────────────────────────────
  'explain.appendCitations.01': '依据',
  'explain.appendCitations.02': '跳回原文这一处',

  // ── explain.appendImagePreview ────────────────────────────────────────────────────
  'explain.appendImagePreview.01': '圈选内容预览',
  'explain.appendImagePreview.02': '预览图暂时取不到。',

  // ── explain.appendLatexRow ────────────────────────────────────────────────────
  'explain.appendLatexRow.01': '把这张图交给视觉模型，看里面有没有公式（同一张图只识别一次）',

  // ── explain.appendAskRow ────────────────────────────────────────────────────
  'explain.appendAskRow.01': '就这张卡继续追问…',
  'explain.appendAskRow.02': '就这张卡继续追问',
  'explain.appendAskRow.03': '追问',

  // ── explain.submitAsk ────────────────────────────────────────────────────
  'explain.submitAsk.01': '追问中…',
  'explain.submitAsk.02': '追问',

  // ── explain.convert ────────────────────────────────────────────────────
  'explain.convert.01': '这张图没有落盘路径，无法转换。',
  'explain.convert.02': '转换中…',

  // ── explain.note ────────────────────────────────────────────────────
  'explain.note.01': '转换失败：{msg}',

  // ── explain.appendLatex ────────────────────────────────────────────────────
  'explain.appendLatex.01': '已命中缓存：同一张图不会再次调用模型。',
  'explain.appendLatex.02': '已转换并写入缓存：同一张图下次不再调用模型。',

  // ── textbox.TEXTBOX_STYLES ────────────────────────────────────────────────────
  'textbox.TEXTBOX_STYLES.01': '透明 · 无边框',
  'textbox.TEXTBOX_STYLES.02': '透明 · 细实线框',
  'textbox.TEXTBOX_STYLES.03': '透明 · 虚线框',
  'textbox.TEXTBOX_STYLES.04': '透明 · 只留左边竖线',
  'textbox.TEXTBOX_STYLES.05': '白底 · 实线卡片',
  'textbox.TEXTBOX_STYLES.06': '不透明 · 浅黄便利贴',
  'textbox.TEXTBOX_STYLES.07': '白底 · 圆角带阴影',
  'textbox.TEXTBOX_STYLES.08': '不透明 · 深底白字',

  // ── textbox.createAt ────────────────────────────────────────────────────
  'textbox.createAt.01': '文本框没能存下来（存档里找不到刚放的那个）',

  // ── textbox.createEl ────────────────────────────────────────────────────
  'textbox.createEl.01': '文本框：{p1}',
  'textbox.createEl.02': '空',

  // ── textbox.paintText ────────────────────────────────────────────────────
  'textbox.paintText.01': '双击输入…',
  'textbox.paintText.02': '文本框：{p1}',
  'textbox.paintText.03': '空',

  // ── textbox.paintBar ────────────────────────────────────────────────────
  'textbox.paintBar.01': '删除这个文本框（选中后按 Delete 也行）',
  'textbox.paintBar.02': '删除文本框',

  // ── textbox.remove ────────────────────────────────────────────────────
  'textbox.remove.01': '这个文本框已经不在了',
  'textbox.remove.02': '已删除文本框',

  // ── pin.PIN_STYLES ────────────────────────────────────────────────────
  'pin.PIN_STYLES.01': '圆点',
  'pin.PIN_STYLES.02': '旗子',
  'pin.PIN_STYLES.03': '星标',

  // ── pin.createAt ────────────────────────────────────────────────────
  'pin.createAt.01': '钉点没能存下来（存档里找不到刚放的那个）',

  // ── pin.createEl ────────────────────────────────────────────────────
  'pin.createEl.01': '标注钉点：{p1}',
  'pin.createEl.02': '空',

  // ── pin.openCard ────────────────────────────────────────────────────
  'pin.openCard.01': '标注内容',
  'pin.openCard.02': '样式 · {label}',
  'pin.openCard.03': '删除这颗钉点（选中后按 Delete 也行）',
  'pin.openCard.04': '删除钉点',
  'pin.openCard.05': '写点什么…（点击外面或按 Esc 保存）',

  // ── pin.remove ────────────────────────────────────────────────────
  'pin.remove.01': '这颗钉点已经不在了',
  'pin.remove.02': '已删除钉点',

  // ── pin.ellipsisLabel ────────────────────────────────────────────────────
  'pin.ellipsisLabel.01': '标注钉点：{p1}',
  'pin.ellipsisLabel.02': '空',

  // ── fmtmeta.FORMAT_SHORT_NAME ────────────────────────────────────────────────────
  'fmtmeta.FORMAT_SHORT_NAME.01': '网页',
  'fmtmeta.FORMAT_SHORT_NAME.02': '纯文本',
  'fmtmeta.FORMAT_SHORT_NAME.03': '图片',
  'fmtmeta.FORMAT_SHORT_NAME.04': '表格',
  'fmtmeta.FORMAT_SHORT_NAME.05': '幻灯片',
  'fmtmeta.FORMAT_SHORT_NAME.06': '源码',
  'fmtmeta.FORMAT_SHORT_NAME.07': '电子书',
  'fmtmeta.FORMAT_SHORT_NAME.08': '数据',
  'fmtmeta.FORMAT_SHORT_NAME.09': '未知',

  // ── fmtmeta.SUPPORTED_HINT ────────────────────────────────────────────────────
  'fmtmeta.SUPPORTED_HINT.01': 'PDF、Word（docx/doc/rtf/odt/wps）、表格（xlsx/xls/csv/ods）、幻灯片（pptx/ppt/odp）、Markdown、网页、纯文本、源码、EPUB、图片',

  // ── fmtmeta.FALLBACK_TIPS ────────────────────────────────────────────────────
  'fmtmeta.FALLBACK_TIPS.01': '如果这份 .doc 打不开，最快的办法是用 Word / WPS 打开它，「另存为」一份 .docx 再拖进来 —— 那样能看到完整排版。',
  'fmtmeta.FALLBACK_TIPS.02': '如果这份 .wps 打不开，最快的办法是用 WPS 打开后「另存为」.docx 再拖进来 —— 那样能看到完整排版。',
  'fmtmeta.FALLBACK_TIPS.03': '如果这份 .ppt 打不开，最快的办法是用 PowerPoint / WPS 打开后「另存为」.pptx 再拖进来 —— 那样能看到完整幻灯片。',

  // ── cardkind.typeLabel ────────────────────────────────────────────────────
  'cardkind.typeLabel.01': '名词',
  'cardkind.typeLabel.02': '关系',
  'cardkind.typeLabel.03': '点读',
  'cardkind.typeLabel.04': '学科',
  'cardkind.typeLabel.05': '圈选',

  // ── cardkind.typeBadge ────────────────────────────────────────────────────
  'cardkind.typeBadge.01': '{p1}卡',

  // ── cardkind.typeTitle ────────────────────────────────────────────────────
  'cardkind.typeTitle.01': '名词卡：圈选时由关键词自动派生出来的概念卡',
  'cardkind.typeTitle.02': '关系卡：在图谱上点相似连线后生成的联系卡',
  'cardkind.typeTitle.03': '点读卡：学习区点读长文时生成的卡',
  'cardkind.typeTitle.04': '学科卡：应用自带的学科说明',
  'cardkind.typeTitle.05': '圈选卡：你圈选屏幕后自动生成的卡',

  // ── lightbox.openImageLightbox ────────────────────────────────────────────────────
  'lightbox.openImageLightbox.01': '图片',
  'lightbox.openImageLightbox.02': '{alt}预览',
  'lightbox.openImageLightbox.03': '复制图片',

  // ── lightbox.label ────────────────────────────────────────────────────
  'lightbox.label.01': '复制图片',

  // ── lightbox.openImageLightbox ────────────────────────────────────────────────────
  'lightbox.openImageLightbox.04': '已复制',
  'lightbox.openImageLightbox.05': '复制失败',
  'lightbox.openImageLightbox.06': '关闭',

  // ── lightbox.bindImagePreview ────────────────────────────────────────────────────
  'lightbox.bindImagePreview.01': '图片',
  'lightbox.bindImagePreview.02': '{alt}：点击预览',

  // ── a11y.refreshA11yReminder ────────────────────────────────────────────────────
  'a11y.refreshA11yReminder.01': '圈选功能现在是关着的（重启平板后系统会把它关掉）。点右边去打开一次，以后就能用。',
  'a11y.refreshA11yReminder.02': '没能确认圈选功能是否可用。如果点悬浮球没反应，请到「设置 → 无障碍」里看一下。',

  // ── a11y.showBar ────────────────────────────────────────────────────
  'a11y.showBar.01': '去打开',
  'a11y.showBar.02': '这次先不提醒',

  // ── a11y.text ────────────────────────────────────────────────────
  'a11y.text.01': '没能跳到设置页（{err}）。请手动到：设置 → 无障碍 → 已下载的应用 → KMP 圈选，打开它。',
  'a11y.text.02': '没能跳到设置页。请手动到：设置 → 无障碍 → 已下载的应用 → KMP 圈选，打开它。',

  // ── capbridge.parsePayload ────────────────────────────────────────────────────
  'capbridge.parsePayload.01': '圈选结果格式不对（不是合法 JSON）：{e}',
  'capbridge.parsePayload.02': '圈选结果是空的（安卓侧没递上任何东西）',
  'capbridge.parsePayload.03': '圈选结果里没有截图路径',
  'capbridge.parsePayload.04': '圈选结果里一笔都没有（没画圈就点了出卡？）',

  // ── capbridge.handleCaptureSubmit ────────────────────────────────────────────────────
  'capbridge.handleCaptureSubmit.01': '圈选没能出卡：{p1}',
  'capbridge.handleCaptureSubmit.02': '圈选没能出卡：{msg}',

  // ── imagebox.createFromFile ────────────────────────────────────────────────────
  'imagebox.createFromFile.01': '这张图读不出来（{e}）',
  'imagebox.createFromFile.02': '图片没能存下来：{e}',
  'imagebox.createFromFile.03': '图片没能存下来（后端没有返回路径）',
  'imagebox.createFromFile.04': '图片没能记下来（存档里找不到刚插的那张）',
  'imagebox.createFromFile.05': '已插入图片 · 选中后拖角可以缩放、拖圆点可以旋转',

  // ── imagebox.createEl ────────────────────────────────────────────────────
  'imagebox.createEl.01': '插图',
  'imagebox.createEl.02': '按住拖动可以旋转',
  'imagebox.createEl.03': '删除这张图（选中后按 Delete 也行）',
  'imagebox.createEl.04': '删除图片',
  'imagebox.createEl.05': '这张图的文件找不到了（可能被删或挪走了）',

  // ── imagebox.remove ────────────────────────────────────────────────────
  'imagebox.remove.01': '这张图已经不在了',
  'imagebox.remove.02': '已删除图片（磁盘上的原图保留，其它页可能还在用）',

  // ── imagebox.readAsDataUrl ────────────────────────────────────────────────────
  'imagebox.readAsDataUrl.01': '读取失败',

  // ── formulademo.top ────────────────────────────────────────────────────
  'formulademo.top.01': 'formula-demo: 缺少 #host',

  // ── formulademo.INLINE_BODY ────────────────────────────────────────────────────
  'formulademo.INLINE_BODY.01': '线性层的输出为 $y = \\sigma(w^T x + b)$，其中激活函数取 Sigmoid，即 $\\sigma(z) = \\frac{1}{1+e^{-z}}$。',
  'formulademo.INLINE_BODY.02': '交叉熵损失为 $L = -\\frac{1}{N}\\sum_{i=1}^{N} y_i \\log \\hat{y}_i$，这里的 $N$ 是样本数、$\\hat{y}_i$ 是预测概率。',

  // ── formulademo.DISPLAY_BODY ────────────────────────────────────────────────────
  'formulademo.DISPLAY_BODY.01': '梯度下降的更新规则如下：',
  'formulademo.DISPLAY_BODY.02': '多分类的 Softmax 归一化写成：',
  'formulademo.DISPLAY_BODY.03': '其中 $\\eta$ 是学习率、$K$ 是类别数。',

  // ── formulademo.top ────────────────────────────────────────────────────
  'formulademo.top.02': '① 行内公式（`$…$`）',
  'formulademo.top.03': '行内公式：Sigmoid 与交叉熵',
  'formulademo.top.04': '公式',
  'formulademo.top.05': '行内',
  'formulademo.top.06': '② 独立行公式（`$$…$$`）',
  'formulademo.top.07': '独立行公式：梯度下降与 Softmax',
  'formulademo.top.08': '公式',
  'formulademo.top.09': '独立行',

  // ── products.start ────────────────────────────────────────────────────
  'products.start.01': '第 {p1} 页',

  // ── products.paint ────────────────────────────────────────────────────
  'products.paint.01': '这一页的成品读不出来（重开这本书会自动重排一次）',

  // ── products.buildFlowPages ────────────────────────────────────────────────────
  'products.buildFlowPages.01': '正文没能排出来（渲染器返回了空内容）',

  // ── products.buildDocxPages ────────────────────────────────────────────────────
  'products.buildDocxPages.01': '这份 docx 没有可显示的页面（渲染器返回了空内容）',
  'products.buildDocxPages.02': '这份 docx 没有可显示的正文（渲染器返回了空内容）',

  // ── products.buildGenericPages ────────────────────────────────────────────────────
  'products.buildGenericPages.01': '正文没能排出来（渲染器返回了空内容）',

  // ── lazy.top ────────────────────────────────────────────────────
  'lazy.top.01': '第 {i} 页',

  // ── lazy.paint ────────────────────────────────────────────────────
  'lazy.paint.01': '第 {page} 页（还没制作，无可显示的内容）',
  'lazy.paint.02': '第 {page} 页没能显示：{e}',

  // ── lazy.paintImage ────────────────────────────────────────────────────
  'lazy.paintImage.01': '页面位图解码失败（尺寸为 0）',

  // ── lazy.done ────────────────────────────────────────────────────
  'lazy.done.01': '页面位图加载失败',

  // ── epubr.inlineChapterImages ────────────────────────────────────────────────────
  'epubr.inlineChapterImages.01': '（原文图片，未能取出）',

  // ── epubr.renderEpub ────────────────────────────────────────────────────
  'epubr.renderEpub.01': '<section class="study-doc__epub-more">（这本书共 {length} 章，这里只显示了前 {total} 章 —— 这是界面的渲染上限，不是文件损坏。）</section>',

  // ── epubr.framed ────────────────────────────────────────────────────
  'epubr.framed.01': '电子书正文（原书版式）',

  // ── epubr.renderEpub ────────────────────────────────────────────────────
  'epubr.renderEpub.02': '这本书里没有解析出可显示的正文（可能是纯图片漫画，或文件损坏）。',

  // ── slidesr.setCaption ────────────────────────────────────────────────────
  'slidesr.setCaption.01': '共 {n} 页（按顺序往下读）',

  // ── slidesr.renderSlides ────────────────────────────────────────────────────
  'slidesr.renderSlides.01': '「{fileName}」打不开',
  'slidesr.renderSlides.02': '幻灯片解析失败：{e}。常见原因是文件设了打开密码，或者文件损坏/只下载了一半。',
  'slidesr.renderSlides.03': '可以试试用 PowerPoint/WPS 打开确认文件完好，另存一份未加密的 .pptx 再拖进来。',

  // ── rasterworker.create ────────────────────────────────────────────────────
  'rasterworker.create.01': 'OffscreenCanvas 取不到 2d 上下文',

  // ── rasterworker.loadPdfjs ────────────────────────────────────────────────────
  'rasterworker.loadPdfjs.01': '后台渲染线程里的 pdf.js 加载失败：{e}',

  // ── rasterworker.run ────────────────────────────────────────────────────
  'rasterworker.run.01': 'OffscreenCanvas 取不到 2d 上下文',

  // ── rasterworker.top ────────────────────────────────────────────────────
  'rasterworker.top.01': '这个后台线程已经在跑了（同一个 Worker 只接一趟活）',

  // ── fcard.openFloatCard ────────────────────────────────────────────────────
  'fcard.openFloatCard.01': '知识卡片',
  'fcard.openFloatCard.02': '关闭（Esc）',
  'fcard.openFloatCard.03': '关闭卡片',

  // ── trashstore.humanWhen ────────────────────────────────────────────────────
  'trashstore.humanWhen.01': '今天 {hm}',
  'trashstore.humanWhen.02': '昨天 {hm}',
  'trashstore.humanWhen.03': '{days} 天前',

  // ── streamrender.userFacingSource ────────────────────────────────────────────────────
  'streamrender.userFacingSource.01': '依据：选中文本',
  'streamrender.userFacingSource.02': '依据：屏幕文字识别',
  'streamrender.userFacingSource.03': '依据：{raw}',

  // ── inkprefs.SIZE_LABEL ────────────────────────────────────────────────────
  'inkprefs.SIZE_LABEL.01': '细',
  'inkprefs.SIZE_LABEL.02': '中',
  'inkprefs.SIZE_LABEL.03': '粗',

  // ── outline.outlineFromSlides ────────────────────────────────────────────────────
  'outline.outlineFromSlides.01': '第 {p1} 页',

  // ── outline.label ────────────────────────────────────────────────────
  'outline.label.01': '第 {p1} 张表',

  // ── coder.renderCode ────────────────────────────────────────────────────
  'coder.renderCode.01': '（还有 {p1} 行未显示：单次最多渲染 {p2} 行。这是浏览器的渲染上限，不是文件损坏。）',

  // ── coder.renderCodeBytes ────────────────────────────────────────────────────
  'coder.renderCodeBytes.01': '「{fileName}」里几乎没有可读文本，看起来是一个二进制文件（比如压缩包、可执行文件、加密文档）。KMP 只能读文本类内容，这份文件没法直接打开。',

  // ── htmlnative.renderFramedHtml ────────────────────────────────────────────────────
  'htmlnative.renderFramedHtml.01': '网页正文（原生版式）',

  // ── htmlnative.renderHtmlNative ────────────────────────────────────────────────────
  'htmlnative.renderHtmlNative.01': '网页正文（原生版式）',

  // ── rasterstore.msg ────────────────────────────────────────────────────
  'rasterstore.msg.01': '后台渲染线程起不来：{e}',
  'rasterstore.msg.02': '后台渲染线程崩了（没有错误信息）',

  // ── mainraw.initAppShell ────────────────────────────────────────────────────
  'mainraw.initAppShell.01': '窗口被藏起来',
  'mainraw.initAppShell.02': '切到别的程序',

  // ── immersive.showHint ────────────────────────────────────────────────────
  'immersive.showHint.01': '已进入沉浸阅读 · 按 Esc 或再点一次全屏按钮退出',

  // ── cardspage.render ────────────────────────────────────────────────────
  'cardspage.render.01': '全部卡片',

  // ── inklayer.top ────────────────────────────────────────────────────
  'inklayer.top.01': '拿不到 2D 上下文（手写层无法工作）',

  // ── bintext.renderExtractedText ────────────────────────────────────────────────────
  'bintext.renderExtractedText.01': '「{fileName}」· 正文提取',

  // ── htmllasso.svgToPngB64 ────────────────────────────────────────────────────
  'htmllasso.svgToPngB64.01': 'SVG 载入失败',

  // ── imager.renderImage ────────────────────────────────────────────────────
  'imager.renderImage.01': '原文图片',
  'bitmapjob.labelOf.06': '（{pct}%）',
  'settings-ui.bits.02': '：{ttl}',
  'cardmenu.bulkRemove.07': '{name}：{err}',
  'study.bulkDelete.07': '{name}：{err}',
  'study.renderTagBar.07': '{tag}（{count}）',

  // ── 后端错误串（方案 §13.2 · Rust `errs::coded_error` 的 code 对应的译文）──
  'err.settings.notInWhitelist': '字段「{name}」不在白名单，已拒绝',
  'err.settings.noDefaultForKey': '「{name}」没有默认值 —— API Key 只能被重新填写，不会被重置',
  'err.settings.noDefault': '字段「{name}」没有出厂默认值',
  'err.settings.closedSet': '「{name}」的取值「{value}」不在可选集合 {allowed} 里，已拒绝',
  'err.settings.rangeDecimal': '「{name}」必须是 {min} ~ {max} 之间的小数，收到的是「{value}」，已拒绝',
  'err.settings.tooLong': '「{name}」有 {len} 个字，超过上限 {max}，已拒绝（再长会挤掉检索材料）',
  'err.settings.badHotkey': '「{name}」里的组合「{value}」无法解析：{why}',
  'err.settings.hotkeyTakenByMode': '这个组合已经是「圈选方式切换键」（{other}），换一个组合，两者必须是不同的键',
  'err.settings.hotkeyTakenByCapture': '这个组合已经是「圈选快捷键」（{other}），换一个组合，两者必须是不同的键',
  'err.settings.outOfRange': '「{label}」要在 {min} ~ {max} 之间，收到的是 {value}',
  'panelUI.title': '会话小窗',
  'panelUI.general': '普通讲解',
  'panelUI.hide': '隐藏小窗，保留对话',
  'panelUI.welcome': '圈一下就能问',
  'panelUI.welcomeHint': '圈选一段文字，或直接在下方提问。',
  'panelUI.lookup': '查单词，或翻译一句话…',
  'panelUI.explain': '解释',
  'panelUI.analogy': '类比',
  'panelUI.summary': '总结',
  'panelUI.target': '针对上一条回答',
  'panelUI.background': '参考相关知识卡',
  'panelUI.stop': '停止回答',
  'panelUI.stopped': '已停止',
  'panelUI.working': '正在回答',
  'panelUI.failed': '操作未完成，请重试。',
  'panelUI.busy': '请先停止回答，或等这次回答结束。',
  'panelUI.fresh': '开始新对话？草稿会保留，已保存的卡片不会删除。',
  'panelUI.noRecent': '还没有可取回的会话。',
  'panelUI.quote': '引用到主对话',
  'panelUI.preview': '编辑要引用的内容',
  'panelUI.edit': '修改问题',
  'panelUI.latest': '回到最新',
  'panelUI.saveReview': '保存并加入复习',
  'panelUI.nextDue': '{word} · 下次复习 {date}',
  'panelUI.remaining': '今日还剩 {n} 个词',
  'panelUI.done': '今天的词复习完了',
  'panelUI.answer': '看答案',
  'panelUI.retry': '重试',
  'panelUI.gradeFailed': '评分没存上，请再选一次。',
  'panelUI.saving': '保存中…',
  'panelUI.saved': '已保存',
  'panelUI.back': '返回',
  'learn.quiz': '考考我',
  'learn.question': '试着用自己的话解释一下。',
  'learn.think': '先想一想，也可以在这里写下答案',
  'learn.local': '只在本机对照原文，不影响单词复习日期。',
  'learn.retry': '再试一次',
  'learn.exit': '退出自测',
  'learn.reveal': '看讲解',
  'learn.done': '我记住了',
  'learn.noSource': '没找到对应的阅读记录，资料可能已移走。',
  'learn.missing': '没找到这张卡片。',
  'learn.noNode': '图谱中还没有这张卡片。',
  'learn.quoteFailed': '暂时无法接收小窗引用。',
  'learn.showFailed': '请从任务栏打开主窗。',
  'learn.size': '正文字号',
  'learn.sample': '预览 · 学习笔记',
  'chatUI.addImage': '添加图片',
  'chatUI.analogy': '打个比方',
  'chatUI.analogyRequest': '请打个比方来解释。',
  'chatUI.author': 'KMP 讲解',
  'chatUI.capture': '{key} 圈选 · {mode}',
  'chatUI.clearHint': '将清除所有对话、未发送的草稿和图片，并停止正在生成的回答。已保存的卡片不受影响。',
  'chatUI.download': '另存图片',
  'chatUI.edit': '修改问题',
  'chatUI.enter': 'Enter 发送',
  'chatUI.existing': '打开已有卡片',
  'chatUI.follow': '继续追问，或粘贴图片…',
  'chatUI.imageQuestion': '这张图里有什么？',
  'chatUI.latest': '回到最新',
  'chatUI.missingImage': '文字已保存，图片没存上。',
  'chatUI.placeholder': '输入你的问题，或粘贴图片…',
  'chatUI.preview': '预览问题',
  'chatUI.quiz': '考考我',
  'chatUI.read': '先读资料',
  'chatUI.reading': '正在读取图片…',
  'chatUI.replace': '替换草稿',
  'chatUI.retry': '重新回答',
  'chatUI.retrySave': '重新保存',
  'chatUI.save': '保存卡片',
  'chatUI.saved': '已保存 · 查看卡片',
  'chatUI.saving': '保存中…',
  'chatUI.search': '配置联网检索',
  'chatUI.setup': '配置提问服务',
  'chatUI.setupHint': '还没配置提问服务。配置后回来，草稿会留在这里。',
  'chatUI.stop': '停止回答',
  'chatUI.stopped': '已停止',
  'chatUI.stopping': '正在停止…',
  'chatUI.stopUncertain': '已停止显示，暂时无法确认服务是否停止。',
  'chatUI.unavailable': '暂时收不到回答，请重试。',
  'chatUI.unknownSave': '暂时无法确认结果，重试时会先检查已有卡片。',
  'chatUI.wait': '正在准备讲解…',
  'cardsUI.unsaved': '这张卡片还有修改没保存',
  'cardsUI.stay': '继续编辑',
  'cardsUI.saveLeave': '保存并离开',
  'cardsUI.discard': '放弃修改',
  'cardsUI.onDisk': '当前文件',
  'cardsUI.mine': '我的修改',
  'cardsUI.conflict': '这张卡片已在别处修改',
  'cardsUI.copyHint': '两份内容都保留了。先复制自己的修改，再重新打开卡片核对。',
  'cardsUI.copy': '复制我的修改',
  'cardsUI.matches': '找到 {n} 张「{word}」，请选择',
  'cardsUI.rawHint': '可编辑标题和完整正文。其他属性会保留。',
  'cardsUI.backup': '备份目录',
  'cardsUI.deleteHint': '只删除列出的卡片。未选中的追问卡会保留。',
  'cardsUI.quiz': '考考我',
  'cardsUI.source': '回到原文',
  'cardsUI.graph': '在图谱中定位',
  'cardsUI.askHint': '回答会作为这张卡片的追问保存。',
  'cardsUI.back': '← 返回「{title}」',
  'cardsUI.search': '搜索标题、关键词或一句话结论',
  'cardsUI.retry': '重新加载',
  'cardsUI.hidden': '已选 {n} 张，其中 {hidden} 张被筛选隐藏',
  'cardsUI.keep': '只保留可见的 {n} 张',
  'cardsUI.clear': '清空选择',
  'cardsUI.filters': '返回筛选结果',
  'cardsUI.review': '查看全部 {n} 张',
  'cardsUI.unselect': '取消全选可见',
  'cardsUI.count': '共 {n} 张',
  'cardsUI.language': '去语言卡中找',
  'learn.stopped': '上次停在第 {n} 页',
  'learn.furthest': '最远读到第 {n} 页',
  'learn.recent': '最近阅读',
  'learn.resume': '继续阅读',
  'learn.start': '从这里开始',
  'learn.read': '开始阅读',
  'learn.previewPage': '正在查看第 {n} 页的出处，原进度已保留',
  'learn.backPage': '回到第 {n} 页',
  'learn.keepReading': '从这里继续读',
  'learn.reload': '切换语言会重载窗口，当前对话、未发文字和附图会清空。仍要切换吗？',
  'learn.activeVault': '正在使用 {path}',
  'learn.pendingVault': '重启后使用 {path}',
  'learn.forced': '启动时指定了记忆库位置，本次以该位置为准。',
  'learn.graphBack': '已定位这张卡片，按 Esc 返回。',
  'learn.capture': '圈选讲解',
  'learn.changeKey': '修改圈选键',
  'learn.hold': '也可以按住 {key} 拖动，松开快捷键发送。',
  'learn.startSelect': '开始圈选',
  'learn.selecting': '拖动圈选 · Esc 取消',
  'learn.draw': '点击开始后，请在 10 秒内拖动鼠标圈选。松开鼠标就会把选区交给当前提问服务，按 Esc 可取消。',
  'learn.notReady': '暂时无法启动圈选。请稍后重试，或按住 {key} 圈选。',
  'learn.backCard': '返回卡片',
  'graph.keyboardHint': '方向键选点，Enter 打开，+ / − 缩放，0 查看全图',
  'cardsUI.previous': '上一张',
  'cardsUI.next': '下一张',
  'cardsUI.loading': '正在加载卡片…',
  'reader.pageJump': '输入页码并按回车跳转',
  'reader.pageRange': '请输入 1 到 {total} 之间的整数',
  'study.matches': '筛选结果 {count} / {total} 份',
  'shell.find': '快速查找',
  'shell.findHint': '搜索卡片或跳转到页面…',
  'shell.finding': '正在搜索卡片…',
  'shell.loading': '正在打开{page}…',
  'shell.failed': '暂时无法打开{page}',
  'shell.panelFailed': '会话小窗暂时无法响应，请重试。',
  'shell.keys': '快捷键',
  'shell.hotkey': '按住 {key} 拖动圈选',
  'shell.newline': 'Shift + Enter 换行',
  'shell.drop': '松开鼠标添加图片',
  'shell.copyDone': '已复制',
} as const;

export default zhCN;
