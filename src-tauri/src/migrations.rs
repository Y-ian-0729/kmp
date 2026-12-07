// KMP V2 版本化建表（T01 · 设计文档 Part A §3.1）
// user_version 驱动：v1 实为 **6 条 CREATE TABLE**（path/knowledge/context_block/selection/
// graph_edge/meta）+ 1 条 FTS5 虚表 —— 原写"7 张业务表"把 meta 重复计数，且与同文件
// 下方的"V1 的 6 张表与 4 个索引"自相矛盾（2026-09-22 更正）。
// 截至 V9，业务表共 12 张 + FTS 内部表；**不要写死数量**，以断言/`table_names()` 为准。
// V3（阶段 F/H）：记忆体系元数据 + 显式关系正式化 + 向量库 + 对话持久化。
// V9（2026-09-23，master 拍板 Q1=B）：**中心节点图谱** —— graph_topic / graph_topic_member
//   两表 + 1 索引。为什么是独立表而不是给 `knowledge` 加列：主题（"我要学的领域"）与卡
//   （"我学过的东西"）是两种东西，混表会让 graph_get / learn_due / recall_db / export /
//   writeback / FTS 每个读者都要补过滤条件 —— 漏一处就是幽灵节点。
// V10（最终方案批 B · P0-1a）：**去重指纹物化到 `knowledge`** —— l1_hash / norm_hash 两列
//   + 两个单列索引（`idx_knowledge_l1` / `idx_knowledge_norm`）。原因：去重判据原先只在
//   写卡线程的内存登记表里，而落库更早 ⇒ 同内容圈两次 = DB 两行 + Vault 一个文件
//   （实测 793 vs 512，差 281），「事实源 = 本 Vault」不成立。

use rusqlite::{Connection, Result};

pub const SCHEMA_VERSION: i64 = 21; // V15 = knowledge.keywords · V16 = knowledge.domains · V17 = 学科换成 ISCED 29 类 · V18 = domain_tree（学科名词树）+ knowledge.tree_node_id · V19 = keyword_embed（关键词向量）· V20 = 学习区正文全文搜索（study_search_doc / study_page_text / study_page_fts）· V21 = i18n P0-B1：清空全文索引以按新分词（日/韩/泰）重建

/// v2：selection 增加 auto_expanded（自动扩展标记，落库可解释）。
const MIGRATION_V2: &[&str] =
    &["ALTER TABLE selection ADD COLUMN auto_expanded INTEGER NOT NULL DEFAULT 0"];

/// v3（阶段 F/H，幂等批次）：
/// - knowledge：kind_tags（多标签）/ mastery（三态）/ confidence（claim 置信度）
/// - graph_edge：polarity（论证正反）/ actor（留痕）/ note（原因）/ status（confirmed|suggested）/ created_at
/// - unit_embed：bge-m3 向量入库存量（聚类/相似链接用，拍板）
/// - conversation_session / conversation_msg：对话持久化（阶段 H 用，随 V3 一次建全）
const MIGRATION_V3: &[&str] = &[
    "ALTER TABLE knowledge ADD COLUMN kind_tags TEXT NOT NULL DEFAULT ''",
    "ALTER TABLE knowledge ADD COLUMN mastery TEXT NOT NULL DEFAULT 'new'",
    "ALTER TABLE knowledge ADD COLUMN confidence REAL",
    "ALTER TABLE graph_edge ADD COLUMN polarity TEXT DEFAULT ''",
    "ALTER TABLE graph_edge ADD COLUMN actor TEXT DEFAULT 'manual'",
    "ALTER TABLE graph_edge ADD COLUMN note TEXT DEFAULT ''",
    "ALTER TABLE graph_edge ADD COLUMN status TEXT DEFAULT 'confirmed'",
    "ALTER TABLE graph_edge ADD COLUMN created_at INTEGER NOT NULL DEFAULT (strftime('%s','now'))",
    "CREATE TABLE IF NOT EXISTS unit_embed (
        code TEXT PRIMARY KEY,
        model TEXT NOT NULL,
        vec BLOB NOT NULL,
        dim INTEGER NOT NULL,
        updated_at INTEGER NOT NULL DEFAULT (strftime('%s','now'))
    )",
    "CREATE TABLE IF NOT EXISTS conversation_session (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        root_knowledge_id INTEGER NOT NULL REFERENCES knowledge(id) ON DELETE CASCADE,
        started_at INTEGER NOT NULL DEFAULT (strftime('%s','now')),
        last_msg_at INTEGER NOT NULL DEFAULT (strftime('%s','now'))
    )",
    "CREATE INDEX IF NOT EXISTS idx_session_root ON conversation_session(root_knowledge_id)",
    "CREATE INDEX IF NOT EXISTS idx_session_last ON conversation_session(last_msg_at DESC)",
    "CREATE TABLE IF NOT EXISTS conversation_msg (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        session_id INTEGER NOT NULL REFERENCES conversation_session(id) ON DELETE CASCADE,
        role TEXT NOT NULL,
        content TEXT NOT NULL,
        ref_knowledge_id INTEGER REFERENCES knowledge(id) ON DELETE SET NULL,
        suggestions TEXT NOT NULL DEFAULT '',
        created_at INTEGER NOT NULL DEFAULT (strftime('%s','now'))
    )",
    "CREATE INDEX IF NOT EXISTS idx_msg_session ON conversation_msg(session_id, created_at ASC)",
];

const MIGRATION_V1: &[&str] = &[
    // path：来源路径登记（path_no 全局递增 4hex；answer_seq 每 path 独立计数）
    "CREATE TABLE IF NOT EXISTS path (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        path_no TEXT NOT NULL UNIQUE,
        path_key TEXT NOT NULL UNIQUE,
        kind TEXT NOT NULL DEFAULT 'unknown',
        label TEXT,
        answer_seq INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL DEFAULT (strftime('%s','now'))
    )",
    // knowledge：知识主表（code = path4 + answer4 + level2×n）
    "CREATE TABLE IF NOT EXISTS knowledge (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        code TEXT NOT NULL UNIQUE,
        path_id INTEGER NOT NULL REFERENCES path(id) ON DELETE CASCADE,
        parent_id INTEGER REFERENCES knowledge(id) ON DELETE CASCADE,
        depth INTEGER NOT NULL DEFAULT 0,
        level_seq TEXT,
        title TEXT NOT NULL DEFAULT '',
        summary TEXT NOT NULL DEFAULT '',
        body_md TEXT NOT NULL DEFAULT '',
        got INTEGER NOT NULL DEFAULT 0,
        starred INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL DEFAULT (strftime('%s','now')),
        updated_at INTEGER NOT NULL DEFAULT (strftime('%s','now'))
    )",
    // context_block：圈选上下文（1 知识 ↔ 1 上下文）
    "CREATE TABLE IF NOT EXISTS context_block (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        knowledge_id INTEGER NOT NULL UNIQUE REFERENCES knowledge(id) ON DELETE CASCADE,
        source_type TEXT NOT NULL DEFAULT 'unknown',
        app_name TEXT,
        process TEXT,
        window_title TEXT,
        site_name TEXT,
        url TEXT,
        project_name TEXT,
        project_desc TEXT,
        location TEXT,
        surrounding_text TEXT NOT NULL DEFAULT '',
        ctx_before TEXT,
        ctx_after TEXT,
        captured_at INTEGER NOT NULL DEFAULT (strftime('%s','now'))
    )",
    // selection：选区几何/截图
    "CREATE TABLE IF NOT EXISTS selection (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        knowledge_id INTEGER NOT NULL REFERENCES knowledge(id) ON DELETE CASCADE,
        lasso_points TEXT,
        bbox TEXT,
        scroll_offset INTEGER NOT NULL DEFAULT 0,
        screenshot BLOB
    )",
    // graph_edge：知识图谱边
    "CREATE TABLE IF NOT EXISTS graph_edge (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        src_id INTEGER NOT NULL REFERENCES knowledge(id) ON DELETE CASCADE,
        dst_id INTEGER NOT NULL REFERENCES knowledge(id) ON DELETE CASCADE,
        rel_type TEXT NOT NULL DEFAULT 'related',
        weight REAL NOT NULL DEFAULT 1.0,
        origin TEXT NOT NULL DEFAULT 'hierarchy',
        UNIQUE (src_id, dst_id, rel_type)
    )",
    // meta：schema_version / next_path_no
    "CREATE TABLE IF NOT EXISTS meta (
        key TEXT PRIMARY KEY,
        value TEXT
    )",
    // 索引
    "CREATE INDEX IF NOT EXISTS idx_knowledge_path ON knowledge(path_id)",
    "CREATE INDEX IF NOT EXISTS idx_knowledge_parent ON knowledge(parent_id)",
    "CREATE INDEX IF NOT EXISTS idx_knowledge_created ON knowledge(created_at)",
    "CREATE INDEX IF NOT EXISTS idx_graph_src_dst ON graph_edge(src_id, dst_id)",
    // FTS5 虚表（联想搜索 P2 留口，本轮只建表不接 UI）
    "CREATE VIRTUAL TABLE IF NOT EXISTS knowledge_fts USING fts5(title, summary, body_md, content='knowledge', content_rowid='id')",
];

