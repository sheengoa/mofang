//! 截图抓帧层：屏幕区域 → RGBA 帧 + 纯函数工具（裁剪 / PNG 编码）。
//!
//! 平台矩阵（v1 口径，README 同步说明）：
//! - Windows：GDI BitBlt（SRCCOPY|CAPTUREBLT）从虚拟屏 DC 抓任意矩形，
//!   含分层窗口；物理像素口径（进程为 per-monitor DPI aware）。
//! - Linux X11：x11rb GetImage 从根窗口抓矩形（根坐标 = 全局物理坐标）。
//! - Linux Wayland：合成器不允许客户端任意读屏，走 xdg-desktop-portal
//!   Screenshot（interactive=true，系统截图 UI 选区后回传成图）——形态
//!   与 X11/Windows 不同：回传即最终选区，应用内不再二次框选。
//!
//! 抓帧只在此文件发生；编排（窗口/事件/动作）在 mod.rs。

use super::Frame;

/// 抓取请求：区域抓帧（全局物理坐标矩形）或交互式抓帧（Wayland portal）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptureRequest {
    Region {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
    Interactive,
}

pub(crate) fn capture(request: CaptureRequest) -> Result<Frame, String> {
    match request {
        CaptureRequest::Interactive => {
            // 非 Wayland 平台没有系统级交互选区；调用方按会话类型发起请求。
            #[cfg(target_os = "linux")]
            {
                return portal_screenshot();
            }
            #[cfg(not(target_os = "linux"))]
            {
                Err("当前平台不支持系统交互式截图".to_string())
            }
        }
        CaptureRequest::Region { x, y, width, height } => {
            if width == 0 || height == 0 {
                return Err("抓取区域为空".to_string());
            }
            // 上限防御：虚拟屏奇形怪状时别把内存吃爆（8K×8K≈128MB RGBA）。
            if width > 16_384 || height > 16_384 {
                return Err("抓取区域过大".to_string());
            }
            #[cfg(target_os = "windows")]
            {
                capture_region_windows(x, y, width, height)
            }
            #[cfg(target_os = "linux")]
            {
                if super::is_wayland() {
                    return Err("Wayland 下请使用系统交互式截图".to_string());
                }
                capture_region_x11(x, y, width, height)
            }
            #[cfg(not(any(target_os = "windows", target_os = "linux")))]
            {
                let _ = (x, y, width, height);
                Err("当前平台暂不支持截图".to_string())
            }
        }
    }
}

// ── 纯函数：BGRA→RGBA 与裁剪 ────────────────────────────────────────

/// GDI/X11 的 32bpp 布局是 BGRA（X 侧 alpha 位无意义），统一转 RGBA 并把
/// alpha 补满 255（后续 arboard / PNG 编码都要不透明语义）。就地转换：
/// 入参缓冲直接改写返回，免整帧克隆（4K 帧约 33MB，触发路径上每次克隆
/// 都是纯浪费）。
pub(crate) fn bgra_to_rgba(mut bgra: Vec<u8>) -> Vec<u8> {
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    bgra
}

/// 从整帧裁出矩形（图像像素坐标）。越界部分被钳回帧内；结果宽高至少
/// 1px。返回 None 表示与帧完全无交集（调用方按参数错误处理）。
/// 生产路径走 crop_rgba（借像素免克隆）；本克隆版是测试断言的便利封装。
#[cfg(test)]
pub(crate) fn crop_frame(frame: &Frame, x: i64, y: i64, width: i64, height: i64) -> Option<Frame> {
    crop_rgba(&frame.rgba, frame.width, frame.height, x, y, width, height)
}

/// crop_frame 的借像素版本：调用方能借到 rgba 时免整帧克隆（4K 帧约
/// 33MB，动作命令逐次克隆没有意义）。
pub(crate) fn crop_rgba(
    rgba: &[u8],
    frame_width: u32,
    frame_height: u32,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
) -> Option<Frame> {
    let (fw, fh) = (i64::from(frame_width), i64::from(frame_height));
    if width <= 0 || height <= 0 || fw == 0 || fh == 0 {
        return None;
    }
    // 规整成「帧内交集」：起点钳进帧内、终点钳回帧边界，无交集（选区
    // 完全落在帧外）返回 None。
    let left = x.max(0);
    let top = y.max(0);
    let right = (x + width).min(fw);
    let bottom = (y + height).min(fh);
    if right <= left || bottom <= top {
        return None;
    }
    let crop_w = (right - left) as u32;
    let crop_h = (bottom - top) as u32;
    let mut out = vec![0u8; (crop_w as usize) * (crop_h as usize) * 4];
    let row_bytes = (crop_w as usize) * 4;
    for row in 0..crop_h as usize {
        let src_row = (top as usize + row) * (fw as usize) * 4 + (left as usize) * 4;
        out[row * row_bytes..(row + 1) * row_bytes]
            .copy_from_slice(&rgba[src_row..src_row + row_bytes]);
    }
    Some(Frame {
        rgba: out,
        width: crop_w,
        height: crop_h,
    })
}

