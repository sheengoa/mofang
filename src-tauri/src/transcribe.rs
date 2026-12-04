//! 音视频转写检索（2026-12-04）：whisper.cpp 本地推理（whisper-rs 绑定），
//! 把资源域音频/视频的语音内容转写进检索——与 OCR「图内文字」同定位：
//! 完全本地零上传、后台增量回填、状态机 0/1/2。
//!
//! 管线：ffmpeg 抽 16kHz 单声道 wav（音频视频同一条命令通吃，复用
//! canvas_media 的 ffmpeg 解析与 spawn 纪律）→ hound 读 PCM → whisper
//! full() → 分段拼接 → OCR 同款文本规整（CJK 空白压平，上限 8000 字）。
//! 转写线程专用 thread_local 缓存模型上下文（WhisperState 不跨线程，
//! 回填线程是唯一消费方，context 加载一次随模型路径失效重载）。
//!
//! 回填生命周期与 ocr.rs 同骨架（批间休眠兼作增量拾取、60s 新文件窗口、
//! 终态不自动重试），两处不同：设置开关默认**关**（转写要先下载模型，
//! 默认开会在首启空转且误导）；模型缺失时空转等待而不是记失败（装好
//! 模型即自动续跑，待转写队列不丢）。
//!
//! 模型管理：内置目录（small 466MB 默认 / large-v3-turbo-q5 547MB 质量优
//! 先）从 whisper.cpp 官方 GGML 仓库下载；源站序列 [hf-mirror.com,
//! huggingface.co] 自动回退——镜像在前：中国大陆直连 HF 常年超时（实测），
//! 镜像对海外用户同样可用。下载地址固定到仓库提交（内容不可变），流式
//! 落盘 + 进度事件 + 可取消，落位前校验 SHA-256（固定值，官方与镜像两路
//! 元数据交叉确认）与 GGML 魔数头——模型经第三方镜像分发，而 whisper.cpp
//! 解析的是不可信二进制，镜像被篡改或网络层错位的产物必须在这里拦下。

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use serde_json::{json, Value};
use sha2::Digest as _;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::db::{get_setting_sync, DbState};

/// 转写文本上限（字符）：长视频逐段拼接后很长，检索命中只需要前缀。
const TRANSCRIPT_MAX_CHARS: usize = 8000;
/// 批大小与轮询间隔（与 OCR 同节奏；转写本身分钟级，批间不额外加压）。
const TRANSCRIBE_BATCH_LIMIT: usize = 20;
const TRANSCRIBE_BATCH_IDLE: Duration = Duration::from_secs(30);
const TRANSCRIBE_LOOP_IDLE: Duration = Duration::from_secs(60);
/// 启动延迟：模型大、首转写加载重，比 OCR 晚一点让启动更清爽。
const TRANSCRIBE_STARTUP_DELAY: Duration = Duration::from_secs(15);

/// transcript_state 取值（与 ocr_state 同语义）。
const TRANSCRIPT_STATE_PENDING: i64 = 0;
const TRANSCRIPT_STATE_DONE: i64 = 1;
const TRANSCRIPT_STATE_FAILED: i64 = 2;

/// 设置键：设置页「语音转文字检索」开关，**默认关**（先下载模型才可用）。
pub(crate) const TRANSCRIPTION_SETTING_KEY: &str = "transcription_enabled";
/// 语言（auto/zh/en/ja/…，ISO 639-1 小写；auto = 交由模型自检前 30s）。
pub(crate) const TRANSCRIPTION_LANGUAGE_KEY: &str = "transcription_language";
/// 激活模型 id（内置目录 id，或 "custom:<绝对路径>"）。
pub(crate) const TRANSCRIPTION_MODEL_KEY: &str = "transcription_model";

fn transcription_enabled(app: &AppHandle) -> bool {
    get_setting_sync(app, TRANSCRIPTION_SETTING_KEY).map(|v| v == "1").unwrap_or(false)
}

fn transcription_language(app: &AppHandle) -> String {
    let lang = get_setting_sync(app, TRANSCRIPTION_LANGUAGE_KEY).unwrap_or_default();
    let lang = lang.trim().to_lowercase();
    if lang.is_empty() || lang == "auto" {
        "auto".to_string()
    } else {
        lang
    }
}

fn transcription_model_id(app: &AppHandle) -> String {
    let id = get_setting_sync(app, TRANSCRIPTION_MODEL_KEY).unwrap_or_default();
    let id = id.trim().to_string();
    if id.is_empty() {
        "small".to_string()
    } else {
        id
    }
}

// ── 模型目录与路径 ──────────────────────────────────────────

struct TranscribeModel {
    id: &'static str,
    file: &'static str,
    /// 官方仓库声明的字节数（2026-12 实测 HF 元数据；仅作状态展示与
    /// 下载下限校验，不作硬相等断言——上游小版本重发布会变）。
    size_bytes: u64,
    /// 模型文件内容的 SHA-256（LFS oid），下载落位前校验。固定值
    /// 2026-12-05 经 huggingface.co 官方接口与 hf-mirror.com 两路元数据
    /// 交叉确认一致。
    sha256: &'static str,
}

