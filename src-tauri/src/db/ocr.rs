//! 图片文字提取（OCR）入检索：把资源域图片记录的图内文字提取进库，
//! 与标题/备注/标签/文本正文一起构成「找得到」。平台原生引擎、完全本地
//! 零云：Windows 走 Windows.Media.Ocr（WinRT，系统内置离线识别，依赖
//! 系统安装对应语言包）；Linux 走 tesseract CLI（系统安装，二进制缺失
//! 则能力静默缺席——与 xdotool/xclip 粘贴环境自检同一降级哲学）。
//!
//! 提取是纯后台增量回填，不挂事件钩子：启动延迟 10s（让开启动 IO 高峰，
//! 同 error_report 惯例）起扫「待提取」批，处理完休眠 30s 再扫——休眠
//! 后的重扫天然兼作新增图片的增量拾取。状态机（clipboard_records.ocr_state）
//! 0=待提取（新行默认），1=已处理（有文本或无需提取），2=失败/跳过（终态，
//! 不自动重试：反复烧 CPU 换不来识别质量，识别失败多半是图本身不合适）。
//! 文件缺失或超大（>20MB）也归 2；外部替换图片内容的场景留给后续迭代。
//!
//! V1 边界：独立图片文件（type=image，或 file 记录按扩展名判图）参与；
//! .md 暂存的图片附件不提取（正文文本本身可搜，图内文字暂缺）。
//!
//! 文字框提取（`extract_text_boxes`）是同引擎的第二个出口，服务截图
//! 翻译（ingest/screenshot/translate.rs）：不只取全文，还取每行的位置——
//! Windows 走 OcrResult.Lines 的词框聚合，Linux 走 tesseract TSV 输出；
//! 预处理可能缩放图像，框坐标随缩放系数映射回原图。

use std::path::{Path, PathBuf};
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

use crate::db::{get_setting_sync, DbState};

/// OCR 提取的文本长度上限（字符）：超长图（整页文档截图）截断存储——
/// 检索命中只需要前缀，全量存库只会放大载荷。
const OCR_TEXT_MAX_CHARS: usize = 4000;
/// 单文件提取的大小上限：超大图识别慢且收益低，直接归失败态。
const OCR_FILE_MAX_BYTES: u64 = 20 * 1024 * 1024;
/// 批大小与轮询间隔：批间休眠兼作增量拾取，无待处理时空转更长。
const OCR_BATCH_LIMIT: usize = 50;
const OCR_BATCH_IDLE: Duration = Duration::from_secs(30);
const OCR_LOOP_IDLE: Duration = Duration::from_secs(60);
/// 启动延迟：与错误上报启动扫描同一惯例。
const OCR_STARTUP_DELAY: Duration = Duration::from_secs(10);

/// ocr_state 取值。PENDING（0）没有具名常量：行存在即视为待处理，
/// 生产路径只写终态（DONE/FAILED），PENDING 仅测试断言用到。
#[cfg(test)]
const OCR_STATE_PENDING: i64 = 0;
const OCR_STATE_DONE: i64 = 1;
const OCR_STATE_FAILED: i64 = 2;

/// 设置键：资源库区「图片文字检索」开关，默认开（本地处理、一次性成本）。
pub(crate) const OCR_SETTING_KEY: &str = "ocr_search_enabled";

fn ocr_enabled(app: &AppHandle) -> bool {
    get_setting_sync(app, OCR_SETTING_KEY).map(|v| v != "0").unwrap_or(true)
}

// ── 文本规整（跨平台共用，纯函数可测） ─────────────────────────

/// 统一换行、压平空白、截断到上限：OCR 原始输出常有碎行与多余空格，
/// 存库前规整成适合 contains 检索与未来展示的形态。CJK 邻接的特殊
/// 处理：Windows.Media.Ocr 对中文按字切分（「剪 切 板」），若保留字间
/// 空格，「剪切板」的 contains 检索永远落空——两侧都是 CJK 字符的
/// 空白直接丢弃，英文单词间空格照常保留。
/// CJK 邻接判定（统一换行压平时丢字间空白、段落拼接时免空格的共用规则）。
pub(crate) fn is_cjk_like(ch: char) -> bool {
    matches!(ch,
        '\u{4e00}'..='\u{9fff}'   // CJK 统一表意文字
        | '\u{3400}'..='\u{4dbf}' // 扩展 A
        | '\u{3000}'..='\u{303f}' // CJK 标点
        | '\u{ff00}'..='\u{ffef}' // 全角形式
        | '\u{3040}'..='\u{30ff}' // 假名
    )
}

pub(crate) fn normalize_ocr_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(OCR_TEXT_MAX_CHARS * 2));
    let mut chars = raw.chars().peekable();
    let mut last_was_space = true; // 行首空白不保留
    let mut last_emitted_cjk = false;
    while let Some(ch) = chars.next() {
        let is_space_like = matches!(ch, '\r' | '\n' | '\t' | ' ' | '\u{0b}' | '\u{0c}');
        if is_space_like {
            if last_was_space {
                continue;
            }
            // CJK 邻接（前一个已输出字符与下一个待输出字符都是 CJK）：丢空白。
            if last_emitted_cjk && chars.peek().is_some_and(|next| is_cjk_like(*next)) {
                continue;
            }
            last_was_space = true;
            out.push(' ');
            continue;
        }
        last_was_space = false;
        last_emitted_cjk = is_cjk_like(ch);
        out.push(ch);
        if out.chars().count() >= OCR_TEXT_MAX_CHARS {
            break;
        }
    }
    out.trim_end().to_string()
}

// ── 平台引擎 ───────────────────────────────────────────────────

