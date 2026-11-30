    use crate::db::{all_phrase_rows, Connection};
    use rusqlite::params;

    fn setup_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE phrase_groups (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                sort_order INTEGER DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE phrases (
                id TEXT PRIMARY KEY,
                group_id TEXT NOT NULL,
                title TEXT NOT NULL,
                content TEXT NOT NULL,
                input_type TEXT DEFAULT 'text',
                source_path TEXT DEFAULT '',
                file_size INTEGER DEFAULT 0,
                sort_order INTEGER DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                last_used_at TEXT DEFAULT '',
                last_used_ms INTEGER GENERATED ALWAYS AS (CAST((julianday(last_used_at) - 2440587.5) * 86400000 AS INTEGER)) VIRTUAL,
                use_count INTEGER DEFAULT 0,
                FOREIGN KEY (group_id) REFERENCES phrase_groups(id) ON DELETE CASCADE
            );
            ",
        )
        .unwrap();
        conn
    }

    fn insert_group(conn: &Connection, id: &str, sort_order: i64) {
        conn.execute(
            "INSERT INTO phrase_groups (id, name, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, '2026-09-01T00:00:00+00:00', '2026-09-01T00:00:00+00:00')",
            params![id, format!("group-{id}"), sort_order],
        )
        .unwrap();
    }

    fn insert_phrase(
        conn: &Connection,
        id: &str,
        group_id: &str,
        sort_order: i64,
        last_used_at: &str,
    ) {
        conn.execute(
            "INSERT INTO phrases (id, group_id, title, content, sort_order, created_at, updated_at, last_used_at)
             VALUES (?1, ?2, 'title', ?3, ?4, '2026-09-01T00:00:00+00:00', '2026-09-01T00:00:00+00:00', ?5)",
            params![id, group_id, format!("phrase-{id}"), sort_order, last_used_at],
        )
        .unwrap();
    }

    fn set_use_count(conn: &Connection, id: &str, use_count: i64) {
        conn.execute(
            "UPDATE phrases SET use_count = ?1 WHERE id = ?2",
            params![use_count, id],
        )
        .unwrap();
    }

    fn query_ids(conn: &Connection, limit: i64, sort_by: Option<&str>) -> Vec<String> {
        all_phrase_rows(conn, limit, sort_by)
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap_or("").to_string())
            .collect()
    }

    #[test]
    fn all_phrase_rows_orders_used_first_then_unused_by_group_and_manual() {
        let conn = setup_conn();
        // g1 分组顺序在前（sort_order 更大）；p3、p1 有使用记录且 p3 更近；
        // 未使用的 p2（g1）、p4（g2）按分组顺序 + 组内手动顺序垫底。
        insert_group(&conn, "g1", 2);
        insert_group(&conn, "g2", 1);
        insert_phrase(&conn, "p1", "g1", 2, "2026-09-04T10:00:00+00:00");
        insert_phrase(&conn, "p2", "g1", 1, "");
        insert_phrase(&conn, "p3", "g2", 1, "2026-09-05T10:00:00+00:00");
        insert_phrase(&conn, "p4", "g2", 2, "");

        assert_eq!(query_ids(&conn, i64::MAX, None), vec!["p3", "p1", "p2", "p4"]);
    }

    #[test]
    fn all_phrase_rows_reflects_touch_after_the_fact() {
        // 模拟 touch：UPDATE 后重查，刚使用的短语应排到最前。
        let conn = setup_conn();
        insert_group(&conn, "g1", 1);
        insert_phrase(&conn, "a", "g1", 2, "2026-09-03T10:00:00+00:00");
        insert_phrase(&conn, "b", "g1", 1, "2026-09-04T10:00:00+00:00");
        conn.execute(
            "UPDATE phrases SET last_used_at = ?1 WHERE id = 'a'",
            params!["2026-09-06T10:00:00+00:00"],
        )
        .unwrap();

        assert_eq!(query_ids(&conn, i64::MAX, None), vec!["a", "b"]);
    }

    #[test]
    fn all_phrase_rows_count_mode_orders_by_use_count_then_recent() {
        let conn = setup_conn();
        // 次数倒序；并列次数按最近使用优先；零次数按分组 + 手动顺序垫底。
        insert_group(&conn, "g1", 2);
        insert_group(&conn, "g2", 1);
        insert_phrase(&conn, "hot", "g1", 2, "2026-09-03T10:00:00+00:00");
        insert_phrase(&conn, "warm", "g2", 1, "2026-09-05T10:00:00+00:00");
        insert_phrase(&conn, "cold", "g1", 1, "2026-09-04T10:00:00+00:00");
        insert_phrase(&conn, "unused-1", "g2", 2, "");
        insert_phrase(&conn, "unused-2", "g1", 3, "");
        set_use_count(&conn, "hot", 30);
        set_use_count(&conn, "warm", 30);
        set_use_count(&conn, "cold", 1);

        assert_eq!(
            query_ids(&conn, i64::MAX, Some("count")),
            vec!["warm", "hot", "cold", "unused-2", "unused-1"]
        );
    }

    #[test]
    fn all_phrase_rows_applies_limit_and_joins_group_name() {
        let conn = setup_conn();
        insert_group(&conn, "g1", 1);
        insert_phrase(&conn, "p1", "g1", 2, "2026-09-05T10:00:00+00:00");
        insert_phrase(&conn, "p2", "g1", 1, "2026-09-04T10:00:00+00:00");

        assert_eq!(query_ids(&conn, 1, None), vec!["p1"]);

        let rows = all_phrase_rows(&conn, i64::MAX, None).unwrap();
        assert_eq!(rows[0]["group_name"], "group-g1");
        assert_eq!(rows[0]["last_used_at"], "2026-09-05T10:00:00+00:00");
        assert_eq!(rows[0]["use_count"], 0);
    }

    #[test]
    fn all_phrase_rows_sorts_by_real_time_not_string_order() {
        // 排序语义锁定为「按真实时间（毫秒）」而非文本字典序：当前写入的
        // RFC3339 带 '+00:00' 后缀时两者恰好一致，但格式一旦漂移（如换 'Z'
        // 后缀，'Z' > '.' 会使整秒误判为更新）字符串比较即出错，毫秒生成
        // 列对格式免疫。
        let conn = setup_conn();
        insert_group(&conn, "g1", 1);
        insert_phrase(&conn, "whole", "g1", 2, "2026-09-05T10:00:00+00:00");
        insert_phrase(&conn, "later", "g1", 1, "2026-09-05T10:00:00.100+00:00");
        insert_phrase(&conn, "newest", "g1", 3, "2026-09-05T10:00:00.999+00:00");

        assert_eq!(query_ids(&conn, i64::MAX, None), vec!["newest", "later", "whole"]);
    }
