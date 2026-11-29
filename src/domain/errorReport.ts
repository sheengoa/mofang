// 崩溃与前端错误上报的前端单一出口（domain 层惯例同 appInfo/updater：
// 封装 invoke 与截断策略，组件层不直接拼上报参数）。渲染层崩溃经此落
// 本地记录并（在用户 opt-in 后）匿名上传；本模块自身全程吞错——崩溃
// 路径上不能再抛任何东西，上报失败静默（Rust 侧档 3 同语义）。

import { invoke } from "@tauri-apps/api/core";

/** 栈截断上限，与 Rust 侧 clamp_str(8192) 对齐；前端先截一次，
 *  避免 IPC 参数体积失控（超长栈走 serde 仍要过一遍内存）。 */
const STACK_MAX_BYTES = 8192;

/** 渲染层崩溃上报（fire-and-forget）。
 *  @param error  componentDidCatch 收到的原始错误（任意形态都要能转字符串）
 *  @param location 上下文标记（如 "react-render"），落库到记录的 location 字段 */
export function reportRenderCrash(error: unknown, location: string): void {
  try {
    const message = error instanceof Error ? error.message : String(error);
    const stack =
      error instanceof Error && typeof error.stack === "string"
        ? error.stack.slice(0, STACK_MAX_BYTES)
        : undefined;
    void invoke("report_frontend_error", { message, location, stack }).catch(() => {});
  } catch {
    // 崩溃路径上的兜底：上报自身失败绝不扩散（连 console 都可能不可靠）。
  }
}

/** 打开崩溃日志目录（Rust 侧不存在则先创建）。用户查看/删除记录的入口，
 *  失败静默——设置页按钮无 toast 需求，目录打不开属环境异常。 */
export function openCrashLogDir(): void {
  void invoke("open_crash_log_dir").catch(() => {});
}
