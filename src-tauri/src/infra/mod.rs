//! infra 域：基础设施——应用目录路由、时间戳唯一产出点、机密封存、
//! 错误码、崩溃与前端错误上报、阻塞 IO 卸载（守卫规则 32 的唯一入口）。
//! 不承载业务语义。

pub(crate) mod app_dirs;
pub(crate) mod clock;
pub(crate) mod error_code;
pub(crate) mod error_report;
pub(crate) mod offload;
pub(crate) mod secret;
