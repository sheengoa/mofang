// 工程域 · 共享底层：行映射（各实体 Row → JSON 与列清单）、查询助手
// （query_all 带 debug_assert 的无参约束）、关联表整组替换、删除防级联、
// project-changed 广播。供其余子模块经 use super::* 取用。
// 自单文件 project.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为
// 不变，共享助手经 use super::* 继承 db::project 模块头。
use super::*;

/// 文件引用统一为相对库根的正斜杠路径；Windows 下拖入/复制得到的反斜杠
/// 路径归一后才能与唯一约束、文件视图定位一致。
pub(crate) fn normalize_project_path(path: &str) -> String {
    path.trim().replace('\\', "/")
}

pub(crate) fn emit_project_changed<R: Runtime>(app: &AppHandle<R>) {
    // 工程数据前端整体订阅、统一重取，粗粒度事件即可；后续若有性能
    // 需要再按域拆细（对齐 resource-groups-changed 的做法）。
    let _ = app.emit("project-changed", ());
}

// ── 行映射 ──────────────────────────────────────────────────

pub(crate) fn show_row(row: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "name": row.get::<_, String>(1)?,
        "note": row.get::<_, String>(2)?,
        "created_at": row.get::<_, String>(3)?,
        "updated_at": row.get::<_, String>(4)?,
    }))
}

pub(crate) fn episode_row(row: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "show_id": row.get::<_, String>(1)?,
        "number": row.get::<_, i64>(2)?,
        "title": row.get::<_, String>(3)?,
        "status": row.get::<_, String>(4)?,
        "script_path": row.get::<_, String>(5)?,
        "sort_order": row.get::<_, f64>(6)?,
        "created_at": row.get::<_, String>(7)?,
        "updated_at": row.get::<_, String>(8)?,
        "output_asset_id": row.get::<_, Option<String>>(9)?,
    }))
}

pub(crate) fn character_row(row: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "name": row.get::<_, String>(1)?,
        "role_tag": row.get::<_, String>(2)?,
        "bio": row.get::<_, String>(3)?,
        "prompt": row.get::<_, String>(4)?,
        "avatar_path": row.get::<_, String>(5)?,
        "reference_paths": row.get::<_, String>(6)?,
        "voice_path": row.get::<_, String>(7)?,
        "created_at": row.get::<_, String>(8)?,
        "updated_at": row.get::<_, String>(9)?,
        "image_bindings": row.get::<_, String>(10)?,
    }))
}

pub(crate) fn location_row(row: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "name": row.get::<_, String>(1)?,
        "int_ext": row.get::<_, String>(2)?,
        "time_hint": row.get::<_, String>(3)?,
        "bio": row.get::<_, String>(4)?,
        "prompt": row.get::<_, String>(5)?,
        "ref_path": row.get::<_, String>(6)?,
        "reference_paths": row.get::<_, String>(7)?,
        "created_at": row.get::<_, String>(8)?,
        "updated_at": row.get::<_, String>(9)?,
        "image_bindings": row.get::<_, String>(10)?,
    }))
}

pub(crate) fn prop_row(row: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "name": row.get::<_, String>(1)?,
        "bio": row.get::<_, String>(2)?,
        "prompt": row.get::<_, String>(3)?,
        "ref_path": row.get::<_, String>(4)?,
        "reference_paths": row.get::<_, String>(5)?,
        "created_at": row.get::<_, String>(6)?,
        "updated_at": row.get::<_, String>(7)?,
        "image_bindings": row.get::<_, String>(8)?,
    }))
}

pub(crate) fn scene_row(row: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    let canvas_x: Option<f64> = row.get(8)?;
    let canvas_y: Option<f64> = row.get(9)?;
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "episode_id": row.get::<_, String>(1)?,
        "location_id": row.get::<_, String>(2)?,
        "heading": row.get::<_, String>(3)?,
        "sort_order": row.get::<_, f64>(4)?,
        "note": row.get::<_, String>(5)?,
        "created_at": row.get::<_, String>(6)?,
        "updated_at": row.get::<_, String>(7)?,
        "canvas_x": canvas_x,
        "canvas_y": canvas_y,
    }))
}

pub(crate) fn shot_row(row: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    let canvas_x: Option<f64> = row.get(11)?;
    let canvas_y: Option<f64> = row.get(12)?;
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "scene_id": row.get::<_, String>(1)?,
        "episode_id": row.get::<_, String>(2)?,
        "description": row.get::<_, String>(3)?,
        "dialogue": row.get::<_, String>(4)?,
        "status": row.get::<_, String>(5)?,
        "camera": row.get::<_, String>(6)?,
        "duration": row.get::<_, String>(7)?,
        "sort_order": row.get::<_, f64>(8)?,
        "created_at": row.get::<_, String>(9)?,
        "updated_at": row.get::<_, String>(10)?,
        "canvas_x": canvas_x,
        "canvas_y": canvas_y,
    }))
}

