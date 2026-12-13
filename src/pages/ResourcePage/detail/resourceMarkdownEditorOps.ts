// 详情页胶囊编辑器的纯函数层（DOM 构造/序列化/偏移映射/选区定位）：
// 与 React 解耦（react-refresh/only-export-components 要求组件文件只导出
// 组件），供 ResourceMarkdownEditor、查找替换选区与单元测试共用。
// 光标锚点为零宽空格（CARET_ANCHOR 常量，借鉴 StashEditor）：相邻胶囊
// 之间无法落 caret，插入零宽空格兜住；序列化时剥离。换行序列化：
// pre-wrap 下初始内容是纯文本节点（换行符原样），用户按 Enter 后浏览器
// 插入 <div>/<br>——序列化按块边界补换行（首个节点除外），两者往返一致。

import { parseResourceMarkdownSegments } from "../../../domain/preview";
import { getResourceFileThumbnail } from "../../../domain/mediaAssets";
import { fileMediaKindFromPath } from "../../../domain/mediaKind";
import { resolveResourceMediaUrl } from "../../../domain/mediaUrl";
import {
  captureVideoPosterFrame,
  loadSavedVideoPosterDataUrl,
} from "../../../domain/videoPoster";

const CARET_ANCHOR = "\u200B";

const CAPSULE_KIND_LABEL: Record<string, string> = {
  image: "Image",
  video: "Video",
  file: "File",
};

// 缩略图取数尺寸：与 MediaRefCapsule 同尺寸（256）——Rust resource-thumbs
// 缓存键不含尺寸，同尺寸命中同一份缓存。
const CAPSULE_THUMBNAIL_SIZE = 256;

interface CapsuleSpec {
  kind: string;
  token: string;
  path: string;
}

const appendThumbImg = (thumb: HTMLElement, src: string): void => {
  const img = document.createElement("img");
  img.src = src;
  img.alt = "";
  img.draggable = false;
  thumb.append(img);
};

/** 把 draft（markdown 原文）装配进编辑器容器：text 段为文本节点、媒体段
 *  为不可编辑胶囊（data-ref-token 携带原文 token 供序列化还原，ref-path/
 *  ref-kind/ref-version 供缩略注水）。重复调用前先清空。 */
export function buildMarkdownEditorContent(
  el: HTMLElement,
  draft: string,
  markdownPath?: string,
  mediaVersion?: string | null,
): void {
  el.textContent = "";
  const segments = parseResourceMarkdownSegments(draft, markdownPath);
  const counters: Record<string, number> = { image: 0, video: 0, file: 0 };
  const appendCapsule = (spec: CapsuleSpec) => {
    const button = document.createElement("button");
    button.type = "button";
    button.contentEditable = "false";
    button.className = `media-ref-capsule is-${spec.kind} media-ref-editor-capsule`;
    button.dataset.refToken = spec.token;
    button.dataset.refPath = spec.path;
    button.dataset.refKind = spec.kind;
    button.dataset.refVersion = mediaVersion ?? "";
    const thumb = document.createElement("span");
    thumb.className = "media-ref-capsule-thumb";
    const label = document.createElement("span");
    label.className = "media-ref-capsule-label";
    counters[spec.kind] = (counters[spec.kind] ?? 0) + 1;
    label.textContent = `[${CAPSULE_KIND_LABEL[spec.kind] ?? "File"} #${counters[spec.kind]}]`;
    button.append(thumb, label);
    el.append(button);
  };
  if (segments.length === 0) {
    el.append(document.createTextNode(draft));
    return;
  }
  // lastWasCapsule 初始为 true：首段若是胶囊，循环内先补前置锚点（caret
  // 需要能落在首胶囊之前的文本位上），不会与独立前锚重复。
  let lastWasCapsule = true;
  for (const segment of segments) {
    if (segment.kind === "text") {
      el.append(document.createTextNode(segment.text));
      lastWasCapsule = false;
      continue;
    }
    if (lastWasCapsule) el.append(document.createTextNode(CARET_ANCHOR));
    const token = draft.slice(segment.start, segment.end);
    appendCapsule({ kind: segment.kind, token, path: segment.path });
    lastWasCapsule = true;
  }
  if (lastWasCapsule) el.append(document.createTextNode(CARET_ANCHOR));
}

/** 编辑态胶囊缩略注水（与 MediaRefCapsule 同数据源）：图片/图片类文件走
 *  资源缩略图（256，Rust 缓存共享），视频走封面帧缓存（未生成则现场抽帧
 *  并落盘）。dataset.thumbState 防重复触发；取不到退 mask 图标占位。 */
