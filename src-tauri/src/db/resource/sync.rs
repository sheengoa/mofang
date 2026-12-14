// 资源库域 · 全量对账与外部发现：启动/切库对账（补录、清退、按名复活）、
// 监听发现补建、漂移 id 纠偏与 resource-file id 级联改写、外部删除清退。
// 自 db/resource.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 db::resource 模块头。
use super::*;

/// 资源库全量对账：以磁盘为准一次性同步索引——补录缺失文件、清退幽灵
/// 记录（文件已被外部删除）。在应用启动、库路径切换与 resource_watch
/// 周期兜底对账时执行；运行期的常规增删由 resource_watch 增量上报。
/// 查询路径不得再做全目录扫描与逐行
/// stat——那是大库（数万文件）每次切换/搜索都卡顿的根源。
/// 返回 `(补录条数, 清退条数)`——周期对账方（resource_watch）据此决定
/// 是否广播前端刷新；补录含按名复活（记录对新路径从无到有），清退条数
/// 只认实际转存回收站成功的条数。安全阀中止与中途失败不冒充实清退：
/// 按 `(0, max(清退成功数, 已标记条数))` 返回，让缺失标记的变化同样能
/// 触发刷新（标记当天可见，不得静默）。
pub fn sync_resource_library<R: Runtime>(app: &AppHandle<R>) -> (usize, usize) {
    let root = get_resource_library_dir(app);
    let entries = scan_resource_files(&root);
    // 扫描结果为空 = 库目录缺失/不可读，或整库确已被外部清空。前者是
    // 故障状态：此时清退会把全部记录一次性删光（历史事故反复发生），
    // 宁可把死记录留到下次正常扫描再处理，也绝不对空扫描做清退。
    // 库里本就无资源记录（全新安装/已清空）则无事可保护，静默返回——
    // 周期对账下此状态常态存在，告警只该出现在「有记录却无法核对」时。
    if entries.is_empty() {
        let has_records = {
            let state = app.state::<DbState>();
            let Ok(conn) = state.conn.lock() else {
                return (0, 0);
            };
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM clipboard_records WHERE storage_mode = 'resource')",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|exists| exists != 0)
            .unwrap_or(true)
        };
        if has_records {
            log::warn!("资源库扫描结果为空，跳过本次对账清退与补录");
        }
        return (0, 0);
    }

    // 全量对账可能是启动或监听漏事件后的唯一恢复机会。先把缺失记录与磁盘现存文件
    // 做保守的一对一重定向，再进入幽灵清理/新文件补录，避免旧元数据被回收后丢失。
    let missing_paths = {
        let state = app.state::<DbState>();
        let Ok(conn) = state.conn.lock() else {
            return (0, 0);
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT resource_path FROM clipboard_records
             WHERE storage_mode = 'resource'
               AND COALESCE(resource_path, '') <> ''",
        ) else {
            return (0, 0);
        };
        let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
            return (0, 0);
        };
        rows.flatten()
            .map(PathBuf::from)
            .filter(|path| path.starts_with(&root) && !path.exists())
            .collect::<Vec<_>>()
    };
    if !missing_paths.is_empty() {
        let arrived_paths: Vec<PathBuf> = entries.iter().map(|entry| entry.path.clone()).collect();
        relocate_resource_records(app, &missing_paths, &arrived_paths);
    }

    let state = app.state::<DbState>();
    let Ok(conn) = state.conn.lock() else {
        return (0, 0);
    };

    let scanned_keys: HashSet<PathBuf> =
        entries.iter().map(|entry| resource_path_key(&entry.path)).collect();

    // 幽灵清退：库内文件已不存在（且不在本次扫描结果中）的记录移除，
    // 与原查询路径的「文件不在，记录不留」语义一致。
    let mut removable: Vec<(String, String)> = Vec::new();
    // 缺失标志持久化：拟清退（含安全阀中止保留在列表的）置 1，文件回归
    // 的清 0——安全阀保命不清退，但「文件缺失」必须当天可见，不得静默。
    let mut missing_flag_updates: Vec<(String, i64)> = Vec::new();
    {
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, resource_path, COALESCE(resource_missing, 0) FROM clipboard_records
             WHERE storage_mode = 'resource'",
        ) else {
            return (0, 0);
        };
        let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        }) else {
            return (0, 0);
        };
        for row in rows.flatten() {
            let (id, path_text, current_missing) = row;
            let path = PathBuf::from(&path_text);
            if !path.starts_with(&root) {
                continue;
            }
            let missing_now = !scanned_keys.contains(&resource_path_key(&path));
            if missing_now {
                if current_missing == 0 {
                    missing_flag_updates.push((id.clone(), 1));
                }
                removable.push((id, path_text));
            } else if current_missing != 0 {
                missing_flag_updates.push((id, 0));
            }
        }
    }
    for (id, missing) in &missing_flag_updates {
        let _ = conn.execute(
            "UPDATE clipboard_records SET resource_missing = ?1 WHERE id = ?2",
            params![*missing, id],
        );
    }
    // 批量清退安全阀：单次拟清退达到 10 条且占资源记录总数一半以上时，
    // 按异常处理（外接目录卸载、扫描口径变化、目录被外部整移等），中止
    // 本次清退并告警。正常使用不可能一轮删掉半个库；真要批量清理走应用
    // 内删除/彻底删除，那里有确认弹窗与回收站兜底。
    let total_resource_records: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM clipboard_records WHERE storage_mode = 'resource'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if removable.len() >= 10 && (removable.len() as i64) * 2 >= total_resource_records {
        log::error!(
            "资源库对账触发批量清退安全阀：本次拟清退 {}/{} 条已中止，请检查库目录与挂载状态",
            removable.len(),
            total_resource_records
        );
        // 中止即零清退，但缺失标记已落库——按 (0, 已标记条数) 返回让
        // 周期对账方广播刷新，前端才能当天显示「文件缺失」徽标（不得静默）。
        return (0, missing_flag_updates.len());
    }
    // 清退即入桶：被清退记录整行转入应用内回收站（而非直接删除），
    // 用户可在回收站查看/恢复/彻底删除；配合三态恢复如实提示文件缺失。
    // 计数只认实际归档成功的条数——虚报候选数会把「每轮清退同样 N 条
    // 却永不收敛」的异常掩盖成正常日志（按名复活劫持事故的掩盖层）。
    let mut total_removed = 0usize;
    for (id, path) in &removable {
        match archive_resource_record_to_trash(&conn, &root, id, path) {
            Ok(()) => total_removed += 1,
            Err(error) => log::error!("对账清退转存回收站失败（{id}）: {error}"),
        }
    }

    // 补录：应用未运行期间放入库的文件按扫描语义入库——created_at 取文件
    // 修改时间、sort_order 取修改毫秒，与原「查询内扫描合并」的排序一致。
    // （运行期由监听补建的记录仍是发现时刻置顶，语义分工不变。）
    let mut known: HashSet<PathBuf> = {
        let Ok(mut stmt) = conn.prepare(
            "SELECT resource_path FROM clipboard_records
             WHERE storage_mode = 'resource'
               AND COALESCE(resource_path, '') <> ''",
        ) else {
            // 中途失败：清退数与标记数取较大者作刷新信号（文档契约）。
            return (0, total_removed.max(missing_flag_updates.len()));
        };
        let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
            return (0, total_removed.max(missing_flag_updates.len()));
        };
        rows.flatten().map(|p| resource_path_key(Path::new(&p))).collect()
    };
    let mut added = 0;
    for entry in &entries {
        let key = resource_path_key(&entry.path);
        if known.contains(&key) {
            continue;
        }
        // 同名文件重新出现：复活回收站原记录（清退转存兜底的另一半），
        // 避免把重新收集的内容建成指向新位置的孤儿重复行。复活也计入
        // 补录数——记录对新路径从无到有，与新建同为「该文件可显示了」
        // 的刷新信号；不计会让纯复活轮次返回 (0,0)，周期对账方不广播，
        // UI 停在旧列表直到下一次自然重载。
        if restore_trash_record_matching_name(&conn, &root, &entry.path) {
            known.insert(key);
            added += 1;
            continue;
        }
        let path_text = entry.path.to_string_lossy().to_string();
        let record_id = resource_file_id(&entry.path);
        let insert_sql = "INSERT OR IGNORE INTO clipboard_records
             (id, type, content, source_app, created_at, group_name, attachments,
              storage_mode, resource_path, sort_order, use_count, resource_external)
             VALUES (?1, 'file', ?2, '', ?3, ?4, '[]', 'resource', ?2, ?5, 0, 1)";
        let insert_params = params![
            &record_id,
            path_text,
            entry.modified_at,
            entry.group,
            entry.sort_order
        ];
        let mut inserted = conn.execute(insert_sql, insert_params);
        if inserted == Ok(0) {
            // INSERT OR IGNORE 静默吞掉的主键冲突：历史漂移行仍占用按路径
            // 派生的 id（其 resource_path 已改指他处）。先纠偏腾位再重试
            // 一次——运行期自愈，不等下次启动（真实事故：应用内改名后
            // 重建同名文件，周期对账每轮撞 id 静默跳过，文件永不显示）。
            if realign_drifted_resource_id(&conn, &record_id) {
                let retry_params = params![
                    &record_id,
                    path_text,
                    entry.modified_at,
                    entry.group,
                    entry.sort_order
                ];
                inserted = conn.execute(insert_sql, retry_params);
            } else {
                log::warn!(
                    "资源补录撞上无法纠偏的既有 id，本文件暂不入库（下次启动纠偏后由对账补录）: {}",
                    entry.path.display()
                );
            }
        }
        if let Ok(count) = inserted {
            if count > 0 {
                known.insert(key);
                added += count;
            }
        }
    }
    drop(conn);
    if added > 0 || total_removed > 0 {
        bump_resource_library_revision();
        log::info!("资源库对账完成：补录 {added} 条，清退 {total_removed} 条");
    }
    (added, total_removed)
}

