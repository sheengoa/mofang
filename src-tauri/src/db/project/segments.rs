// 工程域 · 片段工作流：AI 分段生成 → 按序拼接成片（片段 CRUD/排序交换/
// 产出视频挂靠）、片段输入口连线（库资料/剧本/素材/续生成，owner_key
// 组线身份）、素材连线一次性收尾。
// 自单文件 project.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为
// 不变，共享助手经 use super::* 继承 db::project 模块头。
use super::*;

// ── 片段工作流（AI 分段生成 → 按序拼接成片） ────────────────

/// 新建一个空片段，排到本集拼接序列末尾。
#[tauri::command]
pub fn project_add_segment(
    app: AppHandle,
    episode_id: String,
) -> Result<serde_json::Value, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let segment = add_segment_inner(&conn, &episode_id)?;
    emit_project_changed(&app);
    Ok(segment)
}

pub(crate) fn add_segment_inner(
    conn: &Connection,
    episode_id: &str,
) -> Result<serde_json::Value, String> {
    let episode_exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM project_episodes WHERE id = ?1",
            params![episode_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if episode_exists == 0 {
        return Err("集不存在".to_string());
    }
    let max_order: f64 = conn
        .query_row(
            "SELECT COALESCE(MAX(sort_order), 0) FROM project_segments WHERE episode_id = ?1",
            params![episode_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    conn.execute(
        "INSERT INTO project_segments (id, episode_id, asset_id, sort_order, note, canvas_x, canvas_y, created_at, updated_at) \
         VALUES (?1, ?2, NULL, ?3, '', NULL, NULL, ?4, ?4)",
        params![id, episode_id, max_order + 1.0, &now],
    )
    .map_err(|e| e.to_string())?;
    query_row_with_param(
        conn,
        &format!("SELECT {SEGMENT_COLS} FROM project_segments WHERE id = ?1"),
        &[&id],
        segment_row,
    )
}

/// 删除片段（输入口连线随外键级联消失）。
#[tauri::command]
pub fn project_remove_segment(app: AppHandle, id: String) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    remove_segment_inner(&conn, &id)?;
    emit_project_changed(&app);
    Ok(())
}

pub(crate) fn remove_segment_inner(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM project_segments WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 片段在拼接序列中前移/后移一位（与相邻片段交换 sort_order）。
#[tauri::command]
pub fn project_move_segment(app: AppHandle, id: String, direction: i64) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    move_segment_inner(&conn, &id, direction)?;
    emit_project_changed(&app);
    Ok(())
}

pub(crate) fn move_segment_inner(
    conn: &Connection,
    id: &str,
    direction: i64,
) -> Result<(), String> {
    if direction != -1 && direction != 1 {
        return Err("方向只能是 -1（前移）或 1（后移）".to_string());
    }
    let (episode_id, sort_order): (String, f64) = conn
        .query_row(
            "SELECT episode_id, sort_order FROM project_segments WHERE id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| "片段不存在".to_string())?;
    // 相邻片段按拼接序取（排序口径与 overview 一致）：前移找排序更小
    // 的前一个，后移找排序更大的后一个。
    let neighbor: Option<String> = if direction == -1 {
        conn.query_row(
            "SELECT id FROM project_segments \
             WHERE episode_id = ?1 AND sort_order < ?2 \
             ORDER BY sort_order DESC, created_at DESC, id DESC LIMIT 1",
            params![episode_id, sort_order],
            |row| row.get(0),
        )
        .ok()
    } else {
        conn.query_row(
            "SELECT id FROM project_segments \
             WHERE episode_id = ?1 AND sort_order > ?2 \
             ORDER BY sort_order ASC, created_at ASC, id ASC LIMIT 1",
            params![episode_id, sort_order],
            |row| row.get(0),
        )
        .ok()
    };
    let neighbor_id = neighbor.ok_or_else(|| "已经在序列边缘".to_string())?;
    let neighbor_order: f64 = conn
        .query_row(
            "SELECT sort_order FROM project_segments WHERE id = ?1",
            params![&neighbor_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE project_segments SET sort_order = ?1, updated_at = ?2 WHERE id = ?3",
        params![neighbor_order, now_rfc3339(), id],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE project_segments SET sort_order = ?1, updated_at = ?2 WHERE id = ?3",
        params![sort_order, now_rfc3339(), &neighbor_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 挂靠片段产出视频（可清除；素材不存在拒绝）。
#[tauri::command]
pub fn project_set_segment_asset(
    app: AppHandle,
    id: String,
    asset_id: Option<String>,
) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    set_segment_asset_inner(&conn, &id, asset_id.as_deref())?;
    emit_project_changed(&app);
    Ok(())
}

pub(crate) fn set_segment_asset_inner(
    conn: &Connection,
    id: &str,
    asset_id: Option<&str>,
) -> Result<(), String> {
    let value = asset_id.unwrap_or("").trim();
    if !value.is_empty() {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM project_assets WHERE id = ?1",
                params![value],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if exists == 0 {
            return Err("素材档案不存在".to_string());
        }
    }
    conn.execute(
        "UPDATE project_segments SET asset_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![if value.is_empty() { None } else { Some(value) }, now_rfc3339(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 片段输入口连线：来源 = 库资料 / 剧本 / 素材 / 另一片段（续生成），
/// 幂等；from_kind 与来源 id 必须真实存在。owner_key 为发出节点身份
/// （grp:<id>），可选，缺省空串 = 非组来源（行为与历史版本一致）。
#[tauri::command]
pub fn project_link_node(
    app: AppHandle,
    episode_id: String,
    from_kind: String,
    from_id: String,
    to_segment: String,
    to_port: String,
    owner_key: Option<String>,
) -> Result<serde_json::Value, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let link = link_node_inner(
        &conn,
        &episode_id,
        &from_kind,
        &from_id,
        &to_segment,
        &to_port,
        owner_key.as_deref().unwrap_or(""),
    )?;
    emit_project_changed(&app);
    Ok(link)
}

pub(crate) fn link_node_inner(
    conn: &Connection,
    episode_id: &str,
    from_kind: &str,
    from_id: &str,
    to_segment: &str,
    to_port: &str,
    owner_key: &str,
) -> Result<serde_json::Value, String> {
    const FROM_KINDS: [&str; 7] = ["asset", "character", "location", "prop", "script", "segment", "shot"];
    // 口 id 沿用历史：script=剧本口；prompt=提示词口（与剧本同为文本
    // 类，互相兼容）。兼容性的细粒度拦截在前端按数据类型判定，后端只
    // 做白名单与来源存在性校验。
    const TO_PORTS: [&str; 6] = ["character", "location", "prop", "prompt", "script", "other"];
    if !FROM_KINDS.contains(&from_kind) {
        return Err(format!("未知连线来源类型：{from_kind}"));
    }
    if !TO_PORTS.contains(&to_port) {
        return Err(format!("未知片段输入口：{to_port}"));
    }
    let segment_exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM project_segments WHERE id = ?1 AND episode_id = ?2",
            params![to_segment, episode_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if segment_exists == 0 {
        return Err("片段不存在".to_string());
    }
    // 剧本来源以集为锚（from_id = episode_id），要求该集已挂接剧本；
    // 其余来源逐一查表确认存在。
    let exists_in = |table: &str| -> Result<bool, String> {
        Ok(conn
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE id = ?1"),
                params![from_id],
                |row| row.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())?
            > 0)
    };
    let source_exists = match from_kind {
        "asset" => exists_in("project_assets")?,
        "character" => exists_in("project_characters")?,
        "location" => exists_in("project_locations")?,
        "prop" => exists_in("project_props")?,
        "segment" => exists_in("project_segments")?,
        "shot" => exists_in("project_shots")?,
        "script" => {
            if from_id != episode_id {
                return Err("剧本来源的 from_id 必须为集 id".to_string());
            }
            let script_path: String = conn
                .query_row(
                    "SELECT script_path FROM project_episodes WHERE id = ?1",
                    params![episode_id],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?;
            !script_path.trim().is_empty()
        }
        _ => false,
    };
    if !source_exists {
        return Err("连线来源不存在".to_string());
    }
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT OR IGNORE INTO project_node_links \
         (id, episode_id, from_kind, from_id, to_segment, to_port, created_at, owner_key) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![id, episode_id, from_kind, from_id, to_segment, to_port, now_rfc3339(), owner_key],
    )
    .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "id": id,
        "from_kind": from_kind,
        "from_id": from_id,
        "to_segment": to_segment,
        "to_port": to_port,
        "owner_key": owner_key,
    }))
}

/// 摘除一条片段输入口连线。owner_key 可选：传入（组线）时只删该 owner
/// 名下的行——同一实体被多个组认领时互不误伤；不传保持历史全删语义。
#[tauri::command]
pub fn project_unlink_node(
    app: AppHandle,
    from_kind: String,
    from_id: String,
    to_segment: String,
    to_port: String,
    owner_key: Option<String>,
) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let removed = match owner_key.as_deref() {
        Some(owner) if !owner.is_empty() => conn.execute(
            "DELETE FROM project_node_links \
             WHERE from_kind = ?1 AND from_id = ?2 AND to_segment = ?3 AND to_port = ?4 \
             AND owner_key = ?5",
            params![from_kind, from_id, to_segment, to_port, owner],
        ),
        // 空 owner 只删无主（主节点锚）行：同实体的实例线（owner=eph:）
        // 与组线（owner=grp:）共用 (kind,id,口)，整口通删会误伤它们
        //（同实体多节点语义下剪一条线必须只断自己那条）。
        _ => conn.execute(
            "DELETE FROM project_node_links \
             WHERE from_kind = ?1 AND from_id = ?2 AND to_segment = ?3 AND to_port = ?4 \
             AND (owner_key IS NULL OR owner_key = '')",
            params![from_kind, from_id, to_segment, to_port],
        ),
    }
    .map_err(|e| e.to_string())?;
    if removed > 0 {
        emit_project_changed(&app);
    }
    Ok(())
}

/// 清理本集画布的素材连线（素材节点整体移除后的一次性收尾）：删除
/// from_kind='asset' 的全部 node_link，返回删除条数；有条目删除才广播
/// project_changed。前端打开某集画布时调用一次，幂等。
#[tauri::command]
pub fn project_cleanup_asset_links(app: AppHandle, episode_id: String) -> Result<i64, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let removed = conn
        .execute(
            "DELETE FROM project_node_links WHERE episode_id = ?1 AND from_kind = 'asset'",
            params![episode_id],
        )
        .map_err(|e| e.to_string())? as i64;
    if removed > 0 {
        emit_project_changed(&app);
    }
    Ok(removed)
}
