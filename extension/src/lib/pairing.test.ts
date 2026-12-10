import { describe, expect, it } from "vitest";

import { decodePairingCode, encodePairingCode } from "./pairing.ts";

const UUID = "a1b2c3d4-e5f6-a7b8-c9d0-e1f2a3b4c5d6";

describe("配对码编解码", () => {
  it("编码解码往返一致", () => {
    const code = encodePairingCode({ port: 52780, token: UUID });
    expect(code.startsWith("MFBX-")).toBe(true);
    const decoded = decodePairingCode(code);
    expect(decoded).toEqual({ port: 52780, token: UUID });
  });

  it("大小写与首尾空格容错（分隔符保留）", () => {
    const code = encodePairingCode({ port: 52780, token: UUID });
    const sloppy = `  ${code.toLowerCase()}  `;
    expect(decodePairingCode(sloppy).port).toBe(52780);
  });

  it("拒绝畸形输入", () => {
    expect(() => decodePairingCode("hello")).toThrow();
    expect(() => decodePairingCode("MFBX-14HK")).toThrow();
    expect(() => decodePairingCode("XXXX-14HK-A1B2C3D4-E5F6A7B8-C9D0E1F2-A3B4C5D6-E7F8A9B0-C1D2E3F4-A5B6C7D8-E9F0A1B2")).toThrow();
    expect(() => decodePairingCode(encodePairingCode({ port: 52780, token: UUID }).replace(/A/g, "Z"))).toThrow();
    expect(() => encodePairingCode({ port: 80, token: UUID })).toThrow();
    expect(() => encodePairingCode({ port: 52780, token: "not-a-uuid" })).toThrow();
  });
});
