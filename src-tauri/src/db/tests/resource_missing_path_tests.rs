// 资源命令行为测试 · 存储回填、缺失重查与追溯重链：自 resource_command_tests.rs 按被测主题拆出
//（2026-12-14，守卫规则 31）；测试体与断言零改动，夹具经 resource_command_support 引入。
use super::resource_command_support::*;

    #[test]
    fn storage_mode_backfill_and_resource_index_are_effective() {
        // 回填：异常路径产生的 NULL storage_mode 迁移后归位 'database'，
        // 保证等值查询与旧 COALESCE 语义一致；索引：资源等值查询命中
        // idx_clipboard_storage_mode 而非全表扫描（SCAN）。
        let (app, root) = test_app();
        insert_resource(&app, "res-a", 1000.0, "", root.join("a.mp4").to_str().unwrap());
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO clipboard_records (id, type, content, created_at, storage_mode)
                 VALUES ('null-mode', 'text', 'x', '2026-08-01T00:00:00Z', NULL)",
                [],
            )
            .unwrap();
            conn.execute_batch(RESOURCE_INDEX_MIGRATION_SQL).unwrap();
            let mode: String = conn
                .query_row(
                    "SELECT storage_mode FROM clipboard_records WHERE id = 'null-mode'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(mode, "database", "NULL storage_mode 应回填为 'database'");

            let plan: String = conn
                .query_row(
                    "EXPLAIN QUERY PLAN SELECT id, resource_path FROM clipboard_records
                     WHERE storage_mode = 'resource'",
                    [],
                    |row| row.get(3),
                )
                .unwrap();
            assert!(
                plan.contains("idx_clipboard_storage_mode") && !plan.contains("SCAN"),
                "资源等值查询应命中索引而非全表扫描: {plan}"
            );
        }
    }

    // ==================== 缺失追溯与清理 ====================

    fn insert_missing_resource(
        app: &tauri::App<tauri::test::MockRuntime>,
        id: &str,
        resource_path: &Path,
        missing: i64,
    ) {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO clipboard_records
             (id, type, content, created_at, group_name, storage_mode, resource_path, resource_missing)
             VALUES (?1, 'file', ?2, '2026-08-01T00:00:00Z', '', 'resource', ?3, ?4)",
            (
                id,
                resource_path.to_string_lossy().as_ref(),
                resource_path.to_string_lossy().as_ref(),
                missing,
            ),
        )
        .unwrap();
    }

    fn resource_missing_flag(app: &tauri::App<tauri::test::MockRuntime>, id: &str) -> Option<i64> {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        conn.query_row(
            "SELECT COALESCE(resource_missing, 0) FROM clipboard_records WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .ok()
    }

    #[test]
    fn recheck_missing_resources_recovers_returned_files_and_reports_rest() {
        let (app, root) = test_app();
        let back = root.join("back.txt");
        std::fs::write(&back, b"back").unwrap();
        let gone = root.join("gone.txt");
        insert_missing_resource(&app, crate::db::resource_file_id(&back).as_str(), &back, 1);
        insert_missing_resource(&app, "uuid-gone", &gone, 1);

        let summary = crate::db::recheck_missing_resources_internal(app.handle()).unwrap();
        assert!(summary.library_accessible);
        assert_eq!(summary.recovered, 1);
        assert_eq!(summary.total_resources, 2);
        assert_eq!(summary.still_missing.len(), 1);
        assert_eq!(summary.still_missing[0].id, "uuid-gone");
        assert_eq!(summary.still_missing[0].name, "gone.txt");
        assert_eq!(
            resource_missing_flag(&app, crate::db::resource_file_id(&back).as_str()),
            Some(0)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn recheck_missing_resources_reports_offline_library() {
        let (app, root) = test_app();
        // 库目录会被 get_resource_library_dir 尝试自动重建，存储离线要用
        // 「无法创建」的路径模拟：让父级是一个文件——mkdir 在两个平台都
        // 必然失败（原 /proc 方案是 Linux 专属，Windows 会建到当前盘符下）。
        let blocker = root.join("not-a-dir");
        std::fs::write(&blocker, b"x").unwrap();
        let offline_root = blocker.join("library");
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "UPDATE settings SET value = ?1 WHERE key = 'resource_library_path'",
                [offline_root.to_string_lossy().as_ref()],
            )
            .unwrap();
        }
        let gone = root.join("gone.txt");
        insert_missing_resource(&app, "uuid-gone", &gone, 1);

        let summary = crate::db::recheck_missing_resources_internal(app.handle()).unwrap();
        assert!(!summary.library_accessible);
        assert_eq!(summary.recovered, 0);
        assert_eq!(summary.still_missing.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trace_candidates_list_all_same_named_library_files() {
        let (app, root) = test_app();
        let lost = root.join("lost");
        std::fs::create_dir_all(&lost).unwrap();
        let backup_a = root.join("备用");
        std::fs::create_dir_all(&backup_a).unwrap();
        let backup_b = root.join("归档");
        std::fs::create_dir_all(&backup_b).unwrap();
        let same_a = backup_a.join("A组.mp4");
        let same_b = backup_b.join("A组.mp4");
        std::fs::write(&same_a, [1]).unwrap();
        std::fs::write(&same_b, [2]).unwrap();
        let missing_path = lost.join("A组.mp4");
        insert_missing_resource(
            &app,
            crate::db::resource_file_id(&missing_path).as_str(),
            &missing_path,
            1,
        );

        let record_id = crate::db::resource_file_id(&missing_path);
        let mut candidates =
            crate::db::find_resource_trace_candidates_internal(app.handle(), record_id.as_str())
                .unwrap();
        candidates.sort();
        let mut expected = vec![
            same_a.to_string_lossy().to_string(),
            same_b.to_string_lossy().to_string(),
        ];
        expected.sort();
        assert_eq!(candidates, expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trace_relink_rewrites_id_path_and_clears_missing_flag() {
        let (app, root) = test_app();
        let old_dir = root.join("A组");
        std::fs::create_dir_all(&old_dir).unwrap();
        let old_path = old_dir.join("B组02.mp4");
        let old_id = crate::db::resource_file_id(&old_path);
        insert_missing_resource(&app, old_id.as_str(), &old_path, 1);

        let backup_dir = root.join("备用");
        std::fs::create_dir_all(&backup_dir).unwrap();
        let target = backup_dir.join("B组02.mp4");
        std::fs::write(&target, [9]).unwrap();
        // 目标路径上先有一条自动发现的幽灵行（同一文件被建了新记录）。
        let ghost_id = crate::db::resource_file_id(&target);
        insert_missing_resource(&app, ghost_id.as_str(), &target, 0);

        // 旧 id 上挂一条划选标注：id 级联改写必须经外键随迁标注
        // （resource_annotations ON UPDATE CASCADE + 连接外键开关）。
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute_batch(
                "PRAGMA foreign_keys=ON;
                 CREATE TABLE resource_annotations (
                     id TEXT PRIMARY KEY,
                     record_id TEXT NOT NULL,
                     start_offset INTEGER NOT NULL,
                     length INTEGER NOT NULL,
                     kind TEXT NOT NULL,
                     anchor_text TEXT NOT NULL,
                     created_at TEXT NOT NULL,
                     FOREIGN KEY (record_id) REFERENCES clipboard_records(id)
                         ON DELETE CASCADE ON UPDATE CASCADE
                 );",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO resource_annotations
                 (id, record_id, start_offset, length, kind, anchor_text, created_at)
                 VALUES ('ann-1', ?1, 0, 3, 'bold', 'B组', '2026-08-01T00:00:00Z')",
                [old_id.as_str()],
            )
            .unwrap();
        }

        let result = crate::db::trace_relink_resource_internal(
            app.handle(),
            old_id.as_str(),
            target.to_string_lossy().as_ref(),
        )
        .unwrap();
        assert_eq!(result["id"], ghost_id);
        assert_eq!(result["resource_path"], target.to_string_lossy().as_ref());
        assert_eq!(slash_normalized(result["resource_relative_path"].as_str().unwrap()), "备用/B组02.mp4");

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        // 幽灵行让位：同路径只剩重链后的一行，携带旧记录的身份重写。
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE resource_path = ?1",
                [target.to_string_lossy().as_ref()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        drop(conn);
        assert_eq!(
            resource_missing_flag(&app, ghost_id.as_str()),
            Some(0),
            "重链后缺失标志必须清零"
        );
        // 标注随 id 迁移：旧 id 下不再有标注，新 id 恰好一条。
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            let old_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM resource_annotations WHERE record_id = ?1",
                    [old_id.as_str()],
                    |row| row.get(0),
                )
                .unwrap();
            let new_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM resource_annotations WHERE record_id = ?1",
                    [ghost_id.as_str()],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!((old_count, new_count), (0, 1), "标注必须随 id 级联迁移");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trace_relink_copies_external_file_into_record_group_with_suffix() {
        let (app, root) = test_app();
        let group_dir = root.join("分组1");
        std::fs::create_dir_all(&group_dir).unwrap();
        let old_path = group_dir.join("video.mp4");
        let old_id = crate::db::resource_file_id(&old_path);
        insert_missing_resource(&app, old_id.as_str(), &old_path, 1);

        let external_dir = root.parent().unwrap().join("trace-external-src");
        std::fs::create_dir_all(&external_dir).unwrap();
        let external = external_dir.join("video.mp4");
        std::fs::write(&external, [7]).unwrap();

        // 无冲突：复制入原分组原文件名。
        let result = crate::db::trace_relink_resource_internal(
            app.handle(),
            old_id.as_str(),
            external.to_string_lossy().as_ref(),
        )
        .unwrap();
        assert!(old_path.is_file(), "库外文件必须复制入库");
        assert!(external.is_file(), "用户选中的原文件必须保留");
        assert_eq!(slash_normalized(result["resource_relative_path"].as_str().unwrap()), "分组1/video.mp4");
        assert_eq!(resource_missing_flag(&app, old_id.as_str()), Some(0));

        // 同名冲突：自动加序号，记录跟随最终落位路径。
        let old_path2 = group_dir.join("clip.mp4");
        let old_id2 = crate::db::resource_file_id(&old_path2);
        insert_missing_resource(&app, old_id2.as_str(), &old_path2, 1);
        std::fs::write(&old_path2, b"occupied").unwrap();
        let external2 = external_dir.join("clip.mp4");
        std::fs::write(&external2, [3]).unwrap();
        let result2 = crate::db::trace_relink_resource_internal(
            app.handle(),
            old_id2.as_str(),
            external2.to_string_lossy().as_ref(),
        )
        .unwrap();
        let final_relative = result2["resource_relative_path"].as_str().unwrap();
        assert_eq!(slash_normalized(final_relative), "分组1/clip (1).mp4");
        assert!(group_dir.join("clip (1).mp4").is_file());
        assert_eq!(
            resource_missing_flag(&app, result2["id"].as_str().unwrap()),
            Some(0)
        );

        // 非缺失记录拒绝重链。
        let alive = group_dir.join("alive.txt");
        std::fs::write(&alive, b"x").unwrap();
        let alive_id = crate::db::resource_file_id(&alive);
        insert_missing_resource(&app, alive_id.as_str(), &alive, 0);
        assert!(
            crate::db::trace_relink_resource_internal(
                app.handle(),
                alive_id.as_str(),
                external.to_string_lossy().as_ref()
            )
            .is_err()
        );

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&external_dir);
    }