/// 按路径移除资源记录（监听到外部删除时调用）：文件不在，记录不留。
/// 目录型路径连带整棵子树——外部删除/移出目录时事件只报目录本身，
/// 旧实现精确匹配会让目录下全部记录变成孤儿（分组 0 条、详情 404）。
/// 路径比较经组件级前缀匹配，分隔符与尾部形态差异不影响命中。
/// 文件重新入库时优先"复活"回收站里文件已丢失的同名记录：按回收站
/// file_name 精确等值匹配（NOCASE、最近归档优先），复活行精确落位到
/// 触发复活的新文件（元数据保留、id/路径/分组级联改写）——重新收集
/// 的内容自动回到原记录，不产生孤儿重复行。返回 true 表示已复活一条，
/// 调用方跳过新建。
///
/// 匹配必须是「文件名等值」而非「路径后缀」（旧实现
/// substr(original_path, -length(新名)) 比较）：后缀比较下，新文件名只
/// 要恰好是任何已归档路径的尾部——AI 工具散列前缀名裁短
/// （reczz28YdCC7mOs0_11.12ai1.mp4 → 11.12ai1.mp4）、提示词文件名改短
/// （移除…锐化。.png → 。.png）、新文件 1.png 撞历史 01.png——就会被
/// 无关的回收站行劫持：复活行经主动恢复流程找不到旧文件，只能带旧
/// 路径以「仅元数据」形态回库（resource_missing=1 指向不存在路径），
/// 真实文件反而不再建记录，文件从此在列表上不可见；且「归档→复活」
/// 在周期对账里每轮循环往复永不收敛（真实事故：对账每分钟报
/// 「清退 2 条」，两个改名文件数周不可见）。
pub(crate) fn restore_trash_record_matching_name(
    conn: &rusqlite::Connection,
    library_root: &Path,
    new_path: &Path,
) -> bool {
    crate::db::trash::revive_trash_record_onto_path(conn, library_root, new_path)
}

