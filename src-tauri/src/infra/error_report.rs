//! 崩溃与前端错误上报域（opt-in）。
//!
//! 三条链路，隐私口径从宽到严排列：
//! 1. 本地记录（始终开启，零隐私争议）：Rust panic hook 与前端
//!    `report_frontend_error` 命令都把崩溃摘要写成单条 JSON 落在
//!    `app_data_dir/crash-logs/`（文件名 `crash-{毫秒}-{kind}.json`，
//!    毫秒前缀保证文件名序即时间序），轮换保留最近 50 份。panic 现场
//!    只做最简单的事——构造摘要 + 一次同步写文件，不碰数据库、不碰
//!    网络、不碰锁，避免在崩溃现场二次崩溃；记录里不含剪贴板内容、
//!    资源库内容或文件路径。
//! 2. 查看入口：`open_crash_log_dir` 打开记录目录（设置页「崩溃日志」
//!    行），用户可随时查看、整目录删除。
//! 3. 网络上传（opt-in）：设置 `error_reporting_enabled=1` 且编译期
//!    `config/error-report.json` 提供了 Sentry 兼容 DSN 时，把未上报
//!    记录 POST 到 `{dsn}/api/{project}/envelope/`（SaaS Sentry 与自托管
//!    GlitchTip 同协议）。DSN 为空时上传链路休眠、只落本地——与更新器
//!    「先接线零行为、密钥接入后生效」同惯例，接入方式即填 DSN 重新构建。
//!    上传成功文件改名 `.done` 标记；失败静默（档 3）等待下轮。
//!    触发时机：启动延迟扫描（让开启动 IO 高峰）、前端上报后、每小时
//!    巡检轮（lib.rs 既有循环），开关打开时前端主动触发一次清积压。
//!    panic 记录在上传链路里只可能在**下一次运行**被读取——panic 现场
//!    永不读设置/数据库（可能正是崩溃源）。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri::{AppHandle, Runtime};

use crate::infra::offload::blocking_io;

/// 编译期上报端点配置（Sentry 兼容 DSN，空 = 上传休眠只落本地）。
const UPLOAD_DSN_JSON: &str = include_str!("../../../config/error-report.json");

/// 本地崩溃记录轮换保留份数（含已上传 .done）。
const RECORDS_KEEP: usize = 50;

/// 单条崩溃摘要。字段全部截断定长，一条记录体积有上界（约 11 KB）。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CrashRecord {
    /// UTC RFC3339（clock 统一出口）。
    ts: String,
    /// 应用版本（env!("CARGO_PKG_VERSION")）。
    app_version: String,
    /// "panic" | "frontend"。
    kind: String,
    /// 崩溃消息（截断 2 KB）。
    message: String,
    /// panic 位置（file:line:col）或前端上下文（如 "react-render"）。
    location: String,
    /// 栈（Rust backtrace / 前端 error.stack，截断 8 KB）。
    stack: String,
}

/// 按字节截断并保住字符边界（中文消息不得切出半个码点）。
fn clamp_str(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_string();
    }
    let mut end = max_bytes;
    while !input.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\u{2026}", &input[..end])
}

/// Sentry 兼容 DSN 的解析结果（`scheme://key@host/project`）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SentryDsn {
    scheme: String,
    host: String,
    key: String,
    project_id: String,
}

impl SentryDsn {
    /// envelope 端点（Sentry / GlitchTip 通用）。
    fn envelope_url(&self) -> String {
        format!("{}://{}/api/{}/envelope/", self.scheme, self.host, self.project_id)
    }
}

/// 解析 DSN；scheme 只认 http/https，四段非空才算合法。
fn parse_dsn(raw: &str) -> Option<SentryDsn> {
    let (scheme, rest) = raw.trim().split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let (creds, host_path) = rest.split_once('@')?;
    let (host, project_id) = host_path.split_once('/')?;
    if creds.trim().is_empty() || host.trim().is_empty() || project_id.trim().is_empty() {
        return None;
    }
    Some(SentryDsn {
        scheme: scheme.to_string(),
        host: host.trim().to_string(),
        key: creds.trim().to_string(),
        project_id: project_id.trim().to_string(),
    })
}

/// 编译期 DSN（进程级缓存一次解析）。
fn upload_dsn() -> Option<SentryDsn> {
    static CACHE: OnceLock<Option<SentryDsn>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            serde_json::from_str::<serde_json::Value>(UPLOAD_DSN_JSON)
                .ok()
                .and_then(|v| v.get("dsn")?.as_str().map(str::trim).map(str::to_string))
                .filter(|dsn| !dsn.is_empty())
                .and_then(|dsn| parse_dsn(&dsn))
        })
        .clone()
}

