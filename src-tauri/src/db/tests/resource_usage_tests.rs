// 资源命令行为测试 · 使用触达（整组/剪贴板/短语）：自 resource_command_tests.rs 按被测主题拆出
//（2026-12-14，守卫规则 31）；测试体与断言零改动，夹具经 resource_command_support 引入。
use super::resource_command_support::*;

    #[test]
    fn touch_resource_group_usage_covers_nested_subgroups_only() {
        let (app, root) = test_app();
        let mut paths = Vec::new();
        for relative in ["a/one.txt", "a/b/two.txt", "c/three.txt"] {
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, [1_u8, 2, 3]).unwrap();
            paths.push(path);
        }
        // discovered.png 只存在于文件系统（未入库），库中无对应行。
        // 逐级 join 保证与扫描器产物的路径形态一致。
        let discovered = root.join("a").join("discovered.png");
        std::fs::write(&discovered, [1_u8, 2, 3]).unwrap();
        insert_resource(&app, "in-a", 1.0, "a", paths[0].to_str().unwrap());
        insert_resource(&app, "in-a-b", 2.0, "a", paths[1].to_str().unwrap());
        insert_resource(&app, "in-c", 3.0, "c", paths[2].to_str().unwrap());

        crate::db::touch_resource_group_usage_internal(app.handle(), "a").unwrap();

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let touched: Vec<String> = conn
            .prepare("SELECT id FROM clipboard_records WHERE COALESCE(last_used_at, '') <> ''")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        // 未入库的 discovered.png 应被补建记录并计入；c 分组不受影响。
        assert_eq!(
            touched,
            vec![
                "in-a".to_string(),
                "in-a-b".to_string(),
                crate::db::resource_file_id(&discovered)
            ]
        );
        cleanup(&root);
    }

    #[test]
    fn touch_clipboard_usage_promotes_discovered_resource() {
        // 单击粘贴未入库资源（resource-file: 虚拟 id）也应计入「最近使用」。
        let (app, root) = test_app();
        let file = root.join("gpt-image.png");
        std::fs::write(&file, [1_u8, 2, 3]).unwrap();
        let id = resource_file_id(&file);

        crate::db::touch_clipboard_usage_internal(app.handle(), &[id.clone()]).unwrap();

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (storage_mode, resource_path): (String, String) = conn
            .query_row(
                "SELECT storage_mode, resource_path FROM clipboard_records WHERE id = ?1",
                [&id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(storage_mode, "resource");
        assert_eq!(resource_path, file.to_string_lossy());
        let last_used_at: String = conn
            .query_row(
                "SELECT last_used_at FROM clipboard_records WHERE id = ?1",
                [&id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!last_used_at.is_empty());
        cleanup(&root);
    }

    #[test]
    fn touch_clipboard_usage_updates_recorded_resource_file_by_primary_key() {
        // 已入库的库内文件（id 即 resource-file: 形态）：主键命中直接更新，
        // 不走路径解析与全表扫，也不得补建出同一文件的第二行。
        let (app, root) = test_app();
        let file = root.join("recorded.png");
        std::fs::write(&file, [1_u8, 2, 3]).unwrap();
        let id = resource_file_id(&file);
        insert_resource(&app, &id, 1.0, "", file.to_str().unwrap());

        crate::db::touch_clipboard_usage_internal(app.handle(), &[id.clone()]).unwrap();
        crate::db::touch_clipboard_usage_internal(app.handle(), &[id.clone()]).unwrap();

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (rows, use_count): (i64, i64) = conn
            .query_row(
                "SELECT COUNT(*), MAX(COALESCE(use_count, 0)) FROM clipboard_records
                 WHERE resource_path = ?1",
                [file.to_str().unwrap()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(rows, 1, "不得补建出第二行");
        assert_eq!(use_count, 2);
        cleanup(&root);
    }

    #[test]
    fn touch_clipboard_usage_reuses_existing_record_by_path() {
        // 文件已有一条用户侧 id 的记录（非 resource-file 形态），按
        // resource-file 虚拟 id 粘贴时：主键未命中 → 按路径复用既有记录，
        // 不补建出同一文件的第二行。
        let (app, root) = test_app();
        let file = root.join("shared.png");
        std::fs::write(&file, [1_u8, 2, 3]).unwrap();
        insert_resource(&app, "user-id", 1.0, "", file.to_str().unwrap());

        crate::db::touch_clipboard_usage_internal(app.handle(), &[resource_file_id(&file)]).unwrap();

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE resource_path = ?1",
                [file.to_str().unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(rows, 1, "同一文件不得出现两行");
        let use_count: i64 = conn
            .query_row(
                "SELECT COALESCE(use_count, 0) FROM clipboard_records WHERE id = 'user-id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(use_count, 1, "使用次数记在既有记录上");
        cleanup(&root);
    }

    #[test]
    fn touch_clipboard_usage_increments_use_count_and_touched_ms() {
        // 使用次数与最近使用毫秒时间戳随 touch 自增，供内容列表排序偏好使用。
        let (app, root) = test_app();
        let file = root.join("used-twice.png");
        std::fs::write(&file, [1_u8, 2, 3]).unwrap();
        let id = resource_file_id(&file);

        crate::db::touch_clipboard_usage_internal(app.handle(), &[id.clone()]).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        crate::db::touch_clipboard_usage_internal(app.handle(), &[id.clone()]).unwrap();

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (use_count, touched_ms): (i64, i64) = conn
            .query_row(
                "SELECT use_count, touched_ms FROM clipboard_records WHERE id = ?1",
                [&id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(use_count, 2);
        assert!(touched_ms > 0);
        cleanup(&root);
    }

    #[test]
    fn touch_phrase_usage_increments_use_count() {
        let (app, root) = test_app();
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute_batch(
                "CREATE TABLE phrase_groups (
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
                     use_count INTEGER DEFAULT 0
                 );",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO phrase_groups (id, name, created_at, updated_at)
                 VALUES ('g1', '分组', '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO phrases (id, group_id, title, content, created_at, updated_at)
                 VALUES ('p1', 'g1', '备注', '内容', '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z')",
                [],
            )
            .unwrap();
        }
        crate::db::touch_phrase_usage_internal(app.handle(), "p1").unwrap();
        crate::db::touch_phrase_usage_internal(app.handle(), "p1").unwrap();

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (use_count, last_used_at): (i64, String) = conn
            .query_row(
                "SELECT use_count, last_used_at FROM phrases WHERE id = 'p1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(use_count, 2);
        assert!(!last_used_at.is_empty());
        cleanup(&root);
    }
