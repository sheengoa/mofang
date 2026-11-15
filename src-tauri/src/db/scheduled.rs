// 定时粘贴任务域：径向菜单「定时粘贴」创建的任务，由调度器线程
// （scheduler.rs）到点执行。设计要点：
// - 内容在创建时快照（payload_json），此后修改/删除原条目不影响任务；
// - 短语占位符 {{date}} 等不在创建时展开，调度器到点执行时才展开
//   （语义是「发送那天」的日期，不是定任务那天）；
// - 错过（应用未运行或系统睡眠跨过触发点）标记 missed，绝不静默补发
//   ——补发的粘贴落点不可控，误贴风险高于漏发；用户可在任务列表里
//   重新定时。
//
// 状态机：pending → done | failed（到点执行的结果）
//                → missed（触发点已过仍未执行，应用侧判定）
//                → cancelled（用户取消，仅 pending 可取消）。
// 完成态行作为历史保留（最近 SCHEDULE_HISTORY_LIMIT 条 / 7 天），
// 由 lib.rs 的每小时清理线程淘汰。
use super::*;
use rusqlite::params;
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// 任务状态变化跨窗口广播（创建/取消/删除/到点执行/错过共用同一事件名；
/// 前端 scheduledPasteStore 监听刷新角标与任务列表）。
pub(crate) fn emit_scheduled_changed<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit("scheduled-paste-changed", ());
}

/// payload 类型：创建时由前端按条目类型快照（详见 useRadialSchedule）。
pub(crate) const SCHEDULE_KIND_TEXT: &str = "text";
pub(crate) const SCHEDULE_KIND_PHRASE: &str = "phrase";
pub(crate) const SCHEDULE_KIND_FILES: &str = "files";
pub(crate) const SCHEDULE_KIND_IMAGE: &str = "image";
pub(crate) const SCHEDULE_KIND_STASH: &str = "stash";

/// 任务状态（见模块头状态机）。
pub(crate) const SCHEDULE_STATUS_PENDING: &str = "pending";
pub(crate) const SCHEDULE_STATUS_DONE: &str = "done";
pub(crate) const SCHEDULE_STATUS_FAILED: &str = "failed";
pub(crate) const SCHEDULE_STATUS_MISSED: &str = "missed";
pub(crate) const SCHEDULE_STATUS_CANCELLED: &str = "cancelled";

/// 完成态历史保留：超出按 fire_at_ms 淘汰最旧。
pub(crate) const SCHEDULE_HISTORY_LIMIT: i64 = 50;
/// 完成态历史保留天数。
pub(crate) const SCHEDULE_HISTORY_DAYS: i64 = 7;

#[derive(Debug, Clone, serde::Serialize)]
pub struct ScheduledPaste {
    pub id: String,
    pub payload_kind: String,
    /// 创建时的内容快照（JSON 对象，结构随 payload_kind 而定）。
    pub payload_json: String,
    /// 来源标签 + 内容摘要（前端创建时传入，列表直接展示）。
    pub label: String,
    pub fire_at_ms: i64,
    /// 粘贴后是否自动回车（发送）。
    pub send_enter: bool,
    pub status: String,
    pub created_at: String,
    /// 终态时间（done/failed/missed 的实际处置时刻）。
    pub fired_at: String,
}

fn row_to_scheduled_paste(row: &rusqlite::Row) -> rusqlite::Result<ScheduledPaste> {
    Ok(ScheduledPaste {
        id: row.get(0)?,
        payload_kind: row.get(1)?,
        payload_json: row.get(2)?,
        label: row.get(3)?,
        fire_at_ms: row.get(4)?,
        send_enter: row.get::<_, i64>(5)? != 0,
        status: row.get(6)?,
        created_at: row.get(7)?,
        fired_at: row.get(8)?,
    })
}

const SCHEDULE_COLUMNS: &str = "id, payload_kind, payload_json, label, fire_at_ms, send_enter, status, created_at, fired_at";

/// 待执行任务（按触发时间升序）。调度器每轮与任务列表共用。
pub(crate) fn pending_scheduled_pastes(
    conn: &Connection,
) -> Result<Vec<ScheduledPaste>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {SCHEDULE_COLUMNS} FROM scheduled_paste
             WHERE status = '{SCHEDULE_STATUS_PENDING}'
             ORDER BY fire_at_ms ASC"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], row_to_scheduled_paste)
        .map_err(|e| e.to_string())?;
    Ok(rows.flatten().collect())
}

