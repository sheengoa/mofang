// 资源库域：库同步/发现、列表、分组树与增删改移、备注与文本内容。
// 自单文件 resource.rs（3,696 行）按主题拆为目录模块（2026-12-14，守卫
// 规则 31）：各子文件一个主题，内容自原文件机械平移；条目经 pub(crate)
// use 平铺保持在 db::resource:: 与 db:: 路径下，命令注册路径与前端契约
// 不变。
use crate::infra::error_code::{codes, user_error, user_error_with};
use crate::infra::offload::blocking_io;
use super::*;
use rusqlite::params;
use tauri::{AppHandle, Emitter, Manager, Runtime};

// 子模块按主题划分；条目全部经本模块平铺再导出。
mod files;
mod groups;
mod library;
mod missing;
mod note;
mod records;
mod settle;
mod sync;
mod text;
mod tree;

pub(crate) use files::*;
pub(crate) use groups::*;
pub(crate) use library::*;
pub(crate) use missing::*;
pub(crate) use note::*;
pub(crate) use records::*;
pub(crate) use settle::*;
pub(crate) use sync::*;
pub(crate) use text::*;
pub(crate) use tree::*;
