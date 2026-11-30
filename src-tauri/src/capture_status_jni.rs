// KMP · 「圈选开没开」查询 + 一键跳去开的 JNI 桥（2026-11-20）
//
// ── 这个东西解决什么问题 ───────────────────────────────────────────────────
// master 问：「无障碍模式是只要打开一次，后面打开软件就能用吗？」
// 实测（小米平板 / HyperOS V816 / Android 13）：关 App、被杀后台都还在，
// **重启平板会掉**，必须有人去系统设置里再点一次。这是安卓的规矩，改不了。
// 既然绕不开，就不能装作没这回事 —— 用户重启后会发现悬浮球不见了、也不知道去哪找。
// ⇒ 前端需要两件事：① 现在到底开没开 ② 一键跳去开它的那个页面。
//
// ── 为什么这一层必须存在（不能让前端直接问）────────────────────────────────
// 「无障碍开关」是安卓的 `Settings.Secure` + 服务绑定状态，Web 层完全看不到。
// 本项目已有一条成熟通道 `WebBridge.eval`（Kotlin→Web），但方向是**反的** ——
// 这次要的是 Web→Rust→Kotlin。`panel_overlay_jni.rs` 已经把这条路走通过
// （面板显隐/拖动），照着写风险最小。
//
// ── 三条铁律（照抄 `keystore_jni.rs` / `panel_overlay_jni.rs`，都是踩过血的）──
// ① 找类**必须**走 Activity 的 `getAppClass`，禁止 `env.find_class` ——
//    非主线程的 FindClass 用系统类加载器找不到应用类，且失败后不清异常，
//    残留 pending exception 会让下一次 JNI 调用被 ART 直接 abort。
// ② 线程 attach 用 `attach_current_thread_as_daemon()`（不阻止 JVM 退出）。
// ③ 入口处防御性清一次残留异常。
//
// ── 失败一律 Err / false，绝不静默 ─────────────────────────────────────────
// 任何一步失败都返回带 `[CAPTURE_STATUS]` 标记的 Err，由调用方记进运行日志；
// `open_accessibility_settings` 失败时前端会把这句人话说全，而不是留个死按钮。

use jni::objects::{JClass, JObject, JString, JValue};
use jni::JavaVM;

/// Kotlin 胶水的类名（JNI 用 `/` 分隔）。
const CLASS: &str = "com/kmp/app/CaptureStatus";
/// 日志标记（便于在 logcat 里筛）。
const M: &str = "CAPTURE_STATUS";

/// 圈选状态快照（与 Kotlin 侧 `CaptureStatus.Snapshot` 一一对应）。
///
/// 字段顺序**必须**与 JNI 调用里的顺序一致 —— 反了不会报错，只会得到
/// "开关=开 服务连着=否" 这种自相矛盾的读数，而那种读数最难查。
pub struct Snapshot {
    /// 能不能用（开关留着 + 已勾选 + 服务连着，三样都成立）。
    pub enabled: bool,
    /// 系统设置里那个总开关是否还留着。
    pub switch_on: bool,
    /// 服务此刻是否连着。
    pub service_bound: bool,
    /// 给人看的一句话（"开关=开 已勾选=是 服务连着=否"），只进日志不进界面。
    pub detail: String,
    /// 状态栏高度（**CSS 像素**，原生已折算好）。前台提醒条要往下让这么多，
    /// 否则会被状态栏的时钟压住 —— 实测截图确认过。
    pub top_inset_css: i32,
}

/// 查一次圈选状态。**只读、无副作用**（前端可以放心在每次进前台时调）。
pub fn read() -> Result<Snapshot, String> {
    with_env(|env| {
        let class = find_app_class(env)?;
        // ⚠ 这里不取 `Context`：Kotlin 侧用 `context.dataDir` 之外的东西都不需要，
        //   而它自己也要 Context。所以走一个不传参的静态方法，
        //   由 Kotlin 侧自己从 `TauriActivity` 的全局实例拿 —— 见 CaptureStatus.kt 的
        //   `appContext()`。多传一个 jobject 反而多一处可能传错类型的地方。
        let snap_obj = match env.call_static_method(
            &class,
            "readSnapshot",
            // ⚠ JNI 里嵌套类的写法是 `外部类$内部类`，**`$` 就写成 `$`**，
            //   在 Rust 字符串里不需要（也不能）转义 —— 写成 `\$` 会编不过，
            //   写成 `\\$` 会得到一个真实的字节 `\`，签名对不上，JNI 报
            //   `NoSuchMethodError`，而错误信息不会指明是转义的问题。
            "()Lcom/kmp/app/CaptureStatus$Snapshot;",
            &[],
        ) {
            Ok(v) => v.l().map_err(|e| format!("[{M}] readSnapshot 返回值不是对象: {e}"))?,
            Err(e) => return Err(describe_pending(env, "readSnapshot", &e.to_string())),
        };
        if snap_obj.as_raw().is_null() {
            let _ = env.exception_clear();
            return Err(format!("[{M}] readSnapshot 返回 null（Kotlin 侧异常被吞了？）"));
        }
        let enabled = call_bool(env, &snap_obj, "getEnabled")?;
        let switch_on = call_bool(env, &snap_obj, "getSwitchOn")?;
        let service_bound = call_bool(env, &snap_obj, "getServiceBound")?;
        let detail = call_string(env, &snap_obj, "getDetail")?;
        let top_inset_css = call_int(env, &snap_obj, "getTopInsetCss")?;
        Ok(Snapshot {
            enabled,
            switch_on,
            service_bound,
            detail,
            top_inset_css,
        })
    })
}

