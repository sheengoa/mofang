// 资源库域 · 列表与搜索：中间行结构、列表查询（过滤/排序/分页，文件 stat
// 延迟到返回页）、正文搜索缓存、整组使用触达。
// 自 db/resource.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 db::resource 模块头。
use super::*;

/// 资源列表查询的中间行：只承载过滤与排序所需的标量字段。完整 JSON 组装
/// 与文件 stat 延迟到分页之后，仅对返回页（≤limit 行）执行——原先全量
/// 构建 JSON + 逐行 stat，数万文件的库每次查询都是十万级系统调用。
pub(crate) struct ResourceRow {
    id: String,
    record_type: String,
    content: String,
    source_app: String,
    created_at: String,
    user_api_key: i64,
    group_name: String,
    attachments: String,
    storage_mode: String,
    resource_path: String,
    path: Option<PathBuf>,
    relative_path: Option<String>,
    folder: Option<String>,
    sort_order: f64,
    resource_note: String,
    use_count: i64,
    touched_ms: i64,
    last_used_at: String,
    resource_external: i64,
    pinned: i64,
    resource_missing: i64,
    /// 平铺标签（名称列表，NOCASE 排序）。查询时从 record_tags 一次性
    /// 合并（见 get_resource_records_inner），构造行时置空。
    tags: Vec<String>,
    /// 图内文字（OCR 提取，ocr.rs 后台回填）：参与搜索命中，不进列表
    /// 载荷（纯检索维度，卡片与详情不展示）。
    ocr_text: String,
    /// 语音转写（transcribe.rs 后台回填，2026-12-04）：音频/视频的本地
    /// whisper 转写文本。与 ocr_text 同口径——参与搜索命中，不进载荷。
    transcript_text: String,
}

pub(crate) fn resource_record_value(
    mut value: serde_json::Value,
    root: &Path,
    path: Option<&Path>,
    media_kind: &str,
    managed: bool,
) -> serde_json::Value {
    let group =
        path.and_then(|path| resource_group_for_path(root, path.to_string_lossy().as_ref()));
    let folder =
        path.and_then(|path| resource_folder_for_path(root, path.to_string_lossy().as_ref()));
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "resource_group".to_string(),
            group
                .clone()
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null),
        );
        object.insert(
            "resource_folder".to_string(),
            folder
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null),
        );
        object.insert(
            "resource_kind".to_string(),
            serde_json::Value::String(media_kind.to_string()),
        );
        object.insert(
            "resource_managed".to_string(),
            serde_json::Value::Bool(managed),
        );
        if let Some(path) = path {
            if let Ok(relative_path) = path.strip_prefix(root) {
                object.insert(
                    "resource_relative_path".to_string(),
                    serde_json::Value::String(relative_path.to_string_lossy().to_string()),
                );
            }
            if let Ok(metadata) = std::fs::metadata(path) {
                object.insert(
                    "resource_file_size".to_string(),
                    serde_json::Value::Number(metadata.len().into()),
                );
                // 媒体版本（修改毫秒）：前端媒体 URL 与进程内缓存键携带它，
                // 文件被覆盖保存后版本变化，各缓存层随之失效（与缩略图
                // 缓存「路径+大小+修改时间」键同一口径）。复用本次 stat，
                // 不增加查询路径的系统调用。仅对返回页执行，实时性保留。
                if let Ok(modified) = metadata.modified() {
                    let millis = modified
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|duration| duration.as_millis() as u64)
                        .unwrap_or(0);
                    object.insert(
                        "resource_modified".to_string(),
                        serde_json::Value::Number(millis.into()),
                    );
                }
            }
        }
    }
    value
}

// ── 资源搜索正文匹配 ──

/// 搜索正文的单文件读取上限，与文本预览同档（1 MB）。搜索是高频交互，
/// 超限文件正文不参与匹配（路径/备注仍可命中）。不采用「读前 N 字节」
/// 的截断——截断会让后文实际存在却搜不到，正是本功能要根除的假阴性。
const RESOURCE_SEARCH_TEXT_LIMIT_BYTES: u64 = QUICK_INPUT_TEXT_PREVIEW_LIMIT_BYTES;

/// 正文缓存条目上限：超出整表清空。缓存只做加速，重建是一次性读盘，
/// 不值得为此维护精确 LRU。
const RESOURCE_SEARCH_TEXT_CACHE_LIMIT: usize = 4096;

/// 正文缓存键：路径 + 大小 + 修改毫秒（与缩略图缓存「路径+大小+修改
/// 时间」同口径）。外部程序改写文件后旧键自然失效——不存在索引漂移，
/// 搜索永远对当前文件内容负责（用户诉求：内容实际存在必须能搜到）。
#[derive(PartialEq, Eq, Hash)]
struct ResourceSearchTextKey {
    path: String,
    size: u64,
    modified_ms: i64,
}