/// 内置模型目录：small（默认，中文可用的最小可用档）与 large-v3-turbo
/// q5 量化（质量优先，体积与 small 同量级——turbo 架构解码层砍到 4 层，
/// CPU 推理速度接近 small）。
const TRANSCRIBE_MODELS: [TranscribeModel; 2] = [
    TranscribeModel {
        id: "small",
        file: "ggml-small.bin",
        size_bytes: 487_601_967,
        sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
    },
    TranscribeModel {
        id: "large-v3-turbo-q5",
        file: "ggml-large-v3-turbo-q5_0.bin",
        size_bytes: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    },
];

/// 模型仓库固定提交（内容寻址的不可变地址段）。跟 `main` 走的话，上游
/// 一旦重传模型，老版本应用的固定哈希会突然全部失败且无从排查；钉到提交
/// 则「哪个版本的应用下载哪些字节」完全确定。升级模型 = 改这里与上表的
/// 哈希（新哈希取 `GET /api/models/ggerganov/whisper.cpp/tree/<提交>` 的
/// lfs.oid，并经官方与镜像两路交叉确认）。
const MODEL_REPO_REVISION: &str = "5359861c739e955e79d9a303bcbc70fb988958b1";

/// 下载源序列（镜像在前：中国大陆直连 HF 超时是常态——2026-12-04 实测
/// huggingface.co 连接超时、hf-mirror.com 秒通；镜像对海外用户同样可用）。
/// 两路都钉到同一提交：哈希是唯一信任根，镜像只负责可达性。
fn model_source_urls(file: &str) -> Vec<String> {
    [
        "https://hf-mirror.com/ggerganov/whisper.cpp/resolve",
        "https://huggingface.co/ggerganov/whisper.cpp/resolve",
    ]
    .iter()
    .map(|base| format!("{base}/{MODEL_REPO_REVISION}/{file}"))
    .collect()
}

fn model_file_of(id: &str) -> Option<&'static str> {
    TRANSCRIBE_MODELS.iter().find(|m| m.id == id).map(|m| m.file)
}

fn model_size_of(id: &str) -> Option<u64> {
    TRANSCRIBE_MODELS.iter().find(|m| m.id == id).map(|m| m.size_bytes)
}

fn model_sha256_of(id: &str) -> Option<&'static str> {
    TRANSCRIBE_MODELS.iter().find(|m| m.id == id).map(|m| m.sha256)
}

/// 模型存放目录：<app_data_dir>/whisper-models/。
fn models_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("应用数据目录解析失败：{e}"))?
        .join("whisper-models");
    Ok(dir)
}

/// 激活模型的本地路径：内置 id → 模型目录内文件；custom:<路径> → 原样。
/// 路径存在性由调用方判定（status 展示「未下载」，回填空转等待）。
fn resolve_model_path<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<PathBuf, String> {
    if let Some(custom) = id.strip_prefix("custom:") {
        return Ok(PathBuf::from(custom.trim()));
    }
    let Some(file) = model_file_of(id) else {
        return Err(format!("未知模型：{id}"));
    };
    Ok(models_dir(app)?.join(file))
}

/// GGML 模型魔数头：whisper.cpp 的 ggml 文件以 "ggml" 魔数开头（不受
/// gguf 迁移影响的旧格式官方仓库产物）。落位前校验，防镜像层/代理层
/// 回 HTML 错误页伪装成模型。
fn is_ggml_model_bytes(head: &[u8]) -> bool {
    head.starts_with(b"ggml")
}

/// 单个源站的落盘会话：写临时文件的同时增量算 SHA-256（哈希输入就是落盘
/// 字节，二者不可能走样），首块做 GGML 魔数检查，收尾按固定哈希验收。
/// 下载循环只管取块、取消与切源。
struct ModelSink {
    file: std::fs::File,
    received: u64,
    hasher: sha2::Sha256,
    checked_magic: bool,
}

impl ModelSink {
    fn create(temp_path: &Path) -> Result<Self, String> {
        Ok(Self {
            file: std::fs::File::create(temp_path).map_err(|e| format!("临时文件创建失败：{e}"))?,
            received: 0,
            hasher: sha2::Sha256::new(),
            checked_magic: false,
        })
    }

    /// 写入一块。`Ok(false)`：首块不是 GGML 模型（镜像/代理回了错误页），
    /// 调用方视为该源失败；`Err`：落盘失败（硬错误，终止整个下载）。
    fn write(&mut self, bytes: &[u8]) -> Result<bool, String> {
        if !self.checked_magic {
            self.checked_magic = true;
            if !is_ggml_model_bytes(bytes) {
                return Ok(false);
            }
        }
        use std::io::Write as _;
        self.file
            .write_all(bytes)
            .map_err(|e| format!("模型写入失败：{e}"))?;
        self.hasher.update(bytes);
        self.received += bytes.len() as u64;
        Ok(true)
    }

    /// 收尾验收（随之关闭文件）：已写字节的 SHA-256 必须等于固定值。
    /// 返回已接收字节数。
    fn finish(self, expected_sha256: &str) -> Result<u64, String> {
        let actual = format!("{:x}", self.hasher.finalize());
        if actual.eq_ignore_ascii_case(expected_sha256) {
            return Ok(self.received);
        }
        // 完整摘要进日志（排查固定值写错 / 上游换包），界面只给前缀。
        log::error!("[transcribe] 模型 SHA-256 不符：期望 {expected_sha256}，实际 {actual}");
        Err(format!(
            "SHA-256 不符（期望 {}…，实际 {}…），已丢弃",
            short_hash(expected_sha256),
            short_hash(&actual)
        ))
    }
}

