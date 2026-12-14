    use crate::db::{ensure_schema, Connection, MIGRATED_BUSINESS_TABLES, PROJECT_SCHEMA_SQL};
    use rusqlite::params;

    fn project_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        conn.execute_batch(PROJECT_SCHEMA_SQL).unwrap();
        conn
    }

    fn count(conn: &Connection, sql: &str) -> i64 {
        conn.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    #[test]
    fn schema_creates_all_project_tables() {
        let conn = project_conn();
        for table in [
            "project_shows",
            "project_episodes",
            "project_characters",
            "project_locations",
            "project_props",
            "project_scenes",
            "project_shots",
            "project_assets",
            "project_prompts",
            "project_episode_characters",
            "project_shot_characters",
            "project_shot_props",
        ] {
            let exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(exists, 1, "缺表：{table}");
        }
    }

    #[test]
    fn ensure_schema_main_path_also_creates_project_tables() {
        // 工程表经 ensure_schema 主路径建库（init_db / 存储迁移共用），
        // 防止 PROJECT_SCHEMA_SQL 忘挂在主入口。
        let conn = Connection::open_in_memory().unwrap();
        ensure_schema(&conn).unwrap();
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'project_shots'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(exists, 1);
    }

    #[test]
    fn hierarchy_cascades_on_show_delete() {
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) VALUES ('s1', '山海食肆', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '开业大吉', 'done', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c1', '陆离', '掌柜', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episode_characters (episode_id, character_id) VALUES ('e1', 'c1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_scenes (id, episode_id, location_id, heading, sort_order, note, created_at, updated_at) \
             VALUES ('sc1', 'e1', '', '场 1', 0, '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_shots (id, scene_id, episode_id, description, dialogue, sort_order, created_at, updated_at) \
             VALUES ('sh1', 'sc1', 'e1', '特写', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_shot_characters (shot_id, character_id) VALUES ('sh1', 'c1')",
            [],
        )
        .unwrap();

        conn.execute("DELETE FROM project_shows WHERE id = 's1'", [])
            .unwrap();
        for (label, sql) in [
            ("集", "SELECT COUNT(*) FROM project_episodes"),
            ("场景", "SELECT COUNT(*) FROM project_scenes"),
            ("镜头", "SELECT COUNT(*) FROM project_shots"),
            (
                "集-角色关联",
                "SELECT COUNT(*) FROM project_episode_characters",
            ),
            (
                "镜头-角色关联",
                "SELECT COUNT(*) FROM project_shot_characters",
            ),
        ] {
            assert_eq!(count(&conn, sql), 0, "删剧后{label}应级联清空");
        }
        // 角色是全局实体：删剧不影响角色库。
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM project_characters"), 1);
    }

    #[test]
    fn shot_delete_keeps_asset_as_loose() {
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) VALUES ('s1', 'x', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_scenes (id, episode_id, location_id, heading, sort_order, note, created_at, updated_at) \
             VALUES ('sc1', 'e1', '', '', 0, '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_shots (id, scene_id, episode_id, description, dialogue, sort_order, created_at, updated_at) \
             VALUES ('sh1', 'sc1', 'e1', '', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_assets (id, file_path, kind, name, shot_id, episode_id, gen_from_asset, gen_from_prompt, created_at, updated_at) \
             VALUES ('a1', '第 2 集/分镜/S1-01.png', 'image', 'S1-01', 'sh1', 'e1', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();

        // 删镜头：素材档案保留、降级为集级散件（shot_id 置空），文件不动。
        // shot_id/episode_id 是软引用，降级由命令层显式 UPDATE（见
        // detach_assets_before_delete），这里按命令的完整顺序验证。
        crate::db::detach_assets_before_delete(
            &conn,
            "UPDATE project_assets SET shot_id = '', updated_at = ?1 WHERE shot_id = ?2",
            "sh1",
        )
        .unwrap();
        conn.execute("DELETE FROM project_shots WHERE id = 'sh1'", [])
            .unwrap();
        let (shot_id, episode_id): (String, String) = conn
            .query_row(
                "SELECT shot_id, episode_id FROM project_assets WHERE id = 'a1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(shot_id, "");
        assert_eq!(episode_id, "e1");
    }

    #[test]
    fn link_asset_upsert_moves_ownership() {
        let conn = project_conn();
        // 模拟 project_link_asset 的 upsert：同一文件二次挂靠改写归属。
        for (shot_id, episode_id) in [("sh1", "e1"), ("", "e2")] {
            conn.execute(
                "INSERT INTO project_assets (id, file_path, kind, name, shot_id, episode_id, gen_from_asset, gen_from_prompt, created_at, updated_at) \
                 VALUES ('a-x', '组/S1-01.png', 'image', 'S1-01', ?1, ?2, '', '', '2026-01-01', '2026-01-01') \
                 ON CONFLICT(file_path) DO UPDATE SET shot_id = excluded.shot_id, episode_id = excluded.episode_id, updated_at = excluded.updated_at",
                [shot_id, episode_id],
            )
            .unwrap();
        }
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM project_assets"), 1);
        let (shot_id, episode_id): (String, String) = conn
            .query_row(
                "SELECT shot_id, episode_id FROM project_assets WHERE file_path = '组/S1-01.png'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((shot_id.as_str(), episode_id.as_str()), ("", "e2"));
    }

    #[test]
    fn replace_links_full_swap() {
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) VALUES ('s1', 'x', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at)
             VALUES ('e1', 's1', 1, '', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c1', '甲', '', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c2', '乙', '', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        for (episode_id, character_id) in [("e1", "c1"), ("e1", "c2")] {
            conn.execute(
                "INSERT OR IGNORE INTO project_episode_characters (episode_id, character_id) VALUES (?1, ?2)",
                [episode_id, character_id],
            )
            .unwrap();
        }
        // 整组替换为只剩 c2：DELETE + 重插（模拟 replace_links）。
        conn.execute(
            "DELETE FROM project_episode_characters WHERE episode_id = 'e1'",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO project_episode_characters (episode_id, character_id) VALUES ('e1', 'c2')",
            [],
        )
        .unwrap();
        let ids: Vec<String> = conn
            .prepare("SELECT character_id FROM project_episode_characters WHERE episode_id = 'e1'")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(ids, vec!["c2".to_string()]);
    }

    #[test]
    fn character_delete_clears_links_but_keeps_episodes() {
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c1', '甲', '', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) VALUES ('s1', 'x', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episode_characters (episode_id, character_id) VALUES ('e1', 'c1')",
            [],
        )
        .unwrap();
        conn.execute("DELETE FROM project_characters WHERE id = 'c1'", [])
            .unwrap();
        assert_eq!(
            count(&conn, "SELECT COUNT(*) FROM project_episode_characters"),
            0
        );
        assert_eq!(
            count(&conn, "SELECT COUNT(*) FROM project_episodes"),
            1,
            "删全局角色不应影响集本身"
        );
    }

    #[test]
    fn consistency_columns_added_idempotently() {
        // 旧库升级：建表语句无新列时 ensure_column 补齐；再跑一遍不报错。
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        conn.execute_batch(
            "CREATE TABLE project_characters (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, role_tag TEXT NOT NULL DEFAULT '',
                bio TEXT NOT NULL DEFAULT '', prompt TEXT NOT NULL DEFAULT '',
                avatar_path TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            );
            CREATE TABLE project_shots (
                id TEXT PRIMARY KEY, scene_id TEXT NOT NULL, episode_id TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '', dialogue TEXT NOT NULL DEFAULT '',
                sort_order REAL NOT NULL DEFAULT 0, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            );
            CREATE TABLE project_assets (
                id TEXT PRIMARY KEY, file_path TEXT NOT NULL UNIQUE, kind TEXT NOT NULL DEFAULT 'file',
                name TEXT NOT NULL DEFAULT '', shot_id TEXT NOT NULL DEFAULT '',
                episode_id TEXT NOT NULL DEFAULT '', gen_from_asset TEXT NOT NULL DEFAULT '',
                gen_from_prompt TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            );",
        )
        .unwrap();
        crate::db::ensure_schema(&conn).unwrap();
        for (table, column) in [
            ("project_characters", "reference_paths"),
            ("project_characters", "voice_path"),
            ("project_shots", "status"),
            ("project_shots", "camera"),
            ("project_shots", "duration"),
            ("project_assets", "gen_params"),
            ("project_assets", "audio_role"),
        ] {
            let exists: i64 = conn
                .query_row(
                    &format!(
                        "SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = '{column}'"
                    ),
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(exists, 1, "{table}.{column} 应已补齐");
        }
        // 新列可写可读（默认值语义）。
        conn.execute(
            "INSERT INTO project_shots (id, scene_id, episode_id, status, camera, duration, created_at, updated_at) \
             VALUES ('sh1', 'sc', 'e1', 'done', '特写', '8s', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        let (status, camera, duration): (String, String, String) = conn
            .query_row(
                "SELECT status, camera, duration FROM project_shots WHERE id = 'sh1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (status.as_str(), camera.as_str(), duration.as_str()),
            ("done", "特写", "8s")
        );
    }

    #[test]
    fn migrated_tables_include_project_schema() {
        // 新表漏登记 MIGRATED_BUSINESS_TABLES 会导致换存储目录丢工程数据；
        // 钉住 11 张表全部在册。
        for table in [
            "project_shows",
            "project_episodes",
            "project_characters",
            "project_locations",
            "project_props",
            "project_scenes",
            "project_shots",
            "project_assets",
            "project_prompts",
            "project_episode_characters",
            "project_shot_characters",
            "project_shot_props",
        ] {
            assert!(
                MIGRATED_BUSINESS_TABLES.contains(&table),
                "{table} 未登记进 MIGRATED_BUSINESS_TABLES"
            );
        }
    }

    #[test]
    fn character_voice_path_roundtrip() {
        // 角色音色（详情窗音色行）：set_character_voice 只改音色列；读回
        // 带出 voice_path；空串清除（选择器的「清除」语义）。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c1', '小雨', '', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        crate::db::project_set_character_voice_conn(&conn, "c1", "voices/小雨-清冷女声.wav").unwrap();
        let (voice_path, updated_at): (String, String) = conn
            .query_row(
                "SELECT voice_path, updated_at FROM project_characters WHERE id = 'c1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(voice_path, "voices/小雨-清冷女声.wav");
        assert!(updated_at.as_str() >= "2026-01-01");
        // 清除：回空串。
        crate::db::project_set_character_voice_conn(&conn, "c1", "").unwrap();
        let voice_path: String = conn
            .query_row(
                "SELECT voice_path FROM project_characters WHERE id = 'c1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(voice_path, "");
        // 不存在的角色：更新零行，不报错（幂等）。
        crate::db::project_set_character_voice_conn(&conn, "ghost", "x.wav").unwrap();
    }

    #[test]
    fn project_references_roundtrip() {
        // 三库参考图集（详情窗大图列表）：set_references 整体覆写三表的
        // reference_paths；去重保序归一化；空列表清空；实体不存在报错。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_locations (id, name, created_at, updated_at) \
             VALUES ('l1', '天台', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_props (id, name, created_at, updated_at) \
             VALUES ('p1', '旧怀表', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c1', '小雨', '', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        // 场景多张写入 + 读回（JSON 数组、保序去重）。
        crate::db::project_set_references_conn(
            &conn,
            "location",
            "l1",
            &["refs/b.png".into(), "refs/a.png".into(), "refs/b.png".into()],
        )
        .unwrap();
        let refs: String = conn
            .query_row("SELECT reference_paths FROM project_locations WHERE id = 'l1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(refs, r#"["refs/b.png","refs/a.png"]"#);
        // 道具写入 + 清空。
        crate::db::project_set_references_conn(&conn, "prop", "p1", &["refs/watch.png".into()]).unwrap();
        crate::db::project_set_references_conn(&conn, "prop", "p1", &[]).unwrap();
        let refs: String = conn
            .query_row("SELECT reference_paths FROM project_props WHERE id = 'p1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(refs, "[]");
        // 角色同命令可用（与 saveCharacter 全量覆写互补）。
        crate::db::project_set_references_conn(&conn, "character", "c1", &["refs/1.png".into()]).unwrap();
        // 未知类别 / 不存在的实体：报错。
        assert!(crate::db::project_set_references_conn(&conn, "shot", "s1", &[]).is_err());
        assert!(crate::db::project_set_references_conn(&conn, "location", "ghost", &[]).is_err());
    }

    #[test]
    fn project_image_bindings_roundtrip() {
        // 三库每图绑定（形象卡方案 A）：set_image_bindings 整体覆写三表的
        // image_bindings；按 path 去重保序 + 路径归一化；空 path 条目丢弃；
        // 只保留 path/voice_path/bio/prompt 四字段；空列表清空；实体不存在
        // 报错；默认兜底语义 = 绑定覆写不动实体级列（旧数据行为不变）。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, voice_path, created_at, updated_at) \
             VALUES ('c1', '卡哇伊', '', '默认人设', '默认提示词', '', 'kawai.wav', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_locations (id, name, created_at, updated_at) \
             VALUES ('l1', '天台', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        let b = |path: &str, name: &str, voice: &str, bio: &str, prompt: &str, time_hint: &str| {
            serde_json::json!({ "path": path, "name": name, "voice_path": voice, "bio": bio, "prompt": prompt, "time_hint": time_hint })
        };
        // 角色两条绑定写入 + 读回（保序）。
        crate::db::project_set_image_bindings_conn(
            &conn,
            "character",
            "c1",
            &[b("refs/a.png", "睡衣形态", "v1.wav", "形象一人设", "", ""), b("refs/b.png", "战斗形态", "", "形象二人设", "形象二提示词", "")],
        )
        .unwrap();
        let stored: String = conn
            .query_row("SELECT image_bindings FROM project_characters WHERE id = 'c1'", [], |r| r.get(0))
            .unwrap();
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&stored).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0]["path"], "refs/a.png");
        assert_eq!(parsed[0]["name"], "睡衣形态");
        assert_eq!(parsed[0]["voice_path"], "v1.wav");
        assert_eq!(parsed[1]["prompt"], "形象二提示词");
        // 去重（同 path 首条保留）+ 空 path 丢弃 + 路径归一化（反斜杠）。
        crate::db::project_set_image_bindings_conn(
            &conn,
            "character",
            "c1",
            &[b("refs/a.png", "睡衣", "x.wav", "", "", ""), b("refs\\a.png", "战斗", "y.wav", "", "", ""), b("", "", "", "", "", "")],
        )
        .unwrap();
        let stored: String = conn
            .query_row("SELECT image_bindings FROM project_characters WHERE id = 'c1'", [], |r| r.get(0))
            .unwrap();
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&stored).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0]["path"], "refs/a.png");
        assert_eq!(parsed[0]["voice_path"], "x.wav");
        // 场景可用（时段绑定为场景图的专属字段）+ 空列表清空。
        crate::db::project_set_image_bindings_conn(&conn, "location", "l1", &[b("refs/night.png", "夜景", "", "夜行人设", "", "夜")]).unwrap();
        let stored: String = conn
            .query_row("SELECT image_bindings FROM project_locations WHERE id = 'l1'", [], |r| r.get(0))
            .unwrap();
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&stored).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0]["path"], "refs/night.png");
        assert_eq!(parsed[0]["time_hint"], "夜");
        crate::db::project_set_image_bindings_conn(&conn, "location", "l1", &[]).unwrap();
        let stored: String = conn
            .query_row("SELECT image_bindings FROM project_locations WHERE id = 'l1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stored, "[]");
        // 默认兜底语义：绑定覆写不动实体级列（旧数据行为不变）。
        let (bio, voice): (String, String) = conn
            .query_row("SELECT bio, voice_path FROM project_characters WHERE id = 'c1'", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(bio, "默认人设");
        assert_eq!(voice, "kawai.wav");
        // 未知类别 / 不存在的实体：报错。
        assert!(crate::db::project_set_image_bindings_conn(&conn, "shot", "s1", &[]).is_err());
        assert!(crate::db::project_set_image_bindings_conn(&conn, "character", "ghost", &[]).is_err());
    }

    #[test]
    fn search_matches_description_fields() {
        // 工程搜索除名称/标题外还应命中描述性正文：角色/道具的 bio
        // （剧的 note 同列机制，提示词正文原本已覆盖）。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c1', '陆离', '掌柜', '沉默寡言的老江湖', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_props (id, name, bio, prompt, ref_path, created_at, updated_at) \
             VALUES ('p1', '铜锣', '祖传的老铜锣，声音清亮', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c2', '阿_强', '', '带下划线的名字', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        let hits = crate::db::project::project_search_inner(&conn, "老江湖").unwrap();
        assert!(
            hits.iter()
                .any(|r| r["kind"] == "character" && r["id"] == "c1"),
            "角色 bio 未命中搜索：{hits:?}"
        );
        let hits = crate::db::project::project_search_inner(&conn, "清亮").unwrap();
        assert!(
            hits.iter().any(|r| r["kind"] == "prop" && r["id"] == "p1"),
            "道具 bio 未命中搜索：{hits:?}"
        );
        // LIKE 通配符按字面匹配：搜「阿_」只命中名字含下划线的角色，
        // 下划线不得当成「任意单字符」把「阿强」之类也带进来。
        let hits = crate::db::project::project_search_inner(&conn, "阿_").unwrap();
        assert!(
            hits.iter().any(|r| r["kind"] == "character" && r["id"] == "c2"),
            "通配符转义后应命中字面下划线：{hits:?}"
        );
    }

    #[test]
    fn episode_overview_aggregates_scenes_shots_and_assets() {
        // 集工作台聚合（批量重构后的行为锚点）：多场景多镜头下，
        // 出镜/道具/素材按镜头分组归位，散件单独返回，他集素材不串场。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c1', '陆离', '掌柜', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_props (id, name, bio, prompt, ref_path, created_at, updated_at) \
             VALUES ('p1', '铜锣', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_locations (id, name, int_ext, time_hint, bio, prompt, ref_path, created_at, updated_at) \
             VALUES ('l1', '客栈大堂', '内景', '夜', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) VALUES ('s1', '剧', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '第一集', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e2', 's1', 2, '第二集', 'none', '', 1, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episode_characters (episode_id, character_id) VALUES ('e1', 'c1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_scenes (id, episode_id, location_id, heading, sort_order, note, created_at, updated_at) \
             VALUES ('sc1', 'e1', 'l1', '内 客栈 夜', 0, '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_scenes (id, episode_id, location_id, heading, sort_order, note, created_at, updated_at) \
             VALUES ('sc2', 'e1', '', '外 山道 晨', 1, '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        for (id, scene_id, order) in [("sh1", "sc1", 0), ("sh2", "sc1", 1), ("sh3", "sc2", 0)] {
            conn.execute(
                "INSERT INTO project_shots (id, scene_id, episode_id, description, dialogue, sort_order, created_at, updated_at) \
                 VALUES (?1, ?2, 'e1', '描述', '', ?3, '2026-01-01', '2026-01-01')",
                params![id, scene_id, order],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO project_shot_characters (shot_id, character_id) VALUES ('sh1', 'c1')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO project_shot_props (shot_id, prop_id) VALUES ('sh2', 'p1')", [])
            .unwrap();
        for (id, path, shot_id) in [
            ("a1", "第 1 集/分镜/S1.png", "sh1"),
            ("a2", "第 1 集/分镜/S2.png", "sh2"),
            ("a3", "第 1 集/参考.png", ""),
        ] {
            conn.execute(
                "INSERT INTO project_assets (id, file_path, kind, name, shot_id, episode_id, created_at, updated_at) \
                 VALUES (?1, ?2, 'image', ?2, ?3, 'e1', '2026-01-01', '2026-01-01')",
                params![id, path, shot_id],
            )
            .unwrap();
        }
        // 他集素材：不得出现在 e1 的任何分组里
        conn.execute(
            "INSERT INTO project_assets (id, file_path, kind, name, shot_id, episode_id, created_at, updated_at) \
             VALUES ('a9', '第 2 集/x.png', 'image', 'x.png', '', 'e2', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();

        let overview =
            crate::db::project::episode_overview_inner(&conn, "e1", std::path::Path::new(""))
                .unwrap();
        assert_eq!(overview["characters"].as_array().unwrap().len(), 1);
        let scenes = overview["scenes"].as_array().unwrap();
        assert_eq!(scenes.len(), 2);
        assert_eq!(scenes[0]["location"]["name"], "客栈大堂");
        assert!(scenes[1]["location"].is_null());
        let shots1 = scenes[0]["shots"].as_array().unwrap();
        assert_eq!(shots1.len(), 2);
        assert_eq!(shots1[0]["character_ids"], serde_json::json!(["c1"]));
        assert_eq!(shots1[0]["assets"].as_array().unwrap().len(), 1);
        assert_eq!(shots1[0]["assets"][0]["id"], "a1");
        assert_eq!(shots1[1]["prop_ids"], serde_json::json!(["p1"]));
        let shots2 = scenes[1]["shots"].as_array().unwrap();
        assert_eq!(shots2.len(), 1);
        assert_eq!(shots2[0]["character_ids"], serde_json::json!([]));
        assert_eq!(shots2[0]["assets"].as_array().unwrap().len(), 0);
        let loose = overview["loose_assets"].as_array().unwrap();
        assert_eq!(loose.len(), 1);
        assert_eq!(loose[0]["id"], "a3");
    }

    #[test]
    fn episode_overview_exposes_episode_character_ids() {
        // 回归锚点（装入整表替换出场名单的根源）：单集概览的 episode
        // 对象必须带 character_ids（与 location_ids/prop_ids 同规）。
        // 此前缺这一字段，前端装入基线恒为空表，set_episode_characters
        // 整表替换把整集已有出场角色清掉——装入第二个实体后旧角色节点
        // 连 wire 一起消失。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) VALUES ('s1', '剧', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '第一集', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c1', '陆离', '掌柜', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c2', '发顺丰', '伙计', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episode_characters (episode_id, character_id) VALUES ('e1', 'c1')",
            [],
        )
        .unwrap();

        let overview =
            crate::db::project::episode_overview_inner(&conn, "e1", std::path::Path::new(""))
                .unwrap();
        assert_eq!(overview["episode"]["character_ids"], serde_json::json!(["c1"]));
        assert_eq!(overview["episode"]["location_ids"], serde_json::json!([]));
        assert_eq!(overview["characters"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn episode_overview_flags_missing_asset_files() {
        // 缺失口径锚点：overview 给每个素材档案带 missing 标记——文件在
        // 库根下存在为 false，不在为 true。库里删文件后工程悬空档案靠它
        // 显形（与资源库「文件缺失」同口径）。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) \
             VALUES ('s1', '剧', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        let root = std::env::temp_dir().join(format!(
            "copy-creator-project-overview-missing-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("ok.png"), b"png").unwrap();
        for (id, path) in [("a1", "ok.png"), ("a2", "分镜/gone.png")] {
            conn.execute(
                "INSERT INTO project_assets (id, file_path, kind, name, shot_id, episode_id, created_at, updated_at) \
                 VALUES (?1, ?2, 'image', ?2, '', 'e1', '2026-01-01', '2026-01-01')",
                params![id, path],
            )
            .unwrap();
        }
        let overview = crate::db::project::episode_overview_inner(&conn, "e1", &root).unwrap();
        let loose = overview["loose_assets"].as_array().unwrap();
        assert_eq!(loose.len(), 2);
        let missing_of = |id: &str| {
            loose
                .iter()
                .find(|asset| asset["id"] == id)
                .unwrap()["missing"]
                .as_bool()
                .unwrap()
        };
        assert!(!missing_of("a1"), "库内存在的文件不应标缺失");
        assert!(missing_of("a2"), "库内不存在的文件应标缺失");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn copy_into_library_at_root_matches_legacy_dedupe() {
        // 库根路径（group/base 双空）与拆分前 copy_into_library_root 行为
        // 一致：无冲突用原名；冲突加「 (1)」序号且不覆盖已有文件；无扩
        // 展名文件同样处理；源文件保留（复制非移动）。
        let root = std::env::temp_dir().join(format!(
            "copy-creator-import-copy-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let outside = std::env::temp_dir().join(format!(
            "copy-creator-import-src-{}.png",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&outside, b"png-bytes").unwrap();

        // 无冲突：原名落库
        let first = crate::db::project::copy_into_library_at(&root, "", "", &outside).unwrap();
        assert_eq!(first.file_name().unwrap().to_string_lossy(), outside.file_name().unwrap().to_string_lossy());
        // 同名再导：加 (1) 序号，两份内容独立
        let second = crate::db::project::copy_into_library_at(&root, "", "", &outside).unwrap();
        assert!(second.file_name().unwrap().to_string_lossy().ends_with(" (1).png"));
        assert!(first.exists() && second.exists() && outside.exists(), "复制不得覆盖或移动源文件");

        // 无扩展名文件：序号加在主干后
        let no_ext = std::env::temp_dir().join(format!("noext-{}", uuid::Uuid::new_v4()));
        std::fs::write(&no_ext, b"x").unwrap();
        let placed = crate::db::project::copy_into_library_at(&root, "", "", &no_ext).unwrap();
        assert!(!placed.to_string_lossy().contains('.'), "无扩展名文件不应凭空加扩展名");

        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_file(&outside).ok();
        std::fs::remove_file(&no_ext).ok();
    }

    #[test]
    fn copy_into_library_at_group_and_base_name() {
        // 保存节点目标详情锚点：分组路径自动建层；基名替换产物原名（扩
        // 展名取源）；基名带点号时序号名不被拆错；穿越路径被规范化拒绝。
        let root = std::env::temp_dir().join(format!(
            "copy-creator-save-target-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = std::env::temp_dir().join(format!(
            "canvas-gen-{}-0.png",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&source, b"png-bytes").unwrap();

        // 分组不存在：多级一次建层并落盘
        let placed = crate::db::project::copy_into_library_at(&root, "方案图/定稿", "产品截图", &source).unwrap();
        let relative = placed.strip_prefix(&root).unwrap().to_string_lossy().to_string();
        assert_eq!(relative.replace('\\', "/"), "方案图/定稿/产品截图.png");
        assert!(placed.exists());

        // 同组同名再存：加 (1) 序号不覆盖
        let again = crate::db::project::copy_into_library_at(&root, "方案图/定稿", "产品截图", &source).unwrap();
        assert!(again.file_name().unwrap().to_string_lossy().ends_with("产品截图 (1).png"));

        // 基名自带点号：序号加在整名之后，不把「终版」当扩展名拆开
        let dotted = crate::db::project::copy_into_library_at(&root, "方案图", "报告.终版", &source).unwrap();
        assert!(dotted.file_name().unwrap().to_string_lossy().ends_with("报告.终版.png"));

        // 穿越/非法基名：拒绝且不落盘
        assert!(crate::db::project::copy_into_library_at(&root, "../溢出", "", &source).is_err());
        assert!(crate::db::project::copy_into_library_at(&root, "", "../溢出", &source).is_err());
        assert!(crate::db::project::copy_into_library_at(&root, "", "a/b", &source).is_err());
        assert!(crate::db::project::copy_into_library_at(&root, "", "con", &source).is_err());

        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_file(&source).ok();
    }

    #[test]
    fn import_file_into_library_opts_target_details() {
        // 入库带目标详情端到端：test_app 里把库根设到临时目录，产物按
        // 分组+基名落库并登记；无详情时库内源保持原位不复制（旧路径）。
        let (app, _dir) = super::resource_command_support::test_app();
        let root = crate::db::get_resource_library_dir(app.handle());
        std::fs::create_dir_all(&root).unwrap();
        let product = std::env::temp_dir().join(format!(
            "opts-src-{}.jpg",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&product, b"jpg-bytes").unwrap();

        let (relative, kind, name) = crate::db::import_file_into_library_opts(
            app.handle(),
            product.to_string_lossy().as_ref(),
            "输出/11月",
            "成片",
        )
        .unwrap();
        assert_eq!(relative, "输出/11月/成片.jpg");
        assert_eq!(kind, "image");
        assert_eq!(name, "成片.jpg");
        assert!(root.join("输出").join("11月").join("成片.jpg").is_file());

        // 无详情 + 库内源：原样返回不复制（导入/挂靠旧路径不回归）
        let in_lib = root.join("成片.jpg");
        std::fs::write(&in_lib, b"jpg-bytes").unwrap();
        let (relative2, _, _) = crate::db::import_file_into_library_opts(
            app.handle(),
            in_lib.to_string_lossy().as_ref(),
            "",
            "",
        )
        .unwrap();
        assert_eq!(relative2, "成片.jpg");

        // 有详情 + 库内源：另存一份到目标分组，原文件保留
        let (relative3, _, _) = crate::db::import_file_into_library_opts(
            app.handle(),
            in_lib.to_string_lossy().as_ref(),
            "归档",
            "",
        )
        .unwrap();
        assert_eq!(relative3, "归档/成片.jpg");
        assert!(in_lib.is_file(), "另存不得移动库内源文件");

        std::fs::remove_file(&product).ok();
    }

    #[test]
    fn canvas_layout_roundtrip() {
        // 画布布局持久化锚点：素材/镜头/场景坐标批量保存后 overview 原样
        // 回读；未摆放的实体坐标为 null（前端据此自动布局，不落默认值）。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) \
             VALUES ('s1', '剧', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_scenes (id, episode_id, heading, sort_order, created_at, updated_at) \
             VALUES ('sc1', 'e1', '场景', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_shots (id, scene_id, episode_id, description, sort_order, created_at, updated_at) \
             VALUES ('sh1', 'sc1', 'e1', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_assets (id, file_path, kind, name, shot_id, episode_id, created_at, updated_at) \
             VALUES ('a1', 'x.png', 'image', 'x.png', '', 'e1', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        let root = std::env::temp_dir().join(format!(
            "copy-creator-canvas-layout-{}",
            uuid::Uuid::new_v4()
        ));
        let overview_of = || crate::db::project::episode_overview_inner(&conn, "e1", &root).unwrap();

        let overview = overview_of();
        assert!(overview["scenes"][0]["canvas_x"].is_null(), "未摆放的场景坐标应为 null");
        assert!(overview["scenes"][0]["shots"][0]["canvas_y"].is_null());
        assert!(overview["loose_assets"][0]["canvas_w"].is_null());

        crate::db::project::canvas_layout_inner(
            &conn,
            &serde_json::json!({
                "assets": [{ "id": "a1", "x": 120.0, "y": 80.0, "w": 220.0 }],
                "shots": [{ "id": "sh1", "x": 100.0, "y": 60.0 }],
                "scenes": [{ "id": "sc1", "x": 60.0, "y": 40.0 }]
            }),
        )
        .unwrap();
        let overview = overview_of();
        assert_eq!(overview["scenes"][0]["canvas_x"], 60.0);
        assert_eq!(overview["scenes"][0]["canvas_y"], 40.0);
        assert_eq!(overview["scenes"][0]["shots"][0]["canvas_x"], 100.0);
        assert_eq!(overview["loose_assets"][0]["canvas_x"], 120.0);
        assert_eq!(overview["loose_assets"][0]["canvas_w"], 220.0);
    }

    #[test]
    fn asset_links_lifecycle() {
        // 手动工作流连线锚点：创建（重复幂等）→ overview 返回 → 反方向
        // 摘除；自连与不存在素材被拒绝；删素材后连线随外键级联消失。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) \
             VALUES ('s1', '剧', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        for id in ["a1", "a2"] {
            conn.execute(
                "INSERT INTO project_assets (id, file_path, kind, name, shot_id, episode_id, created_at, updated_at) \
                 VALUES (?1, ?1 || '.png', 'image', ?1, '', 'e1', '2026-01-01', '2026-01-01')",
                params![id],
            )
            .unwrap();
        }
        let root = std::env::temp_dir().join(format!(
            "copy-creator-canvas-links-{}",
            uuid::Uuid::new_v4()
        ));
        let links_of = || {
            crate::db::project::episode_overview_inner(&conn, "e1", &root)
                .unwrap()["links"]
                .as_array()
                .unwrap()
                .len()
        };

        assert!(crate::db::project::link_assets_inner(&conn, "a1", "a1", "参考").is_err(), "自连应被拒绝");
        assert!(
            crate::db::project::link_assets_inner(&conn, "a1", "ghost", "参考").is_err(),
            "不存在的素材应被拒绝"
        );
        crate::db::project::link_assets_inner(&conn, "a1", "a2", "参考").unwrap();
        crate::db::project::link_assets_inner(&conn, "a1", "a2", "参考").unwrap();
        assert_eq!(links_of(), 1, "重复连线应幂等忽略");

        let overview = crate::db::project::episode_overview_inner(&conn, "e1", &root).unwrap();
        assert_eq!(overview["links"][0]["from_asset"], "a1");
        assert_eq!(overview["links"][0]["to_asset"], "a2");
        assert_eq!(overview["links"][0]["label"], "参考");

        // 反方向也能摘除（画布上连线不区分朝向删除）。
        crate::db::project::unlink_assets_inner(&conn, "a2", "a1").unwrap();
        assert_eq!(links_of(), 0);

        crate::db::project::link_assets_inner(&conn, "a1", "a2", "参考").unwrap();
        conn.execute("DELETE FROM project_assets WHERE id = 'a1'", [])
            .unwrap();
        assert_eq!(links_of(), 0, "删素材后连线应随外键级联消失");
    }

    #[test]
    fn episode_output_roundtrip() {
        // 成片输出（每集工作流的总输出）：来源可以是素材或镜头
        // （"shot:<id>"），可清除；来源不存在与空集被拒绝；overview 的
        // episode 节点带出 output_asset_id 供画布渲染成片连线。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) \
             VALUES ('s1', '剧', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_assets (id, file_path, kind, name, shot_id, episode_id, created_at, updated_at) \
             VALUES ('a1', 'a1.mp4', 'video', 'a1', '', 'e1', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_scenes (id, episode_id, location_id, heading, sort_order, note, created_at, updated_at) \
             VALUES ('sc1', 'e1', '', '场', 0, '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_shots (id, scene_id, episode_id, description, sort_order, created_at, updated_at) \
             VALUES ('sh1', 'sc1', 'e1', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();

        assert!(
            crate::db::project::set_episode_output_inner(&conn, "ghost", Some("a1")).is_err(),
            "集不存在应被拒绝"
        );
        assert!(
            crate::db::project::set_episode_output_inner(&conn, "e1", Some("nope")).is_err(),
            "不存在的素材应被拒绝"
        );
        assert!(
            crate::db::project::set_episode_output_inner(&conn, "e1", Some("shot:ghost")).is_err(),
            "不存在的镜头应被拒绝"
        );

        crate::db::project::set_episode_output_inner(&conn, "e1", Some("a1")).unwrap();
        let overview =
            crate::db::project::episode_overview_inner(&conn, "e1", &std::env::temp_dir()).unwrap();
        assert_eq!(overview["episode"]["output_asset_id"], "a1");

        crate::db::project::set_episode_output_inner(&conn, "e1", Some("shot:sh1")).unwrap();
        let overview =
            crate::db::project::episode_overview_inner(&conn, "e1", &std::env::temp_dir()).unwrap();
        assert_eq!(overview["episode"]["output_asset_id"], "shot:sh1");

        crate::db::project::set_episode_output_inner(&conn, "e1", Some("")).unwrap();
        let overview =
            crate::db::project::episode_overview_inner(&conn, "e1", &std::env::temp_dir()).unwrap();
        assert!(
            overview["episode"]["output_asset_id"].is_null(),
            "空串应清除为 NULL"
        );
    }

    #[test]
    fn segments_and_node_links_lifecycle() {
        // 片段工作流：新建排到序列尾、相邻交换排序、挂产出视频（缺失拒
        // 绝、删素材置空）、输入口连线（未知来源/端口拒绝、剧本要求已挂
        // 接、幂等）；删片段后连线级联消失；overview 带出 segments 与
        // node_links。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) \
             VALUES ('s1', '剧', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();

        let s1 = crate::db::project::add_segment_inner(&conn, "e1").unwrap();
        let s2 = crate::db::project::add_segment_inner(&conn, "e1").unwrap();
        let s3 = crate::db::project::add_segment_inner(&conn, "e1").unwrap();
        assert!(
            s1["sort_order"].as_f64().unwrap() < s2["sort_order"].as_f64().unwrap()
                && s2["sort_order"].as_f64().unwrap() < s3["sort_order"].as_f64().unwrap(),
            "新建片段应按创建顺序递增拼接序"
        );

        crate::db::project::move_segment_inner(&conn, s3["id"].as_str().unwrap(), -1).unwrap();
        let order_of = |id: &str| {
            conn.query_row(
                "SELECT sort_order FROM project_segments WHERE id = ?1",
                params![id],
                |row| row.get::<_, f64>(0),
            )
            .unwrap()
        };
        assert!(
            order_of(s3["id"].as_str().unwrap()) < order_of(s2["id"].as_str().unwrap()),
            "前移后 s3 应排到 s2 之前"
        );
        assert!(
            crate::db::project::move_segment_inner(&conn, "ghost", -1).is_err(),
            "片段不存在应被拒绝"
        );

        // 产出视频：不存在拒绝；挂上后 overview 带出 asset；删素材置空。
        conn.execute(
            "INSERT INTO project_assets (id, file_path, kind, name, shot_id, episode_id, created_at, updated_at) \
             VALUES ('v1', 'v1.mp4', 'video', 'v1', '', 'e1', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        assert!(
            crate::db::project::set_segment_asset_inner(&conn, s1["id"].as_str().unwrap(), Some("nope")).is_err(),
            "不存在的素材应被拒绝"
        );
        crate::db::project::set_segment_asset_inner(&conn, s1["id"].as_str().unwrap(), Some("v1"))
            .unwrap();
        let overview =
            crate::db::project::episode_overview_inner(&conn, "e1", &std::env::temp_dir()).unwrap();
        assert_eq!(overview["segments"].as_array().unwrap().len(), 3);
        assert_eq!(
            overview["segments"][0]["asset"]["id"], "v1",
            "overview 应按拼接序带出片段与其产出素材"
        );

        // 输入口连线：剧本口要求集已挂接剧本；未知端口/来源拒绝；幂等。
        assert!(
            crate::db::project::link_node_inner(&conn, "e1", "script", "e1", s2["id"].as_str().unwrap(), "script", "").is_err(),
            "未挂接剧本时应被拒绝"
        );
        conn.execute(
            "UPDATE project_episodes SET script_path = 'e1.md', updated_at = '2026-01-01' WHERE id = 'e1'",
            [],
        )
        .unwrap();
        crate::db::project::link_node_inner(&conn, "e1", "script", "e1", s2["id"].as_str().unwrap(), "script", "")
            .unwrap();
        crate::db::project::link_node_inner(&conn, "e1", "script", "e1", s2["id"].as_str().unwrap(), "script", "")
            .unwrap();
        // 提示词口（新增）：剧本与提示词同为文本类互相兼容，剧本可接提示词口。
        crate::db::project::link_node_inner(&conn, "e1", "script", "e1", s2["id"].as_str().unwrap(), "prompt", "")
            .unwrap();
        assert!(
            crate::db::project::link_node_inner(&conn, "e1", "ghost", "x", s2["id"].as_str().unwrap(), "other", "").is_err(),
            "未知来源类型应被拒绝"
        );
        assert!(
            crate::db::project::link_node_inner(&conn, "e1", "asset", "v1", s2["id"].as_str().unwrap(), "nonsense", "").is_err(),
            "未知输入口应被拒绝"
        );
        // 片段→片段续生成线（视频进其他口）；镜头产出也可作为片段来源。
        crate::db::project::link_node_inner(&conn, "e1", "segment", s1["id"].as_str().unwrap(), s2["id"].as_str().unwrap(), "other", "")
            .unwrap();
        conn.execute(
            "INSERT INTO project_scenes (id, episode_id, location_id, heading, sort_order, note, created_at, updated_at) \
             VALUES ('sc1', 'e1', '', '场', 0, '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_shots (id, scene_id, episode_id, description, sort_order, created_at, updated_at) \
             VALUES ('sh1', 'sc1', 'e1', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        crate::db::project::link_node_inner(&conn, "e1", "shot", "sh1", s2["id"].as_str().unwrap(), "other", "")
            .unwrap();

        let overview =
            crate::db::project::episode_overview_inner(&conn, "e1", &std::env::temp_dir()).unwrap();
        assert_eq!(overview["node_links"].as_array().unwrap().len(), 4, "重复连线应幂等忽略");

        // 删片段后其输入口连线级联消失。
        crate::db::project::remove_segment_inner(&conn, s2["id"].as_str().unwrap()).unwrap();
        let overview =
            crate::db::project::episode_overview_inner(&conn, "e1", &std::env::temp_dir()).unwrap();
        assert_eq!(overview["segments"].as_array().unwrap().len(), 2);
        assert_eq!(overview["node_links"].as_array().unwrap().len(), 0, "片段删除应级联清掉输入口连线");

        // 删产出素材后片段保留、产出置空（ON DELETE SET NULL）。
        conn.execute("DELETE FROM project_assets WHERE id = 'v1'", []).unwrap();
        let overview =
            crate::db::project::episode_overview_inner(&conn, "e1", &std::env::temp_dir()).unwrap();
        assert!(overview["segments"][0]["asset_id"].is_null());
    }

    #[test]
    fn episode_locations_roundtrip() {
        // 本集场景关联（画布场景节点数据源）：整组替换 + overview 带出
        // 完整场景对象与 location_ids。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) \
             VALUES ('s1', '剧', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        for id in ["l1", "l2"] {
            conn.execute(
                "INSERT INTO project_locations (id, name, int_ext, time_hint, bio, prompt, ref_path, created_at, updated_at) \
                 VALUES (?1, ?1, 'INT', 'DAY', '', '', '', '2026-01-01', '2026-01-01')",
                params![id],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO project_episode_locations (episode_id, location_id) VALUES ('e1', 'l1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episode_locations (episode_id, location_id) VALUES ('e1', 'l2')",
            [],
        )
        .unwrap();
        let overview =
            crate::db::project::episode_overview_inner(&conn, "e1", &std::env::temp_dir()).unwrap();
        assert_eq!(overview["locations"].as_array().unwrap().len(), 2);
        assert_eq!(overview["locations"][0]["id"], "l1");
        assert_eq!(overview["episode"]["location_ids"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn episodes_list_returns_sorted_with_stats() {
        // 剧集树主查询（带参 SQL 的防回归锚点）：按 sort_order 排序
        // （reorder 写的就是它，集号 number 仅作次序兜底），附镜头总数/
        // 完成数与出场角色，无数据的集回落为 0/空。
        let conn = project_conn();
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) VALUES ('s1', '剧', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e2', 's1', 2, '第二集', 'none', '', 3, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e1', 's1', 1, '第一集', 'none', '', 5, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_characters (id, name, role_tag, bio, prompt, avatar_path, created_at, updated_at) \
             VALUES ('c1', '陆离', '', '', '', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episode_characters (episode_id, character_id) VALUES ('e1', 'c1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_scenes (id, episode_id, location_id, heading, sort_order, note, created_at, updated_at) \
             VALUES ('sc1', 'e1', '', '内 客栈 夜', 0, '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        for (id, episode_id, status) in [
            ("sh1", "e1", "done"),
            ("sh2", "e1", "pending"),
            ("sh3", "e2", "done"),
        ] {
            conn.execute(
                "INSERT INTO project_shots (id, scene_id, episode_id, description, dialogue, status, sort_order, created_at, updated_at) \
                 VALUES (?1, 'sc1', ?2, '', '', ?3, 0, '2026-01-01', '2026-01-01')",
                params![id, episode_id, status],
            )
            .unwrap();
        }
        // 他剧数据不得串场
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) VALUES ('s2', '别的剧', '', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project_episodes (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES ('e9', 's2', 1, '他剧集', 'none', '', 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();

        let episodes = crate::db::project::episodes_list_inner(&conn, "s1").unwrap();
        // sort_order 与集号刻意相反（e2 sort 3 / e1 sort 5）：排序键是
        // sort_order（reorder 所写），集号 number 不参与主序。
        assert_eq!(episodes.len(), 2);
        assert_eq!(episodes[0]["id"], "e2");
        assert_eq!(episodes[1]["id"], "e1");
        assert_eq!(episodes[0]["shot_count"], 1);
        assert_eq!(episodes[0]["done_shot_count"], 1);
        assert_eq!(episodes[0]["character_ids"], serde_json::json!([]));
        assert_eq!(episodes[1]["shot_count"], 2);
        assert_eq!(episodes[1]["done_shot_count"], 1);
        assert_eq!(episodes[1]["character_ids"], serde_json::json!(["c1"]));
    }
