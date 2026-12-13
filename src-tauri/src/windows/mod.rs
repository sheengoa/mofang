//! windows 域：各独立窗口的后端逻辑——径向菜单（窗口几何/层级/文件拖出）、
//! 新建内容窗口（尺寸记忆与几何）。窗口之间互不引用；与前端 src/windows/
//! 一一对应。

pub(crate) mod clipboard_create_window;
pub(crate) mod radial_drag;
pub(crate) mod radial_window;
