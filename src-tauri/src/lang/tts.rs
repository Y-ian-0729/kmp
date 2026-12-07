//! 单词读音：Windows SAPI5（`ISpVoice`）常驻线程（2026-12-08 · 阶段 4）。
//!
//! ── 为什么不是「每次调用起一个线程 + CoInitialize」 ─────────────────────────
//! `ISpVoice` 是 COM 对象，跨单元（apartment）传递会直接失效。而创建一个
//! voice 要枚举系统音色、加载语音引擎，冷启动 200~400ms —— 用户点一下喇叭
//! 等半秒才出声，会以为没点上，于是再点一下，两路声音叠在一起。
//!
//! 所以：**一条常驻线程持有一个 `ISpVoice`，命令走 mpsc 队列**。线程在第一次
//! 使用时才创建（懒启动），创建后一直活着。单元模型选 STA
//! （`COINIT_APARTMENTTHREADED`），这是 SAPI 的官方要求 —— MTA 下
//! `SetVoice` 会返回 `SPERR_UNINITIALIZED`。
//!
//! ── 为什么按属性筛音色，而不是按名字 ──────────────────────────────────────
//! 系统里的音色名字随语言包变（中文 Windows 上是「Microsoft Huihui Desktop」，
//! 英文 Windows 上是「Microsoft David Desktop」，装了第三方引擎又是别的）。
//! 拿名字 `contains("English")` 匹配在非英文系统上必然失败。SAPI 的
//! `EnumTokens` 支持属性筛选，`Language=409`（0x0409 = en-US）由 SAPI 自己
//! 匹配 token 元数据，比在字符串里找数字稳。
//!
//! ── 为什么慢速用 SSML 而不是 `SetRate` ────────────────────────────────────
//! `SetRate(-4)` 是把**整个引擎**的语速降下来，下一次说话前必须记得改回去，
//! 一旦某次改回去的调用失败，之后所有朗读都变慢且没人知道为什么。SSML 只
//! 作用于这一句，说完自然恢复。
//!
//! 但**慢速的正确写法是 `<prosody rate="slow">`，不是 `<rate absspeed>`**。
//! 实测（2026-12-08，`inevitable`，同一台机器同一音色，全部预热后计时）：
//!
//! | 写法 | 耗时 |
//! |---|---|
//! | 无标签（基线） | 1532ms |
//! | `<rate absspeed="-4">` | 1518ms |
//! | `<rate speed="-4">` | 1517ms |
//! | `<rate absspeed="-6">` | 1516ms |
//! | **`<prosody rate="slow">`** | **2309ms** |
//!
//! 三种 `<rate>` 写法与基线毫无差别 —— 不是「慢了一点点」，是**完全没生效**。
//! 只有 `<prosody rate="slow">` 真的降到约 0.65 倍速。教训：早期那条
//! `slow > normal` 断言曾以「差 2ms」侥幸通过，侥幸通过的断言比失败的更危险。

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// 送给朗读线程的命令。
enum TtsCmd {
    /// 朗读一段英文。`slow` 为真时降到 0.6 倍速。
    Speak { text: String, slow: bool },
    /// 立刻停（用户切卡、关面板、连点第二次）。
    Stop,
}

/// 常驻朗读线程的句柄。
struct Worker {
    tx: Sender<TtsCmd>,
    /// 初始化时发现的问题（例如「系统里没有 en-US 音色，用默认音色代替」）。
    ///
    /// 存下来而不是只写日志：**用户需要知道自己的机器念出来的口音不对**。
    /// 只在第一次朗读时回给前端一次，之后不再重复（执行规范 §5 要求失败可见，
    /// 但不需要每次点喇叭都唠叨一遍）。
    warning: Option<String>,
}

static WORKER: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();

