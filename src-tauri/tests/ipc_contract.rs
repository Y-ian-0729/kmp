//! IPC 参数键名契约测试 —— 回答一个问题：
//!
//! `#[tauri::command] fn probe_multi(topic_id: i64, rel_type: String)` 在前端
//! 应该写 `{ topic_id, rel_type }` 还是 `{ topicId, relType }`？
//!
//! 读源码得到的假设（本测试用来证实 / 证伪，而不是靠读源码下结论）：
//!   tauri-macros-2.6.3/src/command/wrapper.rs:51   argument_case: ArgumentCase::Camel   (默认值)
//!   tauri-macros-2.6.3/src/command/wrapper.rs:506  ArgumentCase::Camel => key = key.to_lower_camel_case()
//!   tauri-2.11.5/src/ipc/command.rs:97             InvokeBody::Json(v) => match v.get(self.key)
//!   tauri-2.11.5/src/ipc/command.rs:97             None => Err("command {name} missing required key {key}")
//! 仓库里没有任何 `#[tauri::command(rename_all = ...)]`，所以全部命令都走这个默认值。
//!
//! 为什么不能只靠读源码定论：同一个仓库里 `update_settings` 传 `settingName`（驼峰）
//! 而 `graph_save_body` 传 `body_md`（下划线），两种写法不可能同时命中 `v.get(key)`。
//! 唯一的办法是真跑一次 IPC。
//!
//! 本测试的性质：**只读、无副作用**
//!   · 自带哑命令，不依赖产品代码
//!   · MockRuntime 不创建真实窗口（不干扰桌面）
//!   · 不碰数据库、不碰 %LOCALAPPDATA%、不写盘
//! 可以在无人值守下反复跑。

use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY};
use tauri::{WebviewWindow, WebviewWindowBuilder};

/// 多词参数命令：用来区分 camelCase / snake_case
#[tauri::command]
fn probe_multi(topic_id: i64, rel_type: String) -> String {
    format!("{topic_id}/{rel_type}")
}

/// 混合参数：多词必填 + 多词可选（可选参数是各调用点最常见的形态）
#[tauri::command]
fn probe_opt(knowledge_id: i64, role: Option<String>) -> String {
    format!("{knowledge_id}/{}", role.unwrap_or_else(|| "<none>".into()))
}

/// 单词参数命令：两种写法等价，用来做「对照组」
#[tauri::command]
fn probe_single(id: i64) -> i64 {
    id
}

fn call(w: &WebviewWindow<MockRuntime>, cmd: &str, body: Value) -> Result<Value, Value> {
    let req = tauri::webview::InvokeRequest {
        cmd: cmd.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "http://tauri.localhost".parse().unwrap(),
        body: InvokeBody::Json(body),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    match tauri::test::get_ipc_response(w, req) {
        Ok(b) => Ok(b.deserialize::<Value>().unwrap_or(Value::Null)),
        Err(e) => Err(e),
    }
}

fn mock_webview() -> (tauri::App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            probe_multi,
            probe_opt,
            probe_single
        ])
        .build(mock_context(noop_assets()))
        .expect("构建 mock app 失败");
    let w = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("构建 mock webview 失败");
    (app, w)
}

/// 结论一旦确定，这个测试就是**契约的可执行定义**：
/// 以后有人把 camelCase 键改回 snake_case，它会立刻红。
#[test]
fn command_argument_key_case_is_lower_camel() {
    let (_app, w) = mock_webview();

    let camel = call(
        &w,
        "probe_multi",
        json!({ "topicId": 7, "relType": "prereq" }),
    );
    let snake = call(
        &w,
        "probe_multi",
        json!({ "topic_id": 7, "rel_type": "prereq" }),
    );

    println!("[契约] camelCase  键 -> {camel:?}");
    println!("[契约] snake_case 键 -> {snake:?}");

    assert!(
        camel.is_ok(),
        "驼峰键未被接受，说明判据反了，应改用 snake_case：{camel:?}"
    );
    assert_eq!(camel.expect("已断言 is_ok"), json!("7/prereq"));

    assert!(
        snake.is_err(),
        "下划线键竟然被接受了，说明有两套命名都能命中，判据需要重写：{snake:?}"
    );
    let msg = format!("{:?}", snake.expect_err("已断言 is_err"));
    assert!(
        msg.contains("topicId"),
        "错误文案应点名缺失的驼峰键 topicId（这是排查时唯一的线索），实际：{msg}"
    );
}

/// 可选参数：不传键也必须过（`Option<T>` 走 serde 的 None 分支）
#[test]
fn optional_argument_survives_missing_key() {
    let (_app, w) = mock_webview();

    let with_role = call(&w, "probe_opt", json!({ "knowledgeId": 3, "role": "prereq" }));
    assert_eq!(with_role.expect("带 role 应成功"), json!("3/prereq"));

    let without_role = call(&w, "probe_opt", json!({ "knowledgeId": 3 }));
    assert_eq!(
        without_role.expect("不传可选参数应成功"),
        json!("3/<none>"),
        "缺失可选键应落到 None，而不是报错"
    );
}

/// 对照组：单词参数两种写法都对（所以「单词参数调用点」不构成证据，
/// 对账时不能拿它们证明仓库整体用的是哪种风格）
#[test]
fn single_word_argument_is_case_agnostic() {
    let (_app, w) = mock_webview();
    assert_eq!(call(&w, "probe_single", json!({ "id": 5 })).expect("id"), json!(5));
}