/// OCR 前的图像预处理：解码 → 暗底反色 → 尺寸钳制 → 重编码 PNG 字节。
/// 反色是硬需求：Windows.Media.Ocr（以及大多数 OCR 引擎）按「深色文字
/// 浅色背景」训练/调优，暗色主题截图与终端截图（白字黑底）不反色会
/// 静默产出乱码——首启验证时真实踩中（设置页暗色截图只出 5 个碎字）。
/// 均值亮度 < 阈值即判暗底；只采样不逐像素求均值，超大图也瞬时完成。
/// 尺寸钳制上限由调用方传入（Windows 用引擎 MaxImageDimension，超大图
/// 引擎直接失灵；Linux 固定 4000px）。解码失败（异形格式）返回 Err，
/// 调用方回退原图路径直接喂引擎/CLI。
fn prep_ocr_png(path: &Path, max_dimension: u32) -> Result<Vec<u8>, String> {
    prep_ocr_png_with_scale(path, max_dimension).map(|prepared| prepared.bytes)
}

/// 预处理产物：PNG 字节 + 坐标映射信息。scale = 喂图宽度 / 原图宽度
/// （等比缩放横纵同系数），文字框从喂图坐标系除以 scale 回原图。
pub(crate) struct PreparedPng {
    pub bytes: Vec<u8>,
    pub scale: f64,
    pub width: u32,
    pub height: u32,
}

fn prep_ocr_png_with_scale(path: &Path, max_dimension: u32) -> Result<PreparedPng, String> {
    const DARK_LUMA_THRESHOLD: u8 = 110;
    let image = image::open(path).map_err(|e| format!("图像解码失败: {e}"))?;
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 {
        return Err("空图像".to_string());
    }

    // 暗底检测：luma8 每像素每步长采样（步长 16 ≈ 1/256 像素量）。
    let luma = image.to_luma8();
    let mut total: u64 = 0;
    let mut samples: u64 = 0;
    let stride = 16 * usize::from(luma.width() >= 16 * 16) + 1;
    for y in (0..luma.height()).step_by(stride) {
        for x in (0..luma.width()).step_by(stride) {
            total += u64::from(luma.get_pixel(x, y).0[0]);
            samples += 1;
        }
    }
    let mean = if samples == 0 { 255 } else { (total / samples) as u8 };
    let processed = if mean < DARK_LUMA_THRESHOLD {
        image::DynamicImage::ImageLuma8(imageproc_invert(&luma))
    } else {
        image
    };

    // 尺寸调整：超过引擎上限等比缩小；小图（长边 < 2400）放大 2 倍——
    // Windows.Media.Ocr 不做内部放大，UI 截图/聊天截图的 12-16px 小字
    // 直接喂只有零星碎字，2 倍后可用（对照实验：同一暗色设置截图，
    // 1600px 出 5 个碎字，3200px 出完整标签词）。放大后仍不越引擎上限。
    let longest = processed.width().max(processed.height());
    let processed = if longest > max_dimension {
        let scale = f64::from(max_dimension) / f64::from(longest);
        processed.resize(
            (f64::from(processed.width()) * scale).round() as u32,
            (f64::from(processed.height()) * scale).round() as u32,
            image::imageops::FilterType::Triangle,
        )
    } else if longest < 2400 && longest > 0 {
        let scale = (f64::from(max_dimension) / f64::from(longest)).min(2.0);
        processed.resize(
            (f64::from(processed.width()) * scale).round() as u32,
            (f64::from(processed.height()) * scale).round() as u32,
            image::imageops::FilterType::Triangle,
        )
    } else {
        processed
    };

    let mut png = Vec::new();
    processed
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| format!("PNG 重编码失败: {e}"))?;
    // 缩放系数取实际输出尺寸（round 造成的偏差以实报为准）。
    let scale = f64::from(processed.width()) / f64::from(width);
    Ok(PreparedPng { bytes: png, scale, width, height })
}

/// luma8 反转（语义同 imageops::invert 对 Luma8 的行为：逐字节取反）。
fn imageproc_invert(luma: &image::GrayImage) -> image::GrayImage {
    image::ImageBuffer::from_fn(luma.width(), luma.height(), |x, y| {
        let pixel = luma.get_pixel(x, y);
        image::Luma([255 - pixel.0[0]])
    })
}

#[cfg(target_os = "windows")]
mod engine {
    use std::path::Path;
    use std::sync::OnceLock;

