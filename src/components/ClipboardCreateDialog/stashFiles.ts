// 「新建」窗口文件入口的路径分流：图片（后端 image crate 可解码集）走
// 编辑器图片占位流，其余一切文件插入 [File #N] 行内标记。纯函数，无
// React 依赖。
import { DECODABLE_IMAGE_EXTENSIONS, getResourceExtension } from "../../domain/mediaKind";

export interface StashPathSplit {
  imagePaths: string[];
  filePaths: string[];
}

/** 拖拽/文件选择得到的路径分流：滤空、批内去重，按扩展名把可解码图片
 *  分给编辑器图片流，其余（含 svg/heic/无扩展名）归文件标记流。 */
export function classifyStashPaths(paths: string[]): StashPathSplit {
  const imagePaths: string[] = [];
  const filePaths: string[] = [];
  const seen = new Set<string>();
  for (const rawPath of paths) {
    const path = rawPath.trim();
    if (!path || seen.has(path)) continue;
    seen.add(path);
    if (DECODABLE_IMAGE_EXTENSIONS.has(getResourceExtension(path))) {
      imagePaths.push(path);
    } else {
      filePaths.push(path);
    }
  }
  return { imagePaths, filePaths };
}
