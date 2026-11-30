//! 卡片右键菜单的**接线漂移**守卫。
//!
//! 要防的事：卡片渲染散落在多个页面（卡片列表、记忆库总览……）。新增一个卡片页面、
//! 或者重构时复制一份 `renderCard`，极容易**忘了挂菜单** —— 那页的卡片就点不出编辑/删除，
//! 而 TypeScript 与 lint 都看不见（没有类型不变量可依）。
//!
//! 做法：扫 `src/` 下的 .ts，凡是**构造** `.knowledge-card` 的文件（`= 'knowledge-card`，
//! 不含只拿来 querySelector 的 `'.knowledge-card'` 选择器），必须同时出现
//! `attachCardMenu(`。漏挂就是红。
//!
//! 为什么不用运行时断言：卡片页要等真实卡数据渲染出来才有 DOM，单测里起不了整页。

use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some("ts") {
            out.push(p);
        }
    }
}

/// 构造卡片的标志：`className = 'knowledge-card'` 或 `className = 'knowledge-card ...'`。
/// ⚠ 不匹配 `'.knowledge-card'`（那是选择器，冒号前有个点），避免把 selftest 也抓进来。
fn constructs_card(src: &str) -> bool {
    src.contains("= 'knowledge-card") || src.contains("= \"knowledge-card")
}

#[test]
fn every_card_renderer_attaches_menu() {
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src");
    assert!(src_dir.is_dir(), "找不到前端源码目录: {}", src_dir.display());

    let mut files = Vec::new();
    walk(&src_dir, &mut files);
    assert!(!files.is_empty(), "扫描结果为空，说明路径口径变了（本断言会因此永远绿）");

    let mut renderers: Vec<String> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for f in &files {
        let Ok(src) = std::fs::read_to_string(f) else { continue };
        if !constructs_card(&src) {
            continue;
        }
        // 统一成 / —— Windows 的 display() 给的是反斜杠，直接用 ends_with("pages/X.ts") 会永远不命中
        let rel = f
            .strip_prefix(&src_dir)
            .unwrap_or(f)
            .display()
            .to_string()
            .replace('\\', "/");
        renderers.push(rel.clone());
        if !src.contains("attachCardMenu(") {
            missing.push(rel);
        }
    }

    assert!(
        !renderers.is_empty(),
        "一个卡片渲染文件都没找到 —— 标志串 `= 'knowledge-card` 可能已失效，请先修断言再谈通过"
    );
    assert!(
        missing.is_empty(),
        "这些文件构造了 .knowledge-card 却没挂右键菜单（编辑/删除）：{missing:?}"
    );

    // 正面对照：已知的卡片页面必须在扫描结果里 ——
    // 否则"扫描什么都没找到"会让上面两条断言假绿。
    //
    // ⚠ 2026-10-20：`VaultOverview.ts` 已随「记忆库壳」下线删除（`#/vault` 退场，
    //   图谱/卡片升为顶层模块）。它仍留在对照位里 ⇒ 本测试会**恒红**（存量红，非回归）。
    //   现全库只剩 `CardList.ts` 构造 `.knowledge-card`，对照位同步收敛为一个。
    for need in ["pages/CardList.ts"] {
        assert!(
            renderers.iter().any(|r| r.ends_with(need)),
            "扫描结果里缺少 {need}，说明扫描口径不对（renderers={renderers:?}）"
        );
    }
}
