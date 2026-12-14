// 采集域 · 暂存记录：附件图片落库与回滚（stash-images 目录 + 位图缓存）、
// 图片来源解析（data:URI / file:// / 路径 / 裸 base64）、占位符配对校验、
// 保存命令（数据库/资源双模式与资源化写出、旧附件清理、事件广播）。
// 自单文件 clipboard.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与
// 行为不变，共享助手经 use super::* 继承 clipboard::clipboard 模块头。
use super::*;

fn write_stash_images<R: Runtime>(
    app: &AppHandle<R>,
    images: &[String],
    reusable_paths: &HashSet<String>,
) -> Result<(Vec<String>, Vec<String>), String> {
    let relative_dir = "stash-images";
    let storage_dir = crate::db::get_storage_dir(app);
    let target_dir = storage_dir.join(relative_dir);
    std::fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;

    let mut paths = Vec::with_capacity(images.len());
    let mut created_paths = Vec::new();
    for image_data in images {
        if reusable_paths.contains(image_data) {
            let existing_path = crate::db::resolve_storage_path(app, image_data)?;
            if !existing_path.is_file() {
                remove_stash_images(app, &created_paths);
                return Err("原暂存图片文件已不存在".to_string());
            }
            paths.push(image_data.clone());
            continue;
        }
        let result = (|| -> Result<String, String> {
            let bytes = read_image_source(app, image_data)?;
            let image =
                image::load_from_memory(&bytes).map_err(|e| format!("图片格式无效: {e}"))?;
            let width = image.width();
            let height = image.height();
            let rgba = image.to_rgba8().into_raw();
            let filename = format!("{}.png", uuid::Uuid::new_v4());
            let relative_path = format!("{relative_dir}/{filename}");
            image
                .save_with_format(target_dir.join(&filename), image::ImageFormat::Png)
                .map_err(|e| format!("图片保存失败: {e}"))?;
            crate::clipboard::paste::cache_image(relative_path.clone(), rgba, width, height);
            Ok(relative_path)
        })();
        match result {
            Ok(path) => {
                created_paths.push(path.clone());
                paths.push(path);
            }
            Err(e) => {
                remove_stash_images(app, &created_paths);
                return Err(e);
            }
        }
    }
    Ok((paths, created_paths))
}

fn remove_stash_images<R: Runtime>(app: &AppHandle<R>, paths: &[String]) {
    crate::clipboard::paste::remove_cached_images(paths);
    for path in paths {
        if let Some(path) = crate::db::resolve_managed_storage_path(app, path) {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub(crate) fn read_image_source<R: Runtime>(app: &AppHandle<R>, value: &str) -> Result<Vec<u8>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("图片数据为空".to_string());
    }

    if value.starts_with("data:") {
        let encoded = value
            .split_once(',')
            .map(|(_, data)| data)
            .ok_or_else(|| "图片数据无效".to_string())?;
        return base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|e| format!("图片数据无效: {e}"));
    }

    let path = if value.starts_with("file://") {
        parse_file_uri(value)
            .map(PathBuf::from)
            .ok_or_else(|| "图片路径无效".to_string())?
    } else {
        PathBuf::from(value)
    };
    let path = if path.is_absolute() {
        path
    } else {
        crate::db::resolve_storage_path(app, value)?
    };
    if path.is_file() {
        return std::fs::read(&path).map_err(|e| format!("读取图片失败: {e}"));
    }

    base64::engine::general_purpose::STANDARD
        .decode(value)
        .map_err(|e| format!("图片数据无效: {e}"))
}

fn validate_stash_content(
    content: &str,
    image_count: usize,
    video_count: usize,
    file_count: usize,
) -> Result<(), String> {
    let object_count = content
        .chars()
        .filter(|character| *character == crate::clipboard::paste::STASH_IMAGE_PLACEHOLDER)
        .count();
    if object_count > 0 {
        if object_count != image_count {
            return Err(format!(
                "图片位置数量为 {object_count}，附件数量为 {image_count}"
            ));
        }
    } else {
        let mut remaining = content;
        for index in 1..=image_count {
            let token = format!("[Image #{index}]");
            let position = remaining
                .find(&token)
                .ok_or_else(|| format!("缺少图片占位符 {token}"))?;
            remaining = &remaining[position + token.len()..];
        }
    }

    // 视频占位符独立有序配对（三类 token 文本不重叠，全文扫描互不干扰），
    // 顺序即 attachments 中图片、视频之后的视频顺序。
    let mut remaining = content;
    for index in 1..=video_count {
        let token = format!("[Video #{index}]");
        let position = remaining
            .find(&token)
            .ok_or_else(|| format!("缺少视频占位符 {token}"))?;
        remaining = &remaining[position + token.len()..];
    }

    // 文件占位符与图片/视频独立有序配对（token 文本不重叠，全文扫描互
    // 不干扰），顺序即 attachments 中图片、视频之后的文件顺序。
    let mut remaining = content;
    for index in 1..=file_count {
        let token = format!("[File #{index}]");
        let position = remaining
            .find(&token)
            .ok_or_else(|| format!("缺少文件占位符 {token}"))?;
        remaining = &remaining[position + token.len()..];
    }
    Ok(())
}

