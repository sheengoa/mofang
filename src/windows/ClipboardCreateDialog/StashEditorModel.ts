// 新建内容编辑器的纯机制（自 StashEditor 拆出）：附件标记胶囊的构建与
// 序列化、光标锚点维护、选区快照/恢复、撤销历史快照、可见文本运行段上
// 的查找与替换。全部是无 React 的 DOM 操作——组件层（StashEditor.tsx）
// 只消费这些机制装配交互；类型再出口也在这里（StashEditor 对外保持原
// import 路径）。
import { findMatchPositions } from "../../utils/findReplace";

export interface StashImage {
  id: string;
  dataUrl: string;
  pending?: boolean;
  sourcePath?: string;
}

/** 文件附件（行内 [File #N] 标记）：无位图预览、无 pending 态——路径即
 * 刻可得；name 用于 tooltip 与灯箱标题，保存只取 sourcePath。 */
export interface StashFile {
  id: string;
  name: string;
  sourcePath: string;
}

/** 视频附件（行内 [Video #N] 标记）：与文件同构（路径即刻可得、无
 * pending），但独立成类——标记视觉区分（胶片图标）且点击弹可播放的
 * 视频预览灯箱；name 用于 tooltip，保存只取 sourcePath。 */
export interface StashVideo {
  id: string;
  name: string;
  sourcePath: string;
}

/** 文件标记灯箱文案包：组件保持 i18n 无关，由外层（index.tsx）统一供给，
 * 与 previewAlt/closePreviewLabel 同一供给模式。 */
export interface StashFilePreviewLabels {
  /** 灯箱 dialog 的 aria-label */
  alt: string;
  /** 非文本文件的「用系统应用打开」按钮 */
  open: string;
  /** 文本预览截断提示 */
  truncated: string;
  /** 文本预览读取失败 */
  readError: string;
  /** 文本预览加载中 */
  loading: string;
}

export interface EditorSnapshot {
  content: string;
  images: StashImage[];
  videos: StashVideo[];
  files: StashFile[];
  html: string;
  selection: EditorSelectionSnapshot | null;
}

interface EditorSelectionSnapshot {
  startPath: number[];
  startOffset: number;
  endPath: number[];
  endOffset: number;
}

export const CARET_ANCHOR = "\u200B";
export const IMAGE_PLACEHOLDER = "\uFFFC";
export const HISTORY_LIMIT = 100;

// 标记胶囊 DOM：<button><span.thumb 缩略位><span.label 编号></button>。
// 序列化契约不受影响——getEditorContent 在克隆上把整标记 textContent 重写
// 回 token（缩略图只活在活 DOM）；syncEditor 重编号只改 label span。

export const createMarkerThumbImg = (dataUrl: string) => {
  const img = document.createElement("img");
  img.src = dataUrl;
  img.alt = "";
  img.draggable = false;
  return img;
};

// 无真实缩略时（图片 pending、文件类）缩略位空置，CSS mask 图标占位。

export const createImageMarker = (image: StashImage, index: number) => {
  const marker = document.createElement("button");
  marker.type = "button";
  marker.className = "clipboard-create-image-marker";
  marker.contentEditable = "false";
  marker.dataset.imageId = image.id;
  if (image.pending) marker.dataset.pending = "true";
  const thumb = document.createElement("span");
  thumb.className = "clipboard-create-marker-thumb";
  if (!image.pending && image.dataUrl) thumb.append(createMarkerThumbImg(image.dataUrl));
  const label = document.createElement("span");
  label.className = "clipboard-create-marker-label";
  label.textContent = `[Image #${index + 1}]`;
  marker.append(thumb, label);
  return marker;
};

export const createFileMarker = (file: StashFile, index: number) => {
  const marker = document.createElement("button");
  marker.type = "button";
  marker.className = "clipboard-create-file-marker";
  marker.contentEditable = "false";
  marker.dataset.fileId = file.id;
  marker.title = file.name;
  const thumb = document.createElement("span");
  thumb.className = "clipboard-create-marker-thumb";
  const label = document.createElement("span");
  label.className = "clipboard-create-marker-label";
  label.textContent = `[File #${index + 1}]`;
  marker.append(thumb, label);
  return marker;
};

