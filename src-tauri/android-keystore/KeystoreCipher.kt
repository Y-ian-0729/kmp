// KMP · 平板端 API Key 加密后端（T8 · 9d-A）
//
// ── 这个文件解决什么 ────────────────────────────────────────────────────────
// 非 Windows 上 `judge/src/dpapi.rs` 的 `dpapi_encrypt` / `dpapi_decrypt` 是**原样透传**
// （DPAPI 是 Windows 专有 API，平台没有对应物）⇒ 平板端 `api_key` 落盘**不加密**，
// 而 `settings.json` 里还写着 `"api_key_cipher":"dpapi"` —— 名不副实。
// 本文件提供 Android 侧的真正替代物：**Android Keystore**（AES-GCM，密钥不可导出、随应用 UID 隔离）。
//
// ── 为什么不直接放 gen/android/ ────────────────────────────────────────────
// `kmp-app/src-tauri/gen/` 被 `.gitignore:15` 整个忽略、**未纳管 git**
// ⇒ 写在那里下次 `tauri android init` 重生成就没了。
// 故源码放仓库内（本目录），由 `src-tauri/sync-android-src.py` 幂等同步过去。
//
// ── 与 Windows 侧 DPAPI 的口径对齐 ─────────────────────────────────────────
// · **仅本机本应用能解**：AndroidKeyStore 密钥不可导出、按应用 UID 隔离（对应 DPAPI CurrentUser）。
// · **不需要用户交互**：不开 `setUserAuthenticationRequired`，不要求锁屏/指纹。
// · **失败一律抛异常，绝不返回原文** —— 这正是本批要消灭的"静默降级"。

package com.kmp.app

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import java.security.KeyStore
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Keystore 加解密失败时抛出的**可区分**异常。
 *
 * 消息格式固定为 `KMP_KEYSTORE_FAIL:<reason>`，`reason` 是稳定的机读片段
 * （`KEY_UNAVAILABLE` / `KEY_INVALIDATED` / `AUTH_TAG_MISMATCH` / …）。
 * Rust 侧从 JNI 拿到的异常消息里会带上它，日志与回执据此分流 ——
 * **不要改成"失败返回空数组"**：那会让"加密没生效"和"key 是空的"长得一模一样。
 */
class KeystoreCipherException(message: String, cause: Throwable? = null) :
    Exception(message, cause)

/**
 * Android Keystore 封装的 AES-GCM 加解密。Rust 侧经 JNI 调 `encrypt` / `decrypt`
 * （`@JvmStatic` ⇒ 生成的是 `KeystoreCipher` 类上的**静态**方法，JNI 用
 * `CallStaticObjectMethod` 调，不必先构造实例）。
 *
 * 密文格式（**自带 IV 并放在头部**，GCM 每次加密 IV 必须不同）：
 * ```
 *   偏移 0        6 字节  魔数 "KMPSK1"
 *   偏移 6        1 字节  IV 长度（当前恒为 12）
 *   偏移 7        N 字节  IV
 *   偏移 7+N      其余    GCM 密文 ‖ 128 位认证标签
 * ```
 * 魔数不是装饰：它是**"这份数据确实经过本加密器"的凭证**。
 * 若拿一段明文（或别的东西）来解，会在 `BLOB_BAD_MAGIC` 明确失败，
 * 而不是被当成密文硬解 —— 与"失败不降级"是同一件事。
 */
object KeystoreCipher {

    /** 异常消息的固定前缀（机读标记；Rust/日志按它分流，别改）。 */
    const val ERR_MARKER = "KMP_KEYSTORE_FAIL"

    private const val PROVIDER = "AndroidKeyStore"
    private const val KEY_ALIAS = "kmp_api_key_v1"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val KEY_SIZE_BITS = 256
    private const val IV_LENGTH = 12
    private const val TAG_LENGTH_BITS = 128

    /** 密文头魔数，6 字节 ASCII `"KMPSK1"`（尾部 1 = 格式版本）。 */
    private val MAGIC = byteArrayOf(0x4B, 0x4D, 0x50, 0x53, 0x4B, 0x31)

    private fun fail(reason: String, cause: Throwable? = null): Nothing =
        throw KeystoreCipherException("$ERR_MARKER:$reason", cause)

