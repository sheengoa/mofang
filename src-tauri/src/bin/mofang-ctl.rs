//! 墨坊 MoFang — IPC 控制器（随 Linux 安装包分发的独立小二进制）。
//!
//! 绑定 Ubuntu 自定义快捷键（设置 → 键盘 → 键盘快捷键 → 自定义快捷键）：
//!
//! | 名称             | 命令                      | 建议快捷键     |
//! |:---              |:---                       |:---            |
//! | 墨坊 — 窗口      | `mofang-ctl show`         | `Ctrl+Shift+V` |
//! | 墨坊 — 径向菜单  | `mofang-ctl radial`       | `Ctrl+Shift+B` |
//! | 墨坊 — 新建内容  | `mofang-ctl new-clipboard`| `Ctrl+Shift+N` |
//! | 墨坊 — 截图      | `mofang-ctl screenshot`   | `Ctrl+Shift+A` |
//!
//! 经 Unix domain socket 与运行中的应用通信（服务端见 `src/ipc.rs`）。
//! 仅依赖 std + libc（取 uid 推导 socket 兜底路径），与服务端同仓编译：
//! `cargo build --release --bin mofang-ctl`（打包落位由 scripts/build-mofang-ctl.mjs 负责）。

#[cfg(unix)]
fn main() {
    std::process::exit(run());
}

/// 纯 std 实现的控制器主体，独立于 tauri 栈（链接产物 ~数百 KB）。
#[cfg(unix)]
fn run() -> i32 {
    use std::io::{Read, Write};
    use std::net::Shutdown;
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::process::Command;
    use std::time::{Duration, Instant};

    const COMMANDS: [&str; 6] = ["show", "toggle", "radial", "new-clipboard", "screenshot", "ping"];

    let cmd = std::env::args().nth(1).unwrap_or_default();
    if !COMMANDS.contains(&cmd.as_str()) {
        eprintln!("Usage: mofang-ctl {{show|toggle|radial|new-clipboard|screenshot|ping}}");
        return 1;
    }

    /// 与服务端 `socket_path()`（src/ipc.rs）保持一致的候选序，多一级
    /// `/run/user/<uid>` 兜底（XDG_RUNTIME_DIR 缺失的非交互 shell 场景）。
    fn find_socket() -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
            candidates.push(PathBuf::from(dir).join("mofang.sock"));
        }
        // SAFETY: getuid 无失败路径，仅读取进程属主。
        let uid = unsafe { libc::getuid() };
        candidates.push(PathBuf::from("/run/user").join(uid.to_string()).join("mofang.sock"));
        if let Ok(home) = std::env::var("HOME") {
            candidates.push(PathBuf::from(home).join(".local/share/mofang/mofang.sock"));
        }
        candidates.into_iter().find(|p| p.exists())
    }

    enum IpcError {
        /// find_socket 与 connect 之间 socket 消失，需重找一次。
        SocketGone,
        Io(std::io::Error),
    }

    /// 连接并发送命令（不带换行 + 半关写端），与服务端 `handle_client`
    /// 的 `read_line`（读到 EOF 成行）对齐。返回服务端回复（trim 后）。
    fn connect_and_send(path: &std::path::Path, cmd: &str) -> Result<String, IpcError> {
        let mut stream = UnixStream::connect(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => IpcError::SocketGone,
            _ => IpcError::Io(e),
        })?;
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .map_err(IpcError::Io)?;
        stream.write_all(cmd.as_bytes()).map_err(IpcError::Io)?;
        stream.shutdown(Shutdown::Write).map_err(IpcError::Io)?;
        let mut reply = String::new();
        stream.read_to_string(&mut reply).map_err(IpcError::Io)?;
        Ok(reply.trim().to_string())
    }

    /// notify-send 桌面通知；缺失或卡死（3s 上限）都静默吞掉——通知只是
    /// 辅助提示，不是主路径。
    fn notify(title: &str, body: &str) {
        let mut child = match Command::new("notify-send")
            .arg("--expire-time=3000")
            .arg(title)
            .arg(body)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return,
        };
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => return,
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    let Some(mut socket_path) = find_socket() else {
        notify("墨坊 MoFang 未运行", "请先启动 墨坊 MoFang");
        return 1;
    };

    // 最多重试 3 次、短间隔（容忍服务端重启或 socket 重绑定的瞬时窗口）。
    let mut last_err = String::new();
    for attempt in 0..3 {
        match connect_and_send(&socket_path, &cmd) {
            Ok(reply) => {
                if reply == "ok" || reply == "pong" || reply.is_empty() {
                    return 0;
                }
                if reply.starts_with("error") {
                    notify("墨坊 MoFang", &format!("错误: {reply}"));
                    return 1;
                }
                // 非预期非空回复——命令已送达，按成功计。
                return 0;
            }
            Err(IpcError::SocketGone) => match find_socket() {
                Some(p) => socket_path = p,
                None => {
                    notify("墨坊 MoFang 未运行", "请先启动 墨坊 MoFang");
                    return 1;
                }
            },
            Err(IpcError::Io(e)) => {
                last_err = e.to_string();
                if attempt < 2 {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }

    // 临时值生命周期不透过 if 表达式参数（E0716，Linux 交叉编译实证）——
    // 先落 let 再借用。
    let message = if last_err.is_empty() {
        "无法连接到应用".to_string()
    } else {
        format!("无法连接: {last_err}")
    };
    notify("墨坊 MoFang", &message);
    1
}

/// 非 Unix 平台编译为提示桩：Linux 安装包 externalBin 需要 bin 目标可跨平台
/// 编译（本机 cargo check / CI Windows job 会编译全部 bin），此桩不进 Linux 包。
#[cfg(not(unix))]
fn main() {
    eprintln!("mofang-ctl 仅支持 Linux（Unix domain socket IPC）；Windows 端无需此工具。");
    std::process::exit(1);
}