/// 纠偏一条 id 与 resource_path 错位的漂移记录（id 内嵌旧路径、
/// resource_path 已改指他处）：以 resource_path 为准改写 id 并随迁
/// API Key 标签。漂移行的双重危害——以 id 提取路径的操作（删除暂存、
/// 按 id 解析）永远指向旧位置；新文件落回 id 内嵌的旧路径时，按路径
/// 派生的入库 id 撞上漂移行、INSERT OR IGNORE 静默吞掉主键冲突，文件
/// 从此永不显示（真实事故：应用内改名后重建同名文件不出现）。目标 id
/// 已被占用（含 Windows 大小写变体双行）时放弃本行返回 false，数据
/// 无损。启动纠偏（ensure_schema）与入库撞 id 自愈（sync 补录/监听
/// 补建）共用本实现。仅 resource-file 形态且确实错位的行可纠。
pub(crate) fn realign_drifted_resource_id(conn: &Connection, drifted_id: &str) -> bool {
    // 仅 resource-file 形态可纠：uuid 等用户侧 id 不是路径派生的，改写会
    // 劫持记录身份（前端内存记录、按 id 引用的操作全部失联）。
    if !drifted_id.starts_with(RESOURCE_FILE_ID_PREFIX) {
        return false;
    }
    let Ok(resource_path): Result<String, rusqlite::Error> = conn.query_row(
        "SELECT resource_path FROM clipboard_records
         WHERE id = ?1 AND storage_mode = 'resource'
           AND COALESCE(resource_path, '') <> ''",
        params![drifted_id],
        |row| row.get(0),
    ) else {
        return false;
    };
    let aligned_id = resource_file_id(Path::new(&resource_path));
    if aligned_id == drifted_id {
        return false;
    }
    let occupied: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM clipboard_records WHERE id = ?1)",
            params![&aligned_id],
            |row| row.get::<_, i64>(0),
        )
        .unwrap_or(1)
        != 0;
    if occupied {
        return false;
    }
    if conn
        .execute(
            "UPDATE clipboard_records SET id = ?1 WHERE id = ?2",
            params![&aligned_id, drifted_id],
        )
        .is_err()
    {
        return false;
    }
    // 标签随迁；新 id 已有标签行（主键冲突）时清理旧标签行，防孤儿。
    if conn
        .execute(
            "UPDATE api_key_labels SET record_id = ?1 WHERE record_id = ?2",
            params![&aligned_id, drifted_id],
        )
        .is_err()
    {
        let _ = conn.execute(
            "DELETE FROM api_key_labels WHERE record_id = ?1",
            params![drifted_id],
        );
    }
    true
}

