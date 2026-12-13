import { forwardRef, useCallback, useEffect, useImperativeHandle, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { authorizeExternalMedia, getResourceFileThumbnail, openResourceFile, readStashTextPreview, type ResourceTextPreview } from "../../domain/mediaAssets";
import { getResourceFileName } from "../../domain/fileName";
import { isTextPreviewableFile } from "../../domain/mediaKind";
import { resolveResourceMediaUrl } from "../../domain/mediaUrl";
import { captureVideoPosterFrame, loadSavedVideoPosterDataUrl } from "../../domain/videoPoster";
import { findMatchPositions } from "../../utils/findReplace";
import { Icons } from "../../components/Icons";
import { ResourceMediaPlayer } from "../../components/ResourceMedia";
import { classifyStashPaths } from "./stashFiles";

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

export interface StashEditorHandle {
  focus: () => void;
  /** 外部图片文件路径入编辑器（拖拽/粘贴文件入口）：占位标记 → 缩略图
   *  预览，保存时按 sourcePath 原路径直读。返回是否成功——失败已回滚
   *  并触发 onImageError。 */
  insertImagePaths: (paths: string[]) => Promise<boolean>;
  /** 外部视频路径入编辑器：即插 [Video #N] 标记（无需异步解析）。 */
  insertVideoPaths: (paths: string[]) => void;
  /** 外部文件路径入编辑器：即插 [File #N] 标记（无需异步解析）。 */
  insertFilePaths: (paths: string[]) => void;
  /** 可见文本中 query 的匹配总数（图片标记截断文本，匹配不跨标记）。 */
  countMatches: (query: string, caseSensitive: boolean) => number;
  /** 选中第 index（0 基）个匹配并滚入可视区；返回是否命中。 */
  selectMatch: (query: string, index: number, caseSensitive: boolean) => boolean;
  /** 替换第 index 个匹配并同步内容/历史；返回是否命中。 */
  replaceMatch: (
    query: string,
    replacement: string,
    index: number,
    caseSensitive: boolean,
  ) => boolean;
  /** 替换全部匹配；返回替换数量。 */
  replaceAllMatches: (query: string, replacement: string, caseSensitive: boolean) => number;
}

interface Props {
  initialContent: string;
  initialImages: StashImage[];
  initialVideos: StashVideo[];
  initialFiles: StashFile[];
  placeholder: string;
  previewAlt: string;
  closePreviewLabel: string;
  filePreviewLabels: StashFilePreviewLabels;
  onChange: (
    content: string,
    images: StashImage[],
    videos: StashVideo[],
    files: StashFile[],
  ) => void;
  onImageError: () => void;
}

interface EditorSnapshot {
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

const CARET_ANCHOR = "\u200B";
const IMAGE_PLACEHOLDER = "\uFFFC";
const HISTORY_LIMIT = 100;

// 标记胶囊 DOM：<button><span.thumb 缩略位><span.label 编号></button>。
// 序列化契约不受影响——getEditorContent 在克隆上把整标记 textContent 重写
// 回 token（缩略图只活在活 DOM）；syncEditor 重编号只改 label span。

const createMarkerThumbImg = (dataUrl: string) => {
  const img = document.createElement("img");
  img.src = dataUrl;
  img.alt = "";
  img.draggable = false;
  return img;
};

// 无真实缩略时（图片 pending、文件类）缩略位空置，CSS mask 图标占位。

const createImageMarker = (image: StashImage, index: number) => {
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

const createFileMarker = (file: StashFile, index: number) => {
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

const createVideoMarker = (video: StashVideo, index: number, thumbDataUrl?: string) => {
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

const createCaretAnchor = () => document.createTextNode(CARET_ANCHOR);

const getEditorContent = (editor: HTMLDivElement) => {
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

const removeMarker = (marker: HTMLElement) => {
  stripAdjacentCaretAnchor(marker.previousSibling, "end");
  stripAdjacentCaretAnchor(marker.nextSibling, "start");
  marker.remove();
};

// 图片、视频与文件三类标记共用同一套光标锚点/删除/选区机制。
const MARKER_SELECTOR = "[data-image-id],[data-video-id],[data-file-id]";

const removeOrphanCaretAnchors = (editor: HTMLDivElement) => {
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

const readImage = (file: File): Promise<string> => new Promise((resolve, reject) => {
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

const findEditorMatches = (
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

const selectRunRange = (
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
const applyRunSplice = (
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

const placeCaretAtEnd = (editor: HTMLDivElement) => {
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

const placeCaretInAnchor = (editor: HTMLDivElement, anchor: Text) => {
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

const cloneImages = (images: StashImage[]) => images.map((image) => ({ ...image }));

const cloneVideos = (videos: StashVideo[]) => videos.map((video) => ({ ...video }));

const cloneFiles = (files: StashFile[]) => files.map((file) => ({ ...file }));

const imagesEqual = (left: StashImage[], right: StashImage[]) => (
  left.length === right.length
  && left.every((image, index) => (
    image.id === right[index].id
    && image.dataUrl === right[index].dataUrl
    && image.pending === right[index].pending
    && image.sourcePath === right[index].sourcePath
  ))
);

const filesEqual = (left: StashFile[], right: StashFile[]) => (
  left.length === right.length
  && left.every((file, index) => (
    file.id === right[index].id
    && file.name === right[index].name
    && file.sourcePath === right[index].sourcePath
  ))
);

const videosEqual = (left: StashVideo[], right: StashVideo[]) => (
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

const captureEditorSelection = (editor: HTMLDivElement): EditorSelectionSnapshot | null => {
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

const restoreEditorSelection = (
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

const createSnapshot = (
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

const findAdjacentMarker = (range: Range, key: "Backspace" | "Delete") => {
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

const StashEditor = forwardRef<StashEditorHandle, Props>(function StashEditor({
  initialContent,
  initialImages,
  initialVideos,
  initialFiles,
  placeholder,
  previewAlt,
  closePreviewLabel,
  filePreviewLabels,
  onChange,
  onImageError,
}, ref) {
  const editorRef = useRef<HTMLDivElement>(null);
  const previewRef = useRef<HTMLDivElement>(null);
  const initialContentRef = useRef(initialContent);
  const initialImagesRef = useRef(initialImages);
  const initialVideosRef = useRef(initialVideos);
  const initialFilesRef = useRef(initialFiles);
  const imagesRef = useRef(initialImages);
  const videosRef = useRef(initialVideos);
  const filesRef = useRef(initialFiles);
  const onChangeRef = useRef(onChange);
  const historyRef = useRef<EditorSnapshot[]>([]);
  const historyIndexRef = useRef(-1);
  const suppressHistoryRef = useRef(false);
  const inputBatchRef = useRef(false);
  const inputBatchTimerRef = useRef<number | null>(null);
  const previewSelectionRef = useRef<EditorSelectionSnapshot | null>(null);
  const [previewImage, setPreviewImage] = useState<StashImage | null>(null);
  const [previewVideo, setPreviewVideo] = useState<StashVideo | null>(null);
  const [previewFile, setPreviewFile] = useState<StashFile | null>(null);
  const [filePreviewText, setFilePreviewText] = useState<ResourceTextPreview | null>(null);
  const [filePreviewFailed, setFilePreviewFailed] = useState(false);

  // 视频标记缩略账本：videoId → 画面帧 dataURL（抽帧实现在 domain/videoPoster，
  // 与卡片海报共享落盘缓存）。同源文件并发抽帧按路径合并；dataURL 按标记
  // id 记账，syncEditor/undo 重建标记时回填。抽帧失败保持 mask 图标占位。
  const videoThumbsRef = useRef(new Map<string, string>());
  const videoThumbInflightRef = useRef(new Map<string, Promise<string | null>>());

  const applyVideoThumb = useCallback((videoId: string, dataUrl: string) => {
    editorRef.current
      ?.querySelector<HTMLElement>(`[data-video-id="${CSS.escape(videoId)}"] .clipboard-create-marker-thumb`)
      ?.replaceChildren(createMarkerThumbImg(dataUrl));
  }, []);

  const ensureVideoThumb = useCallback((video: StashVideo) => {
    const cached = videoThumbsRef.current.get(video.id);
    if (cached) {
      applyVideoThumb(video.id, cached);
      return;
    }
    let inflight = videoThumbInflightRef.current.get(video.sourcePath);
    if (!inflight) {
      inflight = (async () => {
        const saved = await loadSavedVideoPosterDataUrl(video.sourcePath);
        if (saved) return saved;
        // 未保存的原路径已在 insertVideoPaths 登记媒体服务授权（画布拖入
        // 同管道），抽帧取流与灯箱播放同门槛。
        const src = await resolveResourceMediaUrl(video.sourcePath);
        return captureVideoPosterFrame(video.sourcePath, src);
      })();
      videoThumbInflightRef.current.set(video.sourcePath, inflight);
      // 落定即出 map：失败的抽帧（解码不了/jsdom 等无解码器环境）允许
      // 下次重试，不在途表里永久占位。
      void inflight.catch(() => {}).finally(() => {
        if (videoThumbInflightRef.current.get(video.sourcePath) === inflight) {
          videoThumbInflightRef.current.delete(video.sourcePath);
        }
      });
    }
    void inflight.then((dataUrl) => {
      if (!dataUrl) return;
      videoThumbsRef.current.set(video.id, dataUrl);
      applyVideoThumb(video.id, dataUrl);
    }).catch(() => {});
  }, [applyVideoThumb]);

  useEffect(() => {
    onChangeRef.current = onChange;
  }, [onChange]);

  useEffect(() => () => {
    if (inputBatchTimerRef.current !== null) {
      window.clearTimeout(inputBatchTimerRef.current);
    }
  }, []);

  // 占位正文还原：图片（\uFFFC 或字面 [Image #N]）、视频（字面
  // [Video #N]）与文件（字面 [File #N]）三类 token 可任意交错，按「先
  // 出现者先消费」重建标记；缺 token 的标记容错追加到末尾（与既有图片
  // 行为一致）。
  const renderPersistedContent = useCallback((
    content: string,
    images: StashImage[],
    videos: StashVideo[],
    files: StashFile[],
  ) => {
    const editor = editorRef.current;
    if (!editor) return;
    imagesRef.current = cloneImages(images);
    videosRef.current = cloneVideos(videos);
    filesRef.current = cloneFiles(files);
    editor.replaceChildren();

    const usesObjectPlaceholders = content.includes(IMAGE_PLACEHOLDER);
    const imageToken = (index: number) => usesObjectPlaceholders
      ? IMAGE_PLACEHOLDER
      : `[Image #${index + 1}]`;
    const videoToken = (index: number) => `[Video #${index + 1}]`;
    const fileToken = (index: number) => `[File #${index + 1}]`;
    let remaining = content;
    let imageIndex = 0;
    let videoIndex = 0;
    let fileIndex = 0;
    for (;;) {
      const imageAt = imageIndex < imagesRef.current.length
        ? remaining.indexOf(imageToken(imageIndex))
        : -1;
      const videoAt = videoIndex < videosRef.current.length
        ? remaining.indexOf(videoToken(videoIndex))
        : -1;
      const fileAt = fileIndex < filesRef.current.length
        ? remaining.indexOf(fileToken(fileIndex))
        : -1;
      if (imageAt === -1 && videoAt === -1 && fileAt === -1) break;
      const takeImage = imageAt !== -1 && (videoAt === -1 || imageAt <= videoAt)
        && (fileAt === -1 || imageAt <= fileAt);
      const takeVideo = !takeImage && videoAt !== -1
        && (fileAt === -1 || videoAt <= fileAt);
      if (takeImage) {
        editor.append(document.createTextNode(remaining.slice(0, imageAt)));
        editor.append(createCaretAnchor());
        editor.append(createImageMarker(imagesRef.current[imageIndex], imageIndex));
        editor.append(createCaretAnchor());
        remaining = remaining.slice(imageAt + imageToken(imageIndex).length);
        imageIndex += 1;
      } else if (takeVideo) {
        editor.append(document.createTextNode(remaining.slice(0, videoAt)));
        editor.append(createCaretAnchor());
        editor.append(createVideoMarker(
          videosRef.current[videoIndex],
          videoIndex,
          videoThumbsRef.current.get(videosRef.current[videoIndex].id) ?? undefined,
        ));
        editor.append(createCaretAnchor());
        remaining = remaining.slice(videoAt + videoToken(videoIndex).length);
        videoIndex += 1;
      } else {
        editor.append(document.createTextNode(remaining.slice(0, fileAt)));
        editor.append(createCaretAnchor());
        editor.append(createFileMarker(filesRef.current[fileIndex], fileIndex));
        editor.append(createCaretAnchor());
        remaining = remaining.slice(fileAt + fileToken(fileIndex).length);
        fileIndex += 1;
      }
    }
    editor.append(document.createTextNode(remaining));
    imagesRef.current.forEach((image, index) => {
      if (index >= imageIndex) {
        editor.append(createCaretAnchor());
        editor.append(createImageMarker(image, index));
        editor.append(createCaretAnchor());
      }
    });
    videosRef.current.forEach((video, index) => {
      if (index >= videoIndex) {
        editor.append(createCaretAnchor());
        editor.append(createVideoMarker(video, index, videoThumbsRef.current.get(video.id) ?? undefined));
        editor.append(createCaretAnchor());
      }
    });
    // 编辑回填：已有视频标记逐个补画面帧缩略（账本命中即贴，未命中抽帧）。
    videosRef.current.forEach((video) => ensureVideoThumb(video));
    filesRef.current.forEach((file, index) => {
      if (index >= fileIndex) {
        editor.append(createCaretAnchor());
        editor.append(createFileMarker(file, index));
        editor.append(createCaretAnchor());
      }
    });
  }, [ensureVideoThumb]);

  const restoreSnapshot = useCallback((snapshot: EditorSnapshot) => {
    const editor = editorRef.current;
    if (!editor) return;
    imagesRef.current = cloneImages(snapshot.images);
    videosRef.current = cloneVideos(snapshot.videos);
    filesRef.current = cloneFiles(snapshot.files);
    editor.innerHTML = snapshot.html;
    // 快照 html 是拍快照时刻的 DOM 克隆——早于缩略到位的历史快照缺缩略，
    // 账本命中即回填（未抽到的继续抽）。
    videosRef.current.forEach((video) => ensureVideoThumb(video));
    editor.focus();
    if (!restoreEditorSelection(editor, snapshot.selection)) placeCaretAtEnd(editor);
  }, [ensureVideoThumb]);

  const pushHistorySnapshot = useCallback((
    content: string,
    images: StashImage[],
    videos: StashVideo[],
    files: StashFile[],
  ) => {
    if (suppressHistoryRef.current) return;
    const editor = editorRef.current;
    if (!editor) return;
    const nextSnapshot = createSnapshot(editor, content, images, videos, files);
    const currentSnapshot = historyRef.current[historyIndexRef.current];
    if (
      currentSnapshot
      && currentSnapshot.content === nextSnapshot.content
      && imagesEqual(currentSnapshot.images, nextSnapshot.images)
      && videosEqual(currentSnapshot.videos, nextSnapshot.videos)
      && filesEqual(currentSnapshot.files, nextSnapshot.files)
    ) {
      historyRef.current[historyIndexRef.current] = nextSnapshot;
      return;
    }
    historyRef.current = historyRef.current.slice(0, historyIndexRef.current + 1);
    historyRef.current.push(nextSnapshot);
    if (historyRef.current.length > HISTORY_LIMIT) historyRef.current.shift();
    historyIndexRef.current = historyRef.current.length - 1;
  }, []);

  const syncEditor = useCallback((recordHistory = true) => {
    const editor = editorRef.current;
    if (!editor) return;
    const imageMap = new Map(imagesRef.current.map((image) => [image.id, image]));
    const videoMap = new Map(videosRef.current.map((video) => [video.id, video]));
    const fileMap = new Map(filesRef.current.map((file) => [file.id, file]));
    let imageIndex = 0;
    let videoIndex = 0;
    let fileIndex = 0;
    const orderedImages: StashImage[] = [];
    const orderedVideos: StashVideo[] = [];
    const orderedFiles: StashFile[] = [];
    const renumber = (marker: HTMLElement, token: string) => {
      // 重编号只改 label span（缩略图元素不重建）；label 缺失退回整标记
      // textContent（防御旧 DOM/异常态）。
      const label = marker.querySelector<HTMLElement>(".clipboard-create-marker-label");
      if (label) {
        if (label.textContent !== token) label.textContent = token;
      } else if (marker.textContent !== token) {
        marker.textContent = token;
      }
    };
    editor.querySelectorAll<HTMLElement>(MARKER_SELECTOR).forEach((marker) => {
      if (marker.dataset.imageId !== undefined) {
        const image = imageMap.get(marker.dataset.imageId || "");
        if (!image) {
          removeMarker(marker);
          return;
        }
        imageIndex += 1;
        renumber(marker, `[Image #${imageIndex}]`);
        orderedImages.push(image);
      } else if (marker.dataset.videoId !== undefined) {
        const video = videoMap.get(marker.dataset.videoId || "");
        if (!video) {
          removeMarker(marker);
          return;
        }
        videoIndex += 1;
        renumber(marker, `[Video #${videoIndex}]`);
        orderedVideos.push(video);
      } else {
        const file = fileMap.get(marker.dataset.fileId || "");
        if (!file) {
          removeMarker(marker);
          return;
        }
        fileIndex += 1;
        renumber(marker, `[File #${fileIndex}]`);
        orderedFiles.push(file);
      }
    });
    imagesRef.current = orderedImages;
    videosRef.current = orderedVideos;
    filesRef.current = orderedFiles;
    const content = getEditorContent(editor);
    if (recordHistory) pushHistorySnapshot(content, orderedImages, orderedVideos, orderedFiles);
    onChangeRef.current(content, orderedImages, orderedVideos, orderedFiles);
  }, [pushHistorySnapshot]);

  const finishInputBatch = useCallback(() => {
    if (inputBatchTimerRef.current !== null) {
      window.clearTimeout(inputBatchTimerRef.current);
      inputBatchTimerRef.current = null;
    }
    if (!inputBatchRef.current) return;
    inputBatchRef.current = false;
    syncEditor();
  }, [syncEditor]);

  useEffect(() => {
    const editor = editorRef.current;
    if (!editor) return;
    const seededContent = initialContentRef.current;
    const seededImages = initialImagesRef.current;
    const seededVideos = initialVideosRef.current;
    const seededFiles = initialFilesRef.current;
    renderPersistedContent(seededContent, seededImages, seededVideos, seededFiles);
    placeCaretAtEnd(editor);
    const content = getEditorContent(editor);
    historyRef.current = [createSnapshot(editor, content, imagesRef.current, videosRef.current, filesRef.current)];
    historyIndexRef.current = 0;
    onChangeRef.current(
      content,
      cloneImages(imagesRef.current),
      cloneVideos(videosRef.current),
      cloneFiles(filesRef.current),
    );
  }, [renderPersistedContent]);

  const buildEditorMatches = useCallback((query: string, caseSensitive: boolean) => {
    const editor = editorRef.current;
    if (!editor) return [];
    return findEditorMatches(editor, query, caseSensitive);
  }, []);

  useEffect(() => {
    if (previewImage || previewVideo || previewFile) previewRef.current?.focus();
  }, [previewImage, previewVideo, previewFile]);

  // 文件灯箱的文本预览：文本类文件读后端截断预览（1 MB，UTF-8 边界收尾），
  // 非文本文件不取正文、走元信息卡。目标文件切换即重置，卸载竞态用
  // cancelled 收口。
  useEffect(() => {
    setFilePreviewText(null);
    setFilePreviewFailed(false);
    if (!previewFile || !isTextPreviewableFile(previewFile.sourcePath)) return;
    let cancelled = false;
    readStashTextPreview(previewFile.sourcePath)
      .then((preview) => {
        if (!cancelled) setFilePreviewText(preview);
      })
      .catch(() => {
        if (!cancelled) setFilePreviewFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [previewFile]);

  const closePreview = useCallback(() => {
    setPreviewImage(null);
    setPreviewVideo(null);
    setPreviewFile(null);
    const restoreFocus = () => {
      const editor = editorRef.current;
      if (!editor) return;
      editor.focus();
      if (!restoreEditorSelection(editor, previewSelectionRef.current)) placeCaretAtEnd(editor);
    };
    restoreFocus();
    requestAnimationFrame(restoreFocus);
  }, []);

  const insertNodes = useCallback((nodes: Node[], range?: Range) => {
    const editor = editorRef.current;
    if (!editor) return;
    const selection = window.getSelection();
    const insertionRange = range || (selection?.rangeCount ? selection.getRangeAt(0) : undefined);
    const targetRange = insertionRange instanceof Range ? insertionRange : document.createRange();
    if (!(insertionRange instanceof Range)) {
      targetRange.selectNodeContents(editor);
      targetRange.collapse(false);
    }
    targetRange.deleteContents();
    nodes.forEach((node) => {
      targetRange.insertNode(node);
      targetRange.setStartAfter(node);
      targetRange.collapse(true);
    });
    selection?.removeAllRanges();
    selection?.addRange(targetRange);
    syncEditor();
  }, [syncEditor]);

  const insertPendingImages = useCallback((count: number, range?: Range) => {
    const added = Array.from({ length: count }, (_, index) => ({
      id: `${Date.now()}-${index}-${Math.random().toString(36).slice(2)}`,
      dataUrl: "",
      pending: true,
    }));
    const nextImages = [...imagesRef.current, ...added];
    imagesRef.current = nextImages;
    const trailingAnchors: Text[] = [];
    const nodes = added.flatMap((image) => {
      const trailingAnchor = createCaretAnchor();
      trailingAnchors.push(trailingAnchor);
      return [
        createCaretAnchor(),
        createImageMarker(image, nextImages.indexOf(image)),
        trailingAnchor,
      ];
    });
    insertNodes(nodes, range);
    const editor = editorRef.current;
    const lastAnchor = trailingAnchors[trailingAnchors.length - 1];
    if (editor && lastAnchor) {
      placeCaretInAnchor(editor, lastAnchor);
      syncEditor();
    }
    return added;
  }, [insertNodes, syncEditor]);

  const resolvePendingImages = useCallback((
    pendingImages: StashImage[],
    dataUrls: string[],
    sourcePaths?: string[],
  ) => {
    const resolved = new Map(pendingImages.map((image, index) => [image.id, {
      dataUrl: dataUrls[index],
      sourcePath: sourcePaths?.[index],
    }]));
    imagesRef.current = imagesRef.current.map((image) => {
      const next = resolved.get(image.id);
      return next === undefined ? image : {
        ...image,
        dataUrl: next.dataUrl,
        sourcePath: next.sourcePath,
        pending: false,
      };
    });
    // 缩略位从 CSS 图标占位换成真实 dataUrl 缩略（胶囊形态）。dataUrl 必
    // 须取 resolved 的解析结果——pending 态的 image.dataUrl 恒为空串，用
    // 它做守卫替换永远不会执行（首版死代码缺陷：缩略图从不出现）。解析
    // 结果为空（后端读不出字节）时保留图标占位，不放裂图。
    const swapThumb = (container: ParentNode, imageId: string) => {
      const next = resolved.get(imageId);
      const dataUrl = next?.dataUrl ?? "";
      if (!dataUrl || dataUrl.endsWith("base64,")) return;
      container
        .querySelector<HTMLElement>(`[data-image-id="${CSS.escape(imageId)}"] .clipboard-create-marker-thumb`)
        ?.replaceChildren(createMarkerThumbImg(dataUrl));
    };
    pendingImages.forEach((image) => {
      const marker = editorRef.current
        ?.querySelector<HTMLElement>(`[data-image-id="${CSS.escape(image.id)}"]`);
      marker?.removeAttribute("data-pending");
      swapThumb(editorRef.current ?? document, image.id);
    });
    syncEditor(false);
    historyRef.current = historyRef.current.map((snapshot) => {
      const nextImages = snapshot.images.map((image) => {
        const next = resolved.get(image.id);
        return next === undefined ? image : {
          ...image,
          dataUrl: next.dataUrl,
          sourcePath: next.sourcePath,
          pending: false,
        };
      });
      if (imagesEqual(snapshot.images, nextImages)) return snapshot;
      const container = document.createElement("div");
      container.innerHTML = snapshot.html;
      pendingImages.forEach((image) => {
        const marker = container
          .querySelector<HTMLElement>(`[data-image-id="${CSS.escape(image.id)}"]`);
        marker?.removeAttribute("data-pending");
        swapThumb(container, image.id);
      });
      return { ...snapshot, images: nextImages, html: container.innerHTML };
    });
  }, [syncEditor]);

  const removePendingImages = useCallback((pendingImages: StashImage[]) => {
    const ids = new Set(pendingImages.map((image) => image.id));
    imagesRef.current = imagesRef.current.filter((image) => !ids.has(image.id));
    pendingImages.forEach((image) => {
      const marker = editorRef.current
        ?.querySelector<HTMLElement>(`[data-image-id="${CSS.escape(image.id)}"]`);
      if (marker) removeMarker(marker);
    });
    syncEditor();
    const editor = editorRef.current;
    if (editor) {
      historyRef.current = [createSnapshot(editor, getEditorContent(editor), imagesRef.current, videosRef.current, filesRef.current)];
      historyIndexRef.current = 0;
    }
  }, [syncEditor]);

  // 位图摄取共用体：粘贴位图（dataURL 直读）与外部图片文件（缩略图预览
  // + sourcePath 保存原路径，后端 read_image_source 直读绝对路径）都走
  // 「pending 占位 → 解析 → 失败回滚」三段。返回是否成功——失败已回滚
  // 待位但不弹错，由调用方决定后续（可回退别的通道）与是否提示。
  const ingestImageFiles = useCallback(async (
    imageCount: number,
    resolve: () => Promise<string[]>,
    sourcePaths?: string[],
    savedRange?: Range,
  ): Promise<boolean> => {
    const pendingImages = insertPendingImages(Math.max(imageCount, 1), savedRange);
    try {
      resolvePendingImages(pendingImages, await resolve(), sourcePaths);
      return true;
    } catch (error) {
      removePendingImages(pendingImages);
      console.error("Failed to read pasted image:", error);
      return false;
    }
  }, [insertPendingImages, removePendingImages, resolvePendingImages]);

  // 外部图片路径入编辑器（拖拽/粘贴文件入口）：pending 占位 → 缩略图
  // 出预览（get_image_base64 只读应用托管目录，外部路径走资源缩略图），
  // sourcePath 携带原路径供保存直读。savedRange 供粘贴异步等待后按
  // 粘贴前光标落位（拖拽入口不传，取当前选区）。
  const insertImagePaths = useCallback(async (paths: string[], savedRange?: Range) => {
    if (paths.length === 0) return false;
    const ok = await ingestImageFiles(paths.length, async () => (
      Promise.all(paths.map(async (path) => {
        const base64 = await getResourceFileThumbnail(path, 512);
        // 缩略图命令恒回 JPEG（2026-12-05 传输编码，透明合成白底）。
        return `data:image/jpeg;base64,${base64}`;
      }))
    ), paths, savedRange);
    if (!ok) onImageError();
    return ok;
  }, [ingestImageFiles, onImageError]);

  // 外部视频路径入编辑器：即插 [Video #N] 标记（路径即刻可得，无 pending
  // 解析）；tooltip 用文件名，点击标记可播放预览，保存按 sourcePath 引用。
  // 未保存的原路径多半在管理目录外且没有记录在案，媒体服务白名单会拒绝
  // ——插标记的同时登记授权（画布拖入同管道），真机点击预览才可达（浏览
  // 器 mock 经 vite 直出资产无此门槛）。登记先于用户点击发生，与灯箱里
  // 视频元素取流无竞态；fire-and-forget，失败由播放器失败态承接。
  const insertVideoPaths = useCallback((paths: string[], savedRange?: Range) => {
    if (paths.length === 0) return;
    paths.forEach((path) => { void authorizeExternalMedia(path).catch(() => {}); });
    const added = paths.map((path) => ({
      id: `${Date.now()}-${Math.random().toString(36).slice(2)}`,
      name: getResourceFileName(path),
      sourcePath: path,
    }));
    videosRef.current = [...videosRef.current, ...added];
    const nodes = added.flatMap((video) => [
      createCaretAnchor(),
      createVideoMarker(video, videosRef.current.indexOf(video)),
      createCaretAnchor(),
    ]);
    insertNodes(nodes, savedRange);
    // 画面帧缩略异步补齐（先查海报缓存再现场抽帧，落盘后全应用共享）。
    added.forEach((video) => ensureVideoThumb(video));
  }, [ensureVideoThumb, insertNodes]);

  // 外部文件路径入编辑器：即插 [File #N] 标记（路径即刻可得，无 pending
  // 解析）；tooltip 用文件名，保存按 sourcePath 引用。
  const insertFilePaths = useCallback((paths: string[], savedRange?: Range) => {
    if (paths.length === 0) return;
    const added = paths.map((path) => ({
      id: `${Date.now()}-${Math.random().toString(36).slice(2)}`,
      name: getResourceFileName(path),
      sourcePath: path,
    }));
    filesRef.current = [...filesRef.current, ...added];
    const nodes = added.flatMap((file) => [
      createCaretAnchor(),
      createFileMarker(file, filesRef.current.indexOf(file)),
      createCaretAnchor(),
    ]);
    insertNodes(nodes, savedRange);
  }, [insertNodes]);

  const handlePaste = useCallback(async (event: React.ClipboardEvent<HTMLDivElement>) => {
    const clipboardItems = Array.from(event.clipboardData.items);
    const imageFiles = clipboardItems
      .filter((item) => item.type.startsWith("image/"))
      .flatMap((item) => item.getAsFile() ? [item.getAsFile()!] : []);
    // 文件条目：资源管理器复制文件时 Chromium 系 webview 以 kind="file"
    // （type="Files"）呈现，位图项已归上方 imageFiles 排除。
    const hasFileItems = clipboardItems.some(
      (item) => item.kind === "file" && !item.type.startsWith("image/"),
    );
    event.preventDefault();
    finishInputBatch();

    const selection = window.getSelection();
    const savedRange = selection?.rangeCount ? selection.getRangeAt(0).cloneRange() : undefined;
    const text = event.clipboardData.getData("text/plain");

    // 粘贴文件：读剪贴板文件路径（Windows CF_HDROP / Linux uri-list，与
    // 剪贴板监控采集同源）后走 classifyStashPaths 公共分流——可解码图片
    // 汇入图片占位流、视频扩展名走独立的 [Video #N] 标记流，其余插
    // [File #N] 标记，与拖拽入口完全同逻辑。读不到路径返回 false，由调用
    // 方退化（preventDefault 已先行，原生粘贴被抑制，光标位置以
    // savedRange 兜住）。hintNames = webview 事件能看到的粘贴文件名：真实
    // 后端忽略该参数，dev mock 按名回显路径（浏览器验证时粘贴什么就出
    // 什么，而非固定样例）。
    const insertClipboardPaths = async (): Promise<boolean> => {
      const hintNames = Array.from(event.clipboardData.files).map((file) => file.name);
      const paths = await invoke<string[]>("read_clipboard_file_paths", { hintNames }).catch(
        () => [] as string[],
      );
      if (paths.length === 0) return false;
      const { imagePaths, videoPaths, filePaths } = classifyStashPaths(paths);
      if (imagePaths.length > 0) await insertImagePaths(imagePaths, savedRange);
      if (videoPaths.length > 0) insertVideoPaths(videoPaths, savedRange);
      if (filePaths.length > 0) insertFilePaths(filePaths, savedRange);
      return imagePaths.length > 0 || videoPaths.length > 0 || filePaths.length > 0;
    };

    if (imageFiles.length > 0) {
      // 位图直读失败（0 字节合成文件读出 "data:"——webview 对资源管理器
      // 复制的图片文件的已知怪癖）不弹错：回退文件路径通道，磁盘上有原
      // 件，缩略图管线直读文件拿真缩略。两路全空才提示读不出图。
      const resolved = await ingestImageFiles(
        imageFiles.length,
        () => Promise.all(imageFiles.map(readImage)),
        undefined,
        savedRange,
      );
      if (resolved) return;
      if (await insertClipboardPaths()) return;
      onImageError();
      return;
    }
    if (hasFileItems) {
      // 文件优先于文本（剪贴板监控采集同口径：复制文件不放文本，个别来
      // 源可能两者都给）。路径读不到退化插文本，保持原生粘贴语义。
      if (await insertClipboardPaths()) return;
      if (text) insertNodes([document.createTextNode(text)], savedRange);
      return;
    }
    if (text) {
      insertNodes([document.createTextNode(text)], savedRange);
      return;
    }
    // clipboardData 全空兜底（WebKitGTK 截图/文件不显于事件）：先试文件
    // 路径（补 Linux 文件粘贴），再落图像 base64 兜底。
    if (await insertClipboardPaths()) return;
    const resolved = await ingestImageFiles(0, async () => {
      const base64 = await invoke<string>("read_clipboard_image_base64");
      return [`data:image/png;base64,${base64}`];
    }, undefined, savedRange);
    if (!resolved) onImageError();
  }, [finishInputBatch, ingestImageFiles, insertFilePaths, insertImagePaths, insertNodes, insertVideoPaths, onImageError]);

  useImperativeHandle(ref, () => ({
    focus: () => {
      if (editorRef.current) placeCaretAtEnd(editorRef.current);
    },
    insertImagePaths,
    insertVideoPaths,
    insertFilePaths,
    countMatches: (query: string, caseSensitive: boolean) =>
      buildEditorMatches(query, caseSensitive).length,
    selectMatch: (query: string, index: number, caseSensitive: boolean) => {
      const editor = editorRef.current;
      if (!editor) return false;
      const matches = findEditorMatches(editor, query, caseSensitive);
      const match = matches[index];
      if (!match) return false;
      selectRunRange(editor, match.run, match.start, match.end);
      return true;
    },
    replaceMatch: (
      query: string,
      replacement: string,
      index: number,
      caseSensitive: boolean,
    ) => {
      const matches = buildEditorMatches(query, caseSensitive);
      const match = matches[index];
      if (!match) return false;
      applyRunSplice(match.run, match.start, match.end, replacement);
      syncEditor();
      return true;
    },
    replaceAllMatches: (query: string, replacement: string, caseSensitive: boolean) => {
      const matches = buildEditorMatches(query, caseSensitive);
      for (let index = matches.length - 1; index >= 0; index -= 1) {
        const match = matches[index];
        applyRunSplice(match.run, match.start, match.end, replacement);
      }
      if (matches.length > 0) syncEditor();
      return matches.length;
    },
  }), [buildEditorMatches, insertFilePaths, insertImagePaths, insertVideoPaths, syncEditor]);

  // 图片与文件标记都可点开灯箱：按下即快照编辑器选区，关闭灯箱后光标
  // 回到原位。图片缺位图（pending）仍保持文本选区行为，文件标记恒可预览。
  const handleMouseDown = useCallback((event: React.MouseEvent<HTMLDivElement>) => {
    finishInputBatch();
    const marker = (event.target as HTMLElement).closest<HTMLElement>(MARKER_SELECTOR);
    if (!marker) return;
    if (marker.dataset.imageId !== undefined) {
      const image = imagesRef.current.find((item) => item.id === marker.dataset.imageId);
      if (!image?.dataUrl) return;
    }
    if (marker.dataset.videoId !== undefined) {
      const video = videosRef.current.find((item) => item.id === marker.dataset.videoId);
      if (!video?.sourcePath) return;
    }
    const editor = editorRef.current;
    previewSelectionRef.current = editor ? captureEditorSelection(editor) : null;
  }, [finishInputBatch]);

  const handleClick = useCallback((event: React.MouseEvent<HTMLDivElement>) => {
    const marker = (event.target as HTMLElement).closest<HTMLElement>(MARKER_SELECTOR);
    if (!marker) return;
    finishInputBatch();
    const editor = editorRef.current;
    if (event.detail === 0) {
      previewSelectionRef.current = editor ? captureEditorSelection(editor) : null;
    }
    if (marker.dataset.fileId !== undefined) {
      const file = filesRef.current.find((item) => item.id === marker.dataset.fileId);
      if (!file) return;
      setPreviewImage(null);
      setPreviewVideo(null);
      setPreviewFile(file);
      return;
    }
    if (marker.dataset.videoId !== undefined) {
      const video = videosRef.current.find((item) => item.id === marker.dataset.videoId);
      if (!video) return;
      setPreviewImage(null);
      setPreviewFile(null);
      setPreviewVideo(video);
      return;
    }
    const image = imagesRef.current.find((item) => item.id === marker.dataset.imageId);
    if (!image?.dataUrl) return;
    setPreviewFile(null);
    setPreviewVideo(null);
    setPreviewImage(image);
  }, [finishInputBatch]);

  const handleKeyDown = useCallback((event: React.KeyboardEvent<HTMLDivElement>) => {
    if (event.nativeEvent.isComposing) return;
    const isUndo = (event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === "z";
    const isRedo = ((event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === "z")
      || ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "y");
    if (isUndo || isRedo) {
      event.preventDefault();
      finishInputBatch();
      const nextIndex = isUndo ? historyIndexRef.current - 1 : historyIndexRef.current + 1;
      const snapshot = historyRef.current[nextIndex];
      if (!snapshot) return;
      suppressHistoryRef.current = true;
      historyIndexRef.current = nextIndex;
      restoreSnapshot(snapshot);
      onChangeRef.current(snapshot.content, cloneImages(snapshot.images), cloneVideos(snapshot.videos), cloneFiles(snapshot.files));
      suppressHistoryRef.current = false;
      return;
    }
    if (event.key !== "Backspace" && event.key !== "Delete") return;
    const selection = window.getSelection();
    if (!selection?.rangeCount) return;
    const range = selection.getRangeAt(0);
    const editor = editorRef.current;
    if (!range.collapsed && editor) {
      const containsMarker = Array.from(editor.querySelectorAll<HTMLElement>(MARKER_SELECTOR))
        .some((item) => range.intersectsNode(item));
      if (!containsMarker) return;
      event.preventDefault();
      finishInputBatch();
      range.deleteContents();
      range.collapse(true);
      removeOrphanCaretAnchors(editor);
      if (range.startContainer.isConnected) {
        selection.removeAllRanges();
        selection.addRange(range);
      } else {
        placeCaretAtEnd(editor);
      }
      syncEditor();
      return;
    }
    const marker = findAdjacentMarker(range, event.key);
    const parent = marker?.parentNode;
    if (!marker || !parent || !editor?.contains(marker)) return;

    event.preventDefault();
    finishInputBatch();
    const caretRange = document.createRange();
    caretRange.setStartBefore(marker);
    caretRange.collapse(true);
    removeMarker(marker);
    selection.removeAllRanges();
    selection.addRange(caretRange);
    syncEditor();
  }, [finishInputBatch, restoreSnapshot, syncEditor]);

  const handleBeforeInput = useCallback(() => {
    if (inputBatchRef.current || suppressHistoryRef.current) return;
    const editor = editorRef.current;
    if (!editor) return;
    pushHistorySnapshot(getEditorContent(editor), imagesRef.current, videosRef.current, filesRef.current);
    inputBatchRef.current = true;
  }, [pushHistorySnapshot]);

  const handleInput = useCallback(() => {
    const editor = editorRef.current;
    if (editor) removeOrphanCaretAnchors(editor);
    syncEditor(false);
    if (inputBatchTimerRef.current !== null) {
      window.clearTimeout(inputBatchTimerRef.current);
    }
    inputBatchTimerRef.current = window.setTimeout(finishInputBatch, 350);
  }, [finishInputBatch, syncEditor]);

  return (
    <>
      <div
        ref={editorRef}
        className="clipboard-create-editor"
        contentEditable
        role="textbox"
        aria-multiline="true"
        data-placeholder={placeholder}
        suppressContentEditableWarning
        onBeforeInput={handleBeforeInput}
        onInput={handleInput}
        onPaste={handlePaste}
        onMouseDown={handleMouseDown}
        onClick={handleClick}
        onKeyDown={handleKeyDown}
      />
      {previewImage ? (
        <div
          ref={previewRef}
          className="image-lightbox"
          role="dialog"
          aria-modal="true"
          aria-label={previewAlt}
          tabIndex={-1}
          onClick={closePreview}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.stopPropagation();
              closePreview();
            }
          }}
        >
          <button
            type="button"
            className="image-lightbox-close"
            onClick={(event) => {
              event.stopPropagation();
              closePreview();
            }}
            aria-label={closePreviewLabel}
          >
            ×
          </button>
          <img
            className="clipboard-create-preview-img"
            src={previewImage.dataUrl}
            alt={previewAlt}
            onClick={(event) => event.stopPropagation()}
          />
        </div>
      ) : previewVideo ? (
        <div
          ref={previewRef}
          className="image-lightbox"
          role="dialog"
          aria-modal="true"
          aria-label={previewVideo.name}
          tabIndex={-1}
          onClick={closePreview}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.stopPropagation();
              closePreview();
            }
          }}
        >
          <button
            type="button"
            className="image-lightbox-close"
            onClick={(event) => {
              event.stopPropagation();
              closePreview();
            }}
            aria-label={closePreviewLabel}
          >
            ×
          </button>
          <div
            className="clipboard-create-video-preview"
            onClick={(event) => event.stopPropagation()}
          >
            <div className="clipboard-create-video-preview-name">{previewVideo.name}</div>
            <ResourceMediaPlayer
              kind="video"
              path={previewVideo.sourcePath}
            />
          </div>
        </div>
      ) : previewFile ? (
        <div
          ref={previewRef}
          className="image-lightbox"
          role="dialog"
          aria-modal="true"
          aria-label={filePreviewLabels.alt}
          tabIndex={-1}
          onClick={closePreview}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.stopPropagation();
              closePreview();
            }
          }}
        >
          <button
            type="button"
            className="image-lightbox-close"
            onClick={(event) => {
              event.stopPropagation();
              closePreview();
            }}
            aria-label={closePreviewLabel}
          >
            ×
          </button>
          {isTextPreviewableFile(previewFile.sourcePath) ? (
            <div
              className="clipboard-create-file-preview"
              onClick={(event) => event.stopPropagation()}
            >
              <div className="clipboard-create-file-preview-head">
                <span className="clipboard-create-file-preview-name">{previewFile.name}</span>
                {filePreviewText?.truncated && (
                  <span className="clipboard-create-file-preview-truncated">
                    {filePreviewLabels.truncated}
                  </span>
                )}
              </div>
              {filePreviewFailed ? (
                <div className="clipboard-create-file-preview-error" role="alert">
                  {filePreviewLabels.readError}
                </div>
              ) : filePreviewText === null ? (
                <div className="clipboard-create-file-preview-loading">
                  {filePreviewLabels.loading}
                </div>
              ) : (
                <pre className="clipboard-create-file-preview-text">{filePreviewText.content}</pre>
              )}
            </div>
          ) : (
            <div
              className="clipboard-create-file-preview is-meta"
              onClick={(event) => event.stopPropagation()}
            >
              <span className="clipboard-create-file-preview-icon" aria-hidden="true">
                {Icons.file}
              </span>
              <span className="clipboard-create-file-preview-name">{previewFile.name}</span>
              <span className="clipboard-create-file-preview-path" title={previewFile.sourcePath}>
                {previewFile.sourcePath}
              </span>
              <button
                type="button"
                className="ui-btn"
                onClick={() => {
                  void openResourceFile(previewFile.sourcePath).catch((e) =>
                    console.error("系统应用打开失败:", e),
                  );
                }}
              >
                {filePreviewLabels.open}
              </button>
            </div>
          )}
        </div>
      ) : null}
    </>
  );
});

export default StashEditor;
