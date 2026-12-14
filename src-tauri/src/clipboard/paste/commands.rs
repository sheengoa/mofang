// 粘贴域 · 命令面：文本（普通/终端/文本文件）、图文暂存记录（分段注入
// 循环）、文件列表（单/多/文件+文本串行两贴）。图像命令在 image.rs。
// 自单文件 paste.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 clipboard::paste 模块头。
use super::*;

// ── Tauri commands ──────────────────────────────────────────────

#[tauri::command]
pub fn paste_text(app: AppHandle, text: String) -> Result<(), String> {
    log::info!("[paste] paste_text called — CtrlV (普通粘贴)");
    if PASTING.swap(true, Ordering::SeqCst) {
        log::warn!("[paste] PASTING flag already true, skipping");
        return Ok(());
    }

    if let Err(e) = app.clipboard().write_text(text.clone()) {
        PASTING.store(false, Ordering::SeqCst);
        return Err(e.to_string());
    }

    crate::clipboard::clipboard::sync_monitor_text(&text);

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;
        paste_with_defocus(&handle, PasteShortcut::CtrlV).ok();
    });

    Ok(())
}

#[tauri::command]
pub fn paste_text_terminal(app: AppHandle, text: String) -> Result<(), String> {
    log::info!("[paste] paste_text_terminal called — CtrlShiftV (终端粘贴)");
    if PASTING.swap(true, Ordering::SeqCst) {
        log::warn!("[paste] PASTING flag already true, skipping");
        return Ok(());
    }

    if let Err(e) = app.clipboard().write_text(text.clone()) {
        PASTING.store(false, Ordering::SeqCst);
        return Err(e.to_string());
    }

    crate::clipboard::clipboard::sync_monitor_text(&text);

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;
        paste_with_defocus(&handle, PasteShortcut::CtrlShiftV).ok();
    });

    Ok(())
}

/// 文件承载的文本资源粘贴：读取资源库内文本文件的内容后按文本写入剪切板，
/// 使「以文件方式存储的内容」再次使用时粘贴出来的仍是内容本身而非文件。
/// 读取失败（路径无效、超过 10 MB、非 UTF-8）返回错误，由前端回退为文件粘贴。
#[tauri::command]
pub async fn paste_text_file(app: AppHandle, path: String, terminal: Option<bool>) -> Result<(), String> {
    blocking_io(move || paste_text_file_blocking(app, path, terminal)).await
}

/// paste_text_file 的同步实现：命令壳经 blocking_io 卸载到阻塞线程池后调用（守卫规则 32）。
pub(crate) fn paste_text_file_blocking(app: AppHandle, path: String, terminal: Option<bool>) -> Result<(), String> {
    let text = crate::db::read_text_file_content_inner(&app, &path)?;
    let shortcut = if terminal.unwrap_or(false) {
        log::info!("[paste] paste_text_file called — CtrlShiftV (文本文件终端粘贴)");
        PasteShortcut::CtrlShiftV
    } else {
        log::info!("[paste] paste_text_file called — CtrlV (文本文件粘贴)");
        PasteShortcut::CtrlV
    };
    if PASTING.swap(true, Ordering::SeqCst) {
        log::warn!("[paste] PASTING flag already true, skipping");
        return Ok(());
    }

    if let Err(e) = app.clipboard().write_text(text.clone()) {
        PASTING.store(false, Ordering::SeqCst);
        return Err(e.to_string());
    }

    crate::clipboard::clipboard::sync_monitor_text(&text);

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;
        paste_with_defocus(&handle, shortcut).ok();
    });

    Ok(())
}

