//! clipboard 域：剪贴板采集与粘贴——记录采集、粘贴执行（文本/图片/文件）、
//! 唤醒源、定时粘贴调度器。

pub(crate) mod clipboard;
pub(crate) mod clipboard_wake;
pub(crate) mod paste;
pub(crate) mod scheduler;
