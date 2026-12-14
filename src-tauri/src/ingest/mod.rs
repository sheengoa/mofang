//! ingest 域：从外部把内容弄进资源库——浏览器扩展回环采集、手机局域网
//! 上传、资源管理器右键整理、二维码编码、截图与贴图。各入口互不依赖，
//! 共同的落库通道在 db 域。

pub(crate) mod collect;
pub(crate) mod extension_install;
pub(crate) mod lan_share;
pub(crate) mod qr;
#[cfg(target_os = "windows")]
pub(crate) mod shell_collect;
pub(crate) mod screenshot;
