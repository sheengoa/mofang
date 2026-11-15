// 浏览器验证专用内存后端——定时粘贴任务域。与真实后端的对应关系：
// create/cancel/delete 直改内存账本并触发 scheduled-paste-changed 广播
// （store 监听刷新链路与真机一致）；list 返回账本全量。执行/错过由真实
// 调度器负责，mock 不模拟到点行为（浏览器验证聚焦 UI 链路）。

import { MOCK_NOT_HANDLED, mockEmit } from "./db";

interface MockScheduledTask {
  id: string;
  payload_kind: string;
  payload_json: string;
  label: string;
  fire_at_ms: number;
  send_enter: boolean;
  status: string;
  created_at: string;
  fired_at: string;
}

const mockScheduledTasks: MockScheduledTask[] = [];
let mockScheduledSeq = 1;

function broadcastScheduledChanged(): void {
  mockEmit("scheduled-paste-changed", null);
}

export function resetMockScheduledTasks(): void {
  mockScheduledTasks.length = 0;
  mockScheduledSeq = 1;
}

export function handleScheduledCommands(
  cmd: string,
  args: Record<string, unknown>,
): unknown {
  switch (cmd) {
    case "list_scheduled_pastes": {
      const pending = mockScheduledTasks
        .filter((task) => task.status === "pending")
        .sort((a, b) => a.fire_at_ms - b.fire_at_ms);
      const finished = mockScheduledTasks
        .filter((task) => task.status !== "pending")
        .sort((a, b) => b.fire_at_ms - a.fire_at_ms);
      return [...pending, ...finished];
    }
    case "create_scheduled_paste": {
      if (Number(args.fireAtMs) <= Date.now()) {
        throw new Error("定时粘贴时间必须晚于当前时刻");
      }
      const task: MockScheduledTask = {
        id: `sched-mock-${mockScheduledSeq++}`,
        payload_kind: String(args.payloadKind ?? "text"),
        payload_json: String(args.payloadJson ?? "{}"),
        label: String(args.label ?? ""),
        fire_at_ms: Number(args.fireAtMs ?? 0),
        send_enter: Boolean(args.sendEnter),
        status: "pending",
        created_at: new Date().toISOString(),
        fired_at: "",
      };
      mockScheduledTasks.push(task);
      broadcastScheduledChanged();
      return task;
    }
    case "cancel_scheduled_paste": {
      const task = mockScheduledTasks.find(
        (item) => item.id === args.id && item.status === "pending",
      );
      if (!task) {
        throw new Error("定时粘贴任务不存在或已不在待发状态");
      }
      task.status = "cancelled";
      broadcastScheduledChanged();
      return null;
    }
    case "delete_scheduled_paste": {
      const index = mockScheduledTasks.findIndex(
        (item) => item.id === args.id && item.status !== "pending",
      );
      if (index < 0) {
        throw new Error("定时粘贴任务不存在或仍在待发状态（请先取消）");
      }
      mockScheduledTasks.splice(index, 1);
      broadcastScheduledChanged();
      return null;
    }
    default:
      return MOCK_NOT_HANDLED;
  }
}
