// 采集域 · 文本分类与来源解析：text/link 判定、API Key 元数据探测
// （toast 只提示一次）、file:// URI 解析（百分号解码、防穿越）、
// 预览尺寸常量。
// 自单文件 clipboard.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与
// 行为不变，共享助手经 use super::* 继承 clipboard::clipboard 模块头。
use super::*;

fn is_url(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ftp://")
        || lower.starts_with("ftps://")
}

pub(crate) fn classify_text_record(content: &str) -> &'static str {
    if is_url(content) {
        "link"
    } else {
        "text"
    }
}

pub(crate) fn api_key_metadata<R: Runtime>(
    app: &AppHandle<R>,
    record_id: &str,
    record_type: &str,
    content: &str,
) -> (bool, String, Option<String>) {
    if (record_type == "text" || record_type == "link") && crate::db::is_api_key(content) {
        let preview = crate::db::make_key_preview(content);
        let guess = crate::db::guess_service(content).map(|s| s.to_string());
        if !crate::db::is_toast_shown_internal(app, &preview) {
            crate::db::mark_toast_shown_internal(app, &preview);
            app.emit(
                "api-key-detected",
                serde_json::json!({
                    "record_id": record_id,
                    "key_preview": &preview,
                    "guess": &guess,
                }),
            )
            .ok();
        }
        (true, preview, guess)
    } else {
        (false, String::new(), None::<String>)
    }
}

pub(crate) const IMAGE_PREVIEW_MAX_BYTES: u64 = 3 * 1024 * 1024;
pub(crate) const TEXT_EVENT_PREVIEW_CHARS: usize = 600;

/// Decode percent-encoded characters in a file:// URI path component.
pub(crate) fn percent_decode(s: &str) -> String {
    let mut bytes_out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hi = bytes.next().unwrap_or(b'0');
            let lo = bytes.next().unwrap_or(b'0');
            let h = match hi {
                b'0'..=b'9' => hi - b'0',
                b'a'..=b'f' => hi - b'a' + 10,
                b'A'..=b'F' => hi - b'A' + 10,
                _ => {
                    bytes_out.push(b'%');
                    bytes_out.push(hi);
                    bytes_out.push(lo);
                    continue;
                }
            };
            let l = match lo {
                b'0'..=b'9' => lo - b'0',
                b'a'..=b'f' => lo - b'a' + 10,
                b'A'..=b'F' => lo - b'A' + 10,
                _ => {
                    bytes_out.push(b'%');
                    bytes_out.push(hi);
                    bytes_out.push(lo);
                    continue;
                }
            };
            bytes_out.push((h << 4) | l);
        } else {
            bytes_out.push(b);
        }
    }
    String::from_utf8_lossy(&bytes_out).into_owned()
}

/// Parse a file:// URI into a local filesystem path.
/// Handles `file:///path`, `file://localhost/path`, and percent-encoded characters.
/// Returns None for non-local URIs or paths containing traversal sequences.
pub(crate) fn parse_file_uri(uri: &str) -> Option<String> {
    let path = uri
        .strip_prefix("file://localhost")
        .or_else(|| uri.strip_prefix("file://"))
        .unwrap_or(uri);
    // Must be an absolute local path (rejects remote hostnames like file://host/path)
    if !path.starts_with('/') {
        return None;
    }
    let decoded = percent_decode(path);
    if decoded.is_empty() {
        return None;
    }
    // Reject path traversal sequences
    if decoded.contains("/../") || decoded.contains("/./") || decoded.ends_with("/..") {
        return None;
    }
    Some(decoded)
}

#[cfg(test)]
mod tests {
    use super::parse_file_uri;

    #[test]
    fn parses_local_file_uri_with_original_filename() {
        assert_eq!(
            parse_file_uri("file:///tmp/quick-input/%E6%B5%8B%E8%AF%95%20file.txt"),
            Some("/tmp/quick-input/测试 file.txt".to_string())
        );
    }
}
