    use crate::db::path_within_any;
    use std::path::{Path, PathBuf};

    fn roots() -> Vec<PathBuf> {
        vec![
            PathBuf::from(r"C:\Users\u\AppData\Roaming\com.copycreator.app"),
            PathBuf::from(r"D:\lib"),
        ]
    }

    /// 存储目录内（含子目录）放行；目录外绝对路径与目录外前缀一律拒绝。
    #[test]
    fn allows_only_paths_under_managed_roots() {
        assert!(path_within_any(
            Path::new(r"C:\Users\u\AppData\Roaming\com.copycreator.app\images\a.png"),
            &roots()
        ));
        assert!(path_within_any(Path::new(r"D:\lib\Group\b.txt"), &roots()));
        assert!(!path_within_any(Path::new(r"C:\Windows\system32\cmd.exe"), &roots()));
        // 前缀相似但目录名不同（"library" vs "lib"）不得放行。
        assert!(!path_within_any(Path::new(r"D:\library\x.png"), &roots()));
    }

    /// 大小写不敏感（Windows 语义）；空路径拒绝。
    #[test]
    fn comparison_is_case_insensitive_and_rejects_empty() {
        assert!(path_within_any(
            Path::new(r"c:\users\U\appdata\roaming\COM.COPYCREATOR.APP\images\a.png"),
            &roots()
        ));
        assert!(!path_within_any(Path::new(""), &roots()));
    }