/// 应用内改路径（单文件改名/多选移动/分组级操作）后把 resource-file
/// 形态 id 级联改写到新路径：与外部重定向（relocate）、回收站恢复、
/// 缺失追溯同一语义——路径变化必须连 id 一起改写，否则 id 内嵌旧路径
/// 成为漂移行（危害见 realign_drifted_resource_id 注释）。调用时机：
/// 行的 resource_path 列已更新到 new_path 之后。非该形态 id（uuid 等
/// 用户侧标识）原样返回；目标 id 被同径幽灵行（指向新路径的过期行，
/// 文件此刻已真实存在于新路径）占用时先让位，被指向别处的漂移行占用
/// 时先纠偏腾位；改写仍失败则保持旧 id 返回（数据无损，启动纠偏与
/// 入库自愈兜底），调用方照常完成本次路径变更。返回行当前生效的 id。
pub(crate) fn swap_resource_file_id(conn: &Connection, id: &str, new_path: &Path) -> String {
    if !id.starts_with(RESOURCE_FILE_ID_PREFIX) {
        return id.to_string();
    }
    let final_id = resource_file_id(new_path);
    if final_id == id {
        return final_id;
    }
    let _ = conn.execute(
        "DELETE FROM clipboard_records
         WHERE storage_mode = 'resource' AND resource_path = ?1 AND id != ?2",
        params![new_path.to_string_lossy(), id],
    );
    realign_drifted_resource_id(conn, &final_id);
    if conn
        .execute(
            "UPDATE clipboard_records SET id = ?1 WHERE id = ?2",
            params![&final_id, id],
        )
        .is_err()
    {
        log::warn!("资源记录 id 级联改写失败，保持旧 id（启动纠偏兜底）: {id} -> {final_id}");
        return id.to_string();
    }
    if let Err(error) = conn.execute(
        "UPDATE api_key_labels SET record_id = ?1 WHERE record_id = ?2",
        params![&final_id, id],
    ) {
        let _ = conn.execute(
            "DELETE FROM api_key_labels WHERE record_id = ?1",
            params![id],
        );
        log::warn!("同步改路径资源的 API Key 标签失败，已清理旧标签（{id}）: {error}");
    }
    final_id
}

