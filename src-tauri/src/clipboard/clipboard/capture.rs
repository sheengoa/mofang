// 采集域 · 判重缓存与监听启动：LAST_* 剪贴板已见状态（文本/图像哈希/
// 文件键，自家粘贴后同步以免重复入库）、启动种子与采集线程（panic 自愈
/// 重建）、Windows 剪贴板序列号免读判定。
// 自单文件 clipboard.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与
// 行为不变，共享助手经 use super::* 继承 clipboard::clipboard 模块头。
use super::*;

/// Cached clipboard state, updated by the monitor and by paste functions.
pub static LAST_CLIPBOARD_TEXT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub static LAST_CLIPBOARD_IMAGE_HASH: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
pub static LAST_CLIPBOARD_FILES_KEY: std::sync::Mutex<String> =
    std::sync::Mutex::new(String::new());

/// Capture the current clipboard image hash (if any) so we don't
/// re-record an existing image on startup or after our own paste.
pub(crate) fn capture_current_image_hash() -> u64 {
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        if let Ok(image) = clipboard.get_image() {
            let rgba = &image.bytes;
            if !rgba.is_empty() && image.width > 0 && image.height > 0 {
                return rgba
                    .iter()
                    .step_by(64)
                    .fold(0u64, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as u64));
            }
        }
    }
    0
}

pub fn sync_monitor_text(text: &str) {
    *LAST_CLIPBOARD_TEXT.lock().expect("剪贴板判重缓存锁中毒") = text.trim().to_string();
}

pub fn sync_monitor_image(rgba: &[u8]) {
    let hash = rgba.iter().step_by(64).fold(0u64, |acc, &byte| {
        acc.wrapping_mul(31).wrapping_add(byte as u64)
    });
    *LAST_CLIPBOARD_IMAGE_HASH.lock().expect("剪贴板判重缓存锁中毒") = hash;
}

pub fn sync_monitor_cache(handle: &AppHandle) {
    // Text
    if let Ok(text) = handle.clipboard().read_text() {
        *LAST_CLIPBOARD_TEXT.lock().expect("剪贴板判重缓存锁中毒") = text.trim().to_string();
    }
    // Image
    let hash = capture_current_image_hash();
    if hash != 0 {
        *LAST_CLIPBOARD_IMAGE_HASH.lock().expect("剪贴板判重缓存锁中毒") = hash;
    }
    // File lists — prevent re-recording our own file paste.
    // paste_file 与 Windows 资源管理器复制文件都写文件格式（CF_HDROP /
    // uri-list），Windows 上读不到对应文本，因此优先从文件格式生成 key。
    match clipboard_file_list() {
        Some(files) => {
            *LAST_CLIPBOARD_FILES_KEY.lock().expect("剪贴板判重缓存锁中毒") = files.join("|");
        }
        None => {
            if let Ok(text) = handle.clipboard().read_text() {
                let text = text.trim().to_string();
                if text.contains("file://") {
                    *LAST_CLIPBOARD_FILES_KEY.lock().expect("剪贴板判重缓存锁中毒") = text
                        .lines()
                        .filter_map(|l| parse_file_uri(l.trim()))
                        .collect::<Vec<_>>()
                        .join("|");
                }
            }
        }
    }
}

pub fn start_monitor(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.clone();

    {
        let initial_text = handle
            .clipboard()
            .read_text()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        *LAST_CLIPBOARD_TEXT.lock().expect("剪贴板判重缓存锁中毒") = initial_text;
    }

    {
        // 优先从文件格式生成 key（Windows 复制文件时没有文本格式），
        // 没有文件格式时回退 file:// 文本启发式。
        let key = clipboard_file_list()
            .map(|files| files.join("|"))
            .unwrap_or_else(|| {
                handle
                    .clipboard()
                    .read_text()
                    .map(|text| {
                        text.lines()
                            .filter_map(|l| parse_file_uri(l.trim()))
                            .collect::<Vec<_>>()
                            .join("|")
                    })
                    .unwrap_or_default()
            });
        *LAST_CLIPBOARD_FILES_KEY.lock().expect("剪贴板判重缓存锁中毒") = key;
    }

    // Seed image hash so a hot restart doesn't re-record the
    // image that was already in the clipboard.
    {
        let hash = capture_current_image_hash();
        *LAST_CLIPBOARD_IMAGE_HASH.lock().expect("剪贴板判重缓存锁中毒") = hash;
    }

    // Windows：启动剪贴板更新事件监听，采集循环由定时轮询升级为事件
    // 即时唤醒 + 定时兜底（监听失败时自动退化为纯轮询，功能不中断）。
    #[cfg(target_os = "windows")]
    crate::clipboard::clipboard_wake::start_windows_listener();

    std::thread::spawn(move || {
        // 采集线程是剪切板功能的生命线：单轮 panic（剪贴板平台层、图片
        // 编解码等）不允许静默终止采集。与 win_hook 分发线程的做法对齐：
        // 捕获后记录日志并整体重建循环；重建会重走 1.6 秒启动静默窗，
        // LAST_* 判重缓存为全局状态，不会造成重复入库。
        loop {
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    poll_clipboard_forever(handle.clone());
                }));
            match outcome {
                Ok(()) => break,
                Err(_) => {
                    log::error!("剪切板采集线程发生 panic，2 秒后重建采集循环");
                    std::thread::sleep(std::time::Duration::from_secs(2));
                }
            }
        }
    });

    Ok(())
}

/// 剪切板采集主循环：每 800ms 轮询剪贴板并判重入库。由 `start_monitor`
/// 的兜底循环调用，单次 panic 时整体重建（见其内注释）。
/// 本轮是否需要重新读取剪贴板图片。Windows 用剪贴板序列号精确判断：
/// 任何进程修改剪贴板内容都会使其自增，一次无锁调用即可确认「没变过」；
/// 其他平台退化为每轮都读（行为不变）。
#[cfg(not(target_os = "windows"))]
pub(crate) fn should_check_clipboard_image(_last_seen: &mut u32) -> bool {
    true
}

#[cfg(target_os = "windows")]
pub(crate) fn should_check_clipboard_image(last_seen: &mut u32) -> bool {
    // 序列号 0 表示会话内剪贴板从未被使用，保守起见照常读取。
    let sequence = unsafe {
        windows::Win32::System::DataExchange::GetClipboardSequenceNumber()
    };
    if sequence != 0 && sequence == *last_seen {
        return false;
    }
    *last_seen = sequence;
    true
}
