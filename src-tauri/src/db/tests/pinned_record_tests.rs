    use crate::db::{
        get_clipboard_records_inner, prune_old_records, set_clipboard_record_pinned_internal,
        DbState,
    };
    use rusqlite::{params, Connection};
    use std::sync::Mutex;
    use tauri::Manager;

    /// 相对当前时间生成"新鲜"夹具：硬编码日期会随真实时间流逝跌出保留期
    /// （默认 1 个月），夹具自己变成超期记录（2026-09-18 在 10-18 起爆炸，
    /// v0.3.18 CI 首次暴露）。超期夹具硬编码过去日期则是安全的。
    fn hours_ago_rfc3339(hours: i64) -> String {
        (chrono::Utc::now() - chrono::Duration::hours(hours)).to_rfc3339()
    }

    /// 内存库 + mock app：schema 含 created_ms 生成列（prune 的清理键）与
    /// pinned（收藏标记），与生产 ensure_schema 语义一致。
    fn pinned_test_app() -> tauri::App<tauri::test::MockRuntime> {
        let app = tauri::test::mock_app();
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE clipboard_records (
                 id TEXT PRIMARY KEY,
                 type TEXT NOT NULL,
                 content TEXT NOT NULL,
                 source_app TEXT DEFAULT '',
                 created_at TEXT NOT NULL,
                 user_api_key INTEGER DEFAULT 0,
                 sort_order REAL,
                 group_name TEXT DEFAULT '',
                 attachments TEXT DEFAULT '[]',
                 storage_mode TEXT DEFAULT 'database',
                 resource_path TEXT DEFAULT '',
                 resource_note TEXT DEFAULT '',
                 resource_external INTEGER DEFAULT 0,
                 last_used_at TEXT DEFAULT '',
                 use_count INTEGER DEFAULT 0,
                 touched_ms INTEGER DEFAULT 0,
                 pinned INTEGER NOT NULL DEFAULT 0,
                 created_ms INTEGER GENERATED ALWAYS AS (CAST((julianday(created_at) - 2440587.5) * 86400000 AS INTEGER)) VIRTUAL
             );
             CREATE TABLE api_key_labels (
                 record_id TEXT PRIMARY KEY,
                 label TEXT DEFAULT ''
             );",
        )
        .unwrap();
        app.manage(DbState {
            conn: Mutex::new(conn),
        });
        app
    }

    fn insert_record(app: &tauri::App<tauri::test::MockRuntime>, id: &str, created_at: &str) {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO clipboard_records (id, type, content, created_at, sort_order)
             VALUES (?1, 'text', ?2, ?3, 1000.0)",
            params![id, id, created_at],
        )
        .unwrap();
    }

    fn remaining_ids(app: &tauri::App<tauri::test::MockRuntime>) -> Vec<String> {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id FROM clipboard_records ORDER BY id")
            .unwrap();
        stmt.query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    // 收藏记录是用户明确要留的内容：超期后清理只淘汰未收藏记录，
    // 收藏记录与其引用的图片文件不随保留期消失。
    #[test]
    fn prune_keeps_pinned_records_but_expires_others() {
        let app = pinned_test_app();
        let handle = app.handle().clone();
        // 两条超期（1 年前）：一条收藏、一条普通；一条新鲜普通记录作对照
        //（相对当前时间生成，避免夹具随真实时间过期，见 hours_ago_rfc3339）。
        insert_record(&app, "old-pinned", "2025-09-01T00:00:00Z");
        insert_record(&app, "old-plain", "2025-09-01T00:00:00Z");
        insert_record(&app, "fresh-plain", &hours_ago_rfc3339(1));
        set_clipboard_record_pinned_internal(&handle, &["old-pinned".to_string()], true).unwrap();

        prune_old_records(&handle).unwrap();

        assert_eq!(remaining_ids(&app), vec!["fresh-plain", "old-pinned"]);
    }

    // 取消收藏后恢复受清理管辖：收藏是可逆的保护，不是删除。
    #[test]
    fn unpinning_restores_retention_semantics() {
        let app = pinned_test_app();
        let handle = app.handle().clone();
        insert_record(&app, "maybe", "2025-09-01T00:00:00Z");
        set_clipboard_record_pinned_internal(&handle, &["maybe".to_string()], true).unwrap();
        set_clipboard_record_pinned_internal(&handle, &["maybe".to_string()], false).unwrap();

        prune_old_records(&handle).unwrap();

        assert!(remaining_ids(&app).is_empty());
    }

    // 列表查询带回 pinned 事实字段且收藏浮顶（与排序子句测试互补，钉住
    // SELECT 列与 JSON 组装的端到端一致性）。
    #[test]
    fn list_carries_pinned_flag_and_floats_favorites_first() {
        let app = pinned_test_app();
        let handle = app.handle().clone();
        insert_record(&app, "fav", "2025-09-01T00:00:00Z");
        insert_record(&app, "plain", "2026-09-18T00:00:00Z");
        set_clipboard_record_pinned_internal(&handle, &["fav".to_string()], true).unwrap();

        let records =
            get_clipboard_records_inner(&handle, None, Some(50), Some(0), None, None, None)
                .unwrap();

        let ids: Vec<&str> = records
            .iter()
            .map(|r| r["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["fav", "plain"]);
        assert_eq!(records[0]["pinned"], serde_json::Value::Bool(true));
        assert_eq!(records[1]["pinned"], serde_json::Value::Bool(false));
    }

    // 「收藏」视图（category=favorites）：数据库层过滤，跨类别只返回收藏
    // 记录；搜索分支同样生效。
    #[test]
    fn favorites_category_filters_at_database_layer() {
        let app = pinned_test_app();
        let handle = app.handle().clone();
        insert_record(&app, "fav-text", "2025-09-01T00:00:00Z");
        insert_record(&app, "plain", "2026-09-18T00:00:00Z");
        set_clipboard_record_pinned_internal(&handle, &["fav-text".to_string()], true).unwrap();

        let ids_of = |records: &[serde_json::Value]| -> Vec<String> {
            records
                .iter()
                .map(|r| r["id"].as_str().unwrap().to_string())
                .collect()
        };
        let favorites = get_clipboard_records_inner(
            &handle,
            None,
            Some(50),
            Some(0),
            Some("favorites".to_string()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(ids_of(&favorites), vec!["fav-text"]);

        let searched = get_clipboard_records_inner(
            &handle,
            Some("fav-text".to_string()),
            Some(50),
            Some(0),
            Some("favorites".to_string()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(ids_of(&searched), vec!["fav-text"]);

        let searched_out = get_clipboard_records_inner(
            &handle,
            Some("plain".to_string()),
            Some(50),
            Some(0),
            Some("favorites".to_string()),
            None,
            None,
        )
        .unwrap();
        assert!(ids_of(&searched_out).is_empty());
    }
