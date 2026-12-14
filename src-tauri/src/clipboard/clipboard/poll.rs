// 采集域 · 轮询主循环：事件唤醒 + 800ms 兜底，图像（序列号免读、哈希
// 判重、落盘与缩略图）→ 文件列表（键判重、图片导入降级文件记录）→
// 文本（判重、分类入库）三路采集；排除与暂停贯穿全程。
// 自单文件 clipboard.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与
// 行为不变，共享助手经 use super::* 继承 clipboard::clipboard 模块头。
use super::*;

/// 剪切板采集主循环：每 800ms 轮询剪贴板并判重入库。由 `start_monitor`
/// 的兜底循环调用，单次 panic 时整体重建（重建逻辑见 start_monitor 的采集线程注释）。
pub(crate) fn poll_clipboard_forever(handle: AppHandle) {
    let mut last_image_seq: u32 = 0;
    // 启动静默窗按真实时间计（1.6 秒）：事件唤醒会让迭代瞬间走完，
    // 旧的「前 2 次迭代」计数制静默窗在事件驱动下会失去保护
    let started = std::time::Instant::now();
    loop {
        // Windows：WM_CLIPBOARDUPDATE 事件即时唤醒（复制后立即入库），
        // 800ms 兜底轮询防监听异常时失聪；其他平台纯定时轮询。
        crate::clipboard::clipboard_wake::wait_for_wake_or_timeout(800);

        // Skip first 1.6s to avoid recording startup clipboard state
        if started.elapsed() < std::time::Duration::from_millis(1600) {
            sync_monitor_cache(&handle);
            continue;
        }

        if crate::clipboard::paste::PASTING.load(std::sync::atomic::Ordering::SeqCst) {
            continue;
        }

        // 暂停采集：只等待不读取，缓存保持暂停前的状态，恢复后首条变化
        // 内容照常入库（暂停期间复制的历史不补录）。
        if is_capture_paused(&handle) {
            continue;
        }

        // 排除规则：本迭代如有新内容待入库，命中前台来源则不入库（判重
        // 缓存照常更新——被排除的内容视为已见，规则解除后不回溯补录）。
        let capture_excluded = is_capture_excluded(&handle);

        // Linux: poll-based detection via content comparison every cycle
        let mut image_recorded = false;

        let mut image_data: Option<(Vec<u8>, u32, u32)> = None;

        // Image detection via arboard — only record when the image actually
        // changes. Windows 先经序列号判断剪贴板是否变过：图片驻留不变期间
        // 跳过全量 RGBA 拷贝与哈希（4K 截图 ≈33MB/轮），检出延迟不变。
        if should_check_clipboard_image(&mut last_image_seq) {
            if let Ok(mut clipboard) = arboard::Clipboard::new() {
                if let Ok(image) = clipboard.get_image() {
                    let rgba = &image.bytes;
                    if !rgba.is_empty() && image.width > 0 && image.height > 0 {
                        let hash = rgba
                            .iter()
                            .step_by(64)
                            .fold(0u64, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as u64));
                        let mut cached_hash = LAST_CLIPBOARD_IMAGE_HASH.lock().expect("剪贴板判重缓存锁中毒");
                        if hash != *cached_hash {
                            *cached_hash = hash;
                            image_data =
                                Some((rgba.to_vec(), image.width as u32, image.height as u32));
                        }
                        // If hash matches: image hasn't changed → skip (no re-insertion)
                    }
                }
            }
        }

        if let Some((rgba_vec, img_w, img_h)) = image_data.take() {
            if capture_excluded {
                // 来源被排除：不落盘不入库，视为已见（哈希缓存已更新）。
                continue;
            }
            let content_hash: u64 = rgba_vec
                .iter()
                .fold(0u64, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as u64));
            let content_hash_str = format!("{:016x}", content_hash);
            let filename = format!("{}.png", content_hash_str);
            let relative = format!("images/{}", filename);

            let mut png_bytes: Vec<u8> = Vec::new();
            {
                let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
                use image::ImageEncoder;
                let _ = encoder.write_image(
                    &rgba_vec,
                    img_w,
                    img_h,
                    image::ExtendedColorType::Rgba8,
                );
            }

            if !png_bytes.is_empty() {
                let mut dir = crate::db::get_storage_dir(&handle);
                dir.push("images");
                std::fs::create_dir_all(&dir).ok();

                let filepath = dir.join(&filename);

                if !filepath.exists() {
                    if let Ok(mut f) = std::fs::File::create(&filepath) {
                        let _ = f.write_all(&png_bytes);
                    }
                }

                log::info!(
                    "clipboard: recorded image {}x{} hash={}",
                    img_w,
                    img_h,
                    content_hash_str
                );

                // Generate thumbnail if missing —— 直接从内存中的 RGBA 缓冲
                // 缩放生成，不再把刚编码的 PNG 整图解码一遍（4K 图一次解码
                // 数百毫秒，发生在采集关键路径上）。
                let mut thumb_dir = dir.clone();
                thumb_dir.push("thumbs");
                std::fs::create_dir_all(&thumb_dir).ok();
                let thumb_path = thumb_dir.join(&filename);
                if !thumb_path.exists() {
                    let max_thumb: u32 = 200;
                    let scale = if img_w > max_thumb || img_h > max_thumb {
                        max_thumb as f32 / img_w.max(img_h) as f32
                    } else {
                        1.0
                    };
                    if scale < 1.0 {
                        let (tw, th) = (
                            (img_w as f32 * scale) as u32,
                            (img_h as f32 * scale) as u32,
                        );
                        if let Some(rgba_img) =
                            image::RgbaImage::from_raw(img_w, img_h, rgba_vec.clone())
                        {
                            let thumb = image::DynamicImage::ImageRgba8(rgba_img).resize(
                                tw,
                                th,
                                image::imageops::FilterType::Triangle,
                            );
                            let mut thumb_buf = std::io::Cursor::new(Vec::new());
                            if thumb
                                .write_to(&mut thumb_buf, image::ImageFormat::Png)
                                .is_ok()
                            {
                                if let Ok(mut tf) = std::fs::File::create(&thumb_path) {
                                    let _ = tf.write_all(&thumb_buf.into_inner());
                                }
                            }
                        }
                    } else {
                        // 原图不超阈值：缩略图与原图同尺寸，直接复制原图。
                        let _ = std::fs::copy(&filepath, &thumb_path);
                    }
                }

                crate::clipboard::paste::cache_image(relative.clone(), rgba_vec, img_w, img_h);
            }

            insert_and_emit(&handle, "image", &relative);
            image_recorded = true;
        }

        if image_recorded {
            if let Ok(text) = handle.clipboard().read_text() {
                *LAST_CLIPBOARD_TEXT.lock().expect("剪贴板判重缓存锁中毒") = text.trim().to_string();
            }
        } else {
            // 优先读剪贴板文件格式：Windows 资源管理器复制文件只放
            // CF_HDROP 不放文本，仅靠文本启发式会漏掉这类文件记录。
            let mut files = clipboard_file_list().unwrap_or_default();

            if files.is_empty() {
                if let Ok(text) = handle.clipboard().read_text() {
                    let text = text.trim().to_string();
                    files = clipboard_text_files(&text);

                    if !files.is_empty() {
                        *LAST_CLIPBOARD_TEXT.lock().expect("剪贴板判重缓存锁中毒") = text;
                    }
                }
            }

            if !files.is_empty() {
                let key = files.join("|");
                {
                    let mut cached = LAST_CLIPBOARD_FILES_KEY.lock().expect("剪贴板判重缓存锁中毒");
                    if key == *cached {
                        // File list unchanged — skip to avoid re-inserting
                        // the same images/files on every poll cycle.
                        continue;
                    }
                    *cached = key.clone();
                }

                for file_path in files {
                    if file_path.trim().is_empty() {
                        continue;
                    }
                    let is_image =
                        crate::media::media_kind::is_previewable_image_file(std::path::Path::new(&file_path))
                            || crate::media::media_kind::is_importable_image_file(std::path::Path::new(&file_path));
                    if capture_excluded {
                        // 来源被排除：文件列表视为已见（键缓存已更新），不入库。
                        break;
                    }
                    if is_image && import_image_file(&handle, &file_path) {
                        continue;
                    }
                    // 图片导入失败（如 jpg/png 超过预览导入大小上限、解码失败）
                    // 时降级为文件记录，保证复制的内容可见、可粘贴，而不是
                    // 静默丢失。
                    insert_and_emit(&handle, "file", &file_path);
                }
            } else if let Ok(text) = handle.clipboard().read_text() {
                let text = text.trim().to_string();
                if !text.is_empty() && text != *LAST_CLIPBOARD_TEXT.lock().expect("剪贴板判重缓存锁中毒") {
                    *LAST_CLIPBOARD_TEXT.lock().expect("剪贴板判重缓存锁中毒") = text.clone();
                    if capture_excluded {
                        // 来源被排除：文本视为已见（缓存已更新），不入库。
                        continue;
                    }
                    let record_type = classify_text_record(&text);
                    insert_and_emit(&handle, record_type, &text);
                }
            }
        }
    }
}
