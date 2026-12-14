// 工程域（AI 视频制作）：剧/集/场景/镜头四层结构、全局角色/场景/道具
// 三库、素材档案与提示词的 CRUD。媒体与剧本文件留在资源库文件系统，
// 本域只存实体与关系：文件引用一律相对库根（与 trash_items 同惯例，
// 存储位置迁移后不失效），删除工程数据不碰文件。
// 软引用说明：project_assets 的 shot_id/episode_id/gen_from_* 与
// project_scenes.location_id 刻意不设外键——被引用对象删除时，引用方
// 应保留并降级（素材退为散件、场景实例只剩标题），而不是级联消失；
// SQLite 的 ON DELETE SET DEFAULT 会因 '' 非法父行拒绝 DELETE，故
// 降级由应用层在删除命令内显式 UPDATE（见 detach_assets_before_delete）。
// 自单文件 project.rs（3,118 行）按主题拆为目录模块（2026-12-14，守卫
// 规则 31）：各子文件一个主题，内容自原文件机械平移；条目经 pub(crate)
// use 平铺保持在 db::project:: 与 db:: 路径下，命令注册路径与前端契约
// 不变。
use crate::infra::offload::blocking_io;
use super::*;
use rusqlite::params;
use tauri::{AppHandle, Emitter, Runtime};

// 子模块按主题划分；条目全部经本模块平铺再导出。
mod assets;
mod canvas;
mod common;
mod episode;
mod overview;
mod prompt;
mod refs;
mod schema;
mod search;
mod segments;
mod show;
mod scene;

pub(crate) use assets::*;
pub(crate) use canvas::*;
pub(crate) use common::*;
pub(crate) use episode::*;
pub(crate) use overview::*;
pub(crate) use prompt::*;
pub(crate) use refs::*;
pub(crate) use schema::*;
pub(crate) use search::*;
pub(crate) use segments::*;
pub(crate) use show::*;
pub(crate) use scene::*;
