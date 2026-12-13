    use crate::db::{
        create_resource_group_inner, delete_resource_group_inner,
        forget_resource_records, get_clipboard_records_inner, get_resource_groups_inner,
        is_collectable_resource_file,
        move_resource_group_inner, move_resource_records_inner, normalize_file_backed_text_records,
        read_resource_text_preview_file, read_stash_text_preview_blocking, ResourceTextPreview,
        RESOURCE_TEXT_DETAIL_LIMIT_BYTES, RESOURCE_TEXT_PREVIEW_TRUNCATE_BYTES,
        read_resource_text_detail_bounded,
        add_resource_annotation_inner, annotation_count, get_resource_annotations_inner,
        remove_resource_annotations_in_range_inner,
        read_text_file_content_inner, rename_resource_file_inner,
        reorder_resource_groups_inner, resolve_resource_file_path, resource_file_id,
        resource_folder_tree, resource_group_count_map, set_resource_note_inner,
        settle_external_resource_changes, simplify_windows_path,
        realign_drifted_resource_id, update_resource_record_paths,
        validate_resource_rename_stem, update_resource_group_inner,
        DbState, RESOURCE_INDEX_MIGRATION_SQL, RESOURCE_TEXT_PASTE_LIMIT_BYTES,
    };
    use rusqlite::Connection;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::time::Duration;
    use tauri::Manager;

    /// 断言前把路径分隔符归一为 `/`：期望值以 POSIX 风格书写，
    /// 实际值在 Windows 上使用 `\`，语义等价。
    fn slash_normalized(path: &str) -> String {
        path.replace('\\', "/")
    }

    /// 供兄弟测试模块（project_tests 的入库目标详情用例）复用：库根指向
    /// 临时目录且 DbState 已管理。
    pub(super) fn test_app() -> (tauri::App<tauri::test::MockRuntime>, PathBuf) {
        let app = tauri::test::mock_app();
        let root = std::env::temp_dir().join(format!(
            "copy-creator-resource-command-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).unwrap();
        // TEMP 环境变量在部分机器上是短路径名（如 GAOSHI~1）；与运行时
        // validate_resource_library_path 的行为一致地取规范长路径，
        // 保证夹具、扫描与 canonicalize 产物为同一路径形态。
        let root = simplify_windows_path(&root.canonicalize().unwrap());

        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE clipboard_records (
                 id TEXT PRIMARY KEY,
                 type TEXT NOT NULL,
                 content TEXT NOT NULL,
                 source_app TEXT DEFAULT '',
                 created_at TEXT NOT NULL,
                 user_api_key INTEGER DEFAULT 0,
                 sort_order REAL,
                 group_name TEXT DEFAULT '',
                 attachments TEXT DEFAULT '[]',
                 storage_mode TEXT DEFAULT 'database',
                 resource_path TEXT DEFAULT '',
                 resource_note TEXT DEFAULT '',
                 resource_external INTEGER DEFAULT 0,
                 last_used_at TEXT DEFAULT '',
                 use_count INTEGER DEFAULT 0,
                 touched_ms INTEGER DEFAULT 0,
                 pinned INTEGER NOT NULL DEFAULT 0,
                 resource_missing INTEGER NOT NULL DEFAULT 0,
                 ocr_text TEXT DEFAULT '',
                 ocr_state INTEGER NOT NULL DEFAULT 0,
                 phash_b64 TEXT DEFAULT '',
                 phash_state INTEGER NOT NULL DEFAULT 0,
                 transcript_text TEXT DEFAULT '',
                 transcript_state INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS trash_items (
                 id TEXT PRIMARY KEY,
                 record_id TEXT DEFAULT '',
                 record_json TEXT NOT NULL,
                 file_name TEXT DEFAULT '',
                 original_group TEXT DEFAULT '',
                 original_path TEXT DEFAULT '',
                 trash_dir TEXT NOT NULL,
                 trashed_at TEXT NOT NULL,
                 trashed_ms INTEGER NOT NULL DEFAULT 0,
                 side_json TEXT
             );
             CREATE TABLE api_key_labels (
                 record_id TEXT PRIMARY KEY,
                 label TEXT DEFAULT ''
             );
             /* 标签域最小结构：资源列表查询无条件合并标签映射，
                与生产 schema 同名同形（省略 FK——本库其余表同样
                不带外键声明）。 */
             CREATE TABLE IF NOT EXISTS tags (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 name TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 created_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS record_tags (
                 record_id TEXT NOT NULL,
                 tag_id INTEGER NOT NULL,
                 PRIMARY KEY (record_id, tag_id)
             );
             INSERT INTO settings (key, value) VALUES ('resource_library_path', '');",
        )
        .unwrap();
        app.manage(DbState {
            conn: Mutex::new(conn),
        });
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "UPDATE settings SET value = ?1 WHERE key = 'resource_library_path'",
                [&root.to_string_lossy().to_string()],
            )
            .unwrap();
        }

        (app, root)
    }

    fn insert_resource(
        app: &tauri::App<tauri::test::MockRuntime>,
        id: &str,
        sort_order: f64,
        group_name: &str,
        resource_path: &str,
    ) {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO clipboard_records
             (id, type, content, created_at, sort_order, group_name, storage_mode, resource_path)
             VALUES (?1, 'text', ?2, '2026-08-01T00:00:00Z', ?3, ?4, 'resource', ?5)",
            (id, id, sort_order, group_name, resource_path),
        )
        .unwrap();
    }

    fn insert_typed_resource(
        app: &tauri::App<tauri::test::MockRuntime>,
        id: &str,
        record_type: &str,
        content: &str,
        resource_path: &str,
    ) {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO clipboard_records
             (id, type, content, created_at, sort_order, group_name, storage_mode, resource_path)
             VALUES (?1, ?2, ?3, '2026-08-01T00:00:00Z', 10.0, '', 'resource', ?4)",
            (id, record_type, content, resource_path),
        )
        .unwrap();
    }

    fn cleanup(root: &PathBuf) {
        let _ = std::fs::remove_dir_all(root);
    }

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

    /// 收录判定矩阵：应用自身目录整树全忽略；第三方点前缀目录只放行
    /// 音视频扩展名（图片/文本/其他文件仍忽略，防元数据缓存涌入）；
    /// 正常目录维持原语义。用户兜底诉求「文件管理器可见可播放的媒体
    /// 必须收录」的判定层锚点。
    #[test]
    fn collectable_rules_ignore_app_dirs_and_allow_media_in_third_party_hidden_dirs() {
        // 应用自身目录：任何文件类型全忽略（含音视频）。
        assert!(!is_collectable_resource_file(Path::new(
            r"D:/lib/.copy-creator/attachments/x.mp4"
        )));
        assert!(!is_collectable_resource_file(Path::new(
            r"D:/lib/.trash/x.mp4"
        )));
        assert!(!is_collectable_resource_file(Path::new(
            r"D:/lib/thumbs/x.mp4"
        )));
        // 第三方点前缀目录：音视频放行。
        assert!(is_collectable_resource_file(Path::new(
            r"D:/lib/.bf/.recycle/video.mp4"
        )));
        assert!(is_collectable_resource_file(Path::new(
            r"D:/lib/.bf/audio.mp3"
        )));
        // 第三方点前缀目录：图片/文本/其他文件仍忽略（元数据与预览缓存
        // 不得涌入列表）。
        assert!(!is_collectable_resource_file(Path::new(
            r"D:/lib/.bf/.preview/thumb.webp"
        )));
        assert!(!is_collectable_resource_file(Path::new(
            r"D:/lib/.bf/.backup/lib.db"
        )));
        // 无扩展名文件不进点目录（判定零 IO，嗅探只在列表组装做）。
        assert!(!is_collectable_resource_file(Path::new(r"D:/lib/.bf/noext")));
        // 正常目录不受影响；临时/锁文件照旧忽略。
        assert!(is_collectable_resource_file(Path::new(r"D:/lib/group/video.mp4")));
        assert!(is_collectable_resource_file(Path::new(r"D:/lib/.mp4")));
        assert!(!is_collectable_resource_file(Path::new(r"D:/lib/group/dl.crdownload")));
        assert!(!is_collectable_resource_file(Path::new(r"D:/lib/group/~$doc.mp4")));
    }

    /// 端到端：第三方点前缀目录里的视频经启动/周期对账收录，可在资源
    /// 列表查询到；同目录下的缓存文件（webp/db）不收录。
    #[test]
    fn sync_collects_video_files_from_third_party_hidden_dirs() {
        let (app, root) = test_app();
        let recycle = root.join(".bf").join(".recycle");
        let backup = root.join(".bf").join(".backup");
        std::fs::create_dir_all(&recycle).unwrap();
        std::fs::create_dir_all(&backup).unwrap();
        let video = recycle.join("WanVideoWrapper_probe.mp4");
        std::fs::write(&video, b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2avc1mp41pad").unwrap();
        std::fs::write(backup.join("billfish_backup.db"), b"sqlite-bytes").unwrap();
        std::fs::write(recycle.join("thumb.webp"), b"webp-bytes").unwrap();

        // 扫描层探针：scan 是否按新口径收录点目录视频
        let scanned = crate::db::scan_resource_files_under(&root, &root);
        assert!(
            scanned
                .iter()
                .any(|entry| entry.path.file_name().and_then(|n| n.to_str()) == Some("WanVideoWrapper_probe.mp4")),
            "scan 应收录点目录视频，实际 {:?}",
            scanned.iter().map(|e| e.path.to_string_lossy()).collect::<Vec<_>>()
        );

        let (added, removed) = crate::db::sync_resource_library(app.handle());
        assert!(added >= 1, "点前缀目录里的视频应被收录补录 (added={added}, removed={removed})");

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            Some("WanVideoWrapper".to_string()),
            Some(120),
            Some(0),
            Some("resources".to_string()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(records.len(), 1, "只有音视频被收录，缓存文件不进列表");
        assert_eq!(records[0]["resource_kind"], "video");
        assert_eq!(records[0]["resource_group"], ".bf");
        let _ = (removed, &backup);
        cleanup(&root);
    }

    /// 分组列表：第三方点前缀目录只在其子树确有收录文件时出现；纯
    /// 缓存/备份区不进列表。正常目录空组维持原有显示语义。
    #[test]
    fn resource_groups_show_third_party_hidden_dirs_only_with_collectable_files() {
        let (app, root) = test_app();
        let recycle = root.join(".bf").join(".recycle");
        let backup = root.join(".bf").join(".backup");
        std::fs::create_dir_all(&recycle).unwrap();
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(
            recycle.join("clip.mp4"),
            b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2avc1mp41pad",
        )
        .unwrap();
        std::fs::write(backup.join("cache.db"), b"bytes").unwrap();

        let counts = resource_group_count_map(app.handle()).unwrap();
        assert!(
            counts.keys().any(|key| key.starts_with(".bf")),
            "counts 应含点前缀分组，实际 {:?}",
            counts
        );
        let tree = resource_folder_tree(&root, &root.join(".bf"), &counts, &std::collections::HashMap::new());
        assert!(
            tree.is_some(),
            "resource_folder_tree(.bf) 不应返回 None（counts={counts:?}）"
        );
        let groups = get_resource_groups_inner(app.handle()).unwrap();
        let bf = groups
            .iter()
            .find(|group| group["path"] == ".bf")
            .unwrap_or_else(|| {
                panic!(
                    "含收录文件的点前缀目录应出现在分组列表，实际 {:?}",
                    groups.iter().map(|g| g["path"].to_string()).collect::<Vec<_>>()
                )
            });
        assert!(bf["count"].as_u64().unwrap() >= 1);
        let bf_children = bf["children"].as_array().unwrap();
        assert!(
            bf_children.iter().any(|child| child["path"] == ".bf/.recycle"),
            "收录文件所在子目录应在树中"
        );
        assert!(
            !bf_children.iter().any(|child| child["path"] == ".bf/.backup"),
            "纯备份缓存区不进分组树"
        );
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
    fn resource_text_preview_is_limited_to_the_configured_library() {
        let (app, root) = test_app();
        let text = root.join("References/nested.txt");
        std::fs::create_dir_all(text.parent().unwrap()).unwrap();
        std::fs::write(&text, "预览内容").unwrap();
        assert_eq!(
            read_resource_text_preview_file(
                resolve_resource_file_path(app.handle(), text.to_string_lossy().as_ref()).unwrap()
            )
            .unwrap(),
            ResourceTextPreview { content: "预览内容".to_string(), truncated: false }
        );

        let outside = root.parent().unwrap().join(format!(
            "copy-creator-resource-outside-{}.txt",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&outside, "outside").unwrap();
        assert!(
            resolve_resource_file_path(app.handle(), outside.to_string_lossy().as_ref()).is_err()
        );
        assert!(resolve_resource_file_path(
            app.handle(),
            root.join(".copy-creator/secret.txt")
                .to_string_lossy()
                .as_ref()
        )
        .is_err());
        let _ = std::fs::remove_file(outside);
        cleanup(&root);
    }

    #[test]
    fn stash_text_preview_reads_external_files_beyond_library_root() {
        // 剪藏建档文件标记可落在磁盘任意位置：绝对路径直读（不走资源库根
        // 约束），相对路径拒绝；文本判定与截断口径与资源库预览同源。
        let outside = std::env::temp_dir().join(format!(
            "mofang-stash-preview-{}.json",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&outside, "{\"key\": \"值\"}").unwrap();
        let preview =
            read_stash_text_preview_blocking(outside.to_string_lossy().into_owned()).unwrap();
        assert_eq!(preview.content, "{\"key\": \"值\"}");
        assert!(!preview.truncated);

        assert!(read_stash_text_preview_blocking("relative/notes.txt".to_string()).is_err());
        let _ = std::fs::remove_file(outside);
    }

    #[test]
    fn resource_text_preview_truncates_large_files_at_char_boundaries() {
        let (app, root) = test_app();
        // 「汉」占 3 字节：截断阈值（1 MB）不整除 3，截断点必然落在字符
        // 中间——读取必须回退到字符边界安全收尾，而不是像旧实现那样整单
        // 报错（大文件详情页曾因此显示「内容详情加载失败」）。
        let large = root.join("large.txt");
        std::fs::write(&large, "汉".repeat(700_000)).unwrap(); // 约 2 MB
        let preview = read_resource_text_preview_file(
            resolve_resource_file_path(app.handle(), large.to_string_lossy().as_ref()).unwrap(),
        )
        .unwrap();
        assert!(preview.truncated);
        assert!(
            preview.content.len() <= RESOURCE_TEXT_PREVIEW_TRUNCATE_BYTES as usize,
            "截断内容不得超过阈值"
        );
        assert_eq!(preview.content.len() % 3, 0, "截断点必须落在字符边界");
        assert!(preview.content.ends_with("汉"));
        cleanup(&root);
    }

    #[test]
    fn resource_text_preview_rejects_non_utf8_and_ignores_invalid_bytes_beyond_the_cut() {
        let (app, root) = test_app();
        // GBK 等非 UTF-8 文本：前 1 MB 内存在非法字节 → 与旧 read_to_string
        // 行为一致报错。截断回退必须以「末尾不完整字符」为界——曾用无界
        // 逐字节回退实现，整段非法内容会触发平方级重复校验冻结 UI。
        let gbk = root.join("gbk.txt");
        let mut bytes = "中文标题".as_bytes().to_vec();
        bytes.extend([0xB4, 0xF3]); // GBK「大」：单独看是非法 UTF-8 序列
        bytes.extend("正文内容".as_bytes());
        std::fs::write(&gbk, bytes).unwrap();
        assert!(read_resource_text_preview_file(
            resolve_resource_file_path(app.handle(), gbk.to_string_lossy().as_ref()).unwrap()
        )
        .is_err());

        // 非法字节位于截断点之后（读取范围只有前 1 MB）：前置合法部分
        // 照常截断展示，不受后续内容影响。
        let mixed = root.join("mixed.txt");
        let mut bytes = "汉".repeat(400_000).into_bytes(); // 1.2 MB 全合法
        bytes.push(0xFF);
        std::fs::write(&mixed, bytes).unwrap();
        let preview = read_resource_text_preview_file(
            resolve_resource_file_path(app.handle(), mixed.to_string_lossy().as_ref()).unwrap(),
        )
        .unwrap();
        assert!(preview.truncated);
        assert!(preview.content.ends_with("汉"));
        assert_eq!(preview.content.len() % 3, 0);
        cleanup(&root);
    }

    #[test]
    fn resource_text_detail_reads_full_content_and_rejects_over_limit() {
        let (app, root) = test_app();
        // 上限内整读：全文返回、不截断（预览命令对同文件只给前 1 MB）。
        let text = root.join("novel.txt");
        let body = "汉".repeat(400_000); // 1.2 MB
        std::fs::write(&text, &body).unwrap();
        let path = resolve_resource_file_path(app.handle(), text.to_string_lossy().as_ref())
            .unwrap();
        let detail =
            read_resource_text_detail_bounded(&path, RESOURCE_TEXT_DETAIL_LIMIT_BYTES).unwrap();
        assert!(!detail.truncated);
        assert_eq!(detail.content, body);

        // 超上限报错（前端据此回退 1 MB 截断预览并引导系统应用打开）；
        // 用小 limit 验证，不必真实写入 64 MB。
        let error = read_resource_text_detail_bounded(&path, 1024).unwrap_err();
        assert!(error.contains("系统应用"));

        // 非 UTF-8 内容与预览同口径拒绝。
        let gbk = root.join("gbk.txt");
        let mut bytes = b"plaintext".as_slice().to_vec();
        bytes.extend([0xB4, 0xF3]);
        std::fs::write(&gbk, bytes).unwrap();
        let gbk_path = resolve_resource_file_path(app.handle(), gbk.to_string_lossy().as_ref())
            .unwrap();
        assert!(read_resource_text_detail_bounded(&gbk_path, RESOURCE_TEXT_DETAIL_LIMIT_BYTES)
            .is_err());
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

    #[test]
    fn text_file_content_read_is_limited_to_library_text_files() {
        let (app, root) = test_app();
        let text = root.join("分镜提词/镜头.txt");
        std::fs::create_dir_all(text.parent().unwrap()).unwrap();
        std::fs::write(&text, "第一行\n第二行\n").unwrap();
        assert_eq!(
            read_text_file_content_inner(app.handle(), text.to_string_lossy().as_ref()).unwrap(),
            "第一行\n第二行\n"
        );

        // 非 UTF-8 内容读取失败，交由前端回退为文件粘贴。
        let binary = root.join("binary.txt");
        std::fs::write(&binary, [0xff, 0xfe, 0xfd]).unwrap();
        assert!(read_text_file_content_inner(app.handle(), binary.to_string_lossy().as_ref())
            .is_err());

        // 超过粘贴大小上限的文本文件拒绝读取。
        let oversized = root.join("oversized.txt");
        let oversized_text = "好".repeat((RESOURCE_TEXT_PASTE_LIMIT_BYTES / 3 + 1) as usize);
        std::fs::write(&oversized, &oversized_text).unwrap();
        assert!(
            std::fs::metadata(&oversized).unwrap().len() > RESOURCE_TEXT_PASTE_LIMIT_BYTES
        );
        assert!(read_text_file_content_inner(app.handle(), oversized.to_string_lossy().as_ref())
            .is_err());

        // 资源库外的路径一律拒绝。
        let outside = root.parent().unwrap().join(format!(
            "copy-creator-resource-outside-{}.txt",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&outside, "outside").unwrap();
        assert!(
            read_text_file_content_inner(app.handle(), outside.to_string_lossy().as_ref()).is_err()
        );
        let _ = std::fs::remove_file(outside);
        cleanup(&root);
    }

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
    fn simplify_windows_path_strips_verbatim_prefix_only_for_known_forms() {
        use crate::db::simplify_windows_path;
        // 本地盘符：剥离扩展前缀。
        assert_eq!(
            simplify_windows_path(Path::new(r"\\?\C:\lib\x.png")),
            Path::new(r"C:\lib\x.png")
        );
        // UNC：还原 \\server\share 形态。
        assert_eq!(
            simplify_windows_path(Path::new(r"\\?\UNC\srv\share\x.png")),
            Path::new(r"\\srv\share\x.png")
        );
        // 常规路径保持不变。
        assert_eq!(simplify_windows_path(Path::new(r"C:\lib\x.png")), Path::new(r"C:\lib\x.png"));
        // 未知命名空间（如 Volume GUID）不误伤。
        assert_eq!(
            simplify_windows_path(Path::new(r"\\?\Volume{1234}")),
            Path::new(r"\\?\Volume{1234}")
        );
        // 非 Windows 风格路径不受影响。
        assert_eq!(simplify_windows_path(Path::new("/home/a/b.png")), Path::new("/home/a/b.png"));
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
    fn sync_backfills_recreated_file_when_drifted_id_occupied_it() {
        // 复现真实事故的自愈路径：漂移行（id 内嵌旧路径 A、resource_path
        // 已改指 B）占用按路径派生的 id；磁盘重建 A 后周期对账此前每轮
        // 撞 id 被 INSERT OR IGNORE 静默跳过（文件永不显示），现在先纠偏
        // 漂移行再重试补录，A、B 两条记录各就各位。
        let (app, root) = test_app();
        let original = root.join("24-玄关梳发.txt");
        let renamed = root.join("24-玄关梳发(半成品）.txt");
        std::fs::write(&original, "v1").unwrap();
        std::fs::rename(&original, &renamed).unwrap();
        // 手工构造漂移行（模拟修复前 rename 留下的形态）：id 指 A、路径指 B。
        insert_typed_resource(
            &app,
            &resource_file_id(&original),
            "file",
            renamed.to_str().unwrap(),
            renamed.to_str().unwrap(),
        );

        // 用户在磁盘重建同名原文件（保存最终版）。
        std::fs::write(&original, "v2").unwrap();

        let (added, removed) = crate::db::sync_resource_library(app.handle());
        assert_eq!(added, 1, "重建的同名文件应被补录");
        assert_eq!(removed, 0);

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        // 漂移行已被纠偏：改名行挂新路径派生 id。
        let renamed_path: String = conn
            .query_row(
                "SELECT resource_path FROM clipboard_records WHERE id = ?1",
                [&resource_file_id(&renamed)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            slash_normalized(&renamed_path),
            slash_normalized(renamed.to_string_lossy().as_ref())
        );
        // 重建文件有自己的记录，与改名行互不挤占。
        let recreated_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE id = ?1",
                [&resource_file_id(&original)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(recreated_rows, 1);
        let total_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE storage_mode = 'resource'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(total_rows, 2);
        drop(conn);
        drop(state);
        cleanup(&root);
    }

    #[test]
    fn discover_backfill_heals_drifted_id_and_registers_newcomer() {
        // 监听发现路径的同族自愈：撞 id 时纠偏漂移行并重试补建。
        let (app, root) = test_app();
        let original = root.join("占位.txt");
        let renamed = root.join("占位-新版.txt");
        std::fs::write(&original, "v1").unwrap();
        std::fs::rename(&original, &renamed).unwrap();
        insert_typed_resource(
            &app,
            &resource_file_id(&original),
            "file",
            renamed.to_str().unwrap(),
            renamed.to_str().unwrap(),
        );
        std::fs::write(&original, "v2").unwrap();

        crate::db::discover_external_resource_files(app.handle(), &[original.clone()]);

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let drifted_path: String = conn
            .query_row(
                "SELECT resource_path FROM clipboard_records WHERE id = ?1",
                [&resource_file_id(&renamed)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            slash_normalized(&drifted_path),
            slash_normalized(renamed.to_string_lossy().as_ref())
        );
        let newcomer_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE id = ?1",
                [&resource_file_id(&original)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(newcomer_rows, 1);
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

    #[test]
    fn save_stash_record_custom_resource_name() {
        // 新建窗口资源命名：填名称按名称落盘；重名报错；编辑保存同名
        // 覆盖自身旧文件不误报冲突。
        let (app, root) = test_app();
        let group = root.join("分镜提词");
        std::fs::create_dir_all(&group).unwrap();

        let result = crate::clipboard::clipboard::save_stash_record_inner(
            app.handle(),
            None,
            "命名内容".to_string(),
            Vec::new(),
            None,
            None,
            Some("resource".to_string()),
            Some("分镜提词".to_string()),
            Some("我的提示词".to_string()),
        )
        .unwrap();
        let path = Path::new(result["resource_path"].as_str().unwrap());
        assert_eq!(path.file_name().unwrap().to_str().unwrap(), "我的提示词.txt");
        assert!(path.is_file());

        let conflict = crate::clipboard::clipboard::save_stash_record_inner(
            app.handle(),
            None,
            "另一段内容".to_string(),
            Vec::new(),
            None,
            None,
            Some("resource".to_string()),
            Some("分镜提词".to_string()),
            Some("我的提示词".to_string()),
        );
        assert!(conflict.is_err(), "同组同名资源应报冲突");
        // 命名失败必须回滚已写入的管理文件：残留会被资源发现收录成幽灵条目。
        let orphans: Vec<String> = std::fs::read_dir(&group)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with("copy-creator-") || name.starts_with('.'))
            .collect();
        assert!(orphans.is_empty(), "命名失败不应残留管理/临时文件: {orphans:?}");
        assert_eq!(
            std::fs::read_dir(&group).unwrap().flatten().count(),
            1,
            "分组内应只剩首次保存的命名文件"
        );

        let record_id = result["id"].as_str().unwrap().to_string();
        let updated = crate::clipboard::clipboard::save_stash_record_inner(
            app.handle(),
            Some(record_id),
            "改后的内容".to_string(),
            Vec::new(),
            None,
            None,
            Some("resource".to_string()),
            Some("分镜提词".to_string()),
            Some("我的提示词".to_string()),
        )
        .unwrap();
        assert!(Path::new(updated["resource_path"].as_str().unwrap()).is_file());
    }

    #[test]
    fn save_stash_record_edit_with_blank_name_keeps_original_file() {
        // 编辑既有资源名称留空 = 保持原名原地重写：文件名/路径不动、正文
        // 已更新、无 copy-creator 自动命名新文件残留（此前留空会按新内容
        // 重新自动命名并删除用户已命名的旧文件）。
        let (app, root) = test_app();
        let group = root.join("分镜提词");
        std::fs::create_dir_all(&group).unwrap();

        let saved = crate::clipboard::clipboard::save_stash_record_inner(
            app.handle(),
            None,
            "原始内容".to_string(),
            Vec::new(),
            None,
            None,
            Some("resource".to_string()),
            Some("分镜提词".to_string()),
            Some("我的提示词".to_string()),
        )
        .unwrap();
        let original_path = saved["resource_path"].as_str().unwrap().to_string();
        assert!(Path::new(&original_path).is_file());

        let record_id = saved["id"].as_str().unwrap().to_string();
        let updated = crate::clipboard::clipboard::save_stash_record_inner(
            app.handle(),
            Some(record_id),
            "改后的内容".to_string(),
            Vec::new(),
            None,
            None,
            Some("resource".to_string()),
            Some("分镜提词".to_string()),
            None,
        )
        .unwrap();
        assert_eq!(
            updated["resource_path"].as_str().unwrap(),
            original_path,
            "留空保存必须沿用原文件路径"
        );
        let content = std::fs::read_to_string(&original_path).unwrap();
        assert!(content.starts_with("改后的内容"), "旧文件应被新正文覆盖: {content}");
        let files: Vec<String> = std::fs::read_dir(&group)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            files,
            vec!["我的提示词.txt".to_string()],
            "不应残留自动命名新文件: {files:?}"
        );
    }

    #[test]
    fn save_stash_record_edit_autonamed_file_survives_in_place_overwrite() {
        // 回归（数据丢失级）：自动命名的文件承载资源（默认保存流）经
        // 「已有内容」编辑、名称留空保存——新文件经覆盖豁免改名到旧路径
        // 上，而旧路径清理按 copy-creator-{record_id}- 前缀匹配管理文件，
        // 会把刚提交的新文件一并删掉（记录随即指向幽灵文件）。用户命名
        // 的文件主干无此前缀，既有用例抓不到这一形态。修复后：新旧路径
        // 等价时只清理旧事务目录的附件，文件本体就地替换存活。
        let (app, root) = test_app();
        let group = root.join("分镜提词");
        std::fs::create_dir_all(&group).unwrap();
        let external = root.join("外部素材.txt");
        std::fs::write(&external, "附件内容").unwrap();

        let saved = crate::clipboard::clipboard::save_stash_record_inner(
            app.handle(),
            None,
            "原始正文[File #1]".to_string(),
            Vec::new(),
            None,
            Some(vec![external.to_string_lossy().to_string()]),
            Some("resource".to_string()),
            Some("分镜提词".to_string()),
            None,
        )
        .unwrap();
        let original_path = saved["resource_path"].as_str().unwrap().to_string();
        assert!(
            Path::new(&original_path)
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("copy-creator-"),
            "自动命名形态是本用例的前提: {original_path}"
        );
        assert!(Path::new(&original_path).is_file());

        let record_id = saved["id"].as_str().unwrap().to_string();
        let updated = crate::clipboard::clipboard::save_stash_record_inner(
            app.handle(),
            Some(record_id.clone()),
            "改后的正文[File #1]".to_string(),
            Vec::new(),
            None,
            Some(vec![external.to_string_lossy().to_string()]),
            Some("resource".to_string()),
            Some("分镜提词".to_string()),
            None,
        )
        .unwrap();
        assert_eq!(
            updated["resource_path"].as_str().unwrap(),
            original_path,
            "留空保存必须沿用原文件路径"
        );
        // 核心回归：覆盖写到旧路径上的新文件必须在清理后存活。
        assert!(Path::new(&original_path).is_file(), "新文件不得被旧路径清理误删");
        let content = std::fs::read_to_string(&original_path).unwrap();
        assert!(content.starts_with("改后的正文"), "正文应已更新: {content}");
        // 正文引用指向新事务目录里的附件副本，且旧事务目录已清理。
        assert!(content.contains("[附件 1]("), "文件附件应渲染引用: {content}");
        let attachments_root = root.join(".copy-creator").join("attachments");
        let tx_dirs: Vec<String> = std::fs::read_dir(&attachments_root)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(tx_dirs.len(), 1, "旧事务附件目录应已清理: {tx_dirs:?}");
        assert!(
            tx_dirs[0].starts_with(&record_id),
            "存留目录属于本次保存的事务: {tx_dirs:?}"
        );
    }

    #[test]
    fn save_stash_record_long_multibyte_content_fits_name_max() {
        // 回归（端到端）：内容派生名按 60 字符截断，长中文组装出的文件名
        // 267 字节超 NAME_MAX，真实写入报 os error 36——修复后必须成功落盘。
        let (app, root) = test_app();
        let content =
            "【全局设定】基础环境与质感：深夜大排档后厨的灶台区，不锈钢灶台与排烟罩，真实物理质感，灶火橙色光恒定；全片只有这一口炒锅在灶上。"
                .repeat(5);
        let result = crate::clipboard::clipboard::save_stash_record_inner(
            app.handle(),
            None,
            content,
            Vec::new(),
            None,
            None,
            Some("resource".to_string()),
            None,
            None,
        )
        .unwrap();

        let resource_path = Path::new(result["resource_path"].as_str().unwrap());
        assert!(resource_path.is_file());
        // 每个路径组件（含自动派生名的管理文件与写入用临时名形态）不超单文件名上限
        for component in resource_path.components() {
            if let Some(name) = component.as_os_str().to_str() {
                assert!(name.len() <= 255, "路径组件超限: {name}");
            }
        }
        cleanup(&root);
    }

    #[test]
    fn save_stash_record_accepts_nested_group_path() {
        // 新建窗口分组选择器传完整分组路径；单级名校验会误拒子分组保存。
        let (app, root) = test_app();
        let nested = root.join("分镜提词").join("seedance");
        std::fs::create_dir_all(&nested).unwrap();

        let result = crate::clipboard::clipboard::save_stash_record_inner(
            app.handle(),
            None,
            "嵌套分组内容".to_string(),
            Vec::new(),
            None,
            None,
            Some("resource".to_string()),
            Some("分镜提词/seedance".to_string()),
            None,
        )
        .unwrap();

        assert_eq!(result["resource_group"], "分镜提词/seedance");
        let resource_path = Path::new(result["resource_path"].as_str().unwrap());
        assert!(resource_path.starts_with(&nested));
        assert!(resource_path.is_file());

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (group_name, storage_mode): (String, String) = conn
            .query_row(
                "SELECT group_name, storage_mode FROM clipboard_records WHERE id = ?1",
                [result["id"].as_str().unwrap()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(group_name, "分镜提词/seedance");
        assert_eq!(storage_mode, "resource");
        cleanup(&root);
    }

    #[test]
    fn save_stash_record_nested_group_image_links_match_depth() {
        // 附件存放在资源库根目录 .copy-creator 下，二级分组的相对前缀应为 ../../。
        let (app, root) = test_app();
        let nested = root.join("a").join("b");
        std::fs::create_dir_all(&nested).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(1, 1, image::Rgba([255u8, 0, 0, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        use base64::Engine as _;
        let data_url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png.into_inner())
        );

        let result = crate::clipboard::clipboard::save_stash_record_inner(
            app.handle(),
            None,
            "\u{FFFC}".to_string(),
            vec![data_url],
            None,
            None,
            Some("resource".to_string()),
            Some("a/b".to_string()),
            None,
        )
        .unwrap();

        let markdown = std::fs::read_to_string(result["resource_path"].as_str().unwrap()).unwrap();
        assert!(
            markdown.contains("../../.copy-creator/attachments/"),
            "markdown 应包含两级相对前缀: {markdown}"
        );
        cleanup(&root);
    }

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
    fn full_user_journey_across_sort_and_sync_features() {
        // 真人会话模拟：复制 → 粘贴 → 切排序模式 → 外部移入 → 外部删除
        // → 自愈 → 短语粘贴 → 删除记录。逐步断言各优化点的行为。
        let (app, root) = test_app();
        let handle = app.handle().clone();
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS api_key_labels (
                     record_id TEXT PRIMARY KEY, service TEXT NOT NULL,
                     api_base TEXT DEFAULT '', note TEXT DEFAULT '',
                     is_expired INTEGER DEFAULT 0, created_at TEXT NOT NULL
                 );
                 CREATE TABLE phrase_groups (
                     id TEXT PRIMARY KEY, name TEXT NOT NULL, sort_order INTEGER DEFAULT 0,
                     created_at TEXT NOT NULL, updated_at TEXT NOT NULL
                 );
                 CREATE TABLE phrases (
                     id TEXT PRIMARY KEY, group_id TEXT NOT NULL, title TEXT NOT NULL,
                     content TEXT NOT NULL, input_type TEXT DEFAULT 'text',
                     source_path TEXT DEFAULT '', file_size INTEGER DEFAULT 0,
                     sort_order INTEGER DEFAULT 0, created_at TEXT NOT NULL,
                     updated_at TEXT NOT NULL, last_used_at TEXT DEFAULT '',
                     last_used_ms INTEGER GENERATED ALWAYS AS (CAST((julianday(last_used_at) - 2440587.5) * 86400000 AS INTEGER)) VIRTUAL,
                     use_count INTEGER DEFAULT 0
                 );
                 INSERT INTO clipboard_records (id, type, content, created_at, sort_order)
                 VALUES ('c1', 'text', '第一条', '2026-09-12T08:00:00Z', 1000.0),
                        ('c2', 'text', '第二条', '2026-09-12T08:01:00Z', 2000.0),
                        ('c3', 'text', '第三条', '2026-09-12T08:02:00Z', 3000.0);
                 INSERT INTO phrase_groups (id, name, created_at, updated_at)
                 VALUES ('g1', '客服话术', '2026-09-12T08:00:00Z', '2026-09-12T08:00:00Z');
                 INSERT INTO phrases (id, group_id, title, content, created_at, updated_at)
                 VALUES ('p1', 'g1', 't', '您好', '2026-09-12T08:00:00Z', '2026-09-12T08:00:00Z'),
                        ('p2', 'g1', 't', '请查收', '2026-09-12T08:01:00Z', '2026-09-12T08:01:00Z');",
            )
            .unwrap();
        }

        let clipboard_ids = |sort_by: &str| -> Vec<String> {
            ids_of(
                &get_clipboard_records_inner(
                    &handle,
                    None,
                    Some(50),
                    Some(0),
                    None,
                    None,
                    Some(sort_by.to_string()),
                )
                .unwrap(),
            )
        };
        let resource_ids = |sort_by: &str| -> Vec<String> {
            ids_of(
                &get_clipboard_records_inner(
                    &handle,
                    None,
                    Some(50),
                    Some(0),
                    Some("resources".to_string()),
                    None,
                    Some(sort_by.to_string()),
                )
                .unwrap(),
            )
        };

        // ── 步骤 1：把第一条粘贴两次 ──
        crate::db::touch_clipboard_usage_internal(&handle, &["c1".to_string()]).unwrap();
        std::thread::sleep(Duration::from_millis(3));
        crate::db::touch_clipboard_usage_internal(&handle, &["c1".to_string()]).unwrap();

        // 最近使用：刚粘贴的置顶，其余按复制时间。
        assert_eq!(clipboard_ids("recent"), vec!["c1", "c3", "c2"]);
        // 最多使用：2 次的第一，未使用的按复制时间。
        assert_eq!(clipboard_ids("count"), vec!["c1", "c3", "c2"]);

        // ── 步骤 2：外部移入两个文件（复制与移动各一）──
        let copied = root.join("copied.png");
        let moved = root.join("moved.md");
        std::fs::write(&copied, [1]).unwrap();
        std::fs::write(&moved, b"md").unwrap();
        crate::db::discover_external_resource_files(&handle, &[copied.clone(), moved.clone()]);

        let after_arrival = resource_ids("recent");
        assert_eq!(after_arrival.len(), 2);
        assert!(after_arrival.contains(&crate::db::resource_file_id(&copied)));
        assert!(after_arrival.contains(&crate::db::resource_file_id(&moved)));
        // 最多使用：零使用的移入文件在未使用区顶部（库内暂无其他资源）；
        // 两者发现时间相同，先后由 id 决胜，断言集合即可。
        let after_arrival_count = resource_ids("count");
        assert_eq!(after_arrival_count.len(), 2);
        assert!(after_arrival_count.contains(&crate::db::resource_file_id(&copied)));
        assert!(after_arrival_count.contains(&crate::db::resource_file_id(&moved)));

        // ── 步骤 3：文件管理器删除其中一个 → 对账/监听删除自愈 ──
        std::fs::remove_file(&copied).unwrap();
        crate::db::sync_resource_library(app.handle());
        assert_eq!(
            resource_ids("recent"),
            vec![crate::db::resource_file_id(&moved)]
        );

        // ── 步骤 4：使用剩下的资源一次 ──
        let moved_id = crate::db::resource_file_id(&moved);
        crate::db::touch_clipboard_usage_internal(&handle, &[moved_id.clone()]).unwrap();
        assert_eq!(resource_ids("count"), vec![moved_id]);

        // ── 步骤 5：粘贴一条短语两次，快捷输入「全部」两种模式 ──
        crate::db::touch_phrase_usage_internal(&handle, "p2").unwrap();
        crate::db::touch_phrase_usage_internal(&handle, "p2").unwrap();
        let phrases_recent =
            crate::db::list_all_phrases(handle.clone(), None, Some("recent".into())).unwrap();
        assert_eq!(
            phrases_recent
                .iter()
                .map(|p| p["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["p2", "p1"]
        );
        let phrases_count =
            crate::db::list_all_phrases(handle.clone(), None, Some("count".into())).unwrap();
        assert_eq!(
            phrases_count
                .iter()
                .map(|p| p["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["p2", "p1"]
        );

        // ── 步骤 6：删除一条剪切板记录（含使用记录）──
        crate::db::delete_clipboard_records_internal(&handle, &["c2".to_string()]).unwrap();
        assert_eq!(clipboard_ids("count"), vec!["c1", "c3"]);

        cleanup(&root);
    }

    fn ids_of(records: &[serde_json::Value]) -> Vec<String> {
        records
            .iter()
            .map(|r| r["id"].as_str().unwrap_or("").to_string())
            .collect()
    }

    #[test]
    fn content_sort_applies_to_every_all_view() {
        // 全区「全部」视图的按面验证：剪切板全部、资源全部分组、快捷输入全部
        // 两种模式都必须按预期排序（分组浏览不在此列，前端不传偏好）。
        let (app, root) = test_app();
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute_batch(
                "CREATE TABLE phrase_groups (
                     id TEXT PRIMARY KEY, name TEXT NOT NULL, sort_order INTEGER DEFAULT 0,
                     created_at TEXT NOT NULL, updated_at TEXT NOT NULL
                 );
                 CREATE TABLE phrases (
                     id TEXT PRIMARY KEY, group_id TEXT NOT NULL, title TEXT NOT NULL,
                     content TEXT NOT NULL, input_type TEXT DEFAULT 'text',
                     source_path TEXT DEFAULT '', file_size INTEGER DEFAULT 0,
                     sort_order INTEGER DEFAULT 0, created_at TEXT NOT NULL,
                     updated_at TEXT NOT NULL, last_used_at TEXT DEFAULT '',
                     last_used_ms INTEGER GENERATED ALWAYS AS (CAST((julianday(last_used_at) - 2440587.5) * 86400000 AS INTEGER)) VIRTUAL,
                     use_count INTEGER DEFAULT 0
                 );",
            )
            .unwrap();
            // 剪切板：fresh-copy 最新复制未使用；just-used 复制最早但刚用过。
            conn.execute(
                "INSERT INTO clipboard_records (id, type, content, created_at, sort_order, touched_ms, use_count)
                 VALUES ('fresh-copy', 'text', '新复制', '2026-09-11T08:00:00Z', 3000.0, 0, 0),
                        ('just-used', 'text', '刚用过', '2026-09-09T08:00:00Z', 1000.0, 2500, 1)",
                [],
            )
            .unwrap();
            // 短语：hot 用过 5 次，fresh 短语未使用。
            conn.execute(
                "INSERT INTO phrase_groups (id, name, created_at, updated_at)
                 VALUES ('g1', '分组', '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO phrases (id, group_id, title, content, created_at, updated_at, last_used_at, use_count)
                 VALUES ('phrase-hot', 'g1', 't', '高频短语', '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z', '2026-09-05T10:00:00Z', 5),
                        ('phrase-fresh', 'g1', 't', '新短语', '2026-09-06T00:00:00Z', '2026-09-06T00:00:00Z', '', 0)",
                [],
            )
            .unwrap();
        }
        // 资源记录：used.png 修改时间早但被用过，fresh.png 修改时间最新。
        let used = root.join("used.png");
        let fresh = root.join("fresh.png");
        std::fs::write(&used, [1, 2, 3]).unwrap();
        std::fs::write(&fresh, [4, 5, 6]).unwrap();
        insert_resource(&app, "res-used", 1000.0, "", used.to_str().unwrap());
        insert_resource(&app, "res-fresh", 3000.0, "", fresh.to_str().unwrap());
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "UPDATE clipboard_records SET touched_ms = 2500, use_count = 2 WHERE id = 'res-used'",
                [],
            )
            .unwrap();
        }

        let ids = |records: &[serde_json::Value]| -> Vec<String> {
            records
                .iter()
                .map(|r| r["id"].as_str().unwrap_or("").to_string())
                .collect()
        };
        let handle = app.handle().clone();

        // 剪切板「全部」：最多使用 → 次数倒序；最近使用 → 新复制置顶、刚用过的上浮。
        let clipboard_count = get_clipboard_records_inner(
            &handle, None, Some(50), Some(0), None, None, Some("count".into()),
        )
        .unwrap();
        assert_eq!(ids(&clipboard_count), vec!["just-used", "fresh-copy"]);
        let clipboard_recent = get_clipboard_records_inner(
            &handle, None, Some(50), Some(0), None, None, Some("recent".into()),
        )
        .unwrap();
        assert_eq!(ids(&clipboard_recent), vec!["fresh-copy", "just-used"]);

        // 资源「全部分组」：最多使用 → 被用过的在前；最近使用 → 刚改的文件在前。
        let resources_count = get_clipboard_records_inner(
            &handle, None, Some(50), Some(0), Some("resources".into()), None, Some("count".into()),
        )
        .unwrap();
        assert_eq!(ids(&resources_count), vec!["res-used", "res-fresh"]);
        let resources_recent = get_clipboard_records_inner(
            &handle, None, Some(50), Some(0), Some("resources".into()), None, Some("recent".into()),
        )
        .unwrap();
        assert_eq!(ids(&resources_recent), vec!["res-fresh", "res-used"]);

        // 快捷输入「全部」：最多使用 → 次数倒序、未使用垫底。
        let phrases_count = crate::db::list_all_phrases(handle.clone(), None, Some("count".into())).unwrap();
        assert_eq!(ids(&phrases_count), vec!["phrase-hot", "phrase-fresh"]);
        let phrases_recent = crate::db::list_all_phrases(handle, None, Some("recent".into())).unwrap();
        assert_eq!(ids(&phrases_recent), vec!["phrase-hot", "phrase-fresh"]);

        cleanup(&root);
    }

    #[test]
    fn resource_scan_prunes_rows_for_externally_deleted_files() {
        // 外部（文件管理器）删除文件后：启动/切换对账清退其记录（运行期
        // 由监听 Vanished 事件实时清理），列表不再残留僵尸条目。
        let (app, root) = test_app();
        insert_resource(&app, "res-stay", 1000.0, "", root.join("stay.png").to_str().unwrap());
        std::fs::write(root.join("stay.png"), [1]).unwrap();
        insert_resource(&app, "res-gone", 2000.0, "", root.join("gone.png").to_str().unwrap());
        std::fs::write(root.join("gone.png"), [2]).unwrap();
        std::fs::remove_file(root.join("gone.png")).unwrap();
        crate::db::sync_resource_library(app.handle());

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            records
                .iter()
                .map(|r| r["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["res-stay"]
        );

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let gone_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE id = 'res-gone'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(gone_count, 0);
        cleanup(&root);
    }

    #[test]
    fn delete_tolerates_externally_deleted_resource_files() {
        // 文件已被外部删除时，应用内点击删除应成功清理记录（解析失败
        // 视同文件已不在，不再让整个删除命令失败）。
        let (app, root) = test_app();
        let file = root.join("pinned-then-deleted.md");
        std::fs::write(&file, b"content").unwrap();
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS api_key_labels (
                     record_id TEXT PRIMARY KEY,
                     service TEXT NOT NULL,
                     api_base TEXT DEFAULT '',
                     note TEXT DEFAULT '',
                     is_expired INTEGER DEFAULT 0,
                     created_at TEXT NOT NULL
                 );",
            )
            .unwrap();
        }
        crate::db::discover_external_resource_files(app.handle(), &[file.clone()]);
        std::fs::remove_file(&file).unwrap();

        let id = crate::db::resource_file_id(&file);
        crate::db::delete_clipboard_records_internal(app.handle(), &[id]).unwrap();

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_records WHERE resource_path = ?1",
                [file.to_string_lossy().as_ref()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
        cleanup(&root);
    }

    #[test]
    fn thumbs_directories_are_never_indexed_as_content() {
        // thumbs/ 是应用派生缓存：扫描不得收录（含嵌套 thumbs/thumbs），
        // 否则缩略图会以「原图」身份混进资源库。
        let root = std::env::temp_dir().join(format!(
            "copy-creator-resource-thumbs-scan-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(root.join("人物视图/thumbs/thumbs")).unwrap();
        std::fs::write(root.join("人物视图/original.png"), [1, 2, 3]).unwrap();
        std::fs::write(root.join("人物视图/thumbs/original.png"), [4]).unwrap();
        std::fs::write(root.join("人物视图/thumbs/thumbs/original.png"), [5]).unwrap();

        let entries = crate::db::scan_resource_files(&root);
        let relative_paths = entries
            .iter()
            .map(|entry| {
                entry
                    .path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
                    .replace('\\', "/")
            })
            .collect::<Vec<_>>();
        assert_eq!(relative_paths, vec!["人物视图/original.png"]);
    }

    #[test]
    fn discover_external_resource_files_skips_thumbs_and_prunes_legacy_rows() {
        // 监听补建不得收录 thumbs/ 缓存文件；历史版本误入库的 thumbs 记录
        // 在发现流程中被清退（文件保留在磁盘，仅移除入库记录）。
        let (app, root) = test_app();
        let legacy = root.join("人物视图/thumbs/legacy.png");
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        std::fs::write(&legacy, [1]).unwrap();
        insert_resource(&app, "res-legacy-thumb", 3000.0, "", legacy.to_str().unwrap());

        let fresh = root.join("fresh.md");
        std::fs::write(&fresh, b"fresh").unwrap();
        crate::db::discover_external_resource_files(app.handle(), &[fresh, legacy]);

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert!(!records.iter().any(|record| {
            record["resource_path"]
                .as_str()
                .is_some_and(|path| path.contains("thumbs"))
        }));
        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0]["resource_path"].as_str(),
            Some(root.join("fresh.md").to_str().unwrap())
        );
    }

    #[test]
    fn sync_resource_library_inserts_missing_and_prunes_ghosts() {
        // 对账语义：应用未运行期间放入的文件按扫描语义补录（created_at/
        // sort_order 取文件修改时间，不置顶）；库内文件已被删除的记录清退；
        // 既有记录的 sort_order（发现时刻置顶语义）不被覆盖。
        let (app, root) = test_app();
        let existing = root.join("kept.png");
        std::fs::write(&existing, [1, 2, 3]).unwrap();
        insert_resource(&app, "res-kept", 5000.0, "", existing.to_str().unwrap());
        insert_resource(&app, "res-ghost", 3000.0, "", root.join("gone.png").to_str().unwrap());

        let newcomer = root.join("人物视图/new.png");
        std::fs::create_dir_all(newcomer.parent().unwrap()).unwrap();
        std::fs::write(&newcomer, [9, 9, 9]).unwrap();
        let file_time = chrono::DateTime::<chrono::Utc>::from(std::fs::metadata(&newcomer).unwrap().modified().unwrap()).to_rfc3339();

        let (added, removed) = crate::db::sync_resource_library(app.handle());
        assert!(added >= 1);
        assert!(removed >= 1, "幽灵记录应计入清退数");

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        let paths: Vec<&str> = records
            .iter()
            .filter_map(|r| r["resource_path"].as_str())
            .collect();
        assert!(!paths.iter().any(|p| p.contains("gone.png")), "幽灵记录应被清退");
        assert!(paths.iter().any(|p| p.ends_with("kept.png")), "既有记录保留");
        assert!(paths.iter().any(|p| p.ends_with("new.png")), "新文件已补录");
        let newcomer_record = records
            .iter()
            .find(|r| r["resource_path"].as_str().is_some_and(|p| p.ends_with("new.png")))
            .unwrap();
        assert_eq!(newcomer_record["created_at"].as_str(), Some(file_time.as_str()));
        // 既有记录 sort_order 保持（发现时刻置顶语义不被对账覆盖）。
        assert_eq!(records.iter().find(|r| r["id"].as_str() == Some("res-kept")).is_some(), true);
    }

    #[test]
    fn forget_resource_records_removes_rows_for_deleted_paths() {
        let (app, root) = test_app();
        let target = root.join("doomed.png");
        std::fs::write(&target, [1]).unwrap();
        insert_resource(&app, "res-doomed", 1000.0, "", target.to_str().unwrap());
        let keeper = root.join("safe.png");
        std::fs::write(&keeper, [2]).unwrap();
        insert_resource(&app, "res-safe", 1000.0, "", keeper.to_str().unwrap());

        crate::db::forget_resource_records(app.handle(), &[target]);

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["id"].as_str(), Some("res-safe"));
    }

    #[test]
    fn discover_external_resource_files_pins_newcomers_at_top() {
        // 外部移入资源库的新文件按发现时间入库置顶：库外路径、已存在记录、
        // 不存在的路径跳过；重复调用不重复入库。
        let (app, root) = test_app();
        insert_resource(&app, "res-old", 3000.0, "", root.join("old.png").to_str().unwrap());
        std::fs::write(root.join("old.png"), [1, 2, 3]).unwrap();

        let moved = root.join("moved-in.md");
        let grouped_dir = root.join("货物素材");
        std::fs::create_dir_all(&grouped_dir).unwrap();
        let grouped = grouped_dir.join("moved.bin");
        std::fs::write(&moved, b"hello").unwrap();
        std::fs::write(&grouped, [9, 8, 7]).unwrap();
        let outside = std::env::temp_dir().join(format!("outside-{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&outside, b"x").unwrap();

        crate::db::discover_external_resource_files(
            app.handle(),
            &[
                moved.clone(),
                grouped.clone(),
                root.join("old.png"),
                root.join("missing.png"),
                outside.clone(),
            ],
        );

        let ids = |records: &[serde_json::Value]| -> Vec<String> {
            records
                .iter()
                .map(|r| r["id"].as_str().unwrap_or("").to_string())
                .collect()
        };

        let recent = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        let recent_ids = ids(&recent);
        assert_eq!(recent_ids.len(), 3);
        // 两个新移入的文件（发现时间相同，先后不限）都在最前，老资源垫底。
        assert!(recent_ids[0] != "res-old" && recent_ids[1] != "res-old");
        assert_eq!(recent_ids[2], "res-old");
        // 分组子目录里的移入文件按路径归组。
        let top_groups: Vec<String> = recent[..2]
            .iter()
            .map(|r| r["resource_group"].as_str().unwrap_or("").to_string())
            .collect();
        assert!(
            top_groups.contains(&"货物素材".to_string()),
            "分组子目录的移入文件应归入该分组: {top_groups:?}"
        );

        // 最多使用模式：新文件零使用，与新复制的剪切板内容同待遇（未使用区顶部）。
        let count = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("count".into()),
        )
        .unwrap();
        assert_eq!(ids(&count).len(), 3);
        assert_eq!(count[2]["id"], "res-old");

        // 重复调用不重复入库。
        crate::db::discover_external_resource_files(app.handle(), &[moved, grouped, outside]);
        let again = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(again.len(), 3);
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

    #[test]
    fn sanitizes_trailing_whitespace_only_from_file_record_contents() {
        let (app, _root) = test_app();
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO clipboard_records (id, type, content, created_at)
                 VALUES ('dirty-file', 'file', '/home/ao/图片/微信图片.jpg\r', '2026-09-11T00:00:00Z')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO clipboard_records (id, type, content, created_at)
                 VALUES ('plain-text', 'text', '第一行\r\n第二行', '2026-09-11T00:00:01Z')",
                [],
            )
            .unwrap();
        }

        crate::db::sanitize_file_record_contents(app.handle());

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let file_content: String = conn
            .query_row(
                "SELECT content FROM clipboard_records WHERE id = 'dirty-file'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let text_content: String = conn
            .query_row(
                "SELECT content FROM clipboard_records WHERE id = 'plain-text'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        // 文件记录剥掉行尾回车；文本记录中间的 \r\n 是合法换行，保持原样。
        assert_eq!(file_content, "/home/ao/图片/微信图片.jpg");
        assert_eq!(text_content, "第一行\r\n第二行");
    }

    #[test]
    fn forget_resource_records_removes_subtree_for_deleted_directory() {
        // 外部删除/移出目录时事件只报目录本身：目录下的全部记录（含嵌套
        // 子目录）都要清退，兄弟路径不受影响。
        let (app, root) = test_app();
        let dir = root.join("doomed");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file_a = dir.join("a.mp4");
        let file_b = dir.join("sub").join("b.png");
        let keeper = root.join("kept.png");
        std::fs::write(&file_a, [1]).unwrap();
        std::fs::write(&file_b, [2]).unwrap();
        std::fs::write(&keeper, [3]).unwrap();
        insert_resource(&app, "res-a", 1000.0, "", file_a.to_str().unwrap());
        insert_resource(&app, "res-b", 1000.0, "", file_b.to_str().unwrap());
        insert_resource(&app, "res-kept", 1000.0, "", keeper.to_str().unwrap());

        forget_resource_records(app.handle(), &[dir]);

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(records.len(), 1, "目录子树记录应全部清退");
        assert_eq!(records[0]["id"].as_str(), Some("res-kept"));
    }

    #[test]
    fn settle_redirects_renamed_directory_and_keeps_metadata() {
        // 外部把目录改名（事件 = rename 旧路径 + 新路径）：子树记录应整体
        // 重定向到新路径——id/resource_path 改写、api_key_labels 级联、
        // sort_order 等元数据保留，不删了重建。
        let (app, root) = test_app();
        let old_dir = root.join("旧分组");
        std::fs::create_dir_all(old_dir.join("sub")).unwrap();
        let file_x = old_dir.join("x.mp4");
        let file_y = old_dir.join("sub").join("y.mp3");
        std::fs::write(&file_x, [1, 1]).unwrap();
        std::fs::write(&file_y, [2, 2]).unwrap();
        insert_resource(&app, "res-x", 1234.0, "", file_x.to_str().unwrap());
        insert_resource(&app, "res-y", 5678.0, "", file_y.to_str().unwrap());
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO api_key_labels (record_id, label) VALUES ('res-x', '标签A')",
                [],
            )
            .unwrap();
        }
        let new_dir = root.join("0916");
        std::fs::rename(&old_dir, &new_dir).unwrap();

        settle_external_resource_changes(app.handle(), &[old_dir.clone(), new_dir.clone()]);

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(records.len(), 2, "重定向不应丢记录");
        let by_content = |marker: &str| {
            records
                .iter()
                .find(|r| r["content"].as_str() == Some(marker))
                .unwrap_or_else(|| panic!("content={marker} 的记录应保留: {records:?}"))
        };
        let redirected_x = by_content("res-x");
        let redirected_y = by_content("res-y");
        let new_x = new_dir.join("x.mp4");
        let new_y = new_dir.join("sub").join("y.mp3");
        assert_eq!(
            redirected_x["resource_path"].as_str(),
            Some(new_x.to_str().unwrap()),
            "记录应重定向到新路径"
        );
        assert_eq!(
            redirected_y["resource_path"].as_str(),
            Some(new_y.to_str().unwrap())
        );
        // created_at 未被覆盖 = 元数据保留（删了重建会换成发现时刻）。
        assert_eq!(
            redirected_x["created_at"].as_str(),
            Some("2026-08-01T00:00:00Z"),
            "重定向应保留原 created_at"
        );
        assert_eq!(
            redirected_x["id"].as_str(),
            Some(resource_file_id(&new_x).as_str()),
            "id 应随路径级联改写"
        );
        assert!(
            !records.iter().any(|r| r["id"].as_str() == Some("res-x")),
            "旧 id 不应残留"
        );
        assert_eq!(
            redirected_x["resource_group"].as_str(),
            Some("0916"),
            "分组归属应随新路径推导"
        );
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            let label: String = conn
                .query_row(
                    "SELECT label FROM api_key_labels WHERE record_id = ?1",
                    [resource_file_id(&new_x)],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(label, "标签A", "api_key_labels 应级联迁移");
        }
    }

    #[test]
    fn settle_redirects_moved_mixed_media_directory_to_another_group() {
        // 文件管理器把包含视频和图片的分组移到另一层路径时，两个旧记录
        // 都应按相对路径重定向；图片不能被误标记为缺失或作为新文件重建。
        let (app, root) = test_app();
        let old_dir = root.join("待整理").join("素材");
        std::fs::create_dir_all(old_dir.join("原图")).unwrap();
        let video = old_dir.join("镜头.mp4");
        let image = old_dir.join("原图").join("封面.png");
        std::fs::write(&video, [1, 2]).unwrap();
        std::fs::write(&image, [3, 4]).unwrap();
        insert_typed_resource(
            &app,
            "video-record",
            "file",
            video.to_str().unwrap(),
            video.to_str().unwrap(),
        );
        insert_typed_resource(
            &app,
            "image-record",
            "image",
            image.to_str().unwrap(),
            image.to_str().unwrap(),
        );

        let new_dir = root.join("已完成").join("成片素材");
        std::fs::create_dir_all(new_dir.parent().unwrap()).unwrap();
        std::fs::rename(&old_dir, &new_dir).unwrap();
        settle_external_resource_changes(app.handle(), &[old_dir.clone(), new_dir.clone()]);

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(records.len(), 2, "移动后应保留两条原记录");
        for (old_id, expected_path, expected_kind) in [
            ("video-record", new_dir.join("镜头.mp4"), "video"),
            (
                "image-record",
                new_dir.join("原图").join("封面.png"),
                "image",
            ),
        ] {
            let record = records
                .iter()
                .find(|record| record["resource_path"].as_str() == expected_path.to_str())
                .unwrap_or_else(|| panic!("应找到重定向后的资源 {expected_path:?}: {records:?}"));
            assert_eq!(record["id"].as_str(), Some(resource_file_id(&expected_path).as_str()));
            assert_eq!(record["content"].as_str(), expected_path.to_str());
            assert_eq!(record["resource_kind"].as_str(), Some(expected_kind));
            assert_eq!(record["resource_missing"].as_bool(), Some(false));
            assert_ne!(record["id"].as_str(), Some(old_id));
        }
        cleanup(&root);
    }

    #[test]
    fn moved_file_backed_text_resources_keep_their_content() {
        let (app, root) = test_app();
        let body = "Original text resource body";
        let old_folder = root.join("old-folder");
        let old_nested_text = old_folder.join("notes.txt");
        std::fs::create_dir_all(&old_folder).unwrap();
        std::fs::write(&old_nested_text, body).unwrap();
        insert_typed_resource(
            &app,
            "nested-text",
            "text",
            body,
            old_nested_text.to_str().unwrap(),
        );
        let new_folder = root.join("new-folder");
        std::fs::rename(&old_folder, &new_folder).unwrap();
        settle_external_resource_changes(app.handle(), &[old_folder, new_folder.clone()]);

        let old_single = root.join("old-single").join("notes.txt");
        std::fs::create_dir_all(old_single.parent().unwrap()).unwrap();
        std::fs::write(&old_single, body).unwrap();
        insert_typed_resource(
            &app,
            "single-text",
            "text",
            body,
            old_single.to_str().unwrap(),
        );
        let new_single = root.join("new-single").join("notes.txt");
        std::fs::create_dir_all(new_single.parent().unwrap()).unwrap();
        std::fs::rename(&old_single, &new_single).unwrap();
        settle_external_resource_changes(app.handle(), &[old_single, new_single.clone()]);

        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        for (path, id) in [
            (new_folder.join("notes.txt"), "nested-text"),
            (new_single, "single-text"),
        ] {
            let (content, resource_path): (String, String) = conn
                .query_row(
                    "SELECT content, resource_path FROM clipboard_records WHERE id = ?1",
                    [resource_file_id(&path)],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap_or_else(|error| panic!("record {id} should be relocated: {error}"));
            assert_eq!(content, body, "moving a text resource must preserve its content");
            assert_eq!(resource_path, path.to_string_lossy());
        }
        drop(conn);
        cleanup(&root);
    }

    #[test]
    fn settle_redirects_uniquely_moved_audio_and_image_files() {
        let (app, root) = test_app();
        let old_dir = root.join("1029").join("打扮").join("新建文件夹");
        std::fs::create_dir_all(&old_dir).unwrap();
        let old_female = old_dir.join("女.mp3");
        let old_male = old_dir.join("男.mp3");
        let old_image = old_dir.join("封面.png");
        std::fs::write(&old_female, [1, 2, 3]).unwrap();
        std::fs::write(&old_male, [4, 5, 6]).unwrap();
        std::fs::write(&old_image, [7, 8, 9]).unwrap();
        insert_typed_resource(
            &app,
            "female-audio",
            "file",
            old_female.to_str().unwrap(),
            old_female.to_str().unwrap(),
        );
        insert_typed_resource(
            &app,
            "male-audio",
            "file",
            old_male.to_str().unwrap(),
            old_male.to_str().unwrap(),
        );
        insert_typed_resource(
            &app,
            "cover-image",
            "image",
            old_image.to_str().unwrap(),
            old_image.to_str().unwrap(),
        );

        let new_female = old_dir.parent().unwrap().join("女.mp3");
        let new_male = old_dir.parent().unwrap().join("男.mp3");
        let new_image = old_dir.parent().unwrap().join("封面.png");
        std::fs::rename(&old_female, &new_female).unwrap();
        std::fs::rename(&old_male, &new_male).unwrap();
        std::fs::rename(&old_image, &new_image).unwrap();
        settle_external_resource_changes(
            app.handle(),
            &[
                old_dir.clone(),
                old_female.clone(),
                old_male.clone(),
                old_image.clone(),
                new_female.clone(),
                new_male.clone(),
                new_image.clone(),
            ],
        );

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(records.len(), 3, "移动后应保留原资源记录，不应重建为新记录");
        for (old_id, new_path, expected_kind) in [
            ("female-audio", new_female, "audio"),
            ("male-audio", new_male, "audio"),
            ("cover-image", new_image, "image"),
        ] {
            let record = records
                .iter()
                .find(|record| record["resource_path"].as_str() == new_path.to_str())
                .unwrap_or_else(|| panic!("应重定向至 {new_path:?}: {records:?}"));
            assert_eq!(record["id"].as_str(), Some(resource_file_id(&new_path).as_str()));
            assert_eq!(record["content"].as_str(), new_path.to_str());
            assert_eq!(record["resource_kind"].as_str(), Some(expected_kind));
            assert_eq!(record["resource_missing"].as_bool(), Some(false));
            assert_ne!(record["id"].as_str(), Some(old_id));
        }
        cleanup(&root);
    }

    #[test]
    fn settle_does_not_redirect_when_same_name_has_multiple_arrivals() {
        let (app, root) = test_app();
        let old_dir = root.join("old-group");
        std::fs::create_dir_all(&old_dir).unwrap();
        let old = old_dir.join("女.mp3");
        std::fs::write(&old, [1, 2, 3]).unwrap();
        insert_typed_resource(
            &app,
            "ambiguous-audio",
            "file",
            old.to_str().unwrap(),
            old.to_str().unwrap(),
        );
        let first = root.join("group-a").join("女.mp3");
        let second = root.join("group-b").join("女.mp3");
        std::fs::create_dir_all(first.parent().unwrap()).unwrap();
        std::fs::create_dir_all(second.parent().unwrap()).unwrap();
        std::fs::write(&first, [4, 5, 6]).unwrap();
        std::fs::write(&second, [7, 8, 9]).unwrap();
        std::fs::remove_file(&old).unwrap();

        settle_external_resource_changes(
            app.handle(),
            &[old, first.clone(), second.clone()],
        );

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(records.len(), 2, "歧义候选应按新文件发现处理，不继承旧记录");
        assert!(records.iter().all(|record| record["id"] != "ambiguous-audio"));
        assert!(records.iter().any(|record| record["resource_path"].as_str() == first.to_str()));
        assert!(records.iter().any(|record| record["resource_path"].as_str() == second.to_str()));
        cleanup(&root);
    }

    #[test]
    fn sync_resource_library_recovers_moved_audio_after_missed_watch_events() {
        let (app, root) = test_app();
        let old_dir = root.join("1029").join("打扮").join("新建文件夹");
        std::fs::create_dir_all(&old_dir).unwrap();
        let old_female = old_dir.join("女.mp3");
        let old_male = old_dir.join("男.mp3");
        std::fs::write(&old_female, [1, 2, 3]).unwrap();
        std::fs::write(&old_male, [4, 5, 6]).unwrap();
        insert_typed_resource(
            &app,
            "female-audio",
            "file",
            old_female.to_str().unwrap(),
            old_female.to_str().unwrap(),
        );
        insert_typed_resource(
            &app,
            "male-audio",
            "file",
            old_male.to_str().unwrap(),
            old_male.to_str().unwrap(),
        );
        let new_female = old_dir.parent().unwrap().join("女.mp3");
        let new_male = old_dir.parent().unwrap().join("男.mp3");
        std::fs::rename(&old_female, &new_female).unwrap();
        std::fs::rename(&old_male, &new_male).unwrap();

        crate::db::sync_resource_library(app.handle());

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(records.len(), 2, "对账应恢复原音频记录，避免清退后重新建档");
        for (old_id, new_path) in [("female-audio", new_female), ("male-audio", new_male)] {
            let record = records
                .iter()
                .find(|record| record["resource_path"].as_str() == new_path.to_str())
                .unwrap_or_else(|| panic!("对账应恢复到 {new_path:?}: {records:?}"));
            assert_eq!(record["resource_kind"].as_str(), Some("audio"));
            assert_eq!(record["resource_missing"].as_bool(), Some(false));
            assert_ne!(record["id"].as_str(), Some(old_id));
        }
        cleanup(&root);
    }

    #[test]
    fn settle_removes_records_when_directory_moved_out_of_library() {
        // 删除到回收站/剪切移出库外 = rename 出监听目录：旧路径事件按
        // stat 裁决为消失，子树记录清退——旧实现按「Modify=到达」处理
        // 会永远漏删（径向菜单/资源页残留已删文件）。
        let (app, root) = test_app();
        let dir = root.join("移出分组");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.mp4");
        std::fs::write(&file, [1]).unwrap();
        insert_resource(&app, "res-out", 1000.0, "", file.to_str().unwrap());
        let outside = std::env::temp_dir().join(format!("out-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&outside).unwrap();

        std::fs::rename(&dir, outside.join("移出分组")).unwrap();
        settle_external_resource_changes(app.handle(), &[dir]);

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(records.len(), 0, "移出库外的目录记录应被清退");
        std::fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn settle_discovers_records_when_whole_directory_moved_in() {
        // 外部把整个目录移入库：事件只报目录本身，子文件应递归补建入库
        // 并按路径归组（旧实现只认文件路径，要等重启对账才能发现）。
        let (app, root) = test_app();
        let outside = std::env::temp_dir().join(format!("in-{}", uuid::Uuid::new_v4()));
        let source = outside.join("素材包");
        std::fs::create_dir_all(source.join("nested")).unwrap();
        std::fs::write(source.join("a.mp4"), [1]).unwrap();
        std::fs::write(source.join("nested").join("b.mp3"), [2]).unwrap();

        let target = root.join("素材包");
        std::fs::rename(&source, &target).unwrap();
        settle_external_resource_changes(app.handle(), std::slice::from_ref(&target));

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(records.len(), 2, "目录内文件应递归补建");
        let groups: Vec<String> = records
            .iter()
            .map(|r| r["resource_group"].as_str().unwrap_or("").to_string())
            .collect();
        assert!(
            groups.iter().all(|group| group == "素材包"),
            "补建记录应归入新分组: {groups:?}"
        );
        assert!(records.iter().any(|r| r["id"].as_str()
            == Some(resource_file_id(&target.join("a.mp4")).as_str())));
        std::fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn settle_single_file_trash_rename_swaps_record() {
        // 库内单文件改名：旧路径记录按「文件不在」清退，新路径按发现
        // 时间补建——不产生幽灵重复条目（外部改名等价于删旧建新）。
        let (app, root) = test_app();
        let old_file = root.join("old.mp4");
        std::fs::write(&old_file, [1, 2, 3]).unwrap();
        insert_resource(&app, "res-old-vid", 1000.0, "", old_file.to_str().unwrap());
        let new_file = root.join("new.mp4");
        std::fs::rename(&old_file, &new_file).unwrap();

        settle_external_resource_changes(app.handle(), &[old_file, new_file.clone()]);

        let records = get_clipboard_records_inner(
            &app.handle().clone(),
            None,
            Some(50),
            Some(0),
            Some("resources".to_string()),
            None,
            Some("recent".into()),
        )
        .unwrap();
        assert_eq!(records.len(), 1, "应恰好一条记录（无幽灵无重复）");
        assert_eq!(records[0]["resource_path"].as_str(), Some(new_file.to_str().unwrap()));
        assert_eq!(
            records[0]["id"].as_str(),
            Some(resource_file_id(&new_file).as_str())
        );
    }

    #[test]
    fn normalize_file_backed_text_records_repairs_edited_demotions() {
        // 回归锚点：详情页编辑保存曾把文件承载文本资源降级为 text/link 并把
        // 全文写进 content，粘贴/拖出/预览从此绕过文件，外部编辑文件后取到
        // 过期内容。启动归一须把「resource_path 指向存在的文本扩展名文件」
        // 的降级行恢复为 file 形态（content 归位为路径）；文件缺失或非文本
        // 扩展名的行保持原样，交由展示层摘要兜底。
        let (app, root) = test_app();
        let live = root.join("edited.txt");
        std::fs::write(&live, "最新正文\n").unwrap();
        insert_typed_resource(
            &app,
            "demoted-txt",
            "text",
            "过期的正文副本",
            live.to_str().unwrap(),
        );
        insert_typed_resource(
            &app,
            "demoted-link",
            "link",
            "https://example.com/旧文案",
            live.to_str().unwrap(),
        );
        let missing = root.join("gone.txt");
        insert_typed_resource(&app, "demoted-missing", "text", "正文", missing.to_str().unwrap());
        let binary = root.join("raw.dat");
        std::fs::write(&binary, b"\x00\x01").unwrap();
        insert_typed_resource(&app, "demoted-dat", "text", "正文", binary.to_str().unwrap());

        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            let normalized = normalize_file_backed_text_records(&conn);
            assert_eq!(normalized, 2, "仅存在的文本扩展名行参与归一");
            for id in ["demoted-txt", "demoted-link"] {
                let (record_type, content): (String, String) = conn
                    .query_row(
                        "SELECT type, content FROM clipboard_records WHERE id = ?1",
                        [&id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .unwrap();
                assert_eq!(record_type, "file", "{id} 应回归 file 形态");
                assert_eq!(
                    slash_normalized(&content),
                    slash_normalized(live.to_str().unwrap()),
                    "{id} 的 content 应归位为文件路径",
                );
            }
            let remaining_demoted: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM clipboard_records
                     WHERE id IN ('demoted-missing', 'demoted-dat') AND type <> 'file'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(remaining_demoted, 2, "文件缺失/非文本扩展名的行保持原样");
        }
        cleanup(&root);
    }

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
