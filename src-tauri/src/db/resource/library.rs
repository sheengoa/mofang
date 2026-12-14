// 资源库域 · 库位置与系统入口：库路径查看/校验/切换（含历史表维护）、
// 分组与文件的系统打开/显示、外部 URL 唤起、系统文件夹选择对话框。
// 自 db/resource.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 db::resource 模块头。
use super::*;

#[tauri::command]
pub fn get_resource_library_path(app: AppHandle) -> Result<String, String> {
    Ok(get_resource_library_dir(&app).to_string_lossy().to_string())
}

pub(crate) fn validate_resource_library_path(app: &AppHandle, value: &str) -> Result<PathBuf, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("资源库目录不能为空".to_string());
    }

    let path = PathBuf::from(value);
    std::fs::create_dir_all(&path).map_err(|error| format!("创建资源库目录失败: {error}"))?;
    let path = simplify_windows_path(
        &std::fs::canonicalize(&path).map_err(|error| format!("读取资源库目录失败: {error}"))?,
    );
    if !path.is_dir() {
        return Err("资源库路径不是目录".to_string());
    }

    let storage_path = simplify_windows_path(
        &std::fs::canonicalize(get_storage_dir(app)).unwrap_or_else(|_| get_storage_dir(app)),
    );
    if paths_overlap(&path, &storage_path) {
        return Err("资源库目录不能与应用存储目录重叠".to_string());
    }
    Ok(path)
}

pub(crate) fn paths_overlap(left: &Path, right: &Path) -> bool {
    left == right || left.starts_with(right) || right.starts_with(left)
}

#[tauri::command]
pub async fn set_resource_library_path(
    app: AppHandle,
    path: String,
) -> Result<String, String> {
    // 切库后的全量对账含整库扫描，必须离开主线程（大库会冻结 UI 数秒）。
    tokio::task::spawn_blocking(move || set_resource_library_path_blocking(app, path))
        .await
        .map_err(|e| format!("library path task join: {e}"))?
}

pub(crate) fn set_resource_library_path_blocking(app: AppHandle, path: String) -> Result<String, String> {
    let path = validate_resource_library_path(&app, &path)?;
    let path_string = path.to_string_lossy().to_string();
    let previous_path = get_setting_sync(&app, "resource_library_path")
        .filter(|previous| !previous.trim().is_empty())
        .map(PathBuf::from)
        .filter(|previous| previous.is_absolute());
    let mut history = resource_library_history(&app);
    if let Some(previous_path) = previous_path {
        if previous_path != path {
            history.retain(|entry| entry != &previous_path && entry != &path);
            history.insert(0, previous_path);
        }
    } else {
        history.retain(|entry| entry != &path);
    }
    history.truncate(20);

    let history_value = serde_json::to_string(
        &history
            .into_iter()
            .map(|entry| entry.to_string_lossy().to_string())
            .collect::<Vec<_>>(),
    )
    .map_err(|error| format!("保存资源库历史失败: {error}"))?;
    set_setting_inner(&app, "resource_library_path", &path_string)?;
    set_setting_inner(&app, RESOURCE_LIBRARY_HISTORY_SETTING, &history_value)?;
    // 库路径切换后立即对新库全量对账：这是用户主动的低频操作，同步执行
    // 换取切换完成即是完整索引（查询路径已不做扫描，缺这步新库不显示）。
    // （曾在此 emit「resource-library-path-changed」——前端零监听的孤儿
    // 事件，唯一调用方 ResourcePage 设置流程在返回后显式重载分组与列表，
    // 径向菜单按次唤起拉取，2026-11-14 删除。）
    sync_resource_library(&app);
    Ok(path_string)
}

#[tauri::command]
pub fn open_resource_group(app: AppHandle, name: String) -> Result<(), String> {
    let name = normalize_resource_folder_path(Some(&name))?;
    let path = resource_group_path(&app, &name)?;
    if !path.is_dir() {
        return Err(user_error(codes::RESOURCE_GROUP_MISSING, "资源分组不存在"));
    }

    #[cfg(target_os = "windows")]
    return std::process::Command::new("explorer")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开资源文件夹失败: {e}"));

    #[cfg(target_os = "macos")]
    return std::process::Command::new("open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开资源文件夹失败: {e}"));

    #[cfg(target_os = "linux")]
    return std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开资源文件夹失败: {e}"));

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err("当前系统不支持打开资源文件夹".to_string())
}

#[tauri::command]
pub fn open_resource_file(app: AppHandle, path: String) -> Result<(), String> {
    let path = resolve_resource_file_path(&app, &path)?;

    #[cfg(target_os = "windows")]
    return std::process::Command::new("explorer")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开资源文件失败: {e}"));

    #[cfg(target_os = "macos")]
    return std::process::Command::new("open")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开资源文件失败: {e}"));

    #[cfg(target_os = "linux")]
    return std::process::Command::new("xdg-open")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开资源文件失败: {e}"));

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err("当前系统不支持打开资源文件".to_string())
}

/// 在系统文件管理器中显示资源文件：打开所在目录并选中该文件。
#[tauri::command]
pub fn reveal_resource_file(app: AppHandle, path: String) -> Result<(), String> {
    let path = resolve_resource_file_path(&app, &path)?;

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // /select 的引号必须只包住路径本身（含空格路径），把整段参数引起来
        // explorer 会解析失败，故用 raw_arg 精确控制引号。explorer 成功时
        // 也可能返回非零退出码，spawn 成功即视为已唤起。
        return std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("打开文件所在位置失败: {e}"));
    }

    #[cfg(target_os = "macos")]
    return std::process::Command::new("open")
        .args(["-R", &path.to_string_lossy()])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开文件所在位置失败: {e}"));

    #[cfg(target_os = "linux")]
    {
        let parent = path.parent().map(|p| p.to_path_buf()).unwrap_or(path);
        return std::process::Command::new("xdg-open")
            .arg(&parent)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("打开文件所在位置失败: {e}"));
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err("当前系统不支持打开文件所在位置".to_string())
}

/// 打开外部 URL（官网 / 更新日志 / 仓库等）：仅放行 http(s)，唤起系统默认浏览器。
#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("仅支持 http/https 链接".to_string());
    }

    #[cfg(target_os = "windows")]
    return std::process::Command::new("explorer")
        .arg(&url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开链接失败: {e}"));

    #[cfg(target_os = "macos")]
    return std::process::Command::new("open")
        .arg(&url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开链接失败: {e}"));

    #[cfg(target_os = "linux")]
    return std::process::Command::new("xdg-open")
        .arg(&url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开链接失败: {e}"));

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err("当前系统不支持打开链接".to_string())
}

#[tauri::command]
pub async fn select_storage_folder(app: AppHandle) -> Result<String, String> {
    crate::platform::dialog::dialog_path(&app, |dialog, tx| {
        dialog.pick_folder(move |path| {
            let _ = tx.send(path);
        });
    })
    .await
}

#[tauri::command]
pub async fn select_resource_library_folder(app: AppHandle) -> Result<String, String> {
    crate::platform::dialog::dialog_path(&app, |dialog, tx| {
        dialog.pick_folder(move |path| {
            let _ = tx.send(path);
        });
    })
    .await
}