pub(crate) fn encode_png(frame: &Frame) -> Result<Vec<u8>, String> {
    let img = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba.clone())
        .ok_or_else(|| "帧尺寸与像素数不一致".to_string())?;
    // Fast 压缩档：编码只服务于动作落盘（入库/贴图/OCR）——用户按完按钮
    // 等结果的路径，延迟敏感；压缩率略降（体积 +10~20%）换数倍编码提速
    // （debug 构建整屏默认档实测 700ms+，Fast 档约 1/3）。
    let mut out = std::io::Cursor::new(Vec::new());
    let encoder = image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    );
    img.write_with_encoder(encoder)
        .map_err(|e| format!("PNG 编码失败: {e}"))?;
    Ok(out.into_inner())
}

// ── Windows：虚拟屏 DC BitBlt ───────────────────────────────────────

#[cfg(target_os = "windows")]
fn capture_region_windows(x: i32, y: i32, width: u32, height: u32) -> Result<Frame, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDCW, DeleteDC, DeleteObject,
        GetDIBits, SelectObject, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, DIB_RGB_COLORS,
        HGDIOBJ, RGBQUAD, SRCCOPY,
    };

    // Null 结尾的宽字符 "DISPLAY"：不带设备名的 DISPLAY DC = 虚拟屏
    // （全部显示器拼合），原点在主屏左上角，负坐标覆盖左侧/上侧屏幕。
    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }
    let driver = wide("DISPLAY");

    // SAFETY: 参数均为合法的 NUL 结尾宽字符串或 NULL；DC/位图句柄按 GDI
    // 约定成对释放（DeleteObject/DeleteDC）。进程为 per-monitor DPI
    // aware（tauri 初始化），DC 坐标即物理像素。
    unsafe {
        let screen = CreateDCW(PCWSTR::from_raw(driver.as_ptr()), PCWSTR::null(), PCWSTR::null(), None);
        if screen.is_invalid() {
            return Err("创建屏幕 DC 失败".to_string());
        }
        let mem = CreateCompatibleDC(screen);
        if mem.is_invalid() {
            let _ = DeleteDC(screen);
            return Err("创建内存 DC 失败".to_string());
        }
        let bitmap = CreateCompatibleBitmap(screen, width as i32, height as i32);
        if bitmap.is_invalid() {
            let _ = DeleteDC(mem);
            let _ = DeleteDC(screen);
            return Err("创建抓帧位图失败".to_string());
        }
        let old: HGDIOBJ = SelectObject(mem, HGDIOBJ(bitmap.0));

        let blit = BitBlt(
            mem,
            0,
            0,
            width as i32,
            height as i32,
            screen,
            x,
            y,
            SRCCOPY | CAPTUREBLT,
        );
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // 负高 = 自顶向下的行序（与前端/裁剪坐标一致）。
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0, // BI_RGB
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD::default()],
        };
        let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
        let read_lines = GetDIBits(
            mem,
            bitmap,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let ok = blit.is_ok() && read_lines == height as i32;

        // 顺序还原再销毁：位图仍挂在 mem DC 上时删除是未定义行为。
        SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(mem);
        let _ = DeleteDC(screen);

        if !ok {
            return Err("抓屏失败（BitBlt/GetDIBits）".to_string());
        }
        Ok(Frame {
            rgba: bgra_to_rgba(bgra),
            width,
            height,
        })
    }
}

// ── Linux X11：根窗口 GetImage ──────────────────────────────────────

#[cfg(target_os = "linux")]
fn capture_region_x11(x: i32, y: i32, width: u32, height: u32) -> Result<Frame, String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};

    let (conn, screen_num) = x11rb::connect(None).map_err(|e| format!("连接 X 服务器失败: {e}"))?;
    let root = conn
        .setup()
        .roots
        .get(screen_num)
        .map(|s| s.root)
        .ok_or("无可用屏幕")?;
    if width > u16::MAX as u32 || height > u16::MAX as u32 {
        return Err("抓取区域过大（X11 单次请求上限 65535）".to_string());
    }
    let image = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            root,
            x as i16,
            y as i16,
            width as u16,
            height as u16,
            !0u32,
        )
        .map_err(|e| format!("GetImage 请求失败: {e}"))?
        .reply()
        .map_err(|e| format!("GetImage 失败: {e}"))?;

    // Z_PIXMAP 按 root_depth 解释：24/32 位深均为 BGRX 4 字节布局
    // （X 协议规定 Z 格式低位在前）。奇异位深（16 等）直接拒绝——
    // 现代桌面不存在，宁可报错也不给用户一张错色图。
    match image.depth {
        24 | 32 => {}
        other => return Err(format!("不支持的屏幕位深: {other}（需 24/32）")),
    }
    let expected = (width as usize) * (height as usize) * 4;
    if image.data.len() < expected {
        return Err(format!("X11 帧数据不完整（{} < {expected}）", image.data.len()));
    }
    Ok(Frame {
        rgba: bgra_to_rgba(image.data[..expected].to_vec()),
        width,
        height,
    })
}

