// 采集域 · 来源判定：采集暂停开关、排除规则（前台标题/进程名子串匹配）、
// 前台来源识别（Windows Win32 / Linux X11 / Wayland 无来源）；测试随代码走。
// 自单文件 clipboard.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与
// 行为不变，共享助手经 use super::* 继承 clipboard::clipboard 模块头。
use super::*;

/// 采集暂停开关（设置 `clipboard_paused`）：开启后采集循环只等待不读取，
/// 用户复制的内容完全不进应用。托盘与设置页均可切换。
pub(crate) fn is_capture_paused<R: Runtime>(app: &AppHandle<R>) -> bool {
    crate::db::get_setting_sync(app, "clipboard_paused").as_deref() == Some("1")
}

/// 排除规则（设置 `clipboard_exclusions`，每行一条，大小写不敏感子串）：
/// 命中当前前台来源（窗口标题或进程名）的复制不入库。Windows 与 Linux
/// X11 能拿到来源；Wayland 系统安全设计不暴露他窗信息，规则不生效。
pub(crate) fn is_capture_excluded<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(raw) = crate::db::get_setting_sync(app, "clipboard_exclusions") else {
        return false;
    };
    let patterns: Vec<String> = raw
        .lines()
        .map(|line| line.trim().to_lowercase())
        .filter(|line| !line.is_empty())
        .collect();
    if patterns.is_empty() {
        return false;
    }
    let Some((title, process)) = foreground_source() else {
        return false;
    };
    let title = title.to_lowercase();
    let process = process.to_lowercase();
    patterns
        .iter()
        .any(|p| title.contains(p.as_str()) || process.contains(p.as_str()))
}

/// 当前前台窗口的（标题, 进程名）。采集在复制发生的瞬间被事件唤醒，
/// 前台窗口通常就是执行复制的应用；800ms 兜底轮询期间用户切换应用时
/// 可能误归属，属可接受的启发式。
#[cfg(target_os = "windows")]
pub(crate) fn foreground_source() -> Option<(String, String)> {
    use std::os::windows::ffi::OsStringExt;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        // HWND 是纯新类型（pub isize，无任何方法），判空直接比内值；
        // HANDLE 才有 is_invalid()——两者不可混用（Windows CI 实测）。
        if hwnd.0 == 0 {
            return None;
        }

        // 标题：先取长度再读缓冲（0 长度合法，视为空标题）。
        let title_len = GetWindowTextLengthW(hwnd);
        let mut title_buf = vec![0u16; title_len.max(0) as usize + 1];
        let copied = GetWindowTextW(hwnd, &mut title_buf);
        let title = String::from_utf16_lossy(&title_buf[..copied.max(0) as usize]);

        // 进程名：pid -> OpenProcess -> QueryFullProcessImageNameW。
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return Some((title, String::new()));
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().and_then(
            |handle| {
                let mut size: u32 = 1024;
                let mut buf = vec![0u16; size as usize];
                let ok =
                    QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size)
                        .is_ok();
                let _ = CloseHandle(handle);
                if ok {
                    buf.truncate(size as usize);
                    std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf))
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                } else {
                    None
                }
            },
        );

        Some((title, process.unwrap_or_default()))
    }
}