/// 保存前校验：图片、视频与文件都必须由正文占位符承载——占位符本身就是
/// 正文，纯附件记录的正文不会为空；配对走 validate_stash_content。
fn validate_stash_save(
    content: &str,
    image_count: usize,
    video_count: usize,
    file_count: usize,
) -> Result<(), String> {
    if content.is_empty() {
        return Err("内容不能为空".to_string());
    }
    validate_stash_content(content, image_count, video_count, file_count)
}

pub(crate) fn stash_content_for_display(content: &str) -> String {
    let mut image_index = 0;
    content
        .chars()
        .map(|character| {
            if character == crate::clipboard::paste::STASH_IMAGE_PLACEHOLDER {
                image_index += 1;
                format!("[Image #{image_index}]")
            } else {
                character.to_string()
            }
        })
        .collect()
}

#[tauri::command]
pub async fn save_stash_record(
    app: AppHandle,
    id: Option<String>,
    content: String,
    images: Vec<String>,
    videos: Option<Vec<String>>,
    files: Option<Vec<String>>,
    storage_mode: Option<String>,
    group_name: Option<String>,
    resource_name: Option<String>,
) -> Result<serde_json::Value, String> {
    blocking_io(move || save_stash_record_inner(
        &app,
        id,
        content,
        images,
        videos,
        files,
        storage_mode,
        group_name,
        resource_name,
    )).await
}

/// 新建窗口编辑器粘贴文件：读剪贴板文件路径列表（资源管理器复制
/// 文件 = Windows CF_HDROP / Linux text/uri-list，与剪贴板监控采集
/// 同源复用 clipboard_file_list）。剪贴板没有文件格式或读取失败返回
/// 空列表——前端据此退化到文本粘贴语义，不用错误打断粘贴。
#[tauri::command]
pub async fn read_clipboard_file_paths() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(|| Ok(clipboard_file_list().unwrap_or_default()))
        .await
        .map_err(|e| format!("读取剪切板文件列表任务失败: {e}"))?
}

/// 新建窗口文件附件归一化：滤空、批内去重，逐个校验存在——提前
/// 拦截，避免正文记录写完后才因文件问题失败造成重试时的重复保存。
fn normalize_stash_files(files: Option<Vec<String>>) -> Result<Vec<String>, String> {
    let mut paths: Vec<String> = Vec::new();
    for value in files.unwrap_or_default() {
        let trimmed = value.trim().to_string();
        if trimmed.is_empty() || paths.contains(&trimmed) {
            continue;
        }
        paths.push(trimmed);
    }
    for path in &paths {
        if !Path::new(path).is_file() {
            return Err(format!("文件不存在或不是有效文件: {path}"));
        }
    }
    Ok(paths)
}

