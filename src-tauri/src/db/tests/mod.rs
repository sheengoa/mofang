// db 领域测试集合：自 mod.rs 拆出，生产代码与测试分离。
// db 领域测试集合：自 mod.rs 拆出，生产代码与测试分离。
// 各测试模块以 crate::db::* 引用领域项（子模块可见父模块私有项）。
// 2026-11-30 自单文件 tests.rs（10.5k 行）拆为目录模块：按领域一文件，
// 缩短单文件测试编译串行段；模块边界即原内嵌 mod 边界，内容零改动
// （体保留原 4 空格缩进，属各子文件本模块作用域）。


#[cfg(test)]
mod key_preview_tests;


#[cfg(test)]
mod move_to_top_tests;


#[cfg(test)]
mod quick_input_file_tests;


#[cfg(test)]
mod resource_file_tests;


#[cfg(test)]
mod record_classification_tests;


#[cfg(test)]
mod resource_command_support;


#[cfg(test)]
mod resource_query_search_tests;


#[cfg(test)]
mod resource_group_tests;


#[cfg(test)]
mod resource_file_rename_move_tests;


#[cfg(test)]
mod resource_sync_settle_tests;


#[cfg(test)]
mod resource_settle_redirect_tests;


#[cfg(test)]
mod resource_text_tests;


#[cfg(test)]
mod resource_stash_save_tests;


#[cfg(test)]
mod resource_usage_tests;


#[cfg(test)]
mod resource_missing_path_tests;


#[cfg(test)]
mod resource_journey_tests;


#[cfg(test)]
mod all_phrases_tests;


#[cfg(test)]
mod content_sort_tests;


#[cfg(test)]
mod pinned_record_tests;


#[cfg(test)]
mod trash_tests;


#[cfg(test)]
mod migrate_storage_tests;


#[cfg(test)]
mod created_ms_tests;


#[cfg(test)]
mod group_scan_tests;


/// 跨平台语义用例：用 `PathBuf::join` 构造各平台原生分隔符路径，避免
/// 上面 Windows 形态字面量在 Linux 下退化为整段组件导致断言失真。
/// （managed_path_tests 仅 Windows 编译，安全边界的 Linux 语义此前无覆盖。）
// 用例断言 Windows 路径语义（盘符、反斜杠、大小写不敏感），仅 Windows 有意义。
#[cfg(windows)]
#[cfg(test)]
#[cfg(windows)]
mod managed_path_tests;


#[cfg(test)]
mod managed_path_cross_platform_tests;


#[cfg(test)]
mod recorded_file_path_tests;



#[cfg(test)]
mod remove_quick_input_file_tests;


#[cfg(test)]
mod clipboard_prune_count_cap_tests;


#[cfg(test)]
mod clipboard_fts_search_tests;


#[cfg(test)]
mod schema_version_migration_tests;


// ==================== IPC 载荷命名契约 ====================
// Tauri 只自动转换命令入参（camelCase→snake_case），返回值命名完全由
// serde 属性决定——漏声明 rename_all 会把蛇形键直达前端，前端按驼峰
// 读取得到 undefined，渲染中一抛错就是整页卸载（真实事故：清理缺失
// 对话框）。本测试把每个跨 IPC 的结构体载荷键集显式钉住：
// - 标注 [camel] 的必须带 #[serde(rename_all = "camelCase")]，前端按驼峰读；
// - 标注 [snake] 的历史载荷两端均为蛇形；
// 新增/修改任一端命名的唯一通路是同步更新本测试（= 强制过评审）。
// json! 字面量键不受 rename_all 影响，键即契约，新增时请在此登记同类断言。
#[cfg(test)]
mod restore_usability_tests;


#[cfg(test)]
mod ipc_naming_contract_tests;


// ── 工程域（AI 视频制作）：schema、级联、档案 upsert 与迁移登记 ──
#[cfg(test)]
mod text_version_tests;


#[cfg(test)]
mod project_tests;


#[cfg(test)]
mod canvas_tests;


#[cfg(test)]
mod ai_channel_tests;


#[cfg(test)]
mod scheduled_paste_tests;