/// 任务列表（管理面板）：待发在前（按触发时间升序），完成态历史在后
/// （按触发时间降序）。
pub(crate) fn list_scheduled_pastes_conn(
    conn: &Connection,
) -> Result<Vec<ScheduledPaste>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {SCHEDULE_COLUMNS} FROM scheduled_paste
             ORDER BY CASE WHEN status = '{SCHEDULE_STATUS_PENDING}' THEN 0 ELSE 1 END,
                      CASE WHEN status = '{SCHEDULE_STATUS_PENDING}' THEN fire_at_ms ELSE -fire_at_ms END,
                      rowid ASC"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], row_to_scheduled_paste)
        .map_err(|e| e.to_string())?;
    Ok(rows.flatten().collect())
}

fn insert_scheduled_paste(
    conn: &Connection,
    payload_kind: &str,
    payload_json: &str,
    label: &str,
    fire_at_ms: i64,
    send_enter: bool,
) -> Result<ScheduledPaste, String> {
    let task = ScheduledPaste {
        id: format!("sched-{}", uuid::Uuid::new_v4()),
        payload_kind: payload_kind.to_string(),
        payload_json: payload_json.to_string(),
        label: label.to_string(),
        fire_at_ms,
        send_enter,
        status: SCHEDULE_STATUS_PENDING.to_string(),
        created_at: now_rfc3339(),
        fired_at: String::new(),
    };
    conn.execute(
        "INSERT INTO scheduled_paste
         (id, payload_kind, payload_json, label, fire_at_ms, send_enter, status, created_at, fired_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            task.id,
            task.payload_kind,
            task.payload_json,
            task.label,
            task.fire_at_ms,
            task.send_enter as i64,
            task.status,
            task.created_at,
            task.fired_at,
        ],
    )
    .map_err(|e| format!("创建定时粘贴任务失败: {e}"))?;
    Ok(task)
}

/// 状态流转（调度器与取消共用）。终态同时写 fired_at。目标状态为
/// pending 时拒绝（不存在 pending → pending 的流转）。
pub(crate) fn set_scheduled_paste_status(
    conn: &Connection,
    id: &str,
    status: &str,
) -> Result<bool, String> {
    if status == SCHEDULE_STATUS_PENDING {
        return Err("定时粘贴任务不能回到待发状态".to_string());
    }
    let fired_at = if status == SCHEDULE_STATUS_CANCELLED {
        // 取消不是"执行过"，不写 fired_at。
        String::new()
    } else {
        now_rfc3339()
    };
    let changed = conn
        .execute(
            "UPDATE scheduled_paste SET status = ?2, fired_at = ?3
             WHERE id = ?1 AND status = 'pending'",
            params![id, status, fired_at],
        )
        .map_err(|e| e.to_string())?;
    Ok(changed > 0)
}

/// 删除完成态历史行（pending 必须先取消——直接删除会让调度器丢失
/// 「用户主动放弃」的语义）。
pub(crate) fn delete_finished_scheduled_paste(
    conn: &Connection,
    id: &str,
) -> Result<bool, String> {
    let changed = conn
        .execute(
            &format!(
                "DELETE FROM scheduled_paste
                 WHERE id = ?1 AND status != '{SCHEDULE_STATUS_PENDING}'"
            ),
            params![id],
        )
        .map_err(|e| e.to_string())?;
    Ok(changed > 0)
}

/// 完成态历史淘汰（挂 lib.rs 每小时清理线程）：先按保留天数删，再按
/// 条数上限淘汰最旧。
pub(crate) fn prune_finished_scheduled_pastes_conn(conn: &Connection) -> Result<usize, String> {
    let cutoff_ms = now_ms() - SCHEDULE_HISTORY_DAYS * 86_400_000;
    let by_age = conn
        .execute(
            &format!(
                "DELETE FROM scheduled_paste
                 WHERE status != '{SCHEDULE_STATUS_PENDING}'
                   AND fire_at_ms < ?1"
            ),
            params![cutoff_ms],
        )
        .map_err(|e| e.to_string())?;
    let by_limit = conn
        .execute(
            &format!(
                "DELETE FROM scheduled_paste
                 WHERE id IN (
                     SELECT id FROM scheduled_paste
                     WHERE status != '{SCHEDULE_STATUS_PENDING}'
                     ORDER BY fire_at_ms DESC LIMIT -1 OFFSET ?1
                 )"
            ),
            params![SCHEDULE_HISTORY_LIMIT],
        )
        .map_err(|e| e.to_string())?;
    Ok(by_age + by_limit)
}

// ── 命令层 ──────────────────────────────────────────────────────

