import { openResourceFile } from "../../../domain/mediaAssets";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ClipboardRecord } from "../../../types";
import { useResourceStore } from "../../../stores/clipboardStore";
import { BackToTopButton } from "../../../components/BackToTop";
import { useBackToTop } from "../../../hooks/useBackToTop";
import { useDetailScrollThumb } from "./useDetailScrollThumb";
import { useResourceFindReplace } from "./useResourceFindReplace";
import { useDetailContentSource } from "./useDetailContentSource";
import { useResourceAnnotations } from "./useResourceAnnotations";
import { buildResourceGroupCrumbs, formatResourceBitrate, formatResourceDuration } from "../fileView/resourceUtils";
import { useResourceVersionHistory } from "./useResourceVersionHistory";
import { useResourceDetailNoteRename } from "./useResourceDetailNoteRename";
import { useResourceDetailTags } from "./useResourceDetailTags";
import { DetailInfoPanel } from "./DetailInfoPanel";
import { DetailHeader } from "./DetailHeader";
import { DetailStage } from "./DetailStage";
import { useResourceDetailContentEdit } from "./useResourceDetailContentEdit";
import { type ResourceMediaKind } from "../../../domain/mediaKind";
import { getResourceFileName, isResourceTitleRenameable, splitResourceFileName } from "../../../domain/fileName";
import { inferResourceMediaKind } from "../../../domain/mediaKind";
import { getResourcePath, getResourceTitle, recordTextEditable, resourceMediaVersion, resourceTextPreviewPath } from "../../../domain/records";
import { useRecordLocale } from "../../../hooks/useRecordLocale";
import type { ResourceMediaMetadata } from "../../../components/ResourceMedia";

interface ResourceDetailPageProps {
  record: ClipboardRecord;
  typeLabel: (kind: ResourceMediaKind) => string;
  onBack: () => void;
  onDelete: (id: string) => void;
  onRecordUpdated: (record: ClipboardRecord) => void;
  onMoveRecord?: (record: ClipboardRecord) => void;
  /** 追溯文件（缺失记录的操作入口）；与列表卡片共用同一语义（守卫规则 23）。 */
  onTrace?: (record: ClipboardRecord) => void;
  /** 主窗口复用形态（剪切板/快捷输入详情）：隐藏资源特有件——备注、
   *  重命名、版本记录、文本标注；编辑与资源库同交互（双击正文进入页内
   *  编辑态，不弹窗），保存经 onSaveContent 注入各页自己的通道。 */
  hideResourceOps?: boolean;
  /** record 形态的内联编辑保存通道：数据库文本 → update_clipboard_record_
   *  content，快捷输入文本短语 → update_phrase。保存成功后由详情页回调
   *  onRecordUpdated 刷新列表。 */
  onSaveContent?: (record: ClipboardRecord, content: string) => Promise<void>;
  /** 返回按钮文案（默认「返回资源库」）。 */
  backLabel?: string;
}

/* 自绘滚动进度条 thumb 在滚动视口上下的留白（px） */

/* content-visibility 跳渲染的高度估算按块字符数计算（TEXT_DETAIL_CHUNK_
   CHARS_PER_LINE，domain 统一出口；硬编码大估算值会在小文本上严重失真）。 */

