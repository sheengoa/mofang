// 媒体域：图片 base64、缩略图解码与磁盘缓存、视频封面帧缓存。
// 从 db/mod.rs 机械搬迁；实现与行为不变，共享助手经 super::* 引用。

use super::*;
use crate::offload::blocking_io;
use tauri::{AppHandle, Manager};

#[tauri::command]
pub async fn get_image_base64(app: AppHandle, path: String) -> Result<String, String> {
    blocking_io(move || get_image_base64_blocking(app, path)).await
}

/// get_image_base64 的同步实现：命令壳经 blocking_io 卸载到阻塞线程池后调用（守卫规则 32）。
pub(crate) fn get_image_base64_blocking(app: AppHandle, path: String) -> Result<String, String> {
    let image_path = resolve_storage_path(&app, &path)?;
    // 安全边界：只读应用管理目录内的图片，拒绝越界绝对路径。
    if !is_app_managed_path(&app, &image_path) {
        return Err("图片路径越界".to_string());
    }
    let bytes = std::fs::read(&image_path).map_err(|e| format!("read image file: {}", e))?;

    use base64::Engine;
    Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
}

#[tauri::command]
pub async fn get_image_thumbnail(
    app: AppHandle,
    path: String,
    max_size: u32,
) -> Result<String, String> {
    // 图片解码是重 CPU 操作，必须离开主线程：同步命令在主线程执行，
    // 大图串行解码会直接冻结 UI（切换资源区卡顿的主因之一）。
    tokio::task::spawn_blocking(move || get_image_thumbnail_blocking(app, path, max_size))
        .await
        .map_err(|e| format!("thumbnail task join: {e}"))?
}

pub(crate) fn get_image_thumbnail_blocking(
    app: AppHandle,
    path: String,
    max_size: u32,
) -> Result<String, String> {
    let image_path = resolve_storage_path(&app, &path)?;
    // 安全边界：同 get_image_base64，拒绝应用管理目录之外的绝对路径。
    if !is_app_managed_path(&app, &image_path) {
        return Err("图片路径越界".to_string());
    }
    let base_dir = image_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| get_storage_dir(&app));

    // 应用存储图沿用剪贴板捕获时写在原图旁 thumbs/ 的预生成缩略图；
    // 外部绝对路径（资源库等用户目录）不得写入派生文件——thumbs/ 曾被
    // 资源发现误收录为内容。缓存统一进应用缓存目录，键含路径与修改时间；
    // 元组第二项是 JPEG 传输缓存（见 thumb_bytes_to_jpeg）。
    let (thumb_path, transport_cache) = if Path::new(&path).is_absolute() {
        let metadata = std::fs::metadata(&image_path).map_err(|e| format!("stat image: {e}"))?;
        let modified_secs = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let key = format!(
            "{:016x}-{}-{}",
            fnv1a64(path.as_bytes()),
            metadata.len(),
            modified_secs
        );
        let cache_dir = app
            .path()
            .app_cache_dir()
            .map_err(|e| e.to_string())?
            .join("external-image-thumbs");
        (
            cache_dir.join(format!("{key}.png")),
            Some(cache_dir.join(format!("{key}.jpg"))),
        )
    } else {
        // Try pre-generated thumbnail first (saved during clipboard capture)
        let thumb_dir = image_path.parent().unwrap_or(&base_dir).join("thumbs");
        let filename = image_path.file_name().ok_or("invalid path")?;
        let thumb_path = thumb_dir.join(filename);
        // 传输缓存放应用缓存目录（thumbs/ 在用户库里，只放捕获时生成的文件），
        // 键取原图的「路径哈希 + 大小 + 修改时间」——原图被覆盖即失效。
        let transport = std::fs::metadata(&image_path).ok().and_then(|metadata| {
            let modified_secs = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_secs())?;
            let key = format!(
                "{:016x}-{}-{}",
                fnv1a64(path.as_bytes()),
                metadata.len(),
                modified_secs
            );
            app.path()
                .app_cache_dir()
                .ok()?
                .join("managed-image-thumbs")
                .join(format!("{key}.jpg"))
                .into()
        });
        (thumb_path, transport)
    };

    // 传输缓存（JPEG）命中直接回：解码与重编码都省掉。
    if let Some(jpeg_cache) = &transport_cache {
        if let Ok(bytes) = std::fs::read(jpeg_cache) {
            use base64::Engine;
            return Ok(base64::engine::general_purpose::STANDARD.encode(&bytes));
        }
    }

    let thumb_bytes = if thumb_path.exists() {
        std::fs::read(&thumb_path).map_err(|e| format!("read thumbnail: {}", e))?
    } else {
        // Fallback: generate thumbnail from full image
        let bytes = std::fs::read(&image_path).map_err(|e| format!("read image file: {}", e))?;
        let img = image::load_from_memory(&bytes).map_err(|e| format!("decode image: {}", e))?;
        let (w, h) = (img.width(), img.height());
        let scale = if w > max_size || h > max_size {
            max_size as f32 / w.max(h) as f32
        } else {
            1.0
        };
        let thumb = if scale < 1.0 {
            let new_w = (w as f32 * scale) as u32;
            let new_h = (h as f32 * scale) as u32;
            img.resize(new_w, new_h, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let mut buf = std::io::Cursor::new(Vec::new());
        thumb
            .write_to(&mut buf, image::ImageFormat::Png)
            .map_err(|e| format!("encode thumbnail: {}", e))?;
        let data = buf.into_inner();
        // Save for future use
        if let Some(thumb_dir) = thumb_path.parent() {
            std::fs::create_dir_all(thumb_dir).ok();
        }
        let _ = std::fs::write(&thumb_path, &data);
        data
    };

    // 传输编码统一 JPEG（含 alpha 先合成白底），结果落传输缓存。磁盘上的
    // PNG 缩略图缓存原样保留（capture 预生成 + 外部缓存），只是出 IPC 的
    // 载荷换了编码——列表按 base64 传输，编码即载荷体积。
    let jpeg_bytes = thumb_bytes_to_jpeg(&thumb_bytes)?;
    if let Some(jpeg_cache) = &transport_cache {
        if let Some(cache_dir) = jpeg_cache.parent() {
            std::fs::create_dir_all(cache_dir).ok();
        }
        let _ = std::fs::write(jpeg_cache, &jpeg_bytes);
    }

    use base64::Engine;
    Ok(base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes))
}

