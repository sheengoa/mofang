//! 手机局域网上传服务（2026-12-10，采集三件套之三）。
//!
//! 默认关闭（设置 `lan_share_enabled`）；开启后独立监听
//! `0.0.0.0:{lan_share_port}`（默认 52790，可改）。路由：
//!   GET  /            上传页（include_str! 单文件，?t=口令 鉴权）
//!   GET  /uploads     本会话最近上传清单（JSON）
//!   POST /upload      raw body + ?token=&filename= → {库根}/手机上传/
//!
//! 入库走 `import_file_into_library_opts`（复制进「手机上传」分组、重名
//! 自动 " (n)"、settle 登记与修订号），成功后补发 `resource-groups-changed`
//! 让资源页即时刷新（规则 9：只 emit 不新增监听）。
//!
//! 安全取舍（README 同步说明）：局域网明文 HTTP，口令防的是同网陌生
//! 设备随手乱投；同 Wi-Fi 内的嗅探属可接受面（与剪贴板记录的回环媒体
//! 服务边界不同——那个只绑 127.0.0.1）。口令独立于扩展采集口令，经
//! secret::seal 落库，可随时重生成（旧口令即刻失效）。
//! 限额：并发上传 2（超出 429）、单文件 `lan_share_max_mb`（默认 512，
//! 超出 413）、文件名清洗（去路径/控制符/保留字符，80 字符封顶）。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::{Mutex, RwLock};

use base64::Engine as _;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime};

use crate::media::media_server::{parse_query, percent_decode, write_simple_response};

const ENABLED_KEY: &str = "lan_share_enabled";
const PORT_KEY: &str = "lan_share_port";
const TOKEN_KEY: &str = "lan_share_token";
const MAX_MB_KEY: &str = "lan_share_max_mb";
const DEFAULT_PORT: u16 = 52790;
const DEFAULT_MAX_MB: usize = 512;
/// 目标分组（库根下的固定入口，README 与页面提示同口径）。
const UPLOAD_GROUP: &str = "手机上传";
/// 并发上传上限：手机浏览器对同域并发本就有限，这里防的是恶意刷量。
const MAX_CONCURRENT_UPLOADS: usize = 2;
/// 最近上传清单容量（内存态，重启清零——清单只是「刚才传了啥」的回执）。
const RECENT_CAP: usize = 20;
/// 重试幂等窗口：同名同尺寸在窗口内再次上传视为「响应丢失后的客户端
/// 重试」，不再重复入库（否则「 (1)」副本堆积）。纯内存，重启清零。
const IMPORT_DEDUPE_TTL_SECS: u64 = 600;

/// 独立口令（与扩展采集口令分离）；spawn 时从封存设置装载。
static LAN_TOKEN: RwLock<String> = RwLock::new(String::new());
/// 服务存活标记（accept 循环在跑）。停机走每代独立停机旗 + 轮询退出。
static LAN_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LAN_PORT: AtomicU16 = AtomicU16::new(DEFAULT_PORT);
static ACTIVE_UPLOADS: AtomicUsize = AtomicUsize::new(0);
/// 当前这代服务的停机旗（Some = 有服务在跑）。每代独立——曾用全局布
/// 尔，换端口「先停后起」时新服务的起把旧服务的停旗清回 false，旧监
/// 听线程永不退、永久滞留旧端口（实测抓到）。stop 即摘旗：线程退出
/// 时旗已不归它名下，不会误伤新一代。
static LAN_STOP: Mutex<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>> = Mutex::new(None);

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RecentUpload {
    pub name: String,
    pub size: u64,
    pub size_text: String,
    pub time: String,
}

static RECENT_UPLOADS: Mutex<Vec<RecentUpload>> = Mutex::new(Vec::new());
/// 已成功入库的 (清洗文件名|尺寸) 键（带时间戳，TTL 外剪枝）。
static IMPORT_KEYS: Mutex<Vec<(String, std::time::Instant)>> = Mutex::new(Vec::new());

fn current_token() -> String {
    LAN_TOKEN.read().unwrap().clone()
}

fn is_running() -> bool {
    LAN_RUNNING.load(Ordering::Acquire)
}

// ── 启动 / 开关 ─────────────────────────────────────────────────────

/// 应用启动：装载口令；设置里开着就自启。
pub fn spawn<R: Runtime>(app: &AppHandle<R>) {
    *LAN_TOKEN.write().unwrap() = ensure_token(app);
    let enabled = db_enabled(app);
    if enabled {
        if let Err(error) = start_listener(app) {
            log::warn!("[lan] 开机自启失败: {error}");
        }
    } else {
        log::info!("[lan] 分享关闭（设置可开启）");
    }
}

