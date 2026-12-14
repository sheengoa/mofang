// 资源库域 · 文件改名与批量移动：重命名（扩展名沿用原文件，db 托管行与
// 自动发现行双轨）、多选移动（读路径→解析→规划预检→移动→落库五阶段，
// 全程可回滚）、工程素材档案跟随。
// 自 db/resource.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 db::resource 模块头。
use super::*;

pub(crate) const RESOURCE_RENAME_MAX_LEN: usize = 120;

/// 校验重命名输入并返回文件名主干（不含扩展名）。
/// 扩展名始终沿用原文件：用户输入带不带原扩展名都可以，但不允许借改名更换扩展名。
pub(crate) fn validate_resource_rename_stem(
    new_name: &str,
    old_path: &Path,
) -> Result<String, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err(user_error(codes::RESOURCE_NAME_INVALID, "文件名不能为空"));
    }
    let trimmed_chars: Vec<char> = trimmed.chars().collect();
    let stem = match old_path.extension().and_then(OsStr::to_str) {
        Some(extension) => {
            let suffix: Vec<char> = format!(".{}", extension.to_lowercase()).chars().collect();
            let has_suffix = trimmed_chars.len() > suffix.len()
                && trimmed_chars[trimmed_chars.len() - suffix.len()..]
                    .iter()
                    .collect::<String>()
                    .to_lowercase()
                    == suffix.iter().collect::<String>();
            if has_suffix {
                trimmed_chars[..trimmed_chars.len() - suffix.len()]
                    .iter()
                    .collect::<String>()
            } else {
                trimmed.to_string()
            }
        }
        None => trimmed.to_string(),
    };
    let stem = stem.trim_end_matches(['.', ' ']).trim();
    if stem.is_empty() {
        return Err(user_error(codes::RESOURCE_NAME_INVALID, "文件名不能为空"));
    }
    if stem.chars().count() > RESOURCE_RENAME_MAX_LEN {
        return Err(user_error(
            codes::RESOURCE_NAME_INVALID,
            &format!("文件名不能超过 {RESOURCE_RENAME_MAX_LEN} 字"),
        ));
    }
    // 字符数校验拦不住多字节字符的超限（120 个汉字 360 字节 > 255 字节），
    // 按最终文件名 {stem}.{extension} 的实际字节数兜底，给出可读错误而非 os error 36。
    let extension_bytes = old_path
        .extension()
        .and_then(OsStr::to_str)
        .map(|extension| extension.len() + 1)
        .unwrap_or(0);
    if stem.len() + extension_bytes > RESOURCE_FILE_NAME_MAX_BYTES {
        return Err(user_error(
            codes::RESOURCE_NAME_INVALID,
            "文件名过长（文件系统按字节限制，请减少多字节字符）",
        ));
    }
    if stem.starts_with('.') {
        return Err(user_error(
            codes::RESOURCE_NAME_INVALID,
            "文件名不能以点号开头",
        ));
    }
    // 同步沿用 Windows 的非法字符约束，避免资源库目录在双平台间同步时出错。
    if stem.contains(['/', '\\', '<', '>', ':', '"', '|', '?', '*']) {
        return Err(user_error(
            codes::RESOURCE_NAME_INVALID,
            "文件名包含非法字符",
        ));
    }
    if crate::db::is_windows_reserved_stem(stem) {
        return Err(user_error(
            codes::RESOURCE_NAME_INVALID,
            "该文件名是系统保留名称",
        ));
    }
    Ok(stem.to_string())
}

#[tauri::command]
pub async fn rename_resource_file(
    app: AppHandle,
    id: String,
    new_name: String,
) -> Result<serde_json::Value, String> {
    blocking_io(move || rename_resource_file_inner(&app, id, new_name)).await
}

