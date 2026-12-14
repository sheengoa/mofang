// 工程域 · 全局三库（角色/场景/道具）：CRUD、音色、参考图集与每图绑定
// （落库内核 conn 变体供命令与单测共用）。
// 自单文件 project.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为
// 不变，共享助手经 use super::* 继承 db::project 模块头。
use super::*;

// ── 全局三库：角色 / 场景 / 道具 ────────────────────────────

#[tauri::command]
pub fn project_list_characters(app: AppHandle) -> Result<Vec<serde_json::Value>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let mut characters = query_all(
        &conn,
        &format!("SELECT {CHARACTER_COLS} FROM project_characters ORDER BY created_at ASC, id ASC"),
        character_row,
    )?;
    for character in characters.iter_mut() {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM project_episode_characters WHERE character_id = ?1",
                params![character["id"].as_str().unwrap_or_default()],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        character["episode_ref_count"] = serde_json::json!(count);
    }
    Ok(characters)
}

#[tauri::command]
pub fn project_create_character(
    app: AppHandle,
    name: String,
    role_tag: String,
    bio: String,
    prompt: String,
    avatar_path: String,
    reference_paths: String,
    voice_path: String,
) -> Result<serde_json::Value, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("角色名不能为空".to_string());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    let avatar_path = normalize_project_path(&avatar_path);
    let voice_path = normalize_project_path(&voice_path);
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO project_characters \
             (id, name, role_tag, bio, prompt, avatar_path, reference_paths, voice_path, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![id, name, role_tag, bio, prompt, avatar_path, reference_paths, voice_path, &now, &now],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(serde_json::json!({
        "id": id, "name": name, "role_tag": role_tag, "bio": bio,
        "prompt": prompt, "avatar_path": avatar_path,
        "reference_paths": reference_paths, "voice_path": voice_path,
        "created_at": now, "updated_at": now, "episode_ref_count": 0,
    }))
}

#[tauri::command]
pub fn project_update_character(
    app: AppHandle,
    id: String,
    name: String,
    role_tag: String,
    bio: String,
    prompt: String,
    avatar_path: String,
    reference_paths: String,
    voice_path: String,
) -> Result<(), String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("角色名不能为空".to_string());
    }
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE project_characters SET name = ?1, role_tag = ?2, bio = ?3, prompt = ?4, avatar_path = ?5, reference_paths = ?6, voice_path = ?7, updated_at = ?8 WHERE id = ?9",
            params![name, role_tag, bio, prompt, normalize_project_path(&avatar_path), reference_paths, normalize_project_path(&voice_path), now_rfc3339(), id],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

/// 只改角色音色（详情窗音色行的选择/清除，不整行重写人设）。
#[tauri::command]
pub fn project_set_character_voice(app: AppHandle, id: String, voice_path: String) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        project_set_character_voice_conn(&conn, &id, &voice_path)?;
    }
    emit_project_changed(&app);
    Ok(())
}

