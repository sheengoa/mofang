// 资源命令行为测试 · 分组树、顺序与增删改移：自 resource_command_tests.rs 按被测主题拆出
//（2026-12-14，守卫规则 31）；测试体与断言零改动，夹具经 resource_command_support 引入。
use super::resource_command_support::*;

    #[test]
    fn resource_groups_return_a_nested_folder_tree() {
        let (_app, root) = test_app();
        std::fs::create_dir_all(root.join("人物三视图/放大后/细节")).unwrap();

        let group = resource_folder_tree(
            &root,
            &root.join("人物三视图"),
            &std::collections::HashMap::new(),
            &std::collections::HashMap::new(),
        )
        .unwrap();
        assert_eq!(group["name"], "人物三视图");
        assert_eq!(group["children"][0]["path"], "人物三视图/放大后");
        assert_eq!(
            group["children"][0]["children"][0]["path"],
            "人物三视图/放大后/细节"
        );
        cleanup(&root);
    }

    #[test]
    fn resource_groups_follow_the_persisted_manual_order() {
        let (app, root) = test_app();
        std::fs::create_dir_all(root.join("甲")).unwrap();
        std::fs::create_dir_all(root.join("乙/子")).unwrap();
        std::fs::create_dir_all(root.join("丙")).unwrap();

        reorder_resource_groups_inner(
            app.handle(),
            vec!["甲".to_string(), "丙".to_string(), "乙".to_string()],
        )
        .unwrap();
        let groups = get_resource_groups_inner(app.handle()).unwrap();
        let names: Vec<&str> = groups
            .iter()
            .skip(1)
            .map(|group| group["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["甲", "丙", "乙"]);
        assert_eq!(groups[3]["children"][0]["path"], "乙/子");

        // 改名与移动后顺序跟随新路径；未登记的新分组排在已登记分组之后。
        update_resource_group_inner(app.handle(), "丙".to_string(), "丁".to_string()).unwrap();
        move_resource_group_inner(app.handle(), "乙".to_string(), "丁".to_string()).unwrap();
        std::fs::create_dir_all(root.join("戊")).unwrap();
        let groups = get_resource_groups_inner(app.handle()).unwrap();
        let names: Vec<&str> = groups
            .iter()
            .skip(1)
            .map(|group| group["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["甲", "丁", "戊"]);
        assert_eq!(groups[2]["children"][0]["path"], "丁/乙");
        assert_eq!(groups[2]["children"][0]["children"][0]["path"], "丁/乙/子");

        // 删除分组后其路径从顺序表中移除。
        delete_resource_group_inner(app.handle(), "丁".to_string()).unwrap();
        let groups = get_resource_groups_inner(app.handle()).unwrap();
        let names: Vec<&str> = groups
            .iter()
            .skip(1)
            .map(|group| group["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["甲", "戊"]);
        cleanup(&root);
    }

    #[test]
    fn nested_group_creation_creates_missing_parents_and_counts_descendants() {
        let (app, root) = test_app();
        let group = root.join("工作资料/角色");
        std::fs::create_dir_all(&group).unwrap();
        let file = group.join("林黛玉.png");
        std::fs::write(&file, [1_u8]).unwrap();
        insert_typed_resource(
            &app,
            "resource-1",
            "file",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );

        let groups = get_resource_groups_inner(app.handle()).unwrap();
        let work = groups.iter().find(|group| group["name"] == "工作资料").unwrap();
        assert_eq!(work["path"], "工作资料");
        assert_eq!(work["count"], 1);
        assert_eq!(work["children"][0]["name"], "角色");
        assert_eq!(work["children"][0]["count"], 1);

        let created = create_resource_group_inner(app.handle(), "工作资料/场景").unwrap();
        assert_eq!(created["name"], "工作资料/场景");
        assert!(root.join("工作资料/场景").is_dir());
        assert!(create_resource_group_inner(app.handle(), "工作资料/场景").is_err());
        cleanup(&root);
    }

    #[test]
    fn renaming_nested_group_updates_paths_and_keeps_top_group() {
        let (app, root) = test_app();
        let file = root.join("工作资料/角色/林黛玉.png");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, [1_u8]).unwrap();
        insert_typed_resource(
            &app,
            "resource-1",
            "file",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );

        update_resource_group_inner(
            app.handle(),
            "工作资料/角色".to_string(),
            "工作资料/人物".to_string(),
        )
        .unwrap();

        let renamed = root.join("工作资料/人物/林黛玉.png");
        assert!(renamed.is_file());
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (group_name, resource_path): (String, String) = conn
            .query_row(
                "SELECT group_name, resource_path FROM clipboard_records WHERE id = 'resource-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(group_name, "工作资料");
        assert_eq!(slash_normalized(&resource_path), slash_normalized(&renamed.to_string_lossy()));
        cleanup(&root);
    }

    #[test]
    fn moving_group_updates_records_and_markdown_depth() {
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
        std::fs::create_dir_all(root.join("项目资料")).unwrap();

        move_resource_group_inner(
            app.handle(),
            "工作资料/角色".to_string(),
            "项目资料".to_string(),
        )
        .unwrap();

        let moved_md = root.join("项目资料/角色/note.md");
        assert!(moved_md.is_file());
        assert!(!md_file.exists());
        // 移动前后都是二级目录，附件链接层级不变。
        let content = std::fs::read_to_string(&moved_md).unwrap();
        assert_eq!(
            content,
            "图：![img](../../.copy-creator/attachments/unit-1/image-1.png)\n"
        );
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (group_name, resource_path): (String, String) = conn
            .query_row(
                "SELECT group_name, resource_path FROM clipboard_records WHERE id = 'resource-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(group_name, "项目资料");
        assert_eq!(
            slash_normalized(&resource_path),
            slash_normalized(&moved_md.to_string_lossy())
        );

        let error = move_resource_group_inner(
            app.handle(),
            "项目资料/角色".to_string(),
            "项目资料/角色/更深层".to_string(),
        )
        .unwrap_err();
        assert!(error.contains("不能把分组移动到"));
        cleanup(&root);
    }

    #[test]
    fn moving_group_updates_image_content_and_video_resource_paths() {
        let (app, root) = test_app();
        let old_dir = root.join("Source").join("Mixed");
        std::fs::create_dir_all(&old_dir).unwrap();
        let image = old_dir.join("cover.png");
        let video = old_dir.join("clip.mp4");
        std::fs::write(&image, [1_u8]).unwrap();
        std::fs::write(&video, [2_u8]).unwrap();
        insert_typed_resource(
            &app,
            "image-record",
            "image",
            image.to_str().unwrap(),
            image.to_str().unwrap(),
        );
        insert_typed_resource(
            &app,
            "video-record",
            "file",
            video.to_str().unwrap(),
            video.to_str().unwrap(),
        );
        std::fs::create_dir_all(root.join("Target")).unwrap();

        move_resource_group_inner(
            app.handle(),
            "Source/Mixed".to_string(),
            "Target".to_string(),
        )
        .unwrap();

        let moved_image = root.join("Target/Mixed/cover.png");
        let moved_video = root.join("Target/Mixed/clip.mp4");
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let image_paths: (String, String) = conn
            .query_row(
                "SELECT content, resource_path FROM clipboard_records WHERE id = 'image-record'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            slash_normalized(&image_paths.0),
            slash_normalized(&moved_image.to_string_lossy())
        );
        assert_eq!(
            slash_normalized(&image_paths.1),
            slash_normalized(&moved_image.to_string_lossy())
        );
        let video_paths: (String, String) = conn
            .query_row(
                "SELECT content, resource_path FROM clipboard_records WHERE id = 'video-record'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            slash_normalized(&video_paths.0),
            slash_normalized(&moved_video.to_string_lossy())
        );
        assert_eq!(
            slash_normalized(&video_paths.1),
            slash_normalized(&moved_video.to_string_lossy())
        );
        cleanup(&root);
    }

    #[test]
    fn moving_group_to_top_level_restores_root_depth() {
        let (app, root) = test_app();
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

        move_resource_group_inner(app.handle(), "工作资料/角色".to_string(), String::new()).unwrap();

        let moved_md = root.join("角色/note.md");
        assert!(moved_md.is_file());
        let content = std::fs::read_to_string(&moved_md).unwrap();
        assert_eq!(
            content,
            "图：![img](../.copy-creator/attachments/unit-1/image-1.png)\n"
        );
        cleanup(&root);
    }

    #[test]
    fn renaming_resource_group_updates_files_and_record_metadata() {
        let (app, root) = test_app();
        let old_path = root.join("Old");
        let nested_path = old_path.join("archive");
        std::fs::create_dir_all(&nested_path).unwrap();
        let file = nested_path.join("copy-creator-resource-1.txt");
        std::fs::write(&file, "resource").unwrap();
        insert_resource(&app, "resource-1", 10.0, "Old", file.to_str().unwrap());

        update_resource_group_inner(app.handle(), "Old".to_string(), "New".to_string()).unwrap();

        let new_file = root.join("New/archive/copy-creator-resource-1.txt");
        assert!(new_file.is_file());
        assert!(!old_path.exists());
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (group_name, resource_path): (String, String) = conn
            .query_row(
                "SELECT group_name, resource_path FROM clipboard_records WHERE id = 'resource-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(group_name, "New");
        assert_eq!(
            slash_normalized(&resource_path),
            slash_normalized(&new_file.to_string_lossy())
        );
        cleanup(&root);
    }

    #[test]
    fn deleting_resource_group_moves_files_updates_markdown_and_clears_metadata() {
        let (app, root) = test_app();
        let group_path = root.join("References");
        let attachments = root.join(".copy-creator/attachments/resource-1-transaction");
        std::fs::create_dir_all(&attachments).unwrap();
        std::fs::create_dir_all(&group_path).unwrap();
        let file = group_path.join("copy-creator-resource-1.md");
        std::fs::write(
            &file,
            "截图\n![截图 1](../.copy-creator/attachments/resource-1-transaction/image-1.png)\n",
        )
        .unwrap();
        insert_resource(
            &app,
            "resource-1",
            10.0,
            "References",
            file.to_str().unwrap(),
        );

        delete_resource_group_inner(app.handle(), "References".to_string()).unwrap();

        let moved_file = root.join("copy-creator-resource-1.md");
        assert!(moved_file.is_file());
        assert!(!group_path.exists());
        assert_eq!(
            std::fs::read_to_string(&moved_file).unwrap(),
            "截图\n![截图 1](.copy-creator/attachments/resource-1-transaction/image-1.png)\n",
        );
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (group_name, resource_path): (String, String) = conn
            .query_row(
                "SELECT group_name, resource_path FROM clipboard_records WHERE id = 'resource-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(group_name.is_empty());
        assert_eq!(resource_path, moved_file.to_string_lossy());
        cleanup(&root);
    }

    #[test]
    fn deleting_resource_group_preserves_nested_paths_and_adjusts_nested_markdown_links() {
        let (app, root) = test_app();
        let group_path = root.join("References");
        let nested_path = group_path.join("archive/deep");
        std::fs::create_dir_all(&nested_path).unwrap();
        let file = nested_path.join("resource.md");
        std::fs::write(
            &file,
            "截图\n![截图 1](../../../.copy-creator/attachments/image-1.png)\n",
        )
        .unwrap();

        delete_resource_group_inner(app.handle(), "References".to_string()).unwrap();

        let moved_file = root.join("archive/deep/resource.md");
        assert!(moved_file.is_file());
        assert_eq!(
            std::fs::read_to_string(moved_file).unwrap(),
            "截图\n![截图 1](../../.copy-creator/attachments/image-1.png)\n",
        );
        assert!(!group_path.exists());
        cleanup(&root);
    }

    #[test]
    fn deleting_resource_group_rolls_back_previous_moves_when_markdown_read_fails() {
        let (app, root) = test_app();
        let group_path = root.join("References");
        std::fs::create_dir_all(&group_path).unwrap();
        let first = group_path.join("01-resource.txt");
        let unreadable_markdown = group_path.join("02-resource.md");
        std::fs::write(&first, "resource").unwrap();
        std::fs::write(&unreadable_markdown, [0xff, 0xfe, 0xfd]).unwrap();

        let error = delete_resource_group_inner(app.handle(), "References".to_string())
            .expect_err("无效 UTF-8 的 Markdown 文件应使分组删除失败");
        assert!(error.contains("读取资源文件失败"));
        assert!(first.is_file());
        assert!(unreadable_markdown.is_file());
        assert!(!root.join("01-resource.txt").exists());
        assert!(root.join("References").is_dir());
        cleanup(&root);
    }

    #[test]
    fn deleting_resource_group_fails_with_contract_prefix_when_root_has_same_name_file() {
        // 删除分组会把内容移入未分组：根目录已有同名文件时必须以码前缀
        // [code:resource_name_exists:clash.txt] 拒绝（前端 parseResourceSaveError
        // 按码提取参数转可行动提示，error_code.rs 与 resourceSaveError.ts 对拍），
        // 分组内容保持原位。
        let (app, root) = test_app();
        let group_path = root.join("References");
        std::fs::create_dir_all(&group_path).unwrap();
        let in_group = group_path.join("clash.txt");
        let at_root = root.join("clash.txt");
        std::fs::write(&in_group, "group").unwrap();
        std::fs::write(&at_root, "root").unwrap();

        let error = delete_resource_group_inner(app.handle(), "References".to_string())
            .expect_err("根目录同名文件应使分组删除失败");
        assert!(error.starts_with("[code:resource_name_exists:clash.txt] "), "实际文案: {error}");
        // 结构化参数与人类文案一致（前端按码切参数，不再拆文案）。
        assert!(error.ends_with("已存在同名文件：clash.txt"));
        assert!(in_group.is_file());
        assert_eq!(std::fs::read_to_string(&at_root).unwrap(), "root");
        assert!(root.join("References").is_dir());
        cleanup(&root);
    }
