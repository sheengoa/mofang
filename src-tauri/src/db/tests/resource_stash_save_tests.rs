// 资源命令行为测试 · 新建/编辑保存的资源化路径：自 resource_command_tests.rs 按被测主题拆出
//（2026-12-14，守卫规则 31）；测试体与断言零改动，夹具经 resource_command_support 引入。
use super::resource_command_support::*;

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