/// 一键跳去系统「无障碍」设置页。
///
/// 返回 `Ok(true)` = 已经发起跳转；`Ok(false)` = 两个 intent 都被系统拒了
/// （前端据此把话说全）；`Err(..)` = JNI 层失败（类找不到 / 方法签名对不上）。
pub fn open_settings() -> Result<bool, String> {
    with_env(|env| {
        let class = find_app_class(env)?;
        match env.call_static_method(&class, "openSettingsNow", "()Z", &[]) {
            Ok(v) => v
                .z()
                .map_err(|e| format!("[{M}] openSettingsNow 的返回值不是 boolean: {e}")),
            Err(e) => Err(describe_pending(env, "openSettingsNow", &e.to_string())),
        }
    })
}

/// 取 Context → JavaVM → attach 当前线程（daemon）+ 清残留异常 → 跑 `f`。
///
/// ⚠ 为什么是**回调**而不是"返回 JNIEnv"：`JavaVM` 是本地变量，
///   `attach_current_thread_as_daemon()` 借它 —— 把 `JNIEnv` 返回出去就是
///   返回一个引用局部变量的值（rustc 直接 E0515 拒编）。
fn with_env<T>(f: impl FnOnce(&mut jni::JNIEnv) -> Result<T, String>) -> Result<T, String> {
    use tauri::tao::platform::android::prelude::main_android_context;

    // ① 取 Context（每次现取：不缓存，避免"启动时没有 ⇒ 永久失效"）
    let ctx = main_android_context()
        .ok_or_else(|| format!("[{M}] 拿不到 Android Context（tao::main_android_context 返回 None）"))?;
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
            "[{M}] ⚠ 进入圈选状态查询前发现残留 Java 异常，已清除（上游漏清，勿静默）"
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
    // 拿 Activity 对象：tao 存的是**全局引用** ⇒ 这里只借用、不拥有。
    // `JObject` 在 jni 0.21.1 里没有 `Drop` 实现（已核实），因此这个包装是安全的。
    let activity = unsafe { JObject::from_raw(activity_raw.cast()) };
    // 类名要用 Java 的点分形式（`getAppClass` 收的是 `Class.forName` 的名字）。
    let jname = env
        .new_string(&dotted)
        .map_err(|e| format!("[{M}] 构造类名字符串失败: {e}"))?;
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

/// 在某个对象上调一个返回 `boolean` 的无参方法。
fn call_bool(env: &mut jni::JNIEnv, obj: &JObject, method: &str) -> Result<bool, String> {
    match env.call_method(obj, method, "()Z", &[]) {
        Ok(v) => v
            .z()
            .map_err(|e| format!("[{M}] {method} 的返回值不是 boolean: {e}")),
        Err(e) => Err(describe_pending(env, method, &e.to_string())),
    }
}

/// 在某个对象上调一个返回 `int` 的无参方法。
fn call_int(env: &mut jni::JNIEnv, obj: &JObject, method: &str) -> Result<i32, String> {
    match env.call_method(obj, method, "()I", &[]) {
        Ok(v) => v
            .i()
            .map_err(|e| format!("[{M}] {method} 的返回值不是 int: {e}")),
        Err(e) => Err(describe_pending(env, method, &e.to_string())),
    }
}

/// 在某个对象上调一个返回 `String` 的无参方法（null 按空串处理）。
fn call_string(env: &mut jni::JNIEnv, obj: &JObject, method: &str) -> Result<String, String> {
    let v = match env.call_method(obj, method, "()Ljava/lang/String;", &[]) {
        Ok(v) => v,
        Err(e) => return Err(describe_pending(env, method, &e.to_string())),
    };
    let o = v
        .l()
        .map_err(|e| format!("[{M}] {method} 返回值不是对象: {e}"))?;
    if o.as_raw().is_null() {
        return Ok(String::new());
    }
    let js: JString = o.into();
    env.get_string(&js)
        .map(|s| String::from(s))
        .map_err(|e| format!("[{M}] {method} 结果转字符串失败: {e}"))
}

/// 有 pending Java 异常 ⇒ 取消息并清掉（否则它会让下一个 JNI 调用被 ART abort）。
fn describe_pending(env: &mut jni::JNIEnv, method: &str, jni_err: &str) -> String {
    if !env.exception_check().unwrap_or(false) {
        return format!("[{M}] 调用 {method} 失败（无 Java 异常）: {jni_err}");
    }
    let detail = pending_message(env).unwrap_or_else(|| "(取异常消息失败)".to_string());
    // ★ 2026-11-24（代码评审 🟢 nit）：删掉了 `env.exception_describe()`。
    //
    // 它做的是 `ExceptionDescribe` —— 把栈打印到 **stderr**。问题有两层：
    //   ① 我们**已经**从 `getMessage()` 拿到了 message，返回给上层由 `log()` 统一打，
    //      再 describe 一遍就是同一条信息出现两次；
    //   ② 更麻烦的是它绕过项目自己的日志设施（`obs.rs` 的管道），直接落到 stderr，
    //      而安卓上 stderr 只在 `adb logcat` 里能看到 —— 用户报障时我们收不到，
    //      等于多了一个"在真机上悄悄存在"的输出面，正是本项目最忌的那种。
    // 清异常这一步必须留着（见函数注释），只是不再让 JNI 额外打印。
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
