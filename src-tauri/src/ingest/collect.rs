//! 回环采集服务：浏览器扩展提交「URL → 下载 → 入资源库」任务。
//!
//! 与 media_server 是两个独立监听：媒体服务用「每启动随机端口 + 随机
//! token」服务本机 WebView 的预览，生命周期即进程；采集服务则需要跨重启
//! 稳定的地址供扩展配对（扩展配置一次长期使用），因此固定默认端口
//! 52780（settings 键 `collect_port` 可改，重启生效）+ 持久口令（settings
//! 键 `collect_token`，经 secret::seal 封存落库，同 AI 渠道 Key 的待遇）。
//! 两者都只绑 127.0.0.1，互不影响。
//!
//! 路由（token 必查：query `token` 或 `Authorization: Bearer` 皆可）：
//! - GET  /collect/ping    → `{ok,name,version}`（扩展配对自检）
//! - GET  /collect/groups  → 资源分组树（扩展面板选入库位置）
//! - POST /collect/submit  → body `{url,referer?,filename?,group?}` → `{taskId}`
//!
//! 下载跑在独立线程：直链走 reqwest 流式落临时文件（带 Referer/UA，应对
//! 签名直链与防盗链）；`.m3u8`/`.mpd` 清单交 ffmpeg 直拉转 mp4（`-c copy`
//! 不重编码，失败含 aac_adtstoasc 提示时补滤镜重试一次）。完成后经
//! `import_file_into_library_opts` 入库——复制进库（重名自动加 " (n)"）、
//! 分组目录自动建层、watcher 同款登记 + bump 修订号——再 emit
//! `resource-groups-changed` 让资源页即时刷新，任务侧另发
//! `collect-task-progress` 供主窗 toast。
//!
//! 进度与留存：任务历史保内存（上限 TASK_CAP，超限淘汰最早的已结束任务），
//! 不落库——重启丢失可接受，失败原因始终有日志。referer 只活在任务内存
//! 里且 serde 跳过序列化（站点地址不上前端）。边界：直链与 HLS/DASH 可采；
//! `blob:`/MSE 由扩展侧 webRequest 嗅探真实地址后再提交；DRM 加密流技术上
//! 不可解且属规避行为，本服务不支持（README 同步写明）。
//!
//! 插件检测：扩展 Origin 的握手与验过口令的请求都记一笔「连上来了」
//! （settings 键 `collect_extension_seen_at`，跨重启）。设置页据此区分
//! 「插件没装」与「采集服务没起来」，前者给安装引导（extension_install.rs）。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::db;
use crate::infra::error_code::codes;
use crate::media::media_server::{parse_query, percent_decode, write_simple_response};

/// settings 键：采集口令（secret 封存落库）。
const TOKEN_KEY: &str = "collect_token";
/// settings 键：回环端口。0 = 临时端口，仅供测试隔离。
const PORT_KEY: &str = "collect_port";
/// settings 键：浏览器扩展最近一次连上来的时刻（epoch ms）。「装过没有」
/// 必须跨重启——扩展 service worker 长期休眠，重启应用后不能把「装过」
/// 忘掉而让安装引导重现。
const SEEN_KEY: &str = "collect_extension_seen_at";
const DEFAULT_PORT: u16 = 52780;
/// 提交 body 上限：URL + 文件名 + 分组的 JSON 用不了这么大。
const MAX_BODY: usize = 64 * 1024;
/// 任务历史内存上限。
const TASK_CAP: usize = 200;
const USER_AGENT: &str = "Mozilla/5.0 (compatible; MoFangCollect/1.0)";

pub struct CollectState {
    /// `http://127.0.0.1:{port}`；绑失败时为空串（running=false）。
    pub origin: String,
    pub port: u16,
    /// 浏览器扩展最近一次连上来的时刻（epoch ms）；0 = 从未。
    pub extension_seen_at_ms: AtomicU64,
}

/// 采集口令的运行时事实源：HTTP 校验、配对展示、重生成都走这里，重生
/// 立即生效（旧口令的下一次请求即 403）；落库值只供下次启动恢复。
static COLLECT_TOKEN: RwLock<String> = RwLock::new(String::new());

pub(crate) fn current_token() -> String {
    COLLECT_TOKEN.read().unwrap().clone()
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CollectTask {
    pub task_id: String,
    pub url: String,
    /// 下载用 Referer（防直链防盗链）；不序列化——站点地址不上前端。
    #[serde(skip)]
    pub referer: String,
    pub filename: String,
    pub group: String,
    /// 入库成功后是否把文件复制进系统剪贴板（图片走位图，其余走文件引用）。
    #[serde(skip)]
    pub to_clipboard: bool,
    /// running | done | failed
    pub state: String,
    /// 下载中 | 合流中 | 入库中 | 已完成 | 失败
    pub phase: String,
    pub received: u64,
    pub total: u64,
    pub error: String,
    /// 成功时的库内相对路径。
    pub result_path: String,
    /// 落定时刻（done/failed 置位，epoch ms；running 恒 0）。前端在主窗
    /// 重新可见时按新鲜度补展示隐藏期间错过的任务（toast 补漏）。
    pub finished_at_ms: u64,
}

static TASKS: Mutex<Vec<CollectTask>> = Mutex::new(Vec::new());

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectServerInfo {
    pub running: bool,
    pub origin: String,
    pub port: u16,
    /// 浏览器扩展最近一次连上来的时刻（epoch ms）；None = 从未连过——
    /// 设置页据此区分「插件没装」与「采集服务没起来」。
    pub extension_seen_at_ms: Option<u64>,
}

// ── 启动 ────────────────────────────────────────────────────────────────

/// 启动回环采集服务；绑失败只记日志并托管 running=false 的状态（设置卡
/// 展示未运行），不影响应用其余功能。端口 0 = 临时端口，仅供测试隔离。
pub fn spawn<R: Runtime>(app: &AppHandle<R>) {
    let token = ensure_token(app);
    *COLLECT_TOKEN.write().unwrap() = token;
    let port: u16 = db::get_setting_sync(app, PORT_KEY)
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let extension_seen_at_ms = db::get_setting_sync(app, SEEN_KEY)
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0);
    let (state, listener) = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => {
            let address = listener.local_addr().expect("local_addr of bound listener");
            log::info!("[collect] listening on http://{address}");
            (
                CollectState {
                    origin: format!("http://{}", address),
                    port: address.port(),
                    extension_seen_at_ms: AtomicU64::new(extension_seen_at_ms),
                },
                Some(listener),
            )
        }
        Err(error) => {
            log::warn!(
                "[collect] 端口 {port} 绑定失败，浏览器扩展采集不可用（可在设置里换端口）: {error}"
            );
            (
                CollectState {
                    origin: String::new(),
                    port,
                    extension_seen_at_ms: AtomicU64::new(extension_seen_at_ms),
                },
                None,
            )
        }
    };
    app.manage(state);
    let Some(listener) = listener else { return };

    let app = app.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let app = app.clone();
                    std::thread::spawn(move || {
                        let _ = handle_connection(stream, &app);
                    });
                }
                Err(error) => log::warn!("[collect] accept 失败: {error}"),
            }
        }
    });
}

