// 重复图片审查对话框（2026-12-04）：先扫后确认的三态结构镜像
// ResourceCleanupDialog（checking / 空 callout / 分组列表 + 动作）。
// 删除一律走删除通道进回收站（可还原），脚注固定交代兜底——不做二次
// 确认弹窗（对话框本身就是审查现场，双重确认只会稀释注意力）。
import { useTranslation } from "react-i18next";
import { Icons } from "../../../components/Icons";
import { Segmented } from "../../../components/ui";
import { ResourceImage } from "../../../components/ResourceMedia";
import type { DupesCheckSummary, DupesGroup, DupesThreshold } from "./useResourceDupes";

interface ResourceDupesDialogProps {
  open: boolean;
  checking: boolean;
  summary: DupesCheckSummary | null;
  threshold: DupesThreshold;
  busy: boolean;
  onClose: () => void;
  onThresholdChange: (threshold: DupesThreshold) => void;
  /** 删除组内多余（keepFirst=false 单删 / true 保留首张删其余）。 */
  onDeleteItems: (ids: string[]) => void;
}

const THRESHOLD_OPTIONS: { value: DupesThreshold; labelKey: string }[] = [
  { value: 2, labelKey: "resources.dupesStrict" },
  { value: 5, labelKey: "resources.dupesStandard" },
  { value: 8, labelKey: "resources.dupesLoose" },
];

export default function ResourceDupesDialog({
  open,
  checking,
  summary,
  threshold,
  busy,
  onClose,
  onThresholdChange,
  onDeleteItems,
}: ResourceDupesDialogProps) {
  const { t } = useTranslation();
  if (!open) return null;
  // 字段归一化前置：分组与条目先取默认值再参与计算，序列化命名的任何
  // 偏差都降级为「空清单」而非渲染抛错整页卸载（清理对话框曾有字段命名
  // 错位导致 undefined.length 崩掉整页的事故）。
  const groups: DupesGroup[] = (summary?.groups ?? []).map((group) => ({
    ...group,
    minDistance: group.minDistance ?? Number.MAX_SAFE_INTEGER,
    items: group.items ?? [],
  }));
  const hashedTotal = summary?.hashedTotal ?? 0;
  const dupCount = groups.reduce((sum, group) => sum + group.items.length, 0);
  const removableCount = groups.reduce((sum, group) => sum + Math.max(0, group.items.length - 1), 0);

  return (
    <div className="dialog-overlay" onClick={checking || busy ? undefined : onClose}>
      <div className="dialog-content resource-cleanup-dialog resource-dupes-dialog" onClick={(event) => event.stopPropagation()}>
        <h3 className="dialog-title">{t("resources.dupesTitle")}</h3>

        {checking && (
          <div className="resource-trace-searching" aria-busy="true">
            <span className="resource-trace-spinner" aria-hidden="true" />
            <span>{t("resources.dupesChecking")}</span>
          </div>
        )}

        {!checking && groups.length === 0 && (
          <>
            <div className="dialog-callout ok" role="status">
              {Icons.check}
              <span>{t("resources.dupesEmpty", { count: hashedTotal })}</span>
            </div>
            <div className="dialog-actions">
              <button type="button" className="dialog-btn primary" onClick={onClose}>
                {t("resources.traceDone")}
              </button>
            </div>
          </>
        )}

        {!checking && groups.length > 0 && (
          <>
            <div className="dialog-callout ok" role="status">
              {Icons.check}
              <span>{t("resources.dupesSummary", { groups: groups.length, count: dupCount, hashed: hashedTotal })}</span>
            </div>
            <div className="dupes-threshold-row">
              <span className="dialog-section-label">{t("resources.dupesThresholdLabel")}</span>
              <Segmented
                value={String(threshold)}
                options={THRESHOLD_OPTIONS.map(({ value, labelKey }) => ({ value: String(value), label: t(labelKey) }))}
                onChange={(value) => onThresholdChange(Number(value) as DupesThreshold)}
                ariaLabel={t("resources.dupesThresholdLabel")}
              />
            </div>
            <div className="dupes-group-list" role="list">
              {groups.map((group: DupesGroup, groupIdx) => {
                const items = group.items;
                const exact = group.minDistance === 0;
                const restIds = items.slice(1).map((item) => item.id);
                return (
                  <div className="dupes-group" role="listitem" key={groupIdx}>
                    <div className="dupes-group-head">
                      <span className={`dupes-group-tag${exact ? " exact" : ""}`}>
                        {exact ? t("resources.dupesExact") : t("resources.dupesSimilar")}
                      </span>
                      <span>{t("resources.dupesGroupCount", { count: items.length })}</span>
                      <span className="dupes-group-grow" />
                      {restIds.length > 0 && (
                        <button
                          type="button"
                          className="dialog-btn destructive dupes-group-btn"
                          disabled={busy}
                          onClick={() => onDeleteItems(restIds)}
                        >
                          {t("resources.dupesKeepFirstDelete", { count: restIds.length })}
                        </button>
                      )}
                    </div>
                    <div className="dupes-group-items">
                      {items.map((item, itemIdx) => (
                        <div className="dupes-item" key={item.id}>
                          <div className="dupes-item-thumb">
                            <ResourceImage path={item.path} alt={item.title} />
                            {itemIdx === 0 && <span className="dupes-item-keep">{t("resources.dupesKeepMark")}</span>}
                          </div>
                          <span className="dupes-item-title" title={item.path}>{item.title || item.path.split(/[\\/]/).pop()}</span>
                          {itemIdx > 0 && (
                            <button
                              type="button"
                              className="dialog-btn destructive dupes-item-btn"
                              disabled={busy}
                              onClick={() => onDeleteItems([item.id])}
                            >
                              {t("resources.dupesDeleteOne")}
                            </button>
                          )}
                        </div>
                      ))}
                    </div>
                  </div>
                );
              })}
            </div>
            <div className="dialog-footnote">
              {Icons.info}
              <span>{t("resources.dupesFootnote", { count: removableCount })}</span>
            </div>
            <div className="dialog-actions">
              <button type="button" className="dialog-btn secondary" disabled={busy} onClick={onClose}>
                {t("common.cancel")}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
