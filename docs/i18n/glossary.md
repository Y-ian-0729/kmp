# i18n 术语表（glossary）

> 这份表是**机翻 prompt 的前缀**，也是人工复核的判据。
> 方案 §7.2 要求"术语表必须先定"：同一句 `圈选` 在八份字典里翻成八种说法，
> 用户切语言时看到的是**换了个产品**，而不是换了个语言。

## 使用方式

1. 机翻时把整张表塞进 prompt（表格形式，见文件末尾的「机器可读段」）。
2. 人工复核时**先查术语**再看句子：术语错了，句子再通顺也是错的。
3. 加新词**只能加在末尾**，不要重排 —— 重排会让所有历史 diff 变成噪声。

## 三条原则

**① 界面词优先服从「它在界面上长什么样」，不服从「它的字典释义」。**

`卡片` 的字典释义是 `card`，但本产品里它是**一个具体物件**（一张 md 文件），
所以固定 `card`，不用 `note` / `item` / `tile`。

**② 英文是全语种的锚，其它语种从英文转，不从中文转。**

原因不是"英文更好"，是**中→德/日/泰的直接机翻质量明显低于中→英→德/日/泰**
（训练数据里中文-小语种的对齐远少于英文-小语种）。这条要写进流水线：
`zh-CN.ts → en.ts →（ja / ko / th / de / es / fr）`。

**③ 专有名词不翻，但要看语境。**

`KMP` 是产品名，永远不翻。`Vault`（记忆库目录）在中文里叫「记忆库」，
但**磁盘上的目录名仍叫 `认知卡片`** —— 那是数据，翻了就找不到文件了
（见方案 §3「不能翻的东西」）。

## 主表

| zh | en | ja | ko | th | de | es | fr | 备注 |
|---|---|---|---|---|---|---|---|---|
| 卡片 | card | カード | 카드 | การ์ด | Karte | tarjeta | fiche | 产品核心物件，一处也不能漂 |
| 圈选 | capture | 範囲選択 | 캡처 | การเลือกพื้นที่ | Auswahl | captura | capture | **不用** `selection`：和文本选中混淆 |
| 判读 | analyze | 判定 | 판독 | วิเคราะห์ | Auswerten | análisis | analyse | 模型读卡片这个动作 |
| 记忆库 | vault | 保管庫 | 보관함 | คลัง | Tresor | bóveda | coffre | 存卡片的目录 |
| 学习区 | study | 学習エリア | 학습 구역 | พื้นที่เรียน | Lernbereich | zona de estudio | espace étude | 一级导航 |
| 图谱 | graph | グラフ | 그래프 | กราฟ | Graph | grafo | graphe | 一级导航 |
| 主对话 | chat | チャット | 대화 | แชท | Chat | chat | discussion | 一级导航，**不叫** main chat |
| 设置 | settings | 設定 | 설정 | การตั้งค่า | Einstellungen | ajustes | réglages | |
| 要点 | key points | 要点 | 요점 | ประเด็นสำคัญ | Kernpunkte | puntos clave | points clés | 卡片小节标题，**磁盘上仍是 `## 要点`** |
| 溯源 | source | 出典 | 출처 | แหล่งที่มา | Quelle | fuente | source | 同上，磁盘仍是 `## 溯源` |
| 原文 | original | 原文 | 원문 | ต้นฉบับ | Original | original | original | 同上，磁盘仍是 `## 原文` |
| 学科卡 | subject card | 科目カード | 과목 카드 | การ์ดวิชา | Fachkarte | tarjeta de materia | fiche matière | origin=`subject` |
| 名词卡 | term card | 用語カード | 용어 카드 | การ์ดคำศัพท์ | Begrifftskarte | tarjeta de término | fiche terme | origin=`term`，界面叫「名词卡」但数据值仍是 `term` |
| 关系卡 | link card | 関連カード | 관계 카드 | การ์ดความเชื่อมโยง | Verknüpfungskarte | tarjeta de relación | fiche relation | origin=`bridge` |
| 点读卡 | read-aloud card | 読み上げカード | 낭독 카드 | การ์ดอ่านออกเสียง | Vorlesekarte | tarjeta de lectura | fiche lecture | origin=`study` |
| 圈选卡 | capture card | 範囲選択カード | 캡처 카드 | การ์ดเลือกพื้นที่ | Auswahlkarte | tarjeta de captura | fiche capture | origin 为空 |
| 悬浮球 | floating ball | フローティングボール | 플로팅 볼 | ลูกบอลลอย | Schwebekugel | bola flotante | bulle flottante | 桌面小窗 |
| 会话面板 | chat panel | チャットパネル | 대화 패널 | แผงแชท | Chat-Panel | panel de chat | panneau de discussion | |
| 热键 | hotkey | ホットキー | 단축키 | ปุ่มลัด | Tastenkürzel | atajo | raccourci | 不用 `shortcut`（德语 Kürzel 更短，窗口窄） |

