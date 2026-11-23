//! 主窗口呼出的位置/尺寸自愈几何（纯函数，物理像素）。呼出路径不重算
//! 位置（show_main_window 的 center=false 分支），位置由 Windows 跨
//! hide/show 保留——任何一次越界（拖拽、多屏拓扑变化、DPI 缩放）之后
//! 每次呼出恒定复现，永不自愈。窗口四周有 `WINDOW_SHADOW_MARGIN` 的
//! 透明边距（阴影落在边距内，见 lib.rs），可见面板比真实窗口矩形小一圈：
//! 越界判定与钳制都必须以可见矩形为准，否则「贴屏幕顶停靠」（真实顶边
//! y=-20 的正常形态）会被误判越界。tauri API 的取数与写回在 lib.rs，
//! 本模块只做可单测的数学。

/// 钳制计算结果：`(真实窗口左上角, 真实窗口物理尺寸)`。
pub(crate) type WindowRect = ((i32, i32), (u32, u32));

/// 把窗口「可见面板矩形」（真实矩形四边内缩 `margin_logical × scale`
/// 物理 px）钳进工作区，超界尺寸先收缩到恰好放入，返回修正后的真实
/// 矩形。可见矩形大过工作区（极端缩放组合）时贴工作区原点，允许溢出
/// （同径向菜单 clamp_position_into_work_area 语义）；未越界返回原值，
/// 调用方据此跳过 set_position / set_size。全部物理像素。
pub(crate) fn fit_window_into_work_area(
    position: (i32, i32),
    size: (u32, u32),
    scale_factor: f64,
    work_area: (i32, i32, u32, u32),
    margin_logical: f64,
) -> WindowRect {
    let margin = (margin_logical * scale_factor).round() as i32;
    let (ax, ay, aw, ah) = (
        work_area.0,
        work_area.1,
        work_area.2 as i32,
        work_area.3 as i32,
    );

    // 尺寸收缩：可见尺寸不得大过工作区（真实尺寸 = 可见 + 两侧边距）。
    let (mut w, mut h) = (size.0 as i32, size.1 as i32);
    w = w.min(aw + 2 * margin);
    h = h.min(ah + 2 * margin);

    // 可见矩形（内缩边距）。真实矩形小于两侧边距的退化输入钳到 1px，
    // 只防除零性质的荒谬值，不改变正常路径。
    let vis_w = (w - 2 * margin).max(1);
    let vis_h = (h - 2 * margin).max(1);

    // 位置钳制：可见矩形对齐工作区。
    let (mut x, mut y) = position;
    let vis_x = x + margin;
    let vis_y = y + margin;
    let max_x = ax + aw - vis_w;
    let max_y = ay + ah - vis_h;
    let new_vis_x = if max_x >= ax { vis_x.clamp(ax, max_x) } else { ax };
    let new_vis_y = if max_y >= ay { vis_y.clamp(ay, max_y) } else { ay };
    x = new_vis_x - margin;
    y = new_vis_y - margin;

    ((x, y), (w.max(1) as u32, h.max(1) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARGIN: f64 = 20.0;
    /// 1080p 屏、任务栏底置的典型工作区（物理像素）。
    const WORK: (i32, i32, u32, u32) = (0, 0, 1920, 1040);

    #[test]
    fn keeps_fully_visible_window_unchanged() {
        // 可见面板完整在工作区内：原样返回（调用方跳过 set_position/set_size）。
        let fit = fit_window_into_work_area((100, 100), (800, 600), 1.0, WORK, MARGIN);
        assert_eq!(fit, ((100, 100), (800, 600)));
    }

    #[test]
    fn keeps_flush_top_dock_unchanged() {
        // 贴屏幕顶停靠（真实顶边 y=-20，可见面板顶边 y=0）是正常形态，
        // 不得被"修正"。
        let fit = fit_window_into_work_area((100, -20), (800, 600), 1.0, WORK, MARGIN);
        assert_eq!(fit, ((100, -20), (800, 600)));
    }

    #[test]
    fn pulls_visible_top_back_below_work_area_top() {
        // 真实顶边 y=-40：可见面板顶边 -20 已出屏（用户看到标题栏被裁），
        // 修正为贴顶停靠（真实 y=-20、可见 y=0）。
        let fit = fit_window_into_work_area((100, -40), (800, 600), 1.0, WORK, MARGIN);
        assert_eq!(fit, ((100, -20), (800, 600)));
    }

    #[test]
    fn pulls_bottom_out_of_taskbar() {
        // 底边压进任务栏（y=500 + h=600 → 可见底边 1060 > 工作区底 1040）：
        // 可见矩形底边钳回工作区，真实 y=460。
        let fit = fit_window_into_work_area((100, 500), (800, 600), 1.0, WORK, MARGIN);
        assert_eq!(fit, ((100, 460), (800, 600)));
    }

    #[test]
    fn shrinks_height_taller_than_work_area() {
        // 900 逻辑高 @125% DPI = 1125 物理 > 工作区 1040：真实高收缩到
        // 1040 + 两侧边距 50 = 1090，顶边保持、可见矩形恰好放入。
        let fit = fit_window_into_work_area((100, -25), (1440, 1125), 1.25, WORK, MARGIN);
        assert_eq!(fit.1, (1440, 1090));
        // 可见顶边恰在工作区顶（贴顶停靠）：位置不变。
        assert_eq!(fit.0, (100, -25));
    }

    #[test]
    fn pins_origin_when_larger_than_work_area() {
        // 可见矩形宽高都大过工作区（工作区 800×600 + 边距 40 仍容不下）：
        // 尺寸收缩到恰好放入、位置贴工作区原点，允许溢出的极端兜底。
        let tiny = (200i32, 100i32, 800u32, 600u32);
        let fit = fit_window_into_work_area((-50, -50), (1000, 800), 1.0, tiny, MARGIN);
        assert_eq!(fit, ((180, 80), (840, 640)));
    }

    #[test]
    fn clamps_on_negative_coordinate_monitor() {
        // 左侧副屏（工作区 -1920..0）：越出左缘同样钳回，坐标允许为负。
        let left_monitor: (i32, i32, u32, u32) = (-1920, 0, 1920, 1040);
        let fit = fit_window_into_work_area((-2000, 100), (800, 600), 1.0, left_monitor, MARGIN);
        assert_eq!(fit, ((-1940, 100), (800, 600)));
    }

    #[test]
    fn margin_scales_with_dpi() {
        // 1.25 缩放下边距 20 逻辑 = 25 物理：真实 y=-50 的可见顶边 -25
        // 出屏，修正到贴顶（真实 y=-25）。
        let fit = fit_window_into_work_area((100, -50), (800, 600), 1.25, WORK, MARGIN);
        assert_eq!(fit, ((100, -25), (800, 600)));
    }
}
