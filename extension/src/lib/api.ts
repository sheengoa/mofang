/** 采集服务 HTTP 客户端：本机回环 + 持久口令（query token）。 */

import type { CollectTaskInfo, GroupNode, SubmitPayload, NotePayload } from "./types.ts";

export class CollectApiError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

function baseUrl(port: number): string {
  return `http://127.0.0.1:${port}`;
}

async function request<T>(port: number, token: string, path: string, init?: RequestInit): Promise<T> {
  let response: Response;
  try {
    response = await fetch(`${baseUrl(port)}${path}${path.includes("?") ? "&" : "?"}token=${encodeURIComponent(token)}`, {
      ...init,
      headers: { "Content-Type": "application/json", ...(init?.headers ?? {}) },
    });
  } catch {
    throw new CollectApiError("连不上墨坊（请确认应用已启动并完成配对）", 0);
  }
  if (!response.ok) {
    let message = `HTTP ${response.status}`;
    try {
      const body = (await response.json()) as { error?: string };
      if (body.error) message = body.error;
    } catch {
      // 保留默认消息
    }
    throw new CollectApiError(message, response.status);
  }
  return (await response.json()) as T;
}

export function ping(port: number, token: string): Promise<{ ok: boolean; version: string }> {
  return request(port, token, "/collect/ping");
}

/** 自动配对握手：免口令（应用侧有扩展上下文来源门禁），返回端口与口令。
 * 应用未运行/端口不对时抛 CollectApiError。 */
export async function hello(port: number): Promise<{ ok: boolean; port: number; token: string; version: string }> {
  let response: Response;
  try {
    response = await fetch(`${baseUrl(port)}/collect/hello`);
  } catch {
    throw new CollectApiError("连不上墨坊（请确认应用已启动并完成配对）", 0);
  }
  if (!response.ok) throw new CollectApiError(`HTTP ${response.status}`, response.status);
  return (await response.json()) as { ok: boolean; port: number; token: string; version: string };
}

export function fetchGroups(port: number, token: string): Promise<{ groups: GroupNode[] }> {
  return request(port, token, "/collect/groups");
}

export function fetchRecent(port: number, token: string): Promise<{ tasks: CollectTaskInfo[] }> {
  return request(port, token, "/collect/recent");
}

export function submitCollect(
  port: number,
  token: string,
  payload: SubmitPayload,
): Promise<{ taskId: string }> {
  return request(port, token, "/collect/submit", {
    method: "POST",
    body: JSON.stringify({
      url: payload.url,
      referer: payload.referer ?? "",
      filename: payload.filename ?? "",
      group: payload.group ?? "",
      to_clipboard: payload.toClipboard ?? false,
    }),
  });
}

export function submitNote(
  port: number,
  token: string,
  payload: NotePayload,
): Promise<{ path: string }> {
  return request(port, token, "/collect/note", {
    method: "POST",
    body: JSON.stringify({
      content: payload.content,
      filename: payload.filename ?? "",
      group: payload.group ?? "",
    }),
  });
}

/** 分组树拍平成「路径」清单（保留库根空串选项）。 */
export function flattenGroups(nodes: GroupNode[]): { path: string; label: string }[] {
  const out: { path: string; label: string }[] = [];
  const walk = (list: GroupNode[], depth: number) => {
    for (const node of list) {
      const label = node.path === "" ? "未分组（库根）" : `${"　".repeat(depth)}${node.name}`;
      out.push({ path: node.path, label });
      if (node.children?.length) walk(node.children, depth + 1);
    }
  };
  walk(nodes, 0);
  return out;
}
