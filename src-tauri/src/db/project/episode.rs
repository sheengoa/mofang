// 工程域 · 集：剧集列表（镜头统计与出场关联各一次批量查回防 N+1）、
// 创建/更新（集号同剧唯一）/重排/删除、出场角色/场景/道具整组替换。
// 自单文件 project.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为
// 不变，共享助手经 use super::* 继承 db::project 模块头。
use super::*;

// ── 集 ──────────────────────────────────────────────────────

#[tauri::command]
pub fn project_list_episodes(
    app: AppHandle,
    show_id: String,
) -> Result<Vec<serde_json::Value>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    episodes_list_inner(&conn, &show_id)
}

pub(crate) fn episodes_list_inner(
    conn: &Connection,
    show_id: &str,
) -> Result<Vec<serde_json::Value>, String> {
    let mut episodes = query_all_params(
        conn,
        &format!(
            "SELECT {EPISODE_COLS} FROM project_episodes \
             WHERE show_id = ?1 \
             ORDER BY sort_order ASC, number ASC, created_at ASC",
        ),
        params![&show_id],
        episode_row,
    )?;
    // 镜头统计与出场角色各一次全剧批量查回（按集分组），避免逐集
    // 3 次往返的 N+1；查询量与集数无关，只随全剧镜头/关联总数增长。
    let mut shot_stats: std::collections::HashMap<String, (i64, i64)> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT episode_id, COUNT(*), \
                 SUM(CASE WHEN status = 'done' THEN 1 ELSE 0 END) \
                 FROM project_shots \
                 WHERE episode_id IN (SELECT id FROM project_episodes WHERE show_id = ?1) \
                 GROUP BY episode_id",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![&show_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (episode_id, total, done) = row.map_err(|e| e.to_string())?;
            shot_stats.insert(episode_id, (total, done));
        }
    }
    let mut cast: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT episode_id, character_id FROM project_episode_characters \
                 WHERE episode_id IN (SELECT id FROM project_episodes WHERE show_id = ?1) \
                 ORDER BY rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![&show_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (episode_id, character_id) = row.map_err(|e| e.to_string())?;
            cast.entry(episode_id).or_default().push(character_id);
        }
    }
    let mut episode_locations: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT episode_id, location_id FROM project_episode_locations \
                 WHERE episode_id IN (SELECT id FROM project_episodes WHERE show_id = ?1) \
                 ORDER BY rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![&show_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (episode_id, location_id) = row.map_err(|e| e.to_string())?;
            episode_locations
                .entry(episode_id)
                .or_default()
                .push(location_id);
        }
    }
    for episode in episodes.iter_mut() {
        let episode_id = episode["id"].as_str().unwrap_or_default().to_string();
        let (shot_count, done_shot_count) = shot_stats.get(&episode_id).copied().unwrap_or((0, 0));
        episode["character_ids"] =
            serde_json::json!(cast.get(&episode_id).cloned().unwrap_or_default());
        episode["location_ids"] =
            serde_json::json!(episode_locations.get(&episode_id).cloned().unwrap_or_default());
        episode["shot_count"] = serde_json::json!(shot_count);
        episode["done_shot_count"] = serde_json::json!(done_shot_count);
    }
    Ok(episodes)
}

pub(crate) fn episode_character_ids(
    conn: &Connection,
    episode_id: &str,
) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT character_id FROM project_episode_characters \
             WHERE episode_id = ?1 ORDER BY rowid ASC",
        )
        .map_err(|e| e.to_string())?;
    let ids = stmt
        .query_map(params![episode_id], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(ids)
}

#[tauri::command]
pub fn project_create_episode(
    app: AppHandle,
    show_id: String,
    title: String,
) -> Result<serde_json::Value, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO project_episodes \
             (id, show_id, number, title, status, script_path, sort_order, created_at, updated_at) \
             VALUES (?1, ?2, \
                (SELECT COALESCE(MAX(number), 0) + 1 FROM project_episodes WHERE show_id = ?2), \
             ?3, 'none', '', \
                (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM project_episodes WHERE show_id = ?2), \
             ?4, ?5)",
            params![id, show_id, title.trim(), &now, &now],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    get_episode_by_id(&app, &id)
}

