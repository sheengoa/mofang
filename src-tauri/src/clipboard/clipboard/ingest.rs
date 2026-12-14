// 采集域 · 入库与广播：当前剪贴板图像转 base64 命令、事件载荷的文本
// 截断、剪贴板文件列表读取（CF_HDROP / uri-list，行尾脏字符清洗）、
// file:// 文本启发式、图片文件导入（落盘 + 缩略图 + 位图缓存）、
// 判重入库并广播 clipboard-update；测试随代码走。
// 自单文件 clipboard.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与
// 行为不变，共享助手经 use super::* 继承 clipboard::clipboard 模块头。
use super::*;

fn encode_rgba_png(rgba: &[u8], width: u32, height: u32) -> Result<String, String> {
    use image::ImageEncoder;

    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut png,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::NoFilter,
    )
    .write_image(rgba, width, height, image::ColorType::Rgba8.into())
    .map_err(|e| format!("图片编码失败: {e}"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(png))
}

#[tauri::command]
pub async fn read_clipboard_image_base64() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| format!("无法读取系统剪切板: {e:?}"))?;
        let image = clipboard
            .get_image()
            .map_err(|e| format!("系统剪切板中没有可读取的图片: {e:?}"))?;
        encode_rgba_png(
            image.bytes.as_ref(),
            image.width as u32,
            image.height as u32,
        )
    })
    .await
    .map_err(|e| format!("读取剪切板图片任务失败: {e}"))?
}

fn make_text_event_content(record_type: &str, content: &str) -> (String, i64, bool) {
    let total_chars = content.chars().count();
    if record_type != "text" || total_chars <= TEXT_EVENT_PREVIEW_CHARS {
        return (content.to_string(), total_chars as i64, false);
    }

    (
        content.chars().take(TEXT_EVENT_PREVIEW_CHARS).collect(),
        total_chars as i64,
        true,
    )
}

/// 从剪贴板文件格式读取文件路径列表（Windows CF_HDROP /
/// Linux text/uri-list）。剪贴板没有文件格式时返回 None。
/// arboard 在 Linux 解析 `text/uri-list` 时只按 `\n` 切分，而该格式以
/// `\r\n` 分行，解析出的路径因此带上行尾 `\r`。脏字符会让图片扩展名
/// 判断、文件读取与后续的粘贴、拖出全部失效，统一剥去首尾空白。
fn sanitize_clipboard_file_paths(paths: Vec<String>) -> Vec<String> {
    paths
        .into_iter()
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
        .collect()
}

pub(crate) fn clipboard_file_list() -> Option<Vec<String>> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let paths = clipboard.get().file_list().ok()?;
    if paths.is_empty() {
        return None;
    }
    let files = sanitize_clipboard_file_paths(
        paths
            .into_iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
    );
    if files.is_empty() {
        None
    } else {
        Some(files)
    }
}

pub(crate) fn clipboard_text_files(text: &str) -> Vec<String> {
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }

    if text.contains("file://") {
        return text
            .lines()
            .filter_map(|line| parse_file_uri(line.trim()))
            .filter(|path| !path.is_empty())
            .collect();
    }

    let paths: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect();

    if paths.is_empty()
        || paths
            .iter()
            .any(|path| !std::path::Path::new(path).is_absolute())
        || paths.iter().any(|path| {
            !std::fs::metadata(path)
                .map(|m| m.is_file())
                .unwrap_or(false)
        })
    {
        return Vec::new();
    }

    paths
}

/// Import an image file from disk into the storage directory.
/// Returns true if the file was imported as an image record.
pub(crate) fn import_image_file(app: &AppHandle, file_path: &str) -> bool {
    let file_size = std::fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);

    let should_import = if crate::media::media_kind::is_previewable_image_file(std::path::Path::new(file_path)) {
        file_size < IMAGE_PREVIEW_MAX_BYTES
    } else {
        true
    };

    if !should_import {
        return false;
    }

    let img_bytes = match std::fs::read(file_path) {
        Ok(b) => b,
        Err(_) => return false,
    };

    let decoded = match image::load_from_memory(&img_bytes) {
        Ok(d) => d,
        Err(_) => return false,
    };

    let rgba = decoded.to_rgba8();
    let img_w = decoded.width();
    let img_h = decoded.height();

    let content_hash: u64 = rgba
        .iter()
        .fold(0u64, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as u64));
    let content_hash_str = format!("{:016x}", content_hash);
    let filename = format!("{}.png", content_hash_str);
    let relative = format!("images/{}", filename);

    let mut png_bytes: Vec<u8> = Vec::new();
    {
        let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
        use image::ImageEncoder;
        let _ = encoder.write_image(&rgba, img_w, img_h, image::ExtendedColorType::Rgba8);
    }

    if png_bytes.is_empty() {
        return false;
    }

    let mut dir = crate::db::get_storage_dir(app);
    dir.push("images");
    std::fs::create_dir_all(&dir).ok();

    let out_path = dir.join(&filename);
    if !out_path.exists() {
        if let Ok(mut f) = std::fs::File::create(&out_path) {
            let _ = f.write_all(&png_bytes);
        }
    }

    crate::clipboard::paste::cache_image(relative.clone(), rgba.to_vec(), img_w, img_h);

    let mut thumb_dir = dir.clone();
    thumb_dir.push("thumbs");
    std::fs::create_dir_all(&thumb_dir).ok();
    let thumb_path = thumb_dir.join(&filename);
    if !thumb_path.exists() {
        let (tw, th) = (decoded.width(), decoded.height());
        let max_thumb: u32 = 200;
        let scale = if tw > max_thumb || th > max_thumb {
            max_thumb as f32 / tw.max(th) as f32
        } else {
            1.0
        };
        let thumb = if scale < 1.0 {
            decoded.resize(
                (tw as f32 * scale) as u32,
                (th as f32 * scale) as u32,
                image::imageops::FilterType::Triangle,
            )
        } else {
            decoded
        };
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

    insert_and_emit(app, "image", &relative);
    true
}

