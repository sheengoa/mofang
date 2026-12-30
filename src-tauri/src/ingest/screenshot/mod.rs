//! 截图与贴图编排层：快捷键触发 → 抓帧 → 遮罩窗选区 → 五动作
//! （入库 / 复制 / 贴图 / 识图取字 / 翻译）+ 贴图窗生命周期。
//!
//! 数据流（v1，单光标屏口径）：
//!   trigger（快捷键/托盘/IPC）→ capture（平台抓帧，见 capture.rs）
//!   → 帧存 SESSION_FRAME + 原始 RGBA 落 {存储目录}/screenshot/frame-*.rgba
//!   → 遮罩窗（screenshot-overlay，启动预建隐藏）在隐藏态铺满该屏
//!   → 前端 emit "screenshot-session" 拿文件路径 fetch 原始字节、
//!     putImageData 上屏（不走 PNG：编码 4K 帧实测数百 ms 起、解码又要
//!     百 ms 级，是快捷键到出画面的最大延迟源；原始直传两端都免编解码）
//!   → 前端回执 screenshot_overlay_ready（带会话序号）→ 后端置顶亮窗
//!     （微信式「画好才亮」：首帧不可见绝不亮窗，唤起无黑闪；超时兜底）
//!   → 动作命令以图像像素坐标裁剪 SESSION_FRAME，不再碰屏幕。
//!
//! 会话生命周期：trigger 再按一次 = 取消（toggle 语义）；任一落盘动作
//! 成功后自动收场（hide_session）。OCR / 翻译例外——结果还挂在遮罩上，
//! 保持会话给用户继续框选。收场是「先 hide 后发 SESSION_END_EVENT」的
//! 有序对（同一主线程闭包）：遮罩窗在隐藏期复位，下次唤起不从上一会话
//! 残留起步，收起瞬间也不会闪出复位黑幕。

mod capture;
mod pins;
mod translate;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::infra::offload::blocking_io;

/// 会话帧推送事件：遮罩窗监听并加载帧显示。
const SESSION_EVENT: &str = "screenshot-session";
/// 会话收场事件：遮罩窗在隐藏期据此把上一会话的选区/动作条/帧清掉。
/// 必须在隐藏期复位——若等下次 start 推流才复位，show 与事件到达之间
/// 的间隙里窗口会把上一会话的残留闪现出来（用户可感知的闪烁）。
const SESSION_END_EVENT: &str = "screenshot-session-end";
/// 抓帧工作文件目录名（{存储目录}/screenshot）。存储目录在媒体服务
/// 应用管理目录白名单内，帧文件无需额外授权即可被遮罩窗加载。
const FRAME_DIR_NAME: &str = "screenshot";
/// 帧工作文件的保留期：会话结束后文件即无引用，但立刻删会打断极端慢
/// 的加载（实际加载秒级完成，2h 已是很宽的余量）。原始 RGBA 帧比 PNG
/// 大数倍，保留期不宜再长。贴图窗引用的 pin-*.png 不在此列（见
/// prune 的 pending 保留名单）。
const FRAME_KEEP_MS: i64 = 2 * 60 * 60 * 1000;