fn db_enabled<R: Runtime>(app: &AppHandle<R>) -> bool {
    crate::db::get_setting_sync(app, ENABLED_KEY).as_deref() == Some("1")
}

fn read_port<R: Runtime>(app: &AppHandle<R>) -> u16 {
    crate::db::get_setting_sync(app, PORT_KEY)
        .and_then(|value| value.trim().parse().ok())
        .filter(|&port| port > 0)
        .unwrap_or(DEFAULT_PORT)
}

fn max_bytes<R: Runtime>(app: &AppHandle<R>) -> usize {
    crate::db::get_setting_sync(app, MAX_MB_KEY)
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|&mb| mb > 0 && mb <= 4096)
        .unwrap_or(DEFAULT_MAX_MB)
        * 1024 * 1024
}

/// 绑定并启动服务线程。返回错误给设置卡展示（端口被占等）。停机走
/// LAN_STOP 标志 + 非阻塞 accept 轮询（跨平台可靠：双端 drop socket 在
/// Linux 上要等全部 fd 关闭才生效，靠标志位不赌这个）。
fn start_listener<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let mut slot = LAN_STOP.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if slot.is_some() {
        return Ok(());
    }
    let port = read_port(app);
    let listener = TcpListener::bind(("0.0.0.0", port))
        .map_err(|error| format!("端口 {port} 绑定失败: {error}（可能被占用）"))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    LAN_PORT.store(address.port(), Ordering::Release);
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("设置非阻塞失败: {e}"))?;
    let stop_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    *slot = Some(stop_flag.clone());
    drop(slot);
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("lan-share".into())
        .spawn(move || {
            log::info!("[lan] listening on http://{address}");
            'serve: loop {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let app = app.clone();
                        std::thread::spawn(move || {
                            let _ = handle_connection(stream, &app);
                        });
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if stop_flag.load(Ordering::Acquire) {
                            break 'serve;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(150));
                    }
                    Err(error) => {
                        log::warn!("[lan] accept 失败: {error}");
                        break 'serve;
                    }
                }
            }
            // 退出清理：只有旗还挂在自己名下（非 stop 触发的异常退出）
            // 才收运行状态——此时可能已有新一代服务在跑，不可误清。
            let mut slot = LAN_STOP.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if slot.as_ref().is_some_and(|flag| std::sync::Arc::ptr_eq(flag, &stop_flag)) {
                slot.take();
                LAN_RUNNING.store(false, Ordering::Release);
            }
            log::info!("[lan] 服务线程退出");
        });
    match spawned {
        Ok(_handle) => {
            LAN_RUNNING.store(true, Ordering::Release);
            Ok(())
        }
        Err(error) => {
            LAN_STOP
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
            Err(format!("服务线程启动失败: {error}"))
        }
    }
}

fn stop_listener() {
    // 立即摘旗：stop 后 slot 为空，紧随其后的 start_listener 才能起新
    // 一代；旧线程凭自己持有的旗克隆在 150ms 内退出，互不干扰。
    let flag = {
        let mut slot = LAN_STOP.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        slot.take()
    };
    if let Some(flag) = flag {
        flag.store(true, Ordering::Release);
        LAN_RUNNING.store(false, Ordering::Release);
        log::info!("[lan] 停机（服务线程将于 150ms 内退出）");
    }
}

/// 开关命令的实现：落库 + 起停（起停失败时回滚落库值，卡上如实显示）。
fn set_enabled_inner<R: Runtime>(app: &AppHandle<R>, enabled: bool) -> Result<(), String> {
    if enabled {
        start_listener(app)?;
    } else {
        stop_listener();
    }
    crate::db::set_setting_inner(app, ENABLED_KEY, if enabled { "1" } else { "0" })
        .map_err(|e| e.to_string())
}

/// 换端口：先起新端口再停旧的，失败回滚保持原服务。
fn set_port_inner<R: Runtime>(app: &AppHandle<R>, port: u16) -> Result<(), String> {
    if port == 0 {
        return Err("端口必须为正整数".to_string());
    }
    let running = is_running();
    if running {
        stop_listener();
    }
    crate::db::set_setting_inner(app, PORT_KEY, &port.to_string()).map_err(|e| e.to_string())?;
    if running {
        if let Err(error) = start_listener(app) {
            // 回滚到旧端口记录（不阻塞用户改口）；错误串带回给设置卡。
            let previous = LAN_PORT.load(Ordering::Acquire);
            let _ = crate::db::set_setting_inner(app, PORT_KEY, &previous.to_string());
            let _ = start_listener(app);
            return Err(error);
        }
    }
    Ok(())
}

