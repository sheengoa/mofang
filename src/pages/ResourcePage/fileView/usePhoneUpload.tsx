// 手机上传入口（2026-12-12）：资源库工具栏按钮 + 二维码弹层 + 「手机上传」
// 分组空态卡，三个入口共用一份状态。设置页那张卡降级为纯配置（开关/端口/
// 口令），二维码从那里迁来——动作型功能要长在动作发生的地方：想往库里传
// 文件的人在资源库页，不在设置页。未开启时弹层/空态卡内一键开启（自动等
// 地址就绪），不用跳设置。
// 托盘「手机上传」经 "phone-upload-open" 事件呼出：App 监听后切到资源页
// 并置 pendingOpen；本 hook 挂载/已挂载两种时序都消费它（监听注册晚于
// App——同一 emit 里 App 的处理器必先跑，标记不会被倒序悬挂）。
// 结构与 useResourceDupes 同骨架：hook 持状态、返回元素由页面挂载。
// 面板本体在 PhoneUploadPanel.tsx（弹层与空态卡共用，fast-refresh 要求
// 组件单独成文件）。

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { useEscapeKey } from "../../../hooks/useEscapeKey";
import { Icons } from "../../../components/Icons";
import { PhoneUploadPanel } from "./PhoneUploadPanel";

/** Rust 侧 LAN 上传的固定落库分组名（lan_share.rs UPLOAD_GROUP）。 */
export const PHONE_UPLOAD_GROUP = "手机上传";

const PHONE_UPLOAD_OPEN_EVENT = "phone-upload-open";

interface LanShareInfo {
  enabled: boolean;
  port: number;
  url: string;
  localIp: string;
  token: string;
}

/** 资源页尚未挂载时的呼出请求暂存（App 切 tab 后由挂载消费）。 */
let pendingOpen = false;

/** App 层收到托盘/外部呼出事件时调用：记下请求再切资源页。 */
export function notePhoneUploadRequested(): void {
  pendingOpen = true;
}

interface LanShareInfoResult {
  info: LanShareInfo | null;
  qrUrl: string;
}