fn get_episode_by_id(app: &AppHandle, id: &str) -> Result<serde_json::Value, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    query_row_with_param(
        &conn,
        &format!("SELECT {EPISODE_COLS} FROM project_episodes WHERE id = ?1"),
        &[&id],
        episode_row,
    )
}

fn query_row_with_param(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
    map: fn(&rusqlite::Row) -> rusqlite::Result<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    stmt.query_row(params, map).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn project_update_episode(
    app: AppHandle,
    id: String,
    number: Option<i64>,
    title: String,
    status: String,
    script_path: String,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        // 集号可改（行业惯例删除后编号保留，跳号由用户手动填补）：1-999
        // 且同剧内唯一，冲突报错由前端提示。
        if let Some(number) = number {
            if !(1..=999).contains(&number) {
                return Err("集号需在 1-999 之间".to_string());
            }
            let show_id: String = conn
                .query_row(
                    "SELECT show_id FROM project_episodes WHERE id = ?1",
                    params![&id],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?;
            let conflict: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM project_episodes \
                     WHERE show_id = ?1 AND number = ?2 AND id != ?3",
                    params![&show_id, number, &id],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?;
            if conflict > 0 {
                return Err(format!("第 {number} 集已存在"));
            }
            conn.execute(
                "UPDATE project_episodes SET number = ?1 WHERE id = ?2",
                params![number, &id],
            )
            .map_err(|e| e.to_string())?;
        }
        conn.execute(
            "UPDATE project_episodes SET title = ?1, status = ?2, script_path = ?3, updated_at = ?4 WHERE id = ?5",
            params![title, status, normalize_project_path(&script_path), now_rfc3339(), id],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_reorder_episodes(
    app: AppHandle,
    ids: Vec<String>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        // 写序收口于 db::write_id_order（序号 0,1,2…；列表稳定按序号+创建时间排序）。
        write_id_order(&conn, "project_episodes", &ids, |i, _| i as f64)?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_delete_episode(app: AppHandle, id: String) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        detach_assets_before_delete(
            &conn,
            "UPDATE project_assets SET shot_id = '', episode_id = '', updated_at = ?1 \
             WHERE episode_id = ?2 \
                OR shot_id IN (SELECT id FROM project_shots WHERE episode_id = ?2)",
            &id,
        )?;
        conn.execute("DELETE FROM project_episodes WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_set_episode_characters(
    app: AppHandle,
    episode_id: String,
    character_ids: Vec<String>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        replace_links(
            &conn,
            "project_episode_characters",
            "episode_id",
            "character_id",
            &episode_id,
            &character_ids,
        )?;
    }
    emit_project_changed(&app);
    Ok(())
}

/// 本集出场场景关联（画布场景节点的数据源，对齐出场角色模式）。
#[tauri::command]
pub fn project_set_episode_locations(
    app: AppHandle,
    episode_id: String,
    location_ids: Vec<String>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        replace_links(
            &conn,
            "project_episode_locations",
            "episode_id",
            "location_id",
            &episode_id,
            &location_ids,
        )?;
    }
    emit_project_changed(&app);
    Ok(())
}

/// 本集出场道具关联（画布道具节点的数据源；镜头挂靠的道具按并集并存）。
#[tauri::command]
pub fn project_set_episode_props(
    app: AppHandle,
    episode_id: String,
    prop_ids: Vec<String>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        replace_links(
            &conn,
            "project_episode_props",
            "episode_id",
            "prop_id",
            &episode_id,
            &prop_ids,
        )?;
    }
    emit_project_changed(&app);
    Ok(())
}