/// 读取（必要时生成）采集口令。落库为封存形态；解封失败（换机/换账户的
/// 库）按「需重新配对」处理，直接换新口令。
fn ensure_token<R: Runtime>(app: &AppHandle<R>) -> String {
    let stored = db::get_setting_sync(app, TOKEN_KEY).unwrap_or_default();
    if !stored.is_empty() {
        match crate::infra::secret::open(&stored) {
            Ok(token) if !token.is_empty() => return token,
            Ok(_) => log::warn!("[collect] 落库口令为空，重新生成"),
            Err(_) => log::warn!("[collect] 口令解封失败（本机密钥不可用），已重新生成"),
        }
    }
    let token = uuid::Uuid::new_v4().to_string();
    match crate::infra::secret::seal(&token) {
        Ok(sealed) => {
            if let Err(error) = db::set_setting_inner(app, TOKEN_KEY, &sealed) {
                log::warn!("[collect] 口令落库失败（重启后扩展需重新配对）: {error}");
            }
        }
        Err(error) => log::warn!("[collect] 口令封存失败（重启后扩展需重新配对）: {error}"),
    }
    token
}

// ── HTTP 层 ──────────────────────────────────────────────────────────────

fn handle_connection<R: Runtime>(stream: TcpStream, app: &AppHandle<R>) -> std::io::Result<()> {
    let mut request_line = String::new();
    let (query_string, authorization, origin, body) = {
        let mut reader = BufReader::new(&stream);
        reader.read_line(&mut request_line)?;
        let mut content_length = 0_usize;
        let mut authorization = String::new();
        let mut origin = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            let trimmed = line.trim_end();
            if trimmed.is_empty() {
                break;
            }
            if let Some((name, value)) = trimmed.split_once(':') {
                let name = name.trim().to_ascii_lowercase();
                if name == "content-length" {
                    content_length = value.trim().parse().unwrap_or(0);
                } else if name == "authorization" {
                    authorization = value.trim().to_string();
                } else if name == "origin" {
                    origin = value.trim().to_string();
                }
            }
        }
        if content_length > MAX_BODY {
            return write_simple_response(&stream, 400, "Body Too Large");
        }
        let mut body = vec![0_u8; content_length];
        reader.read_exact(&mut body)?;
        drop(reader);
        (request_line, authorization, origin, body)
    };

    let mut parts = query_string.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let params = parse_query(query);

    // 请求级留痕（口令不入日志）：支持现场排障——「扩展提交了却没反应」
    // 类问题靠这条线区分「请求没到」与「请求被拒」。
    log::info!("[collect] 请求 {method} {path}");

    // CORS：扩展 service worker 带 host_permissions 的 fetch 本不需要，
    // 显式回应让网页上下文的探测调用也能工作；回环 + token 的安全边界
    // 不受影响。
    if method == "OPTIONS" {
        return write_cors(&stream, 204);
    }

    // 免口令段（来源门禁）：/collect/hello（扩展自动配对握手）与
    // /collect/local（本机右键整理转发）。网页的 cross-origin fetch 必带
    // web Origin（浏览器禁止伪造 Origin 头），命中即 403——口令与入库
    // 面都不暴露给任何网页；扩展 SW（chrome-extension:// Origin 或无
    // Origin）与本机进程（无 Origin）放行。
    let origin_ok = origin.is_empty() || origin.starts_with("chrome-extension://");
    if (method == "GET" && path == "/collect/hello") || (method == "POST" && path == "/collect/local") {
        if !origin_ok {
            log::info!("[collect] 403 拒绝 {method} {path}（web 来源不参与免口令端点）");
            return write_simple_response(&stream, 403, "Forbidden");
        }
        match (method, path) {
            ("GET", _) => {
                log::info!("[collect] hello 握手成功（扩展自动配对）");
                if origin.starts_with("chrome-extension://") {
                    note_extension_seen(app);
                }
                return write_json(
                    &stream,
                    200,
                    &serde_json::json!({
                        "ok": true,
                        "name": "mofang",
                        "version": env!("CARGO_PKG_VERSION"),
                        "port": app.state::<CollectState>().port,
                        "token": current_token(),
                    })
                    .to_string(),
                );
            }
            ("POST", _) => {
                let parsed: Result<LocalImportReq, _> = serde_json::from_slice(&body);
                let Ok(request) = parsed else {
                    return write_json(&stream, 400, &serde_json::json!({ "error": "请求体不是合法 JSON" }).to_string());
                };
                if request.paths.is_empty() {
                    return write_json(&stream, 400, &serde_json::json!({ "error": "缺少文件路径" }).to_string());
                }
                let mut imported: Vec<String> = Vec::new();
                let mut failed: Vec<serde_json::Value> = Vec::new();
                for path in &request.paths {
                    match db::import_file_into_library_opts(app, path, request.group.trim(), "") {
                        Ok((relative, kind, _)) => {
                            log::info!("[collect] 本机右键入库 {path} → {relative} kind={kind}");
                            imported.push(relative);
                        }
                        Err(error) => {
                            log::warn!("[collect] 本机右键入库失败 {path}: {error}");
                            failed.push(serde_json::json!({ "path": path, "error": error }));
                        }
                    }
                }
                if !imported.is_empty() {
                    // import 内部已 settle + bump 修订号；补事件让资源页即时刷新。
                    let _ = app.emit("resource-groups-changed", ());
                }
                return write_json(
                    &stream,
                    200,
                    &serde_json::json!({ "ok": true, "imported": imported, "failed": failed }).to_string(),
                );
            }
            _ => unreachable!("上面已按 method+path 收窄"),
        }
    }

    // 鉴权：query `token` 或 `Authorization: Bearer <token>` 二选一命中。
    let token = current_token();
    let authorized = params.get("token").map(String::as_str) == Some(token.as_str())
        || authorization == format!("Bearer {token}");
    if !authorized {
        log::info!("[collect] 403 拒绝 {method} {path}（口令不符或未配对）");
        return write_simple_response(&stream, 403, "Forbidden");
    }
    // 走到这里的请求都验过了口令，而口令只有扩展经握手拿得到——带不带
    // Origin 都算「插件装好了」的证据（见 note_extension_seen）。
    if origin_ok {
        note_extension_seen(app);
    }

    match (method, path) {
        ("GET", "/collect/ping") => write_json(
            &stream,
            200,
            &serde_json::json!({
                "ok": true,
                "name": "mofang",
                "version": env!("CARGO_PKG_VERSION"),
            })
            .to_string(),
        ),
        ("GET", "/collect/groups") => match db::get_resource_groups_inner(app) {
            Ok(groups) => write_json(&stream, 200, &serde_json::json!({ "groups": groups }).to_string()),
            Err(error) => write_json(&stream, 500, &serde_json::json!({ "error": error }).to_string()),
        },
        ("GET", "/collect/recent") => {
            let tasks: Vec<CollectTask> = recent_tasks().into_iter().take(20).collect();
            write_json(&stream, 200, &serde_json::json!({ "tasks": tasks }).to_string())
        }
        ("POST", "/collect/submit") => {
            let parsed: Result<CollectSubmitReq, _> = serde_json::from_slice(&body);
            let Ok(request) = parsed else {
                return write_json(
                    &stream,
                    400,
                    &serde_json::json!({ "error": "请求体不是合法 JSON" }).to_string(),
                );
            };
            match create_task(app, request) {
                Ok(task) => write_json(
                    &stream,
                    200,
                    &serde_json::json!({ "taskId": task.task_id }).to_string(),
                ),
                // 命令侧错误带 [code:…] 前缀供前端解析器；HTTP 侧剥掉前缀
                // 只给扩展人话（码是前端契约，扩展不需要）。
                Err(error) => write_json(
                    &stream,
                    400,
                    &serde_json::json!({ "error": strip_code_prefix(&error) }).to_string(),
                ),
            }
        }
        // 划词/链接直写：content 为 UTF-8 文本（.txt 摘记或 .url 书签），
        // 小文件同步落库即可，不走下载任务链。
        ("POST", "/collect/note") => {
            let parsed: Result<CollectNoteReq, _> = serde_json::from_slice(&body);
            let Ok(request) = parsed else {
                return write_json(
                    &stream,
                    400,
                    &serde_json::json!({ "error": "请求体不是合法 JSON" }).to_string(),
                );
            };
            match create_note(app, request) {
                Ok(relative) => {
                    let _ = app.emit("resource-groups-changed", ());
                    write_json(&stream, 200, &serde_json::json!({ "path": relative }).to_string())
                }
                Err(error) => write_json(
                    &stream,
                    400,
                    &serde_json::json!({ "error": strip_code_prefix(&error) }).to_string(),
                ),
            }
        }
        _ => write_simple_response(&stream, 404, "Not Found"),
    }
}