const MIGRATION_V6: &[&str] = &[
    // ① 重建虚表：V1 建表时用的是 **默认 unicode61 分词器**，它把一整段连续中文当作
    //    单个 token（"每个值同一时刻只有一个所有者" 是一个词），于是检索「所有权」这类
    //    子串永远命中不了 —— 对中文知识库等于不可用。改用 trigram 分词器（SQLite ≥3.34，
    //    bundled 版本满足）后可做中文子串匹配。
    //    knowledge_fts 是 content='knowledge' 的派生索引，可安全 DROP 重建。
    "DROP TABLE IF EXISTS knowledge_fts",
    "CREATE VIRTUAL TABLE knowledge_fts USING fts5(
        title, summary, body_md,
        content='knowledge', content_rowid='id',
        tokenize='trigram'
    )",
    // ② 同步触发器：external-content FTS5 虚表**必须**靠触发器把 knowledge 的增删改
    //    同步过去，否则 MATCH 永远查不到任何行（V1 只建表没建触发器 → 自 V1 起一直是空壳）。
    "CREATE TRIGGER IF NOT EXISTS knowledge_fts_ai AFTER INSERT ON knowledge BEGIN
        INSERT INTO knowledge_fts(rowid, title, summary, body_md)
        VALUES (new.id, new.title, new.summary, new.body_md);
    END",
    "CREATE TRIGGER IF NOT EXISTS knowledge_fts_ad AFTER DELETE ON knowledge BEGIN
        INSERT INTO knowledge_fts(knowledge_fts, rowid, title, summary, body_md)
        VALUES ('delete', old.id, old.title, old.summary, old.body_md);
    END",
    "CREATE TRIGGER IF NOT EXISTS knowledge_fts_au AFTER UPDATE ON knowledge BEGIN
        INSERT INTO knowledge_fts(knowledge_fts, rowid, title, summary, body_md)
        VALUES ('delete', old.id, old.title, old.summary, old.body_md);
        INSERT INTO knowledge_fts(rowid, title, summary, body_md)
        VALUES (new.id, new.title, new.summary, new.body_md);
    END",
];

/// v7（P1-3）：`knowledge.title` 索引。
///
/// 理由：`graph::insert_ai_relation` 按 `WHERE title=?1 AND id > ?2` 匹配目标卡
/// （每轮追问最多 5 次），而 `knowledge` 此前只有 path_id / parent_id / created_at 三个索引
/// —— 该查询是**全表扫描**，耗时随库增长线性恶化，且它发生在写卡/落库线程上。
/// `title` 上有 UNIQUE 约束的卡不需要该索引（重建时已校验），普通卡则需要。
const MIGRATION_V7: &[&str] =
    &["CREATE INDEX IF NOT EXISTS idx_knowledge_title ON knowledge(title)"];

/// V8（ B-1）：`knowledge` 表补 FSRS 状态列。
///
/// **为什么需要**：`learn.rs::review_inner` 的 ② 分支（无 Vault 卡、只有 SQLite 行，
/// 例如追问产生的卡）此前用**硬编码初值** `stability=1.0, difficulty=5.0` 调 `next_state`
/// ⇒ 每次复习都从"全新卡"起步 ⇒ **间隔永不增长** ⇒ 这类卡的间隔重复实际失效。
/// 有了这两列，② 分支可读到上次的状态，与 ① 分支（走 `rate_card_inner`）真正同口径。
///
/// 这两列是 **FSRS 结果的物化镜像**（与 `due`/`review_interval` 同一语义）：
/// 真相源仍是 Vault frontmatter，此处仅供 SQLite-only 卡与索引查询使用。
/// ⚠ 仅供文档/自检引用：`migrate()` 里**不直接循环本常量**，而是逐列先查
/// `pragma_table_info` 再决定是否 `ALTER`（见该处说明）—— 因为 `ADD COLUMN` 非幂等。
const MIGRATION_V8: &[&str] = &[
    "ALTER TABLE knowledge ADD COLUMN stability REAL",
    "ALTER TABLE knowledge ADD COLUMN difficulty REAL",
];

/// V9（2026-09-23）：中心节点图谱的两张表 + 1 索引。
///
/// **纯增量、天然幂等**（全部 `IF NOT EXISTS`），因此不需要像 V8 那样逐列探测。
///
/// - `graph_topic`：用户显式创建的概念（图谱中心节点）。**不是 `knowledge` 行** ——
///   所以不占 `path_no` 编号段（`code` 用 `T` 前缀），也不参与任何既有卡查询。
/// - `graph_topic_member`：主题 ↔ 卡的成员关系。复合主键 `(topic_id, knowledge_id)`
///   使「一张卡同属多个主题」成立 —— 这正是**不能复用 `graph_edge`** 的原因：
///   它外键指向 `knowledge(id)`（主题塞不进去），且有 `UNIQUE(src_id,dst_id,rel_type)`。
/// - `origin` 取值 `ai | manual` 是**重跑幂等的依据**：重跑只删 `ai`，保留用户手工加的。
///
/// ⚠ 时间列一律**毫秒**（与 `knowledge.created_at` 同口径），不得回退成 `strftime('%s','now')`。
const MIGRATION_V9: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS graph_topic (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        code TEXT NOT NULL UNIQUE,
        title TEXT NOT NULL,
        aliases TEXT NOT NULL DEFAULT '',
        summary TEXT NOT NULL DEFAULT '',
        status TEXT NOT NULL DEFAULT 'draft',
        model TEXT NOT NULL DEFAULT '',
        gen_at INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL DEFAULT 0,
        -- AI 产出的三个附加载荷（JSON 文本）。⚠ 它们**必须**在本表里：
        -- 落库与读取（graph_topic::store_members_inner / topic_get_inner）都按列名访问，
        -- 少一列就是运行期 `no such column`（单测已覆盖，见 migration_v9_... 的列级断言）。
        groups_json TEXT NOT NULL DEFAULT '[]',
        missing_json TEXT NOT NULL DEFAULT '[]',
        next_json TEXT NOT NULL DEFAULT '[]'
    )",
    "CREATE TABLE IF NOT EXISTS graph_topic_member (
        topic_id INTEGER NOT NULL REFERENCES graph_topic(id) ON DELETE CASCADE,
        knowledge_id INTEGER NOT NULL REFERENCES knowledge(id) ON DELETE CASCADE,
        role TEXT NOT NULL DEFAULT 'related',
        rel_type TEXT NOT NULL DEFAULT 'related',
        reason TEXT NOT NULL DEFAULT '',
        weight REAL NOT NULL DEFAULT 1.0,
        origin TEXT NOT NULL DEFAULT 'ai',
        created_at INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (topic_id, knowledge_id)
    )",
    "CREATE INDEX IF NOT EXISTS ix_topic_member_kn ON graph_topic_member(knowledge_id)",
];