const ALLOWED_PAYLOAD_KINDS: [&str; 5] = [
    SCHEDULE_KIND_TEXT,
    SCHEDULE_KIND_PHRASE,
    SCHEDULE_KIND_FILES,
    SCHEDULE_KIND_IMAGE,
    SCHEDULE_KIND_STASH,
];

pub(crate) fn list_scheduled_pastes_inner<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Vec<ScheduledPaste>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    list_scheduled_pastes_conn(&conn)
}

#[tauri::command]
pub fn list_scheduled_pastes(app: AppHandle) -> Result<Vec<ScheduledPaste>, String> {
    list_scheduled_pastes_inner(&app)
}

/// 创建任务：校验 payload 类型与触发时间（必须晚于当前时刻——调度器
/// 只面向未来，过去的任务属于「错过」语义，由启动对账标记）。
pub(crate) fn create_scheduled_paste_inner<R: Runtime>(
    app: &AppHandle<R>,
    payload_kind: &str,
    payload_json: &str,
    label: &str,
    fire_at_ms: i64,
    send_enter: bool,
) -> Result<ScheduledPaste, String> {
    if !ALLOWED_PAYLOAD_KINDS.contains(&payload_kind) {
        return Err(format!("未知的定时粘贴内容类型: {payload_kind}"));
    }
    if payload_json.trim().is_empty() {
        return Err("定时粘贴内容快照为空".to_string());
    }
    if fire_at_ms <= now_ms() {
        return Err("定时粘贴时间必须晚于当前时刻".to_string());
    }
    // label 只用于列表展示，超长直接截断（前端摘要已是截断后的短文本）。
    let label: String = label.chars().take(120).collect();
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let task = insert_scheduled_paste(&conn, payload_kind, payload_json, &label, fire_at_ms, send_enter)?;
    Ok(task)
}

#[tauri::command]
pub fn create_scheduled_paste(
    app: AppHandle,
    payload_kind: String,
    payload_json: String,
    label: String,
    fire_at_ms: i64,
    send_enter: bool,
) -> Result<ScheduledPaste, String> {
    let task = create_scheduled_paste_inner(
        &app,
        &payload_kind,
        &payload_json,
        &label,
        fire_at_ms,
        send_enter,
    )?;
    // 跨窗口广播：径向菜单创建任务后，主窗口角标即时刷新（缺失会让
    // 待发数迟到——用户实测反馈）。
    emit_scheduled_changed(&app);
    Ok(task)
}

pub(crate) fn cancel_scheduled_paste_inner<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !set_scheduled_paste_status(&conn, id, SCHEDULE_STATUS_CANCELLED)? {
        return Err("定时粘贴任务不存在或已不在待发状态".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn cancel_scheduled_paste(app: AppHandle, id: String) -> Result<(), String> {
    cancel_scheduled_paste_inner(&app, &id)?;
    emit_scheduled_changed(&app);
    Ok(())
}

pub(crate) fn delete_scheduled_paste_inner<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    if !delete_finished_scheduled_paste(&conn, id)? {
        return Err("定时粘贴任务不存在或仍在待发状态（请先取消）".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn delete_scheduled_paste(app: AppHandle, id: String) -> Result<(), String> {
    delete_scheduled_paste_inner(&app, &id)?;
    emit_scheduled_changed(&app);
    Ok(())
}

/// 调度器专用：待发任务清单（短暂持锁取出快照，执行在锁外进行）。
pub(crate) fn take_pending_scheduled_pastes<R: Runtime>(
    app: &AppHandle<R>,
) -> Vec<ScheduledPaste> {
    let state = app.state::<DbState>();
    let conn = match state.conn.lock() {
        Ok(conn) => conn,
        Err(_) => return Vec::new(),
    };
    pending_scheduled_pastes(&conn).unwrap_or_default()
}

/// 调度器专用：写回任务状态（执行结果/错过标记）。失败仅留日志——
/// 状态写不回去时任务会留在 pending，由下一轮错过判定兜底。
pub(crate) fn finish_scheduled_paste<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    status: &str,
) {
    let state = app.state::<DbState>();
    let Ok(conn) = state.conn.lock() else {
        return;
    };
    if let Err(error) = set_scheduled_paste_status(&conn, id, status) {
        log::warn!("[scheduler] mark {id} {status} failed: {error}");
    }
}

/// 每小时清理线程挂载点。
pub(crate) fn prune_finished_scheduled_pastes<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    prune_finished_scheduled_pastes_conn(&conn)?;
    Ok(())
}

#[cfg(test)]
pub(crate) fn scheduled_paste_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM scheduled_paste", [], |row| row.get(0))
        .unwrap_or(0)
}
