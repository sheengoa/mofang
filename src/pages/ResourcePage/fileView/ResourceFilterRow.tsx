// 资源页过滤行（纯展示叶子）：类型 chips（含「缺失」伪筛选）、标签
// 过滤下拉、分组浏览排序控件。状态与回调全部经 props 注入
// （页面持权，组件纯渲染）——自 ResourcePage/index.tsx 拆出
// （架构守卫规则 27 行数上限；标签过滤子系统见 useResourceTagFilter）。

import { useTranslation } from "react-i18next";
import { IosSelect } from "../../../components/ui";
import { ResourceTagFilterControl } from "./ResourceTagDialog";
import { RESOURCE_TYPE_FILTERS } from "./resourceTypeFilters";
import type { ResourcePageTypeFilter } from "./resourceTypeFilters";
import type { ResourceTypeFilter } from "../../../domain/mediaKind";

export function ResourceFilterRow({
  typeFilter,
  handleSelectType,
  typeFilterLabel,
  missingAllCount,
  resourceTag,
  tagFilterOptions,
  handleSelectTag,
  resourceGroup,
  sortOrderLocal,
  sortOptions,
  setSortOrderLocal,
}: {
  typeFilter: ResourcePageTypeFilter;
  handleSelectType: (filter: ResourcePageTypeFilter) => void;
  /** 仅以标准类型调用（缺失 chip 的文案在本组件内取 missingFilterChip）。 */
  typeFilterLabel: (kind: ResourceTypeFilter) => string;
  missingAllCount: number;
  resourceTag: string | null;
  tagFilterOptions: { value: string; label: string }[];
  handleSelectTag: (tag: string | null) => void;
  /** null = 「全部分组」视图（隐藏本地排序控件）。 */
  resourceGroup: string | null;
  sortOrderLocal: "newest" | "oldest";
  sortOptions: { value: string; label: string }[];
  setSortOrderLocal: (value: "newest" | "oldest") => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="resource-filter-row">
      <span className="resource-filter-label">{t("resources.filterByType")}</span>
      <div className="resource-filter-options">
        {RESOURCE_TYPE_FILTERS.map((filter) => (
          <button
            key={filter}
            type="button"
            className={`resource-filter-chip${typeFilter === filter ? " active" : ""}`}
            onClick={() => handleSelectType(filter)}
          >
            {typeFilterLabel(filter)}
          </button>
        ))}
        {missingAllCount > 0 && (
          <button
            type="button"
            className={`resource-filter-chip is-missing${typeFilter === "missing" ? " active" : ""}`}
            onClick={() => handleSelectType("missing")}
            aria-pressed={typeFilter === "missing"}
          >
            <span aria-hidden="true">⚠</span>
            {t("resources.missingFilterChip", { count: missingAllCount })}
          </button>
        )}
      </div>
      {/* 标签过滤：与类型筛选并排；卡片标签点击同口径（useResourceTagFilter）。 */}
      <ResourceTagFilterControl
        label={t("resources.tagsLabel")}
        value={resourceTag ?? ""}
        options={tagFilterOptions}
        onChange={(value) => handleSelectTag(value || null)}
      />
      {/* 「全部」视图按内容排序偏好展示，最新/最旧仅分组浏览有意义。 */}
      {resourceGroup !== null && (
        <div className="resource-sort-control">
          <span>{t("resources.sort")}</span>
          <IosSelect
            value={sortOrderLocal}
            options={sortOptions}
            onChange={(value) => setSortOrderLocal(value as "newest" | "oldest")}
          />
        </div>
      )}
    </div>
  );
}
