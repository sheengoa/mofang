// 粘贴域 · 击键注入后端与环境探测：Ctrl+V / Ctrl+Shift+V 的跨平台注入
// （Windows enigo/SendInput；Linux Wayland ydotool → wtype → enigo、
// X11 enigo → xdotool）、粘贴后端状态（设置页）与启动诊断、桌面通知。
// 自单文件 paste.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 clipboard::paste 模块头。
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PasteShortcut {
    CtrlV,
    CtrlShiftV,
}

// ── Environment detection ───────────────────────────────────────

/// Whether we are running under a Wayland compositor.
pub(crate) fn is_wayland() -> bool {
    std::env::var("WAYLAND_DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

/// Whether we are running under X11.
pub(crate) fn is_x11() -> bool {
    std::env::var("DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

/// Try to locate an executable in PATH.
#[cfg(target_os = "linux")]
pub(crate) fn which(cmd: &str) -> Option<String> {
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
pub(crate) fn which(_cmd: &str) -> Option<String> {
    None
}

/// Check whether ydotool daemon is reachable (ydotool needs ydotoold running).
pub(crate) fn ydotool_available() -> bool {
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
pub(crate) fn inject_paste_with_shortcut(shortcut: PasteShortcut) {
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
