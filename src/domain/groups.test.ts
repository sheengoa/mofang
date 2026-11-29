// domain/groups 单元测试：分组树共享操作（展平、折叠展平、搜索过滤、折叠播种）。
import { describe, expect, it } from "vitest";
import {
  collectResourceFolderParentPaths,
  filterResourceFoldersByQuery,
  flattenResourceFolders,
  flattenResourceFoldersVisible,
} from "./groups";
import type { ResourceFolder } from "../types";

function folder(path: string, children: ResourceFolder[] = [], count = 1): ResourceFolder {
  const name = path.split("/").pop() ?? "";
  return { name, path, count, children };
}

const tree: ResourceFolder[] = [
  folder("产出发头", [
    folder("产出发头/0910", [
      folder("产出发头/0910/大容量", [], 2),
      folder("产出发头/0910/2条", [], 3),
    ]),
    folder("产出发头/0908", [], 4),
  ]),
  folder("人物抠图", [], 5),
];

describe("flattenResourceFoldersVisible", () => {
  it("空折叠集合时与全量展平结果一致", () => {
    expect(flattenResourceFoldersVisible(tree, new Set())).toEqual(
      flattenResourceFolders(tree),
    );
  });

  it("折叠中间层级时该分组保留、其后代不产生行", () => {
    const rows = flattenResourceFoldersVisible(tree, new Set(["产出发头/0910"]));
    const paths = rows.map(({ folder: f }) => f.path);
    expect(paths).toEqual([
      "产出发头",
      "产出发头/0910",
      "产出发头/0908",
      "人物抠图",
    ]);
  });

  it("折叠顶层分组时仅隐藏其后代且不影响兄弟", () => {
    const rows = flattenResourceFoldersVisible(tree, new Set(["产出发头"]));
    expect(rows.map(({ folder: f }) => f.path)).toEqual(["产出发头", "人物抠图"]);
    // 折叠分组的 depth 保持其所在层级。
    expect(rows[0].depth).toBe(0);
  });

  it("折叠不存在的路径等价于全展开", () => {
    expect(flattenResourceFoldersVisible(tree, new Set(["不存在的分组"]))).toEqual(
      flattenResourceFolders(tree),
    );
  });
});

describe("filterResourceFoldersByQuery", () => {
  it("命中子分组时祖先链保留以维持树形，未命中分支整体剔除", () => {
    const filtered = filterResourceFoldersByQuery(tree, "大容量");
    expect(filtered.map(({ path }) => path)).toEqual(["产出发头"]);
    expect(filtered[0].children.map(({ path }) => path)).toEqual(["产出发头/0910"]);
    expect(filtered[0].children[0].children.map(({ path }) => path)).toEqual([
      "产出发头/0910/大容量",
    ]);
    // 命中项自身无子级（不再下探），但仍在树上。
    expect(filtered[0].children[0].children[0].children).toEqual([]);
  });

  it("名字命中时自身的 children 同样参与过滤而非整树保留", () => {
    const filtered = filterResourceFoldersByQuery(tree, "0910");
    expect(filtered.map(({ path }) => path)).toEqual(["产出发头"]);
    // 0910 命中，其子级（大容量/2条）名字不命中 → 子级被清空，避免误展开无关层级。
    expect(filtered[0].children[0].children).toEqual([]);
    expect(filtered[0].children.map(({ path }) => path)).toEqual(["产出发头/0910"]);
  });

  it("大小写不敏感匹配", () => {
    const latin = [folder("Scripts", [folder("Scripts/AI Cut", [], 2)])];
    expect(filterResourceFoldersByQuery(latin, "ai cut").map(({ path }) => path)).toEqual([
      "Scripts",
    ]);
    expect(filterResourceFoldersByQuery(latin, "AI CUT")[0].children[0].path).toBe(
      "Scripts/AI Cut",
    );
  });

  it("空白关键词等价于不过滤", () => {
    expect(filterResourceFoldersByQuery(tree, "  ")).toEqual(tree);
  });

  it("无命中返回空数组", () => {
    expect(filterResourceFoldersByQuery(tree, "不存在")).toEqual([]);
  });
});

describe("collectResourceFolderParentPaths", () => {
  it("收集所有有子级的分组路径（含中间层级），叶子与无子级分组不出现", () => {
    expect(collectResourceFolderParentPaths(tree)).toEqual([
      "产出发头",
      "产出发头/0910",
    ]);
  });

  it("无子级的树返回空数组", () => {
    expect(collectResourceFolderParentPaths([folder("人物抠图", [], 5)])).toEqual([]);
    expect(collectResourceFolderParentPaths([])).toEqual([]);
  });
});