pub(crate) struct Frame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// 进行中的会话：完整帧（内存，供动作裁剪）。遮罩显示走帧文件，会话
/// 结构本身不再持有路径。
struct SessionFrame {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

static SESSION_FRAME: Mutex<Option<SessionFrame>> = Mutex::new(None);
static TRIGGERING: AtomicBool = AtomicBool::new(false);
/// 会话序号：随 payload 下发、前端首帧就绪回执时原样带回，亮窗闸按序
/// 号匹配放行——旧会话迟到的就绪回执不会误放新会话的闸。
static SESSION_SEQ: AtomicU64 = AtomicU64::new(0);
/// 首帧就绪闸（微信式「画好才亮」）：start_session 在 emit 会话事件前
/// 塞入 (seq, Sender)，前端 putImageData 完成后调 screenshot_overlay_ready
/// 回执，触发线程收到才亮窗。此前是「先亮窗再等前端加载帧」，空窗期
/// webview 停在黑幕上——用户实测唤起瞬间黑闪一下再出画面。等待有超时
/// 兜底：webview 异常时最多迟 2.5s 亮黑幕，快捷键永不吞。
static READY_GATE: Mutex<Option<(u64, std::sync::mpsc::Sender<u64>)>> = Mutex::new(None);
/// 首帧就绪等待上限。
const READY_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) fn is_wayland() -> bool {
    std::env::var("WAYLAND_DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

/// RAII：触发进行中标志必定复位（抓帧/portal 等待中途失败也不卡死
/// 后续触发）。
struct TriggerGuard;

impl Drop for TriggerGuard {
    fn drop(&mut self) {
        TRIGGERING.store(false, Ordering::SeqCst);
    }
}

// ── 会话帧工作文件 ──────────────────────────────────────────────────

fn frame_dir<R: tauri::Runtime>(app: &AppHandle<R>) -> PathBuf {
    crate::db::get_storage_dir(app).join(FRAME_DIR_NAME)
}

/// 清理过期的帧工作文件（frame-/pin-/shot-/ocr- 前缀都算本模块产物）。
/// 只清保留期前的文件；`keep` 里的绝对路径（活着贴图窗的 pin-* 引用）
/// 跳过——贴图窗可能挂很多天，其文件绝不能当工作文件清掉。
fn prune_stale_files(dir: &Path, keep: &std::collections::HashSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let cutoff = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
        .saturating_sub(FRAME_KEEP_MS);
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        if keep.contains(&entry.path().to_string_lossy().into_owned()) {
            continue;
        }
        let fresh = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .is_some_and(|modified| modified > cutoff);
        if !fresh {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// 启动清理（lib.rs setup 调用）：上一轮残留的帧工作文件不堆积；
/// 活着贴图窗引用的文件除外。
pub fn init(app: &AppHandle) {
    let dir = frame_dir(app);
    if dir.is_dir() {
        prune_stale_files(&dir, &pins::pending_paths());
    }
}

// ── 触发与会话编排 ──────────────────────────────────────────────────

/// 快捷键 / 托盘 / IPC 的统一入口。遮罩窗已显示时再按 = 取消当前会话；
/// 否则后台线程起会话（抓帧在 Windows/X11 是百毫秒级，Wayland portal
/// 会阻塞到用户在系统 UI 里完成选区——绝不能占住快捷键分发线程）。
pub fn trigger(app: &AppHandle) {
    if TRIGGERING.swap(true, Ordering::SeqCst) {
        log::info!("[screenshot] trigger skipped (re-entrant)");
        return;
    }
    // toggle 取消路径不走后台线程：收场动作轻，立刻放行下次触发。
    if let Some(overlay) = app.get_webview_window("screenshot-overlay") {
        if crate::windows::radial_window::is_popup_visible_for_toggle(&overlay) {
            log::info!("[screenshot] overlay visible — canceling session");
            hide_session(app);
            TRIGGERING.store(false, Ordering::SeqCst);
            return;
        }
    }
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("screenshot-trigger".into())
        .spawn(move || {
            let _guard = TriggerGuard;
            start_session(&handle);
        });
    if spawned.is_err() {
        TRIGGERING.store(false, Ordering::SeqCst);
        log::error!("[screenshot] trigger thread spawn failed");
    }
}

/// 光标所在显示器的全屏矩形（物理像素，任务栏也算进选区背景）。
fn monitor_rect_containing(
    window: &WebviewWindow,
    cursor_x: i32,
    cursor_y: i32,
) -> Option<(i32, i32, u32, u32)> {
    let monitors = window.available_monitors().ok()?;
    monitors
        .into_iter()
        .find(|monitor| {
            let pos = monitor.position();
            let size = monitor.size();
            cursor_x >= pos.x
                && cursor_x < pos.x + size.width as i32
                && cursor_y >= pos.y
                && cursor_y < pos.y + size.height as i32
        })
        .map(|monitor| {
            let pos = monitor.position();
            let size = monitor.size();
            (pos.x, pos.y, size.width, size.height)
        })
}

/// 交互帧（portal 回传即成图）的显示尺寸：钳进光标屏工作区的 80%，
/// 不放大只缩小。纯函数便于单测。
fn fit_display_size(width: u32, height: u32, max_w: f64, max_h: f64) -> (f64, f64) {
    let (w, h) = (f64::from(width), f64::from(height));
    if w <= 0.0 || h <= 0.0 {
        return (1.0, 1.0);
    }
    let scale = (max_w / w).min(max_h / h).min(1.0).max(0.01);
    ((w * scale).round().max(1.0), (h * scale).round().max(1.0))
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionPayload {
    /// 帧文件绝对路径（前端经媒体服务 URL 加载）。
    path: String,
    width: u32,
    height: u32,
    /// false = portal 已带选区（Wayland），前端直接展示整帧动作条；
    /// true = 前端自行框选。
    selectable: bool,
    /// 会话序号：前端首帧就绪回执时原样带回，亮窗闸按序号匹配放行。
    seq: u64,
    /// 光标初始位置（遮罩窗逻辑坐标）：亮窗即出十字线，不必等首次鼠标
    /// 移动（微信亮窗瞬间十字线就在光标处）。取不到时缺席。
    cursor_x: Option<f64>,
    cursor_y: Option<f64>,
}

fn start_session(app: &AppHandle) {
    let started = std::time::Instant::now();
    let Some(overlay) = app.get_webview_window("screenshot-overlay") else {
        log::warn!("[screenshot] overlay window not found");
        return;
    };
    let cursor = crate::windows::radial_window::get_cursor_position();
    let interactive = cfg!(target_os = "linux") && is_wayland();
    let request = if interactive {
        capture::CaptureRequest::Interactive
    } else {
        match monitor_rect_containing(&overlay, cursor.0, cursor.1) {
            Some((x, y, width, height)) => capture::CaptureRequest::Region { x, y, width, height },
            None => {
                log::warn!("[screenshot] no monitor found for cursor ({}, {})", cursor.0, cursor.1);
                return;
            }
        }
    };
    let frame = match capture::capture(request) {
        Ok(frame) => frame,
        Err(error) => {
            log::warn!("[screenshot] capture failed: {error}");
            return;
        }
    };
    let capture_ms = started.elapsed().as_secs_f64() * 1000.0;
    let dir = frame_dir(app);
    if let Err(error) = std::fs::create_dir_all(&dir) {
        log::warn!("[screenshot] create frame dir failed: {error}");
        return;
    }
    prune_stale_files(&dir, &pins::pending_paths());
    // 原始 RGBA 直落盘（免 PNG 编码：那是快捷键到出画面的最大延迟源，
    // 实测 debug 构建一屏 700ms 起；遮罩端 putImageData 也不需要解码）。
    let path = dir.join(format!("frame-{}.rgba", uuid::Uuid::new_v4()));
    if let Err(error) = std::fs::write(&path, &frame.rgba) {
        log::warn!("[screenshot] 写入帧文件失败: {error}");
        return;
    }
    let write_ms = started.elapsed().as_secs_f64() * 1000.0 - capture_ms;

    let frame_w = frame.width;
    let frame_h = frame.height;
    *SESSION_FRAME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(SessionFrame {
        rgba: frame.rgba,
        width: frame_w,
        height: frame_h,
    });
    let seq = SESSION_SEQ.fetch_add(1, Ordering::SeqCst) + 1;

    // 光标初始位置：物理像素 → 遮罩窗逻辑坐标（窗口原点 = 显示器原点），
    // 前端亮窗即在此处出十字线，不等首次鼠标移动（微信亮窗瞬间十字线就
    // 在光标处）。
    let mut cursor_x = None;
    let mut cursor_y = None;

    if interactive {
        // 系统选区回传：遮罩窗收缩为图片适配尺寸，居中于光标屏（整帧即
        // 选区，无框选十字线，不需要光标初始位置）。
        let monitor = monitor_rect_containing(&overlay, cursor.0, cursor.1);
        let scale = overlay
            .current_monitor()
            .ok()
            .flatten()
            .map(|m| m.scale_factor())
            .unwrap_or(1.0);
        let (max_w, max_h) = monitor.map_or(
            (1000.0, 700.0),
            |(_, _, w, h)| (f64::from(w) / scale * 0.8, f64::from(h) / scale * 0.8),
        );
        let (dw, dh) = fit_display_size(frame_w, frame_h, max_w, max_h);
        let _ = overlay.set_size(tauri::LogicalSize::new(dw, dh));
        if let Some((x, y, w, h)) = monitor {
            let _ = overlay.set_position(tauri::PhysicalPosition::new(
                x + ((f64::from(w) - dw * scale) / 2.0).round() as i32,
                y + ((f64::from(h) - dh * scale) / 2.0).round() as i32,
            ));
        }
    } else {
        let _ = overlay.set_size(tauri::PhysicalSize::new(frame_w, frame_h));
        // 窗口原点 = 光标屏物理原点：铺满该屏。这步不可省——窗口预建在
        // 任意位置，漏掉 set_position 会得到「桌面左上露出一条活的、冻结
        // 画面整体错位拖出屏外」的观感（真机踩过）。
        if let Some((x, y, _, _)) = monitor_rect_containing(&overlay, cursor.0, cursor.1) {
            let _ = overlay.set_position(tauri::PhysicalPosition::new(x, y));
            let scale = overlay.scale_factor().unwrap_or(1.0);
            cursor_x = Some(f64::from(cursor.0 - x) / scale);
            cursor_y = Some(f64::from(cursor.1 - y) / scale);
        }
    }

    let payload = SessionPayload {
        path: path.to_string_lossy().into_owned(),
        width: frame_w,
        height: frame_h,
        selectable: !interactive,
        seq,
        cursor_x,
        cursor_y,
    };

    // 微信式「画好才亮」：先在隐藏态完成 resize/定位与事件下发，等前端
    // putImageData 完成的首帧就绪回执（按 seq 匹配）再置顶 + 激活亮窗。
    // 此前的顺序是亮窗 → 发事件 → 前端加载帧，空窗期 webview 停在黑幕
    // 上——唤起瞬间黑闪一下再出画面（用户实测可感知）。等待带超时兜底：
    // webview 异常时最多迟 READY_TIMEOUT 亮黑幕，快捷键永不吞。
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    *READY_GATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((seq, ready_tx));
    let _ = app.emit(SESSION_EVENT, &payload);
    let painted = match ready_rx.recv_timeout(READY_TIMEOUT) {
        Ok(_) => true,
        Err(_) => {
            log::warn!("[screenshot] 首帧就绪等待超时（{:?}），兜底亮窗", READY_TIMEOUT);
            false
        }
    };
    // 消费闸位：迟到的就绪回执无处可投，自然失效。
    *READY_GATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    // 置顶 + 激活（X11 pager 激活；Windows 后台进程 force focus）。
    crate::windows::radial_window::raise_always_on_top(&overlay);
    #[cfg(target_os = "windows")]
    crate::platform::win_hook::force_focus_window(&overlay);
    // 几何诊断：亮窗后的实际位置/尺寸必须等于目标屏物理矩形，偏了或小了
    // 就会出现「桌面露出一条、冻结画面错位一份」的观感。
    log::info!(
        "[screenshot] overlay geom pos={:?} size={:?} scale={:?} visible={:?} minimized={:?} fullscreen={:?}",
        overlay.outer_position(),
        overlay.inner_size(),
        overlay.scale_factor(),
        overlay.is_visible(),
        overlay.is_minimized(),
        overlay.is_fullscreen(),
    );
    log::info!(
        "[screenshot] session started {frame_w}x{frame_h} interactive={interactive} capture={capture_ms:.0}ms write={write_ms:.0}ms painted={painted} total={:.0}ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
}

/// 前端首帧就绪回执：seq 匹配当前闸位才放行亮窗（旧会话迟到的回执不
/// 误放新会话的闸）。无 IO 的轻命令，同步即可。
#[tauri::command]
pub fn screenshot_overlay_ready(seq: u64) -> Result<(), String> {
    let guard = READY_GATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((wait_seq, tx)) = guard.as_ref() {
        if *wait_seq == seq {
            let _ = tx.send(seq);
        }
    }
    Ok(())
}

fn hide_session(app: &AppHandle) {
    *SESSION_FRAME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    // 有序收起：hide 与复位事件投进同一主线程闭包先后执行——hide 落地
    // 之后才 emit，前端的清场（卸载画布、重绘黑幕）必然发生在不可见期。
    // 旧顺序（emit → hide）在「webview 处理 JS」与「主线程执行 hide」两
    // 条异步投递之间存在竞态：复位可能抢在隐藏前执行，收起瞬间在屏幕
    // 上闪一帧黑幕（用户实测可感知）。全部隐藏出口——toggle 取消 /
    // screenshot_cancel / 动作成功收场——都收口在本函数。
    if let Some(overlay) = app.get_webview_window("screenshot-overlay") {
        let hider = overlay.clone();
        let emitter = app.clone();
        let _ = overlay.run_on_main_thread(move || {
            let _ = hider.hide();
            let _ = emitter.emit(SESSION_END_EVENT, ());
        });
    } else {
        let _ = app.emit(SESSION_END_EVENT, ());
    }
}

/// 取选区对应的裁剪帧（无会话/无交集报错）。
fn take_selection(x: i64, y: i64, width: i64, height: i64) -> Result<Frame, String> {
    let guard = SESSION_FRAME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let session = guard.as_ref().ok_or("没有进行中的截图会话")?;
    capture::crop_rgba(&session.rgba, session.width, session.height, x, y, width, height)
        .ok_or_else(|| "选区与截图无交集".to_string())
}

/// 动作帧源二选一：无标注裁会话帧（历史路径，行为零变化）；有标注解码
/// 前端按选区合成的 PNG dataUrl——标注画布与帧同分辨率，合成图即最终
/// 图，四个动作（入库/复制/贴图/识图）所见即所得共用此入口。
fn action_source(
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    annotated: Option<String>,
) -> Result<Frame, String> {
    match annotated {
        Some(data_url) => decode_png_frame(&data_url),
        None => take_selection(x, y, width, height),
    }
}

/// 标注合成图 dataUrl → Frame：剥 data:image/png;base64, 前缀 → base64
/// 解码 → PNG 解码 → rgba8。与 save_resource_video_poster（db/media.rs）
/// 同一套 dataUrl 处理口径。
fn decode_png_frame(data_url: &str) -> Result<Frame, String> {
    const PREFIX: &str = "data:image/png;base64,";
    let payload = data_url.strip_prefix(PREFIX).ok_or("标注图 dataUrl 格式不符")?;
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|e| format!("标注图 base64 解码失败: {e}"))?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("标注图 PNG 解码失败: {e}"))?;
    let (width, height) = (img.width(), img.height());
    Ok(Frame {
        rgba: img.to_rgba8().into_raw(),
        width,
        height,
    })
}

// ── 动作命令（裁帧/慢活全走 blocking_io，守卫规则 32）───────────────

#[tauri::command]
pub fn screenshot_cancel(app: AppHandle) -> Result<(), String> {
    hide_session(&app);
    Ok(())
}

// 动作命令的收场时序（微信式即时消失）：确认 → 裁帧（纯内存，快）→
// 立刻隐藏遮罩 → 编码/落盘/剪贴板/入库等慢活在遮罩消失后进行。此前是
// 慢活全部做完才收场，暗幕在确认后还挂几十到几百毫秒才突然消失——
// 用户实测「双击确认时闪烁」。取帧失败的报错路径仍发生在可见期（错误
// 条挂在遮罩上）；遮罩收场后的失败仅日志（错误无处可挂，均属罕见路径：
// 剪贴板重试耗尽 / 落盘失败）。

#[tauri::command]
pub async fn screenshot_save_to_library(
    app: AppHandle,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    annotated: Option<String>,
) -> Result<serde_json::Value, String> {
    let source = blocking_io(move || action_source(x, y, width, height, annotated)).await?;
    hide_session(&app);
    let work_app = app.clone();
    blocking_io(move || screenshot_save_to_library_work(&work_app, source)).await
}

fn screenshot_save_to_library_work(
    app: &AppHandle,
    crop: Frame,
) -> Result<serde_json::Value, String> {
    let png = capture::encode_png(&crop)?;
    let dir = frame_dir(app);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建截图目录失败: {e}"))?;
    let temp = dir.join(format!("shot-{}.png", uuid::Uuid::new_v4()));
    std::fs::write(&temp, png).map_err(|e| format!("写入截图失败: {e}"))?;
    let group = crate::db::get_setting_sync(app, "screenshot_default_group").unwrap_or_default();
    let base_name = format!(
        "截图 {}",
        chrono::Local::now().format("%Y-%m-%d %H-%M-%S")
    );
    let result = crate::db::import_file_into_library_opts(
        app,
        temp.to_string_lossy().as_ref(),
        group.trim(),
        &base_name,
    );
    // 入库已复制走临时文件，无论成败都删（失败时避免残留）。
    let _ = std::fs::remove_file(&temp);
    let (relative, _kind, name) = result.map_err(|e| {
        log::warn!("[screenshot] 入库失败（遮罩已收场）: {e}");
        e
    })?;
    log::info!("[screenshot] saved to library: {relative}");
    Ok(json!({ "path": relative, "name": name }))
}

#[tauri::command]
pub async fn screenshot_copy_clipboard(
    app: AppHandle,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    annotated: Option<String>,
) -> Result<(), String> {
    let source = blocking_io(move || action_source(x, y, width, height, annotated)).await?;
    hide_session(&app);
    blocking_io(move || screenshot_copy_clipboard_work(source)).await
}

fn screenshot_copy_clipboard_work(crop: Frame) -> Result<(), String> {
    // Windows 剪贴板是全局互斥资源：输入法 / 剪贴板管理器 / 社交客户端
    // （微信等）会周期性打开剪贴板轮询，撞上即 OpenClipboard/SetClipboardData
    // 失败（os error 1418「线程没有打开的剪贴板」，占用通常毫秒级释放）。
    // 短退避重试吸收竞态，别让用户为「再截一次」买单。
    let try_write = || -> Result<(), String> {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| format!("初始化图片剪切板失败: {e:?}"))?;
        clipboard
            .set_image(arboard::ImageData {
                width: crop.width as usize,
                height: crop.height as usize,
                bytes: std::borrow::Cow::Borrowed(&crop.rgba),
            })
            .map_err(|e| format!("{e:?}"))
    };
    let mut last_error = String::new();
    for attempt in 0..5u32 {
        match try_write() {
            Ok(()) => {
                crate::clipboard::clipboard::sync_monitor_image(&crop.rgba);
                return Ok(());
            }
            Err(e) => {
                last_error = e;
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(40 * u64::from(attempt + 1)));
                }
            }
        }
    }
    // 遮罩已收场，错误条无处可挂：日志留痕（重试耗尽属罕见路径）。
    log::warn!("[screenshot] 复制失败（遮罩已收场）: {last_error}");
    Err(format!(
        "写入图片剪贴板失败（剪贴板被其他程序短暂占用，请重试）: {last_error}"
    ))
}

#[tauri::command]
pub async fn screenshot_pin(
    app: AppHandle,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    annotated: Option<String>,
) -> Result<serde_json::Value, String> {
    let source = blocking_io(move || action_source(x, y, width, height, annotated)).await?;
    hide_session(&app);
    let work_app = app.clone();
    blocking_io(move || screenshot_pin_work(&work_app, source)).await
}

fn screenshot_pin_work(app: &AppHandle, crop: Frame) -> Result<serde_json::Value, String> {
    let png = capture::encode_png(&crop)?;
    let dir = frame_dir(app);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建截图目录失败: {e}"))?;
    let path = dir.join(format!("pin-{}.png", uuid::Uuid::new_v4()));
    std::fs::write(&path, png).map_err(|e| format!("写入贴图文件失败: {e}"))?;
    let opacity = crate::db::get_setting_sync(app, "screenshot_pin_opacity")
        .and_then(|raw| raw.trim().parse::<u8>().ok())
        .unwrap_or(80)
        .clamp(20, 100);
    let label = pins::spawn_pin(
        app,
        pins::PendingPin {
            path: path.to_string_lossy().into_owned(),
            width: crop.width,
            height: crop.height,
            opacity,
        },
    )?;
    Ok(json!({ "label": label }))
}

#[tauri::command]
pub async fn screenshot_ocr(
    app: AppHandle,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    annotated: Option<String>,
) -> Result<serde_json::Value, String> {
    blocking_io(move || screenshot_ocr_blocking(&app, x, y, width, height, annotated)).await
}

/// OCR 例外：不收场会话（结果面板挂在遮罩上，用户可继续框选）。
fn screenshot_ocr_blocking(
    app: &AppHandle,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    annotated: Option<String>,
) -> Result<serde_json::Value, String> {
    let crop = action_source(x, y, width, height, annotated)?;
    let png = capture::encode_png(&crop)?;
    let dir = frame_dir(app);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建截图目录失败: {e}"))?;
    let temp = dir.join(format!("ocr-{}.png", uuid::Uuid::new_v4()));
    std::fs::write(&temp, png).map_err(|e| format!("写入截图失败: {e}"))?;
    let raw = crate::db::ocr::extract_text(&temp);
    let _ = std::fs::remove_file(&temp);
    let text = crate::db::ocr::normalize_ocr_text(&raw?);
    Ok(json!({ "text": text }))
}

// ── 选区翻译（OCR 行框 → 云端免费翻译 → 前端就地盖图）──────────────

/// 翻译的 OCR 中间产物：选区尺寸 + 原图坐标系的行框（blocking 侧产出，
/// async 侧发网络请求）。
struct TranslateSource {
    width: i32,
    height: i32,
    lines: Vec<crate::db::ocr::OcrTextBox>,
}

/// 翻译例外：不收场会话（结果盖图层挂在遮罩上，用户可继续框选），同 OCR。
/// 裁剪 + OCR 是文件 IO（blocking_io，守卫规则 32），网络请求在 async 侧。
#[tauri::command]
pub async fn screenshot_translate(
    app: AppHandle,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    annotated: Option<String>,
    to: Option<String>,
) -> Result<serde_json::Value, String> {
    let source_app = app.clone();
    let source =
        blocking_io(move || screenshot_translate_blocking(&source_app, x, y, width, height, annotated)).await?;
    let to = to.filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "zh-Hans".into());
    let proxy = translate::resolve_translate_proxy(&app);
    translate::translate_blocks(source.lines, source.width, source.height, &to, proxy).await
}

