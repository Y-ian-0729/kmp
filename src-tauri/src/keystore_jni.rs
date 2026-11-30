// KMP · Android Keystore 的 JNI 实现（T12 · 9d-B）
//
// ── 为什么这个文件在**主 crate** 而不是 `judge` ──────────────────────────────
// 拿 Android Context 的唯一正路是 tao 的
// `main_android_context()`（tao 把 `ndk_glue` vendored 进自己；tauri 又
// re-export 了 tao —— `tauri-2.11.5/src/lib.rs:184`，`cfg(all(feature="wry",
// target_os="android"))`）。而 **`judge` 刻意不依赖 tauri**（它的 `judge_selftest`
// "只编 judge 不编 GUI"就靠这个）⇒ judge 里拿不到 JavaVM。
// 所以：**judge 侧只留"登记表"，能 JNI 的实现放这里**，由移动端启动时登记一次。
//
// ── 与 Kotlin 胶水的契约 ────────────────────────────────────────────────────
// 类：`com/kmp/app/KeystoreCipher`（源码在 `src-tauri/android-keystore/KeystoreCipher.kt`，
// 由 `sync-android-src.py` 幂等同步进 `gen/`）。
// 方法：`@JvmStatic fun encrypt(plain: ByteArray): ByteArray` / `decrypt` ⇒ JNI 静态方法，
// 签名 `([B)[B`。
//
// ⚠⚠ **找类必须走 Activity 的 `getAppClass`**（2026-10-17 崩溃事故的根因，别改回去）：
//   不能用 `env.find_class(CLASS)` —— 非主线程上它走系统类加载器，找不到应用类，
//   而 `jni` 失败后**不清异常**，残留的 pending exception 会让下一次 JNI 调用
//   被 ART 直接 abort（症状：「配过 API Key 的 App 一冷启动就崩」）。
//   详见 `call` 的 ② 段与 `find_app_class` 的注释。
//
// ⚠ 线程 attach 用 `attach_current_thread_as_daemon()`：判读链跑在 worker 线程上，
//   而 daemon 线程**不会**阻止 JVM 退出（用非 daemon 会挂住进程退出）。
//
// ── 失败一律 Err，绝不降级 ─────────────────────────────────────────────────
// 任何一步失败都返回 `Err(.. 含标记 KMP_KEYSTORE_FAIL ..)`，**绝不返回原文**。
// 上游 `settings.rs:548` 拿到 Err 就是 `return Err`（不写盘）、`:583` 是 `None`
// （当作未配置）—— 这正是"宁可报错也不静默降级"。

use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::JavaVM;

/// Kotlin 胶水的类名（JNI 用 `/` 分隔）。
const CLASS: &str = "com/kmp/app/KeystoreCipher";
/// `encrypt` / `decrypt` 的 JNI 签名：收 `byte[]`、返回 `byte[]`。
const SIG_BYTES_OUT: &str = "([B)[B";
/// 与 judge 侧共用的固定标记（日志/回执按它分流）。
const M: &str = kmp_judge::dpapi::KEYSTORE_ERR_MARKER;

/// 登记给 `judge::dpapi`（移动端启动时调一次）。
///
/// ⚠ 这里**只登记函数指针**、不碰 Context —— Context 是每次调用时现取的
/// （见 [`call`]）⇒ 启动这一刻取不到 Context 也**不会**把登记搞坏。
pub fn register() -> Result<(), String> {
    kmp_judge::dpapi::register_cipher(kmp_judge::dpapi::CipherImpl {
        encrypt: encrypt,
        decrypt: decrypt,
    })
}

/// 加密（实现体；`judge` 侧经登记表调到它）。
pub fn encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
    call("encrypt", plain)
}

/// 解密（实现体）。
pub fn decrypt(blob: &[u8]) -> Result<Vec<u8>, String> {
    call("decrypt", blob)
}

