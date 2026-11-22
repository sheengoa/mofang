// 详情页正文编辑器组件（contentEditable 胶囊化）：编辑态不再是裸
// textarea——媒体引用 token（![截图 N](path) / [视频 N](path) /
// [附件 N](path)）按 domain 解析结果渲染成与阅读态同族的 media-ref-capsule
// （内容不可编辑），文字照常编辑；序列化时胶囊还原为原文 token，保存
// 往返与旧 textarea 逐字节一致（contentDraft 状态与保存链路零改动，
// 2026-11-22 用户定案「编辑态也要胶囊显示」）。构造/序列化/选区纯函数
// 在 resourceMarkdownEditorOps（react-refresh 只导组件约束）。

import { useCallback, useEffect, useRef } from "react";
import {
  buildMarkdownEditorContent,
  hydrateEditorCapsuleThumbnails,
  serializeMarkdownEditor,
} from "./resourceMarkdownEditorOps";

interface ResourceMarkdownEditorProps {
  /** markdown 原文草稿（外部事实来源：进入编辑/查找替换写入）。 */
  draft: string;
  markdownPath?: string;
  /** 媒体版本（视频封面帧/媒体地址缓存失效键，胶囊缩略注水用）。 */
  mediaVersion?: string | null;
  /** 保存中锁定编辑。 */
  disabled?: boolean;
  editorRef: { current: HTMLElement | null };
  ariaLabel: string;
  /** DOM 序列化回写草稿（保存链路仍以 contentDraft 为唯一事实来源）。 */
  onDraftChange: (next: string) => void;
  onKeyDown: (event: React.KeyboardEvent<HTMLDivElement>) => void;
}

export function ResourceMarkdownEditor({
  draft,
  markdownPath,
  mediaVersion,
  disabled,
  editorRef,
  ariaLabel,
  onDraftChange,
  onKeyDown,
}: ResourceMarkdownEditorProps) {
  const internalRef = useRef<HTMLDivElement | null>(null);
  // 最近一次已装配进 DOM 的草稿：自身 onInput 同步它避免「输入→重建」
  // 打断光标；外部改写（进入编辑/查找替换）时值不同 → 触发重建。
  const syncedDraftRef = useRef<string | null>(null);
  const setRef = useCallback(
    (element: HTMLDivElement | null) => {
      internalRef.current = element;
      editorRef.current = element;
    },
    [editorRef],
  );

  useEffect(() => {
    internalRef.current?.focus();
  }, []);

  useEffect(() => {
    const element = internalRef.current;
    if (!element || draft === syncedDraftRef.current) return;
    buildMarkdownEditorContent(element, draft, markdownPath, mediaVersion);
    hydrateEditorCapsuleThumbnails(element);
    syncedDraftRef.current = draft;
  }, [draft, markdownPath, mediaVersion]);

  return (
    <div
      ref={setRef}
      className="resource-detail-text-editor"
      role="textbox"
      aria-multiline="true"
      aria-label={ariaLabel}
      contentEditable={!disabled}
      suppressContentEditableWarning
      spellCheck={false}
      onInput={() => {
        const element = internalRef.current;
        if (!element) return;
        const text = serializeMarkdownEditor(element);
        syncedDraftRef.current = text;
        onDraftChange(text);
      }}
      onKeyDown={onKeyDown}
    />
  );
}
