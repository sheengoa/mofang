use crate::infra::offload::blocking_io;
use std::sync::atomic::{AtomicBool, Ordering};

pub static PASTING: AtomicBool = AtomicBool::new(false);

/// 径向菜单呼出那一刻，焦点是否在本应用窗口上（主窗口 / 新建弹窗）。
/// 为 true 且径向菜单仍可见时，粘贴目标是自家编辑器：defocus 不能把
/// 主窗口藏掉，否则用户看到的是“一点内容整个窗口就消失”，Ctrl+V 也
/// 会因为焦点无处可落而失效。每次 show_radial_menu 都会刷新此标记。
pub static RADIAL_ORIGIN_OWN_WINDOW: AtomicBool = AtomicBool::new(false);

pub fn set_radial_origin_own_window(value: bool) {
    RADIAL_ORIGIN_OWN_WINDOW.store(value, Ordering::SeqCst);
}

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

struct CachedImage {
    rgba: Arc<Vec<u8>>,
    width: u32,
    height: u32,
}

struct ImageCache {
    map: HashMap<String, CachedImage>,
    order: Vec<String>,
    total_bytes: usize,
}

static IMAGE_CACHE: OnceLock<Mutex<ImageCache>> = OnceLock::new();
const IMAGE_CACHE_MAX_ENTRIES: usize = 30;
const IMAGE_CACHE_MAX_BYTES: usize = 128 * 1024 * 1024;
pub(crate) const STASH_IMAGE_PLACEHOLDER: char = '\u{FFFC}';
const STASH_SEGMENT_DELAY_MS: u64 = 180;

fn get_image_cache() -> &'static Mutex<ImageCache> {
    IMAGE_CACHE.get_or_init(|| {
        Mutex::new(ImageCache {
            map: HashMap::new(),
            order: Vec::new(),
            total_bytes: 0,
        })
    })
}

struct PasteGuard;

impl Drop for PasteGuard {
    fn drop(&mut self) {
        PASTING.store(false, Ordering::SeqCst);
    }
}

pub fn cache_image(path: String, rgba: Vec<u8>, width: u32, height: u32) {
    let image_bytes = rgba.len();
    if image_bytes > IMAGE_CACHE_MAX_BYTES {
        return;
    }
    let mut cache = get_image_cache().lock().unwrap();
    if let Some(previous) = cache.map.remove(&path) {
        cache.total_bytes = cache.total_bytes.saturating_sub(previous.rgba.len());
        cache.order.retain(|item| item != &path);
    }
    while cache.map.len() >= IMAGE_CACHE_MAX_ENTRIES
        || cache.total_bytes + image_bytes > IMAGE_CACHE_MAX_BYTES
    {
        if cache.order.is_empty() {
            break;
        }
        let evicted = cache.order.remove(0);
        if let Some(previous) = cache.map.remove(&evicted) {
            cache.total_bytes = cache.total_bytes.saturating_sub(previous.rgba.len());
        }
    }
    cache.order.push(path.clone());
    cache.total_bytes += image_bytes;
    cache.map.insert(
        path,
        CachedImage {
            rgba: Arc::new(rgba),
            width,
            height,
        },
    );
}

pub(crate) fn remove_cached_images(paths: &[String]) {
    let mut cache = get_image_cache().lock().unwrap();
    for path in paths {
        if let Some(previous) = cache.map.remove(path) {
            cache.total_bytes = cache.total_bytes.saturating_sub(previous.rgba.len());
        }
    }
    let remaining: std::collections::HashSet<String> = cache.map.keys().cloned().collect();
    cache.order.retain(|path| remaining.contains(path));
}

use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::process::Command;
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_clipboard_manager::ClipboardExt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PasteShortcut {
    CtrlV,
    CtrlShiftV,
}

// ── Environment detection ───────────────────────────────────────

