    use crate::db::canvas::{parse_node_meta_lenient, NodeMeta, CANVAS_SCHEMA_SQL};
    use crate::db::{ensure_schema, Connection, MIGRATED_BUSINESS_TABLES};
    use rusqlite::params;

    fn canvas_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        conn.execute_batch(CANVAS_SCHEMA_SQL).unwrap();
        conn
    }

    fn full_conn() -> Connection {
        // 走完整 ensure_schema（主批次 + 工程 + 画布三批次），验证画布
        // 建表在真实启动路径下生效。
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        ensure_schema(&conn).unwrap();
        conn
    }

    fn count(conn: &Connection, sql: &str) -> i64 {
        conn.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn count_params(conn: &Connection, sql: &str, p: &[&dyn rusqlite::ToSql]) -> i64 {
        conn.query_row(sql, p, |row| row.get(0)).unwrap()
    }

    #[test]
    fn schema_creates_all_canvas_tables() {
        let conn = canvas_conn();
        for table in ["canvases", "canvas_nodes", "canvas_connections"] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    params![table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "{table} 未建表");
        }
    }

    #[test]
    fn ensure_schema_creates_canvas_tables() {
        let conn = full_conn();
        for table in ["canvases", "canvas_nodes", "canvas_connections"] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    params![table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "{table} 应随 ensure_schema 建立");
        }
        // canvases 表可查。
        let n: i64 = count(&conn, "SELECT COUNT(*) FROM canvases");
        assert_eq!(n, 0);
    }

    #[test]
    fn migrated_tables_include_canvas_schema() {
        // 新表漏登记 MIGRATED_BUSINESS_TABLES 会导致换存储目录丢画布数据。
        for table in ["canvases", "canvas_nodes", "canvas_connections"] {
            assert!(
                MIGRATED_BUSINESS_TABLES.contains(&table),
                "{table} 未登记进 MIGRATED_BUSINESS_TABLES"
            );
        }
    }

    #[test]
    fn canvas_crud_and_aggregates() {
        let conn = canvas_conn();
        let canvas = crate::db::canvas::create_canvas(&conn, "  测试画布  ").unwrap();
        let canvas_id = canvas["id"].as_str().unwrap();
        assert_eq!(canvas["name"], "测试画布");

        // 空名建画布给默认名。
        let unnamed = crate::db::canvas::create_canvas(&conn, "   ").unwrap();
        assert_eq!(unnamed["name"], "未命名画布");

        crate::db::canvas::rename_canvas(&conn, canvas_id, "改名后").unwrap();
        assert!(crate::db::canvas::rename_canvas(&conn, canvas_id, "  ").is_err());

        // 节点体系 v2：加载/生成/输出三类 + 便签；未传 metadata 用默认值。
        let text = crate::db::canvas::create_node(
            &conn, canvas_id, "load_text", "文本", 10.0, 20.0, Some(200.0), Some(120.0), "", "",
        )
        .unwrap();
        let image = crate::db::canvas::create_node(
            &conn, canvas_id, "gen_image", "生图", 300.0, 20.0, None, None, "", "",
        )
        .unwrap();
        let refn = crate::db::canvas::create_node(
            &conn, canvas_id, "load_image", "参考图", 10.0, 200.0, None, None, "assets/foo.png", "",
        )
        .unwrap();
        let note = crate::db::canvas::create_node(
            &conn, canvas_id, "note", "", 300.0, 200.0, None, None, "", "",
        )
        .unwrap();
        let preview = crate::db::canvas::create_node(
            &conn, canvas_id, "preview_image", "", 600.0, 20.0, None, None, "", "",
        )
        .unwrap();
        assert_eq!(text["metadata"]["kind"], "load_text");
        assert_eq!(image["metadata"]["kind"], "gen_image");
        assert_eq!(image["metadata"]["status"], "idle");
        assert_eq!(image["metadata"]["params"]["count"], 1);
        assert_eq!(refn["metadata"]["kind"], "load_image");
        assert_eq!(refn["resource_path"], "assets/foo.png");
        assert_eq!(note["metadata"]["kind"], "note");
        assert_eq!(preview["metadata"]["kind"], "preview_image");
        assert_eq!(text["width"], 200.0);
        assert!(image["width"].is_null());

        // 旧三类型已迁移，拒绝创建。
        assert!(crate::db::canvas::create_node(
            &conn, canvas_id, "text", "", 0.0, 0.0, None, None, "", ""
        )
        .is_err());

        let text_id = text["id"].as_str().unwrap();
        let image_id = image["id"].as_str().unwrap();
        let ref_id = refn["id"].as_str().unwrap();
        let note_id = note["id"].as_str().unwrap();

        // 多入线：两个上游连同一目标都成立（v2 连线语义），落点端口随线记录。
        let w1 = crate::db::canvas::connect(&conn, canvas_id, text_id, image_id, "text").unwrap();
        crate::db::canvas::connect(&conn, canvas_id, ref_id, image_id, "image").unwrap();
        assert_eq!(
            count_params(
                &conn,
                "SELECT COUNT(*) FROM canvas_connections WHERE canvas_id = ?1",
                &[&canvas_id]
            ),
            2
        );

        // 同源重复：INSERT OR IGNORE 去重，返回既有行。
        let dup = crate::db::canvas::connect(&conn, canvas_id, text_id, image_id, "text").unwrap();
        assert_eq!(dup["id"], w1["id"]);
        assert_eq!(dup["to_port"], "text");
        assert_eq!(
            count_params(
                &conn,
                "SELECT COUNT(*) FROM canvas_connections WHERE canvas_id = ?1",
                &[&canvas_id]
            ),
            2
        );

        // 自连与跨画布拒绝。
        assert!(crate::db::canvas::connect(&conn, canvas_id, text_id, text_id, "text").is_err());
        let other_canvas = unnamed["id"].as_str().unwrap();
        assert!(crate::db::canvas::connect(&conn, other_canvas, text_id, image_id, "text").is_err());

        // 聚合视图。
        let list = crate::db::canvas::list_canvases(&conn).unwrap();
        assert_eq!(list.len(), 2);
        let mine = list.iter().find(|c| c["id"] == canvas["id"]).unwrap();
        assert_eq!(mine["node_count"], 5);
        assert_eq!(mine["connection_count"], 2);

        // 图谱加载。
        let graph = crate::db::canvas::get_canvas_graph(&conn, canvas_id).unwrap();
        assert_eq!(graph["canvas"]["name"], "改名后");
        assert_eq!(graph["nodes"].as_array().unwrap().len(), 5);
        assert_eq!(graph["connections"].as_array().unwrap().len(), 2);

        // 摘线换目标：改写 to_node 与落点口。
        let rewired = crate::db::canvas::rewire(&conn, w1["id"].as_str().unwrap(), note_id, "").unwrap();
        assert_eq!(rewired["to_node"], note_id);
        assert_eq!(rewired["to_port"], "");

        // 换到已有同源连线的目标 = 合并：本线删除，返回既有行。
        let again = crate::db::canvas::rewire(&conn, rewired["id"].as_str().unwrap(), image_id, "text").unwrap();
        assert_eq!(again["id"], w1["id"]);
        assert_eq!(again["to_port"], "text");
        assert_eq!(
            count_params(
                &conn,
                "SELECT COUNT(*) FROM canvas_connections WHERE canvas_id = ?1",
                &[&canvas_id]
            ),
            2
        );

        // 布局批量落盘。
        crate::db::canvas::save_layout(
            &conn,
            canvas_id,
            &[serde_json::json!({ "id": text_id, "pos_x": 111.0, "pos_y": 222.0 })],
        )
        .unwrap();
        let (x, y): (f64, f64) = conn
            .query_row(
                "SELECT pos_x, pos_y FROM canvas_nodes WHERE id = ?1",
                params![text_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((x, y), (111.0, 222.0));

        // 节点内容更新：标题与 metadata。
        let updated = crate::db::canvas::update_node(
            &conn,
            text_id,
            Some("新文本".into()),
            Some(r#"{"kind":"load_text","content":"正文"}"#.into()),
            None,
        )
        .unwrap();
        assert_eq!(updated["title"], "新文本");
        assert_eq!(updated["metadata"]["content"], "正文");
        // resource_path 更新并归一反斜杠。
        let repath = crate::db::canvas::update_node(
            &conn,
            text_id,
            None,
            None,
            Some("assets\\bar.png".into()),
        )
        .unwrap();
        assert_eq!(repath["resource_path"], "assets/bar.png");

        // 删节点级联清两端连线。
        crate::db::canvas::delete_node(&conn, ref_id).unwrap();
        assert_eq!(
            count_params(
                &conn,
                "SELECT COUNT(*) FROM canvas_connections WHERE canvas_id = ?1",
                &[&canvas_id]
            ),
            1
        );

        // 删画布级联清节点与连线（未命名画布无节点无连线）。
        crate::db::canvas::delete_canvas(&conn, canvas_id).unwrap();
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM canvas_nodes"), 0);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM canvas_connections"), 0);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM canvases"), 1);
    }

    #[test]
    fn viewport_and_layout_do_not_bump_updated_at() {
        let conn = canvas_conn();
        let canvas = crate::db::canvas::create_canvas(&conn, "布局不重排").unwrap();
        let canvas_id = canvas["id"].as_str().unwrap();
        let node = crate::db::canvas::create_node(
            &conn, canvas_id, "load_text", "", 0.0, 0.0, None, None, "", "",
        )
        .unwrap();
        let before: String = conn
            .query_row(
                "SELECT updated_at FROM canvases WHERE id = ?1",
                params![canvas_id],
                |row| row.get(0),
            )
            .unwrap();

        crate::db::canvas::set_viewport(&conn, canvas_id, 12.0, 34.0, 1.5).unwrap();
        crate::db::canvas::save_layout(
            &conn,
            canvas_id,
            &[serde_json::json!({ "id": node["id"], "pos_x": 1.0, "pos_y": 2.0, "width": 300.0, "height": 200.0 })],
        )
        .unwrap();

        let after: String = conn
            .query_row(
                "SELECT updated_at FROM canvases WHERE id = ?1",
                params![canvas_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(before, after, "视口/布局落盘不应重排画布列表");
        let (vx, vy, vk): (f64, f64, f64) = conn
            .query_row(
                "SELECT viewport_x, viewport_y, viewport_k FROM canvases WHERE id = ?1",
                params![canvas_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!((vx, vy, vk), (12.0, 34.0, 1.5));
    }

    #[test]
    fn node_meta_serde_roundtrip() {
        // 代表性变体序列化 → 解析往返（旧类型与 v2 新类型）。
        let metas = vec![
            NodeMeta::LoadText { content: "你好".into() },
            NodeMeta::Note { content: "便签".into() },
            NodeMeta::LoadImage {},
            NodeMeta::GenImage {
                params: crate::db::canvas::ImageGenParams {
                    model: "gpt-image-1".into(),
                    size: "1024x1024".into(),
                    count: 2,
                },
                status: crate::db::canvas::ImageNodeStatus::Generating,
                error: String::new(),
                images: vec![crate::db::canvas::GeneratedImage {
                    width: 1024,
                    height: 1024,
                    bytes: 2048,
                    resource_path: "画布产物/a.png".into(),
                    primary: true,
                }],
            },
            NodeMeta::GenVideo {
                params: crate::db::canvas::ImageGenParams::default(),
                status: crate::db::canvas::ImageNodeStatus::Idle,
                error: String::new(),
            },
            NodeMeta::SaveImage {
                status: "saved".into(),
                error: String::new(),
                target: "library".into(),
                saved_path: "画布产物/a.png".into(),
                auto_target: "dir".into(),
                auto_dir: "D:/out".into(),
                auto_state: "saved".into(),
                auto_error: String::new(),
                auto_fingerprint: "fp".into(),
                auto_group: "方案图".into(),
                auto_name: "截图".into(),
            },
            NodeMeta::PreviewVideo {},
            NodeMeta::CollectionImage { order: vec!["n-1".into(), "n-2".into()] },
            NodeMeta::CollectionText { order: Vec::new() },
            NodeMeta::CollectionVideo { order: vec!["n-3".into()] },
            // 视频工具节点（2026-11-02）：三个新变体参数字段
            NodeMeta::VideoFirstFrame {
                video_path: "a.mp4".into(),
                status: String::new(),
                error: String::new(),
            },
            NodeMeta::VideoSeekFrame { video_path: "a.mp4".into(), start_secs: 12.48, status: String::new(), error: String::new() },
            NodeMeta::VideoToGif { video_path: "a.mp4".into(), start_secs: 5.0, duration_secs: 3.0, status: String::new(), error: String::new() },
            NodeMeta::VideoExtractAudio { video_path: "a.mp4".into(), start_secs: 0.0, duration_secs: 0.0, format: "aac".into(), status: String::new(), error: String::new() },
        ];
        for meta in metas {
            let raw = serde_json::to_string(&meta).unwrap();
            let back = serde_json::from_str::<NodeMeta>(&raw).unwrap();
            assert_eq!(back, meta);
        }
    }

    #[test]
    fn node_meta_lenient_read_paths() {
        // 缺字段补默认（Image JSON 只有 kind）。
        let meta = parse_node_meta_lenient("image", r#"{"kind":"image"}"#);
        match meta {
            NodeMeta::Image { status, images, .. } => {
                assert_eq!(status, crate::db::canvas::ImageNodeStatus::Idle);
                assert!(images.is_empty());
            }
            _ => panic!("应为 Image 变体"),
        }
        // kind 与类型列不符 → 回退类型默认值，不阻断加载。
        let meta = parse_node_meta_lenient("load_text", r#"{"kind":"note","content":"x"}"#);
        assert_eq!(meta, NodeMeta::LoadText { content: String::new() });
        // 损坏 JSON → 回退默认。
        let meta = parse_node_meta_lenient("note", "not-json");
        assert_eq!(meta, NodeMeta::Note { content: String::new() });
    }

    #[test]
    fn node_meta_strict_write_paths() {
        let conn = canvas_conn();
        let canvas = crate::db::canvas::create_canvas(&conn, "t").unwrap();
        let canvas_id = canvas["id"].as_str().unwrap();
        // 未知节点类型拒绝。
        assert!(crate::db::canvas::create_node(
            &conn, canvas_id, "video", "", 0.0, 0.0, None, None, "", ""
        )
        .is_err());
        // 旧三类型已迁移，拒绝创建。
        assert!(crate::db::canvas::create_node(
            &conn, canvas_id, "text", "", 0.0, 0.0, None, None, "", ""
        )
        .is_err());
        // metadata kind 与类型列不符拒绝落库。
        let raw = r#"{"kind":"image","params":{},"status":"idle","error":"","images":[]}"#;
        assert!(crate::db::canvas::create_node(
            &conn, canvas_id, "load_text", "", 0.0, 0.0, None, None, "", raw
        )
        .is_err());
        // 合法 metadata 落库后原样返回。
        let node = crate::db::canvas::create_node(
            &conn,
            canvas_id,
            "load_text",
            "",
            0.0,
            0.0,
            None,
            None,
            "",
            r#"{"kind":"load_text","content":"a"}"#,
        )
        .unwrap();
        assert_eq!(node["metadata"]["content"], "a");
    }

    #[test]
    fn groups_roundtrip_and_validation() {
        let conn = canvas_conn();
        let canvas = crate::db::canvas::create_canvas(&conn, "t").unwrap();
        let canvas_id = canvas["id"].as_str().unwrap();
        // 新画布 groups 为空数组。
        assert_eq!(canvas["groups"], serde_json::json!([]));
        let graph = crate::db::canvas::get_canvas_graph(&conn, canvas_id).unwrap();
        assert_eq!(graph["canvas"]["groups"], serde_json::json!([]));

        // 全量写入 → 读回一致；列表聚合行同样带 groups。
        let groups = r#"[{"id":"ng1","label":"组","members":["n1","n2"]}]"#;
        let value = crate::db::canvas::set_groups(&conn, canvas_id, groups).unwrap();
        assert_eq!(value["groups"][0]["id"], "ng1");
        assert_eq!(value["groups"][0]["members"][1], "n2");
        let graph = crate::db::canvas::get_canvas_graph(&conn, canvas_id).unwrap();
        assert_eq!(graph["canvas"]["groups"][0]["label"], "组");
        let list = crate::db::canvas::list_canvases(&conn).unwrap();
        assert_eq!(list[0]["groups"][0]["members"][0], "n1");

        // 重复 id 的组不做合并语义（透传校验只看结构），写入原样保存。
        // 不合法 JSON 拒绝；画布不存在拒绝。
        assert!(crate::db::canvas::set_groups(&conn, canvas_id, "not-json").is_err());
        assert!(crate::db::canvas::set_groups(&conn, "cv-none", "[]").is_err());
        // members 缺字段按 serde default 补空（幂等升级哲学）。
        crate::db::canvas::set_groups(&conn, canvas_id, r#"[{"id":"g2"}]"#).unwrap();
        let graph = crate::db::canvas::get_canvas_graph(&conn, canvas_id).unwrap();
        assert_eq!(graph["canvas"]["groups"][0]["members"], serde_json::json!([]));
    }

    #[test]
    fn legacy_canvas_table_gets_groups_column() {
        // 旧库升级路径：canvases 建表无 groups 列 → ensure_schema 幂等补列，
        // 存量行回填 '[]'，数据不丢。
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        conn.execute_batch(
            "CREATE TABLE canvases (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                viewport_x REAL NOT NULL DEFAULT 0,
                viewport_y REAL NOT NULL DEFAULT 0,
                viewport_k REAL NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            INSERT INTO canvases (id, name, created_at, updated_at)
            VALUES ('cv-old', '旧画布', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
        )
        .unwrap();
        ensure_schema(&conn).unwrap();
        let raw: String = conn
            .query_row("SELECT groups FROM canvases WHERE id = 'cv-old'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(raw, "[]");
        let graph = crate::db::canvas::get_canvas_graph(&conn, "cv-old").unwrap();
        assert_eq!(graph["canvas"]["groups"], serde_json::json!([]));
    }

    #[test]
    fn v4_migrates_legacy_node_types_and_wire_ports() {
        // 画布节点体系 v2 迁移：旧 text/ref/image 节点 → load_text/
        // load_image/gen_image（metadata kind 随改）；旧连线按两端类型
        // 回填 to_port（text→gen 落 text 口、ref→image 落 image 口）。
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        // v3 形态建表（connections 无 to_port 列）+ 旧数据。
        conn.execute_batch(
            "CREATE TABLE canvases (
                id TEXT PRIMARY KEY, name TEXT NOT NULL,
                viewport_x REAL NOT NULL DEFAULT 0, viewport_y REAL NOT NULL DEFAULT 0,
                viewport_k REAL NOT NULL DEFAULT 1, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            );
            CREATE TABLE canvas_nodes (
                id TEXT PRIMARY KEY, canvas_id TEXT NOT NULL, type TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '', pos_x REAL NOT NULL DEFAULT 0, pos_y REAL NOT NULL DEFAULT 0,
                width REAL, height REAL, metadata TEXT NOT NULL DEFAULT '{}',
                resource_path TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            );
            CREATE TABLE canvas_connections (
                id TEXT PRIMARY KEY, canvas_id TEXT NOT NULL, from_node TEXT NOT NULL,
                to_node TEXT NOT NULL, created_at TEXT NOT NULL
            );
            INSERT INTO canvases (id, name, created_at, updated_at)
            VALUES ('cv-1', '旧画布', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
            INSERT INTO canvas_nodes (id, canvas_id, type, metadata, created_at, updated_at) VALUES
                ('n-text', 'cv-1', 'text',  '{\"kind\":\"text\",\"content\":\"旧提示词\"}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('n-ref',  'cv-1', 'ref',   '{\"kind\":\"ref\"}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('n-image','cv-1', 'image', '{\"kind\":\"image\",\"params\":{\"model\":\"m\",\"size\":\"s\",\"count\":2},\"status\":\"done\",\"error\":\"\",\"images\":[]}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
            INSERT INTO canvas_connections (id, canvas_id, from_node, to_node, created_at) VALUES
                ('w-1', 'cv-1', 'n-text', 'n-image', '2026-01-01T00:00:00Z'),
                ('w-2', 'cv-1', 'n-ref',  'n-image', '2026-01-01T00:00:00Z');
            PRAGMA user_version = 3;",
        )
        .unwrap();
        ensure_schema(&conn).unwrap();

        // 节点类型与 metadata 随迁移改写。
        let (t_type, t_meta): (String, String) = conn
            .query_row("SELECT type, metadata FROM canvas_nodes WHERE id = 'n-text'", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(t_type, "load_text");
        assert!(t_meta.contains("\"kind\":\"load_text\""));
        assert!(t_meta.contains("旧提示词"));

        let (g_type, g_meta): (String, String) = conn
            .query_row("SELECT type, metadata FROM canvas_nodes WHERE id = 'n-image'", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(g_type, "gen_image");
        assert!(g_meta.contains("\"kind\":\"gen_image\""));
        assert!(g_meta.contains("\"count\":2"), "gen_image 保留生成参数与状态");

        let (l_type, l_meta): (String, String) = conn
            .query_row("SELECT type, metadata FROM canvas_nodes WHERE id = 'n-ref'", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(l_type, "load_image");
        assert!(l_meta.contains("\"kind\":\"load_image\""));

        // 连线落点口回填。
        let p1: String = conn
            .query_row("SELECT to_port FROM canvas_connections WHERE id = 'w-1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(p1, "text");
        let p2: String = conn
            .query_row("SELECT to_port FROM canvas_connections WHERE id = 'w-2'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(p2, "image");

        // 幂等：再次 ensure_schema 不再改动（无旧类型行）。
        ensure_schema(&conn).unwrap();
        let n: i64 = count(&conn, "SELECT COUNT(*) FROM canvas_nodes WHERE type IN ('text','ref','image')");
        assert_eq!(n, 0);
    }

    #[test]
    fn stale_generating_nodes_are_reset_on_startup() {
        let conn = canvas_conn();
        let canvas = crate::db::canvas::create_canvas(&conn, "画布").unwrap();
        let canvas_id = canvas["id"].as_str().unwrap();
        let stuck = crate::db::canvas::create_node(
            &conn, canvas_id, "gen_image", "卡住", 0.0, 0.0, None, None, "", "",
        )
        .unwrap();
        let done = crate::db::canvas::create_node(
            &conn, canvas_id, "gen_image", "已完成", 0.0, 0.0, None, None, "", "",
        )
        .unwrap();
        let text = crate::db::canvas::create_node(
            &conn, canvas_id, "load_text", "文本", 0.0, 0.0, None, None, "", "",
        )
        .unwrap();
        // 模拟进程异常退出：一个节点停在 generating，另一个已有终态。
        conn.execute(
            "UPDATE canvas_nodes SET metadata = ?1 WHERE id = ?2",
            params![
                r#"{"kind":"gen_image","params":{"model":"m","size":"1:1","count":2},"status":"generating","error":"","images":[]}"#,
                stuck["id"].as_str().unwrap(),
            ],
        )
        .unwrap();
        conn.execute(
            "UPDATE canvas_nodes SET metadata = ?1 WHERE id = ?2",
            params![
                r#"{"kind":"gen_image","params":{"model":"m","size":"1:1","count":2},"status":"done","error":"","images":[{"resource_path":"a.png"}]}"#,
                done["id"].as_str().unwrap(),
            ],
        )
        .unwrap();

        assert_eq!(crate::db::canvas::reset_stale_generating_nodes_on_conn(&conn).unwrap(), 1);

        let metadata = |id: &str| -> serde_json::Value {
            let raw: String = conn
                .query_row("SELECT metadata FROM canvas_nodes WHERE id = ?1", params![id], |r| r.get(0))
                .unwrap();
            serde_json::from_str(&raw).unwrap()
        };
        let stuck_meta = metadata(stuck["id"].as_str().unwrap());
        assert_eq!(stuck_meta["status"], "error", "卡在生成中的节点改回失败态");
        assert_eq!(stuck_meta["images"], serde_json::json!([]));
        assert_eq!(stuck_meta["params"]["count"], 2, "生成参数保留");
        assert!(!stuck_meta["error"].as_str().unwrap().is_empty(), "给出可读的失败原因");
        let done_meta = metadata(done["id"].as_str().unwrap());
        assert_eq!(done_meta["status"], "done", "已有终态的节点不动");
        assert_eq!(done_meta["images"].as_array().unwrap().len(), 1);
        assert_eq!(metadata(text["id"].as_str().unwrap())["kind"], "load_text", "非图片节点不动");

        // 幂等：已无 generating 节点时无事可做。
        assert_eq!(crate::db::canvas::reset_stale_generating_nodes_on_conn(&conn).unwrap(), 0);
    }
