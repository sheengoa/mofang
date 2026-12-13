// @vitest-environment jsdom
import "../../../i18n";
import { describe, expect, it } from "vitest";
import { renderHook } from "@testing-library/react";
import { useResourceListModel } from "./useResourceListModel";
import type { ClipboardRecord } from "../../../types";

function makeRecord(overrides: Partial<ClipboardRecord> & { id: string }): ClipboardRecord {
  return {
    type: "file",
    content: `/lib/组A/${overrides.id}.png`,
    resource_path: `/lib/组A/${overrides.id}.png`,
    storage_mode: "resource",
    created_at: "2026-01-01T00:00:00Z",
    ...overrides,
  } as ClipboardRecord;
}

describe("useResourceListModel", () => {
  it("类型过滤：只留资源记录且命中所选类型；「缺失」伪筛选按 resource_missing", () => {
    const records = [
      makeRecord({ id: "a" }),
      // 剪切板记录（storage_mode 不是 resource，isResourceRecord 按 storage_mode 判定）。
      makeRecord({ id: "clip", storage_mode: "database", content: "剪切板文本" } as Partial<ClipboardRecord> as ClipboardRecord),
      makeRecord({ id: "img", resource_path: "/lib/组A/img.png" }),
      makeRecord({ id: "gone", resource_missing: true }),
    ];
    const { result: r1 } = renderHook(() =>
      useResourceListModel({ records, typeFilter: "all", resourceGroup: null, sortOrderLocal: "newest", columnCount: 3 }),
    );
    // 剪切板记录不是资源记录；「缺失」记录仍是资源记录，all 视图保留。
    expect(r1.current.filteredRecords.map((record) => record.id).sort()).toEqual(["a", "gone", "img"]);

    const { result: r2 } = renderHook(() =>
      useResourceListModel({ records, typeFilter: "missing", resourceGroup: null, sortOrderLocal: "newest", columnCount: 3 }),
    );
    expect(r2.current.filteredRecords.map((record) => record.id)).toEqual(["gone"]);
  });

  it("分组浏览的「最旧」本地排序生效；「全部」视图不动顺序", () => {
    const records = [
      makeRecord({ id: "old", created_at: "2026-01-01T00:00:00Z" }),
      makeRecord({ id: "new", created_at: "2026-06-01T00:00:00Z" }),
      makeRecord({ id: "mid", created_at: "2026-03-01T00:00:00Z" }),
    ];
    const { result: grouped } = renderHook(() =>
      useResourceListModel({ records, typeFilter: "all", resourceGroup: "组A", sortOrderLocal: "oldest", columnCount: 3 }),
    );
    expect(grouped.current.filteredRecords.map((record) => record.id)).toEqual(["old", "mid", "new"]);

    const { result: all } = renderHook(() =>
      useResourceListModel({ records, typeFilter: "all", resourceGroup: null, sortOrderLocal: "oldest", columnCount: 3 }),
    );
    // 「全部」按后端内容排序，本地排序不生效。
    expect(all.current.filteredRecords.map((record) => record.id)).toEqual(["old", "new", "mid"]);
  });

  it("visibleIds 与视图模型对齐过滤结果；columns 按列数打包", () => {
    const records = [makeRecord({ id: "a" }), makeRecord({ id: "b" }), makeRecord({ id: "c" })];
    const { result } = renderHook(() =>
      useResourceListModel({ records, typeFilter: "all", resourceGroup: null, sortOrderLocal: "newest", columnCount: 2 }),
    );
    expect(result.current.visibleIds).toEqual(["a", "b", "c"]);
    for (const id of ["a", "b", "c"]) {
      expect(result.current.resourceViews.get(id)?.id).toBe(id);
    }
    expect(result.current.columns).toHaveLength(2);
    expect([...result.current.columns.flat()].map((record) => record.id).sort()).toEqual(["a", "b", "c"]);
  });
});
