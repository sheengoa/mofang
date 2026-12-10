/** 配对码编解码（纯函数）：把「端口 + 口令」打包成一次粘贴即配对的短码。
 *
 * 形态：`MFBX-<port36 补零 4 位>-<uuid-hex 32 位切 8 组 4>`，如
 * `MFBX-14HK-A1B2C3D4-E5F6A7B8-C9D0E1F2-A3B4C5D6-E7F8A9B0-C1D2E3F4-A5B6C7D8-E9F0A1B2`。
 * 应用设置页用 encode 生成展示码，扩展选项页用 decode 还原并保存。
 */

import type { Pairing } from "./types.ts";

const PREFIX = "MFBX";
const PORT_WIDTH = 4;
const HEX_LENGTH = 32;

function toUuidHex(token: string): string {
  const hex = token.trim().toLowerCase().replace(/-/g, "");
  if (!/^[0-9a-f]{32}$/.test(hex)) {
    throw new Error("口令必须是标准 UUID");
  }
  return hex;
}

export function encodePairingCode(pairing: Pairing): string {
  const hex = toUuidHex(pairing.token);
  if (!Number.isInteger(pairing.port) || pairing.port < 1024 || pairing.port > 65535) {
    throw new Error("端口需要在 1024–65535 之间");
  }
  const port = pairing.port.toString(36).toUpperCase().padStart(PORT_WIDTH, "0");
  const groups = [PREFIX, port];
  for (let index = 0; index < HEX_LENGTH; index += 4) {
    groups.push(hex.slice(index, index + 4).toUpperCase());
  }
  return groups.join("-");
}

export function decodePairingCode(code: string): Pairing {
  const cleaned = code.trim().toUpperCase().replace(/\s+/g, "");
  const parts = cleaned.split("-");
  if (parts.length !== 2 + HEX_LENGTH / 4 || parts[0] !== PREFIX) {
    throw new Error("配对码格式不正确");
  }
  const port = parseInt(parts[1], 36);
  if (!Number.isInteger(port) || port < 1024 || port > 65535) {
    throw new Error("配对码端口无效");
  }
  const hex = parts.slice(2).join("").toLowerCase();
  if (!/^[0-9a-f]{32}$/.test(hex)) {
    throw new Error("配对码内容无效");
  }
  const token = [
    hex.slice(0, 8),
    hex.slice(8, 12),
    hex.slice(12, 16),
    hex.slice(16, 20),
    hex.slice(20),
  ].join("-");
  return { port, token };
}
