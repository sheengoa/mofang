//! 资源管理器右键「整理到墨坊资源库」：
//!   ① 注册表动词（HKCU\Software\Classes\*\shell\MoFangCollect）——应用
//!      启动时幂等写入，命令 = 本 exe `--shell-collect "<文件>"`；
//!   ② 早转发——第二次进程在 Tauri Builder 初始化之前把路径 POST 给
//!      运行中的实例（/collect/local，token 来自本机设置库），成功即退出；
//!      失败（应用未运行）返回 false，调用方继续正常启动并在 setup 后
//!      补入库（pending）。
//! 仅 Windows（右键菜单/注册表都是 Windows 概念；其余平台不编译）。

#![cfg(target_os = "windows")]

use std::sync::Mutex;

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

/// 动词注册位置：`*` = 所有文件类型（图片/视频/文档等）。
const VERB_KEY: &str = r"Software\Classes\*\shell\MoFangCollect";
/// 右键菜单展示名。
const VERB_TITLE: &str = "整理到墨坊资源库";
/// CLI 开关：与 lib.rs run() 顶部的解析保持一致。
const FLAG: &str = "--shell-collect";

/// setup 前解析出的待入库路径（转发失败时留给本实例自己入库）。
static PENDING: Mutex<Option<String>> = Mutex::new(None);

/// 从命令行解析 `--shell-collect <path>`；不存在返回 None。
pub fn requested_collect_path() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let index = args.iter().position(|a| a == FLAG)?;
    args.get(index + 1).map(|p| p.trim().trim_matches('"').to_string()).filter(|p| !p.is_empty())
}

/// 记下转发失败、待本实例启动后自行入库的路径。
pub fn set_pending(path: String) {
    *PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(path);
}

/// 取出 pending 路径（setup 末尾消费）。
pub fn take_pending() -> Option<String> {
    PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take()
}

/// 幂等写注册表动词（含 MUIVerb 展示名 + 图标 + command）。失败只记日志
/// （右键菜单属增强功能，不影响应用主体）。
pub fn register() {
    let exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => {
            log::warn!("[shell-collect] 取 exe 路径失败: {error}");
            return;
        }
    };
    let exe = exe.to_string_lossy().to_string();
    let Ok(hkcu) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(VERB_KEY) else {
        log::warn!("[shell-collect] 动词键创建失败");
        return;
    };
    let (key, _created) = hkcu;
    let _ = key.set_value("MUIVerb", &VERB_TITLE);
    let _ = key.set_value("Icon", &format!("{exe},0"));
    let command_key_path = format!("{VERB_KEY}\\command");
    let Ok(hkcu_cmd) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&command_key_path) else {
        log::warn!("[shell-collect] command 键创建失败");
        return;
    };
    let (command_key, _created) = hkcu_cmd;
    let command = format!("\"{exe}\" --shell-collect \"%1\"");
    if let Err(error) = command_key.set_value("", &command) {
        log::warn!("[shell-collect] command 值写入失败: {error}");
        return;
    }
    log::info!("[shell-collect] 右键动词已注册: {command}");
}

/// 把路径转发给运行中的实例（/collect/local）。读库存口令走与主实例
/// 相同的 secret 解封（同用户同数据目录）。成功返回 true（调用方退出）。
pub fn forward_to_running(path: &str) -> bool {
    let payload = serde_json::json!({ "paths": [path] }).to_string();
    let request = format!(
        "POST /collect/local HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], 52780)),
        std::time::Duration::from_millis(1500),
    ) else {
        return false;
    };
    use std::io::{Read as _, Write as _};
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut reply = String::new();
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(3000)));
    let _ = stream.read_to_string(&mut reply);
    let forwarded = reply.starts_with("HTTP/1.1 200");
    if forwarded {
        log::info!("[shell-collect] 已转发给运行中的墨坊: {path}");
    }
    forwarded
}
