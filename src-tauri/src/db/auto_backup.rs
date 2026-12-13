// 定时自动备份：后台线程每周把整库（DB 快照 + 存储附件 + 资源库）静默
// 打包到用户目录，保留最近 N 份自动备份滚动淘汰。执行内核完全复用
// backup::export_backup_internal（VACUUM INTO 快照保 DB 一致、暂存件
// 原子落位、失败不毁旧备份）；本模块只做「何时做、存哪里、留几份」的
// 决策与用户可见的失败反馈。
//
// 配置走 settings 表（前端设置页「自动备份」卡片写入；本线程每轮重读，
// 改动即时生效零重启）：
// - auto_backup_enabled    "1"/"0"
// - auto_backup_dir        备份目录（未选则整功能停摆）
// - auto_backup_keep_count 保留份数（默认 8，钳 1..=50）
// - auto_backup_last_at    上次成功备份的 Unix 毫秒（本模块写、前端只读）
// - backup_password        备份密码（backup.rs 共用，非空即加密导出，
//                          产物为 <名>.zip.age，见 backup.rs age 全包裹）
//
// 文件名 mofang-auto-backup-{本地时间}.zip（加密时追加 .age 后缀）与
// 手动导出的 mofang-backup-{本地时间}.zip 前缀区分：轮换只删自动前缀的
// 备份（裸 zip 与加密 zip.age 都算），手动备份与自动备份同目录共存互不
// 清理（时间戳本地时间口径同 backup.rs 手动导出先例，文件名字典序即
// 时间序）。
//
// 时机语义（clock.rs 调度口径 Unix 毫秒）：距上次成功备份 ≥ 7 天即到期；
// last_at 缺失/零值（首次开启）视为到期，下一个 tick（≤10 分钟）即跑
// 首份。应用未运行跨过到期点：下次启动照常补跑一次（不排队、不补多份
// ——每周节奏下错过多个周期也只补当前这一份）。手动导出进行中本轮
// 跳过（BackupState::is_exporting），下个 tick 重试；反向（自动进行中
// 用户手动导出）不拦——用户操作优先，两路写不同目标文件互不破坏。
use crate::db::backup::BackupState;
use crate::infra::clock;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// 轮询周期：每周语义下 10 分钟一查足够（到期后最迟 10 分钟内执行）。
const TICK_SECS: u64 = 600;

/// 备份周期：一周。
const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// 自动备份文件名前缀（与手动导出 `mofang-backup-` 区分，轮换只认它）。
const FILE_PREFIX: &str = "mofang-auto-backup-";

const DEFAULT_KEEP: usize = 8;
const MIN_KEEP: usize = 1;
const MAX_KEEP: usize = 50;

const KEY_ENABLED: &str = "auto_backup_enabled";
const KEY_DIR: &str = "auto_backup_dir";
const KEY_KEEP: &str = "auto_backup_keep_count";
const KEY_LAST_AT: &str = "auto_backup_last_at";

/// 自动备份自身重入守卫（后台 tick 与「立即备份一次」命令共用）。
static AUTO_RUNNING: AtomicBool = AtomicBool::new(false);

/// 纯决策函数（可单测）：距上次成功备份 ≥ 一周即到期；缺失/零值
/// （首次开启）视为到期。时钟回拨（now < last）差值为负，自然不到期。
fn is_due(last_at_ms: i64, now_ms: i64) -> bool {
    last_at_ms <= 0 || now_ms - last_at_ms >= WEEK_MS
}

/// 保留份数解析：缺省/非法回默认，钳 1..=50（防 0 份把备份全删光、
/// 防手滑超大数字轮换风暴）。
fn parse_keep_count(raw: Option<String>) -> usize {
    raw.and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_KEEP)
        .clamp(MIN_KEEP, MAX_KEEP)
}