/// 调 Kotlin 胶水的一次静态方法。
fn call(method: &str, input: &[u8]) -> Result<Vec<u8>, String> {
    use tauri::tao::platform::android::prelude::main_android_context;

    // ① 取 Context（每次现取：不缓存，避免"启动时没有 ⇒ 永久失效"）
    let ctx = main_android_context().ok_or_else(|| {
        format!(
            "[{}] 拿不到 Android Context（tao::main_android_context 返回 None）",
            M
        )
    })?;
    // SAFETY: `ctx.java_vm` 是 tao 从 `JNIEnv::GetJavaVM` 拿到的裸指针，
    // 生命周期与进程同长（见 tao 的 ndk_glue.rs:429）。
    let vm = unsafe { JavaVM::from_raw(ctx.java_vm.cast()) }
        .map_err(|e| format!("[{}] JavaVM::from_raw 失败: {e}", M))?;
    let mut env = vm
        .attach_current_thread_as_daemon()
        .map_err(|e| format!("[{}] attach 当前线程到 JVM 失败: {e}", M))?;

    // ①b 防御性清一次**残留异常**（2026-10-17 崩溃事故的教训）。
    //
    // 为什么需要：JNI 的 pending exception 是**粘在 JNIEnv 上**的。只要有一条没被
    // 清掉，**下一次** JNI 调用就会被 ART 直接判死（`JNI DETECTED ERROR IN APPLICATION`，
    // 进程 abort）。本文件以前正是在 `find_class` 失败后把异常留在了 Env 上，
    // 于是「配过 Key 的 App 一冷启动就崩」。
    //
    // 入口处清一次是**无害的**：刚 attach 上来的线程本就不该带着异常；
    // 真有的话，说明上游某处漏清了 —— 那就必须清掉并留痕，而不是让它去毒害后面的调用。
    if env.exception_check().unwrap_or(false) {
        crate::log(&format!(
            "[{}] ⚠ 进入 keystore 调用前发现残留 Java 异常，已清除（上游漏清，勿静默）",
            M
        ));
        let _ = env.exception_clear();
    }

    // ② 找类 + 把输入拷成 byte[]
    //
    // ⚠⚠ 2026-10-17 崩溃根因（本处就是那处，别改回去）⚠⚠
    //   **不能**用 `env.find_class(CLASS)`。`FindClass` 在**非主线程**（这里挂的是
    //   `attach_current_thread_as_daemon()` 的 worker 线程）用的是「系统类加载器」，
    //   而 `com.kmp.app.KeystoreCipher` 是**应用类**（在 APK 的 dex 里）⇒
    //   实测必抛 `ClassNotFoundException`。
    //
    //   致命的是**失败之后**：`find_class` 内部走 `check_exception!`，它**只 return Err、
    //   不清异常**（jni 0.21.1 `wrapper/macros.rs`）。于是那条 pending exception 留在
    //   JNIEnv 上，紧接着的**下一次 JNI 调用**就会被 ART 判死：
    //     `JNI DETECTED ERROR IN APPLICATION: JNI FindClass called with pending exception
    //      java.lang.ClassNotFoundException: Didn't find class "com.kmp.app.KeystoreCipher"`
    //   ⇒ 进程当场 abort。实测症状是「**配过 API Key 后，App 一冷启动就崩**」——
    //   因为只有「读已保存的 Key」这条路径才会去解密（未配 Key 时根本不会走到这里，
    //   所以这个洞在配 Key 之前一直没暴露）。
    //
    //   正确做法（wry 的 `WryActivity.getAppClass` 就是这么写的，见
    //   `gen/android/.../generated/WryActivity.kt:162`）：
    //   **走 Activity 的 `getAppClass(name)`** —— 它内部是 `Class.forName(name)`，
    //   用的是**应用自己的类加载器** ⇒ 找得到。
    let class = find_app_class(&mut env, ctx.context_jobject)?;
    let arr: JByteArray = env
        .byte_array_from_slice(input)
        .map_err(|e| format!("[{}] 构造 byte[] 失败: {e}", M))?;
    // 显式标注类型：`JPrimitiveArray` 同时有 `AsRef<自己>` 与 `AsRef<JObject>` 两个 impl。
    let arg_obj: &JObject = arr.as_ref();
    let args = [JValue::Object(arg_obj)];

    // ③ 调；失败要把 Java 侧的**可区分异常**转成 Err（不是吞掉）
    match env.call_static_method(&class, method, SIG_BYTES_OUT, &args) {
        Ok(v) => {
            let obj = v
                .l()
                .map_err(|e| format!("[{}] {method} 的返回值不是对象: {e}", M))?;
            let out: JByteArray = obj.into();
            env.convert_byte_array(&out)
                .map_err(|e| format!("[{}] {method} 返回值转 Vec<u8> 失败: {e}", M))
        }
        Err(e) => Err(describe_pending(&mut env, method, &e.to_string())),
    }
}

