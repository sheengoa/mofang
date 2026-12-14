// 工程域 · 素材档案：库内导入（复制落盘 + watcher 同款登记）、挂靠
// （file_path UNIQUE upsert 改写归属）、改写、摘除；资源库文件改名/
// 移动/删除的档案跟随同步。
// 自单文件 project.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为
// 不变，共享助手经 use super::* 继承 db::project 模块头。
use super::*;

/// 资源库文件改名/移动成功后同步工程素材档案：单文件相对库根路径
/// 精确替换。同步失败只记日志不阻断资源操作（档案路径过期会被
/// 「文件缺失」口径暴露，可重新挂靠修复）。
pub(crate) fn sync_project_asset_renamed<R: Runtime>(
    app: &AppHandle<R>,
    old_relative: &str,
    new_relative: &str,
) -> Result<usize, String> {
    let old = normalize_project_path(old_relative);
    let new = normalize_project_path(new_relative);
    if old.is_empty() || new.is_empty() || old == new {
        return Ok(0);
    }
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE project_assets SET file_path = ?1, updated_at = ?2 WHERE file_path = ?3",
        params![&new, now_rfc3339(), &old],
    )
    .map_err(|e| e.to_string())
}

/// 资源分组（目录）整体移动后同步：把该目录前缀下全部工程素材的
/// 路径换到新前缀。工程素材量级小，全表读出后在 Rust 端做前缀匹配，
/// 规避 SQL LIKE 对用户输入分组名的转义问题。
pub(crate) fn sync_project_assets_prefix_moved<R: Runtime>(
    app: &AppHandle<R>,
    old_prefix_relative: &str,
    new_prefix_relative: &str,
) -> Result<usize, String> {
    let old_prefix = normalize_project_path(old_prefix_relative)
        .trim_end_matches('/')
        .to_string();
    let new_prefix = normalize_project_path(new_prefix_relative)
        .trim_end_matches('/')
        .to_string();
    if old_prefix.is_empty() || new_prefix.is_empty() || old_prefix == new_prefix {
        return Ok(0);
    }
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let paths: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT file_path FROM project_assets")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        rows
    };
    let now = now_rfc3339();
    let mut changed = 0;
    let mut stmt = conn
        .prepare("UPDATE project_assets SET file_path = ?1, updated_at = ?2 WHERE file_path = ?3")
        .map_err(|e| e.to_string())?;
    for path in paths {
        if let Some(rest) = path.strip_prefix(&old_prefix).filter(|rest| rest.starts_with('/')) {
            changed += stmt
                .execute(params![format!("{new_prefix}{rest}"), &now, &path])
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(changed)
}

/// 删除镜头/场景/集/剧之前调用：把受影响的素材档案的工程归属清空
/// （shot_id/episode_id 软引用，档案与文件本身保留，降级为待重挂的
/// 散件）。SQL 片段为内部常量拼接，不来自用户输入。
pub(crate) fn detach_assets_before_delete(    conn: &Connection,
    sql: &str,
    id: &str,
) -> Result<(), String> {
    conn.execute(sql, params![now_rfc3339(), id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ── 素材档案 ────────────────────────────────────────────────

/// 保存节点基名的文件名合法性：禁路径分隔符/Windows 非法字符/保留名，
/// 禁点号开头（隐藏文件），字节上限与资源文件一致。分组名规范化
/// （normalize_resource_group_name）管不到纯文件名，这里单独守。
fn validate_file_base_name(base: &str) -> Result<(), String> {
    if base == "." || base == ".." || base.starts_with('.') {
        return Err("文件名不能以点号开头".to_string());
    }
    if base.contains(['/', '\\']) {
        return Err("文件名不能包含路径分隔符".to_string());
    }
    if base.contains(['<', '>', ':', '"', '|', '?', '*']) {
        return Err("文件名包含非法字符".to_string());
    }
    if base.len() > RESOURCE_FILE_NAME_MAX_BYTES {
        return Err("文件名过长（文件系统按字节限制，请减少多字节字符）".to_string());
    }
    if is_windows_reserved_stem(base) {
        return Err("该文件名是系统保留名称".to_string());
    }
    Ok(())
}

/// 库内落盘通用：group_path 空=库根「未分组」，多级「a/b」自动建层
/// （规范化拒绝穿越与非法字符）；base_name 空=沿用源文件名。同名冲突
/// 加「 (1)」序号不覆盖，与追溯重链/回收站恢复同一约定。纯文件操作
/// 不持锁，大文件复制不阻塞其他命令；复制非移动，原文件保留。返回
/// 库内目标路径。
pub(crate) fn copy_into_library_at(
    root: &std::path::Path,
    group_path: &str,
    base_name: &str,
    source: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let normalized = normalize_resource_folder_path(Some(group_path))?;
    let mut dir = root.to_path_buf();
    for segment in normalized.split('/') {
        dir.push(segment);
    }
    if !normalized.is_empty() {
        std::fs::create_dir_all(&dir).map_err(|error| format!("创建资源分组失败: {error}"))?;
    }
    let base = base_name.trim();
    if !base.is_empty() {
        validate_file_base_name(base)?;
    }
    // stem/ext 分开记，避免基名自带点号时（如「报告.终版」）按 Path::stem
    // 拆出错误序号名；库根旧路径（base 空）行为与拆分前完全一致。
    let stem = if base.is_empty() {
        source
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .ok_or_else(|| "源路径没有文件名".to_string())?
    } else {
        base.to_string()
    };
    let extension = source
        .extension()
        .map(|ext| ext.to_string_lossy().to_string())
        .unwrap_or_default();
    let desired = if extension.is_empty() {
        stem.clone()
    } else {
        format!("{stem}.{extension}")
    };
    let mut dest = dir.join(&desired);
    if dest.exists() {
        let mut placed = false;
        for index in 1..=999u32 {
            let candidate_name = if extension.is_empty() {
                format!("{stem} ({index})")
            } else {
                format!("{stem} ({index}).{extension}")
            };
            let candidate = dir.join(candidate_name);
            if !candidate.exists() {
                dest = candidate;
                placed = true;
                break;
            }
        }
        if !placed {
            return Err("库内存在大量同名文件，无法自动命名".to_string());
        }
    }
    std::fs::copy(source, &dest).map_err(|error| format!("复制文件失败: {error}"))?;
    Ok(dest)
}

/// 库外文件入库：复制进库根「未分组」（重名加「 (n)」序号）→ watcher
/// 同款登记资源记录并 bump 修订号；已在库内的路径原样返回不复制。
/// 工程导入（project_import_asset）与通用选择器（import_resource_file）
/// 共用；本函数不落工程档案——挂靠归属是调用方的事。
/// 返回 (相对路径, 媒体类型, 文件名)。
pub(crate) fn import_file_into_library<R: Runtime>(
    app: &AppHandle<R>,
    source_path: &str,
) -> Result<(String, String, String), String> {
    import_file_into_library_opts(app, source_path, "", "")
}

/// 带目标详情的入库：group_path 空=库根，非空=库内分组（多级自动建层，
/// 规范化拒绝穿越）；base_name 空=沿用源文件名。指定了任一详情时库内
/// 源也复制（保存节点「按名称/分组另存一份」语义），两者皆空保持旧
/// 路径——库内源不复制不登记。登记与修订号逻辑与无详情版一致。
pub(crate) fn import_file_into_library_opts<R: Runtime>(
    app: &AppHandle<R>,
    source_path: &str,
    group_path: &str,
    base_name: &str,
) -> Result<(String, String, String), String> {
    let source = std::path::PathBuf::from(source_path.trim());
    if !source.is_file() {
        return Err("请选择一个文件".to_string());
    }
    let root = get_resource_library_dir(app);
    // 库内判断用小写前缀（Windows 大小写不敏感口径，与前端
    // relativeLibraryPath 一致），分隔符归一成「/」——Windows 路径是
    // 反斜杠，此前根串拼「/」永远前缀不上，库内源全被误判成库外重复
    // 复制；dest 由 root.join 构造，strip_prefix 必成。
    let library_prefix = format!(
        "{}/",
        root.to_string_lossy()
            .to_lowercase()
            .replace('\\', "/")
            .trim_end_matches('/')
    );
    let in_library = source
        .to_string_lossy()
        .to_lowercase()
        .replace('\\', "/")
        .starts_with(&library_prefix);
    let keep_in_place = in_library && group_path.trim().is_empty() && base_name.trim().is_empty();
    let dest = if keep_in_place {
        source.clone()
    } else {
        copy_into_library_at(&root, group_path, base_name, &source)
            .map_err(|error| format!("导入文件失败: {error}"))?
    };
    // watcher 同款登记：为新文件补建资源记录（幂等，已有记录跳过）；
    // 再 bump 修订号让文件视图的心跳立刻感知，不必等监听器。
    settle_external_resource_changes(app, &[dest.clone()]);
    bump_resource_library_revision();

    let relative = normalize_project_path(
        dest.strip_prefix(&root)
            .map_err(|_| "目标路径不在资源库内".to_string())?
            .to_string_lossy()
            .as_ref(),
    );
    if relative.is_empty() {
        return Err("目标路径无效".to_string());
    }
    let kind = crate::media::media_kind::media_kind_for_path(&dest).as_str().to_string();
    let name = dest
        .file_name()
        .map(|file_name| file_name.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok((relative, kind, name))
}

/// 通用选择器的「从电脑导入」：只入库不挂靠，返回库内相对路径/媒体
/// 类型/文件名，调用方（三库回填、挂靠薄壳）自行决定后续。
#[tauri::command]
pub async fn import_resource_file(
    app: AppHandle,
    source_path: String,
) -> Result<serde_json::Value, String> {
    blocking_io(move || import_resource_file_blocking(app, source_path)).await
}

/// import_resource_file 的同步实现：命令壳经 blocking_io 卸载到阻塞线程池后调用（守卫规则 32）。
pub(crate) fn import_resource_file_blocking(
    app: AppHandle,
    source_path: String,
) -> Result<serde_json::Value, String> {
    let (relative, kind, name) = import_file_into_library(&app, &source_path)?;
    Ok(serde_json::json!({ "file_path": relative, "kind": kind, "name": name }))
}

/// 从电脑导入文件并挂靠：库外文件复制进库根「未分组」→ watcher 同款
/// 登记资源记录 → 按当前集/镜头落工程档案，一次调用完成。已在库内的
/// 路径不复制直接挂靠（容错；正常路径由挂靠列表完成）。挂靠仍是
/// file_path UNIQUE upsert，重复导入/挂靠改归属不新建行。
#[tauri::command]
pub async fn project_import_asset(
    app: AppHandle,
    source_path: String,
    episode_id: String,
    shot_id: String,
) -> Result<serde_json::Value, String> {
    blocking_io(move || project_import_asset_blocking(app, source_path, episode_id, shot_id)).await
}

/// project_import_asset 的同步实现：命令壳经 blocking_io 卸载到阻塞线程池后调用（守卫规则 32）。
pub(crate) fn project_import_asset_blocking(
    app: AppHandle,
    source_path: String,
    episode_id: String,
    shot_id: String,
) -> Result<serde_json::Value, String> {
    let (relative, kind, name) = import_file_into_library(&app, &source_path)?;
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO project_assets \
             (id, file_path, kind, name, shot_id, episode_id, gen_from_asset, gen_from_prompt, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', '', ?7, ?8) \
             ON CONFLICT(file_path) DO UPDATE SET \
                kind = excluded.kind, name = excluded.name, \
                shot_id = excluded.shot_id, episode_id = excluded.episode_id, \
                updated_at = excluded.updated_at",
            params![id, relative, kind, name, shot_id, episode_id, &now, &now],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    // 与 project_link_asset 同口径：即时返回也带 missing 标。root 在本
    // 函数开头已解析，无重入锁问题。
    let root = get_resource_library_dir(&app);
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let mut asset = query_row_with_param(
        &conn,
        &format!("SELECT {ASSET_COLS} FROM project_assets WHERE file_path = ?1"),
        &[&relative],
        asset_row,
    )?;
    asset["missing"] = serde_json::json!(!root.join(&relative).exists());
    Ok(asset)
}

/// 把资源库文件挂进工程：同一文件只有一份档案，重复挂靠时改写归属
/// （换集/换镜头）而不是新建行——file_path UNIQUE + DO UPDATE。
#[tauri::command]
pub fn project_link_asset(
    app: AppHandle,
    file_path: String,
    kind: String,
    name: String,
    episode_id: String,
    shot_id: String,
) -> Result<serde_json::Value, String> {
    let path = normalize_project_path(&file_path);
    if path.is_empty() {
        return Err("文件路径不能为空".to_string());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO project_assets \
             (id, file_path, kind, name, shot_id, episode_id, gen_from_asset, gen_from_prompt, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', '', ?7, ?8) \
             ON CONFLICT(file_path) DO UPDATE SET \
                kind = excluded.kind, name = excluded.name, \
                shot_id = excluded.shot_id, episode_id = excluded.episode_id, \
                updated_at = excluded.updated_at",
            params![id, path, kind, name, shot_id, episode_id, &now, &now],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    // 返回值补 missing 标：ProjectAsset 类型要求该字段（overview 逐档案
    // 检测的同口径），挂靠/导入的即时返回也要带，免得类型谎报。先解析
    // 库根（内部要锁 conn 读设置），再锁连接取行。
    let library_root = get_resource_library_dir(&app);
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let mut asset = query_row_with_param(
        &conn,
        &format!("SELECT {ASSET_COLS} FROM project_assets WHERE file_path = ?1"),
        &[&path],
        asset_row,
    )?;
    asset["missing"] = serde_json::json!(!library_root.join(&path).exists());
    Ok(asset)
}

#[tauri::command]
pub fn project_update_asset(
    app: AppHandle,
    id: String,
    kind: String,
    name: String,
    episode_id: String,
    shot_id: String,
    gen_from_asset: String,
    gen_from_prompt: String,
    gen_params: String,
    audio_role: String,
) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE project_assets SET kind = ?1, name = ?2, episode_id = ?3, shot_id = ?4, \
                gen_from_asset = ?5, gen_from_prompt = ?6, gen_params = ?7, audio_role = ?8, updated_at = ?9 WHERE id = ?10",
            params![
                kind,
                name,
                episode_id,
                shot_id,
                gen_from_asset,
                gen_from_prompt,
                gen_params,
                audio_role,
                now_rfc3339(),
                id
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}

/// 摘除工程档案（只删记录，资源库文件不动）。工作流连线随档案两端
/// 一并清理（外键 CASCADE 已覆盖，显式删除兜底历史库未启外键的场景）。
#[tauri::command]
pub fn project_unlink_asset(app: AppHandle, id: String) -> Result<(), String> {
    {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM project_asset_links WHERE from_asset = ?1 OR to_asset = ?1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM project_assets WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
    }
    emit_project_changed(&app);
    Ok(())
}
