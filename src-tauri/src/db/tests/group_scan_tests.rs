    use crate::db::{scan_resource_files, scan_resource_files_under};

    /// 子树扫描：只返回目标分组目录下的文件，分组仍相对库根计算；
    /// 全库扫描结果包含它（子树限定的语义补集校验）。
    #[test]
    fn scan_resource_files_under_limits_to_target_subtree() {
        let root = std::env::temp_dir().join(format!(
            "copy-creator-scan-under-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(root.join("Group/nested")).unwrap();
        std::fs::create_dir_all(root.join("Other")).unwrap();
        std::fs::write(root.join("Group/a.txt"), "a").unwrap();
        std::fs::write(root.join("Group/nested/b.txt"), "b").unwrap();
        std::fs::write(root.join("Other/c.txt"), "c").unwrap();
        std::fs::write(root.join("top.txt"), "t").unwrap();

        let under = scan_resource_files_under(&root, &root.join("Group"));
        // 断言以 `/` 分隔符书写；Windows 实际路径为 `\`，归一后比较。
        let mut under_paths = under
            .iter()
            .map(|entry| {
                entry
                    .path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
                    .replace(['\\'], "/")
            })
            .collect::<Vec<_>>();
        under_paths.sort();
        assert_eq!(under_paths, vec!["Group/a.txt", "Group/nested/b.txt"]);
        assert!(under
            .iter()
            .all(|entry| entry.group == "Group" || entry.group == "Group/nested"));

        let all = scan_resource_files(&root);
        assert!(all.len() >= under.len());

        let _ = std::fs::remove_dir_all(root);
    }
