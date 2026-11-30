// KMP 联想展开后端（指令五十三 · Phase 4 · U6 联想页接口）。
// get_relations(card_path)：返回该卡 relations 归一化列表，兼容两种 frontmatter schema：
//   ① 扁平字符串数组 ["a","b"]            → [{name:"a",type:"related_to"}, ...]
//   ② 对象数组 [{to:"...",type:"..."}]     → [{name:"...",type:"..."}]
//   ③ 兜底：卡不存在 / 解析失败 → 返空 Vec + log，绝不 panic。
// 只读，不改 Vault，不扩张 PRODUCTION_WRITE_FILES。

use std::path::PathBuf;

use serde_json::Value;

use crate::log;
use crate::vault_io;

/// Relation 结构：name + type。type 取 frontmatter 对象项的 type 字段；旧扁平字符串无 type → 默认 related_to。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub struct Relation {
    pub name: String,
    #[serde(rename = "type")]
    pub r#type: String,
}

/// 启动日志：relations 模块独立加载（指令五十三验收）。
pub fn module_loaded_log() {
    log("[phase3] relations module loaded");
}

/// get_relations：真实读 Vault 卡 frontmatter，返回归一化 relations。
/// 入参 card_path 规范化：trim + 路径分隔符归一（裸名则拼 cards_dir）。
#[tauri::command]
pub fn get_relations(card_path: String) -> Result<Vec<Relation>, String> {
    // 路径规范化：trim 空白；非绝对路径则拼到当前 Vault 卡片目录
    let raw = card_path.trim();
    let p = PathBuf::from(raw);
    let p = if p.is_absolute() { p } else { vault_io::cards_dir().join(p) };
    // P0-D：入参来自 IPC，需校范围（防越界读取 Vault 外文件）
    vault_io::assert_in_vault(&p)?;

    // 兜底：卡不存在 → 空 Vec + log（不 panic）
    if !p.is_file() {
        log(&format!("[relations] 卡不存在 path={} fallback=[]（返空）", p.display()));
        return Ok(vec![]);
    }

    let content = std::fs::read_to_string(&p).unwrap_or_default();
    if content.is_empty() {
        log(&format!("[relations] 读卡为空 path={} fallback=[]", p.display()));
        return Ok(vec![]);
    }
    // 复用 vault_io::parse_frontmatter（指令另写解析器禁止）
    let (fm, _body) = vault_io::parse_frontmatter(&content);
    let Some(rels) = fm.get("relations") else {
        return Ok(vec![]);
    };

    let out = normalize_relations(rels);
    log(&format!(
        "[relations] get_relations({}) relations={}",
        p.display(),
        out.len()
    ));
    Ok(out)
}

/// 两种 schema 归一化为 Vec<Relation>（schema 兼容唯一实现，rec/weak_panel 复用卡片读取不在此）。
fn normalize_relations(v: &Value) -> Vec<Relation> {
    match v {
        Value::Array(arr) => arr
            .iter()
            .filter_map(|el| match el {
                // schema ① 扁平字符串 → 默认 related_to
                Value::String(s) => Some(Relation {
                    name: s.clone(),
                    r#type: "related_to".to_string(),
                }),
                // schema ② 对象数组 → name 取 to/name/path，type 取 type 字段（缺省 related_to）
                Value::Object(o) => {
                    let name = o
                        .get("to")
                        .or_else(|| o.get("name"))
                        .or_else(|| o.get("path"))
                        .and_then(|x| x.as_str())
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default();
                    if name.is_empty() {
                        return None;
                    }
                    let typ = o
                        .get("type")
                        .and_then(|x| x.as_str())
                        .map(|s| s.trim().to_string())
                        .unwrap_or_else(|| "related_to".to_string());
                    Some(Relation { name, r#type: typ })
                }
                _ => None,
            })
            .collect(),
        _ => vec![],
    }
}