/// 缩略图传输编码（2026-12-05）：解码缩略图字节，带 alpha 的像素合成到
/// 白底，统一编码 JPEG q75。实测（ffmpeg 同参数对照）：截图类缩略图
/// PNG→JPEG 小约 3.2 倍，照片类小约 16 倍——列表按 base64 走 IPC，
/// 编码即载荷体积；视觉上 q75 在 200~512px 卡片尺寸无可感差异（与
/// get_video_poster 的 JPEG 先例同口径）。已经是 JPEG 的输入原样返回。
fn thumb_bytes_to_jpeg(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() > 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        return Ok(bytes.to_vec());
    }
    let img = image::load_from_memory(bytes).map_err(|e| format!("decode thumbnail: {e}"))?;
    let rgb = if img.color().has_alpha() {
        let rgba = img.to_rgba8();
        let mut canvas = image::RgbaImage::from_pixel(
            rgba.width(),
            rgba.height(),
            image::Rgba([255, 255, 255, 255]),
        );
        image::imageops::overlay(&mut canvas, &rgba, 0, 0);
        image::DynamicImage::ImageRgba8(canvas).to_rgb8()
    } else {
        img.to_rgb8()
    };
    let mut buf = std::io::Cursor::new(Vec::new());
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 75);
    use image::ImageEncoder as _;
    encoder
        .write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| format!("encode thumbnail: {e}"))?;
    Ok(buf.into_inner())
}

pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod thumbnail_transport_tests {
    use super::*;

    fn encode_png(img: &image::DynamicImage) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    fn decode_jpeg(bytes: &[u8]) -> image::DynamicImage {
        image::load_from_memory(bytes).unwrap()
    }

    #[test]
    fn opaque_png_becomes_smaller_jpeg() {
        // 不透明图（RGB 无 alpha）：输出必须是 JPEG 魔数，且比无损 PNG 小
        // ——JPEG q75 在截图/照片两类内容上都稳定小于 PNG（3~16 倍）。
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(200, 120, |x, y| {
            image::Rgb([
                (x * 7 % 255) as u8,
                (y * 13 % 255) as u8,
                ((x + y) % 255) as u8,
            ])
        }));
        let png = encode_png(&img);
        let jpeg = thumb_bytes_to_jpeg(&png).unwrap();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]), "输出应为 JPEG 魔数");
        assert!(
            jpeg.len() < png.len(),
            "JPEG 应小于 PNG（png={} jpeg={}）",
            png.len(),
            jpeg.len()
        );
        // 解码回来尺寸一致（编码不改变几何）。
        let decoded = decode_jpeg(&jpeg);
        assert_eq!((decoded.width(), decoded.height()), (200, 120));
    }

    #[test]
    fn alpha_pixels_are_flattened_onto_white() {
        // 半透明红块落在透明底上：合成后不透明红像素保持红，原透明像素
        // 必须是白色（JPEG 无 alpha，透明信息以白底承载——文件管理器同款）。
        // 色块取 16×16：4×4 的孤立像素会被 JPEG 色度子采样涂抹到断不出色相。
        let mut rgba = image::RgbaImage::new(32, 32);
        for pixel in rgba.pixels_mut() {
            *pixel = image::Rgba([0, 0, 0, 0]);
        }
        for y in 8..24 {
            for x in 8..24 {
                rgba.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            }
        }
        let jpeg =
            thumb_bytes_to_jpeg(&encode_png(&image::DynamicImage::ImageRgba8(rgba))).unwrap();
        let decoded = decode_jpeg(&jpeg).to_rgb8();
        // (2,2) 原透明 → 白底；JPEG 有损，允许小幅波动。
        let bg = decoded.get_pixel(2, 2);
        assert!(
            bg[0] > 235 && bg[1] > 235 && bg[2] > 235,
            "透明底应合成到白底，实际 {bg:?}"
        );
        let red = decoded.get_pixel(16, 16);
        assert!(
            red[0] > 200 && red[1] < 80 && red[2] < 80,
            "不透明红像素应保持红，实际 {red:?}"
        );
    }

    #[test]
    fn jpeg_input_passes_through_untouched() {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::new(8, 8));
        let png = encode_png(&img);
        let first = thumb_bytes_to_jpeg(&png).unwrap();
        let second = thumb_bytes_to_jpeg(&first).unwrap();
        assert_eq!(first, second, "JPEG 输入必须原样透传（不二次压缩）");
    }
}

/// 视频海报缓存路径：与图片缩略图同策略（路径哈希 + 大小 + 修改时间），
/// 集中存放在应用缓存目录，永不写入用户库。
pub(crate) fn video_poster_cache_path(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    let metadata = std::fs::metadata(path).map_err(|e| format!("stat video: {e}"))?;
    let modified_secs = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let key = format!(
        "{:016x}-{}-{}",
        fnv1a64(path.as_bytes()),
        metadata.len(),
        modified_secs
    );
    Ok(app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("video-posters")
        .join(format!("{key}.jpg")))
}

/// 读取已持久化的视频海报（base64 JPEG）。未生成返回空串，调用方回退
/// 现场抽帧流程。
#[tauri::command]
pub async fn load_resource_video_poster(app: AppHandle, path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let cache_path = video_poster_cache_path(&app, &path)?;
        if !cache_path.exists() {
            return Ok(String::new());
        }
        let bytes = std::fs::read(cache_path).map_err(|e| format!("read poster: {e}"))?;
        use base64::Engine;
        Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
    })
    .await
    .map_err(|e| format!("poster task join: {e}"))?
}

/// 持久化前端抽帧得到的海报（data:image/jpeg;base64,...）。此后列表展示
/// 该视频只加载这张图，不再挂 <video> 加载元数据与寻帧。
#[tauri::command]
pub async fn save_resource_video_poster(
    app: AppHandle,
    path: String,
    data_url: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let base64_part = data_url
            .strip_prefix("data:image/jpeg;base64,")
            .ok_or("poster dataUrl 格式不符")?;
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(base64_part)
            .map_err(|e| format!("decode poster: {e}"))?;
        let cache_path = video_poster_cache_path(&app, &path)?;
        if let Some(dir) = cache_path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        std::fs::write(cache_path, &bytes).map_err(|e| format!("write poster: {e}"))?;
        Ok(())
    })
    .await
    .map_err(|e| format!("poster task join: {e}"))?
}

