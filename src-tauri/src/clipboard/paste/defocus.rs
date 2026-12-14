// 粘贴域 · 失焦与注入协调：隐藏本应用窗口把焦点交还目标、Windows 焦点
// 轮询 / Linux 固定沉降、残留物理修饰键的等待与合成释放；用户触发与
// 定时粘贴共用的 settle_before_injection。
// 自单文件 paste.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 clipboard::paste 模块头。
use super::*;

/// 窗口隐藏后的合成器沉降时间：等待焦点切回先前激活的窗口。
/// 200 ms 在 GNOME/Wayland 与 X11 上均已实测足够。
/// Windows 走焦点轮询，不需要固定沉降值。
#[cfg(not(target_os = "windows"))]
pub(crate) const DEFOCUS_SETTLE_MS: u64 = 200;

/// Windows 上轮询等待"焦点已离开本进程"的上限：目标窗口通常在隐藏后
/// 10-40ms 内成为前台，轮询命中即刻注入，避免盲等 Linux 沉降时间。
#[cfg(target_os = "windows")]
pub(crate) const DEFOCUS_POLL_TIMEOUT_MS: u64 = 150;
/// 等待用户松开残留修饰键（如 Shift+单击后的 Shift）的上限。
#[cfg(target_os = "windows")]
const STRAY_MODIFIER_WAIT_MS: u64 = 400;

/// Windows: 轮询 GetForegroundWindow，直到前台进程不再是本进程
/// （粘贴目标已接管焦点）或超时。粘贴目标为本应用自家窗口时，
/// 前台始终是本进程，行为退化为等待上限——仍优于原固定 200ms。
#[cfg(target_os = "windows")]
pub(crate) fn wait_paste_target_ready(timeout_ms: u64) {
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
pub(crate) fn defocus_windows(app: &AppHandle) -> Result<bool, String> {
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

pub(crate) fn paste_with_defocus(app: &AppHandle, shortcut: PasteShortcut) -> Result<(), String> {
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
pub(crate) fn settle_before_injection(shortcut: PasteShortcut, paste_into_own_window: bool) {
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
