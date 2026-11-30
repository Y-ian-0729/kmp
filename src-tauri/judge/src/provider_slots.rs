// KMP 服务槽（批次3 P1-D · 对齐 DeepTutor service slot 的轻量实现）
// 目的：把「聊天模型 / 向量模型 / 搜索」三类外部服务的配置读取与密钥解密统一到
// 一个门面（resolve 函数），任何调用方都用同一套语义取配置，新增供应商不碰业务。
// 落位：独立 lib 子模块（与 dpapi 同构，#[path] 挂载到 judge_lib.rs），bin/websearch 均可复用。
// 约定：settings.json 路径与 bin settings.rs 一致（KMP_SETTINGS_PATH → %LOCALAPPDATA%\kmp\settings.json）；
//       api_key 密文格式沿用既有 dpapi（api_key_cipher=="dpapi" + base64 密文）。

use serde_json::Value;

/// 统一读原始设置快照（缺字段补默认；不解密，密文字段原样）。文件损坏/缺失 → 默认。
fn raw_settings() -> serde_json::Map<String, Value> {
    let mut base = serde_json::json!({
        "judge_provider": "deepseek",
        "judge_base_url": "https://api.deepseek.com/v1",
        "judge_api_key": "",
        "api_key_cipher": "",
        "judge_model_name": "deepseek-v4-flash-vision-exp",
        "judge_timeout_ms": 15000,
        "search_provider": "bocha",
        "search_api_key": "",
        "search_base_url": "https://api.bochaai.com",
        "search_top_k": 3,
        "search_timeout_ms": 2500,
    })
    .as_object()
    .cloned()
    .unwrap_or_default();
    let p = settings_path();
    if let Ok(txt) = std::fs::read_to_string(&p) {
        if let Ok(v) = serde_json::from_str::<Value>(&txt) {
            if let Some(o) = v.as_object() {
                for (k, val) in o {
                    base.insert(k.clone(), val.clone());
                }
            }
        }
    }
    base
}

fn settings_path() -> std::path::PathBuf {
    std::env::var("KMP_SETTINGS_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
            std::path::PathBuf::from(base).join("kmp").join("settings.json")
        })
}

/// 取明文 key：密文（dpapi 标记 + base64）→ DPAPI 解回；失败按"未配置"。
fn plain_key(m: &serde_json::Map<String, Value>, field: &str) -> String {
    let stored = m.get(field).and_then(|v| v.as_str()).unwrap_or("");
    if stored.is_empty() {
        return String::new();
    }
    let cipher_kind = m.get("api_key_cipher").and_then(|v| v.as_str()).unwrap_or("");
    if cipher_kind != "dpapi" {
        return String::new();
    }
    match crate::dpapi::b64_decode(stored) {
        Some(ct) => crate::dpapi::dpapi_decrypt(&ct)
            .ok()
            .map(|pt| String::from_utf8_lossy(&pt).into_owned())
            .unwrap_or_default(),
        None => String::new(),
    }
}

/// LLM 聊天槽（判读/追问共用）。
#[derive(Debug, Clone)]
pub struct LlmSlot {
    pub provider: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub timeout_ms: u64,
}

/// 解析聊天槽：provider/api_key/model/timeout 一次成型（明文 key 仅存于此结构，不外泄）。
pub fn llm_slot() -> LlmSlot {
    let m = raw_settings();
    LlmSlot {
        provider: m.get("judge_provider").and_then(|v| v.as_str()).unwrap_or("deepseek").to_string(),
        base_url: m.get("judge_base_url").and_then(|v| v.as_str()).unwrap_or("https://api.deepseek.com/v1").to_string(),
        api_key: plain_key(&m, "judge_api_key"),
        model: m.get("judge_model_name").and_then(|v| v.as_str()).unwrap_or("deepseek-v4-flash-vision-exp").to_string(),
        timeout_ms: m.get("judge_timeout_ms").and_then(|v| v.as_u64()).unwrap_or(15000),
    }
}

/// 检索槽（联网搜索）。
#[derive(Debug, Clone)]
pub struct SearchSlot {
    pub provider: String,
    pub api_key: String,
    pub base_url: String,
    pub top_k: u32,
    pub timeout_ms: u64,
}

/// 解析检索槽。
pub fn search_slot() -> SearchSlot {
    let m = raw_settings();
    SearchSlot {
        provider: m.get("search_provider").and_then(|v| v.as_str()).unwrap_or("bocha").to_string(),
        api_key: plain_key(&m, "search_api_key"),
        base_url: m.get("search_base_url").and_then(|v| v.as_str()).unwrap_or("https://api.bochaai.com").to_string(),
        top_k: m.get("search_top_k").and_then(|v| v.as_u64()).unwrap_or(3) as u32,
        timeout_ms: m.get("search_timeout_ms").and_then(|v| v.as_u64()).unwrap_or(2500) as u64,
    }
}

/// 向量槽（嵌入）：当前模型名随 judge 配置（bge-m3 默认）。
#[derive(Debug, Clone)]
pub struct EmbedSlot {
    pub model: String,
}

/// 解析向量槽（嵌入走本地/远端模型，凭据同 LLM 槽）。
pub fn embed_slot() -> EmbedSlot {
    let m = raw_settings();
    EmbedSlot {
        model: m.get("judge_embedded_model_name").and_then(|v| v.as_str()).unwrap_or("bge-m3").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_resolve_from_settings() {
        // 临时 settings：仅声明确认映射正确（key 缺省 → 空串不 panic）
        let dir = std::env::temp_dir().join(format!("kmp-slots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("settings.json");
        std::fs::write(
            &f,
            r#"{"judge_provider":"ollama","judge_base_url":"http://127.0.0.1:11434/v1","judge_model_name":"qwen3:8b","search_provider":"qianfan","search_top_k":5}"#,
        )
        .unwrap();
        let saved = std::env::var_os("KMP_SETTINGS_PATH");
        std::env::set_var("KMP_SETTINGS_PATH", &f);

        let llm = llm_slot();
        assert_eq!(llm.provider, "ollama");
        assert_eq!(llm.base_url, "http://127.0.0.1:11434/v1");
        assert_eq!(llm.model, "qwen3:8b");
        assert!(llm.api_key.is_empty());

        let s = search_slot();
        assert_eq!(s.provider, "qianfan");
        assert_eq!(s.top_k, 5);

        let e = embed_slot();
        assert_eq!(e.model, "bge-m3", "缺失时回落默认");

        match saved {
            Some(p) => std::env::set_var("KMP_SETTINGS_PATH", p),
            None => std::env::remove_var("KMP_SETTINGS_PATH"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}