#[tauri::command]
pub async fn paste_stash_record(app: AppHandle, id: String, terminal: bool) -> Result<(), String> {
    let (content, attachments, storage_mode, resource_path, record_type) = {
        let state = app.state::<crate::db::DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT content, attachments, COALESCE(storage_mode, ''), COALESCE(resource_path, ''),
                    COALESCE(type, 'text') FROM clipboard_records WHERE id = ?1",
            rusqlite::params![id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .map_err(|e| e.to_string())?
    };
    // 文件承载文本记录（详情编辑/启动归一后 content=文件路径）：token
    // 解析不适用——文件是唯一事实来源，读正文按引用格式出段，粘贴永远
    // 拿到最新内容；附件清单不参与，胶囊在编辑中删除后不再粘贴。
    // 剪切板模式与旧资源记录（content 仍为 token 形态）走原 token 解析。
    let segments = if record_type == "file"
        && storage_mode == "resource"
        && !resource_path.is_empty()
        && crate::media::media_kind::is_text_extension(std::path::Path::new(&resource_path))
        && std::path::Path::new(&resource_path).is_file()
    {
        let markdown = std::fs::read_to_string(&resource_path)
            .map_err(|e| format!("读取资源文件失败: {e}"))?;
        let base_dir = std::path::Path::new(&resource_path)
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        parse_resource_markdown_segments(&markdown, &base_dir)
    } else {
        let attachments =
            serde_json::from_str::<Vec<String>>(&attachments).map_err(|e| e.to_string())?;
        let (images, videos, files) = split_stash_attachments(&content, &attachments);
        parse_stash_segments(&content, &images, &videos, &files)?
    };

    if PASTING.swap(true, Ordering::SeqCst) {
        return Err("已有粘贴任务正在进行".to_string());
    }
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let _guard = PasteGuard;
        if let Some(radial) = handle.get_webview_window("radial-menu") {
            let _ = radial.hide();
        }
        if let Some(window) = handle.get_webview_window("main") {
            if !window.is_always_on_top().unwrap_or(false) {
                let _ = window.hide();
            }
        }
        thread::sleep(Duration::from_millis(200));

        let segment_count = segments.len();
        for (index, segment) in segments.into_iter().enumerate() {
            let is_file_segment = matches!(segment, StashSegment::File(_));
            let result = match segment {
                StashSegment::Text(text) => handle
                    .clipboard()
                    .write_text(text.clone())
                    .map_err(|e| e.to_string())
                    .map(|_| {
                        crate::clipboard::clipboard::sync_monitor_text(&text);
                        inject_paste_with_shortcut(if terminal {
                            PasteShortcut::CtrlShiftV
                        } else {
                            PasteShortcut::CtrlV
                        });
                    }),
                StashSegment::Image(path) => write_stored_image(&handle, &path).map(|_| {
                    inject_paste_with_shortcut(PasteShortcut::CtrlV);
                }),
                StashSegment::File(paths) => {
                    for path in &paths {
                        if std::fs::metadata(path).is_err() {
                            return Err(format!("File not found: {}", path.display()));
                        }
                    }
                    write_file_list(&paths).map(|_| {
                        crate::clipboard::clipboard::sync_monitor_cache(&handle);
                        inject_paste_with_shortcut(PasteShortcut::CtrlV);
                    })
                }
            };
            if let Err(e) = result {
                log::error!("paste_stash_record: {e}");
                return Err(e);
            }
            if index + 1 < segment_count {
                // 文件列表粘贴后的间隔放宽：目标应用从收到 Ctrl+V 到取走
                // 剪切板数据是异步的（见 paste_files_then_text 的 400ms 注
                // 释），文件段尚未被取走就覆盖剪切板会竞态掉文件。
                let delay = if is_file_segment { 400 } else { STASH_SEGMENT_DELAY_MS };
                thread::sleep(Duration::from_millis(delay));
            }
        }
        Ok(())
    })
    .await
    .map_err(|error| format!("图文粘贴任务失败: {error}"))?
}

#[tauri::command]
pub fn paste_file(app: AppHandle, path: String) -> Result<(), String> {
    paste_files(app, vec![path])
}

