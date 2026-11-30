//! 标签域测试：归一化收口、增删改链路、级联随迁、孤儿清扫，
//! 以及搜索命中与按标签过滤与资源列表的同口径验证。

use rusqlite::{params, Connection};

use super::*;

fn conn() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    ensure_schema(&conn).unwrap();
    conn
}

fn insert_record(conn: &Connection, id: &str, storage_mode: &str) {
    conn.execute(
        "INSERT INTO clipboard_records (id, type, content, created_at, storage_mode)
         VALUES (?1, 'file', ?1, '2026-01-01T00:00:00Z', ?2)",
        params![id, storage_mode],
    )
    .unwrap();
}

#[test]
fn normalize_trims_dedupes_and_rejects_oversize() {
    let out = normalize_tag_input(&[
        "  灵感  ".into(),
        "灵感".into(),
        "INSPIRATION".into(),
        "".into(),
        "   ".into(),
    ])
    .unwrap();
    assert_eq!(out, vec!["灵感", "INSPIRATION"]);

    let oversize = "长".repeat(33);
    assert!(normalize_tag_input(&[oversize]).is_err());
    let at_limit = "长".repeat(32);
    assert_eq!(normalize_tag_input(&[at_limit]).unwrap().len(), 1);
}

#[test]
fn set_get_roundtrip_and_unused_tag_pruned() {
    let conn = conn();
    insert_record(&conn, "r1", "resource");

    let tags = set_record_tags_conn(&conn, "r1", &[" alpha ".into(), "beta".into()]).unwrap();
    assert_eq!(tags, vec!["alpha", "beta"]);
    assert_eq!(get_record_tags_conn(&conn, "r1").unwrap(), vec!["alpha", "beta"]);

    // 收窄到只剩 alpha：beta 失去引用即从标签表清退。
    let tags = set_record_tags_conn(&conn, "r1", &["alpha".into()]).unwrap();
    assert_eq!(tags, vec!["alpha"]);
    let names: Vec<String> = list_all_tags_conn(&conn)
        .unwrap()
        .into_iter()
        .map(|v| v["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, vec!["alpha"]);

    // 不存在的记录拒绝写入（与资源域其他命令同一口径）。
    assert!(set_record_tags_conn(&conn, "missing", &["x".into()]).is_err());
}

#[test]
fn add_union_with_cap_and_remove_idempotent() {
    let conn = conn();
    insert_record(&conn, "r1", "resource");
    set_record_tags_conn(&conn, "r1", &["x".into()]).unwrap();
    let tags = add_record_tags_conn(&conn, "r1", &["y".into(), "X".into()]).unwrap();
    assert_eq!(tags, vec!["x", "y"]);

    // 超过单条上限拒绝（当前 1 个，再挂满上限即溢出）。
    let filler: Vec<String> = (0..TAGS_PER_RECORD_MAX).map(|i| format!("tag{i}")).collect();
    assert!(add_record_tags_conn(&conn, "r1", &filler).is_err());

    // 摘除大小写不敏感、幂等；不存在不报错。
    let tags = remove_record_tag_conn(&conn, "r1", "  X ").unwrap();
    assert_eq!(tags, vec!["y"]);
    let tags = remove_record_tag_conn(&conn, "r1", "not-there").unwrap();
    assert_eq!(tags, vec!["y"]);
}

#[test]
fn rename_merges_into_existing_target() {
    let conn = conn();
    insert_record(&conn, "r1", "resource");
    insert_record(&conn, "r2", "resource");
    set_record_tags_conn(&conn, "r1", &["color".into()]).unwrap();
    set_record_tags_conn(&conn, "r2", &["red".into()]).unwrap();

    // red → color：r1/r2 都挂 color，旧标签清退，r2 的链接不丢。
    rename_tag_conn(&conn, "red", "color").unwrap();
    assert_eq!(get_record_tags_conn(&conn, "r1").unwrap(), vec!["color"]);
    assert_eq!(get_record_tags_conn(&conn, "r2").unwrap(), vec!["color"]);
    assert_eq!(list_all_tags_conn(&conn).unwrap().len(), 1);

    // 大小写不同的同名词：rename "COLOR" → "深色" 也命中同一 id。
    rename_tag_conn(&conn, "COLOR", "深色").unwrap();
    assert_eq!(
        get_record_tags_conn(&conn, "r1").unwrap(),
        vec!["深色"]
    );
    assert!(rename_tag_conn(&conn, "no-such", "x").is_err());
    assert!(rename_tag_conn(&conn, "深色", "  ").is_err());

    // 重命名为自己的大小写变体（NOCASE 查到同一 id）：不得清空链接，
    // 语义为更新显示大小写（回归锚点：旧实现走合并 SQL 反向操作，
    // 会把该标签的全部链接删光）。
    set_record_tags_conn(&conn, "r1", &["Color".into()]).unwrap();
    set_record_tags_conn(&conn, "r2", &["color".into()]).unwrap();
    rename_tag_conn(&conn, "Color", "COLOR").unwrap();
    assert_eq!(get_record_tags_conn(&conn, "r1").unwrap(), vec!["COLOR"]);
    assert_eq!(get_record_tags_conn(&conn, "r2").unwrap(), vec!["COLOR"]);
    assert_eq!(list_all_tags_conn(&conn).unwrap().len(), 1);
}

#[test]
fn delete_tag_removes_everywhere() {
    let conn = conn();
    insert_record(&conn, "r1", "resource");
    insert_record(&conn, "r2", "resource");
    set_record_tags_conn(&conn, "r1", &["gone".into(), "stays".into()]).unwrap();
    set_record_tags_conn(&conn, "r2", &["gone".into()]).unwrap();

    delete_tag_conn(&conn, "gone").unwrap();
    assert_eq!(get_record_tags_conn(&conn, "r1").unwrap(), vec!["stays"]);
    assert!(get_record_tags_conn(&conn, "r2").unwrap().is_empty());
    // 幂等。
    delete_tag_conn(&conn, "gone").unwrap();
}

#[test]
fn list_counts_resource_records_only() {
    let conn = conn();
    insert_record(&conn, "res", "resource");
    insert_record(&conn, "clip", "database");
    set_record_tags_conn(&conn, "res", &["shared".into()]).unwrap();
    // 剪藏行也挂同一标签（未来域扩展不崩），但计数只算资源。
    set_record_tags_conn(&conn, "clip", &["shared".into()]).unwrap();

    let list = list_all_tags_conn(&conn).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["name"], "shared");
    assert_eq!(list[0]["count"], 1);
}

#[test]
fn sweep_orphans_and_fk_cascade() {
    let conn = conn();
    insert_record(&conn, "r1", "resource");
    set_record_tags_conn(&conn, "r1", &["keep".into()]).unwrap();

    // 孤儿链接（记录不存在）被清扫，正常链接保留。孤儿只可能来自
    // FK OFF 的迁移搬行路径——测试同样经此路径注入（FK ON 时 INSERT
    // 会被约束拦下，恰证明常规写入无法制造孤儿）。
    let tag_id: i64 = conn
        .query_row("SELECT id FROM tags WHERE name = 'keep'", [], |r| r.get(0))
        .unwrap();
    conn.execute("PRAGMA foreign_keys = OFF", []).unwrap();
    conn.execute(
        "INSERT INTO record_tags (record_id, tag_id) VALUES ('ghost-record', ?1)",
        params![tag_id],
    )
    .unwrap();
    conn.execute("PRAGMA foreign_keys = ON", []).unwrap();
    sweep_tag_orphans(&conn);
    assert_eq!(get_record_tags_conn(&conn, "r1").unwrap(), vec!["keep"]);
    assert!(conn
        .query_row("SELECT 1 FROM record_tags WHERE record_id = 'ghost-record'", [], |r| r.get::<_, i64>(0))
        .is_err());

    // 记录 id 改写（重命名/纠偏路径）链接随迁（FK ON UPDATE CASCADE）。
    conn.execute("UPDATE clipboard_records SET id = 'r1-new' WHERE id = 'r1'", [])
        .unwrap();
    assert_eq!(
        get_record_tags_conn(&conn, "r1-new").unwrap(),
        vec!["keep"]
    );
    // 记录删除（FK ON DELETE CASCADE）链接与孤儿标签随之清理。
    conn.execute("DELETE FROM clipboard_records WHERE id = 'r1-new'", [])
        .unwrap();
    sweep_tag_orphans(&conn);
    assert!(list_all_tags_conn(&conn).unwrap().is_empty());
}

#[test]
fn resource_list_search_and_tag_filter_same_pipeline() {
    // 资源列表链路需要完整 app 环境：mock runtime + ensure_schema 全量
    // schema + 资源库目录设置（指向临时目录，不碰真实用户库）。
    let app = tauri::test::mock_app();
    let root = std::env::temp_dir().join(format!(
        "copy-creator-tag-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let root = simplify_windows_path(&root.canonicalize().unwrap());
    let conn = Connection::open_in_memory().unwrap();
    ensure_schema(&conn).unwrap();
    // ensure_schema 已播种 resource_library_path（空串），就位更新。
    conn.execute(
        "UPDATE settings SET value = ?1 WHERE key = 'resource_library_path'",
        [&root.to_string_lossy().to_string()],
    )
    .unwrap();
    app.manage(DbState {
        conn: std::sync::Mutex::new(conn),
    });
    let handle = app.handle().clone();
    {
        let state = handle.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        insert_record(&conn, "res-1", "resource");
        insert_record(&conn, "res-2", "resource");
        set_record_tags_conn(&conn, "res-1", &["灵感".into()]).unwrap();
        set_record_tags_conn(&conn, "res-2", &["blue".into()]).unwrap();
    }

    let all = get_resource_records_inner(&handle, None, None, None, None, None, None).unwrap();
    assert_eq!(all.len(), 2);
    let by_id = |records: &Vec<serde_json::Value>, id: &str| {
        records
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("{id} missing"))
            .clone()
    };
    assert_eq!(by_id(&all, "res-1")["tags"], serde_json::json!(["灵感"]));

    // 按标签过滤：大小写不敏感精确匹配。
    let tagged = get_resource_records_inner(
        &handle, None, None, None, None, None,
        Some("灵感".into()),
    )
    .unwrap();
    assert_eq!(tagged.len(), 1);
    assert_eq!(by_id(&tagged, "res-1")["id"], "res-1");
    assert!(get_resource_records_inner(
        &handle, None, None, None, None, None,
        Some("不存在".into()),
    )
    .unwrap()
    .is_empty());

    // 搜索命中标签名：搜「灵感」命中挂该标签的记录；大小写不敏感。
    for query in ["灵感", "BLUE"] {
        let found = get_resource_records_inner(
            &handle, Some(query.into()), None, None, None, None, None,
        )
        .unwrap();
        assert_eq!(found.len(), 1, "query {query} should match exactly one");
    }
    let _ = std::fs::remove_dir_all(&root);
}
