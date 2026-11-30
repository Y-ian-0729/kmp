// KMP · 哪里不会点哪里 —— 应用入口（桌面 bin / Android 由 lib 承担）
//
// ⚠ 2026-09-30（Q1-B）这个文件只有三件事：子系统声明 + 调 `kmp_app_lib::run()`。
//
// ── 为什么主体从 `main.rs` 搬到了 `lib.rs` ──────────────────────────────
// Tauri 的 **Android 入口必须落在主 lib 上**：lib 里要有一个 `pub fn run()` 且标
// `#[cfg_attr(mobile, tauri::mobile_entry_point)]` —— 那个宏才会生成
// `Java_com_kmp_app_Rust_create` 等 JNI 符号。
// 而 Cargo **一个 package 只能有一个 `[lib]`**，之前它被判读库（`judge_lib.rs`）占着
// ⇒ Android 包里 `.so` 加载成功、却缺那个符号 ⇒ 启动即
// `UnsatisfiedLinkError: No implementation found for void com.kmp.app.Rust.create()`
// （实测，2026-09-30）。
// ⇒ 判读库拆成独立 crate `judge/`，主 lib 让给 Tauri 入口（`src/lib.rs`）。
//
// ── `#![windows_subsystem]` 为什么在这里 ────────────────────────────────
// 它是 **bin 专有** attribute，放在 lib 里会编译失败 ⇒ 随主体一起从 lib 搬过来。
// 语义与原来一致（**无条件**用 windows 子系统 ⇒ debug 构建也不再弹黑窗，
// 2026-09-22 用户要求「这个框在实际使用中不要弹出来」）。
// ⚠ 用 `cfg_attr(windows, ...)` 而不是裸写：Android 侧不编这个 bin，但写了更稳。

#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    kmp_app_lib::run()
}