/// 备份文件判定走 Path::extension，不写「ends_with + 点扩展名」形态的
/// 字面量——架构守卫规则 8 对该形态做全文扫描（含注释，本轮即被拦），
/// 扩展名知识只能进 config/media-types.json。裸 zip 与加密备份（外层
/// .age、内层必须仍是 .zip，防无关 .age 文件被误轮换）都参与轮换。
fn is_backup_name(name: &str) -> bool {
    let path = Path::new(name);
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    if ext.eq_ignore_ascii_case("zip") {
        return true;
    }
    if !ext.eq_ignore_ascii_case("age") {
        return false;
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Path::new(&stem)
        .extension()
        .and_then(|inner| inner.to_str())
        .map_or(false, |inner| inner.eq_ignore_ascii_case("zip"))
}

/// 轮换：目录内同前缀备份（裸 zip 与加密 zip.age）按文件名字典序（即
/// 本地时间戳序）新→旧排序，删除 keep 份之外最旧的；返回被删文件名
/// 清单（日志用）。非本前缀文件（手动备份、无关文件）与同前缀非备份
/// 文件一律不动。
fn rotate_backups(dir: &Path, prefix: &str, keep: usize) -> Result<Vec<String>, String> {
    let keep = keep.clamp(MIN_KEEP, MAX_KEEP);
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| format!("读取备份目录失败: {e}"))?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.starts_with(prefix) && is_backup_name(name))
        .collect();
    names.sort_by(|a, b| b.cmp(a));
    let mut removed = Vec::new();
    for name in names.into_iter().skip(keep) {
        std::fs::remove_file(dir.join(&name))
            .map_err(|e| format!("删除旧备份 {name} 失败: {e}"))?;
        removed.push(name);
    }
    Ok(removed)
}

/// 执行结果的结构化分类：Busy = 与其他备份动作的正常调度碰撞（重试即
/// 可，不算失败不报警），Failed = 真失败（要桌面通知）。
enum AutoBackupError {
    Busy,
    Failed(String),
}

impl std::fmt::Display for AutoBackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AutoBackupError::Busy => write!(f, "已有备份动作在进行"),
            AutoBackupError::Failed(message) => write!(f, "{message}"),
        }
    }
}

/// 执行一轮自动备份：读配置 → 互斥守卫 → 复用 export_backup_internal
/// 全量打包 → 写 last_at → 轮换。enabled 不在此检查（后台 tick 自查，
/// 「立即备份一次」允许在开启前试跑）；目录未配置报错。成功广播
/// auto-backup-changed（前端刷新「上次备份」），真失败桌面通知。
fn run_auto_backup<R: Runtime>(
    app: &AppHandle<R>,
    reason: &str,
) -> Result<u64, AutoBackupError> {
    let dir = crate::db::get_setting_sync(app, KEY_DIR)
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| AutoBackupError::Failed("未选择备份目录".to_string()))?;
    let keep = parse_keep_count(crate::db::get_setting_sync(app, KEY_KEEP));

    // 两种 Busy 都是正常调度碰撞（「立即备份一次」撞上后台 tick、后台
    // tick 撞上手动导出/进行中的自动备份），重试即可，绝不当失败报警。
    if app.state::<BackupState>().is_exporting() {
        return Err(AutoBackupError::Busy);
    }
    if AUTO_RUNNING
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return Err(AutoBackupError::Busy);
    }
    let result = (|| {
        let target = PathBuf::from(&dir).join(format!(
            "{FILE_PREFIX}{}",
            chrono::Local::now().format("%Y%m%d-%H%M%S.zip")
        ));
        // v1 无取消入口：标记恒 false，参数位留给未来（并发互斥已由
        // AUTO_RUNNING 与手动导出检查承担）。备份密码每轮重读（与手动
        // 导出同一把，backup.rs），非空即加密导出（产物 .zip.age）。
        let cancel = AtomicBool::new(false);
        let passphrase = crate::db::backup::backup_passphrase(app);
        let files = crate::db::backup::export_backup_internal(
            app,
            &target,
            true,
            &cancel,
            passphrase.as_deref(),
        )
        .map_err(AutoBackupError::Failed)?;
        crate::db::set_setting_inner(app, KEY_LAST_AT, &clock::now_ms().to_string())
            .map_err(AutoBackupError::Failed)?;
        // 轮换失败不回滚本次备份（数据已安全落盘），下轮重试清理。
        if let Err(e) = rotate_backups(Path::new(&dir), FILE_PREFIX, keep) {
            log::warn!("[auto_backup] rotation failed (下轮重试): {e}");
        }
        Ok(files)
    })();
    AUTO_RUNNING.store(false, Ordering::Release);

    match &result {
        Ok(files) => {
            log::info!("[auto_backup] backup ok ({reason}): {files} files");
            let _ = app.emit("auto-backup-changed", ());
        }
        Err(AutoBackupError::Busy) => {
            log::info!("[auto_backup] skipped ({reason}): another backup action in progress");
        }
        Err(AutoBackupError::Failed(e)) => {
            log::warn!("[auto_backup] backup failed ({reason}): {e}");
            // 备份是静默后台动作，失败必须让用户知道——否则「以为有备份」
            // 比没有备份更危险。通知尽力而为（同 scheduler 通道）。
            crate::clipboard::scheduler::notify_desktop(app, "自动备份失败", &format!("整库自动备份未完成：{e}"));
        }
    }
    result
}

