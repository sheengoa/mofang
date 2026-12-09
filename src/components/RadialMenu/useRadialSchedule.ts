// 径向菜单定时粘贴子系统：面板开合（锚点定位）、条目 payload 快照解析
// 与任务创建。自 index.tsx 拆出（架构守卫规则 27 行数上限）。创建走
// scheduledPasteStore（invoke 收口于 store）；粘贴路由不受影响。
//
// payload 快照语义：创建时把内容定稿（文本全文、文件路径、图片路径），
// 此后修改/删除原条目不影响任务；短语占位符 {{date}} 等由后端到点才
// 展开。图文暂存（has_images）无法从前端列表拿到 attachments 明细，
// 快照只存 record_id，由后端到点时照 paste_stash_record 读库执行
// （原记录已删则任务 failed 并通知，绝不静默贴旧数据）。
import { useCallback, useEffect, useState, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useClipboardStore } from "../../stores/clipboardStore";
import { usePhraseStore } from "../../stores/phraseStore";
import {
  useScheduledPasteStore,
  type ScheduleCreateInput,
} from "../../stores/scheduledPasteStore";
import { readTextFileContent } from "../../domain/mediaAssets";
import {
  getResourcePath,
  isFileBackedTextResource,
  isResourceRecord,
} from "../../domain/records";
import type { RadialItem } from "./radialShared";
import { flog } from "./radialShared";

/** 面板定位用的锚点矩形（逻辑像素，与分组下拉同口径）。 */
export interface ScheduleAnchorRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

interface SchedulePayload {
  payloadKind: ScheduleCreateInput["payloadKind"];
  payloadJson: string;
}

/** 列表摘要截断：label 只用于任务列表展示。 */
function truncateSummary(text: string, max: number): string {
  const single = text.replace(/\s+/g, " ").trim();
  return single.length > max ? `${single.slice(0, max)}…` : single;
}

/** 自定义时间至少留出的提前量（与创建校验「必须晚于当前」一致）。 */
const CUSTOM_MIN_LEAD_MS = 30_000;

/** 条目 → payload 快照（解析失败抛错，面板就地报错不建任务）。 */
export async function resolveSchedulePayload(itemId: string): Promise<SchedulePayload> {
  const clipboard = useClipboardStore.getState();
  const record = clipboard.records.find((r) => r.id === itemId);
  if (record) {
    if (record.has_images) {
      return {
        payloadKind: "stash",
        payloadJson: JSON.stringify({ record_id: record.id }),
      };
    }
    if (record.type === "image") {
      return {
        payloadKind: "image",
        payloadJson: JSON.stringify({ path: record.content }),
      };
    }
    if (isResourceRecord(record)) {
      const path = getResourcePath(record);
      if (!path) throw new Error("资源记录缺少文件路径");
      // 文件承载的文本资源（含编辑后转 text 的记录）：读文件全文快照为
      // text——与径向菜单粘贴语义一致（文本资源贴正文而非文件）。
      if (record.resource_kind === "text" || isFileBackedTextResource(record)) {
        const text = await readTextFileContent(path);
        return { payloadKind: "text", payloadJson: JSON.stringify({ text }) };
      }
      return { payloadKind: "files", payloadJson: JSON.stringify({ paths: [path] }) };
    }
    if (record.type === "file") {
      const path = record.drag_path ?? record.content;
      return { payloadKind: "files", payloadJson: JSON.stringify({ paths: [path] }) };
    }
    // 文本/链接记录：列表 content 是截断预览，快照取全文。
    const text = await clipboard.getRecordContent(record);
    return { payloadKind: "text", payloadJson: JSON.stringify({ text }) };
  }

  const phraseStore = usePhraseStore.getState();
  const phrase = phraseStore.phrases.find((p) => p.id === itemId);
  if (phrase) {
    if (phrase.input_type === "file") {
      const path = phrase.source_path || phrase.content;
      return { payloadKind: "files", payloadJson: JSON.stringify({ paths: [path] }) };
    }
    return { payloadKind: "phrase", payloadJson: JSON.stringify({ text: phrase.content }) };
  }
  throw new Error("条目不存在或已删除");
}

