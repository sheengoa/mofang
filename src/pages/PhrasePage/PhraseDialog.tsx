import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { getCurrentWebview } from "@tauri-apps/api/webview";

// 「更多占位符」弹层的分组数据：token 以字面量写死（i18next 会把 {{x}}
// 当插值变量），说明走 i18n key。展开在 Rust 侧粘贴/触发那一刻完成
// （paste/phrase.rs expand_phrase_placeholders_with），偏移语法 ±N d/w/h/m。
const MORE_PLACEHOLDER_GROUPS: {
  labelKey: string;
  items: { token: string; descKey: string }[];
}[] = [
  {
    labelKey: "phrases.phGroupDate",
    items: [
      { token: "{{week}}", descKey: "phrases.phWeekDesc" },
      { token: "{{year}}", descKey: "phrases.phYearDesc" },
      { token: "{{month}}", descKey: "phrases.phMonthDesc" },
      { token: "{{day}}", descKey: "phrases.phDayDesc" },
      { token: "{{date_cn}}", descKey: "phrases.phDateCnDesc" },
    ],
  },
  {
    labelKey: "phrases.phGroupTime",
    items: [{ token: "{{time_s}}", descKey: "phrases.phTimeSDesc" }],
  },
  {
    labelKey: "phrases.phGroupOffset",
    items: [
      { token: "{{date+1d}}", descKey: "phrases.phOffsetTomorrow" },
      { token: "{{date-7d}}", descKey: "phrases.phOffsetLastWeek" },
      { token: "{{datetime+2h}}", descKey: "phrases.phOffsetTwoHours" },
      { token: "{{time+30m}}", descKey: "phrases.phOffsetHalfHour" },
      { token: "{{date_cn+3d}}", descKey: "phrases.phOffsetDateCn" },
    ],
  },
  {
    labelKey: "phrases.phGroupClipboard",
    items: [{ token: "{{clipboard}}", descKey: "phrases.phClipboardDesc" }],
  },
];

interface PhraseDialogProps {
  open: boolean;
  editingId: string | null;
  /** 编辑中的短语是否为文件类型：决定是否显示文件信息行与移除按钮。 */
  editingFilePhrase: boolean;
  phraseRemark: string;
  phraseContent: string;
  selectedFileName: string;
  selectedFileSize: number;
  /** 选中文件为图像时的预览地址（asset 协议），非图像或未选文件时为 null。 */
  selectedFilePreviewSrc: string | null;
  fileLimitBytes: number;
  phraseError: boolean;
  phraseErrorMessage: string;
  setPhraseRemark: (remark: string) => void;
  setPhraseContent: (content: string) => void;
  onImportFile: () => void;
  onDropFile: (path: string) => void;
  onRemoveFile: () => void;
  onSave: () => void;
  onClose: () => void;
}

function formatBytes(bytes: number) {
  if (!bytes) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  const index = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  return `${(bytes / 1024 ** index).toFixed(index === 0 ? 0 : 1)} ${units[index]}`;
}

