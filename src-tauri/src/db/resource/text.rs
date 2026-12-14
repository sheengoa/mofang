// 资源库域 · 文本正文：列表预览（1 MB 截断）、详情全文（64 MB 上限）、
// 按内容粘贴读取（10 MB 上限）与正文写入（文件为唯一事实来源 + 版本留痕）。
// 自 db/resource.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 db::resource 模块头。
use super::*;

#[tauri::command]
pub async fn read_resource_text_preview(
    app: AppHandle,
    path: String,
) -> Result<ResourceTextPreview, String> {
    blocking_io(move || read_resource_text_preview_blocking(app, path)).await
}

/// read_resource_text_preview 的同步实现：命令壳经 blocking_io 卸载到阻塞线程池后调用（守卫规则 32）。
pub(crate) fn read_resource_text_preview_blocking(
    app: AppHandle,
    path: String,
) -> Result<ResourceTextPreview, String> {
    let path = resolve_resource_file_path(&app, &path)?;
    read_resource_text_preview_file(path)
}

/// 剪藏建档（新建/编辑资源）的文件标记预览：文件可落在磁盘任意位置
///（用户自选的外部路径），与资源库预览共用同一套「文本判定 + 1 MB 截断」
/// 口径（read_resource_text_preview_file），仅路径解析不同——不做资源库
/// 根约束，绝对路径直读（口径同 get_resource_file_thumbnail 的外部文件）。
#[tauri::command]
pub async fn read_stash_text_preview(path: String) -> Result<ResourceTextPreview, String> {
    blocking_io(move || read_stash_text_preview_blocking(path)).await
}

/// read_stash_text_preview 的同步实现：命令壳经 blocking_io 卸载到阻塞线程池后调用（守卫规则 32）。
pub(crate) fn read_stash_text_preview_blocking(path: String) -> Result<ResourceTextPreview, String> {
    let path = PathBuf::from(&path);
    if !path.is_absolute() {
        return Err("文件路径无效".to_string());
    }
    let metadata = std::fs::metadata(&path).map_err(|error| format!("读取文件失败: {error}"))?;
    if !metadata.is_file() {
        return Err("请选择一个文件".to_string());
    }
    read_resource_text_preview_file(path)
}

/// 详情页全文（与列表预览不同口径）：上限内整读，超上限报错由前端
/// 回退 1 MB 截断预览。
#[tauri::command]
pub async fn read_resource_text_detail(
    app: AppHandle,
    path: String,
) -> Result<ResourceTextPreview, String> {
    blocking_io(move || read_resource_text_detail_blocking(app, path)).await
}

/// read_resource_text_detail 的同步实现：命令壳经 blocking_io 卸载到阻塞线程池后调用（守卫规则 32）。
pub(crate) fn read_resource_text_detail_blocking(
    app: AppHandle,
    path: String,
) -> Result<ResourceTextPreview, String> {
    let path = resolve_resource_file_path(&app, &path)?;
    read_resource_text_detail_file(path)
}

/// 粘贴场景的文本文件大小上限；预览是给人看的用 1 MB，粘贴是完整使用
/// 内容，放宽到 10 MB，超出仍按文件粘贴。
pub(crate) const RESOURCE_TEXT_PASTE_LIMIT_BYTES: u64 = 10 * 1024 * 1024;

/// 读取资源库内文本文件的完整内容，供「文件承载的文本资源」按内容粘贴使用。
/// 路径必须是资源库内的文件；超过大小上限或内容不是有效 UTF-8 时返回错误，
/// 由前端回退为文件粘贴。
pub fn read_text_file_content_inner<R: Runtime>(
    app: &AppHandle<R>,
    path: &str,
) -> Result<String, String> {
    let target = resolve_resource_file_path(app, path)?;
    ensure_capped_file(&target, RESOURCE_TEXT_PASTE_LIMIT_BYTES, "文本文件超过 10 MB，无法按内容粘贴")?;
    std::fs::read_to_string(&target).map_err(|e| format!("读取文件失败: {e}"))
}

#[tauri::command]
pub async fn read_text_file_content(app: AppHandle, path: String) -> Result<String, String> {
    blocking_io(move || read_text_file_content_inner(&app, &path)).await
}

/// 保存资源详情页编辑后的文本正文。文件承载的文本是唯一事实来源；
/// 数据库记录（id 非空时）保存后归一为文件承载形态（type=file、
/// content=文件路径）。编辑不改动 sort_order，避免卡片在列表里跳位。
#[tauri::command]
pub async fn write_resource_text_content(
    app: AppHandle,
    path: String,
    content: String,
    id: Option<String>,
) -> Result<serde_json::Value, String> {
    blocking_io(move || {
        write_text_content_inner(&app, &path, &content, id, crate::db::text_version::VERSION_SOURCE_EDIT)
    })
    .await
}

