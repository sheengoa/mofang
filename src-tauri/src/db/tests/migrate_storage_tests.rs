    use crate::db::{ensure_schema, migrate_storage, migrate_storage_data, set_setting_inner, Connection, DbState};
    use std::sync::Mutex;
    use tauri::Manager;

    fn seed_old_library(old_dir: &std::path::Path) -> std::path::PathBuf {
        std::fs::create_dir_all(old_dir).unwrap();
        let old_db = old_dir.join("data.db");
        let conn = Connection::open(&old_db).unwrap();
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")
            .unwrap();
        ensure_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO clipboard_records (id, type, content, created_at, resource_note, use_count)
             VALUES ('r1', 'text', 'hello', '2026-01-01T00:00:00Z', '备注', 3)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO phrase_groups (id, name, sort_order, created_at, updated_at)
             VALUES ('g1', '分组', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO phrases (id, group_id, title, content, created_at, updated_at)
             VALUES ('p1', 'g1', '标题', '内容', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        drop(conn);
        std::fs::create_dir_all(old_dir.join("images")).unwrap();
        std::fs::write(old_dir.join("images").join("a.png"), b"png-bytes").unwrap();
        old_db
    }

    /// 完整迁移：业务数据逐表复制（含 ensure_schema 增量列）+ 附件目录
    /// 搬迁。回归锚点：迁移实现曾只复制 settings，业务数据被静默丢弃。
    #[test]
    fn migrates_business_data_and_assets_to_new_location() {
        let base = std::env::temp_dir().join(format!(
            "copy-creator-migrate-{}",
            uuid::Uuid::new_v4()
        ));
        let old_dir = base.join("old");
        let new_dir = base.join("new");
        std::fs::create_dir_all(&new_dir).unwrap();
        let old_db = seed_old_library(&old_dir);

        let new_conn = migrate_storage_data(&old_db, &old_dir, &new_dir).unwrap();

        let (note, use_count): (String, i64) = new_conn
            .query_row(
                "SELECT resource_note, use_count FROM clipboard_records WHERE id = 'r1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(note, "备注");
        assert_eq!(use_count, 3);
        let phrase_count: i64 = new_conn
            .query_row("SELECT COUNT(*) FROM phrases", [], |row| row.get(0))
            .unwrap();
        assert_eq!(phrase_count, 1);
        assert_eq!(
            std::fs::read(new_dir.join("images").join("a.png")).unwrap(),
            b"png-bytes".to_vec()
        );
        // 旧库保留作备份，不受迁移影响。
        assert!(old_db.exists());

        let _ = std::fs::remove_dir_all(base);
    }

    /// 重试幂等：上次迁移残留的半成品新库会被清除，重试迁移到同一目录
    /// 得到完整的最新数据，而不是叠加或报 UNIQUE 冲突。
    #[test]
    fn retried_migration_replaces_stale_partial_target() {
        let base = std::env::temp_dir().join(format!(
            "copy-creator-migrate-retry-{}",
            uuid::Uuid::new_v4()
        ));
        let old_dir = base.join("old");
        let new_dir = base.join("new");
        std::fs::create_dir_all(&new_dir).unwrap();
        let old_db = seed_old_library(&old_dir);

        let first = migrate_storage_data(&old_db, &old_dir, &new_dir).unwrap();
        drop(first);

        // 第一次迁移后旧库又新增一条记录，然后向同一目标目录重试。
        {
            let conn = Connection::open(&old_db).unwrap();
            conn.execute(
                "INSERT INTO clipboard_records (id, type, content, created_at)
                 VALUES ('r2', 'text', 'second', '2026-01-02T00:00:00Z')",
                [],
            )
            .unwrap();
        }

        let second = migrate_storage_data(&old_db, &old_dir, &new_dir).unwrap();
        let count: i64 = second
            .query_row("SELECT COUNT(*) FROM clipboard_records", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 2);

        let _ = std::fs::remove_dir_all(base);
    }

    /// 回收站条目随迁移保留（0.4.0 起 trash_items 入迁移清单）；源库是
    /// 0.3.x 旧库（无该表）时跳过该表，迁移整体仍成功。回归锚点：曾因
    /// 清单缺 trash_items 导致迁移后回收站被静默清空；补表后又因缺表
    /// 跳过缺失，旧库迁移直接报"没有共同列"失败。
    #[test]
    fn migrates_trash_items_and_tolerates_missing_source_table() {
        let base = std::env::temp_dir().join(format!(
            "copy-creator-migrate-trash-{}",
            uuid::Uuid::new_v4()
        ));
        let old_dir = base.join("old");
        let new_dir = base.join("new");
        std::fs::create_dir_all(&new_dir).unwrap();
        let old_db = seed_old_library(&old_dir);
        {
            let conn = Connection::open(&old_db).unwrap();
            conn.execute(
                "INSERT INTO trash_items (id, record_json, trash_dir, trashed_at, trashed_ms)
                 VALUES ('t1', '{}', '.trash/1-x', '2026-09-18T00:00:00Z', 1)",
                [],
            )
            .unwrap();
        }

        let new_conn = migrate_storage_data(&old_db, &old_dir, &new_dir).unwrap();
        let trash_count: i64 = new_conn
            .query_row("SELECT COUNT(*) FROM trash_items", [], |row| row.get(0))
            .unwrap();
        assert_eq!(trash_count, 1, "回收站条目应随迁移保留");
        drop(new_conn);

        let old_dir2 = base.join("old2");
        std::fs::create_dir_all(&old_dir2).unwrap();
        let old_db2 = seed_old_library(&old_dir2);
        {
            let conn = Connection::open(&old_db2).unwrap();
            conn.execute("DROP TABLE trash_items", []).unwrap();
        }
        let new_conn2 = migrate_storage_data(&old_db2, &old_dir2, &base.join("new2")).unwrap();
        let record_count: i64 = new_conn2
            .query_row("SELECT COUNT(*) FROM clipboard_records", [], |row| row.get(0))
            .unwrap();
        assert_eq!(record_count, 1, "缺表跳过后其余业务数据照常迁移");

        let _ = std::fs::remove_dir_all(base);
    }

    /// 迁移全程持有库锁：迁移命令已不在 UI 线程执行（守卫规则 32），迁移
    /// 期间界面与后台线程仍在写库。回归锚点：不持锁时，「业务表已复制、
    /// 附件目录仍在搬」的窗口里写进旧库的行，会在切换连接时静默丢失。
    #[test]
    fn migrate_storage_holds_the_db_lock_so_writes_during_migration_survive() {
        let base = std::env::temp_dir().join(format!(
            "mofang-migrate-lock-{}",
            uuid::Uuid::new_v4()
        ));
        let old_dir = base.join("old");
        let new_dir = base.join("new");
        std::fs::create_dir_all(&new_dir).unwrap();
        let old_db = seed_old_library(&old_dir);
        // 附件放足数量，拉开「业务表已复制完、附件目录仍在搬」的时间窗。
        for index in 0..600 {
            std::fs::write(
                old_dir.join("images").join(format!("f{index}.png")),
                vec![7u8; 4096],
            )
            .unwrap();
        }

        let app = tauri::test::mock_app();
        let conn = Connection::open(&old_db).unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('storage_path', ?1)
             ON CONFLICT(key) DO UPDATE SET value = ?1",
            rusqlite::params![old_dir.to_string_lossy()],
        )
        .unwrap();
        app.manage(DbState {
            conn: Mutex::new(conn),
        });

        let migrate_handle = app.handle().clone();
        let new_dir_text = new_dir.to_string_lossy().into_owned();
        let migrator = std::thread::spawn(move || migrate_storage(&migrate_handle, &new_dir_text));
        // 等到附件开始落进新目录（此时业务表已复制完）再发起一次写入。
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let copying = new_dir
                .join("images")
                .read_dir()
                .map(|mut entries| entries.next().is_some())
                .unwrap_or(false);
            if copying {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "迁移未在预期时间内开始搬附件"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let write_handle = app.handle().clone();
        let writer =
            std::thread::spawn(move || set_setting_inner(&write_handle, "late_key", "late"));

        migrator.join().unwrap().unwrap();
        writer.join().unwrap().unwrap();

        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            let active: String = conn
                .query_row("PRAGMA database_list", [], |row| row.get(2))
                .unwrap();
            assert!(
                active.replace('\\', "/").ends_with("/new/data.db"),
                "连接应已切到新库，实际 {active}"
            );
            let late: String = conn
                .query_row(
                    "SELECT value FROM settings WHERE key = 'late_key'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(late, "late", "迁移期间到达的写入必须落在新库");
            let phrase_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM phrases", [], |row| row.get(0))
                .unwrap();
            assert_eq!(phrase_count, 1);
        }
        drop(app);
        let _ = std::fs::remove_dir_all(base);
    }
