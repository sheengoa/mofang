// 粘贴域：内容写入剪切板后向目标窗口注入 Ctrl+V / Ctrl+Shift+V。
// 自单文件 paste.rs（2,755 行）按主题拆为目录模块（2026-12-14，守卫
// 规则 31）：注入后端与环境探测、失焦协调、文件列表剪切板、图片缓存
// 与位图写入、暂存/资源正文出段、快捷输入占位符、命令面、定时粘贴；
// 各子文件一个主题，行为测试随代码落在被测文件；内容自原文件机械平移。
// 条目经 pub(crate) use 平铺保持在 clipboard::paste:: 路径下，lib.rs 命令注册、
// scheduler/collect/clipboard 等外部引用与前端契约不变。
// 本文件只承载装配与跨子模块共享的互斥状态。
use crate::infra::offload::blocking_io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::process::Command;
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_clipboard_manager::ClipboardExt;

pub static PASTING: AtomicBool = AtomicBool::new(false);

/// 径向菜单呼出那一刻，焦点是否在本应用窗口上（主窗口 / 新建弹窗）。
/// 为 true 且径向菜单仍可见时，粘贴目标是自家编辑器：defocus 不能把
/// 主窗口藏掉，否则用户看到的是“一点内容整个窗口就消失”，Ctrl+V 也
/// 会因为焦点无处可落而失效。每次 show_radial_menu 都会刷新此标记。
pub static RADIAL_ORIGIN_OWN_WINDOW: AtomicBool = AtomicBool::new(false);

pub fn set_radial_origin_own_window(value: bool) {
    RADIAL_ORIGIN_OWN_WINDOW.store(value, Ordering::SeqCst);
}

/// 粘贴互斥的 RAII 守卫：持有期间 PASTING 置位，Drop 时复位（含 panic）。
/// 注入在后台线程执行，命令即刻返回，守卫随线程闭包存活到注入结束。
pub(crate) struct PasteGuard;

impl Drop for PasteGuard {
    fn drop(&mut self) {
        PASTING.store(false, Ordering::SeqCst);
    }
}

// 子模块按主题划分；条目全部经本模块平铺再导出。
mod commands;
mod defocus;
mod filelist;
mod bitmap;
mod inject;
mod phrase;
mod scheduled;
mod stash;

pub(crate) use commands::*;
pub(crate) use defocus::*;
pub(crate) use filelist::*;
pub(crate) use bitmap::*;
pub(crate) use inject::*;
pub(crate) use phrase::*;
pub(crate) use scheduled::*;
pub(crate) use stash::*;