/// 读取（必要时生成）口令，同 collect::ensure_token 语义。
fn ensure_token<R: Runtime>(app: &AppHandle<R>) -> String {
    let stored = crate::db::get_setting_sync(app, TOKEN_KEY).unwrap_or_default();
    if !stored.is_empty() {
        match crate::infra::secret::open(&stored) {
            Ok(token) if !token.is_empty() => return token,
            Ok(_) => log::warn!("[lan] 落库口令为空，重新生成"),
            Err(_) => log::warn!("[lan] 口令解封失败（本机密钥不可用），已重新生成"),
        }
    }
    let token = uuid::Uuid::new_v4().to_string();
    match crate::infra::secret::seal(&token) {
        Ok(sealed) => {
            if let Err(error) = crate::db::set_setting_inner(app, TOKEN_KEY, &sealed) {
                log::warn!("[lan] 口令落库失败（重启后需重扫码）: {error}");
            }
        }
        Err(error) => log::warn!("[lan] 口令封存失败（重启后需重扫码）: {error}"),
    }
    token
}

/// 本机局域网 IP：UDP connect 8.8.8.8 由内核路由表选定出口（零发包、
/// 零依赖）。多网卡/无外网时可能失真或失败——失败 None，卡上提示
/// 不可用，二维码随之不可出。
fn local_ip() -> Option<String> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("8.8.8.8", 80)).ok()?;
    socket
        .local_addr()
        .ok()
        .map(|addr| addr.ip().to_string())
}

// ── HTTP 层 ─────────────────────────────────────────────────────────

fn handle_connection<R: Runtime>(stream: TcpStream, app: &AppHandle<R>) -> std::io::Result<()> {
    // 上传读超时 10 分钟（大文件在慢 Wi-Fi 上 512MB 可能要几分钟）；空闲
    // 连接长时间挂着由 OS 兜底（服务线程每连接独立，无阻塞面）。
    stream.set_read_timeout(Some(std::time::Duration::from_secs(600)))?;
    // 单一 BufReader 贯穿请求解析与正文读取：中途换 reader 会把缓冲区里
    // 已预读的正文字节吞掉（读正文时永远等不齐，实测挂死）。
    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut content_length = 0_usize;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line.trim_end().is_empty() {
            break;
        }
        if let Some((name, value)) = line.trim_end().split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().unwrap_or(0);
            }
        }
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let params = parse_query(query);

    // 鉴权：口令三选一（query token / t / Bearer）。
    let token = current_token();
    let given = params
        .get("token")
        .or_else(|| params.get("t"))
        .map(String::as_str)
        .unwrap_or_default();
    let authorized = !token.is_empty() && given == token;
    if !authorized {
        return reject_with_drain(&stream, &mut reader, content_length, 403, "{\"error\":\"口令无效\"}");
    }

    match (method, path) {
        ("GET", "/") => {
            let html = include_str!("lan_share_page.html");
            respond_bytes(&stream, 200, "text/html; charset=utf-8", html.as_bytes())
        }
        ("GET", "/uploads") => {
            let guard = RECENT_UPLOADS
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let body = serde_json::to_string(&*guard).unwrap_or_else(|_| "{\"uploads\":[]}".to_string());
            drop(guard);
            let wrapped = format!("{{\"uploads\":{body}}}"); // guard 是裸数组
            respond_bytes(&stream, 200, "application/json; charset=utf-8", wrapped.as_bytes())
        }
        ("POST", "/upload") => handle_upload(&stream, &mut reader, app, &params, content_length),
        _ => write_simple_response(&stream, 404, "Not Found"),
    }
}

