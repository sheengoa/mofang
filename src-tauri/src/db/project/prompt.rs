// 工程域 · 提示词库：CRUD（分类过滤列表）。
// 自单文件 project.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为
// 不变，共享助手经 use super::* 继承 db::project 模块头。
use super::*;

// ── 提示词 ──────────────────────────────────────────────────

#[tauri::command]
pub fn project_list_prompts(
    app: AppHandle,
    category: Option<String>,
) -> Result<Vec<serde_json::Value>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    match category.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        Some(category) => query_all_params(
            &conn,
            &format!(
                "SELECT {PROMPT_COLS} FROM project_prompts \
                 WHERE category = ?1 ORDER BY created_at DESC, id ASC",
            ),
            params![category],
            prompt_row,
        ),
        None => query_all(
            &conn,
            &format!("SELECT {PROMPT_COLS} FROM project_prompts ORDER BY created_at DESC, id ASC"),
            prompt_row,
        ),
    }
}

#[tauri::command]
pub fn project_create_prompt(
    app: AppHandle,
    title: String,
    content: String,
    category: String,
) -> Result<serde_json::Value, String> {
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err("提示词标题不能为空".to_string());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO project_prompts (id, title, content, category, file_path, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, '', ?5, ?6)",
            params![id, title, content, category, &now, &now],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(serde_json::json!({
        "id": id, "title": title, "content": content, "category": category,
        "file_path": "", "created_at": now, "updated_at": now,
    }))
}

#[tauri::command]
pub fn project_update_prompt(
    app: AppHandle,
    id: String,
    title: String,
    content: String,
    category: String,
) -> Result<(), String> {
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err("提示词标题不能为空".to_string());
    }
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE project_prompts SET title = ?1, content = ?2, category = ?3, updated_at = ?4 WHERE id = ?5",
            params![title, content, category, now_rfc3339(), id],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_delete_prompt(app: AppHandle, id: String) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM project_prompts WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}
