// 详情页顶栏（自 ResourceDetailPage 拆出）：返回键、刷新正文、改动记录
// 面板（版本列表/预览/还原/清空）、编辑进入与保存双钮、缺失追溯、打开
// 所在位置、删除。纯渲染件，状态与动作用 bundle 注入（edit/history 与
// 页面里对应 hook 的返回同型）。
import { useTranslation } from "react-i18next";
import type { ClipboardRecord } from "../../../types";
import { Icons } from "../../../components/Icons";
import { revealResourceFile } from "../../../domain/mediaAssets";
import { formatResourceFileSize } from "../fileView/resourceUtils";
import { textVersionSourceKey } from "../../../domain/textVersions";
import type { ResourceMediaKind } from "../../../domain/mediaKind";
import type { useResourceDetailContentEdit } from "./useResourceDetailContentEdit";
import type { useResourceVersionHistory } from "./useResourceVersionHistory";

type EditBundle = Pick<ReturnType<typeof useResourceDetailContentEdit>,
  "contentEditing" | "contentSaving" | "contentDirty" | "startContentEdit" | "cancelContentEdit" | "handleSaveContent">;
type HistoryBundle = Pick<ReturnType<typeof useResourceVersionHistory>,
  "historyOpen" | "setHistoryOpen" | "versions" | "previewEntry" | "historyBusy" | "historyAnchorRef" | "toggleHistory" | "handleClearVersions" | "handlePreviewVersion" | "handleBackToCurrent" | "formatVersionTime">;

interface DetailHeaderProps {
  kind: ResourceMediaKind;
  record: ClipboardRecord;
  onBack(): void;
  onDelete(id: string): void;
  onTrace?: (record: ClipboardRecord) => void;
  backLabel?: string;
  hideResourceOps: boolean;
  /** 打开所在位置的目标：仅文件承载记录可用。 */
  revealPath: string | null;
  contentEditable: boolean;
  contentSaved: boolean;
  contentSaveError: string | null;
  setTextReloadKey: (updater: (key: number) => number) => void;
  setAnnSelection: (selection: null) => void;
  history: HistoryBundle;
  edit: EditBundle;
}

