// 资源库域 · 监听结算：删除进行中注册表（堵死监听清退与应用内删除的竞态）、
// 外部目录改名/移动的重定向（保元数据）、防抖结束后的统一结算入口。
// 自 db/resource.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 db::resource 模块头。
use super::*;

// === 删除进行中注册表：堵死「监听清退与应用内删除竞态」的真丢文件路径 ===

/// 应用内删除资源分三步：把库内文件改名成同目录隐藏 `.tmp` 暂存 → 数据库
/// 事务（插 trash_items、删记录行）→ 暂存文件移入库外回收站。在暂存与
/// 事务提交之间，磁盘现状（文件不在）与数据库（记录还在）暂时矛盾；监听
/// 防抖若恰好在这窗口内结算，会把它误判成外部删除：记录行被抢先转存成
/// 空壳回收条目，删除事务随后查不到记录而跳过，暂存文件被当作 leftover
/// 彻底删除——文件永久丢失。注册表让监听结算对删除中路径直接跳过；窗口
/// 结束（无论成败、panic）由守卫统一注销。
static DELETE_IN_FLIGHT: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

fn delete_in_flight() -> &'static Mutex<HashSet<PathBuf>> {
    DELETE_IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

pub(crate) fn delete_in_flight_contains(key: &Path) -> bool {
    delete_in_flight()
        .lock()
        .map(|set| set.contains(key))
        .unwrap_or(false)
}

/// 删除进行中注册的 RAII 守卫：持有期间相关路径对监听结算不可见。
pub(crate) struct DeleteInFlightGuard {
    keys: Vec<PathBuf>,
}

impl Drop for DeleteInFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = delete_in_flight().lock() {
            for key in &self.keys {
                set.remove(key);
            }
        }
    }
}

/// 登记一次删除涉及的全部路径（原路径与暂存路径；键与 watch_path_key
/// 同口径，事件路径与记录路径形态一致，直接组件比较）。
pub(crate) fn register_delete_in_flight<I>(paths: I) -> DeleteInFlightGuard
where
    I: IntoIterator<Item = PathBuf>,
{
    let mut keys = Vec::new();
    if let Ok(mut set) = delete_in_flight().lock() {
        for path in paths {
            let key = watch_path_key(&path);
            if set.insert(key.clone()) {
                keys.push(key);
            }
        }
    }
    DeleteInFlightGuard { keys }
}