/// Whether we are running under a Wayland compositor.
fn is_wayland() -> bool {
    std::env::var("WAYLAND_DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

/// Whether we are running under X11.
fn is_x11() -> bool {
    std::env::var("DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

/// Try to locate an executable in PATH.
#[cfg(target_os = "linux")]
fn which(cmd: &str) -> Option<String> {
    Command::new("which")
        .arg(cmd)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// 非 Linux 平台没有可探测的 Unix 注入工具链，直接返回 None。
/// 必须拦在这里：本函数会被 get_paste_backend_status（设置页每次打开）
/// 与 diagnose_paste_environment（每次启动）无条件调用，若在 Windows 上
/// 真实派生 `which`，GUI 子系统进程会为控制台子系统的 which.exe（Git
/// 的 usr\bin 常在 PATH 上）分配新控制台——用户可见的终端窗口闪烁。
#[cfg(not(target_os = "linux"))]
fn which(_cmd: &str) -> Option<String> {
    None
}

/// Check whether ydotool daemon is reachable (ydotool needs ydotoold running).
fn ydotool_available() -> bool {
    which("ydotool").is_some()
}

// ── Keystroke simulation ────────────────────────────────────────

/// Inject Ctrl+Shift+V via ydotool (kernel-level uinput — works on all
/// Wayland compositors including GNOME/Mutter).
///
/// Keycodes: 29=LCtrl 42=LShift 47=V
/// :1 = press, :0 = release
fn ydotool_ctrl_shift_v() -> Result<(), String> {
    let status = Command::new("ydotool")
        .args([
            "key", "56:0", "100:0", "125:0", "126:0", "29:1", "42:1", "47:1", "47:0", "42:0",
            "29:0",
        ])
        .status()
        .map_err(|e| format!("ydotool spawn failed: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("ydotool exited with {status}"))
    }
}

/// Inject Ctrl+V via ydotool.
fn ydotool_ctrl_v() -> Result<(), String> {
    // 前置修饰键释放事件（42/54=左右Shift、56/100=左右Alt、125/126=左右Win），
    // 尽力清掉 Shift+单击手势残留的物理修饰键。
    let status = Command::new("ydotool")
        .args([
            "key", "42:0", "54:0", "56:0", "100:0", "125:0", "126:0", "29:1", "47:1", "47:0",
            "29:0",
        ])
        .status()
        .map_err(|e| format!("ydotool spawn failed: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("ydotool exited with {status}"))
    }
}

/// 预释放不属于注入组合键的修饰键：Shift+单击等手势触发粘贴时，物理
/// Shift 可能仍被按住，会把合成的 Ctrl+V 叠加成 Ctrl+Shift+V。对未按下
/// 的修饰键发送释放是无害 no-op；X11 的 XTEST 走虚拟核心设备，合成释放
/// 可真实清除物理按住的修饰键。释放失败只记录、不中断——注入照常进行，
/// 清理只是尽力而为。
fn release_unused_modifiers(enigo: &mut Enigo, shortcut: PasteShortcut) {
    let keys: &[Key] = match shortcut {
        PasteShortcut::CtrlV => &[Key::Shift, Key::Alt, Key::Meta],
        PasteShortcut::CtrlShiftV => &[Key::Alt, Key::Meta],
    };
    for key in keys {
        if let Err(e) = enigo.key(*key, Direction::Release) {
            log::warn!("enigo modifier release failed (continuing): {e}");
        }
    }
}

/// Inject Ctrl+Shift+V via enigo.
fn enigo_ctrl_shift_v() -> Result<(), String> {
    // SendInput(Win32) 是原子注入队列，按键间无需长沉降；
    // Linux 的 enigo 后端依赖现有节奏，维持原值。
    #[cfg(target_os = "windows")]
    const MODIFIER_SETTLE_MS: u64 = 5;
    #[cfg(not(target_os = "windows"))]
    const MODIFIER_SETTLE_MS: u64 = 20;
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| format!("enigo init: {e}"))?;
    release_unused_modifiers(&mut enigo, PasteShortcut::CtrlShiftV);
    enigo
        .key(Key::Control, Direction::Press)
        .map_err(|e| format!("enigo ctrl press: {e}"))?;
    enigo
        .key(Key::Shift, Direction::Press)
        .map_err(|e| format!("enigo shift press: {e}"))?;
    thread::sleep(Duration::from_millis(MODIFIER_SETTLE_MS));
    enigo
        .key(Key::Unicode('v'), Direction::Click)
        .map_err(|e| format!("enigo v click: {e}"))?;
    thread::sleep(Duration::from_millis(10));
    enigo
        .key(Key::Shift, Direction::Release)
        .map_err(|e| format!("enigo shift release: {e}"))?;
    enigo
        .key(Key::Control, Direction::Release)
        .map_err(|e| format!("enigo ctrl release: {e}"))?;
    Ok(())
}

/// Inject Ctrl+V via enigo.
fn enigo_ctrl_v() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    const MODIFIER_SETTLE_MS: u64 = 5;
    #[cfg(not(target_os = "windows"))]
    const MODIFIER_SETTLE_MS: u64 = 30;
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| format!("enigo init: {e}"))?;
    release_unused_modifiers(&mut enigo, PasteShortcut::CtrlV);
    enigo
        .key(Key::Control, Direction::Press)
        .map_err(|e| format!("enigo ctrl press: {e}"))?;
    thread::sleep(Duration::from_millis(MODIFIER_SETTLE_MS));
    enigo
        .key(Key::Unicode('v'), Direction::Click)
        .map_err(|e| format!("enigo v click: {e}"))?;
    thread::sleep(Duration::from_millis(10));
    enigo
        .key(Key::Control, Direction::Release)
        .map_err(|e| format!("enigo ctrl release: {e}"))?;
    Ok(())
}

/// Inject Ctrl+V via xdotool.
fn xdotool_ctrl_v() -> Result<(), String> {
    let status = Command::new("xdotool")
        .args(["key", "--clearmodifiers", "ctrl+v"])
        .status()
        .map_err(|e| format!("xdotool spawn failed: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("xdotool exited with {status}"))
    }
}

/// Inject Ctrl+Shift+V via xdotool.
fn xdotool_ctrl_shift_v() -> Result<(), String> {
    let status = Command::new("xdotool")
        .args(["key", "--clearmodifiers", "ctrl+shift+v"])
        .status()
        .map_err(|e| format!("xdotool spawn failed: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("xdotool exited with {status}"))
    }
}

/// Inject Ctrl+V via wtype.
fn wtype_ctrl_v() -> Result<(), String> {
    // -m 前置释放 shift/alt，尽力清掉 Shift+单击手势残留的物理修饰键。
    let status = Command::new("wtype")
        .args(["-m", "shift", "-m", "alt", "-M", "ctrl", "-k", "v"])
        .status()
        .map_err(|e| format!("wtype spawn failed: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("wtype exited with {status}"))
    }
}

/// Inject Ctrl+Shift+V via wtype.
fn wtype_ctrl_shift_v() -> Result<(), String> {
    let status = Command::new("wtype")
        .args(["-m", "alt", "-M", "ctrl", "-M", "shift", "-k", "v"])
        .status()
        .map_err(|e| format!("wtype spawn failed: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("wtype exited with {status}"))
    }
}

// ── Unified paste entry-point ───────────────────────────────────

/// Run the best available keystroke injection method using the
/// shortcut selected for the target app. Terminals use Ctrl+Shift+V;
/// regular document editors and file managers use Ctrl+V.
// Windows 分支以 cfg 块提前 return，其后仅 Linux 可达的注入分支在
// Windows 编译时会触发 unreachable_code；Linux 上它们是正常路径。
#[allow(unreachable_code)]
fn inject_paste_with_shortcut(shortcut: PasteShortcut) {
    log::info!("[paste] inject_paste_with_shortcut: {:?}", shortcut);

    // Windows 没有 Wayland/X11 概念，enigo 直接走 Win32 SendInput；
    // 必须在显示服务器检测之前处理，否则会误报
    // "cannot detect display server" 并多余地探测一遍 Linux 工具。
    #[cfg(target_os = "windows")]
    {
        let result = match shortcut {
            PasteShortcut::CtrlShiftV => enigo_ctrl_shift_v(),
            PasteShortcut::CtrlV => enigo_ctrl_v(),
        };
        if let Err(e) = result {
            log::warn!("enigo paste failed: {e}");
        }
        return;
    }

    if is_wayland() && ydotool_available() {
        // Wayland + ydotool: the most reliable combination on all compositors
        match shortcut {
            PasteShortcut::CtrlShiftV => {
                if let Err(e) = ydotool_ctrl_shift_v() {
                    log::warn!("ydotool Ctrl+Shift+V failed: {e}");
                }
            }
            PasteShortcut::CtrlV => {
                if let Err(e) = ydotool_ctrl_v() {
                    log::warn!("ydotool Ctrl+V failed: {e}");
                }
            }
        }
        return;
    }

    if is_wayland() {
        // Wayland without ydotool — try wtype (wlroots only), then enigo
        if which("wtype").is_some() {
            let result = match shortcut {
                PasteShortcut::CtrlShiftV => wtype_ctrl_shift_v(),
                PasteShortcut::CtrlV => wtype_ctrl_v(),
            };
            match result {
                Ok(()) => return,
                Err(e) => log::warn!("wtype paste failed: {e}"),
            }
        }

        // Last resort: enigo (only works on XWayland or with older enigo)
        let result = match shortcut {
            PasteShortcut::CtrlShiftV => enigo_ctrl_shift_v(),
            PasteShortcut::CtrlV => enigo_ctrl_v(),
        };
        match result {
            Ok(()) => return,
            Err(e) => log::warn!("enigo paste failed on Wayland: {e}"),
        }
        return;
    }

    // X11 path (DISPLAY is set, WAYLAND_DISPLAY is not)
    if is_x11() {
        log::info!("[paste] X11 path — trying enigo for {:?}", shortcut);
        let result = match shortcut {
            PasteShortcut::CtrlShiftV => enigo_ctrl_shift_v(),
            PasteShortcut::CtrlV => enigo_ctrl_v(),
        };
        match result {
            Ok(()) => {
                log::info!("[paste] enigo succeeded for {:?}", shortcut);
                return;
            }
            Err(e) => log::warn!("[paste] enigo failed for {:?}: {e}", shortcut),
        }
        if which("xdotool").is_some() {
            let result = match shortcut {
                PasteShortcut::CtrlShiftV => xdotool_ctrl_shift_v(),
                PasteShortcut::CtrlV => xdotool_ctrl_v(),
            };
            if let Err(e) = result {
                log::warn!("xdotool paste failed: {e}");
            }
        }
        return;
    }

    // Neither Wayland nor X11 detected — try enigo anyway
    log::error!(
        "paste: cannot detect display server (no WAYLAND_DISPLAY, no DISPLAY); \
         paste may not work"
    );
    let _ = match shortcut {
        PasteShortcut::CtrlShiftV => enigo_ctrl_shift_v(),
        PasteShortcut::CtrlV => enigo_ctrl_v(),
    };
}

// ── 粘贴环境诊断（设置页呈现）─────────────────────────────────

/// 粘贴环境状态：会话类型与可用注入后端。判定口径与 paste 路径一致
/// （Windows: 系统原生注入；Wayland: ydotool → wtype(wlroots) →
/// enigo(XWayland)；X11: enigo → xdotool）。前端设置页据此显示状态与
/// 安装指引；Linux 且无显示会话时 session 为 "none"，前端隐藏该区域。
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteBackendStatus {
    pub(crate) session: &'static str,
    pub(crate) ydotool_installed: bool,
    pub(crate) ydotoold_installed: bool,
    /// ydotoold 守护进程是否正在运行（粘贴注入的实际前提）。
    pub(crate) ydotoold_running: bool,
    pub(crate) wtype_installed: bool,
    pub(crate) xdotool_installed: bool,
}

#[cfg(target_os = "linux")]
fn ydotoold_process_running() -> bool {
    Command::new("pgrep")
        .arg("-x")
        .arg("ydotoold")
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn ydotoold_process_running() -> bool {
    false
}

#[tauri::command]
pub fn get_paste_backend_status() -> PasteBackendStatus {
    PasteBackendStatus {
        // Windows 原生注入无需外部工具，设置页同样给出明确状态而非隐藏。
        session: if cfg!(target_os = "windows") {
            "windows"
        } else if is_wayland() {
            "wayland"
        } else if is_x11() {
            "x11"
        } else {
            "none"
        },
        ydotool_installed: which("ydotool").is_some(),
        ydotoold_installed: which("ydotoold").is_some(),
        ydotoold_running: ydotoold_process_running(),
        wtype_installed: which("wtype").is_some(),
        xdotool_installed: which("xdotool").is_some(),
    }
}

// ── Diagnostics (called once at startup) ────────────────────────

/// Emit a desktop notification if `notify-send` is available.
pub fn notify(title: &str, body: &str) {
    #[cfg(target_os = "linux")]
    let _ = Command::new("notify-send")
        .args(["--expire-time=5000", title, body])
        .spawn();
    #[cfg(not(target_os = "linux"))]
    {
        // 其他平台的桌面通知尚未实现；调用点仅为 Linux 工具缺失提示。
        let _ = (title, body);
    }
}

/// Run at startup: log the paste environment and warn if no method is
/// available.
pub fn diagnose_paste_environment() {
    let wayland = is_wayland();
    let x11 = is_x11();
    let has_ydotool = ydotool_available();
    let has_xdotool = which("xdotool").is_some();
    let has_wtype = which("wtype").is_some();

    log::info!(
        "Paste environment: wayland={wayland}, x11={x11}, \
         ydotool={has_ydotool}, xdotool={has_xdotool}, wtype={has_wtype}"
    );

    if wayland && !has_ydotool {
        log::warn!(
            "Wayland detected but ydotool is not installed. \
             Install it for reliable paste support: \
             sudo apt install ydotool"
        );
        notify(
            "墨坊 MoFang — 粘贴功能提示",
            "检测到 Wayland 但未安装 ydotool。\n\
             请运行: sudo apt install ydotool\n\
             以确保粘贴功能正常工作。",
        );
    }

    if !wayland && x11 && !has_xdotool {
        log::warn!(
            "X11 detected but xdotool is not installed. \
             Install it for fallback paste support: \
             sudo apt install xdotool"
        );
    }
}

// ── File-paste helpers ──────────────────────────────────────────

/// 剪贴板里的路径统一转回常规形式：Windows 资源管理器对 CF_HDROP 里的
/// `\\?\` 扩展路径前缀兼容性差（粘贴菜单/目标窗口直接忽略）；UNC 设备
/// 路径（\\?\UNC\host\share）还原为 \\host\share。Linux 分支无此前缀，
/// 不受影响。
fn normalize_clipboard_paths(paths: &[std::path::PathBuf]) -> Vec<std::path::PathBuf> {
    paths
        .iter()
        .map(|path| {
            let raw = path.to_string_lossy();
            if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
                std::path::PathBuf::from(format!(r"\\{rest}"))
            } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
                std::path::PathBuf::from(rest)
            } else {
                path.clone()
            }
        })
        .collect()
}

/// Write a file list to the system clipboard so Linux apps receive
/// `text/uri-list`, not a plain-text path.
pub(crate) fn write_file_list(paths: &[std::path::PathBuf]) -> Result<(), String> {
    let normalized = normalize_clipboard_paths(paths);

    // Windows 必须走标准 Win32 序列（EmptyClipboard + CF_HDROP）：
    // arboard 的 file_list 不先清空剪贴板，残留的旧文本格式会让
    // 资源管理器走文本粘贴分支，文件永远粘不进去（实测踩坑）。
    #[cfg(target_os = "windows")]
    {
        set_clipboard_windows(&[(CF_HDROP, hdrop_payload(&normalized))])?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| format!("初始化文件剪切板失败: {e:?}"))?;
        clipboard
            .set()
            .file_list(&normalized)
            .map_err(|e| format!("写入文件剪切板失败: {e:?}"))?;
    }
    log::info!(
        "paste_file: wrote file list to clipboard: {} file(s)",
        paths.len()
    );
    Ok(())
}

/// CF_HDROP 的线格式：DROPFILES 头 + 双 NUL 结尾的 UTF-16 路径表。
#[cfg(target_os = "windows")]
fn hdrop_payload(paths: &[std::path::PathBuf]) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct DropFiles {
        p_files: u32,
        pt: Point,
        f_nc: u32,
        f_wide: u32,
    }

    // DROPFILES 头 + 路径宽字符 + 双 NUL 结尾。
    let mut data: Vec<u8> = Vec::new();
    let header = DropFiles {
        p_files: std::mem::size_of::<DropFiles>() as u32,
        pt: Point { x: 0, y: 0 },
        f_nc: 0,
        f_wide: 1,
    };
    data.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            (&header as *const DropFiles) as *const u8,
            std::mem::size_of::<DropFiles>(),
        )
    });
    for path in paths {
        for unit in path.as_os_str().encode_wide() {
            data.extend_from_slice(&unit.to_le_bytes());
        }
        data.extend_from_slice(&[0, 0]);
    }
    data.extend_from_slice(&[0, 0]);
    data
}

#[cfg(target_os = "windows")]
const CF_HDROP: u32 = 15;

/// 标准 Win32 剪贴板写入：一次 OpenClipboard 会话内 EmptyClipboard 后
/// 依序放入多个 (format, bytes)。SetClipboardData 成功后系统接管内存，
/// 失败时需自行 GlobalFree 归还。
#[cfg(target_os = "windows")]
fn set_clipboard_windows(formats: &[(u32, Vec<u8>)]) -> Result<(), String> {
    const GMEM_MOVEABLE: u32 = 0x0002;
    const GMEM_ZEROINIT: u32 = 0x0040;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd_new_owner: *mut core::ffi::c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, data: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut core::ffi::c_void;
        fn GlobalLock(h_mem: *mut core::ffi::c_void) -> *mut u8;
        fn GlobalUnlock(h_mem: *mut core::ffi::c_void) -> i32;
        fn GlobalFree(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    unsafe {
        if OpenClipboard(core::ptr::null_mut()) == 0 {
            return Err("打开剪贴板失败".to_string());
        }
        if EmptyClipboard() == 0 {
            CloseClipboard();
            return Err("清空剪贴板失败".to_string());
        }
        for (format, payload) in formats {
            let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, payload.len());
            if handle.is_null() {
                CloseClipboard();
                return Err("分配剪贴板内存失败".to_string());
            }
            let locked = GlobalLock(handle);
            if locked.is_null() {
                CloseClipboard();
                GlobalFree(handle);
                return Err("锁定剪贴板内存失败".to_string());
            }
            std::ptr::copy_nonoverlapping(payload.as_ptr(), locked, payload.len());
            GlobalUnlock(handle);
            if SetClipboardData(*format, handle).is_null() {
                CloseClipboard();
                GlobalFree(handle);
                return Err(format!("写入剪贴板格式 {format} 失败"));
            }
        }
        if CloseClipboard() == 0 {
            return Err("关闭剪贴板失败".to_string());
        }
    }
    Ok(())
}

/// 窗口隐藏后的合成器沉降时间：等待焦点切回先前激活的窗口。
/// 200 ms 在 GNOME/Wayland 与 X11 上均已实测足够。
/// Windows 走焦点轮询，不需要固定沉降值。
#[cfg(not(target_os = "windows"))]
const DEFOCUS_SETTLE_MS: u64 = 200;

/// Windows 上轮询等待"焦点已离开本进程"的上限：目标窗口通常在隐藏后
/// 10-40ms 内成为前台，轮询命中即刻注入，避免盲等 Linux 沉降时间。
#[cfg(target_os = "windows")]
const DEFOCUS_POLL_TIMEOUT_MS: u64 = 150;
/// 等待用户松开残留修饰键（如 Shift+单击后的 Shift）的上限。
#[cfg(target_os = "windows")]
const STRAY_MODIFIER_WAIT_MS: u64 = 400;

/// Windows: 轮询 GetForegroundWindow，直到前台进程不再是本进程
/// （粘贴目标已接管焦点）或超时。粘贴目标为本应用自家窗口时，
/// 前台始终是本进程，行为退化为等待上限——仍优于原固定 200ms。
#[cfg(target_os = "windows")]
fn wait_paste_target_ready(timeout_ms: u64) {
    use std::time::Instant;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut core::ffi::c_void;
        fn GetWindowThreadProcessId(hwnd: *mut core::ffi::c_void, out_pid: *mut u32) -> u32;
    }

    let our_pid = std::process::id();
    let start = Instant::now();
    while start.elapsed().as_millis() < timeout_ms as u128 {
        unsafe {
            let foreground = GetForegroundWindow();
            if !foreground.is_null() {
                let mut pid = 0_u32;
                GetWindowThreadProcessId(foreground, &mut pid);
                if pid != our_pid {
                    log::info!("[paste] focus left our process after {}ms", start.elapsed().as_millis());
                    return;
                }
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    log::info!("[paste] focus wait timed out after {}ms", start.elapsed().as_millis());
}

/// 隐藏本应用窗口，让合成器/系统把焦点交还给目标窗口。
/// 返回 true 表示粘贴目标是本应用自家窗口（主窗口保持可见且获得焦点）。
fn defocus_windows(app: &AppHandle) -> Result<bool, String> {
    // Hide radial popup if visible.  When pasting from the radial menu
    // itself the frontend has already issued a hide, so this is a fast
    // no-op in the common case — but it is a safety net for edge cases
    // where the popup was left open. Linux 停泊（不 unmap，见
    // park_radial_window 注释），且焦点仍在径向窗口时会先归还给呼出前
    // 的窗口——粘贴击键正要发给它。
    crate::platform::shortcut::park_radial_window(app);

    // 粘贴目标判定只用呼出时刻的标志，不依赖径向菜单当下的可见性：
    // 前端现在"先藏菜单再触发粘贴"，可见性检查存在竞态。标志在每次
    // show_radial_menu 刷新——从主窗口页面直接粘贴时它即使残留为 true，
    // 焦点本就在主窗口，保留主窗口同样是正确行为。
    let paste_into_own_window = RADIAL_ORIGIN_OWN_WINDOW.load(Ordering::SeqCst);
    log::info!("[paste] defocus: paste_into_own={paste_into_own_window}");

    if !paste_into_own_window {
        let window = app.get_webview_window("main").ok_or("no window")?;

        let is_pinned = window.is_always_on_top().unwrap_or(false);
        log::info!(
            "[paste] defocus: main pinned={is_pinned} -> {}",
            if is_pinned { "keep visible" } else { "hide" }
        );
        if !is_pinned {
            window.hide().map_err(|e| e.to_string())?;
        }
    }

    Ok(paste_into_own_window)
}

fn paste_with_defocus(app: &AppHandle, shortcut: PasteShortcut) -> Result<(), String> {
    // 返回值仅 Windows 分支使用（自家窗口跳过焦点轮询）；其余平台只取
    // defocus 的副作用与错误传播。
    #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
    let paste_into_own_window = defocus_windows(app)?;
    settle_before_injection(shortcut, paste_into_own_window);
    inject_paste_with_shortcut(shortcut);

    Ok(())
}

/// 注入前的焦点沉降（defocus 之后、击键之前）：Windows 轮询焦点切换 +
/// 短沉降 + 清理物理修饰键；Linux 固定沉降窗。用户触发的
/// paste_with_defocus 与定时粘贴（execute_scheduled_paste）共用。
fn settle_before_injection(shortcut: PasteShortcut, paste_into_own_window: bool) {
    #[cfg(target_os = "windows")]
    {
        // 自家窗口粘贴时焦点本就正确，无需等待焦点切换。
        if !paste_into_own_window {
            wait_paste_target_ready(DEFOCUS_POLL_TIMEOUT_MS);
        }
        // 焦点进程切换后，目标窗口内部的输入焦点（子控件）仍在恢复，
        // 立刻注入会被吞掉（实测文件粘贴因此丢失）；给一个短沉降窗。
        thread::sleep(Duration::from_millis(120));
        // Shift+单击等手势触发粘贴时，物理 Shift 常仍被按住，会把合成
        // Ctrl+V 叠加成 Ctrl+Shift+V 而被目标应用忽略（实测整组粘贴失效）。
        release_stray_modifiers(shortcut);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (shortcut, paste_into_own_window);
        thread::sleep(Duration::from_millis(DEFOCUS_SETTLE_MS));
    }
}

/// Windows：注入前等待不属于注入组合键的物理修饰键释放。
/// 等待上限内自然松开最理想（物理按住期间的自动重复随时会再按下，
/// 合成释放不保险）；超时仍被按住则发送合成释放兜底，保证注入必然发生。
#[cfg(target_os = "windows")]
fn release_stray_modifiers(shortcut: PasteShortcut) {
    use std::time::Instant;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetAsyncKeyState(v_key: i32) -> i16;
        fn keybd_event(b_vk: u8, b_scan: u8, dw_flags: u32, dw_extra_info: usize);
    }

    const VK_SHIFT: i32 = 0x10;
    const VK_MENU: i32 = 0x12;
    const VK_LSHIFT: i32 = 0xA0;
    const VK_RSHIFT: i32 = 0xA1;
    const VK_LMENU: i32 = 0xA4;
    const VK_RMENU: i32 = 0xA5;
    const VK_LWIN: i32 = 0x5B;
    const VK_RWIN: i32 = 0x5C;
    const KEYEVENTF_KEYUP: u32 = 0x0002;

    // 注入组合键自身包含的修饰键（Ctrl、终端粘贴所需的 Shift）不清理。
    let stray: &[i32] = match shortcut {
        PasteShortcut::CtrlV => &[
            VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN,
        ],
        PasteShortcut::CtrlShiftV => &[VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN],
    };
    let is_down = |vk: i32| unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 };

    let start = Instant::now();
    while stray.iter().any(|vk| is_down(*vk)) {
        if start.elapsed().as_millis() >= STRAY_MODIFIER_WAIT_MS as u128 {
            for vk in stray {
                if is_down(*vk) {
                    unsafe { keybd_event(*vk as u8, 0, KEYEVENTF_KEYUP, 0) };
                }
            }
            thread::sleep(Duration::from_millis(10));
            log::warn!(
                "[paste] stray modifiers still held after {STRAY_MODIFIER_WAIT_MS}ms; sent synthetic releases"
            );
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let elapsed = start.elapsed().as_millis();
    if elapsed > 0 {
        log::info!("[paste] stray modifiers released after {elapsed}ms");
    }
}

#[derive(Debug, PartialEq, Eq)]
enum StashSegment {
    Text(String),
    Image(String),
    /// 一次文件列表粘贴（CF_HDROP 可一次携带多个）；连续的文件占位符
    /// 合并为同一段，减少注入次数。
    File(Vec<std::path::PathBuf>),
}

/// attachments 拆分约定：图片在前、视频居中、文件在后，分界 = 正文中的
/// 图片占位符数量 + 视频占位符数量（\uFFFC 或按序消费的字面 [Image #N]
/// 计数、按序消费的 [Video #N] 计数——与保存校验同构，正文里用户手打的
/// 更高编号字面量不会误计）。旧记录（图片+文件两类）无视频 token，视频
/// 段恒空，天然兼容。
fn split_stash_attachments(
    content: &str,
    attachments: &[String],
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let image_count = if content.contains(STASH_IMAGE_PLACEHOLDER) {
        content
            .chars()
            .filter(|character| *character == STASH_IMAGE_PLACEHOLDER)
            .count()
    } else {
        let mut remaining = content;
        let mut count = 0usize;
        loop {
            let token = format!("[Image #{}]", count + 1);
            match remaining.find(&token) {
                Some(position) => {
                    remaining = &remaining[position + token.len()..];
                    count += 1;
                }
                None => break,
            }
        }
        count
    };
    let video_count = {
        let mut remaining = content;
        let mut count = 0usize;
        loop {
            let token = format!("[Video #{}]", count + 1);
            match remaining.find(&token) {
                Some(position) => {
                    remaining = &remaining[position + token.len()..];
                    count += 1;
                }
                None => break,
            }
        }
        count
    };
    let image_split = image_count.min(attachments.len());
    let video_split = (image_split + video_count).min(attachments.len());
    (
        attachments[..image_split].to_vec(),
        attachments[image_split..video_split].to_vec(),
        attachments[video_split..].to_vec(),
    )
}

fn parse_stash_segments(
    content: &str,
    images: &[String],
    videos: &[String],
    files: &[String],
) -> Result<Vec<StashSegment>, String> {
    let uses_object_placeholders = content.contains(STASH_IMAGE_PLACEHOLDER);
    if uses_object_placeholders {
        let placeholder_count = content
            .chars()
            .filter(|character| *character == STASH_IMAGE_PLACEHOLDER)
            .count();
        if placeholder_count != images.len() {
            return Err(format!(
                "暂存内容中的图片位置数量为 {placeholder_count}，附件数量为 {}",
                images.len()
            ));
        }
    }
    let image_token = |index: usize| -> String {
        if uses_object_placeholders {
            STASH_IMAGE_PLACEHOLDER.to_string()
        } else {
            format!("[Image #{}]", index + 1)
        }
    };
    let video_token = |index: usize| -> String { format!("[Video #{}]", index + 1) };
    let file_token = |index: usize| -> String { format!("[File #{}]", index + 1) };

    let mut segments = Vec::new();
    let mut remaining = content;
    let mut image_index = 0usize;
    let mut video_index = 0usize;
    let mut file_index = 0usize;

    // 图片、视频与文件占位符可任意交错：每轮消费剩余正文中先出现的那个。
    loop {
        let image_candidate = if image_index < images.len() {
            remaining.find(&image_token(image_index))
        } else {
            None
        };
        let video_candidate = if video_index < videos.len() {
            remaining.find(&video_token(video_index))
        } else {
            None
        };
        let file_candidate = if file_index < files.len() {
            remaining.find(&file_token(file_index))
        } else {
            None
        };
        if image_candidate.is_none() && video_candidate.is_none() && file_candidate.is_none() {
            break;
        }
        let take_image = match (image_candidate, video_candidate, file_candidate) {
            // (None, None, None) 已在上方 break，此处仅为穷尽性。
            (Some(image_at), Some(video_at), Some(file_at)) => {
                image_at <= video_at && image_at <= file_at
            }
            (Some(image_at), Some(video_at), None) => image_at <= video_at,
            (Some(image_at), None, Some(file_at)) => image_at <= file_at,
            (Some(_), None, None) => true,
            // 图片耗尽后的视频/文件回合统一交给下方视频+文件合并分支处理。
            (None, _, _) => false,
        };
        if take_image {
            let position = image_candidate.unwrap_or_default();
            let token = image_token(image_index);
            if !remaining[..position].is_empty() {
                segments.push(StashSegment::Text(remaining[..position].to_string()));
            }
            segments.push(StashSegment::Image(images[image_index].clone()));
            remaining = &remaining[position + token.len()..];
            image_index += 1;
        } else {
            // 视频/文件分支：两者都按「文件列表粘贴」语义出段（CF_HDROP），
            // 视频 token 与文件 token 可任意交错且紧邻时并入同一次粘贴。
            let take_video = video_candidate.is_some()
                && (file_candidate.is_none()
                    || video_candidate.unwrap_or_default() <= file_candidate.unwrap_or_default());
            let (position, token, first_path) = if take_video {
                (
                    video_candidate.unwrap_or_default(),
                    video_token(video_index),
                    videos[video_index].clone(),
                )
            } else {
                (
                    file_candidate.unwrap_or_default(),
                    file_token(file_index),
                    files[file_index].clone(),
                )
            };
            if !remaining[..position].is_empty() {
                segments.push(StashSegment::Text(remaining[..position].to_string()));
            }
            remaining = &remaining[position + token.len()..];
            let mut batch = vec![first_path];
            if take_video {
                video_index += 1;
            } else {
                file_index += 1;
            }
            // 仅紧邻的视频/文件占位（中间无任何文本、无图片占位）并入同一
            // 次文件粘贴；隔着文字的占位各自成段，保持正文阅读顺序。
            loop {
                let next_video_at = if video_index < videos.len() {
                    remaining.find(&video_token(video_index))
                } else {
                    None
                };
                let next_file_at = if file_index < files.len() {
                    remaining.find(&file_token(file_index))
                } else {
                    None
                };
                let next_candidate = match (next_video_at, next_file_at) {
                    (Some(video_at), Some(file_at)) => {
                        Some((video_at.min(file_at), video_at <= file_at))
                    }
                    (Some(video_at), None) => Some((video_at, true)),
                    (None, Some(file_at)) => Some((file_at, false)),
                    (None, None) => None,
                };
                let Some((next_position, next_is_video)) = next_candidate else {
                    break;
                };
                let between = &remaining[..next_position];
                let next_image_at = if image_index < images.len() {
                    remaining.find(&image_token(image_index))
                } else {
                    None
                };
                if !between.is_empty() || next_image_at.is_some_and(|at| at < next_position) {
                    break;
                }
                let next_token = if next_is_video {
                    let token = video_token(video_index);
                    video_index += 1;
                    token
                } else {
                    let token = file_token(file_index);
                    file_index += 1;
                    token
                };
                remaining = &remaining[next_position + next_token.len()..];
                batch.push(if next_is_video {
                    videos[video_index - 1].clone()
                } else {
                    files[file_index - 1].clone()
                });
            }
            segments.push(StashSegment::File(
                batch.iter().map(std::path::PathBuf::from).collect(),
            ));
        }
    }
    if image_index < images.len() {
        return Err(format!("暂存内容缺少图片占位符 {}", image_token(image_index)));
    }
    if video_index < videos.len() {
        return Err(format!(
            "暂存内容缺少视频占位符 {}",
            video_token(video_index)
        ));
    }
    if file_index < files.len() {
        return Err(format!("暂存内容缺少文件占位符 {}", file_token(file_index)));
    }
    if !remaining.is_empty() {
        segments.push(StashSegment::Text(remaining.to_string()));
    }
    Ok(segments)
}

/// 资源 .md 引用格式链接前缀（render_resource_markdown 的写出形态）：
/// 图片 `![截图 N](相对路径)`、视频 `[视频 N](相对路径)`、附件
/// `[附件 N](相对路径)`。视频与附件在粘贴语义里同为文件列表段。
const RESOURCE_MD_IMAGE_LINK_PREFIX: &str = "![截图 ";
const RESOURCE_MD_VIDEO_LINK_PREFIX: &str = "[视频 ";
const RESOURCE_MD_FILE_LINK_PREFIX: &str = "[附件 ";

/// 从 markdown 链接语法 `](相对路径)` 中取到 `)` 前的目标原文。
/// 找不到闭合 `)` 视为普通文本返回 None；归一在 join 基准目录时进行
/// （`..` 必须相对基准目录上跳——对相对路径单独归一会在空 PathBuf 上
/// pop 成空操作，`..` 语义被吞掉，实测踩坑）。
fn take_resource_md_link_target(text: &str) -> Option<(std::path::PathBuf, usize)> {
    let open = text.find("](")?;
    let close = text[open + 2..].find(')')?;
    let raw = &text[open + 2..open + 2 + close];
    if raw.is_empty() {
        return None;
    }
    Some((std::path::PathBuf::from(raw), open + 2 + close + 1))
}

/// 链接目标落位：基准目录（.md 所在目录）出发逐组件消化相对路径
/// （`.` 消去、`..` 上跳——`../{prefix}.copy-creator/…` 落到库内附件目录）。
fn resolve_resource_md_target(base_dir: &std::path::Path, target: &std::path::Path) -> std::path::PathBuf {
    let mut normalized = base_dir.to_path_buf();
    for component in target.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

/// 文件承载文本资源的正文出段：详情编辑/启动归一后 DB content 已是文件
/// 路径，token 解析不适用——文件是唯一事实来源，直接读正文按引用格式
/// 出段（与 render_resource_markdown 的写出形态互为逆操作）。视频与附件
/// 紧邻时并入同一次文件列表粘贴（与 parse_stash_segments 的合并语义
/// 一致）；胶囊在编辑中删除后其链接不复存在，对应附件自然不再粘贴。
/// 未识别的链接语法（用户手打的相似文本）按普通文本保留。
fn parse_resource_markdown_segments(
    markdown: &str,
    base_dir: &std::path::Path,
) -> Vec<StashSegment> {
    let mut segments = Vec::new();
    let mut cursor = markdown;
    // 紧邻视频/附件合并批次：Some 时下一链接若同为视频/附件且与上一链接
    // 之间无任何文本，则并入批次；否则先落地批次再开新段。
    let mut batch: Option<Vec<std::path::PathBuf>> = None;
    let flush_batch = |segments: &mut Vec<StashSegment>, batch: &mut Option<Vec<std::path::PathBuf>>| {
        if let Some(paths) = batch.take() {
            segments.push(StashSegment::File(paths));
        }
    };

    loop {
        let image_at = cursor.find(RESOURCE_MD_IMAGE_LINK_PREFIX);
        let video_at = cursor.find(RESOURCE_MD_VIDEO_LINK_PREFIX);
        let file_at = cursor.find(RESOURCE_MD_FILE_LINK_PREFIX);
        let Some(next_at) = [image_at, video_at, file_at]
            .into_iter()
            .flatten()
            .min()
        else {
            break;
        };
        let (is_image, is_video) = if Some(next_at) == image_at {
            (true, false)
        } else {
            (false, Some(next_at) == video_at)
        };
        let prefix_len = if is_image {
            RESOURCE_MD_IMAGE_LINK_PREFIX.len()
        } else if is_video {
            RESOURCE_MD_VIDEO_LINK_PREFIX.len()
        } else {
            RESOURCE_MD_FILE_LINK_PREFIX.len()
        };
        let after_prefix = &cursor[next_at + prefix_len..];
        // 前缀后必须紧跟数字序号与 `](目标)`（如 `1](../…)`）；用户手打的
        // 相似文本（无序号/无闭合括号）不构成链接——保守终止扫描，剩余
        // 正文按文本出段（render 只写合法链接，此分支理论不可达）。
        let Some(digit_at) = after_prefix.find(|character: char| character.is_ascii_digit()) else {
            break;
        };
        if after_prefix[..digit_at].chars().any(|character| !character.is_ascii_whitespace()) {
            break;
        }
        let Some((target, consumed)) = take_resource_md_link_target(&after_prefix[digit_at..]) else {
            break;
        };
        let between = &cursor[..next_at];
        let link_total_len = next_at + prefix_len + digit_at + consumed;
        if is_image {
            flush_batch(&mut segments, &mut batch);
            if !between.is_empty() {
                segments.push(StashSegment::Text(between.to_string()));
            }
            segments.push(StashSegment::Image(
                resolve_resource_md_target(base_dir, &target).to_string_lossy().to_string(),
            ));
        } else {
            let adjacent = between.is_empty() && batch.is_some();
            if !adjacent {
                flush_batch(&mut segments, &mut batch);
                if !between.is_empty() {
                    segments.push(StashSegment::Text(between.to_string()));
                }
                batch = Some(Vec::new());
            }
            if let Some(paths) = batch.as_mut() {
                paths.push(resolve_resource_md_target(base_dir, &target));
            }
        }
        cursor = &cursor[link_total_len..];
    }
    flush_batch(&mut segments, &mut batch);
    let tail = cursor;
    if !tail.is_empty() {
        segments.push(StashSegment::Text(tail.to_string()));
    }
    segments
}

/// 解码任意常见格式（PNG/JPEG/WebP/GIF/BMP）的图片字节为 RGBA 像素。
fn decode_image_bytes(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("解析图片失败: {e}"))?;
    let (width, height) = (img.width(), img.height());
    Ok((img.to_rgba8().into_raw(), width, height))
}

pub(crate) fn write_stored_image<R: tauri::Runtime>(
    app: &AppHandle<R>,
    path: &str,
) -> Result<(), String> {
    let (rgba, width, height) = {
        let cache = get_image_cache().lock().unwrap();
        if let Some(cached) = cache.map.get(path) {
            (cached.rgba.clone(), cached.width, cached.height)
        } else {
            drop(cache);
            let bytes = std::fs::read(crate::db::resolve_storage_path(app, path)?)
                .map_err(|e| format!("读取图片失败: {e}"))?;
            let (rgba, width, height) = decode_image_bytes(&bytes)?;
            cache_image(path.to_string(), rgba.clone(), width, height);
            (Arc::new(rgba), width, height)
        }
    };

    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("初始化图片剪切板失败: {e:?}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: std::borrow::Cow::Borrowed(&rgba),
        })
        .map_err(|e| format!("写入图片剪切板失败: {e:?}"))?;
    crate::clipboard::clipboard::sync_monitor_image(&rgba);
    Ok(())
}

// ── Tauri commands ──────────────────────────────────────────────

#[tauri::command]
pub fn paste_text(app: AppHandle, text: String) -> Result<(), String> {
    log::info!("[paste] paste_text called — CtrlV (普通粘贴)");
    if PASTING.swap(true, Ordering::SeqCst) {
        log::warn!("[paste] PASTING flag already true, skipping");
        return Ok(());
    }

    if let Err(e) = app.clipboard().write_text(text.clone()) {
        PASTING.store(false, Ordering::SeqCst);
        return Err(e.to_string());
    }

    crate::clipboard::clipboard::sync_monitor_text(&text);

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;
        paste_with_defocus(&handle, PasteShortcut::CtrlV).ok();
    });

    Ok(())
}

#[tauri::command]
pub fn paste_text_terminal(app: AppHandle, text: String) -> Result<(), String> {
    log::info!("[paste] paste_text_terminal called — CtrlShiftV (终端粘贴)");
    if PASTING.swap(true, Ordering::SeqCst) {
        log::warn!("[paste] PASTING flag already true, skipping");
        return Ok(());
    }

    if let Err(e) = app.clipboard().write_text(text.clone()) {
        PASTING.store(false, Ordering::SeqCst);
        return Err(e.to_string());
    }

    crate::clipboard::clipboard::sync_monitor_text(&text);

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;
        paste_with_defocus(&handle, PasteShortcut::CtrlShiftV).ok();
    });

    Ok(())
}

