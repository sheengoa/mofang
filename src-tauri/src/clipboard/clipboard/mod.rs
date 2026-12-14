// 剪贴板采集域：系统剪贴板的监听、判重入库与暂存保存。
// 自单文件 clipboard.rs（2,136 行）按主题拆为目录模块（2026-12-14，守卫
// 规则 31）：分类与来源解析、暂存记录、资源化写出、入库与广播、判重
// 缓存与监听启动、前台来源判定、轮询主循环；各子文件一个主题，行为
// 测试随代码落在被测文件；内容自原文件机械平移。条目经 pub(crate)
// use 平铺保持在 clipboard::clipboard:: 路径下，lib.rs 命令注册、
// paste/db/ingest 等外部引用与前端契约不变。
use crate::infra::clock::{now_ms, now_rfc3339};
use crate::infra::error_code::{codes, user_error, user_error_with};
use crate::infra::offload::blocking_io;
use base64::Engine;
use rusqlite::OptionalExtension;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_clipboard_manager::ClipboardExt;

// 子模块按主题划分；条目全部经本模块平铺再导出。
mod capture;
mod classify;
mod foreground;
mod ingest;
mod poll;
mod resource_write;
mod stash;

pub(crate) use capture::*;
pub(crate) use classify::*;
pub(crate) use foreground::*;
pub(crate) use ingest::*;
pub(crate) use poll::*;
pub(crate) use resource_write::*;
pub(crate) use stash::*;