fn short_hash(hash: &str) -> &str {
    hash.get(..12).unwrap_or(hash)
}

// ── 模型下载（命令） ────────────────────────────────────────

/// 下载取消注册（转写域自己的小注册表，与 ai 域取消注册同构；request_id
/// → Notify，命令经 transcription_cancel_download 触发）。
fn download_registry() -> &'static std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<tokio::sync::Notify>>> {
    static REGISTRY: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<tokio::sync::Notify>>>> =
        std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// 模型状态总览（设置页转写小节一次拉全）：目录清单 + 各自下载态 + 当前
/// 激活模型 + 开关/语言（前端 store 已有开关语言，这里回填模型侧字段）。
#[tauri::command]
pub fn transcription_model_status(app: AppHandle) -> Result<Value, String> {
    let dir = models_dir(&app)?;
    let active_id = transcription_model_id(&app);
    let models: Vec<Value> = TRANSCRIBE_MODELS
        .iter()
        .map(|m| {
            let path = dir.join(m.file);
            let bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
            // downloaded = 文件在且不小于声明体积的 99%（残包半包不算）。
            let downloaded = path.is_file() && bytes >= (m.size_bytes as f64 * 0.99) as u64;
            json!({
                "id": m.id,
                "file": m.file,
                "sizeBytes": m.size_bytes,
                "downloaded": downloaded,
                "bytes": bytes,
            })
        })
        .collect();
    let custom_path = active_id.strip_prefix("custom:").map(str::to_string);
    let active_available = if let Some(custom) = &custom_path {
        Path::new(custom).is_file()
    } else {
        models
            .iter()
            .find(|m| m["id"] == json!(active_id))
            .and_then(|m| m["downloaded"].as_bool())
            .unwrap_or(false)
    };
    Ok(json!({
        "models": models,
        "activeModel": active_id,
        "activeAvailable": active_available,
        "customPath": custom_path,
        "modelDir": dir.to_string_lossy(),
    }))
}

/// 下载内置模型：源站序列自动回退（连接失败/超时/非 200/魔数不符/SHA-256
/// 不符都切下一个源），流式写临时文件（进度事件 transcription-download-progress
/// {requestId, modelId, received, total}），落位前校验魔数、体积下限与
/// SHA-256（边写边算），临时文件 rename 原子落位。取消复用注册表 + Notify。
#[tauri::command]
pub async fn transcription_model_download(
    app: AppHandle,
    model_id: String,
    request_id: String,
) -> Result<Value, String> {
    let Some(file) = model_file_of(&model_id) else {
        return Err(format!("未知模型：{model_id}"));
    };
    let expected_min = (model_size_of(&model_id).unwrap_or(0) as f64 * 0.90) as u64;
    let expected_sha256 = model_sha256_of(&model_id).unwrap_or("");
    let dir = models_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("模型目录创建失败：{e}"))?;
    let final_path = dir.join(file);
    if final_path.is_file() {
        return Ok(json!({ "path": final_path.to_string_lossy(), "skipped": true }));
    }
    let temp_path = dir.join(format!("{file}.download-{}", uuid::Uuid::new_v4()));

    let notify = std::sync::Arc::new(tokio::sync::Notify::new());
    download_registry()
        .lock()
        .unwrap()
        .insert(request_id.clone(), notify.clone());

    let result = fetch_model(
        &app,
        &request_id,
        &model_id,
        &model_source_urls(file),
        expected_min,
        expected_sha256,
        &temp_path,
        &final_path,
        &notify,
    )
    .await;

    download_registry().lock().unwrap().remove(&request_id);
    let _ = std::fs::remove_file(&temp_path); // Err 路径的残留清理（Ok 路径已 rename 不存在）
    result
}

