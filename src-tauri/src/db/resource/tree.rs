// 资源库域 · 分组树与顺序：计数汇总、磁盘目录树推导、手动顺序表（settings
// 持久化）与读写排序、分组列表/重排命令、记录路径批量更新（分组迁移的库侧）。
// 自 db/resource.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 db::resource 模块头。
use super::*;

pub(crate) fn resource_record_paths_in_folder<R: Runtime>(
    app: &AppHandle<R>,
    folder: &str,
) -> Result<Vec<(String, String)>, String> {
    let root = get_resource_library_dir(app);
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, resource_path
             FROM clipboard_records
             WHERE storage_mode = 'resource'",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let nested_prefix = format!("{folder}/");
    let mut records = Vec::new();
    for row in rows {
        let (id, path) = row.map_err(|e| e.to_string())?;
        let matches_folder = match resource_folder_for_path(&root, &path) {
            Some(record_folder) => {
                record_folder == folder || record_folder.starts_with(&nested_prefix)
            }
            None => folder.is_empty(),
        };
        if matches_folder {
            records.push((id, path));
        }
    }
    Ok(records)
}

/// 分组级路径迁移（分组改名/移动/删除降级到未分组）的记录路径批量更新。
/// updates 为 (old_path, new_path) 路径对——按「更新前的 resource_path」
/// 匹配行而非按 id：调用方的回滚路径（分组移动/删除失败时用先前捕获的
/// 清单反向调用）复用不了级联改写后的新 id，路径才是跨多次调用的稳定
/// 锚点（清单来自 resource_record_paths_in_folder 读库，与存储文本逐字
/// 一致）。resource-file 形态 id 随新路径级联改写（swap_resource_file_id），
/// uuid 等用户侧 id 不动。整批单事务：任一行失败整体回滚（含 id 级联），
/// 调用方的文件回滚随后按原清单执行。
pub(crate) fn update_resource_record_paths<R: Runtime>(
    app: &AppHandle<R>,
    updates: &[(String, String)],
    group_name: &str,
) -> Result<(), String> {
    if updates.is_empty() {
        return Ok(());
    }
    let state = app.state::<DbState>();
    let mut conn = state.conn.lock().map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    for (old_path, new_path) in updates {
        // 先读行内 id（仅 resource-file 形态需要级联）；读不到说明行已不
        // 在（清单与库之间的并发窗口），按路径匹配天然幂等，跳过即可。
        let row_id: Option<String> = tx
            .query_row(
                "SELECT id FROM clipboard_records
                 WHERE storage_mode = 'resource' AND resource_path = ?1",
                params![old_path],
                |row| row.get(0),
            )
            .ok();
        let Some(row_id) = row_id else {
            continue;
        };
        tx.execute(
            "UPDATE clipboard_records
             SET resource_path = ?1, group_name = ?2,
                 content = CASE
                     WHEN type = 'image' OR content = resource_path THEN ?1
                     ELSE content
                 END
             WHERE resource_path = ?3 AND storage_mode = 'resource'",
            params![new_path, group_name, old_path],
        )
        .map_err(|e| e.to_string())?;
        // id 级联在路径列更新之后（swap 内含幽灵行让位与漂移纠偏）。
        swap_resource_file_id(&tx, &row_id, Path::new(new_path));
    }
    tx.commit().map_err(|e| e.to_string())
}

pub(crate) fn resource_group_count_map<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<HashMap<String, u64>, String> {
    let root = get_resource_library_dir(app);
    let mut counts = HashMap::new();
    let database_paths = {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT resource_path
                 FROM clipboard_records
                 WHERE storage_mode = 'resource'",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut paths = HashSet::new();
        for row in rows {
            let path = row.map_err(|e| e.to_string())?;
            if let Some(folder) = resource_folder_for_path(&root, &path) {
                *counts.entry(folder).or_insert(0) += 1;
            }
            if !path.is_empty() {
                paths.insert(resource_path_key(Path::new(&path)));
            }
        }
        paths
    };
    for entry in scan_resource_files(&root) {
        if database_paths.contains(&resource_path_key(&entry.path)) {
            continue;
        }
        let folder = resource_folder_for_path(&root, entry.path.to_string_lossy().as_ref())
            .unwrap_or_default();
        *counts.entry(folder).or_insert(0) += 1;
    }
    Ok(counts)
}

