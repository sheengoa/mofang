// 资源命令行为测试 · 目录改名/移动的重定向保元数据：自 resource_command_tests.rs 按被测主题拆出
//（2026-12-14，守卫规则 31）；测试体与断言零改动，夹具经 resource_command_support 引入。
use super::resource_command_support::*;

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
