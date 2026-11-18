//! 墨坊 MoFang — X11 径向窗口输入区域诊断（开发用取证工具，不随安装包分发）。
//!
//! 背景：Linux 常驻模型下，径向菜单窗口隐藏后仍映射在屏幕上，"隐形"依赖
//! X11 input shape 清空（点击穿透）。若该机制在任何时序下失效，屏幕上会
//! 出现一块看不见但拦截点击的区域——用户感知为"桌面某些区域无法点击"。
//! 该机制现仍活跃于 `src/radial_window.rs`（`apply_radial_input_shape`），
//! 本工具为该缺陷类型的常备取证手段。
//!
//! 用法（怀疑出现隐形拦截区时立即运行）：
//!
//! ```bash
//! cargo build --release --bin mofang-doctor
//! ./target/release/mofang-doctor
//! ```
//!
//! 输出：墨坊全部映射中的顶层窗口、几何位置、input shape 矩形，并对
//! "input shape 非空的隐形窗口"（拦截嫌疑）给出醒目标注。输出可直接贴给
//! 开发者，配合 `~/.local/share/ai.sheengo.mofang/logs/` 下同时刻日志交叉
//! 定位。仅支持 X11 会话；纯只读，不修改任何状态。
//!
//! 实现说明：x11rb 纯 Rust X11 客户端读 WM_CLASS / WM_NAME / 几何 / Shape
//! 扩展，自包含无第三方运行时依赖（替代原 Python 版所需的 python-xlib）。
//! 输出格式与原 Python 脚本逐行对齐（原取证输出仍可对照）。
//!
//! x11rb API 约定（本文件写法均经 Linux target 交叉编译验证）：
//! - `extension_information` 在超 trait `RequestConnection` 上，须同时导入
//!   `RequestConnection`（子 trait `Connection` 的导入不会带出超 trait 方法）；
//! - shape 协议惯用自由函数 `shape::get_rectangles(&conn, ...)`（trait 侧
//!   方法带 `shape_` 前缀）；
//! - 请求返回 `Result<Cookie, ConnectionError>`，cookie 的 `.reply()` 返回
//!   `Result<Reply, ReplyError>`，两错误不同型——统一 `map_err(ReplyError::from)`
//!   （errors.rs 提供 From）后 `and_then(reply)`，逐窗口按 `Err` 跳过。

#[cfg(target_os = "linux")]
fn main() {
    std::process::exit(run());
}

