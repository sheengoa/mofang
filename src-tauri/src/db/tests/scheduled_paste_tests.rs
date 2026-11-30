    use crate::db::{
        delete_finished_scheduled_paste, list_scheduled_pastes_conn, now_ms,
        pending_scheduled_pastes, prune_finished_scheduled_pastes_conn,
        set_scheduled_paste_status,
        SCHEDULE_HISTORY_LIMIT, SCHEDULE_KIND_PHRASE, SCHEDULE_KIND_TEXT,
        SCHEDULE_STATUS_CANCELLED, SCHEDULE_STATUS_DONE, SCHEDULE_STATUS_FAILED,
        SCHEDULE_STATUS_MISSED, SCHEDULE_STATUS_PENDING,
    };
    use crate::db::{Connection, ScheduledPaste};

    fn memory_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE scheduled_paste (
                id TEXT PRIMARY KEY,
                payload_kind TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                label TEXT NOT NULL DEFAULT '',
                fire_at_ms INTEGER NOT NULL,
                send_enter INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'pending',
                created_at TEXT NOT NULL,
                fired_at TEXT NOT NULL DEFAULT ''
            );",
        )
        .unwrap();
        conn
    }

    fn insert_task(conn: &Connection, id: &str, fire_at_ms: i64, send_enter: bool) -> ScheduledPaste {
        conn.execute(
            "INSERT INTO scheduled_paste
             (id, payload_kind, payload_json, label, fire_at_ms, send_enter, status, created_at, fired_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', '2026-01-01T00:00:00+00:00', '')",
            rusqlite::params![
                id,
                SCHEDULE_KIND_TEXT,
                r#"{"text":"hi"}"#,
                "剪切板 · hi",
                fire_at_ms,
                send_enter as i64,
            ],
        )
        .unwrap();
        pending_scheduled_pastes(conn)
            .unwrap()
            .into_iter()
            .find(|task| task.id == id)
            .unwrap()
    }

    #[test]
    fn pending_lists_only_pending_sorted_by_fire_time() {
        let conn = memory_conn();
        insert_task(&conn, "later", now_ms() + 60_000, false);
        insert_task(&conn, "sooner", now_ms() + 10_000, true);
        // 混入一行已完成历史，不出现在待发清单里。
        insert_task(&conn, "hist", now_ms() - 60_000, false);
        set_scheduled_paste_status(&conn, "hist", SCHEDULE_STATUS_DONE).unwrap();

        let pending = pending_scheduled_pastes(&conn).unwrap();
        let ids: Vec<&str> = pending.iter().map(|task| task.id.as_str()).collect();
        assert_eq!(ids, vec!["sooner", "later"]);
        // 快照字段透传：send_enter 布尔还原、payload_kind 原样。
        assert!(pending[0].send_enter);
        assert_eq!(pending[0].payload_kind, SCHEDULE_KIND_TEXT);
        assert_eq!(pending[0].status, SCHEDULE_STATUS_PENDING);
        assert_eq!(pending[0].fired_at, "");
    }

    #[test]
    fn status_flow_marks_fired_at_for_terminal_states() {
        let conn = memory_conn();
        insert_task(&conn, "t1", now_ms() + 10_000, false);

        // pending → done：写 fired_at。
        assert!(set_scheduled_paste_status(&conn, "t1", SCHEDULE_STATUS_DONE).unwrap());
        let listed = list_scheduled_pastes_conn(&conn).unwrap();
        assert_eq!(listed[0].status, SCHEDULE_STATUS_DONE);
        assert!(!listed[0].fired_at.is_empty());

        // 终态不可再流转（UPDATE 只命中 pending 行）。
        assert!(!set_scheduled_paste_status(&conn, "t1", SCHEDULE_STATUS_FAILED).unwrap());
        // pending → pending 语义非法。
        assert!(set_scheduled_paste_status(&conn, "t1", SCHEDULE_STATUS_PENDING).is_err());
        // 不存在的任务。
        assert!(!set_scheduled_paste_status(&conn, "ghost", SCHEDULE_STATUS_MISSED).unwrap());
    }

    #[test]
    fn cancel_keeps_row_without_fired_at() {
        let conn = memory_conn();
        insert_task(&conn, "t1", now_ms() + 10_000, false);
        assert!(set_scheduled_paste_status(&conn, "t1", SCHEDULE_STATUS_CANCELLED).unwrap());
        let listed = list_scheduled_pastes_conn(&conn).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].status, SCHEDULE_STATUS_CANCELLED);
        assert_eq!(listed[0].fired_at, "");
        assert!(pending_scheduled_pastes(&conn).unwrap().is_empty());
    }

    #[test]
    fn list_orders_pending_first_then_history_desc() {
        let conn = memory_conn();
        let base = now_ms();
        insert_task(&conn, "late-pending", base + 60_000, false);
        insert_task(&conn, "early-pending", base + 10_000, false);
        insert_task(&conn, "old-done", base - 100_000, false);
        insert_task(&conn, "recent-done", base - 10_000, false);
        set_scheduled_paste_status(&conn, "old-done", SCHEDULE_STATUS_DONE).unwrap();
        set_scheduled_paste_status(&conn, "recent-done", SCHEDULE_STATUS_MISSED).unwrap();

        let ids: Vec<String> = list_scheduled_pastes_conn(&conn)
            .unwrap()
            .into_iter()
            .map(|task| task.id)
            .collect();
        // 待发按触发时间升序在前，历史按触发时间降序在后。
        assert_eq!(ids, vec!["early-pending", "late-pending", "recent-done", "old-done"]);
    }

    #[test]
    fn finished_rows_deletable_pending_not() {
        let conn = memory_conn();
        insert_task(&conn, "pending", now_ms() + 10_000, false);
        insert_task(&conn, "failed", now_ms() - 10_000, false);
        set_scheduled_paste_status(&conn, "failed", SCHEDULE_STATUS_FAILED).unwrap();

        // pending 直接删除被拒（先取消），终态可删。
        assert!(!delete_finished_scheduled_paste(&conn, "pending").unwrap());
        assert!(delete_finished_scheduled_paste(&conn, "failed").unwrap());
        assert_eq!(list_scheduled_pastes_conn(&conn).unwrap().len(), 1);
    }

    #[test]
    fn prune_drops_old_history_but_keeps_pending() {
        let conn = memory_conn();
        let base = now_ms();
        insert_task(&conn, "pending-old", base - 30 * 86_400_000, false);
        insert_task(&conn, "done-old", base - 30 * 86_400_000, false);
        insert_task(&conn, "done-fresh", base - 1000, false);
        set_scheduled_paste_status(&conn, "done-old", SCHEDULE_STATUS_DONE).unwrap();
        set_scheduled_paste_status(&conn, "done-fresh", SCHEDULE_STATUS_DONE).unwrap();

        prune_finished_scheduled_pastes_conn(&conn).unwrap();
        let listed = list_scheduled_pastes_conn(&conn).unwrap();
        // 超期历史被删；pending 无论多旧都保留（错过判定归调度器）。
        let ids: Vec<&str> = listed.iter().map(|task| task.id.as_str()).collect();
        assert!(ids.contains(&"pending-old"));
        assert!(ids.contains(&"done-fresh"));
        assert!(!ids.contains(&"done-old"));
    }

    #[test]
    fn prune_enforces_history_limit() {
        let conn = memory_conn();
        let base = now_ms();
        for index in 0..SCHEDULE_HISTORY_LIMIT + 10 {
            let id = format!("h{index}");
            insert_task(&conn, &id, base - 1000 + index, false);
            set_scheduled_paste_status(&conn, &id, SCHEDULE_STATUS_DONE).unwrap();
        }
        prune_finished_scheduled_pastes_conn(&conn).unwrap();
        assert_eq!(list_scheduled_pastes_conn(&conn).unwrap().len() as i64, SCHEDULE_HISTORY_LIMIT);
    }

    #[test]
    fn phrase_kind_round_trips() {
        let conn = memory_conn();
        conn.execute(
            "INSERT INTO scheduled_paste
             (id, payload_kind, payload_json, label, fire_at_ms, send_enter, status, created_at, fired_at)
             VALUES ('p1', ?1, ?2, '快捷输入 · 开场白', ?3, 1, 'pending', '2026-01-01T00:00:00+00:00', '')",
            rusqlite::params![SCHEDULE_KIND_PHRASE, r#"{"text":"{{date}}"}"#, now_ms() + 5000],
        )
        .unwrap();
        let pending = pending_scheduled_pastes(&conn).unwrap();
        assert_eq!(pending[0].payload_kind, SCHEDULE_KIND_PHRASE);
        assert!(pending[0].send_enter);
    }