// ── 快捷输入占位符 ─────────────────────────────────────────────
// 短语粘贴专属展开（clipboard 历史内容必须原样粘贴，不能共用 paste_text）。
// {{clipboard}} 需要在写剪切板之前读原值，收在 Rust 侧恰好一次完成。
//
// 占位符语法（v0.1.12 扩展）：{{name}} 或 {{name±Nunit}}，unit ∈ d/w/h/m。
// name ∈ date/time/datetime/week/year/month/day/time_s/date_cn/clipboard，
// 其中仅 clipboard 不支持偏移。语义：一律在「粘贴/触发那一刻」展开；
// 未知名、非法偏移（缺数字、缺单位、未知单位、含空白）、clipboard 带偏移
// 一律整段原样保留，不吞用户文本。week 跟随界面语言（zh → 星期四，
// 其余 → Thursday）；language 设置缺失时按中文兜底。
const PHRASE_TOKEN_NAMES: [&str; 9] = [
    "date",
    "time",
    "datetime",
    "week",
    "year",
    "month",
    "day",
    "time_s",
    "date_cn",
];

/// 解析偏移后缀（形如 "+1d" / "-7w" / "+30m"），返回带符号时长。
/// 数字 ≤6 位防溢出；缺数字、缺单位、未知单位、超长一律 None（原样保留）。
fn parse_phrase_offset(suffix: &str) -> Option<chrono::Duration> {
    let sign = match suffix.as_bytes()[0] {
        b'+' => 1i64,
        b'-' => -1i64,
        _ => return None,
    };
    let rest = &suffix[1..];
    let unit = rest.chars().last()?;
    if !unit.is_ascii() {
        return None;
    }
    let digits = &rest[..rest.len() - 1];
    if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let magnitude: i64 = match digits.parse::<i64>() {
        Ok(v) => v,
        Err(_) => return None,
    };
    let n: i64 = magnitude * sign;
    let duration = match unit {
        'd' => chrono::Duration::try_days(n),
        'w' => chrono::Duration::try_weeks(n),
        'h' => chrono::Duration::try_hours(n),
        'm' => chrono::Duration::try_minutes(n),
        _ => return None,
    }?;
    Some(duration)
}

