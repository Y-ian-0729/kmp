# 语言学习模式 · TTS 探针结果（阶段 0）

> 执行时间：2026-12-07
> 执行方式：全自动，未人工干预
> 结论：**方案 §6 的原定方案（纯前端 `speechSynthesis`）在本机不可用，必须改为 Rust SAPI5 为主。**

---

## 1. 探针环境

| 项 | 值 |
|---|---|
| 系统 | Windows（`Windows NT 10.0; Win64; x64`） |
| WebView2 运行时 | **158.0.4370.61** |
| WebView2 内核 | Chromium 158.0.8127.108（`Edg/158.0.0.0`） |
| 探测方式 | 给 `kmp-app.exe` 注入 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333`，用 CDP 在**四个真实窗口**里执行检测代码 |

> 关键：**没有用 Chrome 代替**。Chrome 的 `getVoices()` 返回 19 个 Google 在线音色（含 3 个英文），
> 那是 Chrome 自己的语音服务，与 WebView2 完全是两套东西。用 Chrome 测会得到**完全错误的乐观结论**。

---

## 2. 实测结果

### 2.1 `speechSynthesis` API 存在

四个窗口（`ballmenu.html` / `panel.html` / `ball.html` / `index.html`）一致：

```
hasSS=true  hasUtter=true
```

⇒ **API 存在，不是「不支持」。** 这是第一个坑：特性检测通过 ≠ 能用。

### 2.2 语音列表只有 3 个，全是中文

等 `voiceschanged` 后（`waited=0ms`，说明列表早已就绪，不是异步时序问题）：

```
count=3
  Microsoft Huihui  - Chinese (Simplified, PRC) | zh-CN | local=true | default=true
  Microsoft Kangkang - Chinese (Simplified, PRC) | zh-CN | local=true | default=false
  Microsoft Yaoyao   - Chinese (Simplified, PRC) | zh-CN | local=true | default=false

english voices: []
```

⇒ **`/^en/` 匹配结果为空数组。这是决定性事实：WebView2 里一个英文音色都没有。**

### 2.3 音频通路本身是通的

用中文音色读「测试」，`volume=0.01`（避免真的吵到人）：

```
{"voice":"Microsoft Huihui - Chinese (Simplified, PRC)","events":["start","end"],"ok":true}
```

⇒ `start` + `end` 事件都正常触发。**不是静音、不是自动播放策略、不是 CSP、不是没声音。**
纯粹是「没有英文音色可用」。

### 2.4 用英文音色朗读 ⇒ 直接失败

```
speak => {"ok":false,"reason":"no-en-voice","total":3}
```

---

## 3. 根因：WebView2 只读 OneCore 语音库，而本机 OneCore 里没有英文

Windows 有两套互相独立的语音注册表：

| 语音库 | 注册表位置 | 本机内容 |
|---|---|---|
| **SAPI5**（老，桌面） | `HKLM\SOFTWARE\Microsoft\Speech\Voices\Tokens` | `TTS_MS_EN-US_ZIRA_11.0`（**英文**）、`TTS_MS_ZH-CN_HUIHUI_11.0` |
| **OneCore**（新，移动式） | `HKLM\SOFTWARE\Microsoft\Speech_OneCore\Voices\Tokens` | Huihui / Kangkang / Yaoyao，**全是 zh-CN** |

**WebView2（Chromium 的 `speechSynthesis` 实现）只枚举 OneCore。** 所以：

- 它看得见 3 个中文音色 ✓
- 它看不见 SAPI5 里的 `Zira (en-US)` ✗

这不是本机独有的怪癖。中文 Windows 上 OneCore 的英文语音包（`Microsoft Zira/David OneCore`）
并非总是预装 —— 它属于「可选语言功能」，很多机器上就是没有。
**⇒ 对中文用户来说，纯前端 `speechSynthesis` 大概率拿不到英文音色，这条路不可靠。**

---

## 4. 替代方案实测：Rust SAPI5 完全可用

写了一个独立探针 crate（`windows 0.61` + `Win32_Media_Speech`），在本机实测：

### 4.1 能枚举到英文音色

```
=== SAPI5 (SPCAT_VOICES) ===
count = 2
  [0] desc="Microsoft Huihui Desktop - Chinese (Simplified)" lang="804"
  [1] desc="Microsoft Zira Desktop - English (United States)" lang="409"   ← 找到了
       id=HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\Tokens\TTS_MS_EN-US_ZIRA_11.0
