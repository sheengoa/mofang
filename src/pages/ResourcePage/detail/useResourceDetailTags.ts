// 详情页标签编辑子系统：草稿态、增摘（乐观更新 + 失败回滚）、
// 既有标签联想（list_all_tags 一次拉取，输入过滤）。保存走
// set_record_tags 单命令（面板所见即最终态，与备注同一交互口径）。
// 记录与 store 标签修补通道（updateResourceTags）经参数注入。

import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import type { ClipboardRecord } from "../../../types";

/** 联想列表最多展示的候选数：标签全量大时输入过滤后的前几名足够。 */
const TAG_SUGGESTION_LIMIT = 8;

export function useResourceDetailTags({
  record,
  updateResourceTags,
}: {
  record: ClipboardRecord;
  updateResourceTags: (id: string, tags: string[]) => void;
}) {
  const { t } = useTranslation();
  const [tags, setTags] = useState<string[]>(record.tags ?? []);
  const [tagInput, setTagInput] = useState("");
  const [tagBusy, setTagBusy] = useState(false);
  const [tagError, setTagError] = useState<string | null>(null);
  const [allTags, setAllTags] = useState<string[]>([]);
  // 失败回滚的快照：并发连点时始终回退到最近一次成功态。
  const savedTagsRef = useRef<string[]>(record.tags ?? []);

  // 记录切换重置草稿与联想（标签绑定单条记录）。依赖用拼接键而非
  // 数组身份：无关修补（备注保存等）会重建 record 对象，数组身份随
  // 之变化，按身份比较会在输入中途无谓清空草稿。
  const tagListKey = record.tags?.join("\u{1f}") ?? "";
  useEffect(() => {
    const next = tagListKey ? tagListKey.split("\u{1f}") : [];
    setTags(next);
    savedTagsRef.current = next;
    setTagInput("");
    setTagError(null);
  }, [record.id, tagListKey]);

  // 联想数据：挂载与记录切换时拉一次全库标签清单（含计数，本处只用名）；
  // 批量打标/其他详情编辑广播 resource-tags-changed 后同步刷新。
  useEffect(() => {
    let alive = true;
    const load = () => {
      invoke<{ name: string }[]>("list_all_tags")
        .then((list) => {
          if (alive) setAllTags(Array.isArray(list) ? list.map((item) => item.name) : []);
        })
        .catch(() => {
          // 联想拉取失败不打断编辑：直接输入也能建新标签。
        });
    };
    load();
    window.addEventListener("resource-tags-changed", load);
    return () => {
      alive = false;
      window.removeEventListener("resource-tags-changed", load);
    };
  }, [record.id]);

  const tagSuggestions = useMemo(() => {
    const query = tagInput.trim().toLowerCase();
    const attached = new Set(tags.map((name) => name.toLowerCase()));
    return allTags
      .filter((name) => {
        if (attached.has(name.toLowerCase())) return false;
        return query ? name.toLowerCase().includes(query) : true;
      })
      .slice(0, TAG_SUGGESTION_LIMIT);
  }, [allTags, tagInput, tags]);

  const commitTags = async (next: string[]) => {
    if (tagBusy) return;
    const snapshot = savedTagsRef.current;
    setTagBusy(true);
    setTagError(null);
    setTags(next);
    try {
      const saved = await invoke<string[]>("set_record_tags", {
        recordId: record.id,
        tags: next,
      });
      savedTagsRef.current = saved;
      setTags(saved);
      updateResourceTags(record.id, saved);
    } catch (error) {
      setTags(snapshot);
      setTagError(error instanceof Error && error.message ? error.message : String(error));
    } finally {
      setTagBusy(false);
    }
  };

  const addTag = (raw?: string) => {
    const name = (raw ?? tagInput).trim();
    if (!name) return;
    if (tags.some((existing) => existing.toLowerCase() === name.toLowerCase())) {
      setTagInput("");
      return;
    }
    if (tags.length >= 20) {
      setTagError(t("resources.tagsTooMany", { count: 20 }));
      return;
    }
    setTagInput("");
    void commitTags([...tags, name]);
  };

  const removeTag = (name: string) => {
    void commitTags(tags.filter((existing) => existing !== name));
  };

  return {
    tags,
    tagInput,
    setTagInput,
    tagSuggestions,
    tagBusy,
    tagError,
    addTag,
    removeTag,
  };
}