static RESOURCE_SEARCH_TEXT_CACHE: OnceLock<Mutex<HashMap<ResourceSearchTextKey, Option<String>>>> =
    OnceLock::new();

/// 读文件承载文本的搜索正文（小写化，调用方的查询词已小写）。None 为
/// 负缓存（超限/读失败/非 UTF-8），避免坏文件每次搜索都重读。
fn resource_search_text_lower(path: &Path) -> Option<String> {
    let metadata = std::fs::metadata(path).ok()?;
    let size = metadata.len();
    if size > RESOURCE_SEARCH_TEXT_LIMIT_BYTES {
        return None;
    }
    let modified_ms = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default();
    let key = ResourceSearchTextKey {
        path: path.to_string_lossy().into_owned(),
        size,
        modified_ms,
    };
    let cache = RESOURCE_SEARCH_TEXT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut guard) = cache.lock() else {
        return None;
    };
    if let Some(cached) = guard.get(&key) {
        return cached.clone();
    }
    let content = std::fs::read_to_string(path)
        .ok()
        .map(|text| text.to_lowercase());
    if guard.len() >= RESOURCE_SEARCH_TEXT_CACHE_LIMIT {
        guard.clear();
    }
    guard.insert(key, content.clone());
    content
}

/// 单条资源记录的搜索匹配：content/路径/备注四字段之外，文件承载文本
/// 的磁盘正文也参与匹配。数据库 content 对文件承载记录只存路径（文件
/// 是唯一事实来源，启动归一与详情页编辑都会把 content 归一为路径），
/// 正文唯一存在于磁盘——此前不读文件，正文句中关键词搜不到，且「刚
/// 入库能搜到（content 暂存全文）、重启归一或编辑后搜不到」，即搜索
/// 时灵时不灵的根因。
pub(crate) fn resource_row_matches_query(record: &ResourceRow, query: &str) -> bool {
    if [
        record.content.as_str(),
        record.resource_path.as_str(),
        record.relative_path.as_deref().unwrap_or_default(),
        record.resource_note.as_str(),
        record.ocr_text.as_str(),
        record.transcript_text.as_str(),
    ]
    .iter()
    .any(|value| value.to_lowercase().contains(query))
    {
        return true;
    }
    // 标签名参与匹配：搜「灵感」能命中挂着「灵感」标签的资源。标签
    // 已随行在内存，零额外开销，排在正文 IO 之前。
    if record
        .tags
        .iter()
        .any(|tag| tag.to_lowercase().contains(query))
    {
        return true;
    }
    // 四字段未命中才读正文：已命中的记录不付 IO。仅文本扩展名文件参与
    // （图片/音视频没有可搜正文）；正文按当前文件内容实时匹配，检索结果
    // 不存在索引过期问题。
    record
        .path
        .as_deref()
        .filter(|path| crate::media::media_kind::is_text_extension(path))
        .and_then(resource_search_text_lower)
        .is_some_and(|content| content.contains(query))
}