export function usePhoneUpload(options: {
  /** 「手机上传」分组空态：为 true 时页面挂载空态二维码卡。 */
  showEmptyCard: boolean;
  /** 打开本弹层时收起库设置弹层（两者同位锚定，互斥展示）。 */
  closeLibrarySettings: () => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [info, setInfo] = useState<LanShareInfo | null>(null);
  const [qrUrl, setQrUrl] = useState("");
  const [copied, setCopied] = useState(false);
  const [enabling, setEnabling] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const buttonRef = useRef<HTMLButtonElement | null>(null);
  const popoverRef = useRef<HTMLElement | null>(null);

  const refresh = useCallback(async (): Promise<LanShareInfoResult> => {
    try {
      const next = await invoke<LanShareInfo>("get_lan_share_info");
      setInfo(next);
      let qr = "";
      if (next.enabled && next.url) {
        try {
          qr = await invoke<string>("lan_share_qrcode");
        } catch {
          qr = "";
        }
      }
      setQrUrl(qr);
      return { info: next, qrUrl: qr };
    } catch (e) {
      console.error("[phone-upload] get_lan_share_info failed:", e);
      return { info: null, qrUrl: "" };
    }
  }, []);

  // ref 持有回调：父组件传进来的内联函数每次渲染都是新引用，直挂 deps
  // 会让外部呼出的 listen 每渲染重订阅（最新引用经 effect 落 ref）。
  const closeLibrarySettingsRef = useRef(options.closeLibrarySettings);
  useEffect(() => {
    closeLibrarySettingsRef.current = options.closeLibrarySettings;
  });

  const openPopover = useCallback(() => {
    closeLibrarySettingsRef.current();
    setOpen(true);
    setError(null);
    void refresh();
  }, [refresh]);

  // 外部呼出（托盘）：已挂载即直接开；未挂载场景由挂载效果消费标记。
  useEffect(() => {
    if (pendingOpen) {
      pendingOpen = false;
      openPopover();
    }
    const unlisten = listen(PHONE_UPLOAD_OPEN_EVENT, () => {
      pendingOpen = false;
      openPopover();
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, [openPopover]);

  // 空态卡出现即取一次状态（弹层路径在打开时取；同一状态下切换到该分组
  // 不重复刷，离开再回来才重取）。
  const { showEmptyCard } = options;
  useEffect(() => {
    if (showEmptyCard) void refresh();
  }, [showEmptyCard, refresh]);

  // 设置页/其他入口改动开关、口令、端口时（lan-share-changed 广播），
  // 本弹层与空态卡即时跟随刷新，不持陈旧二维码与状态。
  useEffect(() => {
    const unlisten = listen("lan-share-changed", () => {
      void refresh();
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, [refresh]);

  // 点外关闭（按钮自身与弹层内部除外）。
  useEffect(() => {
    if (!open) return;
    const handler = (event: MouseEvent) => {
      const target = event.target as Node;
      if (popoverRef.current?.contains(target)) return;
      if (buttonRef.current?.contains(target)) return;
      setOpen(false);
    };
    document.addEventListener("mousedown", handler);
    return () => {
      document.removeEventListener("mousedown", handler);
    };
  }, [open]);
  useEscapeKey(() => setOpen(false), open);

  const enable = useCallback(async () => {
    setEnabling(true);
    setError(null);
    try {
      await invoke("set_lan_share_enabled", { enabled: true });
      // 监听异步起址：短暂轮询等 url 就绪（UDP 取本机地址是毫秒级，通常
      // 一两轮即中；拿不到就停在「无可用地址」提示，用户可稍后自检）。
      for (let attempt = 0; attempt < 10; attempt += 1) {
        const next = await refresh();
        if (next.info?.enabled && next.info.url) break;
        await new Promise((resolve) => setTimeout(resolve, 200));
      }
    } catch (e) {
      setError(String(e));
    }
    setEnabling(false);
  }, [refresh]);

  const regenerate = useCallback(async () => {
    setError(null);
    try {
      await invoke("regenerate_lan_share_token");
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }, [refresh]);

  const copyUrl = useCallback(async () => {
    if (!info?.url) return;
    try {
      await navigator.clipboard.writeText(info.url);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      // 剪贴板不可用：静默（地址就在面板上，可手动选中复制）。
    }
  }, [info]);

  const panel = (
    <PhoneUploadPanel
      enabled={info?.enabled ?? false}
      hasUrl={Boolean(info?.url)}
      qrUrl={qrUrl}
      url={info?.url ?? ""}
      copied={copied}
      enabling={enabling}
      error={error}
      onEnable={() => void enable()}
      onRegenerate={() => void regenerate()}
      onCopy={() => void copyUrl()}
      compact={false}
    />
  );

  const phoneUploadButtonElement: ReactNode = (
    <button
      type="button"
      ref={buttonRef}
      className={`resource-secondary-button resource-phone-button${open ? " active" : ""}`}
      onClick={() => (open ? setOpen(false) : openPopover())}
      aria-expanded={open}
      aria-haspopup="dialog"
    >
      {Icons.scan}
      <span>{t("resources.phoneUpload")}</span>
    </button>
  );

  const phoneUploadPopoverElement: ReactNode = !open ? null : (
    <section ref={popoverRef} className="resource-phone-popover" role="dialog" aria-label={t("resources.phoneUpload")}>
      <div className="resource-settings-header">
        <strong>{t("resources.phoneUpload")}</strong>
        <button
          type="button"
          className="resource-icon-button"
          onClick={() => setOpen(false)}
          aria-label={t("common.close")}
          title={t("common.close")}
        >
          {Icons.close}
        </button>
      </div>
      {panel}
    </section>
  );

  // 「手机上传」分组空态：正想"怎么把东西传进来"的时刻，二维码就地出现。
  const phoneUploadEmptyCardElement: ReactNode = !options.showEmptyCard ? null : (
    <div className="resource-phone-empty" role="dialog" aria-label={t("resources.phoneUpload")}>
      <strong>{t("resources.phoneUploadGroupEmptyTitle")}</strong>
      <PhoneUploadPanel
        enabled={info?.enabled ?? false}
        hasUrl={Boolean(info?.url)}
        qrUrl={qrUrl}
        url={info?.url ?? ""}
        copied={copied}
        enabling={enabling}
        error={error}
        onEnable={() => void enable()}
        onRegenerate={() => void regenerate()}
        onCopy={() => void copyUrl()}
        compact
      />
    </div>
  );

  return {
    phoneUploadButtonElement,
    phoneUploadPopoverElement,
    phoneUploadEmptyCardElement,
    /** 库设置弹层打开时收起本弹层（同位锚定互斥）。 */
    closePhoneUpload: () => setOpen(false),
  };
}
