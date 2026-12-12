// 重复图片审查子系统（2026-12-04）：入口扫描（find_duplicate_image_groups
// 先扫后确认）、阈值档位切换重扫、组内删除走既有删除通道（进回收站可
// 还原）后重扫刷新。结构与 useResourceMissingTrace 同骨架：hook 持状态、
// 返回对话框元素由页面挂载，删除反馈走自带 notice（2.6s 自动消退）。
// 入口在「资源库设置」面板内（2026-12-12 自工具栏迁入）：审查是库维护
// 动作而非高频操作，工具栏给更高频的入口留位置。
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { Icons } from "../../components/Icons";
import ResourceDupesDialog from "./ResourceDupesDialog";

/** 阈值档位：严格 2 / 标准 5 / 宽松 8（64-bit Gradient 哈希位差）。 */
export type DupesThreshold = 2 | 5 | 8;
const DUPES_THRESHOLD_DEFAULT: DupesThreshold = 5;

export interface DupesItem {
  id: string;
  title: string;
  path: string;
  createdAt: string;
}

export interface DupesGroup {
  /** 组内最小两两位差：0 = 存在逐位相同对（标「完全相同」）。 */
  minDistance: number;
  items: DupesItem[];
}

export interface DupesCheckSummary {
  groups: DupesGroup[];
  hashedTotal: number;
  skippedInvalid: number;
  threshold: number;
}

export function useResourceDupes({
  deleteRecords,
  cancelResourceSelection,
  closeLibrarySettings,
}: {
  deleteRecords: (ids: string[]) => Promise<{ filesAlreadyMissing?: number }>;
  cancelResourceSelection: () => void;
  /** 入口按钮在资源库设置面板内，呼出审查前收起面板。 */
  closeLibrarySettings?: () => void;
}) {
  const { t } = useTranslation();
  const [dupesOpen, setDupesOpen] = useState(false);
  const [checking, setChecking] = useState(false);
  const [summary, setSummary] = useState<DupesCheckSummary | null>(null);
  const [threshold, setThreshold] = useState<DupesThreshold>(DUPES_THRESHOLD_DEFAULT);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<{ text: string; tone: "ok" | "warn" } | null>(null);
  const noticeTimerRef = useRef<number | null>(null);
  // 扫描竞态守卫：阈值连切时只认最后一次的阈值口径。
  const scanSeqRef = useRef(0);

  const showNotice = useCallback((text: string, tone: "ok" | "warn") => {
    if (noticeTimerRef.current !== null) window.clearTimeout(noticeTimerRef.current);
    setNotice({ text, tone });
    noticeTimerRef.current = window.setTimeout(() => {
      setNotice(null);
      noticeTimerRef.current = null;
    }, 2600);
  }, []);

  useEffect(() => () => {
    if (noticeTimerRef.current !== null) window.clearTimeout(noticeTimerRef.current);
  }, []);

  const scan = useCallback(async (th: DupesThreshold) => {
    const seq = ++scanSeqRef.current;
    setChecking(true);
    try {
      const result = await invoke<DupesCheckSummary>("find_duplicate_image_groups", { threshold: th });
      if (seq !== scanSeqRef.current) return; // 旧扫描迟到：丢弃
      setSummary(result);
    } catch (error) {
      if (seq !== scanSeqRef.current) return;
      console.error("Failed to find duplicate images:", error);
      setDupesOpen(false);
      showNotice(String(error), "warn");
    } finally {
      if (seq === scanSeqRef.current) setChecking(false);
    }
  }, [showNotice]);

  const openDupes = useCallback(async () => {
    if (checking) return;
    closeLibrarySettings?.();
    setDupesOpen(true);
    await scan(threshold);
  }, [checking, closeLibrarySettings, scan, threshold]);

  const handleThresholdChange = useCallback(async (next: DupesThreshold) => {
    setThreshold(next);
    await scan(next);
  }, [scan]);

  const handleDeleteItems = useCallback(async (ids: string[]) => {
    if (busy || ids.length === 0) return;
    setBusy(true);
    try {
      await deleteRecords(ids);
      cancelResourceSelection();
      showNotice(t("resources.dupesDeleted", { count: ids.length }), "ok");
      await scan(threshold);
    } catch {
      showNotice(t("resources.dupesDeleteFailed"), "warn");
    } finally {
      setBusy(false);
    }
  }, [busy, cancelResourceSelection, deleteRecords, scan, showNotice, t, threshold]);

  // 资源库设置面板内的入口按钮（元素由 hook 返回，ResourcePage 只渲染
  // 一行——该文件贴着画布域 1000 行守卫，入口 JSX 收口在此）。
  const dupesSettingsButtonElement = (
    <button
      type="button"
      className="resource-secondary-button"
      onClick={() => void openDupes()}
    >
      {Icons.copy}
      <span>{t("resources.dupesButton")}</span>
    </button>
  );

  const dupesDialogElement = (
    <ResourceDupesDialog
      open={dupesOpen}
      checking={checking}
      summary={summary}
      threshold={threshold}
      busy={busy}
      onClose={() => setDupesOpen(false)}
      onThresholdChange={(next) => void handleThresholdChange(next)}
      onDeleteItems={(ids) => void handleDeleteItems(ids)}
    />
  );

  const dupesNoticeElement = notice ? (
    <div className={`resource-feedback ${notice.tone === "ok" ? "success" : "warn"}`} role="status" aria-live="polite">
      {notice.text}
    </div>
  ) : null;

  return {
    dupesOpen,
    openDupes,
    dupesSettingsButtonElement,
    dupesDialogElement,
    dupesNoticeElement,
  };
}