export function DetailHeader(props: DetailHeaderProps) {
  const { t } = useTranslation();
  const {
    kind, record, onBack, onDelete, onTrace, backLabel, hideResourceOps, revealPath,
    contentEditable, contentSaved, contentSaveError, setTextReloadKey, setAnnSelection,
    history, edit,
  } = props;
  const { historyOpen, setHistoryOpen, versions, previewEntry, historyBusy, historyAnchorRef, toggleHistory, handleClearVersions, handleBackToCurrent, handlePreviewVersion, formatVersionTime } = history;
  const { contentEditing, contentSaving, contentDirty, startContentEdit, cancelContentEdit, handleSaveContent } = edit;
  return (
      <header className="resource-detail-header">
        <button type="button" className="resource-back-button" onClick={onBack}>
          {Icons.arrowLeft}
          <span>{backLabel ?? t("resources.backToLibrary")}</span>
        </button>
        <div className="resource-detail-actions">
          {kind === "text" && !contentEditing && !previewEntry && (
            <button
              type="button"
              className="resource-secondary-button"
              onClick={() => {
                // 旧正文的划选区间对新内容可能失效，刷新即清。
                setAnnSelection(null);
                setTextReloadKey((key) => key + 1);
              }}
            >
              {Icons.refresh}
              <span>{t("resources.refreshContent")}</span>
            </button>
          )}
          {contentEditable && !hideResourceOps && !contentEditing && (
            <span
              className="text-history-anchor"
              ref={historyAnchorRef}
              onKeyDown={(event) => {
                // Esc 分层：面板开着先关面板，且不触发页面级返回。
                if (event.key === "Escape" && historyOpen) {
                  event.preventDefault();
                  event.stopPropagation();
                  setHistoryOpen(false);
                }
              }}
            >
              <button
                type="button"
                className={`resource-secondary-button${historyOpen ? " active" : ""}`}
                onClick={toggleHistory}
                aria-haspopup="dialog"
                aria-expanded={historyOpen}
              >
                {Icons.recent}
                <span>{t("resources.textHistory")}</span>
              </button>
              {historyOpen && (
                <div className="text-history-pop" role="dialog" aria-label={t("resources.textHistory")}>
                  <div className="text-history-head">
                    <span>{t("resources.textHistory")}</span>
                    <button
                      type="button"
                      className="text-history-clear"
                      disabled={historyBusy || versions === null || versions.length === 0}
                      onClick={() => void handleClearVersions()}
                    >
                      {t("resources.textHistoryClear")}
                    </button>
                  </div>
                  <div className="text-history-list">
                    {versions === null ? (
                      <div className="text-history-empty">{t("common.loading")}</div>
                    ) : versions.length === 0 ? (
                      <div className="text-history-empty">{t("resources.textHistoryEmpty")}</div>
                    ) : (
                      versions.map((version) => {
                        const previewing = previewEntry?.version.id === version.id;
                        const current = version.id === versions[0].id;
                        return (
                          <div
                            key={version.id}
                            role="button"
                            tabIndex={0}
                            className={`text-history-item${previewing ? " previewing" : ""}${current ? " current" : ""}`}
                            onClick={() => {
                              if (current) handleBackToCurrent();
                              else handlePreviewVersion(version);
                            }}
                            onKeyDown={(event) => {
                              if (event.key === "Enter" || event.key === " ") {
                                event.preventDefault();
                                if (current) handleBackToCurrent();
                                else handlePreviewVersion(version);
                              }
                            }}
                          >
                            <span className="text-history-dot" />
                            <span className="text-history-body">
                              <span className="text-history-time">
                                {formatVersionTime(version.createdAt)}
                              </span>
                              <span className="text-history-meta">
                                {formatResourceFileSize(version.byteSize)}
                                {" · "}
                                {t(textVersionSourceKey(version.source))}
                              </span>
                            </span>
                            {(previewing || current) && (
                              <span className={`text-history-badge${previewing ? " previewing" : ""}`}>
                                {previewing
                                  ? t("resources.versionPreviewBadge")
                                  : t("resources.versionCurrent")}
                              </span>
                            )}
                          </div>
                        );
                      })
                    )}
                  </div>
                  <div className="text-history-foot">{t("resources.textHistoryHint")}</div>
                </div>
              )}
            </span>
          )}
          {contentEditable && !contentEditing && (
            <button
              type="button"
              className="resource-secondary-button"
              onClick={startContentEdit}
            >
              {Icons.edit}
              <span>{t("resources.editContent")}</span>
            </button>
          )}
          {contentEditing && (
            <>
              <button
                type="button"
                className="resource-secondary-button"
                onClick={cancelContentEdit}
                disabled={contentSaving}
              >
                <span>{t("resources.discardChanges")}</span>
              </button>
              <button
                type="button"
                className="resource-primary-button"
                onClick={() => void handleSaveContent()}
                disabled={contentSaving || !contentDirty}
              >
                <span>{contentSaving ? t("common.saving") : t("resources.saveChanges")}</span>
              </button>
            </>
          )}
          {contentSaved && <span className="resource-content-saved" role="status">{t("resources.contentSaved")}</span>}
          {contentSaveError !== null && (
            <span className="resource-content-error" role="alert">
              {contentSaveError || t("resources.contentSaveFailed")}
            </span>
          )}
          {record.resource_missing && onTrace && (
            <button
              type="button"
              className="resource-primary-button"
              onClick={() => onTrace(record)}
            >
              {Icons.search}
              <span>{t("resources.traceFile")}</span>
            </button>
          )}
          {revealPath && (
            <button
              type="button"
              className="resource-secondary-button"
              onClick={() => void revealResourceFile(revealPath).catch(() => {})}
              disabled={Boolean(record.resource_missing)}
              title={record.resource_missing ? t("resources.openLocationMissingDisabled") : undefined}
            >
              {Icons.folderOpen}
              <span>{t("resources.openLocation")}</span>
            </button>
          )}
          <button type="button" className="resource-delete-button resource-detail-delete" onClick={() => onDelete(record.id)}>
            {Icons.delete}
            <span>{t("common.delete")}</span>
          </button>
        </div>
      </header>
  );
}
