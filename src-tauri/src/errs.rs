//! 后端错误串的**带 code 形态**（方案 §13.2）。
//!
//! ── 要解决的问题 ──────────────────────────────────────────────────────
//! Rust 侧 261 处 `Err("…中文…")` 最终都会以 `String(e)` 出现在前端，于是
//! **界面已经是英文，弹出来的错误还是中文**。全改不现实（方案 §13.2 明确
//! 「不要 400 处全改」），而且绝大多数只落日志、用户永远看不到。
//!
//! ── 做法 ──────────────────────────────────────────────────────────────
//! 只给**真正会显示给用户**的那一批加一个 `code`，把错误串从
//!
//! ```text
//! [SETTINGS] mask_style "fancy" 不在可选集合 {double, glow, …, ants}，已拒绝
//! ```
//!
//! 变成一行 JSON：
//!
//! ```json
//! {"code":"settings.closedSet","msg":"…原来的中文…","p":{"name":"mask_style","allowed":"…"}}
//! ```
//!
//! 前端 `errText(e)`（见 `src/app/locale.ts`）认出这个形状 → 查字典
//! `err.<code>` → 用 `p` 填空；**查不到就退回 `msg`**。
//!
//! ── 为什么 msg 里保留完整中文（而不是只留 code）──────────────────────
//! ① 兜底：新语种还没翻译、或 code 打错了，用户至少还能看到中文原文，
//!    而不是 `err.settings.closedSet` 这种 key（方案 §6.3 规则 1 的同一思路）；
//! ② 日志可读：`log()` 里落的也是这串，带中文才看得出人事；
//! ③ 既有测试（`settings.rs` 里 4 处 `.contains("不在可选集合")` 等）不用改一行 ——
//!    它们断的是「文案不许静默消失」，而中文原样还在 msg 里。
//!
//! ── 为什么用 JSON 而不是 `"E1003|中文"` 这种分隔符 ────────────────────
//! 中文错误串里本来就常带 `|`、`"`、`{}`（比如闭集那几条要列出可选值），
//! 分隔符方案要么换转义、要么换一个更冷门的符号，最后都是自己发明一套
//! 转义规则。JSON 是现成的、两分钟就能验完的，而且 `serde_json` 已经在依赖里。

/// 把一个错误串包装成「带 code」的形态。
///
/// * `code` —— 前端字典 key 的**后缀**，最终查 `err.<code>`。
///   约定用「域.含义」而不是数字编号：`settings.closedSet` 比 `E1005` 好读，
///   也没人会因为重排编号把两条错位（数字编号一错位就是「提示说 A、实际是 B」）。
/// * `msg` —— **完整的中文原文**，原样保留（理由见文件头 ①②③）。
/// * `params` —— 给译文填空用的具名参数，键名与字典里的 `{name}` 一一对应。
///
/// 失败时不 panic：`serde_json::to_string` 对 `json!` 造出来的值不会失败，
/// 真失败了也退回裸 `msg`，绝不因为「包装错误串」把错误串弄丢。
pub fn coded_error(code: &str, msg: impl Into<String>, params: serde_json::Value) -> String {
    let msg = msg.into();
    let obj = serde_json::json!({ "code": code, "msg": msg, "p": params });
    match serde_json::to_string(&obj) {
        Ok(s) => s,
        Err(_) => msg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 形状必须是前端认得出的那一种：单行、以 `{"code":"` 开头、三个字段齐全。
    ///
    /// 为什么钉得这么死：前端 `errText()` 的识别条件就是这三个字符，
    /// 这里多一个空格（比如换成 pretty 打印）前端就认不出、静默退回中文，
    /// 而**没有任何测试会发现**——除非这一条。
    #[test]
    fn produces_the_single_line_shape_the_frontend_detects() {
        let s = coded_error(
            "settings.closedSet",
            "[SETTINGS] mask_style \"fancy\" 不在可选集合 {double, glow}，已拒绝",
            serde_json::json!({ "name": "mask_style", "allowed": "double, glow" }),
        );
        assert!(s.starts_with("{\"code\":\""), "首字符形状变了，前端会认不出：{s}");
        assert!(!s.contains('\n'), "必须是单行（前端按整串判断）：{s}");

        let v: serde_json::Value = serde_json::from_str(&s).expect("必须是合法 JSON");
        assert_eq!(v["code"], "settings.closedSet");
        assert_eq!(v["p"]["name"], "mask_style");
        // 中文原文必须原样在里面 —— 它是「没翻译时给用户看的兜底」，
        // 也是既有 Rust 测试断言的那部分。
        assert!(v["msg"].as_str().unwrap().contains("不在可选集合"));
    }

    /// 参数里带引号/花括号/换行也要能往返 —— 闭集那条就同时有 `"` 和 `{}`。
    #[test]
    fn survives_quotes_and_braces_in_the_message() {
        let msg = "[SETTINGS] search_provider \"x\" 不在可选集合 {bocha, qianfan}，已拒绝\n第二行";
        let s = coded_error("settings.closedSet", msg, serde_json::json!({}));
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["msg"], msg, "转义必须能往返");
        assert!(!s.contains('\n'), "原文里的换行必须被转义成 \\n");
    }
}
