//! 资源标签域：平铺多挂标签（tags + record_tags），与层级分组互补——
//! 分组管「放在哪」（单归属），标签管「是什么」（多归属）。
//! 链接挂在 clipboard_records 行上，UI 只在资源域露出；搜索命中（
//! resource_row_matches_query）、按标签过滤（get_resource_records_inner）、
//! 批量打标、径向菜单与全局搜索走同一条资源列表链路，天然同口径。
//! 孤儿清理不依赖外键级联（backup/restore 等路径直接搬行会绕过触发器），
//! 由启动对账 sweep_tag_orphans 统一兜底。

use std::collections::HashMap;

use rusqlite::{params, Connection};
use serde_json::json;
use tauri::{AppHandle, Manager, Runtime};

use super::DbState;

/// 单个标签名上限（字符数）。标签是短词不是描述，超长多半是误粘贴。
const TAG_NAME_MAX_CHARS: usize = 32;
/// 单条记录可挂标签数上限。标签面板按量渲染，超过这个数过滤体验先崩。
pub(crate) const TAGS_PER_RECORD_MAX: usize = 20;

/// 归一化标签输入：去首尾空白、丢空串、按小写键去重（大小写不敏感唯一），
/// 超长直接报错（由调用方就地提示，静默截断会造成「看着一个样存着另一个样」）。
pub(crate) fn normalize_tag_input(raw: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for name in raw {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().count() > TAG_NAME_MAX_CHARS {
            return Err(format!("标签长度不能超过 {TAG_NAME_MAX_CHARS} 字"));
        }
        if seen.insert(trimmed.to_lowercase()) {
            out.push(trimmed.to_string());
        }
    }
    Ok(out)
}