fn screenshot_translate_blocking(
    app: &AppHandle,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    annotated: Option<String>,
) -> Result<TranslateSource, String> {
    let crop = action_source(x, y, width, height, annotated)?;
    let png = capture::encode_png(&crop)?;
    let dir = frame_dir(app);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建截图目录失败: {e}"))?;
    let temp = dir.join(format!("translate-{}.png", uuid::Uuid::new_v4()));
    std::fs::write(&temp, png).map_err(|e| format!("写入截图失败: {e}"))?;
    let boxes = crate::db::ocr::extract_text_boxes(&temp);
    let _ = std::fs::remove_file(&temp);
    Ok(TranslateSource {
        width: i32::try_from(crop.width).unwrap_or(i32::MAX),
        height: i32::try_from(crop.height).unwrap_or(i32::MAX),
        lines: boxes?,
    })
}

/// 复制任意 PNG data URL 到剪贴板（翻译结果盖图层用）。与
/// screenshot_copy_clipboard 的 arboard 短退避重试同形状；与选区动作
/// 不同：不碰会话帧，也不收场。
#[tauri::command]
pub async fn screenshot_copy_png_dataurl(data_url: String) -> Result<(), String> {
    blocking_io(move || copy_png_dataurl_blocking(&data_url)).await
}