/// 记一笔「插件连上来了」：扩展 Origin 的握手，与任何验过口令的请求。
/// 无 Origin 的握手不算——放行它只为兼容本机进程，网页的 no-cors 探测
/// 同样打得通，证明不了装了插件；而带口令的无 Origin 请求要算：部分
/// 环境下 service worker 的 fetch 不带 Origin，只认握手会让「已装好」
/// 永远判不出来，安装引导赖着不走。时间戳内存 + 落库：扩展 service
/// worker 长期休眠，重启应用后不能把「装过」忘掉。首次检测到时 emit
/// `collect-extension-seen`，设置页的安装引导当场翻成「已连接」。
fn note_extension_seen<R: Runtime>(app: &AppHandle<R>) {
    let Some(state) = app.try_state::<CollectState>() else { return };
    let now = now_ms();
    let first = state.extension_seen_at_ms.swap(now, Ordering::Relaxed) == 0;
    if let Err(error) = db::set_setting_inner(app, SEEN_KEY, &now.to_string()) {
        log::warn!("[collect] 插件检测时间落库失败（重启后安装引导会重现）: {error}");
    }
    if first {
        log::info!("[collect] 首次检测到浏览器扩展");
        let _ = app.emit("collect-extension-seen", ());
    }
}

fn write_cors(mut stream: &TcpStream, status: u16) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Length: 0\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nConnection: close\r\n\r\n",
        status_text(status)
    );
    stream.write_all(head.as_bytes()).and_then(|_| stream.flush())
}

fn write_json(mut stream: &TcpStream, status: u16, body: &str) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\nConnection: close\r\n\r\n{body}",
        status_text(status),
        body.len()
    );
    stream.write_all(head.as_bytes()).and_then(|_| stream.flush())
}

