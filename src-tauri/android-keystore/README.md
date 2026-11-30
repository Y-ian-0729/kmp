# android-keystore · 平板端 API Key 加密胶水（Kotlin）

这里是 **Android Keystore 加密后端的源码真源**（T8 · 9d-A），不是生成物。

- **它是什么**：`KeystoreCipher.kt` —— 用 Android Keystore 的 AES-GCM 加解密 `api_key`，
  替代 DPAPI 在非 Windows 上的"原样透传"（那等于不加密）。
- **谁同步它**：`../sync-android-src.py`（幂等）把本目录的 `*.kt` 拷到
  `gen/android/app/src/main/java/com/kmp/app/`，并顺带校验 `generated/Rust.kt` 的
  `loadLibrary(...)` 名与 `Cargo.toml` 的 `[lib] name` 一致。
- **为什么不直接写在 `gen/` 里**：`gen/` 被 `.gitignore:15` 整个忽略、**未纳管 git**，
  `tauri android init` 重生成就全没了（实测：`Rust.kt` 的 `loadLibrary` 名就是这么丢的）。
  ⇒ 源码留在仓库内，`gen/` 只当**构建产物**。

改这里之后记得跑一次 `python src-tauri/sync-android-src.py`。
