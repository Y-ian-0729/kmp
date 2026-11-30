// KMP · Android 会话面板「真系统浮窗」的 JNI 桥（第 3 批 3.1 / 3.4）
//
// ── 这个东西解决什么问题 ───────────────────────────────────────────────────
// 平板上 Tauri 的四个 WebView 全叠在 MainActivity 的**同一个 FrameLayout** 里
// （`vendor/wry/src/android/main_pipe.rs` 的 CreateWebView 分支：
//  第一次 `activity.setContentView(container)`，之后 `container.addView(...)`）。
// 结构后果：显示面板 = 把装着它的 Activity 一起带到前台
// ⇒ master 报的「长按悬浮球，主界面和会话面板全冒出来」。
//
// 解法：把面板那一个 WebView 从那个容器里摘下来，挂进独立的
// `TYPE_APPLICATION_OVERLAY`(2038) 窗口 —— Kotlin 侧在
// `android-app/PanelOverlay.kt`，这里只负责"叫它一声"。
//
// ── 为什么用 JNI 而不是改 vendor/wry ──────────────────────────────────────
// wry 的 `SetWebViewFrame` 硬编码 `android/widget/FrameLayout$LayoutParams`
// （main_pipe.rs:470-492）⇒ 搬出 FrameLayout 之后它那套 margins 全部失效；
// 要在 wry 里做对，得改 vendored 的第三方代码、动四个窗口共用的容器逻辑，
// 错一次就是四个窗口一起坏。而本项目**已有**一条成熟的 JNI 先例
// （`keystore_jni.rs`，2026-10-17 那次崩溃之后写的），照它写风险最小。
//
// ⚠ 这确实推翻了 2026-10-17 的一条旧决定（lib.rs 里那段注释：
//   "删掉 screen_circle_jni.rs，不需要 网页→Rust→JNI 这一段"）。
//   那条决定针对的是**圈选触发**（Kotlin 自己的球长按就够了，确实不需要过 Rust），
//   而现在需要的是**Rust 主动改窗口归属**（显隐/位置由 Rust 的 win_set_visible 统一管），
//   方向相反，所以这次必须有这一段。旧注释已就地补充说明。
//
// ── 三条铁律（照抄 keystore_jni.rs，都是踩过血坑的）───────────────────────
// ① 找类**必须**走 Activity 的 `getAppClass`，禁止 `env.find_class` ——
//    非主线程的 FindClass 用系统类加载器找不到应用类，且失败后不清异常，
//    残留 pending exception 会让下一次 JNI 调用被 ART 直接 abort
//    （症状：「配过 API Key 的 App 一冷启动就崩」，见 keystore_jni.rs:100-118）。
// ② 线程 attach 用 `attach_current_thread_as_daemon()`（不阻止 JVM 退出）。
// ③ 入口处防御性清一次残留异常。
//
// ── 失败一律 Err，绝不静默 ────────────────────────────────────────────────
// 任何一步失败都返回带 `[PANEL_OVERLAY]` 标记的 Err，由调用方记进运行日志。

use jni::objects::{JClass, JObject, JString, JValue};
use jni::JavaVM;

/// Kotlin 胶水的类名（JNI 用 `/` 分隔）。
const CLASS: &str = "com/kmp/app/PanelOverlay";
/// 日志标记（便于在 logcat 里筛）。
const M: &str = "PANEL_OVERLAY";

/// 把面板放进系统浮窗并摆到 `(x, y)`，尺寸 `(w, h)` —— **全部是物理像素**。
///
/// 返回 `Ok(true)` = Kotlin 侧受理了；`Ok(false)` = 面板 WebView 还没挂上
/// （窗口刚建、`onWebViewCreate` 还没回调）⇒ 调用方可以稍后重试；
/// `Err(..)` = JNI 层失败（类找不到 / 方法签名对不上 / Java 抛异常）。
pub fn show(x: i32, y: i32, w: i32, h: i32) -> Result<bool, String> {
    with_env(|env| {
        let class = find_app_class(env)?;
        match env.call_static_method(
            &class,
            "show",
            "(IIII)Z",
            &[
                JValue::Int(x),
                JValue::Int(y),
                JValue::Int(w),
                JValue::Int(h),
            ],
        ) {
            Ok(v) => v
                .z()
                .map_err(|e| format!("[{M}] show 的返回值不是 boolean: {e}")),
            Err(e) => Err(describe_pending(env, "show", &e.to_string())),
        }
    })
}

/// 收起面板（只切可见性，**不**从窗口上摘下来 —— 见 PanelOverlay.kt 里 hide 的注释）。
pub fn hide() -> Result<(), String> {
    with_env(|env| {
        let class = find_app_class(env)?;
        match env.call_static_method(&class, "hide", "()V", &[]) {
            Ok(_) => Ok(()),
            Err(e) => Err(describe_pending(env, "hide", &e.to_string())),
        }
    })
}

/// 诊断：把 Kotlin 侧的自述状态读成字符串（真机验收时看日志用，不进 UI）。
pub fn debug_state() -> Result<String, String> {
    with_env(|env| {
        let class = find_app_class(env)?;
        let v = env
            .call_static_method(&class, "debugState", "()Ljava/lang/String;", &[])
            .map_err(|e| describe_pending(env, "debugState", &e.to_string()))?;
        let obj = v
            .l()
            .map_err(|e| format!("[{M}] debugState 返回值不是对象: {e}"))?;
        let js: JString = obj.into();
        env.get_string(&js)
            .map(|s| String::from(s))
            .map_err(|e| format!("[{M}] debugState 结果转字符串失败: {e}"))
    })
}

