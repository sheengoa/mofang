// 资源命令行为测试 · 文件改名与批量移动（id/路径级联）：自 resource_command_tests.rs 按被测主题拆出
//（2026-12-14，守卫规则 31）；测试体与断言零改动，夹具经 resource_command_support 引入。
use super::resource_command_support::*;

    #[test]
    fn external_resource_file_ids_resolve_only_to_files_inside_the_library() {
        let (app, root) = test_app();
        let selected = root.join("selected.bin");
        let retained = root.join("retained.bin");
        std::fs::write(&selected, [1_u8, 2, 3]).unwrap();
        std::fs::write(&retained, [4_u8, 5, 6]).unwrap();
        let resolved =
            resolve_resource_file_path(app.handle(), selected.to_string_lossy().as_ref()).unwrap();
        // 解析结果保持常规形态（无 `\\?\` 扩展前缀），与扫描出的记录路径一致。
        assert_eq!(resolved, simplify_windows_path(&selected.canonicalize().unwrap()));
        std::fs::remove_file(&resolved).unwrap();
        assert!(!selected.exists());
        assert!(retained.exists());
        cleanup(&root);
    }

    #[test]
    fn renaming_resource_file_updates_file_and_record_paths() {
        let (app, root) = test_app();
        let file = root.join("三视图/image_00014_.png");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, [1_u8, 2, 3]).unwrap();
        insert_typed_resource(
            &app,
            "resource-1",
            "image",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );

        let result = rename_resource_file_inner(
            app.handle(),
            "resource-1".to_string(),
            "林黛玉三视图".to_string(),
        )
        .unwrap();

        let renamed = root.join("三视图/林黛玉三视图.png");
        assert!(renamed.is_file());
        assert!(!file.exists());
        assert_eq!(
            slash_normalized(result["resource_path"].as_str().unwrap()),
            slash_normalized(&renamed.to_string_lossy())
        );
        assert_eq!(
            slash_normalized(result["content"].as_str().unwrap()),
            slash_normalized(&renamed.to_string_lossy())
        );
        assert_eq!(result["name"], "林黛玉三视图.png");
        assert_eq!(
            slash_normalized(result["resource_relative_path"].as_str().unwrap()),
            "三视图/林黛玉三视图.png"
        );
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (content, resource_path): (String, String) = conn
            .query_row(
                "SELECT content, resource_path FROM clipboard_records WHERE id = 'resource-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(slash_normalized(&resource_path), slash_normalized(&renamed.to_string_lossy()));
        assert_eq!(slash_normalized(&content), slash_normalized(&renamed.to_string_lossy()));
        cleanup(&root);
    }

    #[test]
    fn renaming_resource_file_keeps_extension_and_rejects_conflicts() {
        let (app, root) = test_app();
        let file = root.join("image_00014_.png");
        std::fs::write(&file, [1_u8, 2, 3]).unwrap();
        insert_typed_resource(
            &app,
            "resource-1",
            "file",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );

        rename_resource_file_inner(
            app.handle(),
            "resource-1".to_string(),
            "林黛玉.PNG".to_string(),
        )
        .unwrap();
        assert!(root.join("林黛玉.png").is_file());
        assert!(!file.exists());

        let second = root.join("second.png");
        std::fs::write(&second, [4_u8, 5, 6]).unwrap();
        insert_typed_resource(
            &app,
            "resource-2",
            "file",
            second.to_str().unwrap(),
            second.to_str().unwrap(),
        );
        let error = rename_resource_file_inner(
            app.handle(),
            "resource-2".to_string(),
            "林黛玉.png".to_string(),
        )
        .unwrap_err();
        // starts_with 锁定码前缀：前端 parseResourceSaveError 按
        // [code:resource_name_exists:<file>] 提取参数并转可行动提示（resourceSaveError.ts）。
        assert!(error.starts_with("[code:resource_name_exists:"), "实际文案: {error}");
        assert!(error.contains("已存在同名文件："), "人类文案必须保留: {error}");
        assert!(second.is_file());
        cleanup(&root);
    }

    #[test]
    fn renaming_discovered_resource_file_updates_promoted_record_and_content() {
        let (app, root) = test_app();
        let discovered = root.join("discovered.png");
        std::fs::write(&discovered, [1_u8, 2, 3]).unwrap();
        let result = rename_resource_file_inner(
            app.handle(),
            resource_file_id(&discovered),
            "新名字.png".to_string(),
        )
        .unwrap();
        let renamed = root.join("新名字.png");
        assert!(renamed.is_file());
        assert_eq!(
            slash_normalized(result["id"].as_str().unwrap()),
            slash_normalized(&resource_file_id(&renamed))
        );
        assert_eq!(
            slash_normalized(result["content"].as_str().unwrap()),
            slash_normalized(&renamed.to_string_lossy())
        );

        let promoted = root.join("promoted.png");
        std::fs::write(&promoted, [4_u8, 5, 6]).unwrap();
        insert_typed_resource(
            &app,
            &resource_file_id(&promoted),
            "file",
            promoted.to_str().unwrap(),
            promoted.to_str().unwrap(),
        );
        rename_resource_file_inner(
            app.handle(),
            resource_file_id(&promoted),
            "已入库.png".to_string(),
        )
        .unwrap();
        assert!(root.join("已入库.png").is_file());
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        // db 托管行的 resource-file 形态 id 随改名级联改写：行挂新路径
        // 派生 id，旧 id 不再对应任何行（与外部重定向/回收站恢复同一语义）。
        let renamed_target = root.join("已入库.png");
        let resource_path: String = conn
            .query_row(
                "SELECT resource_path FROM clipboard_records WHERE id = ?1",
                [&resource_file_id(&renamed_target)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(resource_path, renamed_target.to_string_lossy());
        let old_id_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE id = ?1",
                [&resource_file_id(&promoted)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(old_id_rows, 0);
        cleanup(&root);
    }

    #[test]
    fn renaming_resource_file_rejects_plain_text_but_renames_file_backed_text() {
        let (app, root) = test_app();
        // 资源库文本记录（新建窗口写入的 .txt）：类型是 text，但有对应文件，可改名。
        let file = root.join("note.txt");
        std::fs::write(&file, "正文").unwrap();
        insert_typed_resource(
            &app,
            "text-1",
            "text",
            "正文内容",
            file.to_str().unwrap(),
        );
        let result = rename_resource_file_inner(
            app.handle(),
            "text-1".to_string(),
            "新标题.txt".to_string(),
        )
        .unwrap();
        let renamed = root.join("新标题.txt");
        assert!(renamed.is_file());
        assert!(!file.exists());
        // 正文（content）与标题解耦：改名只动文件名，不改写正文。
        assert_eq!(result["content"], "正文内容");
        let state = app.state::<DbState>();
        let (content, resource_path): (String, String) = {
            let conn = state.conn.lock().unwrap();
            conn.query_row(
                "SELECT content, resource_path FROM clipboard_records WHERE id = 'text-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(content, "正文内容");
        assert_eq!(
            slash_normalized(&resource_path),
            slash_normalized(&renamed.to_string_lossy())
        );
        drop(state);

        // 没有对应文件的纯文本记录：标题来自正文，仍拒绝改名。
        insert_typed_resource(&app, "text-2", "text", "纯文本", "");
        let error = rename_resource_file_inner(
            app.handle(),
            "text-2".to_string(),
            "新标题".to_string(),
        )
        .unwrap_err();
        assert!(error.contains("不支持重命名"));

        let image = root.join("image.png");
        std::fs::write(&image, [1_u8]).unwrap();
        assert!(validate_resource_rename_stem("", Path::new("/tmp/a.png")).is_err());
        assert!(validate_resource_rename_stem("a/b", Path::new("/tmp/a.png")).is_err());
        assert!(validate_resource_rename_stem("a\\b", Path::new("/tmp/a.png")).is_err());
        assert!(validate_resource_rename_stem("CON", Path::new("/tmp/a.png")).is_err());
        assert!(validate_resource_rename_stem(".hidden", Path::new("/tmp/a.png")).is_err());
        assert_eq!(
            validate_resource_rename_stem("三视图.png", Path::new("/tmp/a.png")).unwrap(),
            "三视图"
        );
        assert_eq!(
            validate_resource_rename_stem("  三视图  ", Path::new("/tmp/a.png")).unwrap(),
            "三视图"
        );
        assert_eq!(
            validate_resource_rename_stem("名字", Path::new("/tmp/a.png")).unwrap(),
            "名字"
        );
        // 字符数在 120 字内但 UTF-8 字节数超 NAME_MAX 的名称：给可读错误而非 os error 36
        let long_multibyte = "段".repeat(120);
        assert!(validate_resource_rename_stem(&long_multibyte, Path::new("/tmp/a.png")).is_err());
        let near_limit = "段".repeat(83);
        assert_eq!(
            validate_resource_rename_stem(&near_limit, Path::new("/tmp/a.png")).unwrap(),
            near_limit
        );
        // 保留名按首个点号前的主干判定：带扩展名的 CON.backup 旧整名比对会漏放
        assert!(validate_resource_rename_stem("CON.backup", Path::new("/tmp/a.txt")).is_err());
        cleanup(&root);
    }

    #[test]
    fn renaming_db_backed_resource_file_cascades_path_embedded_id() {
        // 应用内改名必须级联改写 resource-file 形态 id（与外部重定向/回收
        // 站恢复/缺失追溯同一语义）：id 内嵌旧路径的漂移行会让按 id 提取
        // 路径的操作指向旧位置，且新文件落回旧路径时入库 id 撞漂移行被
        // INSERT OR IGNORE 静默吞掉（真实事故：改名后重建同名文件永不
        // 显示）。API Key 标签随 id 随迁，响应携带生效 id 供前端修补。
        let (app, root) = test_app();
        let file = root.join("原名.txt");
        std::fs::write(&file, "内容").unwrap();
        let old_id = resource_file_id(&file);
        insert_typed_resource(
            &app,
            &old_id,
            "file",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO api_key_labels (record_id, label) VALUES (?1, '标签')",
                [&old_id],
            )
            .unwrap();
        }

        let result =
            rename_resource_file_inner(app.handle(), old_id.clone(), "新名".to_string()).unwrap();
        let renamed = root.join("新名.txt");
        assert!(renamed.is_file());
        let new_id = resource_file_id(&renamed);
        assert_eq!(
            slash_normalized(result["id"].as_str().unwrap()),
            slash_normalized(&new_id)
        );

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let resource_path: String = conn
            .query_row(
                "SELECT resource_path FROM clipboard_records WHERE id = ?1",
                [&new_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            slash_normalized(&resource_path),
            slash_normalized(renamed.to_string_lossy().as_ref())
        );
        let old_id_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE id = ?1",
                [&old_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(old_id_rows, 0, "旧 id 不应再对应任何行");
        let label: String = conn
            .query_row(
                "SELECT label FROM api_key_labels WHERE record_id = ?1",
                [&new_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(label, "标签");
        drop(conn);
        drop(state);
        cleanup(&root);
    }

    #[test]
    fn update_resource_record_paths_cascades_id_and_path_rollback_works() {
        // 分组级路径更新按「更新前 resource_path」锚定行并级联改写 id；
        // 回滚用反向路径对（新路径 → 旧路径）可把行改回原位、id 复原
        // ——回滚复用不了级联后的新 id，路径才是跨调用的稳定锚点。
        let (app, root) = test_app();
        let old_file = root.join("旧组/note.txt");
        std::fs::create_dir_all(old_file.parent().unwrap()).unwrap();
        std::fs::write(&old_file, "内容").unwrap();
        let old_id = resource_file_id(&old_file);
        insert_typed_resource(
            &app,
            &old_id,
            "file",
            old_file.to_str().unwrap(),
            old_file.to_str().unwrap(),
        );
        let new_file = root.join("新组/note.txt");
        std::fs::create_dir_all(new_file.parent().unwrap()).unwrap();

        update_resource_record_paths(
            app.handle(),
            &[(
                old_file.to_string_lossy().to_string(),
                new_file.to_string_lossy().to_string(),
            )],
            "新组",
        )
        .unwrap();

        let new_id = resource_file_id(&new_file);
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            let (resource_path, group): (String, String) = conn
                .query_row(
                    "SELECT resource_path, group_name FROM clipboard_records WHERE id = ?1",
                    [&new_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert_eq!(
                slash_normalized(&resource_path),
                slash_normalized(new_file.to_string_lossy().as_ref())
            );
            assert_eq!(group, "新组");
            let old_rows: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM clipboard_records WHERE id = ?1",
                    [&old_id],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(old_rows, 0);
        }

        // 反向路径对回滚：行回到旧路径，id 级联复原。
        update_resource_record_paths(
            app.handle(),
            &[(
                new_file.to_string_lossy().to_string(),
                old_file.to_string_lossy().to_string(),
            )],
            "旧组",
        )
        .unwrap();
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let restored_path: String = conn
            .query_row(
                "SELECT resource_path FROM clipboard_records WHERE id = ?1",
                [&old_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            slash_normalized(&restored_path),
            slash_normalized(old_file.to_string_lossy().as_ref())
        );
        drop(conn);
        drop(state);
        cleanup(&root);
    }

    #[test]
    fn realign_drifted_resource_id_rejects_aligned_and_occupied_targets() {
        // 纠偏只作用于「resource-file 形态且确实错位」的行：已对齐行不动；
        // 目标 id 被其他行占用（大小写变体双行等）时放弃，不制造二次冲突。
        let (app, root) = test_app();
        let file = root.join("kept.txt");
        std::fs::write(&file, "内容").unwrap();
        let aligned_id = resource_file_id(&file);
        insert_typed_resource(
            &app,
            &aligned_id,
            "file",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );
        // 构造漂移行：id 指 missing.txt、路径指 kept.txt——目标 id 已被
        // 对齐行占用，纠偏应放弃（夹具在持锁断言块之外插入，insert 内部
        // 要拿同一把连接锁）。
        let missing = root.join("missing.txt");
        let drifted_id = resource_file_id(&missing);
        insert_typed_resource(
            &app,
            &drifted_id,
            "file",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            assert!(
                !realign_drifted_resource_id(&conn, &aligned_id),
                "已对齐行不纠偏"
            );
            assert!(
                !realign_drifted_resource_id(&conn, &drifted_id),
                "目标 id 被占用时应放弃纠偏"
            );
            // 行未被误改：漂移行仍在原 id 上。
            let still_there: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM clipboard_records WHERE id = ?1",
                    [&drifted_id],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(still_there, 1);
        }
        cleanup(&root);
    }

    #[test]
    fn moving_resource_records_updates_files_records_and_markdown_links() {
        let (app, root) = test_app();
        let attachments = root.join(".copy-creator/attachments/unit-1");
        std::fs::create_dir_all(&attachments).unwrap();
        std::fs::write(attachments.join("image-1.png"), [1_u8]).unwrap();
        let md_file = root.join("工作资料/角色/note.md");
        std::fs::create_dir_all(md_file.parent().unwrap()).unwrap();
        std::fs::write(&md_file, "图：![img](../../.copy-creator/attachments/unit-1/image-1.png)\n")
            .unwrap();
        insert_typed_resource(
            &app,
            "resource-1",
            "file",
            md_file.to_str().unwrap(),
            md_file.to_str().unwrap(),
        );
        let plain_file = root.join("工作资料/plain.txt");
        std::fs::write(&plain_file, "text").unwrap();
        insert_typed_resource(
            &app,
            "resource-2",
            "file",
            plain_file.to_str().unwrap(),
            plain_file.to_str().unwrap(),
        );

        let results = move_resource_records_inner(
            app.handle(),
            vec!["resource-1".to_string(), "resource-2".to_string()],
            String::new(),
        )
        .unwrap();

        assert_eq!(results.len(), 2);
        let moved_md = root.join("note.md");
        let moved_plain = root.join("plain.txt");
        assert!(moved_md.is_file());
        assert!(moved_plain.is_file());
        assert!(!md_file.exists());
        let content = std::fs::read_to_string(&moved_md).unwrap();
        assert_eq!(
            content,
            "图：![img](.copy-creator/attachments/unit-1/image-1.png)\n"
        );

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (group_name, resource_path): (String, String) = conn
            .query_row(
                "SELECT group_name, resource_path FROM clipboard_records WHERE id = 'resource-2'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(group_name, "");
        assert_eq!(slash_normalized(&resource_path), slash_normalized(&moved_plain.to_string_lossy()));
        cleanup(&root);
    }

    #[test]
    fn moving_resource_records_rejects_conflicts_and_rolls_back() {
        let (app, root) = test_app();
        let first = root.join("工作资料/a.txt");
        let second = root.join("工作资料/b.txt");
        std::fs::create_dir_all(first.parent().unwrap()).unwrap();
        std::fs::create_dir_all(root.join("项目资料")).unwrap();
        std::fs::write(&first, "a").unwrap();
        std::fs::write(&second, "b").unwrap();
        std::fs::write(root.join("项目资料/a.txt"), "conflict").unwrap();
        insert_typed_resource(
            &app,
            "resource-1",
            "file",
            first.to_str().unwrap(),
            first.to_str().unwrap(),
        );
        insert_typed_resource(
            &app,
            "resource-2",
            "file",
            second.to_str().unwrap(),
            second.to_str().unwrap(),
        );

        let error = move_resource_records_inner(
            app.handle(),
            vec!["resource-1".to_string(), "resource-2".to_string()],
            "项目资料".to_string(),
        )
        .unwrap_err();
        // 码前缀锁定（同 rename 处注释）：目标分组重名必须可被前端解析。
        assert!(error.starts_with("[code:resource_name_exists:"), "实际文案: {error}");
        assert!(error.contains("已存在同名文件："), "人类文案必须保留: {error}");
        assert!(first.is_file());
        assert!(second.is_file());
        assert!(!root.join("项目资料/b.txt").exists());
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let resource_path: String = conn
            .query_row(
                "SELECT resource_path FROM clipboard_records WHERE id = 'resource-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(resource_path, first.to_string_lossy());
        cleanup(&root);
    }

    #[test]
    fn moving_discovered_resource_files_returns_new_ids() {
        let (app, root) = test_app();
        let discovered = root.join("未入库.png");
        std::fs::write(&discovered, [1_u8]).unwrap();

        let results = move_resource_records_inner(
            app.handle(),
            vec![resource_file_id(&discovered)],
            "工作资料/角色".to_string(),
        )
        .unwrap();

        let moved = root.join("工作资料/角色/未入库.png");
        assert!(moved.is_file());
        assert!(!discovered.exists());
        assert_eq!(results.len(), 1);
        assert_eq!(
            slash_normalized(results[0]["id"].as_str().unwrap()),
            slash_normalized(&resource_file_id(&moved))
        );
        assert_eq!(results[0]["resource_folder"], "工作资料/角色");
        assert_eq!(
            slash_normalized(results[0]["content"].as_str().unwrap()),
            slash_normalized(&moved.to_string_lossy())
        );
        cleanup(&root);
    }

    #[test]
    fn moving_resource_records_into_same_folder_is_a_no_op() {
        let (app, root) = test_app();
        let file = root.join("工作资料/a.txt");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "a").unwrap();
        insert_typed_resource(
            &app,
            "resource-1",
            "file",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );

        let results = move_resource_records_inner(
            app.handle(),
            vec!["resource-1".to_string()],
            "工作资料".to_string(),
        )
        .unwrap();
        assert_eq!(results.len(), 1);
        assert!(file.is_file());
        assert_eq!(
            slash_normalized(results[0]["resource_relative_path"].as_str().unwrap()),
            "工作资料/a.txt"
        );
        cleanup(&root);
    }

    #[test]
    fn moving_resource_records_rejects_duplicate_names_within_selection() {
        let (app, root) = test_app();
        let first = root.join("工作资料/a.txt");
        let second = root.join("项目资料/a.txt");
        std::fs::create_dir_all(first.parent().unwrap()).unwrap();
        std::fs::create_dir_all(second.parent().unwrap()).unwrap();
        std::fs::write(&first, "a").unwrap();
        std::fs::write(&second, "b").unwrap();
        insert_typed_resource(
            &app,
            "resource-1",
            "file",
            first.to_str().unwrap(),
            first.to_str().unwrap(),
        );
        insert_typed_resource(
            &app,
            "resource-2",
            "file",
            second.to_str().unwrap(),
            second.to_str().unwrap(),
        );

        let error = move_resource_records_inner(
            app.handle(),
            vec!["resource-1".to_string(), "resource-2".to_string()],
            "归档".to_string(),
        )
        .unwrap_err();
        // 码前缀锁定（同 rename 处注释）：待移内容互相撞名也走同一码。
        assert!(error.starts_with("[code:resource_name_exists:"), "实际文案: {error}");
        assert!(error.contains("已存在同名文件："), "人类文案必须保留: {error}");
        assert!(first.is_file());
        assert!(second.is_file());
        cleanup(&root);
    }