fn status_text(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

/// HTTP 响应剥 `[code:…]` 前缀：码是前端解析器的契约，扩展只需要人话。
fn strip_code_prefix(message: &str) -> String {
    if let Some(rest) = message.strip_prefix("[code:") {
        if let Some(position) = rest.find("] ") {
            return rest[position + 2..].to_string();
        }
    }
    message.to_string()
}

// ── 任务编排 ─────────────────────────────────────────────────────────────

/// 本机右键整理的转发请求体（--shell-collect → /collect/local）。
#[derive(serde::Deserialize)]
pub struct LocalImportReq {
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub group: String,
}

#[derive(serde::Deserialize)]
pub struct CollectSubmitReq {
    pub url: String,
    #[serde(default)]
    pub referer: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub to_clipboard: bool,
}

/// 提交即校验 + 建任务 + 起下载线程。Err 已带 [code:…] 前缀（命令侧直返，
/// HTTP 侧剥前缀）。
pub(crate) fn create_task<R: Runtime>(
    app: &AppHandle<R>,
    request: CollectSubmitReq,
) -> Result<CollectTask, String> {
    let url = request.url.trim().to_string();
    if url.starts_with("blob:") || !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(crate::infra::error_code::user_error(
            codes::COLLECT_URL_UNSUPPORTED,
            "仅支持 http(s) 直链与 m3u8/mpd 清单地址",
        ));
    }
    let task = CollectTask {
        task_id: uuid::Uuid::new_v4().to_string(),
        referer: request.referer.trim().to_string(),
        filename: sanitize_filename(&request.filename).unwrap_or_else(|| default_filename(&url)),
        group: request.group.trim().trim_matches(['/', '\\']).to_string(),
        to_clipboard: request.to_clipboard,
        url: url.clone(),
        state: "running".to_string(),
        phase: "下载中".to_string(),
        received: 0,
        total: 0,
        error: String::new(),
        result_path: String::new(),
        finished_at_ms: 0,
    };
    log::info!("[collect] 任务开始 {} group={} file={}", task.task_id, task.group, task.filename);
    let spawned = task.clone();
    push_task(task.clone());
    let handle = app.clone();
    std::thread::spawn(move || run_task(handle, spawned));
    Ok(task)
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum Source {
    Direct,
    Playlist,
}

#[derive(serde::Deserialize)]
pub struct CollectNoteReq {
    pub content: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub group: String,
}

/// 划词摘记 / 链接书签直写入库：content 为 UTF-8 文本，filename 只允许
/// .txt / .url 两种扩展名（缺省补 .txt）。同步小文件，不走任务链。
pub(crate) fn create_note<R: Runtime>(
    app: &AppHandle<R>,
    request: CollectNoteReq,
) -> Result<String, String> {
    let mut filename = sanitize_filename(&request.filename)
        .unwrap_or_else(|| default_filename("https://note.local/"));
    if !crate::media::media_kind::is_note_extension(&filename) {
        filename.push_str(".txt");
    }
    // 临时文件必须带最终扩展名：copy_into_library_at 以源扩展名定名；
    // base_name 同样按契约剥掉扩展名（双重 .txt.txt 的教训）。
    let extension = match filename.rfind('.') {
        Some(position) => filename[position..].to_string(),
        None => ".txt".to_string(),
    };
    let base_name = match filename.rfind('.') {
        Some(position) if position > 0 => filename[..position].to_string(),
        _ => filename.clone(),
    };
    let temp = std::env::temp_dir().join(format!("mofang-note-{}{extension}", uuid::Uuid::new_v4()));
    std::fs::write(&temp, request.content.as_bytes())
        .map_err(|error| format!("临时文件写入失败: {error}"))?;
    let result = db::import_file_into_library_opts(
        app,
        temp.to_string_lossy().as_ref(),
        request.group.trim(),
        &base_name,
    );
    let _ = std::fs::remove_file(&temp);
    let (relative, _, _) = result?;
    log::info!("[collect] 摘记入库 → {relative}");
    Ok(relative)
}

/// URL 分类：m3u8/m3u/mpd 清单走 ffmpeg，其余按直链下载（判定在
/// media_kind.rs，守卫规则 8 集中扩展名 ends_with）。
fn classify(url: &str) -> Source {
    if crate::media::media_kind::is_playlist_url(url) {
        Source::Playlist
    } else {
        Source::Direct
    }
}

/// 直链：reqwest 带 Referer/UA 流式落临时文件，返回临时路径。
fn download_direct<R: Runtime>(
    app: &AppHandle<R>,
    task: &mut CollectTask,
) -> Result<PathBuf, String> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .map_err(|error| format!("HTTP 客户端构建失败: {error}"))?;
    let url = task.url.clone();
    let referer = task.referer.clone();

    let mut response = tauri::async_runtime::block_on(async {
        let mut request = client.get(&url);
        if !referer.is_empty() {
            request = request.header("Referer", &referer);
        }
        request.send().await
    })
    .map_err(|error| format!("连接失败: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP {}（站点拒绝或链接失效）", status.as_u16()));
    }
    task.total = response.content_length().unwrap_or(0);
    let content_type = content_type_of(&response);
    update_task(app, &task.task_id, |slot| slot.total = task.total);

    let extension = pick_extension(&task.url, &task.filename, &content_type);
    let temp = std::env::temp_dir().join(format!("mofang-collect-{}{}", task.task_id, extension));
    let mut file = std::fs::File::create(&temp).map_err(|error| format!("临时文件创建失败: {error}"))?;
    let mut last_emit = Instant::now();
    loop {
        let chunk = tauri::async_runtime::block_on(response.chunk()).map_err(|error| {
            let _ = std::fs::remove_file(&temp);
            format!("下载中断: {error}")
        })?;
        let Some(chunk) = chunk else { break };
        file.write_all(&chunk).map_err(|error| {
            let _ = std::fs::remove_file(&temp);
            format!("临时文件写入失败: {error}")
        })?;
        task.received += chunk.len() as u64;
        // 节流：进度事件 300ms 一发，避免小 chunk 刷爆 IPC。
        if last_emit.elapsed() >= Duration::from_millis(300) {
            last_emit = Instant::now();
            let received = task.received;
            update_task(app, &task.task_id, |slot| slot.received = received);
        }
    }
    file.flush().ok();
    drop(file);
    Ok(temp)
}

/// 清单（m3u8/mpd）：ffmpeg 直拉转 mp4（-c copy 不重编码）。首次失败且
/// stderr 提示 aac_adtstoasc 时补位流滤镜重试一次（TS→MP4 的 AAC 封装）。
fn transmux_playlist<R: Runtime>(
    app: &AppHandle<R>,
    task: &mut CollectTask,
) -> Result<PathBuf, String> {
    let ffmpeg = crate::media::canvas_media::resolve_ffmpeg(app)?;
    let temp = std::env::temp_dir().join(format!("mofang-collect-{}.mp4", task.task_id));
    let _ = std::fs::remove_file(&temp);

    task.phase = "合流中".to_string();
    update_task(app, &task.task_id, |slot| slot.phase = "合流中".to_string());

    let run = |with_bsf: bool| -> Result<String, String> {
        let mut command = crate::media::canvas_media::spawn_ffmpeg(&ffmpeg);
        command.arg("-hide_banner").arg("-loglevel").arg("info");
        if !task.referer.is_empty() {
            command.arg("-headers").arg(format!("Referer: {}\r\n", task.referer));
        }
        command
            .arg("-protocol_whitelist")
            .arg("file,http,https,tcp,tls,crypto");
        command.arg("-i").arg(&task.url);
        command.arg("-c").arg("copy");
        if with_bsf {
            command.arg("-bsf:a").arg("aac_adtstoasc");
        }
        command
            .arg("-f")
            .arg("mp4")
            .arg("-movflags")
            .arg("+faststart")
            .arg(&temp);
        let output = command
            .output()
            .map_err(|error| format!("ffmpeg 启动失败: {error}"))?;
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if output.status.success() && temp.is_file() {
            Ok(stderr)
        } else {
            Err(last_lines(&stderr))
        }
    };

    let _stderr = match run(false) {
        Ok(stderr) => stderr,
        Err(first) => {
            let _ = std::fs::remove_file(&temp);
            if first.contains("aac_adtstoasc") {
                run(true).map_err(|second| format!("转封装失败: {second}"))?
            } else {
                return Err(format!("转封装失败: {first}"));
            }
        }
    };
    Ok(temp)
}