fn ensure_tag_id(conn: &Connection, name: &str) -> Result<i64, String> {
    conn.execute(
        "INSERT OR IGNORE INTO tags (name, created_at) VALUES (?1, ?2)",
        params![name, crate::infra::clock::now_rfc3339()],
    )
    .map_err(|e| e.to_string())?;
    conn.query_row(
        "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
        params![name],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

/// 标签按小写键查 id；不存在返回 None。
fn find_tag_id(conn: &Connection, name: &str) -> Result<Option<i64>, String> {
    match conn.query_row(
        "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
        params![name],
        |row| row.get(0),
    ) {
        Ok(id) => Ok(Some(id)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// 记录当前标签（排序后），并清掉失去引用的孤儿标签。
fn record_tags_after(conn: &Connection, record_id: &str) -> Result<Vec<String>, String> {
    let tags = get_record_tags_conn(conn, record_id)?;
    prune_unused_tags(conn)?;
    Ok(tags)
}

fn prune_unused_tags(conn: &Connection) -> Result<(), String> {
    conn.execute(
        "DELETE FROM tags WHERE id NOT IN (SELECT DISTINCT tag_id FROM record_tags)",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 启动对账：清指向已删记录的链接与失去引用的标签。删除路径众多
/// （剪藏过期清理、回收站、资源对账），逐处挂钩必漏；启动一次有界
/// 清扫换不变量恒成立。开销：两个 NOT IN 子查询，万库毫秒级。
pub(crate) fn sweep_tag_orphans(conn: &Connection) {
    conn.execute(
        "DELETE FROM record_tags WHERE record_id NOT IN (SELECT id FROM clipboard_records)",
        [],
    )
    .ok();
    conn.execute(
        "DELETE FROM tags WHERE id NOT IN (SELECT DISTINCT tag_id FROM record_tags)",
        [],
    )
    .ok();
}

pub(crate) fn get_record_tags_conn(conn: &Connection, record_id: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT t.name FROM record_tags rt JOIN tags t ON t.id = rt.tag_id
             WHERE rt.record_id = ?1 ORDER BY t.name COLLATE NOCASE",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![record_id], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

/// 全库标签映射（record_id → 标签列表），供资源列表一次性合并，
/// 避免每行一个子查询。
pub(crate) fn record_tags_map(conn: &Connection) -> Result<HashMap<String, Vec<String>>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT rt.record_id, t.name FROM record_tags rt JOIN tags t ON t.id = rt.tag_id
             ORDER BY t.name COLLATE NOCASE",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows {
        let (record_id, name) = row.map_err(|e| e.to_string())?;
        map.entry(record_id).or_default().push(name);
    }
    Ok(map)
}

fn record_exists(conn: &Connection, record_id: &str) -> Result<bool, String> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM clipboard_records WHERE id = ?1",
            params![record_id],
            |row| row.get(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(e.to_string()),
        })?;
    Ok(found.is_some())
}

/// 整体覆写一条记录的标签（详情页编辑的语义：面板所见即最终态）。
pub(crate) fn set_record_tags_conn(
    conn: &Connection,
    record_id: &str,
    tags: &[String],
) -> Result<Vec<String>, String> {
    let names = normalize_tag_input(tags)?;
    if names.len() > TAGS_PER_RECORD_MAX {
        return Err(format!("单条最多挂 {TAGS_PER_RECORD_MAX} 个标签"));
    }
    if !record_exists(conn, record_id)? {
        return Err("资源不存在".to_string());
    }
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM record_tags WHERE record_id = ?1", params![record_id])
        .map_err(|e| e.to_string())?;
    for name in &names {
        let tag_id = ensure_tag_id(&tx, name)?;
        tx.execute(
            "INSERT OR IGNORE INTO record_tags (record_id, tag_id) VALUES (?1, ?2)",
            params![record_id, tag_id],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    record_tags_after(conn, record_id)
}

/// 回收站恢复专用：按标签名重建一条记录的链接（记录行删除时链接随行
/// 级联清掉，标签名随 record_json 带回）。不校验上限、不开事务——调用点
/// 在持锁的恢复/补偿路径上，其中部分已处在外层事务内，
/// unchecked_transaction 不能嵌套；失败由调用方记日志。
pub(crate) fn relink_record_tags(conn: &Connection, record_id: &str, tags: &[String]) -> Result<(), String> {
    conn.execute("DELETE FROM record_tags WHERE record_id = ?1", params![record_id])
        .map_err(|e| e.to_string())?;
    for name in tags {
        let tag_id = ensure_tag_id(conn, name)?;
        conn.execute(
            "INSERT OR IGNORE INTO record_tags (record_id, tag_id) VALUES (?1, ?2)",
            params![record_id, tag_id],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 追加打标（批量选择的语义：与既有标签取并集）。
pub(crate) fn add_record_tags_conn(
    conn: &Connection,
    record_id: &str,
    tags: &[String],
) -> Result<Vec<String>, String> {
    let incoming = normalize_tag_input(tags)?;
    let mut names = get_record_tags_conn(conn, record_id)?;
    for name in incoming {
        let key = name.to_lowercase();
        if !names.iter().any(|existing| existing.to_lowercase() == key) {
            names.push(name);
        }
    }
    set_record_tags_conn(conn, record_id, &names)
}

/// 摘除一个标签（大小写不敏感匹配；不存在不报错，幂等）。
pub(crate) fn remove_record_tag_conn(
    conn: &Connection,
    record_id: &str,
    tag: &str,
) -> Result<Vec<String>, String> {
    let key = tag.trim().to_lowercase();
    let names: Vec<String> = get_record_tags_conn(conn, record_id)?
        .into_iter()
        .filter(|name| name.to_lowercase() != key)
        .collect();
    set_record_tags_conn(conn, record_id, &names)
}

/// 全库标签清单 + 资源域使用计数（badge 用）。计数只统计资源记录——
/// 标签 UI 在资源域，剪藏行即便有链接也不计入展示口径。
pub(crate) fn list_all_tags_conn(conn: &Connection) -> Result<Vec<serde_json::Value>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT t.name,
                    (SELECT COUNT(*) FROM record_tags rt
                     JOIN clipboard_records c ON c.id = rt.record_id
                     WHERE rt.tag_id = t.id AND c.storage_mode = 'resource')
             FROM tags t ORDER BY t.name COLLATE NOCASE",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(json!({
                "name": row.get::<_, String>(0)?,
                "count": row.get::<_, i64>(1)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

/// 重命名标签：目标名已存在时并集合并（两边都挂的记录只留一条链接）。
pub(crate) fn rename_tag_conn(
    conn: &Connection,
    old_name: &str,
    new_name: &str,
) -> Result<(), String> {
    let old = old_name.trim();
    let new = new_name.trim();
    if new.is_empty() {
        return Err("标签名不能为空".to_string());
    }
    if new.chars().count() > TAG_NAME_MAX_CHARS {
        return Err(format!("标签长度不能超过 {TAG_NAME_MAX_CHARS} 字"));
    }
    let old_id = find_tag_id(conn, old)?.ok_or("标签不存在")?;
    let new_id = ensure_tag_id(conn, new)?;
    if old_id == new_id {
        // 重命名为自己的大小写变体：NOCASE 下查到同一 id，合并 SQL 会
        // 反向自删（链接先复制到自己→清旧→删标签全部落空）；此处语义
        // 退化为更新显示大小写，链接原样保留。
        conn.execute(
            "UPDATE tags SET name = ?1 WHERE id = ?2",
            params![new, old_id],
        )
        .map_err(|e| e.to_string())?;
        return Ok(());
    }
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    // 逐条搬运并跳过重复（同一记录两边都挂时 PK 冲突），而非
    // UPDATE record_tags SET tag_id——那会撞 PRIMARY KEY 中断整批。
    tx.execute(
        "INSERT OR IGNORE INTO record_tags (record_id, tag_id)
         SELECT record_id, ?1 FROM record_tags WHERE tag_id = ?2",
        params![new_id, old_id],
    )
    .map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM record_tags WHERE tag_id = ?1", params![old_id])
        .map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM tags WHERE id = ?1", params![old_id])
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    prune_unused_tags(conn)?;
    Ok(())
}

/// 删除标签（所有记录上的该标签一并摘除；资源本身不受影响）。
pub(crate) fn delete_tag_conn(conn: &Connection, name: &str) -> Result<(), String> {
    let tag_id = find_tag_id(conn, name.trim()).map_err(|e| e.to_string())?;
    let Some(tag_id) = tag_id else {
        return Ok(());
    };
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM record_tags WHERE tag_id = ?1", params![tag_id])
        .map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM tags WHERE id = ?1", params![tag_id])
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

// ── Tauri 命令 ────────────────────────────────────────────────

#[tauri::command]
pub fn list_all_tags(app: AppHandle) -> Result<Vec<serde_json::Value>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    list_all_tags_conn(&conn)
}

#[tauri::command]
pub fn get_record_tags(app: AppHandle, record_id: String) -> Result<Vec<String>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    get_record_tags_conn(&conn, &record_id)
}

#[tauri::command]
pub fn set_record_tags(
    app: AppHandle,
    record_id: String,
    tags: Vec<String>,
) -> Result<Vec<String>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    set_record_tags_conn(&conn, &record_id, &tags)
}

#[tauri::command]
pub fn add_record_tags(
    app: AppHandle,
    record_id: String,
    tags: Vec<String>,
) -> Result<Vec<String>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    add_record_tags_conn(&conn, &record_id, &tags)
}

#[tauri::command]
pub fn remove_record_tag(
    app: AppHandle,
    record_id: String,
    tag: String,
) -> Result<Vec<String>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    remove_record_tag_conn(&conn, &record_id, &tag)
}

#[tauri::command]
pub fn rename_tag(app: AppHandle, old_name: String, new_name: String) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    rename_tag_conn(&conn, &old_name, &new_name)
}

#[tauri::command]
pub fn delete_tag(app: AppHandle, name: String) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    delete_tag_conn(&conn, &name)
}