/// 外部目录改名/移动的重定向：旧目录路径消失、同批有新目录到达、且
/// 新目录的实际文件完全覆盖旧子树的记录时，把记录的
/// resource_path 与 id 级联改写到新路径（备注、使用次数、创建时间等
/// 元数据全部保留；分组归属查询时从 resource_path 现场推导，无需额外
/// 改写）。找不到替身（真删除/移出库外）时不动，交给
/// forget_resource_records 按子树清退。仅目录型消失参与重定向；单文件
/// 改名维持「删旧建新」语义，避免同窗口内无关的删+建被误配对。目录
/// 可以被文件管理器移动到其他分组或更深层路径，因此不能要求新旧目录
/// 共享父目录；用完整子树覆盖校验来避免把无关目录误配为替身。
pub(crate) fn relocate_resource_records<R: Runtime>(
    app: &AppHandle<R>,
    missing: &[PathBuf],
    arrived: &[PathBuf],
) {
    if missing.is_empty() || arrived.is_empty() {
        return;
    }
    let state = app.state::<DbState>();
    let Ok(conn) = state.conn.lock() else {
        return;
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, resource_path, content FROM clipboard_records
         WHERE storage_mode = 'resource'
           AND COALESCE(resource_path, '') <> ''",
    ) else {
        return;
    };
    let records: Vec<(String, PathBuf, String)> = match stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            PathBuf::from(row.get::<_, String>(1)?),
            row.get::<_, String>(2)?,
        ))
    }) {
        Ok(rows) => rows
            .flatten()
            .collect(),
        Err(_) => return,
    };
    drop(stmt);
    // 现有路径占用表：重定向目标已被其他记录占用时放弃，防同路径重复。
    let mut occupied: HashSet<PathBuf> = records
        .iter()
        .map(|(_, path, _)| watch_path_key(path))
        .collect();
    let mut relocated_ids: HashSet<String> = HashSet::new();

    for gone in missing {
        let gone_key = watch_path_key(gone);
        // 子树受害者：位于消失目录之下的全部记录。
        let victims: Vec<&(String, PathBuf, String)> = records
            .iter()
            .filter(|(_, path, _)| {
                let key = watch_path_key(path);
                key.starts_with(&gone_key) && key != gone_key
            })
            .collect();
        if victims.is_empty() {
            continue;
        }
        // 替身：本批到达、真实存在的目录（且不是消失路径本身）。目录
        // 移到其他分组时新旧父目录不同，不能用父目录关系裁决。
        let Some((_replacement, moves)) = arrived.iter().find_map(|candidate| {
            if !candidate.is_dir() || watch_path_key(candidate) == gone_key {
                return None;
            }

            // 覆盖验证：替身下的实际文件必须包含全部受害记录的相对路径。
            let replacement_files: HashSet<PathBuf> = collect_resource_files_under(candidate)
                .iter()
                .map(|path| watch_path_key(path))
                .collect();
            let mut moves: Vec<(String, PathBuf, String)> = Vec::new();
            for (id, path, _) in &victims {
                let victim_key = watch_path_key(path);
                let Ok(relative) = victim_key.strip_prefix(&gone_key) else {
                    return None;
                };
                let target = candidate.join(relative);
                let target_key = watch_path_key(&target);
                if !replacement_files.contains(&target_key) || occupied.contains(&target_key) {
                    return None;
                }
                moves.push((id.clone(), target, path.to_string_lossy().to_string()));
            }
            Some((candidate, moves))
        }) else {
            continue;
        };
        for (id, target, old_path) in moves {
            let new_id = resource_file_id(&target);
            let target_text = target.to_string_lossy().to_string();
            // 图片记录的展示/预览路径来自 content，文件记录则来自
            // resource_path。两者原先都存着完整路径，外部移动时必须同步
            // 更新，否则图片仍指向旧位置，即使缺失标志已清零也无法显示。
            let updated = conn.execute(
                "UPDATE clipboard_records
                 SET id = ?1, resource_path = ?2,
                     content = CASE
                         WHEN type = 'image' OR content = ?3 THEN ?2
                         ELSE content
                     END,
                     resource_missing = 0
                 WHERE id = ?4",
                params![new_id, target_text, old_path, id],
            );
            if updated == Ok(1) {
                occupied.insert(watch_path_key(&target));
                relocated_ids.insert(id.clone());
                let _ = conn.execute(
                    "UPDATE api_key_labels SET record_id = ?1 WHERE record_id = ?2",
                    params![new_id, id],
                );
                log::info!(
                    "外部目录改名已重定向资源记录: {} -> {}",
                    id,
                    target.display()
                );
            }
        }
    }

    // 文件被拆散到父目录或其他目录时，文件管理器可能只报告旧路径消失和新文件到达，
    // 无法再靠目录相对路径配对。此时只接受“文件名 + 媒体类型”均匹配且候选唯一的
    // 一对一关联；同名多候选保持缺失，避免把两个资源错误串联。
    let mut arrived_files: Vec<PathBuf> = Vec::new();
    for path in arrived {
        if path.is_file() {
            arrived_files.push(path.clone());
        } else if path.is_dir() {
            arrived_files.extend(collect_resource_files_under(path));
        }
    }
    arrived_files.sort_by_key(|path| watch_path_key(path));
    arrived_files.dedup_by_key(|path| watch_path_key(path));

    let unmatched_records: Vec<&(String, PathBuf, String)> = records
        .iter()
        .filter(|(id, path, _)| {
            !relocated_ids.contains(id)
                && !path.exists()
                && missing.iter().any(|gone| {
                    let gone_key = watch_path_key(gone);
                    let path_key = watch_path_key(path);
                    path_key == gone_key || path_key.starts_with(&gone_key)
                })
                && path.file_name().is_some_and(|name| {
                    let old_name = name.to_string_lossy().to_lowercase();
                    let old_kind = crate::media::media_kind::media_kind_for_path(path);
                    arrived_files.iter().any(|candidate| {
                        candidate
                            .file_name()
                            .map(|candidate_name| {
                                candidate_name.to_string_lossy().to_lowercase() == old_name
                            })
                            .unwrap_or(false)
                            && crate::media::media_kind::media_kind_for_path(candidate) == old_kind
                    })
                })
        })
        .collect();
    let candidate_matches: Vec<(&str, &PathBuf)> = unmatched_records
        .iter()
        .filter_map(|(id, old_path, _)| {
            let old_name = old_path.file_name()?.to_string_lossy().to_lowercase();
            let old_kind = crate::media::media_kind::media_kind_for_path(old_path);
            let candidates: Vec<&PathBuf> = arrived_files
                .iter()
                .filter(|candidate| {
                    !occupied.contains(&watch_path_key(candidate))
                        && candidate
                            .file_name()
                            .map(|name| name.to_string_lossy().to_lowercase() == old_name)
                            .unwrap_or(false)
                        && crate::media::media_kind::media_kind_for_path(candidate) == old_kind
                })
                .collect();
            (candidates.len() == 1).then(|| (id.as_str(), candidates[0]))
        })
        .collect();
    let mut candidate_use_count: HashMap<PathBuf, usize> = HashMap::new();
    for (_, candidate) in &candidate_matches {
        *candidate_use_count
            .entry(watch_path_key(candidate))
            .or_default() += 1;
    }
    for (id, target) in candidate_matches {
        let target_key = watch_path_key(target);
        if candidate_use_count.get(&target_key) != Some(&1) || occupied.contains(&target_key) {
            continue;
        }
        let Some((_, old_path, _)) = records.iter().find(|(record_id, _, _)| record_id == id) else {
            continue;
        };
        let new_id = resource_file_id(target);
        let target_text = target.to_string_lossy().to_string();
        let updated = conn.execute(
            "UPDATE clipboard_records
             SET id = ?1, resource_path = ?2,
                 content = CASE
                     WHEN type = 'image' OR content = ?3 THEN ?2
                     ELSE content
                 END,
                 resource_missing = 0
             WHERE id = ?4",
            params![new_id, target_text, old_path.to_string_lossy(), id],
        );
        if updated == Ok(1) {
            occupied.insert(target_key);
            relocated_ids.insert(id.to_string());
            let _ = conn.execute(
                "UPDATE api_key_labels SET record_id = ?1 WHERE record_id = ?2",
                params![new_id, id],
            );
            log::info!(
                "外部文件单文件重定向资源记录: {} -> {}",
                old_path.display(),
                target.display()
            );
        }
    }
}

