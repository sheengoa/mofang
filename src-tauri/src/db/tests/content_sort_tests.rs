    use crate::db::{clipboard_order_clause, Connection};
    use rusqlite::params;

    fn setup_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_records (
                id TEXT PRIMARY KEY,
                sort_order REAL,
                touched_ms INTEGER DEFAULT 0,
                use_count INTEGER DEFAULT 0,
                pinned INTEGER NOT NULL DEFAULT 0,
                resource_missing INTEGER NOT NULL DEFAULT 0
            );",
        )
        .unwrap();
        conn
    }

    fn insert(conn: &Connection, id: &str, sort_order: f64, touched_ms: i64, use_count: i64) {
        insert_pinned(conn, id, sort_order, touched_ms, use_count, 0);
    }

    fn insert_pinned(
        conn: &Connection,
        id: &str,
        sort_order: f64,
        touched_ms: i64,
        use_count: i64,
        pinned: i64,
    ) {
        conn.execute(
            "INSERT INTO clipboard_records (id, sort_order, touched_ms, use_count, pinned)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, sort_order, touched_ms, use_count, pinned],
        )
        .unwrap();
    }

    fn ordered_ids(conn: &Connection, sort_by: Option<&str>) -> Vec<String> {
        let sql = format!(
            "SELECT id FROM clipboard_records ORDER BY {}",
            clipboard_order_clause(sort_by)
        );
        let mut stmt = conn.prepare(&sql).unwrap();
        let rows = stmt.query_map([], |row| row.get::<_, String>(0)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }

    #[test]
    fn created_clause_keeps_current_sort_order_semantics() {
        let conn = setup_conn();
        insert(&conn, "old", 1000.0, 0, 5);
        insert(&conn, "new", 2000.0, 0, 0);
        assert_eq!(ordered_ids(&conn, None), vec!["new", "old"]);
    }

    #[test]
    fn recent_clause_floats_touched_above_sort_order_and_keeps_fresh_copies_on_top() {
        let conn = setup_conn();
        // 刚复制（sort_order 最新、未使用）置顶；刚使用的旧记录上浮；
        // 其余未使用条目按复制时间排。
        insert(&conn, "fresh-copy", 3000.0, 0, 0);
        insert(&conn, "just-used", 1000.0, 2500, 1);
        insert(&conn, "old-copy", 2000.0, 0, 0);
        assert_eq!(
            ordered_ids(&conn, Some("recent")),
            vec!["fresh-copy", "just-used", "old-copy"]
        );
    }

    #[test]
    fn count_clause_orders_by_use_count_then_recent_with_zero_partition() {
        let conn = setup_conn();
        // 次数倒序；并列次数最近者优先；零次数按时间序垫底。
        insert(&conn, "hot", 1000.0, 0, 30);
        insert(&conn, "warm", 2000.0, 0, 30);
        insert(&conn, "cold", 3000.0, 0, 1);
        insert(&conn, "fresh", 4000.0, 0, 0);
        insert(&conn, "stale", 500.0, 0, 0);
        assert_eq!(
            ordered_ids(&conn, Some("count")),
            vec!["warm", "hot", "cold", "fresh", "stale"]
        );
    }

    // 收藏恒定浮顶：pinned DESC 前置于三类排序键，任何排序模式下收藏记录
    // 都在非收藏之前；收藏之间保持该模式原有次序。
    #[test]
    fn pinned_rows_float_above_others_in_every_sort_mode() {
        let conn = setup_conn();
        // pinned 记录复制时间与使用次数都更旧，仍须排最前。
        insert_pinned(&conn, "fav-old", 100.0, 0, 0, 1);
        insert(&conn, "new", 9000.0, 0, 0);
        insert(&conn, "hot", 200.0, 0, 30);
        assert_eq!(ordered_ids(&conn, None), vec!["fav-old", "new", "hot"]);
        assert_eq!(ordered_ids(&conn, Some("recent")), vec!["fav-old", "new", "hot"]);
        assert_eq!(ordered_ids(&conn, Some("count")), vec!["fav-old", "hot", "new"]);
    }