/// 取 Context → JavaVM → attach 当前线程（daemon）+ 清残留异常 → 跑 `f`。
///
/// ⚠ 为什么是**回调**而不是"返回 JNIEnv"：`JavaVM` 是本地变量，
///   `attach_current_thread_as_daemon()` 借它 —— 把 `JNIEnv` 返回出去就是
///   返回一个引用局部变量的值（rustc 直接 E0515 拒编）。
///   把调用体塞进闭包里，`vm` 活到闭包结束，引用就合法了。
///   （keystore_jni.rs 那一套是整段内联在 `call` 里，同一个道理。）
fn with_env<T>(f: impl FnOnce(&mut jni::JNIEnv) -> Result<T, String>) -> Result<T, String> {
    use tauri::tao::platform::android::prelude::main_android_context;

    // ① 取 Context（每次现取：不缓存，避免"启动时没有 ⇒ 永久失效"）
    let ctx = main_android_context().ok_or_else(|| {
        format!("[{M}] 拿不到 Android Context（tao::main_android_context 返回 None）")
    })?;
    // SAFETY: `ctx.java_vm` 是 tao 从 `JNIEnv::GetJavaVM` 拿到的裸指针，
    // 生命周期与进程同长（见 tao 的 ndk_glue.rs:429）。
    let vm = unsafe { JavaVM::from_raw(ctx.java_vm.cast()) }
        .map_err(|e| format!("[{M}] JavaVM::from_raw 失败: {e}"))?;
    let mut env = vm
        .attach_current_thread_as_daemon()
        .map_err(|e| format!("[{M}] attach 当前线程到 JVM 失败: {e}"))?;
    // ①b 防御性清一次残留异常（见文件头铁律 ③）。
    if env.exception_check().unwrap_or(false) {
        crate::log(&format!(
            "[{M}] ⚠ 进入面板浮窗调用前发现残留 Java 异常，已清除（上游漏清，勿静默）"
        ));
        let _ = env.exception_clear();
    }
    f(&mut env)
}

/// 用**应用自己的类加载器**找 Kotlin 胶水类（禁止 `env.find_class`，见文件头铁律 ①）。
fn find_app_class<'local>(env: &mut jni::JNIEnv<'local>) -> Result<JClass<'local>, String> {
    use tauri::tao::platform::android::prelude::main_android_context;

    let ctx = main_android_context()
        .ok_or_else(|| format!("[{M}] 拿不到 Android Context（找类前）"))?;
    let activity_raw = ctx.context_jobject;
    let dotted = CLASS.replace('/', ".");
    // 拿 Activity 对象：tao 存的是**全局引用**（`ndk_glue.rs:422` 的 `new_global_ref`）
    // ⇒ 这里只借用、不拥有。`JObject` 在本 crate 用的 jni 0.21.1 里**没有 `Drop`
    //   实现**（已核实 `wrapper/objects/jobject.rs`），因此这个包装是安全的。
    let activity = unsafe { JObject::from_raw(activity_raw.cast()) };
    // 类名要用 Java 的点分形式（`getAppClass` 收的是 `Class.forName` 的名字）。
    let jname = env
        .new_string(&dotted)
        .map_err(|e| format!("[{M}] 构造类名字符串失败: {e}"))?;
    // `JValue::Object` 收的是 `&JObject`，而 `JString` 只实现 `AsRef<JObject>`
    // ⇒ 必须显式转一次再传（照 keystore_jni.rs:176-179）。
    let jname_obj: &JObject = jname.as_ref();
    let call_res = env.call_method(
        &activity,
        "getAppClass",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        &[JValue::Object(jname_obj)],
    );
    let class = match call_res {
        Ok(v) => v
            .l()
            .map_err(|e| format!("[{M}] getAppClass 返回值不是对象: {e}"))?,
        Err(e) => return Err(describe_pending(env, "getAppClass", &e.to_string())),
    };
    // 返回 null（类确实不存在）⇒ 也必须清掉可能的异常，并如实报错。
    // ⚠ jni 0.21.1 的 `JObject` 没有 `is_null()` ⇒ 只能按裸指针判空。
    if class.as_raw().is_null() {
        let _ = env.exception_clear();
        return Err(format!(
            "[{M}] getAppClass 返回 null：应用里没有类 {dotted}（Kotlin 胶水未同步进 gen/？）"
        ));
    }
    if env.exception_check().unwrap_or(false) {
        let detail = pending_message(env).unwrap_or_else(|| "(取异常消息失败)".to_string());
        let _ = env.exception_clear();
        return Err(format!("[{M}] 找类 {dotted} 时发生 Java 异常: {detail}"));
    }
    Ok(JClass::from(class))
}

/// 有 pending Java 异常 ⇒ 取消息并清掉（否则它会让下一个 JNI 调用被 ART abort）。
fn describe_pending(env: &mut jni::JNIEnv, method: &str, jni_err: &str) -> String {
    if !env.exception_check().unwrap_or(false) {
        return format!("[{M}] 调用 {method} 失败（无 Java 异常）: {jni_err}");
    }
    let detail = pending_message(env).unwrap_or_else(|| "(取异常消息失败)".to_string());
    // 全栈进 logcat（`adb logcat | grep RustStdoutStderr`），便于现场诊断。
    let _ = env.exception_describe();
    let _ = env.exception_clear();
    format!("[{M}] {method} 抛 Java 异常: {detail}")
}

/// 读 pending 异常的 `getMessage()`。
fn pending_message(env: &mut jni::JNIEnv) -> Option<String> {
    let th = env.exception_occurred().ok()?;
    let m = env
        .call_method(&th, "getMessage", "()Ljava/lang/String;", &[])
        .ok()?;
    let obj = m.l().ok()?;
    let js: JString = obj.into();
    let s = env.get_string(&js).ok()?;
    Some(String::from(s))
}