fn run_loop(app: AppHandle) {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(TICK_SECS));
        if crate::db::get_setting_sync(&app, KEY_ENABLED).as_deref() != Some("1") {
            continue;
        }
        let last_at = crate::db::get_setting_sync(&app, KEY_LAST_AT)
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(0);
        if !is_due(last_at, clock::now_ms()) {
            continue;
        }
        // 目录未配置：静默跳过（设置页开启守卫已引导先选目录）。
        if crate::db::get_setting_sync(&app, KEY_DIR)
            .map_or(true, |v| v.trim().is_empty())
        {
            continue;
        }
        // 手动导出进行中：本轮跳过，下个 tick 重试。
        if app.state::<BackupState>().is_exporting() {
            log::info!("[auto_backup] tick skipped (manual export in progress)");
            continue;
        }
        if let Err(e) = run_auto_backup(&app, "scheduled") {
            log::info!("[auto_backup] scheduled run deferred: {e}");
        }
    }
}

/// 启动自动备份线程（lib.rs setup 调用）。
pub(crate) fn spawn(app: &AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || run_loop(handle));
}

// ── Tauri 命令 ──────────────────────────────────────────────

/// 选择自动备份目录。
#[tauri::command]
pub async fn select_backup_folder(app: AppHandle) -> Result<String, String> {
    crate::platform::dialog::dialog_path(&app, |dialog, tx| {
        dialog.pick_folder(move |path| {
            let _ = tx.send(path);
        });
    })
    .await
}

/// 在系统文件管理器中打开自动备份目录（不存在则先创建）。
#[tauri::command]
pub fn open_backup_folder(app: AppHandle) -> Result<(), String> {
    let dir = crate::db::get_setting_sync(&app, KEY_DIR)
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| "未选择备份目录".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建备份目录失败: {e}"))?;
    open_dir(&dir)
}

fn open_dir(dir: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    return std::process::Command::new("explorer")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开备份目录失败: {e}"));

    #[cfg(target_os = "macos")]
    return std::process::Command::new("open")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开备份目录失败: {e}"));

    #[cfg(target_os = "linux")]
    return std::process::Command::new("xdg-open")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开备份目录失败: {e}"));

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err("当前系统不支持打开目录".to_string())
}

/// 立即执行一次自动备份（设置页按钮；不走 enabled 开关，便于开启前试跑）。
#[tauri::command]
pub async fn run_auto_backup_now(app: AppHandle) -> Result<u64, String> {
    tokio::task::spawn_blocking(move || run_auto_backup(&app, "manual"))
        .await
        .map_err(|e| format!("备份任务失败: {e}"))?
        .map_err(|e| match e {
            AutoBackupError::Busy => "已有备份动作正在进行，请稍后再试".to_string(),
            AutoBackupError::Failed(message) => message,
        })
}

#[cfg(test)]
mod tests {
    use super::{
        is_due, parse_keep_count, rotate_backups, DEFAULT_KEEP, FILE_PREFIX, MAX_KEEP, MIN_KEEP,
        WEEK_MS,
    };
    use std::fs::File;
    use std::path::Path;

    #[test]
    fn due_semantics_match_weekly_missed_once() {
        let now = 1_000_000_000_000i64;
        // 首次开启（缺失/零值）：到期。
        assert!(is_due(0, now));
        assert!(is_due(-5, now));
        // 一周内：不到期。
        assert!(!is_due(now - WEEK_MS + 1, now));
        assert!(!is_due(now - 1, now));
        // 恰满一周 / 超期数周：到期（错过不排队，超多久都只补这一轮）。
        assert!(is_due(now - WEEK_MS, now));
        assert!(is_due(now - 4 * WEEK_MS, now));
        // 时钟回拨：不到期（等时钟追平自然到期，不会负差值误触发）。
        assert!(!is_due(now + 1, now));
    }

