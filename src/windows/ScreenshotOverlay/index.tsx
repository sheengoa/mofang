// 截图遮罩窗（index.html?screenshot=1）：冻结帧全屏铺底 + 框选 +
// 动作条（入库/复制/贴图/识图取字）。会话由 Rust 侧 screenshot::trigger
// 发起，原始 RGBA 帧文件路径经 "screenshot-session" 事件推送；前端
// fetch 字节后 putImageData 上 canvas（免 PNG 编解码，快捷键到出画面
// 的延迟大头在 Rust 侧已消除，这里再免掉 webview 解码一步）；选区以
// 图像像素坐标回传动作命令（换算见 domain/screenshotGeometry）。
// 会话收场（隐藏窗口）在 Rust 侧完成并推 "screenshot-session-end"，前端
// 趁隐藏期复位整个会话状态——复位若拖到下次推流，唤起瞬间会闪现上一
// 会话的选区残留。
import { useCallback, useEffect, useRef, useState, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import i18n from "../../i18n";
import { resolveResourceMediaUrl } from "../../domain/mediaUrl";
import {
  clampRect,
  cssToImageRect,
  normalizeRect,
  placeActionBar,
  rectContainsPoint,
  type Rect,
} from "../../domain/screenshotGeometry";
import { Icons } from "../../components/Icons";
import "../../styles/screenshot.css";

interface SessionPayload {
  path: string;
  width: number;
  height: number;
  /** false = portal 已带选区（Wayland），整帧即选区。 */
  selectable: boolean;
}

/** 拉到手的原始帧字节（RGBA，w*h*4），待 canvas 挂载后一次性上屏。 */
interface FrameData {
  bytes: Uint8ClampedArray<ArrayBuffer>;
  width: number;
  height: number;
}

type ActionKey = "save" | "copy" | "pin" | "ocr";

const DEFAULT_ACTION_SETTING: Record<string, ActionKey> = {
  save: "save",
  copy: "copy",
  pin: "pin",
};

/** 少于这个像素数的拖拽按误触处理（丢弃选区）。 */
const MIN_DRAG_CSS_PX = 6;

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
  // 默认动作（Enter 触发）：设置 screenshot_default_action，缺省 save。
  // state 而非 ref：提示 chip 的文案随它渲染。
  const [defaultAction, setDefaultAction] = useState<ActionKey>("save");
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const dragRef = useRef<{ startX: number; startY: number } | null>(null);
  // 动作进行中的同步闸（配合 busy state，见 runAction 注释）。
  const busyRef = useRef(false);
  // 会话序号：取消（toggle）后再触发时，上一会话的在途帧 fetch 可能晚于
  // 新会话 resolve——序号不符的迟到回包直接丢弃，不画、不报错。
  const sessionSeqRef = useRef(0);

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
      setCursor(null);
      dragRef.current = null;
    };
    const unlistenSession: Promise<UnlistenFn> = listen<SessionPayload>("screenshot-session", (event) => {
      const payload = event.payload;
      resetToIdle();
      const seq = ++sessionSeqRef.current;
      setSession(payload);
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
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !frameData) return;
    canvas.width = frameData.width;
    canvas.height = frameData.height;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.putImageData(new ImageData(frameData.bytes, frameData.width, frameData.height), 0, 0);
    setFrameLoaded(true);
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
      // 进入时闭包里还是 false），同步 ref 才是真实闸门。
      if (!rect || busyRef.current) return;
      busyRef.current = true;
      const args = { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
      setBusy(true);
      setError(null);
      const command = {
        save: () => invoke("screenshot_save_to_library", args),
        copy: () => invoke("screenshot_copy_clipboard", args),
        pin: () => invoke("screenshot_pin", args),
        ocr: () => invoke("screenshot_ocr", args),
      }[key];
      command()
        .then((result) => {
          // save/copy/pin 成功后 Rust 侧已隐藏窗口（会话收场），组件随
          // 下一次会话重置；OCR 保持会话，展示文本面板并放行下一次动作。
          if (key === "ocr") {
            busyRef.current = false;
            setOcrText((result as { text?: string })?.text ?? "");
            setOcrCopied(false);
            setBusy(false);
          }
        })
        .catch((e) => {
          busyRef.current = false;
          setBusy(false);
          setError(String(e));
        });
    },
    [imageRect],
  );

  const cancel = useCallback(() => {
    invoke("screenshot_cancel").catch(() => {});
  }, []);

  // 键盘：Esc 取消 / Enter 默认动作 / 数字 1-4 直达动作。
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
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
    };
    window.addEventListener("keydown", handler, true);
    return () => window.removeEventListener("keydown", handler, true);
  }, [cancel, runAction, effectiveSelection, session, defaultAction]);

  const onMouseDown = (e: ReactMouseEvent) => {
    if (!session?.selectable || e.button !== 0) return;
    // 动作条 / OCR 面板上的按下不是「重新框选」：mousedown 冒泡到这里会
    // 把已确认的选区清空，随后的按钮 click 拿空选区直接 return——动作条
    // 四个按钮全部失效（实机抓过，正是「点了图标没反应」的元凶）。
    if ((e.target as Element).closest?.(".screenshot-action-bar, .screenshot-ocr-panel")) return;
    // 已确认选区内的按下保持选区（不重开框选）：双击复制的第一击落在
    // 这里，按原逻辑清掉选区后双击永远到不了动作；误触一下整段框选
    // 消失也是老毛病。重选走选区外按下或 Esc。
    if (selection && rectContainsPoint(selection, e.clientX, e.clientY)) return;
    // 二次按下 = 重新框选（清除已确认的选区与动作条）。
    setSelection(null);
    setOcrText(null);
    setError(null);
    dragRef.current = { startX: e.clientX, startY: e.clientY };
    setDragRect({ x: e.clientX, y: e.clientY, width: 0, height: 0 });
  };

  // 双击选区 = 直接复制：框选完成后手不离鼠标完成最常用的复制动作，
  // 不必再去够键盘（Enter 走的是可配置的默认动作，缺省为入库）。
  // portal 会话整帧即选区，双击任意处（动作条/OCR 面板除外）同效。
  const onDoubleClick = (e: ReactMouseEvent) => {
    if (busyRef.current || !session) return;
    if ((e.target as Element).closest?.(".screenshot-action-bar, .screenshot-ocr-panel")) return;
    const rect = effectiveSelection();
    if (!rect) return;
    if (session.selectable && !rectContainsPoint(rect, e.clientX, e.clientY)) return;
    runAction("copy");
  };

  const onMouseMove = (e: ReactMouseEvent) => {
    setCursor({ x: e.clientX, y: e.clientY });
    const drag = dragRef.current;
    if (!drag) return;
    const viewport = viewportRef.current;
    const rect = clampRect(
      normalizeRect(drag.startX, drag.startY, e.clientX, e.clientY),
      viewport?.clientWidth ?? window.innerWidth,
      viewport?.clientHeight ?? window.innerHeight,
    );
    setDragRect(rect);
  };

  const onMouseUp = () => {
    const drag = dragRef.current;
    dragRef.current = null;
    setDragRect(null);
    if (!drag) return;
    const viewport = viewportRef.current;
    const rect = clampRect(
      normalizeRect(drag.startX, drag.startY, cursor?.x ?? drag.startX, cursor?.y ?? drag.startY),
      viewport?.clientWidth ?? window.innerWidth,
      viewport?.clientHeight ?? window.innerHeight,
    );
    if (rect.width >= MIN_DRAG_CSS_PX && rect.height >= MIN_DRAG_CSS_PX) {
      setSelection(rect);
    }
  };

  // 动作条在确认选区后出现；尺寸先按估算值定位（渲染后自然宽度略差无碍）。
  const barRect = selection ? placeActionBar(selection, 236, 44, window.innerWidth, window.innerHeight) : null;

  const actionButtons: { key: ActionKey; icon: ReactNode; label: string }[] = [
    { key: "save", icon: Icons.collectFolder, label: t("screenshot.save") },
    { key: "copy", icon: Icons.copy, label: t("screenshot.copy") },
    { key: "pin", icon: Icons.pin, label: t("screenshot.pin") },
    { key: "ocr", icon: Icons.scan, label: t("screenshot.ocr") },
  ];

  return (
    <div
      ref={viewportRef}
      className="screenshot-overlay"
      onMouseDown={onMouseDown}
      onMouseMove={onMouseMove}
      onMouseUp={onMouseUp}
      onDoubleClick={onDoubleClick}
    >
      {session && <canvas ref={canvasRef} className="screenshot-frame" />}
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

      {barRect && selection && (
        <div className="screenshot-action-bar" style={{ left: barRect.x, top: barRect.y }}>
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
        </div>
      )}

      {session?.selectable === false && (
        <div
          className="screenshot-action-bar screenshot-action-bar-center"
          style={{
            left: Math.max(8, window.innerWidth / 2 - 118),
            top: Math.max(8, window.innerHeight - 76),
          }}
        >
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
        </div>
      )}

      {frameLoaded && (
        <div className="screenshot-hint">
          {t("screenshot.hint", { action: t(`screenshot.${defaultAction}`) })}
        </div>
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
    </div>
  );
}

/** 动作条按钮行分段渲染（拆小组件避免主树里内联箭头函数反复建）。 */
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
      <button type="button" className="screenshot-bar-btn" disabled={disabled} onClick={onClick}>
        {item.icon}
        <span>{item.label}</span>
      </button>
    </>
  );
}