// ── Linux Wayland：xdg-desktop-portal Screenshot（interactive） ────

/// 经 xdg-desktop-portal 的 Screenshot 接口发起系统交互式截图。返回帧
/// 来自系统截图 UI 的选区结果（portal 把结果落成临时文件并回传 URI）。
/// 依赖：会话总线上存在 org.freedesktop.portal.Desktop（GNOME/KDE 的
/// xdg-desktop-impl 均提供）；用户拒绝选区时 portal 回 response=1。
#[cfg(target_os = "linux")]
fn portal_screenshot() -> Result<Frame, String> {
    use std::collections::HashMap;

    use zbus::blocking::Proxy;
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    let connection =
        zbus::blocking::Connection::session().map_err(|e| format!("连接会话总线失败: {e}"))?;
    let portal = Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
    )
    .map_err(|e| format!("创建截图门户代理失败: {e}"))?;

    // handle_token 决定 Request 对象路径，用于等待 Response 信号。
    let token = format!("mofang_{}", uuid::Uuid::new_v4().simple());
    let options: HashMap<&str, Value> = HashMap::from([
        ("handle_token", Value::from(token.as_str())),
        // interactive=true：让系统截图 UI 选区（否则多数实现直接全屏）。
        ("interactive", Value::from(true)),
    ]);
    let handle: OwnedObjectPath = portal
        .call("Screenshot", &("", &options))
        .map_err(|e| format!("发起系统截图失败: {e}"))?;

    let request = Proxy::new(
        &connection,
        handle.as_str(),
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Request",
    )
    .map_err(|e| format!("监听截图回执失败: {e}"))?;

    // 用户可能在系统 UI 里琢磨很久：阻塞等第一帧 Response（读盘/解码
    // 都在 blocking_io 线程上，不占 UI 线程）。超时 10 分钟视为放弃。
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
    let mut signals = request
        .receive_signal("Response")
        .map_err(|e| format!("等待截图回执失败: {e}"))?;
    // zbus 5 的阻塞版 SignalIterator 只有无限阻塞的 next()（无
    // next_timeout）：把 next() 放到守护线程上，用 recv_timeout 兑现
    // 10 分钟放弃线。超时放弃后守护线程仍停在 next() 上，随会话结束
    // /进程退出回收（每放弃一次截图驻留一个阻塞线程，可接受）。
    let (signal_tx, signal_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = signal_tx.send(signals.next());
    });
    let message = signal_rx
        .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
        .map_err(|_| "等待截图回执超时（10 分钟），已放弃".to_string())?
        .ok_or_else(|| "系统截图会话已结束".to_string())?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = message
        .body()
        .deserialize()
        .map_err(|e| format!("解析截图回执失败: {e}"))?;
    if code != 0 {
        return Err("已取消系统截图".to_string());
    }
    // OwnedValue → &str 走 TryFrom（zvariant 5 无 to_str 快捷方法）。
    let uri = results
        .get("uri")
        .and_then(|value| <&str>::try_from(value).ok())
        .map(str::to_string)
        .ok_or_else(|| "系统截图未返回结果文件".to_string())?;
    read_portal_image_uri(&uri)
}

/// portal 回传 `file:///…` URI → 读文件 → 解码为 Frame。解码后立即删除
/// 临时文件（portal 结果文件在 /run/user/<uid>/doc 下，留着无意义）。
#[cfg(target_os = "linux")]
fn read_portal_image_uri(uri: &str) -> Result<Frame, String> {
    let path = uri
        .strip_prefix("file://")
        .ok_or_else(|| format!("系统截图返回了不认识的地址: {uri}"))?;
    // percent-decode 由简驭繁：portal 结果路径不含转义字符，原样使用；
    // 万一带 % 序列也只影响读不到（报错），不会越权。
    let bytes = std::fs::read(path).map_err(|e| format!("读取截图结果失败: {e}"))?;
    let _ = std::fs::remove_file(path);
    let img = image::load_from_memory(&bytes).map_err(|e| format!("解码截图结果失败: {e}"))?;
    let (width, height) = (img.width(), img.height());
    Ok(Frame {
        rgba: img.to_rgba8().into_raw(),
        width,
        height,
    })
}

// ── 测试 ────────────────────────────────────────────────────────────

