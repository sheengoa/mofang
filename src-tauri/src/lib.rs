// 领域装配：lib.rs 只列领域目录，模块归属见各领域 mod.rs 头注释
// （系统集成 platform、窗口 windows、剪贴板 clipboard、媒体 media、
// 外部采集 ingest、基础设施 infra、存储 db、画布 AI ai；bin/ 是随安装包
// 分发的独立二进制，Cargo 约定自动发现，不在此声明）。顶层只允许这些
// 条目（守卫规则 34），新模块必须归入某个领域。
mod ai;
mod clipboard;
mod db;
mod ingest;
mod infra;
mod media;
mod platform;
mod windows;

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use tauri::{Emitter, Manager};

/// 用户置顶的唯一事实源。不能用 tao 的 `is_always_on_top()`：它读的是
/// GTK `window-state-event` 上报的「请求态」——而 `show_main_window` 每次
/// 显示窗口都会临时置顶再回落，部分 WM 下该请求态会钉在 true，与 X11
/// 真实状态脱节，导致置顶按钮的点击永远在「取消一个不存在的置顶」
/// （实测表现为毫无反应）。
static USER_PINNED: AtomicBool = AtomicBool::new(false);

fn user_pinned() -> bool {
  USER_PINNED.load(Ordering::Acquire)
}

fn set_user_pinned(pinned: bool) {
  USER_PINNED.store(pinned, Ordering::Release);
}

/// 窗口四周的透明阴影边距（逻辑像素）。透明窗口的 CSS 阴影会被窗口边界
/// 裁剪，因此所有窗口实际尺寸比可见面板大一圈，阴影落在边距内。与 CSS 变量
/// `--window-shadow-margin`（src/styles/base.css）保持一致，改动时必须同步。
pub(crate) const WINDOW_SHADOW_MARGIN: f64 = 20.0;

/// 主窗口前端心跳时间戳（Unix 毫秒）。看门狗据此判定 WebView 渲染层是否
/// 存活，见 run() setup 里的看门狗注释。
static LAST_HEARTBEAT_MS: AtomicI64 = AtomicI64::new(0);

/// 前端主窗口心跳：空实现，仅刷新心跳时间戳。
#[tauri::command]
fn main_window_heartbeat() {
  LAST_HEARTBEAT_MS.store(infra::clock::now_ms(), Ordering::Release);
}

/// 主窗口所在显示器的工作区与缩放比：优先窗口当前所在显示器，取不到
/// 回退主显示器，再取不到返回 None（调用方跳过钳制）。物理像素口径，
/// 同 clipboard_create_window / radial_window 的取屏方式。
fn main_window_work_area(window: &tauri::WebviewWindow) -> Option<(f64, i32, i32, u32, u32)> {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten())?;
    let area = monitor.work_area();
    Some((
        monitor.scale_factor(),
        area.position.x,
        area.position.y,
        area.size.width,
        area.size.height,
    ))
}

