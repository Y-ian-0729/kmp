// KMP T02 圈选可观测日志（指令七十七 · 二 T02-OBS）
// 落 %LOCALAPPDATA%\kmp\logs\t02-lasso-<YYYYMMDD>.log，按天分文件、追加写、单行 JSON。
// 6 个 stage（arm/sample/wheel/release/persist/disarm）打点在真实生产路径；写失败静默，绝不中断主链路。
// 日志不含用户正文全文（只记长度/摘要）。

use std::io::Write;
use std::sync::{Mutex, OnceLock};

static SINK: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();

fn log_path() -> std::path::PathBuf {
    // ⚠ 2026-11-23：原先硬编码 `%LOCALAPPDATA%\kmp\logs`，参赛版把数据根挪到安装目录后，
    //   这里会在评委机器上凭空造出一个 `AppData\Local\kmp` 目录（数据跑到安装目录外）。
    //   改走 `kmp_dirs::app_data_dir()`（唯一路径来源）：开发版取值完全不变（默认就是
    //   `%LOCALAPPDATA%\kmp`），参赛版自动跟随 `bind_app_data_root` 钉到的安装目录。
    let dir = crate::kmp_dirs::app_data_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("t02-lasso-{}.log", chrono::Local::now().format("%Y%m%d")))
}

/// 追加一行 JSON：{ts, session, stage, msg}。任何失败静默跳过（不 panic、不阻塞）。
pub fn log(session: &str, stage: &str, msg: &str) {
    let sink = SINK.get_or_init(|| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path())
            .ok()
            .map(Mutex::new)
    });
    if let Some(m) = sink {
        if let Ok(mut f) = m.lock() {
            let line = format!(
                "{{\"ts\":{},\"session\":{},\"stage\":{},\"msg\":{}}}\n",
                chrono::Local::now().timestamp_millis(),
                serde_json::to_string(session).unwrap_or_else(|_| "\"\"".into()),
                serde_json::to_string(stage).unwrap_or_else(|_| "\"\"".into()),
                msg
            );
            let _ = f.write_all(line.as_bytes());
        }
    }
}

/// 便捷：msg 为键值对列表。
pub fn log_kv(session: &str, stage: &str, kvs: &[(&str, &str)]) {
    let mut items = Vec::with_capacity(kvs.len());
    for (k, v) in kvs {
        items.push(format!(
            "{}:{}",
            serde_json::to_string(k).unwrap_or_else(|_| "\"\"".into()),
            serde_json::to_string(v).unwrap_or_else(|_| "\"\"".into())
        ));
    }
    let obj = format!("{{{}}}", items.join(","));
    log(session, stage, &obj);
}