/// 诊断主体。窗口识别口径：WM_CLASS / WM_NAME 任一含 mofang（大小写不敏感）
/// 即视为应用窗口——应用未显式设 WM_CLASS，X11 下由窗口管理器从二进制名/
/// 应用 id 推导，实际取值形态随启动方式浮动（"mofang"/"MoFang"/
/// "ai.sheengo.mofang"），故按大小写不敏感子串匹配而非枚举。
#[cfg(target_os = "linux")]
fn run() -> i32 {
    use x11rb::connection::{Connection, RequestConnection as _};
    use x11rb::errors::ReplyError;
    use x11rb::protocol::shape;
    use x11rb::protocol::xproto::{ConnectionExt as _, MapState};

    /// 连接错误与回复错误统一为 Option：请求失败或回复失败都不进统计
    /// （诊断场景无需区分，逐窗口跳过即可）。
    macro_rules! soft_reply {
        ($req:expr) => {
            $req.map_err(ReplyError::from).and_then(|c| c.reply()).ok()
        };
    }

    if let Ok(session) = std::env::var("XDG_SESSION_TYPE") {
        if session != "x11" {
            println!("提示: 当前会话为 {session},本脚本仅对 X11 会话有意义");
        }
    }

    let (conn, screen_num) = match x11rb::connect(None) {
        Ok(c) => c,
        Err(e) => {
            println!("无法连接 X 显示服务({e})——请在 X11 会话中运行");
            return 1;
        }
    };
    let root = conn.setup().roots[screen_num].root;

    // 顶层窗口 = 根窗口直接子级（与 xwininfo -tree 输出最浅层一致）。
    let Some(tree) = soft_reply!(conn.query_tree(root)) else {
        println!("QueryTree 失败");
        return 1;
    };
    let children = tree.children;
    if children.is_empty() {
        println!("未找到任何顶层窗口");
        return 1;
    }

    let wm_class_atom = intern_atom(&conn, "WM_CLASS");
    let wm_name_atom = intern_atom(&conn, "WM_NAME");

    // Shape 扩展可用性（对应原版 python-xlib 缺失分支）。
    let shape_ext = conn
        .extension_information(shape::X11_EXTENSION_NAME)
        .ok()
        .flatten();

    let mut intercept_found = false;
    let mut seen_app_window = false;
    for &win in &children {
        let hay = format!(
            "{} {}",
            string_property(&conn, win, wm_class_atom).unwrap_or_default(),
            string_property(&conn, win, wm_name_atom).unwrap_or_default(),
        )
        .to_lowercase();
        if !hay.contains("mofang") {
            continue;
        }
        let Some(attrs) = soft_reply!(conn.get_window_attributes(win)) else {
            continue;
        };
        if attrs.map_state != MapState::VIEWABLE {
            continue;
        }
        // 1x1/10x10 的 GTK/DBus 辅助窗口跳过。
        let Some(geom) = soft_reply!(conn.get_geometry(win)) else {
            continue;
        };
        if geom.width <= 50 || geom.height <= 50 {
            continue;
        }
        // 绝对屏幕坐标（xwininfo "Absolute upper-left" 的等价计算）。
        let Some(pos) = soft_reply!(conn.translate_coordinates(win, root, geom.x, geom.y)) else {
            continue;
        };
        if shape_ext.is_none() {
            println!("需要 X11 Shape 扩展才能读 input shape");
            return 1;
        }
        let Some(reply) = soft_reply!(shape::get_rectangles(&conn, win, shape::SK::INPUT)) else {
            continue;
        };
        let rects = reply.rectangles;
        seen_app_window = true;
        let label = format!(
            "0x{win:x} {}x{}+{}+{}",
            geom.width, geom.height, pos.dst_x, pos.dst_y
        );
        if rects.is_empty() {
            println!("[穿透正常] {label}  input shape = 空(点击全部穿透)");
            continue;
        }
        intercept_found = true;
        println!("[拦截区] {label}(若此刻径向菜单正显示在屏幕上,这属于菜单\
                  本身,正常;菜单已隐藏时则为缺陷现场)");
        for r in &rects {
            // 屏幕坐标以 i32 求和（dst 与相对偏移都用 i16 极端值时会溢出）。
            let screen_x = i32::from(pos.dst_x) + i32::from(r.x);
            let screen_y = i32::from(pos.dst_y) + i32::from(r.y);
            println!(
                "    拦截区: 相对窗口 ({},{}) {}x{}  → 屏幕 ({},{}) {}x{}",
                r.x, r.y, r.width, r.height, screen_x, screen_y, r.width, r.height
            );
        }
    }

    if !seen_app_window {
        println!("未发现映射中的墨坊可见窗口(应用未运行或全部隐藏)");
        return 0;
    }
    if intercept_found {
        println!("\n结论:存在 input shape 非空的墨坊窗口。若屏幕上没有\
                  可见的径向菜单,即复现'隐形拦截区'缺陷——请原样保留本输出,\
                  并同时收集同时刻应用日志:~/.local/share/ai.sheengo.mofang/logs/");
    } else {
        println!("\n结论:当前无 input shape 非空的墨坊窗口,看不到拦截区。\
                  下次出现'某些区域点不动'时立即运行本工具取证。");
    }
    0
}

/// 取原子；失败回退 ATOM 0（后续按属性读空处理,不 panic）。
#[cfg(target_os = "linux")]
fn intern_atom(
    conn: &impl x11rb::connection::RequestConnection,
    name: &str,
) -> x11rb::protocol::xproto::Atom {
    use x11rb::errors::ReplyError;
    use x11rb::protocol::xproto::ConnectionExt as _;
    conn.intern_atom(false, name.as_bytes())
        .map_err(ReplyError::from)
        .and_then(|c| c.reply())
        .map(|r| r.atom)
        .unwrap_or(x11rb::protocol::xproto::Atom::from(0u32))
}

/// 读 STRING 属性并按空白拼接（WM_CLASS 为 "instance\0class\0" 双段）。
#[cfg(target_os = "linux")]
fn string_property(
    conn: &impl x11rb::connection::RequestConnection,
    win: x11rb::protocol::xproto::Window,
    atom: x11rb::protocol::xproto::Atom,
) -> Option<String> {
    use x11rb::errors::ReplyError;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
    let reply = conn
        .get_property(false, win, atom, AtomEnum::STRING, 0, 1_048_576)
        .map_err(ReplyError::from)
        .and_then(|c| c.reply())
        .ok()?;
    if reply.value.is_empty() {
        return None;
    }
    Some(
        reply
            .value
            .split(|&b| b == 0)
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// 非 Linux 平台编译为提示桩（诊断目标只对 Linux 有意义）。
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("mofang-doctor 仅支持 Linux（X11 会话）；本平台无需此诊断工具。");
    std::process::exit(1);
}
