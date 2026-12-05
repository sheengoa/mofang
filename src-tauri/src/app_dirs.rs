// 应用目录解析（2026-12-05）：MOFANG_DATA_DIR 设置时全部路由到该目录——
// 真机冒烟（scripts/smoke.mjs，CI 与发版前本地跑）用隔离目录启动真实
// 二进制，不碰已安装实例的数据。日志与单实例守卫在 lib.rs 同步接管：
// 日志走隔离目录 logs/，冒烟实例不加入生产单实例组（同名互斥体是
// 系统级的，数据目录隔离拦不住它）。
// 已知边界：WebView2 的用户数据目录由 tauri 内部按 identifier 落盘，
// 不经本模块——冒烟不依赖 webview 存储，随 runner 临时档案即可。

use std::path::PathBuf;
use tauri::{AppHandle, Manager, Runtime};

/// 隔离目录（MOFANG_DATA_DIR）。进程内只读一次：冒烟启动前由外部设置，
/// 运行中不变化。
pub(crate) fn override_dir() -> Option<PathBuf> {
    static ONCE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| {
        std::env::var_os("MOFANG_DATA_DIR")
            .map(PathBuf::from)
            .filter(|dir| !dir.as_os_str().is_empty())
    })
    .clone()
}

/// 应用数据目录（数据库、备份暂存、密钥文件、崩溃日志、转写模型）。
pub(crate) fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    if let Some(dir) = override_dir() {
        return Ok(dir);
    }
    app.path()
        .app_data_dir()
        .map_err(|e| format!("应用数据目录解析失败：{e}"))
}

/// 应用缓存目录（缩略图 / 视频海报传输缓存，可随时再生）。
pub(crate) fn cache_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    if let Some(dir) = override_dir() {
        return Ok(dir.join("cache"));
    }
    app.path()
        .app_cache_dir()
        .map_err(|e| format!("应用缓存目录解析失败：{e}"))
}