/** 任务列表展示标签：来源（如有）+ 内容摘要。 */
export function buildScheduleLabel(item: RadialItem): string {
  const summary = truncateSummary(item.title || item.content, 48);
  return item.sourceLabel ? `${item.sourceLabel} · ${summary}` : summary;
}

export interface SchedulePanelProps {
  anchorRect: ScheduleAnchorRect;
  item: RadialItem;
  /** 面板打开时刻（hook 捕获）：预设与自定义时刻的基准「现在」。 */
  openedAtMs: number;
  error: string | null;
  onClose: () => void;
  /** fireAtMs 为目标触发毫秒；创建失败由 hook 置 error 就地展示。 */
  onCreate: (fireAtMs: number, sendEnter: boolean) => Promise<void>;
}

/** 自定义目标时刻：今天 HH:MM，过早（不足最小提前量）自动顺延到明天。 */
export function computeCustomFireAt(
  nowMs: number,
  hour: number,
  minute: number,
): { fireAtMs: number; tomorrow: boolean } {
  const target = new Date(nowMs);
  target.setHours(hour, minute, 0, 0);
  let tomorrow = false;
  if (target.getTime() <= nowMs + CUSTOM_MIN_LEAD_MS) {
    target.setDate(target.getDate() + 1);
    tomorrow = true;
  }
  return { fireAtMs: target.getTime(), tomorrow };
}

export function useRadialSchedule({
  resetStateRef,
  menuVisible,
}: {
  /** resetState 定义在 index.tsx 的 hook 调用之后（TDZ），经 ref 注入。 */
  resetStateRef: RefObject<() => void>;
  /** 菜单可见性：hide/blur/Esc/粘贴路径都会把 visible 置 false，面板随之收口。 */
  menuVisible: boolean;
}) {
  const [panelState, setPanelState] = useState<{
    item: RadialItem;
    anchorRect: ScheduleAnchorRect;
    openedAtMs: number;
  } | null>(null);
  const [panelError, setPanelError] = useState<string | null>(null);

  const closeSchedulePanel = useCallback(() => {
    setPanelState(null);
    setPanelError(null);
  }, []);

  // 面板随菜单收口：菜单任何隐藏路径（失焦/快捷键再按/粘贴/Escape）都
  // 会置 visible=false，这里统一跟随，无需逐路径接线。
  useEffect(() => {
    if (!menuVisible) closeSchedulePanel();
  }, [menuVisible, closeSchedulePanel]);

  // 点击动作钮打开面板（同一按钮再点为开关切换；换条目直接换锚点）。
  // 打开时刻在此捕获（事件处理器内取时钟，渲染期保持纯函数）。
  const handleScheduleClick = useCallback(
    (item: RadialItem, anchorRect: ScheduleAnchorRect) => {
      setPanelError(null);
      setPanelState((current) =>
        current?.item.id === item.id
          ? null
          : { item, anchorRect, openedAtMs: Date.now() },
      );
    },
    [],
  );

  const handleCreate = useCallback(
    async (fireAtMs: number, sendEnter: boolean) => {
      if (!panelState) return;
      try {
        const payload = await resolveSchedulePayload(panelState.item.id);
        await useScheduledPasteStore.getState().createTask({
          payloadKind: payload.payloadKind,
          payloadJson: payload.payloadJson,
          label: buildScheduleLabel(panelState.item),
          fireAtMs,
          sendEnter,
        });
        flog(
          `scheduled-paste created kind=${payload.payloadKind} fire_at=${fireAtMs} enter=${sendEnter}`,
        );
        closeSchedulePanel();
        // 与粘贴后行为一致：收起菜单把焦点还给用户去点目标输入框。
        resetStateRef.current();
        void invoke("hide_radial_menu").catch(() => {});
      } catch (error) {
        console.error("Failed to create scheduled paste:", error);
        setPanelError(error instanceof Error ? error.message : String(error));
      }
    },
    [panelState, closeSchedulePanel, resetStateRef],
  );

  const schedulePanelProps: SchedulePanelProps | null = panelState
    ? {
        anchorRect: panelState.anchorRect,
        item: panelState.item,
        openedAtMs: panelState.openedAtMs,
        error: panelError,
        onClose: closeSchedulePanel,
        onCreate: handleCreate,
      }
    : null;

  return { handleScheduleClick, closeSchedulePanel, schedulePanelProps };
}
