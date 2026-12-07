/* 单词读音：后端 SAPI5 优先，失败回落浏览器 `speechSynthesis`。
 *
 * ── 为什么要两层 ──────────────────────────────────────────────────────────
 * 后端的 SAPI5（`src-tauri/src/lang/tts.rs`）在 Windows 上最稳：它用系统自带的
 * 语音引擎，失败面只有「系统没装任何音色」。但它是 Windows 专属的 —— 换成
 * 别的平台（或那个 COM 对象因某种原因起不来），`invoke` 会直接报错。
 *
 * 这时回落到 `speechSynthesis` 比「点了没声音」好得多：WebView2 的语音引擎
 * 依赖系统装了哪些 SAPI 音色，部分机器上 `getVoices()` 返回空数组 ——
 * 但那是**另一种失败**，和 SAPI5 起不来的原因不重叠，两层加起来覆盖面更宽。
 *
 * ── 为什么失败要往上抛 ────────────────────────────────────────────────────
 * 两层都失败时返回 `false`，调用方（`render.ts` 的喇叭按钮）会把它变成
 * 一次 `console.warn` + 按钮短暂变灰。用户至少知道「点了，但没出声」，
 * 而不是反复点。执行规范 §5：任何失败都必须可见。
 */
import { invoke } from "@tauri-apps/api/core";

/** 当前是否在朗读（用于「连点第二次 = 停」与按钮态）。 */
let speaking = false;

/** 上一次朗读的文本，用于判断是不是「同一句再来一次」。 */
let lastText = "";

/**
 * 朗读结果。
 *
 * 三态而不是 `boolean`：`ok: true` 但有 `warning` 是真实存在的一档
 * （系统没有 en-US 音色、用默认音色念了），它与「完全读不出来」需要的
 * 界面反馈完全不同 —— 前者是提醒，后者是错误。合成一个布尔值就分不开了。
 */
export type SpeakResult =
  | { ok: true; warning?: string }
  | { ok: false };

/**
 * 朗读一段英文。
 *
 * @param text 要读的文本（词条卡传 headword，例句传整句）
 * @param rate 语速。`1` 正常，`0.6` 慢速。**只认这两档** ——
 *             后端的 SSML 只实现了 `<rate absspeed="-4">`（≈0.6），
 *             传别的值会被当成「正常」，不如在类型上就说清楚。
 */
export async function speak(text: string, rate: 1 | 0.6 = 1): Promise<SpeakResult> {
  const t = text.trim();
  if (!t) return { ok: false };

  // 连点第二次：停。这是用户最自然的「别读了」手势，不需要额外的停止按钮。
  if (speaking && t === lastText) {
    await stopSpeaking();
    return { ok: true };
  }

  speaking = true;
  lastText = t;
  const slow = rate < 1;

  // 第一层：后端 SAPI5。
  try {
    const warning = await invoke<string | null>("lang_tts_speak", { text: t, slow });
    // 后端「读了但降级」时要让用户知道（执行规范 §5）。怎么显示由 `bind.ts`
    // 决定 —— 这里不直接操作 DOM。
    if (warning) return { ok: true, warning };
    return { ok: true };
  } catch (e) {
    // 后端不可用不当作错误处理 —— 这是预期内的降级路径（非 Windows、
    // 或 COM 初始化失败），走第二层。
    console.warn("[lang] SAPI5 朗读不可用，回落浏览器语音：", e);
  }

  // 第二层：浏览器 `speechSynthesis`。
  const ok = await speakWithBrowser(t, slow ? 0.6 : 1);
  if (!ok) {
    speaking = false;
    lastText = "";
    return { ok: false };
  }
  return { ok: true };
}

/** 停止当前朗读（切卡、关面板时调）。 */
export async function stopSpeaking(): Promise<void> {
  speaking = false;
  lastText = "";
  try {
    await invoke("lang_tts_stop");
  } catch {
    // 后端停止失败不影响前端兜底的停止 —— 下面照样 cancel。
  }
  cancelBrowserSpeech();
}

/* ── 浏览器兜底 ─────────────────────────────────────────────────────────
 * 合成器对象在部分 WebView2 版本上要到第一帧之后才就绪，所以延后取。 */
function synth(): SpeechSynthesis | null {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) return null;
  return window.speechSynthesis;
}

/** 用合成器念一次。成功返回 `true`。 */
function trySpeakWith(s: SpeechSynthesis, text: string, rate: number): boolean {
  const voices = s.getVoices();
  if (voices.length === 0) return false;
  // 优先 en-US，其次任何 en-*，最后交给系统默认。
  const voice =
    voices.find((v) => v.lang === "en-US") ??
    voices.find((v) => v.lang.toLowerCase().startsWith("en")) ??
    null;
  const u = new SpeechSynthesisUtterance(text);
  u.lang = "en-US";
  u.rate = rate;
  if (voice) u.voice = voice;
  // 每次先 cancel：连点不会叠音（与后端 SPF_PURGEBEFORESPEAK 同一个意图）。
  s.cancel();
  s.speak(u);
  return true;
}

async function speakWithBrowser(text: string, rate: number): Promise<boolean> {
  const s = synth();
  if (!s) return false;
  if (trySpeakWith(s, text, rate)) return true;

  // 首次调用 `getVoices()` 常返回空列表，要等 `voiceschanged` 才有。
  // 只挂一次，且给一个上限 —— 等不到就按失败返回，不能让调用方永远悬着。
  return new Promise<boolean>((resolve) => {
    let done = false;
    const finish = (ok: boolean) => {
      if (done) return;
      done = true;
      s.removeEventListener("voiceschanged", onChanged);
      clearTimeout(timer);
      resolve(ok);
    };
    const onChanged = () => finish(trySpeakWith(s, text, rate));
    s.addEventListener("voiceschanged", onChanged);
    // 300ms 内没等到就放弃：再久用户已经在点第二次了。
    const timer = setTimeout(() => finish(false), 300);
  });
}

function cancelBrowserSpeech(): void {
  synth()?.cancel();
}
