// 领域层：媒体资产访问（缩略图/系统播放器/文本预览）的唯一出口。
// UI 层禁止直接 invoke 这些命令（eslint 规则见 eslint.config.js §5.1）。
import { invoke } from "@tauri-apps/api/core";

export { getStoragePath } from "./mediaUrl";

/** 资源库文本文件的预览读取结果：truncated=true 表示 content 只是文件
 * 前缀（后端按 1 MB 截断并在 UTF-8 字符边界收尾），完整内容以文件为
 * 事实源，调用方据此展示截断提示并禁用正文编辑。 */
export interface ResourceTextPreview {
  content: string;
  truncated: boolean;
}

/** 资源库文本文件的预览内容（按扩展名与文件头判定）。大文件截断返回，
 * 不因超限而失败。列表卡片与径向菜单用这个口径。 */
export function readResourceTextPreview(path: string): Promise<ResourceTextPreview> {
  return invoke<ResourceTextPreview>("read_resource_text_preview", { path });
}

/** 剪藏建档文件标记的文本预览：文件可落在磁盘任意位置（用户自选外部
 *  路径），后端直读绝对路径——与资源库预览同一套文本判定与 1 MB 截断
 *  口径，不做资源库根约束。 */
export function readStashTextPreview(path: string): Promise<ResourceTextPreview> {
  return invoke<ResourceTextPreview>("read_stash_text_preview", { path });
}

/** 资源详情页全文（64 MB 上限内整读不截断；超上限报错，调用方回退
 * 截断预览并引导用系统应用打开）。 */
export function readResourceTextDetail(path: string): Promise<ResourceTextPreview> {
  return invoke<ResourceTextPreview>("read_resource_text_detail", { path });
}

/** 快捷输入文件（quick-input-files/）的文本预览内容。 */
export function readQuickInputTextPreview(path: string): Promise<string> {
  return invoke<string>("read_quick_input_text_preview", { path });
}

/** 剪贴板文本文件记录的预览内容（按记录 id 读取）。 */
export function readClipboardTextPreviewById(id: string): Promise<string> {
  return invoke<string>("read_clipboard_text_preview", { id });
}

/** 文件承载的文本资源完整内容（粘贴与整组拼接用）。 */
export function readTextFileContent(path: string): Promise<string> {
  return invoke<string>("read_text_file_content", { path });
}

// 缩略图命令全局并发上限：解码已下放线程池，仍需限流——大库首次滚动时
// 同时发起几十个解码会挤占 CPU，肉眼可见地拖慢滚动与切换。
const MAX_THUMBNAIL_CONCURRENCY = 3;
let runningThumbnailTasks = 0;
const thumbnailWaiters: (() => void)[] = [];

async function runThumbnailLimited<T>(task: () => Promise<T>): Promise<T> {
  if (runningThumbnailTasks >= MAX_THUMBNAIL_CONCURRENCY) {
    await new Promise<void>((resolve) => thumbnailWaiters.push(resolve));
  }
  runningThumbnailTasks += 1;
  try {
    return await task();
  } finally {
    runningThumbnailTasks -= 1;
    thumbnailWaiters.shift()?.();
  }
}

/** 图片记录/图像文件短语的缩略图（base64 JPEG；透明合成白底，2026-12-05 起传输编码统一）。 */
export function getImageThumbnail(path: string, maxSize: number): Promise<string> {
  return runThumbnailLimited(() =>
    invoke<string>("get_image_thumbnail", { path, maxSize }),
  );
}

/** 资源库文件（含视频抽帧前的位图）缩略图（base64 JPEG；透明合成白底）。 */
export function getResourceFileThumbnail(path: string, maxSize: number): Promise<string> {
  return runThumbnailLimited(() =>
    invoke<string>("get_resource_file_thumbnail", { path, maxSize }),
  );
}

/** 编辑器视频标记的播放预览授权：未保存的视频原路径（复制/拖入）既不在
 *  应用管理目录内、也没有记录在案（is_recorded_file_path 未命中），媒体
 *  服务白名单会拒绝——与画布加载节点拖入文件同管道登记授权（运行时清单
 *  即时生效 + 落库重启恢复）。调用方 fire-and-forget（失败不阻断预览，
 *  灯箱播放器有系统播放器兜底）；保存后路径落库即免授权（database 模式
 *  附件命中记录在案、resource 模式副本在管理目录内）。 */
export function authorizeExternalMedia(path: string): Promise<void> {
  return invoke("canvas_authorize_media", { path });
}

/** 用系统默认播放器打开媒体文件（应用内播放失败时的兜底）。 */
export function openResourceFile(path: string): Promise<void> {
  return invoke("open_resource_file", { path });
}

/** 在系统文件管理器中显示文件（打开所在目录并选中）。 */
export function revealResourceFile(path: string): Promise<void> {
  return invoke("reveal_resource_file", { path });
}

/** 已持久化的视频海报（base64 JPEG）；未生成返回空串，调用方回退现场抽帧。 */
export function loadResourceVideoPoster(path: string): Promise<string> {
  return invoke<string>("load_resource_video_poster", { path });
}

/** 持久化前端抽帧得到的视频海报，此后列表展示只加载这张图。 */
export function saveResourceVideoPoster(path: string, dataUrl: string): Promise<void> {
  return invoke("save_resource_video_poster", { path, dataUrl });
}
