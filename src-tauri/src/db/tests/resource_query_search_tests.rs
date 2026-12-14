// 资源命令行为测试 · 列表查询与搜索：自 resource_command_tests.rs 按被测主题拆出
//（2026-12-14，守卫规则 31）；测试体与断言零改动，夹具经 resource_command_support 引入。
use super::resource_command_support::*;

    #[test]
    fn resource_record_query_returns_without_reentrant_database_lock() {
        let (app, root) = test_app();
        let group = root.join("References");
        std::fs::create_dir_all(&group).unwrap();
        let path = group.join("copy-creator-resource-1.txt");
        std::fs::write(&path, "resource").unwrap();
        insert_resource(
            &app,
            "resource-1",
            10.0,
            "References",
            path.to_str().unwrap(),
        );

        let handle = app.handle().clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = get_clipboard_records_inner(
                &handle,
                None,
                Some(120),
                Some(0),
                Some("resources".to_string()),
                Some("References".to_string()),
        None,
    );
            sender.send(result).unwrap();
        });
        let records = receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("资源列表查询不应因重复获取数据库锁而阻塞")
            .unwrap();

        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["resource_group"], "References");
        cleanup(&root);
    }

    #[test]
    fn resource_group_filter_supports_pagination_and_ungrouped_records() {
        let (app, root) = test_app();
        let group = root.join("References");
        std::fs::create_dir_all(&group).unwrap();
        let root_path = root.join("copy-creator-resource-root.txt");
        let first_group_path = group.join("copy-creator-resource-first.txt");
        let second_group_path = group.join("copy-creator-resource-second.txt");
        for path in [&root_path, &first_group_path, &second_group_path] {
            std::fs::write(path, "resource").unwrap();
        }
        insert_resource(&app, "root", 30.0, "", root_path.to_str().unwrap());
        insert_resource(
            &app,
            "first",
            20.0,
            "References",
            first_group_path.to_str().unwrap(),
        );
        insert_resource(
            &app,
            "second",
            10.0,
            "References",
            second_group_path.to_str().unwrap(),
        );

        let handle = app.handle().clone();
        let page = get_clipboard_records_inner(
            &handle,
            None,
            Some(1),
            Some(1),
            Some("resources".to_string()),
            Some("References".to_string()),
        None,
    )
        .unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0]["id"], "second");

        let ungrouped = get_clipboard_records_inner(
            &handle,
            None,
            Some(120),
            Some(0),
            Some("resources".to_string()),
            Some(String::new()),
        None,
    )
        .unwrap();
        assert_eq!(
            ungrouped
                .iter()
                .map(|record| &record["id"])
                .collect::<Vec<_>>(),
            vec![&serde_json::json!("root")]
        );
        cleanup(&root);
    }

    #[test]
    fn resource_folder_filter_includes_only_the_selected_folder_and_its_descendants() {
        let (app, root) = test_app();
        let selected = root.join("References/archive");
        std::fs::create_dir_all(selected.join("deep")).unwrap();
        let selected_file = selected.join("selected.txt");
        let descendant_file = selected.join("deep/descendant.txt");
        let sibling_file = root.join("References/other.txt");
        for path in [&selected_file, &descendant_file, &sibling_file] {
            std::fs::write(path, "resource").unwrap();
        }
        insert_resource(
            &app,
            "selected",
            30.0,
            "References",
            selected_file.to_str().unwrap(),
        );
        insert_resource(
            &app,
            "descendant",
            20.0,
            "References",
            descendant_file.to_str().unwrap(),
        );
        insert_resource(
            &app,
            "sibling",
            10.0,
            "References",
            sibling_file.to_str().unwrap(),
        );

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(120),
            Some(0),
            Some("resources".to_string()),
            Some("References/archive".to_string()),
            None,
        )
        .unwrap();

        assert_eq!(
            records
                .iter()
                .map(|record| record["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["selected", "descendant"]
        );
        assert!(records
            .iter()
            .all(|record| record["resource_group"] == "References"));
        cleanup(&root);
    }

    #[test]
    fn resource_note_is_searchable_for_database_records() {
        let (app, root) = test_app();
        let file = root.join("copy-creator-noted.txt");
        std::fs::write(&file, "resource").unwrap();
        insert_resource(&app, "noted", 30.0, "", file.to_str().unwrap());

        let saved = set_resource_note_inner(app.handle(), "noted".to_string(), " 林黛玉 三视图 ".to_string())
            .unwrap();
        assert_eq!(saved, "林黛玉 三视图");

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            Some("林黛玉".to_string()),
            Some(120),
            Some(0),
            Some("resources".to_string()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            records
                .iter()
                .map(|record| record["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["noted"]
        );
        assert_eq!(records[0]["resource_note"], "林黛玉 三视图");

        let none = get_clipboard_records_inner(
            &app.handle().clone(),
            Some("贾宝玉".to_string()),
            Some(120),
            Some(0),
            Some("resources".to_string()),
            None,
        None,
    )
        .unwrap();
        assert!(none.is_empty());
        cleanup(&root);
    }

    #[test]
    fn resource_note_creates_a_record_for_a_discovered_file() {
        let (app, root) = test_app();
        let file = root.join("discovered.mp4");
        std::fs::write(&file, "video").unwrap();
        let id = resource_file_id(&file);

        let saved = set_resource_note_inner(app.handle(), id.clone(), "雨夜车站".to_string()).unwrap();
        assert_eq!(saved, "雨夜车站");

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            Some("雨夜车站".to_string()),
            Some(120),
            Some(0),
            Some("resources".to_string()),
            None,
        None,
    )
        .unwrap();
        assert_eq!(records.len(), 1, "补建记录后不应与扫描结果重复");
        assert_eq!(records[0]["id"].as_str().unwrap(), id);
        assert_eq!(records[0]["storage_mode"], "resource");
        assert_eq!(records[0]["resource_note"], "雨夜车站");

        let cleared = set_resource_note_inner(app.handle(), id, "  ".to_string()).unwrap();
        assert_eq!(cleared, "");
        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            Some("雨夜车站".to_string()),
            Some(120),
            Some(0),
            Some("resources".to_string()),
            None,
        None,
    )
        .unwrap();
        assert!(records.is_empty());
        cleanup(&root);
    }

    /// 搜索并返回命中的记录 id 列表（资源分类，全量页）。
    fn search_resource_ids(
        app: &tauri::App<tauri::test::MockRuntime>,
        query: &str,
    ) -> Vec<String> {
        get_clipboard_records_inner(
            &app.handle().clone(),
            Some(query.to_string()),
            Some(120),
            Some(0),
            Some("resources".to_string()),
            None,
            None,
        )
        .unwrap()
        .iter()
        .map(|record| record["id"].as_str().unwrap().to_string())
        .collect()
    }

    #[test]
    fn resource_search_matches_file_backed_text_content() {
        // 文件承载文本（启动归一/详情页编辑后的形态：type=file、
        // content=路径）正文句中关键词必须命中——此前搜索只匹配 DB
        // 字段，正文搬进文件即失联，正是「有时搜得到、有时搜不到」的
        // 根因。刚入库形态（type=text、content 暂存全文）为回归对照。
        let (app, root) = test_app();
        let file = root.join("copy-creator-zhangsan.txt");
        std::fs::write(&file, "第一行铺垫\n这一段由张三负责收尾\n第三行无关").unwrap();
        insert_typed_resource(
            &app,
            "zhangsan",
            "file",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );
        let fresh = root.join("copy-creator-fresh.txt");
        std::fs::write(&fresh, "占位").unwrap();
        insert_typed_resource(
            &app,
            "fresh",
            "text",
            "这一段由李四负责收尾",
            fresh.to_str().unwrap(),
        );

        assert_eq!(search_resource_ids(&app, "张三"), vec!["zhangsan"]);
        assert_eq!(search_resource_ids(&app, "李四"), vec!["fresh"]);
        assert!(search_resource_ids(&app, "王五").is_empty());
        cleanup(&root);
    }

    #[test]
    fn resource_search_rereads_file_after_external_rewrite() {
        // 正文缓存键含大小+修改毫秒：外部程序改写文件后新词立即可搜，
        // 不存在「索引过期漏命中」。
        let (app, root) = test_app();
        let file = root.join("copy-creator-rewrite.txt");
        std::fs::write(&file, "初始内容没有关键词").unwrap();
        insert_typed_resource(
            &app,
            "rewrite",
            "file",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );
        assert!(search_resource_ids(&app, "王五").is_empty());

        // 外部改写：长度变化让缓存键必然失效。
        std::fs::write(&file, "外部更新后的内容出现了王五这个词").unwrap();
        assert_eq!(search_resource_ids(&app, "王五"), vec!["rewrite"]);
        cleanup(&root);
    }

    #[test]
    fn resource_search_skips_oversize_text_content() {
        // 超过 1 MB 上限的文本正文不参与匹配（路径字段仍可命中）；不
        // 做截断匹配，杜绝「后文存在却搜不到」的假阴性。
        let (app, root) = test_app();
        let file = root.join("copy-creator-oversize.txt");
        let mut body = "x".repeat(1024 * 1024);
        body.push_str("张三在超限文件末尾");
        std::fs::write(&file, &body).unwrap();
        insert_typed_resource(
            &app,
            "oversize",
            "file",
            file.to_str().unwrap(),
            file.to_str().unwrap(),
        );

        assert!(search_resource_ids(&app, "张三").is_empty());
        assert_eq!(search_resource_ids(&app, "oversize"), vec!["oversize"]);
        cleanup(&root);
    }

    #[test]
    fn resource_search_ignores_non_text_files_and_invalid_utf8() {
        // 图片（非文本扩展名）不读正文；GBK 等非 UTF-8 文本读失败按无
        // 正文处理，不 panic、路径字段照常可命中。
        let (app, root) = test_app();
        let image = root.join("copy-creator-picture.png");
        std::fs::write(&image, [0u8, 1, 2, 3]).unwrap();
        insert_typed_resource(
            &app,
            "picture",
            "file",
            image.to_str().unwrap(),
            image.to_str().unwrap(),
        );
        let gbk = root.join("copy-creator-gbk.txt");
        // 「张三」的 GBK 编码字节，非法 UTF-8。
        std::fs::write(&gbk, [0xD5u8, 0xC5, 0xC8, 0xFD]).unwrap();
        insert_typed_resource(
            &app,
            "gbk",
            "file",
            gbk.to_str().unwrap(),
            gbk.to_str().unwrap(),
        );

        assert!(search_resource_ids(&app, "张三").is_empty());
        assert_eq!(search_resource_ids(&app, "gbk"), vec!["gbk"]);
        cleanup(&root);
    }

    #[test]
    fn resource_query_includes_external_files_recursively_and_deduplicates_managed_files() {
        let (app, root) = test_app();
        let nested = root.join("References").join("archive");
        std::fs::create_dir_all(&nested).unwrap();
        let managed = root.join("References").join("managed.txt");
        let root_text = root.join("root.txt");
        let image = root.join("References").join("image.png");
        let video = nested.join("movie.mp4");
        let audio = nested.join("sound.ogg");
        let binary = nested.join("archive.bin");
        for (path, content) in [
            (&managed, b"managed".as_slice()),
            (&root_text, b"root".as_slice()),
            (&image, b"image".as_slice()),
            (&video, b"video".as_slice()),
            (&audio, b"audio".as_slice()),
            (&binary, &[0_u8, 1, 2][..]),
        ] {
            std::fs::write(path, content).unwrap();
        }
        insert_resource(
            &app,
            "managed",
            100.0,
            "References",
            managed.to_str().unwrap(),
        );

        // 索引维护已移出查询路径：磁盘文件经启动/切换对账入库（生产中由
        // lib.rs 启动线程与 set_resource_library_path 调用）。
        crate::db::sync_resource_library(app.handle());
        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(120),
            Some(0),
            Some("resources".to_string()),
            None,
        None,
    )
        .unwrap();
        assert_eq!(records.len(), 6);
        let mut kinds = records
            .iter()
            .map(|record| {
                (
                    slash_normalized(record["resource_relative_path"].as_str().unwrap()),
                    record["resource_kind"].as_str().unwrap().to_string(),
                )
            })
            .collect::<Vec<_>>();
        kinds.sort_by(|(a, _), (b, _)| a.cmp(b));
        assert_eq!(
            kinds,
            vec![
                ("References/archive/archive.bin", "file"),
                ("References/archive/movie.mp4", "video"),
                ("References/archive/sound.ogg", "audio"),
                ("References/image.png", "image"),
                ("References/managed.txt", "text"),
                ("root.txt", "text"),
            ]
            .into_iter()
            .map(|(path, kind)| (path.to_string(), kind.to_string()))
            .collect::<Vec<_>>()
        );
        let root_record = records
            .iter()
            .find(|record| record["id"] == crate::db::resource_file_id(&root_text))
            .unwrap();
        assert_eq!(root_record["resource_group"], "");
        assert_eq!(root_record["resource_folder"], "");
        assert_eq!(root_record["resource_relative_path"], "root.txt");
        assert_eq!(root_record["resource_managed"], false);
        let nested_record = records
            .iter()
            .find(|record| record["id"] == crate::db::resource_file_id(&video))
            .unwrap();
        assert_eq!(nested_record["resource_group"], "References");
        assert_eq!(nested_record["resource_folder"], "References/archive");
        assert_eq!(
            slash_normalized(nested_record["resource_relative_path"].as_str().unwrap()),
            "References/archive/movie.mp4"
        );
        assert!(records
            .iter()
            .all(|record| slash_normalized(record["id"].as_str().unwrap())
                != slash_normalized(&resource_file_id(&managed))));

        let counts = resource_group_count_map(app.handle()).unwrap();
        assert_eq!(counts.get("").copied(), Some(1));
        assert_eq!(counts.get("References").copied(), Some(2));
        assert_eq!(counts.get("References/archive").copied(), Some(3));
        cleanup(&root);
    }

    #[test]
    fn resource_annotations_crud_validation_and_foreign_key_cascades() {
        let (app, root) = test_app();
        // 夹具表结构不含标注表：按 ensure_schema 同构补建并开启外键，
        // 级联行为（删记录随删、id 改写随迁）与运行时一致。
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
                "INSERT INTO clipboard_records (id, type, content, created_at, storage_mode, resource_path)
                 VALUES ('rec-1', 'file', 'p.txt', '2026-01-01', 'resource', 'p.txt')",
                [],
            )
            .unwrap();
        }

        // 新增 + 按位置排序读取。
        add_resource_annotation_inner(app.handle(), "rec-1", 10, 4, "hl-y", "铃响七次").unwrap();
        add_resource_annotation_inner(app.handle(), "rec-1", 20, 6, "bold", "记得回头").unwrap();
        let list = get_resource_annotations_inner(app.handle(), "rec-1").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].start_offset, 10);
        assert_eq!(list[0].record_id, "rec-1");

        // 输入校验：未知类型 / 非正长度 / 记录不存在（含非资源记录）。
        assert!(
            add_resource_annotation_inner(app.handle(), "rec-1", 0, 4, "strike", "x").is_err()
        );
        assert!(add_resource_annotation_inner(app.handle(), "rec-1", 0, 0, "bold", "x").is_err());
        assert!(
            add_resource_annotation_inner(app.handle(), "missing", 0, 4, "bold", "x").is_err()
        );

        // 范围清除：与选区部分重叠的标注整条移除，未触及的保留。
        let removed =
            remove_resource_annotations_in_range_inner(app.handle(), "rec-1", 12, 4).unwrap();
        assert_eq!(removed, 1);
        assert_eq!(get_resource_annotations_inner(app.handle(), "rec-1").unwrap().len(), 1);

        // id 改写（重命名/目录重定向/启动纠偏的共用路径）：外键
        // ON UPDATE CASCADE 让标注自动随迁，无需各处手写级联。
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute("UPDATE clipboard_records SET id = 'rec-2' WHERE id = 'rec-1'", [])
                .unwrap();
        }
        assert!(get_resource_annotations_inner(app.handle(), "rec-1").unwrap().is_empty());
        assert_eq!(get_resource_annotations_inner(app.handle(), "rec-2").unwrap().len(), 1);

        // 删除记录：外键 ON DELETE CASCADE 标注清零。
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute("DELETE FROM clipboard_records WHERE id = 'rec-2'", []).unwrap();
            assert_eq!(annotation_count(&conn, "rec-2"), 0);
        }
        cleanup(&root);
    }