/// 汇总某分组目录（含全部子级）的记录数，用于分组树的总量展示。
pub(crate) fn resource_group_total_under(counts: &HashMap<String, u64>, folder: &str) -> u64 {
    let nested_prefix = format!("{folder}/");
    counts
        .iter()
        .filter(|(key, _)| key.as_str() == folder || key.starts_with(&nested_prefix))
        .map(|(_, value)| value)
        .sum()
}

pub(crate) fn resource_directory_relative_path(root: &Path, directory: &Path) -> Option<String> {
    let relative = directory.strip_prefix(root).ok()?;
    let path = relative
        .components()
        .map(|component| match component {
            Component::Normal(name) => name.to_str().map(str::to_string),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?
        .join("/");
    if path.is_empty() {
        return Some(String::new());
    }
    // 磁盘推导不走 normalize_resource_folder_path（用户输入校验）：第三方
    // 点前缀目录（.bf 等）是真实分组，用户校验会拒绝点前缀名，分组树
    // 随之丢失整个分支。层数与字节上限与 normalize 保持同一约束。
    if path.split('/').count() > 16 || path.len() > 2000 {
        return None;
    }
    Some(path)
}

pub(crate) fn resource_folder_tree(
    root: &Path,
    directory: &Path,
    counts: &HashMap<String, u64>,
    order: &HashMap<String, usize>,
) -> Option<serde_json::Value> {
    let name = directory.file_name()?.to_str()?.to_string();
    let path = resource_directory_relative_path(root, directory)?;
    let count = resource_group_total_under(counts, &path);
    let mut child_directories = std::fs::read_dir(directory)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let file_type = entry.file_type().ok()?;
            if !file_type.is_dir() {
                return None;
            }
            // 应用自身目录（元数据/回收站/派生缓存）永不出现在分组树。
            if is_app_owned_resource_dir_name(&entry.file_name()) {
                return None;
            }
            Some(entry.path())
        })
        .collect::<Vec<_>>();
    sort_resource_directories(root, &mut child_directories, order);
    let children = child_directories
        .into_iter()
        .filter_map(|child| resource_folder_tree(root, &child, counts, order))
        .collect::<Vec<_>>();
    // 第三方点前缀目录（如 Billfish 的 .bf）只在其子树确有收录文件时
    // 显示：纯缓存/备份区（.preview/.backup 等）不进分组树，避免树被
    // 工具内部结构污染；正常目录维持原有语义（空组也显示）。
    if directory
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.starts_with('.'))
        && count == 0
        && children.is_empty()
    {
        return None;
    }

    Some(serde_json::json!({
        "name": name,
        "path": path,
        "count": count,
        "children": children,
    }))
}

/// 用户手动拖拽的分组顺序存于 settings（扁平的全路径列表，按位置即次序）。
/// 未登记的分组排在其同级已登记分组之后，再按名称兜底排序，保证新增分组可见。
pub(crate) const RESOURCE_GROUP_ORDER_KEY: &str = "resource_group_order";

pub(crate) fn read_resource_group_order(conn: &Connection) -> Vec<String> {
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        params![RESOURCE_GROUP_ORDER_KEY],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|value| serde_json::from_str::<Vec<String>>(&value).ok())
    .unwrap_or_default()
}

