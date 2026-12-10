/** 扩展与应用共用的数据形状（与应用 Rust 侧 CollectTask 序列化对齐，camelCase）。 */

export interface Pairing {
  port: number;
  token: string;
}

export interface CollectSettings {
  port: number;
  token: string;
  /** 快速采集的默认分组；空串 = 库根（未分组）。 */
  defaultGroup: string;
}

export interface GroupNode {
  name: string;
  path: string;
  count: number;
  children: GroupNode[];
}

export interface CollectTaskInfo {
  taskId: string;
  url: string;
  filename: string;
  group: string;
  state: "running" | "done" | "failed";
  phase: string;
  received: number;
  total: number;
  error: string;
  resultPath: string;
}

export interface SniffedCandidate {
  url: string;
  mime?: string;
  size?: number;
  at: number;
}

export interface SubmitPayload {
  url: string;
  referer?: string;
  filename?: string;
  group?: string;
  toClipboard?: boolean;
}

export interface NotePayload {
  content: string;
  filename?: string;
  group?: string;
}
