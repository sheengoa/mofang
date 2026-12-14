// 粘贴域 · 定时粘贴：执行计划解析（text/phrase/image/files/stash 快照，
// 短语到点展开、stash 按 record_id 读库出段）、执行流程（写剪切板 →
// 失焦 → 沉降 → 注入，send_enter 补回车）；payload 解析测试随代码走。
// 自单文件 paste.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 clipboard::paste 模块头。
use super::*;

// ── 定时粘贴（scheduler.rs 调用）────────────────────────────────

/// 定时粘贴执行时「其他粘贴正在进行」的返回标记：调度器据此稍后重试
/// 而非判失败（用户手动粘贴的优先级高于定时任务）。
pub(crate) const SCHEDULED_PASTE_BUSY: &str = "scheduled-paste-busy";

/// 粘贴落地到回车之间的延迟：目标应用从收到 Ctrl+V 到消化剪切板数据是
/// 异步的，立刻回车可能把「尚未完成粘贴的输入框」直接发出。与
/// paste_files_then_text 的两贴间隔（400ms）同量级。
const SCHEDULED_ENTER_DELAY_MS: u64 = 400;

/// 定时粘贴的窗口让位：与用户触发的 defocus_windows 不同，不读
/// RADIAL_ORIGIN_OWN_WINDOW 标志（定时触发时它是历史残留）——目标永远
/// 是外部窗口：停泊径向菜单，主窗口非置顶即隐藏。
fn defocus_for_scheduled_paste(app: &AppHandle) -> Result<(), String> {
    crate::platform::shortcut::park_radial_window(app);
    if let Some(window) = app.get_webview_window("main") {
        if !window.is_always_on_top().unwrap_or(false) {
            window.hide().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// 定时粘贴注入 Enter（「发送」）。与 Ctrl+V 注入同平台优先级：
/// Windows enigo（SendInput）；Linux Wayland ydotool/wtype 优先，
/// X11 enigo 优先、xdotool 兜底。失败只留日志——粘贴已发生，回车
/// 失败由用户手动补发比向调用方抛错更有用。
#[allow(unreachable_code)]
pub(crate) fn inject_scheduled_enter() {
    log::info!("[paste] scheduled enter inject");
    #[cfg(target_os = "windows")]
    {
        let mut enigo = match Enigo::new(&Settings::default()) {
            Ok(enigo) => enigo,
            Err(e) => {
                log::warn!("scheduled enter enigo init failed: {e}");
                return;
            }
        };
        if let Err(e) = enigo.key(Key::Return, Direction::Click) {
            log::warn!("scheduled enter failed: {e}");
        }
        return;
    }

    if is_wayland() && ydotool_available() {
        // 28 = Return（键位表见 ydotool_ctrl_shift_v 注释）。
        let result = Command::new("ydotool")
            .args(["key", "28:1", "28:0"])
            .status()
            .map_err(|e| format!("ydotool spawn failed: {e}"))
            .and_then(|status| {
                if status.success() {
                    Ok(())
                } else {
                    Err(format!("ydotool exited with {status}"))
                }
            });
        if let Err(e) = result {
            log::warn!("scheduled enter (ydotool) failed: {e}");
        }
        return;
    }
    if is_wayland() && which("wtype").is_some() {
        let result = Command::new("wtype")
            .args(["-m", "shift", "-m", "alt", "-k", "Return"])
            .status()
            .map_err(|e| format!("wtype spawn failed: {e}"))
            .and_then(|status| {
                if status.success() {
                    Ok(())
                } else {
                    Err(format!("wtype exited with {status}"))
                }
            });
        if let Err(e) = result {
            log::warn!("scheduled enter (wtype) failed: {e}");
        }
        return;
    }

    // X11（或未知环境）：enigo 优先，xdotool 兜底。
    let enigo_result = Enigo::new(&Settings::default())
        .map_err(|e| format!("enigo init: {e}"))
        .and_then(|mut enigo| {
            enigo
                .key(Key::Return, Direction::Click)
                .map_err(|e| format!("enigo return click: {e}"))
        });
    match enigo_result {
        Ok(()) => return,
        Err(e) => log::warn!("scheduled enter (enigo) failed: {e}"),
    }
    if which("xdotool").is_some() {
        let result = Command::new("xdotool")
            .args(["key", "--clearmodifiers", "Return"])
            .status()
            .map_err(|e| format!("xdotool spawn failed: {e}"))
            .and_then(|status| {
                if status.success() {
                    Ok(())
                } else {
                    Err(format!("xdotool exited with {status}"))
                }
            });
        if let Err(e) = result {
            log::warn!("scheduled enter (xdotool) failed: {e}");
        }
    }
}

/// 定时粘贴的执行计划：payload 解析与路径准备（无副作用，可在拿
/// PASTING 标志前完成失败）。derive(Debug) 仅供测试断言。
#[derive(Debug)]
enum ScheduledPastePlan {
    Text(String),
    Image(String),
    Files(Vec<std::path::PathBuf>),
    Stash(Vec<StashSegment>),
}

/// stash 解析共用：按 record_id 读原始记录（与 paste_stash_record 同 SQL）
/// 并解析分段。泛型化以便 mock runtime 单测。原记录已删除则报错——绝不
/// 静默贴错数据。
fn stash_segments_from_db<R: Runtime>(
    app: &AppHandle<R>,
    record_id: &str,
) -> Result<Vec<StashSegment>, String> {
    use rusqlite::OptionalExtension;
    let state = app.state::<crate::db::DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let (content, attachments) = conn
        .query_row(
            "SELECT content, attachments FROM clipboard_records WHERE id = ?1",
            rusqlite::params![record_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "原图文记录已删除".to_string())?;
    let images_all = serde_json::from_str::<Vec<String>>(&attachments)
        .map_err(|e| format!("定时粘贴图文附件解析失败: {e}"))?;
    let (images, videos, files) = split_stash_attachments(&content, &images_all);
    parse_stash_segments(&content, &images, &videos, &files)
}

fn parse_scheduled_payload<R: Runtime>(
    app: &AppHandle<R>,
    payload_kind: &str,
    payload_json: &str,
) -> Result<ScheduledPastePlan, String> {
    #[derive(serde::Deserialize)]
    struct TextPayload {
        text: String,
    }
    #[derive(serde::Deserialize)]
    struct ImagePayload {
        path: String,
    }
    #[derive(serde::Deserialize)]
    struct FilesPayload {
        paths: Vec<String>,
    }
    #[derive(serde::Deserialize)]
    struct StashPayload {
        record_id: String,
    }

    match payload_kind {
        crate::db::SCHEDULE_KIND_TEXT => {
            let payload: TextPayload = serde_json::from_str(payload_json)
                .map_err(|e| format!("定时粘贴文本快照解析失败: {e}"))?;
            Ok(ScheduledPastePlan::Text(payload.text))
        }
        crate::db::SCHEDULE_KIND_PHRASE => {
            let payload: TextPayload = serde_json::from_str(payload_json)
                .map_err(|e| format!("定时粘贴短语快照解析失败: {e}"))?;
            // 占位符到点才展开（语义是「发送那天」的日期）。{{clipboard}}
            // 展开为触发时刻的系统剪切板文本，读取失败按空串——与
            // paste_phrase_text 的即时粘贴语义一致。
            let clipboard_text = if payload.text.contains("{{clipboard}}") {
                arboard::Clipboard::new()
                    .and_then(|mut clipboard| clipboard.get_text())
                    .ok()
            } else {
                None
            };
            // 占位符语言口径与即时粘贴一致：跟随界面语言，缺失按中文兜底。
            let lang = crate::db::get_setting_sync(app, "language").unwrap_or_default();
            let expanded = expand_phrase_placeholders_with(
                chrono::Local::now(),
                clipboard_text.as_deref(),
                &payload.text,
                &lang,
            );
            Ok(ScheduledPastePlan::Text(expanded))
        }
        crate::db::SCHEDULE_KIND_IMAGE => {
            let payload: ImagePayload = serde_json::from_str(payload_json)
                .map_err(|e| format!("定时粘贴图片快照解析失败: {e}"))?;
            Ok(ScheduledPastePlan::Image(payload.path))
        }
        crate::db::SCHEDULE_KIND_FILES => {
            let payload: FilesPayload = serde_json::from_str(payload_json)
                .map_err(|e| format!("定时粘贴文件快照解析失败: {e}"))?;
            if payload.paths.is_empty() {
                return Err("定时粘贴任务没有可粘贴的文件".to_string());
            }
            let mut resolved = Vec::with_capacity(payload.paths.len());
            for path in &payload.paths {
                if std::fs::metadata(path).is_err() {
                    return Err(format!("定时粘贴的文件已不存在: {path}"));
                }
                resolved.push(
                    std::fs::canonicalize(path)
                        .unwrap_or_else(|_| std::path::PathBuf::from(path)),
                );
            }
            Ok(ScheduledPastePlan::Files(resolved))
        }
        crate::db::SCHEDULE_KIND_STASH => {
            // 图文暂存无法从列表拿到 attachments 明细，前端快照只存
            // record_id；到点时照 paste_stash_record 读库取 content +
            // attachments（图文顺序绑定原始记录，不复制快照）。原记录
            // 已删除则任务失败并通知，绝不静默贴错数据。
            let payload: StashPayload = serde_json::from_str(payload_json)
                .map_err(|e| format!("定时粘贴图文快照解析失败: {e}"))?;
            let segments = stash_segments_from_db(app, &payload.record_id)?;
            Ok(ScheduledPastePlan::Stash(segments))
        }
        other => Err(format!("未知的定时粘贴内容类型: {other}")),
    }
}

/// 定时粘贴任务执行（scheduler.rs 在自己的线程调用）。流程镜像用户
/// 触发的粘贴命令：先写剪切板，再 defocus + 沉降 + 注入 Ctrl+V；任务
/// 开关 send_enter 时注入后再补一个回车。返回 SCHEDULED_PASTE_BUSY
/// 表示用户手动粘贴正在进行，任务保留 pending 由调度器稍后重试。
pub(crate) fn execute_scheduled_paste(
    app: &AppHandle,
    payload_kind: &str,
    payload_json: &str,
    send_enter: bool,
) -> Result<(), String> {
    let plan = parse_scheduled_payload(app, payload_kind, payload_json)?;

    if PASTING.swap(true, Ordering::SeqCst) {
        return Err(SCHEDULED_PASTE_BUSY.to_string());
    }
    let _guard = PasteGuard;

    // 剪切板写入（粘贴内容准备）。stash 的分段写入在注入循环内进行
    // （每段「写剪切板 → 注入」成对，见 paste_stash_record）。
    match &plan {
        ScheduledPastePlan::Text(text) => {
            app.clipboard()
                .write_text(text.clone())
                .map_err(|e| e.to_string())?;
            crate::clipboard::clipboard::sync_monitor_text(text);
        }
        ScheduledPastePlan::Image(path) => {
            write_stored_image(app, path)?;
        }
        ScheduledPastePlan::Files(resolved) => {
            write_file_list(resolved)?;
            crate::clipboard::clipboard::sync_monitor_cache(app);
        }
        ScheduledPastePlan::Stash(_) => {}
    }

    defocus_for_scheduled_paste(app)?;
    settle_before_injection(PasteShortcut::CtrlV, false);

    match plan {
        ScheduledPastePlan::Text(_) | ScheduledPastePlan::Image(_) | ScheduledPastePlan::Files(_) => {
            inject_paste_with_shortcut(PasteShortcut::CtrlV);
        }
        ScheduledPastePlan::Stash(segments) => {
            let segment_count = segments.len();
            for (index, segment) in segments.into_iter().enumerate() {
                let is_file_segment = matches!(segment, StashSegment::File(_));
                let result = match segment {
                    StashSegment::Text(text) => app
                        .clipboard()
                        .write_text(text.clone())
                        .map_err(|e| e.to_string())
                        .map(|_| {
                            crate::clipboard::clipboard::sync_monitor_text(&text);
                            inject_paste_with_shortcut(PasteShortcut::CtrlV);
                        }),
                    StashSegment::Image(path) => {
                        write_stored_image(app, &path).map(|_| {
                            inject_paste_with_shortcut(PasteShortcut::CtrlV);
                        })
                    }
                    StashSegment::File(paths) => {
                        for path in &paths {
                            if std::fs::metadata(path).is_err() {
                                return Err(format!("File not found: {}", path.display()));
                            }
                        }
                        write_file_list(&paths).map(|_| {
                            crate::clipboard::clipboard::sync_monitor_cache(app);
                            inject_paste_with_shortcut(PasteShortcut::CtrlV);
                        })
                    }
                };
                if let Err(e) = result {
                    return Err(format!("定时粘贴图文分段失败: {e}"));
                }
                if index + 1 < segment_count {
                    // 与 paste_stash_record 同款：文件段后的间隔放宽到
                    // 400ms，防剪切板被后续段竞态覆盖。
                    let delay = if is_file_segment { 400 } else { STASH_SEGMENT_DELAY_MS };
                    thread::sleep(Duration::from_millis(delay));
                }
            }
        }
    }

    if send_enter {
        thread::sleep(Duration::from_millis(SCHEDULED_ENTER_DELAY_MS));
        inject_scheduled_enter();
    }
    Ok(())
}

// ── 定时粘贴 payload 解析测试 ───────────────────────────────────
#[cfg(test)]
mod scheduled_payload_tests {
    use super::{parse_scheduled_payload, ScheduledPastePlan, StashSegment};
    use crate::db::{SCHEDULE_KIND_STASH, SCHEDULE_KIND_TEXT};
    use tauri::Manager;

    /// stash 快照按 record_id 读库解析（图文分段与 paste_stash_record
    /// 同构）：占位符 \u{FFFC} 拆出 文本-图片-文本 三段。
    #[test]
    fn stash_payload_resolves_segments_from_db_record() {
        let app = tauri::test::mock_app();
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_records (
                 id TEXT PRIMARY KEY,
                 content TEXT NOT NULL,
                 attachments TEXT NOT NULL DEFAULT '[]'
             );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO clipboard_records (id, content, attachments)
             VALUES ('rec-1', '文字一\u{FFFC}文字二', '[\"img-1.png\"]')",
            [],
        )
        .unwrap();
        app.manage(crate::db::DbState {
            conn: std::sync::Mutex::new(conn),
        });
        let handle = app.handle();

        let plan = parse_scheduled_payload(
            handle,
            SCHEDULE_KIND_STASH,
            r#"{"record_id":"rec-1"}"#,
        )
        .unwrap();
        match plan {
            ScheduledPastePlan::Stash(segments) => {
                assert_eq!(segments.len(), 3);
                assert!(matches!(segments[0], StashSegment::Text(_)));
                assert_eq!(
                    matches!(segments[1], StashSegment::Image(ref path) if path == "img-1.png"),
                    true
                );
                assert!(matches!(segments[2], StashSegment::Text(_)));
            }
            _ => panic!("stash 快照应解析为分段计划"),
        }
    }

    #[test]
    fn stash_payload_errors_when_record_deleted() {
        let app = tauri::test::mock_app();
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_records (
                 id TEXT PRIMARY KEY,
                 content TEXT NOT NULL,
                 attachments TEXT NOT NULL DEFAULT '[]'
             );",
        )
        .unwrap();
        app.manage(crate::db::DbState {
            conn: std::sync::Mutex::new(conn),
        });
        let error = parse_scheduled_payload(
            app.handle(),
            SCHEDULE_KIND_STASH,
            r#"{"record_id":"ghost"}"#,
        )
        .unwrap_err();
        assert!(error.contains("原图文记录已删除"));
    }

    #[test]
    fn text_payload_snapshots_verbatim() {
        let app = tauri::test::mock_app();
        let plan = parse_scheduled_payload(
            app.handle(),
            SCHEDULE_KIND_TEXT,
            r#"{"text":"hello 定时"}"#,
        )
        .unwrap();
        match plan {
            ScheduledPastePlan::Text(text) => assert_eq!(text, "hello 定时"),
            _ => panic!("text 快照应解析为文本计划"),
        }
    }
}
