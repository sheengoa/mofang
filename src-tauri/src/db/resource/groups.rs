// 资源库域 · 分组增删改移：创建/改名/删除（内容降级到未分组）/移动（层级
// 变化时 markdown 附件链接重写），含移动回滚与链接重写助手（跨子模块共用）。
// 自 db/resource.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 db::resource 模块头。
use super::*;

#[tauri::command]
pub fn create_resource_group(app: AppHandle, name: String) -> Result<serde_json::Value, String> {
    create_resource_group_inner(&app, &name)
}

pub(crate) fn create_resource_group_inner<R: Runtime>(
    app: &AppHandle<R>,
    name: &str,
) -> Result<serde_json::Value, String> {
    // name 允许携带多级路径（如「工作资料/角色」），缺失的父级自动创建。
    let name = normalize_resource_folder_path(Some(name))?;
    if name.is_empty() {
        return Err("分组名称不能为空".to_string());
    }
    let path = resource_group_path(app, &name)?;
    if path.exists() {
        return Err("分组已存在".to_string());
    }
    std::fs::create_dir_all(&path).map_err(|e| format!("创建资源分组失败: {e}"))?;
    let _ = app.emit("resource-groups-changed", ());
    Ok(serde_json::json!({ "name": name, "count": 0 }))
}

#[tauri::command]
pub async fn update_resource_group(
    app: AppHandle,
    old_name: String,
    new_name: String,
) -> Result<(), String> {
    blocking_io(move || update_resource_group_inner(&app, old_name, new_name)).await
}

pub(crate) fn update_resource_group_inner<R: Runtime>(
    app: &AppHandle<R>,
    old_name: String,
    new_name: String,
) -> Result<(), String> {
    // old_name/new_name 为完整分组路径（如「工作资料/角色」），支持重命名任意层级的分组。
    let old_name = normalize_resource_folder_path(Some(&old_name))?;
    let new_name = normalize_resource_folder_path(Some(&new_name))?;
    if old_name.is_empty() || new_name.is_empty() {
        return Err("分组名称不能为空".to_string());
    }
    if old_name == new_name {
        return Ok(());
    }

    let old_path = resource_group_path(app, &old_name)?;
    let new_path = resource_group_path(app, &new_name)?;
    if !old_path.is_dir() {
        return Err(user_error(codes::RESOURCE_GROUP_MISSING, "资源分组不存在"));
    }
    if new_path.exists() {
        return Err("目标分组已存在".to_string());
    }
    let records = resource_record_paths_in_folder(app, &old_name)?;
    let new_group = new_name.split('/').next().unwrap_or_default().to_string();
    let new_records = records
        .iter()
        .filter_map(|(_, path)| {
            let relative_path = Path::new(path).strip_prefix(&old_path).ok()?;
            Some((
                path.clone(),
                new_path.join(relative_path).to_string_lossy().to_string(),
            ))
        })
        .collect::<Vec<_>>();

    std::fs::rename(&old_path, &new_path).map_err(|e| format!("重命名资源分组失败: {e}"))?;
    if let Err(error) = update_resource_record_paths(app, &new_records, &new_group) {
        let _ = std::fs::rename(&new_path, &old_path);
        return Err(format!("更新资源路径失败: {error}"));
    }
    rewrite_resource_group_order(app, |order| {
        rewrite_group_order_prefix(order, &old_name, &new_name)
    });
    let _ = app.emit("resource-groups-changed", ());
    Ok(())
}

pub(crate) fn rollback_moved_resource_files(moved: &[(PathBuf, PathBuf, Option<String>)]) {
    for (from, to, original_content) in moved.iter().rev() {
        if let Some(content) = original_content {
            let _ = std::fs::write(to, content);
        }
        if let Some(parent) = from.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::rename(to, from);
    }
}