/// Linux/X11 来源识别：焦点顶层窗口的（_NET_WM_NAME/WM_NAME 标题,
/// _NET_WM_PID 对应的进程名）。Wayland 会话出于安全设计拿不到其他
/// 应用的前台信息，直接视为无来源；X11 下与 Windows 同语义参与排除
/// 规则匹配。
#[cfg(target_os = "linux")]
pub(crate) fn foreground_source() -> Option<(String, String)> {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_long, c_ulong, c_void};

    // Wayland 会话：不借助 XWayland 的残缺视野做来源判断。
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return None;
    }

    #[link(name = "X11")]
    extern "C" {
        fn XOpenDisplay(name: *const c_char) -> *mut c_void;
        fn XCloseDisplay(display: *mut c_void);
        fn XInternAtom(display: *mut c_void, name: *const c_char, only_if_exists: c_int) -> c_ulong;
        fn XGetWindowProperty(
            display: *mut c_void,
            w: c_ulong,
            prop: c_ulong,
            long_offset: c_long,
            long_length: c_long,
            delete: c_int,
            req_type: c_ulong,
            actual_type_return: *mut c_ulong,
            actual_format_return: *mut c_int,
            nitems_return: *mut c_ulong,
            bytes_after_return: *mut c_ulong,
            prop_return: *mut *mut c_char,
        ) -> c_int;
        fn XFetchName(display: *mut c_void, w: c_ulong, name_return: *mut *mut c_char) -> c_int;
        fn XFree(data: *mut c_void) -> c_int;
    }

    unsafe {
        let display = XOpenDisplay(std::ptr::null());
        if display.is_null() {
            return None;
        }
        // 焦点顶层窗口复用径向窗口的同款上溯查询（XGetInputFocus → 根窗口直接子级）。
        let window = crate::windows::radial_window::x11_focus_toplevel_xid();
        if window == 0 {
            XCloseDisplay(display);
            return None;
        }
        let window = window as c_ulong;

        // 标题：_NET_WM_NAME（UTF-8）优先，缺失回退 WM_NAME（XFetchName）。
        let intern = |name: &str| CString::new(name).map(|c| XInternAtom(display, c.as_ptr(), 0)).unwrap_or(0);
        // 返回原始字节：文本属性（UTF-8）与整数属性（CARDINAL32）由调用方
        // 各自转换——曾把 _NET_WM_PID 按文本读导致进程名恒为空。
        let read_property = |atom: c_ulong| -> Option<Vec<u8>> {
            if atom == 0 {
                return None;
            }
            let mut actual_type: c_ulong = 0;
            let mut actual_format: c_int = 0;
            let mut nitems: c_ulong = 0;
            let mut bytes_after: c_ulong = 0;
            let mut data: *mut c_char = std::ptr::null_mut();
            let ok = XGetWindowProperty(
                display,
                window,
                atom,
                0,
                8192,
                0,
                0, // AnyPropertyType
                &mut actual_type,
                &mut actual_format,
                &mut nitems,
                &mut bytes_after,
                &mut data,
            );
            if ok != 0 || data.is_null() || nitems == 0 {
                if !data.is_null() {
                    XFree(data as *mut c_void);
                }
                return None;
            }
            let bytes = std::slice::from_raw_parts(data as *const u8, nitems as usize).to_vec();
            XFree(data as *mut c_void);
            Some(bytes)
        };
        let property_text = |bytes: Option<Vec<u8>>| -> Option<String> {
            bytes.map(|bytes| String::from_utf8_lossy(&bytes).trim_end_matches('\0').to_string())
        };

        let net_wm_name = intern("_NET_WM_NAME");
        let title = property_text(read_property(net_wm_name)).or_else(|| {
            let mut name: *mut c_char = std::ptr::null_mut();
            if XFetchName(display, window, &mut name) != 0 && !name.is_null() {
                let value = std::ffi::CStr::from_ptr(name).to_string_lossy().into_owned();
                XFree(name as *mut c_void);
                Some(value)
            } else {
                None
            }
        }).unwrap_or_default();

        // 进程名：_NET_WM_PID（CARDINAL32 整数属性，按 4 字节本机序解析，
        // 不能按文本读）→ /proc/<pid>/comm；缺失时回退 WM_CLASS 实例名
        // （NUL 分隔的双字符串取首段，惯例上与可执行名一致）。
        let net_wm_pid = intern("_NET_WM_PID");
        let net_wm_class = intern("WM_CLASS");
        let process = read_property(net_wm_pid)
            .filter(|bytes| bytes.len() >= 4)
            .map(|bytes| u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
            .map(|comm| comm.trim().to_string())
            .filter(|comm| !comm.is_empty())
            .or_else(|| {
                read_property(net_wm_class).map(|class| {
                    String::from_utf8_lossy(&class)
                        .split('\0')
                        .next()
                        .unwrap_or_default()
                        .to_string()
                })
            })
            .unwrap_or_default();

        XCloseDisplay(display);
        Some((title, process))
    }
}

/// 其余平台（项目当前仅发 Windows/Linux）：无来源识别。
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub(crate) fn foreground_source() -> Option<(String, String)> {
    None
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_foreground_source_degrades_gracefully() {
        use super::foreground_source;

        // Wayland 会话变量强制 None（安全模型不暴露他窗信息），且必须
        // 在移除变量后恢复原判定路径。X11 可用时返回 Some（标题/进程
        // 允许为空串），无显示会话时返回 None——两条路径都不允许 panic。
        let wayland_display = std::env::var_os("WAYLAND_DISPLAY");
        std::env::set_var("WAYLAND_DISPLAY", "smoke-test");
        assert!(foreground_source().is_none());
        match wayland_display {
            Some(value) => std::env::set_var("WAYLAND_DISPLAY", value),
            None => std::env::remove_var("WAYLAND_DISPLAY"),
        }
        let _ = foreground_source();
    }
}
