// KMP 图标系统（UIplan 全面替换 emoji）
// 风格：线性 stroke-based，stroke-width 1.6，linecap/linejoin: round，24x24 viewBox
// 参考：Lucide / Phosphor / Tabler，对标 Linear / Notion / Vercel 视觉规范

export type IconName =
  | 'dashboard' | 'cards' | 'relations' | 'rec'
  | 'review' | 'recall' | 'debug' | 'settings'
  | 'total' | 'mastered' | 'due' | 'added'
  | 'search' | 'back' | 'edit' | 'copy' | 'menu' | 'expand'
  | 'plus' | 'close' | 'send' | 'brand' | 'memory'
  | 'graph' | 'learn' | 'overview'
  | 'refresh'
  | 'network' | 'tree' | 'question' | 'timeline' | 'path' | 'argument'
  | 'chevron'
  | 'grid' | 'list'
  // scheme-b-main.html demo 图标
  | 'vault' | 'atlas' | 'detect' | 'judge' | 'display' | 'card'
  | 'check' | 'sparkle' | 'message' | 'bell' | 'more' | 'trend' | 'target' | 'flame' | 'clock' | 'arrow-right' | 'chart' | 'alert'
  | 'image' | 'trash'
  // 指令一百零九（2026-11-12）：相似连线用一根"两头带点的细线"，
  // 和 network（三点连线）、relations 都不像，避免图标撞脸。
  | 'link'
  | 'grid' | 'list'
  // 学习区书架（2026-11-11）
  | 'folder' | 'grip' | 'book'
  // 原型顶栏用到的两个线稿（2026-11-12）
  | 'folder-plus' | 'check-list'
  // 阅读页工具带（2026-11-14，批 7）：笔 / 荧光笔 / 橡皮 / 撤销 / 减 / 适合整页 / 退出全屏
  | 'pen' | 'marker' | 'eraser' | 'undo' | 'minus' | 'fit' | 'shrink'
  // 同批补的两个：书签是「加书签」按钮，region 是「显示圈选」（虚线框 = 圈出来的那块）
  | 'bookmark' | 'region' | 'textbox' | 'pin'
  // 卡片区日历（2026-11-13）
  | 'calendar';

