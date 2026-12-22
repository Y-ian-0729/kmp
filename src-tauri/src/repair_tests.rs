//! 真实保存入口依赖进程内的固定数据库。在子进程中模拟退出并换库，绝不使用个人资料。
use crate::{card_writer, db, export, kmp_dirs, mainchat, query_recall, vault_io};
use std::{fs, path::PathBuf};

#[test]
fn save_delete_switch_and_retry() {
    const STAGE: &str = "KMP_REPAIR_SCENARIO";
    let Ok(stage) = std::env::var(STAGE) else {
        let home = std::env::temp_dir().join(format!(
            "kmp-repair-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir_all(&home).unwrap();
        for step in ["first", "other", "back"] {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "repair_tests::save_delete_switch_and_retry",
                    "--nocapture",
                ])
                .env(STAGE, step)
                .env("KMP_APP_DATA", &home)
                .env("KMP_SETTINGS_PATH", home.join("settings.json"))
                .env("KMP_BACKUP_DIR", home.join("backup"))
                .env("KMP_SCREENSHOT_DIR", home.join("captures"))
                .env_remove("KMP_DB_PATH")
                .env_remove("KMP_VAULT_CARDS")
                .env_remove("KMP_VAULT_ROOT")
                .env_remove("KMP_VAULT_INDEX")
                .env_remove("KMP_EMBED_BASE_URL")
                .env_remove("KMP_EMBED_API_KEY")
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{step}: {} {}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
        }
        fs::remove_dir_all(home).unwrap();
        return;
    };
    let home = kmp_dirs::app_data_dir();
    assert!(
        home.starts_with(std::env::temp_dir())
            && home
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("kmp-repair-")
    );
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let choose = |vault: &str| {
        let settings = serde_json::json!({
            "schema_version": 2, "vault_path": home.join(vault), "judge_provider": "openai",
            "judge_base_url": endpoint, "judge_api_key": "", "search_enabled": false, "auto_recall": false,
        });
        fs::write(home.join("settings.json"), settings.to_string()).unwrap();
    };
    choose(if stage == "other" { "B" } else { "A" });
    crate::init_v2_storage();
    let db = db::global().unwrap();
    let save = || {
        mainchat::mainchat_save_card(
            "临时问题".into(),
            "markerA 第一版。".into(),
            None,
            None,
            None,
            None,
        )
    };
    let files = || vault_io::list_card_paths().unwrap();
    if stage == "back" {
        assert!(save().unwrap().reused);
        assert_eq!(files().len(), 1);
        return;
    }
    if stage == "other" {
        assert!(crate::knowledge::search_fts(db, "markerA", None)
            .unwrap()
            .is_empty());
        assert!(!save().unwrap().reused);
        assert!(files()[0].starts_with(home.join("B")));
        return;
    }
    // 在卡片目录的位置放一个普通文件，模拟目录无法创建。
    let dir = vault_io::cards_dir();
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    fs::write(&dir, "占位").unwrap();
    assert!(save().is_err());
    fs::remove_file(&dir).unwrap();
    assert!(!save().unwrap().reused);
    assert!(save().unwrap().reused);
    assert_eq!(files().len(), 1);
    let path = files()[0].display().to_string();
    vault_io::card_save(path.clone(), Some("改名".into()), "markerB 第二版".into(), None, None).unwrap();
    assert_eq!(
        crate::knowledge::search_fts(db, "markerB", None)
            .unwrap()
            .len(),
        1
    );
    let r = export::export_knowledge_inner(db, Some(home.join("export").display().to_string()))
        .unwrap();
    assert!(r.errors.is_empty() && r.files == 1);
    fn exported(p: PathBuf) -> bool {
        if p.is_dir() {
            return fs::read_dir(p)
                .unwrap()
                .flatten()
                .any(|e| exported(e.path()));
        }
        fs::read_to_string(p).unwrap().contains("markerB")
    }
    assert!(exported(r.dir.into()));
    assert_eq!(kmp_judge::OpenAIEmbedCfg::default().base_url, endpoint);
    for (term, expected) in [("markerB", 1), ("missing", 0), ("", 0)] {
        let r = query_recall(term.into(), "".into(), 0, None).unwrap();
        assert_eq!(r.hits.len(), expected);
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    choose("B");
    assert_eq!(vault_io::vault_root(), home.join("A"));
    vault_io::card_delete(path, false).unwrap();
    assert!(files().is_empty());
    assert!(!save().unwrap().reused);
    assert_eq!(files().len(), 1);
    assert_eq!(
        card_writer::CARD_DEDUP.load(std::sync::atomic::Ordering::SeqCst),
        0
    );
}
