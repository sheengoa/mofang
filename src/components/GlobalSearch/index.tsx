// 全局搜索（Ctrl+K 命令面板）：主窗口三域（剪切板/快捷输入/资源）联合
// 关键词搜索。仅主窗口挂载（App.tsx）；剪藏与资源走各自独立的
// createRecordsStore 实例（与主窗口两页的 store 单例互不污染——工厂模式
// 即为此设计），经 list_clipboard_records 的 search 参数透传后端（资源域
// 连文件正文一起搜是后端既有能力）；快捷输入走全量缓存本地过滤
// （content+title includes，同 PhrasePage 口径）。300ms 防抖与主窗口/
// 径向菜单同档，竞态由 store 加载代数守卫。
//
// 键盘交互：Ctrl/Cmd+K 开关（dialog-overlay 在途不开，画布快捷键同款
// 守卫链）；ArrowUp/Down 扁平索引导航；Enter 打开选中（IME 合成中的
// Enter 属输入法确认候选不触发）；Esc 两段式走 useEscClearSearch 共享
// 交互（有关键词清词拦冒泡，无关键词冒泡到 useEscapeKey 关面板）。
//
// 结果点击 = 跨页打开详情（无粘贴行为，对齐「卡片点击一律查看内容」
// 定案）：经 globalSearchStore 的 pendingOpen 交接，三页各自消费直开。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { createRecordsStore } from "../../stores/clipboardStore";
import {
  useGlobalSearchStore,
  filterPhrases,
  type GlobalSearchPanel,
} from "../../stores/globalSearchStore";
import { buildRecordView } from "../../domain/recordView";
import type { ClipboardRecord, Phrase } from "../../types";
import { useEscapeKey } from "../../hooks/useEscapeKey";
import { useEscClearSearch } from "../../hooks/useEscClearSearch";
import { useRecordLocale } from "../../hooks/useRecordLocale";
import { Icons } from "../Icons";

// overlay 专用的两个搜索实例：不动主窗口剪切板/资源页的 store 单例
// （那里的 search/category 是页面可见状态，被面板 keystroke 打乱会直接
// 改变用户看到的列表）。
const clipboardSearchStore = createRecordsStore();
const resourceSearchStore = createRecordsStore();

const SECTION_ROW_LIMIT = 5;
const DEBOUNCE_MS = 300;

interface ResultRow {
  panel: GlobalSearchPanel;
  /** 剪藏/资源域为记录本体；快捷输入域为短语（页面侧自派生详情）。 */
  payload: unknown;
  primary: string;
  secondary: string;
}