pub fn forget_resource_records<R: Runtime>(app: &AppHandle<R>, paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    let root = get_resource_library_dir(app);
    let state = app.state::<DbState>();
    let Ok(conn) = state.conn.lock() else {
        return;
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, resource_path FROM clipboard_records
         WHERE storage_mode = 'resource'
           AND COALESCE(resource_path, '') <> ''",
    ) else {
        return;
    };
    let rows: Vec<(String, PathBuf)> = match stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    }) {
        Ok(rows) => rows
            .flatten()
            .map(|(id, path)| (id, PathBuf::from(&path)))
            .collect(),
        Err(_) => return,
    };
    drop(stmt);
    let missing_keys: Vec<PathBuf> = paths.iter().map(|path| watch_path_key(path)).collect();
    for (id, resource_path) in rows {
        let key = watch_path_key(&resource_path);
        let hit = missing_keys
            .iter()
            .find(|missing| key == missing.as_path() || key.starts_with(missing.as_path()));
        let Some(missing_key) = hit else {
            continue;
        };
        // 双保险：命中消失路径且该路径正在应用内删除中，跳过清退——记录
        // 行由删除事务自己处理，抢先转存会制造空壳条目并诱发暂存文件误删。
        if delete_in_flight_contains(missing_key) {
            continue;
        }
        // 监听清退同样转存回收站兜底（文件管理器删除等外部操作）。
        if let Err(error) =
            archive_resource_record_to_trash(&conn, &root, &id, &resource_path.to_string_lossy())
        {
            log::error!("监听清退转存回收站失败（{id}）: {error}");
        }
    }
}

/// 外部移入资源库的新文件按发现时间补建入库：sort_order 取发现时刻，
/// 使其在「全部」列表置顶（与刚复制的剪切板内容同待遇）。已存在记录的
/// 路径（管理中 / 此前补建）不重复置顶；应用未运行期间放入的文件不追溯。
/// 由资源库目录监听在防抖结束后调用，失败仅记日志，不阻塞常规重扫。
pub fn discover_external_resource_files<R: Runtime>(
    app: &AppHandle<R>,
    paths: &[PathBuf],
) {
    if paths.is_empty() {
        return;
    }
    let root = get_resource_library_dir(app);
    let now = now_rfc3339();
    let now_ms = now_ms();
    let state = app.state::<DbState>();
    let Ok(conn) = state.conn.lock() else {
        return;
    };
    // 去重与 touch 补建同口径：按归一化路径键比较（Windows 大小写、
    // 分隔符形态差异不产生重复记录）。
    let mut by_path: HashMap<PathBuf, String> = HashMap::new();
    // 双保险：init_db 已按启动清退历史 thumbs 记录，此处兜底运行期
    // 旧版本数据被外部引入的场景。
    prune_legacy_thumb_records(&conn);
    let mut stmt = match conn.prepare(
        "SELECT id, resource_path FROM clipboard_records
         WHERE storage_mode = 'resource'
           AND COALESCE(resource_path, '') <> ''",
    ) {
        Ok(stmt) => stmt,
        Err(error) => {
            log::warn!("读取资源记录路径失败: {error}");
            return;
        }
    };
    let rows = match stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    }) {
        Ok(rows) => rows,
        Err(error) => {
            log::warn!("读取资源记录路径失败: {error}");
            return;
        }
    };
    for row in rows {
        let Ok((id, resource_path)) = row else {
            continue;
        };
        by_path.insert(resource_path_key(Path::new(&resource_path)), id);
    }
    drop(stmt);
    // 本批到达先展开成文件清单（目录递归收内容），并统计同名出现次数：
    // 同批同名多候选时按名复活是一对一猜测，与 relocate「同名多候选保持
    // 缺失」的裁决相抵触，会把刚清退的旧记录错链给先到的候选。歧义文件
    // 一律按新文件补建，旧记录留在回收站可手动恢复。
    let mut batch_files: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !path.starts_with(&root) {
            continue;
        }
        // 目录到达（外部整目录移入/复制进来，rename 目标）时递归补建
        // 全部内容——事件只报目录本身，子文件不会再有独立事件，不递归
        // 就要等下次启动对账才能被发现。
        if path.is_dir() {
            if path_inside_ignored_dir(path) {
                continue;
            }
            batch_files.extend(collect_resource_files_under(path));
            continue;
        }
        batch_files.push(path.to_path_buf());
    }
    let mut name_counts: HashMap<String, usize> = HashMap::new();
    for file in &batch_files {
        if let Some(name) = file.file_name() {
            *name_counts
                .entry(name.to_string_lossy().to_lowercase())
                .or_default() += 1;
        }
    }
    for file in &batch_files {
        insert_external_resource_file(
            &conn,
            &mut by_path,
            &root,
            file,
            &now,
            now_ms,
            &name_counts,
        );
    }
}

