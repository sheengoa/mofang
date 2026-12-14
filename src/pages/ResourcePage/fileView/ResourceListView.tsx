// 资源文件视图的列表区（自 ResourcePage/index 拆出）：标题行与「选择」
// 入口、加载错误条、骨架屏、空态（含手机上传空态卡）、高度感知瀑布流、
// 加载更多与回到顶部。数据与视图模型由 useResourceListModel 产出后注入；
// 方向键导航的网格引用由本组件自持（它只服务网格 DOM）。
import { useRef, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { BackToTopButton } from "../../../components/BackToTop";
import { useArrowKeyNav } from "../../../hooks/useArrowKeyNav";
import type { BackToTopHandle } from "../../../hooks/useBackToTop";
import { Icons } from "../../../components/Icons";
import { resourceCardScale } from "../../../utils/cardGrid";
import type { RecordView } from "../../../domain/recordView";
import type { ResourceMediaKind } from "../../../domain/mediaKind";
import { ResourceCard } from "./ResourceCard";
import type { ResourcePageTypeFilter } from "./resourceTypeFilters";
import type { ClipboardRecord } from "../../../types";

interface ResourceListViewProps {
  // 数据与视图模型（useResourceListModel 产出）
  records: ClipboardRecord[];
  filteredRecords: ClipboardRecord[];
  resourceViews: Map<string, RecordView>;
  columns: ClipboardRecord[][];
  columnCount: number;
  cardSize: number;
  // 加载态
  loading: boolean;
  loadedOnce: boolean;
  loadError: string | null;
  onRetry: () => void;
  hasMore: boolean;
  onLoadMore: () => void;
  // 浏览态（空态文案分支、卡片角标、标题名）
  resourceGroup: string | null;
  search: string;
  typeFilter: ResourcePageTypeFilter;
  contentSort: string;
  headingName: string;
  // 选择态
  isSelecting: boolean;
  isSelected: (id: string) => boolean;
  onStartSelection: () => void;
  // 卡片回调（与 ResourceCard 的 props 同型）
  cardTypeLabel: (kind: ResourceMediaKind) => string;
  onOpenDetail: (view: RecordView) => void;
  onDelete: (id: string) => void;
  onToggleSelected: (id: string) => void;
  onMove: (view: RecordView) => void;
  onTrace: (view: RecordView) => void;
  onTagClick: (tag: string) => void;
  // 滚动容器接线（页面持有引用：详情返回锚点、回到顶部共用）
  onListElement: (element: HTMLDivElement | null) => void;
  backToTop: BackToTopHandle;
  // 手机上传分组空态卡（usePhoneUpload 收口元素）
  phoneUploadEmptyCardElement: React.ReactNode;
}

export function ResourceListView(props: ResourceListViewProps) {
  const {
    records,
    filteredRecords,
    resourceViews,
    columns,
    columnCount,
    cardSize,
    loading,
    loadedOnce,
    loadError,
    onRetry,
    hasMore,
    onLoadMore,
    resourceGroup,
    search,
    typeFilter,
    contentSort,
    headingName,
    isSelecting,
    isSelected,
    onStartSelection,
    cardTypeLabel,
    onOpenDetail,
    onDelete,
    onToggleSelected,
    onMove,
    onTrace,
    onTagClick,
    onListElement,
    backToTop,
    phoneUploadEmptyCardElement,
  } = props;
  const { t } = useTranslation();
  const columnsRef = useRef<HTMLDivElement>(null);
  // 方向键导航：瀑布流按列分组（上下列内移动、左右跨列同位）。
  const arrowNav = useArrowKeyNav({
    containerRef: columnsRef,
    itemSelector: ".resource-card",
    columnar: true,
    columnSelector: ".resource-column",
  });

  return (
    <section className="resource-list-area">
      <div className="resource-list-heading">
        <div className="resource-list-heading-main">
          <h2>{headingName}</h2>
          <span>{t("resources.itemCount", { count: filteredRecords.length })}</span>
        </div>
        <div className="resource-list-heading-actions">
          {!isSelecting && filteredRecords.length > 0 && (
            <button
              type="button"
              className="ui-card-btn ui-card-btn-sm selection-mode-btn resource-selection-button"
              onClick={onStartSelection}
            >
              {Icons.check}
              <span>{t("common.select")}</span>
            </button>
          )}
        </div>
      </div>

      {loadError && (
        <div className="resource-load-error" role="alert">
          <span>{t("resources.loadError")}</span>
          <button type="button" onClick={onRetry}>
            {t("common.retry")}
          </button>
        </div>
      )}

      {loading && records.length === 0 && !loadedOnce ? (
        <div className="resource-list resource-list-skeleton" aria-busy="true">
          {[1, 2, 3, 4].map((item) => (
            <div className="resource-card-skeleton" key={item}>
              <div className="resource-skeleton-preview" />
              <div className="resource-skeleton-line long" />
              <div className="resource-skeleton-line short" />
            </div>
          ))}
        </div>
      ) : filteredRecords.length === 0 ? (
        <div className="resource-empty-state">
          <div className="empty-icon-compact">{Icons.resources}</div>
          <strong>
            {search.trim() || typeFilter !== "all"
              ? t("resources.noMatches")
              : resourceGroup !== null
                ? t("resources.groupEmpty")
                : t("resources.empty")}
          </strong>
          <span>{t("resources.modeResourceHint")}</span>
          {phoneUploadEmptyCardElement}
          {hasMore && (
            <button type="button" className="ui-card-btn" onClick={onLoadMore}>
              {t("resources.loadMore")}
            </button>
          )}
        </div>
      ) : (
        <div
          className="resource-list"
          ref={onListElement}
          data-resource-scroll
        >
          {/* 手动拖拽排序已移除：「全部分组」按排序偏好，分组浏览按时间序。 */}
          {/* is-native-ratio：预览框随素材自身比例伸缩（媒体实测、超高钳制），
              信息区标题两行完整展示——资源页专属，剪切板/快捷输入不启用。 */}
          <div
            className="resource-columns is-native-ratio"
            ref={columnsRef}
            onKeyDown={arrowNav}
            style={{
              gridTemplateColumns: `repeat(${columnCount}, minmax(0, 1fr))`,
              // 卡片整体缩放：字号/内边距随滑块等比（预览区经 aspect-ratio 天然随列宽缩放）。
              "--card-scale": resourceCardScale(cardSize),
            } as CSSProperties}
          >
            {columns.map((column, columnIndex) => (
              <div className="resource-column" key={`column-${columnIndex}`}>
                {column.map((record) => {
                  const view = resourceViews.get(record.id);
                  if (!view) return null;
                  return (
                  // data-resource-item-id：详情返回滚动锚点标记（useResourceDetail 捕获视口顶条目按条目对位）。
                  <div className="resource-item" key={record.id} data-resource-item-id={record.id}>
                    <ResourceCard
                      view={view}
                      search={search}
                      typeLabel={cardTypeLabel}
                      selectionMode={isSelecting}
                      selected={isSelected(view.id)}
                      nativeRatio
                      showGroupTag={resourceGroup === null}
                      showUsageBadge={contentSort === "count" && resourceGroup === null}
                      onOpenDetail={onOpenDetail}
                      onDelete={onDelete}
                      onToggleSelected={onToggleSelected}
                      onMove={onMove}
                      onTrace={onTrace}
                      onTagClick={onTagClick}
                    />
                  </div>
                  );
                })}
              </div>
            ))}
          </div>
          {hasMore && (
            <button type="button" className="ui-card-btn clipboard-load-more" onClick={onLoadMore}>
              {t("resources.loadMore")}
            </button>
          )}
        </div>
      )}

      <BackToTopButton
        visible={backToTop.visible}
        onTop={backToTop.scrollToTop}
        label={t("common.backToTop")}
      />
    </section>
  );
}
