    use crate::db::{
        archive_resource_record_to_trash, delete_clipboard_records_internal, ensure_schema,
        list_trash_items_internal, discover_external_resource_files, get_clipboard_records_inner,
        prune_old_records, purge_trash_internal,
        register_delete_in_flight, restore_trash_item_internal, resource_file_id,
        restore_trash_record_matching_name,
        settle_external_resource_changes, sync_resource_library, DbState, RestoreOutcome,
    };
    use crate::db::trash_backend::{fake_count, fake_send};
    use rusqlite::params;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use tauri::Manager;

    const PNG_BYTES: [u8; 84] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
        0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
        0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
        0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
        0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    fn trash_test_app() -> (tauri::App<tauri::test::MockRuntime>, PathBuf) {
        let app = tauri::test::mock_app();
        let library = std::env::temp_dir().join(format!(
            "copy-creator-trash-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&library).unwrap();
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        ensure_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('resource_library_path', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![library.to_string_lossy().as_ref()],
        )
        .unwrap();
        app.manage(DbState {
            conn: Mutex::new(conn),
        });
        (app, library)
    }

    fn insert_external_record(
        app: &tauri::App<tauri::test::MockRuntime>,
        id: &str,
        path: &Path,
        attachments: &[String],
    ) {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO clipboard_records
             (id, type, content, created_at, group_name, storage_mode, resource_path, resource_external, attachments)
             VALUES (?1, 'file', ?2, '2026-09-18T00:00:00Z', '', 'resource', ?2, 1, ?3)",
            params![
                id,
                path.to_string_lossy().as_ref(),
                serde_json::to_string(attachments).unwrap()
            ],
        )
        .unwrap();
    }

    fn record_count(app: &tauri::App<tauri::test::MockRuntime>, id: &str) -> i64 {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM clipboard_records WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .unwrap()
    }

    // 应用内删除资源记录：文件移入系统回收站（fake 中有条目、原位消失）、
    // trash_items 落一行、clipboard_records 无行；恢复后文件回原位、记录
    // 整行回插（分组/备注经 resource_path 与元数据保留）。
    #[test]
    fn deleting_resource_record_trashes_file_and_restore_brings_it_back() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("项目资料");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("报价.pdf");
        std::fs::write(&file, b"pdf").unwrap();
        insert_external_record(&app, "r1", &file, &[]);

        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();

        assert_eq!(record_count(&app, "r1"), 0);
        assert!(!file.exists());
        assert_eq!(fake_count(&file), 1, "文件应移入系统回收站（fake）");
        let items = list_trash_items_internal(&handle).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["file_name"], serde_json::json!("报价.pdf"));
        assert_eq!(items[0]["original_group"], serde_json::json!("项目资料"));
        assert_eq!(items[0]["has_file"], serde_json::Value::Bool(true));
        let trash_id = items[0]["id"].as_str().unwrap().to_string();

        restore_trash_item_internal(&handle, &trash_id).unwrap();

        assert!(file.exists());
        assert_eq!(std::fs::read(&file).unwrap(), b"pdf");
        assert_eq!(fake_count(&file), 0, "恢复后系统回收站条目应随之消失");
        assert_eq!(record_count(&app, "r1"), 1);
        assert!(list_trash_items_internal(&handle).unwrap().is_empty());
    }

    // 回收站往返带上侧表：标注 / 文本历史 / 标签另存 trash_items.side_json
    // （不混进 record_json），删除时随记录行级联清掉，恢复后原样回来——此前
    // 三者一经「删除 → 恢复」即静默丢失。
    #[test]
    fn restore_brings_back_annotations_text_versions_and_tags() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("笔记");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("大纲.md");
        std::fs::write(&file, "第二稿").unwrap();
        insert_external_record(&app, "r1", &file, &[]);
        {
            // 生产库开启外键级联（测试夹具默认没开），侧表随记录行删除。
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
            conn.execute(
                "INSERT INTO resource_annotations
                 (id, record_id, start_offset, length, kind, anchor_text, created_at)
                 VALUES ('ann-1', 'r1', 0, 3, 'highlight', '第二稿', '2026-01-01T00:00:00Z')",
                [],
            )
            .unwrap();
            crate::db::add_text_version(&conn, "r1", "第一稿", "init").unwrap();
            crate::db::add_text_version(&conn, "r1", "第二稿", "edit").unwrap();
            crate::db::set_record_tags_conn(&conn, "r1", &["draft".to_string(), "focus".to_string()]).unwrap();
        }

        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();

        assert_eq!(record_count(&app, "r1"), 0);
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            let side_count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
            assert_eq!(side_count("SELECT COUNT(*) FROM resource_annotations WHERE record_id = 'r1'"), 0, "标注随记录行级联清除");
            assert_eq!(side_count("SELECT COUNT(*) FROM resource_text_versions WHERE record_id = 'r1'"), 0, "文本历史随记录行级联清除");
            assert_eq!(side_count("SELECT COUNT(*) FROM record_tags WHERE record_id = 'r1'"), 0, "标签链接随记录行级联清除");
        }

        let items = list_trash_items_internal(&handle).unwrap();
        assert_eq!(items.len(), 1);
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            let (record_json, side_json): (String, Option<String>) = conn
                .query_row("SELECT record_json, side_json FROM trash_items", [], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .unwrap();
            let parsed: serde_json::Value = serde_json::from_str(&record_json).unwrap();
            assert!(parsed.get("__annotations").is_none(), "侧表不混进 record_json（旧版本二进制仍按旧格式读）");
            let side: serde_json::Value =
                serde_json::from_str(side_json.as_deref().expect("侧表数据落在 side_json")).unwrap();
            assert_eq!(side["tags"], serde_json::json!(["draft", "focus"]));
            assert_eq!(side["text_versions"].as_array().unwrap().len(), 2);
        }
        restore_trash_item_internal(&handle, items[0]["id"].as_str().unwrap()).unwrap();

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let annotation: (i64, i64, String, String) = conn
            .query_row(
                "SELECT start_offset, length, kind, anchor_text FROM resource_annotations WHERE record_id = 'r1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(annotation, (0, 3, "highlight".to_string(), "第二稿".to_string()));
        let mut stmt = conn
            .prepare("SELECT content, source FROM resource_text_versions WHERE record_id = 'r1' ORDER BY rowid")
            .unwrap();
        let versions: Vec<(String, String)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            versions,
            vec![("第一稿".to_string(), "init".to_string()), ("第二稿".to_string(), "edit".to_string())],
            "版本时序保持（旧 → 新）"
        );
        assert_eq!(crate::db::get_record_tags_conn(&conn, "r1").unwrap(), vec!["draft", "focus"]);
    }

    // 文本历史体积预算：超预算的最旧几版不随行携带，带走的仍是完整版本且
    // 时序不变（单条回收站记录不能无上限）。
    #[test]
    fn trash_record_keeps_newest_text_versions_within_budget() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let file = library.join("长文.md");
        std::fs::write(&file, "c").unwrap();
        insert_external_record(&app, "r1", &file, &[]);
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            for (content, source, size) in [("a", "v1", 200 * 1024), ("b", "v2", 100 * 1024), ("c", "v3", 1)] {
                crate::db::add_text_version(&conn, "r1", &content.repeat(size), source).unwrap();
            }
        }

        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let side_json: String = conn
            .query_row(
                "SELECT COALESCE(side_json, '') FROM trash_items WHERE record_id = 'r1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&side_json).unwrap();
        let versions: Vec<&str> = parsed["text_versions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|version| version["source"].as_str().unwrap())
            .collect();
        assert_eq!(versions, vec!["v2", "v3"], "最旧的 200 KB 版超预算不带，其余按时序保留");
    }

    // 历史回收桶遗留（迁移前的旧条目）：恢复走旧桶路径，文件移回原位、
    // 桶目录清理。
    #[test]
    fn legacy_bucket_restore_moves_file_back_to_original() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("doc.txt");
        std::fs::write(&file, b"old").unwrap();

        // 历史形态：trash_items 行 + 库外 sibling 桶内的文件（迁移前状态）。
        let sub = format!(
            "{}-{}",
            chrono::Utc::now().timestamp_millis(),
            uuid::Uuid::new_v4().simple()
        );
        let bucket_file = library
            .parent()
            .unwrap()
            .join(format!(
                ".{}.trash/.trash/{sub}",
                library.file_name().and_then(|n| n.to_str()).unwrap()
            ))
            .join("doc.txt");
        std::fs::create_dir_all(bucket_file.parent().unwrap()).unwrap();
        std::fs::write(&bucket_file, b"old").unwrap();
        {
            let record_json = serde_json::json!({
                "id": "r1", "type": "file", "content": file.to_string_lossy(),
                "created_at": "2026-09-19T00:00:00Z", "group_name": "组",
                "storage_mode": "resource", "resource_path": file.to_string_lossy(),
                "resource_external": 1, "attachments": "[]",
            });
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO trash_items
                 (id, record_id, record_json, file_name, original_group, original_path, trash_dir, trashed_at, trashed_ms)
                 VALUES ('t1', 'r1', ?1, 'doc.txt', '组', ?2, ?3, '2026-09-29T00:00:00Z', 0)",
                params![
                    record_json.to_string(),
                    file.to_string_lossy().as_ref(),
                    format!(".trash/{sub}"),
                ],
            )
            .unwrap();
        }
        std::fs::remove_file(&file).unwrap();

        let trash_id = list_trash_items_internal(&handle).unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        restore_trash_item_internal(&handle, &trash_id).unwrap();

        assert!(file.exists(), "历史桶文件应移回原位");
        assert_eq!(std::fs::read(&file).unwrap(), b"old");
        assert!(!bucket_file.exists(), "桶内副本应清位");
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let stored_path: String = conn
            .query_row(
                "SELECT resource_path FROM clipboard_records WHERE id = 'r1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(Path::new(&stored_path), file.as_path());
    }

    // 恢复三态之 Relinked：入回收站前文件已丢失（仅记录行入桶），库内
    // 别处存在唯一同名文件时，记录改指现存文件（记录跟随文件，不移动
    // 用户整理好的目录结构）。
    #[test]
    fn restore_relinks_to_only_same_named_file_in_library() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("项目资料");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("报价.pdf");
        std::fs::write(&file, b"pdf").unwrap();
        insert_external_record(&app, "r1", &file, &[]);

        // 先删文件制造"文件已不在磁盘"，再入回收站 → 仅记录行入桶。
        std::fs::remove_file(&file).unwrap();
        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();
        let items = list_trash_items_internal(&handle).unwrap();
        assert_eq!(items.len(), 1);
        let trash_id = items[0]["id"].as_str().unwrap().to_string();

        // 库内别处出现唯一同名文件（thumbs 分组）。
        let elsewhere = library.join("thumbs").join("报价.pdf");
        std::fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
        std::fs::write(&elsewhere, b"pdf2").unwrap();

        let outcome = restore_trash_item_internal(&handle, &trash_id).unwrap();
        assert!(matches!(outcome, RestoreOutcome::Relinked));
        // 文件不被移动，记录改指现存文件。
        assert!(elsewhere.exists());
        assert!(!file.exists());
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (content, resource_path): (String, String) = conn
            .query_row(
                "SELECT content, resource_path FROM clipboard_records WHERE id = 'r1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(Path::new(&content), elsewhere.as_path());
        assert_eq!(Path::new(&resource_path), elsewhere.as_path());
    }

    // 恢复三态之 MetadataOnly：文件已丢失且库内无同名候选，仅恢复记录
    // 元数据（保持原路径），outcome 如实标记。
    #[test]
    fn restore_reports_metadata_only_when_file_is_gone() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("丢失.png");
        std::fs::write(&file, b"png").unwrap();
        insert_external_record(&app, "r1", &file, &[]);

        std::fs::remove_file(&file).unwrap();
        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();
        let trash_id = list_trash_items_internal(&handle).unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_string();

        let outcome = restore_trash_item_internal(&handle, &trash_id).unwrap();
        assert!(matches!(outcome, RestoreOutcome::MetadataOnly));
        assert_eq!(record_count(&app, "r1"), 1);
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let stored_path: String = conn
            .query_row(
                "SELECT resource_path FROM clipboard_records WHERE id = 'r1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(Path::new(&stored_path), file.as_path());
        assert!(!file.exists());
    }

    // 三态边界：.trash 无文件但原位已有同名文件（用户后来放了回去），
    // 视同 Restored，不做移动也不改指别处。
    #[test]
    fn restore_counts_existing_original_file_as_restored() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("说明.txt");
        std::fs::write(&file, b"old").unwrap();
        insert_external_record(&app, "r1", &file, &[]);

        std::fs::remove_file(&file).unwrap();
        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();
        let trash_id = list_trash_items_internal(&handle).unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        // 原位被放回同名文件（内容不同）。
        std::fs::write(&file, b"new").unwrap();

        let outcome = restore_trash_item_internal(&handle, &trash_id).unwrap();
        assert!(matches!(outcome, RestoreOutcome::Restored));
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        assert_eq!(record_count(&app, "r1"), 1);
    }


    // 对账安全边界 1：扫描结果为空（库目录缺失/不可读）时禁止清退——
    // 否则挂载异常/目录被外部整移会把整个库的记录一次性清光（真实事故）。
    #[test]
    fn sync_skips_purge_when_library_scan_is_empty() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("a.png");
        std::fs::write(&file, b"png").unwrap();
        insert_external_record(&app, "r1", &file, &[]);

        // 整个库目录消失（挂载/误删场景）：对账必须原样保留记录。
        std::fs::remove_dir_all(&library).unwrap();
        sync_resource_library(&handle);

        assert_eq!(record_count(&app, "r1"), 1);
    }

    // 对账安全边界 2：单次拟清退过半且达阈值时触发安全阀中止，防止
    // 扫描口径异常导致整库清退。
    #[test]
    fn sync_aborts_mass_purge_via_safety_valve() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        for index in 0..12 {
            let file = group_dir.join(format!("f{index}.png"));
            std::fs::write(&file, b"png").unwrap();
            insert_external_record(&app, &format!("r{index}"), &file, &[]);
        }
        // 12 个文件删掉 11 个：拟清退 11/12，触发安全阀，全部保留。
        for index in 0..11 {
            std::fs::remove_file(group_dir.join(format!("f{index}.png"))).unwrap();
        }
        sync_resource_library(&handle);

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let total: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE storage_mode = 'resource'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(total, 12);
    }

    // 对账兜底链路：文件丢失的记录经对账转入应用内回收站（而非硬删除），
    // 恢复时按 metadata_only 如实回插并提示缺失。
    #[test]
    fn sync_moves_dead_records_to_trash_and_restore_reports_missing() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let alive = group_dir.join("存活.png");
        std::fs::write(&alive, b"1").unwrap();
        insert_external_record(&app, "r1", &alive, &[]);
        let dead = group_dir.join("丢失.png");
        std::fs::write(&dead, b"2").unwrap();
        insert_external_record(&app, "r2", &dead, &[]);
        std::fs::remove_file(&dead).unwrap();

        sync_resource_library(&handle);

        // r2 被清退但进入回收站（非硬删除）；r1 不受影响。
        assert_eq!(record_count(&app, "r2"), 0);
        let items = list_trash_items_internal(&handle).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0]["original_path"],
            serde_json::json!(dead.to_string_lossy().to_string())
        );
        let trash_id = items[0]["id"].as_str().unwrap().to_string();

        let outcome = restore_trash_item_internal(&handle, &trash_id).unwrap();
        assert!(matches!(outcome, RestoreOutcome::MetadataOnly));
        assert_eq!(record_count(&app, "r2"), 1);
        assert_eq!(record_count(&app, "r1"), 1);
    }

    // 回归（真实事故 2026-11-26）：按名复活用「路径后缀」匹配，新文件名
    // 只要恰好是任何已归档路径的尾部就被无关回收站行劫持——复活行带旧
    // 路径回库（文件不存在，resource_missing=1），真实文件反而不再建
    // 记录，从此列表上不可见；且「归档→复活」在周期对账里每轮循环。
    // 契约：后缀名不得触发复活；文件名精确等值才复活且必须落位到新文件。
    #[test]
    fn revival_skips_suffix_named_newcomers() {
        let (app, library) = trash_test_app();
        let long_named = library.join("组/移除掉图中所有的水印_并做精修锐化。.png");
        std::fs::create_dir_all(long_named.parent().unwrap()).unwrap();
        std::fs::write(&long_named, b"1").unwrap();
        insert_external_record(&app, "r-long", &long_named, &[]);
        let hashed = library.join("组/reczz28YdCC7mOs0_11.12ai1.mp4");
        std::fs::write(&hashed, b"2").unwrap();
        insert_external_record(&app, "r-hash", &hashed, &[]);
        let numbered = library.join("组/01.png");
        std::fs::write(&numbered, b"3").unwrap();
        insert_external_record(&app, "r-num", &numbered, &[]);
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            archive_resource_record_to_trash(&conn, &library, "r-long", &long_named.to_string_lossy())
                .unwrap();
            archive_resource_record_to_trash(&conn, &library, "r-hash", &hashed.to_string_lossy())
                .unwrap();
            archive_resource_record_to_trash(&conn, &library, "r-num", &numbered.to_string_lossy())
                .unwrap();
        }

        // 三个后缀形新名（真实事故形态：提示词名裁短、散列前缀裁短、
        // 1.png 撞 01.png）都不得复活任何回收站行。
        for newcomer in ["。.png", "11.12ai1.mp4", "1.png"] {
            let path = library.join("新目录").join(newcomer);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"new").unwrap();
            {
                let state = app.state::<DbState>();
                let conn = state.conn.lock().unwrap();
                assert!(
                    !restore_trash_record_matching_name(&conn, &library, &path),
                    "后缀名 {newcomer} 不应复活任何回收站行"
                );
                let trash_left: i64 = conn
                    .query_row("SELECT COUNT(*) FROM trash_items", [], |row| row.get(0))
                    .unwrap();
                assert_eq!(trash_left, 3, "复活失败后回收站行必须原样保留（{newcomer}）");
            }
        }
    }

    #[test]
    fn revival_lands_exact_same_named_record_on_new_path() {
        let (app, library) = trash_test_app();
        let old_dir = library.join("旧组");
        std::fs::create_dir_all(&old_dir).unwrap();
        let old_file = old_dir.join("素材.png");
        std::fs::write(&old_file, b"old").unwrap();
        let record_id = resource_file_id(&old_file);
        insert_external_record(&app, &record_id, &old_file, &[]);
        // 元数据（备注）必须随复活迁移。
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "UPDATE clipboard_records SET resource_note = '备注要保留' WHERE id = ?1",
                params![record_id],
            )
            .unwrap();
            // 归档前置缺失标志（对账真实时序：先标 missing 再清退）。
            conn.execute(
                "UPDATE clipboard_records SET resource_missing = 1 WHERE id = ?1",
                params![record_id],
            )
            .unwrap();
            archive_resource_record_to_trash(&conn, &library, &record_id, &old_file.to_string_lossy())
                .unwrap();
        }

        // 同名文件在另一分组重新出现（重新收集/回贴）。
        let new_dir = library.join("新组");
        std::fs::create_dir_all(&new_dir).unwrap();
        let new_file = new_dir.join("素材.png");
        std::fs::write(&new_file, b"new").unwrap();

        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            assert!(restore_trash_record_matching_name(&conn, &library, &new_file));
            let row: (String, String, String, String, String, i64) = conn
                .query_row(
                    "SELECT id, resource_path, content, group_name, resource_note, resource_missing
                     FROM clipboard_records WHERE storage_mode = 'resource'",
                    [],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                        ))
                    },
                )
                .unwrap();
            let expected_id = resource_file_id(&new_file);
            assert_eq!(row.0, expected_id, "id 必须级联改写到新路径");
            assert_eq!(row.1, new_file.to_string_lossy(), "resource_path 落位新文件");
            assert_eq!(row.2, new_file.to_string_lossy(), "content 同步改写");
            assert_eq!(row.3, "新组", "分组跟随新位置");
            assert_eq!(row.4, "备注要保留", "元数据随复活迁移");
            assert_eq!(row.5, 0, "落位到真实文件必须清除缺失标志");
            let trash_left: i64 = conn
                .query_row("SELECT COUNT(*) FROM trash_items", [], |row| row.get(0))
                .unwrap();
            assert_eq!(trash_left, 0, "复活后回收站行移除");
        }
    }

    #[test]
    fn revival_prefers_newest_trash_row_for_same_name() {
        let (app, library) = trash_test_app();
        // 同名文件历史上归档过两次：必须复活最近一次的元数据。
        let json_for = |note: &str, path: &str| {
            format!(
                r#"{{"id":"x","type":"file","content":"{path}","source_app":"","created_at":"2026-08-01T00:00:00Z","user_api_key":0,"sort_order":1.0,"group_name":"","attachments":"[]","storage_mode":"resource","resource_path":"{path}","resource_note":"{note}","last_used_at":"","use_count":0,"touched_ms":0,"resource_external":1,"pinned":0,"resource_missing":1}}"#
            )
        };
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO trash_items (id, record_id, record_json, file_name, original_group, original_path, trash_dir, trashed_at, trashed_ms)
                 VALUES ('t-old', 'x', ?1, '素材.png', '', ?2, '.trash/old', '2026-08-01T00:00:00Z', 1000)",
                params![json_for("旧版本", "C:/旧/素材.png"), "C:/旧/素材.png"],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO trash_items (id, record_id, record_json, file_name, original_group, original_path, trash_dir, trashed_at, trashed_ms)
                 VALUES ('t-new', 'x', ?1, '素材.png', '', ?2, '.trash/new', '2026-09-01T00:00:00Z', 2000)",
                params![json_for("新版本", "C:/新/素材.png"), "C:/新/素材.png"],
            )
            .unwrap();
        }
        let arriving = library.join("到达组/素材.png");
        std::fs::create_dir_all(arriving.parent().unwrap()).unwrap();
        std::fs::write(&arriving, b"x").unwrap();

        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            assert!(restore_trash_record_matching_name(&conn, &library, &arriving));
            let note: String = conn
                .query_row(
                    "SELECT resource_note FROM clipboard_records WHERE resource_path = ?1",
                    params![arriving.to_string_lossy()],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(note, "新版本", "同名多候选必须复活最近归档的一条");
            let trash_left: i64 = conn
                .query_row("SELECT COUNT(*) FROM trash_items", [], |row| row.get(0))
                .unwrap();
            assert_eq!(trash_left, 1, "只消费被复活的那一行");
        }
    }

    // 端到端回归（真实事故 2026-11-26）：外部把长名文件改名为「原名的
    // 后缀」后，旧记录经对账清退入回收站，新名字文件必须以全新记录正常
    // 入库显示；第二轮对账必须零清退零补录（归档→复活死循环不再存在）。
    #[test]
    fn sync_converges_after_suffix_rename_without_revival_hijack() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let dir = library.join("组");
        std::fs::create_dir_all(&dir).unwrap();
        let old_file = dir.join("reczz28YdCC7mOs0_11.12ai1.mp4");
        std::fs::write(&old_file, b"v1").unwrap();
        insert_external_record(&app, "r-old", &old_file, &[]);

        // 用户在资源管理器里改名：新名字恰为旧名字后缀。
        let new_file = dir.join("11.12ai1.mp4");
        std::fs::rename(&old_file, &new_file).unwrap();

        let (added1, removed1) = sync_resource_library(&handle);
        assert_eq!(removed1, 1, "旧名记录应清退入回收站");
        assert_eq!(added1, 1, "新名文件必须以新记录入库（不得被复活劫持）");
        assert_eq!(record_count(&app, "r-old"), 0);
        let new_record_id = resource_file_id(&new_file);
        assert_eq!(record_count(&app, &new_record_id), 1);

        // 第二轮对账必须收敛：不再有可清退幽灵、不再有可补录新文件。
        let (added2, removed2) = sync_resource_library(&handle);
        assert_eq!((added2, removed2), (0, 0), "对账必须收敛，不得每轮空转");
    }

    // 纯复活轮次的刷新信号：同名文件被清退入回收站后在原路径重新出现，
    // 对账经按名复活让记录回归——必须计入补录数返回 (1, 0)。返回 (0,0)
    // 会让周期对账方不广播刷新，复活结果对 UI 不可见（真实隐患）。
    #[test]
    fn sync_counts_revival_as_added_for_refresh_signal() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let dir = library.join("组");
        std::fs::create_dir_all(&dir).unwrap();
        // 存活文件保扫描非空：库里仅剩死记录时对账按空扫描保护整体跳过。
        let alive = dir.join("在.png");
        std::fs::write(&alive, b"a").unwrap();
        insert_external_record(&app, "r-alive", &alive, &[]);
        let file = dir.join("重传.png");
        std::fs::write(&file, b"v1").unwrap();
        insert_external_record(&app, "r-revive", &file, &[]);
        std::fs::remove_file(&file).unwrap();
        let (added1, removed1) = sync_resource_library(&handle);
        assert_eq!((added1, removed1), (0, 1), "首轮只清退");
        assert_eq!(record_count(&app, "r-revive"), 0);

        // 同名文件在原路径重新出现（重新下载/回贴）。
        std::fs::write(&file, b"v2").unwrap();
        let (added2, removed2) = sync_resource_library(&handle);
        assert_eq!((added2, removed2), (1, 0), "复活必须计入补录数作刷新信号");
        assert_eq!(record_count(&app, "r-revive"), 1, "记录已复活");
        let items = list_trash_items_internal(&handle).unwrap();
        assert!(items.is_empty(), "复活消费回收站行");

        // 复活后第三轮必须收敛。
        let (added3, removed3) = sync_resource_library(&handle);
        assert_eq!((added3, removed3), (0, 0));
    }

    // 回归（真实事故 2026-09-29）：删除 → 恢复后列表整体加载失败。
    // 根因：回插把 NULL 数值列写成空文本，列表按数值读取整批报错。
    // 回归契约：删除 → 全部恢复 → 资源列表必须成功返回全部记录。
    #[test]
    fn restore_then_resource_list_succeeds() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        for index in 0..3 {
            let file = group_dir.join(format!("f{index}.png"));
            std::fs::write(&file, b"png").unwrap();
            insert_external_record(&app, &format!("r{index}"), &file, &[]);
        }
        let ids: Vec<String> = (0..3).map(|index| format!("r{index}")).collect();
        delete_clipboard_records_internal(&handle, &ids).unwrap();

        let items = list_trash_items_internal(&handle).unwrap();
        assert_eq!(items.len(), 3);
        for item in &items {
            restore_trash_item_internal(&handle, item["id"].as_str().unwrap()).unwrap();
        }

        let records = get_clipboard_records_inner(
            &handle,
            None,
            Some(200),
            Some(0),
            Some("resources".to_string()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(records.len(), 3);
    }

    // 兜底闭环 3：同名文件重新入库自动"复活"回收站里的原记录——重新
    // 收集的内容回到原记录（分组/备注保留），不产生孤儿重复行。
    #[test]
    fn discovery_revives_trash_record_for_readded_same_named_file() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let alive = group_dir.join("存活.png");
        std::fs::write(&alive, b"1").unwrap();
        insert_external_record(&app, "r1", &alive, &[]);
        let file = group_dir.join("丢失.png");
        std::fs::write(&file, b"png").unwrap();
        insert_external_record(&app, "r2", &file, &[]);
        std::fs::remove_file(&file).unwrap();
        // 库内仍有存活文件（扫描非空），对账才会执行清退。
        sync_resource_library(&handle);
        assert_eq!(record_count(&app, "r2"), 0);
        assert_eq!(record_count(&app, "r1"), 1);

        // 同名文件在别的分组重新入库 → 原记录自动复活并指向新位置。
        let readded = library.join("新位置").join("丢失.png");
        std::fs::create_dir_all(readded.parent().unwrap()).unwrap();
        std::fs::write(&readded, b"png2").unwrap();
        discover_external_resource_files(&handle, &[readded.clone()]);

        assert_eq!(record_count(&app, "r2"), 1);
        // 锁不可重入：每次查询独立持锁，避免与 list_trash_items_internal 互等。
        let stored: String = {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.query_row(
                "SELECT resource_path FROM clipboard_records WHERE id = 'r2'",
                [],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(Path::new(&stored), readded.as_path());
        assert!(list_trash_items_internal(&handle).unwrap().is_empty());
        let dupes: i64 = {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE resource_path = ?1",
                params![readded.to_string_lossy().to_string()],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(dupes, 1);
    }

    // 兜底根基：回收站在库外——删除后即使整个资源库文件夹被外部清空，
    // 恢复仍能把文件原样放回资源库（历史事故：回收站在库内被连带删除）。
    #[test]
    fn restore_works_even_after_library_folder_wiped_externally() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("证件照.png");
        std::fs::write(&file, PNG_BYTES).unwrap();
        insert_external_record(&app, "r1", &file, &[]);

        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();
        assert!(!file.exists());

        // 模拟用户在文件管理器中清空整个资源库文件夹。
        for entry in std::fs::read_dir(&library).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                std::fs::remove_dir_all(&path).unwrap();
            } else {
                std::fs::remove_file(&path).unwrap();
            }
        }

        let items = list_trash_items_internal(&handle).unwrap();
        assert_eq!(items.len(), 1);
        let outcome =
            restore_trash_item_internal(&handle, items[0]["id"].as_str().unwrap()).unwrap();
        assert!(matches!(outcome, RestoreOutcome::Restored));
        assert!(file.exists());
        assert_eq!(std::fs::read(&file).unwrap(), PNG_BYTES);
        // 组目录一并恢复，记录回到原分组。
        assert!(group_dir.exists());
    }

    // 启动迁移：历史版本放在库内 .trash 的文件改送系统回收站（fake），
    // 旧回收记录无需任何处理即可继续恢复。
    #[test]
    fn legacy_library_trash_migrates_out_of_library() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("迁移.png");
        // 真实历史场景：原位文件已删除（所以副本躺在桶里），原位必须为空，
        // 迁移才能「先回位再送入」并让系统回收站记录到正确的原始路径。

        // 历史形态：记录在回收站，文件位于库内 .trash/<子目录>/。
        let sub = format!(
            "{}-{}",
            chrono::Utc::now().timestamp_millis(),
            uuid::Uuid::new_v4().simple()
        );
        let legacy_file = library.join(".trash").join(&sub).join("迁移.png");
        std::fs::create_dir_all(legacy_file.parent().unwrap()).unwrap();
        std::fs::write(&legacy_file, PNG_BYTES).unwrap();
        {
            let record_json = serde_json::json!({
                "id": "r1",
                "type": "file",
                "content": file.to_string_lossy(),
                "created_at": "2026-09-19T00:00:00Z",
                "group_name": "组",
                "storage_mode": "resource",
                "resource_path": file.to_string_lossy(),
                "resource_external": 1,
                "attachments": "[]",
            });
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO trash_items
                 (id, record_id, record_json, file_name, original_group, original_path, trash_dir, trashed_at, trashed_ms)
                 VALUES ('t1', 'r1', ?1, '迁移.png', '组', ?2, ?3, '2026-09-29T00:00:00Z', 0)",
                params![
                    record_json.to_string(),
                    file.to_string_lossy().as_ref(),
                    format!(".trash/{sub}"),
                ],
            )
            .unwrap();
        }

        crate::db::migrate_trash_out_of_library(&handle);

        // 库内 .trash 已清空；文件改送系统回收站（fake），且迁移是先回位
        // 再送入——系统回收站记录的原始路径与条目一致，恢复匹配才成立。
        assert!(
            !library.join(".trash").exists()
                || std::fs::read_dir(library.join(".trash"))
                    .unwrap()
                    .next()
                    .is_none()
        );
        assert_eq!(
            fake_count(&file),
            1,
            "迁移后文件应在系统回收站（fake）且原始路径为库内原位"
        );

        // 旧回收记录无需处理即可恢复：文件原样回原位。
        let items = list_trash_items_internal(&handle).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["has_file"], serde_json::Value::Bool(true));
        let outcome =
            restore_trash_item_internal(&handle, items[0]["id"].as_str().unwrap()).unwrap();
        assert!(matches!(outcome, RestoreOutcome::Restored));
        assert!(file.exists());
        assert_eq!(std::fs::read(&file).unwrap(), PNG_BYTES);
    }

    // 彻底删除：回收目录与记录行清除，record_json 里的附件一并清理。
    #[test]
    fn purging_removes_trash_dir_and_orphan_attachments() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        // 附件固定在库根 .copy-creator/attachments（与写入侧一致）。
        let attachment_dir = library.join(".copy-creator").join("attachments").join("r1-abc");
        std::fs::create_dir_all(&attachment_dir).unwrap();
        let attachment = attachment_dir.join("image-1.png");
        std::fs::write(&attachment, b"png").unwrap();
        let file = group_dir.join("笔记.md");
        std::fs::write(&file, b"md").unwrap();
        insert_external_record(&app, "r1", &file, &[attachment.to_string_lossy().to_string()]);

        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();
        let trash_id = list_trash_items_internal(&handle).unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_string();

        purge_trash_internal(&handle, Some(&[trash_id])).unwrap();

        assert!(!file.exists());
        assert_eq!(fake_count(&file), 0, "彻底删除应连系统回收站内条目一并清除");
        assert!(!attachment.exists());
        assert!(list_trash_items_internal(&handle).unwrap().is_empty());
        assert_eq!(record_count(&app, "r1"), 0);
    }

    // 过期清理：trashed_ms 超过保留期（默认 30 天）的条目随保留期任务
    // 清除（prune_old_records 即回收站的清理执行点）。
    #[test]
    fn prune_purges_expired_trash_items() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("旧文件.txt");
        std::fs::write(&file, b"old").unwrap();
        insert_external_record(&app, "r1", &file, &[]);
        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();
        assert_eq!(list_trash_items_internal(&handle).unwrap().len(), 1);

        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute("UPDATE trash_items SET trashed_ms = 1000", [])
                .unwrap();
        }

        prune_old_records(&handle).unwrap();

        assert!(list_trash_items_internal(&handle).unwrap().is_empty());
        assert!(!file.exists());
    }

    // 换库后恢复：删除后用户切换了资源库，.trash 留在旧库根——恢复按
    // 多根查找定位回收目录（与 purge 同一口径），文件仍能移回原位。
    // 回归锚点：恢复曾只在当前库根找 .trash，换库后文件滞留旧库无法取回。
    #[test]
    fn restore_locates_trash_dir_in_previous_library_root() {
        let (app, library_a) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library_a.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("跨库.txt");
        std::fs::write(&file, b"cross").unwrap();
        insert_external_record(&app, "r1", &file, &[]);

        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();
        assert!(!file.exists());

        // 模拟 set_resource_library_path 的切换链路：当前根改写为新库，
        // 旧库进历史（resource_library_history）。
        let library_b = std::env::temp_dir().join(format!(
            "copy-creator-trash-switch-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&library_b).unwrap();
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('resource_library_path', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![library_b.to_string_lossy().as_ref()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('resource_library_history', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![serde_json::to_string(&vec![library_a.to_string_lossy().to_string()])
                    .unwrap()],
            )
            .unwrap();
        }

        let trash_id = list_trash_items_internal(&handle).unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        restore_trash_item_internal(&handle, &trash_id).unwrap();

        assert!(file.exists(), "恢复应从历史库根找到回收目录并移回文件");
        assert_eq!(std::fs::read(&file).unwrap(), b"cross");
        assert_eq!(record_count(&app, "r1"), 1);
        assert!(list_trash_items_internal(&handle).unwrap().is_empty());
        std::fs::remove_dir_all(&library_b).ok();
    }
    // 删除入回收站后监听结算不得把已删除路径当外部变更重新裁决。回归
    // 锚点：is_ignored_resource_dir 曾只排除 .copy-creator/thumbs，删除
    // 资源的瞬间 watcher 结算会误处理；文件现已移入系统回收站（fake，
    // 库外），结算看到的是原路径消失——必须按删除进行中守卫跳过。
    #[test]
    fn settle_after_trash_does_not_rediscover_trashed_files() {
        assert!(
            crate::db::is_ignored_resource_dir(std::ffi::OsStr::new(".trash")),
            ".trash 必须在应用自身目录忽略规则内（历史桶遗留兼容）"
        );

        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("报告.pdf");
        std::fs::write(&file, b"pdf").unwrap();
        insert_external_record(&app, "r1", &file, &[]);

        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();
        assert_eq!(fake_count(&file), 1);

        // 模拟 watcher 防抖结束后的结算：源路径已消失（守卫应跳过）。
        crate::db::settle_external_resource_changes(&handle, &[file.clone()]);

        // 锁不可重入：计数与列表查询各自独立持锁（同 record_count 纪律）。
        let count: i64 = {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM clipboard_records", [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(count, 0, "删除后结算不得重建任何记录");
        assert_eq!(
            list_trash_items_internal(&handle).unwrap().len(),
            1,
            "结算不得对删除进行中的路径重复归档"
        );
    }

    // 同名改指（Relinked）时，resource-file 形态 id 必须随路径级联改写
    // ——否则 id 与 resource_path 脱节（真实事故：记录 id 指旧目录、文件
    // 在新位置，以 id 提取路径的删除暂存永远错位）。
    #[test]
    fn relink_rewrites_resource_file_id_to_match_new_path() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let file = library.join("改指.png");
        std::fs::write(&file, b"x").unwrap();
        let record_id = resource_file_id(&file);
        insert_external_record(&app, &record_id, &file, &[]);

        // 对账转存空壳（无桶）后同名文件出现在别处：恢复必然走 Relinked。
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            archive_resource_record_to_trash(&conn, &library, &record_id, &file.to_string_lossy())
                .unwrap();
        }
        std::fs::remove_file(&file).unwrap();
        let moved_dir = library.join("别处");
        std::fs::create_dir_all(&moved_dir).unwrap();
        let moved = moved_dir.join("改指.png");
        std::fs::write(&moved, b"x").unwrap();

        let trash_id = list_trash_items_internal(&handle).unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let outcome = restore_trash_item_internal(&handle, &trash_id).unwrap();
        assert!(matches!(outcome, RestoreOutcome::Relinked));

        let state = app.state::<DbState>();
        // 断言全部走同一把锁内完成：conn 是不可重入 Mutex，持锁期间不得
        // 再调用会重新加锁的辅助函数（如 record_count）。
        let (row_id, row_path, old_rows_left) = {
            let conn = state.conn.lock().unwrap();
            let row: (String, String) = conn
                .query_row(
                    "SELECT id, resource_path FROM clipboard_records WHERE storage_mode = 'resource'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            let old_rows: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM clipboard_records WHERE id = ?1",
                    params![record_id],
                    |row| row.get(0),
                )
                .unwrap();
            (row.0, row.1, old_rows)
        };
        assert_eq!(row_id, resource_file_id(&moved), "id 必须随改指路径级联改写");
        assert_eq!(row_path, moved.to_string_lossy().to_string());
        assert_eq!(old_rows_left, 0, "旧 id 不得残留任何行");
    }

    // 带病库自愈：版本号已前滚但列缺失（真实事故——迁移被启动瞬间锁
    // 冲突打断且静默失败，user_version=2 而 resource_missing 缺列，资源
    // 列表整体加载失败）。ensure_schema 必须以磁盘现状为准补齐列。
    #[test]
    fn ensure_schema_heals_missing_column_with_advanced_version() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        // 手工建 v1 形态的表（无 resource_missing）并把版本号直接写成 2：
        // 模拟迁移版本前滚但 ALTER 实际失败的带病库。
        conn.execute_batch(
            "CREATE TABLE clipboard_records (
                 id TEXT PRIMARY KEY,
                 type TEXT NOT NULL,
                 content TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 pinned INTEGER NOT NULL DEFAULT 0
             );
             PRAGMA user_version = 2;",
        )
        .unwrap();
        ensure_schema(&conn).unwrap();
        let has_column = conn
            .prepare("PRAGMA table_info(clipboard_records)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .flatten()
            .any(|name| name == "resource_missing");
        assert!(has_column, "带病库必须被自愈补齐 resource_missing 列");
    }

    // 删除中注册表的 Windows 路径形态匹配：注册与查询两侧经 watch_path_key
    // 键化后，反斜杠形态与 `\\?\` verbatim 前缀形态必须命中同一键——否则
    // Windows 上删除互斥失效，监听清退竞态防线只在 Linux 生效。
    #[test]
    fn delete_in_flight_keys_match_for_windows_style_paths() {
        use crate::db::resource::{delete_in_flight_contains, register_delete_in_flight, watch_path_key};
        use std::path::Path;
        let path = Path::new(r"C:\Users\w\图片\资源库\a.png");
        let _guard = register_delete_in_flight(vec![path.to_path_buf()]);

        assert!(
            delete_in_flight_contains(&watch_path_key(std::path::Path::new(
                r"C:\Users\w\图片\资源库\a.png"
            ))),
            "同形态路径必须命中"
        );
        assert!(
            delete_in_flight_contains(&watch_path_key(std::path::Path::new(
                r"\\?\C:\Users\w\图片\资源库\a.png"
            ))),
            "verbatim 前缀形态必须被还原后命中"
        );
        assert!(
            !delete_in_flight_contains(&watch_path_key(std::path::Path::new(
                r"C:\Users\w\图片\资源库\b.png"
            ))),
            "不同文件不得误命中"
        );
    }

    // 启动纠偏：历史错位行（id 与 resource_path 不一致的 resource-file
    // 形态）在 ensure_schema 时以 resource_path 为准对齐 id，外键标签表
    // 随同改指。
    #[test]
    fn ensure_schema_realigns_misaligned_resource_file_ids() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        // 模拟历史错位库：id 指旧目录、resource_path 指新位置。
        conn.execute_batch(
            "CREATE TABLE clipboard_records (
                 id TEXT PRIMARY KEY, type TEXT NOT NULL, content TEXT NOT NULL,
                 created_at TEXT NOT NULL, storage_mode TEXT DEFAULT 'database',
                 resource_path TEXT DEFAULT '', pinned INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE api_key_labels (
                 record_id TEXT PRIMARY KEY, key_preview TEXT NOT NULL,
                 service TEXT NOT NULL, created_at TEXT NOT NULL
             );
             INSERT INTO clipboard_records (id, type, content, created_at, storage_mode, resource_path)
             VALUES ('resource-file:/old/错位.png', 'file', '/new/错位.png',
                     '2026-01-01T00:00:00Z', 'resource', '/new/错位.png');
             INSERT INTO api_key_labels (record_id, key_preview, service, created_at)
             VALUES ('resource-file:/old/错位.png', 'sk-x', 'OpenAI', '2026-01-01T00:00:00Z');",
        )
        .unwrap();

        ensure_schema(&conn).unwrap();

        let id: String = conn
            .query_row("SELECT id FROM clipboard_records", [], |row| row.get(0))
            .unwrap();
        assert_eq!(id, "resource-file:/new/错位.png", "主表 id 必须对齐 resource_path");
        let label_id: String = conn
            .query_row("SELECT record_id FROM api_key_labels", [], |row| row.get(0))
            .unwrap();
        assert_eq!(label_id, "resource-file:/new/错位.png", "标签表必须随同改指");
    }

    // 对账持久化缺失标志：文件不在扫描集的记录 resource_missing=1——
    // 安全阀中止清退时记录留在列表，但「文件缺失」必须当天可见，不得
    // 静默；文件在的保持 0。
    #[test]
    fn sync_persists_missing_flags_even_when_safety_valve_aborts() {
        let (app, library) = trash_test_app();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let alive = group_dir.join("在.png");
        std::fs::write(&alive, b"a").unwrap();
        insert_external_record(&app, "r1", &alive, &[]);
        for index in 0..12 {
            let gone = group_dir.join(format!("丢{index}.png"));
            insert_external_record(&app, &format!("m{index}"), &gone, &[]);
        }

        // 安全阀触发（拟清退 12/13 ≥10 且过半）：记录全部保留、不转存，
        // 缺失标志已持久化；返回值按契约携带已标记条数（12）作刷新信号，
        // 周期对账方据此广播前端刷新——缺失徽标当天可见，不得静默。
        let (added, removed) = sync_resource_library(app.handle());
        assert_eq!(added, 0, "安全阀中止时不得有补录外的歧义：本轮无新文件");
        assert_eq!(removed, 12, "返回值必须是已标记条数（刷新信号），不是实清退数");
        let state = app.state::<DbState>();
        let flag = {
            let conn = state.conn.lock().unwrap();
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM clipboard_records", [], |row| row.get(0))
                .unwrap();
            assert_eq!(count, 13, "安全阀应中止清退，记录全部保留");
            let query_flag = |conn: &rusqlite::Connection, id: &str| -> i64 {
                conn.query_row(
                    "SELECT COALESCE(resource_missing, 0) FROM clipboard_records WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .unwrap()
            };
            (
                query_flag(&conn, "r1"),
                query_flag(&conn, "m0"),
                // 锁内不得再调会加锁的内部函数（conn 是不可重入 Mutex）。
                {
                    drop(conn);
                    list_trash_items_internal(&app.handle()).unwrap()
                },
            )
        };
        let (r1_flag, m0_flag, items) = flag;
        assert_eq!(r1_flag, 0, "文件在的记录不得标缺失");
        assert_eq!(m0_flag, 1, "文件缺失的记录必须标缺失");
        assert!(items.is_empty(), "安全阀中止时不得转存回收站");
    }

    // 恢复 Restored 后缺失标志清零：record_json 带回的是入桶前的旧值，
    // 文件实际回位后不得继续显示「文件缺失」。
    #[test]
    fn restore_clears_missing_flag_when_file_back() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let file = library.join("回位.png");
        std::fs::write(&file, b"back").unwrap();
        insert_external_record(&app, "r1", &file, &[]);
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "UPDATE clipboard_records SET resource_missing = 1 WHERE id = 'r1'",
                [],
            )
            .unwrap();
        }

        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();
        let trash_id = list_trash_items_internal(&handle).unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        restore_trash_item_internal(&handle, &trash_id).unwrap();

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let flag: i64 = conn
            .query_row(
                "SELECT COALESCE(resource_missing, 0) FROM clipboard_records WHERE id = 'r1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(flag, 0, "文件已回位，缺失标志必须清零");
    }

    // 回收站条目实体状态如实反映：文件在桶 → has_file=true；对账转存的
    // 占位条目（无桶）→ has_file=false。前端据此标注「文件已丢失」。
    #[test]
    fn trash_item_reports_file_presence() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();

        // 实体条目：文件正常入桶。
        let file = library.join("实体.png");
        std::fs::write(&file, b"data").unwrap();
        insert_external_record(&app, "r1", &file, &[]);
        delete_clipboard_records_internal(&handle, &["r1".to_string()]).unwrap();

        // 占位条目：对账转存，文件本已不在。
        let ghost = library.join("幽灵.png");
        insert_external_record(&app, "r2", &ghost, &[]);
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            archive_resource_record_to_trash(&conn, &library, "r2", &ghost.to_string_lossy())
                .unwrap();
        }

        let items = list_trash_items_internal(&handle).unwrap();
        assert_eq!(items.len(), 2);
        let by_name = |name: &str| {
            items
                .iter()
                .find(|item| item["file_name"] == serde_json::json!(name))
                .unwrap()
        };
        assert_eq!(by_name("实体.png")["has_file"], serde_json::Value::Bool(true));
        assert_eq!(
            by_name("幽灵.png")["has_file"],
            serde_json::Value::Bool(false)
        );
    }

    // 删除结果如实统计：文件在删除之前就已不在磁盘的条目计入
    // files_already_missing，前端得以即时告知「仅删除了记录」，而非等
    // 恢复时才报丢失。
    #[test]
    fn delete_summary_counts_files_already_missing() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let present = library.join("存在.png");
        std::fs::write(&present, b"here").unwrap();
        insert_external_record(&app, "r1", &present, &[]);
        let missing_path = library.join("已丢.png");
        insert_external_record(&app, "r2", &missing_path, &[]);

        let summary = delete_clipboard_records_internal(
            &handle,
            &["r1".to_string(), "r2".to_string()],
        )
        .unwrap();
        assert_eq!(summary.deleted, 2);
        assert_eq!(summary.files_already_missing, 1);
    }

    // 本方案最大收益的钉子：用户在资源管理器里删除文件（进系统回收站）
    // → 对账清退转存占位条目 → 占位条目按原始路径从系统回收站找回文件
    // 真实恢复。此前的占位条目只能 metadata_only，恢复按钮直接禁用。
    #[test]
    fn external_delete_placeholder_restorable_via_system_bin() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let alive = group_dir.join("存活.png");
        std::fs::write(&alive, b"1").unwrap();
        insert_external_record(&app, "r1", &alive, &[]);
        let file = group_dir.join("外部删除.png");
        std::fs::write(&file, b"explorer-deleted").unwrap();
        insert_external_record(&app, "r2", &file, &[]);

        // 资源管理器删除：文件进系统回收站（fake），应用侧只剩记录。
        fake_send(&file);
        assert!(!file.exists());

        // 对账：文件消失 → 记录转存占位条目；系统回收站内有文件 →
        // has_file 如实为 true（前端恢复按钮可点）。
        sync_resource_library(&handle);
        assert_eq!(record_count(&app, "r2"), 0);
        assert_eq!(record_count(&app, "r1"), 1);
        let items = list_trash_items_internal(&handle).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["has_file"], serde_json::Value::Bool(true));
        let trash_id = items[0]["id"].as_str().unwrap().to_string();

        let outcome = restore_trash_item_internal(&handle, &trash_id).unwrap();
        assert!(matches!(outcome, RestoreOutcome::Restored));
        assert!(file.exists(), "文件应从系统回收站恢复回原位");
        assert_eq!(std::fs::read(&file).unwrap(), b"explorer-deleted");
        assert_eq!(record_count(&app, "r2"), 1);
        assert!(list_trash_items_internal(&handle).unwrap().is_empty());
    }

    // 删除进行中的路径（事务已提交、文件尚未移入系统回收站的窗口形态），
    // 监听结算必须双向跳过：不清退（守卫原语义）、也不补录（文件仍存在
    // 会被当外部新文件重建记录，丢元数据——暂存机制移除后由 existing
    // 分支的守卫兜住）。
    #[test]
    fn settle_skips_paths_registered_as_deleting() {
        let (app, library) = trash_test_app();
        let handle = app.handle().clone();
        let group_dir = library.join("组");
        std::fs::create_dir_all(&group_dir).unwrap();
        let file = group_dir.join("进行中.png");
        std::fs::write(&file, b"busy").unwrap();
        let record_id = resource_file_id(&file);
        insert_external_record(&app, &record_id, &file, &[]);

        // 窗口形态：文件仍在原位（未 send），守卫已注册。
        let guard = register_delete_in_flight(vec![file.clone()]);
        settle_external_resource_changes(&handle, &[file.clone()]);
        drop(guard);

        assert_eq!(
            record_count(&app, &record_id),
            1,
            "在册路径的记录不得被监听清退"
        );
        // 关键断言：existing 分支被守卫跳过，文件不得被补录成重复记录。
        let dupes: i64 = {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE resource_path = ?1",
                params![file.to_string_lossy().as_ref()],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(dupes, 1, "在册路径的文件不得被补录成重复记录");
        assert!(list_trash_items_internal(&handle).unwrap().is_empty());
    }