/// Insert a new record into the DB and emit clipboard-update.
/// Skips insertion only if the most recent record has identical type and content
/// AND was created within the last 2 seconds (debounce window).
pub(crate) fn insert_and_emit<R: Runtime>(app: &AppHandle<R>, record_type: &str, content: &str) {
    // 去重窗口按毫秒整数比较：RFC3339 秒内小数位数不固定，字符串比较
    // 在不同精度之间会误判。
    let cutoff_ms = now_ms() - 2_000;

    // Check ANY recent record with same type+content (not just the last one)
    // so that batches of files/images don't circumvent deduplication.
    let is_duplicate: bool = {
        let state = app.state::<crate::db::DbState>();
        let x = match state.conn.lock() {
            Ok(conn) => conn
                .query_row(
                    "SELECT COUNT(*) FROM clipboard_records WHERE type = ?1 AND content = ?2 AND created_ms >= ?3",
                    rusqlite::params![record_type, content, cutoff_ms],
                    |row| row.get::<_, i64>(0),
                )
                .map(|count| count > 0)
                .unwrap_or(false),
            Err(_) => false,
        };
        x
    };

    if is_duplicate {
        return;
    }

    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    let sort_order = now_ms();
    {
        let state = app.state::<crate::db::DbState>();
        let _x = match state.conn.lock() {
            Ok(conn) => conn.execute(
                "INSERT INTO clipboard_records (id, type, content, source_app, created_at, sort_order, group_name) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![id, record_type, content, "", &now, sort_order, ""],
            ).ok(),
            Err(_) => None,
        };
    }
    let (is_key, key_preview, guessed_service) = api_key_metadata(app, &id, record_type, content);

    let (event_content, content_length, content_truncated) =
        make_text_event_content(record_type, content);

    app.emit(
        "clipboard-update",
        serde_json::json!({
            "id": id,
            "type": record_type,
            "content": event_content,
            "content_length": content_length,
            "content_truncated": content_truncated,
            "source_app": "",
            "created_at": now,
            "is_api_key": is_key,
            "key_preview": key_preview,
            "guessed_service": guessed_service,
            "label": null,
            "group_name": "",
        }),
    )
    .ok();
}

#[cfg(test)]
mod tests {
    use super::{clipboard_text_files, encode_rgba_png, sanitize_clipboard_file_paths};
    use base64::Engine;

    #[test]
    fn strips_carriage_returns_from_uri_list_file_paths() {
        assert_eq!(
            sanitize_clipboard_file_paths(vec![
                "/home/ao/图片/微信图片.jpg\r".to_string(),
                " /tmp/a b.png \r\n".to_string(),
                "\r".to_string(),
            ]),
            vec![
                "/home/ao/图片/微信图片.jpg".to_string(),
                "/tmp/a b.png".to_string(),
            ]
        );
    }

    #[test]
    fn classifies_file_uri_clipboard_text_as_files_before_plain_text() {
        let files = clipboard_text_files(
            "file:///home/ao/.local/share/copy-creator/quick-input-files/123/report%20final.pdf\n",
        );

        assert_eq!(
            files,
            vec![
                "/home/ao/.local/share/copy-creator/quick-input-files/123/report final.pdf"
                    .to_string()
            ]
        );
    }

    #[test]
    fn classifies_existing_absolute_path_clipboard_text_as_file() {
        let path = std::env::temp_dir().join(format!(
            "copy-creator-clipboard-file-test-{}.txt",
            std::process::id()
        ));
        std::fs::write(&path, "file clipboard test").unwrap();

        let files = clipboard_text_files(path.to_str().unwrap());

        std::fs::remove_file(&path).unwrap();
        assert_eq!(files, vec![path.to_string_lossy().into_owned()]);
    }

    #[test]
    fn encodes_clipboard_rgba_as_png() {
        let encoded = encode_rgba_png(&[255, 0, 0, 255], 1, 1).unwrap();
        let png = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap();

        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }
}