    /**
     * 取密钥；没有就建一个。**密钥不可导出**，只在 Keystore 内做运算。
     *
     * `@Synchronized`：并发首次写入时两个线程同时建密钥会撞
     * （Keystore 对同 alias 重复 `generateKey` 会抛 `KeyStoreException`）。
     */
    @Synchronized
    private fun loadOrCreateKey(): SecretKey {
        try {
            val ks = KeyStore.getInstance(PROVIDER)
            ks.load(null)
            val entry = ks.getEntry(KEY_ALIAS, null)
            if (entry is KeyStore.SecretKeyEntry) {
                return entry.secretKey
            }
            val kg = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
            kg.init(
                KeyGenParameterSpec.Builder(
                    KEY_ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(KEY_SIZE_BITS)
                    // 每次加密由 Keystore 生成新的随机 IV（复用 IV 在 GCM 下是致命的）。
                    .setRandomizedEncryptionRequired(true)
                    // 不要求用户解锁/指纹：与 Windows 侧 DPAPI CurrentUser（无交互）同口径。
                    .setUserAuthenticationRequired(false)
                    .build()
            )
            return kg.generateKey()
        } catch (e: Exception) {
            fail("KEY_UNAVAILABLE", e)
        }
    }

    /**
     * 加密。返回**自带 IV 的密文 blob**（见文件头格式）。
     *
     * 任何一步失败都抛 [KeystoreCipherException]，**不返回原文**。
     * 调用方（Rust `dpapi_encrypt` 的 Android 分支）应当把异常转成 `Err`，
     * 让上层**拒绝写入** —— `settings.rs:548` 已经是这个行为。
     */
    @JvmStatic
    fun encrypt(plain: ByteArray): ByteArray {
        val key = loadOrCreateKey()
        val cipher = try {
            Cipher.getInstance(TRANSFORMATION)
        } catch (e: Exception) {
            fail("CIPHER_UNAVAILABLE", e)
        }
        try {
            cipher.init(Cipher.ENCRYPT_MODE, key)
        } catch (e: KeyPermanentlyInvalidatedException) {
            // 改过锁屏/生物识别等导致密钥被系统吊销 ⇒ 唯一出路是重新录入 key。
            fail("KEY_INVALIDATED", e)
        } catch (e: Exception) {
            fail("ENCRYPT_INIT_FAILED", e)
        }
        val iv: ByteArray = cipher.iv ?: fail("NO_IV")
        val body = try {
            cipher.doFinal(plain)
        } catch (e: Exception) {
            fail("ENCRYPT_FAILED", e)
        }
        val out = ByteArray(MAGIC.size + 1 + iv.size + body.size)
        System.arraycopy(MAGIC, 0, out, 0, MAGIC.size)
        out[MAGIC.size] = iv.size.toByte()
        System.arraycopy(iv, 0, out, MAGIC.size + 1, iv.size)
        System.arraycopy(body, 0, out, MAGIC.size + 1 + iv.size, body.size)
        return out
    }

    /**
     * 解密 [encrypt] 的产物。
     *
     * 认证标签不匹配（密文被改 / 换了密钥 / 换了设备）⇒ `AUTH_TAG_MISMATCH` 明确报错，
     * **绝不把密文当明文返回**。
     */
    @JvmStatic
    fun decrypt(blob: ByteArray): ByteArray {
        if (blob.size <= MAGIC.size + 1) {
            fail("BLOB_TOO_SHORT")
        }
        for (i in MAGIC.indices) {
            if (blob[i] != MAGIC[i]) {
                // 最常见的一种：字段里存的其实是**明文**（旧版本落下的，或某处静默降级写进去的）。
                fail("BLOB_BAD_MAGIC")
            }
        }
        val ivLen = blob[MAGIC.size].toInt() and 0xFF
        if (ivLen <= 0 || blob.size <= MAGIC.size + 1 + ivLen) {
            fail("BLOB_BAD_IV_LEN")
        }
        val ivOffset = MAGIC.size + 1
        val iv = blob.copyOfRange(ivOffset, ivOffset + ivLen)
        val body = blob.copyOfRange(ivOffset + ivLen, blob.size)

        val key = loadOrCreateKey()
        val cipher = try {
            Cipher.getInstance(TRANSFORMATION)
        } catch (e: Exception) {
            fail("CIPHER_UNAVAILABLE", e)
        }
        try {
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_LENGTH_BITS, iv))
        } catch (e: KeyPermanentlyInvalidatedException) {
            fail("KEY_INVALIDATED", e)
        } catch (e: Exception) {
            fail("DECRYPT_INIT_FAILED", e)
        }
        return try {
            cipher.doFinal(body)
        } catch (e: AEADBadTagException) {
            fail("AUTH_TAG_MISMATCH", e)
        } catch (e: Exception) {
            fail("DECRYPT_FAILED", e)
        }
    }
}