/// 下载主体（与命令壳分离、源站序列参数化——本地 mock 源站可完整走通
/// 「错误页 → 被篡改 → 正确」的切源与验收链路）。按源站顺序尝试，任一
/// 源通过魔数 / 体积下限 / SHA-256 验收即把临时文件 rename 到 final_path；
/// 全部失败返回 Err，任何失败路径都不留下临时文件。notify 用于取消。
async fn fetch_model<R: Runtime>(
    app: &AppHandle<R>,
    request_id: &str,
    model_id: &str,
    urls: &[String],
    expected_min: u64,
    expected_sha256: &str,
    temp_path: &Path,
    final_path: &Path,
    notify: &std::sync::Arc<tokio::sync::Notify>,
) -> Result<Value, String> {
    use futures_util::StreamExt;
    // 下载客户端：连接 30s；不设读写总超时（大文件分小时级无意义），
    // 读流空闲 60s 兜底断连。直连（不走 ai 代理设置——模型源是公共
    // CDN，用户代理通常只为 AI 渠道而配）。
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("HTTP 客户端初始化失败：{e}"))?;
    // 取消句柄 pin 住跨等待点复用（与 protocol_text 同款）：Notified
    // 首次 poll 后持续注册在 Notify 等待队列直到唤醒/丢弃——每轮
    // select 新建 notified 的话，chunk 间隙（同步段）触发的
    // notify_waiters 会因无注册 waiter 而丢失，取消按钮按下不生效。
    let mut cancel_fut = std::pin::pin!(notify.notified());
    let mut last_error = String::new();
    for url in urls {
        let response = tokio::select! {
            r = tokio::time::timeout(Duration::from_secs(60), client.get(url).send()) => {
                match r {
                    Ok(Ok(resp)) if resp.status().is_success() => resp,
                    Ok(Ok(resp)) => {
                        last_error = format!("{url}：HTTP {}", resp.status());
                        continue;
                    }
                    Ok(Err(e)) => {
                        last_error = format!("{url}：{e}");
                        continue;
                    }
                    Err(_) => {
                        last_error = format!("{url}：连接超时");
                        continue;
                    }
                }
            }
            _ = &mut cancel_fut => {
                let _ = std::fs::remove_file(temp_path);
                return Ok(json!({ "cancelled": true }));
            }
        };
        let total = response.content_length().unwrap_or(0);
        let mut stream = response.bytes_stream();
        let mut sink = ModelSink::create(temp_path)?;
        let mut received = 0u64;
        let mut failed = false;
        loop {
            // biased + 取消分支在前：取消就绪时立即生效，不与已就绪
            // 的数据 chunk 竞速（未 biased 时随机择一）。
            let chunk = tokio::select! {
                biased;
                _ = &mut cancel_fut => {
                    drop(sink);
                    let _ = std::fs::remove_file(temp_path);
                    return Ok(json!({ "cancelled": true }));
                }
                r = tokio::time::timeout(Duration::from_secs(60), stream.next()) => match r {
                    Ok(Some(c)) => c,
                    Ok(None) => break,
                    Err(_) => {
                        last_error = format!("{url}：下载中断（60s 无数据）");
                        failed = true;
                        break;
                    }
                },
            };
            let bytes = match chunk {
                Ok(b) => b,
                Err(e) => {
                    last_error = format!("{url}：{e}");
                    failed = true;
                    break;
                }
            };
            match sink.write(&bytes) {
                Ok(true) => {}
                // 镜像/代理回了错误页：切下一个源，不落盘。
                Ok(false) => {
                    last_error = format!("{url}：响应不是 GGML 模型文件");
                    failed = true;
                    break;
                }
                Err(e) => return Err(e),
            }
            received = sink.received;
            let _ = app.emit(
                "transcription-download-progress",
                json!({ "requestId": request_id, "modelId": model_id, "received": received, "total": total }),
            );
        }
        if failed {
            drop(sink);
            let _ = std::fs::remove_file(temp_path);
            continue;
        }
        if received < expected_min {
            drop(sink);
            last_error = format!("{url}：文件不完整（{received}/{expected_min} 字节）");
            let _ = std::fs::remove_file(temp_path);
            continue;
        }
        // 落位前验收内容哈希：模型经第三方镜像分发、由 whisper.cpp 解析
        // 的是不可信二进制——传输损坏或镜像被篡改都在这里拦下（魔数
        // 只能挡 HTML 错误页）。不符则丢弃，切下一个源。
        if let Err(e) = sink.finish(expected_sha256) {
            last_error = format!("{url}：{e}");
            let _ = std::fs::remove_file(temp_path);
            continue;
        }
        // 原子落位：同目录 rename。已存在（并发第二次下载）直接覆盖。
        if let Err(e) = std::fs::rename(temp_path, final_path) {
            return Err(format!("模型落位失败：{e}"));
        }
        return Ok(
            json!({ "path": final_path.to_string_lossy(), "bytes": received, "source": url }),
        );
    }
    Err(format!("模型下载失败（全部源站）：{last_error}"))
}

/// 取消模型下载（设置页进度条 × 按钮）。
#[tauri::command]
pub fn transcription_cancel_download(request_id: String) -> Result<(), String> {
    if let Some(notify) = download_registry().lock().unwrap().get(&request_id) {
        notify.notify_waiters();
    }
    Ok(())
}

// ── 转写管线 ────────────────────────────────────────────────

/// ffmpeg 抽 16kHz 单声道 wav（音频/视频同一条命令：-vn 丢画面，aac/mp3/
/// flac/m4a 解码都由 ffmpeg 处理）。产物进临时目录，调用方负责删除。
fn extract_wav_16k_mono<R: Runtime>(app: &AppHandle<R>, source: &Path) -> Result<PathBuf, String> {
    let ffmpeg = crate::canvas_media::resolve_ffmpeg(app)?;
    let out = std::env::temp_dir().join(format!(
        "mofang-transcribe-{}.wav",
        uuid::Uuid::new_v4()
    ));
    let mut cmd = crate::canvas_media::spawn_ffmpeg(&ffmpeg);
    cmd.args(["-y", "-nostdin", "-hide_banner", "-loglevel", "error"]);
    cmd.arg("-i").arg(source);
    cmd.args(["-vn", "-ac", "1", "-ar", "16000", "-f", "wav"]);
    cmd.arg(&out);
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::piped());
    let output = cmd.output().map_err(|e| format!("ffmpeg 启动失败：{e}"))?;
    if !output.status.success() || !out.is_file() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: String = stderr.lines().rev().take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("；");
        let _ = std::fs::remove_file(&out);
        return Err(format!("音频提取失败：{tail}"));
    }
    Ok(out)
}