const ICONS: Record<IconName, string> = {
  // 侧边栏导航
  dashboard: '<svg viewBox="0 0 24 24"><rect x="3" y="3" width="8" height="8" rx="1.5"/><rect x="13" y="3" width="8" height="5" rx="1.5"/><rect x="13" y="10" width="8" height="11" rx="1.5"/><rect x="3" y="13" width="8" height="8" rx="1.5"/></svg>',
  cards: '<svg viewBox="0 0 24 24"><rect x="3" y="7" width="14" height="10" rx="2"/><path d="M7 11h6"/><path d="M7 14h4"/><path d="M21 9v6"/></svg>',
  relations: '<svg viewBox="0 0 24 24"><circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="6" r="2.5"/><circle cx="12" cy="18" r="2.5"/><path d="M8 7.5 10.5 16"/><path d="M16 7.5 13.5 16"/><path d="M8 6h8"/></svg>',
  rec: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="4"/><circle cx="12" cy="12" r=".8" class="fill"/></svg>',
  review: '<svg viewBox="0 0 24 24"><rect x="3" y="5" width="18" height="16" rx="2"/><path d="M3 9h18"/><path d="M8 3v4"/><path d="M16 3v4"/><path d="M8 14h2"/><path d="M14 14h2"/><path d="M8 17h2"/></svg>',
  recall: '<svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="7"/><path d="M21 21l-4.3-4.3"/><path d="M11 8v3l2 2"/></svg>',
  debug: '<svg viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 9l3 3-3 3"/><path d="M13 15h4"/></svg>',
  // 原型的齿轮（index.html:1089）—— 之前那个是只太阳，用户指出的就是它
  settings: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.6 1.6 0 00.3 1.8l.1.1a2 2 0 11-2.8 2.8l-.1-.1a1.6 1.6 0 00-1.8-.3 1.6 1.6 0 00-1 1.5V21a2 2 0 11-4 0v-.1a1.6 1.6 0 00-1-1.5 1.6 1.6 0 00-1.8.3l-.1.1a2 2 0 11-2.8-2.8l.1-.1a1.6 1.6 0 00.3-1.8 1.6 1.6 0 00-1.5-1H3a2 2 0 110-4h.1a1.6 1.6 0 001.5-1 1.6 1.6 0 00-.3-1.8l-.1-.1a2 2 0 112.8-2.8l.1.1a1.6 1.6 0 001.8.3H9a1.6 1.6 0 001-1.5V3a2 2 0 114 0v.1a1.6 1.6 0 001 1.5 1.6 1.6 0 001.8-.3l.1-.1a2 2 0 112.8 2.8l-.1.1a1.6 1.6 0 00-.3 1.8V9a1.6 1.6 0 001.5 1H21a2 2 0 110 4h-.1a1.6 1.6 0 00-1.5 1z"/></svg>',

  // 统计卡片
  total: '<svg viewBox="0 0 24 24"><rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 9h18"/><path d="M7 5v14"/><path d="M11 5v14"/></svg>',
  mastered: '<svg viewBox="0 0 24 24"><circle cx="12" cy="9" r="5"/><path d="M9 13l-2 8 5-3 5 3-2-8"/></svg>',
  due: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>',
  added: '<svg viewBox="0 0 24 24"><path d="M12 3v18M3 12h18"/></svg>',

  // 通用按钮
  search: '<svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="7"/><path d="M21 21l-4.3-4.3"/></svg>',
  back: '<svg viewBox="0 0 24 24"><path d="M19 12H5"/><path d="M11 5l-7 7 7 7"/></svg>',
  edit: '<svg viewBox="0 0 24 24"><path d="M4 20h4l10-10-4-4L4 16z"/><path d="M13 6l4 4"/></svg>',
  copy: '<svg viewBox="0 0 24 24"><rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h10"/></svg>',
  menu: '<svg viewBox="0 0 24 24"><path d="M4 7h16M4 12h16M4 17h16"/></svg>',
  expand: '<svg viewBox="0 0 24 24"><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/></svg>',
  plus: '<svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>',
  close: '<svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18"/></svg>',
  send: '<svg viewBox="0 0 24 24"><path d="M5 12h14"/><path d="M13 5l7 7-7 7"/></svg>',
  brand: '<svg viewBox="0 0 24 24"><path d="M4 7l8-4 8 4-8 4z"/><path d="M4 7v10l8 4 8-4V7"/><path d="M12 11v10"/></svg>',

  // 记忆库（Vault 四 Tab，阶段 A）
  memory: '<svg viewBox="0 0 24 24"><path d="M4 5h5a2 2 0 0 1 2 2v11a2 2 0 0 0-2-2H4z"/><path d="M20 5h-5a2 2 0 0 0-2 2v11a2 2 0 0 1 2-2h5z"/></svg>',
  overview: '<svg viewBox="0 0 24 24"><rect x="3" y="3" width="8" height="8" rx="1.5"/><rect x="13" y="3" width="8" height="8" rx="1.5"/><rect x="3" y="13" width="8" height="8" rx="1.5"/><rect x="13" y="13" width="8" height="8" rx="1.5"/><path d="M13 7h8"/></svg>',
  graph: '<svg viewBox="0 0 24 24"><circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="6" r="2.5"/><circle cx="12" cy="18" r="2.5"/><path d="M8 7.5 10.5 16"/><path d="M16 7.5 13.5 16"/><path d="M6 8.5v7"/></svg>',
  learn: '<svg viewBox="0 0 24 24"><path d="M4 19V5a2 2 0 0 1 2-2h14v14H7a3 3 0 0 0-3 3z"/><path d="M4 19a3 3 0 0 1 3-3h13"/><path d="M8 7h8"/><path d="M8 11h6"/></svg>',

  // 图谱操作（阶段 B）
  refresh: '<svg viewBox="0 0 24 24"><path d="M20 12a8 8 0 1 1-2.34-5.66"/><path d="M20 4v4h-4"/></svg>',
  link: '<svg viewBox="0 0 24 24"><circle cx="6" cy="12" r="2.2"/><circle cx="18" cy="12" r="2.2"/><path d="M8.6 12h6.8"/></svg>',

  // 六镜镜头（阶段 E：卡片网络/层级树/问题树/时间线/技能路径/论证）
  network: '<svg viewBox="0 0 24 24"><circle cx="7" cy="7" r="2.5"/><circle cx="17" cy="7" r="2.5"/><circle cx="12" cy="17" r="2.5"/><path d="M9 8.3l2.4 6.2M15 8.3l-2.4 6.2"/></svg>',
  tree: '<svg viewBox="0 0 24 24"><path d="M12 3v6"/><path d="M6 9h12"/><path d="M6 9v5M12 9v5M18 9v5"/><path d="M3 16h6M9 16h6M15 16h6"/></svg>',
  question: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M9.6 9.3a2.5 2.5 0 1 1 3.2 3.1c-.9.5-1.4 1.1-1.4 2.1M12 17.6h.01"/></svg>',
  timeline: '<svg viewBox="0 0 24 24"><path d="M3 12h18"/><circle cx="6" cy="12" r="2.5"/><circle cx="12" cy="12" r="2.5"/><circle cx="18" cy="12" r="2.5"/></svg>',
  // 卡片区日历（2026-11-13）：日历框 + 两个挂耳 + 一条分隔线
  calendar: '<svg viewBox="0 0 24 24"><rect x="3" y="5" width="18" height="16" rx="2.5"/><path d="M3 10h18"/><path d="M8 3v4"/><path d="M16 3v4"/><circle cx="8.5" cy="14" r="1.1" class="fill"/><circle cx="12" cy="14" r="1.1" class="fill"/>',
  path: '<svg viewBox="0 0 24 24"><circle cx="5" cy="12" r="2.5"/><circle cx="19" cy="12" r="2.5"/><path d="M7.5 12h8.5"/><path d="M15.5 9.5l4 2.5-4 2.5"/></svg>',
  argument: '<svg viewBox="0 0 24 24"><path d="M12 4v16M5 20h14"/><path d="M12 4H6"/><path d="M12 4h6"/><path d="M3 6h6v4H3zM15 6h6v4h-6z"/></svg>',

  // 折叠组箭头（阶段 E「更多」）
  chevron: '<svg viewBox="0 0 24 24"><path d="M6 9l6 6 6-6"/></svg>',

  // 记忆库视图切换
  grid: '<svg viewBox="0 0 24 24"><rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/></svg>',
  list: '<svg viewBox="0 0 24 24"><path d="M8 6h13M8 12h13M8 18h13"/><path d="M3 6h.01M3 12h.01M3 18h.01"/></svg>',

  // scheme-b-main.html demo 图标
  vault: '<svg viewBox="0 0 24 24"><path d="M4 6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6z"/><path d="M9 12h6"/><path d="M12 9v6"/></svg>',
  atlas: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 3c-2.5 4-2.5 14 0 18"/><path d="M12 3c2.5 4 2.5 14 0 18"/><path d="M3 12h18"/></svg>',
  detect: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="6"/><circle cx="12" cy="12" r="2"/></svg>',
  judge: '<svg viewBox="0 0 24 24"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="M9 12l2 2 4-4"/></svg>',
  display: '<svg viewBox="0 0 24 24"><rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/></svg>',
  card: '<svg viewBox="0 0 24 24"><rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 10h18"/><path d="M7 15h4"/></svg>',
  check: '<svg viewBox="0 0 24 24"><path d="M20 6L9 17l-5-5"/></svg>',
  sparkle: '<svg viewBox="0 0 24 24"><path d="M12 2l1.5 4.5L18 8l-4.5 1.5L12 14l-1.5-4.5L6 8l4.5-1.5L12 2z"/><path d="M19 15l1 2 2 1-2 1-1 2-1-2-2-1 2-1 1-2z"/></svg>',
  message: '<svg viewBox="0 0 24 24"><path d="M21 11.5a8.38 8.38 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.38 8.38 0 0 1-3.8-.9L3 21l1.9-5.7A8.38 8.38 0 0 1 4 11.5a8.5 8.5 0 0 1 4.7-7.6 8.38 8.38 0 0 1 3.8-.9h.5a8.48 8.48 0 0 1 8 8v.5z"/></svg>',
  bell: '<svg viewBox="0 0 24 24"><path d="M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9"/><path d="M13.73 21a2 2 0 0 1-3.46 0"/></svg>',
  more: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/></svg>',
  trend: '<svg viewBox="0 0 24 24"><path d="M23 6l-9.5 9.5-5-5L1 18"/><path d="M17 6h6v6"/></svg>',
  chart: '<svg viewBox="0 0 24 24"><path d="M18 20V10M12 20V4M6 20v-6"/></svg>',
  target: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="6"/><circle cx="12" cy="12" r="2"/></svg>',
  alert: '<svg viewBox="0 0 24 24"><path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"/><path d="M12 9v4M12 17h.01"/></svg>',
  flame: '<svg viewBox="0 0 24 24"><path d="M8.5 14.5A5.5 5.5 0 0 0 12 4a6.94 6.94 0 0 1 4 12 3 3 0 0 1-1 1.5 5 5 0 0 1-6 0 3 3 0 0 1-1-1.5c0-1.2.5-2.5 1.5-4.5"/></svg>',
  clock: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/></svg>',
  'arrow-right': '<svg viewBox="0 0 24 24"><line x1="5" y1="12" x2="19" y2="12"/><polyline points="12 5 19 12 12 19"/></svg>',

  // 主对话首页（2026-10-21）：贴图入口 / 清除对话
  image: '<svg viewBox="0 0 24 24"><rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="M21 15l-5-5L5 21"/></svg>',
  trash: '<svg viewBox="0 0 24 24"><path d="M3 6h18"/><path d="M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/><path d="M10 11v6M14 11v6"/></svg>',

  // 学习区书架（2026-11-11）
  folder: '<svg viewBox="0 0 24 24"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>',
  grip: '<svg viewBox="0 0 24 24"><circle cx="9" cy="6" r="1" class="fill"/><circle cx="15" cy="6" r="1" class="fill"/><circle cx="9" cy="12" r="1" class="fill"/><circle cx="15" cy="12" r="1" class="fill"/><circle cx="9" cy="18" r="1" class="fill"/><circle cx="15" cy="18" r="1" class="fill"/></svg>',
  // 原型 index.html 1074-1078 / 1081-1083 行的原图，一字未改
  'folder-plus': '<svg viewBox="0 0 24 24"><path d="M3 7a2 2 0 012-2h4l2 2h8a2 2 0 012 2v8a2 2 0 01-2 2H5a2 2 0 01-2-2z"/><path d="M12 11v5M9.5 13.5h5"/></svg>',
  'check-list': '<svg viewBox="0 0 24 24"><path d="M4 7l2 2 3-3M4 17l2 2 3-3M13 8h7M13 18h7"/></svg>',
  book: '<svg viewBox="0 0 24 24"><path d="M4 4.5A2.5 2.5 0 0 1 6.5 2H20v16H6.5A2.5 2.5 0 0 0 4 20.5z"/><path d="M4 20.5A2.5 2.5 0 0 1 6.5 18H20v4H6.5A2.5 2.5 0 0 1 4 20.5z"/></svg>',

  // ── 阅读页工具带（2026-11-14，批 7）─────────────────────────────
  // 笔：斜握的笔杆 + 笔尖，跟 edit（方头铅笔）区分开，避免撞脸
  pen: '<svg viewBox="0 0 24 24"><path d="M4 20l1.2-4.2L15.8 5.2a2.1 2.1 0 0 1 3 3L8.2 18.8z"/><path d="M14.4 6.6l3 3"/></svg>',
  // 荧光笔：粗头 + 底部一道横线（示意"划过去留下一条带"）
  marker: '<svg viewBox="0 0 24 24"><path d="M5.5 17.5h6l7.2-7.2a2.1 2.1 0 0 0-3-3l-7.2 7.2z"/><path d="M4 21h16"/></svg>',
  // 橡皮：斜置的方块，中间一条分界（擦到只剩一半的样子）
  eraser: '<svg viewBox="0 0 24 24"><path d="M8.2 20H5.6L3 17.4 13.4 7l6.6 6.6-5.8 5.8z"/><path d="M8 12.4l6.6 6.6"/></svg>',
  // 撤销：向左回转的箭头
  undo: '<svg viewBox="0 0 24 24"><path d="M4 9h10a5 5 0 0 1 0 10H8"/><path d="M4 9l4-4"/><path d="M4 9l4 4"/></svg>',
  minus: '<svg viewBox="0 0 24 24"><path d="M5 12h14"/></svg>',
  // 适合整页：一张纸 + 四角向内的箭头
  fit: '<svg viewBox="0 0 24 24"><rect x="4" y="3" width="16" height="18" rx="2"/><path d="M9 9h6M9 12h6M9 15h4"/></svg>',
  // 退出全屏：expand 的反向（四角朝内收）
  shrink: '<svg viewBox="0 0 24 24"><path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5"/></svg>',
  // 书签：下方带缺口的那张"夹在书里的角标"（与 tag 类图标区分：底部是尖的）
  bookmark: '<svg viewBox="0 0 24 24"><path d="M6 4.5A1.5 1.5 0 0 1 7.5 3h9A1.5 1.5 0 0 1 18 4.5V21l-6-4-6 4z"/></svg>',
  // 显示圈选：虚线框 —— 一眼就知道是"框出来的那一块"，不是文字也不是图片
  region: '<svg viewBox="0 0 24 24"><path d="M4 8V5.5A1.5 1.5 0 0 1 5.5 4H8"/><path d="M16 4h2.5A1.5 1.5 0 0 1 20 5.5V8"/><path d="M20 16v2.5a1.5 1.5 0 0 1-1.5 1.5H16"/><path d="M8 20H5.5A1.5 1.5 0 0 1 4 18.5V16"/><path d="M9 9h6v6H9z"/></svg>',
  // 文本框：一个虚线方框 + 里面两行字（要一眼区别于 region 的实心小方框）
  textbox: '<svg viewBox="0 0 24 24"><rect x="3.5" y="5.5" width="17" height="13" rx="2" stroke-dasharray="3 2.4"/><path d="M7 10.5h6M7 14h10"/></svg>',
  // 标注钉点（批 10）：一个带定位针的圆点 —— 和图片、文本框都不同类，
  // 它是"在地图上钉一个记号"，所以画成图钉而不是方框。
  pin: '<svg viewBox="0 0 24 24"><path d="M12 21c3.6-4.2 6-7.4 6-10a6 6 0 1 0-12 0c0 2.6 2.4 5.8 6 10z"/><circle cx="12" cy="10.6" r="2.1"/></svg>',
};

