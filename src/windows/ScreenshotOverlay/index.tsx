// 截图遮罩窗（index.html?screenshot=1）：冻结帧全屏铺底 + 框选 +
// 动作条（入库/复制/贴图/识图取字/翻译）+ 标注工具（矩形/椭圆/箭头/画笔，
// 见 markupModel/markupRender/MarkupToolbar；标注画布与帧同分辨率，
// 动作前按选区合成 PNG dataUrl 随命令上送）。会话由 Rust 侧
// screenshot::trigger 发起，原始 RGBA 帧文件路径经 "screenshot-session"
// 事件推送；前端 fetch 字节后 putImageData 上 canvas（免 PNG 编解码，
// 快捷键到出画面的延迟大头在 Rust 侧已消除，这里再免掉 webview 解码
// 一步）；选区以图像像素坐标回传动作命令（换算见
// domain/screenshotGeometry）。会话收场（隐藏窗口）在 Rust 侧完成并推
// "screenshot-session-end"，前端趁隐藏期复位整个会话状态——复位若拖到
// 下次推流，唤起瞬间会闪现上一会话的选区残留。
import { useCallback, useEffect, useRef, useState, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import i18n from "../../i18n";
import { resolveResourceMediaUrl } from "../../domain/mediaUrl";
import {
  clampRect,
  cssToImagePoint,
  cssToImageRect,
  handleCursor,
  handlePoint,
  hitResizeHandle,
  moveRectClamped,
  normalizeRect,
  placeActionBar,
  rectContainsPoint,
  resizeRectByHandle,
  RESIZE_HANDLES,
  type Rect,
  type ResizeHandle,
} from "../../domain/screenshotGeometry";
import { Icons } from "../../components/Icons";
import {
  MARKUP_COLORS,
  MARKUP_WIDTHS,
  beginPenStroke,
  commitShapeStroke,
  extendPenStroke,
  hitStroke,
  shapeStrokeIsSubstantial,
  translateStroke,
  type MarkupTool,
  type MarkupWidth,
  type Stroke,
} from "./markupModel";
import { compositeSelectionPng, redrawMarkup } from "./markupRender";
import { MarkupToolbar } from "./MarkupToolbar";
import { TranslateResultLayer } from "./TranslateResultLayer";
import type { TranslatePayload } from "./translateRender";
import "../../styles/screenshot.css";

interface SessionPayload {
  path: string;
  width: number;
  height: number;
  /** false = portal 已带选区（Wayland），整帧即选区。 */
  selectable: boolean;
  /** 会话序号：首帧就绪回执原样带回，后端亮窗闸按序号匹配放行。 */
  seq: number;
  /** 光标初始位置（窗口逻辑坐标）：亮窗即出十字线，不必等首次移动。 */
  cursorX?: number;
  cursorY?: number;
}

/** 拉到手的原始帧字节（RGBA，w*h*4），待 canvas 挂载后一次性上屏。 */
interface FrameData {
  bytes: Uint8ClampedArray<ArrayBuffer>;
  width: number;
  height: number;
}

type ActionKey = "save" | "copy" | "pin" | "ocr" | "translate";

const DEFAULT_ACTION_SETTING: Record<string, ActionKey> = {
  save: "save",
  copy: "copy",
  pin: "pin",
};

/** 少于这个像素数的拖拽按误触处理（丢弃选区）。 */
const MIN_DRAG_CSS_PX = 6;
/** 调整手柄的命中半径（大于视觉尺寸，边角好抓）。 */
const HANDLE_HIT_CSS_PX = 10;

/** 拖拽语义：重新框选 / 整框移动 / 手柄缩放 / 画标注 / 拖动已画笔画。 */
type DragMode = "select" | "move" | "resize" | "draw" | "strokeMove";

export default function ScreenshotOverlay() {
  const { t } = useTranslation();
  const [session, setSession] = useState<SessionPayload | null>(null);
  const [frameData, setFrameData] = useState<FrameData | null>(null);
  const [frameLoaded, setFrameLoaded] = useState(false);
  // 拖拽中的临时选区 / 确认后的选区（CSS px，视口坐标）。
  const [dragRect, setDragRect] = useState<Rect | null>(null);
  const [selection, setSelection] = useState<Rect | null>(null);
  const [cursor, setCursor] = useState<{ x: number; y: number } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [ocrText, setOcrText] = useState<string | null>(null);
  const [ocrCopied, setOcrCopied] = useState(false);
  // 翻译结果（就地盖图层）。会话保持同 OCR；重选/移动缩放即作废。
  const [translateResult, setTranslateResult] = useState<TranslatePayload | null>(null);
  // 提示性信息（非错误的「未识别到文字 / 已是目标语言」）：中性灰条。
  const [notice, setNotice] = useState<string | null>(null);
  // 标注状态：笔画栈（图像像素坐标）+ 重做栈 + 拖拽中的预览笔；工具/
  // 颜色/粗细为工具条受控值。「框选」=默认工具（拖拽走重新框选分支），
  // 其余工具激活时拖拽画标注、不重选。
  const [activeTool, setActiveTool] = useState<MarkupTool>("select");
  const [color, setColor] = useState<string>(MARKUP_COLORS[0]);
  // 色盘弹层开合（MarkupToolbar 受控）。状态提上来：Esc 在这里裁决——
  // 弹层开着先收盘，不收场。
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [strokeWidth, setStrokeWidth] = useState<MarkupWidth>("fine");
  const [strokes, setStrokes] = useState<Stroke[]>([]);
  const [redoStack, setRedoStack] = useState<Stroke[]>([]);
  const [liveStroke, setLiveStroke] = useState<Stroke | null>(null);
  const markupCanvasRef = useRef<HTMLCanvasElement | null>(null);
  // 默认动作（Enter 触发）：设置 screenshot_default_action，缺省 save。
  // state 而非 ref：提示 chip 的文案随它渲染。
  const [defaultAction, setDefaultAction] = useState<ActionKey>("save");
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const dragRef = useRef<{
    startX: number;
    startY: number;
    drawing: boolean;
    mode: DragMode;
    /** resize 用：被拖手柄与拖拽前的框（锚边由此固定）。 */
    handle?: ResizeHandle;
    orig?: Rect;
    /** strokeMove 用：被拖笔画在栈中的下标与原笔画。 */
    strokeIndex?: number;
    origStroke?: Stroke;
  } | null>(null);
  // 悬停光标（手柄/框内移动/十字线），根容器 inline style。
  const [cursorStyle, setCursorStyle] = useState("crosshair");
  // 拖拽中的预览笔。ref 是唯一事实源（mouseup 提交读它），state 仅驱动
  // 重绘——React 状态闭包会落后最后一次 mousemove 一拍，浏览器事件合并
  // 下提交出「缺一角」的截断笔画（用户实测踩中）。
  const liveStrokeRef = useRef<Stroke | null>(null);
  // 动作进行中的同步闸（配合 busy state，见 runAction 注释）。
  const busyRef = useRef(false);
  // 会话序号：取消（toggle）后再触发时，上一会话的在途帧 fetch 可能晚于
  // 新会话 resolve——序号不符的迟到回包直接丢弃，不画、不报错。
  const sessionSeqRef = useRef(0);
  // 后端下发的会话序号：首帧就绪回执原样带回（亮窗闸按序号匹配放行）。
  const readySeqRef = useRef(0);

  // 语言只初始化一次（遮罩窗每次会话不重挂载）。
  useEffect(() => {
    invoke<string>("get_setting", { key: "language" })
      .then((language) => {
        if (language) i18n.changeLanguage(language);
      })
      .catch(() => {});
    invoke<string>("get_setting", { key: "screenshot_default_action" })
      .then((raw) => {
        setDefaultAction(DEFAULT_ACTION_SETTING[raw] ?? "save");
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    // 会话复位（新会话起步与收场共用）：回纯黑幕待命态（无 canvas、无
    // 选区、无动作条）。序号先递增，已结束/被取代会话的迟到帧回包按
    // 序号不符丢弃。
    const resetToIdle = () => {
      sessionSeqRef.current += 1;
      setSession(null);
      setFrameLoaded(false);
      setFrameData(null);
      setDragRect(null);
      setSelection(null);
      busyRef.current = false;
      setBusy(false);
      setError(null);
      setOcrText(null);
      setTranslateResult(null);
      setNotice(null);
      setCursor(null);
      dragRef.current = null;
      liveStrokeRef.current = null;
      setCursorStyle("crosshair");
      // 标注状态一并清空（含工具/颜色/粗细回默认、色盘弹层收起）。
      setStrokes([]);
      setRedoStack([]);
      setLiveStroke(null);
      setActiveTool("select");
      setColor(MARKUP_COLORS[0]);
      setStrokeWidth("fine");
      setPaletteOpen(false);
    };
    const unlistenSession: Promise<UnlistenFn> = listen<SessionPayload>("screenshot-session", (event) => {
      const payload = event.payload;
      resetToIdle();
      const seq = ++sessionSeqRef.current;
      readySeqRef.current = payload.seq ?? 0;
      setSession(payload);
      // 十字线初始位置：亮窗即落在光标处（微信式），不等首次移动。
      if (payload.cursorX != null && payload.cursorY != null) {
        setCursor({ x: payload.cursorX, y: payload.cursorY });
      }
      // 原始 RGBA 帧直取：fetch 字节数组后整体 putImageData，浏览器端
      // 零解码（媒体服务对清单外扩展名按 octet-stream 提供，带 ACAO:*）。
      resolveResourceMediaUrl(payload.path)
        .then((url) => fetch(url))
        .then((resp) => {
          if (!resp.ok) throw new Error(`帧加载失败（HTTP ${resp.status}）`);
          return resp.arrayBuffer();
        })
        .then((buffer) => {
          if (seq !== sessionSeqRef.current) return; // 旧会话迟到回包，丢弃
          const expected = payload.width * payload.height * 4;
          if (buffer.byteLength !== expected) {
            throw new Error(`帧数据不完整（${buffer.byteLength} ≠ ${expected} 字节）`);
          }
          setFrameData({
            bytes: new Uint8ClampedArray(buffer),
            width: payload.width,
            height: payload.height,
          });
        })
        .catch((e) => {
          if (seq !== sessionSeqRef.current) return; // 旧会话迟到错误，不呈现
          console.error("[screenshot] frame load failed:", e);
          setError(String(e));
        });
    });
    const unlistenEnd: Promise<UnlistenFn> = listen("screenshot-session-end", () => {
      // Rust 侧 hide_session 在窗口隐藏时发出：复位发生在隐藏期，下次
      // 唤起首帧绘制就是干净黑幕——若等新会话推流才复位，show 与事件
      // 到达之间的间隙会把上一会话的选区/动作条闪现出来。
      resetToIdle();
    });
    return () => {
      void unlistenSession.then((fn) => fn());
      void unlistenEnd.then((fn) => fn());
    };
  }, []);

  // 帧字节到手且 canvas 已挂载：一次性 putImageData 上屏并撤掉黑幕。
  // putImageData 不经过任何解码器，也不污染画布（测试可读回像素断言）。
  // 上屏完成后回执 screenshot_overlay_ready（带后端会话序号），后端才
  // 亮窗——微信式「画好才亮」，唤起期间屏幕上不会有黑幕空窗（ctx 缺失
  // 如 jsdom 只跳过像素上屏，不阻断回执）。
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !frameData) return;
    canvas.width = frameData.width;
    canvas.height = frameData.height;
    const ctx = canvas.getContext("2d");
    if (ctx) {
      ctx.putImageData(new ImageData(frameData.bytes, frameData.width, frameData.height), 0, 0);
    }
    setFrameLoaded(true);
    void invoke("screenshot_overlay_ready", { seq: readySeqRef.current }).catch(() => {});
  }, [frameData]);

  /** 当前会话的有效选区：普通会话取确认选区；portal 会话取整帧。 */
  const effectiveSelection = useCallback((): Rect | null => {
    if (!session) return null;
    if (!session.selectable) {
      return { x: 0, y: 0, width: viewportRef.current?.clientWidth ?? session.width, height: viewportRef.current?.clientHeight ?? session.height };
    }
    return selection;
  }, [session, selection]);

  const imageRect = useCallback((): { x: number; y: number; width: number; height: number } | null => {
    const rect = effectiveSelection();
    if (!session || !rect) return null;
    const viewport = viewportRef.current;
    return cssToImageRect(rect, session.width, session.height, viewport?.clientWidth ?? 0, viewport?.clientHeight ?? 0);
  }, [session, effectiveSelection]);

  const runAction = useCallback(
    (key: ActionKey) => {
      const rect = imageRect();
      // 双保险防重：busy 是异步 state（快速双击/Enter 长按在同帧内两次
      // 进入时闭包里还是 false），同步 ref 才是真实闸门。拖拽进行中
      // （笔画移动摘栈态）同样拒绝，合成拿到的笔画列表才完整。
      if (!rect || busyRef.current || dragRef.current) return;
      busyRef.current = true;
      setBusy(true);
      setError(null);
      setNotice(null);
      const proceed = (annotated?: string) => {
        // 有标注时附合成图（PNG dataUrl），后端解码走标注而非裁屏；
        // 无标注（或合成不可用）不带参，路径与历史完全一致。翻译另附
        // 目标语言（跟随界面语言，后端归一到通道代码体系）。
        const args = {
          x: rect.x,
          y: rect.y,
          width: rect.width,
          height: rect.height,
          ...(annotated ? { annotated } : {}),
          ...(key === "translate" ? { to: i18n.language.startsWith("zh") ? "zh-CN" : "en" } : {}),
        };
        const command = {
          save: () => invoke("screenshot_save_to_library", args),
          copy: () => invoke("screenshot_copy_clipboard", args),
          pin: () => invoke("screenshot_pin", args),
          ocr: () => invoke("screenshot_ocr", args),
          translate: () => invoke("screenshot_translate", args),
        }[key];
        command()
          .then((result) => {
            // save/copy/pin 成功后 Rust 侧已隐藏窗口（会话收场），组件随
            // 下一次会话重置；OCR 保持会话，展示文本面板并放行下一次动作；
            // 翻译同样保持会话，就地盖图（无文字/已是目标语言走提示条）。
            if (key === "ocr") {
              busyRef.current = false;
              setOcrText((result as { text?: string })?.text ?? "");
              setOcrCopied(false);
              setBusy(false);
            } else if (key === "translate") {
              busyRef.current = false;
              setBusy(false);
              const payload = result as TranslatePayload;
              // blocks 缺失按空收（异常回包不崩遮罩，落提示条）。
              const blocks = payload?.blocks ?? [];
              if (blocks.length === 0) {
                setNotice(t("screenshot.translateEmpty"));
              } else if (payload?.sameLang) {
                setNotice(t("screenshot.translateSameLang"));
              } else {
                setTranslateResult({ ...payload, blocks });
              }
            }
          })
          .catch((e) => {
            busyRef.current = false;
            setBusy(false);
            setError(String(e));
          });
      };
      // 有笔画先合成：帧画布 + 标注画布按选区裁剪 → PNG dataUrl（所见
      // 即所得，四动作同源）。合成不可用（画布缺失/编码失败）返回 null，
      // 退化为无标注裁屏。
      if (strokes.length === 0) {
        proceed();
        return;
      }
      void compositeSelectionPng(canvasRef.current, markupCanvasRef.current, rect).then((dataUrl) =>
        proceed(dataUrl ?? undefined),
      );
    },
    [imageRect, strokes, t],
  );

  const cancel = useCallback(() => {
    invoke("screenshot_cancel").catch(() => {});
  }, []);

  /** CSS 点 → 图像像素点（标注落点换算，帧/视口系数口径见 domain）。 */
  const toImagePoint = useCallback(
    (clientX: number, clientY: number) => {
      if (!session) return null;
      const viewport = viewportRef.current;
      return cssToImagePoint(clientX, clientY, session.width, session.height, viewport?.clientWidth ?? 0, viewport?.clientHeight ?? 0);
    },
    [session],
  );

  // 撤销/重做：栈顶搬移，重做栈在提交新笔时清空。拖拽进行中不搬（栈
  // 正被笔画移动摘出/插回，搬动会对不上位）。
  const undoStroke = useCallback(() => {
    if (dragRef.current || !strokes.length) return;
    setStrokes(strokes.slice(0, -1));
    setRedoStack([...redoStack, strokes[strokes.length - 1]]);
  }, [strokes, redoStack]);

  const redoStroke = useCallback(() => {
    if (dragRef.current || !redoStack.length) return;
    setStrokes([...strokes, redoStack[redoStack.length - 1]]);
    setRedoStack(redoStack.slice(0, -1));
  }, [strokes, redoStack]);

  // 标注画布重绘：尺寸对齐帧分辨率（CSS 铺满视口即与帧逐像素对位），
  // 清屏后重放全部笔画 + 拖拽中的预览笔。
  useEffect(() => {
    const canvas = markupCanvasRef.current;
    if (!canvas || !session) return;
    redrawMarkup(canvas, session.width, session.height, strokes, liveStroke);
  }, [session, strokes, liveStroke]);

  // 键盘：Esc 取消 / Enter 默认动作 / 数字 1-5 直达动作 / Ctrl+Z 撤销、
  // Ctrl+Shift+Z 重做。
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) redoStroke();
        else undoStroke();
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        // 色盘弹层开着：Esc 只收盘，会话不动（再按一次才是取消收场）。
        // 翻译盖图层同理——先收层再收场，两层语义一致。
        if (paletteOpen) {
          setPaletteOpen(false);
          return;
        }
        if (translateResult) {
          setTranslateResult(null);
          return;
        }
        cancel();
      } else if (e.key === "Enter") {
        e.preventDefault();
        const rect = effectiveSelection();
        if (rect && (session?.selectable === false || rect.width > 0)) {
          runAction(defaultAction);
        }
      } else if (e.key === "1") runAction("save");
      else if (e.key === "2") runAction("copy");
      else if (e.key === "3") runAction("pin");
      else if (e.key === "4") runAction("ocr");
      else if (e.key === "5") runAction("translate");
    };
    window.addEventListener("keydown", handler, true);
    return () => window.removeEventListener("keydown", handler, true);
  }, [cancel, runAction, effectiveSelection, session, defaultAction, undoStroke, redoStroke, paletteOpen, translateResult]);

  const onMouseDown = (e: ReactMouseEvent) => {
    if (!session || e.button !== 0) return;
    // 动作条 / OCR 面板 / 翻译盖图层工具条上的按下不是「重新框选」：
    // mousedown 冒泡到这里会把已确认的选区清空，随后的按钮 click 拿空
    // 选区直接 return——动作条按钮全部失效（实机抓过，正是「点了图标
    // 没反应」的元凶）。
    if ((e.target as Element).closest?.(".screenshot-action-bar, .screenshot-ocr-panel, .screenshot-translate-layer")) return;
    // 色盘弹层开着：点色盘外 = 纯粹关掉弹层，手势本身吞掉——否则「点
    // 一下画面把弹层关了」还会顺手重开框选/画标注（双击甚至会误触复制
    // 收场）。关完这次按下不落任何模式，下一次按下恢复正常。
    if (paletteOpen) {
      setPaletteOpen(false);
      return;
    }
    // 标注工具激活：按在已有形状的可见线上 = 拖动改位置（画完不必切回
    // 「框选」——这是用户画完想挪一挪的第一直觉）；按在内部空白仍是画
    // 新形状（嵌套标注的地盘）。画笔除外：压线续画是画笔常态，笔画移动
    // 走「框选」工具。portal 会话（整帧即选区）同样可画、可拖形状。
    if (activeTool !== "select") {
      const point = toImagePoint(e.clientX, e.clientY);
      if (!point) return;
      const grabIndex = activeTool === "pen" ? null : hitStroke(strokes, point.x, point.y, true);
      if (grabIndex !== null) {
        const origStroke = strokes[grabIndex];
        dragRef.current = {
          startX: e.clientX,
          startY: e.clientY,
          drawing: false,
          mode: "strokeMove",
          strokeIndex: grabIndex,
          origStroke,
        };
        setStrokes(strokes.filter((_, index) => index !== grabIndex));
        liveStrokeRef.current = origStroke;
        setLiveStroke(origStroke);
        return;
      }
      dragRef.current = { startX: e.clientX, startY: e.clientY, drawing: true, mode: "draw" };
      const stroke =
        activeTool === "pen"
          ? beginPenStroke(color, MARKUP_WIDTHS[strokeWidth], point.x, point.y)
          : commitShapeStroke(activeTool, color, MARKUP_WIDTHS[strokeWidth], point.x, point.y, point.x, point.y);
      liveStrokeRef.current = stroke;
      setLiveStroke(stroke);
      return;
    }
    if (!session.selectable) return;
    // 已确认选区的调整优先于重开框选：手柄缩放 > 拖动已画笔画 > 框内
    // 拖拽移动选区 > 选区外重新框选。调整期间 dragRect / liveStroke 承载
    // 预览，松开才提交。
    if (selection) {
      const handle = hitResizeHandle(selection, e.clientX, e.clientY, HANDLE_HIT_CSS_PX);
      if (handle) {
        dragRef.current = { startX: e.clientX, startY: e.clientY, drawing: false, mode: "resize", handle, orig: selection };
        setDragRect(selection);
        return;
      }
    }
    // 拖动已画笔画改位置：指针点在某笔上（自顶向下取最上层），把该笔
    // 从栈中摘出进预览，松手原位插回——撤销栈顺序保持。
    const pointer = toImagePoint(e.clientX, e.clientY);
    const strokeIndex = pointer ? hitStroke(strokes, pointer.x, pointer.y) : null;
    if (strokeIndex !== null) {
      const origStroke = strokes[strokeIndex];
      dragRef.current = {
        startX: e.clientX,
        startY: e.clientY,
        drawing: false,
        mode: "strokeMove",
        strokeIndex,
        origStroke,
      };
      setStrokes(strokes.filter((_, index) => index !== strokeIndex));
      liveStrokeRef.current = origStroke;
      setLiveStroke(origStroke);
      return;
    }
    if (selection) {
      if (rectContainsPoint(selection, e.clientX, e.clientY)) {
        dragRef.current = { startX: e.clientX, startY: e.clientY, drawing: false, mode: "move", orig: selection };
        setDragRect(selection);
        return;
      }
    }
    // 选区外的按下 = 重新框选。旧选区不在按下时清除：松开时新框达到
    // MIN_DRAG 才替换，误触（拖距不足）原选区原样保留——单击不抹框、
    // 双击期间框不丢都靠这条。
    dragRef.current = { startX: e.clientX, startY: e.clientY, drawing: false, mode: "select" };
    setDragRect({ x: e.clientX, y: e.clientY, width: 0, height: 0 });
  };

  // 双击 = 直接复制确认，但仅在「框选」工具语义下成立：标注工具激活时
  // 快速连续画两笔恰恰就是双击节奏，绝不能把连笔误吞成确认收场（用户
  // 实测踩中：第二笔起手即被双击复制吞掉，看起来像「反方向画不行」）。
  // 手柄上的快速两击（没拖动的重复抓取）同样不确认。portal 会话整帧即
  // 选区，双击任意处（动作条/OCR 面板除外）同效；无选区不动作。
  const onDoubleClick = (e: ReactMouseEvent) => {
    if (busyRef.current || !session) return;
    if ((e.target as Element).closest?.(".screenshot-action-bar, .screenshot-ocr-panel, .screenshot-translate-layer")) return;
    if (paletteOpen) return; // 色盘开着：双击是关弹层的手势，不确认复制
    if (activeTool !== "select") return;
    const rect = effectiveSelection();
    if (!rect) return;
    if (session.selectable && hitResizeHandle(rect, e.clientX, e.clientY, HANDLE_HIT_CSS_PX)) return;
    runAction("copy");
  };

  const onMouseMove = (e: ReactMouseEvent) => {
    setCursor({ x: e.clientX, y: e.clientY });
    const drag = dragRef.current;
    // 悬停光标反馈（无拖拽时）：笔画上→移动、手柄→缩放双向、框内→
    // 移动、其余→十字。绘制工具同样反馈——形状线上→move（可拖走）、
    // 内部→crosshair（画嵌套），光标即语义，不用猜哪里能抓。色盘弹层
    // 期除外：此时按下只会收盘、手势全被吞，光标不得再广告可动手势。
    if (!drag && session && !paletteOpen) {
      const point = toImagePoint(e.clientX, e.clientY);
      if (activeTool === "select") {
        if (session.selectable) {
          const onStroke = point && hitStroke(strokes, point.x, point.y) !== null;
          if (onStroke) {
            setCursorStyle("move");
          } else if (selection) {
            const handle = hitResizeHandle(selection, e.clientX, e.clientY, HANDLE_HIT_CSS_PX);
            setCursorStyle(handle ? handleCursor(handle) : rectContainsPoint(selection, e.clientX, e.clientY) ? "move" : "crosshair");
          } else {
            setCursorStyle("crosshair");
          }
        }
      } else if (activeTool === "pen") {
        setCursorStyle("crosshair");
      } else {
        setCursorStyle(point && hitStroke(strokes, point.x, point.y, true) !== null ? "move" : "crosshair");
      }
    }
    if (!drag) return;
    // 画标注中：形状以笔画自带的锚点重算（预览与提交同一公式、同一锚，
    // 拖拽中与松手后不可能出现两种形态），画笔追加采样点（就地生长后
    // 浅拷贝触发重绘）。ref 同步为最新事实源。
    if (drag.drawing) {
      const point = toImagePoint(e.clientX, e.clientY);
      if (!point) return;
      const current = liveStrokeRef.current;
      if (!current) return;
      if (current.tool === "pen") {
        extendPenStroke(current, point.x, point.y);
        setLiveStroke({ ...current, points: [...current.points] });
      } else {
        const next = commitShapeStroke(current.tool, current.color, current.width, current.ax, current.ay, point.x, point.y);
        liveStrokeRef.current = next;
        setLiveStroke(next);
      }
      return;
    }
    // 拖动已画笔画：锚定抓取点算图像像素位移，平移预览。
    if (drag.mode === "strokeMove" && drag.origStroke) {
      const from = toImagePoint(drag.startX, drag.startY);
      const to = toImagePoint(e.clientX, e.clientY);
      if (!from || !to) return;
      const next = translateStroke(drag.origStroke, to.x - from.x, to.y - from.y);
      liveStrokeRef.current = next;
      setLiveStroke(next);
      return;
    }
    const viewport = viewportRef.current;
    const vw = viewport?.clientWidth ?? window.innerWidth;
    const vh = viewport?.clientHeight ?? window.innerHeight;
    // 整框移动 / 手柄缩放：dragRect 承载实时预览，松开提交。
    if (drag.mode === "move" && drag.orig) {
      setDragRect(moveRectClamped(drag.orig, e.clientX - drag.startX, e.clientY - drag.startY, vw, vh));
      return;
    }
    if (drag.mode === "resize" && drag.handle && drag.orig) {
      setDragRect(resizeRectByHandle(drag.orig, drag.handle, e.clientX, e.clientY, vw, vh, MIN_DRAG_CSS_PX));
      return;
    }
    const rect = clampRect(
      normalizeRect(drag.startX, drag.startY, e.clientX, e.clientY),
      vw,
      vh,
    );
    setDragRect(rect);
  };

  const onMouseUp = (e: ReactMouseEvent) => {
    const drag = dragRef.current;
    dragRef.current = null;
    // 画标注收笔：以 mouseup 事件坐标 + 笔画自带锚点重算（与预览同一
    // 公式同一锚——move 事件合并下闭包预览会落后一拍，提交与拖拽中两
    // 态曾不一致），画笔补记最后落点；成形提交入栈并清空重做，误触不
    // 成形直接丢弃。
    if (drag?.drawing) {
      const current = liveStrokeRef.current;
      liveStrokeRef.current = null;
      setLiveStroke(null);
      if (current) {
        let final: Stroke | null = null;
        const point = toImagePoint(e.clientX, e.clientY);
        if (point) {
          if (current.tool === "pen") {
            extendPenStroke(current, point.x, point.y);
            final = { ...current, points: [...current.points] };
          } else {
            final = commitShapeStroke(current.tool, current.color, current.width, current.ax, current.ay, point.x, point.y);
          }
        }
        if (final && shapeStrokeIsSubstantial(final)) {
          setStrokes([...strokes, final]);
          setRedoStack([]);
        }
      }
      return;
    }
    // 拖动笔画收笔：以 mouseup 坐标算最终位移，插回原下标（撤销栈顺
    // 序保持），清空重做。
    if (drag?.mode === "strokeMove" && drag.origStroke && drag.strokeIndex !== undefined) {
      const from = toImagePoint(drag.startX, drag.startY);
      const to = toImagePoint(e.clientX, e.clientY);
      if (from && to) {
        const final = translateStroke(drag.origStroke, to.x - from.x, to.y - from.y);
        const index = drag.strokeIndex;
        setStrokes((prev) => {
          const next = [...prev];
          next.splice(Math.min(index, next.length), 0, final);
          return next;
        });
        setRedoStack([]);
      }
      setLiveStroke(null);
      liveStrokeRef.current = null;
      return;
    }
    setDragRect(null);
    if (!drag) return;
    const viewport = viewportRef.current;
    const vw = viewport?.clientWidth ?? window.innerWidth;
    const vh = viewport?.clientHeight ?? window.innerHeight;
    // 移动 / 缩放提交：位移超过阈值才算真调整（误抓手柄/单击框内不动
    // 框）；提交同样以 mouseup 坐标重算，不读滞后的 dragRect 预览；旧
    // 选区的 OCR 结果随新框作废。
    if ((drag.mode === "move" || drag.mode === "resize") && drag.orig) {
      const moved = Math.abs(e.clientX - drag.startX) > 1 || Math.abs(e.clientY - drag.startY) > 1;
      if (moved) {
        const final =
          drag.mode === "move"
            ? moveRectClamped(drag.orig, e.clientX - drag.startX, e.clientY - drag.startY, vw, vh)
            : resizeRectByHandle(drag.orig, drag.handle!, e.clientX, e.clientY, vw, vh, MIN_DRAG_CSS_PX);
        setSelection(final);
        setOcrText(null);
        setTranslateResult(null);
        setError(null);
      }
      return;
    }
    const rect = clampRect(
      normalizeRect(drag.startX, drag.startY, e.clientX, e.clientY),
      vw,
      vh,
    );
    // 拖距足够才算新框：替换旧选区，旧选区的 OCR 结果随作废。误触不
    // 动现有选区（可能为空）——单击不抹框、双击期间框不丢都靠这条。
    if (rect.width >= MIN_DRAG_CSS_PX && rect.height >= MIN_DRAG_CSS_PX) {
      setSelection(rect);
      setOcrText(null);
      setTranslateResult(null);
      setError(null);
    }
  };

  // 动作条在确认选区后出现；拖拽进行中暂隐（新框未定时旧动作条不挡视线）。
  // 尺寸先按估算值定位（渲染后自然宽度略差无碍）；宽高含标注工具段与
  // 加大后的图标按钮。
  const barRect =
    selection && !dragRect
      ? placeActionBar(selection, 630, 48, window.innerWidth, window.innerHeight)
      : null;

  const actionButtons: { key: ActionKey; icon: ReactNode; label: string }[] = [
    { key: "save", icon: Icons.collectFolder, label: t("screenshot.save") },
    { key: "copy", icon: Icons.copy, label: t("screenshot.copy") },
    { key: "pin", icon: Icons.pin, label: t("screenshot.pin") },
    { key: "ocr", icon: Icons.scan, label: t("screenshot.ocr") },
    { key: "translate", icon: Icons.translate, label: t("screenshot.translate") },
  ];

  /** 动作条内容：标注工具段 + 五动作 + 关闭（框选条与 portal 居中条共用）。 */
  const barContent = (
    <>
      <MarkupToolbar
        activeTool={activeTool}
        onSelectTool={setActiveTool}
        color={color}
        onSelectColor={setColor}
        paletteOpen={paletteOpen}
        onPaletteOpenChange={setPaletteOpen}
        width={strokeWidth}
        onSelectWidth={setStrokeWidth}
        canUndo={strokes.length > 0}
        canRedo={redoStack.length > 0}
        onUndo={undoStroke}
        onRedo={redoStroke}
        disabled={busy}
      />
      {actionButtons.map((item, index) => (
        <FragmentRow
          key={item.key}
          item={item}
          disabled={busy}
          first={index === 0}
          onClick={() => runAction(item.key)}
        />
      ))}
      <span className="screenshot-bar-separator" />
      <button
        type="button"
        className="screenshot-bar-btn screenshot-bar-close"
        disabled={busy}
        title={t("screenshot.cancel")}
        onClick={cancel}
      >
        {Icons.close}
      </button>
    </>
  );

  // 翻译盖图层定位：层矩形 = 有效选区（portal 即整帧），裁剪起点 = 其
  // 图像像素矩形（payload 块坐标系的原点）。不依赖 frameLoaded——能拿到
  // 翻译结果说明选区交互已完成；层内绘制另有 ctx 空闸。渲染期不碰
  // viewportRef（守卫 react-hooks/refs）：视口尺寸走 window，与 portal
  // 动作条同口径（遮罩铺满窗口，两者等值）。
  let translateRect: Rect | null = null;
  if (translateResult && session) {
    translateRect = session.selectable ? selection : { x: 0, y: 0, width: window.innerWidth, height: window.innerHeight };
  }
  const translateCrop =
    translateRect && session
      ? cssToImageRect(translateRect, session.width, session.height, window.innerWidth, window.innerHeight)
      : null;

  return (
    <div
      ref={viewportRef}
      className="screenshot-overlay"
      style={{ cursor: cursorStyle }}
      onMouseDown={onMouseDown}
      onMouseMove={onMouseMove}
      onMouseUp={onMouseUp}
      onDoubleClick={onDoubleClick}
    >
      {session && <canvas ref={canvasRef} className="screenshot-frame" />}
      {session && <canvas ref={markupCanvasRef} className="screenshot-markup" />}
      {/* 冻结帧未加载完成前遮黑，避免露出透明桌面误导读屏。 */}
      {!frameLoaded && <div className="screenshot-loading" />}

      {frameLoaded && cursor && session?.selectable && !selection && (
        <>
          <div className="screenshot-crosshair screenshot-crosshair-h" style={{ top: cursor.y }} />
          <div className="screenshot-crosshair screenshot-crosshair-v" style={{ left: cursor.x }} />
        </>
      )}

      {/* 聚光灯：选区外的画面压暗（巨大 box-shadow 只圈出选区亮区）。 */}
      {(dragRect ?? selection) && (
        <div
          className="screenshot-spotlight"
          style={(() => {
            const rect = dragRect ?? selection!;
            return {
              left: rect.x,
              top: rect.y,
              width: rect.width,
              height: rect.height,
            };
          })()}
        />
      )}
      {dragRect && dragRect.width > 2 && (
        <div
          className="screenshot-size-badge"
          style={{ left: dragRect.x, top: Math.max(4, dragRect.y - 28) }}
        >
          {Math.round(dragRect.width * (session ? session.width / window.innerWidth : 1))} ×{" "}
          {Math.round(dragRect.height * (session ? session.height / window.innerHeight : 1))}
        </div>
      )}

      {/* 选区调整手柄（微信式 8 向）：拖拽进行中隐藏，避免与预览框抢视线。 */}
      {selection && !dragRect && session?.selectable && (
        RESIZE_HANDLES.map((handle) => {
          const point = handlePoint(selection, handle);
          return (
            <div
              key={handle}
              className="screenshot-handle"
              style={{ left: point.x, top: point.y, cursor: handleCursor(handle) }}
            />
          );
        })
      )}

      {barRect && selection && (
        <div className="screenshot-action-bar" style={{ left: barRect.x, top: barRect.y }}>
          {barContent}
        </div>
      )}

      {session?.selectable === false && (
        <div
          className="screenshot-action-bar screenshot-action-bar-center"
          style={{
            left: Math.max(8, window.innerWidth / 2 - 320),
            top: Math.max(8, window.innerHeight - 76),
          }}
        >
          {barContent}
        </div>
      )}

      {frameLoaded && (
        <div className="screenshot-hint">
          {t("screenshot.hint", { action: t(`screenshot.${defaultAction}`) })}
        </div>
      )}

      {translateResult && translateRect && translateCrop && frameData && (
        <TranslateResultLayer
          frame={frameData}
          crop={translateCrop}
          rect={translateRect}
          payload={translateResult}
          onClose={() => setTranslateResult(null)}
          onError={setError}
        />
      )}

      {ocrText !== null && (
        <div className="screenshot-ocr-panel">
          <div className="screenshot-ocr-head">
            <span>{t("screenshot.ocrTitle")}</span>
            <button
              type="button"
              className="screenshot-bar-btn"
              onClick={() => {
                void navigator.clipboard.writeText(ocrText).then(() => {
                  setOcrCopied(true);
                  window.setTimeout(() => setOcrCopied(false), 1600);
                }).catch(() => {});
              }}
            >
              {ocrCopied ? t("common.copied") : t("screenshot.ocrCopy")}
            </button>
            <button type="button" className="screenshot-bar-btn screenshot-bar-close" onClick={() => setOcrText(null)}>
              {Icons.close}
            </button>
          </div>
          <pre className="screenshot-ocr-text">{ocrText || t("screenshot.ocrEmpty")}</pre>
        </div>
      )}

      {error && <div className="screenshot-error">{error}</div>}
      {notice && <div className="screenshot-error screenshot-error-info">{notice}</div>}
    </div>
  );
}

/** 动作条按钮行分段渲染（拆小组件避免主树里内联箭头函数反复建）。
 *  纯图标无文字（微信截图同款观感）：名称走 title 悬停与 aria-label。 */
function FragmentRow({
  item,
  disabled,
  first,
  onClick,
}: {
  item: { key: ActionKey; icon: ReactNode; label: string };
  disabled: boolean;
  first: boolean;
  onClick: () => void;
}) {
  return (
    <>
      {!first && <span className="screenshot-bar-separator" />}
      <button
        type="button"
        className="screenshot-bar-btn"
        disabled={disabled}
        title={item.label}
        aria-label={item.label}
        onClick={onClick}
      >
        {item.icon}
      </button>
    </>
  );
}