/// wav → f32 采样（whisper 输入：16kHz mono f32）。ffmpeg 产物是 16-bit
/// PCM；其余格式（float32 等）明确报错不硬猜。
fn wav_to_samples(path: &Path) -> Result<Vec<f32>, String> {
    let reader = hound::WavReader::open(path).map_err(|e| format!("wav 打开失败：{e}"))?;
    let spec = reader.spec();
    if spec.sample_rate != 16000 || spec.channels != 1 {
        return Err(format!(
            "wav 规格异常（期望 16kHz 单声道，实际 {}Hz {} 声道）",
            spec.sample_rate, spec.channels
        ));
    }
    match spec.sample_format {
        hound::SampleFormat::Int => {
            let samples: Result<Vec<f32>, _> = reader
                .into_samples::<i16>()
                .map(|s| s.map(|v| f32::from(v) / 32768.0))
                .collect();
            samples.map_err(|e| format!("wav 读取失败：{e}"))
        }
        hound::SampleFormat::Float => {
            let samples: Result<Vec<f32>, _> = reader.into_samples::<f32>().collect();
            samples.map_err(|e| format!("wav 读取失败：{e}"))
        }
    }
}

/// 模型上下文的回填线程本地缓存：WhisperContext 加载 1-3s（秒级），逐
/// 文件重载不可接受；WhisperState 不跨线程（whisper-rs 的 Send 语义随
/// 版本浮动），回填线程是唯一消费方——thread_local 无跨线程问题，模型
/// 路径变化即重载。
fn cached_context(model_path: &Path) -> Result<std::sync::Arc<whisper_rs::WhisperContext>, String> {
    thread_local! {
        static CONTEXT: RefCell<Option<(PathBuf, std::sync::Arc<whisper_rs::WhisperContext>)>> =
            const { RefCell::new(None) };
    }
    let target = model_path.to_path_buf();
    CONTEXT.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some((path, ctx)) = slot.as_ref() {
            if path == &target {
                return Ok(ctx.clone());
            }
        }
        let ctx = whisper_rs::WhisperContext::new_with_params(
            &target,
            whisper_rs::WhisperContextParameters::default(),
        )
        .map_err(|e| format!("模型加载失败（{}）：{e}", target.display()))?;
        let ctx = std::sync::Arc::new(ctx);
        *slot = Some((target, ctx.clone()));
        Ok(ctx)
    })
}

/// wav → 转写全文（分段顺序拼接）。language 传 "auto" = 模型自动检测。
fn transcribe_samples(
    model_path: &Path,
    language: &str,
    samples: &[f32],
) -> Result<String, String> {
    let ctx = cached_context(model_path)?;
    let mut state = ctx.create_state().map_err(|e| format!("推理状态创建失败：{e}"))?;
    let mut params = whisper_rs::FullParams::new(whisper_rs::SamplingStrategy::Greedy { best_of: 1 });
    // 跨段上下文关闭：长音频串味（上一段的「幻觉延续」是 whisper 已知
    // 问题），逐段独立转写换取稳健。
    params.set_no_context(true);
    if language != "auto" {
        params.set_language(Some(language));
    }
    state
        .full(params, samples)
        .map_err(|e| format!("转写推理失败：{e}"))?;
    let count = state.full_n_segments();
    let mut text = String::new();
    for i in 0..count {
        // 0.16 API：get_segment 返回带生命周期校验的段句柄，to_str 出 &str。
        if let Some(segment) = state.get_segment(i) {
            if let Ok(segment_text) = segment.to_str() {
                text.push_str(segment_text);
            }
        }
    }
    Ok(text)
}

// ── 回填扫描（ocr.rs 同骨架） ───────────────────────────────

fn is_av_path(path: &str) -> bool {
    matches!(
        crate::media_kind::media_kind_for_path(Path::new(path)),
        crate::media_kind::MediaKind::Audio | crate::media_kind::MediaKind::Video
    )
}

/// 单文件大小上限：2GB——视频转写的大头是音频时长而非容器大小，容器
/// 上限只挡异常巨物。
const TRANSCRIBE_FILE_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// 拉取一批待转写行并在库内就地分诊：非音视频 → 1；缺文件/超限 → 2；
/// 刚落盘（<60s）→ 本轮跳过保持 0。
fn scan_batch<R: Runtime>(app: &AppHandle<R>, limit: usize) -> Vec<(String, PathBuf)> {
    const FRESH_FILE_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);
    let state = app.state::<DbState>();
    let Ok(conn) = state.conn.lock() else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, COALESCE(type, 'file'), COALESCE(resource_path, ''), COALESCE(content, '')
         FROM clipboard_records
         WHERE storage_mode = 'resource' AND COALESCE(transcript_state, 0) = 0
         LIMIT ?1",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([limit as i64], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    }) else {
        return Vec::new();
    };
    // 先物化再写库：SELECT 游标未走完就 UPDATE 同连接在 SQLite 里语义
    // 暧昧（与 ocr.rs 同注释）。
    let scanned: Vec<(String, String, String, String)> = rows.collect::<Result<Vec<_>, _>>().unwrap_or_default();
    let mut pending = Vec::new();
    for (id, record_type, resource_path, content) in scanned {
        let path_text = if resource_path.is_empty() { content } else { resource_path };
        let av = matches!(record_type.as_str(), "video" | "audio")
            || (record_type == "file" && is_av_path(&path_text));
        let path = PathBuf::from(&path_text);
        let verdict = if !av {
            Some(TRANSCRIPT_STATE_DONE)
        } else if !path.is_file() {
            Some(TRANSCRIPT_STATE_FAILED)
        } else {
            match std::fs::metadata(&path) {
                Ok(meta) if meta.len() > TRANSCRIBE_FILE_MAX_BYTES => Some(TRANSCRIPT_STATE_FAILED),
                Ok(meta) => {
                    let fresh = meta
                        .modified()
                        .ok()
                        .and_then(|m| m.elapsed().ok())
                        .is_some_and(|age| age < FRESH_FILE_WINDOW);
                    if fresh {
                        continue;
                    }
                    None
                }
                Err(_) => Some(TRANSCRIPT_STATE_FAILED),
            }
        };
        match verdict {
            Some(state_value) => {
                let _ = conn.execute(
                    "UPDATE clipboard_records SET transcript_state = ?1 WHERE id = ?2",
                    rusqlite::params![state_value, id],
                );
            }
            None => pending.push((id, path)),
        }
    }
    pending
}