fn handle_upload<R: Runtime>(
    stream: &TcpStream,
    reader: &mut BufReader<&TcpStream>,
    app: &AppHandle<R>,
    params: &std::collections::HashMap<String, String>,
    content_length: usize,
) -> std::io::Result<()> {
    let filename = percent_decode(params.get("filename").map(String::as_str).unwrap_or_default());
    // split_upload_name 保证返回非空 base（缺名回退时间戳），无需再判空。
    let (base_name, extension) = split_upload_name(&filename);
    let limit = max_bytes(app);
    if content_length == 0 {
        return write_json(stream, 400, "{\"error\":\"请求体为空\"}");
    }
    if content_length > limit {
        let message = format!(
            "{{\"error\":\"文件超过大小上限（{} MB）\"}}",
            limit / 1024 / 1024
        );
        return reject_with_drain(&stream, reader, content_length, 413, &message);
    }
    // 幂等窗口：入库成功后的响应若因网络中断丢失，客户端重试会原样再发
    // 一遍——同名同尺寸在窗口内直接回 200，不重复入库（否则「 (1)」副本
    // 堆积）。此时客户端仍会重发请求体，读干净再收尾（防 RST）。
    let dedupe_key = format!("{base_name}{extension}|{content_length}");
    if is_recent_import(&dedupe_key) {
        let temp_dir = std::env::temp_dir().join("mofang-lan-upload");
        if std::fs::create_dir_all(&temp_dir).is_ok() {
            let discard = temp_dir.join(uuid::Uuid::new_v4().to_string());
            if stream_body_to_file(reader, content_length, &discard).is_ok() {
                let _ = std::fs::remove_file(&discard);
            }
        }
        log::info!("[lan] 幂等重试（同名同尺寸窗口内）: {filename}");
        return write_json(stream, 200, "{\"ok\":true}");
    }
    // 并发闸：超出即 429（不排队——手机端看到失败可稍后重传）。
    if ACTIVE_UPLOADS.fetch_add(1, Ordering::SeqCst) >= MAX_CONCURRENT_UPLOADS {
        ACTIVE_UPLOADS.fetch_sub(1, Ordering::SeqCst);
        return reject_with_drain(&stream, reader, content_length, 429, "{\"error\":\"上传太频繁，稍后再试\"}");
    }
    let result = ingest_upload(app, &base_name, &extension, content_length, reader);
    ACTIVE_UPLOADS.fetch_sub(1, Ordering::SeqCst);
    match result {
        Ok(record) => {
            record_import_key(&dedupe_key);
            record_recent(record);
            let _ = Emitter::emit(app, "resource-groups-changed", ());
            let _ = write_json(stream, 200, "{\"ok\":true}");
        }
        Err(error) => {
            log::warn!("[lan] 上传入库失败: {error}");
            let body = serde_json::json!({ "error": error }).to_string();
            let _ = write_json(stream, 500, &body);
        }
    }
    Ok(())
}

/// 落盘（OS 临时目录，临时名带最终扩展名）→ 入库「手机上传」分组 →
/// 返回回执记录。库根不可用/写盘失败/复制失败都转成用户可见错误串。
fn ingest_upload<R: Runtime>(
    app: &AppHandle<R>,
    base_name: &str,
    extension: &str,
    content_length: usize,
    reader: &mut BufReader<&TcpStream>,
) -> Result<RecentUpload, String> {
    let temp_dir = std::env::temp_dir().join("mofang-lan-upload");
    std::fs::create_dir_all(&temp_dir).map_err(|e| format!("创建临时目录失败: {e}"))?;
    // 临时名必须带最终扩展名：入库按源扩展名落名（拍照记录 + .txt），
    // 用 .download 后缀会得到 拍照记录.download（collect.rs 同一契约）。
    // OS 临时目录不在资源库扫描范围内，无需防误收后缀。
    let temp = temp_dir.join(format!("{}{extension}", uuid::Uuid::new_v4()));
    let write_result = stream_body_to_file(reader, content_length, &temp);
    if let Err(error) = write_result {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("写盘失败: {error}"));
    }
    // 流读完才轮到响应写回端（连接被 ingest 借用）；复制入库走独立路径。
    let result = crate::db::import_file_into_library_opts(
        app,
        temp.to_string_lossy().as_ref(),
        UPLOAD_GROUP,
        base_name,
    );
    let _ = std::fs::remove_file(&temp);
    let (relative, _kind, stored_name) = result?;
    log::info!("[lan] 上传入库: {relative}");
    Ok(RecentUpload {
        name: stored_name,
        size: content_length as u64,
        size_text: format_size(content_length as u64),
        time: chrono::Local::now().format("%H:%M").to_string(),
    })
}

/// 把请求体按 64KB 块从请求 reader 里读出来写进临时文件（不整段进内存）。
fn stream_body_to_file(
    reader: &mut BufReader<&TcpStream>,
    content_length: usize,
    target: &PathBuf,
) -> std::io::Result<()> {
    let mut file = std::fs::File::create(target)?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut remaining = content_length;
    while remaining > 0 {
        let want = remaining.min(buffer.len());
        reader.read_exact(&mut buffer[..want])?;
        file.write_all(&buffer[..want])?;
        remaining -= want;
    }
    file.flush()?;
    Ok(())
}