pub(crate) fn write_resource_group_order(conn: &Connection, order: &[String]) -> Result<(), String> {
    let value = serde_json::to_string(order).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = ?2",
        params![RESOURCE_GROUP_ORDER_KEY, value],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn sort_resource_directories(
    root: &Path,
    directories: &mut [PathBuf],
    order: &HashMap<String, usize>,
) {
    directories.sort_by_key(|path| {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let relative = resource_directory_relative_path(root, path).unwrap_or_default();
        (order.get(&relative).copied().unwrap_or(usize::MAX), name)
    });
}

/// 按调用方提供的变换维护顺序表；失败不阻断主流程（顺序退化为字母序，无功能影响）。
pub(crate) fn rewrite_resource_group_order<R: Runtime>(
    app: &AppHandle<R>,
    rewrite: impl FnOnce(&mut Vec<String>),
) {
    let result = (|| -> Result<(), String> {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let mut order = read_resource_group_order(&conn);
        rewrite(&mut order);
        write_resource_group_order(&conn, &order)
    })();
    if let Err(error) = result {
        log::warn!("维护资源分组顺序失败: {error}");
    }
}

/// 分组改名/移动后同步替换顺序表中的路径（含全部子孙路径前缀）。
pub(crate) fn rewrite_group_order_prefix(order: &mut [String], old_prefix: &str, new_prefix: &str) {
    let nested_prefix = format!("{old_prefix}/");
    for path in order.iter_mut() {
        if path.as_str() == old_prefix {
            *path = new_prefix.to_string();
        } else if let Some(rest) = path.strip_prefix(&nested_prefix) {
            *path = format!("{new_prefix}/{rest}");
        }
    }
}

pub(crate) fn remove_group_order_prefix(order: &mut Vec<String>, prefix: &str) {
    let nested_prefix = format!("{prefix}/");
    order.retain(|path| path.as_str() != prefix && !path.starts_with(&nested_prefix));
}

#[tauri::command]
pub fn reorder_resource_groups(app: AppHandle, ids: Vec<String>) -> Result<(), String> {
    reorder_resource_groups_inner(&app, ids)
}

pub(crate) fn reorder_resource_groups_inner<R: Runtime>(
    app: &AppHandle<R>,
    ids: Vec<String>,
) -> Result<(), String> {
    let mut order = Vec::with_capacity(ids.len());
    for id in ids {
        let normalized = normalize_resource_folder_path(Some(&id))?;
        if !normalized.is_empty() && !order.contains(&normalized) {
            order.push(normalized);
        }
    }
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        write_resource_group_order(&conn, &order)?;
    }
    let _ = app.emit("resource-groups-changed", ());
    Ok(())
}

#[tauri::command]
pub async fn list_resource_groups(app: AppHandle) -> Result<Vec<serde_json::Value>, String> {
    blocking_io(move || get_resource_groups_inner(&app)).await
}

pub(crate) fn get_resource_groups_inner<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Vec<serde_json::Value>, String> {
    let root = get_resource_library_dir(app);
    let counts = resource_group_count_map(app)?;
    let order: HashMap<String, usize> = {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        read_resource_group_order(&conn)
    }
    .into_iter()
    .enumerate()
    .map(|(index, path)| (path, index))
    .collect();
    let mut directories = std::fs::read_dir(&root)
        .map_err(|e| format!("读取资源分组失败: {e}"))?
        .flatten()
        .filter_map(|entry| {
            let file_type = entry.file_type().ok()?;
            if !file_type.is_dir() {
                return None;
            }
            // 应用自身目录永不出现在分组列表；第三方点前缀目录（如
            // Billfish 的 .bf）跳过用户分组命名校验——其内收录文件所属
            // 分组由 resource_folder_tree 的「含收录文件才显示」条件裁决，
            // 纯缓存区不会出现在列表里。
            if is_app_owned_resource_dir_name(&entry.file_name()) {
                return None;
            }
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with('.'))
            {
                return Some(entry.path());
            }
            normalize_resource_group_name(entry.file_name().to_str()).ok()?;
            Some(entry.path())
        })
        .collect::<Vec<_>>();
    sort_resource_directories(&root, &mut directories, &order);

    let mut groups = vec![serde_json::json!({
        "name": "",
        "path": "",
        "count": counts.get("").copied().unwrap_or(0),
        "children": [],
    })];
    for directory in &directories {
        if let Some(group) = resource_folder_tree(&root, directory, &counts, &order) {
            groups.push(group);
        }
    }
    Ok(groups)
}