/// 把多个文件作为文件列表写入剪切板后模拟 Ctrl+V，用于整组粘贴等批量场景。
#[tauri::command]
pub fn paste_files(app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    log::info!("[paste] paste_files called — {} file(s) (普通粘贴)", paths.len());
    if paths.is_empty() {
        return Err("没有可粘贴的文件".to_string());
    }
    if PASTING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    let mut resolved = Vec::with_capacity(paths.len());
    for path in &paths {
        if std::fs::metadata(path).is_err() {
            log::error!("paste_files: file not found: {path}");
            PASTING.store(false, Ordering::SeqCst);
            return Err(format!("File not found: {path}"));
        }
        resolved.push(
            std::fs::canonicalize(path).unwrap_or_else(|_| std::path::PathBuf::from(path)),
        );
    }
    if let Err(e) = write_file_list(&resolved) {
        log::error!("paste_files: {e}");
        PASTING.store(false, Ordering::SeqCst);
        return Err(e);
    }

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;

        crate::clipboard::clipboard::sync_monitor_cache(&handle);
        paste_with_defocus(&handle, PasteShortcut::CtrlV).ok();
    });

    Ok(())
}

/// 混合批量粘贴（径向菜单多选）：文件与文本混选时任何目标应用都只会
/// 认领剪切板中的一种格式——双格式一次贴在文本框里文件消失、在聊天
/// 窗口里文本消失，用户实测「贴不出去」。改为串行两贴：先把整个文件
/// 列表作为一次文件粘贴落地（不认文件的目标应用自然忽略），再把合并
/// 文本作为一次文本粘贴落地。两次注入在同一后台线程内串行，共享同一
/// 个 PasteGuard，保证第二次不会被 PASTING 早退吞掉。text 为空时等价
/// paste_files。
#[tauri::command]
pub fn paste_files_then_text(
    app: AppHandle,
    paths: Vec<String>,
    text: String,
) -> Result<(), String> {
    log::info!(
        "[paste] paste_files_then_text called — {} file(s) + {} chars (普通粘贴)",
        paths.len(),
        text.chars().count()
    );
    if paths.is_empty() {
        return Err("没有可粘贴的文件".to_string());
    }
    if PASTING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    let mut resolved = Vec::with_capacity(paths.len());
    for path in &paths {
        if std::fs::metadata(path).is_err() {
            log::error!("paste_files_then_text: file not found: {path}");
            PASTING.store(false, Ordering::SeqCst);
            return Err(format!("File not found: {path}"));
        }
        resolved.push(
            std::fs::canonicalize(path).unwrap_or_else(|_| std::path::PathBuf::from(path)),
        );
    }
    if let Err(e) = write_file_list(&resolved) {
        log::error!("paste_files_then_text: {e}");
        PASTING.store(false, Ordering::SeqCst);
        return Err(e);
    }

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;

        crate::clipboard::clipboard::sync_monitor_cache(&handle);
        paste_with_defocus(&handle, PasteShortcut::CtrlV).ok();

        if text.is_empty() {
            return;
        }
        // 等首次注入被目标应用消化完再替换剪切板：目标从收到 Ctrl+V 到
        // 取走剪切板数据是异步的（X11 selection 协议尤甚，需若干轮事件
        // 往返），立刻写文本会竞态掉文件列表，目标贴出的是文本而非文件。
        // 400ms 覆盖本地文件的粘贴消化，用户感知为两段内容先后落地。
        thread::sleep(Duration::from_millis(400));
        if let Err(e) = handle.clipboard().write_text(text.clone()) {
            log::error!("paste_files_then_text: 写入文本剪切板失败: {e}");
            return;
        }
        crate::clipboard::clipboard::sync_monitor_text(&text);
        log::info!("[paste] paste_files_then_text: 文件粘贴已注入，继续注入合并文本");
        paste_with_defocus(&handle, PasteShortcut::CtrlV).ok();
    });

    Ok(())
}