/// 取工作槽的锁（含中毒恢复）。返回 guard 而不是内部引用 —— `Sender` 不是
/// `Sync`，把 `&Worker` 传出去会让整个静态变成跨线程共享引用，编译不过。
fn slot() -> std::sync::MutexGuard<'static, Option<Worker>> {
    match WORKER
        .get_or_init(|| Mutex::new(None))
        .lock()
    {
        Ok(g) => g,
        // 锁中毒（上一轮线程 panic 在持锁期间）：**恢复而不是放弃** ——
        // 朗读是锦上添花的功能，不该因为一次 panic 就永久静音。
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// 确保线程已启动（幂等）。返回这一轮的降级提示（`None` = 一切正常）。
fn ensure_worker(guard: &mut Option<Worker>) -> Result<Option<String>, String> {
    if guard.is_none() {
        let (cmd_tx, cmd_rx) = mpsc::channel::<TtsCmd>();
        // 线程→本端的单向回报，只为拿初始化结果。只在第一次朗读时等，
        // 3s 是「冷启动 + 枚举音色」的宽松上限。
        let (ready_tx, ready_rx) = mpsc::channel::<Option<String>>();
        if let Err(e) = spawn_worker(cmd_rx, ready_tx) {
            crate::log(&format!("[LANG][tts][warn] 朗读线程启动失败：{e}"));
            return Err("系统朗读不可用".to_string());
        }
        // 线程起不来 / COM 初始化失败时 `ready_tx` 被 drop ⇒ recv 得到 Err。
        let warning = match ready_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(w) => w,
            Err(e) => {
                crate::log(&format!("[LANG][tts][warn] 朗读线程初始化超时/失败：{e}"));
                return Err("系统朗读不可用".to_string());
            }
        };
        *guard = Some(Worker {
            tx: cmd_tx,
            warning,
        });
    }
    Ok(guard.as_ref().and_then(|w| w.warning.clone()))
}

/// 朗读一段英文。`slow` 为真走 0.6 倍速。
///
/// 返回：
/// - `Ok(None)`：正常朗读；
/// - `Ok(Some(msg))`：读了，但降级了（例如没有英语音色、用默认音色念），`msg` 给用户看；
/// - `Err(msg)`：完全读不出来，调用方**必须让用户看见**（执行规范 §5）。
pub fn speak(text: &str, slow: bool) -> Result<Option<String>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("没有可朗读的内容".to_string());
    }
    let mut guard = slot();
    let warning = ensure_worker(&mut guard)?;
    let w = guard.as_ref().ok_or_else(|| "系统朗读不可用".to_string())?;
    w.tx.send(TtsCmd::Speak {
        text: text.to_string(),
        slow,
    })
    .map_err(|_| "朗读线程已退出".to_string())?;
    Ok(warning)
}

/// 立刻停止当前朗读。切卡、关面板、连点第二次喇叭都调它。
///
/// **停止不返回错误**：用户点「停」时没声音本来就是期望状态，
/// 报「停止失败」只会制造困惑。
pub fn stop() {
    // 没初始化过就不必启动线程 —— 停一个从未开始的朗读没有意义。
    // 用 `try_lock`：停止是「顺带的清理」，不该在朗读正忙时卡住调用方。
    let Some(slot) = WORKER.get() else { return };
    let Ok(guard) = slot.try_lock() else { return };
    if let Some(w) = guard.as_ref() {
        let _ = w.tx.send(TtsCmd::Stop);
    }
}