export default function ResourceDetailPage({
  record,
  typeLabel,
  onBack,
  onDelete,
  onRecordUpdated,
  onMoveRecord,
  onTrace,
  hideResourceOps = false,
  onSaveContent,
  backLabel,
}: ResourceDetailPageProps) {
  const { t } = useTranslation();
  const recordLocale = useRecordLocale();
  const updateResourceNote = useResourceStore((state) => state.updateResourceNote);
  const kind = inferResourceMediaKind(record);
  const resourcePath = getResourcePath(record);
  // 打开所在位置：仅文件承载记录可用（数据库承载的文本无文件可定位）。
  const revealPath = record.resource_path || (record.type === "file" ? record.content : null);
  const mediaVersion = resourceMediaVersion(record);
  // 「用系统应用打开」失败反馈（超长文本回退态的兜底动作）。
  const [openExternalFailed, setOpenExternalFailed] = useState(false);
  // 手动刷新计数：顶栏「刷新」递增触发正文加载 effect 重跑——详情页正文
  // 是打开时一次性读入的，本应用其他入口或外部程序改了文本后需手动重读。
  const [textReloadKey, setTextReloadKey] = useState(0);
  // ── 文本标注（阅读态划选标记）子系统收口于 useResourceAnnotations ──
  // 正文列自绘滚动进度条与页面滚动容器解析收口于 useDetailScrollThumb。
  const [lightboxSrc, setLightboxSrc] = useState<string | null>(null);
  const [mediaMeta, setMediaMeta] = useState<ResourceMediaMetadata>({});
  // 备注/标题重命名子系统收口于 useResourceDetailNoteRename。
  const {
    noteDraft,
    setNoteDraft,
    noteDirty,
    noteSaving,
    noteSaved,
    noteError,
    setNoteError,
    noteInputRef,
    handleSaveNote,
    renameDraft,
    setRenameDraft,
    setRenameError,
    renameSaving,
    renameError,
    cancelRename,
    commitRename,
  } = useResourceDetailNoteRename({ record, onRecordUpdated, updateResourceNote });
  // 标签编辑子系统：草稿/增摘/联想收口于 useResourceDetailTags，
  // 保存后经 updateResourceTags 同步列表与详情。
  const updateResourceTags = useResourceStore((state) => state.updateResourceTags);
  const {
    tags,
    tagInput,
    setTagInput,
    tagSuggestions,
    tagBusy,
    tagError,
    addTag,
    removeTag,
  } = useResourceDetailTags({ record, updateResourceTags });
  const [savedContent, setSavedContent] = useState("");
  // 正文保存失败的后端原因（超 1 MB、文件被外部替换等），null=无错误；
  // 空串表示拿不到具体原因，展示时回退泛化文案。版本还原与正文保存共享置空。
  const [contentSaveError, setContentSaveError] = useState<string | null>(null);  // 正文编辑子系统（编辑态/保存双通道/高度自伸缩）收口于
  // useResourceDetailContentEdit（在正文取材之后调用，见下方）。
  const stageRef = useRef<HTMLDivElement | null>(null);
  // 文本取材唯一入口（domain 判定）：有文件承载一律读文件全文——含详情页
  // 编辑后 type 已转为 text 的记录；无文件承载的纯文本资源走 segments。
  const externalTextPath = kind === "text" ? resourceTextPreviewPath(record) : null;
  const textEditPath = kind === "text" ? externalTextPath : null;

  useEffect(() => {
    setMediaMeta({});
    setLightboxSrc(null);
    // （备注/重命名/正文的记录切换重置随各自子系统收口。）
    setOpenExternalFailed(false);
    // （划选态/备注/重命名/改动记录/版本预览/正文的记录切换重置随各自子系统收口。）
  }, [record.id, record.resource_note]);






  // 超长文本回退态的兜底动作：用系统默认程序打开文件（阅读/编辑皆宜）。
  const handleOpenExternal = () => {
    if (!externalTextPath) return;
    setOpenExternalFailed(false);
    openResourceFile(externalTextPath).catch(() => setOpenExternalFailed(true));
  };

  // 改动记录（版本历史）子系统收口于 useResourceVersionHistory：
  // 面板开关/列表拉取/预览与还原/清空与 toast 自持，记录与列表刷新、
  // 已保存基准经参数注入。
  const {
    historyOpen,
    setHistoryOpen,
    versions,
    previewEntry,
    setPreviewEntry,
    historyBusy,
    historyToast,
    historyAnchorRef,
    formatVersionTime,
    toggleHistory,
    handleClearVersions,
    handlePreviewVersion,
    handleBackToCurrent,
    handleRestoreVersion,
  } = useResourceVersionHistory({
    externalTextPath,
    record,
    onRecordUpdated,
    setSavedContent,
    setContentSaveError,
  });

  const mediaMetaRows = useMemo(() => {
    const rows: { label: string; value: string }[] = [];
    if (mediaMeta.width && mediaMeta.height) {
      rows.push({
        label: t("resources.metaResolution"),
        value: `${mediaMeta.width}×${mediaMeta.height}`,
      });
    }
    if (mediaMeta.duration) {
      rows.push({
        label: t("resources.metaDuration"),
        value: formatResourceDuration(mediaMeta.duration),
      });
    }
    if (kind === "video" || kind === "audio") {
      const bitrate = formatResourceBitrate(record.resource_file_size, mediaMeta.duration);
      if (bitrate) rows.push({ label: t("resources.metaBitrate"), value: bitrate });
    }
    return rows;
  }, [kind, mediaMeta, record.resource_file_size, t]);

  // 侧栏分组 pill 的面包屑段（拆分规则见 buildResourceGroupCrumbs）；
  // 完整路径始终通过 pill 的 title 悬停查看。
  const groupCrumbItems = useMemo(
    () => (record.resource_folder ? buildResourceGroupCrumbs(record.resource_folder) : null),
    [record.resource_folder],
  );

  // 正文取材子系统（媒体 URL 解析/全文整读与截断回退/分段预览）
  // 收口于 useDetailContentSource。
  const {
    segments,
    textContent,
    errorReason,
    mediaSource,
    fullTextContent,
  } = useDetailContentSource({
    kind,
    record,
    resourcePath,
    mediaVersion,
    externalTextPath,
    textReloadKey,
  });

  // 正文编辑子系统收口于 useResourceDetailContentEdit。
  const {
    contentEditing,
    contentDraft,
    setContentDraft,
    contentDirty,
    contentSaving,
    contentSaved,
    contentEditorRef,
    startContentEdit,
    cancelContentEdit,
    handleSaveContent,
  } = useResourceDetailContentEdit({
    savedContent,
    setSavedContent,
    setContentSaveError,
    fullTextContent,
    textEditPath,
    hideResourceOps,
    record,
    onSaveContent,
    onRecordUpdated,
    setPreviewEntry,
  });  const title = getResourceTitle(record, kind, recordLocale);

  const renameable = isResourceTitleRenameable(record) && !hideResourceOps;
  // 标题编辑基于文件名：文件记录的路径在 content/resource_path，文本资源记录的
  // 路径只在 resource_path（content 是正文）。
  const titlePath = record.type === "file" || record.type === "image"
    ? getResourcePath(record)
    : record.resource_path || "";
  const { stem: currentStem, extension: titleExtension } = splitResourceFileName(
    getResourceFileName(titlePath),
  );


  const detailReady = kind === "video" || kind === "audio"
    ? Boolean(mediaSource)
    : kind === "file" || kind === "image" || Boolean(segments);
  const textDetailReady = externalTextPath ? textContent !== null : Boolean(segments);
  // 截断展示（>64MB 回退 1MB 预览）时禁止进入正文编辑：编辑器持有的
  // 是前缀副本，保存会以副本覆盖整个文件、丢掉未展示的部分。
  const textDetailTruncated = textContent?.truncated === true;
  const contentReady = externalTextPath ? textDetailReady : detailReady;
  // ── 文本标注：加载与锚文本校验 ──
  // 仅完整全文态启用（截断回退态内容不完整，标注定位无意义）；编辑态
  // 与版本预览态暂离（预览的是历史快照，偏移对当前文件无意义），退出后
  // 随文本重载重新校验。
  const annotationsActive =
    Boolean(externalTextPath) && !textDetailTruncated && !contentEditing && !previewEntry
    && !hideResourceOps;
  // 标注子系统：划选换算/工具条/标注列表/toast 收口于 useResourceAnnotations；
  // 激活态、记录、取材全文与 stage 容器经参数注入（块内标注分段随正文
  // 渲染收口在 ResourceFileTextBody）。
  const {
    annotations,
    annSelection,
    setAnnSelection,
    annFeedback,
    toolbarRef,
    handleStageMouseUp,
    applyAnnotation,
    clearAnnotationsInRange,
    copySelectedText,
    removeOneAnnotation,
    clearAllAnnotations,
    jumpToAnnotation,
  } = useResourceAnnotations({
    annotationsActive,
    recordId: record.id,
    recordNote: record.resource_note,
    textContent,
    contentEditing,
    stageRef,
  });



  // 滚动进度条子系统：几何推导/thumb 拖拽/滚动与内容高度监听、
  // 页面滚动容器解析（findPageScroller 供 backToTop 与查找替换）
  // 收口于 useDetailScrollThumb；stage 容器经参数注入。
  const {
    findPageScroller,
    setMainElRef,
    scrollTrackRef,
    scrollThumbRef,
    handleTrackPointerDown,
  } = useDetailScrollThumb({ stageRef });

  // 详情页自身不滚动，滚动发生在窗口内容容器（祖先节点）上；
  // 用统一 hook 解析该滚动容器，下滑后显示「回到顶部」按钮。
  const pageRef = useRef<HTMLDivElement | null>(null);
  const backToTop = useBackToTop({ resolveContainer: findPageScroller });


  // 正文编辑面向有文件承载的文本资源（不含内嵌图片）：取材与保存目标
  // 都是文件本身，文件是全文的唯一事实来源。
  // 编辑目标与取材同源：一律指向 backing 文件（domain 判定已校验文本扩展名）。
  // 全文加载后截断不再是唯一编辑门槛：正文过大同样不适合应用内编辑，
  // 用系统应用修改文件，改动经监听与媒体版本机制同步回来。闸门与写入
  // 侧（write_resource_text_content 的 ensure_capped_file，1 MiB =
  // 1024 × 1024 字节）同值同口径——字符数口径对中文会放宽约 3 倍，
  // 1～3 MB 的中文文件会「进得去编辑、存不回去」。文件大小缺失时退回
  // 字符数估算。
  // 编辑目标的形态分派（2026-11-14 用户定案：编辑完全复用资源库详情页
  // 交互，双击进入页内编辑态、不弹窗）：资源形态取材与保存都是 backing
  // 文件——含图像/视频/文件引用的 .md 也在内（引用即 markdown 文本，正文
  // textarea 原文往返、语法自然保留；2026-11-22 用户定案解除 has_images
  // 一刀切，此前双击无法进入编辑的根因）；record 形态（主窗口剪切板/
  // 快捷输入）编辑目标是记录正文本身（数据库文本/链接），保存经
  // onSaveContent 注入，图文暂存记录保持只读（正文含 [Image #N] 占位符，
  // 须由新建窗口的图文编辑器维护——recordTextEditable 内含 !has_images）。
  const contentEditable = fullTextContent !== null
    && !textDetailTruncated
    && (record.resource_file_size ?? fullTextContent.length) <= 1024 * 1024
    && (hideResourceOps
      ? onSaveContent !== undefined && recordTextEditable(record)
      : Boolean(textEditPath));
  // 正文加载完成后把当前内容作为「已保存」基准，进入编辑态时以此为草稿初值。
  useEffect(() => {
    if (fullTextContent === null) return;
    setSavedContent(fullTextContent);
  }, [fullTextContent]);

  // 查找替换子系统（匹配定位/查找条跟随/逐个与全部替换）收口于
  // useResourceFindReplace；编辑态与 refs 经参数注入。
  const {
    findOpen,
    setFindOpen,
    findQuery,
    findReplaceText,
    setFindReplaceText,
    findCaseSensitive,
    findIndex,
    findBarPos,
    findMatches,
    goToFindMatch,
    handleFindQueryChange,
    handleFindCaseSensitiveChange,
    handleFindReplaceCurrent,
    handleFindReplaceAll,
  } = useResourceFindReplace({
    contentEditing,
    contentDraft,
    setContentDraft,
    setContentSaveError,
    stageRef,
    contentEditorRef,
    findPageScroller,
  });


  return (
    <div className="resource-detail-page" ref={pageRef}>
      <DetailHeader
        kind={kind}
        record={record}
        onBack={onBack}
        onDelete={onDelete}
        onTrace={onTrace}
        backLabel={backLabel}
        hideResourceOps={hideResourceOps}
        revealPath={revealPath}
        contentEditable={contentEditable}
        contentSaved={contentSaved}
        contentSaveError={contentSaveError}
        setTextReloadKey={setTextReloadKey}
        setAnnSelection={setAnnSelection}
        history={{
          historyOpen, setHistoryOpen, versions, previewEntry, historyBusy, historyAnchorRef,
          toggleHistory, handleClearVersions, handleBackToCurrent, handlePreviewVersion, formatVersionTime,
        }}
        edit={{
          contentEditing, contentSaving, contentDirty,
          startContentEdit, cancelContentEdit, handleSaveContent,
        }}
      />

      <main
        className="resource-detail-body"
        onDoubleClick={(event) => {
          // 视图态：双击内容区进入编辑。编辑态：双击文本区/控件外的
          // 任意空白（含内容框外的页面空白）退出——有修改保存退出，
          // 无修改直接退出（否则未改动的编辑态无法用双击离开）；
          // 文本区内双击保留原生选词。标题双击是重命名，信息面板是
          // 备注编辑，均排除。
          if (!contentEditable) return;
          const target = event.target instanceof HTMLElement ? event.target : null;
          if (!target) return;
          // 版本预览态双击不进入编辑（预览的是历史快照，不是当前正文）。
          if (previewEntry) return;
          if (
            target.closest(
              "button, a, input, textarea, select, img, video, audio, .find-replace-bar, .resource-detail-aside, .resource-detail-header, .resource-detail-title",
            )
          ) {
            return;
          }
          if (!contentEditing) {
            if (target.closest(".resource-detail-stage")) startContentEdit();
            return;
          }
          if (contentSaving) return;
          if (!contentDirty) {
            cancelContentEdit();
            return;
          }
          void handleSaveContent();
        }}
      >
        <section
          className="resource-detail-main"
          ref={setMainElRef}
          aria-busy={!(externalTextPath ? textDetailReady : detailReady) && !errorReason}
        >
          <div
            className="resource-main-scrollbar-track"
            ref={scrollTrackRef}
            role="scrollbar"
            aria-controls="resource-detail-main-scroll"
            aria-orientation="vertical"
            aria-valuenow={undefined}
            onPointerDown={handleTrackPointerDown}
          >
            <div className="resource-main-scrollbar-thumb" ref={scrollThumbRef} />
          </div>
          {/* record 形态（主窗口剪切板/快捷输入）不渲染标题块：标题是
              正文首行的重复展示，正文区直接开始（信息面板保留元数据）。 */}
          {!hideResourceOps && (
          <span className="resource-detail-kind">{typeLabel(kind)}</span>
          )}
          {!hideResourceOps &&
            (renameDraft === null ? (
              <h1
                className={renameable ? "resource-detail-title" : undefined}
                title={renameable ? t("resources.renameTitleHint") : undefined}
                onDoubleClick={renameable ? () => {
                  setRenameDraft(currentStem);
                  setRenameError(null);
                } : undefined}
              >
                {title}
              </h1>
            ) : (
              <div className="resource-detail-title-editor">
                <input
                  className="resource-detail-title-input"
                  autoFocus
                  value={renameDraft}
                  maxLength={120}
                  disabled={renameSaving}
                  aria-label={t("resources.renameTitleHint")}
                  onChange={(event) => {
                    setRenameDraft(event.target.value);
                    setRenameError(null);
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      void commitRename(currentStem);
                    } else if (event.key === "Escape") {
                      event.preventDefault();
                      cancelRename();
                    }
                  }}
                  onBlur={() => void commitRename(currentStem)}
                />
                {titleExtension && (
                  <span className="resource-detail-title-extension">{titleExtension}</span>
                )}
                {renameError && (
                  <span className="resource-detail-title-error" role="alert">{renameError}</span>
                )}
              </div>
            ))}
          {!hideResourceOps && (
            <p className="resource-detail-subtitle">
              {typeLabel(kind)} · {record.source_app || t("resources.localSource")}
            </p>
          )}          <DetailStage
            kind={kind}
            record={record}
            stageRef={stageRef}
            handleStageMouseUp={handleStageMouseUp}
            errorReason={errorReason}
            onBack={onBack}
            contentReady={contentReady}
            externalTextPath={externalTextPath}
            textDetailTruncated={textDetailTruncated}
            openExternalFailed={openExternalFailed}
            handleOpenExternal={handleOpenExternal}
            resourcePath={resourcePath}
            mediaSource={mediaSource}
            setMediaMeta={setMediaMeta}
            mediaVersion={mediaVersion}
            title={title}
            lightboxSrc={lightboxSrc}
            setLightboxSrc={setLightboxSrc}
            segments={segments}
            textContent={textContent}
            previewEntry={previewEntry}
            setPreviewEntry={setPreviewEntry}
            contentEditable={contentEditable}
            history={{ formatVersionTime, historyBusy, handleRestoreVersion }}
            find={{ findOpen, findQuery, findReplaceText, setFindReplaceText, findCaseSensitive, findIndex, findBarPos, findMatches, goToFindMatch, handleFindQueryChange, handleFindCaseSensitiveChange, handleFindReplaceCurrent, handleFindReplaceAll, setFindOpen }}
            annotations={annotations}
            annotationTools={{ annSelection, toolbarRef, annFeedback, applyAnnotation, clearAnnotationsInRange, copySelectedText }}
            edit={{ contentEditing, contentDraft, setContentDraft, contentEditorRef, contentSaving, contentDirty, handleSaveContent, cancelContentEdit }}
            setContentSaveError={setContentSaveError}
          />

        </section>

        <DetailInfoPanel
          kind={kind}
          record={record}
          typeLabel={typeLabel}
          mediaMetaRows={mediaMetaRows}
          groupCrumbItems={groupCrumbItems}
          annotationsActive={annotationsActive}
          annotations={annotations}
          fullTextContent={fullTextContent}
          jumpToAnnotation={jumpToAnnotation}
          removeOneAnnotation={removeOneAnnotation}
          clearAllAnnotations={clearAllAnnotations}
          onMoveRecord={onMoveRecord}
          hideResourceOps={hideResourceOps}
          tags={tags}
          tagInput={tagInput}
          setTagInput={setTagInput}
          tagSuggestions={tagSuggestions}
          tagBusy={tagBusy}
          tagError={tagError}
          addTag={addTag}
          removeTag={removeTag}
          noteDraft={noteDraft}
          setNoteDraft={setNoteDraft}
          noteDirty={noteDirty}
          noteSaving={noteSaving}
          noteSaved={noteSaved}
          noteError={noteError}
          setNoteError={setNoteError}
          noteInputRef={noteInputRef}
          handleSaveNote={handleSaveNote}
        />      </main>
      {historyToast && (
        <div className="resource-history-toast" role="status">
          {historyToast}
        </div>
      )}
      <BackToTopButton
        visible={backToTop.visible}
        onTop={backToTop.scrollToTop}
        label={t("common.backToTop")}
        className="back-to-top-fixed"
        portal
      />
    </div>
  );
}
