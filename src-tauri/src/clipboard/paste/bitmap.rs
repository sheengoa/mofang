// 粘贴域 · 位图缓存与写入（bitmap）：解码结果按路径 LRU 缓存（容量/字节双上限）、
// 任意常见格式解码为 RGBA、写位图剪切板；paste_image / paste_image_file
// 命令（图像粘贴恒走 Ctrl+V，解码与失焦并行）。
// 自单文件 paste.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 clipboard::paste 模块头。
use super::*;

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

fn get_image_cache() -> &'static Mutex<ImageCache> {
    IMAGE_CACHE.get_or_init(|| {
        Mutex::new(ImageCache {
            map: HashMap::new(),
            order: Vec::new(),
            total_bytes: 0,
        })
    })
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
