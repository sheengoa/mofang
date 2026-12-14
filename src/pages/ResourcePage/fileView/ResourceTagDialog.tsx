// 批量打标签对话框：为多条选中资源追加标签（与各自既有标签取并集，
// 后端 add_record_tags 逐条返回最终标签，按请求下标对齐）。候选联想
// 展示全库既有标签，点选即加入；也可输入新建标签。应用成功后广播
// resource-tags-changed（页面过滤下拉与详情联想随之刷新）。

import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { IosSelect } from "../../../components/ui";

const TAG_SUGGESTION_LIMIT = 8;
const TAGS_PER_RECORD_MAX = 20;

interface TagEntry {
  name: string;
  count: number;
}

/** 资源页过滤行 · 标签下拉控件（与分组排序控件同形态的壳）。 */
export function ResourceTagFilterControl({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
}) {
  return (
    <div className="resource-sort-control">
      <span>{label}</span>
      <IosSelect value={value} options={options} onChange={onChange} />
    </div>
  );
}

export function ResourceTagDialog({
  ids,
  onClose,
  onApplied,
}: {
  ids: string[];
  onClose: () => void;
  onApplied: (updates: { id: string; tags: string[] }[]) => void;
}) {
  const { t } = useTranslation();
  const [input, setInput] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const [allTags, setAllTags] = useState<TagEntry[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    inputRef.current?.focus();
    invoke<TagEntry[]>("list_all_tags")
      .then((list) => setAllTags(Array.isArray(list) ? list : []))
      .catch(() => {
        // 联想拉取失败不打断：直接输入也能建新标签。
      });
  }, []);

  const suggestions = useMemo(() => {
    const query = input.trim().toLowerCase();
    const pickedLower = new Set(picked.map((name) => name.toLowerCase()));
    return allTags
      .filter((entry) => !pickedLower.has(entry.name.toLowerCase()))
      .filter((entry) => (query ? entry.name.toLowerCase().includes(query) : true))
      .slice(0, TAG_SUGGESTION_LIMIT);
  }, [allTags, input, picked]);

  const addPicked = (raw?: string) => {
    const name = (raw ?? input).trim();
    if (!name) return;
    setInput("");
    setPicked((prev) => {
      if (prev.some((existing) => existing.toLowerCase() === name.toLowerCase())) {
        return prev;
      }
      if (prev.length >= TAGS_PER_RECORD_MAX) return prev;
      return [...prev, name];
    });
  };

  const removePicked = (name: string) => {
    setPicked((prev) => prev.filter((existing) => existing !== name));
  };

  const apply = async () => {
    if (busy) return;
    if (picked.length === 0) {
      onClose();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const updates = await Promise.all(
        ids.map(async (id) => ({
          id,
          tags: await invoke<string[]>("add_record_tags", { recordId: id, tags: picked }),
        })),
      );
      window.dispatchEvent(new Event("resource-tags-changed"));
      onApplied(updates);
      onClose();
    } catch (e) {
      setError(e instanceof Error && e.message ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="resource-tag-dialog-overlay"
      role="dialog"
      aria-modal="true"
      aria-label={t("resources.tagDialogTitle", { count: ids.length })}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.nativeEvent.isComposing && !busy) {
          event.stopPropagation();
          onClose();
        }
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget && !busy) onClose();
      }}
    >
      <div className="resource-tag-dialog">
        <h2>{t("resources.tagDialogTitle", { count: ids.length })}</h2>
        <p className="resource-tag-dialog-hint">{t("resources.tagDialogHint")}</p>
        {picked.length > 0 && (
          <div className="resource-tags-chips">
            {picked.map((name) => (
              <span className="tag-chip" key={name}>
                <span className="tag-chip-name">{name}</span>
                <button
                  type="button"
                  className="tag-chip-remove"
                  title={t("resources.tagRemove")}
                  disabled={busy}
                  onClick={() => removePicked(name)}
                >
                  ×
                </button>
              </span>
            ))}
          </div>
        )}
        <div className="resource-tags-editor">
          <input
            ref={inputRef}
            type="text"
            className="resource-tags-input"
            value={input}
            maxLength={32}
            placeholder={t("resources.tagsAddPlaceholder")}
            disabled={busy}
            onChange={(event) => setInput(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                event.preventDefault();
                addPicked();
              }
            }}
          />
          {input.trim() && (
            <button type="button" className="ui-btn" disabled={busy} onClick={() => addPicked()}>
              {t("resources.tagsAdd")}
            </button>
          )}
        </div>
        {suggestions.length > 0 && (
          <div className="resource-tags-suggestions">
            {suggestions.map((entry) => (
              <button
                type="button"
                key={entry.name}
                className="tag-chip is-suggestion"
                title={t("resources.tagUsageCount", { count: entry.count })}
                disabled={busy}
                onClick={() => addPicked(entry.name)}
              >
                + {entry.name}
              </button>
            ))}
          </div>
        )}
        {error && <span className="resource-tags-error" role="alert">{error}</span>}
        <div className="dialog-actions resource-tag-dialog-actions">
          <button type="button" className="dialog-btn secondary" disabled={busy} onClick={onClose}>
            {t("common.cancel")}
          </button>
          <button
            type="button"
            className="dialog-btn save"
            disabled={busy}
            onClick={() => void apply()}
          >
            {busy ? t("common.saving") : t("resources.tagDialogApply", { count: ids.length })}
          </button>
        </div>
      </div>
    </div>
  );
}
