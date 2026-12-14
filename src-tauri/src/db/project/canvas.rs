// 工程域 · 工程画布：布局持久化（素材/空镜头卡/场景分组框/片段坐标批量
// 静默保存）、素材间手动工作流连线、集成片输出来源设置。
// 自单文件 project.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为
// 不变，共享助手经 use super::* 继承 db::project 模块头。
use super::*;

// ── 工程画布 ────────────────────────────────────────────────
// 节点/分组框坐标与手动连线是「看」的持久化形态：保存走批量静默命令
// （不 emit project-changed，画布自身已是事实来源，避免拖一下整树重取）。

/// 批量保存画布布局：素材节点（x/y/宽）、空镜头卡（x/y）、场景分组
/// 框（x/y）。坐标为世界像素；未提供的条目不动。NULL 坐标（未摆放）
/// 由前端自动布局，无需在此清除。
#[tauri::command]
pub fn project_save_canvas_layout(
    app: AppHandle,
    payload: serde_json::Value,
) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    canvas_layout_inner(&conn, &payload)
}

pub(crate) fn canvas_layout_inner(
    conn: &Connection,
    payload: &serde_json::Value,
) -> Result<(), String> {
    let now = now_rfc3339();
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    if let Some(assets) = payload.get("assets").and_then(|v| v.as_array()) {
        for item in assets {
            let id = item.get("id").and_then(|v| v.as_str()).unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let x = item.get("x").and_then(|v| v.as_f64());
            let y = item.get("y").and_then(|v| v.as_f64());
            let w = item.get("w").and_then(|v| v.as_f64());
            tx.execute(
                "UPDATE project_assets \
                 SET canvas_x = ?2, canvas_y = ?3, canvas_w = ?4, updated_at = ?5 \
                 WHERE id = ?1",
                params![id, x, y, w, &now],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    if let Some(shots) = payload.get("shots").and_then(|v| v.as_array()) {
        for item in shots {
            let id = item.get("id").and_then(|v| v.as_str()).unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let x = item.get("x").and_then(|v| v.as_f64());
            let y = item.get("y").and_then(|v| v.as_f64());
            tx.execute(
                "UPDATE project_shots SET canvas_x = ?2, canvas_y = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, x, y, &now],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    if let Some(scenes) = payload.get("scenes").and_then(|v| v.as_array()) {
        for item in scenes {
            let id = item.get("id").and_then(|v| v.as_str()).unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let x = item.get("x").and_then(|v| v.as_f64());
            let y = item.get("y").and_then(|v| v.as_f64());
            tx.execute(
                "UPDATE project_scenes SET canvas_x = ?2, canvas_y = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, x, y, &now],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    if let Some(segments) = payload.get("segments").and_then(|v| v.as_array()) {
        for item in segments {
            let id = item.get("id").and_then(|v| v.as_str()).unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let x = item.get("x").and_then(|v| v.as_f64());
            let y = item.get("y").and_then(|v| v.as_f64());
            tx.execute(
                "UPDATE project_segments SET canvas_x = ?2, canvas_y = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, x, y, &now],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

/// 手动连出一条工作流参考线（重复连线幂等忽略）。
#[tauri::command]
pub fn project_link_assets(
    app: AppHandle,
    from_asset: String,
    to_asset: String,
    label: String,
) -> Result<serde_json::Value, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    link_assets_inner(&conn, &from_asset, &to_asset, &label)
}

/// 设置本集成片输出的来源：裸素材 id 或 "shot:<id>"；None/空串为清除。
#[tauri::command]
pub fn project_set_episode_output(
    app: AppHandle,
    id: String,
    output_asset_id: Option<String>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        set_episode_output_inner(&conn, &id, output_asset_id.as_deref())?;
    }
    emit_project_changed(&app);
    Ok(())
}

pub(crate) fn set_episode_output_inner(
    conn: &Connection,
    id: &str,
    output_asset_id: Option<&str>,
) -> Result<(), String> {
    let value = output_asset_id.unwrap_or("").trim();
    if !value.is_empty() {
        let episode_exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM project_episodes WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if episode_exists == 0 {
            return Err("集不存在".to_string());
        }
        // 来源可以是某素材，也可以是某镜头（"shot:<id>"，取其视频产出）。
        if let Some(shot_id) = value.strip_prefix("shot:") {
            let shot_exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM project_shots WHERE id = ?1",
                    params![shot_id],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?;
            if shot_exists == 0 {
                return Err("镜头不存在".to_string());
            }
        } else {
            let asset_exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM project_assets WHERE id = ?1",
                    params![value],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?;
            if asset_exists == 0 {
                return Err("素材档案不存在".to_string());
            }
        }
    }
    conn.execute(
        "UPDATE project_episodes SET output_asset_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![if value.is_empty() { None } else { Some(value) }, now_rfc3339(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn link_assets_inner(
    conn: &Connection,
    from_asset: &str,
    to_asset: &str,
    label: &str,
) -> Result<serde_json::Value, String> {
    if from_asset == to_asset {
        return Err("不能连接素材自身".to_string());
    }
    // 两端必须都是当前库内的工程档案（防跨集脏边由 overview 过滤兜底）。
    let exists = |id: &str| -> Result<bool, String> {
        Ok(conn
            .query_row("SELECT COUNT(*) FROM project_assets WHERE id = ?1", params![id], |row| {
                row.get::<_, i64>(0)
            })
            .map_err(|e| e.to_string())?
            > 0)
    };
    if !exists(from_asset)? || !exists(to_asset)? {
        return Err("素材档案不存在".to_string());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    conn.execute(
        "INSERT OR IGNORE INTO project_asset_links (id, from_asset, to_asset, label, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, from_asset, to_asset, label.trim(), &now],
    )
    .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "id": id,
        "from_asset": from_asset,
        "to_asset": to_asset,
        "label": label.trim(),
    }))
}

/// 摘除一条手动连线（按两端素材定位，忽略方向与创建顺序）。
#[tauri::command]
pub fn project_unlink_assets(
    app: AppHandle,
    from_asset: String,
    to_asset: String,
) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    unlink_assets_inner(&conn, &from_asset, &to_asset)
}

pub(crate) fn unlink_assets_inner(
    conn: &Connection,
    from_asset: &str,
    to_asset: &str,
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM project_asset_links \
         WHERE (from_asset = ?1 AND to_asset = ?2) OR (from_asset = ?2 AND to_asset = ?1)",
        params![from_asset, to_asset],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