/// 文件名拆解：清洗出 base_name（无扩展名）+ 扩展名（含点）。空名回退
/// 时间戳名；纯点名（如 ".hidden"）回退「手机上传」+ 原扩展。
fn split_upload_name(raw: &str) -> (String, String) {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    let (base, ext) = match trimmed.rsplit_once('.') {
        // 扩展名段必须非空（"file." 的尾点不算扩展名，走清洗分支把点去掉），
        // 且只留 ASCII 字母数字（媒体扩展名的全集；"video.<script>" 这类
        // 会产出 Windows 非法文件名，直接退化成无扩展名）。
        Some((base, ext)) if !base.trim().is_empty() && ext.len() <= 12 => {
            let clean: String = ext
                .to_ascii_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect();
            if clean.is_empty() {
                (trimmed.to_string(), String::new())
            } else {
                (base.trim().to_string(), format!(".{clean}"))
            }
        }
        _ => (trimmed.to_string(), String::new()),
    };
    let mut base = base
        .chars()
        .take(80)
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .trim()
        .to_string();
    if base.is_empty() && ext.is_empty() {
        let fallback = format!(
            "手机上传 {}",
            chrono::Local::now().format("%Y-%m-%d %H-%M-%S")
        );
        return (fallback, String::new());
    }
    if base.is_empty() {
        base.push_str("手机上传");
    }
    (base, ext)
}

fn record_recent(record: RecentUpload) {
    let mut guard = RECENT_UPLOADS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.insert(0, record);
    guard.truncate(RECENT_CAP);
}

/// 查幂等窗口（只剪枝不登记：登记必须发生在真正入库成功之后，否则一
/// 次失败上传会把 10 分钟内的合法重试全部顶成假成功）。
fn is_recent_import(key: &str) -> bool {
    let mut guard = IMPORT_KEYS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let now = std::time::Instant::now();
    guard.retain(|(_, at)| now.duration_since(*at).as_secs() < IMPORT_DEDUPE_TTL_SECS);
    guard.iter().any(|(k, _)| k == key)
}

/// 入库成功后登记幂等键。
fn record_import_key(key: &str) {
    let mut guard = IMPORT_KEYS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let now = std::time::Instant::now();
    guard.retain(|(_, at)| now.duration_since(*at).as_secs() < IMPORT_DEDUPE_TTL_SECS);
    guard.push((key.to_string(), now));
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn respond_bytes(mut stream: &TcpStream, status: u16, content_type: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status_text(status),
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn write_json(mut stream: &TcpStream, status: u16, body: &str) -> std::io::Result<()> {
    respond_bytes(stream, status, "application/json; charset=utf-8", body.as_bytes())
}

/// 排空上限与限时：拒绝响应已先行送达，这里只为避免 RST，超出即放弃。
const DRAIN_CAP_BYTES: usize = 256 * 1024 * 1024;
const DRAIN_TIMEOUT_SECS: u64 = 3;

/// 带请求体的拒绝（403/413/429）统一收场：先写响应让客户端尽早拿到状
/// 态码，再半关写侧、限时排空对端还在发的请求体。直接关连接会让
/// Windows 在「有未读数据」时发 RST，客户端表现为网络错误而不是拿到
/// 状态码（node fetch 实测 ECONNRESET；curl 因时序常碰巧侥幸）。
fn reject_with_drain(
    stream: &TcpStream,
    reader: &mut BufReader<&TcpStream>,
    content_length: usize,
    status: u16,
    body: &str,
) -> std::io::Result<()> {
    let result = write_json(stream, status, body);
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(DRAIN_TIMEOUT_SECS)));
    let mut remaining = content_length.min(DRAIN_CAP_BYTES);
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let want = remaining.min(buf.len());
        match reader.read(&mut buf[..want]) {
            Ok(0) | Err(_) => break,
            Ok(n) => remaining -= n,
        }
    }
    result
}

fn status_text(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

// ── 命令 ─────────────────────────────────────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanShareInfo {
    pub enabled: bool,
    pub port: u16,
    /// `http://{ip}:{port}/?t={口令}`（ip 取不到时为空串，卡上提示不可用）。
    pub url: String,
    pub local_ip: String,
    pub token: String,
}

#[tauri::command]
pub fn get_lan_share_info(app: AppHandle) -> LanShareInfo {
    let ip = local_ip().unwrap_or_default();
    let port = if is_running() {
        LAN_PORT.load(Ordering::Acquire)
    } else {
        read_port(&app)
    };
    let token = current_token();
    let url = if ip.is_empty() || token.is_empty() {
        String::new()
    } else {
        format!("http://{ip}:{port}/?t={token}")
    };
    LanShareInfo {
        enabled: is_running(),
        port,
        url,
        local_ip: ip,
        token,
    }
}

#[tauri::command]
pub async fn set_lan_share_enabled(app: AppHandle, enabled: bool) -> Result<(), String> {
    crate::infra::offload::blocking_io(move || {
        let result = set_enabled_inner(&app, enabled);
        // 广播给所有展示面（资源页弹层/空态卡/设置卡）：任何一处改动，
        // 其余各处即时刷新，不再各持陈旧状态。
        if result.is_ok() {
            let _ = Emitter::emit(&app, "lan-share-changed", ());
        }
        result
    })
    .await
}