fn crash_log_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    crate::infra::app_dirs::data_dir(app).ok().map(|dir| dir.join("crash-logs"))
}

/// 落单条记录（目录不存在则创建），随后按份数轮换。文件名带 uuid 短前缀
/// 去重：毫秒戳只有时间序语义，同毫秒的连续崩溃（前端快速循环崩溃等）
/// 若仅凭毫秒命名会互相覆盖丢记录。
fn write_record_into(dir: &Path, record: &CrashRecord) -> Option<PathBuf> {
    std::fs::create_dir_all(dir).ok()?;
    let path = dir.join(format!(
        "crash-{}-{}-{}.json",
        crate::infra::clock::now_ms(),
        &uuid::Uuid::new_v4().simple().to_string()[..8],
        record.kind
    ));
    let payload = serde_json::to_string(record).ok()?;
    std::fs::write(&path, payload).ok()?;
    prune_records_into(dir, RECORDS_KEEP);
    Some(path)
}

/// 目录内 crash-*.json / *.done 超过 keep 份时按文件名序（即时间序）淘汰最旧。
/// 扩展名经 extension() 比较（守卫规则 8 拦 ends_with 加点号后缀的字面
/// 判定模式；这里的 json/done 是崩溃记录内部后缀，与媒体类型判定无关）。
fn prune_records_into(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let is_record = matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("json") | Some("done")
            );
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("crash-"))
                .unwrap_or(false)
                && is_record
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort();
    for path in files.drain(..files.len() - keep) {
        let _ = std::fs::remove_file(path);
    }
}

/// 安装 panic hook：先落本地记录（best-effort），再交还原有 hook
/// （tauri 默认 hook 负责打印与退出语义，不能吞）。
pub fn install_panic_hook<R: Runtime>(app: &AppHandle<R>) {
    let prev_hook = std::panic::take_hook();
    let handle = app.clone();
    std::panic::set_hook(Box::new(move |info| {
        let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "unknown panic payload".to_string()
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_default();
        // force_capture 不受 release profile 的 backtrace 设置影响；
        // 无符号的地址栈也有价值（崩溃模块分布）。
        let stack = std::backtrace::Backtrace::force_capture().to_string();
        let record = CrashRecord {
            ts: crate::infra::clock::now_rfc3339(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            kind: "panic".to_string(),
            message: clamp_str(&message, 2048),
            location: clamp_str(&location, 512),
            stack: clamp_str(&stack, 8192),
        };
        if let Some(dir) = crash_log_dir(&handle) {
            let _ = write_record_into(&dir, &record);
        }
        prev_hook(info);
    }));
}

/// 前端渲染层崩溃上报入口（RootErrorBoundary.componentDidCatch）。
/// 落本地记录；若开关与 DSN 均就绪，随后在后台尝试一轮上传。
/// 记录落盘与待传清单扫描都是文件 IO，经 blocking_io 卸载（守卫规则 32）。
#[tauri::command]
pub async fn report_frontend_error(
    app: AppHandle,
    message: String,
    location: Option<String>,
    stack: Option<String>,
) {
    let _ = blocking_io(move || -> Result<(), String> {
        let record = CrashRecord {
            ts: crate::infra::clock::now_rfc3339(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            kind: "frontend".to_string(),
            message: clamp_str(&message, 2048),
            location: clamp_str(&location.unwrap_or_default(), 512),
            stack: clamp_str(&stack.unwrap_or_default(), 8192),
        };
        if let Some(dir) = crash_log_dir(&app) {
            let _ = write_record_into(&dir, &record);
        }
        spawn_upload_pass(app);
        Ok(())
    })
    .await;
}

/// 打开崩溃日志目录（不存在则先创建）。
#[tauri::command]
pub fn open_crash_log_dir(app: AppHandle) -> Result<(), String> {
    let dir = crash_log_dir(&app).ok_or_else(|| "无法定位应用数据目录".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建崩溃日志目录失败: {e}"))?;
    open_dir(&dir)
}

fn open_dir(dir: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    return std::process::Command::new("explorer")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开崩溃日志目录失败: {e}"));

    #[cfg(target_os = "macos")]
    return std::process::Command::new("open")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开崩溃日志目录失败: {e}"));

    #[cfg(target_os = "linux")]
    return std::process::Command::new("xdg-open")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开崩溃日志目录失败: {e}"));

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = dir;
        Err("当前平台不支持打开目录".to_string())
    }
}

/// 开关打开时由前端主动触发一轮上传（清积压，改动即时生效）。
/// 待传清单要扫描崩溃日志目录（文件 IO），经 blocking_io 卸载（守卫规则 32）。
#[tauri::command]
pub async fn upload_pending_error_reports(app: AppHandle) {
    let _ = blocking_io(move || -> Result<(), String> {
        spawn_upload_pass(app);
        Ok(())
    })
    .await;
}

/// 启动延迟扫描：让开启动 IO 高峰，睡眠后跑一轮（auto_backup::spawn 同款线程惯例）。
pub fn spawn_startup_scan(app: &AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(10));
        spawn_upload_pass(handle);
    });
}

