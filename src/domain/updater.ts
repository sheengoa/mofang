// 更新逻辑单一来源：关于页的「检查更新」与启动时的静默自动检查共用本模块，
// 关于页只做状态机编排，不直接触碰插件 API。Rust 侧 tauri-plugin-updater
// 休眠注册（pubkey/endpoint 见 tauri.conf.json plugins.updater），本模块即
// 前端接入点。浏览器 mock 下 plugin:updater|check 走 tauriMock 的 plugin:
// 静默兜底返回 null——表现为「无更新」，检查链路天然安全。

import { check, type Update } from "@tauri-apps/plugin-updater";
import { emit } from "@tauri-apps/api/event";

/** 更新就绪事件：已下载安装完成等待重启生效（UpdateReadyToast 监听）。 */
export const UPDATE_READY_EVENT = "update-ready";

export interface UpdateProgress {
  /** 0-100；服务端未给总长时为 null（无法折算百分比，UI 退化为不定进度） */
  percent: number | null;
}

/** 检查更新：null 即当前已是最新。 */
export async function checkForUpdate(): Promise<Update | null> {
  return check();
}

/** 下载并安装更新：Started/Progress/Finished 事件折算为百分比回调。 */
export async function downloadAndInstall(
  update: Update,
  onProgress?: (p: UpdateProgress) => void,
): Promise<void> {
  let downloaded = 0;
  let total: number | null = null;
  await update.downloadAndInstall((event) => {
    if (event.event === "Started") {
      total = event.data.contentLength ?? null;
    } else if (event.event === "Progress") {
      downloaded += event.data.chunkLength;
      const percent = total ? Math.min(100, Math.round((downloaded / total) * 100)) : null;
      onProgress?.({ percent });
    } else {
      onProgress?.({ percent: 100 });
    }
  });
}

/**
 * 启动静默检查（App 启动且「自动下载更新」开启时调用）：有更新则静默
 * 下载安装，就绪后广播 update-ready 供 toast 提示重启。Windows 侧安装器
 * 拉起即自行退出重启应用，toast 主要服务 macOS/Linux。全程不打扰启动——
 * 失败只落日志，无任何 UI。
 */
export async function runStartupUpdateCheck(): Promise<void> {
  try {
    const update = await checkForUpdate();
    if (!update) return;
    const version = update.version;
    await downloadAndInstall(update);
    await emit(UPDATE_READY_EVENT, { version });
  } catch (e) {
    console.error("启动更新检查失败:", e);
  }
}