/// 把偏移后的时刻按占位符名格式化（名字表之外的调用方已过滤）。
fn format_phrase_moment(
    moment: chrono::DateTime<chrono::Local>,
    name: &str,
    lang: &str,
) -> String {
    match name {
        "date" => moment.format("%Y-%m-%d").to_string(),
        "time" => moment.format("%H:%M").to_string(),
        "datetime" => moment.format("%Y-%m-%d %H:%M").to_string(),
        "week" => {
            // 界面语言判定：zh* 走中文星期，其余（含缺失）走英文。
            use chrono::Datelike;
            let zh = lang.is_empty() || lang.to_ascii_lowercase().starts_with("zh");
            let names = if zh {
                ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"]
            } else {
                ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]
            };
            names[moment.weekday().num_days_from_monday() as usize].to_string()
        }
        "year" => moment.format("%Y").to_string(),
        "month" => moment.format("%m").to_string(),
        "day" => moment.format("%d").to_string(),
        "time_s" => moment.format("%H:%M:%S").to_string(),
        "date_cn" => moment.format("%Y年%m月%d日").to_string(),
        _ => String::new(),
    }
}

/// 解析单个 {{…}} 内段（不含花括号）。返回 None = 未知，调用方整段原样保留。
fn resolve_phrase_token(
    inner: &str,
    now: chrono::DateTime<chrono::Local>,
    clipboard_text: Option<&str>,
    lang: &str,
) -> Option<String> {
    // 含空白即未知（历史口径：{{  date  }} 原样保留）。
    if inner.is_empty() || inner.chars().any(char::is_whitespace) {
        return None;
    }
    // 拆偏移后缀：名字段不含 + / -（time_s 的下划线无碍），首个 + / - 即偏移起点。
    let (name, offset) = match inner.find(['+', '-']) {
        Some(i) => (&inner[..i], Some(&inner[i..])),
        None => (inner, None),
    };
    if name == "clipboard" {
        // 剪贴板不支持偏移：裸名展开为触发时刻剪贴板文本（读取失败按空串），
        // 带偏移按未知整段保留。
        return if offset.is_none() {
            Some(clipboard_text.unwrap_or("").to_string())
        } else {
            None
        };
    }
    if !PHRASE_TOKEN_NAMES.contains(&name) {
        return None;
    }
    let moment = match offset {
        None => now,
        Some(suffix) => {
            let duration = parse_phrase_offset(suffix)?;
            now.checked_add_signed(duration)?
        }
    };
    Some(format_phrase_moment(moment, name, lang))
}

