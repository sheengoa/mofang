// 详情页正文舞台（自 ResourceDetailPage 拆出）：按取材形态分派渲染——
// 媒体播放器 / 原图灯箱 / 文件卡 / 版本预览横幅 / 胶囊编辑器（Esc 退出、
// Ctrl+Enter 保存、Ctrl+F 查找替换）/ 文件承载文本正文（标注交互）/ 分段
// 预览；加载态与取材错误态也在这里。
import { useTranslation } from "react-i18next";
import { createPortal } from "react-dom";
import type { RefObject } from "react";
import type { ClipboardRecord } from "../../../types";
import { Icons } from "../../../components/Icons";
import { ImageLightbox } from "../../../components/ImageLightbox";
import FindReplaceBar from "../../../components/FindReplaceBar";
import { splitTextChunks, TEXT_DETAIL_CHUNK_CHARS_PER_LINE } from "../../../domain/preview";
import { getResourceFileName } from "../../../domain/fileName";
import { formatResourceFileSize } from "../fileView/resourceUtils";
import type { ResourceMediaKind } from "../../../domain/mediaKind";
import { ResourceFileTextBody } from "./ResourceFileTextBody";
import { ResourceMarkdownEditor } from "./ResourceMarkdownEditor";
import {
  ResourceImageOriginal,
  ResourceMediaPlayer,
  ResourceSegments,
  type ResourceMediaMetadata,
} from "../../../components/ResourceMedia";
import type { useDetailContentSource } from "./useDetailContentSource";
import type { useResourceAnnotations } from "./useResourceAnnotations";
import type { useResourceVersionHistory } from "./useResourceVersionHistory";
import type { useResourceDetailContentEdit } from "./useResourceDetailContentEdit";
import type { useResourceFindReplace } from "./useResourceFindReplace";

type FindBundle = Pick<ReturnType<typeof useResourceFindReplace>,
  "findOpen" | "findQuery" | "findReplaceText" | "setFindReplaceText" | "findCaseSensitive" | "findIndex" | "findBarPos" | "findMatches" | "goToFindMatch" | "handleFindQueryChange" | "handleFindCaseSensitiveChange" | "handleFindReplaceCurrent" | "handleFindReplaceAll" | "setFindOpen">;
type AnnotationList = ReturnType<typeof useResourceAnnotations>["annotations"];
type AnnotationTools = Pick<ReturnType<typeof useResourceAnnotations>,
  "annSelection" | "toolbarRef" | "annFeedback" | "applyAnnotation" | "clearAnnotationsInRange" | "copySelectedText">;
type EditBundle = Pick<ReturnType<typeof useResourceDetailContentEdit>,
  "contentEditing" | "contentDraft" | "setContentDraft" | "contentEditorRef" | "contentSaving" | "contentDirty" | "handleSaveContent" | "cancelContentEdit">;
type ContentSource = ReturnType<typeof useDetailContentSource>;

interface DetailStageProps {
  kind: ResourceMediaKind;
  record: ClipboardRecord;
  stageRef: RefObject<HTMLDivElement | null>;
  handleStageMouseUp: (event: React.MouseEvent) => void;
  errorReason: string | null;
  onBack(): void;
  contentReady: boolean;
  externalTextPath: string | null;
  textDetailTruncated: boolean;
  openExternalFailed: boolean;
  handleOpenExternal(): void;
  resourcePath: string;
  mediaSource: ContentSource["mediaSource"];
  setMediaMeta: (meta: ResourceMediaMetadata) => void;
  mediaVersion: string | undefined;
  title: string;
  lightboxSrc: string | null;
  setLightboxSrc: (src: string | null) => void;
  segments: ContentSource["segments"];
  textContent: ContentSource["textContent"];
  previewEntry: ReturnType<typeof useResourceVersionHistory>["previewEntry"];
  setPreviewEntry: (entry: null) => void;
  contentEditable: boolean;
  history: Pick<ReturnType<typeof useResourceVersionHistory>, "formatVersionTime" | "historyBusy" | "handleRestoreVersion">;
  find: FindBundle;
  annotations: AnnotationList;
  annotationTools: AnnotationTools;
  edit: EditBundle;
  setContentSaveError: (value: string | null) => void;
}