export function hydrateEditorCapsuleThumbnails(el: HTMLElement): void {
  el.querySelectorAll<HTMLElement>("button.media-ref-capsule").forEach((button) => {
    if (button.dataset.thumbState) return;
    const path = button.dataset.refPath ?? "";
    const kind = button.dataset.refKind ?? "";
    const version = button.dataset.refVersion || undefined;
    const thumb = button.querySelector<HTMLElement>(".media-ref-capsule-thumb");
    button.dataset.thumbState = "loading";
    if (!path || !thumb) {
      button.dataset.thumbState = "skipped";
      return;
    }
    if (kind === "image" || (kind === "file" && fileMediaKindFromPath(path) === "image")) {
      getResourceFileThumbnail(path, CAPSULE_THUMBNAIL_SIZE)
        .then((base64) => {
          // 缩略图命令恒回 JPEG（2026-12-05 传输编码，透明合成白底）。
  if (base64) appendThumbImg(thumb, `data:image/jpeg;base64,${base64}`);
        })
        .catch(() => {})
        .finally(() => {
          button.dataset.thumbState = "done";
        });
      return;
    }
    if (kind === "video") {
      void (async () => {
        try {
          const saved = await loadSavedVideoPosterDataUrl(path);
          let dataUrl = saved;
          if (!dataUrl) {
            const src = await resolveResourceMediaUrl(path, version);
            dataUrl = await captureVideoPosterFrame(path, src);
          }
          if (dataUrl) appendThumbImg(thumb, dataUrl);
        } catch {
          // 地址解析失败/解码失败：保持 mask 图标占位
        }
        button.dataset.thumbState = "done";
      })();
      return;
    }
    button.dataset.thumbState = "done";
  });
}

interface EditorWalk {
  /** 序列化正文（= 保存草稿）。 */
  text: string;
  /** 草稿偏移 → 文本节点位置（胶囊 token 区间为 null——DOM 里没有对应
   *  文本，查找选区命中 token 内部时向前吸附）。 */
  map: Array<{ node: Text; offset: number } | null>;
}

/** 遍历编辑器 DOM 产出序列化正文 + 草稿偏移映射。序列化规则：文本节点
 *  原样（剥 \u200B 锚点）；胶囊 → data-ref-token 原文；BR → \n；DIV/P
 *  块边界补 \n（最前除外）；其余行内元素递归。 */
export function walkMarkdownEditor(el: HTMLElement): EditorWalk {
  let text = "";
  const map: EditorWalk["map"] = [];
  let firstNode = true;
  const walkChildren = (parent: Node): void => {
    parent.childNodes.forEach((node) => {
      if (node.nodeType === Node.TEXT_NODE) {
        const raw = node.textContent ?? "";
        for (let index = 0; index < raw.length; index += 1) {
          const char = raw[index];
          if (char === CARET_ANCHOR) continue;
          map.push({ node: node as Text, offset: index });
          text += char;
        }
        firstNode = false;
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE) return;
      const element = node as HTMLElement;
      if (element.dataset?.refToken !== undefined) {
        const token = element.dataset.refToken;
        for (let index = 0; index < token.length; index += 1) map.push(null);
        text += token;
        firstNode = false;
        return;
      }
      if (element.tagName === "BR") {
        map.push(null);
        text += "\n";
        firstNode = false;
        return;
      }
      if (element.tagName === "DIV" || element.tagName === "P") {
        if (!firstNode) {
          map.push(null);
          text += "\n";
        }
        walkChildren(element);
        return;
      }
      // 其余行内元素（IME 组合/粘贴包裹等）：递归不计块边界。
      walkChildren(element);
    });
  };
  walkChildren(el);
  return { text, map };
}

export function serializeMarkdownEditor(el: HTMLElement): string {
  return walkMarkdownEditor(el).text;
}

/** 把草稿偏移区间换成 DOM 选区并聚焦（查找定位）：命中胶囊 token 区间
 *  时向前吸附到最近的可选文本位。返回是否成功选中。 */
export function selectDraftRange(
  el: HTMLElement,
  draft: string,
  start: number,
  end: number,
): boolean {
  void draft;
  const { map } = walkMarkdownEditor(el);
  const resolve = (position: number): { node: Text; offset: number } | null => {
    const clamped = Math.min(Math.max(position, 0), map.length);
    for (let index = clamped; index < map.length; index += 1) {
      if (map[index]) return map[index];
    }
    for (let index = clamped - 1; index >= 0; index -= 1) {
      if (map[index]) return map[index];
    }
    return null;
  };
  const from = resolve(start);
  const to = resolve(end);
  if (!from || !to) return false;
  const range = document.createRange();
  range.setStart(from.node, from.offset);
  range.setEnd(to.node, to.offset);
  const selection = window.getSelection();
  if (!selection) return false;
  selection.removeAllRanges();
  selection.addRange(range);
  from.node.parentElement?.scrollIntoView({ block: "center" });
  return true;
}
