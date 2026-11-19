// 应用元数据常量：关于页展示与外链跳转的单一来源。此前前端无任何
// 应用级常量（repo/官网只散落在根配置），关于页落地时一并收拢。
// 版本取 package.json——release.mjs 统一四处版本号时它就是权威源，
// 且浏览器 mock 与桌面端同源可用，无需走 getVersion() invoke。

import { invoke } from "@tauri-apps/api/core";
import { version } from "../../package.json";

/** 当前应用版本（与 tauri.conf.json / Cargo.toml 由发布脚本同步） */
export const APP_VERSION: string = version;

/** 应用显示名（品牌名 + 拉丁名） */
export const APP_DISPLAY_NAME = "MoFang";

/** 官方网站 */
export const SITE_URL = "https://mofang.sheengo.ai";

/** GitHub 仓库主页 */
export const REPO_URL = "https://github.com/sheengoa/mofang";

/** 仓库内更新日志（CHANGELOG） */
export const CHANGELOG_URL = `${REPO_URL}/blob/main/CHANGELOG.md`;

/** 打开外部链接：走 Rust 命令唤起系统浏览器（http/https 白名单在后端校验） */
export function openExternalUrl(url: string): Promise<void> {
  return invoke("open_external_url", { url });
}