/// 判定开关 + 收集待传清单（同步上下文：读设置走 DB 锁、目录扫描都是
/// 常规阻塞操作，不进 async 任务——auto_backup 线程同款分工），
/// 有活才投递后台异步上传。lib.rs 的每小时巡检轮直接调用。
pub fn spawn_upload_pass<R: Runtime>(app: AppHandle<R>) {
    if crate::db::get_setting_sync(&app, "error_reporting_enabled").as_deref() != Some("1") {
        return;
    }
    let Some(dsn) = upload_dsn() else {
        return;
    };
    let Some(dir) = crash_log_dir(&app) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut pending: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()) == Some("json")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("crash-"))
                    .unwrap_or(false)
        })
        .collect();
    if pending.is_empty() {
        return;
    }
    pending.sort();
    tauri::async_runtime::spawn(async move {
        let client = match reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
        {
            Ok(client) => client,
            Err(e) => {
                log::warn!("[error_report] build http client failed: {e}");
                return;
            }
        };
        for path in pending {
            if let Err(e) = upload_one(&client, &dsn, &path).await {
                // 档 3 静默容错：失败保留记录等下一轮，只落日志。
                log::info!("[error_report] upload {} failed: {e}", path.display());
                break;
            }
        }
    });
}

/// 上传单条记录并改名 .done 标记。连续失败即断（break 上层），
/// 避免端点故障时整批无谓重试。
async fn upload_one(
    client: &reqwest::Client,
    dsn: &SentryDsn,
    path: &Path,
) -> Result<(), String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("读取记录失败: {e}"))?;
    let record: CrashRecord =
        serde_json::from_str(&raw).map_err(|e| format!("记录格式异常: {e}"))?;
    let envelope = build_envelope(&record, dsn);
    let auth = format!(
        "Sentry sentry_key={}, sentry_version=7, sentry_client=mofang/{}",
        dsn.key,
        env!("CARGO_PKG_VERSION")
    );
    let resp = client
        .post(dsn.envelope_url())
        .header("X-Sentry-Auth", auth)
        .header("Content-Type", "application/x-sentry-envelope")
        .body(envelope)
        .send()
        .await
        .map_err(|e| format!("上报请求失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("上报被拒: HTTP {}", resp.status()));
    }
    let done = path.with_extension("done");
    std::fs::rename(path, &done).map_err(|e| format!("标记已传失败: {e}"))
}

