// 工程视图 ↔ 文件视图联动（自 ResourcePage/index 拆出）：工程视图下搜索框
// 300ms 防抖联动跨实体搜索、切回文件视图清空工程结果；工程侧「在资源库中
// 显示」切回文件视图并定位到素材所在分组（path 首段；库根文件为未分组），
// 按文件名（去扩展名）过滤列表，目标文件立即可见；清空搜索即回全组。
import { useEffect } from "react";

export function useProjectViewBridge(options: {
  projectView: "file" | "project";
  search: string;
  setSearch: (value: string) => void;
  searchResultCount: number;
  runProjectSearch: (search: string) => unknown;
  clearProjectSearch: (search: string) => unknown;
  onSelectResourceGroup: (name: string | null) => void;
  locateRequest: { path: string } | null;
}) {
  const {
    projectView,
    search,
    setSearch,
    searchResultCount,
    runProjectSearch,
    clearProjectSearch,
    onSelectResourceGroup,
    locateRequest,
  } = options;

  useEffect(() => {
    if (projectView !== "project") {
      if (searchResultCount > 0) void clearProjectSearch("");
      return;
    }
    const timer = window.setTimeout(() => {
      void runProjectSearch(search);
    }, 300);
    return () => window.clearTimeout(timer);
  }, [projectView, search, runProjectSearch, clearProjectSearch, searchResultCount]);

  useEffect(() => {
    if (!locateRequest) return;
    const group = locateRequest.path.split("/")[0] ?? "";
    onSelectResourceGroup(group || null);
    const fileName = locateRequest.path.split("/").pop() ?? "";
    const stem = fileName.replace(/\.[^.]+$/, "");
    if (stem) setSearch(stem);
  }, [locateRequest, onSelectResourceGroup, setSearch]);
}