fn copy_png_dataurl_blocking(data_url: &str) -> Result<(), String> {
    let crop = decode_png_frame(data_url)?;
    let try_write = || -> Result<(), String> {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| format!("初始化图片剪切板失败: {e:?}"))?;
        clipboard
            .set_image(arboard::ImageData {
                width: crop.width as usize,
                height: crop.height as usize,
                bytes: std::borrow::Cow::Borrowed(&crop.rgba),
            })
            .map_err(|e| format!("{e:?}"))
    };
    let mut last_error = String::new();
    for attempt in 0..5u32 {
        match try_write() {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_error = e;
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(40 * u64::from(attempt + 1)));
                }
            }
        }
    }
    Err(format!(
        "写入图片剪贴板失败（剪贴板被其他程序短暂占用，请重试）: {last_error}"
    ))
}

// ── 贴图窗命令（窗口操作轻量，同步命令即可）────────────────────────

#[tauri::command]
pub fn screenshot_pin_data(window: WebviewWindow) -> Result<pins::PendingPin, String> {
    pins::peek_pending(window.label()).ok_or_else(|| "贴图数据不存在或已被消费".to_string())
}

#[tauri::command]
pub fn screenshot_pin_fit(
    window: WebviewWindow,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let width = width.clamp(40.0, 16_000.0);
    let height = height.clamp(40.0, 16_000.0);
    window
        .set_size(tauri::LogicalSize::new(width, height))
        .map_err(|e| e.to_string())?;
    // 首次 fit 即显示：置顶但不抢焦点（贴图是「放在手边看」的参照物）。
    let _ = window.show();
    crate::windows::radial_window::raise_always_on_top_without_focus(&window);
    Ok(())
}