export const createVideoMarker = (video: StashVideo, index: number, thumbDataUrl?: string) => {
  const marker = document.createElement("button");
  marker.type = "button";
  marker.className = "clipboard-create-video-marker";
  marker.contentEditable = "false";
  marker.dataset.videoId = video.id;
  marker.title = video.name;
  const thumb = document.createElement("span");
  thumb.className = "clipboard-create-marker-thumb";
  // 画面帧缩略（与图片标记同族）：抽帧命中后传入 dataUrl，未命中保持
  // CSS mask 胶片图标（syncEditor 重建标记时由调用方从缩略账本回填）。
  if (thumbDataUrl) thumb.append(createMarkerThumbImg(thumbDataUrl));
  const label = document.createElement("span");
  label.className = "clipboard-create-marker-label";
  label.textContent = `[Video #${index + 1}]`;
  marker.append(thumb, label);
  return marker;
};

export const createCaretAnchor = () => document.createTextNode(CARET_ANCHOR);

export const getEditorContent = (editor: HTMLDivElement) => {
  const clone = editor.cloneNode(true) as HTMLDivElement;
  clone.querySelectorAll<HTMLElement>("[data-image-id]").forEach((marker, index) => {
    marker.textContent = `[Image #${index + 1}]`;
  });
  clone.querySelectorAll<HTMLElement>("[data-video-id]").forEach((marker, index) => {
    marker.textContent = `[Video #${index + 1}]`;
  });
  clone.querySelectorAll<HTMLElement>("[data-file-id]").forEach((marker, index) => {
    marker.textContent = `[File #${index + 1}]`;
  });
  clone.contentEditable = "false";
  clone.setAttribute("aria-hidden", "true");
  clone.style.position = "fixed";
  clone.style.left = "-100000px";
  clone.style.top = "0";
  clone.style.width = `${editor.clientWidth}px`;
  clone.style.height = "auto";
  clone.style.opacity = "0";
  clone.style.pointerEvents = "none";
  document.body.append(clone);
  const content = clone.innerText.replaceAll(CARET_ANCHOR, "");
  clone.remove();
  return content;
};

const stripAdjacentCaretAnchor = (node: ChildNode | null, edge: "start" | "end") => {
  if (!(node instanceof Text)) return;
  const hasAnchor = edge === "start"
    ? node.data.startsWith(CARET_ANCHOR)
    : node.data.endsWith(CARET_ANCHOR);
  if (!hasAnchor) return;
  const offset = edge === "start" ? 0 : node.length - CARET_ANCHOR.length;
  node.deleteData(offset, CARET_ANCHOR.length);
  if (node.length === 0) node.remove();
};

export const removeMarker = (marker: HTMLElement) => {
  stripAdjacentCaretAnchor(marker.previousSibling, "end");
  stripAdjacentCaretAnchor(marker.nextSibling, "start");
  marker.remove();
};

// 图片、视频与文件三类标记共用同一套光标锚点/删除/选区机制。
export const MARKER_SELECTOR = "[data-image-id],[data-video-id],[data-file-id]";