pub(crate) fn get_resource_records_inner<R: Runtime>(
    app: &AppHandle<R>,
    search: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
    resource_group: Option<String>,
    sort_by: Option<String>,
    tag: Option<String>,
) -> Result<Vec<serde_json::Value>, String> {
    let resource_root = get_resource_library_dir(app);
    let normalized_folder = resource_group
        .as_deref()
        .map(|folder| normalize_resource_folder_path(Some(folder)))
        .transpose()?;

    let database_records = {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                // 所有列一律 COALESCE：个别脏行（历史数据/旧版回插）不得
                // 让整个列表命令失败。
                "SELECT id, COALESCE(type, 'file'), COALESCE(content, ''),
                        COALESCE(source_app, ''), COALESCE(created_at, ''),
                        CAST(COALESCE(user_api_key, 0) AS INTEGER), COALESCE(group_name, ''),
                        COALESCE(attachments, '[]'), COALESCE(storage_mode, 'resource'),
                        COALESCE(resource_path, ''),
                        CAST(COALESCE(sort_order, 0) AS REAL),
                        COALESCE(resource_note, ''),
                        CAST(COALESCE(use_count, 0) AS INTEGER),
                        CAST(COALESCE(touched_ms, 0) AS INTEGER),
                        COALESCE(last_used_at, ''),
                        CAST(COALESCE(resource_external, 0) AS INTEGER),
                        CAST(COALESCE(pinned, 0) AS INTEGER),
                        CAST(COALESCE(resource_missing, 0) AS INTEGER),
                        COALESCE(ocr_text, ''),
                        COALESCE(transcript_text, '')
                 FROM clipboard_records
                 WHERE storage_mode = 'resource'",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let id = row.get::<_, String>(0)?;
                let record_type = row.get::<_, String>(1)?;
                let content = row.get::<_, String>(2)?;
                let source_app = row.get::<_, String>(3)?;
                let created_at = row.get::<_, String>(4)?;
                let user_api_key = row.get::<_, i64>(5)?;
                let group_name = row.get::<_, String>(6)?;
                let attachments = row.get::<_, String>(7)?;
                let storage_mode = row.get::<_, String>(8)?;
                let resource_path = row.get::<_, String>(9)?;
                let sort_order = row.get::<_, f64>(10)?;
                let resource_note = row.get::<_, String>(11)?;
                let use_count = row.get::<_, i64>(12)?;
                let touched_ms = row.get::<_, i64>(13)?;
                let last_used_at = row.get::<_, String>(14)?;
                let resource_external = row.get::<_, i64>(15)?;
                let pinned = row.get::<_, i64>(16)?;
                let resource_missing = row.get::<_, i64>(17)?;
                let ocr_text = row.get::<_, String>(18)?;
                let transcript_text = row.get::<_, String>(19)?;

                let path = if resource_path.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(&resource_path))
                };
                let relative_path = path
                    .as_ref()
                    .and_then(|path| path.strip_prefix(&resource_root).ok())
                    .map(|relative| relative.to_string_lossy().to_string());
                let folder = path.as_ref().and_then(|path| {
                    resource_folder_for_path(&resource_root, path.to_string_lossy().as_ref())
                });
                Ok(ResourceRow {
                    id,
                    record_type,
                    content,
                    source_app,
                    created_at,
                    user_api_key,
                    group_name,
                    attachments,
                    storage_mode,
                    resource_path,
                    path,
                    relative_path,
                    folder,
                    sort_order,
                    resource_note,
                    use_count,
                    touched_ms,
                    last_used_at,
                    resource_external,
                    pinned,
                    resource_missing,
                    tags: Vec::new(),
                    ocr_text,
                    transcript_text,
                })
            })
            .map_err(|e| e.to_string())?;
        // 标签合并：全库映射一次读出，按 id 贴回（同持锁块内完成，
        // 不为标签二次拿锁）。无标签记录不进映射，保持空 Vec。
        let mut records: Vec<ResourceRow> = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let mut tags_map = crate::db::tags::record_tags_map(&conn)?;
        for record in &mut records {
            if let Some(tags) = tags_map.remove(&record.id) {
                record.tags = tags;
            }
        }
        records
    };

    let query = search
        .as_deref()
        .map(str::trim)
        .filter(|query| !query.is_empty())
        .map(str::to_lowercase);
    // 标签过滤：精确匹配（大小写不敏感）。与分组/搜索同层后端过滤。
    let tag_lower = tag
        .as_deref()
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_lowercase);
    let mut matches: Vec<ResourceRow> = database_records
        .into_iter()
        .filter(|record| {
            let matches_folder = normalized_folder.as_deref().map_or(true, |folder| {
                let record_folder = record.folder.as_deref();
                if folder.is_empty() {
                    record_folder == Some("")
                } else {
                    record_folder.is_some_and(|current| {
                        current == folder
                            || current
                                .strip_prefix(folder)
                                .is_some_and(|rest| rest.starts_with('/'))
                    })
                }
            });
            if !matches_folder {
                return false;
            }
            if let Some(tag) = tag_lower.as_deref() {
                if !record
                    .tags
                    .iter()
                    .any(|name| name.to_lowercase() == tag)
                {
                    return false;
                }
            }
            query
                .as_deref()
                .map_or(true, |query| resource_row_matches_query(record, query))
        })
        .collect();

    // 排序键与 clipboard_order_clause 同语义。
    let effective_ms = |record: &ResourceRow| (record.touched_ms as f64).max(record.sort_order);
    matches.sort_by(|left, right| {
        let ordering = match sort_by.as_deref() {
            Some("count") => (left.use_count == 0)
                .cmp(&(right.use_count == 0))
                .then_with(|| right.use_count.cmp(&left.use_count))
                .then_with(|| effective_ms(right).total_cmp(&effective_ms(left))),
            Some("recent") => effective_ms(right).total_cmp(&effective_ms(left)),
            _ => right
                .sort_order
                .partial_cmp(&left.sort_order)
                .unwrap_or(std::cmp::Ordering::Equal),
        };
        ordering.then_with(|| left.id.cmp(&right.id))
    });

    let offset = offset.unwrap_or(0) as usize;
    let limit = limit.unwrap_or(200) as usize;

    // 幽灵清退已移出查询路径：启动对账（sync_resource_library）与监听
    // 删除事件（forget_resource_records）负责「文件不在，记录不留」。
    Ok(matches
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|record| {
            // managed 语义：应用内保存的记录 true；对账/监听发现的外部
            // 文件 false（文本详情保存直接写路径）。
            let managed = record.resource_external == 0;
            let media_kind = if record.record_type == "image" {
                "image"
            } else if record.record_type == "file" {
                record
                    .path
                    .as_deref()
                    .map(resource_media_kind_for_path)
                    .unwrap_or("file")
            } else {
                "text"
            };
            let value = clipboard_record_json(
                record.id,
                record.record_type,
                record.content,
                record.source_app,
                record.created_at,
                record.user_api_key,
                record.group_name,
                record.attachments,
                record.storage_mode,
                record.resource_path,
                record.use_count,
                record.last_used_at,
                record.pinned,
            );
            let mut value = resource_record_value(
                value,
                &resource_root,
                record.path.as_deref(),
                media_kind,
                managed,
            );
            value["resource_note"] = serde_json::Value::String(record.resource_note);
            // 缺失事实字段：对账/监听结算时持久化，卡片只做渲染分支。
            value["resource_missing"] = serde_json::Value::Bool(record.resource_missing != 0);
            value["tags"] = serde_json::Value::Array(
                record.tags.into_iter().map(serde_json::Value::String).collect(),
            );
            value
        })
        .collect())
}