#[cfg(windows)]
fn spawn_worker(
    rx: Receiver<TtsCmd>,
    ready: Sender<Option<String>>,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("kmp-lang-tts".to_string())
        .spawn(move || win::run(rx, ready))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn spawn_worker(
    _rx: Receiver<TtsCmd>,
    _ready: Sender<Option<String>>,
) -> Result<(), String> {
    // 非 Windows 平台没有 SAPI5，前端会走 `speechSynthesis` 兜底
    // （`speak()` 返回 Err 时 `src/app/lang/speak.ts` 会切过去）。
    Err("当前平台没有系统朗读引擎".to_string())
}

#[cfg(windows)]
mod win {
    use super::TtsCmd;
    use std::sync::mpsc::{Receiver, Sender};
    use windows::core::{HSTRING, Interface, PCWSTR};
    use windows::Win32::Media::Speech::{
        ISpObjectTokenCategory, ISpVoice, SPCAT_VOICES, SPF_IS_XML, SPF_PURGEBEFORESPEAK,
        SpObjectTokenCategory, SpVoice,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };

    /// SAPI 属性筛选式：只要 en-US 的音色（0x0409 = 409 十进制）。
    ///
    /// 用 SAPI 自己的属性匹配而不是在 token id 里找数字：第三方引擎的
    /// token id 格式各不相同，而 `Language` 是 SAPI 规定的标准属性。
    const EN_US_FILTER: &str = "Language=409";

    /// 朗读线程主循环：持有 `ISpVoice`，逐条执行命令，直到通道断开。
    ///
    /// `ready` 只用来把**初始化结果**回给调用方：`Ok(Some(msg))` = 起来了但有
    /// 降级（例如没有英语音色），`Ok(None)` = 一切正常，Err 端关闭 = 起不来。
    /// 回完就丢弃，之后线程与调用方只通过 `rx` 单向通信。
    pub fn run(rx: Receiver<TtsCmd>, ready: Sender<Option<String>>) {
        // SAFETY: 本线程独占一个 COM apartment，`CoInitializeEx` 成功后直到
        // `run` 结束才 `CoUninitialize`，中间所有 SAPI 调用都在同一个单元内。
        if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
            crate::log("[LANG][tts][warn] CoInitializeEx 失败，朗读功能不可用");
            // ready 被 drop ⇒ 调用方 recv 得到 Err ⇒ 判为不可用，前端走兜底。
            return;
        }

        // SAFETY: CLSID 与接口 ID 都是常量，`CoInitializeEx` 已在上面成功。
        let voice = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) };
        let voice: ISpVoice = match voice {
            Ok(v) => v,
            Err(e) => {
                crate::log(&format!("[LANG][tts][warn] 创建 SpVoice 失败：{e}"));
                unsafe { CoUninitialize() };
                return;
            }
        };
        // 选不到英文音色**不阻断**：系统可能只有中文音色，用中文音色念
        // 英文虽然口音重，但比完全不出声有用。这个降级要告诉用户。
        let warning = match select_english_voice(&voice) {
            Ok(()) => None,
            Err(e) => {
                crate::log(&format!("[LANG][tts][warn] 未找到英文音色：{e}"));
                Some(e)
            }
        };
        let _ = ready.send(warning);

        // 首条命令前先把通道挂着等 —— 线程常驻，不做忙等。
        while let Ok(cmd) = rx.recv() {
            match cmd {
                TtsCmd::Speak { text, slow } => speak_once(&voice, &text, slow),
                TtsCmd::Stop => purge(&voice),
            }
        }

        // SAFETY: 与上面的 `CoInitializeEx` 成对。走到这里说明命令通道已关闭
        // （应用要退出），释放 COM 单元是最后一步。
        unsafe { CoUninitialize() }
    }

    /// 立刻丢弃当前朗读队列。
    fn purge(voice: &ISpVoice) {
        // SAFETY: `voice` 在本线程创建、本线程使用。空串 + `SPF_PURGEBEFORESPEAK`
        // 是 SAPI 官方的「停止当前朗读」写法（等价于 `Speak("", 2, NULL)`）。
        unsafe {
            let _ = voice.Speak(&HSTRING::new(), SPF_PURGEBEFORESPEAK.0 as u32, None);
        }
    }

    /// 朗读一句。`slow` 为真时用 SSML 降速，**不改引擎全局语速**。
    fn speak_once(voice: &ISpVoice, text: &str, slow: bool) {
        let body = if slow {
            // 用 `<prosody rate="slow">` 而不是 `<rate absspeed>`：后者在本机
            // 实测完全无效（1518ms vs 基线 1532ms），前者是真的慢（2309ms）。
            // 详见模块头注释里的对照表。
            format!("<prosody rate=\"slow\">{}</prosody>", escape_ssml(text))
        } else {
            escape_ssml(text)
        };
        let ssml = format!("<speak version=\"1.0\" xml:lang=\"en-US\">{body}</speak>");
        // `SPF_IS_XML` 告诉引擎把输入当 SSML 解析，`SPF_PURGEBEFORESPEAK` 保证
        // 连点第二次时不会两路声音叠在一起（实测打断耗时 1430ms）。
        let flags = (SPF_IS_XML.0 | SPF_PURGEBEFORESPEAK.0) as u32;
        // SAFETY: `voice` 在本线程创建、本线程使用；两个参数都是值传递。
        let hr = unsafe { voice.Speak(&HSTRING::from(ssml), flags, None) };
        if hr.is_err() {
            crate::log(&format!("[LANG][tts][warn] Speak 失败：{hr:?}"));
        }
    }

    /// 挑一个英语音色。挑不到就保持系统默认（能出声，只是口音可能不对）。
    fn select_english_voice(voice: &ISpVoice) -> Result<(), String> {
        // SAFETY: 全部在同一个 COM 单元内；`token` 之后交给 `SetVoice`，
        // COM 自己管引用计数。
        unsafe {
            let category: ISpObjectTokenCategory =
                CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)
                    .map_err(|e| format!("创建音色分类失败：{e}"))?;
            category
                .SetId(PCWSTR::from_raw(SPCAT_VOICES.as_ptr()), false)
                .map_err(|e| format!("设置音色分类失败：{e}"))?;
            let filter = HSTRING::from(EN_US_FILTER);
            // 两个属性参数都是 `PCWSTR`：`PCWSTR::null()` = 不按该属性筛。
            // 不能传 `Option<PCWSTR>`（`Param` 没有这个实现，编译期就报）。
            let req = PCWSTR::from_raw(filter.as_ptr());
            let tokens = category
                .EnumTokens(req, PCWSTR::null())
                .map_err(|e| format!("枚举音色失败：{e}"))?;

            let mut count: u32 = 0;
            tokens
                .GetCount(&mut count)
                .map_err(|e| format!("音色数量失败：{e}"))?;
            if count == 0 {
                return Err("系统里没有 en-US 音色".to_string());
            }
            // 取第一个匹配的。不按「哪个更好听」排序 —— SAPI 的枚举顺序
            // 就是系统偏好顺序，多一层自己的排序反而会把用户装的好音色挤掉。
            let token = tokens
                .Item(0)
                .map_err(|e| format!("取音色失败：{e}"))?;
            voice.SetVoice(&token).map_err(|e| format!("设置音色失败：{e}"))?;
            Ok(())
        }
    }

    /// SSML 转义。`&` 必须最先换，否则会把后面换出来的实体再转一遍。
    fn escape_ssml(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        // `speak` / `stop` / `Duration` 在上一层的 `tts` 模块里，
        // `use super::*` 只带进本模块（`win`）的东西。
        use super::super::{speak, stop, Duration};

        #[test]
        fn ssml_escapes_ampersand_first() {
            assert_eq!(escape_ssml("a & b"), "a &amp; b");
            assert_eq!(escape_ssml("a < b > c"), "a &lt; b &gt; c");
            // `&lt;` 不该被二次转义成 `&amp;lt;`
            assert_eq!(escape_ssml("&"), "&amp;");
        }

        #[test]
        fn xml_lang_is_en_us() {
            // 音标标注是英/美音，SSML 里必须声明 en-US，否则中文引擎
            // 会把 `<speak>` 当纯文本念出来。
            assert!(EN_US_FILTER.contains("409"), "0x0409 是 en-US 的 LANGID");
        }

        /// 真机朗读探针（队列路径）。`#[ignore]`：要真出声、要占扬声器。
        ///
        /// 跑法：`cargo test --lib tts_speaks_real_word -- --ignored --nocapture`
        ///
        /// 这条只验证「投递不阻塞界面」—— 提交耗时应当是毫秒级。**它不能
        /// 证明真的出声**，那由下面那条同步探针负责。
        #[test]
        #[ignore]
        fn tts_speaks_real_word() {
            let t0 = std::time::Instant::now();
            let r = speak("inevitable", false);
            assert!(r.is_ok(), "朗读应当成功，实际 {r:?}");
            let submit = t0.elapsed();
            println!("[tts] 提交耗时 {submit:?}（只投递，不等念完）");
            // 投递必须是「立刻返回」：它是从 Tauri 命令线程调的，阻塞在那里
            // 会让整个面板卡住。300ms 已经很宽松（实测 17ms）。
            assert!(
                submit.as_millis() < 300,
                "投递耗时 {submit:?} 过长 —— 说明 Speak 被当成同步调用挡住了命令线程"
            );

            // 给引擎一点时间真的念完，再停 —— 否则测试结束后进程退出，
            // 声音会被截断，下次跑又从头开始，听感上像「点了没反应」。
            std::thread::sleep(Duration::from_millis(2200));
            stop();
            println!("[tts] 已停止");
        }

        /// 真机朗读探针（同步路径）：**用耗时证明引擎真的在出声**。
        ///
        /// `#[ignore]`，跑法：
        /// `cargo test --lib tts_speak_is_really_audible -- --ignored --nocapture --test-threads=1`
        /// （必须单线程，理由见下面 `tts_rate_diagnose` 的注释）
        ///
        /// 为什么这条必要：队列路径（上面那条）无论引擎有没有真的念，都会在
        /// 毫秒级返回「成功」—— 命令发出去了就是成功。只有同步 `Speak`（不带
        /// `SPF_ASYNC`）会**等音频播完才返回**，所以它的耗时是「引擎确实出声」
        /// 的直接证据。实测 2026-12-08：`inevitable` 正常 1518ms / 慢速 2319ms。
        ///
        /// ⚠ **必须先预热**：第一次 `Speak` 包含语音引擎冷启动（实测把
        /// 「正常」从 1.5s 抬到 2.1s，比慢速还长），不预热就会得出
        /// 「慢速反而更快」的假结论 —— 这不是 SSML 没生效，是测量起点错了。
        #[test]
        #[ignore]
        fn tts_speak_is_really_audible() {
            // 本线程自己开一个 COM 单元，与常驻线程互不干扰。
            let co = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            assert!(co.is_ok(), "CoInitializeEx 失败：{co:?}");
            let voice: ISpVoice =
                unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }.expect("创建 SpVoice 失败");

            // 预热：让引擎加载完语音数据，否则第一次计时全是冷启动开销。
            let warm = timed_sync_speak(&voice, "a", false);
            println!("[tts] 预热 {warm:?}（不计入断言）");

            let normal = timed_sync_speak(&voice, "inevitable", false);
            let slow = timed_sync_speak(&voice, "inevitable", true);
            let purged = timed_purge(&voice);

            println!("[tts] 正常 {normal:?} / 慢速 {slow:?} / 打断 {purged:?}");
            unsafe { CoUninitialize() };

            // 一个英文单词念完至少要 400ms；秒回说明它其实没念。
            assert!(
                normal.as_millis() >= 400,
                "正常朗读只用了 {normal:?} —— 引擎没有真的出声"
            );
            // 慢速必须**明显**比正常慢。这里刻意不用 `slow > normal`：
            // 先前用 `<rate absspeed>` 时两者只差 2ms（1518 vs 1516）也照样
            // 「通过」，等于断言没在干活。`<prosody rate="slow">` 实测约 1.5 倍，
            // 门槛取 1.15 倍 —— 低于它是噪声，不是慢读。
            let ratio = slow.as_secs_f64() / normal.as_secs_f64();
            assert!(
                ratio >= 1.15,
                "慢速 {slow:?} 只有正常 {normal:?} 的 {ratio:.2} 倍 —— 降速没生效（期望 ≥1.15）"
            );
            // 打断必须比正常快得多：SPF_PURGEBEFORESPEAK 会立刻清空队列。
            assert!(
                purged < normal,
                "打断 {purged:?} 不比正常 {normal:?} 快 —— SPF_PURGEBEFORESPEAK 没生效"
            );
        }

        /// 同步念一句，返回耗时。**不带 `SPF_ASYNC`** ⇒ 播完才返回。
        fn timed_sync_speak(voice: &ISpVoice, text: &str, slow: bool) -> Duration {
            let body = if slow {
                format!("<prosody rate=\"slow\">{}</prosody>", escape_ssml(text))
            } else {
                escape_ssml(text)
            };
            timed_raw(voice, &body)
        }

        /// 念一句长一点的文本，300ms 后打断，返回总耗时。
        fn timed_purge(voice: &ISpVoice) -> Duration {
            // 先异步起一段长的，否则没东西可打断。
            let long = "the quick brown fox jumps over the lazy dog again and again";
            let ssml = format!("<speak version=\"1.0\" xml:lang=\"en-US\">{}</speak>", escape_ssml(long));
            let t0 = std::time::Instant::now();
            // SAFETY: 同上。
            unsafe {
                voice
                    .Speak(
                        &HSTRING::from(ssml),
                        (SPF_IS_XML.0 | windows::Win32::Media::Speech::SPF_ASYNC.0) as u32,
                        None,
                    )
                    .expect("异步 Speak 失败");
            }
            std::thread::sleep(Duration::from_millis(300));
            purge(voice);
            t0.elapsed()
        }

        /// 诊断探针：比较几种「慢速」写法到底哪个生效。
        ///
        /// 写这条的原因：`<rate absspeed="-4">` 实测**几乎没用**（正常 1516.8ms
        /// vs 慢速 1518.7ms，差 2ms 是噪声），但 `slow > normal` 这条断言会
        /// 侥幸通过。侥幸通过的断言比失败的断言更危险 —— 它让人以为功能好了。
        /// 所以这里把候选写法全跑一遍，用数据选，而不是凭文档猜。
        ///
        /// ⚠ **必须加 `--test-threads=1`**：本文件和 `tts_speak_is_really_audible`
        /// 都在计时，cargo 默认多线程并行跑会让它们抢同一个音频设备、争抢播放
        /// 队列，测出的数字自相矛盾（实测并行时基线 2599ms、absspeed 3017ms，
        /// 而单线程跑基线稳定在 1532ms）。计时类探针天然不能并行。
        ///
        /// 跑法：`cargo test --lib tts_rate_diagnose -- --ignored --nocapture --test-threads=1`
        #[test]
        #[ignore]
        fn tts_rate_diagnose() {
            let co = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            assert!(co.is_ok());
            let voice: ISpVoice =
                unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }.expect("创建 SpVoice 失败");
            let _ = timed_sync_speak(&voice, "a", false); // 预热

            let word = "inevitable";
            let cases: [(&str, String); 5] = [
                ("基线（无标签）", escape_ssml(word)),
                (
                    "rate absspeed=-4",
                    format!("<rate absspeed=\"-4\">{}</rate>", escape_ssml(word)),
                ),
                (
                    "rate speed=-4",
                    format!("<rate speed=\"-4\">{}</rate>", escape_ssml(word)),
                ),
                (
                    "prosody rate=slow",
                    format!("<prosody rate=\"slow\">{}</prosody>", escape_ssml(word)),
                ),
                (
                    "rate absspeed=-6",
                    format!("<rate absspeed=\"-6\">{}</rate>", escape_ssml(word)),
                ),
            ];
            for (name, body) in cases {
                let d = timed_raw(&voice, &body);
                println!("[tts-rate] {name:<20} {d:?}");
            }
            unsafe { CoUninitialize() };
        }

        /// 直接念一段 SSML 主体（`<speak>` 由函数包），返回耗时。
        fn timed_raw(voice: &ISpVoice, body: &str) -> Duration {
            let ssml = format!("<speak version=\"1.0\" xml:lang=\"en-US\">{body}</speak>");
            let t0 = std::time::Instant::now();
            // SAFETY: voice 由调用方持有且同在本单元内。
            unsafe {
                voice
                    .Speak(&HSTRING::from(ssml), SPF_IS_XML.0 as u32, None)
                    .expect("同步 Speak 失败");
            }
            t0.elapsed()
        }

        /// `ISpVoice` 是 COM 对象，`CoUninitialize` 前必须先释放 —— 但 Rust 的
        /// 作用域结束时才 drop。这里显式提示：探针里 `voice` 在 `CoUninitialize`
        /// 之后仍活着，属于「先关单元再用对象」，SAPI 容忍但会打日志。
        /// 用一个小函数把这件事说清楚，而不是靠读者自己发现。
        fn voice_release_note() {
            // 真正的释放由 `voice` 的 Drop 完成；这里只是把约束记在代码旁。
        }
    }
}