/// 当前 epoch 毫秒（任务落定时间戳用；时钟回拨兜底 0）。
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn run_task<R: Runtime>(app: AppHandle<R>, mut task: CollectTask) {    let outcome = (|| -> Result<(String, String), String> {
        let temp = match classify(&task.url) {
            Source::Direct => download_direct(&app, &mut task)?,
            Source::Playlist => transmux_playlist(&app, &mut task)?,
        };
        // 文件名缺扩展名时按临时文件补（media_kind 按扩展名判型）。
        let final_name = ensure_extension(&task.filename, &temp);
        task.phase = "入库中".to_string();
        update_task(&app, &task.task_id, |slot| slot.phase = "入库中".to_string());
        // import 的契约是 base_name 不带扩展名（源文件扩展名由它自己补），
        // 这里剥掉最后一节；「名.字.真扩展」的怪名会丢一节，消毒后可接受。
        let base_name = match final_name.rfind('.') {
            Some(position) if position > 0 => final_name[..position].to_string(),
            _ => final_name.clone(),
        };
        let (relative, kind, _) =
            db::import_file_into_library_opts(&app, temp.to_string_lossy().as_ref(), &task.group, &base_name)?;
        let _ = std::fs::remove_file(&temp);
        Ok((relative, kind))
    })();
    match outcome {
        Ok((relative, kind)) => {
            log::info!("[collect] 任务入库 {} → {} kind={}", task.task_id, relative, kind);
            if task.to_clipboard {
                let absolute = db::get_resource_library_dir(&app).join(&relative);
                let copied = if kind == "image" {
                    crate::clipboard::paste::write_stored_image(&app, absolute.to_string_lossy().as_ref())
                } else {
                    crate::clipboard::paste::write_file_list(&[absolute])
                };
                if let Err(error) = copied {
                    log::warn!("[collect] 复制到剪贴板失败（入库不受影响）: {error}");
                }
            }
            update_task(&app, &task.task_id, |slot| {
                slot.state = "done".to_string();
                slot.phase = "已完成".to_string();
                slot.result_path = relative;
                // 小文件整段落盘也从未触发过节流进度事件，快照 received
                // 停在 0——终态即下载完毕，按 total 补齐（total 未知保持）。
                if slot.total > 0 {
                    slot.received = slot.total;
                }
                slot.finished_at_ms = now_ms();
            });
            // 入库已完成 settle + bump 修订号（import 内部）；这里补事件让
            // 资源页/径向菜单即时刷新，不必等 10s 心跳对账。
            let _ = app.emit("resource-groups-changed", ());
        }
        Err(error) => {
            log::warn!("[collect] 任务失败 {}: {error}", task.task_id);
            update_task(&app, &task.task_id, |slot| {
                slot.state = "failed".to_string();
                slot.phase = "失败".to_string();
                slot.error = error;
                slot.finished_at_ms = now_ms();
            });
        }
    }
}

// ── 任务存储与事件 ───────────────────────────────────────────────────────

fn push_task(task: CollectTask) {
    let mut tasks = TASKS.lock().unwrap();
    tasks.insert(0, task);
    if tasks.len() > TASK_CAP {
        // 优先淘汰最早的已结束任务；全在跑时保新弃旧。
        if let Some(position) = tasks[1..].iter().rposition(|task| task.state != "running") {
            tasks.remove(position + 1);
        } else {
            tasks.pop();
        }
    }
}

fn update_task<R: Runtime>(app: &AppHandle<R>, task_id: &str, apply: impl FnOnce(&mut CollectTask)) {
    let snapshot = {
        let mut tasks = TASKS.lock().unwrap();
        let Some(slot) = tasks.iter_mut().find(|task| task.task_id == task_id) else {
            return;
        };
        apply(slot);
        slot.clone()
    };
    let _ = app.emit("collect-task-progress", &snapshot);
}

pub(crate) fn recent_tasks() -> Vec<CollectTask> {
    TASKS.lock().unwrap().clone()
}

// ── 命名与分类工具 ───────────────────────────────────────────────────────

/// 文件名消毒：去路径分隔与非法字符、去首尾空白点、限长。None = 没剩下
/// 任何有效字符，调用方改用 default_filename。
fn sanitize_filename(raw: &str) -> Option<String> {
    let mut cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .collect();
    cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        return None;
    }
    if cleaned.chars().count() > 120 {
        cleaned = cleaned.chars().take(120).collect();
    }
    Some(cleaned)
}

/// URL 兜底名：取路径末段（去扩展名），空则时间戳名。
fn default_filename(url: &str) -> String {
    let bare = url.split(['?', '#']).next().unwrap_or(url);
    let stem = bare.rsplit('/').find(|segment| !segment.is_empty()).unwrap_or("");
    let stem = stem.strip_suffix(".html").unwrap_or(stem);
    let stem = percent_decode(stem.split('.').next().unwrap_or(stem));
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    sanitize_filename(&stem).unwrap_or_else(|| format!("采集-{}", now.as_secs()))
}

/// 扩展名三级来源：URL 路径末段 → 文件名 → Content-Type 映射（带点，如
/// ".mp4"）；取不到回落 ".bin"。清单任务由 ffmpeg 固定产出 mp4，不走这里。
fn pick_extension(url: &str, filename: &str, content_type: &str) -> String {
    let plausible = |ext: &str| {
        !ext.is_empty()
            && ext.len() <= 5
            && ext.bytes().all(|byte| byte.is_ascii_alphanumeric())
    };
    let bare = url.split(['?', '#']).next().unwrap_or(url);
    let last_segment = bare.rsplit('/').next().unwrap_or("");
    if let Some(dot) = last_segment.rfind('.') {
        let ext = last_segment[dot + 1..].to_ascii_lowercase();
        if plausible(&ext) {
            return format!(".{ext}");
        }
    }
    if let Some(dot) = filename.rfind('.') {
        let ext = filename[dot + 1..].to_ascii_lowercase();
        if plausible(&ext) {
            return format!(".{ext}");
        }
    }
    match content_type {
        "image/jpeg" => ".jpg",
        "image/png" => ".png",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "video/mp4" => ".mp4",
        "video/webm" => ".webm",
        "audio/mpeg" => ".mp3",
        "audio/mp4" => ".m4a",
        "text/plain" => ".txt",
        _ => ".bin",
    }
    .to_string()
}

fn content_type_of(response: &reqwest::Response) -> String {
    response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(';').next().unwrap_or("").trim().to_ascii_lowercase())
        .unwrap_or_default()
}

fn ensure_extension(filename: &str, temp: &PathBuf) -> String {
    if filename.contains('.') {
        return filename.to_string();
    }
    match temp.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if !ext.is_empty() => format!("{filename}.{ext}"),
        _ => filename.to_string(),
    }
}