/// 用**应用自己的类加载器**找 Kotlin 胶水类（2026-10-17 崩溃修复的核心）。
///
/// ── 为什么不能 `env.find_class(CLASS)` ────────────────────────────────────
/// `FindClass` 在**非主线程**走的是系统类加载器，找不到 APK dex 里的应用类
/// ⇒ 必抛 `ClassNotFoundException`；而 `jni` 的 `check_exception!` **不清异常**，
/// 残留的 pending exception 会让**下一次** JNI 调用被 ART 直接 abort
/// （实测：配过 Key 的 App 一冷启动就崩）。详见 `call` 里的 ② 段注释。
///
/// ── 做法 ────────────────────────────────────────────────────────────────
/// 走 Activity 的 `getAppClass(String): Class<*>`（wry 生成的
/// `WryActivity.kt:162` 里就是 `Class.forName(name)`）——
/// 它用应用自己的类加载器，找得到。
///
/// ⚠ 无论成败都必须把这一路上可能产生的 pending exception **清掉**：
///   失败时更要清（那正是旧实现的致命处）。
/// ⚠ 收的是 **Activity 的裸 jobject 指针**（`ctx.context_jobject`）而不是整个
///   `AndroidContext`：这样本函数的签名不依赖 tao 的具体类型名，tao 升级改名也不影响。
/// ⚠ 2026-10-17（P4-A）：本函数曾被拆出一个"类名由调用方给"的变体给
///   `screen_circle_jni.rs` 复用；那条通道已随「丁」路线整体删除
///   （master 点头同意），所以**变体已收回**，这里恢复成单函数。
fn find_app_class<'local>(
    env: &mut jni::JNIEnv<'local>,
    activity_raw: *mut std::ffi::c_void,
) -> Result<JClass<'local>, String> {
    let dotted = CLASS.replace('/', ".");
    // 拿 Activity 对象：tao 存的是**全局引用**（`ndk_glue.rs:422` 的 `new_global_ref`）
    // ⇒ 这里只借用、不拥有，所以用 `from_raw` 包一层后**不能**让它去 delete 引用。
    //   `JObject` 在本 crate 用的 jni 0.21.1 里**没有 `Drop` 实现**（已核实
    //   `wrapper/objects/jobject.rs`），因此这个包装是安全的。
    let activity = unsafe { JObject::from_raw(activity_raw.cast()) };

    // 类名要用 Java 的点分形式（`getAppClass` 收的是 `Class.forName` 的名字）。
    let jname = env
        .new_string(&dotted)
        .map_err(|e| format!("[{}] 构造类名字符串失败: {e}", M))?;
    // `JValue::Object` 收的是 `&JObject`（见 `jvalue.rs` 的
    // `pub type JValue<'local,'obj_ref> = JValueGen<&'obj_ref JObject<'local>>`），
    // 而 `JString` 只实现 `AsRef<JObject>` ⇒ 必须显式转一次再传。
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
            .map_err(|e| format!("[{}] getAppClass 返回值不是对象: {e}", M))?,
        Err(e) => {
            // 关键：先取消息、**再清异常**（`describe_pending` 内部会清）。
            return Err(describe_pending(env, "getAppClass", &e.to_string()));
        }
    };

    // 返回 null（类确实不存在）⇒ 也必须清掉可能的异常，并如实报错。
    // ⚠ jni 0.21.1 的 `JObject` **没有 `is_null()`**（已核实 `jobject.rs` 只有
    //   `as_raw` / `into_raw` / `null`）⇒ 只能按裸指针判空。
    if class.as_raw().is_null() {
        let _ = env.exception_clear();
        return Err(format!(
            "[{}] getAppClass 返回 null：应用里没有类 {dotted}（Kotlin 胶水未同步进 gen/？）",
            M
        ));
    }

    // 走到这里说明 Java 侧没抛异常，但仍防御性清一次（防"异常已发生却返回了非空对象"）。
    if env.exception_check().unwrap_or(false) {
        let detail = pending_message(env).unwrap_or_else(|| "(取异常消息失败)".to_string());
        let _ = env.exception_clear();
        return Err(format!("[{}] 找类 {dotted} 时发生 Java 异常: {detail}", M));
    }

    Ok(JClass::from(class))
}

/// 有 pending Java 异常 ⇒ 取消息（含 Kotlin 侧的 `KMP_KEYSTORE_FAIL:<reason>`）
/// 并清掉，免得它继续传染后面的 JNI 调用。
///
/// 取不到消息也**照样是 Err** —— 只是信息少一点，绝不因为"取消息失败"就放行。
fn describe_pending(env: &mut jni::JNIEnv, method: &str, jni_err: &str) -> String {
    if !env.exception_check().unwrap_or(false) {
        // 没有 Java 异常 ⇒ 纯 JNI 层失败（如签名对不上）。把 jni 的错误原样带上。
        return format!("[{}] 调用 {method} 失败（无 Java 异常）: {jni_err}", M);
    }
    let detail = pending_message(env).unwrap_or_else(|| "(取异常消息失败)".to_string());
    // 全栈进 logcat（`adb logcat | grep RustStdoutStderr`），便于现场诊断。
    let _ = env.exception_describe();
    let _ = env.exception_clear();
    format!("[{}] {method} 抛 Java 异常: {detail}", M)
}

/// 读 pending 异常的 `getMessage()`。
fn pending_message(env: &mut jni::JNIEnv) -> Option<String> {
    let th = env.exception_occurred().ok()?;
    // ⚠ 这里若再抛异常会覆盖原来那个；`getMessage` 在 Throwable 上是安全的。
    let m = env
        .call_method(&th, "getMessage", "()Ljava/lang/String;", &[])
        .ok()?;
    let obj = m.l().ok()?;
    let js: JString = obj.into();
    let s = env.get_string(&js).ok()?;
    Some(String::from(s))
}