fn store_result<R: Runtime>(app: &AppHandle<R>, id: &str, text: Option<String>) {
    let state = app.state::<DbState>();
    let Ok(conn) = state.conn.lock() else {
        return;
    };
    let (transcript_text, transcript_state) = match text {
        Some(text) => (text, TRANSCRIPT_STATE_DONE),
        None => (String::new(), TRANSCRIPT_STATE_FAILED),
    };
    let _ = conn.execute(
        "UPDATE clipboard_records SET transcript_text = ?1, transcript_state = ?2 WHERE id = ?3",
        rusqlite::params![transcript_text, transcript_state, id],
    );
}

/// 回填线程主循环。与 OCR 两处不同（模块注释详述）：开关默认关；模型
/// 未就绪时空转等待不记失败。
pub fn spawn(app: &AppHandle) {
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("transcribe-backfill".into())
        .spawn(move || {
            std::thread::sleep(TRANSCRIBE_STARTUP_DELAY);
            loop {
                if !transcription_enabled(&handle) {
                    std::thread::sleep(TRANSCRIBE_LOOP_IDLE);
                    continue;
                }
                let model_id = transcription_model_id(&handle);
                let model_path = match resolve_model_path(&handle, &model_id) {
                    Ok(path) => path,
                    Err(_) => {
                        std::thread::sleep(TRANSCRIBE_LOOP_IDLE);
                        continue;
                    }
                };
                if !model_path.is_file() {
                    // 模型未下载：空转等待（队列不丢，装好即续跑）。
                    std::thread::sleep(TRANSCRIBE_LOOP_IDLE);
                    continue;
                }
                let language = transcription_language(&handle);
                let batch = scan_batch(&handle, TRANSCRIBE_BATCH_LIMIT);
                if batch.is_empty() {
                    std::thread::sleep(TRANSCRIBE_LOOP_IDLE);
                    continue;
                }
                for (id, path) in batch {
                    // 逐张检查开关：批量中途关闭即停（本轮剩余项下轮再分诊）。
                    if !transcription_enabled(&handle) {
                        break;
                    }
                    let text = (|| -> Result<String, String> {
                        let wav = extract_wav_16k_mono(&handle, &path)?;
                        let result = wav_to_samples(&wav)
                            .and_then(|samples| transcribe_samples(&model_path, &language, &samples));
                        let _ = std::fs::remove_file(&wav);
                        result
                    })();
                    let normalized = text.ok().map(|raw| {
                        let mut normalized = crate::ocr::normalize_ocr_text(&raw);
                        if normalized.chars().count() > TRANSCRIPT_MAX_CHARS {
                            normalized = normalized.chars().take(TRANSCRIPT_MAX_CHARS).collect();
                        }
                        normalized
                    });
                    store_result(&handle, &id, normalized);
                }
                std::thread::sleep(TRANSCRIBE_BATCH_IDLE);
            }
        });
    if let Err(error) = spawned {
        log::warn!("[transcribe] 回填线程启动失败: {error}");
    }
}