    use windows::core::{ComInterface, HSTRING};
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::{OcrEngine, OcrLine, OcrResult, OcrWord};
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, IRandomAccessStream};
    use windows::Storage::StorageFile;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    /// 引擎可用性缓存：创建一次（语言包缺失时恒 None，后续调用直接失败）。
    static ENGINE: OnceLock<Option<OcrEngine>> = OnceLock::new();

    fn cached_engine() -> Option<OcrEngine> {
        ENGINE
            .get_or_init(|| {
                unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() };
                // 首选用户语言列表（跟随系统语言），缺失时逐个试探常见语言。
                if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
                    return Some(engine);
                }
                for tag in ["zh-Hans", "zh-Hant", "en-US"] {
                    if let Ok(language) = Language::CreateLanguage(&HSTRING::from(tag)) {
                        if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&language) {
                            return Some(engine);
                        }
                    }
                }
                None
            })
            .clone()
    }

    /// 探测引擎可用性：仅供测试断言（生产走 extract 的失败路径提示）。
    #[cfg(test)]
    pub(super) fn available() -> bool {
        cached_engine().is_some()
    }

    pub(super) fn extract(path: &Path) -> Result<String, String> {
        let engine = cached_engine().ok_or("OCR 引擎不可用（缺少系统语言包）")?;
        extract_with_engine(&engine, path)
    }

    pub(super) fn extract_with_engine(engine: &OcrEngine, path: &Path) -> Result<String, String> {
        // 上限取引擎实报值（静态属性，随设备浮动）；取不到时保守 4096。
        let max_dimension = OcrEngine::MaxImageDimension().unwrap_or(4096).max(1024);
        // 预处理（暗底反色 + 钳制）成功 → 内存流喂引擎；解码失败 → 原图
        // 直读兜底（异形格式宁可按原样试，也不直接判失败）。
        if let Ok(png_bytes) = super::prep_ocr_png(path, max_dimension) {
            return extract_from_png_bytes(engine, &png_bytes);
        }
        let (stream, _file) = open_file_stream(path)?;
        let recognized = recognize_result(engine, &stream)?;
        recognized
            .Text()
            .map(|t| t.to_string())
            .map_err(|e| format!("读取识别结果失败: {e}"))
    }

    /// 文字框提取：与 extract 同一预处理与引擎，但收集每行的位置与文本。
    /// 框在引擎坐标系里收集，再按预处理缩放系数映射回原图坐标。
    pub(super) fn extract_boxes(path: &Path) -> Result<Vec<super::OcrTextBox>, String> {
        let engine = cached_engine().ok_or("OCR 引擎不可用（缺少系统语言包）")?;
        let max_dimension = OcrEngine::MaxImageDimension().unwrap_or(4096).max(1024);
        match super::prep_ocr_png_with_scale(path, max_dimension) {
            Ok(prepared) => {
                // 流所有者（writer/file）必须活过识别调用：WinRT 包装对象
                // 析构会关闭底层流（真机踩过：writer 提前 drop → 识别报
                // 0x80000013「该对象已关闭」），故随流一并返回持有。
                let (stream, _writer) = open_png_stream(&prepared.bytes)?;
                let fed = recognize_result(&engine, &stream)?;
                Ok(super::map_boxes_to_original(
                    result_lines_to_boxes(&fed),
                    prepared.scale,
                    Some((prepared.width, prepared.height)),
                ))
            }
            Err(_) => {
                // 解码失败兜底：原图直读，坐标本就是原图坐标。
                let (stream, _file) = open_file_stream(path)?;
                let fed = recognize_result(&engine, &stream)?;
                Ok(super::map_boxes_to_original(result_lines_to_boxes(&fed), 1.0, None))
            }
        }
    }

    /// 内存 PNG → 识别流。返回 (流, DataWriter)：writer 析构关流，调用方
    /// 必须持有到识别完成。
    fn open_png_stream(png_bytes: &[u8]) -> Result<(IRandomAccessStream, DataWriter), String> {
        let stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
        let writer = DataWriter::CreateDataWriter(&stream).map_err(|e| e.to_string())?;
        writer.WriteBytes(png_bytes).map_err(|e| e.to_string())?;
        writer
            .StoreAsync()
            .and_then(|op| op.get())
            .map_err(|e| format!("写入内存流失败: {e}"))?;
        writer.FlushAsync().and_then(|op| op.get()).map_err(|e| e.to_string())?;
        stream.Seek(0).map_err(|e| e.to_string())?;
        let as_stream = stream.cast::<IRandomAccessStream>().map_err(|e| e.to_string())?;
        Ok((as_stream, writer))
    }

    /// 文件 → 读取流。返回 (流, StorageFile)：同持引用防底层句柄提前释放。
    fn open_file_stream(path: &Path) -> Result<(IRandomAccessStream, StorageFile), String> {
        let path_text = path.to_string_lossy().to_string();
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path_text))
            .and_then(|op| op.get())
            .map_err(|e| format!("打开图片失败: {e}"))?;
        let stream = file
            .OpenReadAsync()
            .and_then(|op| op.get())
            .map_err(|e| format!("读取图片流失败: {e}"))?;
        let as_stream = stream.cast::<IRandomAccessStream>().map_err(|e| format!("读取图片流失败: {e}"))?;
        Ok((as_stream, file))
    }

    fn extract_from_png_bytes(engine: &OcrEngine, png_bytes: &[u8]) -> Result<String, String> {
        let (stream, _writer) = open_png_stream(png_bytes)?;
        let recognized = recognize_result(engine, &stream)?;
        recognized
            .Text()
            .map(|t| t.to_string())
            .map_err(|e| format!("读取识别结果失败: {e}"))
    }

    fn recognize_result(
        engine: &OcrEngine,
        stream: &IRandomAccessStream,
    ) -> Result<OcrResult, String> {
        let decoder = BitmapDecoder::CreateAsync(stream)
            .and_then(|op| op.get())
            .map_err(|e| format!("解码图片失败: {e}"))?;
        // 显式 Bgra8 + Ignore alpha：无参 GetSoftwareBitmapAsync 会保留
        // 源图 alpha（PNG 普遍 RGBA），引擎对带 alpha 位图静默产出乱码
        // ——首启验证真实踩中（反色完美的预处理产物仍只出碎字）。
        let bitmap = decoder
            .GetSoftwareBitmapConvertedAsync(
                windows::Graphics::Imaging::BitmapPixelFormat::Bgra8,
                windows::Graphics::Imaging::BitmapAlphaMode::Ignore,
            )
            .and_then(|op| op.get())
            .map_err(|e| format!("解码位图失败: {e}"))?;
        engine
            .RecognizeAsync(&bitmap)
            .and_then(|op| op.get())
            .map_err(|e| format!("识别失败: {e}"))
    }

    /// OcrResult → 行框列表（引擎坐标系）：行框 = 词框并集，文本取行文本
    /// （行文本缺失时退回词拼接——引擎契约上行文本恒有，退一条防改版）。
    fn result_lines_to_boxes(recognized: &OcrResult) -> Vec<super::OcrTextBox> {
        let Ok(lines) = recognized.Lines() else {
            return Vec::new();
        };
        lines
            .into_iter()
            .filter_map(|line: OcrLine| {
                let text = line.Text().ok()?.to_string_lossy().to_string();
                if text.trim().is_empty() {
                    return None;
                }
                let words = line.Words().ok()?;
                let union = words
                    .into_iter()
                    .filter_map(|word: OcrWord| word.BoundingRect().ok())
                    .fold(None::<windows::Foundation::Rect>, |acc, r| match acc {
                        None => Some(r),
                        Some(acc) => Some(windows::Foundation::Rect {
                            X: acc.X.min(r.X),
                            Y: acc.Y.min(r.Y),
                            Width: (acc.X + acc.Width).max(r.X + r.Width) - acc.X.min(r.X),
                            Height: (acc.Y + acc.Height).max(r.Y + r.Height) - acc.Y.min(r.Y),
                        }),
                    })?;
                let x = union.X.round() as i32;
                let y = union.Y.round() as i32;
                let width = union.Width.round() as i32;
                let height = union.Height.round() as i32;
                (width > 0 && height > 0).then(|| super::OcrTextBox {
                    x,
                    y,
                    width,
                    height,
                    text: text.to_string(),
                })
            })
            .collect()
    }
}