pub(crate) fn rewrite_moved_resource_markdown_links(content: &str, from: &Path, group_path: &Path) -> String {
    let Ok(relative_path) = from.strip_prefix(group_path) else {
        return content.to_string();
    };
    let nested_directory_depth = relative_path
        .parent()
        .map(|parent| parent.components().count())
        .unwrap_or(0);
    let old_prefix = format!("{}.copy-creator/", "../".repeat(nested_directory_depth + 1));
    let new_prefix = format!("{}.copy-creator/", "../".repeat(nested_directory_depth));
    content.replace(&old_prefix, &new_prefix)
}

/// 按文件所在目录相对资源库根的层级变化，重写 markdown 内指向 `.copy-creator/`
/// 附件目录的相对链接（层级不变时原样返回）。单个文件内的附件链接层级与其
/// 所在目录一致，因此整文件按前后缀替换是安全的。
pub(crate) fn rewrite_resource_markdown_links_for_depth(
    content: &str,
    old_depth: usize,
    new_depth: usize,
) -> String {
    if old_depth == new_depth {
        return content.to_string();
    }
    let old_prefix = format!("{}{}", "../".repeat(old_depth), ".copy-creator/");
    let new_prefix = format!("{}{}", "../".repeat(new_depth), ".copy-creator/");
    content.replace(&old_prefix, &new_prefix)
}

#[tauri::command]
pub async fn delete_resource_group(app: AppHandle, name: String) -> Result<(), String> {
    blocking_io(move || delete_resource_group_inner(&app, name)).await
}

pub(crate) fn delete_resource_group_inner<R: Runtime>(app: &AppHandle<R>, name: String) -> Result<(), String> {
    // name 为完整分组路径，支持删除任意层级；其中内容会保留并移动到未分组。
    let name = normalize_resource_folder_path(Some(&name))?;
    if name.is_empty() {
        return Err("未分组不能删除".to_string());
    }
    let root = get_resource_library_dir(app);
    let group_path = resource_group_path(app, &name)?;
    if !group_path.is_dir() {
        return Err(user_error(codes::RESOURCE_GROUP_MISSING, "资源分组不存在"));
    }

    fn collect_files(directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
        let mut children = std::fs::read_dir(directory)
            .map_err(|e| format!("读取资源分组失败: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("读取资源分组失败: {e}"))?;
        children.sort_by_key(|entry| entry.file_name());
        for entry in children {
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|e| format!("读取资源分组失败: {e}"))?;
            if file_type.is_dir() {
                if entry.file_name() == OsStr::new(".copy-creator") {
                    continue;
                }
                collect_files(&path, files)?;
            } else if file_type.is_file() {
                files.push(path);
            }
        }
        Ok(())
    }

    let mut entries = Vec::new();
    collect_files(&group_path, &mut entries)?;
    entries.sort();

    for path in &entries {
        let relative_path = path
            .strip_prefix(&group_path)
            .map_err(|_| "资源文件路径无效".to_string())?;
        let destination = root.join(relative_path);
        if destination.exists() {
            // 文案前缀是前端 parseResourceSaveError 的契约（resourceSaveError.ts）：
            // 变体绕过前缀会被吞成「请重试」，重试对重名永远无效。
            let clashing = relative_path.to_string_lossy().to_string();
            return Err(user_error_with(
                codes::RESOURCE_NAME_EXISTS,
                &clashing,
                &format!("已存在同名文件：{}", clashing),
            ));
        }
    }

    let records = resource_record_paths_in_folder(app, &name)?;
    let new_records = records
        .iter()
        .filter_map(|(_, path)| {
            let relative_path = Path::new(path).strip_prefix(&group_path).ok()?;
            Some((
                path.clone(),
                root.join(relative_path).to_string_lossy().to_string(),
            ))
        })
        .collect::<Vec<_>>();
    // 回滚用反向路径对（新路径 → 旧路径）：update_resource_record_paths
    // 按「更新前 resource_path」匹配行，回滚时行已在库根位置，必须以
    // 现位路径锚定才能改回。与 new_records 同源同序，一一对应。
    let rollback_records = new_records
        .iter()
        .rev()
        .map(|(old_path, new_path)| (new_path.clone(), old_path.clone()))
        .collect::<Vec<_>>();
    let mut moved = Vec::new();
    for from in entries {
        let relative_path = match from.strip_prefix(&group_path) {
            Ok(path) => path,
            Err(_) => {
                rollback_moved_resource_files(&moved);
                return Err("资源文件路径无效".to_string());
            }
        };
        let to = root.join(relative_path);
        let original_content = if from
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        {
            match std::fs::read_to_string(&from) {
                Ok(content) => Some(content),
                Err(error) => {
                    rollback_moved_resource_files(&moved);
                    return Err(format!("读取资源文件失败: {error}"));
                }
            }
        } else {
            None
        };
        if let Some(parent) = to.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                rollback_moved_resource_files(&moved);
                return Err(format!("创建资源目录失败: {error}"));
            }
        }
        std::fs::rename(&from, &to).map_err(|e| {
            rollback_moved_resource_files(&moved);
            format!("迁移资源文件失败: {e}")
        })?;
        moved.push((from.clone(), to.clone(), original_content.clone()));
        if let Some(content) = original_content {
            let updated = rewrite_moved_resource_markdown_links(&content, &from, &group_path);
            if updated != content {
                if let Err(error) = std::fs::write(&to, updated) {
                    rollback_moved_resource_files(&moved);
                    return Err(format!("更新资源图片路径失败: {error}"));
                }
            }
        }
    }

    if let Err(error) = update_resource_record_paths(app, &new_records, "") {
        rollback_moved_resource_files(&moved);
        return Err(format!("更新资源路径失败: {error}"));
    }
    if let Err(error) = std::fs::remove_dir_all(&group_path) {
        let _ = update_resource_record_paths(app, &rollback_records, &name);
        rollback_moved_resource_files(&moved);
        return Err(format!("删除资源分组失败: {error}"));
    }
    rewrite_resource_group_order(app, |order| remove_group_order_prefix(order, &name));
    let _ = app.emit("resource-groups-changed", ());
    Ok(())
}

