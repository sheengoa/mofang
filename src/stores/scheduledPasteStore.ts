// 定时粘贴任务 store：径向菜单创建任务、剪切板页管理列表（查看/取消/
// 删除）共用。invoke 全部收口于本 store（UI 层禁直连，同剪切板/短语域）。
// 后端在任务状态变化（创建/执行/失败/错过/取消）时广播
// scheduled-paste-changed，本窗口经 init() 监听自动刷新。
import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type ScheduledPasteStatus =
  | "pending"
  | "done"
  | "failed"
  | "missed"
  | "cancelled";

export interface ScheduledPasteTask {
  id: string;
  /** payload 类型：text / phrase / files / image / stash（后端常量同名）。 */
  payload_kind: string;
  /** 创建时的内容快照（JSON 字符串，结构随 payload_kind）。 */
  payload_json: string;
  /** 来源标签 + 内容摘要（创建时生成，列表直接展示）。 */
  label: string;
  fire_at_ms: number;
  send_enter: boolean;
  status: ScheduledPasteStatus;
  created_at: string;
  fired_at: string;
}

export interface ScheduleCreateInput {
  payloadKind: "text" | "phrase" | "files" | "image" | "stash";
  payloadJson: string;
  label: string;
  fireAtMs: number;
  sendEnter: boolean;
}

interface ScheduledPasteState {
  tasks: ScheduledPasteTask[];
  loading: boolean;
  loadedOnce: boolean;

  init: () => void;
  loadTasks: () => Promise<void>;
  createTask: (input: ScheduleCreateInput) => Promise<ScheduledPasteTask>;
  cancelTask: (id: string) => Promise<void>;
  deleteTask: (id: string) => Promise<void>;
}

export const useScheduledPasteStore = create<ScheduledPasteState>()(
  (set, get) => {
    let initialized = false;

    const refresh = async () => {
      await get().loadTasks();
    };

    return {
      tasks: [],
      loading: false,
      loadedOnce: false,

      init: () => {
        if (initialized) return;
        initialized = true;

        // 监听统一收集并在窗口卸载时清理（照 phraseStore 的 beforeunload
        // 模式）：主窗口与径向菜单共用本 store，悬挂 unlisten 会重复触发。
        const unlisteners: Array<() => void> = [];
        void listen("scheduled-paste-changed", () => {
          void refresh();
        }).then((fn) => {
          unlisteners.push(fn);
        });
        // 主窗口恢复显示即刷新角标：隐藏（托盘态）期间 WebView 事件可能
        // 被节流，错过 scheduled-paste-changed 会导致待发数迟到（用户实测
        // 反馈）。与 clipboard 页 useRefreshOnShow 同一兜底口径，但收口在
        // store——径向菜单/任务列表共用。
        void listen("main-window-shown", () => {
          void refresh();
        }).then((fn) => {
          unlisteners.push(fn);
        });

        if (typeof window !== "undefined") {
          window.addEventListener("beforeunload", () => {
            unlisteners.forEach((fn) => fn());
            unlisteners.length = 0;
          });
        }
      },

      loadTasks: async () => {
        set({ loading: true });
        try {
          const tasks = await invoke<ScheduledPasteTask[]>(
            "list_scheduled_pastes",
          );
          set({ tasks, loading: false, loadedOnce: true });
        } catch (error) {
          console.error("Failed to load scheduled paste tasks:", error);
          set({ loading: false, loadedOnce: true });
        }
      },

      createTask: async (input) => {
        const task = await invoke<ScheduledPasteTask>("create_scheduled_paste", {
          payloadKind: input.payloadKind,
          payloadJson: input.payloadJson,
          label: input.label,
          fireAtMs: input.fireAtMs,
          sendEnter: input.sendEnter,
        });
        // 后端会广播 scheduled-paste-changed；这里本地先插一步，徽标与
        // 列表在对话框打开时零延迟反映。
        set({ tasks: [task, ...get().tasks] });
        return task;
      },

      cancelTask: async (id) => {
        await invoke("cancel_scheduled_paste", { id });
        set({
          tasks: get().tasks.map((task) =>
            task.id === id ? { ...task, status: "cancelled" as const } : task,
          ),
        });
      },

      deleteTask: async (id) => {
        await invoke("delete_scheduled_paste", { id });
        set({ tasks: get().tasks.filter((task) => task.id !== id) });
      },
    };
  },
);