#[cfg(not(target_os = "windows"))]
mod engine {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::OnceLock;

    /// tesseract 存在性缓存：`--version` 探测一次（二进制缺失恒不可用）。
    static AVAILABLE: OnceLock<bool> = OnceLock::new();

    fn tesseract(args: &[&str]) -> Result<String, String> {
        let output = Command::new("tesseract")
            .args(args)
            .output()
            .map_err(|_| "tesseract 不可用（未安装或不在 PATH）".to_string())?;
        if !output.status.success() {
            return Err(format!(
                "tesseract 失败: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    /// 探测 tesseract 可用性：仅供测试断言（生产走 extract 的失败路径提示）。
    #[cfg(test)]
    pub(super) fn available() -> bool {
        *AVAILABLE.get_or_init(|| Command::new("tesseract").arg("--version").output().is_ok())
    }

    /// 预处理后的 PNG 落临时文件喂 tesseract（CLI 只收路径）；预处理失败
    /// （异形格式）回退原图。识别完即删临时文件。
    pub(super) fn extract(path: &Path) -> Result<String, String> {
        let target = prepare_input(path)?;
        let run = || -> Result<String, String> {
            // 首选中英双语包；未装 chi_sim 时退回默认语言（eng）。
            let path_text = target.to_string_lossy().to_string();
            let bilingual = tesseract(&[&path_text, "stdout", "-l", "chi_sim+eng"]);
            match bilingual {
                Ok(text) => Ok(text),
                Err(first) => tesseract(&[&path_text, "stdout"]).map_err(|second| {
                    if second.contains("tesseract 不可用") {
                        second
                    } else {
                        format!("{first}；退回默认语言仍失败: {second}")
                    }
                }),
            }
        };
        let result = run();
        cleanup_input(&target, path);
        result
    }

    /// 文字框提取：同一预处理，tesseract 改走 TSV 输出（词框 → 行框），
    /// 重试形状与 extract 一致；框坐标按预处理缩放系数映射回原图。
    pub(super) fn extract_boxes(path: &Path) -> Result<Vec<super::OcrTextBox>, String> {
        let prepared = super::prep_ocr_png_with_scale(path, 4000).ok();
        let (target, scale, orig) = match &prepared {
            Some(p) => (write_temp_png(&p.bytes)?, p.scale, Some((p.width, p.height))),
            None => (path.to_path_buf(), 1.0, None),
        };
        let run = || -> Result<Vec<super::OcrTextBox>, String> {
            let path_text = target.to_string_lossy().to_string();
            let bilingual = tesseract(&[&path_text, "stdout", "-l", "chi_sim+eng", "tsv"]);
            match bilingual {
                Ok(tsv) => Ok(super::parse_tsv_boxes(&tsv)),
                Err(first) => {
                    let second = tesseract(&[&path_text, "stdout", "tsv"]).map_err(|e| {
                        if e.contains("tesseract 不可用") {
                            e
                        } else {
                            format!("{first}；退回默认语言仍失败: {e}")
                        }
                    })?;
                    Ok(super::parse_tsv_boxes(&second))
                }
            }
        };
        let result = run().map(|boxes| super::map_boxes_to_original(boxes, scale, orig));
        cleanup_input(&target, path);
        result
    }

    /// 预处理成功 → PNG 字节落临时文件；失败 → 原路径直用。
    fn write_temp_png(png_bytes: &[u8]) -> Result<PathBuf, String> {
        let temp = std::env::temp_dir().join(format!(
            "mofang-ocr-{}.png",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&temp, png_bytes).map_err(|e| format!("临时文件写入失败: {e}"))?;
        Ok(temp)
    }

    /// 统一的输入准备：预处理成功喂临时 PNG，失败回退原路径。
    fn prepare_input(path: &Path) -> Result<PathBuf, String> {
        match super::prep_ocr_png(path, 4000) {
            Ok(png_bytes) => write_temp_png(&png_bytes),
            Err(_) => Ok(path.to_path_buf()),
        }
    }

    fn cleanup_input(target: &Path, original: &Path) {
        if target != original {
            let _ = std::fs::remove_file(target);
        }
    }
}

/// 引擎探测：仅供测试断言（生产端点直接走 extract，不可用即在错误文案里体现）。
#[cfg(test)]
pub(crate) fn ocr_available() -> bool {
    engine::available()
}

pub(crate) fn extract_text(path: &Path) -> Result<String, String> {
    engine::extract(path)
}

// ── 文字框提取（截图翻译用，同引擎第二出口）────────────────────

/// 单行文字框：原图像素坐标 + 行文本。行是 OCR 引擎的天然输出单元
/// （Windows OcrLine / tesseract TSV 的 line 组），段落聚类由调用方做。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OcrTextBox {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub text: String,
}

pub(crate) fn extract_text_boxes(path: &Path) -> Result<Vec<OcrTextBox>, String> {
    engine::extract_boxes(path)
}

/// 引擎坐标系（预处理后图）的行框映射回原图坐标：÷scale 四舍五入后与
/// 原图边界取交集（负坐标裁头、越界裁尾）；完全出界、退化框（宽高 ≤0）
/// 与空白文本整框丢弃。
fn map_boxes_to_original(
    boxes: Vec<OcrTextBox>,
    scale: f64,
    orig: Option<(u32, u32)>,
) -> Vec<OcrTextBox> {
    let rescale = if scale > f64::EPSILON && (scale - 1.0).abs() > 1e-9 {
        1.0 / scale
    } else {
        1.0
    };
    let (max_w, max_h) = orig
        .map(|(w, h)| (i32::try_from(w).unwrap_or(i32::MAX), i32::try_from(h).unwrap_or(i32::MAX)))
        .unwrap_or((i32::MAX, i32::MAX));
    boxes
        .into_iter()
        .filter_map(|mut b| {
            if b.text.trim().is_empty() {
                return None;
            }
            if rescale != 1.0 {
                b.x = (f64::from(b.x) * rescale).round() as i32;
                b.y = (f64::from(b.y) * rescale).round() as i32;
                b.width = (f64::from(b.width) * rescale).round() as i32;
                b.height = (f64::from(b.height) * rescale).round() as i32;
            }
            let right = b.x.saturating_add(b.width).min(max_w);
            let bottom = b.y.saturating_add(b.height).min(max_h);
            b.x = b.x.max(0);
            b.y = b.y.max(0);
            b.width = right - b.x;
            b.height = bottom - b.y;
            (b.width > 0 && b.height > 0).then_some(b)
        })
        .collect()
}

/// tesseract TSV 输出解析：词行（level=5）按 block/par/line 分组成行框，
/// 行框取词框并集、文本按词拼接。坐标为喂图坐标系（调用方再映射回原图）。
/// 列序 tesseract 固定：level page block par line word left top width
/// height conf text；conf 负值（未判可信度）同样收，只要文本非空。
/// Linux 生产路径专用，但解析单测跨平台执行（Windows 测试构建也编译）。
#[cfg(any(not(target_os = "windows"), test))]
fn parse_tsv_boxes(raw: &str) -> Vec<OcrTextBox> {
    use std::collections::HashMap;

    struct LineGroup {
        min_x: i32,
        min_y: i32,
        max_x: i32,
        max_y: i32,
        words: Vec<String>,
    }
    let mut order: Vec<(i64, i64, i64)> = Vec::new();
    let mut groups: HashMap<(i64, i64, i64), LineGroup> = HashMap::new();
    for row in raw.lines().skip(1) {
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let Ok(level) = cols[0].trim().parse::<i64>() else {
            continue;
        };
        if level != 5 {
            continue;
        }
        let Ok((block, par, line)) =
            (|| Ok::<_, std::num::ParseIntError>((cols[2].trim().parse()?, cols[3].trim().parse()?, cols[4].trim().parse()?)))()
        else {
            continue;
        };
        let text = cols[11].trim();
        if text.is_empty() {
            continue;
        }
        let (Ok(left), Ok(top), Ok(width), Ok(height)) = (
            cols[6].trim().parse::<i32>(),
            cols[7].trim().parse::<i32>(),
            cols[8].trim().parse::<i32>(),
            cols[9].trim().parse::<i32>(),
        ) else {
            continue;
        };
        let key = (block, par, line);
        if !groups.contains_key(&key) {
            order.push(key);
            groups.insert(
                key,
                LineGroup { min_x: left, min_y: top, max_x: left + width, max_y: top + height, words: Vec::new() },
            );
        }
        let group = groups.get_mut(&key).expect("组刚已插入");
        group.min_x = group.min_x.min(left);
        group.min_y = group.min_y.min(top);
        group.max_x = group.max_x.max(left + width);
        group.max_y = group.max_y.max(top + height);
        group.words.push(text.to_string());
    }
    order
        .into_iter()
        .filter_map(|key| groups.remove(&key))
        .map(|g| OcrTextBox {
            x: g.min_x,
            y: g.min_y,
            width: g.max_x - g.min_x,
            height: g.max_y - g.min_y,
            text: g.words.join(" "),
        })
        .collect()
}

// ── 回填扫描 ───────────────────────────────────────────────────

fn is_image_path(path: &str) -> bool {
    crate::media::media_kind::media_kind_for_path(Path::new(path)) == crate::media::media_kind::MediaKind::Image
}

/// 拉取一批待提取行并在库内就地分诊：
/// - 图片扩展名 → 返回待提取 (id, path)
/// - 非图片资源行（含 .md 暂存）→ 置 1（无需提取，永不再扫）
/// - 图片但文件缺失/超限 → 置 2（跳过终态；复活场景见模块注释）
/// - 图片刚落盘（<60s）→ 本轮跳过（保持 0）：文件可能仍在写盘，此刻
///   解码失败会被误判成永久失败；等下一轮（30s 后）再提取。
fn scan_batch<R: Runtime>(app: &AppHandle<R>, limit: usize) -> Vec<(String, PathBuf)> {
    const FRESH_FILE_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);
    let state = app.state::<DbState>();
    let conn = match state.conn.lock() {
        Ok(conn) => conn,
        Err(_) => return Vec::new(),
    };
    let mut stmt = match conn.prepare(
        "SELECT id, COALESCE(type, 'file'), COALESCE(resource_path, ''), COALESCE(content, '')
         FROM clipboard_records
         WHERE storage_mode = 'resource' AND COALESCE(ocr_state, 0) = 0
         LIMIT ?1",
    ) {
        Ok(stmt) => stmt,
        Err(_) => return Vec::new(),
    };
    let rows = match stmt.query_map([limit as i64], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    }) {
        Ok(rows) => rows,
        Err(_) => return Vec::new(),
    };
    // 先物化再写库：UPDATE 与 SELECT 同连接交叉（游标未走完就改行）
    // 在 SQLite 里语义暧昧，物化后游标已关闭，写就是纯写。
    let scanned: Vec<(String, String, String, String)> = rows
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_default();
    let mut pending = Vec::new();
    for (id, record_type, resource_path, content) in scanned {
        // 图片路径兜底：独立图片记录的 path 字段可能落在 content（历史行）。
        let path_text = if resource_path.is_empty() { content } else { resource_path };
        let image = record_type == "image" || (record_type == "file" && is_image_path(&path_text));
        let path = PathBuf::from(&path_text);
        let verdict = if !image {
            Some(OCR_STATE_DONE)
        } else if !path.is_file() {
            Some(OCR_STATE_FAILED)
        } else {
            match std::fs::metadata(&path) {
                Ok(meta) if meta.len() > OCR_FILE_MAX_BYTES => Some(OCR_STATE_FAILED),
                Ok(meta) => {
                    // 刚落盘的文件本轮不碰（可能仍在写盘），保持待提取。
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
                Err(_) => Some(OCR_STATE_FAILED),
            }
        };
        match verdict {
            Some(state_value) => {
                let _ = conn.execute(
                    "UPDATE clipboard_records SET ocr_state = ?1 WHERE id = ?2",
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
    let (ocr_text, ocr_state) = match text {
        Some(text) => (text, OCR_STATE_DONE),
        None => (String::new(), OCR_STATE_FAILED),
    };
    let _ = conn.execute(
        "UPDATE clipboard_records SET ocr_text = ?1, ocr_state = ?2 WHERE id = ?3",
        rusqlite::params![ocr_text, ocr_state, id],
    );
}

/// 回填线程主循环：延迟启动 → 扫描批 → 逐张提取 → 休眠再扫。
/// 每轮与每批前检查开关，关闭即整轮空转（已提取的文本保留，重开继续）。
pub fn spawn(app: &AppHandle) {
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("ocr-backfill".into())
        .spawn(move || {
            std::thread::sleep(OCR_STARTUP_DELAY);
            loop {
                if !ocr_enabled(&handle) {
                    std::thread::sleep(OCR_LOOP_IDLE);
                    continue;
                }
                let batch = scan_batch(&handle, OCR_BATCH_LIMIT);
                if batch.is_empty() {
                    std::thread::sleep(OCR_LOOP_IDLE);
                    continue;
                }
                for (id, path) in batch {
                    // 逐张检查开关：批量中途关闭即停（本轮剩余项下轮再分诊）。
                    if !ocr_enabled(&handle) {
                        break;
                    }
                    let text = match extract_text(&path) {
                        Ok(raw) => {
                            let normalized = normalize_ocr_text(&raw);
                            if normalized.is_empty() {
                                // 识别成功但无文字（风景图等）：归已处理，不再重试。
                                Some(String::new())
                            } else {
                                Some(normalized)
                            }
                        }
                        Err(_) => None,
                    };
                    store_result(&handle, &id, text);
                }
                std::thread::sleep(OCR_BATCH_IDLE);
            }
        });
    if let Err(error) = spawned {
        log::warn!("[ocr] 回填线程启动失败: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use rusqlite::Connection;

    use super::*;
    use crate::db::{ensure_schema, get_resource_records_inner};

    /// mock app + 全量 schema + 资源库目录指向临时目录（同 tag_tests 惯例）。
    fn test_app() -> (tauri::App<tauri::test::MockRuntime>, PathBuf) {
        let app = tauri::test::mock_app();
        let root = std::env::temp_dir().join(format!(
            "copy-creator-ocr-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let root = crate::db::simplify_windows_path(&root.canonicalize().unwrap());
        let conn = Connection::open_in_memory().unwrap();
        ensure_schema(&conn).unwrap();
        conn.execute(
            "UPDATE settings SET value = ?1 WHERE key = 'resource_library_path'",
            [&root.to_string_lossy().to_string()],
        )
        .unwrap();
        app.manage(DbState {
            conn: std::sync::Mutex::new(conn),
        });
        (app, root)
    }

    fn insert_resource(conn: &Connection, id: &str, record_type: &str, path: &str) {
        conn.execute(
            "INSERT INTO clipboard_records (id, type, content, created_at, storage_mode, resource_path)
             VALUES (?1, ?2, ?2, '2026-01-01T00:00:00Z', 'resource', ?3)",
            rusqlite::params![id, record_type, path],
        )
        .unwrap();
    }

    fn ocr_state_of(conn: &Connection, id: &str) -> i64 {
        conn.query_row(
            "SELECT COALESCE(ocr_state, 0) FROM clipboard_records WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn normalize_collapses_whitespace_and_caps_length() {
        assert_eq!(normalize_ocr_text("  行一 \r\n\r\n  行二\t词  "), "行一 行二词");
        let long = "字".repeat(OCR_TEXT_MAX_CHARS + 100);
        assert_eq!(normalize_ocr_text(&long).chars().count(), OCR_TEXT_MAX_CHARS);
        assert_eq!(normalize_ocr_text("   "), "");

        // CJK 字间空白丢弃：Windows OCR 把中文按字切开，保留空格会让
        // contains 检索永远落空；英文单词间空格与中英边界空格保留。
        assert_eq!(normalize_ocr_text("剪 切 板 · 设 置"), "剪切板 · 设置");
        assert_eq!(normalize_ocr_text("settings 剪切板 快捷键"), "settings 剪切板快捷键");
        assert_eq!(normalize_ocr_text("EN 最 多 使 用"), "EN 最多使用");
    }

    #[test]
    fn parse_tsv_boxes_groups_words_into_lines() {
        // tesseract TSV 固定列序（\t 分隔）：level page block par line word
        // left top width height conf text。两行（block1: 两个英文词；block2
        // 一个 CJK 词），词框并集成行框、文本按词拼接，首行表头与 level≠5
        // 行、列数不足行跳过。
        let tsv = [
            "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext",
            "1\t1\t0\t0\t0\t0\t0\t0\t200\t100\t-1",
            "5\t1\t1\t1\t1\t1\t10\t20\t40\t12\t96.0\tHello",
            "5\t1\t1\t1\t1\t2\t54\t20\t60\t12\t95.0\tworld",
            "4\t1\t1\t1\t2\t0\t0\t0\t0\t0\t-1",
            "5\t1\t2\t1\t1\t1\t30\t60\t80\t14\t97.0\t剪切板",
        ]
        .join("\n");
        let boxes = parse_tsv_boxes(&tsv);
        assert_eq!(
            boxes,
            vec![
                OcrTextBox { x: 10, y: 20, width: 104, height: 12, text: "Hello world".into() },
                OcrTextBox { x: 30, y: 60, width: 80, height: 14, text: "剪切板".into() },
            ]
        );
        assert!(parse_tsv_boxes("level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n").is_empty());
    }

    #[test]
    fn map_boxes_to_original_rescales_and_clamps() {
        // 预处理放大 2 倍：框坐标减半映射回原图；越界框 clamp 进边界，
        // 空白文本与退化框丢弃。
        let fed = vec![
            OcrTextBox { x: 20, y: 40, width: 100, height: 24, text: "Hi".into() },
            OcrTextBox { x: 900, y: 0, width: 400, height: 20, text: "溢出".into() },
            OcrTextBox { x: 0, y: 0, width: 10, height: 10, text: "  ".into() },
            OcrTextBox { x: 0, y: 0, width: 1, height: 0, text: "扁".into() },
        ];
        let mapped = map_boxes_to_original(fed, 2.0, Some((500, 400)));
        assert_eq!(
            mapped,
            vec![
                OcrTextBox { x: 10, y: 20, width: 50, height: 12, text: "Hi".into() },
                // x=450 落在界内，宽 200 clamp 到剩余 50px。
                OcrTextBox { x: 450, y: 0, width: 50, height: 10, text: "溢出".into() },
            ]
        );
        // scale = 1（无缩放）不重排坐标；orig 未知时不 clamp。
        let plain = vec![OcrTextBox { x: 5, y: 5, width: 10, height: 10, text: "a".into() }];
        assert_eq!(map_boxes_to_original(plain.clone(), 1.0, None), plain);
    }

    #[test]
    fn scan_classifies_images_nonimages_and_missing_files() {
        let (app, root) = test_app();
        let handle = app.handle().clone();
        let real_image = root.join("photo.png");
        {
            let mut file = std::fs::File::create(&real_image).unwrap();
            file.write_all(b"fake-png-bytes").unwrap();
            // 回拨修改时间躲开「刚落盘跳过」窗口（否则会被当作写盘中跳过本轮）。
            file.set_times(
                std::fs::FileTimes::new()
                    .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(120)),
            )
            .unwrap();
        }
        let huge_image = root.join("huge.jpg");
        {
            let file = std::fs::File::create(&huge_image).unwrap();
            file.set_len(OCR_FILE_MAX_BYTES + 1).unwrap();
            file.set_times(
                std::fs::FileTimes::new()
                    .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(120)),
            )
            .unwrap();
        }
        {
            let state = handle.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            insert_resource(&conn, "img-real", "image", &real_image.to_string_lossy());
            insert_resource(&conn, "img-huge", "image", &huge_image.to_string_lossy());
            insert_resource(&conn, "img-missing", "image", &root.join("gone.png").to_string_lossy());
            insert_resource(&conn, "md-stash", "file", &root.join("笔记.md").to_string_lossy());
        }

        let pending = scan_batch(&handle, 50);
        let pending_ids: Vec<&str> = pending.iter().map(|(id, _)| id.as_str()).collect();
        // 真实图片进待提取批；超大图/缺文件/非图片在库内就地分诊。
        assert_eq!(pending_ids, vec!["img-real"]);

        let state = handle.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        assert_eq!(ocr_state_of(&conn, "img-huge"), OCR_STATE_FAILED);
        assert_eq!(ocr_state_of(&conn, "img-missing"), OCR_STATE_FAILED);
        assert_eq!(ocr_state_of(&conn, "md-stash"), OCR_STATE_DONE);
        assert_eq!(ocr_state_of(&conn, "img-real"), OCR_STATE_PENDING);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn search_hits_ocr_text_but_payload_stays_clean() {
        let (app, _root) = test_app();
        let handle = app.handle().clone();
        {
            let state = handle.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            insert_resource(&conn, "shot-1", "image", "C:\\lib\\screenshot.png");
            conn.execute(
                "UPDATE clipboard_records SET ocr_text = ?1 WHERE id = 'shot-1'",
                ["会议纪要 deadline 周五"],
            )
            .unwrap();
            insert_resource(&conn, "shot-2", "image", "C:\\lib\\other.png");
        }

        // 图内文字参与搜索命中（大小写不敏感）。
        for query in ["会议纪要", "DEADLINE"] {
            let found = get_resource_records_inner(
                &handle, Some(query.into()), None, None, None, None, None,
            )
            .unwrap();
            assert_eq!(found.len(), 1, "query {query} should hit ocr text");
            assert_eq!(found[0]["id"], "shot-1");
        }
        // OCR 文本是纯检索维度：列表载荷不带（卡片/详情不展示）。
        let all = get_resource_records_inner(&handle, None, None, None, None, None, None).unwrap();
        assert!(all.iter().all(|record| record.get("ocr_text").is_none()));
    }

    /// 转写文本与 OCR 同口径（transcribe.rs 接线，2026-12-04）：参与搜索
    /// 命中、不进列表载荷。语音里的关键词从此搜得到，但卡片/详情不展示。
    #[test]
    fn search_hits_transcript_text_but_payload_stays_clean() {
        let (app, _root) = test_app();
        let handle = app.handle().clone();
        {
            let state = handle.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            insert_resource(&conn, "clip-1", "video", "C:\\lib\\第一集.mp4");
            conn.execute(
                "UPDATE clipboard_records SET transcript_text = ?1 WHERE id = 'clip-1'",
                ["大家好欢迎收看本期节目 预算 五百块"],
            )
            .unwrap();
            insert_resource(&conn, "clip-2", "video", "C:\\lib\\第二集.mp4");
        }
        for query in ["预算", "欢迎收看"] {
            let found = get_resource_records_inner(
                &handle, Some(query.into()), None, None, None, None, None,
            )
            .unwrap();
            assert_eq!(found.len(), 1, "query {query} should hit transcript");
            assert_eq!(found[0]["id"], "clip-1");
        }
        let all = get_resource_records_inner(&handle, None, None, None, None, None, None).unwrap();
        assert!(all.iter().all(|record| record.get("transcript_text").is_none()));
    }

    #[test]
    fn store_result_writes_text_and_terminal_states() {
        let (app, _root) = test_app();
        let handle = app.handle().clone();
        {
            let state = handle.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            insert_resource(&conn, "a", "image", "C:\\lib\\a.png");
            insert_resource(&conn, "b", "image", "C:\\lib\\b.png");
        }
        store_result(&handle, "a", Some("提取文本".into()));
        store_result(&handle, "b", None);
        let state = handle.state::<DbState>();
        let conn = state.conn.lock().unwrap();
        let (text, state_value): (String, i64) = conn
            .query_row(
                "SELECT COALESCE(ocr_text,''), COALESCE(ocr_state,0) FROM clipboard_records WHERE id='a'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((text.as_str(), state_value), ("提取文本", OCR_STATE_DONE));
        assert_eq!(ocr_state_of(&conn, "b"), OCR_STATE_FAILED);
    }

    /// 真实引擎端到端（手动跑，CI 跳过——引擎随系统语言包浮动，无红绿语义）：
    /// `OCR_TEST_IMAGE=<图片路径> [OCR_TEST_LANGUAGE=zh-Hans-CN] pnpm test:rust ocr_real_engine -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn ocr_real_engine_extracts_text() {
        let path = std::env::var("OCR_TEST_IMAGE").expect("设置 OCR_TEST_IMAGE 指向一张带文字的图片");

        // Windows 专属：可强制识别语言做对拍（OCR_TEST_LANGUAGE=zh-Hans-CN）。
        #[cfg(target_os = "windows")]
        if let Ok(tag) = std::env::var("OCR_TEST_LANGUAGE") {
            use windows::Globalization::Language;
            use windows::Media::Ocr::OcrEngine;
            let language = Language::CreateLanguage(&windows::core::HSTRING::from(tag.as_str()))
                .expect("语言标签非法");
            let engine =
                OcrEngine::TryCreateFromLanguage(&language).expect("该语言无可用 OCR 引擎");
            let text = engine::extract_with_engine(&engine, Path::new(&path)).expect("提取失败");
            println!("强制语言 {tag} 输出（前 300 字）: {}", &text.chars().take(300).collect::<String>());
            return;
        }

        assert!(ocr_available(), "OCR 引擎应可用（系统需装中文或英文语言包）");
        // 调试观察：设置 OCR_DEBUG_PREP_DIR 落盘预处理产物，核对反色/钳制。
        let prepared = prep_ocr_png(Path::new(&path), 4096);
        if let (Ok(png_bytes), Ok(dir)) = (
            prepared,
            std::env::var("OCR_DEBUG_PREP_DIR"),
        ) {
            let out = std::path::PathBuf::from(dir).join("ocr-prep-debug.png");
            std::fs::write(&out, &png_bytes).unwrap();
            println!("预处理产物已落盘: {}", out.display());
        }
        let text = extract_text(Path::new(&path)).expect("提取不应失败");
        println!("OCR 输出（前 300 字）: {}", &text.chars().take(300).collect::<String>());
        assert!(!normalize_ocr_text(&text).is_empty(), "真实截图应提取出非空文本");
    }

    /// 文字框提取真机端到端（手动跑，CI 跳过，同上）：
    /// `OCR_TEST_IMAGE=<图片路径> pnpm test:rust ocr_real_engine_boxes -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn ocr_real_engine_boxes() {
        let path = std::env::var("OCR_TEST_IMAGE").expect("设置 OCR_TEST_IMAGE 指向一张带文字的图片");
        assert!(ocr_available(), "OCR 引擎应可用（系统需装中文或英文语言包）");
        let boxes = extract_text_boxes(Path::new(&path)).expect("框提取不应失败");
        assert!(!boxes.is_empty(), "真实截图应提取出非空行框");
        for b in &boxes {
            println!(
                "({:>4},{:>4} {:>4}x{:>3}) {}",
                b.x, b.y, b.width, b.height,
                &b.text.chars().take(60).collect::<String>()
            );
        }
    }
}