fn last_lines(stderr: &str) -> String {
    let lines: Vec<&str> = stderr.lines().filter(|line| !line.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(3);
    lines[start..].join(" | ")
}

// ── 命令 ─────────────────────────────────────────────────────────────────

/// 采集服务状态（设置卡「浏览器扩展」）：连接状态、端口，以及插件连上
/// 过没有。口令不出命令层——配对已全自动（扩展经 /collect/hello 自取），
/// 无 UI 需要它。
#[tauri::command]
pub fn get_collect_server_info(state: tauri::State<'_, CollectState>) -> CollectServerInfo {
    let seen = state.extension_seen_at_ms.load(Ordering::Relaxed);
    CollectServerInfo {
        running: !state.origin.is_empty(),
        origin: state.origin.clone(),
        port: state.port,
        extension_seen_at_ms: (seen != 0).then_some(seen),
    }
}

/// 应用内手动提交采集（粘贴 URL 直接入库），与扩展同一条任务链。
#[tauri::command]
pub fn collect_submit_manual(
    app: AppHandle,
    url: String,
    filename: Option<String>,
    group: Option<String>,
    to_clipboard: Option<bool>,
) -> Result<serde_json::Value, String> {
    let request = CollectSubmitReq {
        url,
        referer: String::new(),
        filename: filename.unwrap_or_default(),
        group: group.unwrap_or_default(),
        to_clipboard: to_clipboard.unwrap_or(false),
    };
    let task = create_task(&app, request)?;
    Ok(serde_json::json!({ "taskId": task.task_id }))
}

/// 最近采集任务（内存历史，供设置卡/浮窗展示）。
#[tauri::command]
pub fn collect_recent_tasks() -> Vec<CollectTask> {
    recent_tasks()
}

// ── 测试 ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod collect_unit_tests {
    use super::{classify, default_filename, sanitize_filename, Source};

    #[test]
    fn classify_routes_manifests_to_playlist() {
        assert_eq!(classify("https://cdn.example.com/live/index.m3u8?sign=abc"), Source::Playlist);
        assert_eq!(classify("https://cdn.example.com/video/manifest.mpd"), Source::Playlist);
        assert_eq!(classify("https://cdn.example.com/video/clip.M3U8"), Source::Playlist);
        assert_eq!(classify("https://cdn.example.com/video/clip.mp4?token=x"), Source::Direct);
        assert_eq!(classify("https://example.com/page.m3u8fake"), Source::Direct);
    }

    #[test]
    fn sanitize_strips_path_and_illegal_chars() {
        assert_eq!(sanitize_filename("  海边日落.mp4 "), Some("海边日落.mp4".to_string()));
        assert_eq!(
            sanitize_filename("a/b\\c:d*e?f\"g<h>i|j"),
            Some("abcdefghij".to_string())
        );
        assert_eq!(sanitize_filename("。。。"), Some("。。。".to_string()));
        // 纯点与空串都判无效，交由 default_filename 兜底。
        assert_eq!(sanitize_filename("..."), None);
        assert_eq!(sanitize_filename("   "), None);
        let long = "长".repeat(200);
        assert_eq!(sanitize_filename(&long).map(|value| value.chars().count()), Some(120));
    }

    #[test]
    fn default_filename_falls_back_to_stem_or_timestamp() {
        assert_eq!(
            default_filename("https://cdn.example.com/v/海边日落.mp4?sign=1"),
            "海边日落"
        );
        assert_eq!(default_filename("https://example.com/watch/8814"), "8814");
        // 域名根路径同样按「去点后末段」处理，落 "example"。
        assert_eq!(default_filename("https://example.com/"), "example");
    }

    #[test]
    fn pick_extension_prefers_url_then_name_then_content_type() {
        use super::pick_extension;
        assert_eq!(pick_extension("https://a.com/v/x.mp4?t=1", "任意", "video/mp4"), ".mp4");
        assert_eq!(pick_extension("https://a.com/v/x", "落日.PNG", ""), ".png");
        assert_eq!(pick_extension("https://a.com/v/x", "无扩展", "image/jpeg"), ".jpg");
        assert_eq!(pick_extension("https://a.com/v/x", "", "application/octet-stream"), ".bin");
        // URL 扩展过长（查询串误当扩展）不可信，落到文件名/类型。
        assert_eq!(pick_extension("https://a.com/go?target=x.jpeg", "p.png", ""), ".png");
    }
}

#[cfg(test)]
mod collect_http_tests {
    use super::{current_token, recent_tasks, spawn, CollectState, SEEN_KEY};
    use crate::db::{ensure_schema, DbState};
    use std::io::{Read, Write};
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tauri::Manager;

    /// 触碰进程级全局（COLLECT_TOKEN / TASKS）的测试串行执行，同
    /// media_server 授权测试的 AUTH_TEST_SEQ 惯例。
    static COLLECT_TEST_SEQ: Mutex<()> = Mutex::new(());