pub(crate) fn show_main_window(app: &tauri::AppHandle, reason: &str, center: bool) {
    let Some(window) = app.get_webview_window("main") else {
        log::error!("[show_main_window] main window not found ({reason})");
        return;
    };

    log::info!("[show_main_window] showing main window ({reason})");

    // 窗口层级约定（勿改）：径向菜单 > 编辑/新建窗口 > 主窗口。主窗口显示时
    // 临时置顶只为压过其他应用的窗口，随后回落；自有弹窗可见时，始终通过
    // platform::shortcut::raise_visible_popup_windows 把弹窗顶回最上层。详见 shortcut.rs
    // 顶部的"窗口层级约定"注释。
    let popup_visible = platform::shortcut::has_visible_popup_window(app);
    let was_pinned = user_pinned();
    if let Err(e) = window.set_always_on_top(true) {
        log::warn!("[show_main_window] set_always_on_top(true) failed: {e}");
    }
    if center {
        if let Err(e) = window.center() {
            log::warn!("[show_main_window] center failed: {e}");
        }
    }
    if let Err(e) = window.unminimize() {
        log::warn!("[show_main_window] unminimize failed: {e}");
    }
    if let Err(e) = window.show() {
        log::warn!("[show_main_window] show failed: {e}");
    }
    // 位置/尺寸自愈：呼出路径（center=false）不重算位置，Windows 保留的
    // 上次位置若已越出工作区——四周 20px 透明阴影边距让拖拽可以把可见
    // 面板顶边无感推出屏幕，多屏拓扑变化、DPI 缩放同理——此后每次呼出
    // 恒定复现裁切，永不自愈。显示时以「可见面板矩形」口径钳回工作区
    // （platform::window_geom::fit_window_into_work_area，贴顶停靠 y=-20 属正常形态
    // 不会被误动）；最大化交给系统几何，跳过；找显示器失败也不阻断显示。
    if !window.is_maximized().unwrap_or(false) {
        if let Some((scale, wx, wy, ww, wh)) = main_window_work_area(&window) {
            if let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) {
                let (new_pos, new_size) = platform::window_geom::fit_window_into_work_area(
                    (pos.x, pos.y),
                    (size.width, size.height),
                    scale,
                    (wx, wy, ww, wh),
                    WINDOW_SHADOW_MARGIN,
                );
                if (new_size.0, new_size.1) != (size.width, size.height) {
                    if let Err(e) =
                        window.set_size(tauri::PhysicalSize::new(new_size.0, new_size.1))
                    {
                        log::warn!("[show_main_window] clamp size failed: {e}");
                    }
                }
                if (new_pos.0, new_pos.1) != (pos.x, pos.y) {
                    if let Err(e) =
                        window.set_position(tauri::PhysicalPosition::new(new_pos.0, new_pos.1))
                    {
                        log::warn!("[show_main_window] clamp position failed: {e}");
                    } else {
                        log::info!(
                            "[show_main_window] clamped position ({},{}) -> ({},{})",
                            pos.x,
                            pos.y,
                            new_pos.0,
                            new_pos.1
                        );
                    }
                }
            }
        }
    }
    // 广播主窗口重新可见：WebKitGTK 在 hide/show 时不触发
    // document.visibilitychange（探针实测 0 次），前端的「恢复显示重载」
    // 只能挂本事件。所有显示路径（快捷键/托盘/IPC/启动）都经本函数。
    let _ = app.emit("main-window-shown", ());
    if !popup_visible {
        if let Err(e) = window.set_focus() {
            log::warn!("[show_main_window] set_focus failed: {e}");
        }
    } else {
        platform::shortcut::raise_visible_popup_windows(app);
    }

    let app_handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if let Some(window) = app_handle.get_webview_window("main") {
            let _ = window.set_always_on_top(was_pinned);
            if window.is_visible().unwrap_or(false) {
                if platform::shortcut::has_visible_popup_window(&app_handle) {
                    platform::shortcut::raise_visible_popup_windows(&app_handle);
                } else {
                    let _ = window.set_focus();
                }
            }
            // 合成层保活踢：透明窗口的 WebView2 合成表面失效后（GPU 设备
            // 丢失、整页重载竞态等），窗口保持 OS 可见但渲染近乎全透明——
            // 用户视角即「窗口凭空消失」。每次显示路径都做一次 ±1px 尺寸
            // 抖动强制重合成；前端落库防抖 300ms 会把两次抖动合并回原值，
            // 不会污染窗口尺寸持久化。
            if let Ok(size) = window.outer_size() {
                let _ = window.set_size(tauri::PhysicalSize::new(size.width + 1, size.height + 1));
                std::thread::sleep(std::time::Duration::from_millis(120));
                let _ = window.set_size(tauri::PhysicalSize::new(size.width, size.height));
            }
        } else {
            log::error!("[show_main_window] main window not found (delayed startup)");
        }
    });
}

#[tauri::command]
fn toggle_always_on_top(app: tauri::AppHandle) -> Result<bool, String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "window not found".to_string())?;
    // 置顶判定走应用层事实源（USER_PINNED），不读 tao 的 is_always_on_top
    //（GTK 请求态，与 X11 实际状态可能脱节，见 USER_PINNED 注释）。
    let next = !user_pinned();
    window.set_always_on_top(next).map_err(|e| e.to_string())?;
    set_user_pinned(next);
    Ok(next)
}