// 缓存条目超限后按修改时间裁剪最旧的一批，防止缩略图目录无限增长。
// PNG 是生成缓存、JPEG 是传输缓存（2026-12-05），两种都在管辖范围内。
pub(crate) fn trim_resource_thumbnail_cache(cache_dir: &Path) {
    const MAX_ENTRIES: usize = 1000;
    const TRIM_TO: usize = 800;
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|ext| ext == "png" || ext == "jpg")
        })
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    if files.len() <= MAX_ENTRIES {
        return;
    }
    files.sort_by_key(|(modified, _)| *modified);
    let excess = files.len() - TRIM_TO;
    for (_, path) in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

/// 为任意本地图片文件生成缩略图（base64 JPEG，2026-12-05 起传输编码统一；
/// 透明像素合成白底）。与 `get_image_thumbnail` 不同，本命令面向资源库里
/// 用户自选路径的图片文件：缓存集中存放在应用缓存目录，key 由"路径哈希 +
/// 文件大小 + 修改时间"组成，文件被覆盖后自动失效。解码失败（svg/heic 等
/// 格式）交由前端回退原图。解码经 spawn_blocking 在线程池执行，不阻塞主
/// 线程（大库切换流畅的前提）。
#[tauri::command]
pub async fn get_resource_file_thumbnail(
    app: AppHandle,
    path: String,
    max_size: u32,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || get_resource_file_thumbnail_blocking(app, path, max_size))
        .await
        .map_err(|e| format!("thumbnail task join: {e}"))?
}

pub(crate) fn get_resource_file_thumbnail_blocking(
    app: AppHandle,
    path: String,
    max_size: u32,
) -> Result<String, String> {
    // 统一路径解析：绝对路径原样（资源库/外部文件），存储相对路径按存储目录
    // 展开（剪切板图片记录的 content 即此形态）。
    let image_path = resolve_storage_path(&app, &path)?;
    let metadata = std::fs::metadata(&image_path).map_err(|e| format!("stat image: {e}"))?;
    let modified_secs = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let key = format!(
        "{:016x}-{}-{}",
        fnv1a64(path.as_bytes()),
        metadata.len(),
        modified_secs
    );

    let cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("resource-thumbs");
    let cache_path = cache_dir.join(format!("{key}.png"));
    let jpeg_cache = cache_dir.join(format!("{key}.jpg"));

    // 传输缓存（JPEG）命中直接回。
    if let Ok(bytes) = std::fs::read(&jpeg_cache) {
        use base64::Engine;
        return Ok(base64::engine::general_purpose::STANDARD.encode(&bytes));
    }

    let thumb_bytes = if let Ok(bytes) = std::fs::read(&cache_path) {
        bytes
    } else {
        let bytes = std::fs::read(&image_path).map_err(|e| format!("read image file: {e}"))?;
        let img = image::load_from_memory(&bytes).map_err(|e| format!("decode image: {e}"))?;
        let (w, h) = (img.width(), img.height());
        let thumb = if w > max_size || h > max_size {
            let scale = max_size as f32 / w.max(h) as f32;
            img.resize(
                (w as f32 * scale) as u32,
                (h as f32 * scale) as u32,
                image::imageops::FilterType::Triangle,
            )
        } else {
            img
        };
        let mut buf = std::io::Cursor::new(Vec::new());
        thumb
            .write_to(&mut buf, image::ImageFormat::Png)
            .map_err(|e| format!("encode thumbnail: {e}"))?;
        let data = buf.into_inner();
        std::fs::create_dir_all(&cache_dir).ok();
        let _ = std::fs::write(&cache_path, &data);
        trim_resource_thumbnail_cache(&cache_dir);
        data
    };

    let jpeg_bytes = thumb_bytes_to_jpeg(&thumb_bytes)?;
    let _ = std::fs::write(&jpeg_cache, &jpeg_bytes);

    use base64::Engine;
    Ok(base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes))
}