#[tauri::command]
pub fn screenshot_pin_close(window: WebviewWindow) -> Result<(), String> {
    let label = window.label().to_string();
    let result = window.close().map_err(|e| e.to_string());
    // 关闭即清理待展示数据（读取侧 peek 不删，StrictMode 双 mount 安全）；
    // close 已失败（重复关）也要清，别留悬挂条目。
    pins::drop_pending(&label);
    result
}

#[tauri::command]
pub fn screenshot_pin_set_top(window: WebviewWindow, pinned: bool) -> Result<(), String> {
    window.set_always_on_top(pinned).map_err(|e| e.to_string())
}

// ── 测试 ────────────────────────────────────────────────────────────

#[cfg(test)]
mod screenshot_tests {
    use super::*;

    #[test]
    fn fit_display_size_shrinks_but_never_enlarges() {
        // 大图钳进预算。
        assert_eq!(fit_display_size(2000, 1000, 1000.0, 800.0), (1000.0, 500.0));
        // 小图保持原尺寸（不放大）。
        assert_eq!(fit_display_size(400, 300, 1000.0, 800.0), (400.0, 300.0));
        // 极端比例：单边贴满，另一边按比例。
        assert_eq!(fit_display_size(4000, 100, 1000.0, 800.0), (1000.0, 25.0));
        // 零尺寸兜底。
        assert_eq!(fit_display_size(0, 0, 100.0, 100.0), (1.0, 1.0));
    }

