// 资源页类型筛选常量与类型：页面与过滤行组件共用的最小切片
// （自 ResourcePage/index.tsx 拆出，架构守卫规则 27 行数上限）。

import type { ResourceTypeFilter } from "../../../domain/mediaKind";

export const RESOURCE_TYPE_FILTERS: ResourceTypeFilter[] = [
  "all",
  "text",
  "image",
  "video",
  "audio",
  "file",
];

/** 页面级类型筛选：标准媒体类型 + 「缺失」伪筛选（按 resource_missing 事实字段）。 */
export type ResourcePageTypeFilter = ResourceTypeFilter | "missing";
