//! 贴图（钉在屏幕上的截图小窗）：按需创建、关闭即销毁。
//!
//! 与 radial / clipboard-create「启动预建隐藏窗、复用」模式刻意偏离：
//! 贴图窗数量不封顶（可以同时钉十张）且生命周期以天计，预建常驻 WebView
//! 是纯浪费。每贴一窗开一个 WebView，关闭 `close()` 销毁。
//!
//! 交互分工：拖动走前端 `data-tauri-drag-region`（能力表已放行
//! start-dragging）；滚轮缩放与初始尺寸由前端算好逻辑尺寸后经
//! `screenshot_pin_fit` 应用；置顶开关/关闭走命令（窗口操作在 Rust 侧
//! 一步到位，前端无需持有窗口权限面）。
//!
//! 数据传递不用事件（创建与 WebView 挂载存在竞态，早发的事件会丢）：
//! 待展示数据存 PENDING 表，贴图窗前端 mount 后主动 `screenshot_pin_data`
//! 拉取（按调用窗口 label 精确取走即删）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};

use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};

/// 一张贴图等待交给其 WebView 的展示数据。
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct PendingPin {
    /// 帧文件绝对路径（{存储目录}/screenshot/pin-*.png，媒体服务白名单内）。
    pub path: String,
    /// 图像像素尺寸（贴图窗前端按屏幕比例换算初始显示尺寸）。
    pub width: u32,
    pub height: u32,
    /// 初始不透明度 1-100（设置 `screenshot_pin_opacity`，缺省 80）。
    pub opacity: u8,
}

static PENDING: LazyLock<Mutex<HashMap<String, PendingPin>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static PIN_SEQ: AtomicU32 = AtomicU32::new(0);

/// 创建一张贴图窗（隐藏），返回窗口 label。前端拉到数据、算好尺寸并
/// 调 `screenshot_pin_fit` 后才会显示。
pub(crate) fn spawn_pin(
    app: &AppHandle,
    pending: PendingPin,
) -> Result<String, String> {
    let label = format!("pin-{}", PIN_SEQ.fetch_add(1, Ordering::Relaxed) + 1);
    PENDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(label.clone(), pending);
    let build = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html?pin=1".into()))
        .title("")
        // 初始尺寸任意（隐藏态），前端拉取数据后会按内容重设。
        .inner_size(240.0, 240.0)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .visible(false)
        .shadow(false)
        .skip_taskbar(true)
        // 必须可 resize：贴图窗尺寸随滚轮缩放由运行期 set_size 驱动。
        // Linux GTK 对 resizable(false) 窗口的运行期 resize 不联动
        // WebKit 视口（radial 窗口注释里的实证），这里同为规避而开启。
        .resizable(true)
        .build();
    if let Err(error) = build {
        PENDING
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&label);
        return Err(format!("创建贴图窗口失败: {error}"));
    }
    Ok(label)
}

/// 贴图窗前端 mount 后按自身 label 读取展示数据。只读不删：React
/// StrictMode（tauri dev 下）会把 effect 双跑一遍，取走即删会让第二次
/// mount 拿不到数据、贴图窗永远停在隐藏态；数据在贴图窗关闭时统一
/// 清理（screenshot_pin_close → drop_pending）。
pub(crate) fn peek_pending(label: &str) -> Option<PendingPin> {
    PENDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(label)
        .cloned()
}

/// 贴图窗关闭时清掉待展示数据（正常关闭路径唯一删除点）。
pub(crate) fn drop_pending(label: &str) -> bool {
    PENDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(label)
        .is_some()
}

/// 仍被活着的贴图窗引用的文件路径集合（帧文件过期清理的保留名单：
/// 贴图以天计地挂在屏幕上，其 pin-*.png 不能被当工作文件清掉）。
pub(crate) fn pending_paths() -> std::collections::HashSet<String> {
    PENDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .values()
        .map(|pin| pin.path.clone())
        .collect()
}

#[cfg(test)]
mod pins_tests {
    use super::*;

    #[test]
    fn peek_pending_is_idempotent_until_dropped() {
        let label = format!("pin-test-{}", PIN_SEQ.fetch_add(1, Ordering::Relaxed));
        PENDING
            .lock()
            .unwrap()
            .insert(
                label.clone(),
                PendingPin {
                    path: "/tmp/x.png".into(),
                    width: 10,
                    height: 20,
                    opacity: 80,
                },
            );
        // 读多少次都同一份数据（StrictMode 双 mount 安全）。
        let first = peek_pending(&label);
        let again = peek_pending(&label);
        assert_eq!(first.as_ref().map(|p| p.width), Some(10));
        assert_eq!(again, first);
        // drop 后才清空（重复 drop 幂等返回 false）。
        assert!(drop_pending(&label));
        assert!(peek_pending(&label).is_none());
        assert!(!drop_pending(&label));
    }
}
