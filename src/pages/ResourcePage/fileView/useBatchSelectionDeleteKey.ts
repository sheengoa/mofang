// 批量选择模式下按 Delete 键等同操作条删除按钮：复用同一确认流程；焦点
// 在输入框、详情页或任一对话框打开时不响应（生效条件由页面折叠为 active
// 布尔值传入，自 ResourcePage/index 拆出）。
import { useEffect } from "react";

export function useBatchSelectionDeleteKey(options: {
  /** 生效条件全部就绪时为 true（批量选择中、文件视图、无对话框打开）。 */
  active: boolean;
  onDelete: () => void;
}) {
  const { active, onDelete } = options;
  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Delete" || event.ctrlKey || event.altKey || event.metaKey) return;
      const target = event.target as HTMLElement | null;
      if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable)) return;
      event.preventDefault();
      onDelete();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active, onDelete]);
}