/// 音色落库内核（命令与迁移/往返单测共用）：幂等更新，角色不存在时零行。
pub(crate) fn project_set_character_voice_conn(
    conn: &Connection,
    id: &str,
    voice_path: &str,
) -> Result<(), String> {
    conn.execute(
        "UPDATE project_characters SET voice_path = ?1, updated_at = ?2 WHERE id = ?3",
        params![normalize_project_path(voice_path), now_rfc3339(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 参考图集序列化：去重保序、路径归一化，JSON 数组落库。
fn serialize_reference_paths(paths: &[String]) -> String {
    let mut seen = std::collections::HashSet::new();
    let list: Vec<String> = paths
        .iter()
        .map(|p| normalize_project_path(p))
        .filter(|p| !p.is_empty() && seen.insert(p.clone()))
        .collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
}

/// 每图绑定（方案 A，用户定案）落库序列化：按 path 去重保序（一条图一条
/// 绑定），白名单透传 path/name/voice_path/bio/prompt/time_hint（name=形象
/// 名称，库选条目自动带入、独立可改；角色=音色+人设+提示词；场景=时段+
/// 描述+提示词；道具=描述+提示词；字段按类取用）；空 path 的条目丢弃。
/// 未绑定的图由前端回退实体级默认（名称回退实体名），这里不做合并。
fn serialize_image_bindings(bindings: &[serde_json::Value]) -> String {
    let mut seen = std::collections::HashSet::new();
    let list: Vec<serde_json::Value> = bindings
        .iter()
        .filter_map(|b| {
            let path = normalize_project_path(b.get("path").and_then(|v| v.as_str()).unwrap_or(""));
            if path.is_empty() || !seen.insert(path.clone()) {
                return None;
            }
            let text = |key: &str| {
                b.get(key)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            Some(serde_json::json!({
                "path": path,
                "name": text("name"),
                "voice_path": text("voice_path"),
                "bio": text("bio"),
                "prompt": text("prompt"),
                "time_hint": text("time_hint"),
            }))
        })
        .collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
}

/// 每图绑定落库内核（命令与单测共用）：按表分派，幂等整体覆写（形象卡
/// 的开关/编辑都以当前全量列表提交）。
pub(crate) fn project_set_image_bindings_conn(
    conn: &Connection,
    kind: &str,
    id: &str,
    bindings: &[serde_json::Value],
) -> Result<(), String> {
    let serialized = serialize_image_bindings(bindings);
    let now = now_rfc3339();
    let (table, kind_label) = match kind {
        "character" => ("project_characters", "角色"),
        "location" => ("project_locations", "场景"),
        "prop" => ("project_props", "道具"),
        _ => return Err(format!("未知参考图类别: {kind}")),
    };
    let n = conn
        .execute(
            &format!("UPDATE {table} SET image_bindings = ?1, updated_at = ?2 WHERE id = ?3"),
            params![serialized, now, id],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("{kind_label}不存在: {id}"));
    }
    Ok(())
}

/// 只改三库实体的每图绑定（形象卡的独立开关/音色/人设/提示词编辑，不整
/// 行重写其它字段）。
#[tauri::command]
pub fn project_set_image_bindings(
    app: AppHandle,
    kind: String,
    id: String,
    bindings: Vec<serde_json::Value>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        project_set_image_bindings_conn(&conn, &kind, &id, &bindings)?;
    }
    emit_project_changed(&app);
    Ok(())
}

/// 参考图集落库内核（命令与单测共用）：按表分派，幂等整体覆写（详情窗
/// 的添加/移除都以当前全量列表提交——素材天然多张无上限，顺序即展示序）。
pub(crate) fn project_set_references_conn(
    conn: &Connection,
    kind: &str,
    id: &str,
    paths: &[String],
) -> Result<(), String> {
    let serialized = serialize_reference_paths(paths);
    let now = now_rfc3339();
    let (table, kind_label) = match kind {
        "character" => ("project_characters", "角色"),
        "location" => ("project_locations", "场景"),
        "prop" => ("project_props", "道具"),
        _ => return Err(format!("未知参考图类别: {kind}")),
    };
    let n = conn
        .execute(
            &format!("UPDATE {table} SET reference_paths = ?1, updated_at = ?2 WHERE id = ?3"),
            params![serialized, now, id],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("{kind_label}不存在: {id}"));
    }
    Ok(())
}

/// 只改三库实体的参考图集（详情窗大图列表的添加/移除，不整行重写人设）。
#[tauri::command]
pub fn project_set_references(
    app: AppHandle,
    kind: String,
    id: String,
    paths: Vec<String>,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        project_set_references_conn(&conn, &kind, &id, &paths)?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_delete_character(app: AppHandle, id: String) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM project_characters WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_list_locations(app: AppHandle) -> Result<Vec<serde_json::Value>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    query_all(
        &conn,
        &format!("SELECT {LOCATION_COLS} FROM project_locations ORDER BY created_at ASC, id ASC"),
        location_row,
    )
}

#[tauri::command]
pub fn project_create_location(
    app: AppHandle,
    name: String,
    int_ext: String,
    time_hint: String,
    bio: String,
    prompt: String,
    ref_path: String,
) -> Result<serde_json::Value, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("场景名不能为空".to_string());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    let ref_path = normalize_project_path(&ref_path);
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO project_locations \
             (id, name, int_ext, time_hint, bio, prompt, ref_path, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![id, name, int_ext, time_hint, bio, prompt, ref_path, &now, &now],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(serde_json::json!({
        "id": id, "name": name, "int_ext": int_ext, "time_hint": time_hint,
        "bio": bio, "prompt": prompt, "ref_path": ref_path,
        "created_at": now, "updated_at": now,
    }))
}

#[tauri::command]
pub fn project_update_location(
    app: AppHandle,
    id: String,
    name: String,
    int_ext: String,
    time_hint: String,
    bio: String,
    prompt: String,
    ref_path: String,
) -> Result<(), String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("场景名不能为空".to_string());
    }
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE project_locations SET name = ?1, int_ext = ?2, time_hint = ?3, bio = ?4, prompt = ?5, ref_path = ?6, updated_at = ?7 WHERE id = ?8",
            params![name, int_ext, time_hint, bio, prompt, normalize_project_path(&ref_path), now_rfc3339(), id],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_delete_location(app: AppHandle, id: String) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM project_locations WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_list_props(app: AppHandle) -> Result<Vec<serde_json::Value>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    query_all(
        &conn,
        &format!("SELECT {PROP_COLS} FROM project_props ORDER BY created_at ASC, id ASC"),
        prop_row,
    )
}

#[tauri::command]
pub fn project_create_prop(
    app: AppHandle,
    name: String,
    bio: String,
    prompt: String,
    ref_path: String,
) -> Result<serde_json::Value, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("道具名不能为空".to_string());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    let ref_path = normalize_project_path(&ref_path);
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO project_props \
             (id, name, bio, prompt, ref_path, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, name, bio, prompt, ref_path, &now, &now],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(serde_json::json!({
        "id": id, "name": name, "bio": bio, "prompt": prompt, "ref_path": ref_path,
        "created_at": now, "updated_at": now,
    }))
}

#[tauri::command]
pub fn project_update_prop(
    app: AppHandle,
    id: String,
    name: String,
    bio: String,
    prompt: String,
    ref_path: String,
) -> Result<(), String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("道具名不能为空".to_string());
    }
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE project_props SET name = ?1, bio = ?2, prompt = ?3, ref_path = ?4, updated_at = ?5 WHERE id = ?6",
            params![name, bio, prompt, normalize_project_path(&ref_path), now_rfc3339(), id],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn project_delete_prop(app: AppHandle, id: String) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM project_props WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}
