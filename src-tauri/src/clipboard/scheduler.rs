// 定时粘贴调度器：后台线程每轮扫描 pending 任务，到点执行、提前提醒、
// 错过标记。执行完全复用 paste/scheduled.rs 的定时粘贴入口（剪切板写入 → 窗口
// 让位 → 沉降 → 注入 Ctrl+V → 可选回车），本模块只做「何时做什么」的
// 决策与用户可见的失败反馈。
//
// 时机语义（clock.rs 调度口径 Unix 毫秒）：
// - 到点前 ADVANCE_REMIND_MS 发一次系统提醒（进程内去重，重启重发无害）；
// - 触发点已过 MISSED_GRACE_MS 仍未执行（应用未运行/系统睡眠跨过触发点）
//   → 标记 missed + 系统通知，绝不静默补发——补发的粘贴落点不可控，
//   误贴风险高于漏发，由用户在任务列表里决定重定或放弃；
// - 用户手动粘贴占用注入通道时任务保留 pending 稍后重试，宽限期内重试
//   自然完成；宽限期过后按错过处理（焦点归属已不可信）。
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

use crate::infra::clock;
use crate::db::{
    emit_scheduled_changed, finish_scheduled_paste, take_pending_scheduled_pastes,
    ScheduledPaste, SCHEDULE_STATUS_DONE, SCHEDULE_STATUS_FAILED, SCHEDULE_STATUS_MISSED,
};
use crate::clipboard::paste::{execute_scheduled_paste, SCHEDULED_PASTE_BUSY};

/// 轮询周期：触发精度 ≈ 一个周期，面向「分钟级」的定时语义足够。
const POLL_INTERVAL_MS: u64 = 500;

/// 错过判定宽限：触发点已过且超过该宽限仍未执行 → missed。正常执行在
/// 触发后一个轮询周期内发生，宽限给系统抖动留余量。
const MISSED_GRACE_MS: i64 = 5000;

/// 到点前提前提醒的提前量：给用户时间把光标聚焦到目标输入框。
const ADVANCE_REMIND_MS: i64 = 30_000;

#[derive(Debug, PartialEq, Eq)]
enum Due {
    /// 触发点在宽限内已到，执行。
    Fire,
    /// 触发点临近（提前提醒窗口内），发一次提醒。
    Remind,
    /// 触发点已过宽限仍未执行，标记错过。
    Missed,
    /// 未进入提醒窗口，无需任何动作。
    Idle,
}

/// 纯决策函数（可单测）：到点执行 > 宽限错过 > 临近提醒 > 无动作。
fn classify_due(fire_at_ms: i64, now_ms: i64) -> Due {
    if now_ms >= fire_at_ms {
        if now_ms - fire_at_ms <= MISSED_GRACE_MS {
            Due::Fire
        } else {
            Due::Missed
        }
    } else if fire_at_ms - now_ms <= ADVANCE_REMIND_MS {
        Due::Remind
    } else {
        Due::Idle
    }
}

/// 已提醒任务 id（进程内去重；应用重启后窗口内重发一次提醒无害且少见）。
fn reminded_ids() -> &'static Mutex<HashSet<String>> {
    static REMINDED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    REMINDED.get_or_init(|| Mutex::new(HashSet::new()))
}

/// 系统通知：插件失败时回退 Linux notify-send（paste::notify 的 Windows
/// 分支是空操作），再失败只留日志——通知是尽力而为的辅助通道，粘贴
/// 主流程不依赖。自动备份的失败通知共用本通道。
pub(crate) fn notify_desktop<R: tauri::Runtime>(app: &AppHandle<R>, title: &str, body: &str) {
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        log::warn!("[scheduler] desktop notification failed: {e}");
        crate::clipboard::paste::notify(title, body);
    }
}

fn emit_changed(app: &AppHandle) {
    emit_scheduled_changed(app);
}

/// 到点执行单个任务：busy 时不标记（任务保留 pending 稍后重试），其余
/// 结果写回状态并通知。
fn fire_task(app: &AppHandle, task: &ScheduledPaste, late_by_ms: i64) {
    log::info!(
        "[scheduler] firing task {} kind={} enter={} late={late_by_ms}ms",
        task.id,
        task.payload_kind,
        task.send_enter
    );
    match execute_scheduled_paste(app, &task.payload_kind, &task.payload_json, task.send_enter) {
        Ok(()) => {
            finish_scheduled_paste(app, &task.id, SCHEDULE_STATUS_DONE);
            emit_changed(app);
        }
        Err(error) if error == SCHEDULED_PASTE_BUSY => {
            // 用户手动粘贴正在进行：不写状态，下一轮重试。
            log::info!("[scheduler] task {} deferred (paste busy)", task.id);
        }
        Err(error) => {
            log::error!("[scheduler] task {} failed: {error}", task.id);
            finish_scheduled_paste(app, &task.id, SCHEDULE_STATUS_FAILED);
            notify_desktop(
                app,
                "定时粘贴失败",
                &format!("「{}」执行失败：{error}", task.label),
            );
            emit_changed(app);
        }
    }
}

fn run_loop(app: AppHandle) {
    loop {
        std::thread::sleep(std::time::Duration::from_millis(POLL_INTERVAL_MS));
        let now = clock::now_ms();
        let tasks = take_pending_scheduled_pastes(&app);
        for task in tasks {
            let late_by_ms = now - task.fire_at_ms;
            match classify_due(task.fire_at_ms, now) {
                Due::Fire => fire_task(&app, &task, late_by_ms),
                Due::Missed => {
                    log::warn!("[scheduler] task {} missed (late {late_by_ms}ms)", task.id);
                    finish_scheduled_paste(&app, &task.id, SCHEDULE_STATUS_MISSED);
                    notify_desktop(
                        &app,
                        "定时粘贴错过",
                        &format!(
                            "「{}」未能在预定时间执行（应用未运行或系统睡眠），可在任务列表重新定时",
                            task.label
                        ),
                    );
                    emit_changed(&app);
                }
                Due::Remind => {
                    if reminded_ids()
                        .lock()
                        .map(|mut ids| ids.insert(task.id.clone()))
                        .unwrap_or(false)
                    {
                        notify_desktop(
                            &app,
                            "定时粘贴即将执行",
                            &format!("「{}」马上开始：请先把光标点到目标输入框", task.label),
                        );
                    }
                }
                Due::Idle => {}
            }
        }
    }
}

/// 启动调度线程（lib.rs setup 调用）。
pub(crate) fn spawn(app: &AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || run_loop(handle));
}

#[cfg(test)]
mod tests {
    use super::{classify_due, Due, ADVANCE_REMIND_MS, MISSED_GRACE_MS};

    #[test]
    fn due_windows_match_semantics() {
        let fire = 10_000i64;
        // 触发点前、提醒窗口外：无动作。
        assert_eq!(classify_due(fire, fire - ADVANCE_REMIND_MS - 1), Due::Idle);
        // 提醒窗口内：Remind。
        assert_eq!(classify_due(fire, fire - ADVANCE_REMIND_MS), Due::Remind);
        assert_eq!(classify_due(fire, fire - 1), Due::Remind);
        // 触发点已到、宽限内：Fire。
        assert_eq!(classify_due(fire, fire), Due::Fire);
        assert_eq!(classify_due(fire, fire + MISSED_GRACE_MS), Due::Fire);
        // 超过宽限：Missed（重启后发现/睡眠跨过）。
        assert_eq!(classify_due(fire, fire + MISSED_GRACE_MS + 1), Due::Missed);
    }
}