export default function GlobalSearch({
  onNavigate,
}: {
  onNavigate: (panel: string) => void;
}) {
  const { t } = useTranslation();
  const locale = useRecordLocale();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [selectedIdx, setSelectedIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  const clipRecords = clipboardSearchStore((s) => s.records);
  const resourceRecords = resourceSearchStore((s) => s.records);
  const phraseCache = useGlobalSearchStore((s) => s.phrases);

  const close = useCallback(() => {
    setOpen(false);
    setQuery("");
    setSelectedIdx(0);
  }, []);

  // Ctrl/Cmd+K 开关：IME 合成中不响应；既有 dialog-overlay（确认框/
  // 管理弹窗）在途不开——弹层语义优先，避免键盘焦点被面板抢走。
  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() !== "k" || !(event.ctrlKey || event.metaKey)) return;
      if (event.isComposing) return;
      if (document.querySelector(".dialog-overlay, .canvas-dialog-overlay")) return;
      event.preventDefault();
      event.stopPropagation();
      setOpen((current) => {
        if (current) {
          close();
          return false;
        }
        setQuery("");
        setSelectedIdx(0);
        return true;
      });
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [close]);

  // 打开时刷新短语缓存（一次全量拉取，输入期间本地过滤）并聚焦输入框。
  useEffect(() => {
    if (!open) return;
    void useGlobalSearchStore.getState().loadPhrases();
    requestAnimationFrame(() => inputRef.current?.focus());
  }, [open]);

  // 防抖透传（空词不查；首跑由 query 为空天然跳过）。竞态由各 store 的
  // 加载代数守卫（最后写入者赢），面板关闭后到达的结果无人订阅渲染。
  useEffect(() => {
    const q = query.trim();
    if (!open || !q) return;
    const timer = window.setTimeout(() => {
      clipboardSearchStore.getState().setSearch(q);
      void clipboardSearchStore.getState().loadRecords(false, "all");
      resourceSearchStore.getState().setSearch(q);
      void resourceSearchStore.getState().loadRecords(false, "resources");
    }, DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [query, open]);

  const sections = useMemo<
    Array<{ panel: GlobalSearchPanel; title: string; rows: ResultRow[] }>
  >(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    const recordRows = (records: typeof clipRecords, panel: GlobalSearchPanel): ResultRow[] =>
      records.slice(0, SECTION_ROW_LIMIT).map((record) => {
        const view = buildRecordView(record, { locale, displayNameTruncateAt: 120 });
        return {
          panel,
          payload: record,
          primary: view.displayName,
          secondary: view.summary,
        };
      });
    const allSections: Array<{
      panel: GlobalSearchPanel;
      title: string;
      rows: ResultRow[];
    }> = [
      {
        panel: "clipboard",
        title: t("globalSearch.sectionClipboard"),
        rows: recordRows(clipRecords, "clipboard"),
      },
      {
        panel: "phrases",
        title: t("globalSearch.sectionPhrases"),
        rows: filterPhrases(phraseCache, q)
          .slice(0, SECTION_ROW_LIMIT)
          .map((phrase) => ({
            panel: "phrases",
            payload: phrase,
            primary: phrase.title || phrase.content,
            secondary: phrase.title ? phrase.content : "",
          })),
      },
      {
        panel: "resources",
        title: t("globalSearch.sectionResources"),
        rows: recordRows(resourceRecords, "resources"),
      },
    ];
    return allSections.filter((section) => section.rows.length > 0);
  }, [query, clipRecords, resourceRecords, phraseCache, locale, t]);

  const flatRows = useMemo(() => sections.flatMap((s) => s.rows), [sections]);

  // 结果变化后选中项回到首位（防越界：钳到当前扁平清单内）。
  useEffect(() => {
    setSelectedIdx((current) => (current < flatRows.length ? current : 0));
  }, [flatRows.length]);

  const openRow = useCallback(
    (row: ResultRow | undefined) => {
      if (!row) return;
      onNavigate(row.panel);
      if (row.panel === "phrases") {
        useGlobalSearchStore.getState().requestOpen({
          panel: "phrases",
          phrase: row.payload as Phrase,
        });
      } else {
        useGlobalSearchStore.getState().requestOpen({
          panel: row.panel,
          record: row.payload as ClipboardRecord,
        });
      }
      close();
    },
    [onNavigate, close],
  );

  const { handleEscClear, handleClearClick } = useEscClearSearch({
    value: query,
    onClear: () => setQuery(""),
    inputRef,
  });

  // Esc 关面板：有关键词时 useEscClearSearch 已 stopPropagation 拦截，
  // 到不了这里；无关键词冒泡到 document 层执行关闭。
  useEscapeKey(() => close(), open);

  const handleInputKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setSelectedIdx((current) => Math.min(current + 1, Math.max(flatRows.length - 1, 0)));
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      setSelectedIdx((current) => Math.max(current - 1, 0));
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      openRow(flatRows[selectedIdx]);
      return;
    }
    handleEscClear(event);
  };

  if (!open) return null;

  let rowIndex = -1;
  return createPortal(
    <div
      className="global-search-overlay"
      onClick={close}
      role="presentation"
    >
      <div
        className="global-search-panel"
        role="dialog"
        aria-modal="true"
        aria-label={t("globalSearch.placeholder")}
        onClick={(event) => event.stopPropagation()}
      >
        <div className={`global-search-input-row${query ? " has-value" : ""}`}>
          <span className="global-search-icon">{Icons.search}</span>
          <input
            ref={inputRef}
            type="text"
            value={query}
            placeholder={t("globalSearch.placeholder")}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={handleInputKeyDown}
          />
          {query && (
            <button
              type="button"
              className="global-search-clear"
              aria-label={t("common.clearSearch")}
              title={t("common.clearSearch")}
              onClick={handleClearClick}
            >
              {Icons.close}
            </button>
          )}
        </div>
        <div className="global-search-results">
          {!query.trim() ? (
            <div className="global-search-empty">{t("globalSearch.hintEmpty")}</div>
          ) : flatRows.length === 0 ? (
            <div className="global-search-empty">{t("globalSearch.empty")}</div>
          ) : (
            sections.map((section) => (
              <div key={section.panel} className="global-search-section">
                <div className="global-search-section-title">{section.title}</div>
                {section.rows.map((row) => {
                  rowIndex += 1;
                  const idx = rowIndex;
                  return (
                    <button
                      type="button"
                      key={`${row.panel}-${(row.payload as { id: string }).id}`}
                      data-testid="global-search-row"
                      className={`global-search-row${idx === selectedIdx ? " is-selected" : ""}`}
                      onMouseEnter={() => setSelectedIdx(idx)}
                      onClick={() => openRow(row)}
                    >
                      <span className={`global-search-row-text${row.secondary ? "" : " single"}`}>
                        <span className="global-search-row-primary">{row.primary}</span>
                        {row.secondary && (
                          <span className="global-search-row-secondary">{row.secondary}</span>
                        )}
                      </span>
                      <span className="global-search-row-section">{section.title}</span>
                    </button>
                  );
                })}
              </div>
            ))
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}