#[cfg(test)]
mod capture_tests {
    use super::*;

    fn solid(width: u32, height: u32, r: u8, g: u8, b: u8) -> Frame {
        let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for _ in 0..(width as usize) * (height as usize) {
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
        Frame { rgba, width, height }
    }

    #[test]
    fn bgra_to_rgba_swaps_channels_and_saturates_alpha() {
        let out = bgra_to_rgba(vec![1, 2, 3, 0, 4, 5, 6, 7]);
        assert_eq!(out, vec![3, 2, 1, 255, 6, 5, 4, 255]);
    }

    #[test]
    fn crop_frame_returns_exact_interior() {
        // 2x2 帧右下角单像素分色，裁 1x1 应取到 (1,1) 像素。
        let mut frame = solid(2, 2, 0, 0, 0);
        let start = (1 * 2 + 1) * 4;
        frame.rgba[start..start + 4].copy_from_slice(&[9, 8, 7, 255]);
        let crop = crop_frame(&frame, 1, 1, 1, 1).unwrap();
        assert_eq!((crop.width, crop.height), (1, 1));
        assert_eq!(&crop.rgba[..4], &[9, 8, 7, 255]);
    }

    #[test]
    fn crop_frame_clamps_out_of_bounds_request() {
        let frame = solid(10, 10, 1, 2, 3);
        // 负起点与超界宽高都被钳回帧内。
        let crop = crop_frame(&frame, -5, -5, 100, 100).unwrap();
        assert_eq!((crop.width, crop.height), (10, 10));
        // 完全在帧外的请求返回 None。
        assert!(crop_frame(&frame, 20, 20, 5, 5).is_none());
        // 零尺寸/反向尺寸同样 None。
        assert!(crop_frame(&frame, 0, 0, 0, 5).is_none());
        assert!(crop_frame(&frame, 0, 0, -1, 5).is_none());
    }

    #[test]
    fn crop_frame_keeps_row_stride_of_source() {
        // 3x2 分行着色：第 0 行红、第 1 行蓝。裁 y=1 的 3x1 必须整行是蓝，
        // 行错位（把源行距当目标行距）会拿到红蓝混合。
        let mut frame = solid(3, 2, 0, 0, 0);
        for px in frame.rgba.chunks_exact_mut(4).take(3) {
            px.copy_from_slice(&[255, 0, 0, 255]);
        }
        for px in frame.rgba.chunks_exact_mut(4).skip(3) {
            px.copy_from_slice(&[0, 0, 255, 255]);
        }
        let crop = crop_frame(&frame, 0, 1, 3, 1).unwrap();
        assert_eq!((crop.width, crop.height), (3, 1));
        assert!(crop.rgba.chunks_exact(4).all(|px| px == [0, 0, 255, 255]));
    }

    #[test]
    fn encode_png_roundtrips_dimensions() {
        let frame = solid(4, 3, 250, 1, 2);
        let png = encode_png(&frame).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!((img.width(), img.height()), (4, 3));
        assert_eq!(img.get_pixel(2, 1).0, [250, 1, 2, 255]);
    }

    /// 真屏分阶段耗时基准（默认忽略：需要真实桌面会话）。显式运行：
    /// `cargo test capture_real_screen_bench -- --ignored --nocapture`
    /// （加 `--release` 量产物级数字）。只读屏，不开任何窗口，不打扰用户。
    #[test]
    #[ignore = "需要真实桌面；显式 --ignored 运行"]
    fn capture_real_screen_bench() {
        #[cfg(target_os = "windows")]
        {
            use windows::Win32::UI::WindowsAndMessaging::{
                GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN,
            };
            // 主屏物理像素，与进程 DPI 感知口径一致。
            let width = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1) as u32;
            let height = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1) as u32;
            println!("主屏 {width}x{height}");

            let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;

            let t0 = std::time::Instant::now();
            let frame = capture_region_windows(0, 0, width, height).expect("capture");
            let capture_ms = ms(t0.elapsed());

            // capture 内部已含一次 swizzle；这里对同尺寸缓冲再独立计一次
            // 通道转换耗时（纯 CPU 字节操作，输入布局不影响成本口径）。
            let t1 = std::time::Instant::now();
            let rgba = bgra_to_rgba(frame.rgba.clone());
            let swizzle_ms = ms(t1.elapsed());
            assert_eq!(rgba.len(), frame.rgba.len());

            let t2 = std::time::Instant::now();
            let png = encode_png(&frame).expect("encode");
            let encode_ms = ms(t2.elapsed());

            println!(
                "capture {capture_ms:.1}ms | bgra→rgba {swizzle_ms:.1}ms | png 编码 {encode_ms:.1}ms（{}MB）",
                png.len() / 1024 / 1024
            );
        }
    }
}
