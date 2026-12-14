// 资源命令行为测试 · 文本预览、全文与正文写入：自 resource_command_tests.rs 按被测主题拆出
//（2026-12-14，守卫规则 31）；测试体与断言零改动，夹具经 resource_command_support 引入。
use super::resource_command_support::*;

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
