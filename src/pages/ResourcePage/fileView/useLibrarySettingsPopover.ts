// 库设置弹层开合：按钮/弹层引用、外点与 Esc 关闭（自 ResourcePage/index
// 拆出）。审查弹窗打开期间挂起两条关闭路（suspendClose）——面板垫在弹窗
// 遮罩下保持原位，审查关闭后设置上下文不丢（外点落在遮罩上、Esc 落在
// document 层，不挂起的话两条路都会误杀面板）。
import { useCallback, useEffect, useRef, useState } from "react";
import { useEscapeKey } from "../../../hooks/useEscapeKey";

export function useLibrarySettingsPopover(options: {
  /** 为 true 时挂起外点/Esc 关闭（重复图片审查弹窗打开期间）。 */
  suspendClose?: boolean;
  /** 打开本弹层前收起同容器锚定的其他弹层（手机上传，互斥展示）。 */
  closeSiblings?: () => void;
} = {}) {
  const { suspendClose = false, closeSiblings } = options;
  const [open, setOpen] = useState(false);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const popoverRef = useRef<HTMLElement>(null);

  const toggle = useCallback(() => {
    if (!open) closeSiblings?.();
    setOpen(!open);
  }, [open, closeSiblings]);

  useEffect(() => {
    if (!open || suspendClose) return;
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node;
      if (popoverRef.current?.contains(target)) return;
      if (buttonRef.current?.contains(target)) return;
      setOpen(false);
    };
    document.addEventListener("mousedown", handlePointerDown);
    return () => document.removeEventListener("mousedown", handlePointerDown);
  }, [open, suspendClose]);
  useEscapeKey(() => setOpen(false), open && !suspendClose);

  return { open, setOpen, toggle, buttonRef, popoverRef };
}
