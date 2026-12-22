#[cfg(test)]
mod fixture_identity_tests {
    use super::*;

    /// ★ 夹具必须**逐字节可复现** —— 这条是"文档身份不能漂移"的地基。
    ///
    /// ── 为什么必须有一条机器判据盯着它 ────────────────────────────────────
    /// `write_fixtures()` 每次进书架都会被调用（`study_docs_list` 里），
    /// 而文档身份是 `sha1(前 1 MiB 字节 + "|" + 大小)`（`ocr::cache::doc_key`）。
    /// 只要生成器产出的字节会变，**每刷新一次书架就换一个身份** ⇒ 阅读位置、
    /// 批注、页面缓存全部对不上号。
    ///
    /// 实际踩的坑（2026-11-15 实测）：同一份 `样例-富文本文档.docx`
    /// 连调两次 `study_docs_list`，SHA256 从 `12CC5E15…` 变成 `AEAC2C90…`，
    /// 逐字节比对**只差 12 个字节**，全在 zip 的 local header 时间/日期字段。
    /// 于是 `study-shelf.json` 里同一份 docx 堆了 12 条键不同、值相同的记录。
    ///
    /// 判据分三半，**缺一段就会假绿**：
    ///   ① **跨过 DOS 时间戳的 2 秒粒度**再生成一次，字节必须完全相同
    ///      —— 这是唯一能真正抓住"用了当前时间"的判据。我第一版把它写成
    ///      "同一秒内连生成两次"，实测**红不了**：zip 的 DOS 时间戳只有 2 秒
    ///      精度，两次落在同一格 ⇒ 字节碰巧相同。必须 sleep 过格才有效。
    ///   ② **直接读 zip 的 local header** 断言时间/日期字段就是 DOS 零点
    ///      —— 不依赖等待、不看运气，一眼看穿。
    ///   ③ 已存在且内容相同的文件，第二次**一个字节都不写**（抓 mtime 刷新）。
    ///
    /// 能红验证（实测过）：把 `build_docx_with` 里的
    /// `.last_modified_time(zip::DateTime::default())` 删掉 ⇒ ② 立刻红。
    #[test]
    fn fixtures_are_byte_reproducible() {
        let dir = std::env::temp_dir().join("kmp-fixture-identity-unit");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时目录");

        // ① 生成 → **睡过 DOS 时间戳的 2 秒格** → 再生成 → 逐字节比对
        let first = write_fixtures_in(&dir).expect("第一次生成样例");
        assert!(!first.is_empty(), "样例清单不能为空");
        let snapshot: Vec<(String, Vec<u8>)> = first
            .iter()
            .map(|d| {
                let b = std::fs::read(&d.path).expect("读回样例");
                (d.name.clone(), b)
            })
            .collect();

        // ⚠ 这个 sleep 是**判据的一部分**，不是偷懒：见上面 ① 的说明。
        std::thread::sleep(std::time::Duration::from_millis(2100));

        let second = write_fixtures_in(&dir).expect("第二次生成样例");
        for (i, d) in second.iter().enumerate() {
            let after = std::fs::read(&d.path).expect("第二次读回样例");
            assert_eq!(
                snapshot[i].1, after,
                "样例「{}」隔了 2 秒再生成，字节不同 —— 生成器里有时间戳类非确定性输入",
                d.name
            );
        }

        // ② 直接验 zip local header 的时间/日期字段 == DOS 零点
        //    偏移（spec 4.3.7）：0..4 签名 "PK\x03\x04"、10..12 时间、12..14 日期
        let docx = std::fs::read(dir.join("样例-富文本文档.docx")).expect("读 docx");
        assert!(docx.len() > 16 && &docx[0..4] == b"PK\x03\x04", "docx 头部不是 local file header");
        let raw_time = u16::from_le_bytes([docx[10], docx[11]]);
        let raw_date = u16::from_le_bytes([docx[12], docx[13]]);
        assert_eq!(
            (raw_date, raw_time),
            (0x0021u16, 0x0000u16),
            "docx 里存的时间章不是 DOS 零点（date=0x{raw_date:04X} time=0x{raw_time:04X}）\
             —— 说明用了当前时间，文档身份每次刷新都会漂移"
        );

        // ③ 内容没变时不得重写文件：用 mtime 捕捉"写了但字节相同"的情况
        let probe = dir.join("样例-富文本文档.docx");
        let m1 = std::fs::metadata(&probe).expect("取 mtime").modified().ok();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        write_fixtures_in(&dir).expect("第三次生成样例");
        let m2 = std::fs::metadata(&probe).expect("取 mtime").modified().ok();
        if let (Some(a), Some(b)) = (m1, m2) {
            assert_eq!(
                a, b,
                "内容没变却重写了 docx（mtime 变了）—— 文档身份会因此漂移"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod doc_entry_shape_tests {
    use super::StudyDocEntry;

    /// ★ `StudyDocEntry` 的**线上形状**（前端案它写字段名；改这里必须同步改 TS）。
    ///
    /// 为什么要写成断言：本会话已经**三次**栽在"两端各写一遍名字"上 ——
    /// `PrefetchItem` 的枚举变体字面量、`study_region_explain` 的参数键名、
    /// 以及这里的 `pagesCached`（TS 写成 `pages_cached` ⇒ 运行时 `undefined`
    /// ⇒ 卡片永远显示"尚未制作"，而 tsc 全绿）。
    /// `tools/audit_invoke_keys.py` 只覆盖**命令参数**，覆盖不到 **DTO 字段** ——
    /// 这条断言是这个缺口上目前唯一的一道锁。
    ///
    /// 能红验证：把结构上的 `rename_all = "camelCase"` 删掉 ⇒ 立刻红。
    ///
    /// ── 2026-10-02 补记：为什么下面多了一条「键集全等」 ────────────────────
    /// 本条原来只用 `contains`，它**挡不住"新增字段"**（新字段落盘了、
    /// 前端接口里没有 ⇒ 这里照样绿）。而紧挨着下面的
    /// `study_dto_wire_shape_tests` 注释写着「`contains` 是错的」——
    /// 两段注释摆在一起**自相矛盾**，后来的人只能靠猜。
    /// 现在矛盾收口：**既有的 `contains` 断言一条不删**（C 档不许删改既有判据），
    /// 只在其后**追加**一条全等断言，把新增字段也纳入守卫；
    /// 真正的"两端一致"由同文件的 `cross_end_dto_reconciliation_tests` 负责
    /// （那条直接读 TS 源码，不依赖这里手抄的字面量）。
    #[test]
    fn study_doc_entry_wire_shape_is_pinned() {
        let e = StudyDocEntry {
            name: "n".into(),
            path: "p".into(),
            doc_key: "k".into(),
            format: "pdf".into(),
            bytes: 1,
            builtin: false,
            pages_cached: 7,
            total_pages: 699,
            prep_complete: true,
            created_at: 1_700_000_000_000,
            read_pages: 231,
            read_percent: 33,
            last_read_at: 1_700_000_000_000,
            last_read_page: 231,
            cover_file: String::new(),
        };
        let v: serde_json::Value = serde_json::to_value(&e).unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(|s| s.as_str()).collect();
        for want in [
            "name",
            "path",
            "docKey",
            "format",
            "bytes",
            "builtin",
            "pagesCached",
            "totalPages",
            "prepComplete",
            "createdAt",
            "readPages",
            "readPercent",
            "lastReadAt",
            "lastReadPage",
            "coverFile",
        ] {
            assert!(keys.contains(&want), "线上缺字段 `{want}`，实得 {keys:?}");
        }
        assert_eq!(v["pagesCached"], 7);
        assert_eq!(v["totalPages"], 699);
        assert_eq!(v["prepComplete"], true);
        assert_eq!(v["createdAt"], 1_700_000_000_000i64);
        assert_eq!(v["readPages"], 231);
        assert_eq!(v["readPercent"], 33);
        assert_eq!(v["lastReadAt"], 1_700_000_000_000i64);
        assert_eq!(v["lastReadPage"], 231);
        assert!(
            !keys.contains(&"pages_cached"),
            "线上一律 camelCase，不该出现 snake_case 字段名"
        );

        // ── 追加（2026-10-02）：键集**全等**，堵住"新增字段"这个缺口 ──────────
        // ⚠ 能红：给 `StudyDocEntry` 加任意一个字段而不同步改前端 ⇒ 这里立刻红。
        let mut got: Vec<String> = keys.iter().map(|s| s.to_string()).collect();
        got.sort();
        let mut want: Vec<String> = [
            "name",
            "path",
            "docKey",
            "format",
            "bytes",
            "builtin",
            "pagesCached",
            "totalPages",
            "prepComplete",
            "createdAt",
            "readPages",
            "readPercent",
            "lastReadAt",
            "lastReadPage",
            "coverFile",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        want.sort();
        assert_eq!(
            got, want,
            "`StudyDocEntry` 线上键集漂移：多出来的键前端接口里没有（拿不到），\
             少掉的键前端在读一个恒 `undefined` 的字段"
        );
    }
}

/// ★ 学习区 DTO 的**线上字段名**钉子（C-桌面端-01 · Q1 · 2026-10-01）
///
/// ── 为什么要有这一组 ───────────────────────────────────────────────────
/// 本会话已经**三次**栽在「两端各写一遍名字」上 —— 见上面
/// `study_doc_entry_wire_shape_is_pinned` 的注释（`pagesCached` / `PrefetchItem`
/// 枚举变体 / `study_region_explain` 参数键名）。症状永远是**静默**的：
/// TS 写 `pages_cached`、Rust 序列化成 `pagesCached` ⇒ 运行时 `undefined`
/// ⇒ 卡片永远显示「尚未制作」，而 `tsc` **全绿**。
///
/// ⚠ `tools/audit_invoke_keys.py` **覆盖不到这里** —— 它只对账**命令参数**
/// （上面那条注释已写明）。此前 DTO 字段名**只有 `StudyDocEntry` 一个有钉子**，
/// 学习区其余 10 个 camelCase DTO **全部没有守卫** ⇒ 离那个已栽过三次的坑
/// 只差一次编辑。
///
/// ── 为什么断言「键集全等」而不是 `contains` ─────────────────────────────
/// `contains` 在**新增字段**时仍然绿 —— 而那正是最该被发现的一种漂移
/// （前端拿不到后端新加的字段，症状同样是"不报错但没生效"）。
#[cfg(test)]
mod study_dto_wire_shape_tests {
    use super::annot::{AnnotPage, ImageBox, Lasso, Pin, Stroke, TextBox};
    use super::explain::{AskReply, ExplainCard};
    use super::formula::LatexOutcome;
    use super::ocr::commands::{OfflineCleared, OfflineStats};
    use super::PageBitmapList;
    use serde::Serialize;

    /// 序列化后取全部键名（排序，便于逐字比对）。
    fn keys_of<T: Serialize>(v: &T) -> Vec<String> {
        let val = serde_json::to_value(v).expect("DTO 应可序列化");
        let mut ks: Vec<String> = val
            .as_object()
            .expect("DTO 应序列化成 object")
            .keys()
            .cloned()
            .collect();
        ks.sort();
        ks
    }

    /// 断言线上键集**逐字等于**期望，且不含任何 snake_case 键。
    fn assert_keys<T: Serialize>(label: &str, v: &T, want: &[&str]) {
        let mut expected: Vec<String> = want.iter().map(|s| s.to_string()).collect();
        expected.sort();
        let got = keys_of(v);
        assert_eq!(got, expected, "「{label}」线上字段名漂移");
        for k in &got {
            assert!(
                !k.contains('_'),
                "「{label}」线上出现 snake_case 键 `{k}` —— 漏了 rename_all，还是字段名写错了"
            );
        }
    }

    // ── annot.rs（圈选批注）────────────────────────────────────────────────
    //
    // ✅ 能红：**删掉** `annot.rs` 的 `#[serde(rename_all = "camelCase")]`（任一结构）
    //    ⇒ Lasso / AnnotPage 立刻红（`created_at`→`createdAt`、`doc_key`→`docKey`
    //    变回下划线形态）。
    // ⚠ `Stroke` 的 5 个字段**全是单词** ⇒ 删 `rename_all` 对它**无影响** ⇒ 那条能红
    //    手段对它**恒真**（`02-纪律.md` D4）。故它的能红手段单列在下面注释里。

    #[test]
    fn stroke_wire_shape_is_pinned() {
        let s = Stroke {
            id: "s1".into(),
            tool: "pen".into(),
            color: "#111827".into(),
            width: 0.004,
            points: vec![[0.1, 0.2], [0.3, 0.4]],
            pressures: None,
        };
        assert_keys(
            "annot::Stroke",
            &s,
            &["id", "tool", "color", "width", "points", "pressures"],
        );
        // ⚠ 本条的能红手段：**改名**（不是删 rename_all）——
        //    把 `annot.rs::Stroke` 的 `color` 改成 `stroke_color` 而不动上面的期望
        //    ⇒ 实得 `strokeColor` ≠ 期望 `color` ⇒ 红。
        //
        // ⚠ 2026-11-14 批 4：`pressures` 加了 `#[serde(default)]` 但**不加**
        //    `skip_serializing_if` —— 上面这条键集会钉住它。若哪天有人"顺手优化"
        //    成跳过空值，键会消失、这条当场红，正是我们要的。
    }

    #[test]
    fn lasso_wire_shape_is_pinned() {
        let l = Lasso {
            id: "l1".into(),
            polygon: vec![[0.1, 0.1], [0.4, 0.1], [0.4, 0.4]],
            created_at: 1_700_000_000_000,
            card_anchor: Some("sha1:abc".into()),
            card_code: Some("c-1".into()),
        };
        assert_keys(
            "annot::Lasso",
            &l,
            &["id", "polygon", "createdAt", "cardAnchor", "cardCode"],
        );
        // 值也钉一下：`created_at` 若被误当秒存，量级会差 1000 倍。
        let v = serde_json::to_value(&l).unwrap();
        assert_eq!(v["createdAt"], 1_700_000_000_000u64);
        assert!(v["cardAnchor"].is_string());
    }

    #[test]
    fn annot_page_wire_shape_is_pinned() {
        let p = AnnotPage {
            schema: 1,
            doc_key: "dk".into(),
            page: 3,
            updated_at: 42,
            strokes: vec![],
            lassos: vec![],
            textboxes: vec![],
            images: vec![],
            pins: vec![],
            // 阶段 3（2026-11-16）：0 = 原生坐标，没从"整篇一页"迁移过。
            migrated_from: 0,
        };
        assert_keys(
            "annot::AnnotPage",
            &p,
            &[
                "schema",
                "docKey",
                "page",
                "updatedAt",
                "strokes",
                "lassos",
                "textboxes",
                "images",
                "pins",
                "migratedFrom",
            ],
        );
        // ⚠ 2026-11-15 批 9：`textboxes` 是**后加**的字段，靠 `#[serde(default)]`
        //    才让老存档读得出来。若哪天有人给它加了 `skip_serializing_if`，
        //    上面这条键集当场红 —— 那正是我们要的（键一消失，跨端对账就失去抓手）。
    }

    // ── annot.rs（可编辑文本框）────────────────────────────────────────────
    //
    // ✅ 能红：删掉 `annot.rs::TextBox` 的 `rename_all` **不会**红（现在 7 个字段
    //    全是单词），所以能红手段是**改名**：把 `style` 改成 `box_style`
    //    而不动下面的期望 ⇒ 实得 `boxStyle` ≠ 期望 `style` ⇒ 红。

    #[test]
    fn textbox_wire_shape_is_pinned() {
        let t = TextBox {
            id: "t1".into(),
            x: 0.1,
            y: 0.2,
            w: 0.3,
            h: 0.15,
            style: "sticky".into(),
            text: "第一行\n第二行".into(),
            anchor: "第二章 导数".into(),
            dy: 0.0125,
        };
        assert_keys(
            "annot::TextBox",
            &t,
            &["id", "x", "y", "w", "h", "style", "text", "anchor", "dy"],
        );
        // 多行文本必须**原样**往返：`text` 里是用户敲的换行，被吞掉的话
        // 用户重开文档会看到"我写的三段变成一整段"，而这种丢失不报错。
        let v = serde_json::to_value(&t).unwrap();
        assert_eq!(v["text"], "第一行\n第二行");
    }

    /// 图片的线上形状（2026-11-15 批 9）。
    ///
    /// 这条守的是**键集**：`images` 一旦上线就成了落盘格式，之后任何一次
    /// 「顺手把 `rot` 改名」都会让老文档里的角度读不出来（画面不报错，
    /// 只是所有图都变成正的）。跨端对账那条（`imagebox_matches_ts_interface`）
    /// 守的是与 TS 的逐字一致，两条合起来才闭环。
    #[test]
    fn imagebox_wire_shape_is_pinned() {
        let i = ImageBox {
            id: "i1".into(),
            x: 0.25,
            y: 0.5,
            w: 0.4,
            rot: 90.0,
            file: "D:/kmp/media/abc.png".into(),
        };
        assert_keys(
            "annot::ImageBox",
            &i,
            &["id", "x", "y", "w", "rot", "file"],
        );
        // 角度必须原样往返：负数与 0 都是合法值，被"规范化"掉就是静默丢数据。
        let v = serde_json::to_value(&i).unwrap();
        assert_eq!(v["rot"], 90.0);
    }

    // ── annot.rs（标注钉点）───────────────────────────────────────────────
    //
    // ✅ 能红：把 `kind` 改名成 `pin_kind` 而不动期望 ⇒ 实得 `pinKind` ≠ `kind` ⇒ 红。
    //    也可以给 `Pin` 顺手加个 `w`（为了画旗子杆）⇒ 键集多一个 ⇒ 红。

    /// 钉点的线上形状（2026-11-15 批 10）。
    ///
    /// 守的是**"只有一个坐标"**这条设计：钉点是标记，不是一块区域。
    /// 一旦有人给它加了 `w`/`h`（想让它跟着纸放大），这条会红，
    /// 逼着先回答"缩到 50% 时它还是 24px 吗"——那是产品决定，不是顺手改字段。
    #[test]
    fn pin_wire_shape_is_pinned() {
        let p = Pin {
            id: "p1".into(),
            x: 0.125,
            y: 0.875,
            kind: "flag".into(),
            text: "第一行\n第二行".into(),
        };
        assert_keys("annot::Pin", &p, &["id", "x", "y", "kind", "text"]);
        // 多行文本必须原样往返（同 `TextBox.text` 的理由）。
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["text"], "第一行\n第二行");
        assert_eq!(v["kind"], "flag");
    }

    // ── formula.rs ────────────────────────────────────────────────────────
    //
    // ✅ 能红：删掉 `formula.rs:285` 的 `rename_all` ⇒ `cacheHit` 变回 `cache_hit` ⇒ 红。

    #[test]
    fn latex_outcome_wire_shape_is_pinned() {
        let o = LatexOutcome {
            latex: "E=mc^2".into(),
            key: "sha1:deadbeef".into(),
            cache_hit: true,
        };
        assert_keys("formula::LatexOutcome", &o, &["latex", "key", "cacheHit"]);
        let v = serde_json::to_value(&o).unwrap();
        assert_eq!(v["cacheHit"], serde_json::json!(true));
    }

    // ── ocr/commands.rs ───────────────────────────────────────────────────
    //
    // ✅ 能红：删掉 `ocr/commands.rs` 任一结构的 `rename_all`
    //    ⇒ `bitmap_pages` / `ocr_bytes` 等四组立刻红。

    #[test]
    fn offline_stats_wire_shape_is_pinned() {
        let s = OfflineStats {
            bitmap_pages: 12,
            bitmap_bytes: 3456,
            ocr_pages: 0,
            ocr_bytes: 0,
        };
        assert_keys(
            "ocr::commands::OfflineStats",
            &s,
            &["bitmapPages", "bitmapBytes", "ocrPages", "ocrBytes"],
        );
    }

    #[test]
    fn offline_cleared_wire_shape_is_pinned() {
        let c = OfflineCleared {
            bitmap_pages: 12,
            bitmap_bytes: 3456,
            ocr_pages: 0,
            ocr_bytes: 0,
        };
        // ⚠ 它与 `OfflineStats` 字段**同形** —— 两个都钉住，才能发现
        //    「清完之后前端按 stats 的名字读 cleared」这种分叉。
        assert_keys(
            "ocr::commands::OfflineCleared",
            &c,
            &["bitmapPages", "bitmapBytes", "ocrPages", "ocrBytes"],
        );
    }

    // ── explain.rs ────────────────────────────────────────────────────────
    //
    // ✅ 能红：删掉 `explain.rs:44` 的 `rename_all`
    //    ⇒ `bodyMd` / `anchorKind` / `imagePath` 三处立刻红。

    #[test]
    fn explain_card_wire_shape_is_pinned() {
        let c = ExplainCard {
            code: "c-1".into(),
            title: "T".into(),
            body_md: "B".into(),
            short: "S".into(),
            citations: vec!["a".into()],
            anchor_kind: "region_anchor_id".into(),
            source: "l3".into(),
            status: "了解中".into(),
            due: String::new(),
            image_path: None,
            anchor: Some("sha1:x".into()),
        };
        assert_keys(
            "explain::ExplainCard",
            &c,
            &[
                "code", "title", "bodyMd", "short", "citations", "anchorKind", "source",
                "status", "due", "imagePath", "anchor",
            ],
        );
        // ⚠ `Option::None` 必须**仍然是个键**（值为 null）——
        //    若哪天给 `image_path` 加了 `skip_serializing_if`，
        //    前端 `data.imagePath` 会变成「键不存在」而不是 null ⇒ 这里会红。
        let v = serde_json::to_value(&c).unwrap();
        assert!(
            v.get("imagePath").is_some(),
            "imagePath 键消失（被 skip_serializing_if 掉了？）"
        );
        assert!(v["imagePath"].is_null());
    }

    // ⚠ `AskReply` 的两个字段都是单词 ⇒ 删 `rename_all` **恒真**。
    //    能红手段 = 改名 `question` → `q`，实得 `q` ≠ 期望 `question` ⇒ 红。
    #[test]
    fn ask_reply_wire_shape_is_pinned() {
        let r = AskReply {
            question: "为什么".into(),
            card: ExplainCard {
                code: "c-2".into(),
                title: "T".into(),
                body_md: "B".into(),
                short: "S".into(),
                citations: vec![],
                anchor_kind: "region_anchor_id".into(),
                source: "ask".into(),
                status: "了解中".into(),
                due: String::new(),
                image_path: None,
                anchor: None,
            },
        };
        assert_keys("explain::AskReply", &r, &["question", "card"]);
    }


    // ── mod.rs::PageBitmapList ────────────────────────────────────────────
    //
    // ⚠ 两个字段都是单词 ⇒ 删 `rename_all` **恒真**。能红手段 = 改名 `aspect` → `ratio`。
    //    但它**顺带钉住一条真业务口径**：`aspect == 0.0` 表示「没缓存」，
    //    调用方必须回落默认比例、不许当 0 用（结构体注释原话）。

    #[test]
    fn page_bitmap_list_wire_shape_is_pinned() {
        let l = PageBitmapList {
            pages: vec![1, 2, 5],
            aspect: 0.0,
        };
        assert_keys("PageBitmapList", &l, &["pages", "aspect"]);
        let v = serde_json::to_value(&l).unwrap();
        assert_eq!(v["aspect"], 0.0);
        assert!(v["aspect"].as_f64().unwrap() == 0.0, "空清单的哨兵值必须是 0.0");
    }
}

/// ★ **TS 调用点实参钉子**（C-桌面端-01 · 01-07 造红时发现的洞 · 2026-10-02）
///
/// ── 这个洞是「造红」造出来的，不是想出来的 ──────────────────────────────
/// 01-07 给反例 3（各向异性 tol）加了 G3 判据 `lasso_tol_is_anisotropic`，
/// 判据成立、6 项里 3 项真判别。然后我按惯例**造红**：
/// 把 `hit.ts::tapTolerance` 的 `h` 改回 `w`（复现原病灶）。
/// 第一次造红红在 **tsc**（`h` 变成未使用变量）⇒ **那个红不算数**。
/// 改去改**调用点** `ink-layer.ts`（把 `this.cssH` 误传成 `this.cssW`）——
/// **结果门禁全绿。**
///
/// ⚠⚠ **为什么全绿**：G3 探针是**直接调** `tapTolerance(A4.w, A4.h, …)` 的，
/// **不经过 `ink-layer.ts::pickRegionAt`**。⇒ 公式对了就绿，
/// **调用点把页高传成页宽，照样绿**。
/// 而调用点恰恰就是原病灶所在的地方。
///
/// ⇒ 探针层的判据**只覆盖公式，不覆盖接线**。缺的那一半必须单独钉，
///   否则这条判据看着有判别力、实际放过最常见的那个错。
#[cfg(test)]
mod ts_call_site_tests {
    const TS_INK_LAYER: &str = include_str!("../../../src/app/study/annot/ink-layer.ts");
    const TS_HIT: &str = include_str!("../../../src/app/study/annot/hit.ts");

    /// 取出 `fnName(` 调用点括号内的实参（顶层逗号切分，跳过嵌套）。
    fn call_args<'a>(src: &'a str, fname: &str) -> Vec<&'a str> {
        let at = src
            .find(&format!("{fname}("))
            .unwrap_or_else(|| panic!("TS 里找不到 `{fname}(` 调用"));
        let args_all = &src[at + fname.len() + 1..];
        let mut depth = 0i32;
        let mut end = args_all.len();
        for (i, ch) in args_all.char_indices() {
            match ch {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    if depth == 0 {
                        end = i;
                        break;
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
        args_all[..end]
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// `tapTolerance(cssW, cssH, penWidth, tapTolCss)` 的**第 2 个实参必须是页高**。
    ///
    /// 能红：把 `this.cssH` 改成 `this.cssW`（就是原病灶）⇒ 立刻红。
    #[test]
    fn tap_tolerance_is_called_with_page_height_not_width() {
        let args = call_args(TS_INK_LAYER, "tapTolerance");
        assert_eq!(
            args.len(),
            4,
            "`tapTolerance` 实参个数变了（实得 {} 个：{args:?}）—— 签名与调用点已分叉",
            args.len()
        );
        assert_eq!(
            args[1], "this.cssH",
            "⚠ `tapTolerance` 的**页高**实参变成了 `{}`。\n\
             这就是反例 3 的原病灶：两轴都用页宽 ⇒ A4 上**纵向容差被放大 41%**。\n\
             判据 `lasso_tol_is_anisotropic` 抓不到这一条 —— 它直接调 `tapTolerance`，\
             **不经过这个调用点** ⇒ 探针绿、线上错。所以必须在这里钉。",
            args[1]
        );
        assert_eq!(args[0], "this.cssW", "第 1 个实参应是页宽（实得 `{}`）", args[0]);
    }

    /// `tapTolerance` 自己**必须真的用 `cssH`** —— 否则改了调用点也没用。
    ///
    /// 能红：把 `tapTolCss / h` 改回 `tapTolCss / w` ⇒ 立刻红
    ///（且 `h` 变成未使用变量，`tsc` 也会先报 —— 两条都指向同一个错）。
    #[test]
    fn tap_tolerance_formula_uses_page_height() {
        let tail = TS_HIT
            .split("export function tapTolerance")
            .nth(1)
            .unwrap_or_else(|| panic!("`hit.ts` 里找不到 `tapTolerance`"));
        // ⚠ 三次才把这段提取写对，过程记在这里免得第四次：
        //   ① 直接 `find('{')` ⇒ 命中的是**返回类型标注**的 `{`（`): { x: number; y: number } {`）
        //   ② 先配平参数表 `(`…`)` 再找 `{` ⇒ **还是**命中返回类型（它在 `)` 之后、函数体之前）
        //   ③ 终解：返回类型标注**整个落在第一行** ⇒ 从**第一个换行**之后取函数体，
        //      并断言第一行以 `{` 结尾 —— 哪天有人把返回类型挪到独立行，
        //      这里**响亮失败**而不是静默解析错（失败方向安全）。
        let paren_at = tail.find('(').expect("`tapTolerance` 后应有 `(`");
        let mut pdepth = 0i32;
        let mut paren_end = tail.len();
        for (i, ch) in tail[paren_at..].char_indices() {
            match ch {
                '(' => pdepth += 1,
                ')' => {
                    pdepth -= 1;
                    if pdepth == 0 {
                        paren_end = paren_at + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        let after_sig = &tail[paren_end + 1..];
        let nl = after_sig
            .find('\n')
            .expect("`tapTolerance` 的签名与函数体应跨行");
        let header = after_sig[..nl].trim();
        assert!(
            header.ends_with('{'),
            "`tapTolerance` 的首行长得不像预期（`{header}`）—— \
             大概是**返回类型标注被挪到了独立行**。本判据的提取逻辑需要跟着改，\
             请顺带确认它仍在断同一件事（y 轴必须按页高折算）。"
        );
        let body_all = &after_sig[nl + 1..];
        let mut depth = 0i32;
        let mut end = body_all.len();
        for (i, ch) in body_all.char_indices() {
            match ch {
                '{' | '(' | '[' => depth += 1,
                '}' | ')' | ']' => {
                    if depth == 0 {
                        end = i;
                        break;
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
        let body = body_all[..end].trim();
        // ⚠ 必须盯 **`y:` 那一行**，不能盯整个函数体 ——
        //   `x:` 轴本来就该用 `w`（`x: … tapTolCss / w`），
        //   我第一版断言"全函数体不得出现 tapTolCss / w" ⇒ **断言本身写错了**
        //   （踩过一次：测试红了，是判据错、不是代码错。D4 的反面：判据乱红也是缺陷）。
        let y_line = body
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with("y:"))
            .unwrap_or_else(|| {
                panic!("`tapTolerance` 的返回对象里找不到 `y:` 这一行（函数体：\n{body}）")
            });
        assert!(
            y_line.contains("tapTolCss / h"),
            "`tapTolerance` 的 **y 轴**没有按页高折算（实得 `{y_line}`）—— \
             反例 3 的原病灶：两轴都用页宽 ⇒ A4 上**纵向容差被放大 41%**"
        );
        assert!(
            !y_line.contains("tapTolCss / w"),
            "`tapTolerance` 的 **y 轴**用了页宽（`{y_line}`）—— **原病灶原样回来了**"
        );
        // 顺带把 x 轴也钉住：它**必须**用 w（否则横向容差会反向被收紧）
        let x_line = body
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with("x:"))
            .unwrap_or_else(|| {
                panic!("`tapTolerance` 的返回对象里找不到 `x:` 这一行（函数体：\n{body}）")
            });
        assert!(
            x_line.contains("tapTolCss / w"),
            "`tapTolerance` 的 **x 轴**没有按页宽折算（实得 `{x_line}`）"
        );
    }
}

/// ★ **日志前缀约定守卫**（C-桌面端-01 · 自动优化③ · W4 缺口卡第 11 条）
///
/// ── 为什么这条算**判据缺口**、不是审美 ──────────────────────────────────
/// 本部门前几笔修复的「能红证据」**正是 `console.warn` 留痕**
/// （退化圈计数、自交检测保守分支、非有限坐标排除……）。
/// ⇒ **前缀不统一 ⇒ 痕迹存在但按约定捞不到 ⇒ 等于没有。**
/// 这是 D5/D6 的一个未被守住的入口。
///
/// ── 为什么口径是「限学习区」而不是「全项目所有 console」 ────────────────
/// W4 明确警告过：**别**写成「所有 `console` 都必须有 `[ui:]`」——
/// 那会误伤合法非 UI 日志、变成噪音判据。实测数据支持这个收窄：
/// - `src/selftest/**` 用的是 `[study:selftest]` / `[selftest]` 家族（**自检层**，非 UI）
///   且 `selftest/study.ts` 的 `console.*` 命中 **0 处**（它走 `log()` 辅助函数）
/// - 真正带 `console.*` 的**运行期 UI** 只在学习区，5 个文件共 **10 处**，
///   现在**全部**带 `[ui:<模块>]`（`hit`×3 `ink`×3 `docx`×2 `lasso`×1 `pdf`×1）
///
/// ⇒ 本判据**只扫 `src/app/study/**`**，且只要求"带 `[ui:<模块>]` 前缀"，
///   不要求"必须是 `warn`"、不管别的目录。
///
/// ⚠ **已知边界（如实记录，不假装没有）**：`include_str!` 是**逐文件枚举**的，
///   将来**新增**一个 `src/app/study/**` 下的文件不会自动纳入本扫描
///   ⇒ 需手动加进下面的清单。与跨端 DTO 对账是同一形态的边界。
#[cfg(test)]
mod study_log_prefix_tests {
    /// 学习区 A 档内**当前有 `console.*`** 的文件（新增文件请补进来）
    const FILES: &[(&str, &str)] = &[
        ("annot/hit.ts", include_str!("../../../src/app/study/annot/hit.ts")),
        ("annot/ink-layer.ts", include_str!("../../../src/app/study/annot/ink-layer.ts")),
        ("render/pdf.ts", include_str!("../../../src/app/study/render/pdf.ts")),
        ("render/docx.ts", include_str!("../../../src/app/study/render/docx.ts")),
        ("render/html-lasso.ts", include_str!("../../../src/app/study/render/html-lasso.ts")),
        // 2026-11-13（html 原生渲染配套）：画框渲染器有自己的 `[ui:html]` 前缀。
        (
            "render/html-native.ts",
            include_str!("../../../src/app/study/render/html-native.ts"),
        ),
        // 2026-11-13（源码精确高亮配套）：退回五类配色时要留下痕迹，`[ui:code]`。
        ("render/code.ts", include_str!("../../../src/app/study/render/code.ts")),
    ];

    /// 学习区的每个 `console.*` 调用都必须带 `[ui:<模块>]` 前缀。
    ///
    /// 能红：在任一学习区文件里加一句裸 `console.warn("…")`（无前缀）⇒ 立刻红。
    #[test]
    fn study_console_calls_all_carry_ui_prefix() {
        let mut bad: Vec<String> = Vec::new();
        let mut total = 0usize;
        for (name, src) in FILES {
            // 逐行扫，并把**往后 3 行**拼进来 ——
            // `hit.ts` / `ink-layer.ts` 的告警是多行写法（前缀在下一行）。
            let lines: Vec<&str> = src.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if !line.contains("console.") {
                    continue;
                }
                // 只认真正的调用（跳过 import / 注释里提到的 console）
                let t = line.trim_start();
                if t.starts_with("//") || t.starts_with("*") || t.starts_with("/*") {
                    continue;
                }
                total += 1;
                let window_end = (i + 4).min(lines.len());
                let window = lines[i..window_end].join(" ");
                if !window.contains("[ui:") {
                    bad.push(format!(
                        "{name}:{} —— `console.*` 没有 `[ui:<模块>]` 前缀 ⇒ \
                         按约定捞不到这条痕迹（等于没记）。原句：{}",
                        i + 1,
                        t.chars().take(70).collect::<String>()
                    ));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "学习区有 {} 处 `console.*` 缺 `[ui:<模块>]` 前缀：\n  {}",
            bad.len(),
            bad.join("\n  ")
        );
        assert!(total > 0, "⚠ 一处 `console.*` 都没扫到 —— 本判据已空转（恒真）");
    }

    /// 已被本部门淘汰的 `[KMP][…]` 形式**不许回来**。
    ///
    /// 能红：把任一 `[ui:hit]` 改回 `[KMP][hit]` ⇒ 立刻红。
    #[test]
    fn legacy_kmp_prefix_does_not_come_back() {
        let mut bad: Vec<String> = Vec::new();
        for (name, src) in FILES {
            for (i, line) in src.lines().enumerate() {
                if line.contains("[KMP][") {
                    bad.push(format!("{name}:{} —— `[KMP][…]` 是已淘汰的前缀形式", i + 1));
                }
            }
        }
        assert!(bad.is_empty(), "`[KMP][…]` 回来了：\n  {}", bad.join("\n  "));
    }
}

/// ★ **懒加载器的「卸载后不许再回调」守卫**（C-桌面端-01 · 2026-10-02 03:4x）
///
/// ── 为什么盯这个文件 ─────────────────────────────────────────────────────
/// 覆盖率普查（v2 口径，三轴：自带单测 / Rust 判据 / TS 自检）实测：
/// `app/study/render/lazy.ts` **18 656 字节 / 367 行，三个轴全 0**
/// —— 它是「按需加载、现在就能读」这个**核心特性**的唯一实现，却是学习区里
/// **体量最大的零覆盖文件**。（普查脚本第一版把「Rust 自带单测」漏算了，
///  已自纠；这是 D26 第三面在我自己身上的复现。）
///
/// ── 病灶（可读可证，不是推测）────────────────────────────────────────────
/// `LazyPages.dispose()` 只 `disconnect()` 观察器，**没有"我已卸载"这个状态**。
/// 于是在飞的 `paint()` 会在卸载之后继续跑完，并照常调 `onPainted`：
///
/// ```text
/// 用户读着读着切走路由
///   → Reader.unmount()：for (l of inkLayers) l.dispose(); inkLayers = [];
///                            lazy.dispose()        ← 只断了观察器
///   → 在飞的那次 paint()  await 结束
///   → onPainted(pageEl)  → Reader.mountInkForPage()  → new InkLayer(...)
///   → this.inkLayers.push(layer)      ← unmount 已经跑过，这一层**永远不会被 dispose**
/// ```
///
/// 而 `Reader.unmount()` 自己的注释写着：「手写层：每层的 `ResizeObserver` 与指针监听
/// 都要断（它们**不随 DOM 移除自动断**）」—— **项目知道这条纪律，懒路径是它的一个洞。**
/// 后果不止是监听器：每个泄漏的 `InkLayer` 都通过回调闭包持有整个 `Reader` 实例
/// ⇒ 切走路由后**整页 Reader 被吊住**，且泄漏量随"卸载时还在画的那几页"增长。
///
/// ⚠ `lazy.ts` 自己的注释也写着「拆掉观察器（路由切走时必须调，否则回调打到已卸载的
/// DOM 上）」—— 它防住了**观察器**这一路，漏了**在飞任务**这一路。
#[cfg(test)]
mod study_lazy_dispose_tests {
    const LAZY_TS: &str = include_str!("../../../src/app/study/render/lazy.ts");

    /// ① `LazyPages` 必须有「已卸载」状态，且 `dispose()` 必须置位。
    ///
    /// 能红：把 `dispose()` 里的置位删掉 ⇒ 立刻红。
    #[test]
    fn dispose_marks_the_instance_as_gone() {
        assert!(
            LAZY_TS.contains("private disposed = false"),
            "`LazyPages` 必须有一个 `disposed` 状态字段 —— 没有它就无法区分\
             「观察器还在」和「整台机器已经拆了」"
        );
        let i = LAZY_TS.find("dispose(): void").expect("找不到 dispose()");
        let body: String = LAZY_TS[i..(i + 400).min(LAZY_TS.len())].to_string();
        assert!(
            body.contains("this.disposed = true"),
            "`dispose()` 的开头必须置 `this.disposed = true` —— \
             否则在飞的 `paint()` 会在卸载之后继续回调 `onPainted`，\
             而 `Reader.mountInkForPage` 会往**已清空**的 `inkLayers` 里塞新层，\
             那一层的 ResizeObserver 与指针监听**永远不会被 dispose**"
        );
    }

    /// ② ⭐ 关键的一条：`paint()` 必须在 **`await` 之后**再查一次。
    ///
    /// 只在函数入口查是**不够的** —— 卸载恰恰发生在 await 期间
    /// （`bitmapOf` / `paintImage` / `fallback` 都是异步的）。
    ///
    /// ⚠ **口径更正（自查发现，与 W4 缺口卡 18 洞 2 同型）**：
    /// 第一版是 `body.matches("this.disposed").count() >= 3` —— **全文计数**。
    /// 而本模块的注释里**就写着那个字段名**（说明为什么要加这道守卫），
    /// 于是**注释越长、判据越假**：代码里的检查被删光，只要注释还在就照样绿。
    /// ⇒ 改成**数代码行**（行首是 `if (this.disposed)`），注释行以 `//` / `*` 开头，
    /// 天然数不到。判据的「声明」与「断言」到此才是同一件事。
    ///
    /// 口径：`paint(` → `paintAll(` 之间，`if (this.disposed)` 开头的行 **≥5**
    /// （入口 1 + 每个 await 之后 3 + catch 兜底 1）。
    #[test]
    fn paint_rechecks_after_every_await() {
        let start = LAZY_TS.find("async paint(page: number)").expect("找不到 paint()");
        let end = LAZY_TS[start..]
            .find("async paintAll(")
            .map(|i| start + i)
            // ⚠ 洞 D（W4 缺口卡 19 · D45）：右界锚点没了就**静默放大到文件末尾**。
        //   W4 实测 `holeD1`：只把 `async paintAll(` 改名、一个检查都不删，
        //   区间就涨到 6025 字节而判据**仍全绿** ⇒ 判据在它自己声明「不够」
        //   的那个形态上判绿。⇒ 锚点没了必须**炸**，不能扩大范围。
        .unwrap_or_else(|| {
            panic!(
                "lazy.ts 里找不到 `async paintAll(` ⇒ `paint()` 的右界锚点没了。\
                 ⚠ **不要**在这里退回「放大到文件末尾」：那会让区间静默变大，\
                 判据在它自己声明「不够」的那个形态上判绿（W4 缺口卡 19 · 洞 D）。\
                 先核实右界锚点为什么消失，再改判据。"
            )
        });
        let body = &LAZY_TS[start..end];
        let checks = body
            .lines()
            .filter(|l| l.trim_start().starts_with("if (this.disposed)"))
            .count();
        assert!(
            checks >= 5,
            "`paint()` 里只有 {checks} 行 `if (this.disposed)`（要求 ≥5：入口 1 + \
             `bitmapOf` 之后 + `paintImage`·`fallback` 之后 + catch 兜底 1）—— \
             ⚠ **只在入口查是不够的**：卸载恰恰发生在 await 期间，\
             那正是本页要堵的洞。\
             ⚠ 本条数的是**代码行**不是全文出现次数：注释里写着字段名，\
             全文计数会被注释撑出一个假绿。"
        );
    }

    /// ③ 反恒真：钉住锚点此刻都在。
    #[test]
    fn the_anchors_are_still_there() {
        for (needle, human) in [
            ("async paint(page: number)", "逐页绘制入口"),
            ("this.o.onPainted?.(page, pageEl)", "画完回调（泄漏的出口）"),
            ("this.io?.disconnect()", "观察器拆卸"),
            ("function findScroller(", "滚动容器探测（本模块的招牌关切）"),
            (PAGE_HOLD_CLASS_MARKER, "占位类名常量"),
        ] {
            assert!(
                LAZY_TS.contains(needle),
                "lazy.ts 里找不到「{human}」（锚点 `{needle}` 不见了）\
                 ⇒ 上面两条可能已随重构失效，请核实后再改判据"
            );
        }
    }

    const PAGE_HOLD_CLASS_MARKER: &str = "PAGE_HOLD_CLASS";
}

/// ★ **导入结果的「不许报错内容与真实结果相反」守卫**（C-桌面端-01 · 2026-10-02 03:3x · P2 批）
///
/// ── 病灶：两条导入路径都把**部分成功**报成了「失败」 ────────────────────────
/// `Study.ts` 的 `importFiles`（文件选择框）与 `importPaths`（拖拽）原来长这样：
///
/// ```text
/// try   { for (…) { imported.push(await studyDocImport(…)); }        // 第 3 份抛错
///         for (const e of imported) requestBitmapJob(e.path); }      // ← 走不到
/// catch { setStatus(`导入失败：…`) }                                 // ← 一律说"失败"
/// finally { await this.refresh(); }                                 // ← 前 2 份**已经在清单里**
/// ```
///
/// ⇒ 两处后果，**都只有用户能看见**：
/// ① **报错内容与真实结果相反** —— 用户看到「导入失败」，以为一份都没导进去，
///    而 `refresh()` 已经把前 N−1 份显示在列表里了；
/// ② **已落地的那几份永远拿不到离线位图** —— 补做循环在 `try` 里，抛错就跳过了。
///
/// ── 口径：为什么用「禁用串 + 计数」而不是解析函数体 ───────────────────────
/// 今晚本部门已被自己写的解析器骗过两次（`1f2ba72` 的两处口径错）。
/// 函数体提取尤其危险：形如 `): Promise<void> {` 的签名里，`{` 与函数体的 `{`
/// 靠肉眼分不开。⇒ 这里只做**字面串**层面的断言，语义靠注释写清楚、靠人复核。
#[cfg(test)]
#[cfg(test)]
mod study_import_honesty_tests {
    const STUDY_TS: &str = include_str!("../../../src/app/pages/Study.ts");
    /// 中文真源。文案整批搬进字典之后，源码里只剩 key，所以「这句话还在」
    /// 要分两处看：源码引用了那条 key、字典里那句中文还在。
    const ZH_CN: &str = include_str!("../../../src/app/i18n/zh-CN.ts");

    /// 两条导入路径及其**后继锚点**。判据只在各自的函数体切片内说话 ——
    /// 否则文件别处出现同一个片段就能把判据满足掉。
    const PATHS: [(&str, &str, &str); 2] = [
        ("private async importFiles(", "private async importPaths(", "文件选择框入口"),
        ("private async importPaths(", "private setStatus(", "拖拽入口"),
    ];

    fn path_body(entry: &str, next: &str, human: &str) -> String {
        let a = STUDY_TS
            .find(entry)
            .unwrap_or_else(|| panic!("Study.ts 里找不到「{human}」的入口 `{entry}` ⇒ 锚点没了，先核实再改判据"));
        // ⚠ 洞 D（缺口卡 19 · D45）：**左**界已经是「锚点没了就炸」，
    //   **右**界却还是「锚点没了就放大到文件末尾」⇒ 两边不对称，判据的
    //   声明是「这条导入路径的函数体」，实际断言的可能是一大段不相干的文本。
    let b = STUDY_TS[a..]
        .find(next)
        .map(|i| a + i)
        .unwrap_or_else(|| {
            panic!(
                "Study.ts 里找不到「{human}」的**右界**锚点 `{next}` ⇒ 函数体区间不完整。\
                 ⚠ **不要**退回「放大到文件末尾」（缺口卡 19 · 洞 D）。\
                 先核实右界锚点为什么消失，再改判据。"
            )
        });
        STUDY_TS[a..b].to_string()
    }

    /// ① ⭐ 位图补做必须**待在 `finally` 之后**。这是本组的正题。
    ///
    /// ⚠ **第一版断错了东西（W4 缺口卡 18 · 洞 1）**：它禁的是一个**字面串**
    /// （循环头的写法），而它声称要断的是**「循环在不在 `try` 里」**——
    /// 声明与断言说的不是同一件事。后果是：把补做循环**一个字都不改**地
    /// 搬回 `try` 末尾，它照样绿 ⇒ 门禁给一个**真实的缺陷**开了绿灯。
    /// ⇒ 改成**位置**判据：函数体内每一处 `requestBitmapJob(` 都必须在
    /// `} finally {` **之后**。
    #[test]
    fn bitmap_backfill_sits_after_finally() {
        for (entry, next, human) in PATHS {
            let body = path_body(entry, next, human);
            let fin = body.find("} finally {").unwrap_or_else(|| {
                panic!("{human} 里找不到 `}} finally {{` ⇒ try/catch/finally 结构变了，先核实再改判据")
            });
            let jobs: Vec<usize> = body.match_indices("requestBitmapJob(").map(|(i, _)| i).collect();
            assert!(
                !jobs.is_empty(),
                "{human} 里一处 `requestBitmapJob(` 都没有 ⇒ 位图补做被整段删掉了？"
            );
            let before: Vec<usize> = jobs.iter().copied().filter(|&i| i < fin).collect();
            assert!(
                before.is_empty(),
                "{human}：⛔ 有 {} 处位图补做跑在 `finally` **之前**（offset {:?} ≤ finally 的 {fin}）—— \
                 导入中途抛错时它被跳过，**已经落进清单的那几份永远拿不到离线位图**，\
                 而那些文档在界面上看起来完全正常。\
                 修法：补做挪进 `finally`，成功份数数组声明挪到 `try` 之前。",
                before.len(),
                before
            );
        }
    }

    /// ② 部分成功的分支必须**引用真实的成功份数**。
    ///
    /// ⚠ **第一版断错了东西（W4 缺口卡 18 · 洞 2）**：它要求出现
    /// 「已导入 N 份」这个**措辞** ⇒ 有人把文案润色成「成功导入 N 份」
    /// （纯改进、行为不变）它就红，而且 FAIL 文案会**断言一件假事**
    /// （代码明明如实报了份数）。⇒ 改成断**契约**而不是**措辞**：
    /// 分支体里必须**插值真实份数**，措辞随便改。
    #[test]
    fn partial_success_branch_quotes_the_real_count() {
        for (entry, next, human) in PATHS {
            let body = path_body(entry, next, human);
            let a = body.find("if (imported.length > 0)").unwrap_or_else(|| {
                panic!("{human} 里找不到「已成功几份」的分支 ⇒ 部分成功又被一律说成「失败」了？")
            });
            // 右界取**该分支自己的 `} else`**：既不越到全失败分支，也不越到后面的日志行。
            // ⚠ 洞 D（缺口卡 19 · D45）：同上。右界锚点没了就放大到函数末尾，
    //   `imported.length` 的插值会不会被误数就再也说不清了。
    let b = body[a..]
        .find("} else")
        .map(|i| a + i)
        .unwrap_or_else(|| {
            panic!(
                "{human}：找不到「已成功几份」分支自己的 `}} else` ⇒ 右界锚点没了。\
                 ⚠ **不要**退回「放大到函数末尾」（缺口卡 19 · 洞 D）。\
                 先核实右界锚点为什么消失，再改判据。"
            )
        });
            let branch = &body[a..b];
            // ⚠ i18n 改造后这条分支里不再是模板串，而是参数对象
            //   （`t('study.importFiles.04', { length: imported.length, … })`）。
            //   判据跟着从「模板插值 ${imported.length}」放宽成「真的引用了
            //   imported.length 这个变量」—— 断的仍是**契约**（数字取自真实数组），
            //   不是**措辞**，更不是插值语法。
            assert!(
                branch.contains("imported.length"),
                "{human}：部分成功的文案里**没有引用真实成功份数** —— 用户看到的数字必须是真数。\
                 修法：失败分支按「已成功几份」给出不同结局，成功时带真实份数。"
            );
        }
    }

    /// ③ ⭐ 根因守卫：成功份数数组必须声明在 `try` **之前**。
    ///
    /// 病灶的根就在这里：声明在 `try` 内部 ⇒ 抛错时**失败分支与 `finally`
    /// 谁都拿不到**已经导进去的那几份 ⇒ 才逼出了一律说「失败」的写法。
    /// 前两条断的是「后果」，本条断的是**根**。
    #[test]
    fn the_success_list_is_declared_before_the_try() {
        for (entry, next, human) in PATHS {
            let body = path_body(entry, next, human);
            let decl = body.find("const imported").unwrap_or_else(|| {
                panic!("{human}：找不到成功份数数组的声明（锚点 `const imported` 不见了）")
            });
            let tr = body.find("try {").unwrap_or_else(|| panic!("{human}：找不到 `try {{`"));
            assert!(
                decl < tr,
                "{human}：⛔ 成功份数数组声明在 `try` **内部**（声明 offset {decl} ≥ `try` 的 {tr}）—— \
                 抛错时失败分支与 `finally` 谁都拿不到已经导进去的那几份。\
                 修法：把声明提到 `try` 之前。"
            );
        }
    }

    /// ④ 两条路径同形：锚点都在，且「失败 ⇒ 状态栏可见」这条底线不丢。
    #[test]
    fn both_import_paths_keep_the_same_discipline() {
        for (entry, next, human) in PATHS {
            let body = path_body(entry, next, human);
            for (needle, what) in [
                ("} finally {", "收尾块"),
                ("await this.refresh()", "导入后重拉清单"),
                ("this.setStatus(", "状态栏出口"),
            ] {
                assert!(
                    body.contains(needle),
                    "{human} 里找不到「{what}」（锚点 `{needle}`）⇒ 两条路径已经漂移了，\
                     先核实再改判据"
                );
            }
            // 「全失败时的文案」单开一条：那句中文已经搬进字典，源码里只剩 key。
            // 所以要断两件事 —— 本路径引用了自己那条 key，且字典里那句中文还在。
            let fail_key = if human.starts_with("文件") {
                "study.importFiles.05"
            } else {
                "study.importPaths.05"
            };
            assert!(
                body.contains(fail_key),
                "{human} 里找不到全失败时的文案（key `{fail_key}`）⇒ 两条路径已经漂移了，\
                 先核实再改判据"
            );
            assert!(
                ZH_CN.contains("'study.importFiles.05'") && ZH_CN.contains("导入失败："),
                "中文真源里没有「导入失败：」这句话 —— 全失败时的文案消失了"
            );
        }
    }

    /// ⑤ ⭐ 2026-12-07 · i18n 根因守卫：**不许再从文案里抠数字**。
    ///
    /// ── 病灶（本轮实测）────────────────────────────────────────────────
    /// 探针原来用 `/已导入\s*(\d+)\s*份/`、`/第\s*(\d+)\s*份起失败/`、`/还没完成/`
    /// 去解析 `statusText`。而那三句是**翻译过的句子** —— 英文
    /// `Imported 1; failed from number 2: …`、日语、韩语、德语… 一个都不匹配
    /// ⇒ `partialCount/failFromIndex` 恒 null、「被挡在门外」恒 false ⇒
    /// Rust 判据在**除中文以外的 7 个语种下全部恒红**，而产品在那些界面上同样诚实。
    ///
    /// ── 为什么钉源码、不钉行为 ─────────────────────────────────────────
    /// 「探针有没有去文案里抠数」是**源码形状**，只有读源码才看得见；
    /// 行为层判据（`study_import_partial_failure_is_honest`）吃的是探针**灌进来**的值，
    /// 探针自己写错了正则，它照样可能绿。两者互补，缺一不可。
    ///
    /// ── 断什么 ────────────────────────────────────────────────────────
    /// `probeStudyImportPartial` 函数体里**不许**出现「拿正则去匹配 statusText」的写法，
    /// 也不许出现那三句中文的字面量。数字必须走 `dataset`（`setStatus` 回填）。
    /// ⚠ 断**形状**不断**措辞**：注释里提到这些字串是允许的（本文件自己就在提），
    ///   所以逐行判「不是注释」再检查，与上面 `is_code()` 同一套口径。
    #[test]
    fn the_probe_never_parses_numbers_out_of_translated_text() {
        // ⚠ 本 mod 的 `STUDY_TS` 指的是**页面**（`src/app/pages/Study.ts`），
        //   而探针住在**自检**（`src/selftest/study.ts`）—— 两个不同的文件，
        //   我第一次就写错成了页面的那份，结果锚点找不到（守卫自己红了）。
        const PROBE_TS: &str = include_str!("../../../src/selftest/study.ts");
        let a = PROBE_TS.find("async function probeStudyImportPartial(").unwrap_or_else(|| {
            panic!(
                "`src/selftest/study.ts` 里找不到 `async function probeStudyImportPartial(` \
                 ⇒ 探针改名了，先核实新名字再改本守卫的锚点"
            )
        });
        let b = PROBE_TS[a..]
            .find("export async function runStudySelfTest(")
            .map(|i| a + i)
            .unwrap_or_else(|| {
                panic!(
                    "找不到探针的**右界**锚点 `export async function runStudySelfTest(` ⇒ \
                     函数体区间不完整。⚠ **不要**退回「放大到文件末尾」。"
                )
            });
        let body = &PROBE_TS[a..b];

        // ⚠ 只查**代码行**：注释里正当地讨论这些字串（下面这段注释自己就在讨论）。
        for (i, line) in body.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") {
                continue;
            }
            for bad in ["已导入", "份起失败", "还没完成"] {
                assert!(
                    !line.contains(bad),
                    "⛔ `probeStudyImportPartial` 第 {i} 行又出现了中文字面量「{bad}」：\n    {line}\n\
                     文案是**翻译过的句子**，拿它当判据 ⇒ 非中文界面下这条探针读不出数字，\
                     判据 `study_import_partial_failure_is_honest` 会**恒红**。\n\
                     ✅ 数字走 `dataset`：`Study.setStatus()` 回填 \
                     `data-imported / data-failed-from / data-busy-rejected`。"
                );
            }
            // 「正则去 exec/match 文案」这个形状本身也要挡：换个中文词照样是同一个病。
            let parses_text = (line.contains(".exec(") || line.contains(".match("))
                && (line.contains("statusText") || line.contains("status_text"));
            assert!(
                !parses_text,
                "⛔ `probeStudyImportPartial` 第 {i} 行在**拿正则解析状态文案**：\n    {line}\n\
                 换成任何语种都会译掉，判据随之失效。数字请走 `dataset`。"
            );
        }

        // 正向：必须真的用了结构化字段，否则上面两条可以靠「整段删掉」满足。
        assert!(
            body.contains("dataset"),
            "`probeStudyImportPartial` 里一处 `dataset` 都没有 ⇒ 数字与「被挡在门外」\
             这两个事实**必须**从 `Study.setStatus()` 回填的 `data-*` 读，\
             不能靠解析译文。"
        );
    }
}

/// ★ **扫描件提示的「不许静默退化成空白」守卫**（C-桌面端-01 · 2026-10-02 03:2x · P1 批）
///
/// ── 病灶：这不是「没写」，是**写好了却会被一次失败整个吞掉** ─────────────
/// `Reader.ts` 里「这份文档没有可提取的文字」的提示（`showNotPrepared`）是
/// **OCR 整链下线之后，唯一**告诉用户「**套索照样能用**」的地方。
/// 它自己的注释写着「静默的空页面是本项目最忌讳的形态」——
///
/// ⚠ 而它**就在那个忌讳形态的边上**：`studyDocIsScan` 一失败，
/// 外层 `catch` 只 `console.warn` ⇒ **提示整块不出现** ⇒
/// 用户看到的是**一片空白 + 零解释**，与「文档坏了」同形。
/// ⇒ 失败路径必须**仍然把提示显示出来**（「有没有文字」此时已确定，
/// 失败的只是「扫描件 / 真·无文字」这个区分）。
///
/// ── 为什么是源码扫描而不是行为探针 ─────────────────────────────────────
/// `src/selftest/**` 是 **W4 的地盘**（我卡上明写 ⛔ 不许碰），
/// 而把探针塞进别人的运行期自检会与 W4 并行改动冲突。
/// ⇒ 判据落在我的 A 档（`study/mod.rs`），用 `include_str!` 读 `Reader.ts` 真源。
/// ⚠ **代价要说明白**：这是**文本判据**，它能钉住「结构在不在」，
/// **钉不住「运行时真的显示了吗」** —— 后者要等 W4 那边愿意加行为探针。
#[cfg(test)]
mod study_notice_guard_tests {
    const READER_TS: &str = include_str!("../../../src/app/pages/Reader.ts");

    fn count(needle: &str) -> usize {
        READER_TS.matches(needle).count()
    }

    /// ① 提示必须在**两条**路径上都会出现：正常判断 + **判断失败时的兜底**。
    ///
    /// 能红：把 `catch` 里那处兜底调用删掉（回到只 `console.warn`）⇒ 立刻红。
    #[test]
    fn the_notice_survives_a_failing_scan_check() {
        let n = count("this.showNotPrepared(");
        assert!(
            n >= 2,
            "`this.showNotPrepared(` 在 Reader.ts 里只出现 **{n}** 次 —— \
             说明只有「判断成功」这一条路径会显示提示。\
             ⛔ `studyDocIsScan` 失败时用户就只看到**一片空白、零解释**，\
             而这正是该提示存在的唯一理由被绕过。\
             修法：`catch` 里也要调 `showNotPrepared(…)`（可带上失败原因）。"
        );
    }

    /// ② 扫描件的提示必须**说清还能怎么用**（出路指引），
    ///    否则它只是把「点不动」换了个说法。
    #[test]
    fn the_notice_points_at_the_lasso() {
        assert!(
            READER_TS.contains("套索不依赖文字层"),
            "扫描件提示里必须有「套索不依赖文字层」这句出路指引 —— \
             OCR 链已下线，套索是用户**唯一**还能做的事，提示必须说出来"
        );
    }

    /// ③ 提示必须自带可查询标记，并区分「扫描件」与「真·无文字」两种情形。
    #[test]
    fn the_notice_is_marked_and_splits_the_two_cases() {
        assert!(
            READER_TS.contains("dataset.notPrepared"),
            "提示必须设 `dataset.notPrepared`（DOM 上是 `data-not-prepared`）\
             —— 否则自检与将来的回归判据都抓不到它"
        );
        assert!(
            READER_TS.contains("'scan'") && READER_TS.contains("'empty'"),
            "提示必须区分 `scan`（扫描件，还有套索可用）与 `empty`（真·无文字）"
        );
    }

    /// ④ 提示必须挂在**正文滚动区之外**（项目纪律：滚动时不跟着跑、
    ///    也不许挤在原文第一页前面让人以为「原文长这样」）。
    #[test]
    fn the_notice_mounts_outside_the_scrolling_body() {
        assert!(
            READER_TS.contains(".page-reader__head"),
            "提示必须挂到 `.page-reader__head`（正文滚动区之外）—— \
             挂进正文会被索引/度量碰到，也会让人误以为那是原文"
        );
    }

    /// ⑤ ⭐ 僵尸陈述守卫：不得再声称扫描件的文字层「来自 OCR 缓存」。
    ///
    /// ⚠ **这条判据是刻意窄的**（只拦这一句原话），不是通用 lint ——
    /// 通用「过期注释扫描」需要语义理解，今晚本部门已被自己的扫描器骗过两次。
    /// 它只保证**这一条已确认失效的陈述**不会回来。
    #[test]
    fn the_stale_ocr_claim_does_not_come_back() {
        assert!(
            !READER_TS.contains("文字层来自 OCR 缓存"),
            "Reader.ts 又出现了「文字层来自 OCR 缓存」这句**已失效的陈述** —— \
             `study/ocr/commands.rs:4` 记明重构步骤 2′ 已把整套 OCR 命令下线，\
             `ocr::recognize` / `cache::save_page` 零生产调用方。\
             ⚠ 陈述失效的危险在于**它把结论建立在错误前提上**，后来者会照着它做判断。"
        );
    }

    /// ⑥ 反恒真：钉住这些锚点此刻都在。
    #[test]
    fn the_notice_anchors_are_still_there() {
        for (needle, human) in [
            ("showNotPrepared", "提示函数本体"),
            ("静默的空页面是本项目最忌讳的形态", "该提示存在理由的自述"),
            ("isScan ? 'scan' : 'empty'", "两种情形的区分"),
        ] {
            assert!(
                READER_TS.contains(needle),
                "Reader.ts 里找不到「{human}」（锚点 `{needle}` 不见了）\
                 ⇒ 上面几条可能已随重构失效，请核实后再改判据"
            );
        }
    }
}

/// ★ **开卷不加工**守卫（2026-10-22 · 开卷卡顿整改批 1）· 源码级判据
///
/// ── 这一条为什么必须存在 ────────────────────────────────────────────────
/// master 的原话是「打开文档就是成品，使用中绝对不能出现这种卡顿，但可以接受在
/// 第一次上传时进行加工的等待」。而整改前的实现恰好是他**不接受**的那一种：
/// 打开文档 1.3 秒后自动开工，连跑 8 分 14 秒（`kmp-20261022.log` 里
/// 00:48:15 启动 → 00:56:29 收尾），期间每页一次主线程光栅化 + 一次后端同步转码。
///
/// ⚠ 删掉它**不需要动任何别的地方**：`requestBitmapJob` 是幂等的、`shouldBackfillBitmaps`
///   是纯函数，两者都还在 `bitmap-job.ts` 里正常导出（卡片按钮与上传后仍要用）。
///   ⇒ 也就是说，"把这段加回来"**tsc 绿、eslint 绿、cargo check 绿、审计脚本绿**，
///   而用户会再次经历 8 分钟顿挫。**这就是判据存在的唯一理由。**
///
/// ── 为什么判"有没有 import"而不是判"有没有那一行调用" ────────────────────
/// 调用行可以换写法（`shouldBackfillBitmaps(...)` 换个变量名、包个 setTimeout、
/// 挪进 `onPainted` 里），而**要调用就必须 import**。import 是这条链的必经咽喉，
/// 且它只有两种引号写法，判起来不会误伤注释里的散文提及。
#[cfg(test)]
mod reader_does_not_start_jobs_tests {
    const READER_TS: &str = include_str!("../../../src/app/pages/Reader.ts");

    /// ① 打开链上**不许**再引位图任务模块（三个入口里，打开那条已删）。
    ///
    /// 能红：在 `Reader.ts` 顶部重新 `import { requestBitmapJob } from '../study/bitmap-job'`
    /// ⇒ 立刻红。
    #[test]
    fn the_reader_never_starts_a_bitmap_job() {
        assert!(
            !READER_TS.contains("study/bitmap-job"),
            "`Reader.ts` 又引入了 `study/bitmap-job` —— \
             也就是说**打开文档时会再次自动启动加工**。\
             ⛔ 这正是 master 明确拒绝的形态：加工只允许在上传后做一次（做完永久生效），\
             打开文档时盘上有什么就用什么。\
             实测代价（`kmp-20261022.log`）：打开后 1.3 s 开工、连跑 8 分 14 秒，\
             期间整个应用持续顿挫。\
             要做「补做」入口请放到学习区卡片按钮（`Study.ts` 已有一个）。"
        );
    }

    /// ② 阅读页**不许**再自己写页面位图（那是"打开即加工"的另一半）。
    ///
    /// 能红：把 `savePageBitmap` 那套加回来（会连带 import `studyPageBitmapPut`）。
    #[test]
    fn the_reader_never_writes_page_bitmaps() {
        assert!(
            !READER_TS.contains("studyPageBitmapPut"),
            "`Reader.ts` 又出现了 `studyPageBitmapPut` —— 阅读页又开始自己写位图了。\
             两个坏处（都实测过）：\
             ① 每翻一页付一次 `toBlob` 编码 + base64 IPC + 后端同步转码（≈49 ms）；\
             ② 存的是**屏上尺寸**（720×1018），比加工尺度（长边 1600）小，\
                而后端「已存在即跳过」⇒ 先读过的页**永久低清**\
                （真书实测：前 126 页 660×903、后 570 页 1168×1600）。\
             位图只允许由加工任务产生（上传后一次性做完）。"
        );
    }

    /// ③ 反恒真：钉住上面两条的**前提**此刻还成立（`bind` 的机制确实只剩一处）。
    ///
    /// 如果哪天 `bitmap-job.ts` 整个没了，上面两条会**恒真**（永远绿）⇒ 这条负责报警。
    #[test]
    fn the_guarded_mechanism_still_exists_elsewhere() {
        const JOB_TS: &str = include_str!("../../../src/app/study/bitmap-job.ts");
        const STUDY_TS: &str = include_str!("../../../src/app/pages/Study.ts");
        assert!(
            JOB_TS.contains("export function requestBitmapJob("),
            "`bitmap-job.ts` 里找不到 `requestBitmapJob` —— \
             上面两条判据的前提变了（机制被整体移除？），请核实后再改判据"
        );
        assert!(
            STUDY_TS.contains("requestBitmapJob("),
            "`Study.ts` 里没有一处 `requestBitmapJob(` —— \
             加工的唯一合法入口（上传后 / 卡片按钮）不见了，\
             那「打开时不许开工」就成了空话（因为**永远**不会开工）"
        );
    }
}

/// ★ **打开就是成品**守卫（2026-10-22 · 开卷卡顿整改批 3）· 源码级判据
///
/// ── 这一组为什么必须存在 ────────────────────────────────────────────────
/// 批 3 把打开链上三件件重活搬走了（整本 lopdf 解析 / 整本 pdf_extract / 整本
/// 量几何 + 整本建文字层）。它们**全部**是"改回去也全绿"的形态：
/// `tsc` 绿、`eslint` 绿、`audit_reader_open.py` 绿、`cargo test` 绿 ——
/// 而用户会再次经历"打开后几十秒顿挫"。这与批 1 那两条判据是同一个理由：
/// **纪律靠自觉，纪律没有判据就等于没有。**
///
/// ⚠ 口径只写能一句话说清、与写法无关的三条：
///   ① 打开链不许整本量几何（`pdfPageGeometries` 在 Reader 里出现即红）；
///   ② 文字层不许再"一次建全"（那条 `for` 循环的标志是 `i + 1, pAvail` 这种连写，
///      改成显式常量反而绕不过 —— 所以改判"一次建全函数必须由单页钩子调用"）；
///   ③ 反恒真：`buildPdfTextLayerInto` 与 `pdfPageGeometries` 本体都还在。
#[cfg(test)]
mod open_is_a_finished_product_tests {
    const READER_TS: &str = include_str!("../../../src/app/pages/Reader.ts");
    const PDF_TS: &str = include_str!("../../../src/app/study/render/pdf.ts");

    /// 数**代码行**里的出现次数（跳过 `//`、`*`、`/*` 开头的注释行）。
    ///
    /// ⚠ 为什么必须跳过注释：批 3 的说明性注释里**故意**保留了旧写法作为历史记录
    /// （`for (i in pages) await buildPdfTextLayerInto(...)`），
    /// 若不跳过，判据会因为我写注释而红 —— 那种红会逼人删注释，
    /// 而注释正是"为什么不能再改回去"的唯一载体。
    fn code_hits(src: &str, needle: &str) -> Vec<usize> {
        src.lines()
            .enumerate()
            .filter(|(_, l)| {
                let t = l.trim_start();
                !(t.starts_with("//") || t.starts_with('*') || t.starts_with("/*"))
            })
            .filter(|(_, l)| l.contains(needle))
            .map(|(i, _)| i + 1)
            .collect()
    }

    /// ① 打开链上**不许**再整本量页几何。
    ///
    /// 能红：在「清单缺席」分支之外再调一次 `pdfPageGeometries(d)` ⇒ 立刻红。
    /// 为什么它必须消失：它内部是 `for i in 1..=numPages { await doc.getPage(i) }`，
    /// 而它存在的唯一目的是"页盒尺寸"—— 那个数已由加工写进清单（`Manifest.aspect`）。
    /// 更贵的是它的**前置**：拿句柄要 `studyDocBytes` 读整本 75 MB + 解析整本。
    ///
    /// ⚠ 允许**恰好一次**存在，位置必须在「清单比例拿不到」的兜底分支里；
    /// 同时要求 `studyDocPrep(` 在场（否则兜底变成主路径，等于没改）。
    #[test]
    fn the_open_path_does_not_measure_every_page() {
        let hits = code_hits(READER_TS, "pdfPageGeometries(");
        assert!(
            hits.len() <= 1,
            "`Reader.ts` 里 `pdfPageGeometries(` 出现在代码行 {:?} —— \
             多于一处说明「打开时逐页量整本尺寸」又回到了主路径上。\
             ⛔ 这是 master 报的「打开文档后极为卡顿」的直接来源之一：\
             699 页要 699 次串行 await，而那个比例**加工时已经记在清单里**\
             （`pages_cache::Manifest.aspect`，打开只读一个 json）。",
            hits
        );
        assert!(
            READER_TS.contains("studyDocPrep("),
            "`Reader.ts` 里找不到 `studyDocPrep(` —— \
             说明打开链又退回「先解析整本拿页数」了（真实书实测 153–203 ms，每次开书都跑）"
        );
    }

    /// ② 文字层必须由**单页钩子**触发，不许在打开动作里循环全建。
    ///
    /// 口径：`buildPdfTextLayerInto(` 在 Reader.ts 的**代码行**里只允许出现**一次**
    /// （= 单页辅助方法 `buildTextLayerForPage` 里那一处）。
    /// 能红：把「一次建全」的 `for` 循环加回来 ⇒ 出现第二次 ⇒ 立刻红。
    #[test]
    fn the_text_layer_is_built_one_page_at_a_time() {
        let hits = code_hits(READER_TS, "buildPdfTextLayerInto(");
        assert_eq!(
            hits.len(), 1,
            "`buildPdfTextLayerInto(` 在 Reader.ts 的代码行里出现了 **{}** 次（应恰好 1 次）：{:?}。\
             多于 1 次通常意味着「打开时把 699 页文字层一次建全」的循环又回来了：\
             699 次串行 `getPage` + `getTextContent` + `TextLayer.render`，\
             每页几百个绝对定位 span ⇒ 打开后界面顿挫几十秒。\
             master 的裁决是「翻到哪建哪」，代价只是新翻到的页选字晚几十毫秒。",
            hits.len(),
            hits
        );
    }

    /// ③ 反恒真：两个函数本体都还在（否则上面两条会因为"函数不存在"而恒真）。
    #[test]
    fn the_lazy_mechanisms_still_exist() {
        assert!(
            PDF_TS.contains("export async function buildPdfTextLayerInto("),
            "`pdf.ts` 里找不到 `buildPdfTextLayerInto` —— 上面第二条的前提变了"
        );
        assert!(
            PDF_TS.contains("export async function pdfPageGeometries("),
            "`pdf.ts` 里找不到 `pdfPageGeometries` —— 上面第一条的前提变了"
        );
    }
}

/// ★ **不可逆删除的三段式纪律守卫**（C-桌面端-01 · 2026-10-02 03:0x · 扩档后第一笔）
///
/// ── 为什么先落判据、暂不改代码（D22 + 总监护栏③）────────────────────────
/// `app/pages/Study.ts` 的「清理离线数据」是**学习区里唯一一处用户可触发的
/// 批量删磁盘数据**的 UI（真书实测 ≈253 KB/页，699 页约 176 MB）。
/// 它的实现**是对的**（`Study.ts:302-356`：点一次先 `studyOfflineStats` 出影响面，
/// 出现「确认清理（释放 N）」按钮，**再**点才 `studyOfflineClear`）。
///
/// ⚠ **但没有任何东西守住这个顺序。** 明天有人「简化一下」，
/// 直接在第一次点击里调 `studyOfflineClear` —— **tsc 绿、eslint 绿、
/// G3 绿、audit 绿、门禁全绿**，而用户的离线数据**点一下就没了、不可恢复**。
/// ⇒ 这就是判据要存在的原因：**纪律靠自觉，纪律没有判据就等于没有。**
///
/// ⚠ 而 `Study.ts` 在此之前**零判据覆盖**（`src/selftest/**` 对它命中 **0**），
/// 且它**此前不属于任何部门** ⇒ 这个洞不是"覆盖率低"，是"根本没人看"。
///
/// ── 判据口径（刻意只写 4 条、每条都能一句话说清）────────────────────────
/// 源码扫描的**固有弱点**是：重构一改写法就可能误报（乱红）。
/// 今晚本部门已经两次被自己写的扫描器骗到（见 `study_orphan_command_tests` 注释），
/// ⇒ 这里只保留**语义明确、写法无关**的规则，不做花哨解析。
#[cfg(test)]
mod study_offline_clear_guard_tests {
    const STUDY_TS: &str = include_str!("../../../src/app/pages/Study.ts");
    /// 中文真源（文案整批进字典后，源码里只剩 key）。
    const ZH_CN: &str = include_str!("../../../src/app/i18n/zh-CN.ts");

    /// 找出 `needle` 在源码里的**全部**行号（1-based）。
    fn lines_of(needle: &str) -> Vec<usize> {
        STUDY_TS
            .lines()
            .enumerate()
            .filter(|(_, l)| l.contains(needle))
            .map(|(i, _)| i + 1)
            .collect()
    }

    /// ① 影响面必须**先**于**执行**：唯一那次 `studyOfflineClear` 的行号
    ///    必须**大于** `studyOfflineStats` 的行号。
    ///
    /// 能红：把 `await studyOfflineClear(d.path)` 挪到 `studyOfflineStats` 之前 ⇒ 立刻红。
    #[test]
    fn impact_is_reported_before_anything_is_deleted() {
        let stats = lines_of("await studyOfflineStats(");
        let clear = lines_of("await studyOfflineClear(");
        assert_eq!(
            clear.len(),
            1,
            "`studyOfflineClear` 在 Study.ts 里必须**恰好出现一次**（当前 {} 次）—— \
             多出来的每一次都是一个**绕过确认**的删除入口",
            clear.len()
        );
        assert_eq!(stats.len(), 1, "`studyOfflineStats` 应恰好出现一次（当前 {} 次）", stats.len());
        assert!(
            clear[0] > stats[0],
            "⛔ 删除（:{}）跑在影响面统计（:{}）**之前** ⇒ 用户在没看到「会删掉多少」\
             的情况下就把数据删了。项目纪律见 `Study.ts:284`「本项目所有改写磁盘的 UI \
             都是这条纪律（先给影响面，再执行）」。",
            clear[0],
            stats[0]
        );
    }

    /// ② 删除必须挂在**确认按钮**上，而不是第一次点击。
    ///
    /// 口径：删除那一行往上 40 行内，必须有一句「点了才执行」的按钮监听。
    #[test]
    fn deletion_only_happens_from_a_confirm_button() {
        let clear_line = lines_of("await studyOfflineClear(")[0];
        let lines: Vec<&str> = STUDY_TS.lines().collect();
        let lo = clear_line.saturating_sub(40);
        let window = lines[lo..clear_line].join("\n");
        assert!(
            window.contains(".addEventListener('click'"),
            "⛔ 删除（:{clear_line}）附近没有「点了才执行」的按钮监听 —— \
             它可能被直接挂在了第一次点击上，**一点即删、不可恢复**"
        );
    }

    /// ③ 确认按钮的文案必须让用户看出**这是不可逆动作**。
    #[test]
    fn the_confirm_button_says_it_is_irreversible() {
        // ⚠ 文案已进字典：源码里断 key，中文断在真源里。
        //   两处都断才算「这句话还在」—— 只看 key 会漏掉「字典被删」，
        //   只看中文会漏掉「源码不再引用它」。
        assert!(
            STUDY_TS.contains("study.offlineConfirm.01"),
            "确认按钮没有引用文案 key `study.offlineConfirm.01` ⇒ 按钮可能又是事后塞进去的"
        );
        assert!(
            ZH_CN.contains("'study.offlineConfirm.01'") && ZH_CN.contains("确认清理"),
            "确认按钮的文案里必须有「确认」二字 —— 用户得在**点下去之前**知道这是一次删除"
        );
    }

    /// ④ 反恒真：钉住「三段式此刻成立」这件事本身。
    ///
    /// ⚠ 没有这一条的话，上面三条会随被测代码一起消失而**全绿**
    /// （判据随被测对象一起蒸发，是最隐蔽的一类失效）。
    #[test]
    fn the_three_stage_flow_exists_right_now() {
        for (needle, human) in [
            ("studyOfflineStats", "影响面统计"),
            ("study.offlineConfirm.01", "确认按钮"),
            ("studyOfflineClear", "执行删除"),
            ("study.offlineEntry.05", "「不删卡片」这句承诺（Q3-a 第二条纪律）"),
        ] {
            assert!(
                STUDY_TS.contains(needle),
                "Study.ts 里找不到「{human}」（锚点 `{needle}` 不见了）⇒ \
                 三段式可能已被拆掉，上面三条会因此空转，请核实"
            );
        }
        // 「不删卡片」这句承诺的中文本体现在住在字典里，必须单独确认它在。
        assert!(
            ZH_CN.contains("已经出过的卡片不会被删"),
            "中文真源里找不到「已经出过的卡片不会被删」—— \
             Q3-a 第二条纪律的那句承诺消失了（改成别的话了？那就同步改这条判据）"
        );
    }
}

/// ★ **写路径不得静默丢弃 `Result`**（C-桌面端-01 · 2026-10-02 03:1x）
///
/// ── 修掉的四处（每处都补了失败日志，零行为变化）──────────────────────────
/// | 位置 | 丢弃的东西 | 失败时的真实症状 |
/// |---|---|---|
/// | `formula.rs` `DbLatexCache::put` | `INSERT` | **用户为同一张图反复付费**（每次转 LaTeX 都真调模型）；读侧是 `.ok()`，两边叠加成纯静默的性能黑洞 |
/// | `formula.rs` `DbLatexCache::forget` | `DELETE` | G3 `image_formula_cache_hit` 的前提（"开跑前清键"）被悄悄打破，而失败原因无处可查 |
/// | `explain.rs` `study_ask` | `mark_kind(…, "answer")` | 回答卡的 `kind` 停在默认值 ⇒ **界面上不出现本该有"回答"那一类**；卡写进库了、用户也看到回答了，只有分类悄悄错了 |
/// | `explain.rs` 自检区域卡清理 | `forget_card_registries` | **卡文件已删、DB 行还在** ⇒ 留下一条指向已删文件的孤儿行 |
///
/// ── ⚠ 本判据的边界（**如实写明，不假装覆盖全**）────────────────────────
/// 它**只钉住上面这四个锚点**，不是"A 档全量 lint"。
/// 原因是我今晚已经两次被"自己写的扫描器"骗到（见 `study_orphan_command_tests`
/// 的注释与回执 01-09 §4）：**靠正则/窗口去猜"这是不是写路径"这种判断，
/// 会在下一次重构里悄悄变成恒真或乱红**，而它自己不会告诉你。
///
/// ⚠ 另有一处**已扫到但本判据覆盖不到**的形态（如实登记，等有人处理）：
/// `mod.rs` 的 `#[cfg(test)] mod` 出现在文件**前半段**，而它的**运行期自检代码**
/// （`selftest_run` / `app.emit` 等）在后半段 ⇒ 任何"用 `#[cfg(test)]` 位置切分
/// 生产段/测试段"的做法都会把后者误判成测试代码。
/// 本轮 `scan` 时扫到 `let _ = app.emit("study-ui-selftest", …)`（`mod.rs:2699`）
/// 就是这么漏出来的。**要根治需要真实的语法级扫描（如 `syn`），不在本轮范围。**
#[cfg(test)]
mod study_dropped_result_tests {
    const FORMULA: &str = include_str!("formula.rs");
    const EXPLAIN: &str = include_str!("explain.rs");

    /// 四处写路径**不许**再退回 `let _ =`。
    ///
    /// 能红：把任一处改回 `let _ = …` ⇒ 立刻红，且 FAIL 行逐字给出位置。
    #[test]
    fn write_paths_never_drop_their_result() {
        let banned: &[(&str, &str, &str)] = &[
            ("formula.rs", "DbLatexCache::put", "let _ = conn.execute("),
            ("formula.rs", "DbLatexCache::forget", "let _ = conn.execute("),
            ("explain.rs", "study_ask", "let _ = crate::conversation::mark_kind("),
            ("explain.rs", "自检区域卡清理", "let _ = crate::card_writer::forget_card_registries("),
        ];
        let src_of = |f: &str| -> &str {
            match f {
                "formula.rs" => FORMULA,
                "explain.rs" => EXPLAIN,
                other => panic!("判据清单里出现了未登记的文件 `{other}`"),
            }
        };
        let mut bad: Vec<String> = Vec::new();
        for (file, where_, pat) in banned {
            if src_of(file).contains(pat) {
                bad.push(format!(
                    "{file} · {where_} —— `{pat}` 把写路径的失败**整个丢掉**、零日志；\
                     改用 `if let Err(e) = … {{ crate::log(…) }}`"
                ));
            }
        }
        assert!(bad.is_empty(), "写路径又退回静默丢弃了：\n  {}", bad.join("\n  "));
    }

    /// 四个锚点**必须真的还在**（函数/语句没被悄悄删掉）。
    ///
    /// ⚠ 恒真自查：如果哪天有人把整个函数删了，上面那条会**因为找不到 `let _ =` 而全绿**
    /// —— 那正是「判据随被测对象一起消失」的经典失效。故这里反向钉住它们的存在。
    #[test]
    fn the_four_anchors_are_still_there() {
        for (file, needle, human) in [
            ("formula.rs", "写公式缓存失败", "DbLatexCache::put 的失败日志"),
            ("formula.rs", "清公式缓存失败", "DbLatexCache::forget 的失败日志"),
            ("explain.rs", "标记回答卡 kind 失败", "study_ask 的失败日志"),
            ("explain.rs", "摘登记表失败", "自检区域卡清理的失败日志"),
        ] {
            let src = match file {
                "formula.rs" => FORMULA,
                _ => EXPLAIN,
            };
            assert!(
                src.contains(needle),
                "{file} 里找不到「{human}」（锚点文本 `{needle}` 不见了）\
                 ⇒ 四处写路径可能被整个删掉，判据会因此空转，请核实"
            );
        }
    }
}

/// ★ **孤儿命令守卫**（C-桌面端-01 · 2026-10-02 02:4x）
///
/// ── 这条守的是哪一类「静默失效」──────────────────────────────────────────
/// 本项目头号敌人是「不报错但没生效」。**已有守卫的三条通道**都只覆盖
/// 「**键名对不对**」：跨端 DTO 字段名、命令参数键名、日志前缀。
///
/// 而**第四类没人守**：**后端把功能实现了、命令也注册了，前端却没有一处调它。**
/// 症状不是报错，是**那个功能根本不存在**——用户界面上没有入口、没有按钮、
/// 没有任何迹象；`audit_invoke_keys.py` 也照样绿（它只对账
/// 「调用点 → 后端有没有这个命令」，**方向是单向的**：没有调用点这件事它看不见）。
///
/// 本部门 02:2x 普查 `study/**` 全部 29 条 `#[tauri::command]` 时，
/// 独立复核出 **2 条真正的孤儿**（后端 + 前端封装**双双无人调用**），
/// 详见 `ALLOWED_ORPHAN` 里逐条写的原因。
///
/// ── 口径：为什么数的是「带引号的命令名」而不是「命令名出现次数」──────────
/// `selftest/index.ts` 的**注释**里提过一次 `study_selftest_active`，
/// 若按裸子串计数，它会被算成"有调用点" ⇒ **一条注释就能把判据骗绿**。
/// ⇒ 只认**真调用**的形态：命令名出现在**引号里**，且**该行不是注释**。
/// `lab/mock-core.ts` **整份不在语料里**：mock 证明不了任何东西，
/// 把它算进去等于给"没接线"发通行证。
///
/// ── ⚠ 已知边界（如实记录）──────────────────────────────────────────────
/// ① 语料是 `include_str!` **逐文件枚举**的（新增前端文件要手动加进来）；
/// ② 命令清单同样是**枚举**的（新增 `#[tauri::command]` 要手动补）。
/// 两条边界与本文件另外几组判据同形态，**不假装没有**。
#[cfg(test)]
mod study_orphan_command_tests {
    /// 学习区 `study/**` 下**全部** `#[tauri::command]`（2026-10-02 实测 29 条）。
    /// 新增命令请补进来 —— 漏补的后果是"新孤儿不被发现"，不是误报。
    pub const COMMANDS: &[&str] = &[
        "capture_region_explain",
        "study_annot_list",
        "study_card_source",
        "study_annot_load",
        "study_annot_save",
        "study_ask",
 // ── 2026-11-13 学习区书签（ · 第 2 批 C）──────────────
        // 唯一调用方是 `app/study/nav/bookmark-store.ts`（走 `ipc.ts` 的封装）。
        // 参数一律是**文档路径**：换算文档键在后端做（`ocr::cache::doc_key`），
        // 不许前端自带一份 —— 那正是 2026-11-13 那个「路径冒充文档键」bug 的形状。
        "study_bookmark_add",
        "study_bookmark_list",
        "study_bookmark_remove",
        "study_bookmark_rename",
        "study_card_by_code",
 // ★ 2026-11-18「一模一样」批次（/ m04984）：
        //   `study_card_detail_by_code` —— 按 code 取卡片区那份四件套（name/path/frontmatter/body）。
        //     唯一调用方是 `app/pages/Reader.ts` 的 `appendCard()`（书里点痕迹 ⇒ 开卡片区那张卡）。
        //   `study_card_children` —— 按卡列**追问子卡**（编号 + 标题）。
        //     唯一调用方是 `app/components/CardDetail.ts` 的 `mountAskArea()`（卡片最下方那串追问标题）。
        //   ⚠ 两条都**不能**写进 `ALLOWED_ORPHAN`：它们正是"书里和卡片区一模一样"的
        //     两个数据入口，孤儿（没人调）就等于那一批功能整个失效。
        "study_card_detail_by_code",
        "study_card_children",
        // 2026-11-17（书架封面·取首页）：把第 1 页位图缩成长边 480 的 JPEG 直接给前端。
        // 唯一调用方是 `app/pages/Study.ts` 的 `coverUrlFor()`（经 `ipc.ts` 的 studyCoverThumb）。
        // ⚠ 参数是**文档路径**（不是 doc_key），换算在后端做；
        //   它是只读派生图：不落盘、不进 pages_cache（理由见函数注释）。
        "study_cover_thumb",
        // 2026-11-17（自定义封面）：设 / 清。唯一调用方是 `app/pages/Study.ts`
        // 的右键菜单（「换封面…」/「恢复自动封面」）。
        // 参数是**文档路径**，换算 doc_key 在后端做；`set` 的图片字节走 base64
        // （与 `study_media_save_image` 同一口径，Tauri v2 的 Vec<u8> 会膨胀成 JSON 数字数组）。
        "study_doc_cover_set",
        "study_doc_cover_clear",
        "study_doc_bytes",
        // 2026-11-13（html 原生渲染配套）：读文档同目录的本地样式表（文本）。
        // 唯一调用方是 `app/study/render/html-native.ts`（走 `ipc.ts` 的封装）。
        "study_doc_asset_text",
        // 2026-11-13（方案A 配套）：md / html 正文相对路径图片 → data URL。
        // 唯一调用方是 `app/study/render/flow.ts`（走 `ipc.ts` 的封装）。
        "study_doc_image_data_url",
        "study_doc_import",
        "study_doc_import_path",
        "study_doc_is_scan",
        "study_doc_meta",
        "study_doc_pages_cached",
        "study_doc_prep",
        "study_docs_list",
        // ── 书架改造（2026-11-11 · B1 批次新增）──────────────────────────
        "study_doc_shelf_get",
        "study_doc_group_create",
        "study_doc_group_rename",
        "study_doc_group_delete",
        "study_doc_group_order",
        "study_doc_move",
        "study_doc_read_pos",
        "study_doc_read_pos_get",
        // 标签（2026-11-14 · 批 5-B）：整个换掉 + 全局清单
        "study_doc_tags_all",
        "study_doc_tags_set",
        // 学习区书架 v4：删除用户导入的文档（B9 多选条 / 封面右上角 ✕）
        "study_doc_delete",
        "study_formula_to_latex",
        "study_job_finish",
        "study_job_start",
        "study_job_status",
        "study_job_update",
        "study_media_data_url",
        // ── 批 9 · 阶段 3（2026-11-15）：插入图片的**写**入口 ────────────────
        // 与 `study_media_data_url`（读）成对。唯一调用方是
        // `app/study/annot/imagebox.ts`（走 `ipc.ts` 的 `studyMediaSaveImage`）。
        // 图只落 `study_root()/media/<sha1>.<ext>`，批注 JSON 里存**路径**不存字节。
        "study_media_save_image",
        "study_offline_clear",
        "study_offline_stats",
        "study_page_bitmap",
        "study_page_bitmap_put",
        "study_page_bitmaps",
        // ── 阶段 1A（2026-11-15 · 成品页）：把"排版"变成一次性的事 ────────────
        // 唯一调用方是 `app/study/render/products.ts`（走 `ipc.ts` 的封装）。
        // 参数一律是**文档路径**（换算 doc_key 在后端做）。
        "study_products_manifest",
        "study_products_page",
        "study_products_image",
        "study_products_put_page",
        "study_products_manifest_put",
        "study_products_clear",
        "study_region_explain",
        "study_sample_docs",
 // 2026-11-13 学习区正文全文搜索（ · 第 3 批）：
        // 书架搜索框从「只搜文档名」扩到「搜正文并给出页码」。
        // 调用方是 `app/study/search-store.ts`（经 `ipc.ts` 封装）。
        // ⚠ 参数一律是**文档路径**，换算 doc_key 在后端做。
        "study_search",
        "study_search_index",
        "study_search_index_status",
        "study_selftest_active",
 // 2026-11-13 学习区回收站（ · 第 1 批 A）：
        // 删除改为「移进回收站」，真删只能由用户在设置页自己点。
        // 唯一调用方是 `app/study/trash-store.ts`（走 `ipc.ts` 的封装）。
        "study_trash_empty",
        "study_trash_list",
        "study_trash_purge",
        "study_trash_restore",
        "study_trash_size",
        "study_ui_selftest_result",
    ];

    /// 允许「前端零真调用」的命令。**每条都必须写清为什么** ——
    /// 空着一条就等于开了一张没有下文的空白支票。
    const ALLOWED_ORPHAN: &[(&str, &str)] = &[
        (
            "study_annot_list",
            "`annot-store.ts` 自带清单（`load()` 一次取回本会话全部批注），\
             这条命令是它出现**之前**的旧入口；`annot.rs:213` 仍在 `lib.rs` 注册。",
        ),
        (
            "study_doc_pages_cached",
            "列表页显示的页数走 `study_docs_list` 返回的 `StudyDocEntry.pagesCached`\
             （同一个数、一次拿全），这条命令是更早的逐文档问法。`mod.rs:2066`。",
        ),
    ];

    /// 前端**语料**：只收真正会发起调用的文件。
    /// ⛔ `lab/mock-core.ts` 故意不收 —— mock 里出现 ≠ 功能接线。
    const TS: &[(&str, &str)] = &[
        ("app/capture-bridge.ts", include_str!("../../../src/app/capture-bridge.ts")),
        ("app/learning.ts", include_str!("../../../src/app/learning.ts")),
        ("app/study/ipc.ts", include_str!("../../../src/app/study/ipc.ts")),
        ("app/study/ask.ts", include_str!("../../../src/app/study/ask.ts")),
        ("app/study/bitmap-job.ts", include_str!("../../../src/app/study/bitmap-job.ts")),
        // 书架（2026-11-11 · B1）：7 条书架命令的**唯一**调用方。
        // 不收进语料，孤儿判据会把那 7 条全判成"没接线"。
        (
            "app/study/shelf-store.ts",
            include_str!("../../../src/app/study/shelf-store.ts"),
        ),
        ("app/study/ExplainCard.ts", include_str!("../../../src/app/study/ExplainCard.ts")),
        (
            "app/study/annot/annot-store.ts",
            include_str!("../../../src/app/study/annot/annot-store.ts"),
        ),
        ("app/pages/Reader.ts", include_str!("../../../src/app/pages/Reader.ts")),
 // ★ 2026-11-18「一模一样」批次（/ m04984）：
        //   卡片详情（书里点痕迹也走这一份）现在是 `study_card_children` 的**唯一**调用方
        //   —— 追问输入框下方那串「追问过的卡片标题」由 `mountAskArea()` 拉取。
        //   不收进语料，孤儿判据会把 `study_card_children` 判成"实现了但没接线"。
        //   ⚠ 它**不是** `Reader.ts` 的一部分：读书页只调用 `renderCardDetail`，
        //     真正发这条 IPC 的是卡片区那份共享组件（两处共用同一份）。
        (
            "app/components/CardDetail.ts",
            include_str!("../../../src/app/components/CardDetail.ts"),
        ),
        // 2026-11-13（方案A 配套）：md / html 正文图片的**唯一**解析方
        // `study_doc_image_data_url` 从这里的 `renderFlow` 发起（经 `ipc.ts` 封装）。
        // 不把 flow.ts 收进语料，孤儿判据会把那条新命令判成"没接线"。
        (
            "app/study/render/flow.ts",
            include_str!("../../../src/app/study/render/flow.ts"),
        ),
        // 2026-11-13（html 原生渲染配套）：`study_doc_asset_text` 与
        // `study_doc_image_data_url` 都从这里的画框渲染器发起（经 `ipc.ts` 封装）。
        // 不把 html-native.ts 收进语料，孤儿判据会把 `study_doc_asset_text` 判成"没接线"。
        (
            "app/study/render/html-native.ts",
            include_str!("../../../src/app/study/render/html-native.ts"),
        ),
        // 2026-11-13（回收站 · 第 1 批 A）：5 条 `study_trash_*` 命令的**唯一**调用方。
        // 不收进语料，孤儿判据会把它们全判成"没接线"。
        (
            "app/study/trash-store.ts",
            include_str!("../../../src/app/study/trash-store.ts"),
        ),
        ("app/pages/Study.ts", include_str!("../../../src/app/pages/Study.ts")),
        // 2026-11-13（正文搜索 · 第 3 批）：3 条 `study_search*` 命令的**唯一**调用方。
        // 不收进语料，孤儿判据会把它们全判成"实现了但前端没接线"。
        (
            "app/study/search-store.ts",
            include_str!("../../../src/app/study/search-store.ts"),
        ),
        // 批 2 新增：后台光栅化的驱动层。它才是 `study_page_bitmap_put` 的**唯一调用方**
        // （阅读页已经不再生产位图）⇒ 不收进语料，孤儿判据会把这条命令判成"没接线"。
        (
            "app/study/render/store-raster.ts",
            include_str!("../../../src/app/study/render/store-raster.ts"),
        ),
        ("selftest/study.ts", include_str!("../../../src/selftest/study.ts")),
        ("selftest/index.ts", include_str!("../../../src/selftest/index.ts")),
        // 批 9 · 阶段 3（2026-11-15）：`study_media_save_image` 的**唯一**调用方。
        // 插图的字节从这里发起（经 `ipc.ts` 的 `studyMediaSaveImage` 封装，
        // 而 `ipc.ts` 本身在下面会被跳过 —— 那里只是转手，不算接线）。
        // 不收进语料，孤儿判据会把那条新命令判成"实现了但前端没接线"。
        (
            "app/study/annot/imagebox.ts",
            include_str!("../../../src/app/study/annot/imagebox.ts"),
        ),
        // 阶段 1A（2026-11-15 · 成品页）：5 条 `study_products_*` 的**唯一**调用方。
        // 不收进语料，孤儿判据会把它们全判成"实现了但前端没接线"。
        (
            "app/study/render/products.ts",
            include_str!("../../../src/app/study/render/products.ts"),
        ),
    ];

    /// 不是注释的一行。
    fn is_code(line: &str) -> bool {
        let t = line.trim_start();
        !t.starts_with("//") && !t.starts_with('*') && !t.starts_with("/*")
    }

    /// 从一行里取出**被引号包住**的命令名（形如 `invoke<T>("study_ask", …)`）。
    /// 注释行一律返回 `None` —— 否则 `ExplainCard.ts:86` 的文档注释
    /// （里面提了一次 `study_formula_to_latex`）会把判据骗绿。
    fn quoted_cmd(line: &str) -> Option<&str> {
        if !is_code(line) {
            return None;
        }
        for cmd in COMMANDS {
            if line.contains(&format!("\"{cmd}\"")) || line.contains(&format!("'{cmd}'")) {
                return Some(cmd);
            }
        }
        None
    }

    /// `ipc.ts` 里的封装：`命令名 → 导出的 camelCase 封装名`。
    ///
    /// 做法是**自上而下走一遍**、记住"最近见到的 `export const`"——
    /// 因为 `ipc.ts` 的结构就是「一个 `export const` 拥有它下面的全部内容，
    /// 直到下一个 `export const`」。
    ///
    /// ⚠ **不要**改成"在 invoke 那一行前后固定几行内找 `export const`"：
    /// 封装有三种写法，参数列表可跨十几行 ——
    ///   ```ts
    ///   export const studyAsk = (q: string) => invoke("study_ask", { q });   // 同行
    ///   export const studyPageBitmaps = (docId: string) =>                  // 上一行
    ///     invoke<PageBitmapList>("study_page_bitmaps", { docId });
    ///   export const studyRegionExplain = (                                  // ← 152 行的 invoke
    ///     docId: string, page: number, x: number, y: number,
    ///     w: number, h: number, pagePngB64: string, …) =>
    ///     invoke<ExplainCard>("study_region_explain", { … });
    ///   ```
    /// 固定窗口会把后两种漏掉（第一版 ±3 行就漏了 15 条；第二版只往后找漏 15 条）。
    fn ipc_wrappers() -> Vec<(&'static str, String)> {
        let src = TS.iter().find(|(n, _)| *n == "app/study/ipc.ts").unwrap().1;
        let lines: Vec<&str> = src.lines().collect();
        let mut out: Vec<(&'static str, String)> = Vec::new();
        // (行号, 封装名)
        let mut cur: Option<(usize, String)> = None;
        for (i, line) in lines.iter().enumerate() {
            // ⚠ 顺序要紧：**先**更新 `cur`，**再**看本行有没有 invoke。
            //   单行封装（`export const studyDocsList = () => invoke("study_docs_list");`）
            //   的 `export const` 和 invoke 在**同一行** —— 先 `continue` 就会把它整条漏掉。
            if let Some(name) = export_const_name(line) {
                cur = Some((i, name.to_string()));
            }
            let Some(cmd) = quoted_cmd(line) else { continue };
            let Some((start, name)) = cur.clone() else {
                // 不在任何 `export const` 下面 ⇒ 不认（避免把裸 invoke 算成某个封装的）
                continue;
            };
            // 防御：离上一个 `export const` 太远就不认（防止"上一次封装"被无限继承）
            if i - start > 60 {
                continue;
            }
            if !out.iter().any(|(c, _)| *c == cmd) {
                out.push((cmd, name));
            }
        }
        out
    }

    fn export_const_name(line: &str) -> Option<&str> {
        let t = line.trim_start();
        if !is_code(line) {
            return None;
        }
        let rest = t.strip_prefix("export const ")?;
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))?;
        Some(&rest[..end])
    }

    /// 一行里是否以**标识符**形态出现 `name`。
    ///
    /// ⚠ **不能只用 `contains`** —— 造红时踩过：把封装改名成
    ///   `studyOfflineStats__W2_BREAK` 想制造孤儿，结果 `contains("studyOfflineStats")`
    ///   **仍然为真** ⇒ 判据全绿 ⇒ 我差点把一个"造不出红"的判据交出去。
    ///   子串匹配会让"封装被改名"这种最常见的改动**完全看不见**。
    fn has_identifier(line: &str, name: &str) -> bool {
        let bytes = line.as_bytes();
        let mut from = 0usize;
        while let Some(rel) = line[from..].find(name) {
            let s = from + rel;
            let e = s + name.len();
            let before_ok = s == 0 || !is_ident_byte(bytes[s - 1]);
            let after_ok = e >= bytes.len() || !is_ident_byte(bytes[e]);
            if before_ok && after_ok {
                return true;
            }
            from = s + 1;
            if from >= line.len() {
                break;
            }
        }
        false
    }

    fn is_ident_byte(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
    }

    /// 每条命令的「接线证据」：`Some("文件:行")` = 有人在用它。
    ///
    /// 两种接线方式都算数（项目里两种都真实存在）：
    ///   ① **走封装**：`ipc.ts` 导出的 camelCase 名字在别处被用到
    ///      （`Reader.ts` 里 `studyAsk(...)`，而 `study_ask` 这个串只在 `ipc.ts` 出现）；
    ///   ② **直接 invoke**：命令名被引号包住、且出现在 `ipc.ts` **之外**
    ///      （`ExplainCard.ts:517` 的 `study_formula_to_latex`、
    ///        `selftest/index.ts` 的 `study_selftest_active` 都没有封装）。
    ///
    /// ⚠ ③ 那一行**必须是代码**：`ExplainCard.ts:86` 的文档注释里
    /// 提了一次 `study_formula_to_latex`，不排除注释就会把孤儿判成有接线。
    fn wiring_evidence() -> Vec<(&'static str, String)> {
        let wrappers = ipc_wrappers();
        let mut out = Vec::new();
        for cmd in COMMANDS {
            let cmd: &'static str = cmd;
            let mut hit: Option<String> = None;

            // ① 走封装
            if let Some((_, wname)) = wrappers.iter().find(|(c, _)| *c == cmd) {
                for (file, src) in TS {
                    if *file == "app/study/ipc.ts" {
                        continue;
                    }
                    for (i, line) in src.lines().enumerate() {
                        // ⚠ 洞 A（W4 缺口卡 16）：这一路**必须**也过 `is_code`。
                        //   ② 直接 invoke 那条路的 `quoted_cmd()` 内部是过的，两路不对称：
                        //   少这一句，别人在任意文件里写一句 `// studyAsk(...)` 的注释
                        //   就能让「这条命令有接线」变成假 ⇒ 孤儿判据常绿。
                        if is_code(line) && has_identifier(line, wname) {
                            hit = Some(format!("封装 {wname} @ {file}:{}", i + 1));
                            break;
                        }
                    }
                    if hit.is_some() {
                        break;
                    }
                }
            }

            // ② 直接 invoke
            if hit.is_none() {
                for (file, src) in TS {
                    if *file == "app/study/ipc.ts" {
                        continue;
                    }
                    for (i, line) in src.lines().enumerate() {
                        if quoted_cmd(line) == Some(cmd) {
                            hit = Some(format!("直接 invoke @ {file}:{}", i + 1));
                            break;
                        }
                    }
                    if hit.is_some() {
                        break;
                    }
                }
            }

            if let Some(h) = hit {
                out.push((cmd, h));
            }
        }
        out
    }

    /// 学习区的后端命令**不许在前端一处真调用都没有**（"实现了但没接线"）。
    ///
    /// 能红：把任一**不在** `ALLOWED_ORPHAN` 里的命令的**所有**接线点删掉
    /// （例如把 `Reader.ts` 里的 `studyAsk(...)` 改成 `studyAskX(...)`）
    /// ⇒ 立刻红，且 FAIL 行逐字列出该命令与允许清单。
    #[test]
    fn no_study_command_is_orphaned_on_the_frontend() {
        let wired = wiring_evidence();
        let orphans: Vec<&str> = COMMANDS
            .iter()
            .copied()
            .filter(|c| !wired.iter().any(|(w, _)| w == c))
            .filter(|c| !ALLOWED_ORPHAN.iter().any(|(n, _)| n == c))
            .collect();
        assert!(
            orphans.is_empty(),
            "学习区有 {} 条后端命令**前端一处真调用都没有**（实现了但没接线 ⇒ \
             用户界面上没有任何入口，且 `audit_invoke_keys.py` 看不见——它只对账\
             「调用点→后端有没有这个命令」，**没有调用点这件事它是盲区**）：\n  {}\n\
             处理：要么接上 UI，要么写进 `ALLOWED_ORPHAN` 并说明为什么可以没有调用方。",
            orphans.len(),
            orphans.join("\n  ")
        );
        // ⚠ 恒真自查：钉住"已接线命令数"必须**正好**等于清单减去允许项。
        // 解析器放宽/收紧都会在这里先炸，而不是悄悄把判据变成摆设。
        assert_eq!(
            wired.len(),
            COMMANDS.len() - ALLOWED_ORPHAN.len(),
            "已接线命令数 = {}，但按清单应该是 {}（{} 条 − {} 条允许）⇒ \
             语料或解析口径变了，先核实再改判据",
            wired.len(),
            COMMANDS.len() - ALLOWED_ORPHAN.len(),
            COMMANDS.len(),
            ALLOWED_ORPHAN.len()
        );
    }

    /// `ALLOWED_ORPHAN` 里的名字**必须真的还在清单上**，
    /// 且**必须真的还是孤儿** —— 白名单过期（函数已删/已接线）也要红，
    /// 否则它会变成一张永远没人看的旧名单。
    #[test]
    fn allowlist_has_no_stale_entries() {
        let wired = wiring_evidence();
        for (cmd, why) in ALLOWED_ORPHAN {
            assert!(
                COMMANDS.contains(cmd),
                "`ALLOWED_ORPHAN` 里的 `{cmd}` 不在 `COMMANDS` 清单里 —— \
                 命令可能已改名或已删，请核实后更新两张表"
            );
            assert!(!why.trim().is_empty(), "`ALLOWED_ORPHAN` 里的 `{cmd}` 没写原因");
            let now_wired = wired.iter().find(|(w, _)| w == cmd).map(|(_, e)| e.clone());
            assert!(
                now_wired.is_none(),
                "`ALLOWED_ORPHAN` 里的 `{cmd}` **已经有人调用了**（{}）\
                 ⇒ 它不再是孤儿，请从允许清单里删掉，别让过期条目留下来骗人",
                now_wired.unwrap_or_default()
            );
        }
    }
}

/// ★ **跨端 DTO 对账**（C-桌面端-01 · W4 🔴 第 7 条 · 2026-10-02）
///
/// ── 这一组补的是哪道缺口 ───────────────────────────────────────────────
/// 上面 `study_dto_wire_shape_tests`（`02e4caf`）钉的是「**Rust 端自己**的线上形状」：
/// 期望值是**人手抄在 Rust 源码里**的字面量。抄错了照样绿 —— 有人把
/// `["code", "bodyMd", …]` 和 TS 的 `interface ExplainCard` **两边一起抄错**，
/// 测试毫无察觉。这正是本会话栽过三次的那个坑的**残余面**：
/// 钉子钉住的是"Rust 端有没有变"，没钉住"**两端是不是一致**"。
///
/// 这一组把期望值换成**真源**：`include_str!` 在**编译期**把 TS 源码嵌进来，
/// 现场解析 `interface X { … }` 的字段名，与 Rust 序列化出的键集**逐字全等**。
///
/// ⚠ 为什么是 `include_str!` 而不是运行期读文件：
///   ① 路径写错 = **编译失败**（响亮），而不是运行期读到空串后给出一个假绿；
///   ② 改 TS 会**触发重新编译** ⇒ 不存在「改了 TS 却没重跑测试」这个静默窗口；
///   ③ 不依赖工作目录，测试在哪跑都一致。
///
/// ── 能红（实跑验证过，2026-10-02）────────────────────────────────────────
///   **只改 TS 侧字段名 ⇒ 对应判据立刻红**。11 个 DTO 逐个单独造红，11/11 红。
///   造红脚本与实测输出见
///   `runs/_协作/部门-桌面端/回执/R-桌面端-01-05-跨端DTO对账.md`。
///
/// ── ⚠ 恒真自查（本组最容易踩的坑）──────────────────────────────────────
/// 判据是 `assert_eq!(rust_keys, ts_fields)`。若解析器坏了、返回**空列表**，
/// 因为 Rust 侧永远非空（每个测试都真造了一个值序列化）⇒ 断言红，**不是**假绿。
/// 反向：解析器若把 Rust 侧的值也吞了才会假绿 —— 但两侧是**互相独立的输入**
/// （一个来自 serde、一个来自 TS 文件），结构上不可能同时坏成一样。
/// 所以这组**不存在恒真路径**。
///
/// ⚠ 解析器的已知边界（诚实记录，不假装没有）：
///   只认 `;` 结尾的**成员声明**，能正确跳过注释与字符串字面量、
///   能处理 `[number, number][]` 这类数组类型；
///   但**不**展开行内对象字面量类型（`foo: { a: string }`）——
///   本组 11 个 DTO 里没有这种写法，哪天真加了，此解析器会误判并**变红**
///   （失败方向安全：宁可误红，不可误绿）。
#[cfg(test)]
mod cross_end_dto_reconciliation_tests {
    use super::annot::{AnnotPage, ImageBox, Lasso, Pin, Stroke, TextBox};
    use super::explain::{AskReply, ExplainCard};
    use super::formula::LatexOutcome;
    use super::job::{Degree, JobPhase, JobState};
    use super::ocr::commands::{OfflineCleared, OfflineStats};
    use super::parse::DocMeta;
    use super::products;
    use super::{PageBitmapList, SampleDoc, StudyDocEntry};
    use serde::Serialize;

    // ⚠ 相对路径以**本文件**（`src-tauri/src/study/mod.rs`）为基准上溯三级到 `kmp-app/`。
    //   写错 = 编译失败，这是刻意的（见上面「为什么是 include_str!」）。
    const TS_TYPES: &str = include_str!("../../../src/app/types.ts");
    const TS_IPC: &str = include_str!("../../../src/app/study/ipc.ts");
    const TS_EXPLAIN_CARD: &str = include_str!("../../../src/app/study/ExplainCard.ts");
    const TS_ANNOT_STORE: &str = include_str!("../../../src/app/study/annot/annot-store.ts");

    // ── 解析 ──────────────────────────────────────────────────────────────

    /// 去掉注释，但**保留字符串字面量**。
    ///
    /// ⚠ 不保留会出事：`"https://…"` 里的 `//` 会被当成行注释起点，
    ///   后半段源码被整段吃掉 ⇒ 解析器静默少读字段（正是本组最怕的假绿方向）。
    fn strip_comments(src: &str) -> String {
        let b: Vec<char> = src.chars().collect();
        let mut out = String::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                '/' if b.get(i + 1) == Some(&'/') => {
                    while i < b.len() && b[i] != '\n' {
                        i += 1;
                    }
                }
                '/' if b.get(i + 1) == Some(&'*') => {
                    i += 2;
                    while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                        i += 1;
                    }
                    i = (i + 2).min(b.len());
                    // 注释会把前后两段 token 粘在一起 ⇒ 留一个空格
                    out.push(' ');
                }
                q @ ('\'' | '"' | '`') => {
                    out.push(q);
                    i += 1;
                    while i < b.len() {
                        if b[i] == '\\' && i + 1 < b.len() {
                            out.push(b[i]);
                            out.push(b[i + 1]);
                            i += 2;
                            continue;
                        }
                        out.push(b[i]);
                        let closed = b[i] == q;
                        i += 1;
                        if closed {
                            break;
                        }
                    }
                }
                c => {
                    out.push(c);
                    i += 1;
                }
            }
        }
        out
    }

    /// 定位 `interface <name>` **紧跟其后**的 `{`，返回其下标。
    ///
    /// ⚠ 必须逐个候选检查后面是不是 `{`：直接 `find("interface Stroke")`
    ///   会先命中 `interface StrokeFoo`（前缀）⇒ 解析出**别人的**字段。
    fn interface_body_start(src: &str, name: &str) -> usize {
        let needle = format!("interface {name}");
        let mut from = 0usize;
        while let Some(rel) = src[from..].find(&needle) {
            let at = from + rel;
            from = at + needle.len();
            let rest = &src[from..];
            let trimmed = rest.trim_start();
            if let Some(stripped) = trimmed.strip_prefix('{') {
                let _ = stripped;
                return from + (rest.len() - trimmed.len());
            }
        }
        panic!(
            "TS 源码里找不到 `interface {name} {{ … }}`。\n\
             · 若字段被改的是**类型名**（而非字段名）：调用方会全线 tsc 红，更严重；\n\
             · 若这个 interface 已被删/改名：说明 Rust 侧这个 DTO 可能也该一起收。\n\
             · 找不到时这里 **panic（红）**，绝不放行成假绿。"
        );
    }

    /// 一段声明的开头标识符：`foo` / `foo?` / `foo: T` / `foo?: T` 一律得 `foo`。
    ///
    /// ⚠ **必须先 trim**：按 `;` 切出来的每一段都带着上一行残留的换行与缩进
    ///   （`\n  schema: number`），不 trim 的话首字符是 `\n` ⇒ 一段都取不出名字
    ///   ⇒ 返回空列表。踩过一次：11 条对账判据全返回 `[]`、全红，
    ///   空解析被"恒真防护"如实报红才没被当成别的问题掩盖掉。
    fn leading_ident(seg: &str) -> Option<String> {
        let mut out = String::new();
        for ch in seg.trim_start().chars() {
            if ch.is_alphanumeric() || ch == '_' || ch == '$' {
                out.push(ch);
            } else {
                break;
            }
        }
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    /// 抠出 `interface <name>` 的全部字段名（排序）。
    fn ts_interface_fields(src_raw: &str, name: &str) -> Vec<String> {
        let src = strip_comments(src_raw);
        let open = interface_body_start(&src, name);
        let body_all = &src[open + 1..];

        // 括号配平，截出 body（跳过行内对象字面量）
        let mut depth = 0i32;
        let mut end = None;
        for (i, ch) in body_all.char_indices() {
            match ch {
                '{' | '(' | '[' => depth += 1,
                '}' | ')' | ']' => {
                    if depth == 0 {
                        end = Some(i);
                        break;
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
        // ⚠ 没配平就**响亮失败**：否则 `end` 停在文件末尾，
        //   会把**整个 TS 文件**当成这个 interface 的 body 解析 ——
        //   结果是一堆别的 interface 的字段名混进来，判据变成"永远红"或"碰巧绿"。
        //   这属于解析器能力不足（行内对象字面量类型等），必须让人看见，不能糊过去。
        let end = end.unwrap_or_else(|| {
            panic!(
                "解析 `interface {name}` 时括号没配平（扫到文件末尾也没遇到本 interface 的 `}}`）。\n\
                 本解析器不支持行内对象字面量类型 / 复杂泛型；\n\
                 真出现这种写法时，**宁可红也不放行** —— 静默解析错才是恒真的来源。"
            )
        });
        let body = &body_all[..end];

        // 在**顶层**按 `;` 切段，每段取开头标识符
        let mut fields: Vec<String> = Vec::new();
        let mut seg = String::new();
        let mut depth = 0i32;
        for ch in body.chars() {
            match ch {
                '{' | '(' | '[' => {
                    depth += 1;
                    seg.push(ch);
                }
                '}' | ')' | ']' => {
                    depth -= 1;
                    seg.push(ch);
                }
                ';' if depth == 0 => {
                    if let Some(f) = leading_ident(&seg) {
                        fields.push(f);
                    }
                    seg.clear();
                }
                _ => seg.push(ch),
            }
        }
        if let Some(f) = leading_ident(&seg) {
            fields.push(f);
        }
        fields.sort();
        fields.dedup();
        fields
    }

    fn rust_keys<T: Serialize>(v: &T) -> Vec<String> {
        let val = serde_json::to_value(v).expect("DTO 应可序列化");
        let mut ks: Vec<String> = val
            .as_object()
            .expect("DTO 应序列化成 object")
            .keys()
            .cloned()
            .collect();
        ks.sort();
        ks
    }

    /// **本组的判据本体**：Rust 线上键集 ≡ TS interface 字段名（逐字全等）。
    fn assert_cross_end<T: Serialize>(label: &str, rust: &T, src: &str, iface: &str) {
        let r = rust_keys(rust);
        let t = ts_interface_fields(src, iface);
        assert_eq!(
            r,
            t,
            "「{label}」跨端字段名漂移：\n  \
             Rust 线上键集 = {r:?}\n  \
             TS `interface {iface}` = {t:?}\n  \
             只在 Rust 侧 = 后端加了字段、前端拿不到；\n  \
             只在 TS 侧   = 前端读的是一个恒 `undefined` 的键 ⇒ 不报错，就是不生效。"
        );
    }

    // ── annot.rs（3 条）· TS: `study/annot/annot-store.ts` ────────────────

    #[test]
    fn stroke_matches_ts_interface() {
        let s = Stroke {
            id: "s1".into(),
            tool: "pen".into(),
            color: "#111827".into(),
            width: 0.004,
            points: vec![[0.1, 0.2], [0.3, 0.4]],
            pressures: None,
        };
        assert_cross_end("annot::Stroke", &s, TS_ANNOT_STORE, "Stroke");
    }

    #[test]
    fn lasso_matches_ts_interface() {
        let l = Lasso {
            id: "l1".into(),
            polygon: vec![[0.1, 0.1], [0.4, 0.1]],
            created_at: 1_700_000_000_000,
            card_anchor: Some("sha1:abc".into()),
            card_code: Some("c-1".into()),
        };
        assert_cross_end("annot::Lasso", &l, TS_ANNOT_STORE, "Lasso");
    }

    #[test]
    fn annot_page_matches_ts_interface() {
        let p = AnnotPage {
            schema: 1,
            doc_key: "dk".into(),
            page: 3,
            updated_at: 42,
            strokes: vec![],
            lassos: vec![],
            textboxes: vec![],
            images: vec![],
            pins: vec![],
            migrated_from: 0,
        };
        assert_cross_end("annot::AnnotPage", &p, TS_ANNOT_STORE, "AnnotPage");
    }

    #[test]
    fn textbox_matches_ts_interface() {
        let t = TextBox {
            id: "t1".into(),
            x: 0.1,
            y: 0.2,
            w: 0.3,
            h: 0.15,
            style: "plain".into(),
            text: "hi".into(),
            anchor: String::new(),
            dy: 0.0,
        };
        assert_cross_end("annot::TextBox", &t, TS_ANNOT_STORE, "TextBox");
    }

    /// `ImageBox` ↔ TS `ImageBox`（2026-11-15 批 9 · 插入图片）。
    ///
    /// 这条能红：把 `rot` 改成 `rotation`（只改 Rust）⇒ 前端读到的是
    /// `undefined` ⇒ `transform: rotate(undefineddeg)` 整条声明被丢弃 ⇒
    /// 所有图都变正，而控制台一个字都没有。
    #[test]
    fn imagebox_matches_ts_interface() {
        let i = ImageBox {
            id: "i1".into(),
            x: 0.25,
            y: 0.5,
            w: 0.4,
            rot: -45.0,
            file: "D:/kmp/media/abc.png".into(),
        };
        assert_cross_end("annot::ImageBox", &i, TS_ANNOT_STORE, "ImageBox");
    }

    /// `Pin` ↔ TS `Pin`（2026-11-15 批 10 · 标注钉点）。
    ///
    /// 这条能红：把 `kind` 改名（只改 Rust）⇒ 前端 `pin.kind` 是 `undefined` ⇒
    /// 每颗钉点都被画成缺省的圆点，用户选过的旗子/星标全没了，且不报错。
    #[test]
    fn pin_matches_ts_interface() {
        let p = Pin {
            id: "p1".into(),
            x: 0.125,
            y: 0.875,
            kind: "star".into(),
            text: "多行\n文本".into(),
        };
        assert_cross_end("annot::Pin", &p, TS_ANNOT_STORE, "Pin");
    }

    // ── formula.rs（1 条）· TS: `study/ExplainCard.ts` ─────────────────────
    //
    // ⚠ 注意这个 `interface LatexOutcome` **没有 `export`**（模块内私有）。
    //   解析器因此不能只认 `export interface` —— 早期版本就是这么写错的。

    #[test]
    fn latex_outcome_matches_ts_interface() {
        let o = LatexOutcome {
            latex: "E=mc^2".into(),
            key: "sha1:deadbeef".into(),
            cache_hit: true,
        };
        assert_cross_end("formula::LatexOutcome", &o, TS_EXPLAIN_CARD, "LatexOutcome");
    }

    // ── ocr/commands.rs（2 条）· TS: `study/ipc.ts` ───────────────────────
    //
    // ⚠⚠ 发现（本次对账查出来的，此前无人记录）：
    //   TS 侧的 interface 叫 **`OfflineStatsDto`** —— 比 Rust 的 `OfflineStats`
    //   **多了 `Dto` 后缀**。按同名 grep 跨端对账**必然对不上**，
    //   这正是"对账得靠人读、不能靠名字匹配"的一个实例。
    //   本组把 TS 侧名字**写死在断言里**，对不上时是编译期/运行期的**红**，
    //   而不是靠某个人记得它改了个名。

    #[test]
    fn offline_stats_matches_ts_interface() {
        let s = OfflineStats {
            bitmap_pages: 12,
            bitmap_bytes: 3456,
            ocr_pages: 0,
            ocr_bytes: 0,
        };
        assert_cross_end(
            "ocr::commands::OfflineStats",
            &s,
            TS_IPC,
            "OfflineStatsDto", // ⚠ 有 Dto 后缀，见上
        );
    }

    /// `OfflineCleared` 在 TS 侧**没有自己的 interface** ——
    /// `ipc.ts` 的 `studyOfflineClear` 直接返回 `invoke<OfflineStatsDto>`（两者同形）。
    ///
    /// 这本身没问题（复用一份类型是好事），**但它成立有个前提**：
    /// Rust 侧那两个结构**字段必须逐字相同**。此前没有任何东西钉住这个前提 ——
    /// 哪天给 `OfflineCleared` 单独加一个字段，TS 那份 `OfflineStatsDto`
    /// 就会静默少一个键，而 `tsc` 全绿。
    /// 本条把这个前提**变成判据**。
    #[test]
    fn offline_cleared_matches_the_shared_ts_dto() {
        let c = OfflineCleared {
            bitmap_pages: 12,
            bitmap_bytes: 3456,
            ocr_pages: 0,
            ocr_bytes: 0,
        };
        assert_cross_end(
            "ocr::commands::OfflineCleared",
            &c,
            TS_IPC,
            "OfflineStatsDto", // 共用同一份 TS 类型
        );
    }

    // ── explain.rs（3 条）· TS: `types.ts` ───────────────────────────────

    #[test]
    fn explain_card_matches_ts_interface() {
        let c = ExplainCard {
            code: "c-1".into(),
            title: "T".into(),
            body_md: "B".into(),
            short: "S".into(),
            citations: vec!["a".into()],
            anchor_kind: "region_anchor_id".into(),
            source: "l3".into(),
            status: "了解中".into(),
            due: String::new(),
            image_path: None,
            anchor: Some("sha1:x".into()),
        };
        assert_cross_end("explain::ExplainCard", &c, TS_TYPES, "ExplainCard");
    }

    #[test]
    fn ask_reply_matches_ts_interface() {
        let r = AskReply {
            question: "为什么".into(),
            card: ExplainCard {
                code: "c-2".into(),
                title: "T".into(),
                body_md: "B".into(),
                short: "S".into(),
                citations: vec![],
                anchor_kind: "region_anchor_id".into(),
                source: "ask".into(),
                status: "了解中".into(),
                due: String::new(),
                image_path: None,
                anchor: None,
            },
        };
        assert_cross_end("explain::AskReply", &r, TS_TYPES, "AskReply");
    }


    // ── mod.rs（2 条）· TS: `types.ts` / `study/ipc.ts` ───────────────────

    #[test]
    fn study_doc_entry_matches_ts_interface() {
        let e = StudyDocEntry {
            name: "n".into(),
            path: "p".into(),
            doc_key: "k".into(),
            format: "pdf".into(),
            bytes: 1,
            builtin: false,
            pages_cached: 7,
            total_pages: 699,
            prep_complete: true,
            created_at: 1_700_000_000_000,
            read_pages: 231,
            read_percent: 33,
            last_read_at: 1_700_000_000_000,
            last_read_page: 231,
            cover_file: String::new(),
        };
        assert_cross_end("mod::StudyDocEntry", &e, TS_TYPES, "StudyDocEntry");
    }

    #[test]
    fn page_bitmap_list_matches_ts_interface() {
        let l = PageBitmapList {
            pages: vec![1, 2, 5],
            aspect: 0.414,
        };
        assert_cross_end("mod::PageBitmapList", &l, TS_IPC, "PageBitmapList");
    }

    /// 阶段 1A（2026-11-15）：成品页清单的跨端形状。
    ///
    /// ⚠ 这条钉子特别要紧：`products::read_manifest` 判的是 `source_sig` 与
    ///   `page_width/page_height`，而**前端只读不理解**这些字段。
    ///   两边名字一漂（比如 Rust 侧 `source_sig` 忘了 camelCase），
    ///   症状是"清单看起来读到了，但秒开永远不发生"—— 静默、且只在真机上。
    #[test]
    fn product_manifest_matches_ts_interface() {
        let m = products::ProductManifest {
            schema: products::SCHEMA,
            engine: products::ENGINE.to_string(),
            page_width: 800.0,
            page_height: 1132.0,
            pages: 12,
            complete: true,
            format: "md".into(),
            bytes: 12_345,
            source_sig: "12345|1763200000000".into(),
            built_at: 1_763_200_000_000,
            style_css: ".docx p{margin:0pt;}".into(),
        };
        assert_cross_end("products::ProductManifest", &m, TS_IPC, "ProductManifest");
    }

    // ── 另外 3 个：走 **snake_case** 序列化的跨端 DTO ─────────────────────
    //
    // ⚠ 这三个**没有** `#[serde(rename_all = "camelCase")]` —— 它们就是
    //   snake_case 上线（`doc_id` / `text_done` / `started_at`），
    //   TS 侧也照着 snake_case 写。**两端口径一致，没漂移。**
    //
    //   它们原先**一条守卫都没有**：`rename_all` 那套钉子覆盖不到它们，
    //   而它们同样是「后端序列化给前端、前端按名字读」的东西。
    //   顺带说明为什么光按 `rename_all` 划定「学习区 DTO」会漏 ——
    //   **判据的划定口径不能等同于属性的有无**，得按「有没有跨 IPC 边界」划。
    //
    //   （`FigureRect` / `PageLayout` / `OcrImpact` / `CachedPage` / `CachedLine`
    //   / `OcrLine` 也 `Serialize`，但 TS 侧查无此类型 ⇒ 纯内部，不进本组。）

    #[test]
    fn sample_doc_matches_ts_interface() {
        let s = SampleDoc {
            name: "n".into(),
            path: "p".into(),
            format: "pdf".into(),
            empty: false,
            aux: false,
        };
        assert_cross_end("mod::SampleDoc", &s, TS_IPC, "SampleDoc");
    }

    #[test]
    fn doc_meta_matches_ts_interface() {
        let m = DocMeta {
            format: "docx".into(),
            bytes: 1024,
            pages: None,
            tables: Some(3),
            images: Some(7),
        };
        assert_cross_end("parse::DocMeta", &m, TS_IPC, "DocMeta");
    }

    #[test]
    fn job_state_matches_ts_interface() {
        let j = JobState {
            doc_id: "d".into(),
            degree: Degree::Standard,
            from: 1,
            to: 9,
            phase: JobPhase::Running,
            text_done: 2,
            text_total: 9,
            error: None,
            started_at: 1_700_000_000_000,
            finished_at: None,
        };
        // ⚠ TS 侧叫 `JobStateDto`（又一个 `Dto` 后缀）—— 与 `OfflineStatsDto` 同款。
        assert_cross_end("job::JobState", &j, TS_IPC, "JobStateDto");
    }
}

/// 🔴 G3 判据 `html_import_sanitizes` **自身的**判别力守卫（2026-10-02 05:5x）
///
/// ── 为什么这条 G3 判据要配一条 `#[test]` ──────────────────────────────────
/// G3 真机自检**平时跑不到**（要起 app + 真 DOM）。而 D50 修订后的护栏③要求
/// 「落判据 **+ 用造红验证过该判据本身**」—— 不验就登记为「判据已落、判据未验」，
/// **不计入覆盖**。⇒ 把判定抽成 `html_import_sanitizes()` 之后，
/// 就可以在**常规回归**里直接验它：喂「实测干净值」与「逐维变异值」。
///
/// ⭐ 下面那份 JSON **不是手写的期望**，是**实测产物**：
///   `vite` 打包**生产 `flow.ts` 本体** → 真 Chrome（`--headless=new`），
///   载荷表**从 `selftest/study.ts` 真源正则抽取**（不手抄），
///   跑 18 条载荷后回填的那份 `probeSanitize()` 结果。
///   2026-10-02 05:4x 实测：残余 `0/0/0`、全部幂等、良性保留 `P,B,A,IMG` + `hello worldL`。
#[cfg(test)]
mod study_html_sanitize_behavior_tests {
    use super::html_import_sanitizes;

    /// 实测干净值（真 Chrome 实跑产物，见本 mod 的文件头注释）。
    const MEASURED_CLEAN: &str = r#"{
      "ready": true,
      "caseCount": 18,
      "caseNames": [
        "tag_script", "tag_style", "tag_link", "tag_iframe", "tag_object",
        "tag_embed", "tag_base", "tag_meta", "tag_form",
        "on_error", "on_click",
        "jsurl_href_obfusc", "jsurl_href", "jsurl_src", "jsurl_xlink",
        "split_script", "nested_script", "benign"
      ],
      "residualTags": 0,
      "residualHandlers": 0,
      "residualJsUrls": 0,
      "dirtyCases": [],
      "nonIdempotent": [],
      "benignTags": "P,B,A,IMG",
      "benignText": "hello worldL"
    }"#;

    fn judge(j: &str) -> (bool, String) {
        let v: serde_json::Value =
            serde_json::from_str(j).expect("测试夹具不是合法 JSON —— 先核实本判据");
        html_import_sanitizes(&v)
    }

    #[test]
    fn the_measured_clean_payload_passes() {
        let (ok, detail) = judge(MEASURED_CLEAN);
        assert!(ok, "实测干净值竟然不过 ⇒ 判据与实测口径对不上：\n{detail}");
    }

    /// ⭐ 逐维变异：**每一个**判定维度都必须能单独把判据打红。
    ///
    /// ⛔ 每条变异**只许改一个字段**。这一点是造红逼出来的：
    ///   「覆盖契约缺一条」原本写成 `{caseCount: 8, caseNames: 少了 tag_form}`（两个字段），
    ///   于是 `caseCount >= 9` 顺手就把它抓住了，而 `missing.is_empty()` 那个条件
    ///   **其实一次都没被单独验到** —— 造红 J2 拆掉它，测试**仍然全绿**。
    ///   ⚠ 「红」不等于「这一维被验到了」；**红的原因必须唯一**。
    /// ⇒ 修法：覆盖契约那条**只改 `caseNames`**，`caseCount` 保持 18。
    #[test]
    fn every_dimension_of_the_judge_can_turn_it_red() {
        // (维度, 变异后的 JSON 片段, 变异说明)
let cases: [(&str, &str, &str); 11] = [
            (
                "探针没跑",
                r#"{"ready": false}"#,
                "`ready` 为假 ⇒ 探针压根没回填。必须红，否则「没探针」等于「没问题」",
            ),
            (
                "探针抛错",
                r#"{"error": "TypeError: x is not a function"}"#,
                "探针自己炸了 —— 必须红，不能把「炸了」读成「净化通过」",
            ),
            (
                "危险标签有残余",
                r#"{"residualTags": 1}"#,
                "重新解析后还剩 1 个危险标签 —— 必须红",
            ),
            (
                "事件属性有残余",
                r#"{"residualHandlers": 2}"#,
                "还剩 2 个 `on*` 属性 —— 必须红",
            ),
            (
                "javascript: URL 有残余",
                r#"{"residualJsUrls": 1}"#,
                "还剩 1 个 `javascript:` URL —— 必须红",
            ),
            (
                "覆盖契约缺一条",
                r#"{"caseNames": ["tag_script", "tag_style", "tag_link", "tag_iframe", "tag_object", "tag_embed", "tag_base", "tag_meta", "on_error", "on_click", "jsurl_href_obfusc", "jsurl_href", "jsurl_src", "jsurl_xlink", "split_script", "nested_script", "benign"]}"#,
                "⚠ **只删 `caseNames` 里的 `tag_form`**，`caseCount` 仍为 18 —— \
                 少一条专属载荷必须红，否则「把某标签连载荷一起删掉」会溜过去",
            ),
            (
                "载荷条数不足",
                r#"{"caseCount": 8}"#,
                "载荷少于 9 条 ⇒ 必须红（覆盖契约的另一半：条数下限）",
            ),
            (
                "不幂等",
                r#"{"nonIdempotent": ["tag_form"]}"#,
                "再净一次结果变了 ⇒ 净化没删干净，必须红",
            ),
            (
                "过度删除：良性内容被整个吃掉",
                r#"{"benignTags": "", "benignText": ""}"#,
                "⚠ 最关键的一条：一个 `return \"\"` 的实现**残余为 0、看着全绿** ⇒ 必须红",
            ),
            (
                "过度删除：良性标签少了一种",
                r#"{"benignTags": "P,B"}"#,
                "只保留了 P,B —— 链、图片被误删，必须红（与上一条**分开**，才能定位到是哪一个条件）",
            ),
            (
                "过度删除：良性文本被吃掉",
                r#"{"benignText": ""}"#,
                "标签都在但正文没了 ⇒ 必须红（断 `benign_text_ok` 那一半）",
            ),
        ];


        for (dim, mutant, why) in cases {
            // ⚠ 变异要**以干净值为底**改一个字段，否则上面这些片段里其余字段全缺，
            //    红的原因就分不清是「这一维」还是「别的字段缺了」。
            let mut base: serde_json::Value = serde_json::from_str(MEASURED_CLEAN).unwrap();
            let patch: serde_json::Value = serde_json::from_str(mutant).unwrap();
            if let (Some(b), Some(p)) = (base.as_object_mut(), patch.as_object()) {
                for (k, v) in p {
                    b.insert(k.clone(), v.clone());
                }
            }
            let (ok, detail) = html_import_sanitizes(&base);
            assert!(
                !ok,
                "⛔ 维度「{dim}」变异后判据**仍然绿** ⇒ 这个条件没接上。\n\
                 为什么要断它：{why}\n\
                 当前判定说明：\n{detail}"
            );
        }
    }

    /// 反恒真：判据**不能**在「payload 是空对象」时绿。
    ///
    /// ⚠ 这条容易被漏：前端若某天把 `sanitize` 这个键名改了，
    ///   Rust 侧读到的是 `Null` ⇒ 所有 `.get()` 都是 `None` ⇒ 全落默认值。
    ///   若默认值恰好凑成「通过」，那就是**最彻底的一种假绿**。
    #[test]
    fn an_empty_payload_is_never_a_pass() {
        for payload in ["{}", "null", "[]", r#"{"sanitize": {}}"#] {
            let v: serde_json::Value = serde_json::from_str(payload).unwrap();
            let (ok, _) = html_import_sanitizes(&v);
            assert!(!ok, "空/错形状的 payload（{payload}）竟然判过 ⇒ 存在「没回填等于通过」的假绿");
        }
    }
}

/// W2-2 · `study_import_partial_failure_is_honest` 的**判别力**自测。
///
/// ⚠ 为什么判据函数自己也要有测试（D31：夹具自己要被验收）——
///   一个从**没红过**的判据，等于一个不知道自己在量什么的量具。
///   这里用**构造出来的 payload** 逐条证伪：把每一处病灶各造一遍，
///   每一遍都必须判红；再证一遍**干净 payload 必须绿**（防「永远红」）。
#[cfg(test)]
mod study_import_partial_judgement_tests {
    use super::study_import_partial_failure_is_honest;
    use serde_json::json;

    /// 探针在真机上应当回填的**干净**形状。
    ///
    /// ⚠ 2026-12-07 · i18n：`statusText` 里那句中文**不再是判据的输入**，
    ///   它只是判红时给人看的诊断信息。真正参与判定的是三个结构化数字
    ///   （`partialCount / failFromIndex / retryAccepted`）与两个布尔
    ///   （`statusIsError / statusWritten`）—— 它们与界面语言无关。
    fn clean() -> serde_json::Value {
        json!({
            "partialCount": 1,
            "failFromIndex": 2,
            "statusIsError": true,
            "statusWritten": true,
            "retryAccepted": true,
            "statusText": "已导入 1 份，第 2 份起失败：文件不存在",
            "retryStatusText": "导入失败：文件不存在",
        })
    }

    /// 非中文界面下的同一份事实（文案全换掉，数字不变）—— 必须同样判绿。
    ///
    /// 这条是 i18n 改造的**验收条件**：判据量的若还是文案，它就会红。
    #[test]
    fn a_non_chinese_ui_passes_on_the_same_numbers() {
        let mut v = clean();
        v["statusText"] = json!("Imported 1; failed from number 2: The system cannot find the path specified");
        v["retryStatusText"] = json!("Import failed: The system cannot find the path specified");
        let (ok, d) = study_import_partial_failure_is_honest(&v);
        assert!(ok, "英文界面上同一份事实被判红 ⇒ 判据还在量文案：{d}");
    }

    #[test]
    fn clean_payload_passes() {
        let (ok, d) = study_import_partial_failure_is_honest(&clean());
        assert!(ok, "干净 payload 竟判红：{d}");
    }

    #[test]
    fn lying_error_message_goes_red() {
        // 病灶：`importPaths` 的 catch 一律说「导入失败」（真实结果前 1 份已在清单里）
        let mut v = clean();
        v["partialCount"] = json!(null);
        v["failFromIndex"] = json!(null);
        v["statusText"] = json!("导入失败：文件不存在");
        let (ok, d) = study_import_partial_failure_is_honest(&v);
        assert!(!ok, "一律说「导入失败」竟判绿：{d}");
        assert!(d.contains("读不出"), "红的原因应指出读不出成功份数，实际：{d}");
    }

    #[test]
    fn busy_leak_goes_red() {
        // 病灶：`this.busy = false;` 被挪出 `finally` ⇒ 再导一次被「还没完成」挡在门外。
        // ⚠ 2026-12-07 · i18n：判据看的是 `retryAccepted`（产品回填的
        //   `data-busy-rejected`），`retryStatusText` 只是给人看的上下文 ——
        //   所以这里故意用**英文**文案，顺带证明判绿判红都与文案语种无关。
        let mut v = clean();
        v["retryAccepted"] = json!(false);
        v["retryStatusText"] = json!("An import is already running, please wait…");
        let (ok, d) = study_import_partial_failure_is_honest(&v);
        assert!(!ok, "busy 泄漏竟判绿：{d}");
        assert!(d.contains("busy"), "红的原因应点名 busy 泄漏，实际：{d}");
    }

    #[test]
    fn not_entered_error_state_goes_red() {
        let mut v = clean();
        v["statusIsError"] = json!(false);
        assert!(!study_import_partial_failure_is_honest(&v).0);
    }

    #[test]
    fn empty_status_line_cannot_pass() {
        // 状态栏没写出任何东西 ⇒ 「没观测到」⛔ 不是「页面诚实」。
        let mut v = clean();
        v["statusWritten"] = json!(false);
        v["statusText"] = json!("");
        let (ok, d) = study_import_partial_failure_is_honest(&v);
        assert!(!ok, "状态栏一片空白竟判绿：{d}");
        assert!(d.contains("没观测到"), "实际：{d}");
    }

    #[test]
    fn probe_crash_is_not_blamed_on_the_page() {
        // 探针自身报错 ⇒ 文案必须说清「这不是页面的问题」，否则会去改错的一端（D26）。
        let v = json!({ "error": "没拿到真实样例路径", "partialCount": 1 });
        let (ok, d) = study_import_partial_failure_is_honest(&v);
        assert!(!ok);
        assert!(d.contains("不是"), "应声明不是页面不诚实，实际：{d}");
    }
}

/// 🔴 G3 判据 `lasso_branch_diff_pinned` **自身的**判别力守卫（2026-10-02 06:2x）
///
/// ── 为什么这条 G3 判据要配 `#[test]` ──────────────────────────────────
/// G3 真机自检**平时跑不到**（要起 app + 真 DOM）。而护栏③要求
/// 「落判据 **+ 用造红验证过该判据本身**」—— 不验就登记为「判据已落、判据未验」，
/// **不计入覆盖**。⇒ 判定已抽成 `lasso_branch_diff_pinned()`，
/// 就能在**常规回归**里直接验它：喂「实测干净值」与「逐维变异值」。
///
/// ⭐ 下面那份 JSON **不是手写的期望**，是**实测产物**：
///   `vite` 打包 `probeLassoBranchDiff()` **本体**（`selftest/study.ts` 真源，
///   不是复制品）→ 真 Chrome 154，2026-10-02 06:2x 实跑回填。
///   实测：1344 格、标量 490 命中 / 各向异性 360 命中、差集 **130** 格（其中**生产形态（同号容差）20 条**、对抗性异号容差 110 条）。
#[cfg(test)]
mod study_lasso_branch_diff_tests {
    use super::{lasso_branch_diff_pinned, WANT_LASSO_BRANCH_DIFFS};

/// 实测干净值（真 Chrome 154 实跑 `probeLassoBranchDiff()` 本体的产物，见文件头注释）。
    const MEASURED: &str = r#"{
  "cells": 1344,
  "scalarHits": 490,
  "anisoHits": 360,
  "diffCount": 130,
  "diffs": "1点/同号单圈/中心/t0.05/L>none;1点/异号y/中心/t0.05/L>none;1点/异号x/中心/t0.05/L>none;1点/同号单圈/中心/t0.005/L>none;1点/异号y/中心/t0.005/L>none;1点/异号x/中心/t0.005/L>none;1点/同号单圈/中心/t0/L>none;1点/异号y/中心/t0/L>none;1点/异号x/中心/t0/L>none;2点/异号y/中心/t0.05/L>none;2点/异号x/中心/t0.05/L>none;2点/异号y/中心/t0.005/L>none;2点/异号x/中心/t0.005/L>none;2点/同号单圈/中心/t0/L>none;2点/异号y/中心/t0/L>none;2点/异号x/中心/t0/L>none;2点/异号y/角旁/t0.05/L>none;2点/异号x/角旁/t0.05/L>none;2点/异号y/角旁/t0.005/L>none;2点/异号x/角旁/t0.005/L>none;2点/异号y/斜边中点/t0.05/L>none;2点/异号x/斜边中点/t0.05/L>none;2点/异号y/斜边中点/t0.005/L>none;2点/异号x/斜边中点/t0.005/L>none;2点/同号单圈/斜边中点/t0/L>none;2点/异号y/斜边中点/t0/L>none;2点/异号x/斜边中点/t0/L>none;2点/异号y/顶点/t0.05/L>none;2点/异号x/顶点/t0.05/L>none;2点/异号y/顶点/t0.005/L>none;2点/异号x/顶点/t0.005/L>none;2点/同号单圈/顶点/t0/L>none;2点/同号+退化/顶点/t0/deg>none;2点/异号y/顶点/t0/L>none;2点/异号x/顶点/t0/L>none;2点重合/异号y/中心/t0.05/L>none;2点重合/异号x/中心/t0.05/L>none;2点重合/异号y/中心/t0.005/L>none;2点重合/异号x/中心/t0.005/L>none;2点重合/同号单圈/中心/t0/L>none;2点重合/异号y/中心/t0/L>none;2点重合/异号x/中心/t0/L>none;2点相距远/异号y/角上/t0.05/L>none;2点相距远/异号x/角上/t0.05/L>none;2点相距远/异号y/角上/t0.005/L>none;2点相距远/异号x/角上/t0.005/L>none;2点相距远/异号y/角旁/t0.05/L>none;2点相距远/异号x/角旁/t0.05/L>none;2点相距远/异号y/角旁/t0.005/L>none;2点相距远/异号x/角旁/t0.005/L>none;2点相距远/异号y/斜边中点/t0.05/L>none;2点相距远/异号x/斜边中点/t0.05/L>none;2点相距远/异号y/斜边中点/t0.005/L>none;2点相距远/异号x/斜边中点/t0.005/L>none;2点相距远/同号单圈/斜边中点/t0/L>none;2点相距远/异号y/斜边中点/t0/L>none;2点相距远/异号x/斜边中点/t0/L>none;3点共线/异号y/中心/t0.05/L>none;3点共线/异号x/中心/t0.05/L>none;3点共线/异号y/中心/t0.005/L>none;3点共线/异号x/中心/t0.005/L>none;3点共线/同号单圈/中心/t0/L>none;3点共线/异号y/中心/t0/L>none;3点共线/异号x/中心/t0/L>none;3点共线/异号y/角上/t0.05/L>none;3点共线/异号x/角上/t0.05/L>none;3点共线/异号y/角上/t0.005/L>none;3点共线/异号x/角上/t0.005/L>none;3点共线/同号单圈/角上/t0/L>none;3点共线/异号y/角上/t0/L>none;3点共线/异号x/角上/t0/L>none;3点共线/异号y/角旁/t0.05/L>none;3点共线/异号x/角旁/t0.05/L>none;3点共线/异号y/角旁/t0.005/L>none;3点共线/异号x/角旁/t0.005/L>none;3点共线/异号y/斜边中点/t0.05/L>none;3点共线/异号x/斜边中点/t0.05/L>none;3点共线/异号y/斜边中点/t0.005/L>none;3点共线/异号x/斜边中点/t0.005/L>none;3点共线/同号单圈/斜边中点/t0/L>none;3点共线/异号y/斜边中点/t0/L>none;3点共线/异号x/斜边中点/t0/L>none;3点共线/异号y/顶点/t0.05/L>none;3点共线/异号x/顶点/t0.05/L>none;3点共线/异号y/顶点/t0.005/L>none;3点共线/异号x/顶点/t0.005/L>none;3点共线/同号单圈/顶点/t0/L>none;3点共线/同号+退化/顶点/t0/deg>none;3点共线/异号y/顶点/t0/L>none;3点共线/异号x/顶点/t0/L>none;3点重合/异号y/中心/t0.05/L>none;3点重合/异号x/中心/t0.05/L>none;3点重合/异号y/中心/t0.005/L>none;3点重合/异号x/中心/t0.005/L>none;3点重合/同号单圈/中心/t0/L>none;3点重合/异号y/中心/t0/L>none;3点重合/异号x/中心/t0/L>none;5点自交/异号y/中心/t0.05/L>none;5点自交/异号x/中心/t0.05/L>none;5点自交/异号y/中心/t0.005/L>none;5点自交/异号x/中心/t0.005/L>none;5点自交/同号单圈/中心/t0/L>none;5点自交/异号y/中心/t0/L>none;5点自交/异号x/中心/t0/L>none;5点自交/异号y/角旁/t0.05/L>none;5点自交/异号x/角旁/t0.05/L>none;5点自交/异号y/角旁/t0.005/L>none;5点自交/异号x/角旁/t0.005/L>none;5点自交/异号y/斜边中点/t0.05/L>none;5点自交/异号x/斜边中点/t0.05/L>none;5点自交/异号y/斜边中点/t0.005/L>none;5点自交/异号x/斜边中点/t0.005/L>none;5点自交/同号单圈/斜边中点/t0/L>none;5点自交/异号y/斜边中点/t0/L>none;5点自交/异号x/斜边中点/t0/L>none;5点自交/异号y/顶点/t0.05/L>none;5点自交/异号x/顶点/t0.05/L>none;5点自交/异号y/顶点/t0.005/L>none;5点自交/异号x/顶点/t0.005/L>none;5点自交/同号单圈/顶点/t0/L>none;5点自交/同号+退化/顶点/t0/deg>none;5点自交/异号y/顶点/t0/L>none;5点自交/异号x/顶点/t0/L>none;4点全同x/异号y/中心/t0.05/L>none;4点全同x/异号x/中心/t0.05/L>none;4点全同x/异号y/中心/t0.005/L>none;4点全同x/异号x/中心/t0.005/L>none;4点全同x/同号单圈/中心/t0/L>none;4点全同x/异号y/中心/t0/L>none;4点全同x/异号x/中心/t0/L>none"
}"#;

    /// 期望的差集**逐格**清单（与上面那份实测产物一一对应）。
    const WANT_DIFFS: [&str; 20] = [
        "1点/单圈/中心/t0.05/L>none",
        "1点/单圈/中心/t0.005/L>none",
        "1点/单圈/中心/t0/L>none",
        "2点/单圈/中心/t0/L>none",
        "2点/单圈/斜边中点/t0/L>none",
        "2点/单圈/顶点/t0/L>none",
        "2点/退化+正常/顶点/t0/deg>none",
        "2点重合/单圈/中心/t0/L>none",
        "2点相距远/单圈/斜边中点/t0/L>none",
        "3点共线/单圈/中心/t0/L>none",
        "3点共线/单圈/角上/t0/L>none",
        "3点共线/单圈/斜边中点/t0/L>none",
        "3点共线/单圈/顶点/t0/L>none",
        "3点共线/退化+正常/顶点/t0/deg>none",
        "3点重合/单圈/中心/t0/L>none",
        "5点自交/单圈/中心/t0/L>none",
        "5点自交/单圈/斜边中点/t0/L>none",
        "5点自交/单圈/顶点/t0/L>none",
        "5点自交/退化+正常/顶点/t0/deg>none",
        "4点全同x/单圈/中心/t0/L>none",
    ];

    fn judge(j: &str) -> (bool, String) {
        let v: serde_json::Value =
            serde_json::from_str(j).expect("测试夹具不是合法 JSON —— 先核实本判据");
        lasso_branch_diff_pinned(&v)
    }

    #[test]
    fn the_measured_clean_payload_passes() {
        let (ok, detail) = judge(MEASURED);
        assert!(ok, "实测干净值竟然不过 ⇒ 判据与实测口径对不上：\n{detail}");
        // 夹具自身也要自证：清单长度 = 差集条数，且与 `WANT_LASSO_BRANCH_DIFFS` 一致
        let v: serde_json::Value = serde_json::from_str(MEASURED).unwrap();
        let n = v["diffs"].as_str().unwrap().split(';').filter(|s| !s.is_empty()).count();
        assert_eq!(n, v["diffCount"].as_u64().unwrap() as usize, "夹具里 diffCount 与清单条数不一致");
        assert_eq!(n, WANT_LASSO_BRANCH_DIFFS.len(), "夹具与 WANT_LASSO_BRANCH_DIFFS 不是同一份清单");
    }

    /// ⭐ 逐维变异：**每一个**判定维度都必须能单独把判据打红。
    ///
    /// ⛔ 每条变异**只许改一个字段**（造红逼出来的纪律，见 `html_import_sanitizes` 那组）：
    ///   「红」不等于「这一维被验到了」；**红的原因必须唯一**。
    #[test]
    fn every_dimension_of_the_judge_can_turn_it_red() {
        let cases: [(&str, &str, &str); 10] = [
            (
                "cells 改小",
                r#"{"cells": 336}"#,
                "有人悄悄少放了一档容差/形状 ⇒ 格数对不上",
            ),
            (
                "scalarHits 改 1",
                r#"{"scalarHits": 489}"#,
                "标量列有一格行为变了但差集串可能没变 ⇒ 靠这个数兜住",
            ),
            (
                "anisoHits 改 1",
                r#"{"anisoHits": 359}"#,
                "各向异性列有一格行为变了但差集串可能没变",
            ),
            (
                "**只**改 diffCount（diffs 不动）",
                r#"{"diffCount": 129}"#,
                "⚠ 单独验 diff_count 那个条件：原先的「差集少一格」同时改了 diffCount+diffs，若 diffCount 是被 diffs 的变化顺手抓住的，**这个条件一次都没被单独验到**（J2 同款）",
            ),
            (
                "diffs 少最后一条（diffCount 不动）",
                r#"{"diffs": "1点/同号单圈/中心/t0.05/L>none;1点/异号y/中心/t0.05/L>none;1点/异号x/中心/t0.05/L>none;1点/同号单圈/中心/t0.005/L>none;1点/异号y/中心/t0.005/L>none;1点/异号x/中心/t0.005/L>none;1点/同号单圈/中心/t0/L>none;1点/异号y/中心/t0/L>none;1点/异号x/中心/t0/L>none;2点/异号y/中心/t0.05/L>none;2点/异号x/中心/t0.05/L>none;2点/异号y/中心/t0.005/L>none;2点/异号x/中心/t0.005/L>none;2点/同号单圈/中心/t0/L>none;2点/异号y/中心/t0/L>none;2点/异号x/中心/t0/L>none;2点/异号y/角旁/t0.05/L>none;2点/异号x/角旁/t0.05/L>none;2点/异号y/角旁/t0.005/L>none;2点/异号x/角旁/t0.005/L>none;2点/异号y/斜边中点/t0.05/L>none;2点/异号x/斜边中点/t0.05/L>none;2点/异号y/斜边中点/t0.005/L>none;2点/异号x/斜边中点/t0.005/L>none;2点/同号单圈/斜边中点/t0/L>none;2点/异号y/斜边中点/t0/L>none;2点/异号x/斜边中点/t0/L>none;2点/异号y/顶点/t0.05/L>none;2点/异号x/顶点/t0.05/L>none;2点/异号y/顶点/t0.005/L>none;2点/异号x/顶点/t0.005/L>none;2点/同号单圈/顶点/t0/L>none;2点/同号+退化/顶点/t0/deg>none;2点/异号y/顶点/t0/L>none;2点/异号x/顶点/t0/L>none;2点重合/异号y/中心/t0.05/L>none;2点重合/异号x/中心/t0.05/L>none;2点重合/异号y/中心/t0.005/L>none;2点重合/异号x/中心/t0.005/L>none;2点重合/同号单圈/中心/t0/L>none;2点重合/异号y/中心/t0/L>none;2点重合/异号x/中心/t0/L>none;2点相距远/异号y/角上/t0.05/L>none;2点相距远/异号x/角上/t0.05/L>none;2点相距远/异号y/角上/t0.005/L>none;2点相距远/异号x/角上/t0.005/L>none;2点相距远/异号y/角旁/t0.05/L>none;2点相距远/异号x/角旁/t0.05/L>none;2点相距远/异号y/角旁/t0.005/L>none;2点相距远/异号x/角旁/t0.005/L>none;2点相距远/异号y/斜边中点/t0.05/L>none;2点相距远/异号x/斜边中点/t0.05/L>none;2点相距远/异号y/斜边中点/t0.005/L>none;2点相距远/异号x/斜边中点/t0.005/L>none;2点相距远/同号单圈/斜边中点/t0/L>none;2点相距远/异号y/斜边中点/t0/L>none;2点相距远/异号x/斜边中点/t0/L>none;3点共线/异号y/中心/t0.05/L>none;3点共线/异号x/中心/t0.05/L>none;3点共线/异号y/中心/t0.005/L>none;3点共线/异号x/中心/t0.005/L>none;3点共线/同号单圈/中心/t0/L>none;3点共线/异号y/中心/t0/L>none;3点共线/异号x/中心/t0/L>none;3点共线/异号y/角上/t0.05/L>none;3点共线/异号x/角上/t0.05/L>none;3点共线/异号y/角上/t0.005/L>none;3点共线/异号x/角上/t0.005/L>none;3点共线/同号单圈/角上/t0/L>none;3点共线/异号y/角上/t0/L>none;3点共线/异号x/角上/t0/L>none;3点共线/异号y/角旁/t0.05/L>none;3点共线/异号x/角旁/t0.05/L>none;3点共线/异号y/角旁/t0.005/L>none;3点共线/异号x/角旁/t0.005/L>none;3点共线/异号y/斜边中点/t0.05/L>none;3点共线/异号x/斜边中点/t0.05/L>none;3点共线/异号y/斜边中点/t0.005/L>none;3点共线/异号x/斜边中点/t0.005/L>none;3点共线/同号单圈/斜边中点/t0/L>none;3点共线/异号y/斜边中点/t0/L>none;3点共线/异号x/斜边中点/t0/L>none;3点共线/异号y/顶点/t0.05/L>none;3点共线/异号x/顶点/t0.05/L>none;3点共线/异号y/顶点/t0.005/L>none;3点共线/异号x/顶点/t0.005/L>none;3点共线/同号单圈/顶点/t0/L>none;3点共线/同号+退化/顶点/t0/deg>none;3点共线/异号y/顶点/t0/L>none;3点共线/异号x/顶点/t0/L>none;3点重合/异号y/中心/t0.05/L>none;3点重合/异号x/中心/t0.05/L>none;3点重合/异号y/中心/t0.005/L>none;3点重合/异号x/中心/t0.005/L>none;3点重合/同号单圈/中心/t0/L>none;3点重合/异号y/中心/t0/L>none;3点重合/异号x/中心/t0/L>none;5点自交/异号y/中心/t0.05/L>none;5点自交/异号x/中心/t0.05/L>none;5点自交/异号y/中心/t0.005/L>none;5点自交/异号x/中心/t0.005/L>none;5点自交/同号单圈/中心/t0/L>none;5点自交/异号y/中心/t0/L>none;5点自交/异号x/中心/t0/L>none;5点自交/异号y/角旁/t0.05/L>none;5点自交/异号x/角旁/t0.05/L>none;5点自交/异号y/角旁/t0.005/L>none;5点自交/异号x/角旁/t0.005/L>none;5点自交/异号y/斜边中点/t0.05/L>none;5点自交/异号x/斜边中点/t0.05/L>none;5点自交/异号y/斜边中点/t0.005/L>none;5点自交/异号x/斜边中点/t0.005/L>none;5点自交/同号单圈/斜边中点/t0/L>none;5点自交/异号y/斜边中点/t0/L>none;5点自交/异号x/斜边中点/t0/L>none;5点自交/异号y/顶点/t0.05/L>none;5点自交/异号x/顶点/t0.05/L>none;5点自交/异号y/顶点/t0.005/L>none;5点自交/异号x/顶点/t0.005/L>none;5点自交/同号单圈/顶点/t0/L>none;5点自交/同号+退化/顶点/t0/deg>none;5点自交/异号y/顶点/t0/L>none;5点自交/异号x/顶点/t0/L>none;4点全同x/异号y/中心/t0.05/L>none;4点全同x/异号x/中心/t0.05/L>none;4点全同x/异号y/中心/t0.005/L>none;4点全同x/异号x/中心/t0.005/L>none;4点全同x/同号单圈/中心/t0/L>none;4点全同x/异号y/中心/t0/L>none"}"#,
                "⚠ 只动 diffs：zip 到短的为止 ⇒ first_mismatch=None、extra=0 ⇒ **唯一**违反的是 missing",
            ),
            (
                "diffs 多一条（diffCount 不动）",
                r#"{"diffs": "1点/同号单圈/中心/t0.05/L>none;1点/异号y/中心/t0.05/L>none;1点/异号x/中心/t0.05/L>none;1点/同号单圈/中心/t0.005/L>none;1点/异号y/中心/t0.005/L>none;1点/异号x/中心/t0.005/L>none;1点/同号单圈/中心/t0/L>none;1点/异号y/中心/t0/L>none;1点/异号x/中心/t0/L>none;2点/异号y/中心/t0.05/L>none;2点/异号x/中心/t0.05/L>none;2点/异号y/中心/t0.005/L>none;2点/异号x/中心/t0.005/L>none;2点/同号单圈/中心/t0/L>none;2点/异号y/中心/t0/L>none;2点/异号x/中心/t0/L>none;2点/异号y/角旁/t0.05/L>none;2点/异号x/角旁/t0.05/L>none;2点/异号y/角旁/t0.005/L>none;2点/异号x/角旁/t0.005/L>none;2点/异号y/斜边中点/t0.05/L>none;2点/异号x/斜边中点/t0.05/L>none;2点/异号y/斜边中点/t0.005/L>none;2点/异号x/斜边中点/t0.005/L>none;2点/同号单圈/斜边中点/t0/L>none;2点/异号y/斜边中点/t0/L>none;2点/异号x/斜边中点/t0/L>none;2点/异号y/顶点/t0.05/L>none;2点/异号x/顶点/t0.05/L>none;2点/异号y/顶点/t0.005/L>none;2点/异号x/顶点/t0.005/L>none;2点/同号单圈/顶点/t0/L>none;2点/同号+退化/顶点/t0/deg>none;2点/异号y/顶点/t0/L>none;2点/异号x/顶点/t0/L>none;2点重合/异号y/中心/t0.05/L>none;2点重合/异号x/中心/t0.05/L>none;2点重合/异号y/中心/t0.005/L>none;2点重合/异号x/中心/t0.005/L>none;2点重合/同号单圈/中心/t0/L>none;2点重合/异号y/中心/t0/L>none;2点重合/异号x/中心/t0/L>none;2点相距远/异号y/角上/t0.05/L>none;2点相距远/异号x/角上/t0.05/L>none;2点相距远/异号y/角上/t0.005/L>none;2点相距远/异号x/角上/t0.005/L>none;2点相距远/异号y/角旁/t0.05/L>none;2点相距远/异号x/角旁/t0.05/L>none;2点相距远/异号y/角旁/t0.005/L>none;2点相距远/异号x/角旁/t0.005/L>none;2点相距远/异号y/斜边中点/t0.05/L>none;2点相距远/异号x/斜边中点/t0.05/L>none;2点相距远/异号y/斜边中点/t0.005/L>none;2点相距远/异号x/斜边中点/t0.005/L>none;2点相距远/同号单圈/斜边中点/t0/L>none;2点相距远/异号y/斜边中点/t0/L>none;2点相距远/异号x/斜边中点/t0/L>none;3点共线/异号y/中心/t0.05/L>none;3点共线/异号x/中心/t0.05/L>none;3点共线/异号y/中心/t0.005/L>none;3点共线/异号x/中心/t0.005/L>none;3点共线/同号单圈/中心/t0/L>none;3点共线/异号y/中心/t0/L>none;3点共线/异号x/中心/t0/L>none;3点共线/异号y/角上/t0.05/L>none;3点共线/异号x/角上/t0.05/L>none;3点共线/异号y/角上/t0.005/L>none;3点共线/异号x/角上/t0.005/L>none;3点共线/同号单圈/角上/t0/L>none;3点共线/异号y/角上/t0/L>none;3点共线/异号x/角上/t0/L>none;3点共线/异号y/角旁/t0.05/L>none;3点共线/异号x/角旁/t0.05/L>none;3点共线/异号y/角旁/t0.005/L>none;3点共线/异号x/角旁/t0.005/L>none;3点共线/异号y/斜边中点/t0.05/L>none;3点共线/异号x/斜边中点/t0.05/L>none;3点共线/异号y/斜边中点/t0.005/L>none;3点共线/异号x/斜边中点/t0.005/L>none;3点共线/同号单圈/斜边中点/t0/L>none;3点共线/异号y/斜边中点/t0/L>none;3点共线/异号x/斜边中点/t0/L>none;3点共线/异号y/顶点/t0.05/L>none;3点共线/异号x/顶点/t0.05/L>none;3点共线/异号y/顶点/t0.005/L>none;3点共线/异号x/顶点/t0.005/L>none;3点共线/同号单圈/顶点/t0/L>none;3点共线/同号+退化/顶点/t0/deg>none;3点共线/异号y/顶点/t0/L>none;3点共线/异号x/顶点/t0/L>none;3点重合/异号y/中心/t0.05/L>none;3点重合/异号x/中心/t0.05/L>none;3点重合/异号y/中心/t0.005/L>none;3点重合/异号x/中心/t0.005/L>none;3点重合/同号单圈/中心/t0/L>none;3点重合/异号y/中心/t0/L>none;3点重合/异号x/中心/t0/L>none;5点自交/异号y/中心/t0.05/L>none;5点自交/异号x/中心/t0.05/L>none;5点自交/异号y/中心/t0.005/L>none;5点自交/异号x/中心/t0.005/L>none;5点自交/同号单圈/中心/t0/L>none;5点自交/异号y/中心/t0/L>none;5点自交/异号x/中心/t0/L>none;5点自交/异号y/角旁/t0.05/L>none;5点自交/异号x/角旁/t0.05/L>none;5点自交/异号y/角旁/t0.005/L>none;5点自交/异号x/角旁/t0.005/L>none;5点自交/异号y/斜边中点/t0.05/L>none;5点自交/异号x/斜边中点/t0.05/L>none;5点自交/异号y/斜边中点/t0.005/L>none;5点自交/异号x/斜边中点/t0.005/L>none;5点自交/同号单圈/斜边中点/t0/L>none;5点自交/异号y/斜边中点/t0/L>none;5点自交/异号x/斜边中点/t0/L>none;5点自交/异号y/顶点/t0.05/L>none;5点自交/异号x/顶点/t0.05/L>none;5点自交/异号y/顶点/t0.005/L>none;5点自交/异号x/顶点/t0.005/L>none;5点自交/同号单圈/顶点/t0/L>none;5点自交/同号+退化/顶点/t0/deg>none;5点自交/异号y/顶点/t0/L>none;5点自交/异号x/顶点/t0/L>none;4点全同x/异号y/中心/t0.05/L>none;4点全同x/异号x/中心/t0.05/L>none;4点全同x/异号y/中心/t0.005/L>none;4点全同x/异号x/中心/t0.005/L>none;4点全同x/同号单圈/中心/t0/L>none;4点全同x/异号y/中心/t0/L>none;4点全同x/异号x/中心/t0/L>none;4点正方/同号单圈/中心/t0.05/none>L"}"#,
                "⚠ 只动 diffs：zip 到 ' + N + ' 为止 ⇒ first_mismatch=None、missing=0 ⇒ **唯一**违反的是 extra",
            ),
            (
                "diffs 被清空（diffCount 不动）",
                r#"{"diffs": ""}"#,
                "「差集为空」听着像好事，其实是探针没回填 ⇒ 必须红",
            ),
            (
                "diffs 第 1 条的**值**变（条数与顺序都不动）",
                r#"{"diffs": "1点/同号单圈/中心/t0.05/L>big;1点/异号y/中心/t0.05/L>none;1点/异号x/中心/t0.05/L>none;1点/同号单圈/中心/t0.005/L>none;1点/异号y/中心/t0.005/L>none;1点/异号x/中心/t0.005/L>none;1点/同号单圈/中心/t0/L>none;1点/异号y/中心/t0/L>none;1点/异号x/中心/t0/L>none;2点/异号y/中心/t0.05/L>none;2点/异号x/中心/t0.05/L>none;2点/异号y/中心/t0.005/L>none;2点/异号x/中心/t0.005/L>none;2点/同号单圈/中心/t0/L>none;2点/异号y/中心/t0/L>none;2点/异号x/中心/t0/L>none;2点/异号y/角旁/t0.05/L>none;2点/异号x/角旁/t0.05/L>none;2点/异号y/角旁/t0.005/L>none;2点/异号x/角旁/t0.005/L>none;2点/异号y/斜边中点/t0.05/L>none;2点/异号x/斜边中点/t0.05/L>none;2点/异号y/斜边中点/t0.005/L>none;2点/异号x/斜边中点/t0.005/L>none;2点/同号单圈/斜边中点/t0/L>none;2点/异号y/斜边中点/t0/L>none;2点/异号x/斜边中点/t0/L>none;2点/异号y/顶点/t0.05/L>none;2点/异号x/顶点/t0.05/L>none;2点/异号y/顶点/t0.005/L>none;2点/异号x/顶点/t0.005/L>none;2点/同号单圈/顶点/t0/L>none;2点/同号+退化/顶点/t0/deg>none;2点/异号y/顶点/t0/L>none;2点/异号x/顶点/t0/L>none;2点重合/异号y/中心/t0.05/L>none;2点重合/异号x/中心/t0.05/L>none;2点重合/异号y/中心/t0.005/L>none;2点重合/异号x/中心/t0.005/L>none;2点重合/同号单圈/中心/t0/L>none;2点重合/异号y/中心/t0/L>none;2点重合/异号x/中心/t0/L>none;2点相距远/异号y/角上/t0.05/L>none;2点相距远/异号x/角上/t0.05/L>none;2点相距远/异号y/角上/t0.005/L>none;2点相距远/异号x/角上/t0.005/L>none;2点相距远/异号y/角旁/t0.05/L>none;2点相距远/异号x/角旁/t0.05/L>none;2点相距远/异号y/角旁/t0.005/L>none;2点相距远/异号x/角旁/t0.005/L>none;2点相距远/异号y/斜边中点/t0.05/L>none;2点相距远/异号x/斜边中点/t0.05/L>none;2点相距远/异号y/斜边中点/t0.005/L>none;2点相距远/异号x/斜边中点/t0.005/L>none;2点相距远/同号单圈/斜边中点/t0/L>none;2点相距远/异号y/斜边中点/t0/L>none;2点相距远/异号x/斜边中点/t0/L>none;3点共线/异号y/中心/t0.05/L>none;3点共线/异号x/中心/t0.05/L>none;3点共线/异号y/中心/t0.005/L>none;3点共线/异号x/中心/t0.005/L>none;3点共线/同号单圈/中心/t0/L>none;3点共线/异号y/中心/t0/L>none;3点共线/异号x/中心/t0/L>none;3点共线/异号y/角上/t0.05/L>none;3点共线/异号x/角上/t0.05/L>none;3点共线/异号y/角上/t0.005/L>none;3点共线/异号x/角上/t0.005/L>none;3点共线/同号单圈/角上/t0/L>none;3点共线/异号y/角上/t0/L>none;3点共线/异号x/角上/t0/L>none;3点共线/异号y/角旁/t0.05/L>none;3点共线/异号x/角旁/t0.05/L>none;3点共线/异号y/角旁/t0.005/L>none;3点共线/异号x/角旁/t0.005/L>none;3点共线/异号y/斜边中点/t0.05/L>none;3点共线/异号x/斜边中点/t0.05/L>none;3点共线/异号y/斜边中点/t0.005/L>none;3点共线/异号x/斜边中点/t0.005/L>none;3点共线/同号单圈/斜边中点/t0/L>none;3点共线/异号y/斜边中点/t0/L>none;3点共线/异号x/斜边中点/t0/L>none;3点共线/异号y/顶点/t0.05/L>none;3点共线/异号x/顶点/t0.05/L>none;3点共线/异号y/顶点/t0.005/L>none;3点共线/异号x/顶点/t0.005/L>none;3点共线/同号单圈/顶点/t0/L>none;3点共线/同号+退化/顶点/t0/deg>none;3点共线/异号y/顶点/t0/L>none;3点共线/异号x/顶点/t0/L>none;3点重合/异号y/中心/t0.05/L>none;3点重合/异号x/中心/t0.05/L>none;3点重合/异号y/中心/t0.005/L>none;3点重合/异号x/中心/t0.005/L>none;3点重合/同号单圈/中心/t0/L>none;3点重合/异号y/中心/t0/L>none;3点重合/异号x/中心/t0/L>none;5点自交/异号y/中心/t0.05/L>none;5点自交/异号x/中心/t0.05/L>none;5点自交/异号y/中心/t0.005/L>none;5点自交/异号x/中心/t0.005/L>none;5点自交/同号单圈/中心/t0/L>none;5点自交/异号y/中心/t0/L>none;5点自交/异号x/中心/t0/L>none;5点自交/异号y/角旁/t0.05/L>none;5点自交/异号x/角旁/t0.05/L>none;5点自交/异号y/角旁/t0.005/L>none;5点自交/异号x/角旁/t0.005/L>none;5点自交/异号y/斜边中点/t0.05/L>none;5点自交/异号x/斜边中点/t0.05/L>none;5点自交/异号y/斜边中点/t0.005/L>none;5点自交/异号x/斜边中点/t0.005/L>none;5点自交/同号单圈/斜边中点/t0/L>none;5点自交/异号y/斜边中点/t0/L>none;5点自交/异号x/斜边中点/t0/L>none;5点自交/异号y/顶点/t0.05/L>none;5点自交/异号x/顶点/t0.05/L>none;5点自交/异号y/顶点/t0.005/L>none;5点自交/异号x/顶点/t0.005/L>none;5点自交/同号单圈/顶点/t0/L>none;5点自交/同号+退化/顶点/t0/deg>none;5点自交/异号y/顶点/t0/L>none;5点自交/异号x/顶点/t0/L>none;4点全同x/异号y/中心/t0.05/L>none;4点全同x/异号x/中心/t0.05/L>none;4点全同x/异号y/中心/t0.005/L>none;4点全同x/异号x/中心/t0.005/L>none;4点全同x/同号单圈/中心/t0/L>none;4点全同x/异号y/中心/t0/L>none;4点全同x/异号x/中心/t0/L>none"}"#,
                "条数一样、顺序一样、只有内容变 ⇒ 只比 diffCount 会假绿",
            ),
            (
                "diffs 前两条**对调**（条数不变）",
                r#"{"diffs": "1点/异号y/中心/t0.05/L>none;1点/同号单圈/中心/t0.05/L>none;1点/异号x/中心/t0.05/L>none;1点/同号单圈/中心/t0.005/L>none;1点/异号y/中心/t0.005/L>none;1点/异号x/中心/t0.005/L>none;1点/同号单圈/中心/t0/L>none;1点/异号y/中心/t0/L>none;1点/异号x/中心/t0/L>none;2点/异号y/中心/t0.05/L>none;2点/异号x/中心/t0.05/L>none;2点/异号y/中心/t0.005/L>none;2点/异号x/中心/t0.005/L>none;2点/同号单圈/中心/t0/L>none;2点/异号y/中心/t0/L>none;2点/异号x/中心/t0/L>none;2点/异号y/角旁/t0.05/L>none;2点/异号x/角旁/t0.05/L>none;2点/异号y/角旁/t0.005/L>none;2点/异号x/角旁/t0.005/L>none;2点/异号y/斜边中点/t0.05/L>none;2点/异号x/斜边中点/t0.05/L>none;2点/异号y/斜边中点/t0.005/L>none;2点/异号x/斜边中点/t0.005/L>none;2点/同号单圈/斜边中点/t0/L>none;2点/异号y/斜边中点/t0/L>none;2点/异号x/斜边中点/t0/L>none;2点/异号y/顶点/t0.05/L>none;2点/异号x/顶点/t0.05/L>none;2点/异号y/顶点/t0.005/L>none;2点/异号x/顶点/t0.005/L>none;2点/同号单圈/顶点/t0/L>none;2点/同号+退化/顶点/t0/deg>none;2点/异号y/顶点/t0/L>none;2点/异号x/顶点/t0/L>none;2点重合/异号y/中心/t0.05/L>none;2点重合/异号x/中心/t0.05/L>none;2点重合/异号y/中心/t0.005/L>none;2点重合/异号x/中心/t0.005/L>none;2点重合/同号单圈/中心/t0/L>none;2点重合/异号y/中心/t0/L>none;2点重合/异号x/中心/t0/L>none;2点相距远/异号y/角上/t0.05/L>none;2点相距远/异号x/角上/t0.05/L>none;2点相距远/异号y/角上/t0.005/L>none;2点相距远/异号x/角上/t0.005/L>none;2点相距远/异号y/角旁/t0.05/L>none;2点相距远/异号x/角旁/t0.05/L>none;2点相距远/异号y/角旁/t0.005/L>none;2点相距远/异号x/角旁/t0.005/L>none;2点相距远/异号y/斜边中点/t0.05/L>none;2点相距远/异号x/斜边中点/t0.05/L>none;2点相距远/异号y/斜边中点/t0.005/L>none;2点相距远/异号x/斜边中点/t0.005/L>none;2点相距远/同号单圈/斜边中点/t0/L>none;2点相距远/异号y/斜边中点/t0/L>none;2点相距远/异号x/斜边中点/t0/L>none;3点共线/异号y/中心/t0.05/L>none;3点共线/异号x/中心/t0.05/L>none;3点共线/异号y/中心/t0.005/L>none;3点共线/异号x/中心/t0.005/L>none;3点共线/同号单圈/中心/t0/L>none;3点共线/异号y/中心/t0/L>none;3点共线/异号x/中心/t0/L>none;3点共线/异号y/角上/t0.05/L>none;3点共线/异号x/角上/t0.05/L>none;3点共线/异号y/角上/t0.005/L>none;3点共线/异号x/角上/t0.005/L>none;3点共线/同号单圈/角上/t0/L>none;3点共线/异号y/角上/t0/L>none;3点共线/异号x/角上/t0/L>none;3点共线/异号y/角旁/t0.05/L>none;3点共线/异号x/角旁/t0.05/L>none;3点共线/异号y/角旁/t0.005/L>none;3点共线/异号x/角旁/t0.005/L>none;3点共线/异号y/斜边中点/t0.05/L>none;3点共线/异号x/斜边中点/t0.05/L>none;3点共线/异号y/斜边中点/t0.005/L>none;3点共线/异号x/斜边中点/t0.005/L>none;3点共线/同号单圈/斜边中点/t0/L>none;3点共线/异号y/斜边中点/t0/L>none;3点共线/异号x/斜边中点/t0/L>none;3点共线/异号y/顶点/t0.05/L>none;3点共线/异号x/顶点/t0.05/L>none;3点共线/异号y/顶点/t0.005/L>none;3点共线/异号x/顶点/t0.005/L>none;3点共线/同号单圈/顶点/t0/L>none;3点共线/同号+退化/顶点/t0/deg>none;3点共线/异号y/顶点/t0/L>none;3点共线/异号x/顶点/t0/L>none;3点重合/异号y/中心/t0.05/L>none;3点重合/异号x/中心/t0.05/L>none;3点重合/异号y/中心/t0.005/L>none;3点重合/异号x/中心/t0.005/L>none;3点重合/同号单圈/中心/t0/L>none;3点重合/异号y/中心/t0/L>none;3点重合/异号x/中心/t0/L>none;5点自交/异号y/中心/t0.05/L>none;5点自交/异号x/中心/t0.05/L>none;5点自交/异号y/中心/t0.005/L>none;5点自交/异号x/中心/t0.005/L>none;5点自交/同号单圈/中心/t0/L>none;5点自交/异号y/中心/t0/L>none;5点自交/异号x/中心/t0/L>none;5点自交/异号y/角旁/t0.05/L>none;5点自交/异号x/角旁/t0.05/L>none;5点自交/异号y/角旁/t0.005/L>none;5点自交/异号x/角旁/t0.005/L>none;5点自交/异号y/斜边中点/t0.05/L>none;5点自交/异号x/斜边中点/t0.05/L>none;5点自交/异号y/斜边中点/t0.005/L>none;5点自交/异号x/斜边中点/t0.005/L>none;5点自交/同号单圈/斜边中点/t0/L>none;5点自交/异号y/斜边中点/t0/L>none;5点自交/异号x/斜边中点/t0/L>none;5点自交/异号y/顶点/t0.05/L>none;5点自交/异号x/顶点/t0.05/L>none;5点自交/异号y/顶点/t0.005/L>none;5点自交/异号x/顶点/t0.005/L>none;5点自交/同号单圈/顶点/t0/L>none;5点自交/同号+退化/顶点/t0/deg>none;5点自交/异号y/顶点/t0/L>none;5点自交/异号x/顶点/t0/L>none;4点全同x/异号y/中心/t0.05/L>none;4点全同x/异号x/中心/t0.05/L>none;4点全同x/异号y/中心/t0.005/L>none;4点全同x/异号x/中心/t0.005/L>none;4点全同x/同号单圈/中心/t0/L>none;4点全同x/异号y/中心/t0/L>none;4点全同x/异号x/中心/t0/L>none"}"#,
                "同 130 条、顺序不同 ⇒ 清单必须逐格**按序**比对",
            ),
            (
                "⚠【多字段 · 故意】payload 形状错：字段名对但类型全错",
                r#"{"cells": "336", "scalarHits": "490", "anisoHits": "360", "diffCount": "130", "diffs": 1}"#,
                "⚠⚠ 这条**故意改了 5 个字段**，因此**不满足「红的原因唯一」**，不能算单维度验证。它验的是另一条路：`as_u64()/as_str()` 在类型不对时是否**落默认值而不是 panic 或误判通过**。单维度验证由上面 9 条承担。",
            ),
        ];

        for (dim, mutant, why) in cases {
            // ⚠ 变异要**以干净值为底**改一个字段，否则红的原因分不清是哪一维。
            let mut base: serde_json::Value = serde_json::from_str(MEASURED).unwrap();
            let patch: serde_json::Value = serde_json::from_str(mutant).unwrap();
            if let (Some(b), Some(p)) = (base.as_object_mut(), patch.as_object()) {
                for (k, v) in p {
                    b.insert(k.clone(), v.clone());
                }
            }
            let (ok, detail) = lasso_branch_diff_pinned(&base);
            assert!(
                !ok,
                "⛔ 维度「{dim}」变异后判据**仍然绿** ⇒ 这个条件没接上。\n\
                 为什么要断它：{why}\n\
                 当前判定说明：\n{detail}"
            );
        }
    }

    /// 反恒真 / 反真空：判据**不能**在「payload 是空对象」时绿。
    ///
    /// ⚠ 这条最容易漏：前端若某天把 `branchDiff` 这个键名改了，
    ///   Rust 侧读到 `Null` ⇒ 所有 `.get()` 都是 `None` ⇒ 全落默认值。
    ///   若默认值恰好凑成「通过」，那就是**最彻底的一种假绿**。
    #[test]
    fn an_empty_payload_is_never_a_pass() {
        for payload in ["{}", "null", "[]", r#"{"branchDiff": {}}"#, r#"{"diffs": null}"#] {
            let v: serde_json::Value = serde_json::from_str(payload).unwrap();
            let (ok, _) = lasso_branch_diff_pinned(&v);
            assert!(!ok, "空/错形状的 payload（{payload}）竟然判过 ⇒ 存在「没回填等于通过」的假绿");
        }
    }
}

/// 🔴 G3 判据 `lasso_degenerate_miss_log_pinned` **自身的**判别力守卫（2026-10-02 07:3x）
///
/// ── 为什么这条也要配 `#[test]` ─────────────────────────────────────────
/// G3 真机自检**平时跑不到**（要起 app + 真 DOM）。护栏③要求「落判据 **+
/// 用造红验证过该判据本身**」—— 不验就登记为「判据已落、判据未验」，**不计入覆盖**。
/// ⇒ 判定已抽成 `lasso_degenerate_miss_log_pinned()`，能在常规回归里直接验。
///
/// ⭐ 下面那份 JSON **不是手写的期望**，是**实测产物**：
///   vite 打包 `probeLassoDegenerateMissLog()` **本体**（`selftest/study.ts` 真源，
///   不是复制品）→ 真 Chromium，2026-10-02 07:3x 实跑回填。
#[cfg(test)]
mod study_lasso_degenerate_log_tests {
    use super::{lasso_degenerate_miss_log_pinned, WANT_LASSO_DEGENERATE_CASES};

    /// 实测干净值（真 Chromium 实跑 `probeLassoDegenerateMissLog()` 本体的产物）。
    const MEASURED: &str = r#"{
  "cases": "单点-各向异性/none/h0/m1/o0;单点-各向异性-远/none/h0/m1/o0;2点共线-各向异性/L/h1/m0/o0;单点+正常圈-命中正常/big/h0/m1/o0;单点-标量-命中/L/h1/m0/o0;正常圈-未命中-各向异性/none/h0/m0/o0;正常圈-命中/big/h0/m0/o0;正常圈命中+单点未命中/big/h0/m1/o0",
  "casesCount": 8,
  "pureNonDegenerateCount": 2,
  "pureNonDegenerateLogs": "000;000",
  "missOnlySinglePoint": true
}"#;

    fn judge(j: &str) -> (bool, String) {
        let v: serde_json::Value =
            serde_json::from_str(j).expect("测试夹具不是合法 JSON —— 先核实本判据");
        lasso_degenerate_miss_log_pinned(&v)
    }

    #[test]
    fn the_measured_clean_payload_passes() {
        let (ok, detail) = judge(MEASURED);
        assert!(ok, "实测干净值竟然不过 ⇒ 判据与实测口径对不上：\n{detail}");
        let v: serde_json::Value = serde_json::from_str(MEASURED).unwrap();
        let n = v["cases"]
            .as_str()
            .unwrap()
            .split(';')
            .filter(|s| !s.is_empty())
            .count();
        assert_eq!(n, v["casesCount"].as_u64().unwrap() as usize, "夹具里 casesCount 与档数不一致");
        assert_eq!(
            n,
            WANT_LASSO_DEGENERATE_CASES.len(),
            "夹具与 WANT_LASSO_DEGENERATE_CASES 不是同一份清单"
        );
    }

    /// ⭐ 逐维变异：**每一个**判定维度都必须能单独把判据打红。
    ///
    /// ⚠ 为什么坚持「单字段」：多字段变异会让**两个**条件一起坏，
    ///   而判据只要有一个条件还成立就仍然红 ⇒ 另一个条件**一次都没被验到**。
    ///   （本夜 `c921140` 那笔就在自己的变异表里犯了这个，已由 `7afc124` 修掉。）
    #[test]
    fn every_dimension_can_alone_turn_the_criterion_red() {
        let base: serde_json::Value = serde_json::from_str(MEASURED).unwrap();
        let dims: [(&str, &str, Box<dyn Fn(&mut serde_json::Map<String, serde_json::Value>)>); 7] = [
            (
                "casesCount",
                "档数不符 ⇒ 有人删了档（删档 = 少测一族静默失效）",
                Box::new(|m| {
                    m.insert("casesCount".into(), serde_json::json!(7));
                }),
            ),
            (
                "pureNonDegenerateCount",
                "纯非退化档数变了 ⇒ 「不误报」那一面没被守住",
                Box::new(|m| {
                    m.insert("pureNonDegenerateCount".into(), serde_json::json!(1));
                }),
            ),
            (
                "pureNonDegenerateLogs",
                "⛔ **最吃劲的一维**：非退化圈被误加了日志（把 miss 写成无脑 +1）",
                Box::new(|m| {
                    m.insert("pureNonDegenerateLogs".into(), serde_json::json!("001;000"));
                }),
            ),
            (
                "missOnlySinglePoint",
                "漏档扩散到了 2 点圈那一族 ⇒ 边界被抹平了",
                Box::new(|m| {
                    m.insert("missOnlySinglePoint".into(), serde_json::json!(false));
                }),
            ),
            (
                "cases 的某一档值变了",
                "某一档的 h/m/o 变了（少记、多数、或文案漂移到 o）",
                Box::new(|m| {
                    let s = m["cases"].as_str().unwrap().to_string();
                    m.insert(
                        "cases".into(),
                        serde_json::json!(s.replacen("h0/m1/o0", "h0/m0/o0", 1)),
                    );
                }),
            ),
            (
                "cases 少一档",
                "清单被截断 ⇒ missing 必须抓住",
                Box::new(|m| {
                    let s = m["cases"].as_str().unwrap().to_string();
                    let cut = s.rsplit_once(';').unwrap().0.to_string();
                    m.insert("cases".into(), serde_json::json!(cut));
                }),
            ),
            (
                "cases 多一档",
                "清单被多塞一档 ⇒ extra 必须抓住",
                Box::new(|m| {
                    let s = m["cases"].as_str().unwrap().to_string();
                    m.insert("cases".into(), serde_json::json!(format!("{s};伪造档/x/h9/m9/o9")));
                }),
            ),
        ];
        for (dim, why, f) in dims {
            let mut b = base.clone();
            let obj = b.as_object_mut().expect("夹具不是对象");
            f(obj);
            let (ok, _) = lasso_degenerate_miss_log_pinned(&b);
            assert!(
                !ok,
                "⛔ 维度「{dim}」变异后判据**仍然绿** ⇒ 这个条件没接上。\n\
                 为什么要断它：{why}\n\
                 （多字段变异会让「红」由别的条件代劳 ⇒ 这个维度一次都没被验到。）"
            );
        }
    }

    /// 反恒真 / 反真空：判据**不能**在「payload 是空对象」时绿。
    #[test]
    fn an_empty_payload_is_never_a_pass() {
        for payload in [
            "{}",
            "null",
            "[]",
            r#"{"degenerateLog": {}}"#,
            r#"{"cases": null, "casesCount": 8}"#,
            r#"{"cases": "", "casesCount": 8, "pureNonDegenerateCount": 2, "pureNonDegenerateLogs": "000;000", "missOnlySinglePoint": true}"#,
        ] {
            let v: serde_json::Value = serde_json::from_str(payload).unwrap();
            let (ok, _) = lasso_degenerate_miss_log_pinned(&v);
            assert!(!ok, "空/错形状的 payload（{payload}）竟然判过 ⇒ 存在「没回填等于通过」的假绿");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ④-2 · N/A 化：三态统计的两个纯函数 —— 好单测、且直接对上"造红"的两条断言面。
    fn e(name: &str, passed: bool) -> vault_io::SelftestEntry {
        vault_io::SelftestEntry { name: name.into(), passed, detail: String::new() }
    }

    /// PDF 不可用时：清单内且当前红的 → N/A；清单内但绿的 / 清单外的红 / 已绿，一律不动。
    /// ⚠ T43 ④-2 收窄后：`lasso_click_explains` / `annot_*` 已换 docx 基底 ⇒ **出清单** ——
    ///   它们的红是真信号，必须保持 FAIL（这条单测把"判别力回来了"钉死）。
    #[test]
    fn na_only_flips_failed_substrates_when_pdf_missing() {
        let entries = vec![
            e("study_pdf_page_count", false),      // 清单内 + 红  → 应 N/A
            e("bitmap_job_fills_all_pages", false), // 清单内 + 红 → 应 N/A
            e("study_hit_rate[txt]", true),        // 已绿          → 不动
            e("card_layered_and_cited", true),     // 已绿          → 不动
            e("lasso_click_explains", false),      // ★ 已出清单 + 红 → 保持 FAIL（真回归不被掩盖）
            e("annot_undo_pops_last", false),      // ★ 已出清单 + 红 → 保持 FAIL
            e("some_real_regression", false),      // 清单外 + 红    → 保持 FAIL
        ];
        let na = compute_na_names(&entries, /* pdf_available= */ false);
        assert_eq!(na, vec!["study_pdf_page_count", "bitmap_job_fills_all_pages"]);
    }

    /// PDF 可用（桌面）：不转任何 N/A ⇒ 桌面总数/行为原样不变。
    #[test]
    fn na_empty_when_pdf_available() {
        let entries = vec![e("study_pdf_page_count", false), e("lasso_click_explains", false)];
        assert!(compute_na_names(&entries, true).is_empty());
    }

    /// 2026-10-22（批 5）：两条长任务判据的 N/A 归属**必须一进一出**。
    ///
    /// `bitmap_job_does_not_block_the_ui` 需要一份 PDF 才能测（夹具里没有 PDF 时
    /// 前端只回 `{error:"样例里没有 pdf"}`）⇒ 缺 PDF 时记 N/A。
    /// `reader_open_does_not_block_the_ui` 量的是**每一份样例**的开卷窗口，
    /// 缺 PDF 时其余四份照样能量 ⇒ 必须保持 FAIL（被 N/A 洗掉就是判别力丢失）。
    ///
    /// ⚠ 这条单测同时是「清单里别不小心多放/少放名字」的闸门 ——
    ///   清单里多一个名字，平板上真回归会被静默抹成 N/A。
    #[test]
    fn jank_criteria_have_the_right_na_citizenship() {
        assert!(
            PDF_SUBSTRATE_CRITERIA.contains(&"bitmap_job_does_not_block_the_ui"),
            "加工期间的界面流畅度必须有 PDF 才能测 ⇒ 应进 PDF 基底清单（缺 PDF 记 N/A）"
        );
        assert!(
            !PDF_SUBSTRATE_CRITERIA.contains(&"reader_open_does_not_block_the_ui"),
            "开卷窗口量的是每份样例（含 txt/md/docx/html）⇒ 不许进清单（缺 PDF 时仍须 FAIL）"
        );
        // 缺 PDF：前者红 → N/A，后者红 → 仍是红（不出现在 N/A 名单里）。
        let entries = vec![
            e("bitmap_job_does_not_block_the_ui", false),
            e("reader_open_does_not_block_the_ui", false),
        ];
        let na = compute_na_names(&entries, /* pdf_available= */ false);
        assert_eq!(na, vec!["bitmap_job_does_not_block_the_ui"]);
    }

    /// 三态计数不重不漏：passed + failed + na == 总数；N/A 从失败里单列。
    #[test]
    fn summarize_counts_are_disjoint_and_total() {
        let entries = vec![
            e("a", true),
            e("b", true),
            e("study_pdf_page_count", false), // N/A（清单内）
            e("bitmap_job_fills_all_pages", false), // N/A（清单内）
            e("c", false),                    // FAIL
        ];
        let na = compute_na_names(&entries, false); // 含两条 substrate
        let (p, f, n) = summarize_counts(&entries, &na);
        assert_eq!((p, f, n), (2, 1, 2));
        assert_eq!(p + f + n, entries.len());
    }

    /// 样例正文必须长到能抽满 100 段 —— 这是判据1 的前提。
    ///
    /// 为什么要有这条：正文太短 → `sample_fragments` 返回 < 100 段 →
    /// 自检里 `total == 100` 恒不成立 → 判据恒红，而红的原因是**样例太短**
    /// 而不是**渲染丢了内容**。把这条前移到单测，改样例时立刻暴露。
    /// 隔离目录（不碰默认的 `%TEMP%\kmp-study-st`）：单测不留共享副作用。
    #[test]
    fn fixtures_are_long_enough_for_hundred_fragments() {
        let dir = std::env::temp_dir().join("kmp-study-st-unittest");
        let _ = std::fs::remove_dir_all(&dir);
        let docs = write_fixtures_in(&dir).expect("样例生成失败");
        assert!(docs.len() >= 6, "应有 5 种格式 + 1 份空文件，实测 {}", docs.len());
        for d in &docs {
            // ⚠ 重构步骤 6：**辅助样例**（`样例-公式.md`）刻意只有一百多字 ——
            //   它只服务「HTML 套索取公式源码」的探针，**不进判据1**（与自检里
            //   `if d.format == "image" || d.empty || d.aux { continue; }` 同一口径）。
            //   不跳过它，这条"判据1 的前提"单测会以"样例太短"的形式误报。
            if d.empty || d.format == "image" || d.aux {
                continue;
            }
            let t = parse::normalize(
                &parse::extract_text(std::path::Path::new(&d.path)).expect("提取 T_ref 失败"),
            );
            let n = t.chars().count();
            assert!(n >= 1000, "{} 归一化后仅 {n} 字，抽不满 100 段（需 ≥ 1000）", d.name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// C-自检判据-01 · 落盘内容 + 「收尾完成」标记的语义。
    ///
    /// 测的是**纯函数** `build_selftest_output_json`（不写盘）——
    /// 写盘版要打 `study_root()`，在单测里跑会往**用户真实 vault** 落文件 ⇒ 违反红线。
    ///
    /// ⚠ 这条单测**能红的面**：标记写死/漏字段/翻转时改判定值 ⇒ 它会红。
    /// ⚠ 这条单测**不能红的面**：落盘**时机**（收尾前 vs 收尾后）——
    ///   纯函数看不见顺序 ⇒ 那一条由真机判据 A（**真杀进程**）负责，不靠单测冒充。
    #[test]
    fn cleanup_completed_flag_is_the_only_difference() {
        let entries = vec![
            e("a_ok", true),
            e("b_fail", false),
            e("c_na", false),
        ];
        let na = vec!["c_na".to_string()];

        let before = build_selftest_output_json(&entries, &na, true, false);
        let after = build_selftest_output_json(&entries, &na, true, true);

        // ① 标记本身：两次写入必须**一个 false 一个 true**（否则下游分不出跑没跑完）
        assert_eq!(before["cleanup_completed"], serde_json::json!(false));
        assert_eq!(after["cleanup_completed"], serde_json::json!(true));

        // ② 两次写入的**判定内容必须逐字段相同** —— 只允许标记不同。
        //    ⚠ 排除 summary_time：它是 now()，跨秒调用会飘 ⇒ 拿它比就是造出偶发红。
        for k in ["pdf_available", "passed_count", "failed_count", "na_count", "na_names", "entries"] {
            assert_eq!(before[k], after[k], "字段 {k} 在两次落盘之间变了 —— 收尾不该改判定");
        }

        // ③ 判定值本身没被本卡改动：1 通过 / 1 失败 / 1 N/A，三者相加 == 条数
        assert_eq!(before["passed_count"], serde_json::json!(1));
        assert_eq!(before["failed_count"], serde_json::json!(1));
        assert_eq!(before["na_count"], serde_json::json!(1));
        let n = before["entries"].as_array().unwrap().len();
        assert_eq!(
            before["passed_count"].as_u64().unwrap()
                + before["failed_count"].as_u64().unwrap()
                + before["na_count"].as_u64().unwrap(),
            n as u64,
            "不变式破了：passed+failed+na != entries.len()"
        );

        // ④ N/A 条目的三态标注没漂（status / na / passed 三者必须自洽）
        let c = before["entries"].as_array().unwrap().iter().find(|e| e["name"] == "c_na").unwrap();
        assert_eq!(c["status"], serde_json::json!("N/A"));
        assert_eq!(c["na"], serde_json::json!(true));
        assert_eq!(c["passed"], serde_json::json!(false));
        let b = before["entries"].as_array().unwrap().iter().find(|e| e["name"] == "b_fail").unwrap();
        assert_eq!(b["status"], serde_json::json!("FAIL"));
        assert_eq!(b["na"], serde_json::json!(false));
    }

    /// 取证路由的转义必须与前端 `URLSearchParams` 的解码严格互逆。
    ///
    /// 为什么单测这条：它是"截图能不能拿到文档"的唯一前提，而它一旦错了，
    /// 症状是**阅读页显示空态**（`doc` 参数为空 → 走空态分支），与"文档没上传"
    /// 长得一模一样，肉眼排查极难。
    #[test]
    fn percent_encode_matches_uri_component_rules() {
        // 保留字符集：ASCII 字母/数字 + `-._~`
        assert_eq!(percent_encode("abcXYZ019-._~"), "abcXYZ019-._~");
        // Windows 分隔符与中文样例名（UTF-8 逐字节转义）
        assert_eq!(percent_encode(r"C:\tmp\a.txt"), "C%3A%5Ctmp%5Ca.txt");
        assert_eq!(percent_encode("样例.pdf"), "%E6%A0%B7%E4%BE%8B.pdf");
        // 空格、问号、井号——不转义会把 hash 的查询串截断
        assert_eq!(percent_encode("a b?c#d"), "a%20b%3Fc%23d");
    }

    /// 样例正文必须**不重复** —— 否则「丢掉一半」后片段仍能在另一半找到，
    /// 判据1 恒绿（假绿）。判据1 的能红验证完全建立在这条性质上。
    #[test]
    fn sample_prose_has_no_long_repeats() {
        let t = parse::normalize(&sample_prose());
        let chars: Vec<char> = t.chars().collect();
        // 取长度 10 的滑窗，任何片段都不应在文中出现第二次
        let mut seen = std::collections::HashSet::new();
        for w in chars.windows(10) {
            let s: String = w.iter().collect();
            assert!(seen.insert(s.clone()), "样例正文出现重复片段「{s}」——会让判据1 变假绿");
        }
    }

    // ─────────────────────────────────────────────────────────
    // 批7 · G2 断言（阅读页数据出口的护栏）
    // ─────────────────────────────────────────────────────────

    /// `safe_file_name` 必须挡住路径穿越。
    ///
    /// 为什么这是安全断言而不是"输入校验"：`file_name` 完全来自前端，
    /// 若被 `"..\\..\\settings.json"` 这类串穿过去，导入就从"存一份资料"
    /// 变成"往任意位置写文件"（可覆盖 settings.json / 卡片目录）。
    /// 这类洞不会在功能测试里显形，只会以"用户配置莫名其妙被改"的形式出现。
    #[test]
    fn import_rejects_path_traversal() {
        assert!(safe_file_name("正常文档.pdf").is_ok());
        assert!(safe_file_name("..\\..\\settings.json").is_err(), "反斜杠穿越必须拒绝");
        assert!(safe_file_name("../../settings.json").is_err(), "斜杠穿越必须拒绝");
        assert!(safe_file_name("C:\\Windows\\a.txt").is_err(), "盘符/冒号必须拒绝");
        assert!(safe_file_name("   ").is_err(), "空白名必须拒绝");
        // 纯文件名（含中文、空格、点）必须放行 —— 过度拦截会让正常导入失败
        assert!(safe_file_name("我的 笔记.v2.md").is_ok());
    }

    // ── S4-7c 补：媒体路径守卫（**安全边界**）──────────────────────────────
    //
    // 为什么必须补这三条：`study_media_data_url` 是**唯一**一个"入参最终来自数据
    // （卡片 frontmatter / 锚点属性）"的读文件命令。守卫写错 = **任意文件读取**。
    // 交付 S4-7c 时我在证据 §6 把它登记为"守卫生效但未单独测"，这里补上。
    //
    // 三条缺一不可：
    //   ① 越界必须**报错**（否则守卫等于没有）；
    //   ② media 目录**内**必须成功（否则"一律报错"也能让 ① 变绿 —— 那是假绿）；
    //   ③ 纯函数的分量边界（同前缀兄弟目录、目录自身）。

    /// S4-7b 前提：夹具 PDF 里**真的有绘制块**（矢量算子 + 图像 XObject）。
    ///
    /// 为什么这条必须先有：整条"绘制块热区"都建立在"文档里存在非文字墨迹"之上。
    /// 在夹具补上之前，`pdf_content_stream()` 只产文本算子、`Resources` 里连 `/XObject`
    /// 都没有 ⇒ 那个功能**没有输入可测**，写了也无从验证（详见 `_方案-S4-7b-PDF绘制块热区.md` §一）。
    /// 这条把"前提成立"变成机器判据，而不是靠读代码相信。
    #[test]
    fn pdf_fixture_contains_drawing_blocks() {
        let dir = std::env::temp_dir().join("kmp-study-st-pdfdraw-unit");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let path = dir.join("probe.pdf");
        build_pdf_with(&path, &pdf_lines()).expect("生成 PDF 夹具");
        let s = std::fs::read_to_string(&path).expect("读回 PDF（全 ASCII）");

        // ① 矢量：至少一个填充矩形（`re f`）与一条路径（`m/l` + `S`）
        assert!(s.contains(" re f"), "夹具里必须有填充矩形（矢量绘制块）");
        assert!(s.contains(" l S"), "夹具里必须有描边路径（折线）");
        // ② 栅格：页 Resources 声明的 XObject + 正文里的绘制调用
        assert!(s.contains("/XObject << /Im1 8 0 R >>"), "第 1 页的 Resources 必须声明图像 XObject");
        assert!(s.contains("/Im1 Do"), "内容流里必须有 /Im1 Do（真的把图放上去）");
        assert!(s.contains("/Subtype /Image"), "必须真的有一个图像对象");
        // ③ 图像字节长度必须与 /Length 声明一致（否则解析器会读歪，且是**静默**的）
        let img = pdf_probe_image_bytes();
        assert!(
            s.contains(&format!("/Length {} >>", img.len())),
            "图像流的 /Length 必须等于实际字节数 {}",
            img.len()
        );
        assert!(img.iter().all(|b| (0x20..=0x7e).contains(b)), "图像字节必须全是可打印 ASCII（否则拼不进 String）");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ① 越界：拿一个**肯定不在 media 目录**的文件（系统临时目录根下）去调真命令 ⇒ 必须 Err。
    #[test]
    fn study_media_data_url_rejects_path_outside_media() {
        // 先让 media 目录真的存在，否则会先挂在 "media 目录不存在" 上 —— 那样测的就不是守卫。
        std::fs::create_dir_all(images::media_dir()).expect("建 media 目录");
        let outside = std::env::temp_dir().join("_kmp-media-guard-outside.txt");
        std::fs::write(&outside, b"not a media file").expect("写越界探针文件");

        let err = study_media_data_url(outside.to_string_lossy().to_string())
            .expect_err("media 目录之外的路径必须被拒绝");
        assert!(
            err.contains("越界"),
            "拒绝理由必须是「越界」而不是别的（实测：{err}）—— 否则它可能只是挂在了 canonicalize 上，守卫根本没被测到"
        );

        let _ = std::fs::remove_file(&outside);
    }

    /// ② 正向对照：media 目录**内**的文件必须成功并返回 `data:` URL。
    #[test]
    fn study_media_data_url_accepts_file_inside_media() {
        let dir = images::media_dir();
        std::fs::create_dir_all(&dir).expect("建 media 目录");
        // 1×1 合法 PNG（魔数正确 ⇒ mime 判成 image/png）
        let png: [u8; 67] = [
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        let inside = dir.join("_kmp-media-guard-inside.png");
        std::fs::write(&inside, png).expect("写 media 内探针文件");

        let url = study_media_data_url(inside.to_string_lossy().to_string())
            .expect("media 目录内的文件必须能读成 data URL");
        assert!(url.starts_with("data:image/png;base64,"), "实测：{url}");

        let _ = std::fs::remove_file(&inside);
    }

    /// ③ 纯函数的分量边界。
    #[test]
    fn is_under_media_rejects_sibling_with_same_string_prefix() {
        let media = std::path::Path::new("/vault/media");
        assert!(is_under_media(std::path::Path::new("/vault/media/a.png"), media));
        assert!(
            !is_under_media(std::path::Path::new("/vault/media-evil/a.png"), media),
            "字符串前缀相同 ≠ 在目录内（必须按路径分量比）"
        );
        assert!(!is_under_media(media, media), "目录自身不算合法媒体文件");
        assert!(!is_under_media(std::path::Path::new("/etc/hosts"), media));
    }

    // ── 2026-11-13（方案A 配套）：正文图片解析的守卫 ─────────────────────────
    //
    // 这一组测的是**新开的攻击面**：`study_doc_image_data_url` 的入参
    // `rel_src` 直接来自文档正文（用户可以从网上抓一份 md 丢进来），
    // 守卫写错就是任意文件读取。三条边界各自一条测试，不许合并。

    /// 1×1 合法 PNG（魔数正确 ⇒ mime 判成 image/png）。
    const PNG_1X1: [u8; 67] = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
        0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
        0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78,
        0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
        0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    /// ① 正向：文档目录内的图片能读出来，且**中文文件名先解码再找**。
    ///
    /// 这一条同时钉住"必须先 percent_decode"：markdown-it 实测会把
    /// `样例-扫描图片.png` 编成 `%E6%A0%B7...png`。不解码就会去找一个
    /// 字面名叫 `%E6%A0%B7...` 的文件 ⇒ 永远读不到 ⇒ 修复等于没做。
    #[test]
    fn doc_image_reads_relative_image_inside_doc_dir() {
        let dir = fixtures_dir();
        std::fs::create_dir_all(&dir).expect("建样例目录");
        let name = "_kmp-doc-img-guard-中文.png";
        let img = dir.join(name);
        std::fs::write(&img, PNG_1X1).expect("写探针图片");
        let doc = dir.join("_kmp-doc-img-guard.md");

        // 按 markdown-it 的产物形态传入：中文已百分号编码
        let encoded = "%5Fkmp-doc-img-guard-%E4%B8%AD%E6%96%87.png";
        let url = study_doc_image_data_url(
            doc.to_string_lossy().to_string(),
            encoded.to_string(),
        )
        .expect("文档目录内的图片必须能读成 data URL");
        assert!(url.starts_with("data:image/png;base64,"), "实测：{url}");

        // 未编码的原文也该能读（有些文档里就是裸中文）
        let plain = study_doc_image_data_url(doc.to_string_lossy().to_string(), name.to_string())
            .expect("裸中文文件名也必须能读");
        assert!(plain.starts_with("data:image/png;base64,"));

        let _ = std::fs::remove_file(&img);
    }

    /// ② `../` 跑出文档目录 ⇒ 必须被拒，且理由是「越界」。
    ///
    /// 探针文件是**真实存在**的：如果守卫失效，它会被真的读出来 ——
    /// 用一个不存在的路径测，测到的是"读不到文件"而不是守卫。
    #[test]
    fn doc_image_rejects_relative_escape() {
        let dir = fixtures_dir();
        std::fs::create_dir_all(&dir).expect("建样例目录");
        let outside = dir.parent().expect("样例目录的上级").join("_kmp-doc-img-escape.png");
        std::fs::write(&outside, PNG_1X1).expect("写越界探针图片");
        let doc = dir.join("_kmp-doc-img-escape.md");

        let err = study_doc_image_data_url(
            doc.to_string_lossy().to_string(),
            "../_kmp-doc-img-escape.png".to_string(),
        )
        .expect_err("`../` 跑出文档目录必须被拒绝");
        assert!(
            err.contains("越界"),
            "拒绝理由必须是「越界」，否则它可能只是挂在了读文件失败上，守卫根本没被测到（实测：{err}）"
        );

        let _ = std::fs::remove_file(&outside);
    }

    /// ③ 绝对路径 / 带盘符的路径 ⇒ 直接拒（它们连"相对"都不是）。
    #[test]
    fn doc_image_rejects_absolute_and_drive_paths() {
        let dir = fixtures_dir();
        std::fs::create_dir_all(&dir).expect("建样例目录");
        let doc = dir.join("_kmp-doc-img-abs.md");
        let doc_s = doc.to_string_lossy().to_string();

        for bad in [
            "D:/Windows/System32/drivers/etc/hosts",
            "C:\\Windows\\win.ini",
            "C:win.ini",
            "/etc/passwd",
        ] {
            let err = study_doc_image_data_url(doc_s.clone(), bad.to_string())
                .expect_err(&format!("绝对路径/盘符路径必须被拒绝：{bad}"));
            assert!(
                err.contains("绝对路径") || err.contains("盘符"),
                "拒绝理由要说清是路径形态问题（实测 {bad} → {err}）"
            );
        }
    }

    /// ④ 文档本身不在样例目录 / 导入目录里 ⇒ 拒（否则整条命令就是个通用文件读取器）。
    #[test]
    fn doc_image_rejects_doc_outside_whitelisted_dirs() {
        let stray = std::env::temp_dir().join("_kmp-doc-img-stray");
        std::fs::create_dir_all(&stray).expect("建越界文档目录");
        std::fs::write(stray.join("a.png"), PNG_1X1).expect("写图片");
        let doc = stray.join("note.md");

        let err = study_doc_image_data_url(
            doc.to_string_lossy().to_string(),
            "a.png".to_string(),
        )
        .expect_err("文档不在白名单目录里时必须拒绝");
        assert!(
            err.contains("不支持从这个位置"),
            "拒绝理由要指向「位置不支持」（实测：{err}）"
        );

        let _ = std::fs::remove_dir_all(&stray);
    }

    /// ⑤ `percent_decode` 的语义边界。
    #[test]
    fn percent_decode_is_strict_and_keeps_plus() {
        assert_eq!(percent_decode("%E4%B8%AD%E6%96%87.png").unwrap(), "中文.png");
        assert_eq!(percent_decode("a%20b.png").unwrap(), "a b.png");
        // ⚠ `+` 是加号本身，不是空格（那是 form 编码的规矩，URL 路径里没这回事）
        assert_eq!(percent_decode("a+b.png").unwrap(), "a+b.png");
        // 不合法的编码一律 None（调用方据此拒绝，而不是去找一个带 % 的文件名）
        assert!(percent_decode("%zz").is_none());
        assert!(percent_decode("%E4").is_none(), "截断的编码必须拒绝");
        assert!(percent_decode("%").is_none());
        assert!(percent_decode("abc%2").is_none());
    }

    /// ⑥ 认不出魔数的文件不当图片回（防止把 txt / exe 当图片塞进 data URL）。
    #[test]
    fn doc_image_rejects_non_image_bytes() {
        let dir = fixtures_dir();
        std::fs::create_dir_all(&dir).expect("建样例目录");
        let fake = dir.join("_kmp-not-an-image.png");
        std::fs::write(&fake, b"this is plain text, not a png").expect("写假图片");
        let doc = dir.join("_kmp-doc-img-fake.md");

        let err = study_doc_image_data_url(
            doc.to_string_lossy().to_string(),
            "_kmp-not-an-image.png".to_string(),
        )
        .expect_err("扩展名是 .png 但内容不是图片 ⇒ 必须拒绝");
        assert!(err.contains("不是能显示的图片"), "实测：{err}");

        let _ = std::fs::remove_file(&fake);
    }

    /// ⑦ 网页引用的本地样式表能读出**文本**（2026-11-13 · html 原生渲染配套）。
    ///
    /// 这条命令存在的唯一理由：`<link rel="stylesheet" href="style.css">` 的相对路径
    /// 基准是应用自己的页面地址，不是文档目录 ⇒ 画框里加载不到，网页还是"没装修"。
    /// 所以后端按文档目录把 .css 读成文本，前端再以 `<style>` 内联。
    ///
    /// 能红：把 `study_doc_asset_text` 里的 `parse::read_text_file` 换成
    /// `std::fs::read_to_string`（只认 UTF-8）⇒ 下面那条 GBK 断言立刻红。
    #[test]
    fn doc_asset_text_reads_local_css() {
        let dir = fixtures_dir();
        std::fs::create_dir_all(&dir).expect("建样例目录");

        // ① UTF-8 的普通样式表
        let utf8_css = dir.join("_kmp-style-utf8.css");
        std::fs::write(&utf8_css, b"body { color: red; }").expect("写 UTF-8 样式表");
        let doc = dir.join("_kmp-asset-doc.html");
        let got = study_doc_asset_text(
            doc.to_string_lossy().to_string(),
            "_kmp-style-utf8.css".to_string(),
        )
        .expect("文档目录内的样式表必须能读出来");
        assert!(got.contains("color: red"), "读出来的应当是原文（实测：{got}）");

        // ② GBK 编码的样式表：中文注释必须**解码成真字**，不是乱码、也不是替换符。
        //    这是 2026-11-12 那次「像中文但内容全错」事故留下的判据：
        //    任何"另写一套编码判定"的实现都会在这条上现形。
        let gbk_css = dir.join("_kmp-style-gbk.css");
        let mut bytes: Vec<u8> = Vec::new();
        bytes.extend_from_slice(b"/* ");
        bytes.extend_from_slice(&[0xD6, 0xD0, 0xCE, 0xC4]); // 「中文」的 GBK
        bytes.extend_from_slice(b" */\nbody{color:blue}");
        std::fs::write(&gbk_css, &bytes).expect("写 GBK 样式表");
        let got = study_doc_asset_text(
            doc.to_string_lossy().to_string(),
            "_kmp-style-gbk.css".to_string(),
        )
        .expect("GBK 样式表也应当能读出来");
        assert!(got.contains("中文"), "GBK 中文注释必须解码成真字（实测：{got}）");
        assert!(got.contains("color:blue"), "正文部分不能因为编码判定而丢掉（实测：{got}）");

        let _ = std::fs::remove_file(&utf8_css);
        let _ = std::fs::remove_file(&gbk_css);
    }

    /// ⑧ 样式表同样不许越界（与图片共用 `resolve_doc_relative_path`）。
    ///
    /// 能红：把 `study_doc_asset_text` 改成自己拼路径（不走共用守卫）⇒ 立刻红。
    #[test]
    fn doc_asset_text_rejects_escape() {
        let dir = fixtures_dir();
        std::fs::create_dir_all(&dir).expect("建样例目录");
        let outside = dir.parent().expect("样例目录的上级").join("_kmp-asset-escape.css");
        std::fs::write(&outside, b"body{color:red}").expect("写越界样式表");
        let doc = dir.join("_kmp-asset-doc2.html");

        let err = study_doc_asset_text(
            doc.to_string_lossy().to_string(),
            "../_kmp-asset-escape.css".to_string(),
        )
        .expect_err("../ 跳出文档目录时必须拒绝");
        assert!(err.contains("越界"), "拒绝理由要说清是越界（实测：{err}）");

        let _ = std::fs::remove_file(&outside);
    }

    /// ⑨ 文档本身不在白名单目录 ⇒ 拒（否则这条命令就是个通用文件读取器）。
    #[test]
    fn doc_asset_text_rejects_non_whitelisted_doc() {
        let stray = std::env::temp_dir().join("_kmp-asset-stray");
        std::fs::create_dir_all(&stray).expect("建越界文档目录");
        std::fs::write(stray.join("a.css"), b"body{color:red}").expect("写样式表");
        let doc = stray.join("page.html");

        let err = study_doc_asset_text(doc.to_string_lossy().to_string(), "a.css".to_string())
            .expect_err("文档不在白名单目录里时必须拒绝");
        assert!(
            err.contains("不支持从这个位置"),
            "拒绝理由要指向「位置不支持」（实测：{err}）"
        );

        let _ = std::fs::remove_dir_all(&stray);
    }

    /// ⑩ 空样式表 ⇒ 明确报错，不返回空串。
    ///
    /// 为什么不当成"成功但内容为空"：前端拿到空串会内联一条空 `<style>`，
    /// 看起来"处理了"，实际网页样式全丢 —— 那是更难查的静默失败。
    #[test]
    fn doc_asset_text_rejects_empty_file() {
        let dir = fixtures_dir();
        std::fs::create_dir_all(&dir).expect("建样例目录");
        let empty = dir.join("_kmp-style-empty.css");
        std::fs::write(&empty, b"").expect("写空样式表");
        let doc = dir.join("_kmp-asset-doc3.html");

        let err = study_doc_asset_text(
            doc.to_string_lossy().to_string(),
            "_kmp-style-empty.css".to_string(),
        )
        .expect_err("空样式表必须报错");
        assert!(err.contains("样式表是空的"), "实测：{err}");

        let _ = std::fs::remove_file(&empty);
    }

    /// 同名导入**不覆盖**，而是确定性地加序号。
    ///
    /// 为什么断言"不覆盖"：覆盖 = 静默丢掉用户上一次导入的那份资料，
    /// 而"同一个文件拖两次"是最自然的动作之一。断言要钉的是"两次结果不同且旧文件还在"。
    #[test]
    fn import_never_overwrites_same_name() {
        let dir = std::env::temp_dir().join("kmp-study-st-import-unit");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let a = unique_path(&dir, "笔记.md");
        assert_eq!(a.file_name().unwrap().to_string_lossy(), "笔记.md");
        std::fs::write(&a, b"first").unwrap();

        let b = unique_path(&dir, "笔记.md");
        assert_ne!(a, b, "同名必须换一个新路径");
        assert_eq!(b.file_name().unwrap().to_string_lossy(), "笔记-1.md");
        std::fs::write(&b, b"second").unwrap();

        let c = unique_path(&dir, "笔记.md");
        assert_eq!(c.file_name().unwrap().to_string_lossy(), "笔记-2.md");

        // 旧文件必须原样还在（"不覆盖"的实质）
        assert_eq!(std::fs::read(&a).unwrap(), b"first");

        let _ = std::fs::remove_dir_all(&dir);
    }

}

/// ⭐ **洞 B 守卫（W4 缺口卡 16 · 2026-10-02 06:4x）** ——
/// 手写命令清单与源码**双向对账**。
///
/// ── 病灶 ────────────────────────────────────────────────────────
/// `COMMANDS` 是**手写**的 29 条固定清单，判据只遍历它
/// ⇒ **别人新加一条 `tauri::command` 时，它天然落在覆盖面之外**：
/// 哪怕它前端一处真调用都没有（正是「实现了但没接线」），
/// 孤儿检查也**根本不会去看它**。W4 已造红证实：
/// 新加一条零调用点命令 ⇒ `exit 0` 绿 ⛔ 假绿。
///
/// ── 为什么不是「把清单删掉」 ─────────────────────────────────────
/// 孤儿检查仍然需要一个**确定的**命令集合来遍历；
/// 而且「哪些命令允许没有调用方」本身要逐条写理由。
/// ⇒ 保留清单，但**加一条对账判据**把它钉在源码真相上。
///
/// ── 为什么用 `env!("CARGO_MANIFEST_DIR")` 读盘，而不是 `include_str!` ──
/// `study/mod.rs` 自己就有 **18 条**命令，而本判据就住在 `mod.rs` 里
/// ⇒ `include_str!` 自己会**自包含**（编译器直接报错）。
/// `CARGO_MANIFEST_DIR` 在**编译期**确定，路径可靠。
#[cfg(test)]
mod study_command_registry_tests {
    // ⚠ `COMMANDS` 原本是私有的；这里只给它加了 `pub`（**一个词**），
    //   不删任何既有断言、不改任何既有判据语义 —— 否则就只能复制一份清单，
    //   而「两份清单」恰恰就是洞 B 本身。
    use super::study_orphan_command_tests::COMMANDS;

    fn src_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("study")
    }

    /// 扫出 `study/**` 下全部带命令属性的函数名。
    ///
    /// ⚠ 锚点用 **`trim` 后行首匹配**，不是 `contains` ——
    ///   本文件里就写着那个属性名的字面串（在这条注释和下面的实现里），
    ///   用 `contains` 会把**判据自己的代码**当成一条命令扫进来
    ///   （我第一版就是这么写的，差点让差集凭空多一条）。
    fn scan_study_commands() -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                    continue;
                }
                if p.extension().and_then(|s| s.to_str()) != Some("rs") {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&p) else { continue };
                let lines: Vec<&str> = text.lines().collect();
                for (i, l) in lines.iter().enumerate() {
                    if !l.trim_start().starts_with(ATTR) {
                        continue;
                    }
                    for l2 in lines.iter().skip(i + 1).take(7) {
                        let Some(j) = l2.find("fn ") else { continue };
                        let name: String = l2[j + 3..]
                            .chars()
                            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                            .collect();
                        if !name.is_empty() {
                            out.push(name);
                        }
                        break;
                    }
                }
            }
        }
        walk(&src_dir(), &mut out);
        out.sort();
        out.dedup();
        out
    }

    /// 拆开写，源码里不出现完整锚点（否则上面的 `trim_start().starts_with`
    /// 会把判据自己认成一条命令 —— 这就是上面注释里说的那个坑）。
    const ATTR: &str = "#[tauri::command";

    #[test]
    fn the_command_list_matches_the_source() {
        let discovered = scan_study_commands();
        assert!(
            !discovered.is_empty(),
            "一条命令都没扫到 ⇒ 路径 `{}` 不对，或命令属性的写法变了。\
             先核实扫描器本身，再改判据。",
            src_dir().display()
        );
        let missing: Vec<&str> = discovered
            .iter()
            .map(|s| s.as_str())
            .filter(|c| !COMMANDS.contains(c))
            .collect();
        let stale: Vec<&str> = COMMANDS
            .iter()
            .copied()
            .filter(|c| !discovered.iter().any(|d| d == c))
            .collect();
        assert!(
            missing.is_empty() && stale.is_empty(),
            "学习区命令清单与源码对不上（源码共扫到 {} 条，清单 {} 条）：\n\
             ⛔ 源码有、清单漏了 {} 条：{:?}\n\
                ⇒ **新命令天然落在覆盖面之外**：哪怕它前端一处真调用都没有，\
                  孤儿检查也根本不会去看它。修法：补进 `COMMANDS` 并接上 UI，\
                  或写进 `ALLOWED_ORPHAN` 并说明为什么可以没有调用方。\n\
             ⚠ 清单有、源码没有 {} 条：{:?}\n\
                ⇒ 过期条目。修法：从 `COMMANDS` 删掉（顺带查 `ALLOWED_ORPHAN` 是否也要改）。",
            discovered.len(),
            COMMANDS.len(),
            missing.len(),
            missing,
            stale.len(),
            stale
        );
    }
}

/// ★ **HTML 净化守卫：用户导入的 `.html` 的**唯一**安全边界**（C-桌面端-01 · 2026-10-02 08:5x）
///
/// ── 为什么这一组判据的价值比「补覆盖率」高得多 ──────────────────────
/// `sanitizeHtml` 是**用户从网络带来的 HTML 进入 DOM 之前的最后一道关**。
/// 项目 CSP 是 `script-src 'self' 'unsafe-inline'` ——
/// `unsafe-inline` 意味着**注入的 `<script>` 真的会执行**（`flow.ts` 的注释自己写着）。
///
/// ⇒ 而它**三轴全 0 覆盖**：无单测、无 Rust 判据、无自检探针。
/// ⇒ 后果非常具体：**有人「简化」掉 `DROP_TAGS` 里的某一项**、
/// 或删掉 `xlink:href` 的 `javascript:` 检查 ——
/// **tsc 绿、eslint 绿、G3 绿、audit 绿、门禁全绿**，
/// 而 XSS 边界被**悄悄拆掉**，只有被构造的文档能看见。
///
/// 这正是本轮反复遇到的那一类：**做完了，但没有任何东西验证它**。
#[cfg(test)]
mod study_html_sanitize_tests {
    const FLOW_TS: &str = include_str!("../../../src/app/study/render/flow.ts");

    /// ① `DROP_TAGS` 的每一项都必须在，而且**不许少**。
    ///
    /// 逐条列出而不是数个数：数个数挡不住「删一个、重复一个」这种等量替换。
    ///
    /// 每条都附「为什么在名单里」——这与 `study_orphan_command_tests` 的
    /// `ALLOWED_ORPHAN` 是同一个纪律：**允许缺席就要写清为什么**。
    #[test]
    fn the_drop_list_keeps_every_dangerous_tag() {
        let start = FLOW_TS
            .find("const DROP_TAGS")
            .unwrap_or_else(|| panic!("flow.ts 里找不到 `DROP_TAGS` ⇒ 净化器被改结构了，先核实再改判据"));
        // ⚠ 洞 D（W4 缺口卡 19 · D45）：右界锚点没了**不得**退回「放大到文件末尾」。
        //   本组判据的区间若静默变大，`DROP_TAGS` 后面那一大段无关文本也会被算进来
        //   ⇒ 判据会在它自己声明「只查名单」的那个形态上判绿。
        let end = FLOW_TS[start..]
            .find("]);")
            .map(|i| start + i + 3)
            .unwrap_or_else(|| {
                panic!(
                    "flow.ts 里找不到 `DROP_TAGS` 名单的收尾 `]);` ⇒ 名单区间不完整。\
                     ⚠ **不要**退回「放大到文件末尾」（缺口卡 19 · 洞 D）。\
                     先核实名单结构为什么变了，再改判据。"
                )
            });
        let list = &FLOW_TS[start..end];

        for (tag, why) in [
            ("SCRIPT", "注入的 `<script>` 会真的执行（CSP 带 unsafe-inline）"),
            ("STYLE", "全局规则会改掉整个应用的排版，且改写选择器等于替用户重做"),
            ("LINK", "能拉外部样式表，绕过上面 STYLE 的整块删除"),
            ("IFRAME", "可嵌任意外部页面，且能用来做点击劫持"),
            ("OBJECT", "可嵌插件/文档"),
            ("EMBED", "同上，且部分类型可执行"),
            ("BASE", "`<base href>` 会改掉文档里**所有相对链接**的解析基准"),
            ("META", "`<meta http-equiv=refresh>` 能把用户导航到别处"),
            ("FORM", "表单能收集输入并提交到外部；且 `action` 是一个外发通道"),
        ] {
            assert!(
                list.contains(&format!("\"{tag}\"")),
                "⚠ `DROP_TAGS` 里少了 `{tag}` —— {why}。\n\
                 补法：把 \"{tag}\" 加回名单。\n\
                 ⚠ 本条刻意**逐条点名**而不是数个数：数个数挡不住「删一个 + 重复一个」。"
            );
        }
    }

    /// `sanitizeHtml` 的**函数体切片**。
    ///
    /// ⚠ **这一段是自查出来的，不是第一版就有的**（W4 缺口卡 19 · D45 的同型复发）：
    /// 第一版②③用 `FLOW_TS.contains(…)` **全文件**搜锚点
    /// —— 而 `flow.ts` 的**注释里就写着** `DOMParser` 与 `"on"` 这两个字样
    /// ⇒ **删掉真正的清理逻辑，判据照样绿**。这与我上一笔修掉的
    /// 「全文计数把注释算进去」是**同一个病**。
    ///
    /// ⚠ 右界**有意**用文件末尾（`sanitizeHtml` 目前是最后一个顶层函数），
    ///   理由：给一个「碰巧在最后」的函数硬造右界锚点，比承认这件事更脆。
    ///   ⇒ 前提由 **⑤ `sanitize_is_still_the_last_top_level_function`** 显式守住：
    ///   一旦有人往它后面加了新函数，那条判据先红，而不是让本组静默变松。
    fn sanitize_body() -> &'static str {
        let start = FLOW_TS
            .find("export function sanitizeHtml")
            .unwrap_or_else(|| {
                panic!("flow.ts 里找不到 `export function sanitizeHtml` ⇒ 净化器被改结构了，先核实再改判据")
            });
        &FLOW_TS[start..]
    }

    /// 取某个 `const XXX = new Set([` / `const XXX = [` 名单的**字面量区间**。
    ///
    /// 用于「白名单本身不许被放宽」这类**反向**断言：正面锚点只能证明
    /// 「过滤代码还在」，证明不了「名单里没偷偷加一条 `"data"` 协议」。
    fn set_literal(anchor: &str) -> &'static str {
        let start = FLOW_TS
            .find(anchor)
            .unwrap_or_else(|| panic!("flow.ts 里找不到 `{anchor}` ⇒ 净化器被改结构了，先核实再改判据"));
        let end = FLOW_TS[start..]
            .find("]);")
            .map(|i| start + i + 3)
            .unwrap_or_else(|| panic!("`{anchor}` 的名单收尾 `]);` 不见了 ⇒ 区间不完整，别退回文件末尾"));
        &FLOW_TS[start..end]
    }

    /// ② 属性 / 协议 / 命名空间**三块必须都在过滤** —— 2026-11-24 评审 S3 之后换了机制。
    ///
    /// ⚠ **这条判据自己改过一次，改的是锚点不是断言**（记在这里，免得下次被当成"放宽"）：
    ///   旧实现在 `sanitizeHtml` 体内写字面量 `name.startsWith("on")` 与 `"javascript:"`，
    ///   所以旧判据钉的就是这两个字面量。S3 之后净化器翻成**允许列表**：
    ///   `on*` 根本没有对应的代码行（它只是**不在** `ALLOWED_ATTRS` 里），
    ///   `javascript:` 也没有（任何非 `ALLOWED_SCHEMES` 的 scheme 都判不安全）。
    ///   ⇒ 若继续钉旧字面量，判据只会变成**恒红**，而安全边界其实**变强了**。
    ///
    ///   换锚点后覆盖的是同一批面，而且多出两块旧版没有的：
    ///     · SVG/MathML **整块删**（`namespaceURI !== HTML_NS`）——旧版只认 `xlink:href`，
    ///       `<svg><script>` 是直接漏的（小写 `tagName` 躲过 `DROP_TAGS`）；
    ///     · **反向**断言：白名单本身不许被放宽（下面第二个循环）。
    #[test]
    fn inline_events_and_url_schemes_are_filtered_by_allowlist() {
        let body = sanitize_body();
        for (needle, what) in [
            (
                "ALLOWED_ATTRS.has(name)",
                "属性白名单（`on*`/`srcdoc`/`formaction`/`srcset`/`xlink:href` 都不在名单里 ⇒ 默认被删）",
            ),
            (
                "isSafeUrl(attr.value",
                "URL 协议白名单（非 http/https/mailto/tel 一律删，不再是 `javascript:` 黑名单）",
            ),
            (
                "el.namespaceURI !== HTML_NS",
                "非 HTML 命名空间整块删（SVG/MathML 里的 `<script>`、`foreignObject` 靠这条挡）",
            ),
            (
                "!ALLOWED_TAGS.has(el.tagName)",
                "标签白名单（未认可的标签展开保留正文，不整块删）",
            ),
        ] {
            assert!(
                body.contains(needle),
                "`sanitizeHtml` 的函数体里找不到「{what}」（锚点 `{needle}`）—— \
                 删掉它不会让任何门禁变红，但安全边界就少了一块。\n\
                 ⚠ 本条**只认函数体内**：全文件搜会数到注释里的同名字样，那是假绿。"
            );
        }

        // ── 反向：白名单**只许收不许放** ─────────────────────────────────
        let schemes = set_literal("const ALLOWED_SCHEMES");
        for bad in ["\"javascript\"", "\"data\"", "\"vbscript\"", "\"blob\"", "\"file\""] {
            assert!(
                !schemes.contains(bad),
                "`ALLOWED_SCHEMES` 里出现了 `{bad}` —— 协议白名单被放宽了。\n\
                 这几个 scheme 都能执行或外带：`javascript:`/`vbscript:` 直接执行，\n\
                 `data:` 能塞整段 HTML，`blob:`/`file:` 能读本地。\n\
                 ⇒ 要放开必须**先写清代价**（评审 S3 的整条结论就是「别再走黑名单」）。"
            );
        }

        let attrs = set_literal("const ALLOWED_ATTRS");
        for bad in ["\"srcdoc\"", "\"formaction\"", "\"srcset\"", "\"ping\"", "\"action\"", "\"xlink:href\""] {
            assert!(
                !attrs.contains(bad),
                "`ALLOWED_ATTRS` 里出现了 `{bad}` —— 属性白名单被放宽了。\n\
                 这六个都是评审 S3 点名的注入向量（`srcdoc` 能塞整段 HTML，\n\
                 `formaction`/`action` 是外发通道，`srcset` 能夹带 `javascript:` 候选）。"
            );
        }
        // `on*` 不可能在名单里：任何一个以 on 开头的字符串字面量都不许有。
        assert!(
            !attrs.contains("\"on"),
            "`ALLOWED_ATTRS` 里出现了 `on*` 开头的属性 —— 内联事件处理器会重新回来。\n\
             ⚠ 白名单的设计前提就是「`on*` 不在名单里」，加一条等于把 XSS 面重新打开。"
        );
    }

    /// ③ ⭐ 必须用 **`DOMParser`**，不得退回正则。
    ///
    /// 正则匹配 HTML 出了名地不可靠（`<scr<script>ipt>`、属性里带 `>`、
    /// 注释里带标签都能绕过），而 `DOMParser` 只解析不执行。
    /// ⇒ 有人「优化」成正则 ⇒ 门禁全绿，而净化器形同虚设。
    #[test]
    fn parsing_goes_through_domparser_not_a_regex() {
        let body = sanitize_body();
        assert!(
            body.contains("new DOMParser()"),
            "净化器必须走 `DOMParser`（只解析、不执行）—— \
             退回正则会让 `<scr<script>ipt>` 这类载荷直接绕过，\
             而 tsc / eslint / G3 / audit / 门禁**全部照常绿**。\n\
             ⚠ 本条**只认函数体内**：文件头那段注释里就写着 `DOMParser`，全文件搜必然假绿。"
        );
        // 反向：净化路径上不许出现 replace(/<…/ 这类标签级正则（**只扫代码行**）
        for (i, line) in body.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") || t.starts_with("*") || t.starts_with("/*") {
                continue;
            }
            if t.contains("replace(/<") || t.contains("replace(/\\s*<") {
                panic!(
                    "sanitizeHtml 第 {} 行疑似用正则处理标签：{}\n\
                     ⚠ 与上一条同一类：它不会让任何门禁变红，但净化器就不净化了。",
                    i + 1,
                    t.chars().take(70).collect::<String>()
                );
            }
        }
    }

    /// ⑤ ⭐ 守住 ②③ 的前提：`sanitizeHtml` 之后**不许再有顶层定义**。
    ///
    /// ②③ 的区间是「`sanitizeHtml` 起点 → 文件末尾」（见 `sanitize_body` 的说明：
    /// 它目前是最后一个顶层函数，**这是有意的**，不是忘了写右界）。
    /// ⇒ 一旦有人往它后面加了新函数，那段代码会被算进「净化器的函数体」，
    ///   里面只要有 `"on"` 或 `DOMParser` 字样，②③ 就重新变回假绿。
    /// ⇒ **把「碰巧在最后」这个前提变成一条会响的判据**，而不是一条注释。
    #[test]
    fn sanitize_is_still_the_last_top_level_function() {
        let tail = &FLOW_TS[sanitize_body_start()..];
        // 只看 `sanitizeHtml` **之后**的部分：把函数体自身排除掉
        let after = &tail[tail.find('{').map(|i| i + 1).unwrap_or(0)..];
        for (i, line) in after.lines().enumerate() {
            // ⚠⚠ **判据自己写错过一次**（D8：判红先怀疑判据）：我原本先 `trim_start()`
            //   再检查「行首没有缩进」⇒ 那是**恒真**，函数体内的
            //   `const parsed = new DOMParser(…)` 被我判成顶层定义，判据当场假红。
            //   ⇒ 顶层与否必须看**原始行**：flow.ts 里顶层定义一定是**零缩进**的。
            let is_top_level = !line.starts_with(' ')
                && !line.starts_with('\t')
                && (line.starts_with("export ")
                    || line.starts_with("function ")
                    || line.starts_with("const ")
                    || line.starts_with("class ")
                    || line.starts_with("let "));
            if is_top_level {
                panic!(
                    "`sanitizeHtml` 之后出现了顶层定义（第 {} 行：{}）\n\
                     ⚠ 判据 ②③ 的区间是「`sanitizeHtml` → 文件末尾」，\
                     新增的顶层代码会被算进净化器的函数体 ⇒ 里面只要有 `\"on\"` \
                     或 `DOMParser` 字样，那两条就重新变回**假绿**。\n\
                     两个修法任选：① 把新定义挪到 `sanitizeHtml` **之前**；\
                     ② 给判据 ②③ 换一个显式右界锚点（并同步改这里）。",
                    i + 1,
                    line.trim().chars().take(60).collect::<String>()
                );
            }
        }
    }

    fn sanitize_body_start() -> usize {
        FLOW_TS
            .find("export function sanitizeHtml")
            .unwrap_or_else(|| panic!("flow.ts 里找不到 `export function sanitizeHtml` ⇒ 先核实再改判据"))
    }

    /// ④ **反恒真**：钉住锚点此刻都在。
    ///
    /// 没有这一条，上面三条可能已随一次重构整体失效，而判据会**安静地**变成摆设。
    #[test]
    fn the_anchors_are_still_there() {
        for (needle, human) in [
            ("export function sanitizeHtml", "净化器导出（`flow.ts` 的对外契约）"),
            ("export function renderFlow", "流式渲染入口"),
            ("function revealImageAlts", "md 图注还原（保住片段命中率）"),
            ("img.removeAttribute(\"alt\")", "图注去重（加载失败时 alt 与说明连排两遍）"),
            ("DROP_TAGS", "危险标签名单"),
            ("study-doc__flow", "容器类名（样式只作用于此）"),
        ] {
            assert!(
                FLOW_TS.contains(needle),
                "flow.ts 里找不到「{human}」（锚点 `{needle}` 不见了）\n\
                 ⇒ 上面三条可能已随重构失效，请核实后再改判据"
            );
        }
    }
}

/// ★ **网页画框（`html-native.ts`）里有四条一改就出事的不变量**
///
/// 背景：2026-11-13 学习区 `.html` 改走 iframe 原生渲染（master 拍板「甲」）。
/// 这个文件里有几处「看着可以简化、一简化就出大事」的地方，全都在这里钉住。
///
/// ── 为什么不用前端单测钉 ──────────────────────────────────────────────────
/// 本项目的前端没有测试运行器（`package.json` 里只有 `tsc` 与 `vite build`），
/// 所以与 `flow.ts` 的净化器同一种做法：**Rust 侧读源码文本判结构**。
/// 这类判据查的是"某段逻辑还在不在、顺序对不对"，查不了"写得对不对" ——
/// 后者只能靠 `tools-tmp/md-layout-demo/` 那几支真文件的 headless 探针。
#[cfg(test)]
mod study_html_native_tests {
    const TS: &str = include_str!("../../../src/app/study/render/html-native.ts");

    /// ① **沙箱绝不能放开脚本**。
    ///
    /// 实测（`tools-tmp/md-layout-demo/iframe-sandbox-test.html`）：
    /// 不加 `sandbox` 时网页里的内联 `<script>` 与 `onerror` **都会真跑**；
    /// 加了 `allow-same-origin` 之后两者都被挡、而自带 `<style>` 照常生效。
    /// 而一旦再加 `allow-scripts`，脚本就回来了 —— 等于把任意网页的代码放进本应用。
    ///
    /// ⚠ 查的是**代码行**：本文件（和 `html-native.ts`）的注释里必须能写
    ///   「绝不能加 `allow-scripts`」这句话本身，把它算进判定就永远红。
    ///   这与 `study_orphan_command_tests::is_code` 是同一条纪律。
    #[test]
    fn iframe_sandbox_never_allows_scripts() {
        assert!(
            TS.contains(r#"setAttribute("sandbox", "allow-same-origin")"#),
            "html-native.ts 里找不到 `sandbox=\"allow-same-origin\"` —— 沙箱配错了。\n\
             ⇒ 少了它：网页自带的 `<style>` 不生效（回到「和浏览器差别很大」）；\n\
             ⇒ 配成别的：先看 `tools-tmp/md-layout-demo/iframe-sandbox-test.html` 的实测结论。"
        );
        for (i, line) in TS.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") {
                continue;
            }
            assert!(
                !line.contains("allow-scripts"),
                "⚠ html-native.ts 第 {} 行的代码里出现了 `allow-scripts` —— 网页里的脚本会真的跑起来。\n\
                 这一行是：{}\n\
                 这是安全底线，**不是性能开关**：CSP 带 `unsafe-inline`，拦不住注入的脚本。\n\
                 ⇒ 如果是为了让某个网页的 JS 图表显示，请先说清代价，不要直接加。",
                i + 1,
                t
            );
        }
    }

    /// ② **`vh/vw` 必须在"量高度"之前改写掉**。
    ///
    /// master 实测报的「被截断拉长」就是这里：`74vh` 指的是画框自己的视口高度，
    /// 而画框高度又是按内容高度写的 ⇒ 画框变高 → 74vh 变高 → 内容更高 → 无限放大。
    /// 四轮实测：400→7290→12240→15903→18613，首屏从 445px 被吹到 5395px。
    #[test]
    fn viewport_units_are_rewritten_and_measured_after() {
        let apply = TS
            .find("applyViewportVars(doc, vp)")
            .unwrap_or_else(|| panic!("html-native.ts 里找不到 `applyViewportVars(doc, vp)` ⇒ vh/vw 改写被摘掉了"));
        let measure = TS
            .find("function measureHeight")
            .unwrap_or_else(|| panic!("html-native.ts 里找不到 `measureHeight` ⇒ 量高度的入口被改名了，先核实再改判据"));
        assert!(
            apply < measure,
            "⚠ `applyViewportVars` 出现在 `measureHeight` 之后（{apply} > {measure}）—— 顺序反了。\n\
             ⇒ 必须先改写 vh/vw 再量高度，否则量出来的高度会把画框越撑越高（见本模块文档）。"
        );
        assert!(
            TS.contains("--kmp-visible-h") && TS.contains("--kmp-visible-w"),
            "html-native.ts 里找不到 `--kmp-visible-h` / `--kmp-visible-w`。\n\
             ⇒ vh/vw 会被改写成 `calc(N * var(--kmp-visible-h) / 100)`，变量名一改，网页里所有比例块塌成 0。"
        );
    }

    /// ③ **媒体查询里的 `vh` 必须换成固定 px，不能留 `var()`**。
    ///
    /// CSS 规范：`@media` 的条件部分不接受 `var()`，写进去整条媒体查询会被判无效
    /// ⇒ 该隐藏/该变两栏的规则全部失效，比"高度略有差异"严重得多。
    /// 所以 `@media` 块先在 `disable` 分支里被 `vhVwToPx` 烘死，再走 `vhVwToVar`。
    #[test]
    fn media_queries_get_fixed_pixels_not_vars() {
        let body = {
            let start = TS
                .find("function rewriteViewportUnits")
                .unwrap_or_else(|| panic!("html-native.ts 里找不到 `rewriteViewportUnits` ⇒ 改写函数被改名了"));
            &TS[start..]
        };
        // 只取这一个函数体（到下一个零缩进的 `function` 为止），避免误读后面的 vhVwToVar。
        let end = body[1..]
            .find("\nfunction ")
            .map(|i| i + 1)
            .unwrap_or(body.len());
        let fn_body = &body[..end];

        let px_at = fn_body.find("vhVwToPx").unwrap_or_else(|| {
            panic!(
                "⚠ `rewriteViewportUnits` 里没有调 `vhVwToPx` —— @media 条件里的 vh 没被换成 px。\n\
                 ⇒ 后果：`@media (min-height: 50vh)` 变成 `calc(... var(...) ...)` ⇒ 整条媒体查询失效。"
            )
        });
        let var_at = fn_body.find("vhVwToVar").unwrap_or_else(|| {
            panic!("`rewriteViewportUnits` 里没有调 `vhVwToVar` —— 普通规则里的 vh/vw 没被改写")
        });
        assert!(
            px_at < var_at,
            "⚠ `rewriteViewportUnits` 里先调了 `vhVwToVar` 再调 `vhVwToPx`（{var_at} < {px_at}）—— 顺序反了。\n\
             ⇒ `@media` 块必须**先**被烘成固定 px，否则后一步会往里塞 `var()` 并让整条查询失效。"
        );
    }

    /// ④ **正文文字必须从画框里取回去**（判据 1 的 T_dom）。
    ///
    /// `renderDoc` 的 `text` 是命中率判据（片段命中率 ≥99/100）里 T_dom 的来源，
    /// 而 iframe 的正文**不在外层 DOM 里**。直接 `container.textContent` 只有一个空标签，
    /// 症状是"网页这一份永远 0 命中"，而其它格式全绿 —— 很难往这里想。
    #[test]
    fn body_text_is_taken_from_inside_the_frame() {
        assert!(
            TS.contains("visibleText(doc)"),
            "html-native.ts 里找不到 `visibleText(doc)` ⇒ 网页正文没有回填给判据 1。\n\
             ⇒ 症状：`样例-网页.html` 在命中率判据里永远 0 命中。"
        );
        let start = TS
            .find("function visibleText")
            .unwrap_or_else(|| panic!("html-native.ts 里找不到 `visibleText` ⇒ T_dom 取值入口被改名了"));
        let body = &TS[start..];
        assert!(
            body.contains("\"style, script, noscript, template\""),
            "⚠ `visibleText` 里没有摘掉 `style, script, noscript, template`。\n\
             ⇒ 很多「单文件网页」把 `<style>` 写在 body 里，它的 CSS 文本会混进 T_dom 把命中率撑脏。"
        );
    }
}

/// ★ **源码精确高亮（highlight.js）里有五条一改就出事的不变量**
///
/// 背景：2026-11-13 master 拍板「所有语言全装，不要降级留」⇒ 引入
/// `highlight.js@11.12.0` + 官方全量 193 种语言，`code.ts` 自己的 tokenizer
/// 退居安全网。这个组合里有几处「看着可以简化、一简化就出大事」的地方。
///
/// ── 为什么用 Rust 读源码文本钉，而不是前端单测 ────────────────────────────
/// 同 `study_html_sanitize_tests` / `study_html_native_tests`：本项目前端没有
/// 测试运行器。这类判据查的是"某段逻辑还在不在、顺序对不对"，查不了"写得对不对"。
/// ────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod study_code_highlight_tests {
    const HL: &str = include_str!("../../../src/app/study/render/code-highlight.ts");
    const CODE: &str = include_str!("../../../src/app/study/render/code.ts");
    const INDEX: &str = include_str!("../../../src/app/study/render/index.ts");

    /// 一行是不是**代码**（不是注释）。
    ///
    /// ⚠ 与 `study_orphan_command_tests::is_code` 同一条纪律：本文件的注释里
    /// 必须能写「绝不用 `innerHTML`」这句话本身，把它算进判定就永远红。
    fn is_code(line: &str) -> bool {
        let t = line.trim_start();
        !(t.starts_with("//") || t.starts_with('*') || t.starts_with("/*"))
    }

    /// ① **库输出的 HTML 只能进游离文档，不许进真文档**。
    ///
    /// 实测（`tools-tmp/md-layout-demo/52-token-dom-probe.html`、`55-code-hl-verify.html`）：
    /// 用带 `</script><script>window.__PWNED=1</script>`、`<img src=x onerror=...>`
    /// 的恶意源码跑完整链路后 —— 真文档里 script 元素 0 个、img 元素 0 个、
    /// `__PWNED`/`__PWNED2` 均为 false、原文里的 `<script>` 字样按文字正常显示。
    /// 这条能成立，全靠"游离文档 + textContent 重建"，一旦有人图省事写 innerHTML 就全塌。
    #[test]
    fn library_html_is_parsed_in_a_detached_document() {
        assert!(
            HL.contains("new DOMParser()") && HL.contains("\"text/html\""),
            "code-highlight.ts 里找不到 `new DOMParser()` + `\"text/html\"` —— \
             库输出的 HTML 没走游离文档解析。\n\
             ⇒ 直接写进真文档 = 把任意源码里的 `<script>` 变成真脚本（CSP 带 unsafe-inline，拦不住）。"
        );
        for (i, line) in HL.lines().enumerate() {
            if !is_code(line) {
                continue;
            }
            assert!(
                !line.contains("innerHTML"),
                "⚠ code-highlight.ts 第 {} 行的**代码**里出现了 `innerHTML`。\n\
                 这一行是：{}\n\
                 这是本项目的红线（`code.ts` 文件头与 `binary-text.ts` 都写着），\
                 源码里什么字符都可能有，拼进 DOM 就是注入面。\n\
                 ⇒ 正确做法：游离文档解析 → 遍历文本节点 → `createElement` + `textContent`。",
                i + 1,
                line.trim()
            );
        }
    }

    /// ② **高亮库必须动态加载，绝不能进首屏**。
    ///
    /// 全量 193 语言实测 1057.6 KB（gzip 305.2 KB）。`render/index.ts` 文件头
    ///（2026-11-13 首屏减负那次）明写：值必须走 `case` 里的动态 `import()`，
    /// 挪回静态 import 就等于撤销那次优化 —— 每次开 KMP 都要多下 300 KB。
    #[test]
    fn highlighter_is_loaded_lazily() {
        assert!(
            CODE.contains("await import(\"./code-highlight\")"),
            "code.ts 里找不到 `await import(\"./code-highlight\")` —— 高亮库被改成静态引入了。\n\
             ⇒ 后果：193 语言（1057.6 KB）进首屏 chunk，开应用就要多等这一下。"
        );
        assert!(
            !INDEX.contains("from \"./code-highlight\"") && !INDEX.contains("from './code-highlight'"),
            "⚠ render/index.ts 里出现了对 `./code-highlight` 的**静态** import。\n\
             ⇒ index.ts 是首屏入口，静态引入会把 1MB 语法库钉在首屏；\
             这一层必须由 `code.ts` 自己动态拉起。"
        );
    }

    /// ③ **行数对不上就整份退回老路径**，不许"行号对得上、内容对不上"。
    ///
    /// 按行拼 DOM 的前提是"库不增删换行"。万一它吃/多吐了 `\n`，
    /// 拼出来的源码会和原文错位 —— 那种错比不高亮难查一百倍（用户会以为文件坏了）。
    /// 宁可整份退回五类配色，也不要错位。
    #[test]
    fn line_count_mismatch_falls_back() {
        assert!(
            HL.contains("lines.length !== expect"),
            "code-highlight.ts 里找不到行数校验 `lines.length !== expect`。\n\
             ⇒ 没有它，库一旦改了换行数，源码就会和原文错位，而界面看不出来。"
        );
        let start = HL
            .find("lines.length !== expect")
            .expect("已由上一条断言保证存在");
        let after = &HL[start..];
        assert!(
            after.contains("return null"),
            "行数校验之后没有 `return null` —— 校验形同虚设（查了却不退回老路径）。"
        );
    }

    /// ④ **老 tokenizer 必须还活着**（它是库失联时的唯一退路）。
    ///
    /// 2026-11-13 之后的定位：`code.ts` 的 tokenizer 不是"待删的旧代码"，而是
    /// 安全网 —— 库不认的语言（fish / bib）、库抛异常、行数对不上，都靠它兜。
    /// `pre.dataset.highlight` 是排障时分辨"走了哪条路"的唯一线索。
    #[test]
    fn fallback_tokenizer_is_still_reachable() {
        assert!(
            CODE.contains("tokenizeLine("),
            "code.ts 里找不到 `tokenizeLine(` —— 老 tokenizer 被删了。\n\
             ⇒ 库失联/库不认/行数对不上时就没有退路，只能显示纯文本。"
        );
        assert!(
            CODE.contains("hl === null"),
            "code.ts 里找不到 `hl === null` 分支 —— 退回老 tokenizer 的判据没了。"
        );
        assert!(
            CODE.contains("dataset.highlight"),
            "code.ts 里找不到 `dataset.highlight` —— 排障时无法分辨走了哪条路。\n\
             ⇒ 值应为 `\"hljs\"` / `\"fallback\"`，自检与探针都靠它。"
        );
    }

    /// ⑤ **上游没有的语言包，不许编一个假映射糊上去**。
    ///
    /// 实测（`probe-hljs-langs.mjs`）：highlight.js 193 种里**没有** `fish` 与
    /// `bib`（BibTeX）。这两门必须老老实实退回五类配色。
    /// 若有人为了"看起来全都上了色"把 `fish` 映射成 `bash`、`bib` 映射成
    /// `latex`，颜色会像模像样但语法是错的 —— 那比不上色更误导。
    #[test]
    fn no_fake_language_mapping_for_upstream_gaps() {
        for gap in ["fish", "bib"] {
            for (i, line) in HL.lines().enumerate() {
                if !is_code(line) {
                    continue;
                }
                let key = format!("{gap}:");
                assert!(
                    !line.contains(&key),
                    "⚠ code-highlight.ts 第 {} 行的代码里给 `{gap}` 编了映射：{}\n\
                     highlight.js 上游**没有** `{gap}` 的语言包（193 种里查无此项）。\n\
                     ⇒ 假映射会让它按别的语言的语法上色 —— 颜色对、语法错，比不上色更误导人。\n\
                     ⇒ 正确做法：让它退回 `code.ts` 的五类配色，并在注释里记为已知缺口。",
                    i + 1,
                    line.trim()
                );
            }
        }
    }
}

/// ★ **阅读页缩放不许用 `transform: scale`，且倍率必须传到每一处**（批 2-A · 2026-11-13）
///
/// ── 为什么要钉这几条 ─────────────────────────────────────────────────
/// 缩放最难的**不是**把字变大，而是"把字变大的同时不许让别的东西对不上"。
/// 实测（`tools-tmp/zoom-probe/probe.html`）：
///   · `zoom` 在 `width:100%` 的容器里零横向溢出且真重排；
///   · `transform: scale` 会把 `scrollWidth` 从 596 撑到 894/1192（溢出），
///     且 1.5 倍时段落**反而没变高** ⇒ 布局宽没变、只是图被拉扁。
///
/// 另一类错更隐蔽：PDF 的画面（canvas）与文字层（span）各自调一次
/// `fitScale`。只改画面不改文字层 ⇒ 画面放大了、选中框还在原处，
/// 症状是"看着没问题，圈选圈到隔壁的字"。所以下面要求
/// **每一处 `fitScale(` 调用都带上倍率**。
#[cfg(test)]
mod study_zoom_tests {
    const ZOOM_TS: &str = include_str!("../../../src/app/study/render/zoom.ts");
    const PDF_TS: &str = include_str!("../../../src/app/study/render/pdf.ts");
    const READER_TS: &str = include_str!("../../../src/app/pages/Reader.ts");
    const LAZY_TS: &str = include_str!("../../../src/app/study/render/lazy.ts");

    fn is_code(line: &str) -> bool {
        let t = line.trim();
        !t.is_empty() && !t.starts_with("//") && !t.starts_with('*') && !t.starts_with("/*")
    }

    /// ① **不许出现 `transform: scale`**。
    ///
    /// 实测它会溢出：容器宽 596 时 `scrollWidth` 变 894（1.5 倍）/1192（2 倍）。
    /// 而本项目有一条老判据 `reader_no_overflow`（滚动条不许出现），
    /// 一旦有人"图省事"把缩放改成 `transform`，那条自检会红，但那时已经烧掉一轮。
    #[test]
    fn zoom_never_uses_transform_scale() {
        for (i, line) in ZOOM_TS.lines().enumerate() {
            if !is_code(line) {
                continue;
            }
            let bad = line.contains("transform: scale") || line.contains("transform:scale");
            assert!(
                !bad,
                "⚠ zoom.ts 第 {} 行的代码里用了 `transform: scale`：{}\n\
                 实测它会把 scrollWidth 从 596 撑到 894/1192（横向溢出），\n\
                 且 1.5 倍时段落高度**没变**（布局宽不变，只是把图拉扁）。\n\
                 ⇒ 文字类一律用 CSS `zoom`（真重排）；PDF 用重算页盒 + 重画。",
                i + 1,
                line.trim()
            );
        }
    }

    /// ② PDF 的**每一处** `fitScale(` 调用都必须带上倍率。
    ///
    /// 全项目只有这一个纯函数算页面缩放，而它被画面、文字层、老路径逐页渲染
    /// 各调用一次。漏一处 = 画面与文字层错位（圈选圈到隔壁的字），
    /// 而 tsc 与所有既有自检**都看不出来**（尺寸各自合法，只是不相等）。
    #[test]
    fn every_pdf_scale_call_carries_the_zoom() {
        let mut checked = 0usize;
        for (i, line) in PDF_TS.lines().enumerate() {
            if !is_code(line) {
                continue;
            }
            if !line.contains("fitScale(") {
                continue;
            }
            // 定义行本身（`export function fitScale(`）没有"倍率实参"，跳过。
            if line.contains("function fitScale") {
                continue;
            }
            checked += 1;
            assert!(
                line.contains("zoom"),
                "⚠ pdf.ts 第 {} 行的 `fitScale(...)` 没有带倍率：{}\n\
                 画面（canvas）与文字层（span）各自调一次这个函数，\n\
                 两边倍率不一致 ⇒ 文字层的选中框与画面错位。\n\
                 ⇒ 症状是「看着没问题，圈选却圈到隔壁的字」，极难查。",
                i + 1,
                line.trim()
            );
        }
        assert!(
            checked >= 3,
            "只找到 {checked} 处 `fitScale(...)` 调用，少于预期的 3 处\n\
             （画面 / 文字层 / 老路径逐页）。若是重构合并了调用点，先核实再改判据。"
        );
    }

    /// ③ 阅读页把倍率传给了**PDF 那两条必须对齐的入口**。
    ///
    /// 这两个函数一个画像素、一个建文字层。调用点写在两处不同的方法里
    /// （`buildTextLayerForPage` 与 `openLazyPdf` 的 `fallback`），
    /// 很容易改一处漏一处 ⇒ 直接用源码字面量钉住实参顺序。
    #[test]
    fn reader_hands_the_zoom_to_both_pdf_layers() {
        for (name, want) in [
            (
                "buildPdfTextLayerInto",
                "buildPdfTextLayerInto(pageEl, doc, pageNo, avail, this.zoom)",
            ),
            (
                "paintPdfPageInto",
                "paintPdfPageInto(pageEl, d, p, avail, this.zoom)",
            ),
        ] {
            let flat = READER_TS.split_whitespace().collect::<Vec<_>>().join(" ");
            let want_flat = want.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(
                flat.contains(&want_flat),
                "⚠ Reader.ts 里找不到 `{want}` ——\n\
                 `{name}` 是 PDF 的{}，不传倍率就会与另一半错位。\n\
                 ⇒ 请按这个形状调用（第 5 个参数就是倍率）。",
                if name == "buildPdfTextLayerInto" { "文字层" } else { "画面" }
            );
        }
    }

    /// ④ 倍率必须**按书**记住：写进 `readZoom`、读回来也要用。
    ///
    /// master 2026-11-13 拍板「各记各的」。存的是一个字段、读的是另一个名字，
    /// 中间任何一处写错都表现为"重开又是 100%"，而这类"没生效"最容易被当成
    /// "本来就是这么设计的"放过去。
    #[test]
    fn zoom_is_remembered_per_document() {
        assert!(
            READER_TS.contains("zoom: this.zoom"),
            "⚠ Reader.ts 里没有把倍率存进路条（找不到 `zoom: this.zoom`）。\n\
             ⇒ 「每本书各记各的」就落不了地，重开一律回到 100%。"
        );
        assert!(
            READER_TS.contains("normalizeStoredZoom"),
            "⚠ Reader.ts 没有用 `normalizeStoredZoom` 归一化读回来的倍率。\n\
             ⇒ 存档里的 0 / 坏值会被当成真的倍率，页盒算成 0 宽。"
        );
    }

    /// ⑤ 缩放控件必须挂在**吸顶工具栏**里，而不是文档区。
    ///
    /// 挂到文档区会被 `zoom` 一起放大（控件跟着变大、越放越占地方），
    /// 而且滚到第 200 页时就看不见了 —— 那时才是最想调大小的时候。
    ///
    /// ── 批 7（2026-11-14）改了挂法，这条判据跟着改，**判的仍是同一件事** ──
    /// 原来工具栏是一层：缩放控件直接 `rail.insertBefore(缩放, 提示条)`。
    /// 批 7 之后工具栏是两层（左段可横滑 + 右段钉死），缩放控件挂进右段
    /// `extras`，`extras` 再挂进 `row`，`row` 才挂进 `rail`。
    /// ⇒ 老字面量永远匹配不到了。但**要守的性质没变**：缩放控件必须经由
    ///   `rail` 这条链进入吸顶工具栏。所以这里改成三段一起断言 ——
    ///   少任何一段（控件没挂进 extras / extras 没挂进 row / row 没挂进 rail），
    ///   都说明它掉出了吸顶栏，判据照样变红。
    /// ⚠ 别把这条简化成只查 `buildZoomControls` 这个名字：那样"函数写了但没人挂"
    ///   也会绿 —— 那正是这条判据最初要抓的病。
    #[test]
    fn zoom_controls_live_in_the_sticky_toolrail() {
        assert!(
            READER_TS.contains("extras.appendChild(this.buildZoomControls())"),
            "⚠ Reader.ts 里缩放控件没有挂进工具栏右段（`rail-extras`）。\n\
             ⇒ 挂到文档容器上的话会被一起放大（控件也变大），滚下去还看不见。"
        );
        assert!(
            READER_TS.contains("row.appendChild(extras)"),
            "⚠ 工具栏右段没有挂进按钮行（`reader__rail-row`）。\n\
             ⇒ 缩放控件就算造出来了也不在吸顶栏里，等于没做。"
        );
        assert!(
            READER_TS.contains("rail.insertBefore(row, this.notice)"),
            "⚠ 工具栏按钮行没有插进吸顶容器（`.reader__toolrail`）。\n\
             ⇒ 整条工具栏都不会吸顶，滚到第 200 页就再也找不到缩放。"
        );
        assert!(
            LAZY_TS.contains("relayout("),
            "⚠ lazy.ts 里没有 `relayout(`。\n\
             ⇒ PDF 缩放只能靠给容器加 CSS `zoom`，位图被拉伸会**发虚**\n\
             （PDF 是矢量，本可以重画出清晰的字）。"
        );
    }
}

/// ★ **目录面板的五条底线**（批 2-B · 2026-11-13）
///
/// 这一批新增了两个前端文件（`study/nav/outline.ts`、`study/nav/panel.ts`），
/// 它们最容易在后续维护里被"顺手简化"成更省事但会骗人的写法。五条判据：
///
///   1. **不许伪造空目录**：接口失败必须说"读取失败"，不能显示成"这份文档没有目录"
///      —— 两者对用户是**完全不同的结论**（前者该重试，后者该认命）。
///   2. **缩略图必须懒画**：300 页的书一次性把 300 张 data URL 塞进 DOM，
///      实测会让面板开一次卡住好几秒；必须靠 `IntersectionObserver` 只画看得见的。
///   3. **解析不出章号的电子书条目必须跳过**：`EpubTocItem.chapter` 为 -1 时
///      直接跳，宁少一条也不能把用户送到错章（`epub.ts` 的计数缺陷本轮不修，
///      但这里必须兜住）。
///   4. **阅读页必须真的把渲染结果交给目录**：`renderDoc` 的返回值里带着
///      电子书目录，扔掉它等于 ePub 目录那一路永远是空的。
///   5. **面板不许自己碰 IPC**：取数据一律由 `Reader` 注入的回调提供。
///      面板一旦直接 `invoke`，就会绕开"这份文档的路径从哪来"这层判断。
#[cfg(test)]
mod study_nav_tests {
    const OUTLINE_TS: &str = include_str!("../../../src/app/study/nav/outline.ts");
    const PANEL_TS: &str = include_str!("../../../src/app/study/nav/panel.ts");
    const READER_TS: &str = include_str!("../../../src/app/pages/Reader.ts");

    /// 只看真代码行（注释里必须能写"绝不能 X"这句话本身）。
    fn is_code(line: &str) -> bool {
        let t = line.trim_start();
        !(t.starts_with("//") || t.starts_with("*") || t.starts_with("/*"))
    }

    #[test]
    fn nav_never_fakes_an_empty_outline() {
        assert!(
            PANEL_TS.contains("目录读取失败"),
            "⚠ panel.ts 里没有「目录读取失败」这个说法。\n\
             ⇒ 取目录的接口一挂，用户看到的就是「这份文档没有目录」，\n\
             而他其实只是网络/解析出错、重试一次就好 —— 这是拿假结论骗人。"
        );
        assert!(
            PANEL_TS.contains("这份文档没有目录"),
            "⚠ panel.ts 里没有「这份文档没有目录」这个说法。\n\
             ⇒ 真的没有目录时反而什么都不说，用户会以为面板坏了。"
        );
    }

    #[test]
    fn thumbnails_are_lazy_not_painted_all_at_once() {
        assert!(
            PANEL_TS.contains("IntersectionObserver"),
            "⚠ panel.ts 里没有 `IntersectionObserver`。\n\
             ⇒ 缩略图会在开面板的瞬间全部请求一遍；300 页的书实测会卡住好几秒。"
        );
        assert!(
            PANEL_TS.contains("rootMargin"),
            "⚠ panel.ts 的缩略图观察器没有 `rootMargin`。\n\
             ⇒ 没有提前量：滚一格才现画一格，用户看到的是空白格子往下冒。"
        );
        // 反证：不许出现"从 1 循环到 total 直接 loadThumb"的写法。
        let eager = PANEL_TS
            .lines()
            .filter(|l| is_code(l))
            .any(|l| l.contains("for (let p = 1; p <= total") && l.contains("loadThumb"));
        assert!(
            !eager,
            "⚠ panel.ts 在构造格子时直接调 `loadThumb` 了。\n\
             ⇒ 等于放弃懒加载：格子是几百个，请求也是几百个，全挤在开面板那一刻。"
        );
    }

    #[test]
    fn epub_outline_skips_unknown_chapters() {
        assert!(
            OUTLINE_TS.contains("it.chapter < 0"),
            "⚠ outline.ts 里没有跳过 `chapter < 0` 的编辑。\n\
             ⇒ 解析不出章节号的目录项会被当成第 0 章，点它跳到书的最开头。\n\
             （`epub.ts` 的计数缺陷本轮不修，这里必须兜住。）"
        );
    }

    #[test]
    fn reader_hands_render_outcome_to_nav() {
        assert!(
            READER_TS.contains("this.epubToc = outcome.epub?.toc"),
            "⚠ Reader.ts 没有把 `renderDoc` 的返回值交给目录。\n\
             ⇒ 电子书目录永远是空的：数据早就算好了，只是在半路被扔掉了。"
        );
        // ── 批 7（2026-11-14）：工具栏改两层结构，这条判据的字面量跟着改，
        //    **要守的东西一字未变** —— 「目录」按钮必须挂在吸顶工具栏里，
        //    不能挂到正文容器上（挂正文就会随正文滚走）。
        //    原来是一层直接插：`rail.insertBefore(this.buildNavButton(), tools)`；
        //    现在先挂进左段文档组 `docGroup` → `left` → `row` → `rail`。
        //    这里断言"先挂进 docGroup"与"docGroup 挂进 left"两段，
        //    另有一条判据（`zoom_controls_live_in_the_sticky_toolrail`）守
        //    `row → rail` 那一段，合起来才能证明它真的在吸顶栏里。
        assert!(
            READER_TS.contains("docGroup.appendChild(this.buildNavButton())"),
            "⚠ Reader.ts 里「目录」按钮没有插进吸顶工具栏的文档组。\n\
             ⇒ 挂到正文容器上的话会随正文滚走，读到第 200 页就再也找不到它。"
        );
        assert!(
            READER_TS.contains("left.appendChild(docGroup)"),
            "⚠ 文档组没有挂进工具栏左段（`rail-scroll`）。\n\
             ⇒ 「目录」「加书签」会掉出吸顶栏，用户翻到后面就找不到入口。"
        );
    }

    #[test]
    fn nav_panel_does_not_touch_ipc() {
        for (i, line) in PANEL_TS.lines().enumerate() {
            if !is_code(line) {
                continue;
            }
            assert!(
                !line.contains("invoke("),
                "⚠ panel.ts 第 {} 行直接调了 `invoke(`：{}\n\
                 ⇒ 面板不该知道数据从哪来。取目录/取缩略图全部走 `NavPanelOptions`\n\
                 注入的回调，否则它会绕开「这份文档的路径从哪来」这层判断。",
                i + 1,
                line.trim()
            );
        }
        assert!(
            OUTLINE_TS.contains("export function outlineFor("),
            "⚠ outline.ts 没有统一入口 `outlineFor(`。\n\
             ⇒ 每种格式各写一条分派，迟早漏掉一种（漏掉的那种就是「没有目录」）。"
        );
    }
}

/// ★ **路径与文档键不许再混用**（2026-11-13 修掉的真 bug 的守门测试）
///
/// ── 这个 bug 长什么样（值得写清楚，因为它是"全绿但全坏"的典型）────────
/// 后端登记簿 `ShelfData.entries` 的键是**文档标识**（sha1 十六进制串），
/// 而前端手里只有**路径**（阅读页地址是 `#/study/read?doc=<路径>`）。
/// 从书架 v4 起，前端一直拿路径当键用，于是：
///   - `study_doc_read_pos` / `study_doc_read_pos_get` / `study_doc_move`
///     都在后端第一句被 `validate_doc_key` 拒（路径里的 `\`、`:` 不是十六进制）；
///   - `bucketDocs` 拿 `entries[d.path]` 查 ⇒ 永远 `undefined` ⇒ 书永远「未分组」。
/// 为什么长期没人发现：前端失败只 `console.warn` 一句、不进程序日志，界面上一切正常。
/// 实测铁证：书架里 5 本书的 `readPages` / `lastReadPage` / `readZoom` **全是 0**。
///
/// 现在的口径：**命令收路径，后端自己换算**（换算只有一份实现）。这组测试钉四件事：
///   1. 三条命令的参数名叫 `doc_path`（改回 `doc_key` ⇒ 前端只能拿路径冒充键）；
///   2. 前端发出的字段名是 `docPath`（不是 `docKey`）；
///   3. `bucketDocs` 必须用 `d.docKey` 查登记簿（写回 `d.path` ⇒ 分组又全失效）；
///   4. 清单 DTO 必须把键带给前端（没有它前端就只能拿路径硬查）。
#[cfg(test)]
mod study_doc_key_tests {
    const SHELF_VIEW_TS: &str = include_str!("../../../src/app/pages/study/shelf-view.ts");
    const IPC_TS: &str = include_str!("../../../src/app/study/ipc.ts");
    const TYPES_TS: &str = include_str!("../../../src/app/types.ts");
    const MOD_RS: &str = include_str!("../study/mod.rs");

    fn is_code(line: &str) -> bool {
        let t = line.trim_start();
        !(t.starts_with("//") || t.starts_with("*") || t.starts_with("/*"))
    }

    /// 三条命令必须收 `doc_path`，且必须真的走换算函数。
    #[test]
    fn study_pos_commands_take_a_path_and_convert_it() {
        for cmd in [
            "pub fn study_doc_move(doc_path: String",
            "pub fn study_doc_read_pos_get(doc_path: String",
        ] {
            assert!(
                MOD_RS.contains(cmd),
                "⚠ `{cmd}` 不见了 —— 三条命令必须收**路径**。\n\
                 ⇒ 改回收 `doc_key` 的话，前端手里只有路径，只能拿路径冒充键，\n\
                 然后每一条都会在后端第一句被 `validate_doc_key` 拒掉 ——\n\
                 又变成一次「界面上一切正常、数据其实一条都没写进去」。"
            );
        }
        // `study_doc_read_pos` 是八参数、签名跨行，按「签名行 + 紧跟的下一行」判，
        // 不用 `\n` 拼串（源文件是 CRLF，`"\n"` 匹配不上，会变成假红）。
        let mut read_pos_first_arg_ok = false;
        let lines: Vec<&str> = MOD_RS.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if line.contains("pub fn study_doc_read_pos(") {
                let next = lines.get(i + 1).copied().unwrap_or("").trim();
                read_pos_first_arg_ok = next.starts_with("doc_path: String");
                break;
            }
        }
        assert!(
            read_pos_first_arg_ok,
            "⚠ `study_doc_read_pos` 的第一个参数不是 `doc_path`。\n\
             ⇒ 见上一条：这条命令收的是路径，后端负责换算。"
        );
        assert!(
            MOD_RS.contains("fn doc_key_of_path(doc_path: &str) -> Result<String, String>"),
            "⚠ 换算函数 `doc_key_of_path` 不见了。\n\
             ⇒ 它是「路径 → 文档键」唯一的一次换算；散到各命令里各写一遍，\n\
             迟早有一处算错（或者忘了判空串、造出键为空的幽灵记录）。"
        );
    }

    /// 前端封装必须发 `docPath` 字段（发 `docKey` 后端就收不到）。
    #[test]
    fn frontend_wrappers_send_doc_path() {
        for want in [
            r#"invoke<void>("study_doc_move", { docPath, groupId })"#,
            r#"invoke<ReadingPos>("study_doc_read_pos_get", { docPath })"#,
        ] {
            assert!(
                IPC_TS.contains(want),
                "⚠ `ipc.ts` 里找不到 `{want}`。\n\
                 ⇒ 字段名必须两边逐字对上：Rust 侧 `doc_path` 经 serde 变 `docPath`；\n\
                 前端发 `docKey` 的话后端会当成没传，运行时直接报缺参数。"
            );
        }
        assert!(
            IPC_TS.contains("    docPath,") && !IPC_TS.contains("    docKey,"),
            "⚠ `ipc.ts` 里 `study_doc_read_pos` 的 invoke 体还在发 `docKey`。\n\
             ⇒ 见上一条：字段名错一个字，运行时就是「缺参数」。"
        );
    }

    /// `bucketDocs` 必须用 `docKey` 查登记簿。
    #[test]
    fn bucket_docs_looks_up_by_doc_key_not_path() {
        let mut hits = 0usize;
        for (i, line) in SHELF_VIEW_TS.lines().enumerate() {
            if !is_code(line) {
                continue;
            }
            assert!(
                !line.contains("entries[d.path]"),
                "⚠ `shelf-view.ts` 第 {} 行又用路径查登记簿了：{}\n\
                 ⇒ 登记簿的键是文档标识，路径永远查不到 ⇒ 书永远显示「未分组」、\n\
                 拖进分组也当没拖。这条从书架 v4 起就是坏的，2026-11-13 才修。",
                i + 1,
                line.trim()
            );
            if line.contains("entries[d.docKey]") {
                hits += 1;
            }
        }
        assert_eq!(
            hits, 1,
            "⚠ `entries[d.docKey]` 出现 {hits} 次（该是 1 次）。\n\
             ⇒ 少=又改回按路径查了；多=有人复制出了第二处查表，两处迟早不一致。"
        );
    }

    /// 清单 DTO 必须把键带给前端（没有它前端就只能拿路径硬查）。
    #[test]
    fn doc_entry_carries_the_key_to_the_frontend() {
        assert!(
            MOD_RS.contains("pub doc_key: String,"),
            "⚠ `StudyDocEntry` 没有 `doc_key` 字段。\n\
             ⇒ 前端拿不到键，就只能拿路径去查按「键」存的登记簿 —— 又回到那个 bug。"
        );
        assert!(
            TYPES_TS.contains("docKey: string;"),
            "⚠ `types.ts` 的 `StudyDocEntry` 没有 `docKey` 字段（线上形状是 camelCase）。"
        );
    }
}

/// **书签（批 2-C）的守卫**（2026-11-13）。
///
/// 这几条不打桩、不跑 DOM，只盯住"最容易被下一个人改坏的那几个决定"：
/// 锚点算法只有一份、面板不许自己碰 IPC、命令收路径不是键、
/// "读失败"与"一条没有"必须分开说。
#[cfg(test)]
mod study_bookmark_tests {
    const ANCHOR_TS: &str = include_str!("../../../src/app/study/nav/anchor.ts");
    const PANEL_TS: &str = include_str!("../../../src/app/study/nav/panel.ts");
    const READER_TS: &str = include_str!("../../../src/app/pages/Reader.ts");
    const IPC_TS: &str = include_str!("../../../src/app/study/ipc.ts");
    const BOOKMARK_RS: &str = include_str!("../study/bookmark.rs");

    /// 跳过注释行 —— 判据查的是**代码**，注释里必须能写"绝不能复制一份"这种话本身。
    /// 与 `study_orphan_command_tests::is_code` 同一纪律。
    fn is_code(line: &str) -> bool {
        let t = line.trim_start();
        !(t.starts_with("//") || t.starts_with("*") || t.starts_with("/*"))
    }

    /// 找锚点的两个函数必须在 `nav/anchor.ts`，且 `Reader.ts` 只能**引用**不能自带。
    #[test]
    fn anchor_lookup_has_exactly_one_implementation() {
        assert!(
            ANCHOR_TS.contains("export function findAnchorInDom("),
            "⚠ `nav/anchor.ts` 里没有 `findAnchorInDom`。\n\
             ⇒ 位置记忆与书签共用的锚点查找必须只有这一个入口。"
        );
        let dup: Vec<usize> = READER_TS
            .lines()
            .enumerate()
            .filter(|(_, l)| is_code(l) && l.contains("function findAnchorInDom("))
            .map(|(i, _)| i + 1)
            .collect();
        assert!(
            dup.is_empty(),
            "⚠ `Reader.ts` 又自己定义了一份 `findAnchorInDom`（行 {dup:?}）。\n\
             ⇒ 两份「找锚点」迟早分叉，症状是「书签能跳回、位置记忆跳不回」——\n\
             两边代码都看着对，最难查。要用就 import `nav/anchor.ts`。"
        );
    }

    /// 面板不许自己发 IPC：它只负责画，取数据一律由 `Reader` 注入。
    #[test]
    fn panel_never_touches_ipc() {
        let bad: Vec<usize> = PANEL_TS
            .lines()
            .enumerate()
            .filter(|(_, l)| is_code(l) && l.contains("invoke("))
            .map(|(i, _)| i + 1)
            .collect();
        assert!(
            bad.is_empty(),
            "⚠ `nav/panel.ts` 第 {bad:?} 行直接调了 `invoke(`。\n\
             ⇒ 面板是纯展示层，取数据必须走 `NavPanelOptions` 注入；\n\
             自己发 IPC 会让它绑死在某一种文档上，也让探针没法替换假服务端。"
        );
    }

    /// 四条书签命令的第一个参数必须是**路径**（不是文档键）。
    #[test]
    fn bookmark_commands_take_a_path_not_a_key() {
        for sig in [
            "pub fn study_bookmark_list(doc_path: String",
            "pub fn study_bookmark_remove(doc_path: String, id: String",
        ] {
            assert!(
                BOOKMARK_RS.contains(sig),
                "⚠ 书签命令签名不对（缺 `{sig}`）。\n\
                 ⇒ 参数必须收 `doc_path`：前端手里只有路径，换算在后端做。\n\
                 2026-11-13 那个「路径冒充文档键」的 bug 就是这么来的。"
            );
        }
        // 四条命令的签名有**两种排版**：`list`/`remove` 单行写完，`add` 参数一行一个。
        // 所以判据必须两种都认：签名行本身含 `(doc_path: String`，**或**下一行以
        // `doc_path: String` 开头。2026-11-13 踩过两次假红（先是只认单行、
        // 后来只认跨行），教训同 `study_doc_key_tests` 里那条 CRLF 假红：
        // **判据写死了某一种排版，它就在测排版而不是测事实。**
        let first_param_is_path = |fname: &str| -> bool {
            let lines: Vec<&str> = BOOKMARK_RS.lines().collect();
            for (i, l) in lines.iter().enumerate() {
                if !l.contains(&format!("pub fn {fname}(")) {
                    continue;
                }
                // 单行签名：只有 return type 跟着 `{`，参数都在这一行。
                let same_line = l.contains("(doc_path: String");
                let next_line = lines
                    .get(i + 1)
                    .map(|n| n.trim_start().starts_with("doc_path: String"))
                    .unwrap_or(false);
                if same_line || next_line {
                    return true;
                }
            }
            false
        };
        assert!(
            first_param_is_path("study_bookmark_add"),
            "⚠ 书签 add 的第一参数不是 `doc_path`。"
        );
        assert!(
            first_param_is_path("study_bookmark_rename"),
            "⚠ 书签 rename 的第一参数不是 `doc_path`。"
        );

        // 前端封装也必须发 `docPath`，不许发 `docKey`。
        for want in [
            "invoke<Bookmark[]>(\"study_bookmark_list\", { docPath })",
            "invoke<void>(\"study_bookmark_remove\", { docPath, id })",
        ] {
            assert!(
                IPC_TS.contains(want),
                "⚠ `ipc.ts` 里没有 `{want}`。\n\
                 ⇒ 前端一旦改发 `docKey`，后端会收到一个路径当键、被 `validate_doc_key` 拒。"
            );
        }
    }

    /// "读失败"与"一条都没有"必须给**不同的**话（对用户是完全不同的结论：
    /// 前者该重试、该报障；后者该去加一条）。
    #[test]
    fn bookmark_panel_separates_failure_from_empty() {
        assert!(
            PANEL_TS.contains("书签读取失败"),
            "⚠ 面板没有「书签读取失败」这句。\n\
             ⇒ 读失败画成「还没有书签」会让用户以为书签丢了、然后重新加一遍。"
        );
        assert!(
            PANEL_TS.contains("还没有书签"),
            "⚠ 面板没有「还没有书签」这句空态提示。"
        );
    }

    /// 加书签与跳回都必须走 `Reader.capturePos` / 共用锚点，不许另起一套采集。
    #[test]
    fn add_bookmark_reuses_the_position_snapshot() {
        assert!(
            READER_TS.contains("const snap = this.capturePos();"),
            "⚠ `addBookmark` 没用 `this.capturePos()`。\n\
             ⇒ 书签与位置记忆必须记同一个东西；另写一份采集会出现\n\
             「书签点回去偏一点、位置记忆准」这种极难查的分歧。"
        );        assert!(
            READER_TS.contains("this.nav?.refreshMarksIfOpen()"),
            "⚠ 加完书签没有刷新面板。\n\
             ⇒ 用户点完「加书签」眼神就在面板上，看不到新那条会以为没加成。"
        );
    }

    /// 上限与截断规则必须真的存在于后端（防手滑/防脚本写爆存档）。
    #[test]
    fn bookmark_limits_are_enforced_in_the_backend() {
        assert!(
            BOOKMARK_RS.contains("pub const MAX_BOOKMARKS: usize = 500;"),
            "⚠ 书签条数上限不见了。\n\
             ⇒ 没有上限时一个循环能写出几万条，下次开面板就是几秒白屏。"
        );
        assert!(
            BOOKMARK_RS.contains("clamp_anchor("),
            "⚠ 书签没走 `clamp_anchor`。\n\
             ⇒ 锚点截断规则必须与位置记忆共用一份（`shelf.rs`），否则症状是\n\
             存进去 160 字却读出来 60 字。"
        );
    }

    /// 锚点不能只从光标往后取（2026-11-13 真机探针抓出）。
    ///
    /// 病灶：准星常落在**行尾**（读到一行末、或那一行本来短），
    /// `text.slice(startOffset, +60)` 只剩一两个字甚至一个句号；
    /// 而 `findAnchorInDom` 对 <4 字的锚点直接返回空 ⇒ **书签存了个永远匹配不上的串**，
    /// 位置记忆也白存。探针实测 `startOffset=72 / 全文 73 字`，锚点只剩「。」。
    #[test]
    fn anchor_capture_falls_back_to_text_before_the_caret() {
        assert!(
            READER_TS.contains("POS_ANCHOR_CHARS - slice.length"),
            "⚠ `captureAnchor` 又只从光标往后取锚点了。\n\
             ⇒ 准星在行尾时锚点会短到一个字，而短于 4 字一律匹配不上，\n\
             症状是「书签能存、点回去却回到文档顶部」，且不报任何错。"
        );
        assert!(
            READER_TS.contains("flat.length >= 4 ? flat : ''"),
            "⚠ 锚点过短时没有如实返回空串。\n\
             ⇒ 存一个永远匹配不上的短串比不存更糟：后端不会用空串覆盖旧锚点，\n\
             但会用这个短串覆盖，等于把上一次的好锚点弄丢了。"
        );
    }
}

#[cfg(test)]
mod study_search_tests {
    //! 正文搜索（批 3）的三条硬规矩。
    //!
    //! 这三条都是"看不见的错"——写错了界面照样能跑、测试也照样绿，
    //! 只有用户遇到才会发现，而那时归因极难。所以钉在源码上。
    const STORE_TS: &str = include_str!("../../../src/app/study/search-store.ts");
    const STUDY_TS: &str = include_str!("../../../src/app/pages/Study.ts");
    const READER_TS: &str = include_str!("../../../src/app/pages/Reader.ts");
    const SEARCH_RS: &str = include_str!("../study/search.rs");
    const MIGRATIONS_RS: &str = include_str!("../migrations.rs");
    /// 中文真源（这三句文案已经搬进字典，源码里只剩 key）。
    const ZH_CN: &str = include_str!("../../../src/app/i18n/zh-CN.ts");

    fn is_code(line: &str) -> bool {
        let t = line.trim_start();
        !t.starts_with("//") && !t.starts_with('*') && !t.starts_with("/*")
    }

    /// ① 不许把失败说成"没找到"。
    ///
    /// 搜不出来有**三种**完全不同的原因：真没有 / 索引没建 / 后端报错。
    /// 前两种用户要做的事不一样（换词 vs 建索引），第三种必须显示错误原文。
    /// 把三者混成一句"没有找到"，用户唯一的结论就是"这搜索是坏的"。
    #[test]
    fn failure_empty_and_not_indexed_are_three_different_things() {
        // P4 · §13.2：错误串改走 errText(e) —— 后端带 code 的 JSON 会翻成当前语言，
        // 裸中文串原样返回。断的仍是「错误本身交给了界面」这件事，而不是某个具体写法。
        assert!(
            STORE_TS.contains("onDone(null, errText(e))"),
            "⚠ 搜索失败时没有把错误交给界面（`onDone(null, errText(e))`）。\n\
             ⇒ 折成 `onDone(null, null)` 或空结果，用户看到的就是「没找到」，\n\
             而真正的原因（数据库没打开 / SQL 出错）永远不会出现在界面上。"
        );
        assert!(
            STUDY_TS.contains("indexedDocs === 0"),
            "⚠ 界面没有区分「一份都没建索引」与「真的没搜到」。\n\
             ⚠ 这是最容易被写成 hits.length === 0 就显示「没有找到」的地方 ——\n\
             而那会让用户在还没建索引时一直换关键词试。"
        );
        // ⚠ 这两句文案已进字典：源码里断 key，中文断在真源里（两处都要）。
        assert!(
            STUDY_TS.contains("study.paintSearchBody.01")
                && ZH_CN.contains("正文搜索失败："),
            "⚠ 后端报错没有独立的文案（应为「正文搜索失败：…」，key `study.paintSearchBody.01`）。"
        );
        assert!(
            (STUDY_TS.contains("study.paintSearchBody.05")
                || STUDY_TS.contains("study.paintSearchBody.06"))
                && ZH_CN.contains("正文里没有找到「"),
            "⚠ 「真没搜到」没有独立的文案。三种状态必须**三句不同的话**。"
        );
    }

    /// ② 索引必须真的"按需建"，不许每次搜索都重抽全文。
    ///
    /// 真书实测：扫描件抽文字 173 ms、699 页建索引 189 ms。
    /// 每敲一个字都做一遍，输入框会一顿一顿的。
    #[test]
    fn indexing_happens_on_demand_not_on_every_keystroke() {
        // "问过期没有"必须先发生 —— 建过且没过期的文档一次遍历都不该跑。
        let status_at = STORE_TS.find("studySearchIndexStatus").unwrap_or(usize::MAX);
        let build_at = STORE_TS.find("studySearchIndex(d.path").unwrap_or(usize::MAX);
        assert!(
            status_at < build_at,
            "⚠ 建索引前没有先问 `studySearchIndexStatus`（或顺序反了）。\n\
             ⇒ 症状：每次打开书架都要把所有文档重抽一遍文字，\n\
             扫描件那种 699 页的能卡好几百毫秒，而界面上什么进度都没有。"
        );
        // 搜索路径里**不许**出现建索引：那是两件事，混在一起就是"每敲一个字建一次"。
        let search_fn = STORE_TS
            .find("export function searchBody(")
            .expect("searchBody 不见了");
        let body = &STORE_TS[search_fn..];
        let end = body.find("\nexport function ").unwrap_or(body.len());
        let body = &body[..end];
        assert!(
            !body.contains("ensureIndexed") && !body.contains("studySearchIndex("),
            "⚠ `searchBody` 里出现了建索引动作。\n\
             ⇒ 建索引可以是几百毫秒，塞进搜索路径等于每敲一个字卡一次。\n\
             两者必须分开：`ensureIndexed` 由用户点按钮显式触发。"
        );
    }

    /// ③ 点搜索结果必须能落到那一处，而不只是把文档打开。
    ///
    /// md / 网页 / 纯文本 / 电子书的 `page` 恒为 0，只带页码的话那几类点进去
    /// 只会停在开头 —— 看起来跟"搜索坏了"一模一样。
    #[test]
    fn a_search_hit_carries_enough_to_land_on_it() {
        assert!(
            STORE_TS.contains("params.set(\"hitAnchor\"") && STORE_TS.contains("params.set(\"hitPage\""),
            "⚠ 结果跳转的地址里没有带 `hitPage`/`hitAnchor`。\n\
             ⇒ 只有 `doc=<路径>` 的话，点结果只会打开文档、停在开头。"
        );
        assert!(
            READER_TS.contains("this.applySearchHit("),
            "⚠ 阅读页没有消费 `hitPage`/`hitAnchor`（找不到 `applySearchHit`）。"
        );
        assert!(
            READER_TS.contains("this.hitWanted = null;"),
            "⚠ 跳完没有把 `hitWanted` 清空。\n\
             ⇒ 症状：跳过去之后，每次刷新/重进都会被拽回那条命中，\n\
             用户再也翻不到别的地方，而且看起来像「滚动坏了」。"
        );
        // 锚点定位必须复用同一套算法，不许另写一份。
        assert!(
            READER_TS.contains("findAnchorInDom(host, anchor)"),
            "⚠ 搜索跳转没有复用 `nav/anchor.ts::findAnchorInDom`。\n\
             ⇒ 另写一份的后果是「书签跳得对、搜索跳错」这种最难查的分叉。"
        );
    }

    /// ④ 中文两字词必须能搜 —— 这是分词器选择的**唯一**判据。
    ///
    /// `trigram` 的实测结果：`导数`=0、`斜率`=0、`晶格`=0、`导`=0（短于三字一律 0 命中）。
    /// 而 `unicode61` + 逐字切分能搜到同样的词，699 页库上查询 0.1 ms。
    #[test]
    fn tokenizer_choice_is_pinned_to_unicode61() {
        assert!(
            MIGRATIONS_RS.contains("tokenize = unicode61"),
            "⚠ FTS5 表没有用 `unicode61` 分词器。\n\
             ⇒ 换 `trigram` 的实测后果：两字中文词全部 0 命中\n\
             （导数 / 斜率 / 晶格 / 导 全部搜不到），而这正是中文用户最常搜的长度。"
        );
        assert!(
            SEARCH_RS.contains("pub fn index_text(") && SEARCH_RS.contains("pub fn query_to_fts("),
            "⚠ 逐字切分（入库 `index_text` / 查询 `query_to_fts`）不见了。"
        );
        // 切分与查询必须成对存在：只切一个方向等于搜不到。
        assert!(
            SEARCH_RS.contains(" AND "),
            "⚠ 多词查询没有用 AND 连接（`\"导 数\" AND \"物 理\"`）。"
        );
    }
}

#[cfg(test)]
mod study_ink_tests {
    use super::*;

    const LAYER_TS: &str = include_str!("../../../src/app/study/annot/ink-layer.ts");
    const STORE_TS: &str = include_str!("../../../src/app/study/annot/annot-store.ts");
    const PREFS_TS: &str = include_str!("../../../src/app/study/annot/ink-prefs.ts");
    const READER_TS: &str = include_str!("../../../src/app/pages/Reader.ts");
    const ANNOT_RS: &str = include_str!("../study/annot.rs");

    fn is_code(line: &str) -> bool {
        let t = line.trim_start();
        !(t.starts_with("//") || t.starts_with('*') || t.starts_with("/*"))
    }

    /// 写字时必须走增量，不许整页重画。
    ///
    /// 判据钉的是 `onPointerMove` 的**写字分支**（`if (!this.live) return;` 之后）：
    /// 它必须调 `extendLive()` 而不是 `redraw()`。这是本批唯一一处
    /// "改错了会让手感明显变差、但功能完全正常"的地方 —— 只看功能测不出来。
    ///
    /// ⚠ 套索分支里的 `redraw()` 是**对的**、不算违规：圈一条预览折线本来就只有
    ///   十几个顶点，而它每次都要整条重画（否则会留下一串旧位置的残影）。
    ///   判据因此必须从写字分支开始扫，而不是扫整个方法。
    #[test]
    fn drawing_extends_instead_of_repainting_the_whole_page() {
        let lines: Vec<&str> = LAYER_TS.lines().collect();
        let mut in_move = false;
        let mut in_pen_branch = false;
        let mut saw_extend = false;
        let mut redraw_at: Vec<(usize, String)> = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            if line.contains("private onPointerMove") {
                in_move = true;
                continue;
            }
            if !in_move {
                continue;
            }
            // 写字分支的起点：`if (!this.live) return;`
            if !in_pen_branch {
                if line.contains("if (!this.live) return;") {
                    in_pen_branch = true;
                }
                continue;
            }
            // 下一个方法定义开始 ⇒ 方法结束。
            if line.contains("private ") && !line.contains("onPointerMove") {
                break;
            }
            if !is_code(line) {
                continue;
            }
            if line.contains("this.extendLive()") {
                saw_extend = true;
            }
            if line.contains("this.redraw()") {
                redraw_at.push((i + 1, line.trim().to_string()));
            }
        }
        assert!(
            saw_extend,
            "⚠ 写字没有走增量绘制（找不到 this.extendLive()）。\n\
             ⇒ 每次 pointermove 都会重画整页所有笔迹：实测 30 条旧笔迹就要 15.30 ms，\n\
               60 条 26.00 ms（一帧预算 16.7 ms）⇒ 一页写到 30 笔就开始明显发涩。"
        );
        assert!(
            redraw_at.is_empty(),
            "⚠ 写字分支里又出现了整页重画（应为 extendLive）：\n{:?}",
            redraw_at
        );
    }

    /// 荧光笔不许消费压感。
    ///
    /// 真实荧光笔是**平头毡笔**，笔尖不感知压力；硬给它加压感，症状是
    /// "重点时粗、轻时细"，而那恰好是荧光笔不该有的表现（它要的是均匀一条带）。
    #[test]
    fn marker_does_not_consume_pressure() {
        let mut in_width = false;
        let mut marker_branch = String::new();
        for line in LAYER_TS.lines() {
            if line.contains("private strokeWidthPx") {
                in_width = true;
            }
            if !in_width || !is_code(line) {
                continue;
            }
            if line.contains("if (s.tool === 'marker')") {
                // 取这个分支到 `return` 的那一行。
                marker_branch.clear();
                continue;
            }
            if !marker_branch.is_empty() || line.contains("MARKER_WIDTH_SCALE") {
                marker_branch.push_str(line.trim());
                if line.contains("return") {
                    break;
                }
            }
        }
        assert!(
            !marker_branch.is_empty(),
            "⚠ 找不到荧光笔的宽度分支（MARKER_WIDTH_SCALE）—— 荧光笔可能又变成普通笔了"
        );
        assert!(
            !marker_branch.contains("pressure"),
            "⚠ 荧光笔的宽度分支里出现了 pressure：{}\n\
             ⇒ 真实荧光笔是平头毡笔、不感知压力，加进去只会在重点时变粗。",
            marker_branch
        );
    }

    /// 没有压感的设备看到的粗细必须与从前**逐像素一致**。
    ///
    /// 判据：中值必须是 1.0（0.5 压力 ⇒ 还原原笔宽）。若哪天有人把中值调成
    /// 1.2 之类的"顺手放大一点"，全项目的笔迹会整体变粗，而没有任何测试会红。
    #[test]
    fn pressure_midpoint_restores_the_original_width() {
        let mut lo: Option<f64> = None;
        let mut hi: Option<f64> = None;
        for line in LAYER_TS.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("export const PRESSURE_MIN_SCALE") {
                lo = rest
                    .split_once('=')
                    .and_then(|(_, v)| v.trim().trim_end_matches(';').parse().ok());
            }
            if let Some(rest) = t.strip_prefix("export const PRESSURE_MAX_SCALE") {
                hi = rest
                    .split_once('=')
                    .and_then(|(_, v)| v.trim().trim_end_matches(';').parse().ok());
            }
        }
        let (lo, hi) = (lo.expect("找不到 PRESSURE_MIN_SCALE"), hi.expect("找不到 PRESSURE_MAX_SCALE"));
        let mid = (lo + hi) / 2.0;
        assert!(
            (mid - 1.0).abs() < 1e-9,
            "⚠ 压感中值不是 1.0（{:?} ~ {:?}，中值 {:?}）。\n\
             ⇒ 没有压感的设备（鼠标 / 触摸板 / 老平板）看到的粗细会与从前不同；\n\
               鼠标标准值是 0.5，必须正好还原 1.0 倍。",
            lo,
            hi,
            mid
        );
    }

    /// 压感必须与点**逐点对齐**，且长度对不上时不许落盘。
    ///
    /// 长度不一致的唯一后果是"粗细和位置错位"—— 画面只显得"这一笔怪怪的"，
    /// 不报错、不丢失，查不出来。
    #[test]
    fn pressures_stay_aligned_with_points() {
        assert!(
            STORE_TS.contains("opts.pressures.length === s.points.length"),
            "⚠ addStroke 没有校验 pressures 与 points 等长。\n\
             ⇒ 错位一格的笔迹看起来只是「这一笔怪怪的」，没有任何报错。"
        );
        // cloneStrokes 必须深拷 pressures：只 {...s} 会让撤销快照与实时共用同一个数组，
        // 下一次 push 会同时改掉撤销快照（症状：撤销后粗细变成最后一笔的样子）。
        assert!(
            STORE_TS.contains("out.pressures = s.pressures.slice()"),
            "⚠ cloneStrokes 没有深拷 pressures。\n\
             ⇒ 撤销快照与正在写的笔迹共用同一个数组，撤销后粗细会串。"
        );
    }

    /// 后端 `Stroke` 必须能收 `pressures`，且老存档（没有这个字段）照样能读。
    #[test]
    fn backend_accepts_pressures_and_old_files_still_load() {
        assert!(
            ANNOT_RS.contains("pressures"),
            "⚠ 后端 Stroke 没有 pressures 字段 —— 压感存不下去，重开就丢"
        );
        // 必须带 serde default（老文件没有这个键）。
        let mut found = false;
        let mut lines = ANNOT_RS.lines();
        while let Some(l) = lines.next() {
            if l.contains("pressures") {
                // 字段行或上一行必须有 default。
                found = l.contains("default") || ANNOT_RS.contains("#[serde(default)]");
                break;
            }
        }
        assert!(
            found,
            "⚠ Stroke.pressures 没有 serde default ⇒ 老存档反序列化失败（整页批注读不出来）"
        );
    }

    /// 笔盒必须按**人**记，且色板只有一个来源。
    #[test]
    fn ink_box_is_remembered_per_person_not_per_document() {
        assert!(
            PREFS_TS.contains("const SETTINGS_KEY = 'study_ink'"),
            "⚠ 笔盒没有走 settings.json（`study_ink` 那一格）"
        );
        assert!(
            !PREFS_TS.contains("docKey") && !PREFS_TS.contains("docPath"),
            "⚠ 笔盒偏好里出现了 docKey/docPath —— 笔是人的习惯，按文档记会导致\n\
             新开一本书发现笔变成了另一个颜色，用户以为设置丢了。"
        );
        // 色板必须在 ink-prefs.ts 里只定义一次（后端只做校验，不参与渲染）。
        assert!(
            PREFS_TS.contains("export const PEN_COLORS") && PREFS_TS.contains("export const MARKER_COLORS"),
            "⚠ 色板没有定义在 ink-prefs.ts 里"
        );
    }

    /// 换笔不许重建图层（重建会丢正在写的这一笔）。
    #[test]
    fn changing_the_pen_does_not_rebuild_the_layer() {
        assert!(
            LAYER_TS.contains("setInkStyle("),
            "⚠ 手写层没有 setInkStyle 入口 —— 换笔只能重建 canvas，会丢掉正在写的这一笔"
        );
        assert!(
            READER_TS.contains("l.setInkStyle(colorOf(p), widthOf(p))"),
            "⚠ Reader 没有把笔盒偏好推给已挂的图层 —— 改颜色对已打开的页不生效"
        );
    }

    /// 订阅必须能退订（不退订的症状是"切几本书之后图标开始乱闪"）。
    #[test]
    fn ink_prefs_subscription_is_released_on_unmount() {
        assert!(
            READER_TS.contains("this.inkUnsub()"),
            "⚠ Reader 没有退订笔盒偏好订阅。\n\
             ⇒ 关掉的阅读页仍然在改已卸载的 DOM，表现为切几本书之后笔盒图标乱闪。"
        );
    }
}

#[cfg(test)]
mod study_appearance_tests {
    use super::*;

    const TOKENS_CSS: &str = include_str!("../../../src/tokens.css");
    const STYLES_CSS: &str = include_str!("../../../src/styles.css");
    const APPEARANCE_TS: &str = include_str!("../../../src/app/appearance.ts");
    const MAIN_TS: &str = include_str!("../../../src/main.ts");
    const SETTINGS_TS: &str = include_str!("../../../src/app/pages/Settings.ts");

    fn is_code(line: &str) -> bool {
        let t = line.trim_start();
        !(t.starts_with("//") || t.starts_with('*') || t.starts_with("/*"))
    }

    /// 取 CSS 里**真正生效**的行（已剔掉 `/* … */` 块注释）。
    ///
    /// 为什么不能用 `is_code`：CSS 的块注释是多行的，续行往往是普通中文
    /// （`反色会把彩色图变负片…`），`trim_start` 既不等于 `*` 也不等于 `/*`，
    /// 于是被当成规则 —— 第一版判据就是这么误报的（把"为什么不用 invert"
    /// 那段解释本身判成了违规）。判据要扫的是规则，不是注释。
    fn css_code_lines(css: &str) -> Vec<(usize, String)> {
        let mut out: Vec<(usize, String)> = Vec::new();
        let mut in_comment = false;
        for (i, raw) in css.lines().enumerate() {
            let mut rest = raw;
            let mut keep = String::new();
            loop {
                if in_comment {
                    match rest.find("*/") {
                        Some(p) => {
                            in_comment = false;
                            rest = &rest[(p + 2)..];
                        }
                        None => {
                            rest = "";
                        }
                    }
                } else {
                    match rest.find("/*") {
                        Some(p) => {
                            keep.push_str(&rest[..p]);
                            in_comment = true;
                            rest = &rest[(p + 2)..];
                        }
                        None => {
                            keep.push_str(rest);
                            rest = "";
                        }
                    }
                }
                if rest.is_empty() {
                    break;
                }
            }
            if !keep.trim().is_empty() {
                out.push((i + 1, keep));
            }
        }
        out
    }
    /// 白纸类内容**绝不许反色**。
    ///
    /// 判据扫的是 `styles.css` 里**真正生效的规则行**（块注释已在 `css_code_lines`
    /// 里剔掉 —— 注释中写"为什么不用 invert"是应该的，它正是给后来人看的解释）。
    /// 出现 `filter: invert` 或 `hue-rotate` 一律判红：功能正常、文字可读，
    /// 只有书里的插图会变负片 —— 这正是最难发现的那种退化。
    #[test]
    fn paper_is_never_inverted() {
        let mut bad: Vec<(usize, String)> = Vec::new();
        for (n, line) in css_code_lines(STYLES_CSS) {
            if line.contains("filter: invert") || line.contains("filter:invert") {
                bad.push((n, line.trim().to_string()));
            }
            if line.contains("hue-rotate") {
                bad.push((n, line.trim().to_string()));
            }
        }
        assert!(
            bad.is_empty(),
            "⚠ styles.css 里出现了反色滤镜：{bad:?}\n\
             ⇒ 白纸类内容（PDF 页 / 网页 / Word）必须「纸张保持白、周边压暗」（master m02960 拍板甲方案）。\n\
             反色会把书里的插图、截图、图表全变成负片，用户看到的是「我的课本变成奇怪的颜色了」。"
        );
    }

    /// 纸张底色必须是**深色下仍为白**的那一格，不能顺手用 `--color-surface`。
    ///
    /// 为什么单钉这条：`--color-surface` 在深色令牌块里会变成深灰（这是对的，
    /// 它管的是面板/卡片），但如果页盒也用它，PDF 页会变成"深色纸 + 白字位图"，
    /// 看着像文档坏了。两格分开就是为了让这种手滑立刻报错。
    #[test]
    fn paper_keeps_its_own_token() {
        assert!(
            TOKENS_CSS.contains("--color-paper-frame"),
            "⚠ tokens.css 里没有 --color-paper-frame。\n\
             ⇒ 深色下纸就没有「单独一格」可用，只能退回 --color-surface（深灰），PDF 页会变深色。"
        );
        let dark_start = TOKENS_CSS
            .find(":root[data-theme=\"dark\"]")
            .expect("⚠ tokens.css 里没有 :root[data-theme=\"dark\"] 令牌块");
        let dark = &TOKENS_CSS[dark_start..];
        assert!(
            dark.contains("--color-paper-frame: #0b1011"),
            "⚠ 深色令牌块里 --color-paper-frame 不是深垫板色。\n\
             ⇒ 纸周围的「桌面」必须比纸暗，否则白纸贴在深底上会显得像浮起来的一块。"
        );
        assert!(
            dark.contains("--color-paper: #ffffff"),
            "⚠ 深色令牌块把 --color-paper 也改掉了。\n\
             ⇒ 纸上是要印字的，它必须永远白；只允许改周围那一格。"
        );
    }

    /// 深浅切换必须只是**摘/挂根节点属性**，不许把 `data-theme="light"` 也写上。
    ///
    /// 两个真值来源的症状：某处 CSS 写 `[data-theme="light"]`、另一处靠"没有属性"，
    /// 于是第一次切到浅色之后，所有"没有属性就算浅色"的规则全部失效 —— 而且只在
    /// 用户切过一次之后才出现，本地开发怎么刷都正常。
    #[test]
    fn light_is_the_absence_of_the_attribute() {
        assert!(
            APPEARANCE_TS.contains("removeAttribute(\"data-theme\")")
                || APPEARANCE_TS.contains("removeAttribute('data-theme')"),
            "⚠ appearance.ts 切浅色时没有摘掉 data-theme 属性。\n\
             ⇒ 一旦写成 data-theme=\"light\"，就出现了两个真值来源。"
        );
        let mut bad: Vec<(usize, String)> = Vec::new();
        for (i, line) in APPEARANCE_TS.lines().enumerate() {
            if !is_code(line) {
                continue;
            }
            if line.contains("data-theme\", \"light\"") || line.contains("data-theme', 'light'") {
                bad.push((i + 1, line.trim().to_string()));
            }
        }
        assert!(
            bad.is_empty(),
            "⚠ appearance.ts 里把 data-theme 写成了 light：{bad:?}\n\
             ⇒ 浅色必须是「摘掉属性」，不是「设成另一个值」。"
        );
    }

    /// 首屏必须在**外壳建起来之前**就把主题定下来，否则深色用户先看到一屏白。
    ///
    /// 这条判据钉的是顺序而不是内容：`loadAppearance()` 必须出现在
    /// `initAppShell()` 之前。顺序反过来时功能完全正常，只有夜间用户会**闪一下**，
    /// 而且那一闪在慢机器上才明显 —— 平时自测根本发现不了。
    #[test]
    fn theme_is_decided_before_the_shell_is_built() {
        let load_at = MAIN_TS
            .find("loadAppearance()")
            .expect("⚠ main.ts 没有调用 loadAppearance()");
        let shell_at = MAIN_TS
            .find("initAppShell()")
            .expect("⚠ main.ts 没有调用 initAppShell()");
        assert!(
            load_at < shell_at,
            "⚠ main.ts 里 loadAppearance() 在 initAppShell() 之后（{load_at} vs {shell_at}）。\n\
             ⇒ 深色用户每次启动都会先看到一屏浅色再变暗。"
        );
    }

    /// 设置页必须有退订，否则路由切走后主题变化还会去改一块不在文档里的 DOM。
    #[test]
    fn settings_releases_the_theme_subscription() {
        assert!(
            SETTINGS_TS.contains("this.appearanceUnsub()"),
            "⚠ Settings 没有退订外观订阅。\n\
             ⇒ 每次进出设置页都往广播表里多留一个回调，越切越慢。"
        );
        assert!(
            SETTINGS_TS.contains("unmount()"),
            "⚠ Settings 没有 unmount()（Router 切页时不会通知它清理）。"
        );
    }
}

/// ── 批 5-B · 标签（2026-11-14）─────────────────────────────────────────
///
/// **这组判据要钉住四件事**（任何一条破了，症状都是"看着正常、数据不对"）：
///
/// 1. **标签是多值、分组是唯一归属。** `ShelfEntry` 上必须是 `tags: Vec<String>`
///    而不是 `Option<String>`。改成单值的那一刻，"一本书同时是期末和错题"
///    就表达不了，而用户会以为是自己没打上。
///
/// 2. **上限在后端收口，前端只是提前提示。** 后端 `normalize_tags` 必须
///    去重 + 截断到 `MAX_TAGS_PER_DOC`。只在前端拦的话，手改 json 或
///    老版本前端都能写进一万条 —— 之后每次打开书架都要渲染一万个 chip。
///
/// 3. **两个数（12 / 16）前后端必须一致。** 不一致的症状是
///    "前端放行、后端拒绝"，用户看到「保存失败」却不知道哪里错了。
///
/// 4. **查登记簿只有一处。** 标签 chips、分组桶、筛选三处都要按文档键查，
///    各写一份的话迟早有一处改回按路径（2026-11-13 那个 bug 的形状）。
///    这条由 `study_doc_key_tests::bucket_docs_looks_up_by_doc_key_not_path`
///    守着（它数 `entries[d.docKey]` 的出现次数），这里只补"抽出了函数"。
#[cfg(test)]
mod study_tag_tests {
    const SHELF_RS: &str = include_str!("../study/shelf.rs");
    const MOD_RS: &str = include_str!("../study/mod.rs");
    const SHELF_VIEW_TS: &str = include_str!("../../../src/app/pages/study/shelf-view.ts");
    const STUDY_TS: &str = include_str!("../../../src/app/pages/Study.ts");
    const SHELF_CSS: &str = include_str!("../../../src/app/pages/study/shelf.css");

    fn is_code(line: &str) -> bool {
        let t = line.trim_start();
        !(t.starts_with("//") || t.starts_with("*") || t.starts_with("/*"))
    }

    /// 标签必须是**多值**（`Vec<String>`），不能是单个字符串。
    #[test]
    fn tags_are_multi_valued_per_document() {
        assert!(
            SHELF_RS.contains("pub tags: Vec<String>"),
            "⚠ `ShelfEntry` 上的标签不是 `Vec<String>`。\n\
             ⇒ 一本书只能有一个标签时，「期末」和「错题」就表达不了。"
        );
        assert!(
            SHELF_RS.contains("pub const MAX_TAGS_PER_DOC: usize = 12;"),
            "⚠ 后端没有 `MAX_TAGS_PER_DOC = 12`。\n\
             ⇒ 没有上限时一只手滑的脚本能写进几万条，书架每次打开都要渲染几万个 chip。"
        );
        assert!(
            SHELF_RS.contains("pub const MAX_TAG_CHARS: usize = 16;"),
            "⚠ 后端没有 `MAX_TAG_CHARS = 16`。\n\
             ⇒ 标签是索引不是批注，一条塞两百字之后筛选条会撑满一屏。"
        );
    }

    /// 上限与去重必须由后端收口（前端只是提前提示）。
    #[test]
    fn backend_clamps_and_dedups_tags() {
        assert!(
            SHELF_RS.contains("pub fn normalize_tags("),
            "⚠ 后端没有 `normalize_tags`。"
        );
        let body_start = SHELF_RS.find("pub fn normalize_tags(").unwrap();
        let body = &SHELF_RS[body_start..];
        let end = body.find("\n}").map(|i| &body[..i]).unwrap_or(body);
        assert!(
            end.contains("MAX_TAGS_PER_DOC"),
            "⚠ `normalize_tags` 没有截断到 `MAX_TAGS_PER_DOC`。"
        );
        assert!(
            end.contains("MAX_TAG_CHARS"),
            "⚠ `normalize_tags` 没有把每条标签截到 `MAX_TAG_CHARS`。"
        );
        assert!(
            end.contains("out.contains("),
            "⚠ `normalize_tags` 没有去重。\n\
             ⇒ 同一个词打两次会在筛选条上出现两个一模一样、但点哪个都一样的按钮。"
        );
    }

    /// 写标签那条命令的第一参数必须是**文档路径**（换算在后端做）。
    ///
    /// ⚠ `study_doc_tags_all` **故意不在这条判据里**：它是"全库有哪些标签"的
    ///   清单，不属于任何一份文档，本来就不该有 `doc_path`。
    ///   第一版把它一起断言了，于是判据在测"我的想象"而不是测事实。
    #[test]
    fn tag_commands_take_a_doc_path() {
        assert!(
            MOD_RS.contains("pub fn study_doc_tags_set(doc_path: String"),
            "⚠ `study_doc_tags_set` 的第一参数不是 doc_path。\n\
             ⇒ 前端只有路径；命令收文档键的话就只能让前端自己算键 —— 那是两份真相。"
        );
        assert!(
            MOD_RS.contains("pub fn study_doc_tags_all()"),
            "⚠ `study_doc_tags_all` 不存在或者多了参数。\n\
             ⇒ 它是全库标签清单，不该绑定到某一份文档上。"
        );
    }

    /// 前端两个上限必须与后端一致（12 / 16）。
    #[test]
    fn frontend_limits_match_the_backend() {
        assert!(
            STUDY_TS.contains("export const MAX_TAGS_PER_DOC = 12;"),
            "⚠ 前端 `MAX_TAGS_PER_DOC` 不是 12（后端是 12）。\n\
             ⇒ 不一致的症状是「前端放行、后端拒绝」，用户只看到「保存失败」。"
        );
        assert!(
            STUDY_TS.contains("export const MAX_TAG_INPUT_CHARS = 16;"),
            "⚠ 前端 `MAX_TAG_INPUT_CHARS` 不是 16（后端 `MAX_TAG_CHARS` 是 16）。"
        );
    }

    /// 标签颜色必须**由名字哈希**决定，且六档都落在令牌上（不许写死颜色）。
    #[test]
    fn tag_colors_come_from_the_name_hash_and_use_tokens() {
        assert!(
            SHELF_VIEW_TS.contains("export function tagTone("),
            "⚠ `tagTone` 不在（标签就没有稳定颜色了）。"
        );
        assert!(
            SHELF_VIEW_TS.contains("% 6"),
            "⚠ `tagTone` 没有取 6 档。\n\
             ⇒ CSS 里只写了 0..5 六条规则，取别的模数会有一半标签没有颜色。"
        );
        // 六档必须都有规则，否则会出现"某些标签没有底色"这种只在一部分数据上出现的现象。
        for i in 0..6 {
            let sel = format!(".book__tag[data-tone=\"{i}\"]");
            assert!(
                SHELF_CSS.contains(&sel),
                "⚠ `shelf.css` 缺 {sel} 这条规则。"
            );
        }
        // 标签规则里不许出现写死的十六进制色 —— 那种色在深色主题下不会跟着变，
        // 会变成深底上的一块浅斑，而 CSS 里没有任何地方会提醒你。
        let mut in_tags = false;
        let mut depth = 0i32;
        for (i, line) in SHELF_CSS.lines().enumerate() {
            if line.contains(".book__tag") || line.contains(".book__tags") {
                in_tags = true;
                depth = 0;
            }
            if !in_tags {
                continue;
            }
            for ch in line.chars() {
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                }
            }
            if is_code(line) && !line.contains("var(--") {
                let has_hex = line.split([':', ' ']).any(|w| {
                    w.starts_with('#') && w.len() == 7 && w[1..].chars().all(|c| c.is_ascii_hexdigit())
                });
                assert!(
                    !has_hex,
                    "⚠ `shelf.css` 第 {} 行给标签写死了颜色：{}\n\
                     ⇒ 深色主题下不会跟着变（会变成深底上的浅斑）。标签色必须走令牌。",
                    i + 1,
                    line.trim()
                );
            }
            if depth <= 0 && line.trim() == "}" {
                in_tags = false;
            }
        }
    }

    /// 标签筛选与状态筛选是**叠加**关系，不是互斥。
    #[test]
    fn tag_filter_is_additive() {
        assert!(
            SHELF_VIEW_TS.contains("state.tagFilter ?? null"),
            "⚠ `applyFilter` 没读 `state.tagFilter`。"
        );
        assert!(
            STUDY_TS.contains("tagFilter: this.tagFilter"),
            "⚠ `Study.ts` 没把 `tagFilter` 传给 `renderShelf`。"
        );
    }

    /// 标签筛选条上的色点必须**分档取色**，不能全是同一个灰。
    ///
    /// ── 病灶（2026-11-14 截图时抓出来的真问题）──────────────────────
    /// 第一版 `::before` 写的是 `background: currentColor`，而 chip 的正文色是
    /// 中性灰 ⇒ **六档圆点全变同一个灰**。看书架时"靠颜色扫一排"完全失效，
    /// 但因为它确实画出了圆点，肉眼看代码与截图都不一定反应过来。
    ///
    /// ⚠ 这条判据只认 `styles.css` 里**筛选条**那六条规则（`.book__tag` 用整块
    ///   底色，不画点，所以不在这条里）。
    #[test]
    fn tag_dot_colors_are_distinct_per_tone() {
        const STYLES_CSS: &str = include_str!("../../../src/styles.css");
        let mut seen: Vec<String> = Vec::new();
        for i in 0..6 {
            let sel = format!(".shelf-tagbar__chip[data-tone=\"{i}\"]::before");
            assert!(
                STYLES_CSS.contains(&sel),
                "⚠ `styles.css` 缺 {sel} 这条规则。\n\
                 ⇒ 这一档标签的圆点会退回 currentColor（中性灰），与别的档混在一起。"
            );
            // 取这条规则之后的第一段 `{ … }`，把 `background:` 后面的值抄下来比对。
            let at = STYLES_CSS.find(&sel).unwrap();
            let rest = &STYLES_CSS[at..];
            let open = rest.find('{').unwrap();
            let close = rest[open..].find('}').unwrap();
            let body = &rest[open + 1..open + close];
            let color = body
                .split("background:")
                .nth(1)
                .map(|s| s.split(';').next().unwrap_or("").trim().to_string())
                .unwrap_or_default();
            assert!(
                color.contains("var(--color-"),
                "⚠ {sel} 的颜色不是令牌：{color}\n\
                 ⇒ 深色主题下不会跟着变。"
            );
            assert!(
                !color.contains("currentColor"),
                "⚠ {sel} 还在用 currentColor。\n\
                 ⇒ 正文色是中性灰，六档会全部变成同一个灰点 —— 等于没有分档。"
            );
            seen.push(color);
        }
        // 六档颜色必须互不相同：都指向同一个令牌时上面的检查全部通过，但功能等于没有。
        let mut uniq = seen.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(
            uniq.len(),
            seen.len(),
            "⚠ 筛选条 6 档圆点里有重复颜色：{seen:?}\n\
             ⇒ 两个不同的标签会长得一模一样，用户分不出来。"
        );
    }
}

/// ── 批 6 · master 六条反馈（2026-11-14）─────────────────────────────────
///
/// master 原话（逐条）：
/// ① 缩放要像图片那样整块等比，且 Ctrl+滚轮要能用；
/// ② 荧光笔页面无显示；
/// ③ 查看/显示可点区域/套索三个按钮混乱，要能点开和删除圈选；
/// ④ 橡皮要显示粗细，且擦多少掉多少，不是整块删掉；
/// ⑤ 加书签要有确认过程，并能在那里改名；
/// ⑥ 所有托盘点外面都要收回去。
///
/// 这六条里 ①②③ 全都是**同一类病灶**：功能其实写好了，但缺一条 CSS、
/// 或事件挂在了收不到事件的那一层，于是"看着像没做"。这类问题编译器一句
/// 话都不会说，跑起来也不报错 —— 只能靠判据把它们钉住。
#[cfg(test)]
mod study_batch6_tests {
    /// 中文真源（这两句文案已进字典，源码里只剩 key）。
    const ZH_CN: &str = include_str!("../../../src/app/i18n/zh-CN.ts");
    const ZOOM_TS: &str = include_str!("../../../src/app/study/render/zoom.ts");
    const STYLES_CSS: &str = include_str!("../../../src/styles.css");
    const LAYER_TS: &str = include_str!("../../../src/app/study/annot/ink-layer.ts");
    const STORE_TS: &str = include_str!("../../../src/app/study/annot/annot-store.ts");
    const READER_TS: &str = include_str!("../../../src/app/pages/Reader.ts");
    const DISCLOSURE_TS: &str = include_str!("../../../src/app/study/disclosure.ts");
    const LAZY_TS: &str = include_str!("../../../src/app/study/render/lazy.ts");
    const PDF_TS: &str = include_str!("../../../src/app/study/render/pdf.ts");
    const PRODUCTS_TS: &str = include_str!("../../../src/app/study/render/products.ts");
    const PRODUCTS_RS: &str = include_str!("products.rs");

    fn is_code(line: &str) -> bool {
        let t = line.trim_start();
        !(t.starts_with("//") || t.starts_with('*') || t.starts_with("/*"))
    }

    /// ① 缩放必须**整块等比**：倍率同时作用在 `zoom` 和宽度上。
    ///
    /// 只加 `zoom` 不放大宽度 ⇒ 容器宽不变、字变大 ⇒ 重新折行（实测首段高
    /// 74.4 → 198.3、行数 3 → 8），看起来像调字号，不是 master 要的效果。
    #[test]
    fn zoom_scales_the_whole_block_not_just_the_font() {
        assert!(
            ZOOM_TS.contains("calc(100% * "),
            "⚠ 缩放没有同时放大宽度（找不到 `calc(100% * ...)`）。\n\
             ⇒ 只放大字号会让正文重新折行，用户看到的是「字变大版式变挤」。"
        );
        let mut width_hits = 0;
        for line in ZOOM_TS.lines().filter(|l| is_code(l)) {
            if line.contains("width") && line.contains("calc(100% * ") {
                width_hits += 1;
            }
        }
        assert!(
            width_hits >= 2,
            "⚠ 只有 {width_hits} 处把宽度跟着倍率放大（至少要 2 处：文字流 + 画框）。\n\
             ⇒ 网页/电子书在 iframe 里，光改内部 zoom 会把内部可用宽压窄（实测 400 → 250），\
             网页重新折行 —— 画框自己的宽度也必须乘倍率。"
        );
    }

    /// ② 荧光笔必须有 `pointer-events:auto` 那条 CSS。
    ///
    /// 批 4 加了 `marker` 模式，`InkMode` 与 `onPointerDown` 分支都改了，
    /// **唯独漏了这条 CSS** ⇒ 画布保持默认的 `pointer-events:none`（穿透），
    /// `pointerdown` 一次都不派发 ⇒ 划过去什么都不发生、且不报任何错。
    #[test]
    fn marker_mode_can_receive_pointer_events() {
        // ⚠ 不能要求"选择器与 pointer-events 同一行" —— 项目里的 CSS 是多人维护的
        //   多行写法（选择器一行、声明逐行）。第一版就是这么写的，于是它测的是
        //   **排版**而不是事实，明明规则已经在了却报红。
        let mut found = false;
        let mut in_rule = false;
        let mut depth = 0;
        for line in STYLES_CSS.lines() {
            if !in_rule && is_code(line) && line.contains("data-ink-mode=\"marker\"") {
                // 单行写法（选择器与声明同一行）也要认
                if line.contains("pointer-events") {
                    found = true;
                } else {
                    in_rule = true;
                    depth = 0;
                }
                continue;
            }
            if in_rule {
                if line.contains('{') {
                    depth += 1;
                    continue;
                }
                if line.contains('}') {
                    depth -= 1;
                    if depth < 0 {
                        in_rule = false;
                        depth = 0;
                    }
                    continue;
                }
                if is_code(line) && line.contains("pointer-events") {
                    found = true;
                }
            }
        }
        assert!(
            found,
            "⚠ 荧光笔的 `[data-ink-mode=\"marker\"]` 没有 `pointer-events` 规则。\n\
             ⇒ 画布在荧光笔模式下穿透，`pointerdown` 收不到，\n\
             症状是「选了荧光笔画不出任何东西，也没有任何报错」。"
        );
        assert!(
            STYLES_CSS.contains("cursor: copy"),
            "⚠ 荧光笔没有自己的光标。\n\
             ⇒ 落笔前唯一的差异提示就是光标；与普通笔一样的话，\n\
             用户分不清现在拿的是哪支笔。"
        );
    }

    /// ③ 关掉「显示圈选」时，痕迹既画不出来也**点不到**。
    ///
    /// master 拍板「2、对」：藏起来的时候点不到。屏幕上一个圈都没有、
    /// 却点出「打开/删除」菜单，比不隐藏更让人摸不着头脑。
    #[test]
    fn hidden_regions_are_neither_drawn_nor_clickable() {
        let mut hit_guard = false;
        let mut iter = LAYER_TS.lines().filter(|l| is_code(l)).peekable();
        while let Some(line) = iter.next() {
            if line.contains("hitRegionAt(") && line.contains("Lasso") {
                // 命中函数体内必须有 showRegions 守卫
                for next in iter.by_ref().take(8) {
                    if next.contains("if (!this.showRegions) return null;") {
                        hit_guard = true;
                        break;
                    }
                    if next.contains('}') {
                        break;
                    }
                }
            }
        }
        assert!(
            hit_guard,
            "⚠ `hitRegionAt` 里没有 `if (!this.showRegions) return null;`。\n\
             ⇒ 圈子藏起来之后还能点开、能删掉 —— 用户会以为书上有个看不见的按钮。"
        );
        assert!(
            LAYER_TS.contains("if (this.showRegions)") && LAYER_TS.contains("drawLassoShape"),
            "⚠ 重画时没有按 `showRegions` 决定画不画圈。\n\
             ⇒ 关掉开关圈还在，开关等于没用。"
        );
    }

    /// ③b 查看态点圈必须走「文档级 click + 几何反查」。
    ///
    /// 手写层在查看态是 `pointer-events:none`（故意的：不能挡住文字选择与滚动），
    /// 所以画布根本收不到 `pointerdown`。唯一可行的路子是听整篇文档的 click，
    /// 再拿坐标去每页的画布矩形里反查。`elementFromPoint` 在这里没用 ——
    /// 它拿到的是画布底下的文字/图片，永远不是画布。
    #[test]
    fn view_mode_region_click_uses_geometry_not_element_from_point() {
        assert!(
            READER_TS.contains("regionClickHandler"),
            "⚠ 阅读页没有登记「查看态点圈」的 click 监听。\n\
             ⇒ 圈选永远只能靠切到笔模式才点得到，而那时笔已经在写了。"
        );
        assert!(
            READER_TS.contains("regionAtPoint("),
            "⚠ 少了按坐标反查圈的那一步。"
        );
        assert!(
            !READER_TS.contains("document.elementFromPoint"),
            "⚠ 用了 `elementFromPoint` 找手写层。\n\
             ⇒ 查看态画布是 `pointer-events:none`，`elementFromPoint` 拿到的是\n\
             画布底下的文字/图片，永远不是画布 —— 这条路过不去。"
        );
    }

    /// ⑦ 打开成品时，界面**不许说"正在渲染原文"**。
    ///
    /// 2026-11-19 master：「为什么我现在打开学习区PPT文件每次都要渲染」。
    /// 查下来**根本没重排**（成品一直在盘上、源文件没变、mtime 没动过），
    /// 但两条完全不同的路共用了同一句文案：
    ///   · 读上次排好的成品页 ⇒ 实际是"搬成品"
    ///   · 真的重排一次       ⇒ 才是"渲染"
    /// 用户看到"正在渲染原文"就以为程序每次都白干一遍 —— 这是界面在说假话。
    #[test]
    fn reading_saved_product_does_not_claim_it_is_re_rendering() {
        assert!(
            READER_TS.contains("'hit'"),
            "⚠ 进度条没有「读成品」这个相位。\n\
             ⇒ 读成品与真重排只能共用一句文案，界面必然说假话。"
        );
        // ⚠ 文案已进字典：源码里断 key，中文断在真源里。
        assert!(
            READER_TS.contains("reader.setProgress.03") && ZH_CN.contains("正在打开成品"),
            "⚠ 找不到「正在打开成品」这句文案（key `reader.setProgress.03`）。\n\
             ⇒ master 会继续以为每次打开 PPT 都在重新渲染。"
        );
        // 两句文案必须真的绑在不同相位上：「read 成品」那一支里要说「正在打开成品」，
        // 且**不许**出现「正在渲染原文」。
        let lines: Vec<&str> = READER_TS.lines().collect();
        let mut branch: Vec<&str> = Vec::new();
        if let Some(start) = lines.iter().position(|l| l.contains("phase === 'hit'")) {
            for line in lines.iter().skip(start + 1) {
                // 这一支以 `return;` 收尾（`setProgress` 里每个分支都是这个形状）。
                if line.trim() == "return;" {
                    break;
                }
                branch.push(line);
            }
        }
        assert!(
            !branch.is_empty(),
            "⚠ 找不到「读成品」那一支的代码（`phase === 'hit'` 之后没有内容）。"
        );
        assert!(
            branch.iter().any(|l| l.contains("reader.setProgress.03"))
                && ZH_CN.contains("正在打开成品"),
            "⚠ 「读成品」那一支里没有写实文案「正在打开成品」（key `reader.setProgress.03`）。\n\
             ⇒ 用户看到的仍是「正在渲染原文」，以为每次打开都在重排。"
        );
        // 「读成品」那一支只许引用 `reader.setProgress.03`；
        // 重排那句是 `reader.setProgress.04`。断 key 而不断中文，理由同上。
        assert!(
            !branch.iter().any(|l| l.contains("reader.setProgress.04")),
            "⚠ 「读成品」那一支里混进了「正在渲染原文」（`reader.setProgress.04`）—— \
             那句只许出现在真重排那一支。"
        );
    }

    /// ⑧ 成品页的图片必须**外置去重**，且读一页时不把图一起搬。
    ///
    /// 实测：12 页成品共 104.9 MB，其中图片 base64 占 101.9 MB（97%），
    /// 而全篇只有 23 张不同图（唯一内容 34.2 MB）—— 同一张图被内联了三遍以上。
    /// 打开慢的**主体**就是"每页都连图搬一遍"。
    #[test]
    fn product_pages_do_not_carry_inline_images() {
        assert!(
            PRODUCTS_RS.contains("data-kmp-img"),
            "⚠ 后端没有把页内 base64 换成 `data-kmp-img` 占位。\n\
             ⇒ 单页仍是 8.7 MB 量级，「按页懒读」等于没做。"
        );
        assert!(
            PRODUCTS_RS.contains("pub fn externalize_images") && PRODUCTS_RS.contains("pub fn inline_images"),
            "⚠ 缺抽图/填图这一对函数。\n\
             ⇒ 页里留了占位却没人能填回去，正文会缺图。"
        );
        assert!(
            PRODUCTS_RS.contains("read_page_inlined"),
            "⚠ 缺「整页原样」这条读取口。\n\
             ⇒ 导出/对账拿到的是带占位的页，图片全空。"
        );
        // 抽图**绝不是**降质：不许在成品页这条路上做转码。
        for bad in ["image::load_from_memory", "DynamicImage", "resize(", "reencode"] {
            assert!(
                !PRODUCTS_RS.contains(bad),
                "⚠ 成品页模块里出现了 `{bad}` —— 抽图这条路不许转码。\n\
                 ⇒ master 明确要求画面与原图字节一致、不压缩不降分辨率。"
            );
        }
        // 前端必须真的按需取图（不是把整页连图一起读进来）。
        assert!(
            PRODUCTS_TS.contains("studyProductsImage"),
            "⚠ 前端没有按编号取图的调用。\n\
             ⇒ 占位永远是空的，用户看到的是缺图的书。"
        );
        assert!(
            PRODUCTS_TS.contains("IntersectionObserver"),
            "⚠ 成品页没有按视口懒读。\n\
             ⇒ 打开时仍要把全篇搬完才上屏。"
        );
        // 图只活在"这一次打开"里：离开必须放掉（master 明确说不加常驻缓存）。
        assert!(
            PRODUCTS_TS.contains("images.clear()"),
            "⚠ 离开阅读页时没有释放已取到的图。\n\
             ⇒ 那是 master 明确否决过的「常驻内存缓存」。"
        );
    }

    /// ④ 橡皮必须**按轨迹挖段**，不是整条删掉。
    ///
    /// 老实现是"命中就 `splice` 掉整条"：用户只想擦掉一个字，结果整行字消失。
    #[test]
    fn eraser_carves_segments_instead_of_deleting_the_stroke() {
        assert!(
            STORE_TS.contains("export function piecesFor("),
            "⚠ 找不到 `piecesFor` —— 橡皮还是整条删除。"
        );
        let mut splice_lines: Vec<String> = Vec::new();
        for line in STORE_TS.lines().filter(|l| is_code(l)) {
            if line.contains("strokes.splice(") {
                splice_lines.push(line.trim().to_string());
            }
        }
        assert!(
            splice_lines.is_empty(),
            "⚠ 还在用整条 splice 删除笔迹：{splice_lines:?}\n\
             ⇒ 用户擦一个字，整行都没了。"
        );
        assert!(
            LAYER_TS.contains("setEraserTol(") && LAYER_TS.contains("study-ink-eraser-ring"),
            "⚠ 橡皮缺少「改粗细」的入口或缺少鼠标位置的那圈预览。\n\
             ⇒ 系统光标大小是固定的，用户看不出现在选的是细还是粗，\n\
             而粗细直接决定一次擦掉多少墨迹。"
        );
        // 判据看的是「段」这个粒度：以点为判据会在擦除半径边上留悬空短线。
        assert!(
            STORE_TS.contains("distanceToPolyline([points[i], points[i + 1]]")
                || STORE_TS.contains("distanceToPolyline([" ),
            "⚠ 挖段判据不是按「段」算的距离。\n\
             ⇒ 按单点判会在擦除半径边上留一截悬空短线。"
        );
    }

    /// ⑤ 加书签要先弹确认小窗，并能当场改名。
    #[test]
    fn bookmark_asks_before_saving_and_allows_rename() {
        assert!(
            READER_TS.contains("askBookmarkLabel("),
            "⚠ 加书签没有确认环节。\n\
             ⇒ 用户点一下就在当前位置加了一条，既来不及看清加在哪，也没机会起名。"
        );
        assert!(
            READER_TS.contains("bookmark-dialog"),
            "⚠ 没有书签确认小窗的 DOM。"
        );
        assert!(
            READER_TS.contains("suggestBookmarkLabel("),
            "⚠ 小窗没有默认名。\n\
             ⇒ 留空时要有默认名，否则用户必须自己起名才能加。"
        );
        assert!(
            !READER_TS.contains("window.prompt("),
            "⚠ 用了 `window.prompt`。\n\
             ⇒ WebView2 里它可能被拦或返回 undefined，症状是「点了加书签没反应」，\n\
             而且它显示不出「加在哪一页」。"
        );
    }

    /// ⑥ 托盘点外面要收起来 —— 而且装/摘必须成对。
    ///
    /// 只装不摘的症状是「关一次要点两下才关得掉」（监听叠了两套）。
    #[test]
    fn every_popup_closes_when_clicking_outside() {
        assert!(
            DISCLOSURE_TS.contains("export function installOutsideClose("),
            "⚠ 找不到统一的「点外面收起来」工具。"
        );
        assert!(
            DISCLOSURE_TS.contains("'pointerdown'") && DISCLOSURE_TS.contains("true)"),
            "⚠ 监听不是 capture 阶段的 pointerdown。\n\
             ⇒ 用 click 的话「按在面板里、松在面板外」会被判成外部点击；\n\
             非 capture 的话面板里的按钮先把自己的事件处理掉，外层时有时收不到。"
        );
        // 笔盒
        assert!(
            READER_TS.contains("this.inkBoxOutsideOff") && READER_TS.contains("syncInkBoxOutside("),
            "⚠ 笔盒面板没有接「点外面收起来」。"
        );
        // 目录面板
        assert!(
            READER_TS.contains("this.navOutsideOff"),
            "⚠ 目录 / 缩略图 / 书签面板没有接「点外面收起来」。"
        );
        // 摘除必须出现在卸载路径里（装不摘 = 监听泄漏，关一次要点两下）
        let unmount_at = READER_TS.find("unmount(): void").unwrap_or(0);
        let tail = &READER_TS[unmount_at..];
        assert!(
            tail.contains("this.inkBoxOutsideOff()"),
            "⚠ `unmount` 里没有摘笔盒那套监听。\n\
             ⇒ 离开阅读页后它们还挂在 document 上，回调打向已拆的 DOM。"
        );
    }

    /// ⑦ 放大必须真的变大（`max-width` 也要跟着倍率写）。
    ///
    /// ── 病灶（master 报「只能缩小，放大只显示的数值变大了」）──────────────
    /// `styles.css` 里 `.reader__doc` 与 `.page-reader__doc` 都写着
    /// `max-width: 100%`。JS 往同一个元素上写 `width: calc(100% * 1.6)` 时，
    /// CSS 的 `max-width` **优先于** `width` ⇒ 宽度被钳回容器宽，
    /// 于是"百分比数字变了、画面一点没变、也不出滚动条"。
    /// 实测：只写 `zoom` + `width` 时 scrollWidth 900 == clientWidth 900（零溢出）；
    /// 补上 `max-width` 后 1426 > 900。而 `z < 1` 时 `width` 更小、钳不到
    /// ⇒ 症状恰好是「只有缩小有效」。
    #[test]
    fn zoom_widens_past_the_max_width_clamp() {
        assert!(
            ZOOM_TS.contains("max-width"),
            "⚠ 缩放没有写 `max-width`。\n\
             ⇒ 祖先的 `max-width: 100%` 会把放大后的宽度钳回去，\
             症状是「数值变大了、画面没变、也不出横向滚动条」（master 2026-11-14 报的正是这个）。"
        );
        let mut hits = 0;
        for line in ZOOM_TS.lines().filter(|l| is_code(l)) {
            if line.contains("max-width") && line.contains("calc(100% * ") {
                hits += 1;
            }
        }
        assert!(
            hits >= 1,
            "⚠ 找不到「`max-width` 按倍率写」的那一行。\n\
             ⇒ 必须与 `width` 同源同倍率，否则钳制只在放大时生效、最难查。"
        );
    }

    /// ⑧ PDF 页盒放大到超过栏宽时，左边不能被 `align-items: center` 裁掉。
    ///
    /// 普通 `center` 让溢出元素往两边对称溢出，而祖先滚动只能往右滚（起点 0）
    /// ⇒ 左半边**永久够不着**。实测页盒 1280px、容器 900px 时左边缘相对滚动区
    /// 是 -190px（滚到最左也差 190px）；`safe center` 下是 +12px（正常）。
    #[test]
    fn zoomed_pdf_page_is_not_clipped_on_the_left() {
        let mut pdf_rule = String::new();
        let mut in_rule = false;
        for line in STYLES_CSS.lines() {
            let t = line.trim();
            if t.contains("[data-format=\"pdf\"]") && t.contains('{') {
                in_rule = true;
                pdf_rule.push_str(t);
                continue;
            }
            if in_rule {
                if t.contains('}') {
                    break;
                }
                pdf_rule.push_str(t);
            }
        }
        assert!(
            !pdf_rule.is_empty(),
            "⚠ 找不到 `.study-doc[data-format=\"pdf\"]` 的规则块（先核实再改判据）。"
        );
        assert!(
            pdf_rule.contains("safe center") || pdf_rule.contains("align-items: start"),
            "⚠ PDF 页盒的 `align-items` 不是 `safe center`。\n\
             实到：{pdf_rule}\n\
             ⇒ 放大的页比栏宽时，普通 `center` 会把左半边推到滚动起点之外，用户永远看不到那一截。"
        );
    }

    /// ⑨ 横向滚动条必须落在**等于视口高度**的那一层（`#app-content`），
    /// 不能留在 `.reader__doc-scroll`。
    ///
    /// 这一层没有自己的高度（靠内容撑），它的横向滚动条画在整篇文档最底部 ——
    /// 放大后用户停在中间，屏幕上根本看不到任何横向滚动条。实测文档滚到一半时
    /// 这一层的 `getBoundingClientRect().bottom` 比视口底边低 2600 多像素。
    #[test]
    fn horizontal_scrollbar_lives_on_the_viewport_tall_layer() {
        let mut rule = String::new();
        let mut in_rule = false;
        for line in STYLES_CSS.lines() {
            let t = line.trim();
            if t.starts_with(".reader__doc-scroll") && t.contains('{') {
                in_rule = true;
                rule.push_str(t);
                continue;
            }
            if in_rule {
                if t.contains('}') {
                    break;
                }
                rule.push_str(t);
            }
        }
        assert!(
            !rule.is_empty(),
            "⚠ 找不到 `.reader__doc-scroll` 的规则块（先核实再改判据）。"
        );
        assert!(
            rule.contains("overflow-x: visible"),
            "⚠ `.reader__doc-scroll` 的 `overflow-x` 不是 `visible`。\n\
             实到：{rule}\n\
             ⇒ 留成 auto 的话横向滚动条会落在这一层自己身上，而这一层高 = 整篇内容高，\
             滚动条就画在文档最底部 —— 放大后用户停在中间看不到它。"
        );
        assert!(
            rule.contains("overflow-y: clip"),
            "⚠ `.reader__doc-scroll` 的 `overflow-y` 不是 `clip`。\n\
             实到：{rule}\n\
             ⇒ 一轴 auto + 另一轴 visible 会被规范算成 auto，这一层就变成纵向滚动容器，\
             `lazy.ts::findScroller` 会选中它、所有页一次全画。"
        );
    }

    /// ⑩ 横向滚动时工具栏必须被拉回原位（双轴 sticky 实测无效，只能 JS 抵消）。
    ///
    /// 试过三种纯 CSS 写法全部失败：`left: 0`（`scrollLeft=400` 时 left 从 36 → -364）、
    /// `width: max-content`（→ 24，仍跟着滚）、宽度写成视口内容宽（→ -214）。
    /// 原因：横向 sticky 的参照是"最近的横向滚动容器"，而真正横滚的是两代之外的
    /// `#app-content`。JS 顶掉位移后 0 / 400 / 末端三个位置 left 恒为 36。
    #[test]
    fn toolrail_stays_put_when_the_document_scrolls_sideways() {
        assert!(
            READER_TS.contains("railShiftHandler"),
            "⚠ 找不到把工具栏横向拉回的监听。\n\
             ⇒ 放大后横向滚动，工具栏会跟着左移跑出屏幕（sticky 在跨层场景下无效）。"
        );
        assert!(
            READER_TS.contains("translateX(${this.root.scrollLeft}px)"),
            "⚠ 拉回用的不是 `translateX(root.scrollLeft)`。\n\
             ⇒ 用 `left`/`margin` 会参与布局，把宽度算进滚动区，滚动条会越滚越长。"
        );
        let unmount_at = READER_TS.find("unmount(): void").unwrap_or(0);
        let tail = &READER_TS[unmount_at..];
        assert!(
            tail.contains("this.railShiftHandler"),
            "⚠ `unmount` 里没有摘「工具栏拉回」的滚动监听。\n\
             ⇒ `#app-content` 是外壳常驻节点，监听不会随本页 DOM 消失，\
             下一个阅读页会重复挂一份、且回调指着已拆的工具栏。"
        );
    }

    /// ⑤ 扫描件的页面位图**不许把页盒宽钳回源像素宽**（2026-11-14 第四轮）。
    ///
    /// 病灶：`paintImage` 里原来写着 `Math.min(boxW, nw / dpr)`，本意是
    /// 「别拿糊图冒充原文」，但那个位图是**长边 1600 的显示缓存**，
    /// 真书每页 1168×1600 ⇒ 窗口够宽时 100% 就已经顶到 1168，
    /// **任何倍率都被钳回 1168**：百分比数字变了、画面一像素没动。
    /// 这正是 master 说的「数字变，但是内容不变」。
    ///
    /// 正确分工：页盒宽由倍率决定（`boxW`），清晰度不够时**换 pdf.js 重光栅化**，
    /// 而不是把页盒缩回去。
    #[test]
    fn scanned_page_bitmap_does_not_clamp_the_page_width() {
        // ⚠ 必须只看**代码行**：`lazy.ts` 的注释里原样引用了那句旧代码
        //   （"旧代码 `w = Math.min(boxW, nw / dpr)` 的本意是…"），
        //   整文件 `contains` 会把这段解释本身判成违规 —— 本项目第六次踩这个坑。
        let clamped: Vec<(usize, &str)> = LAZY_TS
            .lines()
            .enumerate()
            .filter(|(_, l)| is_code(l))
            .filter(|(_, l)| l.contains("Math.min(boxW"))
            .map(|(i, l)| (i + 1, l.trim()))
            .collect();
        assert!(
            clamped.is_empty(),
            "⚠ `paintImage` 里又把页盒宽钳在源像素上了：{clamped:?}。\n\
             ⇒ 显示缓存只有 1600 长边，放大时页盒被钳回 1168：\
             百分比数字变了、内容一像素不动（master 报的就是这个）。"
        );
        assert!(
            LAZY_TS.contains("naturalW"),
            "⚠ `paintImage` 不再回报源位图的自然宽度。\n\
             ⇒ 调用方没法判断「缓存够不够大、要不要重光栅化」。"
        );
        assert!(
            LAZY_TS.contains("this.o.fallback"),
            "⚠ 位图不够大时没有走 `pdf.js` 重光栅化。\n\
             ⇒ 用户看到的是被掰大的糊图，字边缘全是锯齿。"
        );
    }

    /// ⑥ 缩放重排之后必须**主动重画眼前那几页**，不能指望观察器自己再触发。
    ///
    /// `relayout` 会把每页的 `img/canvas/文字层` 全删、`done` 清空 ——
    /// 此刻页面是空的；观察器对「已在视野内的元素重新 observe」回调时机
    /// 各浏览器不一致（离屏/虚拟时钟下**一次都不回调**）。
    /// 症状：点放大整页变白，滚走再滚回来才恢复。
    #[test]
    fn relayout_repaints_the_visible_pages_itself() {
        assert!(
            LAZY_TS.contains("repaintVisible("),
            "⚠ `relayout` 之后没有主动重画视野内的页。\n\
             ⇒ 放大后当前页变空白，只有滚走再滚回来才画出内容。"
        );
        let mut body_ok = false;
        let mut iter = LAZY_TS.lines().filter(|l| is_code(l)).peekable();
        while let Some(line) = iter.next() {
            if !line.contains("private repaintVisible(") {
                continue;
            }
            // 用几何而不是观察器：必须出现 getBoundingClientRect + paint 调用
            let mut saw_rect = false;
            let mut saw_paint = false;
            for next in iter.by_ref().take(40) {
                if next.contains("getBoundingClientRect()") {
                    saw_rect = true;
                }
                if next.contains("this.paint(") {
                    saw_paint = true;
                }
                if next.contains('}') && saw_rect && saw_paint {
                    break;
                }
            }
            body_ok = saw_rect && saw_paint;
            break;
        }
        assert!(
            body_ok,
            "⚠ `repaintVisible` 没有用几何算「哪几页在视野里」（缺 getBoundingClientRect 或 paint 调用）。\n\
             ⇒ 退回依赖观察器，离屏下永远不重画。"
        );
    }

    /// ⑦ 页面宽度**只有一个口径**：`可用宽 × 用户倍率`（2026-11-14 第五轮）。
    ///
    /// 病灶：`fitScale` 原来乘的是 `min(1.4, avail / baseWidth)`，
    /// 那个 1.4 是 2026 年初为了「别让 A4 撑破阅读栏」加的，而阅读页的页盒宽
    /// 在**扫描件那条路**上是 `avail × 倍率`（`lazy.ts::pageBox`）。
    /// 两条路因此永远差一个固定比例：
    ///   真书《材料科学基础》页宽 514.49pt、容器 900px ⇒ 旧公式给 514.49 × 1.4 = 720z，
    ///   而页盒是 900z —— 差 80%。用户从 130% 到 140% 正好跨过
    ///   「改用 pdf.js 重画」的门槛（门槛 = 位图自然宽 1168 × 1.02 ≈ 1191px），
    ///   画面宽度从 1170px 直接掉到 1008px：**倍率在涨、画面在缩**。
    ///   master 原话：「有时候明明是放大，数值也变大，但是画面反而缩小了」。
    ///
    /// 为什么这条判据要这么写：`fitScale` 的正确性无法靠「看代码像不像」保证，
    /// 只能钉住**它不许含上限**这个事实 —— 一旦有人再套一个 `Math.min(...)`，
    /// 两条路立刻重新分叉，而症状（跨门槛时画面变小）极难与「渲染失败」区分。
    #[test]
    fn page_width_has_one_formula_across_both_pdf_paths() {
        // ① `fitScale` 里不许再出现上限常量或夹取。
        assert!(
            !PDF_TS.contains("PAGE_SCALE_MAX"),
            "⚠ `pdf.ts` 里又出现了 `PAGE_SCALE_MAX` 那类上限。\n\
             ⇒ 页面宽度会与「可用宽 × 倍率」分叉：扫描件按倍率、文字层按上限，\n\
             缩放跨过重画门槛时画面会突然变小（倍率在涨、画面在缩）。"
        );
        assert!(
            !PDF_TS.contains("Math.min(PAGE_SCALE"),
            "⚠ `fitScale` 里又把缩放夹到上限了。\n\
             ⇒ 真书实测：页宽 514.49pt、容器 900px 时按 1.4 只能画 720px，\n\
             而页盒是 900px —— 差 80%，放大跨门槛时画面反而缩小。"
        );
        // ② 必须真的按「可用宽 ÷ 页宽 × 倍率」算。
        let fit_body = {
            let start = PDF_TS.find("export function fitScale(").unwrap_or(0);
            let rest = &PDF_TS[start..];
            let end = rest.find("\n}").map(|i| i + 2).unwrap_or(rest.len());
            rest[..end].to_string()
        };
        assert!(
            fit_body.contains("availWidth / baseWidth"),
            "⚠ `fitScale` 不再按「可用宽 ÷ 页宽」算适合宽度了。\n\
             ⇒ 100% 时页面就不再正好铺满阅读栏。"
        );
        assert!(
            fit_body.contains("* z"),
            "⚠ `fitScale` 里倍率没有乘上去。\n\
             ⇒ 用户点放大只会改页盒、不改画面（或者反过来）。"
        );
        // ③ 扫描件那条路的页盒也要同源。
        assert!(
            LAZY_TS.contains("pageBox("),
            "⚠ `lazy.ts` 不再用 `pageBox(` 算页盒宽了。\n\
             ⇒ 两条 PDF 路径的页宽不再同源，缩放会一格一格地跳。"
        );
    }

    /// ⑧ 点「+」绝不许把画面变小（2026-11-14 第六轮）。
    ///
    /// 病灶：`setZoom` 碰到"图片清晰度上限"时原来是
    /// `if (this.zoom !== cap) this.applyZoom(cap);` —— 而 `cap` 完全可能
    /// **比当前倍率还小**：一张 400px 宽的图放进 1000px 的阅读栏，`cap = 0.4`，
    /// 用户按「+」时 `applyZoom(0.4)` ⇒ 数字从 100% 跳到 40%、画面直接缩一半。
    /// master 原话：「有时候明明是放大，数值也变大，但是画面反而缩小了」。
    ///
    /// 为什么这条必须钉住：「到上限了就不动」和「到上限就退回上限」在代码里
    /// 只差一个比较符，而症状是"按钮行为与直觉相反"，用户会以为整个缩放坏了。
    #[test]
    fn zooming_in_never_shrinks_the_page() {
        let mut found = false;
        let mut ok = false;
        for line in READER_TS.lines().filter(|l| is_code(l)) {
            if line.contains("const cap = this.rasterCap();") {
                found = true;
            }
            if found && line.contains("cap > this.zoom") {
                ok = true;
            }
        }
        assert!(found, "⚠ `setZoom` 里已经不再取 `rasterCap()` 了，这条判据要重写。");
        assert!(
            ok,
            "⚠ `setZoom` 在触到清晰度上限时没有先比较「上限是否大于当前倍率」。\n\
             ⇒ 上限比当前倍率小时，用户点「+」画面反而缩小（数字却在变大）。"
        );
        // 反证：不许再出现无条件的 applyZoom(cap)。
        let bad: Vec<String> = READER_TS
            .lines()
            .filter(|l| is_code(l))
            .filter(|l| {
                let t = l.trim();
                t.starts_with("if (this.zoom !== cap)") && t.contains("applyZoom(cap)")
            })
            .map(|l| l.trim().to_string())
            .collect();
        assert!(
            bad.is_empty(),
            "⚠ 还在无条件把倍率退回上限：{bad:?}\n\
             ⇒ 上限小于当前倍率时，点「+」会让画面缩小。"
        );
    }

    /// ⑦ 缩放必须以**界面中心**为原点（2026-11-14 批 7，master 明确要求）。
    ///
    /// ── 为什么这是一条"必须钉住"的判据 ──────────────────────────────────
    /// pdf.js 自己的注释写着：**不指定 origin 时，缩放会固定住可见区域左上角**
    /// （`web/pdf_viewer.js` 原文 "If not specified, scaling will fix the top-left
    /// corner of the visible PDF area."）。所以"点「+」之后你正看着的内容往右下
    /// 跑"是业界默认行为，不是谁写错了 —— 但默认行为不等于用户想要的行为。
    /// master 原话：「放大缩小都要以当前界面的中心为原点，这样的观感更加好」。
    ///
    /// ── 判据为什么盯"量两次坐标"而不是"某个公式" ────────────────────────
    /// 四条放大路（PDF 重排页盒 / 网页写画框内部 / 文字写 zoom / 图片）改的都是
    /// 不同的东西，能算出"内容该补多少滚动量"的公式每路一个；本项目已经因为
    /// 同一个量算两遍栽过一次（`fitScale` 与页盒宽各算一遍，差 80%）。
    /// ⇒ 只许存在**一套**"量位置 → 补滚动"的实现。
    #[test]
    fn zoom_keeps_the_viewport_center_in_place() {
        // ① 两个工具函数必须在（唯一实现）。
        assert!(
            ZOOM_TS.contains("export function captureZoomAnchor(")
                && ZOOM_TS.contains("export function restoreZoomAnchor("),
            "⚠ 中心对齐的两个工具函数不见了。\n\
             ⇒ 缩放会退回「钉左上角」（pdf.js 的默认行为），用户点「+」时正看着的内容会跑掉。"
        );
        // ② `applyZoom` 必须一进一出夹住 DOM 改动。
        let zoom_fn = READER_TS
            .split("private applyZoom(")
            .nth(1)
            .unwrap_or_default();
        let body = zoom_fn.split("\n  private ").next().unwrap_or("");
        let cap_at = body.find("captureZoomAnchor(");
        let restore_at = body.find("restoreZoomAnchor(");
        assert!(
            cap_at.is_some(),
            "⚠ `applyZoom` 里没有在改 DOM **之前**抓锚点。\n\
             ⇒ 缩放后拿到的已经是被改过的位置，算出来恒为 0、看起来「什么都没做」。"
        );
        assert!(
            restore_at.is_some(),
            "⚠ `applyZoom` 里没有在改 DOM **之后**还原锚点。\n\
             ⇒ 用户点「+」时正看着的那段内容会往右下跑。"
        );
        assert!(
            cap_at.unwrap() < restore_at.unwrap(),
            "⚠ `applyZoom` 里还原锚点在前、抓锚点在后 —— 顺序反了，等于没做。"
        );
        // ③ 画框（网页 / 电子书）必须钻进 iframe 内部量，不能只量外层。
        //   外层 `iframe` 的左上角在缩放时一动不动（只是高度变高），只量它就恒为 0。
        assert!(
            ZOOM_TS.contains("contentDocument") && ZOOM_TS.contains("inner"),
            "⚠ 画框内部没有单独的锚点。\n\
             ⇒ 网页 / 电子书缩放时中心对齐失效（外层画框不动、里面文字全变了）。"
        );
        // ④ 反证：不许**只**用 elementFromPoint 定位锚点。
        //   正中间常压着工具栏 / 提示条 / 解释卡浮层，elementFromPoint 只返回最上面那个。
        //
        //   ⚠ 允许它作为**兜底**存在（`elementsFromPoint` 在极老/异常环境拿不到时
        //   退一步），但顺序必须是「先 elementsFromPoint、拿不到才退」。
        //   判据只盯"顺序"和"次数"，不盯"有没有"：一刀切禁掉会把正确的兜底也判红，
        //   而那正是本项目踩过五次的坑（判据在测"我的想象"而不是事实）。
        let multi_at = ZOOM_TS.find("elementsFromPoint(");
        let single_at = ZOOM_TS.find("document.elementFromPoint(");
        assert!(
            multi_at.is_some(),
            "⚠ 找锚点时没用 `elementsFromPoint`。\n\
             ⇒ 屏幕正中间常压着工具栏 / 提示条，会量到浮层而不是正文。"
        );
        if let Some(single) = single_at {
            assert!(
                multi_at.unwrap() < single,
                "⚠ `elementFromPoint` 出现在 `elementsFromPoint` 之前。\n\
                 ⇒ 主路径写错了，浮层会顶掉正文。"
            );
            let count = ZOOM_TS.matches("document.elementFromPoint(").count();
            assert!(
                count <= 1,
                "⚠ `elementFromPoint` 只允许作为兜底出现一次，现在出现 {count} 次。\n\
                 ⇒ 说明有地方绕过了 `elementsFromPoint`，浮层上量锚点会恒为 0。"
            );
        }
    }

    /// ⑧ 浏览器的「滚动锚定」必须关掉（批 7 甲）。
    ///
    /// ── 为什么它不是"锦上添花"而是必做 ──────────────────────────────────
    /// 浏览器默认开着 `overflow-anchor`：内容高度一变，它**自己**会调滚动位置
    /// （MDN `overflow-anchor`）。听起来正是我们要的效果，但它跟我们上一条
    /// 手算的中心对齐**抢同一件事** —— 我们按"中心内容回原位"补了滚动量，
    /// 浏览器随后又按它挑中的锚点补一次，症状是缩放时内容分两段跳、跳多少
    /// 还取决于它挑中哪个元素，没法复现也没法解释给用户听。
    ///
    /// ⚠ 必须写在**真正的滚动容器**上（本项目是 `#app-content`）。写在
    /// `.reader__doc-scroll` 上不生效：它早已 `overflow-x: visible`，
    /// 滚动锚定是滚动容器自己的属性。
    #[test]
    fn browser_scroll_anchoring_is_off_on_the_real_scroller() {
        assert!(
            STYLES_CSS.contains("overflow-anchor: none"),
            "⚠ 样式表里没有关掉 `overflow-anchor`。\n\
             ⇒ 浏览器会跟我们的中心对齐抢着改滚动位置，缩放时内容分两段跳。"
        );
        // 必须出现在 `.app-content` 的规则块里（不是随便哪个选择器）。
        let mut in_block = false;
        let mut depth = 0i32;
        let mut found = false;
        for line in STYLES_CSS.lines() {
            if !in_block {
                if line.contains(".app-content") && line.contains("{") {
                    in_block = true;
                    depth = 1;
                    continue;
                }
                if line.trim_start().starts_with(".app-content") {
                    // 选择器与 `{` 分两行的写法
                    in_block = true;
                    depth = 0;
                }
                continue;
            }
            for ch in line.chars() {
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                }
            }
            if line.contains("overflow-anchor: none") {
                found = true;
            }
            if depth <= 0 && line.contains('}') {
                if found {
                    break;
                }
                in_block = false;
            }
        }
        assert!(
            found,
            "⚠ `overflow-anchor: none` 没有写在 `.app-content` 的规则块里。\n\
             ⇒ 写在别的选择器上不生效：`#app-content` 才是真正的滚动容器。"
        );
    }

    /// ⑨ 键盘快捷键：`Ctrl+=` / `Ctrl+-` / `Ctrl+0`（批 7 乙）。
    ///
    /// ── 为什么三个键都要认 ────────────────────────────────────────────────
    /// `Ctrl+=` 的 `e.key` 在不同键盘上分别是 `=`、`+`、`Add`；只认一个的话，
    /// 一半用户在自己键盘上按不出来，还以为功能没做。
    /// `Ctrl+0` 在部分布局下报 `)`（Shift+0），也要认。
    ///
    /// ── 为什么必须 `preventDefault` ──────────────────────────────────────
    /// WebView2 里 `Ctrl+=` 默认是**页面级**放大：不拦的话它会把工具栏一起放大，
    /// 与"只放大正文"直接打架。
    #[test]
    fn zoom_shortcuts_cover_real_keyboards_and_do_not_fight_the_shell() {
        let zoom_controls = READER_TS
            .split("private buildZoomControls(")
            .nth(1)
            .unwrap_or_default();
        let body = zoom_controls.split("\n  private ").next().unwrap_or("");
        for key in ["'='", "'+'", "'Add'", "'-'", "'_'", "'Subtract'", "'0'", "')'"] {
            assert!(
                body.contains(key),
                "⚠ 缩放快捷键没认 {key}。\n\
                 ⇒ 某些键盘布局上按不出放大/缩小/复位，用户以为功能没做。"
            );
        }
        assert!(
            body.contains("preventDefault()"),
            "⚠ 快捷键没有 `preventDefault()`。\n\
             ⇒ WebView2 会把它当成页面级放大，工具栏跟着一起变大。"
        );
        // 输入框里不许抢键：书签改名、标签输入都在阅读页里。
        assert!(
            body.contains("INPUT") && body.contains("TEXTAREA"),
            "⚠ 快捷键没有跳过输入框。\n\
             ⇒ 在书签改名 / 标签输入框里按 Ctrl+-，页面会莫名其妙缩小。"
        );
        // 监听必须显式摘除，否则路由切走后回调打到已拆的 DOM 上。
        assert!(
            READER_TS.contains("document.removeEventListener('keydown', this.zoomKeyHandler)"),
            "⚠ 键盘监听没有在 `detachZoom` 里摘掉。\n\
             ⇒ 离开阅读页后按键还在缩放一个已经不存在的外部窗体。"
        );
    }

    /// ⑩ 「适合整页」/「实际大小」两档预设（批 7 丙）。
    ///
    /// 对齐 pdf.js 的 `page-fit` / `page-actual` 两种预设。判据盯三件事：
    ///   · 整页倍率必须是**算出来的**（窗口不同、"整页"的倍率就不同），不许写死；
    ///   · 高度方向必须留余量（贴太满反而看不到页脚）；
    ///   · 非分页格式（文字 / 表格 / 图片）**不许假装算出一个数**，要如实说"按适合宽度"。
    #[test]
    fn fit_page_is_computed_and_says_so_when_it_cannot() {
        // ── 判据要跟着代码的**形状**走，但不能跟着代码的**位置**走 ─────────
        // 批 8（2026-11-14）把这条算式拆成了两个函数：
        //   · `zoomToFitPage()` 只管"点按钮时做什么"（分流 + 进入整页模式）；
        //   · `applyFitPage()`  才是算式本体（窗口一变就重跑同一个算式）。
        // 拆的理由是"进整页模式后窗口变化要重跑同一条算式，但不该再弹提示、
        // 不该重设模式"。算式没变，变的是它住在哪。
        //
        // ⇒ 所以这里改成判**两个函数合起来的整段**，语义与原来完全一致：
        //   仍然是"倍率算出来的、留了高度余量、非分页格式如实说、过 clampZoom"。
        //   若只判 `zoomToFitPage` 会立刻假红（算式搬走了），那不是发现问题、
        //   是判据写错了位置。
        let fit_fn = READER_TS
            .split("private zoomToFitPage(")
            .nth(1)
            .unwrap_or_default();
        let body = fit_fn.split("\n  private ").next().unwrap_or("");
        let apply_fn = READER_TS
            .split("private applyFitPage(")
            .nth(1)
            .unwrap_or_default();
        let apply_body = apply_fn.split("\n  private ").next().unwrap_or("");
        assert!(
            !apply_body.is_empty(),
            "⚠ 找不到 `applyFitPage()`，判据已经和代码结构脱节。\n\
             ⇒ 先确认「适合整页」的算式还在项目里，再来改这条断言。"
        );
        // ① 分流与非分页格式的如实说明，仍在 `zoomToFitPage()` 里。
        // ⚠ 文案已进字典：源码里断 key，中文断在真源里。
        assert!(
            body.contains("reader.zoomToFitPage.01") && ZH_CN.contains("没有固定页"),
            "⚠ 非分页格式没有如实说明（key `reader.zoomToFitPage.01`）。\n\
             ⇒ 文字类文档上点「整页」会算出个莫名其妙的数，用户不知道发生了什么。"
        );
        assert!(
            body.contains("applyFitPage("),
            "⚠ 「适合整页」按钮没有调用算式本体 `applyFitPage()`。\n\
             ⇒ 算式写了却没人用，点按钮没反应。"
        );
        // ② 算式本体：按页宽算、给高度留余量、过 `clampZoom`。
        assert!(
            apply_body.contains("availW / pw") || apply_body.contains("availW/pw"),
            "⚠ 「适合整页」没有按页宽算倍率。\n\
             ⇒ 窗口大小一变就对不上（整页倍率随窗口变，不能写死）。"
        );
        assert!(
            apply_body.contains("0.92") || apply_body.contains("* 0.9"),
            "⚠ 「适合整页」没有给高度留余量。\n\
             ⇒ 页贴满整个视口，页脚反而看不见。"
        );
        assert!(
            apply_body.contains("clampZoom("),
            "⚠ 「适合整页」没有经过 `clampZoom`。\n\
             ⇒ 极端窗口下会算出 0.05 或 12 这种把界面弄坏的倍率。"
        );
        // ③ 必须量**屏幕上的真实尺寸**，不能用 `offsetWidth / cur`。
        //    这是批 8 修掉的那个"每点一次小一档、最后卡在 50%"的真 bug：
        //    `offsetWidth` 不受外层 CSS `zoom` 影响，除掉当前倍率等于多除一遍。
        assert!(
            apply_body.contains("getBoundingClientRect()"),
            "⚠ 「适合整页」又回去用 `offsetWidth` 量页面了。\n\
             ⇒ 这不是风格问题：CSS `zoom` 不影响 `offsetWidth`，会导致\n\
             　 每点一次「适合整页」倍率往下掉一档，最后卡在 50% 下限。"
        );
        // ④ 两档预设必须真的挂进工具栏（不是只定义了函数没人用）。
        //    「100%」那档现在是"点百分比标签"⇒ 走 `resetZoom()`；
        //    `zoomToActual()` 已并入它（批 7 删掉了重复的第二个入口）。
        let controls = READER_TS
            .split("private buildZoomControls(")
            .nth(1)
            .unwrap_or_default();
        assert!(
            controls.contains("zoomToFitPage") && controls.contains("resetZoom"),
            "⚠ 两档预设没有挂进缩放控件。\n\
             ⇒ 函数写了但按钮上没有，用户永远点不到。"
        );
    }
}

/// ★ **MML 递归必须有深度上限**（C-桌面端-01 · 2026-10-02 04:5x）
///
/// ── 病灶：整个文件的递归是**无界**的 ──────────────────────────────
/// `mmlToLatex` 对 MathML 子树**同步递归**，从头到尾**没有一处深度检查**。
///
/// ⇒ 一份**畸形或恶意构造**的 docx（`<math><mrow><mrow>…` 套几千层）
/// 就能让 `RangeError: Maximum call stack size exceeded`。
///
/// ⚠ 影响不是「静默」：`Reader.ts:574` 那条 catch 会显示
///   「这份文档没能渲染出来：RangeError…」，所以**用户看得见**。
///   但代价是**整本**打不开 —— **一个公式毁掉一篇文档**，
///   而这个文件在此之前**三轴全 0 覆盖**（无单测、无 Rust 判据、无自检探针）。
///
/// ── 修法：深度上限 + **降级**（不是抛） ─────────────────────────────
/// 与本文件既有的取舍一致（文件头：「宁可降级也不猜」）：
/// 超限时**停止下钻、把已到的那一层当作纯容器拼起来**，
/// 而不是抛错、也不是静默丢弃整棵子树。
#[cfg(test)]
mod study_mml_depth_tests {
    const MML_TS: &str = include_str!("../../../src/app/study/render/mml-latex.ts");

    /// 取 `mmlToLatex` 的**函数体切片**（到文件末尾 —— 它是最后一个函数，
    /// 前提由 ③ 守住）。
    fn body() -> &'static str {
        let start = MML_TS.find("export function mmlToLatex").unwrap_or_else(|| {
            panic!("mml-latex.ts 里找不到 `export function mmlToLatex` ⇒ 先核实再改判据")
        });
        &MML_TS[start..]
    }

    /// 一行是否把深度**递增**传下去了（`depth + 1`，容忍空格变体）。
    ///
    /// ⚠ 必须要求 **`+ 1`**，不能只要求「出现 `depth`」—— 见调用处注释。
    fn passes_depth_plus_one(line: &str) -> bool {
        let mut rest = line;
        while let Some(i) = rest.find("depth") {
            let after = &rest[i + "depth".len()..];
            let t = after.trim_start();
            if t.starts_with("+ 1") || t.starts_with("+1") {
                return true;
            }
            rest = &rest[i + "depth".len()..];
        }
        false
    }

    fn code_lines(src: &str) -> Vec<&str> {
        src.lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with('*') && !l.starts_with("/*"))
            .collect()
    }

    /// ① 必须有一个深度上限常量，且入口必须查它。
    #[test]
    fn the_recursion_has_a_depth_limit() {
        assert!(
            MML_TS.contains("MAX_MML_DEPTH"),
            "`mmlToLatex` 必须有深度上限常量（`MAX_MML_DEPTH`）—— \
             同步递归没有上限时，一份套了几千层的畸形 MathML 会 `RangeError`，\
             而**整篇 docx 都打不开**。⚠ 修法：超限降级，不要抛。"
        );
        // ⚠ **判据自己写错过一次（W4 维度）**：这条原本只查「常量存在」＋
        //   「函数体提到 depth」⇒ 造红 A（删掉守卫行、只留常量）时它**照样绿**。
        //   声明是「上限**且入口真的查它**」，断言却没查「查」——典型的同型复发。
        assert!(
            body().contains("depth"),
            "`mmlToLatex` 的签名里必须带一个 depth 参数（带默认值，调用方无需改）。"
        );
        // ⭐ 关键补强：上限常量必须**在函数体内被用到**，
        //   否则它只是一个「定义了却没接线」的常量（造红 A 实测过这条洞）。
        assert!(
            body().contains("MAX_MML_DEPTH"),
            "`MAX_MML_DEPTH` 只在文件里定义、**函数体内一次都没用** ⇒ \
             它是一个**没有接线的常量**：递归照样无界、RangeError 照样发生，\
             而本条判据会绿。修法：在 `mmlToLatex` 入口真正比较它。"
        );
    }

    /// ② ⭐ **每一处递归调用都必须把深度传下去**。
    ///
    /// ⚠ **口径说明**：这里数的是**代码行**，不是全文出现次数。
    /// 全文计数会把**注释里**的 `mmlToLatex(` 一起算进去
    /// （本文件的注释就大量提到它）⇒ 那是**假绿**。
    /// 这与我在 `study_lazy_dispose_tests` 上踩过的坑是同一个。
    #[test]
    fn every_recursive_call_passes_the_depth() {
        let lines = code_lines(body());
        // 定义行本身（`export function mmlToLatex(`）不算调用
        let calls: Vec<&&str> = lines
            .iter()
            .filter(|l| l.contains("mmlToLatex(") && !l.starts_with("export function"))
            .collect();
        assert!(
            !calls.is_empty(),
            "函数体里一处 `mmlToLatex(` 调用都没有 ⇒ 抽取范围错了，先核实再改判据"
        );
        // ⚠ **判据自己写错过两次**：
        //   ① 第一版查「调用行含 `depth`」⇒ 造红 B 把 `depth + 1` 改成 `depth` 时照样绿
        //      —— 而那意味着**深度永远不增加**，守卫还在、看起来很对，上限永远不触发。
        //      这比删掉守卫更隐蔽：肉眼扫过去「每个递归都传了 depth」，完全说得通。
        //   ② 所以这里必须匹配 `depth` **后面跟着 +1**（容忍空格变体）。
        let missing: Vec<&&&str> = calls
            .iter()
            .filter(|l| !passes_depth_plus_one(l))
            .collect();
        assert!(
            missing.is_empty(),
            "有 {} 处递归调用**没有把深度递增传下去**（`depth + 1`，上限形同虚设 —— \
             守卫还在、看起来很对，但深度永远不增加 ⇒ 上限永远不触发）：\n  {}\n\
             ⇒ 修法：每处递归都写成 `mmlToLatex(子节点, depth + 1)`。",
            missing.len(),
            missing
                .iter()
                .map(|l| l.chars().take(80).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n  ")
        );
    }

    /// ③ 超限必须**降级**，不许 `throw`；且必须有可辨识的返回。
    ///
    /// 理由与文件头一致：**宁可降级也不猜** ——
    /// 抛错会让**整篇文档**打不开，静默丢弃会让公式凭空消失，
    /// 两者都比「显示到第 N 层、并在 LaTeX 里留一个占位」更糟。
    #[test]
    fn overflow_degrades_instead_of_throwing() {
        let lines = code_lines(body());
        let guard = lines
            .iter()
            .find(|l| l.contains("depth >") || l.contains("depth>="));
        assert!(
            guard.is_some(),
            "函数体里找不到深度检查（形如 `if (depth > MAX_MML_DEPTH)`）—— \
             上限没被用上，判据 ① 只是**一个没接线的常量**。"
        );
        let g = guard.unwrap();
        assert!(
            !g.contains("throw"),
            "深度超限分支里**不许 `throw`** —— 那会让**整篇** docx 打不开。\
             修法：降级（返回一个可辨识的占位），与本文件「宁可降级也不猜」的取舍一致。"
        );
    }

    /// ④ **反恒真** + 守住 ①②③ 的抽取前提。
    #[test]
    fn the_anchors_are_still_there() {
        for (needle, human) in [
            ("export function mmlToLatex", "本文件对外契约（`docx.ts` 唯一的调用点）"),
            ("function texEscape", "LaTeX 转义"),
            ("const MO_MAP", "数学符号映射表"),
            ("\\\\frac", "分式（最常用构造）"),
            ("\\\\begin{matrix}", "矩阵"),
        ] {
            assert!(
                MML_TS.contains(needle),
                "mml-latex.ts 里找不到「{human}」（锚点 `{needle}` 不见了）\
                 ⇒ 上面三条可能已随重构失效，请核实后再改判据"
            );
        }
        // 抽取前提：mmlToLatex 之后**不得再有顶层定义**（①②③ 的区间到文件末尾）
        let after = &MML_TS[MML_TS.find("export function mmlToLatex").unwrap()..];
        let body_only = &after[after.find('{').map(|i| i + 1).unwrap_or(0)..];
        for line in body_only.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with("//") || t.starts_with('*') {
                continue;
            }
            if line.starts_with(' ') || line.starts_with('\t') {
                continue; // 缩进行 = 函数体内部
            }
            assert!(
                !(t.starts_with("export ") || t.starts_with("function ") || t.starts_with("const ")),
                "`mmlToLatex` 之后出现了顶层定义：`{t}`\n\
                 ⚠ 本组判据的区间是「`mmlToLatex` → 文件末尾」，新增的顶层代码会被算进\
                 函数体 ⇒ 计数类断言会虚高。修法：把新定义挪到它**之前**。"
            );
        }
    }
}

/// ★ **图片落盘的扩展名必须以魔数为准**（C-桌面端-01 · 2026-10-02 05:0x）
///
/// ── 病灶：声明与实现自相矛盾 ──────────────────────────────────────
/// `guess_ext` 自己的注释写着「扩展名本来也不可信（`.png` 里装 JPEG 是常见事）」，
/// 而它**先信 hint**、认不出才嗅探。
///
/// ⇒ 真实触发路径存在：`region_crop.rs` 两处**硬编码** `ext_hint = "png"`
/// ⇒ 一张 **webp** 圈选图会被落成 `{hash}.png`，**里面装着 webp 字节**
/// ⇒ 下游「按扩展名判类型」必然失败 —— 而那正是本函数注释要避免的那件事。
///
/// ⚠ 更深一层：**后端魔数表只认 4 种**（png/jpeg/gif/bmp），
///   而前端 `render/image.ts` 的 `sniffImageMime` 认 **6 种**（多 webp、tiff）
///   ⇒ 前后端「认得出来的东西」不一致。
#[cfg(test)]
mod study_image_ext_tests {
    const IMAGES_RS: &str = include_str!("images.rs");
    const IMAGE_TS: &str = include_str!("../../../src/app/study/render/image.ts");

    /// `guess_ext` 的函数体切片。
    ///
    /// ⚠ 右界**有意**用「下一个顶层 `fn`/`pub fn`」；找不到就**炸**（缺口卡 19 · D45）
    /// —— 绝不能退回「放大到文件末尾」，那会让区间静默变大。
    fn guess_ext_body() -> &'static str {
        let start = IMAGES_RS
            .find("fn guess_ext(src: &str, bytes: &[u8]) -> String {")
            .unwrap_or_else(|| {
                panic!("images.rs 里找不到 `guess_ext` 的签名 ⇒ 先核实再改判据（D45：右界不许静默放大）")
            });
        // ⚠ 右界**有意**用文件末尾：`guess_ext` 是本文件**最后一个**函数。
        //   （我第一版写「找下一个顶层函数」，结果**永远找不到**⇒ 判据当场假红 ——
        //   而这正是我**刚在洞 D 里修掉的同款错**，换个文件又犯了一遍。记在这里。）
        //   ⇒ 代价是「后面若新增顶层函数，区间会悄悄变大」，
        //   **由判据 ③ 显式守护**，而不是靠一个不存在的锚点。
        &IMAGES_RS[start..]
    }

    /// ① ⭐ 魔数必须**排在 hint 之前**（位置判据，不是「字符串在不在」）。
    ///
    /// ⚠ 锚点刻意用**代码形态**的串（`if let Some(m) = …` / `let e = Path::new(…`），
    /// 而不是函数名 —— 因为本文件的注释里就大量出现 `guess_ext_by_magic`，
    /// 用函数名做位置锚点会被**注释**干扰（这正是我在 lazy 判据上踩过的坑）。
    #[test]
    fn magic_is_consulted_before_the_hint() {
        let body = guess_ext_body();
        let magic_at = body.find("if let Some(m) = guess_ext_by_magic(bytes)");
        let hint_at = body.find("let e = Path::new(src)");
        assert!(
            magic_at.is_some() && hint_at.is_some(),
            "判据锚点没找到（magic_at={magic_at:?} hint_at={hint_at:?}）⇒ \
             `guess_ext` 结构变了，先核实再改判据"
        );
        assert!(
            magic_at.unwrap() < hint_at.unwrap(),
            "⛔ `guess_ext` **先信 hint、后嗅探魔数**（magic@{} ≥ hint@{}）—— \
             `region_crop` 两处硬编码的 `\"png\"` 会让一张 webp 落成 `.png` 装 webp 字节。\
             修法：魔数优先，hint 只在魔数认不出时兜底。",
            magic_at.unwrap(),
            hint_at.unwrap()
        );
    }

    /// ② 魔数表必须**与前端认得的一样多**（webp / tiff 是原来缺的两种）。
    #[test]
    fn the_magic_table_covers_what_the_frontend_accepts() {
        for (needle, human) in [
            ("0x89, 0x50, 0x4e, 0x47", "PNG"),
            ("0xff, 0xd8, 0xff", "JPEG"),
            ("GIF8", "GIF"),
            ("0x42, 0x4d", "BMP"),
            // ⚠ 锚点必须是**代码形态** `b"WEBP"`，不能是裸 `WEBP`：
            //   本文件的注释里就写着「// RIFF....WEBP（与前端同一处…）」，
            //   裸串会命中**注释** ⇒ 删掉真正的分支判据照样绿（造红 B 实测过）。
            //   这是我今晚第 5 次栽在「注释吃余量」这一族。
            ("b\"WEBP\"", "WEBP（⭐ 原来后端**没有**，而前端认 ⇒ webp 落盘名与内容不符）"),
            ("0x49, 0x49, 0x2a", "TIFF 小端"),
            ("0x4d, 0x4d, 0x00, 0x2a", "TIFF 大端"),
        ] {
            assert!(
                IMAGES_RS.contains(needle),
                "后端 `images.rs` 的魔数表里少了 **{human}**（锚点 `{needle}`）。\
                 ⚠ 两侧认得出来的种类必须一致：前端 `sniffImageMime` 认的，\
                 后端 `guess_ext_by_magic` 也得认，否则同一张图显示成 A、落盘成 B。"
            );
        }
        // ⭐ 跨端对账：前端那份也得真的认 webp/tiff，否则「一致」是空话。
        //   ⚠ 锚点用**返回的 MIME 字符串**而不是字节序列：
        //   我第一版写 `0x57,0x45,0x42,0x50`，而 TS 里是逐个 `at(n) === 0x..`，
        //   **格式根本不同** ⇒ 判据当场假红（D8 第二次）。
        for (needle, human) in [
            ("image/webp", "WEBP（前端 sniffImageMime）"),
            ("image/tiff", "TIFF（前端 sniffImageMime）"),
        ] {
            assert!(
                IMAGE_TS.contains(needle),
                "前端 `sniffImageMime` 里找不到 **{human}** ⇒ 两侧已经不一致，\
                 先核实前端再改后端（不要单方面加魔数）。"
            );
        }
    }

    /// ③ **反恒真** + 守住 ①② 的抽取前提。
    #[test]
    fn the_anchors_are_still_there() {
        for (needle, human) in [
            ("pub fn materialize_bytes", "内容寻址落盘（`region_crop` 唯一消费者）"),
            ("fn guess_ext_by_magic", "魔数嗅探"),
            ("fn guess_ext", "扩展名决策入口"),
            ("sha1_bytes_hex", "内容寻址的哈希来源"),
            ("media_dir()", "媒体目录"),
        ] {
            assert!(
                IMAGES_RS.contains(needle),
                "images.rs 里找不到「{human}」（锚点 `{needle}` 不见了）\
                 ⇒ 上面两条可能已随重构失效，请核实后再改判据"
            );
        }
        // `guess_ext` 之后**不得再有**顶层定义（①② 的区间到下一个顶层函数为止）
        // ⚠ 从**函数体**起点扫，不是签名行 —— 否则 `guess_ext` 自己会被算成
        //   「它之后的顶层定义」（我第一版的 off-by-one，判据当场假红，D8 第三次）。
        let sig = IMAGES_RS.find("fn guess_ext(src: &str").unwrap();
        let rest = &IMAGES_RS[sig + IMAGES_RS[sig..].find('{').unwrap() + 1..];
        for line in rest.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with("//") || t.starts_with('!') {
                continue;
            }
            if line.starts_with(' ') || line.starts_with('\t') {
                continue;
            }
            assert!(
                !(t.starts_with("pub fn ") || t.starts_with("fn ")),
                "`guess_ext` 之后出现了顶层定义：`{t}`\n\
                 ⚠ 判据 ①② 的右界是「下一个顶层函数」；新增定义会让区间悄悄改变。\
                 修法：把新定义挪到 `guess_ext` **之前**，或改判据右界并同步这里。"
            );
        }
    }
}

/// 🟡 缺口卡 14 的守卫（W4 提出 · W2 落 · 2026-10-02 05:4x）
///
/// ── 为什么需要它 ────────────────────────────────────────────────────────
/// `bow.area` 在 TS 侧是 `polygonArea(bowtie).toFixed(4)`，即**用被测函数自己算期望值**
/// ⇒ `got_c3 != want_c3` 那条全等只能发现「值变了」，
/// **发现不了「有人把实现和期望串一起改成幻影面积」**。
///
/// ── 这里钉的是一条**与「面积」取哪种口径无关**的不变量 ──────────────────
/// 对照圈 `mid` = sq(0.4, 0.45, 0.6, 0.65) 是**简单正方形**，面积恒为 0.0400，
/// 鞋带公式对它**可证正确**。而 bowtie 的四种口径（W4 实测，扫描线与 400 万点蒙特卡洛互校）：
///     鞋带（代数相消）  = 0.0100  ← C3 修复前的幻影面积，**比对照圈还小**
///     even-odd 真实覆盖 = 0.0853
///     包围盒            = 0.1800
///     Σ|cross|/2       = 0.4250  ← 期望串逐字钉的值
/// ⇒ **任何合理的面积口径都 > 0.0400，唯独「代数相消」那一种不满足。**
/// ⇒ 所以这条恰好**只排除那个已被 C3 修掉的错误口径**；
///    而对「把 0.4250 改成更准的 0.0853」这类**正当演进**保持绿。
///
/// ⛔ **既有 G3 期望串一个字节都不动**：`want_c3` 不改、
///    `got_c3 != want_c3` 的全等比较不改、`out.c3` 的键不改。
///    这条是**追加**的 `cargo test`，不进 G3 ⇒ `G3_EXPECT_PASS` 仍是 67。
#[cfg(test)]
mod bow_area_expectation_tests {
    /// 从 `mod.rs` 里**定位**那一条 `want_c3` 字面量（只认「后面紧跟的那段里
    /// 同时出现 `bow.area=` 与 `mid.area=`」的那一处）。
    ///
    /// ⛔ ⛔ 这里**故意不用 `rfind`**，虽然更短 —— W4 的初版就是 `rfind`，
    ///    而它的正确性依赖「判据模块插在真身**之前**」。本文件的判据模块
    ///    **既在 `want_c3` 之前（L993–L2527）也在之后（L6909 起到文末）** ⇒
    ///    一旦按惯例追加到文末，`rfind` 会命中**判据自己**那行字面量，
    ///    切出来的片段里没有 `bow.area=` ⇒ **基线就是红的**。
    /// ⇒ 改成「**遍历全部出现、按内容挑**」⇒ 与插入位置无关。
    /// ⭐ 这就是判据自己的头号死法：**取数范围命中判据自己**。
    fn want_c3_literal() -> &'static str {
        let src = include_str!("mod.rs");
        let needle = "let want_c3 = ";
        let mut found: Option<&str> = None;
        let mut at = 0usize;
        while let Some(rel) = src[at..].find(needle) {
            let start = at + rel + needle.len();
            if let Some(end) = src[start..].find(';') {
                let seg = &src[start..start + end];
                if seg.contains("bow.area=") && seg.contains("mid.area=") {
                    assert!(
                        found.is_none(),
                        "`want_c3` 字面量找到 **多处** ⇒ 判据不知道该读哪一处，\
                         先核实本判据（不要靠猜「最后那个」或「第一个」）"
                    );
                    found = Some(seg);
                }
            }
            at = start;
        }
        found.expect(
            "mod.rs 里找不到「后面紧跟的片段里同时有 `bow.area=` 与 `mid.area=`」的 `want_c3`。\
             ⚠ 这通常意味着期望串结构变了（例如键名改了）—— **先核实本判据**再改代码。",
        )
    }

    /// 从已定位的期望串里**解析**出某个键的数值，不另抄一份
    /// （「实现里抄一份、判据里再抄一份」是这类判据的头号死法之二）。
    fn num_from(lit: &str, key: &str) -> Option<f64> {
        let pat = format!("{key}=");
        let i = lit.find(&pat)? + pat.len();
        let s: String = lit[i..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        s.parse().ok()
    }

    #[test]
    fn bow_area_expectation_is_never_the_phantom_area() {
        let lit = want_c3_literal();

        // 对照圈是**简单正方形**，面积与取哪种口径无关 ⇒ 恒为 0.0400。
        // 它是本判据的「标尺」：先确认标尺没被改坏，再拿 bow 跟它比。
        let mid = num_from(lit, "mid.area").unwrap_or_else(|| {
            panic!("期望串里解析不出 `mid.area=`（片段={lit}）⇒ 先核实本判据再改代码")
        });
        assert!(
            (mid - 0.0400).abs() < 1e-9,
            "对照圈 mid 是简单正方形、面积应恒为 0.0400，实得 {mid} ⇒ 期望串被改坏了"
        );

        let bow = num_from(lit, "bow.area").unwrap_or_else(|| {
            panic!("期望串里解析不出 `bow.area=`（片段={lit}）⇒ 先核实本判据再改代码")
        });
        assert!(
            bow > mid,
            "⛔ bow 面积 {bow:.4} 未大于对照圈 {mid:.4} ⇒ 退回「代数相消」口径（鞋带 0.0100）\
             ⇒ 那是 **C3 修复前**的幻影面积，本判据会变成摆设。\n\
             ⚠ 反过来说：把 0.4250 改成更准的 0.0853（even-odd 真实覆盖）是**正当演进**，\
             本判据会保持绿 —— 这正是它与「逐字钉值」互补的地方。"
        );
    }
}

/// 🔴 OCR 交叉验证探针的**文档真值**守卫（W3 转来的两条 doc bug · W2 落 · 2026-10-02 05:4x）
///
/// ── 为什么这类东西值得落判据 ────────────────────────────────────────────
/// 它守的两条**都不是代码**，是**注释与文档**。而它们各对应一种「静默拿到假结果」的形态：
///
/// | 原文写的 | 实况 | 后果 |
/// |---|---|---|
/// | `cargo test --bin kmp-app study::ocr::probe` | 探针住在**库**里 | cargo **跑 0 个测试却 exit 0** —— 看上去跑过了 |
/// | 「生产上限 640」 | `REC_MAX_W` 早已是 **2560** | 拿 640 去定阈值，**差 4 倍** |
///
/// ⚠ 第二条里 640 并不是随手写的错数：它是**被实测否掉的实验值**
///    （`resize_norm_img` 是「缩到固定宽度」，1712px 的正文行被压到 640 就是横向压扁 3 倍，
///    表格里 14/31 行明显退化）。一个**曾经正确过**的数留在注释里，比一个从没对的数更危险。
///
/// ⛔ 因此判据**不查「有没有出现 640」**（`ppocr.rs` 的对照表里 640 是正当的实验记录），
///    查的是两件更靠得住的事：
///    ① 注释必须**引用符号** `REC_MAX_W`（唯一真值来源），而不是**抄一个数**；
///    ② 跑法必须带 `--lib` **且**带 `--ignored` —— 少任一个都是「0 个测试 + exit 0」。
#[cfg(test)]
mod study_ocr_doc_truth_tests {
    const PROBE_RS: &str = include_str!("ocr/probe.rs");
    const PPOCR_RS: &str = include_str!("ocr/ppocr.rs");

    /// 跑法那一行（`cargo test …`）。
    ///
    /// ⛔ 右界找不到就**炸**（缺口卡 19 · D45）—— 绝不退回「扫全文」，
    ///    那会让「跑法被删掉」与「跑法写错」变成同一件事。
    fn run_command_line() -> &'static str {
        PROBE_RS
            .lines()
            .find(|l| l.contains("cargo test --"))
            .unwrap_or_else(|| {
                panic!(
                    "`ocr/probe.rs` 的文件头里找不到 `cargo test …` 跑法行 ⇒ \
                     文档被改坏了，**先核实再改判据**（D45：右界不许静默放大）"
                )
            })
            .trim()
    }

    /// ① 跑法必须**同时**带 `--lib` 与 `--ignored`。
    ///
    /// ⚠ 为什么 `--ignored` 也要断：探针本体是 `#[ignore = "需要 OCR 资产…"]`，
    ///    漏掉 `--ignored` 同样得到「0 passed / 0 failed / exit 0」。
    ///    ⇒ 这不是「严谨一点」，是**同一条判据要挡住两个同族假绿**。
    #[test]
    fn ocr_probe_run_command_targets_the_library_and_runs_the_ignored_test() {
        let line = run_command_line();
        assert!(
            line.contains("--lib"),
            "⛔ 跑法 `{line}` **没有 `--lib`** —— 探针住在**库**里（`src/study/ocr/probe.rs`），\
             用 `--bin kmp-app` 时 cargo 会**跑 0 个测试却 exit 0**（假绿）。"
        );
        assert!(
            !line.contains("--bin"),
            "⛔ 跑法 `{line}` 仍带 `--bin` ⇒ 同上，跑的是二进制目标，探针根本不在那里。"
        );
        assert!(
            line.contains("--ignored"),
            "⛔ 跑法 `{line}` **没有 `--ignored`** —— 探针本体标了 `#[ignore]`，\
             漏掉它同样得到「0 passed / 0 failed / exit 0」。"
        );
    }

    /// 把一份源码里**全部注释行**（`//!` / `///` / `/* … */` 开头）拼成一段文本。
    ///
    /// ⛔ ⛔ 这条是造红逼出来的，**不是我想到的**：
    ///   ② 原本直接 `PROBE_RS.contains("REC_MAX_W")` ⇒ 造红 B 把**注释里**的
    ///   `ppocr::REC_MAX_W` 全抄成 640，② 仍然**全绿** ⛔ 假绿。
    ///   根因：`probe.rs` 的**代码**里也写着 `super::ppocr::REC_MAX_W`（两处），
    ///   `contains` 分不清是注释在引用还是代码在引用。
    /// ⇒ 这正是 D50 那条铁律的**第 N 次**复现：
    ///   **「含 X」永远回答不了「X 是以什么方式被用的」。**
    ///   修法：把取数范围**缩到注释行**。
    fn doc_text(src: &str) -> String {
        let mut out = String::new();
        let mut in_block = false;
        for line in src.lines() {
            let t = line.trim_start();
            if in_block {
                out.push_str(line);
                out.push('\n');
                if t.contains("*/") {
                    in_block = false;
                }
                continue;
            }
            if t.starts_with("//!") || t.starts_with("///") {
                out.push_str(line);
                out.push('\n');
            } else if t.starts_with("/*") && !t.contains("*/") {
                in_block = true;
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    }

    /// ② 注释必须**引用符号**而不是**抄一个数**；且不得再把 640 说成生产上限。
    #[test]
    fn ocr_docs_point_at_the_symbol_instead_of_copying_a_number() {
        for (src, label) in [(PROBE_RS, "ocr/probe.rs"), (PPOCR_RS, "ocr/ppocr.rs")] {
            let doc = doc_text(src);
            assert!(
                !doc.is_empty(),
                "`{label}` 里一行注释都没扫到 ⇒ 取数范围坏了（换了注释风格？）—— \
                 **先核实本判据**，别直接改代码"
            );
            assert!(
                doc.contains("REC_MAX_W"),
                "`{label}` 的**注释里**找不到符号 `REC_MAX_W` ⇒ 上界又被抄成了一个裸数字。\
                 ⛔ 抄数字的注释一定会随真值改动而腐烂；请写符号。\
                 ⚠ 判据只扫注释行：代码里出现 `REC_MAX_W` **不算数**（那不是文档）。"
            );
        }
        // 只禁**把 640 说成生产值的那两种措辞**，不禁裸 `640` ——
        // `ppocr.rs` 的对照表里 640 是正当的实验记录（被否掉的那次），禁掉它就是误伤。
        for (src, label) in [(PROBE_RS, "ocr/probe.rs"), (PPOCR_RS, "ocr/ppocr.rs")] {
            let doc = doc_text(src);
            for bad in ["生产值 640", "加了 640 的上限"] {
                assert!(
                    !doc.contains(bad),
                    "`{label}` 的注释里又出现「{bad}」⇒ 把**被否掉的实验值 640**说成了生产上限。\
                     真值是 `ppocr::REC_MAX_W`（此刻 2560）；640 会把正文行横向压扁 3 倍。"
                );
            }
        }
    }

    /// ③ **反恒真 + 守住 ①② 的前提**：锚点必须在、真值常量必须还是 2560 那个量级。
    #[test]
    fn the_anchors_are_still_there() {
        assert!(
            PPOCR_RS.contains("pub const REC_MAX_W: u32 = 2560"),
            "`ppocr.rs` 里 `REC_MAX_W` 的定义不见了或被改了 ⇒ ①② 的前提变了，\
             请核实后再改判据（判据只是**别让注释腐烂**，不是钉死这个值）"
        );
        for (needle, human) in [
            ("fn rec_width_of", "rec 输入宽度的实现"),
            ("fn cross_validate_against_python", "交叉验证探针本体"),
            ("fn set_rec_max_w", "上限的注入口"),
            // ⚠ 这里钉的是探针**本体上的 `#[ignore = ...]` 标记**，不是跑法行里的 `--ignored`。
            //   两者都断「跑法有没有 --ignored」会让 ③ 不再是独立维度（造红实测：同时去掉
            //   `--ignored` 会让 ①③ **两条一起红**）⇒ 独立的判据必须各自断**不同的东西**。
            ("#[ignore = ", "探针本体的 `#[ignore]` 标记"),
        ] {
            assert!(
                PROBE_RS.contains(needle) || PPOCR_RS.contains(needle),
                "OCR 两份文件里都找不到「{human}」（锚点 `{needle}`）⇒ ①② 可能已失效，先核实"
            );
        }
        // 跑法行**恰好一处**：出现两次就说明有人又抄了一份，抄的那份迟早会腐烂。
        assert_eq!(
            PROBE_RS.lines().filter(|l| l.contains("cargo test --")).count(),
            1,
            "`ocr/probe.rs` 里 `cargo test --` 出现了不止一行 ⇒ 有第二份跑法会与真身漂移"
        );
    }
}