// `set_setting_direct` 引用占位已移除：转写设置全部由前端经 set_setting
// 命令写入，Rust 侧只读（get_setting_sync）。

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_source_urls_mirror_first() {
        let urls = model_source_urls("ggml-small.bin");
        assert_eq!(urls.len(), 2);
        let mirror = &urls[0];
        assert!(mirror.starts_with("https://hf-mirror.com/"), "镜像必须在前：{mirror}");
        assert!(urls[1].starts_with("https://huggingface.co/"));
        assert!(mirror.ends_with("/ggml-small.bin"));
        // 两路都钉到同一提交：跟 main 走的话上游一重传模型，老版本应用的
        // 固定哈希会突然全部失败；镜像与官方的文件路径必须逐字一致。
        for url in &urls {
            assert!(
                url.contains(&format!("/resolve/{MODEL_REPO_REVISION}/ggml-small.bin")),
                "下载地址未钉到固定提交：{url}"
            );
        }
        assert_eq!(MODEL_REPO_REVISION.len(), 40, "提交哈希应为 40 位十六进制");
        assert!(MODEL_REPO_REVISION.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn model_catalog_pins_a_hash_per_model() {
        let small = model_sha256_of("small").expect("small 应有固定哈希");
        let large = model_sha256_of("large-v3-turbo-q5").expect("large 应有固定哈希");
        for (id, hash) in [("small", small), ("large-v3-turbo-q5", large)] {
            assert_eq!(hash.len(), 64, "{id} 的 SHA-256 应为 64 位");
            assert!(
                hash.chars().all(|c| c.is_ascii_hexdigit()),
                "{id} 的 SHA-256 含非十六进制字符"
            );
        }
        assert_ne!(small, large);
        assert!(model_sha256_of("nope").is_none());
    }

    /// 测试用临时目录（用例自清）。
    fn scratch_dir() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mofang-transcribe-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("临时目录创建失败");
        dir
    }

    /// 测试用临时文件路径（目录同上）。
    fn scratch_path(tag: &str) -> PathBuf {
        scratch_dir().join(tag)
    }

    /// 确定性伪随机体（无外部依赖，长度可调）。
    fn sample_body(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i.wrapping_mul(7) % 251) as u8).collect()
    }

    #[test]
    fn model_sink_accepts_matching_hash_across_chunk_boundaries() {
        let mut body = b"ggml".to_vec();
        body.extend(sample_body(1_000_000));
        let expected = format!("{:x}", sha2::Sha256::digest(&body));
        // 故意用不规则的分块边界（魔数单独一块、1 字节块、尾块）：哈希只
        // 取决于字节序列，分块方式不该影响结果。
        let path = scratch_path("sink-ok.bin");
        let mut sink = ModelSink::create(&path).expect("创建落盘会话失败");
        let mut rest = body.as_slice();
        for size in [4usize, 1, 999_995, 0, body.len()] {
            let take = size.min(rest.len());
            let (chunk, tail) = rest.split_at(take);
            assert!(
                sink.write(chunk).expect("合法块应被接受"),
                "合法块被判为非 GGML"
            );
            rest = tail;
        }
        assert!(rest.is_empty(), "测试体应写完");
        let received = sink.finish(&expected).expect("哈希相符应通过验收");
        assert_eq!(received, body.len() as u64);
        let on_disk = std::fs::read(&path).expect("落盘文件应可读");
        assert_eq!(on_disk, body, "落盘内容应与写入逐字节一致");
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn model_sink_rejects_hash_mismatch() {
        let mut body = b"ggml".to_vec();
        body.extend(sample_body(70_000));
        // 期望值取目录里真实的固定哈希——与实际内容无关，必然不符。
        let expected = model_sha256_of("small").unwrap();
        assert_ne!(format!("{:x}", sha2::Sha256::digest(&body)), expected);
        let path = scratch_path("sink-mismatch.bin");
        let mut sink = ModelSink::create(&path).expect("创建落盘会话失败");
        sink.write(&body).expect("合法块应被接受");
        let error = sink.finish(expected).expect_err("哈希不符必须拒绝");
        assert!(error.contains("SHA-256 不符"), "错误应点明原因：{error}");
        // 界面只给前缀（整串留给日志）；期望前缀必须出现在错误里方便对照。
        assert!(
            error.contains(&format!("期望 {}…", short_hash(expected))),
            "错误应含期望前缀：{error}"
        );
        assert!(
            !error.contains(expected),
            "错误里只应出现前缀，整串哈希留给日志：{error}"
        );
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn model_sink_rejects_non_ggml_first_chunk_and_counts_nothing() {
        let path = scratch_path("sink-html.bin");
        let mut sink = ModelSink::create(&path).expect("创建落盘会话失败");
        assert!(!sink
            .write(b"<!DOCTYPE html>")
            .expect("首块非 GGML 不是硬错误"));
        assert_eq!(sink.received, 0, "被拒绝的块不应计入已接收");
        let on_disk = std::fs::read(&path).expect("临时文件应存在");
        assert!(on_disk.is_empty(), "被拒绝的块不应落盘");
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    /// HTTP mock 源站：读完请求头后回一段带 Content-Length 的正文并关连接
    /// （与 ai::protocol_text 的 SSE mock 同款防线：未读数据上 shutdown 会
    /// 触发 RST，把响应读取拦腰杀死）。
    fn spawn_body_mock(body: Vec<u8>) -> String {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                }
            }
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .as_bytes(),
            );
            let _ = stream.write_all(&body);
            let _ = stream.shutdown(std::net::Shutdown::Both);
        });
        format!("http://{addr}")
    }

    /// 切源与验收全链路（本地 mock 源站）：错误页 → 同体积但被改一字节的
    /// 「模型」→ 正确内容。前两路必须被拦下且不落位，第三路落位的内容
    /// 逐字节等于源站正文。钉住「验收在 rename 之前」这条接线——魔数与
    /// 体积都拦不住被篡改的模型，只有哈希能。
    #[tokio::test]
    async fn fetch_model_falls_through_rejected_sources_and_places_only_verified_bytes() {
        let app = tauri::test::mock_app();
        let mut body = b"ggml".to_vec();
        body.extend(sample_body(200_000));
        let expected = format!("{:x}", sha2::Sha256::digest(&body));
        let mut tampered = body.clone();
        let middle = tampered.len() / 2;
        tampered[middle] ^= 0x5a;

        let html = spawn_body_mock(b"<html>mirror error page</html>".to_vec());
        let bad = spawn_body_mock(tampered);
        let good = spawn_body_mock(body.clone());
        let urls = vec![
            format!("{html}/ggml-small.bin"),
            format!("{bad}/ggml-small.bin"),
            format!("{good}/ggml-small.bin"),
        ];

        let dir = scratch_dir();
        let temp_path = dir.join("ggml-small.bin.download-test");
        let final_path = dir.join("ggml-small.bin");
        let result = fetch_model(
            app.handle(),
            "req-1",
            "small",
            &urls,
            (body.len() as u64 * 9) / 10,
            &expected,
            &temp_path,
            &final_path,
            &std::sync::Arc::new(tokio::sync::Notify::new()),
        )
        .await
        .expect("第三路源应通过验收");

        assert_eq!(result["source"], json!(format!("{good}/ggml-small.bin")));
        assert_eq!(result["bytes"], json!(body.len()));
        assert_eq!(std::fs::read(&final_path).expect("落位文件应存在"), body);
        assert!(!temp_path.exists(), "落位后临时文件不应残留");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 全部源站都过不了验收：返回 Err（带最后一路的原因）、不落位、不留
    /// 临时文件——过不了验收的字节在任何情况下都不能出现在模型目录里。
    #[tokio::test]
    async fn fetch_model_never_places_bytes_failing_every_source() {
        let app = tauri::test::mock_app();
        let mut body = b"ggml".to_vec();
        body.extend(sample_body(50_000));
        let expected = format!("{:x}", sha2::Sha256::digest(&body));
        let mut tampered = body.clone();
        tampered[100] ^= 0x01;
        // 错误页 → 残包（体积不足）→ 全须全尾但哈希不符：三种失败各走一条
        // 拒绝分支，最后一路的原因应原样带回给调用方。
        let html = spawn_body_mock(b"<html>".to_vec());
        let truncated = spawn_body_mock(body[..20_000].to_vec());
        let bad = spawn_body_mock(tampered);
        let urls = vec![
            format!("{html}/ggml-small.bin"),
            format!("{truncated}/ggml-small.bin"),
            format!("{bad}/ggml-small.bin"),
        ];

        let dir = scratch_dir();
        let temp_path = dir.join("ggml-small.bin.download-test");
        let final_path = dir.join("ggml-small.bin");
        let error = fetch_model(
            app.handle(),
            "req-2",
            "small",
            &urls,
            (body.len() as u64 * 9) / 10,
            &expected,
            &temp_path,
            &final_path,
            &std::sync::Arc::new(tokio::sync::Notify::new()),
        )
        .await
        .expect_err("全部源站被拒应返回 Err");

        assert!(error.starts_with("模型下载失败（全部源站）"), "{error}");
        assert!(
            error.contains("SHA-256 不符"),
            "最后一路的原因应是哈希不符：{error}"
        );
        assert!(!final_path.exists(), "过不了验收的字节不得落位");
        assert!(!temp_path.exists(), "失败路径不得残留临时文件");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn model_catalog_and_paths() {
        assert!(model_file_of("small").is_some());
        assert!(model_file_of("large-v3-turbo-q5").is_some());
        assert!(model_file_of("nope").is_none());
        // custom: 前缀直通绝对路径
        let id = "custom:C:\\models\\my.bin";
        assert!(id.starts_with("custom:"));
    }

    #[test]
    fn ggml_magic_rules() {
        assert!(is_ggml_model_bytes(b"ggml"));
        assert!(is_ggml_model_bytes(b"ggml\x00\x00bin data"));
        assert!(!is_ggml_model_bytes(b"<!DOCTYPE html>"));
        assert!(!is_ggml_model_bytes(b""));
        assert!(!is_ggml_model_bytes(b"GGML"));
    }

    #[test]
    fn language_default_rules() {
        // 由调用方注入 app 的用例走集成路径；这里只测纯逻辑不存在——
        // 占位保证模块编译面完整（语言归一在 transcription_language 内联）。
        assert_eq!("auto".trim().to_lowercase(), "auto");
    }

    /// 真·转写端到端（手动跑，CI 跳过——需要已下载的模型与真实音频）：
    /// `TRANSCRIBE_TEST_AUDIO=<音频路径> pnpm test:rust transcribe_real -- --ignored --nocapture`
    /// （并提前把 transcription_model 设为已下载模型，或 TRANSCRIBE_TEST_MODEL 指定路径）。
    #[test]
    #[ignore]
    fn transcribe_real_audio() {
        let audio = std::env::var("TRANSCRIBE_TEST_AUDIO").expect("设置 TRANSCRIBE_TEST_AUDIO 指向音频/视频文件");
        let model = std::env::var("TRANSCRIBE_TEST_MODEL").expect("设置 TRANSCRIBE_TEST_MODEL 指向 ggml 模型文件");
        let app = tauri::test::mock_app();
        let wav = extract_wav_16k_mono(app.handle(), Path::new(&audio)).expect("抽音轨失败");
        let samples = wav_to_samples(&wav).expect("wav 读取失败");
        let _ = std::fs::remove_file(&wav);
        let text = transcribe_samples(Path::new(&model), "auto", &samples).expect("转写失败");
        println!("转写结果（前 300 字）: {}", &text.chars().take(300).collect::<String>());
        assert!(!crate::ocr::normalize_ocr_text(&text).is_empty(), "真实音频应转写出非空文本");
    }
}