    #[test]
    fn overlay_ready_gate_signals_matching_seq_only() {
        // 匹配序号的回执放行亮窗闸。
        let (tx, rx) = std::sync::mpsc::channel();
        *READY_GATE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((7, tx));
        screenshot_overlay_ready(7).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_millis(100)),
            Ok(7),
            "匹配 seq 的回执应放行"
        );
        // 序号不符的迟到回执不误放闸（旧会话回执不得亮新会话的窗）。
        let (tx, rx) = std::sync::mpsc::channel();
        *READY_GATE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((8, tx));
        screenshot_overlay_ready(7).unwrap();
        assert!(
            rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "不匹配 seq 的回执不应放行"
        );
        // 无闸位（未被会话登记）时回执静默成功。
        *READY_GATE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        screenshot_overlay_ready(7).unwrap();
    }

    #[test]
    fn decode_png_frame_roundtrips_encode_png() {
        let frame = Frame {
            rgba: vec![10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 5, 5, 5, 255],
            width: 2,
            height: 2,
        };
        let png = capture::encode_png(&frame).unwrap();
        use base64::Engine;
        let data_url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&png)
        );
        let decoded = decode_png_frame(&data_url).unwrap();
        assert_eq!((decoded.width, decoded.height), (2, 2));
        assert_eq!(decoded.rgba, frame.rgba);
    }

    #[test]
    fn decode_png_frame_rejects_bad_prefix_and_corrupt_payload() {
        // 前缀不符（含 jpeg 口径）一律拒绝。
        assert!(decode_png_frame("not-a-data-url").is_err());
        assert!(decode_png_frame("data:image/jpeg;base64,QUFB").is_err());
        // 合法 base64 但不是 PNG。
        assert!(decode_png_frame("data:image/png;base64,QUFB").is_err());
        // 非 base64 字符。
        assert!(decode_png_frame("data:image/png;base64,!!!").is_err());
    }
}
