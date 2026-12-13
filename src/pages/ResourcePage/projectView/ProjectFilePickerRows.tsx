// 资源库文件选择器的行渲染件（自 ProjectFilePickerDialog 拆出）：卡片
// 缩略图（图片/视频真懒加载预览 + 点击灯箱）与分组树行（折叠/计数/层级
// 缩进）。纯渲染件，装配与数据在 ProjectFilePickerDialog.tsx。
import { Fragment } from "react";
import { useTranslation } from "react-i18next";
import { Icons } from "../../../components/Icons";
import { ResourceFileImage, ResourceVideoPoster } from "../../../components/ResourceMedia";
import { assetKindLabelKey, joinLibraryPath } from "../../../domain/projectView";

export interface PickerFolder {
  name: string;
  path: string;
  count: number;
  children: PickerFolder[];
}

/** 选择器卡片缩略图：图片/视频出真预览（真懒加载，滚动到才解码，大库
 *  不卡），音频/文本/文件出类型占位——预览让「选哪个」选得有把握。
 *  整块可点击：点缩略图开灯箱预览（放大看图/播视频/读文本），stopPropagation
 *  把行的「选择/挂靠」行为留给卡片其余区域。 */
export function PickerCardThumb({
  item,
  libraryRoot,
  onPreview,
}: {
  item: { filePath: string; kind: string; name: string };
  libraryRoot: string;
  onPreview: () => void;
}) {
  const { t } = useTranslation();
  const kindKey = t(assetKindLabelKey(item.kind));
  const absolutePath = joinLibraryPath(libraryRoot, item.filePath);
  const previewHint = t("project.asset.previewHint");
  if (item.kind === "image") {
    return (
      <button
        type="button"
        className="project-library-thumb"
        title={previewHint}
        aria-label={`${previewHint} · ${item.name}`}
        onClick={(event) => {
          event.stopPropagation();
          onPreview();
        }}
      >
        <ResourceFileImage path={absolutePath} alt={item.filePath} className="project-library-thumb-img" />
      </button>
    );
  }
  if (item.kind === "video") {
    return (
      <button
        type="button"
        className="project-library-thumb"
        title={previewHint}
        aria-label={`${previewHint} · ${item.name}`}
        onClick={(event) => {
          event.stopPropagation();
          onPreview();
        }}
      >
        <ResourceVideoPoster path={absolutePath} fallbackLabel={kindKey} />
        <span className="project-library-thumb-play">{Icons.play}</span>
      </button>
    );
  }
  return (
    <button
      type="button"
      className="project-library-thumb is-placeholder"
      title={previewHint}
      aria-label={`${previewHint} · ${item.name}`}
      onClick={(event) => {
        event.stopPropagation();
        onPreview();
      }}
    >
      {item.kind === "audio" ? Icons.audio : Icons.file}
      <span>{kindKey}</span>
    </button>
  );
}

/** 分组树行：递归渲染多级分组。行本体点击选中分组，展开箭头只管折叠
 *  （stopPropagation），计数用后端给的含子级总量，不随搜索词变化。 */
export function PickerTreeRow({
  folder,
  depth,
  selectedGroup,
  expandedPaths,
  onSelect,
  onToggle,
}: {
  folder: PickerFolder;
  depth: number;
  selectedGroup: string | null;
  expandedPaths: Set<string>;
  onSelect: (path: string) => void;
  onToggle: (path: string) => void;
}) {
  const { t } = useTranslation();
  const hasChildren = folder.children.length > 0;
  const isOpen = expandedPaths.has(folder.path);
  return (
    <Fragment key={folder.path}>
      <div
        className={`project-picker-tree-row${selectedGroup === folder.path ? " active" : ""}`}
        style={{ paddingLeft: 4 + depth * 14 }}
        onClick={() => onSelect(folder.path)}
      >
        {hasChildren ? (
          <button
            type="button"
            className={`project-picker-tree-twist${isOpen ? " open" : ""}`}
            aria-label={isOpen ? t("resources.collapseGroup") : t("resources.expandGroup")}
            onClick={(event) => {
              event.stopPropagation();
              onToggle(folder.path);
            }}
          >
            {Icons.chevronDown}
          </button>
        ) : (
          <span className="project-picker-tree-twist is-leaf" aria-hidden="true" />
        )}
        <span className="project-picker-tree-label">
          {Icons.folderFine}
          <span className="project-picker-tree-name">{folder.name}</span>
          <span className="project-picker-tree-count">{folder.count}</span>
        </span>
      </div>
      {hasChildren &&
        isOpen &&
        folder.children.map((child) => (
          <PickerTreeRow
            key={child.path}
            folder={child}
            depth={depth + 1}
            selectedGroup={selectedGroup}
            expandedPaths={expandedPaths}
            onSelect={onSelect}
            onToggle={onToggle}
          />
        ))}
    </Fragment>
  );
}

/** 通用「从资源库选文件」浮层：左侧多级分组树（后端分组过滤，含子级
 *  聚合语义）+ 搜索分页 + 缩略图预览 + 库外文件导入（复制进库根「未
 *  分组」）。工程域的挂靠、三库图片路径等都以薄壳复用它，只各自的
 *  onPick 里做回填/挂靠。搜索跟随当前分组（后端 AND 叠加），分组内搜
 *  不到时给「在全部文件中搜索」一键跳出，避免「明明有却搜不到」。 */
