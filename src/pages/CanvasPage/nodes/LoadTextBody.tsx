import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { AiTextPanel } from "../../../components/AiTextPanel";
import { PROMPT_TEXT_PRESETS } from "../../../components/AiTextPanel/presets";
import type { AiTextApplyMode } from "../../../components/AiTextPanel/types";
import { useCanvasStore } from "../../../stores/canvasStore";
import type { NodeProps } from "./types";

// 加载文本内容层：常驻编辑框（失焦提交；key 带 updated_at——外部更新
// content 时重挂同步）。固定高特例由 def.fixedHeight 驱动壳渲染。
// AI 扩写入口（2026-12-04）：按钮点下时先记光标区——面板弹出会使
// textarea 失焦，「插入」按记录的选区回填；替换/追加不依赖光标。
export function LoadTextBody({ node }: NodeProps) {
  const { t } = useTranslation();
  const [aiOpen, setAiOpen] = useState(false);
  // 面板源文本 = 点开瞬间的编辑框实值（此时失焦提交可能还没走完 store
  // 往返，node prop 的 content 是上一帧），光标区同样在点开瞬间记录。
  const [aiSource, setAiSource] = useState("");
  const selectionRef = useRef<{ start: number; end: number } | null>(null);
  const meta = node.metadata;
  if (meta.kind !== "load_text") return null;

  const apply = (text: string, mode: AiTextApplyMode) => {
    const current = aiSource;
    let next: string;
    if (mode === "replace") {
      next = text;
    } else {
      const sel = selectionRef.current;
      if (sel && sel.start <= current.length && sel.end <= current.length) {
        next = current.slice(0, sel.start) + text + current.slice(sel.end);
      } else {
        next = current ? `${current}\n${text}` : text;
      }
    }
    void useCanvasStore.getState().updateNode(node.id, { metadata: JSON.stringify({ ...meta, content: next }) });
  };

  return (
    <div className="fc-node-form">
      <textarea
        className="fc-node-edit is-inline"
        key={`t-${node.id}-${node.updated_at}`}
        defaultValue={meta.content}
        placeholder={t("canvas.loadTextPlaceholder")}
        onBlur={(e) => {
          const meta2 = { ...meta, content: e.target.value };
          void useCanvasStore.getState().updateNode(node.id, { metadata: JSON.stringify(meta2) });
        }}
      />
      <button
        type="button"
        className="fc-node-btn ghost fc-node-ai-btn"
        onPointerDown={(e) => e.stopPropagation()}
        onDoubleClick={(e) => e.stopPropagation()}
        onClick={(e) => {
          e.stopPropagation();
          const ta = e.currentTarget.parentElement?.querySelector("textarea");
          if (ta) {
            selectionRef.current = { start: ta.selectionStart, end: ta.selectionEnd };
            setAiSource(ta.value);
          }
          setAiOpen(true);
        }}
      >
        {t("aiText.expandButton")}
      </button>
      <AiTextPanel
        open={aiOpen}
        onClose={() => setAiOpen(false)}
        title={t("aiText.panelPrompt")}
        sourceText={aiSource}
        presets={PROMPT_TEXT_PRESETS}
        prefKey="prompt-node"
        onApply={apply}
      />
    </div>
  );
}