export const removeOrphanCaretAnchors = (editor: HTMLDivElement) => {
  const walker = document.createTreeWalker(editor, NodeFilter.SHOW_TEXT);
  const textNodes: Text[] = [];
  let current = walker.nextNode();
  while (current) {
    if (current instanceof Text) textNodes.push(current);
    current = walker.nextNode();
  }
  textNodes.forEach((node) => {
    if (!node.data.includes(CARET_ANCHOR)) return;
    const followsMarker = node.previousSibling instanceof HTMLElement
      && node.previousSibling.matches(MARKER_SELECTOR);
    const precedesMarker = node.nextSibling instanceof HTMLElement
      && node.nextSibling.matches(MARKER_SELECTOR);
    const text = node.data.replaceAll(CARET_ANCHOR, "");
    const normalized = `${followsMarker ? CARET_ANCHOR : ""}${text}${precedesMarker ? CARET_ANCHOR : ""}`;
    if (node.data !== normalized) {
      for (let index = node.length - CARET_ANCHOR.length; index >= 0; index -= 1) {
        if (node.data.startsWith(CARET_ANCHOR, index)) {
          node.deleteData(index, CARET_ANCHOR.length);
        }
      }
      if (followsMarker) node.insertData(0, CARET_ANCHOR);
      if (precedesMarker) node.insertData(node.length, CARET_ANCHOR);
    }
    if (node.length === 0) node.remove();
  });

  editor.querySelectorAll<HTMLElement>(MARKER_SELECTOR).forEach((marker) => {
    const previous = marker.previousSibling;
    if (!(previous instanceof Text) || !previous.data.endsWith(CARET_ANCHOR)) {
      marker.before(createCaretAnchor());
    }
    const next = marker.nextSibling;
    if (!(next instanceof Text) || !next.data.startsWith(CARET_ANCHOR)) {
      marker.after(createCaretAnchor());
    }
  });
};

export const readImage = (file: File): Promise<string> => new Promise((resolve, reject) => {
  const reader = new FileReader();
  reader.onload = () => {
    const result = String(reader.result);
    // 空文件读出 "data:"（或空 base64 段）：剪贴板文件项的字节不可用时
    // （webview 对资源管理器复制的文件可能合成 0 字节 File）视为失败——
    // 调用方回退文件路径读取（磁盘上有原件），不放裂图进缩略位。
    if (!result || result === "data:" || result.endsWith("base64,")) {
      reject(new Error("clipboard image has no bytes"));
      return;
    }
    resolve(result);
  };
  reader.onerror = () => reject(reader.error);
  reader.readAsDataURL(file);
});

// 编辑器可见文本运行段：相邻文本节点合并为一段，图片/文件标记按钮截断
// 文本（标记内的说明文本经 FILTER_REJECT 整棵跳过，不属于可搜索正文）。
// 查找匹配不跨运行段——与渲染语义一致：附件标记天然打断连续文本。
interface EditorTextRun {
  text: string;
  parts: Array<{ node: Text; start: number }>;
}

const collectEditorTextRuns = (editor: HTMLDivElement): EditorTextRun[] => {
  const walker = document.createTreeWalker(editor, NodeFilter.SHOW_TEXT, {
    acceptNode(node) {
      let parent: Node | null = node.parentNode;
      while (parent && parent !== editor) {
        if (parent instanceof HTMLElement && parent.matches(MARKER_SELECTOR)) {
          return NodeFilter.FILTER_REJECT;
        }
        parent = parent.parentNode;
      }
      return NodeFilter.FILTER_ACCEPT;
    },
  });
  const runs: EditorTextRun[] = [];
  let current = walker.nextNode();
  while (current) {
    const textNode = current as Text;
    current = walker.nextNode();
    if (textNode.length === 0) continue;
    const lastRun = runs[runs.length - 1];
    const lastPart = lastRun?.parts[lastRun.parts.length - 1];
    if (lastPart && lastPart.node.nextSibling === textNode) {
      lastRun.parts.push({ node: textNode, start: lastRun.text.length });
      lastRun.text += textNode.data;
    } else {
      runs.push({ text: textNode.data, parts: [{ node: textNode, start: 0 }] });
    }
  }
  return runs;
};

export const findEditorMatches = (
  editor: HTMLDivElement,
  query: string,
  caseSensitive: boolean,
): Array<{ run: EditorTextRun; start: number; end: number }> => {
  const matches: Array<{ run: EditorTextRun; start: number; end: number }> = [];
  if (query === "") return matches;
  for (const run of collectEditorTextRuns(editor)) {
    for (const position of findMatchPositions(run.text, query, caseSensitive)) {
      matches.push({ run, start: position, end: position + query.length });
    }
  }
  return matches;
};

