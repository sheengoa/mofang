// 资源标签目录：全库标签清单（名称 + 资源使用计数），供列表过滤
// 下拉消费。挂载即拉取，并监听 resource-tags-changed（详情编辑/
// 批量打标成功后广播）自动刷新，避免计数陈旧。

import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export interface ResourceTagEntry {
  name: string;
  count: number;
}

export function useResourceTagDirectory() {
  const [tags, setTags] = useState<ResourceTagEntry[]>([]);

  const refresh = useCallback(() => {
    invoke<ResourceTagEntry[]>("list_all_tags")
      .then((list) => setTags(Array.isArray(list) ? list : []))
      .catch(() => {
        // 目录拉取失败不打断页面：过滤下拉保持上次快照。
      });
  }, []);

  useEffect(() => {
    refresh();
    window.addEventListener("resource-tags-changed", refresh);
    return () => window.removeEventListener("resource-tags-changed", refresh);
  }, [refresh]);

  return { tags, refresh };
}