/// 正文写入通道（应用内保存与版本还原共用）：写文件 + 记录归一 + 改动
/// 记录。edit 做正文规范化（trim + 补尾换行，与新建窗口写入路径一致）；
/// restore 原样写入版本快照——规范化会让还原后的文件内容偏离快照，
/// 下次列表懒对齐会误记一版「外部修改」。
pub(crate) fn write_text_content_inner<R: Runtime>(
    app: &AppHandle<R>,
    path: &str,
    content: &str,
    id: Option<String>,
    source: &str,
) -> Result<serde_json::Value, String> {
    let normalized = if source == crate::db::text_version::VERSION_SOURCE_RESTORE {
        content.to_string()
    } else {
        let trimmed = content.trim().to_string();
        if trimmed.is_empty() {
            return Err("内容不能为空".to_string());
        }
        format!("{trimmed}\n")
    };
    if normalized.trim().is_empty() {
        return Err("内容不能为空".to_string());
    }
    let target = resolve_resource_file_path(app, path)?;
    if !crate::media::media_kind::is_text_extension(&target) && !crate::media::media_kind::is_probably_text_file(&target) {
        return Err("当前文件不是可编辑的文本文件".to_string());
    }
    ensure_capped_file(&target, QUICK_INPUT_TEXT_PREVIEW_LIMIT_BYTES, "文本内容不能超过 1 MB")?;
    // 写入前读旧内容：仅用于版本链为空时补记「首次入库」版（改动记录
    // 是附属能力，读取失败不阻断保存）。
    let prior_content = if id.is_some() {
        std::fs::read_to_string(&target).ok()
    } else {
        None
    };
    // 与新建窗口写入路径保持一致：正文末尾补一个换行。
    std::fs::write(&target, &normalized)
        .map_err(|e| format!("写入资源文件失败: {e}"))?;

    // 保存后记录归一为文件承载形态：粘贴/拖出/预览统一经文件读取，永远
    // 拿到最新内容。此前曾把 type 重分类为 text/link 并把全文写进 content，
    // 记录从此以 DB 副本取材——外部编辑文件后粘贴与详情页都是过期内容，
    // 径向菜单的文件拖出也随之失效；存量降级行由启动迁移
    // normalize_file_backed_text_records 归一。
    let path_text = target.to_string_lossy().to_string();
    if let Some(id) = id.as_deref() {
        let update_result = {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE clipboard_records SET type = 'file', content = ?1 WHERE id = ?2",
                params![&path_text, id],
            )
            .map_err(|e| e.to_string())
        };
        if let Err(error) = update_result {
            return Err(format!("更新资源记录失败: {error}"));
        }
        // 落盘成功后记版；记版失败只留痕不阻断保存。
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().map_err(|e| e.to_string())?;
            if let Err(error) = crate::db::text_version::record_versions_after_write(
                &conn,
                id,
                prior_content.as_deref(),
                &normalized,
                source,
            ) {
                log::warn!("记录文本改动版本失败: {error}");
            }
        }
    }
    let _ = app.emit("resource-groups-changed", ());
    Ok(serde_json::json!({
        "content": path_text,
        "record_type": "file",
    }))
}

/// 启动归一：修复历史「详情页编辑降级」的资源记录。write_resource_text_content
/// 曾把文件承载文本资源的 type 重分类为 text/link、content 换成全文副本，
/// 导致粘贴/拖出/预览绕过文件，外部编辑文件后各处取到过期内容。凡
/// resource_path 指向存在的文本扩展名文件的记录，统一归一为文件承载形态
/// （type='file'、content=文件路径）。幂等，随 ensure_schema 每次启动执行；
/// 返回归一条数（供测试断言）。
pub(crate) fn normalize_file_backed_text_records(conn: &Connection) -> usize {
    let rows: Vec<(String, String)> = match conn
        .prepare(
            "SELECT id, resource_path FROM clipboard_records
             WHERE storage_mode = 'resource'
               AND type IN ('text', 'link')
               AND COALESCE(resource_path, '') <> ''",
        )
        .and_then(|mut stmt| {
            stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map(|rows| rows.filter_map(|row| row.ok()).collect())
        }) {
        Ok(rows) => rows,
        Err(error) => {
            log::warn!("扫描待归一的文件承载文本记录失败: {error}");
            return 0;
        }
    };
    let mut normalized = 0;
    for (id, path_text) in rows {
        let path = PathBuf::from(&path_text);
        if !crate::media::media_kind::is_text_extension(&path) || !path.is_file() {
            continue;
        }
        match conn.execute(
            "UPDATE clipboard_records SET type = 'file', content = ?1 WHERE id = ?2",
            params![&path_text, &id],
        ) {
            Ok(updated) if updated > 0 => normalized += 1,
            Ok(_) => {}
            Err(error) => log::warn!("归一文件承载文本记录 {id} 失败: {error}"),
        }
    }
    if normalized > 0 {
        log::info!("已归一 {normalized} 条编辑降级的文件承载文本记录");
    }
    normalized
}