## 长度纪律

窗口是**固定尺寸**的，译文长了不是"换行"，是**被截断**（方案 §8.3）：

| 窗口 | 尺寸 | 约束 |
|---|---|---|
| `kmp-panel` | 380×560 | 标题类译文 ≤ 原文 1.3× |
| `kmp-ballmenu` | 212×172 | **≤ 原文 1.15×**，超了菜单项会折行挤掉最后一项 |
| `kmp-ball` | 80×80 | 只有一个状态词，≤ 4 字符 |

工具 `tools/i18n_quality.mjs` 会在超过 1.8× 时报错、1.3× 时告警。

## 机器可读段

> 机翻脚本直接读这一段（`tools/i18n_mt_prompt.mjs` 会把它拼进 prompt）。
> 改这里的措辞等于改 prompt，改完请跑一遍 `node tools/i18n_quality.mjs --check`。

```glossary
card=card|カード|카드|การ์ด|Karte|tarjeta|fiche
capture=capture|範囲選択|캡처|การเลือกพื้นที่|Auswahl|captura|capture
analyze=analyze|判定|판독|วิเคราะห์|Auswerten|análisis|analyse
vault=vault|保管庫|보관함|คลัง|Tresor|bóveda|coffre
study=study|学習エリア|학습 구역|พื้นที่เรียน|Lernbereich|zona de estudio|espace étude
graph=graph|グラフ|그래프|กราฟ|Graph|grafo|graphe
chat=chat|チャット|대화|แชท|Chat|chat|discussion
settings=settings|設定|설정|การตั้งค่า|Einstellungen|ajustes|réglages
key points=key points|要点|요점|ประเด็นสำคัญ|Kernpunkte|puntos clave|points clés
source=source|出典|출처|แหล่งที่มา|Quelle|fuente|source
original=original|原文|원문|ต้นฉบับ|Original|original|original
subject card=subject card|科目カード|과목 카드|การ์ดวิชา|Fachkarte|tarjeta de materia|fiche matière
term card=term card|用語カード|용어 카드|การ์ดคำศัพท์|Begriffskarte|tarjeta de término|fiche terme
link card=link card|関連カード|관계 카드|การ์ดความเชื่อมโยง|Verknüpfungskarte|tarjeta de relación|fiche relation
read-aloud card=read-aloud card|読み上げカード|낭독 카드|การ์ดอ่านออกเสียง|Vorlesekarte|tarjeta de lectura|fiche lecture
capture card=capture card|範囲選択カード|캡처 카드|การ์ดเลือกพื้นที่|Auswahlkarte|tarjeta de captura|fiche capture
floating ball=floating ball|フローティングボール|플로팅 볼|ลูกบอลลอย|Schwebekugel|bola flotante|bulle flottante
chat panel=chat panel|チャットパネル|대화 패널|แผงแชท|Chat-Panel|panel de chat|panneau de discussion
hotkey=hotkey|ホットキー|단축키|ปุ่มลัด|Tastenkürzel|atajo|raccourci
```

语种顺序固定为：`en|ja|ko|th|de|es|fr`（与 `LOCALES` 一致，去掉 `zh-CN`）。