fn expand_phrase_placeholders_with(
    now: chrono::DateTime<chrono::Local>,
    clipboard_text: Option<&str>,
    text: &str,
    lang: &str,
) -> String {
    if !text.contains("{{") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    while let Some(rel) = text[cursor..].find("{{") {
        let open = cursor + rel;
        out.push_str(&text[cursor..open]);
        let after_open = open + 2;
        match text[after_open..].find("}}") {
            Some(rel_close) => {
                let close = after_open + rel_close;
                let inner = &text[after_open..close];
                match resolve_phrase_token(inner, now, clipboard_text, lang) {
                    Some(value) => out.push_str(&value),
                    // 未知整段原样保留（不重扫内部，防嵌套回环）。
                    None => out.push_str(&text[open..close + 2]),
                }
                cursor = close + 2;
            }
            None => {
                // 无闭合：余下全部原样。
                out.push_str(&text[open..]);
                cursor = text.len();
            }
        }
    }
    out.push_str(&text[cursor..]);
    out
}

/// 短语粘贴命令：先展开占位符再走普通/终端粘贴。
#[tauri::command]
pub fn paste_phrase_text(app: AppHandle, text: String, terminal: Option<bool>) -> Result<(), String> {
    let terminal = terminal.unwrap_or(false);
    let clipboard_text = if text.contains("{{clipboard}}") {
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.get_text())
            .ok()
    } else {
        None
    };
    // {{week}} 等语言相关占位符跟随界面语言（db settings 的 language 键，
    // 缺失按中文兜底，与展开函数内的判定一致）。
    let lang = crate::db::get_setting_sync(&app, "language").unwrap_or_default();
    let expanded = expand_phrase_placeholders_with(
        chrono::Local::now(),
        clipboard_text.as_deref(),
        &text,
        &lang,
    );
    log::info!(
        "[paste] paste_phrase_text called (terminal={terminal}, expanded {} chars)",
        expanded.chars().count()
    );
    if terminal {
        paste_text_terminal(app, expanded)
    } else {
        paste_text(app, expanded)
    }
}
/// 使「以文件方式存储的内容」再次使用时粘贴出来的仍是内容本身而非文件。
/// 文件承载的文本资源粘贴：读取资源库内文本文件的内容后按文本写入剪切板，
/// 使「以文件方式存储的内容」再次使用时粘贴出来的仍是内容本身而非文件。
/// 读取失败（路径无效、超过 10 MB、非 UTF-8）返回错误，由前端回退为文件粘贴。
#[tauri::command]
pub async fn paste_text_file(app: AppHandle, path: String, terminal: Option<bool>) -> Result<(), String> {
    blocking_io(move || paste_text_file_blocking(app, path, terminal)).await
}

/// paste_text_file 的同步实现：命令壳经 blocking_io 卸载到阻塞线程池后调用（守卫规则 32）。
pub(crate) fn paste_text_file_blocking(app: AppHandle, path: String, terminal: Option<bool>) -> Result<(), String> {
    let text = crate::db::read_text_file_content_inner(&app, &path)?;
    let shortcut = if terminal.unwrap_or(false) {
        log::info!("[paste] paste_text_file called — CtrlShiftV (文本文件终端粘贴)");
        PasteShortcut::CtrlShiftV
    } else {
        log::info!("[paste] paste_text_file called — CtrlV (文本文件粘贴)");
        PasteShortcut::CtrlV
    };
    if PASTING.swap(true, Ordering::SeqCst) {
        log::warn!("[paste] PASTING flag already true, skipping");
        return Ok(());
    }

    if let Err(e) = app.clipboard().write_text(text.clone()) {
        PASTING.store(false, Ordering::SeqCst);
        return Err(e.to_string());
    }

    crate::clipboard::clipboard::sync_monitor_text(&text);

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;
        paste_with_defocus(&handle, shortcut).ok();
    });

    Ok(())
}

#[tauri::command]
pub fn paste_image(app: AppHandle, path: String) -> Result<(), String> {
    if PASTING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;

        if let Err(e) = write_stored_image(&handle, &path) {
            log::error!("paste_image: {e}");
            return;
        }

        // 图像粘贴总是用 Ctrl+V：CLI 工具（Claude Code/Codex）捕获 Ctrl+V 读取剪贴板图像，
        // 普通应用也用 Ctrl+V 粘贴图像。Ctrl+Shift+V 是终端文本粘贴，对图像无效。
        paste_with_defocus(&handle, PasteShortcut::CtrlV).ok();
    });

    Ok(())
}

/// 快捷输入的图像文件预设：读取绝对路径的图片文件，以位图形式写入剪切板后
/// 模拟 Ctrl+V。与 paste_file（文件引用 uri-list）不同，聊天框/编辑器能直接
/// 收到图像内容。解码结果按路径缓存，重复粘贴无需再次解码。
#[tauri::command]
pub async fn paste_image_file(app: AppHandle, path: String) -> Result<(), String> {
    blocking_io(move || paste_image_file_blocking(app, path)).await
}

/// paste_image_file 的同步实现：命令壳经 blocking_io 卸载到阻塞线程池后调用（守卫规则 32）。
pub(crate) fn paste_image_file_blocking(app: AppHandle, path: String) -> Result<(), String> {
    if PASTING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    // 同步读文件：失败立刻反馈给前端，且此时窗口尚未隐藏。
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) => {
            PASTING.store(false, Ordering::SeqCst);
            log::error!("paste_image_file: 读取文件失败 {path}: {e}");
            return Err(format!("读取图片文件失败: {e}"));
        }
    };

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;

        // 解码 + 写剪贴板与窗口失焦并行执行：解码是大头（RGBA 转换），
        // 让它与合成器沉降窗口一起跑，总耗时从串行叠加变为两者取大。
        let decode_thread = std::thread::spawn(move || -> Result<(), String> {
            let (rgba, width, height) = {
                let cache = get_image_cache().lock().unwrap();
                if let Some(cached) = cache.map.get(&path) {
                    (cached.rgba.clone(), cached.width, cached.height)
                } else {
                    drop(cache);
                    let (rgba, width, height) = decode_image_bytes(&bytes)?;
                    let rgba = Arc::new(rgba);
                    cache_image(path.clone(), (*rgba).clone(), width, height);
                    (rgba, width, height)
                }
            };

            let mut clipboard =
                arboard::Clipboard::new().map_err(|e| format!("初始化图片剪切板失败: {e:?}"))?;
            clipboard
                .set_image(arboard::ImageData {
                    width: width as usize,
                    height: height as usize,
                    bytes: std::borrow::Cow::Borrowed(&rgba),
                })
                .map_err(|e| format!("写入图片剪切板失败: {e:?}"))?;
            crate::clipboard::clipboard::sync_monitor_image(&rgba);
            Ok(())
        });

        // Linux 沉降按"defocus 起始"计时；Windows 用焦点轮询，无需起始点。
        #[cfg(not(target_os = "windows"))]
        let defocus_start = std::time::Instant::now();
        // 返回值仅 Windows 分支使用（自家窗口跳过焦点轮询）。
        #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
        let paste_into_own = match defocus_windows(&handle) {
            Ok(own) => own,
            Err(e) => {
                log::error!("paste_image_file: {e}");
                return;
            }
        };
        match decode_thread.join() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                log::error!("paste_image_file: {e}");
                return;
            }
            Err(join_error) => {
                log::error!("paste_image_file: 解码线程崩溃: {join_error:?}");
                return;
            }
        }

        // 与 paste_with_defocus 相同的沉降策略，减去与解码并行的部分。
        #[cfg(target_os = "windows")]
        {
            if !paste_into_own {
                wait_paste_target_ready(DEFOCUS_POLL_TIMEOUT_MS);
            }
            thread::sleep(Duration::from_millis(120));
        }
        #[cfg(not(target_os = "windows"))]
        {
            let elapsed = defocus_start.elapsed().as_millis() as u64;
            if elapsed < DEFOCUS_SETTLE_MS {
                thread::sleep(Duration::from_millis(DEFOCUS_SETTLE_MS - elapsed));
            }
        }

        // 图像粘贴总是用 Ctrl+V，同 paste_image。
        inject_paste_with_shortcut(PasteShortcut::CtrlV);
    });

    Ok(())
}

#[tauri::command]
pub async fn paste_stash_record(app: AppHandle, id: String, terminal: bool) -> Result<(), String> {
    let (content, attachments, storage_mode, resource_path, record_type) = {
        let state = app.state::<crate::db::DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT content, attachments, COALESCE(storage_mode, ''), COALESCE(resource_path, ''),
                    COALESCE(type, 'text') FROM clipboard_records WHERE id = ?1",
            rusqlite::params![id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .map_err(|e| e.to_string())?
    };
    // 文件承载文本记录（详情编辑/启动归一后 content=文件路径）：token
    // 解析不适用——文件是唯一事实来源，读正文按引用格式出段，粘贴永远
    // 拿到最新内容；附件清单不参与，胶囊在编辑中删除后不再粘贴。
    // 剪切板模式与旧资源记录（content 仍为 token 形态）走原 token 解析。
    let segments = if record_type == "file"
        && storage_mode == "resource"
        && !resource_path.is_empty()
        && crate::media::media_kind::is_text_extension(std::path::Path::new(&resource_path))
        && std::path::Path::new(&resource_path).is_file()
    {
        let markdown = std::fs::read_to_string(&resource_path)
            .map_err(|e| format!("读取资源文件失败: {e}"))?;
        let base_dir = std::path::Path::new(&resource_path)
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        parse_resource_markdown_segments(&markdown, &base_dir)
    } else {
        let attachments =
            serde_json::from_str::<Vec<String>>(&attachments).map_err(|e| e.to_string())?;
        let (images, videos, files) = split_stash_attachments(&content, &attachments);
        parse_stash_segments(&content, &images, &videos, &files)?
    };

    if PASTING.swap(true, Ordering::SeqCst) {
        return Err("已有粘贴任务正在进行".to_string());
    }
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let _guard = PasteGuard;
        if let Some(radial) = handle.get_webview_window("radial-menu") {
            let _ = radial.hide();
        }
        if let Some(window) = handle.get_webview_window("main") {
            if !window.is_always_on_top().unwrap_or(false) {
                let _ = window.hide();
            }
        }
        thread::sleep(Duration::from_millis(200));

        let segment_count = segments.len();
        for (index, segment) in segments.into_iter().enumerate() {
            let is_file_segment = matches!(segment, StashSegment::File(_));
            let result = match segment {
                StashSegment::Text(text) => handle
                    .clipboard()
                    .write_text(text.clone())
                    .map_err(|e| e.to_string())
                    .map(|_| {
                        crate::clipboard::clipboard::sync_monitor_text(&text);
                        inject_paste_with_shortcut(if terminal {
                            PasteShortcut::CtrlShiftV
                        } else {
                            PasteShortcut::CtrlV
                        });
                    }),
                StashSegment::Image(path) => write_stored_image(&handle, &path).map(|_| {
                    inject_paste_with_shortcut(PasteShortcut::CtrlV);
                }),
                StashSegment::File(paths) => {
                    for path in &paths {
                        if std::fs::metadata(path).is_err() {
                            return Err(format!("File not found: {}", path.display()));
                        }
                    }
                    write_file_list(&paths).map(|_| {
                        crate::clipboard::clipboard::sync_monitor_cache(&handle);
                        inject_paste_with_shortcut(PasteShortcut::CtrlV);
                    })
                }
            };
            if let Err(e) = result {
                log::error!("paste_stash_record: {e}");
                return Err(e);
            }
            if index + 1 < segment_count {
                // 文件列表粘贴后的间隔放宽：目标应用从收到 Ctrl+V 到取走
                // 剪切板数据是异步的（见 paste_files_then_text 的 400ms 注
                // 释），文件段尚未被取走就覆盖剪切板会竞态掉文件。
                let delay = if is_file_segment { 400 } else { STASH_SEGMENT_DELAY_MS };
                thread::sleep(Duration::from_millis(delay));
            }
        }
        Ok(())
    })
    .await
    .map_err(|error| format!("图文粘贴任务失败: {error}"))?
}