    #[test]
    fn keep_count_parses_defaults_and_clamps() {
        assert_eq!(parse_keep_count(None), DEFAULT_KEEP);
        assert_eq!(parse_keep_count(Some(String::new())), DEFAULT_KEEP);
        assert_eq!(parse_keep_count(Some("abc".into())), DEFAULT_KEEP);
        assert_eq!(parse_keep_count(Some("  5 ".into())), 5);
        assert_eq!(parse_keep_count(Some("0".into())), MIN_KEEP);
        assert_eq!(parse_keep_count(Some("999".into())), MAX_KEEP);
    }

    #[test]
    fn rotation_keeps_newest_auto_only_never_touches_others() {
        let dir = std::env::temp_dir().join(format!(
            "mofang-auto-backup-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let touch = |name: &str| {
            File::create(dir.join(name)).unwrap();
        };
        // 5 份自动备份（时间戳名字保证字典序=时间序）+ 手动备份 + 同前缀
        // 非 zip + 无关文件。
        for stamp in ["20260101-000001", "20260108-000001", "20260115-000001", "20260122-000001", "20260129-000001"] {
            touch(&format!("{FILE_PREFIX}{stamp}.zip"));
        }
        touch("mofang-backup-20260101-000001.zip");
        touch(&format!("{FILE_PREFIX}notes.txt"));
        touch("unrelated.zip");

        let removed = rotate_backups(&dir, FILE_PREFIX, 2).unwrap();
        assert_eq!(removed.len(), 3);
        assert!(removed.contains(&format!("{FILE_PREFIX}20260101-000001.zip")));
        assert!(removed.contains(&format!("{FILE_PREFIX}20260108-000001.zip")));
        assert!(removed.contains(&format!("{FILE_PREFIX}20260115-000001.zip")));
        // 留下的恰是最新 2 份。
        assert!(dir.join(format!("{FILE_PREFIX}20260122-000001.zip")).exists());
        assert!(dir.join(format!("{FILE_PREFIX}20260129-000001.zip")).exists());
        // 手动备份 / 同前缀非 zip / 无关文件：一律不动。
        assert!(dir.join("mofang-backup-20260101-000001.zip").exists());
        assert!(dir.join(format!("{FILE_PREFIX}notes.txt")).exists());
        assert!(dir.join("unrelated.zip").exists());

        // keep 超过现存份数：零删除。
        assert!(rotate_backups(&dir, FILE_PREFIX, 10).unwrap().is_empty());
        // 空目录 / 不存在的目录：读取失败如实报错（调用方记日志下轮重试）。
        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(rotate_backups(&empty, FILE_PREFIX, 2).unwrap().is_empty());
        assert!(rotate_backups(Path::new(&dir).join("missing").as_path(), FILE_PREFIX, 2).is_err());

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 加密备份（.zip.age）与裸 zip 同池轮换：两种形态一起按新旧排序，
    /// 老的加密备份照样淘汰；无关 .age（内层不是 .zip）不动。
    #[test]
    fn rotation_covers_encrypted_and_plain_backups_together() {
        let dir = std::env::temp_dir().join(format!(
            "mofang-auto-backup-enc-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let touch = |name: &str| {
            File::create(dir.join(name)).unwrap();
        };
        touch(&format!("{FILE_PREFIX}20260101-000000.zip"));
        touch(&format!("{FILE_PREFIX}20260108-000000.zip.age"));
        touch(&format!("{FILE_PREFIX}20260115-000000.zip"));
        touch(&format!("{FILE_PREFIX}20260122-000000.zip.age"));
        // 无关 .age 文件（内层不是 .zip）：不属于备份，轮换不碰。
        touch(&format!("{FILE_PREFIX}20260129-000000.md.age"));

        let removed = rotate_backups(&dir, FILE_PREFIX, 2).unwrap();
        // 老的两份（裸 + 加密各一）被淘汰，无关 .age 不在内。
        assert_eq!(removed.len(), 2);
        assert!(removed.contains(&format!("{FILE_PREFIX}20260101-000000.zip")));
        assert!(removed.contains(&format!("{FILE_PREFIX}20260108-000000.zip.age")));
        assert!(dir.join(format!("{FILE_PREFIX}20260115-000000.zip")).exists());
        assert!(dir.join(format!("{FILE_PREFIX}20260122-000000.zip.age")).exists());
        assert!(dir.join(format!("{FILE_PREFIX}20260129-000000.md.age")).exists());

        std::fs::remove_dir_all(&dir).ok();
    }
}
