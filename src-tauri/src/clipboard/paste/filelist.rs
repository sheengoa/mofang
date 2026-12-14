// 粘贴域 · 文件列表剪切板：CF_HDROP 线格式（DROPFILES 头 + 双 NUL UTF-16
// 路径表）、标准 Win32 剪贴板写入会话、Linux text/uri-list 通道；含
// Windows 线格式的编码测试。
// 自单文件 paste.rs 按主题拆出（2026-12-14，守卫规则 31）；本文件不依赖
// 域内共享导入（路径、格式与 Win32 调用全部自包含）。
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

#[cfg(test)]
mod tests {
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
