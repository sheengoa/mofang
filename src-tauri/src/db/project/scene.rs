// 工程域 · 集内场景与镜头：场景 CRUD/重排/删除（删前摘素材归属）、
// 镜头 CRUD/重排/删除与出镜角色/道具整组替换。
// 自单文件 project.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为
// 不变，共享助手经 use super::* 继承 db::project 模块头。
use super::*;

// ── 集内场景 ────────────────────────────────────────────────

#[tauri::command]
pub fn project_create_scene(
    app: AppHandle,
    episode_id: String,
    heading: String,
    location_id: String,
) -> Result<serde_json::Value, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO project_scenes \
             (id, episode_id, location_id, heading, sort_order, note, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, \
                (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM project_scenes WHERE episode_id = ?2), \
             '', ?5, ?6)",
            params![id, episode_id, location_id, heading.trim(), &now, &now],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    query_row_with_param(
        &conn,
        &format!("SELECT {SCENE_COLS} FROM project_scenes WHERE id = ?1"),
        &[&id],
        scene_row,
    )
}

#[tauri::command]
pub fn project_update_scene(
    app: AppHandle,
    id: String,
    heading: String,
    location_id: String,
    note: String,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE project_scenes SET heading = ?1, location_id = ?2, note = ?3, updated_at = ?4 WHERE id = ?5",
            params![heading, location_id, note, now_rfc3339(), id],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_reorder_scenes(
    app: AppHandle,
    _episode_id: String,
    ids: Vec<String>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        write_id_order(&conn, "project_scenes", &ids, |i, _| i as f64)?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_delete_scene(app: AppHandle, id: String) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        detach_assets_before_delete(
            &conn,
            "UPDATE project_assets SET shot_id = '', updated_at = ?1 \
             WHERE shot_id IN (SELECT id FROM project_shots WHERE scene_id = ?2)",
            &id,
        )?;
        conn.execute("DELETE FROM project_scenes WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

// ── 镜头 ────────────────────────────────────────────────────

pub(crate) fn attach_shot_relations(
    conn: &Connection,
    shot: &mut serde_json::Value,
) -> Result<(), String> {
    let shot_id = shot["id"].as_str().unwrap_or_default().to_string();
    let ids = |sql: &str| -> Result<Vec<String>, String> {
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let list = stmt
            .query_map(params![shot_id], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        Ok(list)
    };
    shot["character_ids"] = serde_json::json!(ids(
        "SELECT character_id FROM project_shot_characters WHERE shot_id = ?1 ORDER BY rowid ASC"
    )?);
    shot["prop_ids"] = serde_json::json!(ids(
        "SELECT prop_id FROM project_shot_props WHERE shot_id = ?1 ORDER BY rowid ASC"
    )?);
    Ok(())
}

#[tauri::command]
pub fn project_create_shot(
    app: AppHandle,
    scene_id: String,
    description: String,
    dialogue: String,
) -> Result<serde_json::Value, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        // episode_id 冗余列从所属场景取，保证按集直查与级联一致。
        conn.execute(
            "INSERT INTO project_shots \
             (id, scene_id, episode_id, description, dialogue, sort_order, created_at, updated_at) \
             VALUES (?1, ?2, (SELECT episode_id FROM project_scenes WHERE id = ?2), ?3, ?4, \
                (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM project_shots WHERE scene_id = ?2), \
             ?5, ?6)",
            params![id, scene_id, description, dialogue, &now, &now],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let mut shot = query_row_with_param(
        &conn,
        &format!("SELECT {SHOT_COLS} FROM project_shots WHERE id = ?1"),
        &[&id],
        shot_row,
    )?;
    attach_shot_relations(&conn, &mut shot)?;
    Ok(shot)
}

#[tauri::command]
pub fn project_update_shot(
    app: AppHandle,
    id: String,
    description: String,
    dialogue: String,
    status: String,
    camera: String,
    duration: String,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE project_shots SET description = ?1, dialogue = ?2, status = ?3, camera = ?4, duration = ?5, updated_at = ?6 WHERE id = ?7",
            params![description, dialogue, status, camera, duration, now_rfc3339(), id],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_reorder_shots(
    app: AppHandle,
    _scene_id: String,
    ids: Vec<String>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        write_id_order(&conn, "project_shots", &ids, |i, _| i as f64)?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_delete_shot(app: AppHandle, id: String) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        detach_assets_before_delete(
            &conn,
            "UPDATE project_assets SET shot_id = '', updated_at = ?1 WHERE shot_id = ?2",
            &id,
        )?;
        conn.execute("DELETE FROM project_shots WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_set_shot_characters(
    app: AppHandle,
    shot_id: String,
    character_ids: Vec<String>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        replace_links(
            &conn,
            "project_shot_characters",
            "shot_id",
            "character_id",
            &shot_id,
            &character_ids,
        )?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_set_shot_props(
    app: AppHandle,
    shot_id: String,
    prop_ids: Vec<String>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        replace_links(
            &conn,
            "project_shot_props",
            "shot_id",
            "prop_id",
            &shot_id,
            &prop_ids,
        )?;
    }
    emit_project_changed(&app);
    Ok(())
}