/// 递归重写目录下全部 markdown 的附件相对链接（层级整体平移 delta），返回撤销信息。
pub(crate) fn rewrite_folder_markdown_links(
    root: &Path,
    directory: &Path,
    delta: isize,
) -> Result<Vec<(PathBuf, String)>, String> {
    fn visit(
        root: &Path,
        directory: &Path,
        delta: isize,
        undo: &mut Vec<(PathBuf, String)>,
    ) -> Result<(), String> {
        let children = std::fs::read_dir(directory)
            .map_err(|e| format!("读取资源分组失败: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("读取资源分组失败: {e}"))?;
        let mut children = children;
        children.sort_by_key(|entry| entry.file_name());
        for entry in children {
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|e| format!("读取资源分组失败: {e}"))?;
            if file_type.is_dir() {
                if entry.file_name() == OsStr::new(".copy-creator") {
                    continue;
                }
                visit(root, &path, delta, undo)?;
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let is_markdown = path
                .extension()
                .and_then(OsStr::to_str)
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"));
            if !is_markdown {
                continue;
            }
            let new_depth = path
                .parent()
                .and_then(|parent| parent.strip_prefix(root).ok())
                .map(|relative| relative.components().count())
                .unwrap_or(0);
            let old_depth = (new_depth as isize - delta).max(0) as usize;
            let content = std::fs::read_to_string(&path)
                .map_err(|e| format!("读取资源文件失败: {e}"))?;
            let updated = rewrite_resource_markdown_links_for_depth(&content, old_depth, new_depth);
            if updated != content {
                std::fs::write(&path, &updated)
                    .map_err(|e| format!("更新资源图片路径失败: {e}"))?;
                undo.push((path, content));
            }
        }
        Ok(())
    }

    let mut undo = Vec::new();
    visit(root, directory, delta, &mut undo)?;
    Ok(undo)
}

#[tauri::command]
pub async fn move_resource_group(
    app: AppHandle,
    path: String,
    new_parent: String,
) -> Result<(), String> {
    blocking_io(move || move_resource_group_inner(&app, path, new_parent)).await
}

pub(crate) fn move_resource_group_inner<R: Runtime>(
    app: &AppHandle<R>,
    path: String,
    new_parent: String,
) -> Result<(), String> {
    let path = normalize_resource_folder_path(Some(&path))?;
    let new_parent = normalize_resource_folder_path(Some(&new_parent))?;
    if path.is_empty() {
        return Err("未分组不能移动".to_string());
    }
    // 禁止把分组移动到自身或其子分组内，避免形成环。
    if new_parent == path || new_parent.starts_with(&format!("{path}/")) {
        return Err("不能把分组移动到它自身或其子分组内".to_string());
    }
    let base_name = path.rsplit('/').next().unwrap_or_default().to_string();
    let current_parent = path
        .rsplit_once('/')
        .map(|(parent, _)| parent.to_string())
        .unwrap_or_default();
    if current_parent == new_parent {
        return Ok(());
    }

    let old_dir = resource_group_path(app, &path)?;
    let mut new_dir = resource_group_path(app, &new_parent)?;
    new_dir.push(&base_name);
    if !old_dir.is_dir() {
        return Err(user_error(codes::RESOURCE_GROUP_MISSING, "资源分组不存在"));
    }
    if new_dir.exists() {
        return Err("目标位置已存在同名分组".to_string());
    }
    let new_path_text = if new_parent.is_empty() {
        base_name.clone()
    } else {
        format!("{new_parent}/{base_name}")
    };
    let new_group = new_path_text.split('/').next().unwrap_or_default().to_string();
    let old_group = path.split('/').next().unwrap_or_default().to_string();

    let records = resource_record_paths_in_folder(app, &path)?;
    let new_records = records
        .iter()
        .filter_map(|(_, file_path)| {
            let relative = Path::new(file_path).strip_prefix(&old_dir).ok()?;
            Some((
                file_path.clone(),
                new_dir.join(relative).to_string_lossy().to_string(),
            ))
        })
        .collect::<Vec<_>>();
    // 回滚用反向路径对（新路径 → 旧路径），依据同 delete_resource_group。
    let rollback_records = new_records
        .iter()
        .rev()
        .map(|(old_path, new_path)| (new_path.clone(), old_path.clone()))
        .collect::<Vec<_>>();

    let old_folder_depth = path.split('/').count();
    let new_folder_depth = new_path_text.split('/').count();
    let depth_delta = new_folder_depth as isize - old_folder_depth as isize;

    std::fs::rename(&old_dir, &new_dir).map_err(|e| format!("移动资源分组失败: {e}"))?;

    if let Err(error) = update_resource_record_paths(app, &new_records, &new_group) {
        let _ = std::fs::rename(&new_dir, &old_dir);
        return Err(format!("更新资源路径失败: {error}"));
    }

    // 工程素材档案跟随分组目录整体迁移（相对库根前缀替换；失败仅记
    // 日志，档案路径过期由缺失口径暴露、可重新挂靠修复）。
    {
        let root = resource_path_key(&get_resource_library_dir(app));
        if let (Some(old_rel), Some(new_rel)) = (
            old_dir
                .strip_prefix(&root)
                .ok()
                .map(|p| p.to_string_lossy().to_string()),
            new_dir
                .strip_prefix(&root)
                .ok()
                .map(|p| p.to_string_lossy().to_string()),
        ) {
            if let Err(error) = sync_project_assets_prefix_moved(app, &old_rel, &new_rel) {
                log::warn!("工程素材路径同步失败（分组移动）：{error}");
            }
        }
    }

    if depth_delta != 0 {
        // 目录整体迁移后统一平移 markdown 附件链接层级；中途失败时恢复链接、
        // 记录路径与目录位置，保证三处状态一致。
        let root_dir = get_resource_library_dir(app);
        let undo = rewrite_folder_markdown_links(&root_dir, &new_dir, depth_delta);
        if let Err(error) = undo {
            let _ = update_resource_record_paths(app, &rollback_records, &old_group);
            let _ = std::fs::rename(&new_dir, &old_dir);
            return Err(error);
        }
    }

    rewrite_resource_group_order(app, |order| {
        rewrite_group_order_prefix(order, &path, &new_path_text)
    });
    let _ = app.emit("resource-groups-changed", ());
    Ok(())
}
