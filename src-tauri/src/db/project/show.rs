// 工程域 · 剧：剧集树顶层（列表含每剧集数、创建、改名、删除——删除前
// 先摘除全部子孙素材档案的工程归属）。
// 自单文件 project.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为
// 不变，共享助手经 use super::* 继承 db::project 模块头。
use super::*;

// ── 剧 ──────────────────────────────────────────────────────

#[tauri::command]
pub fn project_list_shows(app: AppHandle) -> Result<Vec<serde_json::Value>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let mut shows = query_all(
        &conn,
        &format!("SELECT {SHOW_COLS} FROM project_shows ORDER BY created_at ASC, id ASC"),
        show_row,
    )?;
    // 附带每剧集数，剧集树头部「短剧 · 计划 N 集」直接可用。
    for show in shows.iter_mut() {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM project_episodes WHERE show_id = ?1",
                params![show["id"].as_str().unwrap_or_default()],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        show["episode_count"] = serde_json::json!(count);
    }
    Ok(shows)
}

#[tauri::command]
pub fn project_create_show(app: AppHandle, name: String) -> Result<serde_json::Value, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("剧名不能为空".to_string());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO project_shows (id, name, note, created_at, updated_at) VALUES (?1, ?2, '', ?3, ?4)",
            params![id, name, &now, &now],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(serde_json::json!({
        "id": id, "name": name, "note": "",
        "created_at": now, "updated_at": now, "episode_count": 0,
    }))
}

#[tauri::command]
pub fn project_rename_show(app: AppHandle, id: String, name: String) -> Result<(), String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("剧名不能为空".to_string());
    }
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE project_shows SET name = ?1, updated_at = ?2 WHERE id = ?3",
            params![name, now_rfc3339(), id],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

// project_shows 的备注（note）列 UI 无编辑入口，不再暴露只写 note 的
// 旧命令；改名走 project_rename_show。

#[tauri::command]
pub fn project_delete_show(app: AppHandle, id: String) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        detach_assets_before_delete(
            &conn,
            "UPDATE project_assets SET shot_id = '', episode_id = '', updated_at = ?1 \
             WHERE episode_id IN (SELECT id FROM project_episodes WHERE show_id = ?2)",
            &id,
        )?;
        conn.execute("DELETE FROM project_shows WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}
