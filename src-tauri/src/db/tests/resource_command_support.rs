// 资源命令测试共享夹具：库根指向临时目录的 test_app、记录插入助手、
// 路径归一与清理，及 crate::db 测试面导入（pub(super) 再导出，主题
// 文件经 glob 引入）。自 resource_command_tests.rs 头部平移而来
//（2026-12-14，守卫规则 31）；内容零改动（导入行提升可见性供跨文件共用）。
    pub(super) use crate::db::{
        create_resource_group_inner, delete_resource_group_inner,
        forget_resource_records, get_clipboard_records_inner, get_resource_groups_inner,
        is_collectable_resource_file,
        move_resource_group_inner, move_resource_records_inner, normalize_file_backed_text_records,
        read_resource_text_preview_file, read_stash_text_preview_blocking, ResourceTextPreview,
        RESOURCE_TEXT_DETAIL_LIMIT_BYTES, RESOURCE_TEXT_PREVIEW_TRUNCATE_BYTES,
        read_resource_text_detail_bounded,
        add_resource_annotation_inner, annotation_count, get_resource_annotations_inner,
        remove_resource_annotations_in_range_inner,
        read_text_file_content_inner, rename_resource_file_inner,
        reorder_resource_groups_inner, resolve_resource_file_path, resource_file_id,
        resource_folder_tree, resource_group_count_map, set_resource_note_inner,
        settle_external_resource_changes, simplify_windows_path,
        realign_drifted_resource_id, update_resource_record_paths,
        validate_resource_rename_stem, update_resource_group_inner,
        DbState, RESOURCE_INDEX_MIGRATION_SQL, RESOURCE_TEXT_PASTE_LIMIT_BYTES,
    };
    pub(super) use rusqlite::Connection;
    pub(super) use std::path::{Path, PathBuf};
    pub(super) use std::sync::Mutex;
    pub(super) use std::time::Duration;
    pub(super) use tauri::Manager;

    /// 断言前把路径分隔符归一为 `/`：期望值以 POSIX 风格书写，
    /// 实际值在 Windows 上使用 `\`，语义等价。
    pub(super) fn slash_normalized(path: &str) -> String {
        path.replace('\\', "/")
    }

    /// 供兄弟测试模块（project_tests 的入库目标详情用例）复用：库根指向
    /// 临时目录且 DbState 已管理。
    pub(super) fn test_app() -> (tauri::App<tauri::test::MockRuntime>, PathBuf) {
        let app = tauri::test::mock_app();
        let root = std::env::temp_dir().join(format!(
            "copy-creator-resource-command-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).unwrap();
        // TEMP 环境变量在部分机器上是短路径名（如 GAOSHI~1）；与运行时
        // validate_resource_library_path 的行为一致地取规范长路径，
        // 保证夹具、扫描与 canonicalize 产物为同一路径形态。
        let root = simplify_windows_path(&root.canonicalize().unwrap());

        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE clipboard_records (
                 id TEXT PRIMARY KEY,
                 type TEXT NOT NULL,
                 content TEXT NOT NULL,
                 source_app TEXT DEFAULT '',
                 created_at TEXT NOT NULL,
                 user_api_key INTEGER DEFAULT 0,
                 sort_order REAL,
                 group_name TEXT DEFAULT '',
                 attachments TEXT DEFAULT '[]',
                 storage_mode TEXT DEFAULT 'database',
                 resource_path TEXT DEFAULT '',
                 resource_note TEXT DEFAULT '',
                 resource_external INTEGER DEFAULT 0,
                 last_used_at TEXT DEFAULT '',
                 use_count INTEGER DEFAULT 0,
                 touched_ms INTEGER DEFAULT 0,
                 pinned INTEGER NOT NULL DEFAULT 0,
                 resource_missing INTEGER NOT NULL DEFAULT 0,
                 ocr_text TEXT DEFAULT '',
                 ocr_state INTEGER NOT NULL DEFAULT 0,
                 phash_b64 TEXT DEFAULT '',
                 phash_state INTEGER NOT NULL DEFAULT 0,
                 transcript_text TEXT DEFAULT '',
                 transcript_state INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS trash_items (
                 id TEXT PRIMARY KEY,
                 record_id TEXT DEFAULT '',
                 record_json TEXT NOT NULL,
                 file_name TEXT DEFAULT '',
                 original_group TEXT DEFAULT '',
                 original_path TEXT DEFAULT '',
                 trash_dir TEXT NOT NULL,
                 trashed_at TEXT NOT NULL,
                 trashed_ms INTEGER NOT NULL DEFAULT 0,
                 side_json TEXT
             );
             CREATE TABLE api_key_labels (
                 record_id TEXT PRIMARY KEY,
                 label TEXT DEFAULT ''
             );
             /* 标签域最小结构：资源列表查询无条件合并标签映射，
                与生产 schema 同名同形（省略 FK——本库其余表同样
                不带外键声明）。 */
             CREATE TABLE IF NOT EXISTS tags (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 name TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 created_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS record_tags (
                 record_id TEXT NOT NULL,
                 tag_id INTEGER NOT NULL,
                 PRIMARY KEY (record_id, tag_id)
             );
             INSERT INTO settings (key, value) VALUES ('resource_library_path', '');",
        )
        .unwrap();
        app.manage(DbState {
            conn: Mutex::new(conn),
        });
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "UPDATE settings SET value = ?1 WHERE key = 'resource_library_path'",
                [&root.to_string_lossy().to_string()],
            )
            .unwrap();
        }

        (app, root)
    }

    pub(super) fn insert_resource(
        app: &tauri::App<tauri::test::MockRuntime>,
        id: &str,
        sort_order: f64,
        group_name: &str,
        resource_path: &str,
    ) {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO clipboard_records
             (id, type, content, created_at, sort_order, group_name, storage_mode, resource_path)
             VALUES (?1, 'text', ?2, '2026-08-01T00:00:00Z', ?3, ?4, 'resource', ?5)",
            (id, id, sort_order, group_name, resource_path),
        )
        .unwrap();
    }

    pub(super) fn insert_typed_resource(
        app: &tauri::App<tauri::test::MockRuntime>,
        id: &str,
        record_type: &str,
        content: &str,
        resource_path: &str,
    ) {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO clipboard_records
             (id, type, content, created_at, sort_order, group_name, storage_mode, resource_path)
             VALUES (?1, ?2, ?3, '2026-08-01T00:00:00Z', 10.0, '', 'resource', ?4)",
            (id, record_type, content, resource_path),
        )
        .unwrap();
    }

    pub(super) fn cleanup(root: &PathBuf) {
        let _ = std::fs::remove_dir_all(root);
    }