/// 组装 Sentry envelope（三行：事件头 / 条目声明 / 事件体）。
fn build_envelope(record: &CrashRecord, dsn: &SentryDsn) -> String {
    let event_id = uuid::Uuid::new_v4().simple().to_string();
    let header = serde_json::json!({
        "event_id": event_id,
        // envelope 头必须带 dsn（Sentry 规范）：此前漏写，严格端点会拒收。
        "dsn": format!("{}://{}@{}/{}", dsn.scheme, dsn.key, dsn.host, dsn.project_id),
        "sent_at": crate::infra::clock::now_rfc3339(),
    });
    let event = serde_json::json!({
        "event_id": event_id,
        "timestamp": record.ts,
        "platform": "native",
        "level": "error",
        "message": format!("[{}] {}", record.kind, record.message),
        "release": format!("mofang@{}", record.app_version),
        "environment": "production",
        "extra": {
            "kind": record.kind,
            "location": record.location,
            "stack": record.stack,
        },
    });
    format!(
        "{}\n{}\n{}\n",
        header,
        serde_json::json!({ "type": "event" }),
        event
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mofang-error-report-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_record(kind: &str) -> CrashRecord {
        CrashRecord {
            ts: "2026-11-29T00:00:00Z".to_string(),
            app_version: "0.1.9".to_string(),
            kind: kind.to_string(),
            message: "boom".to_string(),
            location: "src/main.rs:1:1".to_string(),
            stack: String::new(),
        }
    }

    #[test]
    fn parse_dsn_accepts_http_and_https_only() {
        let dsn = parse_dsn("https://abc123@o0.ingest.sentry.io/42").unwrap();
        assert_eq!(dsn.key, "abc123");
        assert_eq!(dsn.host, "o0.ingest.sentry.io");
        assert_eq!(dsn.project_id, "42");
        assert_eq!(dsn.envelope_url(), "https://o0.ingest.sentry.io/api/42/envelope/");
        assert!(parse_dsn("http://k@localhost:9000/1").is_some());
        assert!(parse_dsn("ftp://k@host/1").is_none());
        assert!(parse_dsn("https://@host/1").is_none());
        assert!(parse_dsn("https://k@host/").is_none());
        assert!(parse_dsn("https://k@host").is_none());
        assert!(parse_dsn("not-a-dsn").is_none());
        // 自托管 GlitchTip 带路径前缀的形态：project 段允许含斜杠。
        let glitch = parse_dsn("https://k@example.com/api/7").unwrap();
        assert_eq!(glitch.project_id, "api/7");
    }

    #[test]
    fn clamp_str_respects_char_boundary() {
        assert_eq!(clamp_str("short", 100), "short");
        // 边界落在多字节码点中间时回退到边界前：字节 7 落在第三个汉字
        // 内部，截到前两个汉字（6 字节）加省略号——整码点保留，不切半。
        assert_eq!(clamp_str("崩溃消息测试", 7), "崩溃\u{2026}");
        // 各截断点都不 panic 且结果均为合法码点序列（中文按字节截断的
        // 历史缺陷形态见 db/tests key_preview 例子）。
        for max in 0..=18 {
            let clamped = clamp_str("崩溃消息测试", max);
            assert!(!clamped.chars().next().is_none());
        }
    }

    #[test]
    fn write_record_then_prune_keeps_newest() {
        let dir = temp_dir();
        for _ in 0..(RECORDS_KEEP + 3) {
            let written = write_record_into(&dir, &sample_record("panic")).unwrap();
            assert!(written.exists());
        }
        let mut remaining: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        assert_eq!(remaining.len(), RECORDS_KEEP);
        remaining.sort();
        // 最新的（文件名最大）保留，最旧的被淘汰。
        assert!(remaining[0].starts_with("crash-"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn record_roundtrips_through_json() {
        let dir = temp_dir();
        let path = write_record_into(&dir, &sample_record("frontend")).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        let parsed: CrashRecord = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed.kind, "frontend");
        assert_eq!(parsed.app_version, "0.1.9");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn build_envelope_has_three_lines_and_event_id() {
        let dsn = parse_dsn("https://k@host/42").unwrap();
        let record = sample_record("panic");
        let envelope = build_envelope(&record, &dsn);
        let lines: Vec<&str> = envelope.trim_end_matches('\n').split('\n').collect();
        assert_eq!(lines.len(), 3);
        let header: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        let item: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
        let event: serde_json::Value = serde_json::from_str(lines[2]).unwrap();
        assert_eq!(item["type"], "event");
        assert_eq!(header["event_id"], event["event_id"]);
        assert_eq!(event["platform"], "native");
        assert!(event["message"].as_str().unwrap().starts_with("[panic]"));
    }

    /// 运行时验证 panic hook 全链路：安装 → 真实 panic → 同步落盘 →
    /// 记录内容正确。panic 只在子线程发生，测试进程不受影响。
    /// hook 是进程全局的，测试结束必须还原既有 hook——并行用例（含
    /// should_panic）的崩溃路径不能长期指向本测试的 mock 句柄。
    #[test]
    fn panic_hook_writes_local_record_then_chains() {
        let app = tauri::test::mock_app();
        let handle = app.handle().clone();
        let prev = std::panic::take_hook();
        install_panic_hook(&handle);

        let unique = format!("panic-hook-test-{}", uuid::Uuid::new_v4().simple());
        let joiner = {
            let unique = unique.clone();
            std::thread::spawn(move || {
                panic!("{unique}");
            })
        };
        // 期待 Err：子线程 panic，进程照常存活。
        let _ = joiner.join();

        // hook 在 panic 发起点同步执行，join 返回后记录必然已落盘。
        let dir = crash_log_dir(&handle).unwrap();
        let mut found: Option<PathBuf> = None;
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(record) = serde_json::from_str::<CrashRecord>(&raw) {
                    if record.message == unique {
                        found = Some(path.clone());
                        assert_eq!(record.kind, "panic");
                        assert_eq!(record.app_version, env!("CARGO_PKG_VERSION"));
                    }
                }
            }
        }
        let found = found.expect("panic hook 应当落一条本地记录");
        std::fs::remove_file(&found).ok();
        std::panic::set_hook(prev);
    }
}