export function PhraseDialog({
  open,
  editingId,
  editingFilePhrase,
  phraseRemark,
  phraseContent,
  selectedFileName,
  selectedFileSize,
  selectedFilePreviewSrc,
  fileLimitBytes,
  phraseError,
  phraseErrorMessage,
  setPhraseRemark,
  setPhraseContent,
  onImportFile,
  onDropFile,
  onRemoveFile,
  onSave,
  onClose,
}: PhraseDialogProps) {
  const { t } = useTranslation();
  const [dragActive, setDragActive] = useState(false);
  const [moreOpen, setMoreOpen] = useState(false);
  // 弹层用 fixed 定位 + Portal 到 body（锚定「更多」chip 视口坐标，向上
  // 展开）：对话框入场动画带 transform，transformed 祖先会把 fixed 变成
  // 相对它定位并被其滚动容器裁切——直挂必错位（v0.1.12 审查实修，与
  // RadialMenu 分组下拉 / SchedulePanel 的 portal 惯例同源）。
  const [panelPos, setPanelPos] = useState<{ top: number; left: number } | null>(null);
  const moreRef = useRef<HTMLDivElement | null>(null);
  const moreChipRef = useRef<HTMLElement | null>(null);
  const panelRef = useRef<HTMLDivElement | null>(null);
  const hasFile = Boolean(selectedFileName);

  // 打开时按 chip 视口坐标定位：底缘贴 chip 上方 8px，左右不越出视口。
  const toggleMore = () => {
    setMoreOpen((v) => {
      if (!v) {
        const rect = moreChipRef.current?.getBoundingClientRect();
        if (rect) {
          const left = Math.max(16, Math.min(rect.left, window.innerWidth - 352));
          setPanelPos({ top: Math.max(16, rect.top - 8), left });
        }
      }
      return !v;
    });
  };

  // 「更多占位符」弹层：点外部 / Esc 关闭（open 期间挂 document 级监听）。
  // 面板是 Portal（DOM 上不在 moreRef 内），点击面板内部不算「外部」。
  useEffect(() => {
    if (!moreOpen) return;
    const handleOutside = (e: MouseEvent) => {
      const target = e.target as Node;
      if (moreRef.current?.contains(target) || panelRef.current?.contains(target)) return;
      setMoreOpen(false);
    };
    const handleEsc = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setMoreOpen(false);
      }
    };
    document.addEventListener("mousedown", handleOutside);
    document.addEventListener("keydown", handleEsc);
    return () => {
      document.removeEventListener("mousedown", handleOutside);
      document.removeEventListener("keydown", handleEsc);
    };
  }, [moreOpen]);

  // 与现有 chips 同口径：追加到内容末尾（textarea 光标在受控组件外不可得）。
  const insertToken = (token: string) => {
    setPhraseContent(`${phraseContent}${token}`);
  };

  // 主窗口 dragDropEnabled 默认开启，HTML5 drop 事件被拦截，
  // 文件路径需通过 Tauri 的 drag-drop 事件获取。
  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (cancelled) return;
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setDragActive(true);
        } else if (event.payload.type === "leave") {
          setDragActive(false);
        } else if (event.payload.type === "drop") {
          setDragActive(false);
          const path = event.payload.paths[0];
          if (path) onDropFile(path);
        }
      })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [open, onDropFile]);

  if (!open) return null;

  return (
    <div className="dialog-overlay" onClick={onClose}>
      <div className="dialog-content large phrase-dialog-content" onClick={(e) => e.stopPropagation()}>
        <h3 className="dialog-title">
          {editingId ? t("common.edit") : t("phrases.newInput")}
        </h3>

        <textarea
          className={`dialog-textarea${phraseError ? " error" : ""}${dragActive ? " is-dragover" : ""}`}
          autoFocus
          placeholder={t("phrases.unifiedPlaceholder")}
          value={hasFile ? t("phrases.fileTag", { name: selectedFileName }) : phraseContent}
          readOnly={hasFile}
          onChange={(e) => {
            setPhraseContent(e.target.value);
          }}
        />
        {!hasFile && (
          // 占位符名以字面量渲染而非写进译文：i18next 会把 {{x}} 当插值变量。
          // 点击 token 追加到内容末尾；「更多」弹层同口径，附分组说明。
          <div className="phrase-placeholder-hint" ref={moreRef}>
            {t("phrases.placeholderHint")}
            {["{{date}}", "{{time}}", "{{datetime}}", "{{clipboard}}"].map((token) => (
              <code
                key={token}
                role="button"
                tabIndex={0}
                onClick={() => insertToken(token)}
                onKeyDown={(e) => {
                  if (e.key !== "Enter" && e.key !== " ") return;
                  e.preventDefault();
                  insertToken(token);
                }}
              >
                {token}
              </code>
            ))}
            <code
              role="button"
              tabIndex={0}
              ref={moreChipRef}
              className={`phrase-placeholder-more${moreOpen ? " open" : ""}`}
              onClick={toggleMore}
              onKeyDown={(e) => {
                if (e.key !== "Enter" && e.key !== " ") return;
                e.preventDefault();
                toggleMore();
              }}
            >
              {t("phrases.placeholderMore")}
            </code>
            {moreOpen &&
              panelPos &&
              createPortal(
                <div
                  ref={panelRef}
                  className="phrase-placeholder-panel"
                  style={{ top: panelPos.top, left: panelPos.left, transform: "translateY(-100%)" }}
                >
                  {MORE_PLACEHOLDER_GROUPS.map((group) => (
                    <div key={group.labelKey} className="phrase-placeholder-group">
                      <div className="phrase-placeholder-group-title">
                        {t(group.labelKey)}
                      </div>
                      {group.items.map((item) => (
                        <button
                          key={item.token}
                          type="button"
                          className="phrase-placeholder-row"
                          onClick={() => {
                            insertToken(item.token);
                            setMoreOpen(false);
                          }}
                        >
                          <code>{item.token}</code>
                          <span>{t(item.descKey)}</span>
                        </button>
                      ))}
                    </div>
                  ))}
                </div>,
                document.body,
              )}
          </div>
        )}
        <div className="quick-input-file-row">
          {hasFile ? (
            <>
              {selectedFilePreviewSrc && (
                <img
                  className="quick-input-file-preview"
                  src={selectedFilePreviewSrc}
                  alt=""
                  onError={(e) => { e.currentTarget.style.display = "none"; }}
                />
              )}
              <span className="quick-input-file-name">{selectedFileName}</span>
              <span className="quick-input-file-size">{formatBytes(selectedFileSize)}</span>
              {!editingFilePhrase && (
                <button
                  className="quick-input-file-remove"
                  onClick={onRemoveFile}
                  title={t("phrases.removeFile")}
                  type="button"
                >
                  ×
                </button>
              )}
            </>
          ) : (
            <span className="quick-input-file-hint">
              {t("phrases.dropHint", { size: formatBytes(fileLimitBytes) })}
            </span>
          )}
          <button className="dialog-btn secondary quick-input-file-btn" onClick={onImportFile} type="button">
            {hasFile ? t("phrases.changeFile") : t("phrases.importFile")}
          </button>
        </div>
        {hasFile && selectedFilePreviewSrc && (
          <span className="quick-input-file-hint">{t("phrases.imageFileHint")}</span>
        )}
        {phraseError && phraseErrorMessage && (
          <span className="dialog-error-text">{phraseErrorMessage}</span>
        )}
        <input
          className="dialog-input"
          placeholder={t("phrases.remark")}
          value={phraseRemark}
          onChange={(e) => setPhraseRemark(e.target.value)}
        />
        <div className="dialog-actions">
          <button className="dialog-btn secondary" onClick={onClose}>
            {t("common.cancel")}
          </button>
          <button className="dialog-btn save" onClick={onSave}>
            {t("common.save")}
          </button>
        </div>
      </div>
    </div>
  );
}