#[tauri::command]
pub async fn set_lan_share_port(app: AppHandle, port: u16) -> Result<(), String> {
    crate::infra::offload::blocking_io(move || {
        let result = set_port_inner(&app, port);
        if result.is_ok() {
            let _ = Emitter::emit(&app, "lan-share-changed", ());
        }
        result
    })
    .await
}

#[tauri::command]
pub async fn regenerate_lan_share_token(app: AppHandle) -> Result<String, String> {
    crate::infra::offload::blocking_io(move || {
        let token = uuid::Uuid::new_v4().to_string();
        let sealed = crate::infra::secret::seal(&token)?;
        crate::db::set_setting_inner(&app, TOKEN_KEY, &sealed).map_err(|e| e.to_string())?;
        *LAN_TOKEN.write().unwrap() = token.clone();
        // 口令变了 = 二维码地址变了，广播刷新（弹层/空态卡上的旧码作废）。
        let _ = Emitter::emit(&app, "lan-share-changed", ());
        Ok(token)
    })
    .await
}

/// 上传地址二维码（PNG data URL）：设置卡展示，手机扫码直达上传页。
#[tauri::command]
pub async fn lan_share_qrcode(app: AppHandle) -> Result<String, String> {
    crate::infra::offload::blocking_io(move || {
        let info = get_lan_share_info(app.clone());
        if info.url.is_empty() {
            return Err("分享未开启或本机无局域网地址".to_string());
        }
        let matrix = crate::ingest::qr::encode(&info.url)?;
        let mut img = image::RgbaImage::new(
            (matrix.size + 8) as u32 * 8,
            (matrix.size + 8) as u32 * 8,
        );
        // 8x 放大 + 4 模块白边（ Quiet zone 规范要求 ≥4）。
        let scale = 8usize;
        let quiet = 4usize;
        for (_, _, pixel) in img.enumerate_pixels_mut() {
            *pixel = image::Rgba([255, 255, 255, 255]);
        }
        for row in 0..matrix.size {
            for col in 0..matrix.size {
                if matrix.dark(row, col) {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let x = (col + quiet) * scale + dx;
                            let y = (row + quiet) * scale + dy;
                            img.put_pixel(x as u32, y as u32, image::Rgba([16, 16, 20, 255]));
                        }
                    }
                }
            }
        }
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png)
            .map_err(|e| format!("PNG 编码失败: {e}"))?;
        Ok(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png.into_inner())
        ))
    })
    .await
}

// ── 测试 ────────────────────────────────────────────────────────────

#[cfg(test)]
mod lan_share_tests {
    use super::*;
    use tauri::Manager;

    /// 触碰进程级全局（LAN_TOKEN / RECENT_UPLOADS / LAN_LISTENER）的测试
    /// 串行执行，同 collect::COLLECT_TEST_SEQ 惯例（毒锁自愈）。
    static LAN_TEST_SEQ: Mutex<()> = Mutex::new(());