/**
 * 返回 SVG 字符串（不含外层 span，便于直接 innerHTML 注入）。
 * 调用方负责包 <span class="icon"> 容器或直接塞入 .nav-item__icon 等。
 *
 * 这里统一注入线性描边规范（fill="none" stroke="currentColor" …），
 * 保证无论外层是否有 .icon 样式，SVG 都能正确渲染；
 * 对 .fill 类元素额外保留实心填充（如历史 weak 图标里的提示点；该图标已随薄弱体系下线）。
 */
export function iconSvg(name: IconName): string {
  const raw = ICONS[name] ?? '';
  if (!raw) return '';
  return raw
    .replace(
      /<svg\b([^>]*)>/,
      `<svg$1 fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">`
    )
    .replace(/class="fill"/g, 'fill="currentColor" stroke="none" class="fill"');
}

/**
 * 创建一个带 .icon 容器的 <span>，textContent 改用 innerHTML 注入 SVG。
 * 兼容旧代码 `icon.textContent = '📊'` 的写法：替换为 `setIcon(el, 'dashboard')`。
 */
export function setIcon(el: HTMLElement, name: IconName): void {
  el.innerHTML = iconSvg(name);
}

/**
 * 创建图标 span 元素（替代旧 `document.createElement('span') + textContent='📊'`）。
 */
export function createIcon(name: IconName, className = 'nav-item__icon'): HTMLSpanElement {
  const span = document.createElement('span');
  span.className = className;
  span.setAttribute('aria-hidden', 'true');
  span.innerHTML = iconSvg(name);
  return span;
}
