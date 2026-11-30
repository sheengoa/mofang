    use crate::db::path_within_any;
    use std::path::{Path, PathBuf};

    fn roots() -> Vec<PathBuf> {
        vec![PathBuf::from("data").join("lib")]
    }

    #[test]
    fn native_separated_paths_respect_managed_roots() {
        let root = roots();
        let inside = PathBuf::from("data").join("lib").join("images").join("a.png");
        // 前缀相似但目录名不同（"library"/"libx"）不得放行。
        let lookalike = PathBuf::from("data").join("library").join("x.png");
        let prefix_trick = PathBuf::from("data").join("libx").join("y.png");
        assert!(path_within_any(&inside, &root));
        assert!(!path_within_any(&lookalike, &root));
        assert!(!path_within_any(&prefix_trick, &root));
        assert!(!path_within_any(Path::new(""), &root));
        // 注意：`..` 组件的防穿越在 is_app_managed_path 入口层拒绝，
        // 不属于本纯函数的合同（其组件比较会忽略非 Normal 组件）。
    }