/// 记录资源分组整组使用的使用时间：整组拖出与整组粘贴同口径，
/// 分组（含子分组）下的全部资源记录一次计入「最近使用」。
/// 自动发现（未入库）的文件按文件路径去重后补建入库再计入，避免同一
/// 文件出现两行。需在持有数据库锁之前读取资源库根目录（内部会再次加锁
/// 读取设置）。
pub(crate) fn touch_resource_group_usage_internal<R: Runtime>(
    app: &AppHandle<R>,
    group: &str,
) -> Result<(), String> {
    let folder = normalize_resource_folder_path(Some(group))?;
    let root = get_resource_library_dir(app);
    let in_group = |record_folder: Option<String>| -> bool {
        let Some(record_folder) = record_folder else {
            return false;
        };
        if folder.is_empty() {
            record_folder.is_empty()
        } else {
            record_folder == folder
                || record_folder
                    .strip_prefix(folder.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        }
    };
    // 分组内未入库的文件：库中无对应行，稍后补建再写使用时间。只扫目标
    // 分组子目录，不再全库递归——整组粘贴/拖出是高频操作，全库扫描是它
    // 最大的可避免开销。未分组语义即库根一级文件，非递归列出与旧的全库
    // 扫描后按空文件夹过滤等价。
    let mut discovered: Vec<(String, PathBuf)> = Vec::new();
    if folder.is_empty() {
        if let Ok(read_dir) = std::fs::read_dir(&root) {
            for entry in read_dir.flatten() {
                let path = entry.path();
                if !entry.file_type().is_ok_and(|file_type| file_type.is_file())
                    || is_ignored_resource_file(&path)
                {
                    continue;
                }
                discovered.push((resource_file_id(&path), path));
            }
        }
    } else {
        for entry in scan_resource_files_under(&root, &root.join(&folder)) {
            discovered.push((resource_file_id(&entry.path), entry.path.clone()));
        }
    }
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, resource_path FROM clipboard_records
             WHERE storage_mode = 'resource'
               AND COALESCE(resource_path, '') <> ''",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let mut ids = Vec::new();
    let mut known_paths: HashSet<PathBuf> = HashSet::new();
    for row in rows {
        let (id, resource_path) = row.map_err(|e| e.to_string())?;
        known_paths.insert(resource_path_key(Path::new(&resource_path)));
        if in_group(resource_folder_for_path(&root, &resource_path)) {
            ids.push(id);
        }
    }
    drop(stmt);
    let now = now_rfc3339();
    let mut touched = false;
    for id in &ids {
        let changed = conn
            .execute(
                "UPDATE clipboard_records SET last_used_at = ?1 WHERE id = ?2",
                params![&now, id],
            )
            .map_err(|e| e.to_string())?;
        touched |= changed > 0;
    }
    for (id, path) in &discovered {
        // 路径已有记录（不同 id）的文件不再补建，其记录已在上面按分组更新。
        if known_paths.contains(&resource_path_key(path)) {
            continue;
        }
        let path_text = path.to_string_lossy();
        let changed = conn
            .execute(
                "INSERT INTO clipboard_records
                 (id, type, content, source_app, created_at, storage_mode, resource_path, last_used_at)
                 VALUES (?1, 'file', ?2, '', ?3, 'resource', ?2, ?3)",
                params![id, path_text, &now],
            )
            .map_err(|e| e.to_string())?;
        touched |= changed > 0;
    }
    emit_usage_updated(app, &ids, touched);
    Ok(())
}