    /// mock_app + 内存库 + 临时资源库。App 必须留在测试函数作用域。
    fn setup(library: &std::path::Path) -> tauri::AppHandle<tauri::test::MockRuntime> {
        let app = tauri::test::mock_app();
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::ensure_schema(&conn).unwrap();
        app.manage(crate::db::DbState { conn: Mutex::new(conn) });
        {
            let handle = app.handle().clone();
            let state = handle.state::<crate::db::DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('resource_library_path', ?1)",
                rusqlite::params![library.to_string_lossy().as_ref()],
            )
            .unwrap();
        }
        app.handle().clone()
    }

    #[test]
    fn split_upload_name_cleans_and_keeps_extension() {
        // 路径成分、保留字符与前后点全部清掉；扩展名保留（小写、带点）。
        let (base, ext) = split_upload_name("..\\视频素材/记录 03.mp4");
        assert_eq!(base, "视频素材 记录 03");
        assert_eq!(ext, ".mp4");
        // 无扩展名 → 空扩展（入库侧按内容落类型）。
        let (base, ext) = split_upload_name("IMG_0001");
        assert_eq!(base, "IMG_0001");
        assert_eq!(ext, "");
        // 长名截 80 字符。
        let long = "超".repeat(200);
        let (base, _) = split_upload_name(&long);
        assert_eq!(base.chars().count(), 80);
    }

    #[test]
    fn split_upload_name_rejects_illegal_extension_chars() {
        // 扩展名段只留 ASCII 字母数字："<script>" 里的尖括号先被清洗成
        // 空格再过滤，产出合法的 ".script"（不再有 Windows 非法材质）。
        let (base, ext) = split_upload_name("video.<script>");
        assert_eq!(base, "video");
        assert_eq!(ext, ".script");
        // 全非法的扩展名段（过滤后为空）→ 退化成无扩展名。
        let (base, ext) = split_upload_name("报告.***");
        assert_eq!(base, "报告");
        assert_eq!(ext, "");
        // 多点扩展名取最后一段（tar.gz → .gz）。
        let (base, ext) = split_upload_name("backup.tar.gz");
        assert_eq!(base, "backup.tar");
        assert_eq!(ext, ".gz");
    }

    #[test]
    fn split_upload_name_falls_back_when_empty() {
        let (base, ext) = split_upload_name("   ");
        assert!(base.starts_with("手机上传"));
        assert_eq!(ext, "");
        // 纯点文件名（".hidden"）：整体清洗后退化为 "hidden"（防伪装路径
        // /dotfile 语义，手机端上传的隐藏名一律可见化）。
        let (base, ext) = split_upload_name(".hidden");
        assert_eq!(base, "hidden");
        assert_eq!(ext, "");
    }

    #[test]
    fn format_size_units() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(1024 * 1024 * 3), "3.0 MB");
        assert_eq!(format_size(1024u64 * 1024 * 1024 * 2), "2.0 GB");
    }

    /// 真实 TCP 回环：上传落「手机上传」分组、错口令 403、上传页含标题。
    #[test]
    fn upload_roundtrip_via_tcp() {
        let _seq = LAN_TEST_SEQ.lock().unwrap_or_else(|e| e.into_inner());
        let library =
            std::env::temp_dir().join(format!("mofang-lan-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        let app = setup(&library);
        *LAN_TOKEN.write().unwrap() = "test-lan-token".to_string();
        RECENT_UPLOADS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server_app = app.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let app = server_app.clone();
                std::thread::spawn(move || {
                    let _ = handle_connection(stream, &app);
                });
            }
        });

        // ① 上传一个文本文件 → 落进「手机上传」分组，内容逐字节一致。
        let body = b"hello from phone".to_vec();
        let request = format!(
            "POST /upload?token=test-lan-token&filename={} HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            percent_encode("拍照记录.txt"),
            body.len()
        );
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
        let reply = read_reply(&mut stream);
        assert!(reply.starts_with("HTTP/1.1 200"), "上传应成功: {reply}");
        let uploaded = library.join(UPLOAD_GROUP).join("拍照记录.txt");
        assert!(uploaded.is_file(), "落库文件缺失");
        assert_eq!(std::fs::read(&uploaded).unwrap(), body);

        // 最近清单有一条。
        assert_eq!(
            RECENT_UPLOADS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .len(),
            1
        );

        // ② 错口令 403（上传与页面同一道门）。
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        stream
            .write_all(b"GET /?t=wrong HTTP/1.1\r\n\r\n")
            .unwrap();
        assert!(read_reply(&mut stream).starts_with("HTTP/1.1 403"));

        // ②b 带请求体的错口令上传也必须回完整 403：先响应后排空请求体，
        // 不能带未读数据关连接（Windows 会发 RST，客户端拿不到状态码）。
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        stream
            .write_all(b"POST /upload?token=wrong&filename=x.txt HTTP/1.1\r\nContent-Length: 16\r\n\r\n0123456789abcdef")
            .unwrap();
        let reply = read_reply(&mut stream);
        assert!(reply.starts_with("HTTP/1.1 403"), "带体的拒绝应回 403: {reply}");
        assert!(reply.contains("口令无效"), "403 应带可展示的错误文案");

        // ③ 对口令页面 200 且含标题；再传同名【不同尺寸】文件触发 " (n)"
        // 去重。（同名同尺寸走幂等窗口，见 retry 测试——那是响应丢失后的
        // 重试语义，不产生副本。）
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        stream
            .write_all(b"GET /?t=test-lan-token HTTP/1.1\r\n\r\n")
            .unwrap();
        let page = read_reply(&mut stream);
        assert!(page.starts_with("HTTP/1.1 200"));
        assert!(page.contains("墨坊传输"));
        let second_body = b"hello from phone, again".to_vec();
        assert_ne!(second_body.len(), body.len(), "同尺寸会命中幂等窗口");
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        let request = format!(
            "POST /upload?token=test-lan-token&filename={} HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            percent_encode("拍照记录.txt"),
            second_body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        stream.write_all(&second_body).unwrap();
        let reply = read_reply(&mut stream);
        assert!(reply.starts_with("HTTP/1.1 200"));
        assert!(
            library.join(UPLOAD_GROUP).join("拍照记录 (1).txt").is_file(),
            "重名应加 (n) 后缀"
        );

        let _ = std::fs::remove_dir_all(&library);
    }

    /// 幂等重试：入库成功后同名同尺寸再次上传（响应丢失后的客户端重试）
    /// 回 200 但不产生 " (1)" 副本，最近清单也不重复计数。
    #[test]
    fn upload_retry_within_window_is_idempotent() {
        let _seq = LAN_TEST_SEQ.lock().unwrap_or_else(|e| e.into_inner());
        let library =
            std::env::temp_dir().join(format!("mofang-lan-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        let app = setup(&library);
        *LAN_TOKEN.write().unwrap() = "test-lan-token".to_string();
        RECENT_UPLOADS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        IMPORT_KEYS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server_app = app.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let app = server_app.clone();
                std::thread::spawn(move || {
                    let _ = handle_connection(stream, &app);
                });
            }
        });

        let body = b"retry-sample-body".to_vec();
        let send = |address, body: &[u8]| -> String {
            let request = format!(
                "POST /upload?token=test-lan-token&filename={} HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
                percent_encode("重试样本.txt"),
                body.len()
            );
            let mut stream = std::net::TcpStream::connect(address).unwrap();
            stream.write_all(request.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
            read_reply(&mut stream)
        };

        // 第一次：正常入库。
        let reply = send(address, &body);
        assert!(reply.starts_with("HTTP/1.1 200"), "首次上传应成功: {reply}");
        // 第二次：同名同尺寸（模拟响应丢失后的重试）→ 200 但不重复入库。
        let reply = send(address, &body);
        assert!(reply.starts_with("HTTP/1.1 200"), "幂等重试应回 200: {reply}");
        assert!(
            !library.join(UPLOAD_GROUP).join("重试样本 (1).txt").is_file(),
            "幂等重试不得产生副本"
        );
        assert_eq!(
            RECENT_UPLOADS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .len(),
            1,
            "重试不应重复计入最近清单"
        );

        // 窗口外语义仍成立：换尺寸 = 新文件，正常入库并叠加 (1)。
        let bigger = [body.as_slice(), b"+extra".as_slice()].concat();
        let reply = send(address, &bigger);
        assert!(reply.starts_with("HTTP/1.1 200"));
        assert!(
            library.join(UPLOAD_GROUP).join("重试样本 (1).txt").is_file(),
            "不同尺寸是真正的新文件，重名走 (n) 叠加"
        );

        IMPORT_KEYS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        let _ = std::fs::remove_dir_all(&library);
    }

    /// 换端口必须真正释放旧监听：曾因全局停机旗被新服务清零，旧线程
    /// 永不退、旧端口继续收上传（双监听并存）。
    #[test]
    fn port_switch_releases_old_listener() {
        let _seq = LAN_TEST_SEQ.lock().unwrap_or_else(|e| e.into_inner());
        let library =
            std::env::temp_dir().join(format!("mofang-lan-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        let app = setup(&library);
        *LAN_TOKEN.write().unwrap() = "test-lan-token".to_string();

        // 挑两个空闲端口（探测后释放，交给 start_listener 绑 0.0.0.0）。
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let port_a = probe.local_addr().unwrap().port();
        drop(probe);
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let port_b = probe.local_addr().unwrap().port();
        drop(probe);

        crate::db::set_setting_inner(&app, PORT_KEY, &port_a.to_string()).unwrap();
        start_listener(&app).expect("首个端口启动失败");

        set_port_inner(&app, port_b).expect("换端口失败");
        std::thread::sleep(std::time::Duration::from_millis(600));

        let old_address: std::net::SocketAddr = format!("127.0.0.1:{port_a}").parse().unwrap();
        let old_refused = TcpStream::connect_timeout(&old_address, std::time::Duration::from_millis(500))
            .is_err();
        assert!(old_refused, "旧端口 {port_a} 应已停止接受连接");

        let mut stream = TcpStream::connect(("127.0.0.1", port_b)).unwrap();
        stream
            .write_all(b"GET /?token=test-lan-token HTTP/1.1\r\n\r\n")
            .unwrap();
        assert!(
            read_reply(&mut stream).starts_with("HTTP/1.1 200"),
            "新端口 {port_b} 应正常服务"
        );

        stop_listener();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let _ = std::fs::remove_dir_all(&library);
    }

    fn percent_encode(value: &str) -> String {
        let mut out = String::new();
        for byte in value.as_bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                out.push(*byte as char);
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out
    }

    fn read_reply(stream: &mut std::net::TcpStream) -> String {
        // Connection: close → 读到对端关闭为止（读超时兜底防挂死）。
        let mut buffer = Vec::new();
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
        let _ = std::io::Read::read_to_end(stream, &mut buffer);
        String::from_utf8_lossy(&buffer).to_string()
    }
}
