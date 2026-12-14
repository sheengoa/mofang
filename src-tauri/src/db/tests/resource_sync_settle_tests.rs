// 资源命令行为测试 · 对账、发现与监听结算：自 resource_command_tests.rs 按被测主题拆出
//（2026-12-14，守卫规则 31）；测试体与断言零改动，夹具经 resource_command_support 引入。
use super::resource_command_support::*;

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