export function DetailStage(props: DetailStageProps) {
  const { t } = useTranslation();
  const {
    kind, record, stageRef, handleStageMouseUp, errorReason, onBack, contentReady,
    externalTextPath, textDetailTruncated, openExternalFailed, handleOpenExternal,
    resourcePath, mediaSource, setMediaMeta, mediaVersion, title, lightboxSrc, setLightboxSrc,
    segments, textContent, previewEntry, setPreviewEntry, find, annotations, annotationTools, edit, setContentSaveError,
    contentEditable, history,
  } = props;
  const { findOpen, findQuery, findReplaceText, setFindReplaceText, findCaseSensitive, findIndex, findBarPos, findMatches, goToFindMatch, handleFindQueryChange, handleFindCaseSensitiveChange, handleFindReplaceCurrent, handleFindReplaceAll, setFindOpen } = find;
  const { annSelection, toolbarRef, annFeedback, applyAnnotation, clearAnnotationsInRange, copySelectedText } = annotationTools;
  const { formatVersionTime, historyBusy, handleRestoreVersion } = history;
  const { contentEditing, contentDraft, setContentDraft, contentEditorRef, contentSaving, contentDirty, handleSaveContent, cancelContentEdit } = edit;
  return (
          <div
            ref={stageRef}
            className={`resource-detail-stage resource-detail-stage-${kind}`}
            onMouseUp={handleStageMouseUp}
          >
            {contentEditing && findOpen && createPortal(
              <FindReplaceBar
                style={{
                  position: "fixed",
                  top: findBarPos.top,
                  right: findBarPos.right,
                }}
                query={findQuery}
                replacement={findReplaceText}
                caseSensitive={findCaseSensitive}
                matchCount={findMatches.length}
                matchIndex={findIndex}
                onQueryChange={handleFindQueryChange}
                onReplacementChange={setFindReplaceText}
                onCaseSensitiveChange={handleFindCaseSensitiveChange}
                onNext={() => goToFindMatch(findIndex + 1)}
                onPrev={() => goToFindMatch(findIndex - 1)}
                onReplaceCurrent={handleFindReplaceCurrent}
                onReplaceAll={handleFindReplaceAll}
                onClose={() => setFindOpen(false)}
              />,
              document.body,
            )}
            {errorReason !== null ? (
              <div className="resource-detail-error" role="alert">
                <strong>{t("resources.detailError")}</strong>
                {errorReason && <span>{errorReason}</span>}
                <button type="button" className="resource-secondary-button" onClick={onBack}>
                  {t("resources.backToLibrary")}
                </button>
              </div>
            ) : !contentReady ? (
              <div className="resource-preview-loading" role="status">{t("common.loading")}</div>
            ) : kind === "video" || kind === "audio" ? (
              <ResourceMediaPlayer
                kind={kind}
                path={resourcePath}
                resolvedSrc={mediaSource ?? undefined}
                onMediaMetadata={setMediaMeta}
                version={mediaVersion}
              />
            ) : kind === "image" ? (
              <>
                <ResourceImageOriginal
                  path={resourcePath}
                  alt={title}
                  className="resource-segment-image"
                  onMetadata={({ width, height }) => setMediaMeta({ width, height })}
                  onZoom={(src) => setLightboxSrc(src)}
                  version={mediaVersion}
                />
                {lightboxSrc && (
                  <ImageLightbox
                    src={lightboxSrc}
                    alt={title}
                    onClose={() => setLightboxSrc(null)}
                  />
                )}
              </>
            ) : kind === "file" ? (
              <div className="resource-detail-file">
                {Icons.file}
                <strong>{getResourceFileName(resourcePath)}</strong>
                <span>
                  {t("resources.fileDetailNote")}
                  {record.resource_file_size !== undefined && ` · ${formatResourceFileSize(record.resource_file_size)}`}
                </span>
                <code>{record.resource_relative_path || record.resource_path || record.content}</code>
              </div>
            ) : previewEntry ? (
              // 改动记录的版本只读预览：展示历史快照并给出还原入口。
              // 还原走正文写入通道且当前内容自动先存一版，无需确认框。
              <div className="resource-detail-text-body">
                <div className="resource-version-banner" role="note">
                  <span className="resource-version-banner-text">
                    {t("resources.versionPreview", {
                      time: formatVersionTime(previewEntry.version.createdAt),
                    })}
                  </span>
                  <button
                    type="button"
                    className="resource-secondary-button resource-version-restore"
                    disabled={historyBusy}
                    onClick={() => void handleRestoreVersion()}
                  >
                    {t("resources.versionRestore")}
                  </button>
                  <button
                    type="button"
                    className="resource-secondary-button"
                    disabled={historyBusy}
                    onClick={() => setPreviewEntry(null)}
                  >
                    {t("resources.versionExitPreview")}
                  </button>
                </div>
                <div className="resource-detail-text-chunks">
                  {splitTextChunks(previewEntry.content).map((chunk, index) => (
                    <pre
                      key={index}
                      className="resource-detail-text-chunk"
                      style={{
                        containIntrinsicSize: `auto calc(${Math.ceil(chunk.length / TEXT_DETAIL_CHUNK_CHARS_PER_LINE)} * 1.9em)`,
                      }}
                    >
                      {chunk}
                    </pre>
                  ))}
                </div>
              </div>
            ) : contentEditing && contentEditable ? (
              // 编辑态为胶囊化 contentEditable 编辑器（ResourceMarkdownEditor）：
              // 媒体引用 token 渲染成与阅读态同族胶囊，文字照常编辑，onInput
              // 序列化回写 contentDraft——保存链路以草稿字符串为唯一事实来源，
              // 与旧 textarea 逐字节一致。
              <ResourceMarkdownEditor
                draft={contentDraft}
                markdownPath={externalTextPath ?? undefined}
                mediaVersion={mediaVersion}
                disabled={contentSaving}
                editorRef={contentEditorRef}
                ariaLabel={t("resources.editContent")}
                onDraftChange={(next) => {
                  setContentDraft(next);
                  setContentSaveError(null);
                }}
                onKeyDown={(event) => {
                  // Escape 只退出编辑（放弃改动），不触发页面级返回。
                  if (event.key === "Escape") {
                    event.preventDefault();
                    event.stopPropagation();
                    cancelContentEdit();
                    return;
                  }
                  // Ctrl+Enter 保存（双击选词与 Enter 换行语义保持原生）。
                  // 中文输入法激活时 key 可能报 "Process"，补 code 物理键判断。
                  if (
                    (event.ctrlKey || event.metaKey)
                    && (event.key === "Enter" || event.code === "Enter")
                  ) {
                    event.preventDefault();
                    if (contentDirty && !contentSaving) void handleSaveContent();
                    return;
                  }
                  // Ctrl+F 开/关查找替换条。
                  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
                    event.preventDefault();
                    event.stopPropagation();
                    setFindOpen((open) => !open);
                  }
                }}
              />
            ) : externalTextPath ? (
              <ResourceFileTextBody
                content={textContent?.content ?? ""}
                markdownPath={externalTextPath}
                truncated={textDetailTruncated}
                openExternalFailed={openExternalFailed}
                onOpenExternal={handleOpenExternal}
                contentEditing={contentEditing}
                annotations={annotations}
                annSelection={annSelection}
                toolbarRef={toolbarRef}
                annFeedback={annFeedback}
                applyAnnotation={applyAnnotation}
                clearAnnotationsInRange={clearAnnotationsInRange}
                copySelectedText={copySelectedText}
              />
            ) : (
              <ResourceSegments segments={segments || []} />
            )}
          </div>
  );
}
