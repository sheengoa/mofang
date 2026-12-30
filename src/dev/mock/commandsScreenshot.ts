// 截图与局域网上传域 mock（2026-12-10）：截图会话动作命令 + 局域网分享
// 命令面（规则 28 三方对齐——src 的 invoke、本文件 case、lib.rs
// generate_handler 三处同改）。浏览器 mock 里没有真实屏幕抓帧与监听
// socket，动作命令按真实后端语义直接拒绝；局域网分享维护一份内存开关
// 状态让设置卡在浏览器里可交互（二维码回 1x1 占位图）。

import { MOCK_NOT_HANDLED } from "./db";

const lanState = {
  enabled: false,
  port: 52790,
  token: "mock-lan-token-0f3e",
  localIp: "192.168.1.23",
};

function lanUrl(): string {
  if (!lanState.enabled) return "";
  return `http://${lanState.localIp}:${lanState.port}/?t=${lanState.token}`;
}

/** 1x1 透明 PNG 的 data URL（占位二维码）。 */
const PLACEHOLDER_QR =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

export function handleScreenshotCommands(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "screenshot_cancel":
      return null;
    case "screenshot_overlay_ready":
      // 浏览器无亮窗闸，回执直接成功（真实语义为放行遮罩窗亮窗）。
      return null;
    case "screenshot_save_to_library":
    case "screenshot_copy_clipboard":
    case "screenshot_pin":
    case "screenshot_ocr":
      // 与真实后端同语义：没有进行中的截图会话时拒绝。
      throw new Error("没有进行中的截图会话");
    case "screenshot_translate":
      // 浏览器 mock 没有会话帧，但 e2e 需要走到渲染层，故回固定 payload
      // （选区 100x100 内一个块），命令被真实调起即有此回包。
      return {
        width: 100,
        height: 100,
        lang: "en",
        sameLang: false,
        blocks: [{ x: 10, y: 10, width: 80, height: 20, source: "Hello", translated: "你好" }],
      };
    case "screenshot_copy_png_dataurl":
      // 浏览器无剪贴板写入能力，静默成功（真实语义为复制译文图）。
      return null;
    case "screenshot_pin_data":
      throw new Error("贴图数据不存在或已被消费");
    case "screenshot_pin_fit":
    case "screenshot_pin_close":
    case "screenshot_pin_set_top":
      return null;
    case "get_lan_share_info":
      return {
        enabled: lanState.enabled,
        port: lanState.port,
        url: lanUrl(),
        localIp: lanState.localIp,
        token: lanState.token,
      };
    case "set_lan_share_enabled": {
      const next = Boolean(args.enabled);
      // 端口被占的失败路径在 mock 里不触发（浏览器无真实 bind）。
      lanState.enabled = next;
      return null;
    }
    case "set_lan_share_port": {
      const port = Number(args.port);
      if (!Number.isInteger(port) || port <= 0 || port > 65535) {
        throw new Error("端口必须为正整数");
      }
      lanState.port = port;
      return null;
    }
    case "regenerate_lan_share_token": {
      lanState.token = `mock-lan-token-${Math.random().toString(16).slice(2, 6)}`;
      return lanState.token;
    }
    case "lan_share_qrcode":
      if (!lanState.enabled) throw new Error("分享未开启或本机无局域网地址");
      return PLACEHOLDER_QR;
    default:
      return MOCK_NOT_HANDLED;
  }
}