```

判定英文的正确方式：读 token 的 `Attributes\Language` 子键，值为 **`409`**（= `0x0409` = en-US）。
不要靠描述字符串匹配 —— 描述会随系统语言变。

### 4.2 能真的发声，且时长符合预期

| 场景 | 实测耗时 | 判读 |
|---|---|---|
| 正常语速读 `inevitable` | **1518 ms** | 正常（3 音节，语速合理） |
| 慢速 `<rate absspeed="-4"/>` 读同一词 | **2319 ms** | 慢速生效，约 1.53 倍 |
| 说完后状态复位 | `dwRunningState & 2 == 0` 正常 | 可靠检测「说完了」 |
| 打断（`SPF_PURGEBEFORESPEAK`） | **1430 ms**（长句说到 80ms 时打断） | 立刻停，不叠音 |
| 连说两句不打断 | **2488 ms** ≈ 2 × 单句 | 排队行为正确 |

### 4.3 慢速可用

SAPI 支持 SSML 内联标签：`<rate absspeed="-4">inevitable</rate>`，`absspeed` 范围 −10 ~ +10。
**不需要另外存一份「慢速音色」**，同一音色换标签即可。

---

## 5. 对方案的影响（必须改的三处）

### 5.1 读音实现从「纯前端」改为「Rust 为主，前端兜底」

| 方案 | 原定 | 改为 |
|---|---|---|
| 主路径 | 前端 `speechSynthesis` | **Rust SAPI5**（`ISpVoice`） |
| 兜底 | 无 | 前端 `speechSynthesis`（万一某些机器 SAPI5 无英文但 OneCore 有） |
| 都没有 | 显示「暂无读音」 | 提示「系统没有英文语音包」+ 一键跳系统语音设置 |

理由：SAPI5 在这台机器上有英文、OneCore 没有 —— 但**反过来的机器也存在**（装了 OneCore 英文包、
没装 SAPI5 英文语音）。两条路都试，谁先命中用谁。

### 5.2 依赖：`windows` crate 是「零新增下载」

`src-tauri/Cargo.toml` 里 `windows 0.61.3` **已在 `Cargo.lock` 的依赖图里**
（由 `tao` / `tauri` / `tauri-runtime` / `tauri-runtime-wry` / `wry` / `webview2-com` 等 8 个包拉入）。

⇒ 声明为直接依赖**不新增任何下载**，与仓库既有的 `sha1` / `base64` / `encoding_rs` / `jni` 是同一手法
（`Cargo.toml` 里这四处的注释就是这个理由）。

需要的 features（已实测可离线编译）：

```toml
[target.'cfg(windows)'.dependencies]
windows = { version = "0.61", features = [
    "Win32_Foundation",
    "Win32_Media_Speech",
    "Win32_System_Com",
] }
```

> 实测只加这三个就够。`Win32_System_Com_StructuredStorage` / `Win32_System_Variant` 不需要。

### 5.3 COM 初始化：必须在专用线程上

`ISpVoice` 是 COM 对象，要求调用线程先 `CoInitializeEx(COINIT_APARTMENTTHREADED)`。
Tauri 的命令处理线程不保证已初始化 COM，且 STA 线程不能跨线程共享。

**做法**：一个常驻后台线程持有 `ISpVoice`，通过 `std::sync::mpsc` 收朗读请求。
这同时解决了「打断」（`SPF_PURGEBEFORESPEAK`）和「不能并发说」两个问题 ——
单线程天然串行，不需要额外加锁。

---

## 6. 未测但已知的风险

| 风险 | 说明 | 应对 |
|---|---|---|
| 其他机器无任何英文语音 | SAPI5 与 OneCore 都没有 | 返回明确错误码 `lang.tts.noVoice`，界面提示装语音包，**不静默失败** |
| `vendor/wry` 是 patch 进来的 | `Cargo.toml:202` `[patch.crates-io] wry = { path = "vendor/wry" }` | 与本改动无关，但改依赖后必须确认 `cargo build` 仍解析到 vendor 版 |
| 长文本朗读 | 只测了单词，没测整句/长文 | 只对词条和例句提供朗读，长文不提供（本来也不需要） |

---

## 7. 探针脚本归档

| 文件 | 用途 |
|---|---|
| `_probe-tts.html` | 纯 HTML 探针（Chrome 用，**结论不可信**，仅作对照） |
| `_probe-tts-cdp.mjs` | CDP 连真实 WebView2，枚举音色 + 试朗读 |
| `_probe-tts-cdp2.mjs` | 同上，先等 `voiceschanged` 再枚举 |
| `_probe-audio.mjs` | 用中文音色验证音频通路是否通（证明不是静音问题） |
| `%TEMP%\sapi-probe\` | Rust SAPI5 探针 crate，测枚举/朗读/慢速/打断/排队 |

前四个是临时脚本，结论已记入本文档，**可以删除**。
`sapi-probe` crate 是一次性的，实现阶段会把逻辑搬进 `src-tauri/src/lang/tts.rs`。