#[tauri::command]
pub fn paste_file(app: AppHandle, path: String) -> Result<(), String> {
    paste_files(app, vec![path])
}

/// 把多个文件作为文件列表写入剪切板后模拟 Ctrl+V，用于整组粘贴等批量场景。
#[tauri::command]
pub fn paste_files(app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    log::info!("[paste] paste_files called — {} file(s) (普通粘贴)", paths.len());
    if paths.is_empty() {
        return Err("没有可粘贴的文件".to_string());
    }
    if PASTING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    let mut resolved = Vec::with_capacity(paths.len());
    for path in &paths {
        if std::fs::metadata(path).is_err() {
            log::error!("paste_files: file not found: {path}");
            PASTING.store(false, Ordering::SeqCst);
            return Err(format!("File not found: {path}"));
        }
        resolved.push(
            std::fs::canonicalize(path).unwrap_or_else(|_| std::path::PathBuf::from(path)),
        );
    }
    if let Err(e) = write_file_list(&resolved) {
        log::error!("paste_files: {e}");
        PASTING.store(false, Ordering::SeqCst);
        return Err(e);
    }

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;

        crate::clipboard::clipboard::sync_monitor_cache(&handle);
        paste_with_defocus(&handle, PasteShortcut::CtrlV).ok();
    });

    Ok(())
}

/// 混合批量粘贴（径向菜单多选）：文件与文本混选时任何目标应用都只会
/// 认领剪切板中的一种格式——双格式一次贴在文本框里文件消失、在聊天
/// 窗口里文本消失，用户实测「贴不出去」。改为串行两贴：先把整个文件
/// 列表作为一次文件粘贴落地（不认文件的目标应用自然忽略），再把合并
/// 文本作为一次文本粘贴落地。两次注入在同一后台线程内串行，共享同一
/// 个 PasteGuard，保证第二次不会被 PASTING 早退吞掉。text 为空时等价
/// paste_files。
#[tauri::command]
pub fn paste_files_then_text(
    app: AppHandle,
    paths: Vec<String>,
    text: String,
) -> Result<(), String> {
    log::info!(
        "[paste] paste_files_then_text called — {} file(s) + {} chars (普通粘贴)",
        paths.len(),
        text.chars().count()
    );
    if paths.is_empty() {
        return Err("没有可粘贴的文件".to_string());
    }
    if PASTING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    let mut resolved = Vec::with_capacity(paths.len());
    for path in &paths {
        if std::fs::metadata(path).is_err() {
            log::error!("paste_files_then_text: file not found: {path}");
            PASTING.store(false, Ordering::SeqCst);
            return Err(format!("File not found: {path}"));
        }
        resolved.push(
            std::fs::canonicalize(path).unwrap_or_else(|_| std::path::PathBuf::from(path)),
        );
    }
    if let Err(e) = write_file_list(&resolved) {
        log::error!("paste_files_then_text: {e}");
        PASTING.store(false, Ordering::SeqCst);
        return Err(e);
    }

    let handle = app.clone();
    std::thread::spawn(move || {
        let _guard = PasteGuard;

        crate::clipboard::clipboard::sync_monitor_cache(&handle);
        paste_with_defocus(&handle, PasteShortcut::CtrlV).ok();

        if text.is_empty() {
            return;
        }
        // 等首次注入被目标应用消化完再替换剪切板：目标从收到 Ctrl+V 到
        // 取走剪切板数据是异步的（X11 selection 协议尤甚，需若干轮事件
        // 往返），立刻写文本会竞态掉文件列表，目标贴出的是文本而非文件。
        // 400ms 覆盖本地文件的粘贴消化，用户感知为两段内容先后落地。
        thread::sleep(Duration::from_millis(400));
        if let Err(e) = handle.clipboard().write_text(text.clone()) {
            log::error!("paste_files_then_text: 写入文本剪切板失败: {e}");
            return;
        }
        crate::clipboard::clipboard::sync_monitor_text(&text);
        log::info!("[paste] paste_files_then_text: 文件粘贴已注入，继续注入合并文本");
        paste_with_defocus(&handle, PasteShortcut::CtrlV).ok();
    });

    Ok(())
}

// ── 定时粘贴（scheduler.rs 调用）────────────────────────────────

/// 定时粘贴执行时「其他粘贴正在进行」的返回标记：调度器据此稍后重试
/// 而非判失败（用户手动粘贴的优先级高于定时任务）。
pub(crate) const SCHEDULED_PASTE_BUSY: &str = "scheduled-paste-busy";

/// 粘贴落地到回车之间的延迟：目标应用从收到 Ctrl+V 到消化剪切板数据是
/// 异步的，立刻回车可能把「尚未完成粘贴的输入框」直接发出。与
/// paste_files_then_text 的两贴间隔（400ms）同量级。
const SCHEDULED_ENTER_DELAY_MS: u64 = 400;

