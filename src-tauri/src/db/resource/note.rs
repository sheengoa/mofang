// 资源库域 · 备注：资源备注写入（自动发现文件首次备注时补建记录入库）。
// 自 db/resource.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 db::resource 模块头。
use super::*;

pub(crate) const RESOURCE_NOTE_MAX_LEN: usize = 1000;

/// 保存资源备注。资源库中自动发现、尚未入库的文件在首次备注时补建记录，
/// 使备注跟随记录持久化并可参与搜索。
#[tauri::command]
pub fn set_resource_note(app: AppHandle, id: String, note: String) -> Result<String, String> {
    set_resource_note_inner(&app, id, note)
}

pub(crate) fn set_resource_note_inner<R: Runtime>(
    app: &AppHandle<R>,
    id: String,
    note: String,
) -> Result<String, String> {
    let trimmed = note.trim();
    if trimmed.chars().count() > RESOURCE_NOTE_MAX_LEN {
        return Err(format!("备注长度不能超过 {RESOURCE_NOTE_MAX_LEN} 字"));
    }
    let note = trimmed.to_string();

    // 路径解析内部会读取数据库设置并加连接锁，必须先于本函数持锁执行，避免重入死锁。
    let needs_insert = !resource_record_row_exists(app, &id)?;
    let discovered_path = if needs_insert {
        Some(resource_file_path_from_id(app, &id)?.ok_or("资源不存在")?)
    } else {
        None
    };

    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let updated = conn
        .execute(
            "UPDATE clipboard_records SET resource_note = ?1 WHERE id = ?2",
            params![&note, &id],
        )
        .map_err(|e| e.to_string())?;
    if updated == 0 {
        let path = discovered_path.ok_or("资源不存在")?;
        let path_text = path.to_string_lossy().to_string();
        let now = now_rfc3339();
        conn.execute(
            "INSERT INTO clipboard_records
             (id, type, content, source_app, created_at, storage_mode, resource_path, resource_note)
             VALUES (?1, 'file', ?2, '', ?3, 'resource', ?2, ?4)",
            params![&id, &path_text, &now, &note],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(note)
}

/// 检查记录是否已存在；不持有外层连接锁时可安全调用。
pub(crate) fn resource_record_row_exists<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<bool, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let exists: Option<String> = match conn.query_row(
        "SELECT id FROM clipboard_records WHERE id = ?1",
        params![id],
        |row| row.get(0),
    ) {
        Ok(value) => Some(value),
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(error) => return Err(error.to_string()),
    };
    Ok(exists.is_some())
}