/// 监听防抖结束后的统一结算入口：对触碰路径按磁盘现状裁决方向——
/// 已消失的先尝试目录改名/移动重定向（保元数据），再按「文件不在，
/// 记录不留」子树清退；仍存在的按到达补建（文件单条，目录递归）。
/// rename 在 Windows（ReadDirectoryChangesW）与 Linux（inotify）上都报
/// `Modify(Name(From/To))` 而非 Remove/Create，删除到回收站正是一次
/// rename 移出，按事件类型分流会永远漏删，必须以 stat 结果为准。
pub fn settle_external_resource_changes<R: Runtime>(app: &AppHandle<R>, paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    let root = get_resource_library_dir(app);
    let mut missing: Vec<PathBuf> = Vec::new();
    let mut existing: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !path.starts_with(&root) {
            continue;
        }
        if path.exists() {
            // 应用内删除进行中的路径跳过补录：事务已提交、文件尚未移入
            // 系统回收站的窗口内，磁盘存在是删除流程的正常中间态，此时
            // 补录会把记录当外部新文件重建（丢元数据）。
            if delete_in_flight_contains(watch_path_key(path).as_path()) {
                continue;
            }
            existing.push(path.to_path_buf());
        } else {
            // 应用内删除进行中的路径跳过重定向与清退裁决：磁盘暂时缺文件
            // 是删除流程的正常中间态，不是外部删除（见注册表注释）。
            let key = watch_path_key(path);
            if delete_in_flight_contains(key.as_path()) {
                continue;
            }
            missing.push(path.to_path_buf());
        }
    }
    if missing.is_empty() && existing.is_empty() {
        return;
    }
    relocate_resource_records(app, &missing, &existing);
    forget_resource_records(app, &missing);
    discover_external_resource_files(app, &existing);
}
