// 浏览器验证专用内存后端——错误上报域。三个命令都是 fire-and-forget：
// 真机侧落本地崩溃记录 / 开目录 / 触发上传，浏览器验证无文件系统语义，
// 统一 no-op（返回 null）。report_frontend_error 严格模式也不 reject——
// 崩溃路径上的上报调用绝不因 mock 覆盖缺口放大故障。

import { MOCK_NOT_HANDLED } from "./db";

export function handleErrorReportCommands(cmd: string): unknown {
  switch (cmd) {
    case "report_frontend_error":
    case "open_crash_log_dir":
    case "upload_pending_error_reports":
      return null;
    default:
      return MOCK_NOT_HANDLED;
  }
}