/// 定时粘贴的窗口让位：与用户触发的 defocus_windows 不同，不读
/// RADIAL_ORIGIN_OWN_WINDOW 标志（定时触发时它是历史残留）——目标永远
/// 是外部窗口：停泊径向菜单，主窗口非置顶即隐藏。
fn defocus_for_scheduled_paste(app: &AppHandle) -> Result<(), String> {
    crate::platform::shortcut::park_radial_window(app);
    if let Some(window) = app.get_webview_window("main") {
        if !window.is_always_on_top().unwrap_or(false) {
            window.hide().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// 定时粘贴注入 Enter（「发送」）。与 Ctrl+V 注入同平台优先级：
/// Windows enigo（SendInput）；Linux Wayland ydotool/wtype 优先，
/// X11 enigo 优先、xdotool 兜底。失败只留日志——粘贴已发生，回车
/// 失败由用户手动补发比向调用方抛错更有用。
#[allow(unreachable_code)]
pub(crate) fn inject_scheduled_enter() {
    log::info!("[paste] scheduled enter inject");
    #[cfg(target_os = "windows")]
    {
        let mut enigo = match Enigo::new(&Settings::default()) {
            Ok(enigo) => enigo,
            Err(e) => {
                log::warn!("scheduled enter enigo init failed: {e}");
                return;
            }
        };
        if let Err(e) = enigo.key(Key::Return, Direction::Click) {
            log::warn!("scheduled enter failed: {e}");
        }
        return;
    }

    if is_wayland() && ydotool_available() {
        // 28 = Return（键位表见 ydotool_ctrl_shift_v 注释）。
        let result = Command::new("ydotool")
            .args(["key", "28:1", "28:0"])
            .status()
            .map_err(|e| format!("ydotool spawn failed: {e}"))
            .and_then(|status| {
                if status.success() {
                    Ok(())
                } else {
                    Err(format!("ydotool exited with {status}"))
                }
            });
        if let Err(e) = result {
            log::warn!("scheduled enter (ydotool) failed: {e}");
        }
        return;
    }
    if is_wayland() && which("wtype").is_some() {
        let result = Command::new("wtype")
            .args(["-m", "shift", "-m", "alt", "-k", "Return"])
            .status()
            .map_err(|e| format!("wtype spawn failed: {e}"))
            .and_then(|status| {
                if status.success() {
                    Ok(())
                } else {
                    Err(format!("wtype exited with {status}"))
                }
            });
        if let Err(e) = result {
            log::warn!("scheduled enter (wtype) failed: {e}");
        }
        return;
    }

    // X11（或未知环境）：enigo 优先，xdotool 兜底。
    let enigo_result = Enigo::new(&Settings::default())
        .map_err(|e| format!("enigo init: {e}"))
        .and_then(|mut enigo| {
            enigo
                .key(Key::Return, Direction::Click)
                .map_err(|e| format!("enigo return click: {e}"))
        });
    match enigo_result {
        Ok(()) => return,
        Err(e) => log::warn!("scheduled enter (enigo) failed: {e}"),
    }
    if which("xdotool").is_some() {
        let result = Command::new("xdotool")
            .args(["key", "--clearmodifiers", "Return"])
            .status()
            .map_err(|e| format!("xdotool spawn failed: {e}"))
            .and_then(|status| {
                if status.success() {
                    Ok(())
                } else {
                    Err(format!("xdotool exited with {status}"))
                }
            });
        if let Err(e) = result {
            log::warn!("scheduled enter (xdotool) failed: {e}");
        }
    }
}

/// 定时粘贴的执行计划：payload 解析与路径准备（无副作用，可在拿
/// PASTING 标志前完成失败）。derive(Debug) 仅供测试断言。
#[derive(Debug)]
enum ScheduledPastePlan {
    Text(String),
    Image(String),
    Files(Vec<std::path::PathBuf>),
    Stash(Vec<StashSegment>),
}

/// stash 解析共用：按 record_id 读原始记录（与 paste_stash_record 同 SQL）
/// 并解析分段。泛型化以便 mock runtime 单测。原记录已删除则报错——绝不
/// 静默贴错数据。
fn stash_segments_from_db<R: Runtime>(
    app: &AppHandle<R>,
    record_id: &str,
) -> Result<Vec<StashSegment>, String> {
    use rusqlite::OptionalExtension;
    let state = app.state::<crate::db::DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let (content, attachments) = conn
        .query_row(
            "SELECT content, attachments FROM clipboard_records WHERE id = ?1",
            rusqlite::params![record_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "原图文记录已删除".to_string())?;
    let images_all = serde_json::from_str::<Vec<String>>(&attachments)
        .map_err(|e| format!("定时粘贴图文附件解析失败: {e}"))?;
    let (images, videos, files) = split_stash_attachments(&content, &images_all);
    parse_stash_segments(&content, &images, &videos, &files)
}

fn parse_scheduled_payload<R: Runtime>(
    app: &AppHandle<R>,
    payload_kind: &str,
    payload_json: &str,
) -> Result<ScheduledPastePlan, String> {
    #[derive(serde::Deserialize)]
    struct TextPayload {
        text: String,
    }
    #[derive(serde::Deserialize)]
    struct ImagePayload {
        path: String,
    }
    #[derive(serde::Deserialize)]
    struct FilesPayload {
        paths: Vec<String>,
    }
    #[derive(serde::Deserialize)]
    struct StashPayload {
        record_id: String,
    }

    match payload_kind {
        crate::db::SCHEDULE_KIND_TEXT => {
            let payload: TextPayload = serde_json::from_str(payload_json)
                .map_err(|e| format!("定时粘贴文本快照解析失败: {e}"))?;
            Ok(ScheduledPastePlan::Text(payload.text))
        }
        crate::db::SCHEDULE_KIND_PHRASE => {
            let payload: TextPayload = serde_json::from_str(payload_json)
                .map_err(|e| format!("定时粘贴短语快照解析失败: {e}"))?;
            // 占位符到点才展开（语义是「发送那天」的日期）。{{clipboard}}
            // 展开为触发时刻的系统剪切板文本，读取失败按空串——与
            // paste_phrase_text 的即时粘贴语义一致。
            let clipboard_text = if payload.text.contains("{{clipboard}}") {
                arboard::Clipboard::new()
                    .and_then(|mut clipboard| clipboard.get_text())
                    .ok()
            } else {
                None
            };
            // 占位符语言口径与即时粘贴一致：跟随界面语言，缺失按中文兜底。
            let lang = crate::db::get_setting_sync(app, "language").unwrap_or_default();
            let expanded = expand_phrase_placeholders_with(
                chrono::Local::now(),
                clipboard_text.as_deref(),
                &payload.text,
                &lang,
            );
            Ok(ScheduledPastePlan::Text(expanded))
        }
        crate::db::SCHEDULE_KIND_IMAGE => {
            let payload: ImagePayload = serde_json::from_str(payload_json)
                .map_err(|e| format!("定时粘贴图片快照解析失败: {e}"))?;
            Ok(ScheduledPastePlan::Image(payload.path))
        }
        crate::db::SCHEDULE_KIND_FILES => {
            let payload: FilesPayload = serde_json::from_str(payload_json)
                .map_err(|e| format!("定时粘贴文件快照解析失败: {e}"))?;
            if payload.paths.is_empty() {
                return Err("定时粘贴任务没有可粘贴的文件".to_string());
            }
            let mut resolved = Vec::with_capacity(payload.paths.len());
            for path in &payload.paths {
                if std::fs::metadata(path).is_err() {
                    return Err(format!("定时粘贴的文件已不存在: {path}"));
                }
                resolved.push(
                    std::fs::canonicalize(path)
                        .unwrap_or_else(|_| std::path::PathBuf::from(path)),
                );
            }
            Ok(ScheduledPastePlan::Files(resolved))
        }
        crate::db::SCHEDULE_KIND_STASH => {
            // 图文暂存无法从列表拿到 attachments 明细，前端快照只存
            // record_id；到点时照 paste_stash_record 读库取 content +
            // attachments（图文顺序绑定原始记录，不复制快照）。原记录
            // 已删除则任务失败并通知，绝不静默贴错数据。
            let payload: StashPayload = serde_json::from_str(payload_json)
                .map_err(|e| format!("定时粘贴图文快照解析失败: {e}"))?;
            let segments = stash_segments_from_db(app, &payload.record_id)?;
            Ok(ScheduledPastePlan::Stash(segments))
        }
        other => Err(format!("未知的定时粘贴内容类型: {other}")),
    }
}

/// 定时粘贴任务执行（scheduler.rs 在自己的线程调用）。流程镜像用户
/// 触发的粘贴命令：先写剪切板，再 defocus + 沉降 + 注入 Ctrl+V；任务
/// 开关 send_enter 时注入后再补一个回车。返回 SCHEDULED_PASTE_BUSY
/// 表示用户手动粘贴正在进行，任务保留 pending 由调度器稍后重试。
pub(crate) fn execute_scheduled_paste(
    app: &AppHandle,
    payload_kind: &str,
    payload_json: &str,
    send_enter: bool,
) -> Result<(), String> {
    let plan = parse_scheduled_payload(app, payload_kind, payload_json)?;

    if PASTING.swap(true, Ordering::SeqCst) {
        return Err(SCHEDULED_PASTE_BUSY.to_string());
    }
    let _guard = PasteGuard;

    // 剪切板写入（粘贴内容准备）。stash 的分段写入在注入循环内进行
    // （每段「写剪切板 → 注入」成对，见 paste_stash_record）。
    match &plan {
        ScheduledPastePlan::Text(text) => {
            app.clipboard()
                .write_text(text.clone())
                .map_err(|e| e.to_string())?;
            crate::clipboard::clipboard::sync_monitor_text(text);
        }
        ScheduledPastePlan::Image(path) => {
            write_stored_image(app, path)?;
        }
        ScheduledPastePlan::Files(resolved) => {
            write_file_list(resolved)?;
            crate::clipboard::clipboard::sync_monitor_cache(app);
        }
        ScheduledPastePlan::Stash(_) => {}
    }

    defocus_for_scheduled_paste(app)?;
    settle_before_injection(PasteShortcut::CtrlV, false);

    match plan {
        ScheduledPastePlan::Text(_) | ScheduledPastePlan::Image(_) | ScheduledPastePlan::Files(_) => {
            inject_paste_with_shortcut(PasteShortcut::CtrlV);
        }
        ScheduledPastePlan::Stash(segments) => {
            let segment_count = segments.len();
            for (index, segment) in segments.into_iter().enumerate() {
                let is_file_segment = matches!(segment, StashSegment::File(_));
                let result = match segment {
                    StashSegment::Text(text) => app
                        .clipboard()
                        .write_text(text.clone())
                        .map_err(|e| e.to_string())
                        .map(|_| {
                            crate::clipboard::clipboard::sync_monitor_text(&text);
                            inject_paste_with_shortcut(PasteShortcut::CtrlV);
                        }),
                    StashSegment::Image(path) => {
                        write_stored_image(app, &path).map(|_| {
                            inject_paste_with_shortcut(PasteShortcut::CtrlV);
                        })
                    }
                    StashSegment::File(paths) => {
                        for path in &paths {
                            if std::fs::metadata(path).is_err() {
                                return Err(format!("File not found: {}", path.display()));
                            }
                        }
                        write_file_list(&paths).map(|_| {
                            crate::clipboard::clipboard::sync_monitor_cache(app);
                            inject_paste_with_shortcut(PasteShortcut::CtrlV);
                        })
                    }
                };
                if let Err(e) = result {
                    return Err(format!("定时粘贴图文分段失败: {e}"));
                }
                if index + 1 < segment_count {
                    // 与 paste_stash_record 同款：文件段后的间隔放宽到
                    // 400ms，防剪切板被后续段竞态覆盖。
                    let delay = if is_file_segment { 400 } else { STASH_SEGMENT_DELAY_MS };
                    thread::sleep(Duration::from_millis(delay));
                }
            }
        }
    }

    if send_enter {
        thread::sleep(Duration::from_millis(SCHEDULED_ENTER_DELAY_MS));
        inject_scheduled_enter();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        expand_phrase_placeholders_with, parse_resource_markdown_segments, parse_stash_segments,
        parse_scheduled_payload, ScheduledPastePlan, StashSegment, STASH_IMAGE_PLACEHOLDER,
    };
    use chrono::TimeZone;

    /// 引用格式解析的基准目录（.md 所在目录）：链接写 `../…` 落到附件目录。
    fn md_dir() -> std::path::PathBuf {
        std::path::PathBuf::from("C:/lib/镜头产出/1128")
    }

    fn md_path(relative: &str) -> std::path::PathBuf {
        // 与解析器同词法归一：从基准目录出发逐组件消化（.. 上跳、. 消去），
        // 期待值与实际输出同构（Windows 下分隔符同为 PathBuf join 产物）。
        let mut normalized = md_dir();
        for component in std::path::Path::new(relative).components() {
            match component {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    normalized.pop();
                }
                other => normalized.push(other.as_os_str()),
            }
        }
        normalized
    }

    #[test]
    fn parses_resource_markdown_links_in_document_order() {
        let markdown = "开头文字\n![截图 1](../.copy-creator/attachments/x/image-1.png)\n中间说明[附件 1](../.copy-creator/attachments/x/doc.pdf)结尾";
        let segments = parse_resource_markdown_segments(markdown, &md_dir());
        assert_eq!(
            segments,
            vec![
                StashSegment::Text("开头文字\n".to_string()),
                StashSegment::Image(md_path("../.copy-creator/attachments/x/image-1.png").to_string_lossy().to_string()),
                StashSegment::Text("\n中间说明".to_string()),
                StashSegment::File(vec![md_path("../.copy-creator/attachments/x/doc.pdf")]),
                StashSegment::Text("结尾".to_string()),
            ]
        );
    }

    #[test]
    fn parses_resource_markdown_parent_dir_resolution() {
        // `..` 词法归一：../ 从 .md 目录上跳一层，不残留 ParentDir 组件。
        // 期望值独立构造（join 出本机分隔符），不借解析器同款归一逻辑。
        let markdown = "![截图 1](../.copy-creator/attachments/x/image-1.png)";
        let segments = parse_resource_markdown_segments(markdown, &md_dir());
        let expected = std::path::PathBuf::from("C:/lib/镜头产出")
            .join(".copy-creator")
            .join("attachments")
            .join("x")
            .join("image-1.png");
        assert_eq!(
            segments,
            vec![StashSegment::Image(expected.to_string_lossy().to_string())]
        );
    }

    #[test]
    fn merges_adjacent_video_and_file_links_into_one_file_batch() {
        // 紧邻的视频/附件并入同一次文件列表粘贴；隔着文字的各自成段。
        let markdown = "前文\n[视频 1](../a/clip.mp4)[附件 1](../a/doc.pdf)\n分隔文字\n[附件 2](../a/另一份.pdf)";
        let segments = parse_resource_markdown_segments(markdown, &md_dir());
        assert_eq!(
            segments,
            vec![
                StashSegment::Text("前文\n".to_string()),
                StashSegment::File(vec![
                    md_path("../a/clip.mp4"),
                    md_path("../a/doc.pdf"),
                ]),
                StashSegment::Text("\n分隔文字\n".to_string()),
                StashSegment::File(vec![md_path("../a/另一份.pdf")]),
            ]
        );
    }

    #[test]
    fn image_link_between_file_links_splits_batches() {
        let markdown = "[附件 1](../a/a.pdf)![截图 1](../a/pic.png)[附件 2](../a/b.pdf)";
        let segments = parse_resource_markdown_segments(markdown, &md_dir());
        assert_eq!(
            segments,
            vec![
                StashSegment::File(vec![md_path("../a/a.pdf")]),
                StashSegment::Image(md_path("../a/pic.png").to_string_lossy().to_string()),
                StashSegment::File(vec![md_path("../a/b.pdf")]),
            ]
        );
    }

    #[test]
    fn hand_typed_similar_text_stays_plain() {
        // 无序号/无闭合括号的相似文本不是链接：整体按文本出段。
        let markdown = "看看这个![截图 没有序号] 和 [附件 没有括号 的正文";
        let segments = parse_resource_markdown_segments(markdown, &md_dir());
        assert_eq!(
            segments,
            vec![StashSegment::Text(markdown.to_string())]
        );
    }

    #[test]
    fn plain_markdown_without_links_is_single_text_segment() {
        let segments = parse_resource_markdown_segments("纯文本正文\n", &md_dir());
        assert_eq!(segments, vec![StashSegment::Text("纯文本正文\n".to_string())]);
    }

    fn fixed_now() -> chrono::DateTime<chrono::Local> {
        chrono::Local
            .with_ymd_and_hms(2026, 9, 28, 14, 5, 9)
            .single()
            .unwrap()
    }

    #[test]
    fn phrase_placeholders_expand_datetime_and_clipboard() {
        let out = expand_phrase_placeholders_with(
            fixed_now(),
            Some("当前剪贴板内容"),
            "今日 {{date}} {{time}} / {{datetime}}：{{clipboard}}",
            "zh-CN",
        );
        assert_eq!(
            out,
            "今日 2026-09-28 14:05 / 2026-09-28 14:05：当前剪贴板内容"
        );
    }

    #[test]
    fn phrase_placeholders_empty_clipboard_and_unknown_tokens() {
        // 剪贴板读取失败按空串展开；未知占位符原样保留不吞文本。
        let out = expand_phrase_placeholders_with(
            fixed_now(),
            None,
            "{{clipboard}}与{{model}}保持{{  date  }}",
            "zh-CN",
        );
        assert_eq!(out, "与{{model}}保持{{  date  }}");
    }

    #[test]
    fn phrase_placeholders_without_tokens_is_verbatim() {
        assert_eq!(
            expand_phrase_placeholders_with(fixed_now(), Some("x"), "纯文本内容", "zh-CN"),
            "纯文本内容"
        );
    }

    #[test]
    fn phrase_placeholders_expanded_fields_and_locales() {
        // 拆字段/带秒/中文日期/星期：2026-09-28 为星期一。
        let zh = expand_phrase_placeholders_with(
            fixed_now(),
            None,
            "{{year}}|{{month}}|{{day}}|{{time_s}}|{{date_cn}}|{{week}}",
            "zh-CN",
        );
        assert_eq!(zh, "2026|09|28|14:05:09|2026年09月28日|星期一");
        // 英文界面语言下星期输出英文；缺失语言设置按中文兜底。
        let en = expand_phrase_placeholders_with(fixed_now(), None, "{{week}}", "en-US");
        assert_eq!(en, "Monday");
        let unset = expand_phrase_placeholders_with(fixed_now(), None, "{{week}}", "");
        assert_eq!(unset, "星期一");
    }

    #[test]
    fn phrase_placeholders_offsets_all_units() {
        // 偏移矩阵：天/周/时/分、正负、零偏移、跨午夜（+12h 过零点归次日）、
        // 组合中文名。
        let out = expand_phrase_placeholders_with(
            fixed_now(),
            None,
            "{{date+1d}} {{date-7d}} {{time+30m}} {{datetime+2h}} {{week+1d}} {{date_cn+3d}} {{date+12h}} {{date+0d}} {{time-0m}}",
            "zh-CN",
        );
        assert_eq!(
            out,
            "2026-09-29 2026-09-21 14:35 2026-09-28 16:05 星期二 2026年10月01日 2026-09-29 2026-09-28 14:05"
        );
    }

    #[test]
    fn phrase_placeholders_invalid_offsets_verbatim() {
        // 非法偏移（未知单位/缺数字/缺单位/含空白）与剪贴板带偏移一律整段
        // 原样保留；未闭合 "{{" 亦原样。
        let out = expand_phrase_placeholders_with(
            fixed_now(),
            Some("剪"),
            "{{date+3x}} {{date+3}} {{date+d}} {{date +1d}} {{clipboard+1d}} {{+1d}} {{}} {{date",
            "zh-CN",
        );
        assert_eq!(
            out,
            "{{date+3x}} {{date+3}} {{date+d}} {{date +1d}} {{clipboard+1d}} {{+1d}} {{}} {{date"
        );
    }

    #[test]
    fn phrase_placeholders_offset_overflow_is_verbatim() {
        // 超长数字（>6 位）按未知保留，不因时长溢出 panic。
        let out = expand_phrase_placeholders_with(
            fixed_now(),
            None,
            "{{date+99999999d}}",
            "zh-CN",
        );
        assert_eq!(out, "{{date+99999999d}}");
    }

    #[test]
    fn parses_text_and_images_in_document_order() {
        let segments = parse_stash_segments(
            "开始\n[Image #1]\n中间[Image #2]结束",
            &["first.png".to_string(), "second.png".to_string()],
            &[],
            &[],
        )
        .unwrap();

        assert_eq!(
            segments,
            vec![
                StashSegment::Text("开始\n".to_string()),
                StashSegment::Image("first.png".to_string()),
                StashSegment::Text("\n中间".to_string()),
                StashSegment::Image("second.png".to_string()),
                StashSegment::Text("结束".to_string()),
            ]
        );
    }

    #[test]
    fn rejects_missing_image_placeholder() {
        let error =
            parse_stash_segments("只有文字", &["first.png".to_string()], &[], &[]).unwrap_err();

        assert!(error.contains("[Image #1]"));
    }

    #[test]
    fn parses_object_placeholders_without_consuming_visible_text() {
        let content = format!("字面 [Image #1]{STASH_IMAGE_PLACEHOLDER}结束");
        let segments =
            parse_stash_segments(&content, &["first.png".to_string()], &[], &[]).unwrap();

        assert_eq!(
            segments,
            vec![
                StashSegment::Text("字面 [Image #1]".to_string()),
                StashSegment::Image("first.png".to_string()),
                StashSegment::Text("结束".to_string()),
            ]
        );
    }

    #[test]
    fn rejects_mismatched_object_placeholder_count() {
        let error = parse_stash_segments(
            "\u{FFFC}",
            &["first.png".to_string(), "second.png".to_string()],
            &[],
            &[],
        )
        .unwrap_err();

        assert!(error.contains("附件数量"));
    }

    #[test]
    fn merges_consecutive_file_placeholders_into_one_file_segment() {
        let segments = parse_stash_segments(
            "附件：[File #1][File #2]与[File #3]正文",
            &[],
            &[],
            &["a.pdf".to_string(), "b.zip".to_string(), "c.txt".to_string()],
        )
        .unwrap();

        assert_eq!(
            segments,
            vec![
                StashSegment::Text("附件：".to_string()),
                StashSegment::File(vec![
                    std::path::PathBuf::from("a.pdf"),
                    std::path::PathBuf::from("b.zip"),
                ]),
                StashSegment::Text("与".to_string()),
                StashSegment::File(vec![std::path::PathBuf::from("c.txt")]),
                StashSegment::Text("正文".to_string()),
            ]
        );
    }

    #[test]
    fn parses_mixed_image_and_file_segments_in_position_order() {
        let content = "前[File #1]中\u{FFFC}又[File #2]后[Image #1]尾";
        let segments = parse_stash_segments(
            content,
            &["first.png".to_string()],
            &[],
            &["a.pdf".to_string(), "b.zip".to_string()],
        )
        .unwrap();

        // object 模式优先：字面 [Image #1] 是可见文本，随尾段原样保留。
        assert_eq!(
            segments,
            vec![
                StashSegment::Text("前".to_string()),
                StashSegment::File(vec![std::path::PathBuf::from("a.pdf")]),
                StashSegment::Text("中".to_string()),
                StashSegment::Image("first.png".to_string()),
                StashSegment::Text("又".to_string()),
                StashSegment::File(vec![std::path::PathBuf::from("b.zip")]),
                StashSegment::Text("后[Image #1]尾".to_string()),
            ]
        );
    }

    #[test]
    fn rejects_missing_file_placeholder() {
        let error =
            parse_stash_segments("只有文字", &[], &[], &["a.pdf".to_string()]).unwrap_err();

        assert!(error.contains("[File #1]"));
    }

    #[test]
    fn splits_attachments_images_before_files_by_placeholder_count() {
        // 字面计数按序消费：正文里手打的更高编号字面量不计入分界——
        // [Image #2] 缺席使有序扫描停在 1，多余附件归文件侧。
        let content = "正文[Image #1]提到[Image #5]字样";
        let (images, videos, files) = super::split_stash_attachments(
            content,
            &["a.png".to_string(), "b.png".to_string(), "c.pdf".to_string()],
        );
        assert_eq!(images, vec!["a.png".to_string()]);
        assert_eq!(videos, Vec::<String>::new());
        assert_eq!(files, vec!["b.png".to_string(), "c.pdf".to_string()]);

        let (images, videos, files) = super::split_stash_attachments(
            &format!("图{STASH_IMAGE_PLACEHOLDER}附件[File #1]"),
            &["a.png".to_string(), "c.pdf".to_string()],
        );
        assert_eq!(images, vec!["a.png".to_string()]);
        assert_eq!(videos, Vec::<String>::new());
        assert_eq!(files, vec!["c.pdf".to_string()]);
    }

    #[test]
    fn splits_attachments_images_videos_then_files_by_token_counts() {
        // 三段约定：图片 → 视频 → 文件，视频边界 = 图片占位数 + [Video #N]
        // 按序计数；旧两类记录无视频 token，视频段恒空。
        let content = "文[Image #1]案[Video #1]尾[File #1]";
        let (images, videos, files) = super::split_stash_attachments(
            content,
            &[
                "a.png".to_string(),
                "clip.mp4".to_string(),
                "材料.zip".to_string(),
            ],
        );
        assert_eq!(images, vec!["a.png".to_string()]);
        assert_eq!(videos, vec!["clip.mp4".to_string()]);
        assert_eq!(files, vec!["材料.zip".to_string()]);

        // 无视频 token 的旧记录：视频段空、文件段照旧。
        let (images, videos, files) = super::split_stash_attachments(
            "旧记录[Image #1][File #1]",
            &["a.png".to_string(), "材料.zip".to_string()],
        );
        assert_eq!(images, vec!["a.png".to_string()]);
        assert_eq!(videos, Vec::<String>::new());
        assert_eq!(files, vec!["材料.zip".to_string()]);
    }

    #[test]
    fn parses_video_tokens_as_file_segments_in_position_order() {
        // 视频 token 与文件 token 同走「文件列表粘贴」语义（CF_HDROP）：
        // 位置序消费，紧邻的视频+文件占位并入同一次粘贴。
        let segments = parse_stash_segments(
            "头[Video #1]中[Video #2][File #1]尾[Image #1]末[File #2]",
            &["first.png".to_string()],
            &["clip-a.mp4".to_string(), "clip-b.mp4".to_string()],
            &["a.pdf".to_string(), "b.zip".to_string()],
        )
        .unwrap();

        assert_eq!(
            segments,
            vec![
                StashSegment::Text("头".to_string()),
                StashSegment::File(vec![std::path::PathBuf::from("clip-a.mp4")]),
                StashSegment::Text("中".to_string()),
                StashSegment::File(vec![
                    std::path::PathBuf::from("clip-b.mp4"),
                    std::path::PathBuf::from("a.pdf"),
                ]),
                StashSegment::Text("尾".to_string()),
                StashSegment::Image("first.png".to_string()),
                StashSegment::Text("末".to_string()),
                StashSegment::File(vec![std::path::PathBuf::from("b.zip")]),
            ]
        );
    }

    #[test]
    fn rejects_missing_video_placeholder() {
        let error =
            parse_stash_segments("只有文字", &[], &["clip.mp4".to_string()], &[]).unwrap_err();

        assert!(error.contains("[Video #1]"));
    }

    // ── 文件列表粘贴的剪贴板线格式（Windows 专属编码，随 Windows CI 跑） ──

    #[cfg(target_os = "windows")]
    mod clipboard_payloads {
        use super::super::hdrop_payload;

        #[test]
        fn hdrop_payload_keeps_dropfiles_header_and_double_nul_terminator() {
            let payload = hdrop_payload(&[std::path::PathBuf::from("C:\\a\\b.txt")]);

            let header_size = u32::from_le_bytes(payload[0..4].try_into().unwrap()) as usize;
            assert_eq!(header_size, 20); // DROPFILES = pFiles + POINT + fNC + fWide
            assert_eq!(payload[16], 1); // fWide = 1（宽字符路径）
            // 路径 UTF-16LE + 双 NUL 结尾
            let tail = &payload[header_size..];
            assert_eq!(tail.len(), "C:\\a\\b.txt".encode_utf16().count() * 2 + 4);
            assert_eq!(&tail[tail.len() - 4..], &[0, 0, 0, 0]);
        }

        #[test]
        fn hdrop_payload_joins_multiple_paths_with_single_nul_each() {
            let payload = hdrop_payload(&[
                std::path::PathBuf::from("C:\\a.txt"),
                std::path::PathBuf::from("C:\\b.txt"),
            ]);

            let tail = &payload[20..];
            let single = "C:\\a.txt".encode_utf16().count() * 2 + 2;
            // 每条路径各一个 NUL 结尾，表尾再补一个 NUL
            assert_eq!(tail.len(), single * 2 + 2);
            assert_eq!(&tail[tail.len() - 2..], &[0, 0]);
        }
    }
}

// ── 定时粘贴 payload 解析测试 ───────────────────────────────────
#[cfg(test)]
mod scheduled_payload_tests {
    use super::{parse_scheduled_payload, ScheduledPastePlan, StashSegment};
    use crate::db::{SCHEDULE_KIND_STASH, SCHEDULE_KIND_TEXT};
    use tauri::Manager;

    /// stash 快照按 record_id 读库解析（图文分段与 paste_stash_record
    /// 同构）：占位符 \u{FFFC} 拆出 文本-图片-文本 三段。
    #[test]
    fn stash_payload_resolves_segments_from_db_record() {
        let app = tauri::test::mock_app();
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_records (
                 id TEXT PRIMARY KEY,
                 content TEXT NOT NULL,
                 attachments TEXT NOT NULL DEFAULT '[]'
             );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO clipboard_records (id, content, attachments)
             VALUES ('rec-1', '文字一\u{FFFC}文字二', '[\"img-1.png\"]')",
            [],
        )
        .unwrap();
        app.manage(crate::db::DbState {
            conn: std::sync::Mutex::new(conn),
        });
        let handle = app.handle();

        let plan = parse_scheduled_payload(
            handle,
            SCHEDULE_KIND_STASH,
            r#"{"record_id":"rec-1"}"#,
        )
        .unwrap();
        match plan {
            ScheduledPastePlan::Stash(segments) => {
                assert_eq!(segments.len(), 3);
                assert!(matches!(segments[0], StashSegment::Text(_)));
                assert_eq!(
                    matches!(segments[1], StashSegment::Image(ref path) if path == "img-1.png"),
                    true
                );
                assert!(matches!(segments[2], StashSegment::Text(_)));
            }
            _ => panic!("stash 快照应解析为分段计划"),
        }
    }

    #[test]
    fn stash_payload_errors_when_record_deleted() {
        let app = tauri::test::mock_app();
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_records (
                 id TEXT PRIMARY KEY,
                 content TEXT NOT NULL,
                 attachments TEXT NOT NULL DEFAULT '[]'
             );",
        )
        .unwrap();
        app.manage(crate::db::DbState {
            conn: std::sync::Mutex::new(conn),
        });
        let error = parse_scheduled_payload(
            app.handle(),
            SCHEDULE_KIND_STASH,
            r#"{"record_id":"ghost"}"#,
        )
        .unwrap_err();
        assert!(error.contains("原图文记录已删除"));
    }

    #[test]
    fn text_payload_snapshots_verbatim() {
        let app = tauri::test::mock_app();
        let plan = parse_scheduled_payload(
            app.handle(),
            SCHEDULE_KIND_TEXT,
            r#"{"text":"hello 定时"}"#,
        )
        .unwrap();
        match plan {
            ScheduledPastePlan::Text(text) => assert_eq!(text, "hello 定时"),
            _ => panic!("text 快照应解析为文本计划"),
        }
    }
}