pub(crate) fn save_stash_record_inner<R: Runtime>(
    app: &AppHandle<R>,
    id: Option<String>,
    content: String,
    images: Vec<String>,
    videos: Option<Vec<String>>,
    files: Option<Vec<String>>,
    storage_mode: Option<String>,
    group_name: Option<String>,
    resource_name: Option<String>,
) -> Result<serde_json::Value, String> {
    let content = content.trim().to_string();
    let video_paths = normalize_stash_files(videos)?;
    let file_paths = normalize_stash_files(files)?;
    validate_stash_save(&content, images.len(), video_paths.len(), file_paths.len())?;

    let record_type = classify_text_record(&content);
    let record_id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let now = now_rfc3339();
    let sort_order = now_ms();
    let existing = {
        let state = app.state::<crate::db::DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT group_name, attachments, storage_mode, resource_path FROM clipboard_records WHERE id = ?1",
            rusqlite::params![&record_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?
    };
    let current_storage_mode = existing
        .as_ref()
        .map(|(_, _, mode, _)| mode.as_str())
        .unwrap_or(crate::db::DATABASE_STORAGE_MODE);
    let updated = existing.is_some();
    let current_is_resource = existing
        .as_ref()
        .is_some_and(|(_, _, mode, _)| crate::db::is_resource_record(mode));
    let target_storage_mode = match storage_mode.as_deref() {
        Some(crate::db::DATABASE_STORAGE_MODE) => crate::db::DATABASE_STORAGE_MODE,
        Some(crate::db::RESOURCE_STORAGE_MODE) => crate::db::RESOURCE_STORAGE_MODE,
        Some(_) => return Err("保存位置无效".to_string()),
        None if current_storage_mode == crate::db::RESOURCE_STORAGE_MODE => {
            crate::db::RESOURCE_STORAGE_MODE
        }
        None => crate::db::DATABASE_STORAGE_MODE,
    };
    let old_paths = if let Some((_, attachments, _, _)) = &existing {
        serde_json::from_str::<Vec<String>>(attachments).unwrap_or_default()
    } else {
        Vec::new()
    };
    let old_resource_path = existing
        .as_ref()
        .map(|(_, _, _, path)| path.clone())
        .unwrap_or_default();
    let target_group_name = if target_storage_mode == crate::db::RESOURCE_STORAGE_MODE {
        // 前端分组选择器传完整分组路径（如「分镜提词/seedance」），
        // 按多级目录路径校验；编辑已有资源时的默认值同样取完整路径，
        // 避免把子分组内容挪回顶层分组。
        let default_group = if current_is_resource {
            crate::db::resource_folder_for_path(
                &crate::db::get_resource_library_dir(app),
                &old_resource_path,
            )
            .unwrap_or_default()
        } else {
            String::new()
        };
        crate::db::normalize_resource_folder_path(
            group_name.as_deref().or(Some(default_group.as_str())),
        )?
    } else {
        String::new()
    };
    let reusable_paths = if updated
        && current_storage_mode == crate::db::DATABASE_STORAGE_MODE
        && !current_is_resource
    {
        old_paths.iter().cloned().collect::<HashSet<_>>()
    } else {
        HashSet::new()
    };
    let (new_paths, created_stash_paths, new_resource_path, new_resource_paths) =
        if target_storage_mode == crate::db::RESOURCE_STORAGE_MODE {
            let custom_name = resource_name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                // 编辑既有资源且名称留空：沿用旧文件主干名——「名称可选」
                // 的语义是保持现状，而不是按新内容重新自动命名（那会换掉
                // 文件名并把用户已命名的旧文件删掉）。主干经既有校验链，
                // 同分组下命中旧路径走覆盖豁免原地重写，文件名不动。
                .or_else(|| {
                    if !(updated && !old_resource_path.is_empty()) {
                        return None;
                    }
                    let stem = Path::new(old_resource_path.as_str()).file_stem()?;
                    stem.to_str().filter(|stem| !stem.is_empty())
                });
            let result = write_resource_record(
                app,
                &record_id,
                &content,
                &images,
                &video_paths,
                &file_paths,
                &target_group_name,
                custom_name,
                &old_resource_path,
            )?;
            (
                result.attachment_paths.clone(),
                Vec::new(),
                result.resource_path,
                result.attachment_paths,
            )
        } else {
            let (mut paths, created_paths) = write_stash_images(app, &images, &reusable_paths)?;
            // 视频与文件引用原路径依次追加在图片之后（attachments 约定：
            // 图片在前、视频居中、文件在后，消费端按正文图片/视频占位数
            // 拆分）；引用不落盘、无需回滚。
            paths.extend(video_paths.iter().cloned());
            paths.extend(file_paths.iter().cloned());
            (paths, created_paths, String::new(), Vec::new())
        };
    let attachments = serde_json::to_string(&new_paths).map_err(|e| e.to_string())?;

    let result = (|| -> Result<(), String> {
        let state = app.state::<crate::db::DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        if updated {
            let affected = conn.execute(
                "UPDATE clipboard_records SET type = ?1, content = ?2, sort_order = ?3, group_name = ?4, attachments = ?5, storage_mode = ?6, resource_path = ?7 WHERE id = ?8",
                rusqlite::params![
                    record_type,
                    &content,
                    sort_order,
                    &target_group_name,
                    &attachments,
                    target_storage_mode,
                    &new_resource_path,
                    &record_id,
                ],
            )
            .map_err(|e| e.to_string())?;
            if affected == 0 {
                return Err("暂存记录已不存在".to_string());
            }
            conn.execute(
                "DELETE FROM api_key_labels WHERE record_id = ?1",
                rusqlite::params![&record_id],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "INSERT INTO clipboard_records (id, type, content, source_app, created_at, sort_order, group_name, attachments, storage_mode, resource_path) VALUES (?1, ?2, ?3, '', ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![
                    &record_id,
                    record_type,
                    &content,
                    &now,
                    sort_order,
                    &target_group_name,
                    &attachments,
                    target_storage_mode,
                    &new_resource_path,
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    })();

    if let Err(error) = result {
        remove_stash_images(app, &created_stash_paths);
        if !new_resource_path.is_empty() || !new_resource_paths.is_empty() {
            crate::db::remove_resource_record_files(
                app,
                &record_id,
                &new_resource_path,
                &new_resource_paths,
            );
        }
        return Err(error);
    }
    let retained_paths = new_paths.iter().cloned().collect::<HashSet<_>>();
    if current_is_resource {
        // 编辑保存沿用旧名（名称留空 → custom_name = 旧文件主干）时，新
        // 文件经覆盖豁免改名到旧路径上：此时旧路径清理不能走整包删除——
        // managed 匹配 copy-creator-{record_id}- 前缀，新旧同路径必然命中，
        // 会把刚提交的新文件一并删掉（记录随即指向幽灵文件）。只清理旧
        // 事务目录里的附件（新附件已写入全新事务目录，互不重叠），文件
        // 本体已由覆盖豁免就地替换。改名保存（新旧路径不同）仍走整包删除。
        if !new_resource_path.is_empty()
            && resource_paths_equivalent(Path::new(&new_resource_path), &old_resource_path)
        {
            crate::db::remove_resource_record_attachments(app, &record_id, &old_paths);
        } else {
            crate::db::remove_resource_record_files(app, &record_id, &old_resource_path, &old_paths);
        }
    } else {
        let obsolete_paths = old_paths
            .into_iter()
            .filter(|path| !retained_paths.contains(path))
            .collect::<Vec<_>>();
        remove_stash_images(app, &obsolete_paths);
    }

    if updated {
        app.emit("clipboard-record-updated", &record_id).ok();
    } else {
        let event_content = stash_content_for_display(&content);
        app.emit(
            "clipboard-update",
            serde_json::json!({
                "id": &record_id,
                "type": record_type,
                "content": &event_content,
                "content_length": event_content.chars().count(),
                "content_truncated": false,
                "source_app": "",
                "created_at": now,
                "is_api_key": false,
                "key_preview": "",
                "guessed_service": null,
                "label": null,
                "group_name": &target_group_name,
                "has_images": !new_paths.is_empty(),
                "storage_mode": target_storage_mode,
                "resource_path": &new_resource_path,
                "resource_group": &target_group_name,
            }),
        )
        .ok();
    }
    if target_storage_mode == crate::db::RESOURCE_STORAGE_MODE || current_is_resource {
        app.emit("resource-groups-changed", ()).ok();
    }
    Ok(serde_json::json!({
        "id": record_id,
        "storage_mode": target_storage_mode,
        "resource_path": new_resource_path,
        "resource_group": target_group_name,
    }))
}

#[tauri::command]
pub fn get_stash_record_images(app: AppHandle, id: String) -> Result<Vec<String>, String> {
    let state = app.state::<crate::db::DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let attachments = conn
        .query_row(
            "SELECT attachments FROM clipboard_records WHERE id = ?1",
            rusqlite::params![id],
            |row| row.get::<_, String>(0),
        )
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&attachments).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{stash_content_for_display, validate_stash_content, validate_stash_save};

    #[test]
    fn validates_object_placeholders_and_preserves_visible_tokens() {
        let content = "字面 [Image #1]\u{FFFC}结束";

        // object 模式只认 \uFFFC，字面 [Image #1] 是可见文本不计数。
        validate_stash_content(content, 1, 0, 0).unwrap();
        assert_eq!(
            stash_content_for_display(content),
            "字面 [Image #1][Image #1]结束"
        );
    }

    #[test]
    fn rejects_mismatched_or_out_of_order_stash_placeholders() {
        assert!(validate_stash_content("\u{FFFC}", 2, 0, 0).is_err());
        assert!(validate_stash_content("[Image #2][Image #1]", 2, 0, 0).is_err());
    }

    #[test]
    fn stash_save_requires_placeholders_for_attachments() {
        // 正文恒非空：占位符本身就是正文，纯附件记录的正文不会为空；
        // 视频/文件占位符与图片独立有序配对。
        assert!(validate_stash_save("", 0, 0, 0).is_err());
        assert!(validate_stash_save("", 0, 0, 1).is_err());
        validate_stash_save("[File #1]", 0, 0, 1).unwrap();
        validate_stash_save("正文[File #1][File #2]", 0, 0, 2).unwrap();
        assert!(validate_stash_save("[File #2]", 0, 0, 1).is_err());
        assert!(validate_stash_save("正文", 0, 0, 1).is_err());
        validate_stash_save("正文", 0, 0, 0).unwrap();
        // 图片占位配对不受文件参数影响，混合占位可任意交错。
        assert!(validate_stash_save("正文", 1, 0, 0).is_err());
        // object 模式优先：字面 [Image #1] 是可见文本，仅 \uFFFC 计入图片。
        validate_stash_save("前\u{FFFC}中[File #1]后[Image #1]尾", 1, 0, 1).unwrap();
        // 视频占位符独立有序配对：与图片/文件 token 文本不重叠。
        validate_stash_save("[Video #1][File #1]", 0, 1, 1).unwrap();
        assert!(validate_stash_save("[Video #2]", 0, 1, 0).is_err());
        assert!(validate_stash_save("正文", 0, 1, 0).is_err());
    }
}