/// 单个外部文件按发现时间补建入库；已存在记录、库外路径与忽略文件跳过。
/// name_counts 里同名出现多次的文件跳过按名复活（见 discover 处注释）。
fn insert_external_resource_file(
    conn: &Connection,
    by_path: &mut HashMap<PathBuf, String>,
    root: &Path,
    path: &Path,
    now: &str,
    now_ms: i64,
    name_counts: &HashMap<String, usize>,
) {
    if !path.is_file() || !path.starts_with(root) {
        return;
    }
    // 与扫描同一套收录规则（is_collectable_resource_file 单源）：应用自身
    // 的附件、临时文件与 thumbs/ 派生缓存不是内容；第三方点前缀目录只
    // 放行音视频。否则保存图文暂存或缩略图生成时会被当作新放入置顶成
    // 独立资源条目。
    if !is_collectable_resource_file(path) {
        return;
    }
    let path_text = path.to_string_lossy().to_string();
    if by_path.contains_key(&resource_path_key(path)) {
        return;
    }
    let ambiguous = path
        .file_name()
        .and_then(|name| name_counts.get(&name.to_string_lossy().to_lowercase()))
        .is_some_and(|&count| count > 1);
    if !ambiguous && restore_trash_record_matching_name(conn, root, path) {
        by_path.insert(resource_path_key(path), resource_file_id(path));
        return;
    }
    let id = resource_file_id(path);
    // group_name 与扫描补录（sync）同口径：按路径推导的顶层分组落库。
    // 此前缺失恒为空串——列表显示与过滤按 resource_path 动态推导不受
    // 影响，但分组改名/移动按 group_name 匹配更新记录，空值会让 watch
    // 收录的记录不跟随分组改名。
    let group_name = resource_group_for_path(root, path_text.as_str()).unwrap_or_default();
    let insert_sql = "INSERT OR IGNORE INTO clipboard_records
         (id, type, content, source_app, created_at, storage_mode, resource_path,
          sort_order, use_count, resource_external, group_name)
         VALUES (?1, 'file', ?2, '', ?3, 'resource', ?2, ?4, 0, 1, ?5)";
    let inserted = conn.execute(insert_sql, params![&id, path_text, now, now_ms, group_name]);
    match inserted {
        Err(error) => {
            log::warn!("外部移入文件补建入库失败 {}: {error}", path.display());
        }
        Ok(0) => {
            // 撞 id：历史漂移行占用按路径派生的 id（其 resource_path 已
            // 改指他处）。先纠偏腾位再重试一次；纠偏失败则本轮不入库，
            // 启动纠偏后由周期对账补录（真实事故：应用内改名后重建同名
            // 文件，发现路径每轮静默跳过，文件永不显示）。
            if realign_drifted_resource_id(conn, &id) {
                match conn.execute(insert_sql, params![&id, path_text, now, now_ms, group_name]) {
                    Ok(updated) if updated > 0 => {
                        by_path.insert(resource_path_key(path), id);
                        log::info!(
                            "外部移入文件已按发现时间入库置顶（先纠偏既有 id）: {}",
                            path.display()
                        );
                    }
                    _ => {
                        log::warn!("外部移入文件纠偏后补建仍未落库: {}", path.display());
                    }
                }
            } else {
                log::warn!(
                    "外部移入文件撞上无法纠偏的既有 id，暂不入库: {}",
                    path.display()
                );
            }
        }
        Ok(_) => {
            by_path.insert(resource_path_key(path), id);
            log::info!("外部移入文件已按发现时间入库置顶: {}", path.display());
        }
    }
}

/// 递归收集目录下的资源文件路径（对齐扫描语义：应用自身目录整树跳过，
/// 第三方点前缀目录内按 is_collectable_resource_file 放行音视频，临时/
/// 锁文件一律跳过）。只回路径不取元数据——补建走发现时间，排序结果做
/// 稳定处理便于测试断言。
pub(crate) fn collect_resource_files_under(directory: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut stack = vec![directory.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read_dir.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                if is_app_owned_resource_dir_name(&entry.file_name()) {
                    continue;
                }
                stack.push(path);
            } else if file_type.is_file() && is_collectable_resource_file(&path) {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// 监听结算专用的路径比较键：只做组件规范化与 `\\?\` 前缀还原，不走
/// canonicalize——消失路径已无法 canonicalize，混用两种形态会让前缀
/// 匹配失效。事件路径与记录路径同源于 `get_resource_library_dir`，
/// 形态一致，直接组件比较即可。
pub(crate) fn watch_path_key(path: &Path) -> PathBuf {
    simplify_windows_path(&path.components().collect::<PathBuf>())
}
