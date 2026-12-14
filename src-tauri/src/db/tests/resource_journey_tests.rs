// 资源命令行为测试 · 全链路组合与全视图排序：自 resource_command_tests.rs 按被测主题拆出
//（2026-12-14，守卫规则 31）；测试体与断言零改动，夹具经 resource_command_support 引入。
use super::resource_command_support::*;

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