pub(crate) fn rename_resource_file_inner<R: Runtime>(
    app: &AppHandle<R>,
    id: String,
    new_name: String,
) -> Result<serde_json::Value, String> {
    // 路径解析与数据库访问各自加连接锁，必须串行执行避免重入死锁（同 set_resource_note_inner）。
    let record = {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT type, content, resource_path FROM clipboard_records WHERE id = ?1",
            params![&id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?
    };
    // 图片/文件的标题即文件名；资源库文本记录（新建窗口写入的 .txt/.md）也有对应
    // 文件，同样可改名（只改文件名，正文不变）；无文件的纯文本标题来自正文，不支
    // 持重命名。自动发现的文件一律视为文件记录。
    let (old_path, content, db_backed) = match record {
        Some((record_type, content, resource_path)) => {
            if record_type != "image" && record_type != "file" && resource_path.is_empty() {
                return Err("文本内容的标题来自正文，不支持重命名".to_string());
            }
            if resource_path.is_empty() {
                return Err("该内容没有对应文件，无法重命名".to_string());
            }
            let path = resolve_resource_file_path(app, &resource_path)?;
            (path, content, true)
        }
        None => {
            let path = resource_file_path_from_id(app, &id)?.ok_or("资源不存在")?;
            // 自动发现记录（无数据库行）在前端内存中的 content 即完整路径，
            // 以完整路径为基准推导改名后的 content，返回给前端刷新内存记录。
            let content = path.to_string_lossy().to_string();
            (path, content, false)
        }
    };

    let stem = validate_resource_rename_stem(&new_name, &old_path)?;
    let new_file_name = match old_path.extension().and_then(OsStr::to_str) {
        Some(extension) => format!("{stem}.{extension}"),
        None => stem,
    };
    let parent = old_path.parent().ok_or("资源文件路径无效")?;
    let new_path = parent.join(&new_file_name);
    if new_path == old_path {
        return Ok(serde_json::json!({ "id": id }));
    }
    if new_path.exists() {
        return Err(user_error_with(
            codes::RESOURCE_NAME_EXISTS,
            &new_file_name,
            &format!("已存在同名文件：{new_file_name}"),
        ));
    }

    std::fs::rename(&old_path, &new_path).map_err(|e| format!("重命名文件失败: {e}"))?;

    let new_path_text = new_path.to_string_lossy().to_string();
    // 类型为 image/file 的记录标题与粘贴都依赖 content 中的文件路径，文件名变化时同步替换；
    // 自动发现记录（无数据库行）的 content 即完整路径，同样需要新值返回给前端刷新内存记录。
    let old_file_name = old_path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let new_content = if !old_file_name.is_empty() {
        if content == old_file_name {
            new_file_name.clone()
        } else if let Some(prefix) = content
            .strip_suffix(&old_file_name)
            .filter(|prefix| prefix.ends_with('/') || prefix.ends_with('\\'))
        {
            format!("{prefix}{new_file_name}")
        } else {
            content.clone()
        }
    } else {
        content.clone()
    };
    let mut final_id = id.clone();
    if db_backed {
        let update_result = {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE clipboard_records SET content = ?1, resource_path = ?2 WHERE id = ?3",
                params![&new_content, &new_path_text, &id],
            )
            .map_err(|e| e.to_string())
        };
        if let Err(error) = update_result {
            let _ = std::fs::rename(&new_path, &old_path);
            return Err(format!("更新资源记录失败: {error}"));
        }
        // 路径列更新成功后再级联改写 id（swap_resource_file_id）：
        // 先列后 id，级联失败只留下旧 id 的普通漂移（启动纠偏与入库
        // 自愈兜底），不会出现「id 已改、路径未改」的反向错位。
        let state = app.state::<DbState>();
        let locked = state.conn.lock();
        if let Ok(conn) = locked {
            final_id = swap_resource_file_id(&conn, &id, &new_path);
        }
    }

    let root = resource_path_key(&get_resource_library_dir(app));
    // 工程素材档案跟随文件改名（相对库根精确替换；失败仅记日志）。
    if let (Some(old_rel), Some(new_rel)) = (
        old_path
            .strip_prefix(&root)
            .ok()
            .map(|p| p.to_string_lossy().to_string()),
        new_path
            .strip_prefix(&root)
            .ok()
            .map(|p| p.to_string_lossy().to_string()),
    ) {
        if let Err(error) = sync_project_asset_renamed(app, &old_rel, &new_rel) {
            log::warn!("工程素材路径同步失败（改名）：{error}");
        }
    }
    let relative_path = new_path
        .strip_prefix(&root)
        .ok()
        .map(|relative| relative.to_string_lossy().to_string());
    let _ = app.emit("resource-groups-changed", ());
    // id 已随路径级联改写（含 db 托管行），返回生效 id 供前端同步内存
    // 记录（useResourceDetailNoteRename 按响应 id 整条修补）。
    let result_id = if db_backed {
        final_id
    } else {
        resource_file_id(&new_path)
    };
    Ok(serde_json::json!({
        "id": result_id,
        "resource_path": new_path_text,
        "resource_relative_path": relative_path,
        "content": new_content,
        "name": new_file_name,
    }))
}