export const selectRunRange = (
  editor: HTMLDivElement,
  run: EditorTextRun,
  start: number,
  end: number,
): boolean => {
  const selection = window.getSelection();
  if (!selection) return false;
  const range = document.createRange();
  let startPlaced = false;
  for (const part of run.parts) {
    const partEnd = part.start + part.node.length;
    if (!startPlaced && start < partEnd) {
      range.setStart(part.node, start - part.start);
      startPlaced = true;
    }
    if (startPlaced && end <= partEnd) {
      range.setEnd(part.node, end - part.start);
      selection.removeAllRanges();
      selection.addRange(range);
      // 编辑器自身是滚动容器：匹配在视口外时按实时位置推进 scrollTop
      //（scrollIntoView 只会滚动编辑器的祖先，滚不到编辑器内部）。
      const rangeRect = range.getBoundingClientRect();
      const editorRect = editor.getBoundingClientRect();
      const margin = 40;
      if (rangeRect.top < editorRect.top + margin) {
        editor.scrollTop += rangeRect.top - editorRect.top - margin;
      } else if (rangeRect.bottom > editorRect.bottom - margin) {
        editor.scrollTop += rangeRect.bottom - editorRect.bottom + margin;
      }
      return true;
    }
  }
  return false;
};

// 倒序拼接替换：后段先删、首段写入替换文本，避免前段插入位移影响后段。
export const applyRunSplice = (
  run: EditorTextRun,
  start: number,
  end: number,
  replacement: string,
): void => {
  let replaced = false;
  for (let index = run.parts.length - 1; index >= 0; index -= 1) {
    const part = run.parts[index];
    const partEnd = part.start + part.node.length;
    if (partEnd <= start || part.start >= end) continue;
    const localStart = Math.max(0, start - part.start);
    const localEnd = Math.min(part.node.length, end - part.start);
    if (replaced) {
      part.node.deleteData(localStart, localEnd - localStart);
    } else {
      part.node.replaceData(localStart, localEnd - localStart, replacement);
      replaced = true;
    }
  }
};

export const placeCaretAtEnd = (editor: HTMLDivElement) => {
  const applySelection = () => {
    const selection = window.getSelection();
    if (!selection) return;
    const range = document.createRange();    const walker = document.createTreeWalker(editor, NodeFilter.SHOW_TEXT);
    let lastTextNode: Text | null = null;
    let current = walker.nextNode();
    while (current) {
      if (current instanceof Text && current.length > 0) lastTextNode = current;
      current = walker.nextNode();
    }
    if (lastTextNode) {
      range.setStart(lastTextNode, lastTextNode.length);
    } else {
      range.selectNodeContents(editor);
      range.collapse(false);
    }
    range.collapse(true);
    selection.removeAllRanges();
    selection.addRange(range);
  };
  editor.focus();
  applySelection();
  requestAnimationFrame(applySelection);
};

export const placeCaretInAnchor = (editor: HTMLDivElement, anchor: Text) => {
  const applySelection = () => {
    if (!anchor.isConnected) return;
    const selection = window.getSelection();
    if (!selection) return;
    const range = document.createRange();
    range.setStart(anchor, anchor.length);
    range.collapse(true);
    selection.removeAllRanges();
    selection.addRange(range);
  };
  editor.focus();
  applySelection();
  requestAnimationFrame(applySelection);
};

export const cloneImages = (images: StashImage[]) => images.map((image) => ({ ...image }));

export const cloneVideos = (videos: StashVideo[]) => videos.map((video) => ({ ...video }));

export const cloneFiles = (files: StashFile[]) => files.map((file) => ({ ...file }));

export const imagesEqual = (left: StashImage[], right: StashImage[]) => (
  left.length === right.length
  && left.every((image, index) => (
    image.id === right[index].id
    && image.dataUrl === right[index].dataUrl
    && image.pending === right[index].pending
    && image.sourcePath === right[index].sourcePath
  ))
);

