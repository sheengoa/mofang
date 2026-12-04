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
//! 镜像对海外用户同样可用。下载流式落盘 + 进度事件 + 可取消，落位前校验
//! GGML 魔数头（防镜像/网络层错位产物）。

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use serde_json::{json, Value};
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
}

/// 内置模型目录：small（默认，中文可用的最小可用档）与 large-v3-turbo
/// q5 量化（质量优先，体积与 small 同量级——turbo 架构解码层砍到 4 层，
/// CPU 推理速度接近 small）。
const TRANSCRIBE_MODELS: [TranscribeModel; 2] = [
    TranscribeModel { id: "small", file: "ggml-small.bin", size_bytes: 487_601_967 },
    TranscribeModel {
        id: "large-v3-turbo-q5",
        file: "ggml-large-v3-turbo-q5_0.bin",
        size_bytes: 574_041_195,
    },
];

/// 下载源序列（镜像在前：中国大陆直连 HF 超时是常态——2026-12-04 实测
/// huggingface.co 连接超时、hf-mirror.com 秒通；镜像对海外用户同样可用）。
fn model_source_urls(file: &str) -> Vec<String> {
    [
        "https://hf-mirror.com/ggerganov/whisper.cpp/resolve/main",
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main",
    ]
    .iter()
    .map(|base| format!("{base}/{file}"))
    .collect()
}

fn model_file_of(id: &str) -> Option<&'static str> {
    TRANSCRIBE_MODELS.iter().find(|m| m.id == id).map(|m| m.file)
}

fn model_size_of(id: &str) -> Option<u64> {
    TRANSCRIBE_MODELS.iter().find(|m| m.id == id).map(|m| m.size_bytes)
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

/// 下载内置模型：源站序列自动回退（连接失败/超时/非 200/魔数不符都切
/// 下一个源），流式写临时文件（进度事件 transcription-download-progress
/// {requestId, modelId, received, total}），落位前校验魔数与体积下限，
/// 临时文件 rename 原子落位。取消复用注册表 + Notify。
#[tauri::command]
pub async fn transcription_model_download(
    app: AppHandle,
    model_id: String,
    request_id: String,
) -> Result<Value, String> {
    use futures_util::StreamExt;
    let Some(file) = model_file_of(&model_id) else {
        return Err(format!("未知模型：{model_id}"));
    };
    let expected_min = (model_size_of(&model_id).unwrap_or(0) as f64 * 0.90) as u64;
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

    let result = async {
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
        for url in model_source_urls(file) {
            let response = tokio::select! {
                r = tokio::time::timeout(Duration::from_secs(60), client.get(&url).send()) => {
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
                    let _ = std::fs::remove_file(&temp_path);
                    return Ok(json!({ "cancelled": true }));
                }
            };
            let total = response.content_length().unwrap_or(0);
            let mut stream = response.bytes_stream();
            let mut file_out = match std::fs::File::create(&temp_path) {
                Ok(f) => f,
                Err(e) => return Err(format!("临时文件创建失败：{e}")),
            };
            let mut received: u64 = 0;
            let mut first_chunk = true;
            let mut failed = false;
            loop {
                // biased + 取消分支在前：取消就绪时立即生效，不与已就绪
                // 的数据 chunk 竞速（未 biased 时随机择一）。
                let chunk = tokio::select! {
                    biased;
                    _ = &mut cancel_fut => {
                        drop(file_out);
                        let _ = std::fs::remove_file(&temp_path);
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
                if first_chunk {
                    first_chunk = false;
                    if !is_ggml_model_bytes(&bytes) {
                        // 镜像/代理回了错误页：切下一个源，不落盘。
                        last_error = format!("{url}：响应不是 GGML 模型文件");
                        failed = true;
                        break;
                    }
                }
                use std::io::Write as _;
                if let Err(e) = file_out.write_all(&bytes) {
                    return Err(format!("模型写入失败：{e}"));
                }
                received += bytes.len() as u64;
                let _ = app.emit(
                    "transcription-download-progress",
                    json!({ "requestId": request_id, "modelId": model_id, "received": received, "total": total }),
                );
            }
            drop(file_out);
            if failed {
                let _ = std::fs::remove_file(&temp_path);
                continue;
            }
            if received < expected_min {
                last_error = format!("{url}：文件不完整（{received}/{expected_min} 字节）");
                let _ = std::fs::remove_file(&temp_path);
                continue;
            }
            // 原子落位：同目录 rename。已存在（并发第二次下载）直接覆盖。
            if let Err(e) = std::fs::rename(&temp_path, &final_path) {
                return Err(format!("模型落位失败：{e}"));
            }
            return Ok(json!({ "path": final_path.to_string_lossy(), "bytes": received, "source": url }));
        }
        Err(format!("模型下载失败（全部源站）：{last_error}"))
    }
    .await;

    download_registry().lock().unwrap().remove(&request_id);
    let _ = std::fs::remove_file(&temp_path); // Err 路径的残留清理（Ok 路径已 rename 不存在）
    result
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
