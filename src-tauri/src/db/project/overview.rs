// 工程域 · 集工作台聚合：一次拿全集工作台数据（集/出场三库/场景树含
// 镜头与素材/散件/连线/片段），素材带 missing 标。
// 自单文件 project.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为
// 不变，共享助手经 use super::* 继承 db::project 模块头。
use super::*;

// ── 集工作台聚合 ────────────────────────────────────────────

/// 一次拿全集工作台数据：集、出场角色、场景树（含镜头与其出镜/道具/
/// 素材）、集级散件素材。前端打开一集只需这一次往返。素材档案带
/// missing 标记（文件是否还在当前资源库根下）：库里删了文件时工程侧
/// 悬空档案可见，而不是等点开详情图挂了才发现。
#[tauri::command]
pub fn project_get_episode_overview(
    app: AppHandle,
    episode_id: String,
) -> Result<serde_json::Value, String> {
    // 先解析库根（内部也要锁 conn 读设置），再锁库连接做聚合。
    let library_root = get_resource_library_dir(&app);
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    episode_overview_inner(&conn, &episode_id, &library_root)
}

pub(crate) fn episode_overview_inner(
    conn: &Connection,
    episode_id: &str,
    library_root: &std::path::Path,
) -> Result<serde_json::Value, String> {
    let episode = query_row_with_param(
        conn,
        &format!("SELECT {EPISODE_COLS} FROM project_episodes WHERE id = ?1"),
        &[&episode_id],
        episode_row,
    )?;

    let character_ids = episode_character_ids(conn, episode_id)?;
    let mut characters = Vec::with_capacity(character_ids.len());
    for character_id in &character_ids {
        let character = query_row_with_param(
            conn,
            &format!("SELECT {CHARACTER_COLS} FROM project_characters WHERE id = ?1"),
            &[character_id],
            character_row,
        );
        if let Ok(character) = character {
            characters.push(character);
        }
    }

    // 本集出场场景（画布场景节点的数据源，与出场角色同模式）。
    let location_ids: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT location_id FROM project_episode_locations \
                 WHERE episode_id = ?1 ORDER BY rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![episode_id], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    };
    let mut locations = Vec::with_capacity(location_ids.len());
    for location_id in &location_ids {
        let location = query_row_with_param(
            conn,
            &format!("SELECT {LOCATION_COLS} FROM project_locations WHERE id = ?1"),
            &[location_id],
            location_row,
        );
        if let Ok(location) = location {
            locations.push(location);
        }
    }
    let mut episode = episode;
    // 出场角色 id 列表与 location_ids/prop_ids 同规下发：此前漏了这一
    // 行，前端概览里 episode.character_ids 恒为 undefined，装入/移除以
    // 空表为基线整表替换关联，装入第二个实体就把整集已有出场角色清掉
    //（用户实测「装入后旧角色节点连 wire 一起消失、像被合并」的根源）。
    episode["character_ids"] = serde_json::json!(character_ids);
    episode["location_ids"] = serde_json::json!(location_ids);

    // 本集出场道具 = 集级关联 ∪ 镜头挂靠并集（画布道具节点数据源）。
    let mut prop_ids: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT prop_id FROM project_episode_props \
                 WHERE episode_id = ?1 ORDER BY rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![episode_id], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    };
    {
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT sp.prop_id FROM project_shot_props sp \
                 JOIN project_shots s ON s.id = sp.shot_id \
                 WHERE s.episode_id = ?1 ORDER BY sp.rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![episode_id], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        for row in rows {
            let prop_id = row.map_err(|e| e.to_string())?;
            if !prop_ids.contains(&prop_id) {
                prop_ids.push(prop_id);
            }
        }
    }
    let mut props = Vec::with_capacity(prop_ids.len());
    for prop_id in &prop_ids {
        let prop = query_row_with_param(
            conn,
            &format!("SELECT {PROP_COLS} FROM project_props WHERE id = ?1"),
            &[prop_id],
            prop_row,
        );
        if let Ok(prop) = prop {
            props.push(prop);
        }
    }
    episode["prop_ids"] = serde_json::json!(prop_ids);

    let mut scenes = query_all_params(
        conn,
        &format!(
            "SELECT {SCENE_COLS} FROM project_scenes \
             WHERE episode_id = ?1 ORDER BY sort_order ASC, created_at ASC",
        ),
        params![&episode_id],
        scene_row,
    )?;
    // 镜头出镜/道具关系与素材各一次全集批量查回（按镜头分组），避免
    // 每镜头 3 次往返的 N+1；素材一次按集拿全，集级散件同批过滤。
    let mut per_scene_shots: Vec<Vec<serde_json::Value>> = Vec::new();
    for scene in scenes.iter_mut() {
        let scene_id = scene["id"].as_str().unwrap_or_default().to_string();
        if let Some(location_id) = scene["location_id"].as_str() {
            if !location_id.is_empty() {
                let location = query_row_with_param(
                    conn,
                    &format!("SELECT {LOCATION_COLS} FROM project_locations WHERE id = ?1"),
                    &[&location_id],
                    location_row,
                );
                scene["location"] = location.unwrap_or(serde_json::Value::Null);
            }
        }
        per_scene_shots.push(query_all_params(
            conn,
            &format!(
                "SELECT {SHOT_COLS} FROM project_shots \
                 WHERE scene_id = ?1 ORDER BY sort_order ASC, created_at ASC",
            ),
            params![&scene_id],
            shot_row,
        )?);
        scene["shots"] = serde_json::json!([]);
    }

    let mut shot_characters: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT shot_id, character_id FROM project_shot_characters \
                 WHERE shot_id IN (SELECT id FROM project_shots WHERE scene_id IN \
                 (SELECT id FROM project_scenes WHERE episode_id = ?1)) ORDER BY rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![&episode_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (shot_id, character_id) = row.map_err(|e| e.to_string())?;
            shot_characters.entry(shot_id).or_default().push(character_id);
        }
    }
    let mut shot_props: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT shot_id, prop_id FROM project_shot_props \
                 WHERE shot_id IN (SELECT id FROM project_shots WHERE scene_id IN \
                 (SELECT id FROM project_scenes WHERE episode_id = ?1)) ORDER BY rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![&episode_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (shot_id, prop_id) = row.map_err(|e| e.to_string())?;
            shot_props.entry(shot_id).or_default().push(prop_id);
        }
    }
    let mut assets_by_shot: std::collections::HashMap<String, Vec<serde_json::Value>> =
        std::collections::HashMap::new();
    let mut loose_assets: Vec<serde_json::Value> = Vec::new();
    {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {ASSET_COLS} FROM project_assets \
                 WHERE episode_id = ?1 ORDER BY created_at ASC"
            ))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![episode_id], asset_row)
            .map_err(|e| e.to_string())?;
        for row in rows {
            let mut asset = row.map_err(|e| e.to_string())?;
            // 缺失检测按当前库根解析相对路径；库根迁移后按新根判，
            // 与「文件引用相对库根」的存储惯例一致。
            let file_path = asset["file_path"].as_str().unwrap_or_default();
            asset["missing"] = serde_json::json!(!library_root.join(file_path).exists());
            let shot_id = asset["shot_id"].as_str().unwrap_or_default().to_string();
            if shot_id.is_empty() {
                loose_assets.push(asset);
            } else {
                assets_by_shot.entry(shot_id).or_default().push(asset);
            }
        }
    }

    for (scene, mut shots) in scenes.iter_mut().zip(per_scene_shots) {
        for shot in shots.iter_mut() {
            let shot_id = shot["id"].as_str().unwrap_or_default().to_string();
            shot["character_ids"] = serde_json::json!(
                shot_characters.get(&shot_id).cloned().unwrap_or_default()
            );
            shot["prop_ids"] = serde_json::json!(
                shot_props.get(&shot_id).cloned().unwrap_or_default()
            );
            shot["assets"] = serde_json::json!(
                assets_by_shot.get(&shot_id).cloned().unwrap_or_default()
            );
        }
        scene["shots"] = serde_json::json!(shots);
    }

    // 手动工作流连线：只取本集素材之间的边（两端都属当前集），供画布
    // 一次渲染；生成链（gen_from_asset）由前端从素材数据直接推导。
    let links = query_all_params(
        conn,
        "SELECT l.id, l.from_asset, l.to_asset, l.label \
         FROM project_asset_links l \
         JOIN project_assets a1 ON a1.id = l.from_asset \
         JOIN project_assets a2 ON a2.id = l.to_asset \
         WHERE a1.episode_id = ?1 AND a2.episode_id = ?1 \
         ORDER BY l.created_at ASC, l.id ASC",
        params![episode_id],
        |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "from_asset": row.get::<_, String>(1)?,
                "to_asset": row.get::<_, String>(2)?,
                "label": row.get::<_, String>(3)?,
            }))
        },
    )?;

    // 片段（按拼接序）与片段输入口连线：片段产出的视频素材整对象带出
    // （缺失检测与素材口径一致），画布直接渲染缩略与连线。
    let mut segments = query_all_params(
        conn,
        &format!(
            "SELECT {SEGMENT_COLS} FROM project_segments \
             WHERE episode_id = ?1 ORDER BY sort_order ASC, created_at ASC, id ASC"
        ),
        params![episode_id],
        segment_row,
    )?;
    for segment in segments.iter_mut() {
        if let Some(asset_id) = segment["asset_id"].as_str() {
            let asset = query_row_with_param(
                conn,
                &format!("SELECT {ASSET_COLS} FROM project_assets WHERE id = ?1"),
                &[&asset_id.to_string()],
                asset_row,
            );
            if let Ok(mut asset) = asset {
                let file_path = asset["file_path"].as_str().unwrap_or_default().to_string();
                asset["missing"] =
                    serde_json::json!(!library_root.join(&file_path).exists());
                segment["asset"] = asset;
            }
        }
    }
    let node_links = query_all_params(
        conn,
        "SELECT id, from_kind, from_id, to_segment, to_port, owner_key \
         FROM project_node_links WHERE episode_id = ?1 \
         ORDER BY created_at ASC, id ASC",
        params![episode_id],
        |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "from_kind": row.get::<_, String>(1)?,
                "from_id": row.get::<_, String>(2)?,
                "to_segment": row.get::<_, String>(3)?,
                "to_port": row.get::<_, String>(4)?,
                "owner_key": row.get::<_, String>(5)?,
            }))
        },
    )?;

    Ok(serde_json::json!({
        "episode": episode,
        "characters": characters,
        "locations": locations,
        "props": props,
        "scenes": scenes,
        "loose_assets": loose_assets,
        "links": links,
        "segments": segments,
        "node_links": node_links,
    }))
}