export const filesEqual = (left: StashFile[], right: StashFile[]) => (
  left.length === right.length
  && left.every((file, index) => (
    file.id === right[index].id
    && file.name === right[index].name
    && file.sourcePath === right[index].sourcePath
  ))
);

export const videosEqual = (left: StashVideo[], right: StashVideo[]) => (
  left.length === right.length
  && left.every((video, index) => (
    video.id === right[index].id
    && video.name === right[index].name
    && video.sourcePath === right[index].sourcePath
  ))
);

const getNodePath = (editor: HTMLDivElement, node: Node) => {
  const path: number[] = [];
  let current: Node | null = node;
  while (current && current !== editor) {
    const parent: ParentNode | null = current.parentNode;
    if (!parent) return null;
    path.unshift(Array.prototype.indexOf.call(parent.childNodes, current) as number);
    current = parent as Node;
  }
  return current === editor ? path : null;
};

const getNodeAtPath = (editor: HTMLDivElement, path: number[]) => {
  let current: Node = editor;
  for (const index of path) {
    const child = current.childNodes[index];
    if (!child) return null;
    current = child;
  }
  return current;
};

export const captureEditorSelection = (editor: HTMLDivElement): EditorSelectionSnapshot | null => {
  const selection = window.getSelection();
  if (!selection?.rangeCount) return null;
  const range = selection.getRangeAt(0);
  const startPath = getNodePath(editor, range.startContainer);
  const endPath = getNodePath(editor, range.endContainer);
  if (!startPath || !endPath) return null;
  return {
    startPath,
    startOffset: range.startOffset,
    endPath,
    endOffset: range.endOffset,
  };
};

export const restoreEditorSelection = (
  editor: HTMLDivElement,
  snapshot: EditorSelectionSnapshot | null,
) => {
  if (!snapshot) return false;
  const startNode = getNodeAtPath(editor, snapshot.startPath);
  const endNode = getNodeAtPath(editor, snapshot.endPath);
  if (!startNode || !endNode) return false;
  const startLimit = startNode instanceof Text ? startNode.length : startNode.childNodes.length;
  const endLimit = endNode instanceof Text ? endNode.length : endNode.childNodes.length;
  if (snapshot.startOffset > startLimit || snapshot.endOffset > endLimit) return false;
  const selection = window.getSelection();
  if (!selection) return false;
  const range = document.createRange();
  range.setStart(startNode, snapshot.startOffset);
  range.setEnd(endNode, snapshot.endOffset);
  selection.removeAllRanges();
  selection.addRange(range);
  return true;
};

export const createSnapshot = (
  editor: HTMLDivElement,
  content: string,
  images: StashImage[],
  videos: StashVideo[],
  files: StashFile[],
): EditorSnapshot => ({
  content,
  images: cloneImages(images),
  videos: cloneVideos(videos),
  files: cloneFiles(files),
  html: editor.innerHTML,
  selection: captureEditorSelection(editor),
});

export const findAdjacentMarker = (range: Range, key: "Backspace" | "Delete") => {
  if (!range.collapsed) return null;
  const container = range.startContainer;
  const moveSibling = (node: ChildNode | null) => (key === "Backspace" ? node?.previousSibling : node?.nextSibling) || null;
  let candidate: ChildNode | null;

  if (container instanceof Text) {
    const anchorOnlySide = key === "Backspace"
      ? container.data.slice(0, range.startOffset).replaceAll(CARET_ANCHOR, "").length === 0
      : container.data.slice(range.startOffset).replaceAll(CARET_ANCHOR, "").length === 0;
    if (!anchorOnlySide) return null;
    candidate = moveSibling(container);
  } else {
    candidate = key === "Backspace"
      ? container.childNodes[range.startOffset - 1] || null
      : container.childNodes[range.startOffset] || null;
  }

  while (
    candidate instanceof Text
    && candidate.data.replaceAll(CARET_ANCHOR, "").length === 0
  ) {
    candidate = moveSibling(candidate);
  }
  return candidate instanceof HTMLElement && candidate.matches(MARKER_SELECTOR)
    ? candidate
    : null;
};