/// 迁移到最新版本。
///
/// P0-C 修复（改动前的问题）：
/// - 逐条 `execute_batch` **独立提交**且 `user_version` 最后才写 → 进程在迁移中途被杀会留下
///   「部分表已建、版本号未推进」的库；下次启动重跑 V1 在 `CREATE TABLE path` 处报
///   `table already exists`，而调用方只记日志 → **数据库永久不可用且无自愈路径**。
///   现在整体包事务，半完成状态不可能存在。
/// - V1 的 6 张表与 4 个索引补 `IF NOT EXISTS`，即使版本号与结构因外部原因不一致，
///   重跑也不再直接报错。
/// 残留（本指令范围外）：V2~V5 的 `ALTER TABLE ADD COLUMN` 本身非幂等，仍靠版本号兜底；
/// 但因有事务，失败即整体回滚，不会留下「改了一半」的列。
pub fn migrate(conn: &Connection) -> Result<()> {
    let cur: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if cur >= SCHEMA_VERSION {
        return Ok(());
    }
    // P0-C：整体包进一个事务。SQLite 的 DDL 与 PRAGMA user_version（存于库头）
    // 均在事务内生效并随回滚撤销，因此「半迁移」状态不可能存在。
    let tx = conn.unchecked_transaction()?;

    if cur < 1 {
        for sql in MIGRATION_V1 {
            tx.execute_batch(sql)?;
        }
        tx.pragma_update(None, "user_version", 1)?;
        // meta 初始行
        tx.execute_batch(
            "INSERT OR IGNORE INTO meta(key,value) VALUES ('schema_version','1');
             INSERT OR IGNORE INTO meta(key,value) VALUES ('next_path_no','0');",
        )?;
    }
    if cur < 2 {
        for sql in MIGRATION_V2 {
            tx.execute_batch(sql)?;
        }
        tx.pragma_update(None, "user_version", 2)?;
    }
    if cur < 3 {
        for sql in MIGRATION_V3 {
            tx.execute_batch(sql)?;
        }
        tx.pragma_update(None, "user_version", 3)?;
        // 阶段 F：存量卡废弃基线 —— 记录迁移时刻最大 knowledge.id 为 baseline；
        // 之后 graph/learn/export 均过滤 id <= baseline 的旧卡（新体系从新卡开始，不物理删除）。
        tx.execute_batch(
            "INSERT INTO meta(key,value)
             SELECT 'baseline_knowledge_id', COALESCE(MAX(id), 0) FROM knowledge
             WHERE NOT EXISTS (SELECT 1 FROM meta WHERE key='baseline_knowledge_id');",
        )?;
        // 回填：既有 got=1 视为 mastered（拍板 #7 兼容演进），新列均有默认值，旧行不悬空。
        tx.execute_batch("UPDATE knowledge SET mastery='mastered' WHERE got=1 AND mastery='new';")?;
    }
    if cur < 4 {
        // V4（P1-F，P0/P1 批次 1）：运行事件表（可观测底座 · evt.rs 消费）
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS runtime_event(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts INTEGER NOT NULL,
                stage TEXT NOT NULL DEFAULT '',
                event_type TEXT NOT NULL DEFAULT '',
                ok INTEGER NOT NULL DEFAULT 1,
                ms INTEGER NOT NULL DEFAULT 0,
                detail TEXT NOT NULL DEFAULT ''
            );
            CREATE INDEX IF NOT EXISTS idx_runtime_event_ts ON runtime_event(ts DESC);",
        )?;
        tx.pragma_update(None, "user_version", 4)?;
    }
    if cur < 5 {
        // V5（批次2 P0-2）：SM-2 间隔复习字段。due=0 意为从未排期（新卡随时可学）；
        // review_interval 为上次复习后的间隔（天）。
        tx.execute_batch(
            "ALTER TABLE knowledge ADD COLUMN due INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE knowledge ADD COLUMN review_interval INTEGER NOT NULL DEFAULT 0;",
        )?;
        tx.pragma_update(None, "user_version", 5)?;
    }
    if cur < 6 {
 // V6：接线 knowledge_fts —— 补 3 个同步触发器 + 存量回填。
        // 回填用 FTS5 的 'rebuild' 指令（external-content 表的官方重建方式），
        // 幂等且只读 knowledge 原表。
        for sql in MIGRATION_V6 {
            tx.execute_batch(sql)?;
        }
        tx.execute_batch("INSERT INTO knowledge_fts(knowledge_fts) VALUES('rebuild');")?;
        tx.pragma_update(None, "user_version", 6)?;
    }
    if cur < 7 {
 // V7（P1-3）：AI 关系按标题匹配目标卡的索引（原为全表扫）。
        for sql in MIGRATION_V7 {
            tx.execute_batch(sql)?;
        }
        tx.pragma_update(None, "user_version", 7)?;
    }
    if cur < 8 {
        // ⚠ `ALTER TABLE ADD COLUMN` 在 SQLite 里**没有 IF NOT EXISTS** ⇒ MIGRATION_V8
        // 自带非幂等。而「版本号退回后再重跑迁移」是真实存在的场景
        // （测试 `v7_upgrades_existing_v6_db_without_touching_data` 就是这么做的，
        //  2026-09-22 加 V8 时立刻被它抓到 column already exists）。
        // 故此处**不靠版本号兜底**，直接用 `pragma_table_info` 判列是否存在 —— 真幂等。
        for (col, ddl) in [
            (
                "stability",
                "ALTER TABLE knowledge ADD COLUMN stability REAL",
            ),
            (
                "difficulty",
                "ALTER TABLE knowledge ADD COLUMN difficulty REAL",
            ),
        ] {
            let n: i64 = tx.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('knowledge') WHERE name = ?1",
                [col],
                |r| r.get(0),
            )?;
            if n == 0 {
                tx.execute_batch(ddl)?;
            }
        }
        tx.pragma_update(None, "user_version", 8)?;
    }
    if cur < 9 {
        // V9（2026-09-23）：中心节点图谱。全部 `IF NOT EXISTS` ⇒ 真幂等，
        // 版本号退回后重跑也不会报错（不像 V8 的 ADD COLUMN）。
        for sql in MIGRATION_V9 {
            tx.execute_batch(sql)?;
        }
        tx.pragma_update(None, "user_version", 9)?;
    }
    if cur < 10 {
        // V10（最终方案批 B · P0-1a）：去重指纹两列 + 两个单列索引。
        //
        // ⚠ `ALTER TABLE ADD COLUMN` 在 SQLite 里**没有 IF NOT EXISTS**，而「版本号退回后
        //    重跑迁移」是真实场景（`v7_upgrades_existing_v6_db_without_touching_data` 就是
        //    这么做的）⇒ 与 V8 同款：先用 `pragma_table_info` 探列，再决定是否 ALTER。
        for (col, ddl) in [
            ("l1_hash", "ALTER TABLE knowledge ADD COLUMN l1_hash TEXT"),
            (
                "norm_hash",
                "ALTER TABLE knowledge ADD COLUMN norm_hash TEXT",
            ),
        ] {
            let n: i64 = tx.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('knowledge') WHERE name = ?1",
                [col],
                |r| r.get(0),
            )?;
            if n == 0 {
                tx.execute_batch(ddl)?;
            }
        }
        // 索引必须**两个单列**：查询是 `l1_hash = ?1 OR norm_hash = ?2`，
        // 只有单列索引才能走 index-or-optimization；复合索引对 OR 无效。
        tx.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_knowledge_l1 ON knowledge(l1_hash);
             CREATE INDEX IF NOT EXISTS idx_knowledge_norm ON knowledge(norm_hash);",
        )?;
        tx.pragma_update(None, "user_version", 10)?;
    }
    if cur < 11 {
        // V11（第 19 轮 · Q1-B）：`graph_topic.keywords` —— **本次检索实际用过**的关键词（JSON）。
        //
        // 为什么必须落库、而不是只写一行日志（三条，缺一条都不该加列）：
        //   ① 失败态下 UI 要能告诉用户「我拿这些词搜过、一张都没搜到」。
        //      这是 §N.17.3「界面上写的功能在后端不存在」那个死局的反面 ——
        //      **界面上写出来的东西必须有数据支撑**；
        //   ② AI 扩词是**外部依赖**（模型/网络），事后核对「这轮搜不到到底怪词还是怪库」
        //      必须有可读的事实，不能靠翻日志（本项目已有「只看日志漏看 DB 状态」的教训）；
        //   ③ 有读取方：`TopicSummary.keywords` → `Graph.ts` 的舞台副标题。
        //      只写不读的字段等于没做（§14 审计纪律）。
        //
        // ⚠ 与 V10 同款：`ALTER TABLE ADD COLUMN` 在 SQLite 里**没有 IF NOT EXISTS**，
        //    而「版本号退回后重跑迁移」是真实场景 ⇒ 先探列再 ALTER。
        let n: i64 = tx.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('graph_topic') WHERE name = 'keywords'",
            [],
            |r| r.get(0),
        )?;
        if n == 0 {
            tx.execute_batch(
                "ALTER TABLE graph_topic ADD COLUMN keywords TEXT NOT NULL DEFAULT ''",
            )?;
        }
        tx.pragma_update(None, "user_version", 11)?;
    }
    if cur < 12 {
        // V12（第 24 轮 · 批4④）：`selection.screenshot_path` —— 圈选截图的**磁盘路径**。
        //
        // 为什么加：同一张图原本存两份（`captures/*.png` + `selection.screenshot` BLOB），
        // 实测 76.3 MB + 75.5 MB。新行改为**只存路径** ⇒ 复制的那一份不再增长。
        // 读侧统一「路径优先、BLOB 回落」⇒ **存量 790 行不需要回填**（也就不需要一次性重写大表）。
        //
        // ⚠ 与 V8/V10/V11 同款：SQLite 的 `ALTER TABLE ADD COLUMN` **没有 IF NOT EXISTS**，
        //    而「版本号退回后重跑迁移」是真实场景 ⇒ 先 `pragma_table_info` 探列再 ALTER。
        let n: i64 = tx.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('selection') WHERE name = 'screenshot_path'",
            [],
            |r| r.get(0),
        )?;
        if n == 0 {
            tx.execute_batch(
                "ALTER TABLE selection ADD COLUMN screenshot_path TEXT NOT NULL DEFAULT ''",
            )?;
        }
        tx.pragma_update(None, "user_version", 12)?;
    }
    if cur < 13 {
        // V13（批5 · 公式渲染）：图片公式转 LaTeX 的**永久缓存**。
        //
        // 为什么必须落库而不是只放内存（三条，缺一条都不该建表）：
        //   ① 判据 S5-4 是「同一张图**第二次**点击 → 模型调用增量 = 0」，
        //      而"第二次"往往发生在**下次启动**之后（用户今天点一次、明天再点一次）；
        //      内存缓存一重启就空，判据在真实使用下会退化。
        //   ② 键是 `sha1(图片字节)`（内容寻址）⇒ 同一张公式图换一篇文档仍然命中，
        //      这正是"跨文档复用"的实现基础。
        //   ③ 有读取方：`study::formula::to_latex` 每次转换都先查本表。
        //      只写不读的字段等于没做（§14 审计纪律）。
        //
        // `source` 只作可解释线索（哪份文档先转的），**不参与键** ——
        // 掺进键就会让"同一张图在另一篇文档里"命中不到，直接推翻 ②。
        //
        // ⚠ 全部 `IF NOT EXISTS` ⇒ 真幂等，版本号退回后重跑不报错（同 V9/V6 的做法）。
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS formula_latex_cache (
                key TEXT PRIMARY KEY,
                latex TEXT NOT NULL DEFAULT '',
                source TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL DEFAULT 0
            );",
        )?;
        tx.pragma_update(None, "user_version", 13)?;
    }
    if cur < 14 {
        // V14（圈选改造 B6）：`knowledge.image_hash` —— **图片-only 卡**的去重键。
        //
        // 为什么需要：本地认字可以关掉（`local_ocr_enabled` 默认关）。关掉且没有选中文本时，
        // 卡片的 evidence 是空串，而 `dedup::decide` 对空证据按契约直接返回 New
        // ⇒ 同一块图重复圈会出多张卡（去重失效的表现是"卡库重新长大"，不是报错）。
        // 图片指纹**不含 verdict**：同一张图的两次回答措辞必然不同，掺进去等于没有去重。
        //
        // ⚠ 与 V8/V10 同款：`ALTER TABLE ADD COLUMN` 没有 IF NOT EXISTS，
        //    而「版本号退回后重跑迁移」是真实场景 ⇒ 先探列再 ALTER。
        let n: i64 = tx.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('knowledge') WHERE name = 'image_hash'",
            [],
            |r| r.get(0),
        )?;
        if n == 0 {
            tx.execute_batch("ALTER TABLE knowledge ADD COLUMN image_hash TEXT")?;
        }
        tx.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_knowledge_image ON knowledge(image_hash)",
        )?;
        tx.pragma_update(None, "user_version", 14)?;
    }
    if cur < 15 {
        // V15（2026-10-21 · 知识图谱）：`knowledge.keywords` —— 卡片的**概念关键词**。
        //
        // 存什么：JSON 数组文本，如 `["CPU","GPU","计算机"]`。空 = 这张卡没有关键词。
        //
        // 为什么单独一列（而不是塞进 `kind_tags`）：
        //   `kind_tags` 的闭集是 question/answer/concept/claim/evidence/card（后端校验），
        //   存的是**卡的种类**，不是**内容里的概念**。两者语义不同，混用会让"这张卡讲什么"
        //   和"这张卡是什么类型"互相污染。
        //
        // 为什么是 JSON 文本而不是逗号分隔：
        //   概念里可能出现英文逗号（`TCP, UDP`），逗号分隔会被切错。JSON 数组无歧义。
        //
        // ⚠ `DEFAULT ''` 是**刻意的**：knowledge 有 5 处 INSERT（knowledge / dedup /
        //   graph_topic / code / rebuild），带默认值 ⇒ 只有写新卡的主路径需要显式写，
        //   其余 4 处用默认值即可。改动面从 5 处降到 1 处，且重建路径不会丢字段。
        // ⚠ 与 V8/V10/V14 同款：`ALTER TABLE ADD COLUMN` 没有 IF NOT EXISTS，
        //   而「版本号退回后重跑迁移」是真实场景 ⇒ 先探列再 ALTER。
        let n: i64 = tx.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('knowledge') WHERE name = 'keywords'",
            [],
            |r| r.get(0),
        )?;
        if n == 0 {
            tx.execute_batch("ALTER TABLE knowledge ADD COLUMN keywords TEXT NOT NULL DEFAULT ''")?;
        }
        tx.pragma_update(None, "user_version", 15)?;
    }
    if cur < 16 {
        // V16（2026-10-21 · 知识图谱地基）：`knowledge.domains` —— 卡片的**学科代号**。
        //
        // 存什么：JSON 数组文本，如 `["0812"]` 或 `["0805","0702"]`。
        //   一张卡有多个概念词时，每个词都可能带一个学科 ⇒ 这里存**去重后的代号集合**。
        //   空 = 这张卡没有学科标注（模型没给 / 用户手动卡）。
        //
        // 为什么单独一列而不是塞进 `keywords`：
        //   关键词（大语言模型/离子键）和人读的学科名（计算机科学与技术）语义不同，
        //   混在一个数组里，图谱建边时得靠"长得像不像 4 位数字"来猜 —— 会猜错。
        //
        // 为什么存**代号**而不是学科名：
        //   ① 名字能改（国标换版），代号稳定；② 显示名统一查
        //   `kmp_judge::domains::ISCED_FIELDS` 内嵌常量，不用同步一份字符串；
        //   ③ master 明天要做多端同步，代号比一长串中文短且不会因编码出错。
        //
        // ⚠ `DEFAULT ''` 与 V15 同理：knowledge 有 5 处 INSERT，带默认值 ⇒
        //   只有写新卡的主路径需要显式写，其余 4 处（dedup / graph_topic / code /
        //   rebuild）用默认值即可，重建路径也不会丢字段。
        // ⚠ 与 V8/V10/V14/V15 同款：`ALTER TABLE ADD COLUMN` 没有 IF NOT EXISTS，
        //   而「版本号退回后重跑迁移」是真实场景 ⇒ 先探列再 ALTER。
        let n: i64 = tx.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('knowledge') WHERE name = 'domains'",
            [],
            |r| r.get(0),
        )?;
        if n == 0 {
            tx.execute_batch("ALTER TABLE knowledge ADD COLUMN domains TEXT NOT NULL DEFAULT ''")?;
        }
        tx.pragma_update(None, "user_version", 16)?;
    }
    if cur < 17 {
        // V17（2026-10-21 · 学科体系换血）：`knowledge.domains` 里的旧代号 → ISCED 29 类。
        //
        // 为什么必须做这一步：V16 存的是「中国一级学科」的 4 位代号（0812 计算机 /
        //   0805 材料），而 master 拍板（m03097）把整套体系换成 ISCED-F 2013 的
        //   3 位窄域（061 / 071 / 053 …）。旧代号在新白名单里一个都不合法，
        //   不做翻译的话，历史上所有卡片的学科会同时失灵 —— 图谱一根谱系线都没有。
        //
        // 翻成什么：`kmp_judge::domains::migrate_legacy_code` 一张 117 项映射表
        //   （每项都有语义依据，见 judge/src/domains.rs 的 LEGACY_TO_ISCED）。
        //
 // 为什么只留一个：新规则下一张卡**只挂一个谱系**（
        //   「只挂一个（票数最多的）」）。旧值可能有两个（`["0805","0702"]`），
        //   这里按**原顺序取第一个能翻译成功的** —— 顺序就是当初模型给词的顺序。
        //
        // 为什么幂等：`migrate_legacy_code` 对新代号原样返回。所以这条迁移
        //   即使被重跑（版本号退回是很常见的修复手段）也不会越跑越歪。
        //
        // 为什么翻不了就清空：宁可这张卡"暂时没谱系"，也不能给它安一个
        //   猜出来的类别 —— 那是编造（全局规则第一条）。
        let rows: Vec<(i64, String)> = {
            let mut stmt = tx.prepare(
                "SELECT id, COALESCE(domains,'') FROM knowledge WHERE COALESCE(domains,'') <> ''",
            )?;
            let it = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            it.collect::<Result<Vec<_>, _>>()?
        };
        let mut changed = 0usize;
        let mut dropped = 0usize;
        let mut scanned = 0usize;
        for (id, raw) in rows {
            scanned += 1;
            let old: Vec<String> = match serde_json::from_str::<Vec<String>>(&raw) {
                Ok(v) => v,
                // 坏 JSON（历史手工改坏了）：清空，别让后面解析一直炸
                Err(_) => {
                    tx.execute("UPDATE knowledge SET domains='[]' WHERE id=?1", [id])?;
                    dropped += 1;
                    continue;
                }
            };
            let mapped: Option<&'static str> = old
                .iter()
                .filter_map(|c| kmp_judge::domains::migrate_legacy_code(c.trim()))
                .next();
            let new_raw = match mapped {
                Some(c) => format!("[\"{}\"]", c),
                None => "[]".to_string(),
            };
            if new_raw != raw {
                tx.execute(
                    "UPDATE knowledge SET domains=?1 WHERE id=?2",
                    rusqlite::params![new_raw, id],
                )?;
                changed += 1;
                if mapped.is_none() {
                    dropped += 1;
                }
            }
        }
        crate::log(&format!(
            "[MIGRATE] V17 学科代号翻译完成 扫描={} 改写={} 归未分类={}",
            scanned, changed, dropped
        ));
        tx.pragma_update(None, "user_version", 17)?;
    }
    if cur < 18 {
 // V18（2026-11-11 · ）：**学科名词树**。
        //
        // 解决什么问题：图谱此前只有 3 层 —— 学科（ISCED 29 类）→ 卡片 → 追问卡。
        //   depth=0 的卡一律被 `graph.rs` 合成挂到学科节点下（`eff_parent`），
        //   于是所有卡挤在同一层，"联系牵强"。master 要的是以学科为根、往下长
        //   真实专业名词的**多层级树**，卡片住进某个名词格，深度自然拉开。
        //
        // 为什么是一张独立表而不是 knowledge 的列：
        //   树是**产品自带的骨架内容**（`resources/domain-tree.json`，随安装包出货），
        //   与"用户圈出来的卡片"完全两回事。混进 knowledge 会让"清空卡片"顺手毁掉骨架。
        //
        // 为什么唯一键是 `(domain, path)` 而不是 `parent_id`：
        //   SQLite 里 NULL 永远不等于 NULL，根节点的 `parent_id` 为 NULL 会让
        //   `UNIQUE(parent_id, name)` 完全失效（同一个学科根能插无数次）。
        //   存完整路径既绕开这个坑，又让"查某节点整条枝"变成一条 `path LIKE`。
        //
        // 为什么 `knowledge.tree_node_id` 不设外键：
        //   树被重灌（换版本）时要能连根拔掉重建，而卡片绝不能跟着被删。
        //   0 = 待落位，-1 = 不参与（动作类追问卡，如"帮我生成一个生活类比"）。
        //
        // ⚠ 与 V8/V10/V14/V15/V16 同款：`ALTER TABLE ADD COLUMN` 没有 IF NOT EXISTS，
        //    而「版本号退回后重跑迁移」是真实场景 ⇒ 先探列再 ALTER。
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS domain_tree(
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                domain      TEXT NOT NULL,
                parent_id   INTEGER,
                name        TEXT NOT NULL,
                depth       INTEGER NOT NULL,
                path        TEXT NOT NULL,
                source      TEXT NOT NULL DEFAULT 'bundle',
                created_at  INTEGER NOT NULL DEFAULT (strftime('%s','now'))
            );",
        )?;
        tx.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS ux_domain_tree_path ON domain_tree(domain, path);",
        )?;
        tx.execute_batch(
            "CREATE INDEX IF NOT EXISTS ix_domain_tree_parent ON domain_tree(parent_id);",
        )?;
        let n: i64 = tx.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('knowledge') WHERE name = 'tree_node_id'",
            [],
            |r| r.get(0),
        )?;
        if n == 0 {
            tx.execute_batch(
                "ALTER TABLE knowledge ADD COLUMN tree_node_id INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        tx.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_knowledge_tree ON knowledge(tree_node_id)",
        )?;
        tx.pragma_update(None, "user_version", 18)?;
    }
    if cur < 19 {
 // V19（2026-11-12 · ）：**关键词向量**。
        //
        // 解决什么问题：图谱只知道"这张卡住在哪个名词下面"，看不出
        //   「滑移系统」和「滑移方向」其实在讲同一件事的两面 —— 它们各自住进
        //   不同的名词格，中间没有线。要自动发现"这两个词很像"，就必须有
        //   语义向量（实测字面比较最高只到 0.507，几乎分不出来）。
        //
        // 为什么**不**复用现有的 `unit_embed` 表：
        //   那张表的主键是**卡片编号**（`code`），一个编号只能存一个向量，
        //   而它现在装的是「证据+结论」的**整卡向量**，给去重和语义召回用。
        //   关键词向量是按**词**存的，一个词可能被多张卡共用（实测库里
        //   「提示词」「DeepSeek」「金属间化合物」各被两张卡共用）——
        //   塞进 `unit_embed` 会互相覆盖，直接把现有的去重/召回弄坏。
        //   ⇒ 独立一张表，主键是归一化后的关键词，两不相干。
        //
        // 为什么 `model` 也要存：
        //   换模型（比如以后换成 1024 维）时，不同模型的向量**不可比**。
        //   存下来就能"只跟同模型的向量算余弦"，换模型时把旧行整体作废即可，
        //   不用猜"这些向量是哪来的"。
        //
        // 为什么 `vec` 用 BLOB 而不是 JSON：
        //   512 维 f32 存 JSON 约 7KB，存二进制正好 2048 字节（3.4 倍差距），
        //   而且和 `unit_embed` 一样用现成的 `bincode_pack`/`bincode_unpack`
        //   （小端平铺），一套代码解两种表。
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS keyword_embed(
                keyword     TEXT PRIMARY KEY,
                model       TEXT NOT NULL,
                vec         BLOB NOT NULL,
                dim         INTEGER NOT NULL,
                updated_at  INTEGER NOT NULL DEFAULT (strftime('%s','now'))
            );",
        )?;
        tx.pragma_update(None, "user_version", 19)?;
    }
    if cur < 20 {
 // V20（2026-11-13 · · 第 3 批）：**学习区正文全文搜索**。
        //
        // 解决什么问题：书架的搜索框只过滤**文档名**（placeholder 就是「搜索文档名」），
        //   所以"我记得在哪本书里看过这句话、但不记得是哪本书"这种最真实的场景无解。
        //
        // 为什么这一次破例进主库（学习区此前全部走侧车文件）：
        //   全文检索要的就是 FTS5 索引，而库已经是 bundled 的 rusqlite +
        //   `-DSQLITE_ENABLE_FTS5`（实测三个分词器都能建表）。自己写倒排索引
        //   更慢更容易错，体积也不会更小（699 页实测 FTS5 索引 4.24 MB）。
        //   侧车文件适合"每份文档一小块、按需读"，搜索是"全库一张表、到处查"，
        //   形状本来就不一样。
        //
        // 为什么分三张表：
        //   ① `study_search_doc` —— 一份文档一行，记 mtime/大小/页数/建索引时间。
        //      用来回答"这份文档的索引是不是过期了"，问一次盘就够，不必扫索引。
        //   ② `study_page_text` —— 逐页原文。FTS 只存切好的 token，取不出摘要；
        //      而用户要看「…导数的几何意义是…」这句带上下文的话，必须留着原文。
        //   ③ `study_page_fts` —— FTS5 虚表，用 `unicode61` 分词器。
        //
        // ⚠ 为什么分词器是 `unicode61` 而**不是** `trigram`（这是本轮花时间最多的实验）：
        //   `unicode61` 会把一整串连续中文当一个 token（"导数的应用"是一个词），
        //   搜「导数」永远命中不了。换 `trigram` 能搜三字以上，但**短于三个字一律 0 命中**：
        //   实测 `导数`=0、`斜率`=0、`晶格`=0、`导`=0，而 `导数应用`=1。
        //   中文里两字词是最常见的一档 ⇒ trigram 不能用。
        //   最终方案是**入库时逐字切开、查询时按短语匹配**（`search.rs::index_text`
        //   与 `query_to_fts`）：入库 `导数`→`导 数`，查询 `导数`→`"导 数"`。
        //   实测 `导`/`导数`/`导数应用`/`斜率`/`晶格`/`屈服强度`/`derivative` 全部命中，
        //   而 `导热`=0（不会因为库里既有「导」又有「数」就误粘）。
        //   ⚠ 因此**分词器本身必须是 `unicode61`**：换成 trigram 会把我们切好的
        //     单字再套一层三字滑窗，短语匹配立刻失效。
        //
        // ⚠ `page` 是 `UNINDEXED` 的：页号只用来回填结果、不参与检索。
        //   不加 UNINDEXED 会让每一页的数字都进倒排表，白占空间还添噪音。
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS study_search_doc(
                doc_key     TEXT PRIMARY KEY,
                doc_path    TEXT NOT NULL,
                mtime_ms    INTEGER NOT NULL,
                bytes       INTEGER NOT NULL,
                pages       INTEGER NOT NULL,
                indexed_at  INTEGER NOT NULL
            );",
        )?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS study_page_text(
                doc_key     TEXT NOT NULL,
                page        INTEGER NOT NULL,
                text        TEXT NOT NULL,
                PRIMARY KEY(doc_key, page)
            );",
        )?;
        tx.execute_batch(
            "CREATE VIRTUAL TABLE IF NOT EXISTS study_page_fts
             USING fts5(body, doc_key UNINDEXED, page UNINDEXED, tokenize = unicode61);",
        )?;
        tx.pragma_update(None, "user_version", 20)?;
    }
    if cur < 21 {
        // V21（2026-12-07 · i18n P0-B1）：**清掉学习区全文索引，让它们按新分词重建**。
        //
        // 为什么必须清：分词口径从"只切汉字"扩到"汉字 + 假名 + 谚文 + 泰文"
        // （`study/search.rs::is_unspaced`）。而 `study_page_fts.body` 里存的是
        // **已经切好空格**的 token 串 —— 分词规则一改，旧行就是按旧规则切出来的，
        // 与新查询侧的短语**对不上**：
        //   · 日/韩/泰：旧索引里整句是一个 token ⇒ 新查询 `"食 べ る"` 永远 0 命中；
        //   · 中文：新旧切法一致，本来不受影响，但留着它们会让"有的文档能搜、
        //     有的不能"这种半坏状态长期存在，比全坏更难排查。
        //
        // 为什么是"清空"而不是"原地重切"：`study_page_text` 里存的是**原文**
        // （没切过），理论上可以就地重切。但那要给每份文档重读原文 + 重建 FTS 行，
        // 而 `ensure_index` 本来就是"丢旧建新"的整份重建语义（见 `drop_old_index`），
        // 索引又是**纯派生数据**（丢了随时能重建，不影响任何用户内容）。
        // 清一行 SQL 换掉一整套迁移逻辑，是对的交换。
        //
        // ⚠ 代价说清楚：升级后用户的学习区搜索会**暂时空着**，直到他再点一次
        //   "建索引"。这不静默 —— `search()` 在 `indexed_docs = 0` 时返回
        //   界面可读的提示（"还没建索引"），不是"搜了没结果"。
        tx.execute_batch("DELETE FROM study_page_fts;")?;
        tx.execute_batch("DELETE FROM study_page_text;")?;
        tx.execute_batch("DELETE FROM study_search_doc;")?;
        tx.pragma_update(None, "user_version", 21)?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{open_in_memory, table_names};

    /// V17 回归守卫：`knowledge.domains` 里的旧中国学科代号必须被翻成 ISCED 29 类，
    /// 且**一张卡只留一个**；翻不出来的清空成 `[]`，绝不硬安一个猜出来的类。
    ///
    /// 复现改动前的坏状态：库里躺着 `["0805","0702"]` / `["9999"]` / 坏 JSON 三种值，
    /// 而新白名单里一个都不合法 ⇒ 不翻译的话，历史卡片的学科会同时失灵
    /// （图谱一根谱系线都没有，而且界面上会显示成 4 位数字）。
    #[test]
    fn v17_translates_legacy_domains_to_isced() {
        let conn = Connection::open_in_memory().expect("内存库");
        migrate(&conn).expect("完整迁移");

        // 需要一条 path 才能插 knowledge（path_id 有外键）
        conn.execute(
            "INSERT INTO path(path_no,path_key,kind) VALUES('0009','test:v17','capture:lasso')",
            [],
        )
        .expect("插 path");
        // path 的 id 是自增的，硬编码 9 会撞外键 —— 必须回查
        let pid: i64 = conn
            .query_row("SELECT id FROM path WHERE path_key='test:v17'", [], |r| {
                r.get(0)
            })
            .expect("取 path id");
        // 造三张卡：多值旧代号 / 认不出的代号 / 坏 JSON
        conn.execute(
            "INSERT INTO knowledge(code,path_id,title,summary,body_md,domains) \
             VALUES('t1',?2,'甲','','',?1)",
            rusqlite::params![r#"["0805","0702"]"#, pid],
        )
        .expect("插卡 1");
        conn.execute(
            "INSERT INTO knowledge(code,path_id,title,summary,body_md,domains) \
             VALUES('t2',?2,'乙','','',?1)",
            rusqlite::params![r#"["9999"]"#, pid],
        )
        .expect("插卡 2");
        conn.execute(
            "INSERT INTO knowledge(code,path_id,title,summary,body_md,domains) \
             VALUES('t3',?2,'丙','','',?1)",
            rusqlite::params!["不是 JSON", pid],
        )
        .expect("插卡 3");

        // 退回 v16 再迁移 = 真实的「升级」路径
        conn.pragma_update(None, "user_version", 16).expect("退回 v16");
        migrate(&conn).expect("V17 应能跑");

        let ver: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, SCHEMA_VERSION);

        let get = |code: &str| -> String {
            conn.query_row("SELECT domains FROM knowledge WHERE code=?1", [code], |r| {
                r.get(0)
            })
            .unwrap()
        };
        // 0805 材料 → 071 工程；0702 物理 → 053；只留第一个能翻的
        assert_eq!(get("t1"), r#"["071"]"#, "多值旧代号应只留第一个可翻译的");
        assert_eq!(get("t2"), "[]", "认不出的代号必须清空，不许猜");
        assert_eq!(get("t3"), "[]", "坏 JSON 必须清空，不许卡住迁移");

        // 幂等：再跑一次不报错、值不变（新代号原样返回）
        conn.pragma_update(None, "user_version", 16).expect("再退回 v16");
        migrate(&conn).expect("V17 二次执行应幂等");
        assert_eq!(get("t1"), r#"["071"]"#, "重跑不许把 071 再映射歪");
    }

    /// 7 张业务表 + FTS 虚表（knowledge_fts）齐在。
    #[test]
    fn migration_creates_seven_tables() {
        let db = open_in_memory().expect("内存库迁移失败");
        let names = table_names(&db);
        let expected = [
            "context_block",
            "conversation_msg",
            "conversation_session",
            "domain_tree",
            "formula_latex_cache",
            "graph_edge",
            "knowledge",
            "knowledge_fts",
            "keyword_embed",
            "meta",
            "path",
            "selection",
            "study_page_fts",
            "study_page_text",
            "study_search_doc",
            "unit_embed",
        ];
        for t in expected {
            assert!(names.iter().any(|n| n == t), "缺表 {t}，实际 {names:?}");
        }
        // 业务表 18 张（V20：新增 study_search_doc/study_page_text/study_page_fts；
        // V19：新增 keyword_embed；V18：新增 domain_tree；
        // V13：新增 formula_latex_cache；V9：新增 graph_topic/graph_topic_member；
        // V4：runtime_event；V3：unit_embed/conversation_session/conversation_msg）
        //
        // ⚠ FTS5 每张虚表会**自动**多建 5 张影子表（`_config/_content/_data/_docsize/_idx`）。
        //   这些不是业务表，数进去只会逼着以后每次动 FTS 都去改这个数字。
        //   两轮并存（knowledge_fts 与 study_page_fts）⇒ 两条前缀都要排。
        //   ⚠ 注意 `study_page_fts_` 带下划线：虚表**本身** `study_page_fts` 不以它开头，
        //     所以本体留下、影子表走掉 —— 这正是要的效果。
        let biz: Vec<&String> = names
            .iter()
            .filter(|n| !n.starts_with("knowledge_fts"))
            .filter(|n| !n.starts_with("study_page_fts_"))
            .collect();
        assert_eq!(biz.len(), 18, "业务表应 18 张: {names:?}");
        assert!(names.iter().any(|n| n == "domain_tree"), "缺 domain_tree 表");
        assert!(names.iter().any(|n| n == "keyword_embed"), "缺 keyword_embed 表");
        assert!(names.iter().any(|n| n == "graph_topic"), "缺 graph_topic 表");
        assert!(names.iter().any(|n| n == "graph_topic_member"), "缺 graph_topic_member 表");
        assert!(names.iter().any(|n| n == "knowledge_fts"), "缺 FTS5 虚表");
        assert!(names.iter().any(|n| n == "runtime_event"), "缺 runtime_event 表");
    }

    /// V18 回归守卫：`domain_tree` 表建起来，`knowledge.tree_node_id` 默认 0（待落位），
    /// 且**版本号退回后重跑不报错**（`ADD COLUMN` 非幂等，这条守卫正是防它）。
    #[test]
    fn v18_creates_domain_tree_and_tree_node_id() {
        let conn = Connection::open_in_memory().expect("内存库");
        migrate(&conn).expect("完整迁移");

        // 表与索引都在
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='domain_tree'",
                [],
                |r| r.get(0),
            )
            .expect("查表");
        assert_eq!(n, 1, "缺 domain_tree 表");

        // 默认值 0 = 待落位（老卡片升级后自动进等待队列，不会悬空）
        conn.execute(
            "INSERT INTO path(path_no,path_key,kind) VALUES('0018','test:v18','capture:lasso')",
            [],
        )
        .expect("插 path");
        let path_id: i64 = conn
            .query_row("SELECT id FROM path WHERE path_key='test:v18'", [], |r| {
                r.get(0)
            })
            .expect("取 path");
        conn.execute(
            "INSERT INTO knowledge(code,path_id,depth,title,summary,body_md) VALUES('00018000',?1,0,'t','s','b')",
            [path_id],
        )
        .expect("插卡");
        let tid: i64 = conn
            .query_row(
                "SELECT tree_node_id FROM knowledge WHERE title='t'",
                [],
                |r| r.get(0),
            )
            .expect("取 tree_node_id");
        assert_eq!(tid, 0, "新卡的 tree_node_id 应默认 0（待落位）");

        // 树能插、唯一键生效（同 domain 同 path 不许重复）
        conn.execute(
            "INSERT INTO domain_tree(domain,parent_id,name,depth,path) VALUES('061',NULL,'信息与通信技术',0,'信息与通信技术')",
            [],
        )
        .expect("插树根");
        let dup = conn.execute(
            "INSERT INTO domain_tree(domain,parent_id,name,depth,path) VALUES('061',NULL,'信息与通信技术',0,'信息与通信技术')",
            [],
        );
        assert!(dup.is_err(), "同 domain 同 path 应被唯一键挡住");

        // 幂等：版本号退回再跑一遍，不许因 ADD COLUMN 报错
        conn.pragma_update(None, "user_version", 17).expect("退回 v17");
        migrate(&conn).expect("V18 二次执行应幂等");
        let ver: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .expect("取版本");
        assert_eq!(ver, SCHEMA_VERSION, "重跑后应回到最新版本");
    }

    /// V19 回归守卫：`keyword_embed` 表建起来，主键是关键词（同一词插两次必须被挡），
    /// 且**版本号退回后重跑不报错**。
    #[test]
    fn v19_creates_keyword_embed_and_is_idempotent() {
        let conn = Connection::open_in_memory().expect("内存库");
        migrate(&conn).expect("完整迁移");

        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='keyword_embed'",
                [],
                |r| r.get(0),
            )
            .expect("查表");
        assert_eq!(n, 1, "缺 keyword_embed 表");

        // 四个必需列都在（少一个整套向量功能就废）
        for col in ["keyword", "model", "vec", "dim"] {
            let c: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('keyword_embed') WHERE name = ?1",
                    [col],
                    |r| r.get(0),
                )
                .expect("查列");
            assert_eq!(c, 1, "keyword_embed 缺列 {col}");
        }

        // 主键挡住重复关键词：向量表**一词一行**，重复插入必须报错，
        // 否则同一个词会存出两份不同时刻的向量，余弦算出来比谁都随机。
        conn.execute(
            "INSERT INTO keyword_embed(keyword,model,vec,dim) VALUES('滑移系统','bge-ft',?1,512)",
            [vec![0u8; 8]],
        )
        .expect("首次插入");
        let dup = conn.execute(
            "INSERT INTO keyword_embed(keyword,model,vec,dim) VALUES('滑移系统','bge-ft',?1,512)",
            [vec![0u8; 8]],
        );
        assert!(dup.is_err(), "同关键词应被主键挡住");

        // 幂等：版本号退回再跑一遍
        conn.pragma_update(None, "user_version", 18).expect("退回 v18");
        migrate(&conn).expect("V19 二次执行应幂等");
        let ver: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .expect("取版本");
        assert_eq!(ver, SCHEMA_VERSION, "重跑后应回到最新版本");
        // 退回重跑**不许清掉已有向量**（迁移只建表，不动数据）
        let kept: i64 = conn
            .query_row("SELECT COUNT(*) FROM keyword_embed", [], |r| r.get(0))
            .expect("数向量");
        assert_eq!(kept, 1, "重跑迁移不该删掉已算好的向量");
    }

    /// V3 幂等 + baseline 记录 + got→mastery 回填（监督者隐患扫描项）。
    #[test]
    fn migration_v3_sets_baseline_and_backfill() {
        let db = open_in_memory().expect("内存库");
        migrate(&db.conn.lock()).expect("迁移");
        let conn = db.conn.lock();
        // baseline 已写（初始空库 → 0）
        let baseline: i64 = conn
            .query_row(
                "SELECT CAST(value AS INTEGER) FROM meta WHERE key='baseline_knowledge_id'",
                [],
                |r| r.get(0),
            )
            .expect("baseline 应存在");
        assert_eq!(baseline, 0);
        // 幂等：再次迁移不报错
        migrate(&conn).expect("二次迁移应幂等");
        // 新列存在（graph_edge.status 默认 confirmed）
        let has_status: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('graph_edge') WHERE name='status'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(has_status, 1);
        let has_mastery: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('knowledge') WHERE name='mastery'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(has_mastery, 1);
    }

    /// V9 回归守卫（2026-09-23）：主题图谱两表 + 索引存在，且**重复迁移幂等**。
    ///
    /// 为什么单测幂等：V9 全用 `IF NOT EXISTS`，但「版本号退回后重跑」是真实场景
    /// （其它测试就这么做）—— 若哪天有人把某条 DDL 改成 `ALTER TABLE`，这里会立刻红。
    #[test]
    fn migration_v9_creates_topic_tables_and_is_idempotent() {
        let db = open_in_memory().expect("内存库");
        migrate(&db.conn.lock()).expect("迁移");
        let conn = db.conn.lock();

        let ver: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(ver, SCHEMA_VERSION, "应推进到 {SCHEMA_VERSION}");

        for t in ["graph_topic", "graph_topic_member"] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [t],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "缺表 {t}");
        }
        let ix: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='ix_topic_member_kn'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ix, 1, "缺索引 ix_topic_member_kn");

        // 复合主键：同一 (topic, card) 只能有一行 —— 这是「一卡可属多主题」的实现基础
        let pk_dup: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('graph_topic_member') WHERE name IN ('topic_id','knowledge_id')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pk_dup, 2, "graph_topic_member 应有 topic_id/knowledge_id 两列");

        // ⚠ 列级断言（2026-09-23 补）：本迁移第一版只建了 8 列，
        //    而代码要读写 groups_json/missing_json/next_json 三列 ⇒
        //    三个端到端单测全报 `no such column: groups_json`。
        //    「表存在」这种粗断言抓不到「表少列」，所以这里逐列点名。
        for col in ["groups_json", "missing_json", "next_json", "aliases", "status", "gen_at",
                    // V11（第 19 轮）加的不是「历史遗留」而是**生产要读写的列**，
                    // 一样要点名 —— 少一列就是运行期 `no such column: keywords`。
            "keywords",
        ] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('graph_topic') WHERE name=?1",
                    [col],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "graph_topic 缺列 {col}");
        }

        // 幂等：重跑不报错（DDL 全 IF NOT EXISTS）
        migrate(&conn).expect("二次迁移应幂等");
        assert_eq!(
            conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(),
            SCHEMA_VERSION
        );
    }

    /// P0-C 回归守卫①：V1 的表与索引都带 `IF NOT EXISTS`，
    /// 因此「V1 半完成后重跑」不再直接报错、不会永久卡死。
    ///
    /// 复现改动前的死锁场景：旧代码逐条自动提交，V1 执行到第 2 张表时进程被杀 →
    /// `path`/`knowledge` 已落盘、`user_version` 仍为 0 → 下次启动重跑 V1 在
    /// `CREATE TABLE path` 处报 `table already exists`，而调用方只记日志
    /// → **数据库永久不可用且无自愈路径**。
    ///
    /// 注意：必须用裸 `Connection`——`db::open_in_memory()` 内部已跑完整迁移，
    /// 拿不到「已建一半」的初态。
    #[test]
    fn migrate_resumes_when_v1_partially_applied() {
        let conn = Connection::open_in_memory().expect("内存库");
        // 造出「前两条 V1 语句已提交、版本号仍为 0」
        conn.execute_batch(MIGRATION_V1[0]).expect("建 path");
        conn.execute_batch(MIGRATION_V1[1]).expect("建 knowledge");
        let ver: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 0, "前置：版本号应仍为 0");

        // 改动前：这里会 Err（table path already exists）；改动后必须成功
        migrate(&conn).expect("V1 半完成后重跑必须成功（IF NOT EXISTS 生效）");

        let ver: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, SCHEMA_VERSION, "重跑后应推进到最新版本");
        for t in ["path", "knowledge", "selection", "meta", "graph_edge"] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [t],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "重跑后缺表 {t}");
        }
    }

    /// P0-C 回归守卫②：**迁移失败必须整体回滚**，不得留下「改了一半」的库。
    ///
    /// 手法：预置一张列不匹配的 `runtime_event`，使 V4 的
    /// `CREATE INDEX ... ON runtime_event(ts DESC)` 失败。该失败发生在 V1/V2/V3
    /// 语句之后 —— 改动前（逐条自动提交）V1~V3 的建表会残留；改动后
    /// （整体事务）连 `path` 表都不应存在，且版本号不推进。
    #[test]
    fn migrate_rolls_back_everything_and_keeps_version_on_failure() {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch("CREATE TABLE runtime_event(id INTEGER PRIMARY KEY);")
            .expect("预置冲突表（缺 ts 列）");

        let r = migrate(&conn);
        assert!(r.is_err(), "存在冲突对象时迁移必须返回 Err，实际: {r:?}");

        // ① 版本号未推进（失败即停，不假装成功）
        let ver: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 0, "迁移失败后版本号必须保持原值");

        // ② ★核心：V1 的建表必须一并回滚（改动前会残留，形成「半迁移」库）
        for t in ["path", "knowledge", "meta", "selection", "context_block"] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [t],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 0, "失败后不得残留 V1 的 {t} 表（事务回滚未生效）");
        }
    }


 /// P1-3 回归守卫：`title` 索引必须存在 ——
    /// `graph::insert_ai_relation` 的 `WHERE title=?` 依赖它，否则退化为全表扫。
    #[test]
    fn v7_creates_title_index() {
        let db = open_in_memory().expect("内存库");
        let conn = db.conn.lock();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_knowledge_title'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "缺 idx_knowledge_title（AI 关系按标题匹配会退化为全表扫）");
    }


 /// P1-3 回归守卫（**真实升级路径**）：**已存在的 v6 库**升级到 v7。
    ///
    /// 与 `v7_creates_title_index` 的区别：那条用全新库走 V1..V7 全量；
    /// 本条的初态是「已迁到 v6、V7 尚未执行」—— 正是用户机器上的实际情形。
    /// 该路径一旦出错，后果是**下次启动数据库不可用**（P0-C 的历史教训）。
    ///
    /// 手法：先全量迁到 v7，再把库**回退成 v6 等价态**（版本号退回 6 + 抹掉 V7 建的索引），
    /// 然后跑 `migrate()` —— 于是必然只走 `if cur < 7` 这一支。
    #[test]
    fn v7_upgrades_existing_v6_db_without_touching_data() {
        use crate::knowledge::search_fts;

        let conn = Connection::open_in_memory().expect("内存库");
        migrate(&conn).expect("首次迁移到最新");

        // ① 造一条真实数据（升级绝不能动既有行）
        conn.execute_batch("INSERT INTO path(path_no, path_key) VALUES ('0000','web:x');")
            .expect("path 行");
        let path_id: i64 = conn
            .query_row("SELECT id FROM path LIMIT 1", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO knowledge(code, path_id, parent_id, depth, title, summary, body_md)
             VALUES ('00000000', ?1, NULL, 0, '既有卡', '简介', '每个值同一时刻只有一个所有者')",
            rusqlite::params![path_id],
        )
        .expect("knowledge 行");

        // ② 回退成 v6 等价态
        conn.execute_batch("DROP INDEX IF EXISTS idx_knowledge_title;")
            .expect("抹掉 V7 索引");
        conn.pragma_update(None, "user_version", 6).expect("退回 v6");
        let pre: i64 = conn
            .query_row("SELECT COUNT(*) FROM knowledge", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pre, 1, "前置：应有 1 条既有数据");

        // ③ 真实升级：只走 `if cur < 7`
        migrate(&conn).expect("v6 → v7 升级必须成功");

        let ver: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(ver, SCHEMA_VERSION, "升级后版本号应为 {SCHEMA_VERSION}");

        let idx: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_knowledge_title'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx, 1, "V7 索引必须建出来（AI 关系按标题匹配依赖它）");

        // ④ 数据守恒
        let post: i64 = conn
            .query_row("SELECT COUNT(*) FROM knowledge", [], |r| r.get(0))
            .unwrap();
        assert_eq!(post, pre, "升级前后行数必须守恒");
        let title: String = conn
            .query_row(
                "SELECT title FROM knowledge WHERE code='00000000'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(title, "既有卡", "既有行内容不得被改动");

        // ⑤ V7 不得扰动 V6 的 FTS（升级只加索引，不重建虚表）
        let db = crate::db::Db {
            conn: parking_lot::Mutex::new(conn),
        };
        let hits = search_fts(&db, "所有者", None).expect("FTS 应可用");
        assert_eq!(hits.len(), 1, "V7 升级后 FTS 仍能命中既有数据");
    }

 /// V6回归守卫：`knowledge_fts` 的 3 个触发器必须同步 增 / 改 / 删。
    ///
    /// 改动前 `knowledge_fts` 只有 CREATE、**没有任何触发器**（external-content FTS5 虚表
    /// 必须靠触发器同步），因此 `MATCH` 永远返回 0 行 —— 虚表自 V1 起就是空壳。
    #[test]
    fn fts_triggers_sync_on_insert_update_delete() {
        use crate::knowledge::{insert_knowledge, search_fts, KnowledgeMeta};
        let db = open_in_memory().expect("内存库");
        let m = |t: &str, b: &str| KnowledgeMeta {
            title: t.into(),
            summary: "一句话简介".into(),
            body_md: b.into(),
        };

        let id = insert_knowledge(
            &db,
            "fts-t",
            None,
            &m("Rust 所有权", "每个值同一时刻只有一个所有者"),
        )
            .expect("落库");

        // ① INSERT 同步
        let hits = search_fts(&db, "所有权", None).expect("检索");
        assert_eq!(hits.len(), 1, "INSERT 后应能检索到，实际 {}", hits.len());
        assert_eq!(hits[0].id, id);

        // ② UPDATE 同步（新内容可命中、旧内容不再命中）
        {
            let conn = db.conn.lock();
            conn.execute(
                "UPDATE knowledge SET body_md='借用检查器在编译期校验借用是否合法' WHERE id=?1",
                [id],
            )
            .expect("改");
        }
        assert_eq!(search_fts(&db, "借用检查器", None).unwrap().len(), 1, "UPDATE 后应命中新内容");
        assert!(
            search_fts(&db, "同一时刻只有一个所有者", None).unwrap().is_empty(),
            "UPDATE 后旧内容不应再命中（触发器未删旧索引）"
        );

        // ③ DELETE 同步
        {
            let conn = db.conn.lock();
            conn.execute("DELETE FROM knowledge WHERE id=?1", [id]).expect("删");
        }
        assert!(
            search_fts(&db, "借用检查器", None).unwrap().is_empty(),
            "DELETE 后不应再命中（触发器未删索引）"
        );

        // ④ 转义守卫：含 FTS5 语法字符的查询必须返回 Err 之外的结果（不得因语法错报错）
        for q in ["\"未闭合", "a*b", "col:val", "-(x)", "未闭合\"引号\"混排"] {
            assert!(
                search_fts(&db, q, None).is_ok(),
                "含 FTS5 特殊字符的查询不得报错（未转义会触发语法错误）：{q}"
            );
        }
        // 空查询短路
        assert!(search_fts(&db, "   ", None).unwrap().is_empty(), "空查询应返回空");
    }

    /// V10（批 B · P0-1a）：去重指纹两列 + 两个**单列**索引。
    ///
    /// 断言**点名到列**：V9 的教训 —— 只查「表存在」的断言在漏列时照样全绿，
    /// 编译期过、运行期才 `no such column`。
    #[test]
    fn migration_v10_adds_dedup_hash_columns_and_indexes() {
        let db = open_in_memory().expect("内存库");
        {
            let conn = db.conn.lock();
            for col in ["l1_hash", "norm_hash"] {
                let n: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM pragma_table_info('knowledge') WHERE name = ?1",
                        [col],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(n, 1, "knowledge 缺列 {col}");
            }
            for idx in ["idx_knowledge_l1", "idx_knowledge_norm"] {
                let n: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name=?1",
                        [idx],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(n, 1, "缺索引 {idx}");
            }
        }
        // 幂等：版本号退回 9 再迁一次，不得报 `duplicate column name`
        db.conn
            .lock()
            .pragma_update(None, "user_version", 9)
            .expect("退回 v9");
        migrate(&db.conn.lock()).expect("重跑 V10 必须幂等");
        let ver: i64 = db
            .conn
            .lock()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, SCHEMA_VERSION, "应回到 {SCHEMA_VERSION}");
    }

    /// V13（批5 · 公式渲染）：`formula_latex_cache` 表 + 列级 + 幂等。
    ///
    /// 为什么点名到列：V9 的教训 —— 「表存在」的断言在漏列时照样全绿，
    /// 编译期过、运行期才 `no such column`。本表四列都被生产读写（key/latex/source/created_at）。
    #[test]
    fn migration_v13_creates_formula_latex_cache() {
        let db = open_in_memory().expect("内存库");
        {
            let conn = db.conn.lock();
            for col in ["key", "latex", "source", "created_at"] {
                let n: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM pragma_table_info('formula_latex_cache') WHERE name=?1",
                        [col],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(n, 1, "formula_latex_cache 缺列 {col}");
            }
            // `key` 是主键 ⇒ 同一张图只可能一行，这是"转一次永久缓存"的**库级**保证：
            // 即便上层哪天漏了查缓存，重复写入也只会覆盖同一行、不会长出第二份。
            let pk: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('formula_latex_cache') WHERE name='key' AND pk=1",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(pk, 1, "key 必须是主键");
        }
        // 幂等：版本号退回 12 再迁一次，不得报 `table already exists`
        db.conn
            .lock()
            .pragma_update(None, "user_version", 12)
            .expect("退回 v12");
        migrate(&db.conn.lock()).expect("重跑 V13 必须幂等");
        let ver: i64 = db
            .conn
            .lock()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, SCHEMA_VERSION, "应回到 {SCHEMA_VERSION}");
    }

    /// V21 回归守卫（2026-12-07 · i18n P0-B1）：**升级必须清空学习区全文索引**。
    ///
    /// 为什么这条必须存在：分词口径扩到日/韩/泰（`study/search.rs::is_unspaced`）之后，
    /// 旧索引里存的是**按旧规则切好的 token 串**。不清掉就会长期停在"有的文档能搜、
    /// 有的永远 0 命中"的半坏状态 —— 而搜索框本身照常工作、不报错，所以这个失效
    /// **没有症状**，只有本测试能抓住它。
    ///
    /// 能红验证：把 V21 的三条 DELETE 注释掉，这里立刻红（三张表都还剩着旧数据）。
    #[test]
    fn v21_clears_study_fulltext_index_for_rebuild() {
        let db = open_in_memory().expect("内存库");
        migrate(&db.conn.lock()).expect("迁移");
        let conn = db.conn.lock();

        // 造一份 v20 形态的旧索引：文档行 + 页文本 + FTS 行（按**旧**分词写进去）
        conn.execute(
            "INSERT INTO study_search_doc(doc_key,doc_path,mtime_ms,bytes,pages,indexed_at)
             VALUES('k1','/x/a.pdf',1,2,1,3)",
            [],
        )
        .expect("插文档行");
        conn.execute(
            "INSERT INTO study_page_text(doc_key,page,text) VALUES('k1',0,'食べることは大切です')",
            [],
        )
        .expect("插页文本");
        // ⚠ 故意写**旧分词**（假名整串粘着），模拟升级前的索引
        conn.execute(
            "INSERT INTO study_page_fts(body,doc_key,page) VALUES('食 べることは 大 切 です','k1',0)",
            [],
        )
        .expect("插 FTS 行");

        // 退回 v20 再迁一次 = 走一遍真实的"从 v20 升级到 v21"
        conn.pragma_update(None, "user_version", 20)
            .expect("退回 v20");
        drop(conn);
        migrate(&db.conn.lock()).expect("重跑 V21 必须成功");
        let conn = db.conn.lock();

        for t in ["study_search_doc", "study_page_text", "study_page_fts"] {
            let n: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{t} 里的旧索引必须被清空，否则按新分词永远搜不到");
}        let ver: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, SCHEMA_VERSION, "应回到 {SCHEMA_VERSION}");
    }
}