pub(crate) fn asset_row(row: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    let canvas_x: Option<f64> = row.get(12)?;
    let canvas_y: Option<f64> = row.get(13)?;
    let canvas_w: Option<f64> = row.get(14)?;
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "file_path": row.get::<_, String>(1)?,
        "kind": row.get::<_, String>(2)?,
        "name": row.get::<_, String>(3)?,
        "shot_id": row.get::<_, String>(4)?,
        "episode_id": row.get::<_, String>(5)?,
        "gen_from_asset": row.get::<_, String>(6)?,
        "gen_from_prompt": row.get::<_, String>(7)?,
        "gen_params": row.get::<_, String>(8)?,
        "audio_role": row.get::<_, String>(9)?,
        "created_at": row.get::<_, String>(10)?,
        "updated_at": row.get::<_, String>(11)?,
        "canvas_x": canvas_x,
        "canvas_y": canvas_y,
        "canvas_w": canvas_w,
    }))
}

pub(crate) fn prompt_row(row: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "title": row.get::<_, String>(1)?,
        "content": row.get::<_, String>(2)?,
        "category": row.get::<_, String>(3)?,
        "file_path": row.get::<_, String>(4)?,
        "created_at": row.get::<_, String>(5)?,
        "updated_at": row.get::<_, String>(6)?,
    }))
}

pub(crate) const SHOW_COLS: &str = "id, name, note, created_at, updated_at";
pub(crate) const SEGMENT_COLS: &str =
    "id, episode_id, asset_id, sort_order, note, canvas_x, canvas_y, created_at, updated_at";

pub(crate) fn segment_row(row: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "episode_id": row.get::<_, String>(1)?,
        "asset_id": row.get::<_, Option<String>>(2)?,
        "sort_order": row.get::<_, f64>(3)?,
        "note": row.get::<_, String>(4)?,
        "canvas_x": row.get::<_, Option<f64>>(5)?,
        "canvas_y": row.get::<_, Option<f64>>(6)?,
        "created_at": row.get::<_, String>(7)?,
        "updated_at": row.get::<_, String>(8)?,
    }))
}

pub(crate) const EPISODE_COLS: &str =
    "id, show_id, number, title, status, script_path, sort_order, created_at, updated_at, output_asset_id";
pub(crate) const CHARACTER_COLS: &str =
    "id, name, role_tag, bio, prompt, avatar_path, reference_paths, voice_path, created_at, updated_at, image_bindings";
pub(crate) const LOCATION_COLS: &str =
    "id, name, int_ext, time_hint, bio, prompt, ref_path, reference_paths, created_at, updated_at, image_bindings";
pub(crate) const PROP_COLS: &str =
    "id, name, bio, prompt, ref_path, reference_paths, created_at, updated_at, image_bindings";
pub(crate) const SCENE_COLS: &str =
    "id, episode_id, location_id, heading, sort_order, note, created_at, updated_at, canvas_x, canvas_y";
pub(crate) const SHOT_COLS: &str =
    "id, scene_id, episode_id, description, dialogue, status, camera, duration, sort_order, created_at, updated_at, canvas_x, canvas_y";
pub(crate) const ASSET_COLS: &str =
    "id, file_path, kind, name, shot_id, episode_id, gen_from_asset, gen_from_prompt, gen_params, audio_role, created_at, updated_at, canvas_x, canvas_y, canvas_w";
pub(crate) const PROMPT_COLS: &str = "id, title, content, category, file_path, created_at, updated_at";

pub(crate) fn query_all(
    conn: &Connection,
    sql: &str,
    map: fn(&rusqlite::Row) -> rusqlite::Result<serde_json::Value>,
) -> Result<Vec<serde_json::Value>, String> {
    // 空参数字面量走 rusqlite 的 ensure_parameter_count(0)：SQL 里一旦
    // 出现 ?N 占位符即报 InvalidParameterCount。带参查询必须用
    // query_all_params；此断言让误用在测试期就爆出来。
    debug_assert!(
        !sql.contains('?'),
        "query_all 仅限无参数 SQL，带参请用 query_all_params：{sql}"
    );
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], map)
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// query_all 的带参版本：参数按位置绑定（SQL 用 ?1 ?2 … 编号占位符）。
pub(crate) fn query_all_params(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
    map: fn(&rusqlite::Row) -> rusqlite::Result<serde_json::Value>,
) -> Result<Vec<serde_json::Value>, String> {
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params, map)
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 关联表整组替换：前端保存的即最终名单（与原型「关联角色」的挑选
/// 交互一致），DELETE + 批量 INSERT 比增量 diff 简单且无残留。
pub(crate) fn replace_links(
    conn: &Connection,
    table: &str,
    owner_col: &str,
    other_col: &str,
    owner_id: &str,
    other_ids: &[String],
) -> Result<(), String> {
    conn.execute(
        &format!("DELETE FROM {table} WHERE {owner_col} = ?1"),
        params![owner_id],
    )
    .map_err(|e| e.to_string())?;
    if other_ids.is_empty() {
        return Ok(());
    }
    let mut stmt = conn
        .prepare(&format!(
            "INSERT OR IGNORE INTO {table} ({owner_col}, {other_col}) VALUES (?1, ?2)"
        ))
        .map_err(|e| e.to_string())?;
    for other_id in other_ids {
        stmt.execute(params![owner_id, other_id])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn query_row_with_param(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
    map: fn(&rusqlite::Row) -> rusqlite::Result<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    stmt.query_row(params, map).map_err(|e| e.to_string())
}
