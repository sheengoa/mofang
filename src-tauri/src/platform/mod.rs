//! platform 域：操作系统集成——托盘、全局快捷键、开机自启、外部控制 IPC、
//! 主窗口几何、系统文件对话框、键盘钩子。只封装操作系统能力，不承载业务
//! 语义；业务编排仍在 lib.rs 与各领域模块。顶层只允许本目录与各领域目录
//! （守卫规则 34），新模块必须归入某个域。

pub(crate) mod autostart;
pub(crate) mod dialog;
#[cfg(target_os = "linux")]
pub(crate) mod ipc;
pub(crate) mod shortcut;
pub(crate) mod tray;
pub(crate) mod window_geom;
#[cfg(target_os = "windows")]
pub(crate) mod win_hook;
