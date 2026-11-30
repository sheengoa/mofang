    use crate::db::{ensure_schema, Connection, params};

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        ensure_schema(&conn).unwrap();
        conn
    }

    /// created_ms 是 created_at 的生成列：插入路径无需显式写值即自动可得。
    #[test]
    fn created_ms_is_derived_from_created_at() {
        let conn = setup();
        conn.execute(
            "INSERT INTO clipboard_records (id, type, content, created_at)
             VALUES ('r1', 'text', 'hello', '2020-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        let created_ms: i64 = conn
            .query_row(
                "SELECT created_ms FROM clipboard_records WHERE id = 'r1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(created_ms, 1_577_836_800_000);
    }

    /// 清理查询语义：created_ms 毫秒比较命中过期行并由 RETURNING 拿回；
    /// 资源记录豁免、未过期记录保留。
    #[test]
    fn prune_deletes_only_expired_rows_and_returns_them() {
        let conn = setup();
        conn.execute(
            "INSERT INTO clipboard_records (id, type, content, created_at)
             VALUES ('old', 'text', 'old-content', '2020-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO clipboard_records (id, type, content, created_at, storage_mode)
             VALUES ('res', 'file', '/lib/x.png', '2020-01-01T00:00:00Z', 'resource')",
            [],
        )
        .unwrap();
        // fresh 用明确的未来时间：与下方阈值取"当前时刻"之间若跨毫秒，
        // 恰好等于阈值会比较出脆弱边界（测试自身的竞态，与实现无关）。
        conn.execute(
            "INSERT INTO clipboard_records (id, type, content, created_at)
             VALUES ('fresh', 'text', 'fresh-content', ?1)",
            params![(chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339()],
        )
        .unwrap();

        let now_ms = chrono::Utc::now().timestamp_millis();
        let mut stmt = conn
            .prepare(
                "DELETE FROM clipboard_records
                 WHERE created_ms < ?1
                   AND NOT (storage_mode = 'resource')
                 RETURNING id",
            )
            .unwrap();
        let mut deleted: Vec<String> = stmt
            .query_map(params![now_ms], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        drop(stmt);
        deleted.sort();
        assert_eq!(deleted, vec!["old"]);

        let mut remaining: Vec<String> = conn
            .prepare("SELECT id FROM clipboard_records ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        remaining.sort();
        assert_eq!(remaining, vec!["fresh", "res"]);
    }