#[tauri::command]
pub async fn move_resource_records(
    app: AppHandle,
    ids: Vec<String>,
    target_folder: String,
) -> Result<Vec<serde_json::Value>, String> {
    blocking_io(move || move_resource_records_inner(&app, ids, target_folder)).await
}

pub(crate) fn move_resource_records_inner<R: Runtime>(
    app: &AppHandle<R>,
    ids: Vec<String>,
    target_folder: String,
) -> Result<Vec<serde_json::Value>, String> {
    let target_folder = normalize_resource_folder_path(Some(&target_folder))?;
    let target_group = target_folder.split('/').next().unwrap_or("").to_string();

    // 第一阶段：一次性读出待移动记录的存储路径（连接锁内不做文件 IO 与嵌套加锁）。
    let rows: Vec<(String, Option<String>)> = {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let mut entries = Vec::with_capacity(ids.len());
        for id in &ids {
            let row = conn
                .query_row(
                    "SELECT resource_path FROM clipboard_records WHERE id = ?1",
                    params![id],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            entries.push((id.clone(), row.filter(|path| !path.is_empty())));
        }
        entries
    };

    // 第二阶段：解析真实文件路径；数据库托管记录同时保留原存储路径文本供 content 比对。
    let mut entries: Vec<(String, PathBuf, bool, Option<String>)> = Vec::with_capacity(rows.len());
    for (id, stored_path) in rows {
        if let Some(path) = &stored_path {
            let resolved = resolve_resource_file_path(app, path)?;
            entries.push((id, resolved, true, Some(path.clone())));
        } else {
            let path = resource_file_path_from_id(app, &id)?.ok_or("资源不存在")?;
            entries.push((id, path, false, None));
        }
    }

    let root = resource_path_key(&get_resource_library_dir(app));
    let mut target_dir = root.clone();
    if !target_folder.is_empty() {
        for segment in target_folder.split('/') {
            target_dir.push(segment);
        }
    }
    let target_depth = if target_folder.is_empty() {
        0
    } else {
        target_folder.split('/').count()
    };

    // 第三阶段：规划目标路径并预检冲突（磁盘已有同名文件，或选中内容之间同名）。
    let mut seen_targets = HashSet::new();
    let mut planned = Vec::with_capacity(entries.len());
    for (id, old_path, db_backed, stored_path) in &entries {
        let old_dir_depth = old_path
            .parent()
            .and_then(|parent| parent.strip_prefix(&root).ok())
            .map(|relative| relative.components().count())
            .unwrap_or(0);
        let file_name = old_path
            .file_name()
            .ok_or_else(|| "资源文件路径无效".to_string())?
            .to_os_string();
        let new_path = target_dir.join(&file_name);
        let unchanged = old_path.parent() == Some(target_dir.as_path());
        if !unchanged && !seen_targets.insert(resource_path_key(&new_path)) {
            // 契约前缀同上：前端据此把重名识别为可行动错误而非「请重试」。
            let clashing = file_name.to_string_lossy().to_string();
            return Err(user_error_with(
                codes::RESOURCE_NAME_EXISTS,
                &clashing,
                &format!("已存在同名文件：{}", clashing),
            ));
        }
        planned.push((
            id.clone(),
            old_path.clone(),
            new_path,
            old_dir_depth,
            *db_backed,
            stored_path.clone(),
            unchanged,
        ));
    }
    for (_, _, new_path, _, _, _, unchanged) in &planned {
        if *unchanged {
            continue;
        }
        if new_path.exists() {
            // 契约前缀同上：前端据此把重名识别为可行动错误而非「请重试」。
            let clashing = new_path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            return Err(user_error_with(
                codes::RESOURCE_NAME_EXISTS,
                &clashing,
                &format!("已存在同名文件：{}", clashing),
            ));
        }
    }

    // 第四阶段：移动文件，失败时回滚已移动部分；markdown 附件链接按层级重写。
    let mut moved: Vec<(PathBuf, PathBuf, Option<String>)> = Vec::new();
    for (_, old_path, new_path, old_depth, _, _, unchanged) in &planned {
        if *unchanged {
            continue;
        }
        let original_content = if old_path
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        {
            match std::fs::read_to_string(old_path) {
                Ok(content) => Some(content),
                Err(error) => {
                    rollback_moved_resource_files(&moved);
                    return Err(format!("读取资源文件失败: {error}"));
                }
            }
        } else {
            None
        };
        if let Some(parent) = new_path.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                rollback_moved_resource_files(&moved);
                return Err(format!("创建资源目录失败: {error}"));
            }
        }
        if let Err(error) = std::fs::rename(old_path, new_path) {
            rollback_moved_resource_files(&moved);
            return Err(format!("移动资源文件失败: {error}"));
        }
        moved.push((old_path.clone(), new_path.clone(), original_content.clone()));
        if let Some(content) = original_content {
            let updated =
                rewrite_resource_markdown_links_for_depth(content.as_str(), *old_depth, target_depth);
            if updated != content {
                if let Err(error) = std::fs::write(new_path, updated) {
                    rollback_moved_resource_files(&moved);
                    return Err(format!("更新资源图片路径失败: {error}"));
                }
            }
        }
    }

    // 第五阶段：同步数据库路径、分组与路径型 content，失败时回滚文件移动。
    // id 随路径级联改写，生效 id 记入 new_id_by_id 供响应整条修补。
    let mut new_content_by_id: HashMap<String, String> = HashMap::new();
    let mut new_id_by_id: HashMap<String, String> = HashMap::new();
    let db_updates: Vec<(String, String, String, String)> = {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let mut updates = Vec::new();
        for (id, old_path, new_path, _, db_backed, stored_path, _) in &planned {
            if !db_backed {
                continue;
            }
            let row_content: String = conn
                .query_row(
                    "SELECT content FROM clipboard_records WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?;
            let old_path_text = old_path.to_string_lossy().to_string();
            let new_path_text = new_path.to_string_lossy().to_string();
            let stored_old_text = stored_path.clone().unwrap_or_default();
            // 自动发现/补充入库记录的 content 即完整路径，移动后同步替换。
            let new_content = if row_content == old_path_text || row_content == stored_old_text {
                new_path_text.clone()
            } else {
                row_content
            };
            new_content_by_id.insert(id.clone(), new_content.clone());
            updates.push((id.clone(), new_path_text, new_content, target_group.clone()));
        }
        updates
    };
    if !db_updates.is_empty() {
        let update_result: Result<(), String> = {
            let state = app.state::<DbState>();
            let mut conn = state.conn.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            for (id, path, content, group) in &db_updates {
                tx.execute(
                    "UPDATE clipboard_records SET resource_path = ?1, content = ?2, group_name = ?3 WHERE id = ?4",
                    params![path, content, group, id],
                )
                .map_err(|e| e.to_string())?;
                let effective_id = swap_resource_file_id(&tx, id, Path::new(path));
                new_id_by_id.insert(id.clone(), effective_id);
            }
            tx.commit().map_err(|e| e.to_string())
        };
        if let Err(error) = update_result {
            rollback_moved_resource_files(&moved);
            return Err(format!("更新资源记录失败: {error}"));
        }
    }

    let mut results = Vec::with_capacity(planned.len());
    for (id, _, new_path, _, db_backed, _, _) in &planned {
        let relative_path = new_path
            .strip_prefix(&root)
            .ok()
            .map(|relative| relative.to_string_lossy().to_string());
        // 自动发现记录的 content 即文件完整路径；入库记录以数据库同步结果为准。
        let content = if *db_backed {
            new_content_by_id.get(id).cloned().unwrap_or_default()
        } else {
            new_path.to_string_lossy().to_string()
        };
        results.push(serde_json::json!({
            "id": if *db_backed {
                new_id_by_id.get(id).cloned().unwrap_or_else(|| id.clone())
            } else {
                resource_file_id(new_path)
            },
            "resource_path": new_path.to_string_lossy().to_string(),
            "resource_relative_path": relative_path,
            "content": content,
            "group_name": target_group.clone(),
            "resource_folder": target_folder.clone(),
        }));
    }

    // 工程素材档案跟随文件移动（含自动发现记录：文件动了档案就要跟；
    // 失败仅记日志，不阻断资源操作）。
    for (old_moved, new_moved, _) in &moved {
        if let (Some(old_rel), Some(new_rel)) = (
            old_moved
                .strip_prefix(&root)
                .ok()
                .map(|p| p.to_string_lossy().to_string()),
            new_moved
                .strip_prefix(&root)
                .ok()
                .map(|p| p.to_string_lossy().to_string()),
        ) {
            if let Err(error) = sync_project_asset_renamed(app, &old_rel, &new_rel) {
                log::warn!("工程素材路径同步失败（移动）：{error}");
            }
        }
    }

    if !moved.is_empty() {
        let _ = app.emit("resource-groups-changed", ());
    }
    Ok(results)
}