/// 前端诊断日志桥：把 WebView 内的关键事件写进同一份日志文件，
/// 便于排查只在真实交互中出现的时序问题。
#[tauri::command]
fn debug_log(message: String) {
    log::info!("[frontend] {message}");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 资源管理器右键「整理到墨坊资源库」的早转发：--shell-collect 进程在
    // 任何初始化之前把路径交给运行中的实例（/collect/local），成功即退出
    // ——单实例插件因此永远不会看到这个二实例。失败（应用未运行）则继续
    // 正常启动，setup 末尾自行入库（见 ingest::shell_collect::take_pending）。
    #[cfg(target_os = "windows")]
    if let Some(path) = crate::ingest::shell_collect::requested_collect_path() {
        if crate::ingest::shell_collect::forward_to_running(&path) {
            std::process::exit(0);
        }
        crate::ingest::shell_collect::set_pending(path);
    }

    // 单实例守卫须最先注册（官方建议）：二实例在最早的初始化阶段即退出。
    // 全平台启用——Windows 经命名互斥、Linux 经 zbus 会话总线（纯 Rust，
    // 无系统库依赖；无会话总线时守卫静默失效，退化为历史多实例行为）。
    // 仅 release 构建——debug（tauri dev）不启用，保证开发时可与已安装版
    // 并行对照测试。
    let builder = if cfg!(debug_assertions) || crate::infra::app_dirs::override_dir().is_some() {
        // debug 与冒烟隔离实例不启用单实例：后者要与已安装版共存（CI 与
        // 本机发版前冒烟都在已装版可能运行的环境里启动）。
        tauri::Builder::default()
    } else {
        tauri::Builder::default().plugin(tauri_plugin_single_instance::init(
            |app, _args, _cwd| {
                crate::show_main_window(app, "single-instance", true);
            },
        ))
    };

    let builder = builder
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_process::init())
        // 定时粘贴的系统通知（Windows toast / Linux dbus notification）
        .plugin(tauri_plugin_notification::init());

    builder
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        log::info!("[shortcut] pressed {} (id={})", shortcut, shortcut.id());
                        if platform::shortcut::is_main_shortcut(shortcut) {
                            platform::shortcut::toggle_window(app);
                        } else if platform::shortcut::is_radial_shortcut(shortcut) {
                            platform::shortcut::show_radial_menu(app);
                        } else if platform::shortcut::is_clipboard_create_shortcut(shortcut) {
                            platform::shortcut::show_clipboard_create(app, None, None);
                        } else if platform::shortcut::is_screenshot_shortcut(shortcut) {
                            ingest::screenshot::trigger(app);
                        } else {
                            log::warn!(
                                "[shortcut] unhandled shortcut pressed: {} (id={})",
                                shortcut,
                                shortcut.id()
                            );
                        }
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        // 更新器休眠注册：前端尚未接入更新检查，注册后零行为；pubkey 与
        // endpoint 配置在 tauri.conf.json 的 plugins.updater，密钥接入后生效。
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            } else {
                // Release 同样必须落日志：常驻后台应用（文件监听/媒体服务/
                // 粘贴模拟）出问题时，无日志等于不可诊断。只写日志文件
                // （AppImage 双击启动时 stdout 无人消费）；轮转 512KB × 3 份
                // 控制磁盘占用；本地时区便于用户对时间线。现有日志语句均为
                // 路径/计数/状态，不含剪贴板内容。
                // 冒烟隔离（MOFANG_DATA_DIR）下日志跟着隔离目录走，CI 与
                // 本地并行实例不写已安装版的日志。
                let log_target = match crate::infra::app_dirs::override_dir() {
                    Some(dir) => {
                        let _ = std::fs::create_dir_all(dir.join("logs"));
                        tauri_plugin_log::TargetKind::Folder {
                            path: dir.join("logs"),
                            file_name: None,
                        }
                    }
                    None => tauri_plugin_log::TargetKind::LogDir { file_name: None },
                };
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(3))
                        .max_file_size(512_000)
                        .timezone_strategy(tauri_plugin_log::TimezoneStrategy::UseLocal)
                        .targets([tauri_plugin_log::Target::new(log_target)])
                        .build(),
                )?;
            }

            let is_autostart = std::env::args().any(|a| a == "--hidden");

            // panic hook 尽早安装：其后的任何初始化（DB 迁移、监听器、
            // 粘贴环境诊断）崩溃都能留下本地记录（error_report.rs）。
            infra::error_report::install_panic_hook(app.handle());

            // 机密封存先于一切数据库访问就位：init_db 的启动迁移会把存量
            // 明文 API Key 补封（db::seal_plaintext_api_keys），密钥材料必须
            // 已在内存里。失败不阻断启动（见 infra::secret::init）。
            if let Ok(data_dir) = crate::infra::app_dirs::data_dir(app.handle()) {
                infra::secret::init(&data_dir);
            } else {
                log::error!("[secret] 应用数据目录解析失败，API Key 将无法封存");
            }
            db::init_db(app.handle())?;
            // 生图节点启动复位：上次运行异常退出会留下 generating 终态，
            // 不复位的话该节点再也无法生成（详见 reset_stale_generating_nodes）。
            let stale_generating = db::reset_stale_generating_nodes(app.handle());
            if stale_generating > 0 {
                log::info!("[canvas] 启动复位：{stale_generating} 个生图节点停在生成中，已改回失败态");
            }
            db::migrate_trash_out_of_library(app.handle());
            db::sanitize_file_record_contents(app.handle());
            db::prune_old_records(app.handle()).ok();
            app.handle().manage(db::backup::BackupState::default());
            media::media_server::spawn(app.handle());
            ingest::collect::spawn(app.handle());
            ingest::lan_share::spawn(app.handle());
            db::resource_watch::spawn(app.handle());

            // 资源库全量对账放后台线程：数万文件的 stat 扫描不能拖慢启动。
            // 完成后广播刷新，前端用对账后的完整索引重载一次。
            {
                let app_handle = app.handle().clone();
                std::thread::spawn(move || {
                    db::sync_resource_library(&app_handle);
                    use tauri::Emitter;
                    let _ = app_handle.emit("resource-groups-changed", ());
                });
            }

            // Restore persisted theme; DB init defaults to light, so
            // the first-ever launch will be light mode.
            let current_theme =
                db::get_setting_sync(app.handle(), "theme").unwrap_or_else(|| "light".to_string());
            log::info!("Starting with theme: {}", current_theme);

            // Restore persisted main window size. Values are logical pixels
            // saved by the frontend; clamp to tauri.conf.json's min size, and
            // to the target monitor's work area（可见面板必须放得进工作区——
            // 900 逻辑高 @125% DPI = 1125 物理高于 1080p 工作区，不钳会在
            // 首次居中时算出负 y、底边压进任务栏）。
            if let Some(window) = app.get_webview_window("main") {
                let saved_width = db::get_setting_sync(app.handle(), "main_window_width")
                    .and_then(|raw| raw.parse::<f64>().ok())
                    .filter(|value| value.is_finite());
                let saved_height = db::get_setting_sync(app.handle(), "main_window_height")
                    .and_then(|raw| raw.parse::<f64>().ok())
                    .filter(|value| value.is_finite());
                if let (Some(width), Some(height)) = (saved_width, saved_height) {
                    // 最小值与 tauri.conf.json 的 min 尺寸一致，均含阴影边距。
                    let min_width = 440.0 + 2.0 * WINDOW_SHADOW_MARGIN;
                    let min_height = 420.0 + 2.0 * WINDOW_SHADOW_MARGIN;
                    // 上限 = 工作区逻辑尺寸 + 两侧阴影边距（可见面板恰好放
                    // 入工作区）。工作区比配置最小值还小（极端缩放组合）时
                    // min 赢；找不到显示器退化为只钳 min，同既有行为。
                    let (width, height) = match main_window_work_area(&window) {
                        Some((scale, _, _, work_w, work_h)) => {
                            let max_width = work_w as f64 / scale + 2.0 * WINDOW_SHADOW_MARGIN;
                            let max_height = work_h as f64 / scale + 2.0 * WINDOW_SHADOW_MARGIN;
                            (
                                width.clamp(min_width, max_width.max(min_width)),
                                height.clamp(min_height, max_height.max(min_height)),
                            )
                        }
                        None => (width.max(min_width), height.max(min_height)),
                    };
                    if let Err(e) = window.set_size(tauri::LogicalSize::new(width, height)) {
                        log::warn!("restore main window size failed: {e}");
                    }
                }
            }

            // Repair autostart entry if stale or broken
            platform::autostart::repair_autostart_if_needed();

            // Diagnose paste environment (logs + notifies if tools missing)
            clipboard::paste::diagnose_paste_environment();

            // Periodic pruning every hour（剪切板保留策略 + 定时粘贴历史淘汰）
            let prune_handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
                db::prune_old_records(&prune_handle).ok();
                db::prune_finished_scheduled_pastes(&prune_handle).ok();
                // 错误上报每小时巡检一轮：错过的上传窗口（前端上报时
                // 网络不可用等）在此补传（error_report.rs）。
                infra::error_report::spawn_upload_pass(prune_handle.clone());
            });

            // 定时粘贴调度线程：到点执行 / 提前提醒 / 错过标记（scheduler.rs）
            clipboard::scheduler::spawn(app.handle());

            // 每周自动备份线程：整库静默打包到用户目录 + N 份轮换
            // （auto_backup.rs；执行复用 db::backup::export_backup_internal）
            db::auto_backup::spawn(app.handle());

            // 错误上报启动扫描（opt-in）：延迟 10s 让开启动 IO 高峰，
            // 把上次运行遗留的未上报崩溃记录补传一轮（error_report.rs）。
            infra::error_report::spawn_startup_scan(app.handle());

            // 图片 OCR 回填线程：资源域图片的图内文字提取进检索
            // （ocr.rs；平台原生引擎全本地，延迟 10s 同上惯例）。
            db::ocr::spawn(app.handle());
            db::phash::spawn(app.handle());
            media::transcribe::spawn(app.handle());

            // ── 主窗口渲染层自愈看门狗 ──
            // 透明窗口的 WebView2 合成表面一旦死亡（GPU 设备丢失、整页重载
            // 竞态等），窗口保持 OS 可见但渲染近乎全透明——用户视角就是
            // 「窗口凭空消失」，且快捷键反复 show 也毫无视觉反馈（2026-11-01
            // 实测：画布页测速操作后窗口隐形，Ctrl+Alt+V 连按 8 次只能让
            // OS 状态横跳）。前端每 3s 发 main_window_heartbeat 心跳，本
            // 看门狗据此判定渲染层是否存活：超时先 hide/show 强制重合成，
            // 仍无心跳则由 Rust 侧触发 location.reload()——JS 已死时前端
            // 无法自救，必须由原生侧兜底。窗口隐藏（启动器常态）期间不判定。
            LAST_HEARTBEAT_MS.store(infra::clock::now_ms(), Ordering::Release);
            let watchdog_handle = app.handle().clone();
            std::thread::spawn(move || {
                let mut miss: u32 = 0;
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    let Some(window) = watchdog_handle.get_webview_window("main") else {
                        continue;
                    };
                    if !window.is_visible().unwrap_or(false) {
                        continue;
                    }
                    let last = LAST_HEARTBEAT_MS.load(Ordering::Acquire);
                    let now = infra::clock::now_ms();
                    if now.saturating_sub(last) < 15_000 {
                        if miss > 0 {
                            log::info!("[watchdog] main window heartbeat recovered");
                        }
                        miss = 0;
                        continue;
                    }
                    miss += 1;
                    match miss {
                        1 => {
                            log::warn!(
                                "[watchdog] main window heartbeat stale ({} ms) — hide/show kick",
                                now - last
                            );
                            let _ = window.hide();
                            std::thread::sleep(std::time::Duration::from_millis(120));
                            let _ = window.show();
                        }
                        2 => {
                            log::warn!("[watchdog] heartbeat still stale — reloading main webview");
                            let _ = window.eval("location.reload()");
                        }
                        _ => {
                            // 每 30s 重试重载，直到心跳恢复（人工重启前的自动兜底）。
                            if miss % 6 == 0 {
                                log::error!(
                                    "[watchdog] main webview not recovering ({} ms) — reload retry",
                                    now - last
                                );
                                let _ = window.eval("location.reload()");
                            }
                        }
                    }
                }
            });

            clipboard::clipboard::start_monitor(app.handle())?;

            app.handle().manage(platform::tray::TrayState {
                tray: std::sync::Mutex::new(None),
            });
            platform::tray::create_tray(app.handle())?;

            platform::shortcut::init_radial_menu_state(app.handle());

            // Linux-only: Unix-socket IPC lets external scripts control the
            // app (Ubuntu Settings → Keyboard → Custom Shortcuts). Windows
            // relies on native global hotkeys instead.
            #[cfg(target_os = "linux")]
            {
                let ipc_socket = platform::ipc::start_ipc_server(app.handle().clone());
                log::info!(
                    "IPC socket ready — use: echo show | nc -U {}",
                    ipc_socket.display()
                );
            }

            // Create hidden radial menu popup window
            {
                use tauri::WebviewUrl;
                use tauri::WebviewWindowBuilder;
                let _ = WebviewWindowBuilder::new(
                    app,
                    "radial-menu",
                    WebviewUrl::App("index.html?radial=1".into()),
                )
                .title("")
                // Linux：窗口一次性按"面板 + 满额扩展条带"创建（缩放系数
                // 与 show_radial_menu 的运行期期望一致），此后常规路径零
                // resize——GTK 对 resizable(false) 窗口的运行期 resize 不
                // 会联动 WebKit 视口（页面仍按旧宽度布局，扩展预览被视口
                // 右缘裁剪，实机复现），只能靠创建即定终尺寸根除。满额
                // 条带中超出实际预留的部分保持透明 + 点击穿透，无可见
                // 副作用。Windows：收起态窗口即面板大小（条带不进窗口，
                // 见 RADIAL_STRIP 注释），维持原尺寸。
                .inner_size(
                    {
                        #[cfg(target_os = "linux")]
                        {
                            (420.0 + 440.0 + 2.0 * WINDOW_SHADOW_MARGIN)
                                * windows::radial_window::radial_ui_scale(app.handle()) as f64
                        }
                        #[cfg(not(target_os = "linux"))]
                        {
                            420.0 + 2.0 * WINDOW_SHADOW_MARGIN
                        }
                    },
                    {
                        #[cfg(target_os = "linux")]
                        {
                            (650.0 + 2.0 * WINDOW_SHADOW_MARGIN)
                                * windows::radial_window::radial_ui_scale(app.handle()) as f64
                        }
                        #[cfg(not(target_os = "linux"))]
                        {
                            650.0 + 2.0 * WINDOW_SHADOW_MARGIN
                        }
                    },
                )
                .decorations(false)
                .transparent(true)
                .always_on_top(true)
                .visible(false)
                .shadow(false)
                .skip_taskbar(true)
                .resizable(false)
                .build()?;
                log::info!("Radial menu popup window created (transparent, rounded via CSS)");
            }

            #[cfg(target_os = "linux")]
            if let Some(window) = app.get_webview_window("radial-menu") {
                windows::radial_drag::install_radial_file_drag_source(app.handle(), &window)
                    .map_err(|error| format!("安装径向菜单文件拖动源失败: {error}"))?;
                // Linux 常驻模型：启动即映射（内容不可见由前端初始
                // visible=false 保证），随后清空输入区域让所有点击穿透。
                // 此后显示/隐藏只切换 web 内容可见性 + 输入区域 + 焦点，
                // 窗口几何从不改变：窗管既无 map/unmap 动画可播（退场
                // 动画作用于"面板+条带"偏心大矩形，见 RADIAL_MENU_SHOWN），
                // 也无移屏外请求可钳制（实测会被钳回工作区左上角）。
                let _ = window.show();
                platform::shortcut::clear_radial_input(&window);
            }

            // Create hidden standalone clipboard-create popup window.
            // skip_taskbar(false)：新建窗口需要任务栏入口——最小化后可从
            // 任务栏点击还原（此前 true 使最小化即孤儿窗口，无入口可寻）。
            {
                use tauri::WebviewUrl;
                use tauri::WebviewWindowBuilder;
                let _ = WebviewWindowBuilder::new(
                    app,
                    "clipboard-create",
                    WebviewUrl::App("index.html?clipboard-create=1".into()),
                )
                .title("新建")
                .inner_size(
                    560.0 + 2.0 * WINDOW_SHADOW_MARGIN,
                    520.0 + 2.0 * WINDOW_SHADOW_MARGIN,
                )
                .decorations(false)
                .transparent(true)
                .always_on_top(true)
                .visible(false)
                .shadow(false)
                .skip_taskbar(false)
                .resizable(true)
                .min_inner_size(
                    480.0 + 2.0 * WINDOW_SHADOW_MARGIN,
                    380.0 + 2.0 * WINDOW_SHADOW_MARGIN,
                )
                .build()?;
                log::info!("Clipboard create popup window created");
            }

            // Create hidden screenshot overlay window：触发时按光标屏几何
            // 铺满/适配（ingest::screenshot::start_session），平时零开销。resizable
            // (true) 是刻意的——Linux GTK 对 resizable(false) 窗口的运行期
            // resize 不联动 WebKit 视口（radial 窗口注释实证），遮罩窗每次
            // 触发都要按目标屏改尺寸，必须让 resize 生效。
            {
                use tauri::WebviewUrl;
                use tauri::WebviewWindowBuilder;
                let _ = WebviewWindowBuilder::new(
                    app,
                    "screenshot-overlay",
                    WebviewUrl::App("index.html?screenshot=1".into()),
                )
                .title("")
                .inner_size(320.0, 240.0)
                .decorations(false)
                .transparent(true)
                .always_on_top(true)
                .visible(false)
                .shadow(false)
                .skip_taskbar(true)
                .resizable(true)
                .build()?;
                log::info!("Screenshot overlay window created");
            }

            // 截图帧工作目录的过期清理（24h 前的 frame-/pin-/shot-/ocr-）。
            ingest::screenshot::init(app.handle());

            // 资源管理器右键动词（幂等注册）+ 应用未运行时的右键路径补入库。
            #[cfg(target_os = "windows")]
            {
                ingest::shell_collect::register();
                if let Some(path) = ingest::shell_collect::take_pending() {
                    let app = app.handle().clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        match crate::db::import_file_into_library_opts(&app, &path, "", "") {
                            Ok((relative, kind, _)) => {
                                log::info!("[shell-collect] 本实例入库 {path} → {relative} kind={kind}");
                                let _ = app.emit("resource-groups-changed", ());
                            }
                            Err(error) => log::warn!("[shell-collect] 入库失败 {path}: {error}"),
                        }
                    });
                }
            }

            if let Ok(key) = db::get_setting(app.handle().clone(), "shortcut_key".to_string()) {
                let key = key.trim().to_string();
                if !key.is_empty() {
                    match platform::shortcut::register_keyboard_shortcut(app.handle(), &key) {
                        Ok(()) => *platform::shortcut::MAIN_SHORTCUT_KEY.lock().unwrap() = key,
                        Err(e) => {
                            log::warn!("Failed to register keyboard shortcut '{}': {}", key, e);
                            // 注册失败用户在界面上毫无感知（以为应用坏了），主窗口补一条提示
                            platform::shortcut::record_shortcut_failure("main", &key, &e.to_string());
                        }
                    }
                }
            }

            // Register radial menu shortcut
            if let Ok(key) = db::get_setting(app.handle().clone(), "shortcut_radial".to_string()) {
                let key = key.trim().to_string();
                if !key.is_empty() {
                    match platform::shortcut::register_keyboard_shortcut(app.handle(), &key) {
                        Ok(()) => *platform::shortcut::RADIAL_SHORTCUT_KEY.lock().unwrap() = key,
                        Err(e) => {
                            log::warn!("Failed to register radial shortcut '{}': {}", key, e);
                            platform::shortcut::record_shortcut_failure("radial", &key, &e.to_string());
                        }
                    }
                }
            }

            // Register standalone clipboard create shortcut
            if let Ok(key) = db::get_setting(
                app.handle().clone(),
                "shortcut_clipboard_create".to_string(),
            ) {
                let key = key.trim().to_string();
                if !key.is_empty() {
                    match platform::shortcut::register_keyboard_shortcut(app.handle(), &key) {
                        Ok(()) => *platform::shortcut::CLIPBOARD_CREATE_SHORTCUT_KEY.lock().unwrap() = key,
                        Err(e) => {
                            log::warn!(
                                "Failed to register clipboard create shortcut '{}': {}",
                                key,
                                e
                            );
                            platform::shortcut::record_shortcut_failure("clipboard_create", &key, &e.to_string());
                        }
                    }
                }
            }

            // Register screenshot shortcut（默认 Ctrl+Shift+A，schema 预置）
            if let Ok(key) = db::get_setting(app.handle().clone(), "shortcut_screenshot".to_string()) {
                let key = key.trim().to_string();
                if !key.is_empty() {
                    match platform::shortcut::register_keyboard_shortcut(app.handle(), &key) {
                        Ok(()) => *platform::shortcut::SCREENSHOT_SHORTCUT_KEY.lock().unwrap() = key,
                        Err(e) => {
                            log::warn!("Failed to register screenshot shortcut '{}': {}", key, e);
                            platform::shortcut::record_shortcut_failure("screenshot", &key, &e.to_string());
                        }
                    }
                }
            }

            // Windows: 含 Win 修饰键的快捷键（如 Win+V/Win+B）被系统组件
            // 通过 RegisterHotKey 占用，注册必然失败；由低级键盘钩子接管。
            // 拦截表为空（用户全部使用普通组合键）时不安装钩子。
            #[cfg(target_os = "windows")]
            platform::shortcut::refresh_win_hook_combos(app.handle());

            // Show main window when not auto-started (after all init is done)
            if !is_autostart {
                show_main_window(app.handle(), "startup", true);
            } else {
                log::info!("[show_main_window] startup hidden by --hidden");
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // 主窗口焦点/关闭事件落日志：窗口「凭空消失」类问题的取证依赖
            // 这条时间线（2026-11-01 事故：快捷键反复 show 却无任何日志可
            // 查时序）。仅记录主窗口，事件量与用户交互同频，不刷屏。
            if window.label() != "main" {
                return;
            }
            match event {
                tauri::WindowEvent::Focused(focused) => {
                    log::info!("[window] main focused={focused}");
                }
                tauri::WindowEvent::CloseRequested { .. } => {
                    log::info!("[window] main close requested");
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            db::list_clipboard_records,
            clipboard::clipboard::save_stash_record,
            clipboard::clipboard::get_stash_record_images,
            clipboard::clipboard::read_clipboard_image_base64,
            clipboard::clipboard::read_clipboard_file_paths,
            db::get_clipboard_record_content,
            db::update_clipboard_record_content,
            db::delete_clipboard_records,
            db::list_phrase_groups,
            db::create_phrase_group,
            db::update_phrase_group,
            db::delete_phrase_group,
            db::list_phrases,
            db::create_phrase,
            db::create_file_phrase,
            db::update_phrase,
            db::update_file_phrase,
            db::delete_phrases,
            db::touch_clipboard_usage,
            db::touch_phrase_usage,
            db::list_all_phrases,
            db::select_quick_input_file,
            db::get_quick_input_file_limit,
            db::get_quick_input_file_info,
            db::read_quick_input_text_preview,
            db::read_clipboard_text_preview,
            db::read_resource_text_preview,
            db::read_stash_text_preview,
            db::read_resource_text_detail,
            db::list_resource_annotations,
            db::add_resource_annotation,
            db::remove_resource_annotation,
            db::remove_resource_annotations_in_range,
            db::clear_resource_annotations,
            db::read_text_file_content,
            db::write_resource_text_content,
            db::list_resource_text_versions,
            db::get_resource_text_version_content,
            db::restore_resource_text_version,
            db::clear_resource_text_versions,
            db::get_setting,
            db::list_all_settings,
            db::set_setting,
            db::set_setting_skip_migrate,
            db::set_settings_batch,
            clipboard::paste::paste_text,
            clipboard::paste::paste_text_terminal,
            clipboard::paste::paste_phrase_text,
            clipboard::paste::get_paste_backend_status,
            clipboard::paste::paste_text_file,
            clipboard::paste::paste_image,
            clipboard::paste::paste_image_file,
            clipboard::paste::paste_stash_record,
            clipboard::paste::paste_file,
            clipboard::paste::paste_files,
            clipboard::paste::paste_files_then_text,
            db::list_scheduled_pastes,
            db::create_scheduled_paste,
            db::cancel_scheduled_paste,
            db::delete_scheduled_paste,
            windows::radial_drag::arm_radial_file_drag,
            windows::radial_drag::cancel_radial_file_drag,
            windows::radial_drag::start_radial_file_drag,
            platform::shortcut::set_radial_hit_area,
            platform::shortcut::hide_radial_menu,
            debug_log,
            db::get_image_base64,
            db::get_image_thumbnail,
            db::get_resource_file_thumbnail,
            db::load_resource_video_poster,
            db::save_resource_video_poster,
            db::get_storage_path,
            db::select_storage_folder,
            db::get_resource_library_path,
            db::get_resource_library_revision,
            db::set_resource_library_path,
            db::select_resource_library_folder,
            db::list_resource_groups,
            db::reorder_resource_groups,
            db::create_resource_group,
            db::update_resource_group,
            db::delete_resource_group,
            db::open_resource_group,
            db::open_resource_file,
            db::reveal_resource_file,
            db::open_external_url,
            db::move_resource_records,
            db::move_resource_group,
            db::rename_resource_file,
            db::set_resource_note,
            db::list_all_tags,
            db::get_record_tags,
            db::set_record_tags,
            db::add_record_tags,
            db::remove_record_tag,
            db::rename_tag,
            db::delete_tag,
            db::recheck_missing_resources,
            db::find_resource_trace_candidates,
            db::trace_relink_resource,
            db::select_resource_trace_file,
            db::project_list_shows,
            db::project_create_show,
            db::project_rename_show,
            db::project_delete_show,
            db::project_list_episodes,
            db::project_create_episode,
            db::project_update_episode,
            db::project_reorder_episodes,
            db::project_delete_episode,
            db::project_set_episode_characters,
            db::project_list_characters,
            db::project_create_character,
            db::project_set_character_voice,
            db::project_set_references,
            db::project_set_image_bindings,
            db::project_update_character,
            db::project_delete_character,
            db::project_list_locations,
            db::project_create_location,
            db::project_update_location,
            db::project_delete_location,
            db::project_list_props,
            db::project_create_prop,
            db::project_update_prop,
            db::project_delete_prop,
            db::project_create_scene,
            db::project_update_scene,
            db::project_reorder_scenes,
            db::project_delete_scene,
            db::project_create_shot,
            db::project_update_shot,
            db::project_reorder_shots,
            db::project_delete_shot,
            db::project_set_shot_characters,
            db::project_set_shot_props,
            db::project_link_asset,
            db::project_import_asset,
            db::import_resource_file,
            db::project_update_asset,
            db::project_unlink_asset,
            db::project_save_canvas_layout,
            db::project_link_assets,
            db::project_unlink_assets,
            db::project_set_episode_output,
            db::project_set_episode_locations,
            db::project_set_episode_props,
            db::project_add_segment,
            db::project_remove_segment,
            db::project_move_segment,
            db::project_set_segment_asset,
            db::project_link_node,
            db::project_unlink_node,
            db::project_cleanup_asset_links,
            db::project_list_prompts,
            db::project_create_prompt,
            db::project_update_prompt,
            db::project_delete_prompt,
            db::project_get_episode_overview,
            db::project_search,
            db::canvas_list,
            db::canvas_get,
            db::canvas_create,
            db::canvas_rename,
            db::canvas_delete,
            db::canvas_set_viewport,
            db::canvas_create_node,
            db::canvas_update_node,
            db::canvas_save_layout,
            db::canvas_delete_node,
            db::canvas_connect,
            db::canvas_rewire,
            db::canvas_delete_connection,
            db::canvas_set_groups,
            ai::ai_generate_image,
            ai::ai_test_channel,
            ai::ai_list_models,
            ai::ai_text_generate,
            db::phash::find_duplicate_image_groups,
            media::transcribe::transcription_model_status,
            media::transcribe::transcription_model_download,
            media::transcribe::transcription_cancel_download,
            media::canvas_media::canvas_pick_media_file,
            media::canvas_media::canvas_authorize_media,
            media::canvas_media::canvas_pick_save_dir,
            media::canvas_media::canvas_save_to_library,
            media::canvas_media::canvas_export_to_path,
            media::canvas_media::canvas_extract_video_frame,
            media::canvas_media::canvas_video_timeline,
            media::canvas_media::canvas_seek_video_frame,
            media::canvas_media::canvas_convert_video_gif,
            media::canvas_media::canvas_extract_audio,
            media::canvas_media::canvas_trim_video,
            ai::ai_cancel_generation,
            media::media_server::get_media_server_origin,
            platform::shortcut::update_shortcut,
            platform::shortcut::update_radial_shortcut,
            platform::shortcut::update_clipboard_create_shortcut,
            platform::shortcut::update_screenshot_shortcut,
            platform::shortcut::set_radial_menu_enabled,
            platform::shortcut::open_clipboard_create,
            platform::tray::update_tray_language,
            db::list_ai_channels,
            db::create_ai_channel,
            db::update_ai_channel,
            db::delete_ai_channel,
            db::reorder_ai_channels,
            db::set_ai_channel_enabled,
            db::restore_ai_channel,
            db::save_api_key_label,
            db::set_user_api_key,
            db::reorder_phrase_groups,
            db::reorder_phrases,
            db::set_clipboard_record_pinned,
            db::list_trash_items,
            db::trash_items_count,
            db::restore_trash_item,
            db::restore_trash_items,
            db::purge_trash_items,
            db::backup::export_backup,
            db::backup::cancel_backup_export,
            db::backup::preview_backup,
            db::backup::import_backup,
            db::backup::select_backup_save_path,
            db::backup::select_backup_zip_path,
            db::auto_backup::select_backup_folder,
            db::auto_backup::open_backup_folder,
            db::auto_backup::run_auto_backup_now,
            db::move_phrases_to_top,
            platform::shortcut::take_startup_shortcut_failures,
            toggle_always_on_top,
            main_window_heartbeat,
            platform::autostart::set_autostart,
            platform::autostart::is_autostart_enabled,
            platform::autostart::validate_autostart,
            infra::error_report::report_frontend_error,
            infra::error_report::open_crash_log_dir,
            infra::error_report::upload_pending_error_reports,
            ingest::collect::get_collect_server_info,
            ingest::collect::collect_submit_manual,
            ingest::collect::collect_recent_tasks,
            ingest::extension_install::get_extension_dir,
            ingest::extension_install::open_extension_dir,
            ingest::lan_share::get_lan_share_info,
            ingest::lan_share::set_lan_share_enabled,
            ingest::lan_share::set_lan_share_port,
            ingest::lan_share::regenerate_lan_share_token,
            ingest::lan_share::lan_share_qrcode,
            ingest::screenshot::screenshot_cancel,
            ingest::screenshot::screenshot_save_to_library,
            ingest::screenshot::screenshot_copy_clipboard,
            ingest::screenshot::screenshot_pin,
            ingest::screenshot::screenshot_ocr,
            ingest::screenshot::screenshot_translate,
            ingest::screenshot::screenshot_copy_png_dataurl,
            ingest::screenshot::screenshot_overlay_ready,
            ingest::screenshot::screenshot_pin_data,
            ingest::screenshot::screenshot_pin_fit,
            ingest::screenshot::screenshot_pin_close,
            ingest::screenshot::screenshot_pin_set_top,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            // 应用曾出现无日志的静默退出（表现为整个应用消失），在退出链路
            // 留下痕迹以区分「正常请求退出」与「崩溃」。
            if let tauri::RunEvent::ExitRequested { code, .. } = event {
                log::info!("[exit] ExitRequested code={code:?}");
            }
        });
}
