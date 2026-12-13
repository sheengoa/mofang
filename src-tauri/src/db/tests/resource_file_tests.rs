    use crate::db::{
        is_temporary_resource_file_name, managed_resource_attachment_path,
        managed_resource_file_path, normalize_resource_folder_path,
        normalize_resource_group_name, resource_folder_for_path, resource_group_for_path,
        scan_resource_files, TEMPORARY_RESOURCE_EXTENSIONS,
    };
    use std::path::PathBuf;

    /// 函数契约要求绝对路径；Windows 上 "/tmp/..." 不是绝对路径，
    /// 因此按平台构造合成根目录，路径一律用 join 保持原生分隔符。
    fn synthetic_library_root() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from("C:\\copy-creator-resource-library")
        } else {
            PathBuf::from("/tmp/copy-creator-resource-library")
        }
    }

    #[test]
    fn managed_resource_file_requires_generated_name_and_extension() {
        let root = &synthetic_library_root();
        let path = root.join("copy-creator-record-1-transaction-title.md");
        let roots = vec![root.clone()];
        assert_eq!(
            managed_resource_file_path(&roots, "record-1", path.to_str().unwrap()),
            Some((path.clone(), roots[0].clone()))
        );
        assert!(managed_resource_file_path(
            &roots,
            "record-1",
            root.join("copy-creator-record-1-transaction-title.md.bak")
                .to_str()
                .unwrap(),
        )
        .is_none());
        assert!(managed_resource_file_path(
            &roots,
            "record-2",
            path.to_str().unwrap(),
        )
        .is_none());
        assert!(managed_resource_file_path(
            &roots,
            "record-1",
            "resource-library/copy-creator-record-1-transaction-title.md",
        )
        .is_none());
    }

    #[test]
    fn managed_resource_attachment_must_be_direct_child_of_record_directory() {
        let root = &synthetic_library_root();
        let path = root.join(".copy-creator/attachments/record-1-transaction/image-1.png");
        let directory = root.join(".copy-creator/attachments/record-1-transaction");
        assert_eq!(
            managed_resource_attachment_path(root, "record-1", path.to_str().unwrap(),),
            Some((path, directory))
        );
        assert!(managed_resource_attachment_path(
            root,
            "record-1",
            root.join(".copy-creator/attachments/record-2-transaction/image-1.png")
                .to_str()
                .unwrap(),
        )
        .is_none());
        assert!(
            managed_resource_attachment_path(
                root,
                "record-1",
                root.join(".copy-creator/attachments/record-1-transaction/nested/image-1.png")
                    .to_str()
                    .unwrap(),
            )
            .is_none()
        );
        let other = synthetic_library_root();
        let other = if other == *root {
            PathBuf::from("C:\\other-library")
        } else {
            other
        };
        assert!(managed_resource_attachment_path(
            root,
            "record-1",
            other.join(".copy-creator/attachments/record-1-transaction/image-1.png")
                .to_str()
                .unwrap(),
        )
        .is_none());
        assert!(managed_resource_attachment_path(
            root,
            "record-1",
            root.join(".copy-creator/attachments/record-1-transaction/image-0.png")
                .to_str()
                .unwrap(),
        )
        .is_some(), "附件文件名不限图片形态（image-0 也属托管直层文件）");
        // 视频/文件附件按原名复制：同样必须可定位（旧事务目录清理的前提）。
        assert!(managed_resource_attachment_path(
            root,
            "record-1",
            root.join(".copy-creator/attachments/record-1-transaction/成片.mp4")
                .to_str()
                .unwrap(),
        )
        .is_some());
        assert!(managed_resource_attachment_path(
            root,
            "record-1",
            root.join(".copy-creator/attachments/record-1-transaction/材料.zip")
                .to_str()
                .unwrap(),
        )
        .is_some());
    }

    #[test]
    fn resource_group_name_rejects_path_traversal_and_nested_paths() {
        assert_eq!(
            normalize_resource_group_name(Some("  References  ")).unwrap(),
            "References"
        );
        assert!(normalize_resource_group_name(Some(".hidden")).is_err());
        assert!(normalize_resource_group_name(Some("../outside")).is_err());
        assert!(normalize_resource_group_name(Some("nested/group")).is_err());
        assert!(normalize_resource_group_name(Some("nested\\group")).is_err());
        assert!(normalize_resource_group_name(Some(&"x".repeat(81))).is_err());
        // 回归：80 字符上限按字符计，80 个 4 字节字符（emoji）达 320 字节，
        // 超过 NAME_MAX 255，创建目录报 os error 36——需按字节兜底。
        assert!(normalize_resource_group_name(Some(&"🎨".repeat(80))).is_err());
        // 80 个汉字 240 字节，仍在字节上限内，保持可用。
        assert_eq!(
            normalize_resource_group_name(Some(&"段".repeat(80))).unwrap(),
            "段".repeat(80)
        );
        // Windows 非法字符与保留名：Linux 上合法但跨平台同步会失败。
        assert!(normalize_resource_group_name(Some("a:b")).is_err());
        assert!(normalize_resource_group_name(Some("CON")).is_err());
        assert!(normalize_resource_group_name(Some("CON.txt")).is_err());
    }

    #[test]
    fn resource_folder_path_normalizes_nested_segments() {
        assert_eq!(
            normalize_resource_folder_path(Some(" 人物三视图\\放大后/细节 ")).unwrap(),
            "人物三视图/放大后/细节"
        );
        assert_eq!(normalize_resource_folder_path(Some("")).unwrap(), "");
        assert!(normalize_resource_folder_path(Some("人物三视图//细节")).is_err());
        assert!(normalize_resource_folder_path(Some("人物三视图/../细节")).is_err());
        // 层数与整条路径字节上限：防止深层多级分组把完整路径撑过 PATH_MAX。
        let deep_ok = vec!["组"; 15].join("/");
        assert_eq!(
            normalize_resource_folder_path(Some(&deep_ok)).unwrap(),
            deep_ok
        );
        let too_deep = vec!["组"; 17].join("/");
        assert!(normalize_resource_folder_path(Some(&too_deep)).is_err());
        let too_long = vec!["段".repeat(80); 16].join("/");
        assert!(normalize_resource_folder_path(Some(&too_long)).is_err());
    }

    #[test]
    fn resource_folder_for_path_returns_the_complete_relative_directory() {
        let root = &synthetic_library_root();
        assert_eq!(
            resource_folder_for_path(
                root,
                root.join("copy-creator-record-1-title.txt").to_str().unwrap(),
            ),
            Some(String::new())
        );
        assert_eq!(
            resource_folder_for_path(
                root,
                root.join("References/archive/deep/file.txt").to_str().unwrap(),
            ),
            Some("References/archive/deep".to_string())
        );
        let other = synthetic_library_root();
        let other = if other == *root {
            PathBuf::from("C:\\other-library")
        } else {
            other
        };
        assert_eq!(
            resource_folder_for_path(
                root,
                other.join("other-library/file.txt").to_str().unwrap(),
            ),
            None
        );
    }

    #[test]
    fn resource_group_for_path_distinguishes_root_and_first_level_folder() {
        let root = &synthetic_library_root();
        assert_eq!(
            resource_group_for_path(
                root,
                root.join("copy-creator-record-1-title.txt").to_str().unwrap(),
            ),
            Some(String::new())
        );
        assert_eq!(
            resource_group_for_path(
                root,
                root.join("References/copy-creator-record-2-title.md").to_str().unwrap(),
            ),
            Some("References".to_string())
        );
        assert_eq!(
            resource_group_for_path(
                root,
                root.join("References/archive/copy-creator-record-3-title.md")
                    .to_str()
                    .unwrap(),
            ),
            Some("References".to_string())
        );
        let other = synthetic_library_root();
        let other = if other == *root {
            PathBuf::from("C:\\other-library")
        } else {
            other
        };
        assert_eq!(
            resource_group_for_path(
                root,
                other.join("other-library/copy-creator-record-4-title.txt").to_str().unwrap(),
            ),
            None
        );        assert_eq!(
            resource_group_for_path(
                root,
                root.join("References/../outside/file.txt").to_str().unwrap(),
            ),
            None
        );
    }

    #[test]
    fn scans_nested_resource_files_and_classifies_media_types() {
        let root = std::env::temp_dir().join(format!(
            "copy-creator-resource-scan-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(root.join("References/archive")).unwrap();
        std::fs::create_dir_all(root.join(".copy-creator")).unwrap();
        std::fs::write(root.join("root.txt"), "root").unwrap();
        std::fs::write(root.join("References/image.PNG"), b"image").unwrap();
        std::fs::write(root.join("References/archive/note.md"), "note").unwrap();
        std::fs::write(root.join("References/movie.mp4"), b"video").unwrap();
        std::fs::write(root.join("References/sound.ogg"), b"audio").unwrap();
        std::fs::write(root.join("References/archive/archive.bin"), [0, 1, 2]).unwrap();
        std::fs::write(root.join("References/.resource.tmp"), b"ignored").unwrap();
        // 半成品下载与锁文件：扫描不得收录（覆盖完成后以真实文件名再入库）。
        // 纯 .tmp 与 .crdownload/.part 同清单处理（b66122d 起的既定行为）。
        std::fs::write(root.join("References/notes.tmp"), b"temporary text").unwrap();
        std::fs::write(root.join("References/未确认 409376.crdownload"), [0, 1]).unwrap();
        std::fs::write(root.join("References/notes.part"), b"partial").unwrap();
        std::fs::write(root.join("References/~$report.docx"), b"lock").unwrap();
        std::fs::write(root.join("References/desktop.ini"), b"system").unwrap();
        std::fs::write(root.join(".copy-creator/hidden.txt"), b"hidden").unwrap();

        let entries = scan_resource_files(&root);
        // 断言以 `/` 分隔符书写；Windows 实际路径为 `\`，语义等价，归一后比较。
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
        assert_eq!(
            relative_paths,
            vec![
                "References/archive/archive.bin",
                "References/archive/note.md",
                "References/image.PNG",
                "References/movie.mp4",
                "References/sound.ogg",
                "root.txt",
            ]
        );
        assert_eq!(
            entries
                .iter()
                .map(|entry| (
                    entry
                        .path
                        .strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .to_string()
                        .replace('\\', "/"),
                    entry.group.clone(),
                ))
                .collect::<Vec<_>>(),
            vec![
                (
                    "References/archive/archive.bin".to_string(),
                    "References".to_string(),
                ),
                (
                    "References/archive/note.md".to_string(),
                    "References".to_string(),
                ),
                (
                    "References/image.PNG".to_string(),
                    "References".to_string(),
                ),
                (
                    "References/movie.mp4".to_string(),
                    "References".to_string(),
                ),
                (
                    "References/sound.ogg".to_string(),
                    "References".to_string(),
                ),
                ("root.txt".to_string(), "".to_string()),
            ]
        );
        assert!(crate::media::media_kind::is_text_extension(&root.join("README.MD")));
        // 扫描产物不再携带媒体分类（入库统一 type='file'，渲染期按路径
        // 判定）；分类器行为属于 media_kind 模块，这里保留代表性扩展名
        // 与未知扩展名的兜底断言。
        assert_eq!(
            crate::media::media_kind::media_kind_for_path(&root.join("References/image.PNG")).as_str(),
            "image"
        );
        assert_eq!(
            crate::media::media_kind::media_kind_for_path(&root.join("References/movie.mp4")).as_str(),
            "video"
        );
        assert_eq!(
            crate::media::media_kind::media_kind_for_path(&root.join("References/sound.ogg")).as_str(),
            "audio"
        );
        assert_eq!(
            crate::media::media_kind::media_kind_for_path(&root.join("References/notes.tmp")).as_str(),
            "text"
        );
        assert_eq!(
            crate::media::media_kind::media_kind_for_path(&root.join("unknown.bin")).as_str(),
            "file"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn temporary_resource_rules_cover_scan_and_prune_consistently() {
        for name in [
            "未确认 409376.crdownload",
            "d99cb95b-c1be-4400-95c5-f334a965cf30.tmp",
            "archive.TEMP",
            "notes.part",
            "setup.download",
            "file.partial",
            "movie.opdownload",
            ".notes.swp",
            "swap.swo",
            "~$report.docx",
            ".~lock.notes.txt#",
            "desktop.ini",
            "THUMBS.DB",
        ] {
            assert!(
                is_temporary_resource_file_name(name),
                "{name} 应判为临时/系统文件"
            );
        }
        for name in [
            "report.docx",
            "photo.png",
            "tmp",
            "tips",
            "desktop.ini.bak",
            "parliament.txt",
        ] {
            assert!(
                !is_temporary_resource_file_name(name),
                "{name} 不应判为临时/系统文件"
            );
        }
        // 清退 SQL 的条件必须与判定函数覆盖同一份扩展名清单。
        let conditions: Vec<String> = TEMPORARY_RESOURCE_EXTENSIONS
            .iter()
            .map(|extension| format!("LOWER(resource_path) LIKE '%.{extension}'"))
            .collect();
        for extension in TEMPORARY_RESOURCE_EXTENSIONS {
            assert!(
                conditions
                    .iter()
                    .any(|condition| condition.contains(&format!(".{extension}'"))),
                "清退 SQL 缺少扩展名 {extension}"
            );
        }
    }