    fn http_request(origin: &str, method: &str, target: &str, body: Option<&str>) -> (u16, String) {
        let address = origin.trim_start_matches("http://");
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        let mut head = format!("{method} {target} HTTP/1.1\r\nHost: {address}\r\n");
        if let Some(body) = body {
            head.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        head.push_str("Connection: close\r\n\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        if let Some(body) = body {
            stream.write_all(body.as_bytes()).unwrap();
        }
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let split = raw
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("响应缺少头部结束标记");
        let head = String::from_utf8_lossy(&raw[..split]).to_string();
        let status: u16 = head
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let body = String::from_utf8_lossy(&raw[split + 4..]).to_string();
        (status, body)
    }

    /// 每个测试独立 mock_app + 内存库 + 临时资源库 + 临时端口（collect_port=0）。
    /// App 必须留在测试函数作用域（与 media_server 测试同款姿势）。
    fn setup(library: &PathBuf) -> (tauri::AppHandle<tauri::test::MockRuntime>, String, String) {
        setup_with(library, &[])
    }

    /// 同 setup，另可预置 settings 键值（模拟「上一个实例落下的状态」）。
    fn setup_with(
        library: &PathBuf,
        settings: &[(&str, &str)],
    ) -> (tauri::AppHandle<tauri::test::MockRuntime>, String, String) {
        let app = tauri::test::mock_app();
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        ensure_schema(&conn).unwrap();
        app.manage(DbState { conn: Mutex::new(conn) });
        {
            let handle = app.handle().clone();
            let state = handle.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            let library = library.to_string_lossy().into_owned();
            let preset = [
                ("resource_library_path", library.as_str()),
                ("collect_port", "0"),
            ];
            for (key, value) in preset.iter().chain(settings) {
                conn.execute(
                    "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                    rusqlite::params![key, value],
                )
                .unwrap();
            }
        }
        spawn(app.handle());
        let origin = app.state::<CollectState>().origin.clone();
        (app.handle().clone(), origin, current_token())
    }

    /// 带自定义 Origin 头的原始请求：http_request 不带 Origin，握手门禁
    /// 用例要靠它区分「扩展 / 网页 / 本机进程」三种来源。
    fn http_request_raw(
        address: &str,
        origin_header: Option<&str>,
        method: &str,
        target: &str,
        body: Option<&str>,
    ) -> (u16, String) {
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        let mut head = format!("{method} {target} HTTP/1.1\r\nHost: {address}\r\n");
        if let Some(value) = origin_header {
            head.push_str(&format!("Origin: {value}\r\n"));
        }
        if let Some(payload) = body {
            head.push_str("Content-Type: application/json\r\n");
            head.push_str(&format!("Content-Length: {}\r\n", payload.len()));
        }
        head.push_str("Connection: close\r\n\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        if let Some(payload) = body {
            stream.write_all(payload.as_bytes()).unwrap();
        }
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let status: u16 = String::from_utf8_lossy(&raw[..split])
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        (status, String::from_utf8_lossy(&raw[split + 4..]).to_string())
    }

    /// hello 握手来源门禁 + /collect/local 本机导入：
    /// ① 无 Origin（本机进程）与 chrome-extension Origin 放行并回口令；
    /// ② web Origin（https://）403 且响应不含口令（浏览器禁止伪造 Origin，
    ///    网页的 drive-by 拿不到自动配对面）；
    /// ③ local 把磁盘文件复制入库并回 imported 清单；web 来源同样拒绝。
    #[test]
    fn hello_origin_gate_and_local_import() {
        let _seq = COLLECT_TEST_SEQ.lock().unwrap_or_else(|e| e.into_inner());
        let library = std::env::temp_dir().join(format!("mofang-collect-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        let (_app, origin, token) = setup(&library);
        let address = origin.trim_start_matches("http://");

        // 原始请求助手：http_request 不带 Origin 头，走带 Origin 的原始版。
        let send = |origin_header: Option<&str>, method: &str, target: &str, body: Option<&str>| {
            http_request_raw(address, origin_header, method, target, body)
        };

        // ① 无 Origin：hello 放行并回口令（本机进程 / 部分扩展 SW 不带 Origin）。
        let (status, body) = send(None, "GET", "/collect/hello", None);
        assert_eq!(status, 200, "无 Origin hello 应放行: {body}");
        assert!(body.contains(&token), "hello 应回口令供自动配对");
        // ② chrome-extension Origin：放行。
        let (status, _) = send(Some("chrome-extension://akkmopankmolledfajbgpiiddjjjmjko"), "GET", "/collect/hello", None);
        assert_eq!(status, 200, "扩展 Origin hello 应放行");
        // ③ web Origin：403 且不含口令。
        let (status, body) = send(Some("https://evil.example"), "GET", "/collect/hello", None);
        assert_eq!(status, 403, "web 来源 hello 应拒绝");
        assert!(!body.contains(&token), "拒绝响应不得含口令");

        // ④ /collect/local（无 Origin）：复制入库并回 imported。
        let content = "本地右键整理的内容";
        let source = std::env::temp_dir().join(format!("shell-import-{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&source, content).unwrap();
        let payload = serde_json::json!({ "paths": [source.to_string_lossy()] }).to_string();
        let (status, body) = send(None, "POST", "/collect/local", Some(&payload));
        assert_eq!(status, 200, "local 导入应成功: {body}");
        assert!(body.contains("\"imported\""), "应返回入库清单: {body}");
        let copy = library
            .read_dir()
            .unwrap()
            .filter_map(|entry| entry.ok())
            .find(|entry| entry.file_name().to_string_lossy().starts_with("shell-import-"))
            .expect("库里应有导入副本");
        assert_eq!(std::fs::read(copy.path()).unwrap(), content.as_bytes(), "副本内容应逐字节一致");
        let _ = std::fs::remove_file(&source);
        // ⑤ web 来源的 local 也拒绝（防 drive-by 写库）。
        let (status, _) = send(Some("https://evil.example"), "POST", "/collect/local", Some(&payload));
        assert_eq!(status, 403, "web 来源 local 应拒绝");
        let _ = std::fs::remove_dir_all(&library);
    }

    /// 「插件连上来过」信号：
    /// ① 初始为 None；
    /// ② web 来源的握手被拒、无 Origin 的握手放行——都不算证据（无 Origin
    ///    的握手可能是网页的 no-cors 探测）；
    /// ③ 扩展 Origin 的握手即置位；
    /// ④ 无 Origin 但带口令的请求同样置位——部分环境下 service worker 的
    ///    fetch 不带 Origin，只认握手会让安装引导赖着不走；
    /// ⑤ 时间戳落库，并在新实例启动时恢复（重启后插件没来握手，仍是「装过」）。
    #[test]
    fn extension_seen_marks_only_real_extension_contact() {
        let _seq = COLLECT_TEST_SEQ.lock().unwrap_or_else(|e| e.into_inner());
        let library = std::env::temp_dir().join(format!("mofang-collect-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        let (app, origin, _token) = setup(&library);
        let address = origin.trim_start_matches("http://").to_string();
        let seen = |app: &tauri::AppHandle<tauri::test::MockRuntime>| {
            super::get_collect_server_info(app.state()).extension_seen_at_ms
        };
        let hello = |origin_header: Option<&str>| http_request_raw(&address, origin_header, "GET", "/collect/hello", None).0;

        // ① 初始：从未。
        assert_eq!(seen(&app), None);
        // ② 网页来源被拒；无 Origin 的握手放行但不置位。
        assert_eq!(hello(Some("https://evil.example")), 403);
        assert_eq!(hello(None), 200);
        assert_eq!(seen(&app), None, "无 Origin 的握手证明不了装了插件");
        // ③ 扩展 Origin 握手：置位。
        assert_eq!(hello(Some("chrome-extension://akkmopankmolledfajbgpiiddjjjmjko")), 200);
        let first = seen(&app).expect("扩展握手后应置位");
        assert!(first > 0, "检测时刻应为 epoch ms");
        // 再来一次只刷新时间，不改语义。
        assert!(seen(&app).is_some());

        // ④ 另起一个实例：带口令的无 Origin 请求同样置位。
        let (app_fetched, origin_fetched, token_fetched) = setup(&library);
        assert_eq!(seen(&app_fetched), None);
        let (status, _) = http_request(
            &origin_fetched,
            "GET",
            &format!("/collect/ping?token={token_fetched}"),
            None,
        );
        assert_eq!(status, 200);
        let fetched = seen(&app_fetched).expect("带口令的无 Origin 请求来自已配对的扩展");
        assert!(fetched > 0);
        // ⑤ 落库值与内存值一致；新实例启动即带旧时间戳。
        let stored = crate::db::get_setting_sync(&app_fetched, SEEN_KEY)
            .and_then(|value| value.trim().parse::<u64>().ok());
        assert_eq!(stored, Some(fetched));
        let (app_restored, _, _) = setup_with(&library, &[(SEEN_KEY, "1700000000000")]);
        assert_eq!(seen(&app_restored), Some(1_700_000_000_000));
        let _ = std::fs::remove_dir_all(&library);
    }

    /// 起一个本地假源：GET 任意路径回固定字节。必须先把请求读掉再回包——
    /// Windows 对「带未读数据的 socket」关闭时发 RST，reqwest 收完正文
    /// 后会在下一个 chunk 上报 decode 错误（探针实测）。
    fn fake_source(payload: &'static [u8]) -> (String, std::thread::JoinHandle<()>) {
        fake_source_at(payload, "/pic/海边日落.png", "image/png")
    }

    fn fake_source_at(payload: &'static [u8], path: &str, content_type: &str) -> (String, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let content_type = content_type.to_string();
        let path = path.to_string();
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut drain = [0_u8; 4096];
                let _ = stream.read(&mut drain);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    content_type,
                    payload.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(payload);
                let _ = stream.flush();
                let _ = stream.shutdown(std::net::Shutdown::Both);
                let _ = path; // 路径仅体现在 URL 形态里，响应不校验
            }
        });
        (format!("http://{address}{path}"), handle)
    }

    fn submit(origin: &str, token: &str, url: &str, filename: &str, group: &str) -> (u16, String) {
        let target = format!("/collect/submit?token={token}");
        let body =
            serde_json::json!({ "url": url, "filename": filename, "group": group }).to_string();
        http_request(origin, "POST", &target, Some(&body))
    }

    fn wait_task_done(task_id: &str, timeout_ms: u64) -> Option<super::CollectTask> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        loop {
            if let Some(task) = recent_tasks().into_iter().find(|task| task.task_id == task_id) {
                if task.state != "running" {
                    return Some(task);
                }
            }
            if Instant::now() >= deadline {
                return recent_tasks().into_iter().find(|task| task.task_id == task_id);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn token_gate_and_ping_work() {
        let _seq = COLLECT_TEST_SEQ.lock().unwrap_or_else(|error| error.into_inner());
        let library =
            std::env::temp_dir().join(format!("mofang-collect-t1-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        let (app, origin, token) = setup(&library);
        let _ = &app;

        let (status, _) = http_request(&origin, "GET", "/collect/ping", None);
        assert_eq!(status, 403, "缺 token 必须拒绝");
        let (status, body) =
            http_request(&origin, "GET", &format!("/collect/ping?token={token}"), None);
        assert_eq!(status, 200);
        assert!(body.contains("\"ok\":true"), "body: {body}");
        let (status, _) =
            http_request(&origin, "GET", &format!("/collect/ping?token=wrong"), None);
        assert_eq!(status, 403);

        std::fs::remove_dir_all(&library).ok();
    }

    #[test]
    fn submit_downloads_and_ingests_into_library_group() {
        let _seq = COLLECT_TEST_SEQ.lock().unwrap_or_else(|error| error.into_inner());
        let library =
            std::env::temp_dir().join(format!("mofang-collect-t2-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        let (app, origin, token) = setup(&library);
        let (url, server) = fake_source(b"\x89PNG\r\n\x1a\nfakepng");

        let (status, response) = submit(&origin, &token, &url, "海边日落.png", "扩展采集");
        assert_eq!(status, 200, "response: {response}");
        let task_id: String = {
            let value: serde_json::Value = serde_json::from_str(&response).unwrap();
            value["taskId"].as_str().unwrap().to_string()
        };

        let task = wait_task_done(&task_id, 15_000).expect("task should settle");
        assert_eq!(task.state, "done", "task: {task:?}");
        assert_eq!(task.result_path, "扩展采集/海边日落.png");

        let landed = library.join("扩展采集").join("海边日落.png");
        assert!(landed.is_file(), "文件必须落库: {landed:?}");
        assert_eq!(std::fs::read(&landed).unwrap(), b"\x89PNG\r\n\x1a\nfakepng");

        // watcher 同款登记：资源记录必须已补建（storage_mode='resource'）。
        {
            let state = app.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM clipboard_records WHERE storage_mode='resource' AND resource_path=?1",
                    rusqlite::params![landed.to_string_lossy().as_ref()],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "资源记录必须已登记");
        }

        // 分组树接口能读到新分组。
        let (status, groups_body) =
            http_request(&origin, "GET", &format!("/collect/groups?token={token}"), None);
        assert_eq!(status, 200);
        assert!(groups_body.contains("扩展采集"), "groups: {groups_body}");

        drop(server);
        std::fs::remove_dir_all(&library).ok();
    }

    #[test]
    fn submit_rejects_blob_and_reports_plain_error() {
        let _seq = COLLECT_TEST_SEQ.lock().unwrap_or_else(|error| error.into_inner());
        let library =
            std::env::temp_dir().join(format!("mofang-collect-t3-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        let (_app, origin, token) = setup(&library);

        let target = format!("/collect/submit?token={token}");
        let body = serde_json::json!({ "url": "blob:https://example.com/uuid" }).to_string();
        let (status, response) = http_request(&origin, "POST", &target, Some(&body));
        assert_eq!(status, 400);
        assert!(!response.contains("[code:"), "HTTP 侧必须剥码前缀: {response}");
        assert!(response.contains("http"), "提示应说明支持的形态: {response}");

        std::fs::remove_dir_all(&library).ok();
    }

    /// 重名自动加 " (1)"（copy_into_library_at 的既有契约），采集复用。
    #[test]
    fn note_ingests_text_and_url_files() {
        let _seq = COLLECT_TEST_SEQ.lock().unwrap_or_else(|error| error.into_inner());
        let library =
            std::env::temp_dir().join(format!("mofang-collect-t5-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        let (_app, origin, token) = setup(&library);

        let target = format!("/collect/note?token={token}");
        // 划词摘记：缺扩展名补 .txt。
        let body = serde_json::json!({ "content": "一段摘录文字", "filename": "摘录", "group": "网摘" }).to_string();
        let (status, response) = http_request(&origin, "POST", &target, Some(&body));
        assert_eq!(status, 200, "{response}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&response).unwrap()["path"],
            "网摘/摘录.txt"
        );
        assert!(library.join("网摘").join("摘录.txt").is_file());

        // 链接书签：.url 扩展名放行。
        let body = serde_json::json!({
            "content": "[InternetShortcut]\r\nURL=https://example.com/a\r\n",
            "filename": "示例页.url",
            "group": "网摘"
        })
        .to_string();
        let (status, response) = http_request(&origin, "POST", &target, Some(&body));
        assert_eq!(status, 200, "{response}");
        assert!(library.join("网摘").join("示例页.url").is_file());

        // 白名单外扩展名强制回 .txt。
        let body = serde_json::json!({ "content": "x", "filename": "脚本.js" }).to_string();
        let (status, response) = http_request(&origin, "POST", &target, Some(&body));
        assert_eq!(status, 200, "{response}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&response).unwrap()["path"],
            "脚本.js.txt"
        );

        std::fs::remove_dir_all(&library).ok();
    }

    /// 重名自动加 " (1)"（copy_into_library_at 的既有契约），采集复用。
    #[test]
    fn duplicate_names_get_sequence_suffixes() {
        let _seq = COLLECT_TEST_SEQ.lock().unwrap_or_else(|error| error.into_inner());
        let library =
            std::env::temp_dir().join(format!("mofang-collect-t4-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        let (_app, origin, token) = setup(&library);
        let (url, server) = fake_source_at(b"dup-data", "/f/dup.txt", "text/plain");

        for expected in ["dup.txt", "dup (1).txt"] {
            let (status, response) = submit(&origin, &token, &url, "dup.txt", "");
            assert_eq!(status, 200, "{response}");
            let task_id: String = {
                let value: serde_json::Value = serde_json::from_str(&response).unwrap();
                value["taskId"].as_str().unwrap().to_string()
            };
            let task = wait_task_done(&task_id, 15_000).expect("task should settle");
            assert_eq!(task.state, "done", "task: {task:?}");
            assert!(library.join(expected).is_file(), "应有 {expected}");
        }

        drop(server);
        std::fs::remove_dir_all(&library).ok();
    }
}
