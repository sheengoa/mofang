import { beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, emitMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  emitMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  emit: emitMock,
  listen: vi.fn(),
}));

import { parseMaxRecords, useSettingsStore } from "./settingsStore";

describe("settingsStore 主题与隐私设置 wiring", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    emitMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    emitMock.mockResolvedValue(undefined);
    useSettingsStore.setState({
      themeMode: "light",
      resolvedTheme: "light",
      clipboardPaused: false,
      clipboardMaxRecords: 0,
      clipboardExclusions: "",
      autoHideOnBlur: false,
      findReplaceHistory: [],
    });
  });

  it("setThemeMode 持久化并广播原始偏好，system 解析为亮色", async () => {
    await useSettingsStore.getState().setThemeMode("system");

    expect(invokeMock).toHaveBeenCalledWith("set_setting", { key: "theme", value: "system" });
    expect(emitMock).toHaveBeenCalledWith("theme-changed", { theme: "system" });
    const state = useSettingsStore.getState();
    expect(state.themeMode).toBe("system");
    // 测试环境无 matchMedia，system 解析为亮色（theme.test.ts 已钉住解析语义）。
    expect(state.resolvedTheme).toBe("light");
  });

  it("toggleTheme 从当前解析值取反色落为显式偏好", async () => {
    useSettingsStore.setState({ themeMode: "light", resolvedTheme: "light" });
    await useSettingsStore.getState().toggleTheme();

    expect(invokeMock).toHaveBeenCalledWith("set_setting", { key: "theme", value: "dark" });
    expect(useSettingsStore.getState().resolvedTheme).toBe("dark");
  });

  it("setClipboardPaused 持久化并广播暂停事件（payload 与托盘侧一致）", async () => {
    await useClipboardPausedToggle(true);

    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "clipboard_paused",
      value: "1",
    });
    expect(emitMock).toHaveBeenCalledWith("clipboard-pause-changed", { paused: true });
  });

  it("setLanguage patch store、持久化、广播 language-changed 并更新托盘语言", async () => {
    await useSettingsStore.getState().setLanguage("en");

    expect(useSettingsStore.getState().language).toBe("en");
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "language",
      value: "en",
    });
    expect(emitMock).toHaveBeenCalledWith("language-changed", { language: "en" });
    expect(invokeMock).toHaveBeenCalledWith("update_tray_language");
  });

  it("setClipboardMaxRecords 持久化为字符串档位", async () => {
    await useSettingsStore.getState().setClipboardMaxRecords(2000);

    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "clipboard_max_records",
      value: "2000",
    });
  });

  it("setAutoHideOnBlur 以 1/0 持久化", async () => {
    await useSettingsStore.getState().setAutoHideOnBlur(true);

    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "auto_hide_on_blur",
      value: "1",
    });
  });

  it("setAutoUpdateEnabled 以 1/0 持久化", async () => {
    await useSettingsStore.getState().setAutoUpdateEnabled(true);
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "auto_update_enabled",
      value: "1",
    });
    expect(useSettingsStore.getState().autoUpdateEnabled).toBe(true);

    await useSettingsStore.getState().setAutoUpdateEnabled(false);
    expect(invokeMock).toHaveBeenLastCalledWith("set_setting", {
      key: "auto_update_enabled",
      value: "0",
    });
    expect(useSettingsStore.getState().autoUpdateEnabled).toBe(false);
  });

  it("setErrorReportingEnabled 开启时落库并触发一轮积压上传，关闭不动上传", async () => {
    await useSettingsStore.getState().setErrorReportingEnabled(true);

    expect(useSettingsStore.getState().errorReportingEnabled).toBe(true);
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "error_reporting_enabled",
      value: "1",
    });
    expect(invokeMock).toHaveBeenCalledWith("upload_pending_error_reports");

    invokeMock.mockClear();
    await useSettingsStore.getState().setErrorReportingEnabled(false);

    expect(useSettingsStore.getState().errorReportingEnabled).toBe(false);
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "error_reporting_enabled",
      value: "0",
    });
    expect(invokeMock).not.toHaveBeenCalledWith("upload_pending_error_reports");
  });

  it("setAutoBackupEnabled/setAutoBackupDir 以原值即时持久化", async () => {
    await useSettingsStore.getState().setAutoBackupEnabled(true);
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "auto_backup_enabled",
      value: "1",
    });
    expect(useSettingsStore.getState().autoBackupEnabled).toBe(true);

    await useSettingsStore.getState().setAutoBackupDir("/tmp/mofang-backups");
    expect(invokeMock).toHaveBeenLastCalledWith("set_setting", {
      key: "auto_backup_dir",
      value: "/tmp/mofang-backups",
    });
    expect(useSettingsStore.getState().autoBackupDir).toBe("/tmp/mofang-backups");
  });

  it("setAutoBackupKeepCount 落库前钳 1..=50（0 份会把备份全删光）", async () => {
    await useSettingsStore.getState().setAutoBackupKeepCount(12);
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "auto_backup_keep_count",
      value: "12",
    });
    expect(useSettingsStore.getState().autoBackupKeepCount).toBe(12);

    await useSettingsStore.getState().setAutoBackupKeepCount(0);
    expect(useSettingsStore.getState().autoBackupKeepCount).toBe(1);
    await useSettingsStore.getState().setAutoBackupKeepCount(999);
    expect(useSettingsStore.getState().autoBackupKeepCount).toBe(50);
    expect(invokeMock).toHaveBeenLastCalledWith("set_setting", {
      key: "auto_backup_keep_count",
      value: "50",
    });
  });

  it("setBackupPassword 原样落库（不做 trim——密码是逐字机密；空串即不加密）", async () => {
    useSettingsStore.setState({ backupPassword: "" });
    await useSettingsStore.getState().setBackupPassword("pass phrase ");
    expect(invokeMock).toHaveBeenLastCalledWith("set_setting", {
      key: "backup_password",
      value: "pass phrase ",
    });
    expect(useSettingsStore.getState().backupPassword).toBe("pass phrase ");

    await useSettingsStore.getState().setBackupPassword("");
    expect(invokeMock).toHaveBeenLastCalledWith("set_setting", {
      key: "backup_password",
      value: "",
    });
    expect(useSettingsStore.getState().backupPassword).toBe("");
  });

  it("dismissStarBanner 置位并持久化（关于页横幅关闭记忆）", async () => {
    useSettingsStore.setState({ starBannerDismissed: false });
    await useSettingsStore.getState().dismissStarBanner();

    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "star_banner_dismissed",
      value: "1",
    });
    expect(useSettingsStore.getState().starBannerDismissed).toBe(true);
  });

  it("setFindReplaceHistory 函数式更新并持久化广播", async () => {
    useSettingsStore.setState({
      findReplaceHistory: [{ query: "a", replacement: "", replaced: false }],
    });

    await useSettingsStore.getState().setFindReplaceHistory((prev) =>
      prev.map((item) =>
        item.query === "a" ? { query: "a", replacement: "A", replaced: true } : item,
      ),
    );

    const entries = [{ query: "a", replacement: "A", replaced: true }];
    expect(useSettingsStore.getState().findReplaceHistory).toEqual(entries);
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "find_replace_history",
      value: JSON.stringify(entries),
    });
    expect(emitMock).toHaveBeenCalledWith("find-replace-history-changed", { entries });
  });

  it("setFindReplaceHistory 同引用视为无变化，跳过写库与广播", async () => {
    const entries = [{ query: "a", replacement: "", replaced: false }];
    useSettingsStore.setState({ findReplaceHistory: entries });

    await useSettingsStore.getState().setFindReplaceHistory((prev) => prev);

    expect(invokeMock).not.toHaveBeenCalled();
    expect(emitMock).not.toHaveBeenCalled();
    expect(useSettingsStore.getState().findReplaceHistory).toBe(entries);
  });

  it("doLoadSettings 解析 find_replace_history 存储串", async () => {
    const entries = [{ query: "x", replacement: "y", replaced: true }];
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_all_settings") {
        return Promise.resolve({ find_replace_history: JSON.stringify(entries) });
      }
      if (cmd === "is_autostart_enabled") return Promise.resolve(false);
      return Promise.resolve(undefined);
    });

    await useSettingsStore.getState().doLoadSettings();

    expect(useSettingsStore.getState().findReplaceHistory).toEqual(entries);
  });

  it("doLoadSettings 对畸形的 find_replace_history 存储串回退空历史", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_all_settings") {
        return Promise.resolve({ find_replace_history: "{oops" });
      }
      if (cmd === "is_autostart_enabled") return Promise.resolve(false);
      return Promise.resolve(undefined);
    });

    await useSettingsStore.getState().doLoadSettings();

    expect(useSettingsStore.getState().findReplaceHistory).toEqual([]);
  });
});

async function useClipboardPausedToggle(enabled: boolean) {
  await useSettingsStore.getState().setClipboardPaused(enabled);
}

describe("parseMaxRecords", () => {
  it("非法/缺失/非正数一律不限（0）", () => {
    expect(parseMaxRecords(undefined)).toBe(0);
    expect(parseMaxRecords("")).toBe(0);
    expect(parseMaxRecords("abc")).toBe(0);
    expect(parseMaxRecords("-5")).toBe(0);
  });

  it("合法档位原样保留", () => {
    expect(parseMaxRecords("500")).toBe(500);
    expect(parseMaxRecords("10000")).toBe(10000);
  });
});

const baseChannel = {
  id: "ch-1",
  name: "鬼鬼",
  protocol: "openai" as const,
  baseUrl: "https://relay.example.com",
  apiKeyPreview: "sk-…",
  apiKeySet: true,
  apiKeyLocked: false,
  model: "gpt-image-2",
  textModel: "gpt-4o",
  price: 0.07,
  currency: "$",
  enabled: true,
  status: "normal" as const,
  lastError: "",
  lastLatencyMs: null,
  lastTestedAt: "",
  cooldownUntilMs: 0,
  sortOrder: 0,
  proxy: "",
};

describe("testAiChannel 结果回写", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    useSettingsStore.setState({ aiChannels: [{ ...baseChannel }] });
  });

  it("命令级失败写入 lastError 供行首红点展示，不动延迟与测试时间", async () => {
    invokeMock.mockRejectedValue("Command ai_test_channel not found");

    const result = await useSettingsStore.getState().testAiChannel("ch-1");

    expect(result).toEqual({ ok: false, error: "Command ai_test_channel not found" });
    const channel = useSettingsStore.getState().aiChannels.find((c) => c.id === "ch-1");
    expect(channel?.lastError).toBe("Command ai_test_channel not found");
    expect(channel?.lastLatencyMs).toBeNull();
    expect(channel?.lastTestedAt).toBe("");
    expect(channel?.status).toBe("normal");
  });

  it("成功回写延迟与测试时间并清掉旧错误", async () => {
    invokeMock.mockResolvedValue({ ok: true, latencyMs: 888 });
    useSettingsStore.setState({
      aiChannels: [{ ...baseChannel, lastError: "旧错误" }],
    });

    const result = await useSettingsStore.getState().testAiChannel("ch-1");

    expect(result).toEqual({ ok: true, latencyMs: 888 });
    const channel = useSettingsStore.getState().aiChannels.find((c) => c.id === "ch-1");
    expect(channel?.lastLatencyMs).toBe(888);
    expect(channel?.lastTestedAt).not.toBe("");
    expect(channel?.lastError).toBe("");
    expect(channel?.status).toBe("normal");
  });

  it("HTTP 失败写入错误信息，延迟与测试时间保持原值", async () => {
    invokeMock.mockResolvedValue({ ok: false, error: "余额不足" });
    useSettingsStore.setState({
      aiChannels: [{ ...baseChannel, lastLatencyMs: 500, lastTestedAt: "2026-01-01T00:00:00.000Z" }],
    });

    const result = await useSettingsStore.getState().testAiChannel("ch-1");

    expect(result).toEqual({ ok: false, error: "余额不足" });
    const channel = useSettingsStore.getState().aiChannels.find((c) => c.id === "ch-1");
    expect(channel?.lastError).toBe("余额不足");
    expect(channel?.lastLatencyMs).toBe(500);
    expect(channel?.lastTestedAt).toBe("2026-01-01T00:00:00.000Z");
  });
});

describe("restoreAiChannel 手动恢复", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
  });

  it("清自动停用/错误文案/限流冷却，不动启用开关与测速记录", async () => {
    useSettingsStore.setState({
      aiChannels: [
        {
          ...baseChannel,
          enabled: true,
          status: "auto_disabled" as const,
          lastError: "认证失败",
          cooldownUntilMs: Date.now() + 300_000,
          lastLatencyMs: 888,
          lastTestedAt: "2026-01-01T00:00:00.000Z",
        },
      ],
    });

    await useSettingsStore.getState().restoreAiChannel("ch-1");

    expect(invokeMock).toHaveBeenCalledWith("restore_ai_channel", { id: "ch-1" });
    const channel = useSettingsStore.getState().aiChannels.find((c) => c.id === "ch-1");
    expect(channel?.status).toBe("normal");
    expect(channel?.lastError).toBe("");
    expect(channel?.cooldownUntilMs).toBe(0);
    expect(channel?.enabled).toBe(true);
    expect(channel?.lastLatencyMs).toBe(888);
  });

  it("命令级失败回滚重载（不留在乐观态）", async () => {
    // 仅恢复命令失败；随后 loadAiChannels 的 list_ai_channels 正常返回
    // 服务端状态（乐观态被回读覆盖）。
    invokeMock.mockRejectedValueOnce("Command restore_ai_channel not found");
    invokeMock.mockResolvedValue([{ ...baseChannel, lastError: "认证失败" }]);
    useSettingsStore.setState({
      aiChannels: [{ ...baseChannel, status: "auto_disabled" as const, lastError: "认证失败" }],
    });

    await useSettingsStore.getState().restoreAiChannel("ch-1");

    expect(invokeMock).toHaveBeenCalledWith("restore_ai_channel", { id: "ch-1" });
    expect(invokeMock).toHaveBeenCalledWith("list_ai_channels");
    const channel = useSettingsStore.getState().aiChannels.find((c) => c.id === "ch-1");
    expect(channel?.status).toBe("normal");
    // 服务端 lastError 仍在 → 回滚生效（乐观清空被回读覆盖）
    expect(channel?.lastError).toBe("认证失败");
  });
});

describe("渠道代理字段透传", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue([{ ...baseChannel, proxy: "http://127.0.0.1:7890" }]);
  });

  it("createAiChannel 把 proxy 原样传给命令，返回列表回填 state", async () => {
    await useSettingsStore.getState().createAiChannel({
      name: "官方",
      protocol: "openai",
      baseUrl: "https://api.openai.com",
      apiKey: "sk-new",
      model: "gpt-image-1",
      textModel: "",
      price: null,
      currency: "$",
      proxy: "http://127.0.0.1:7890",
    });

    expect(invokeMock).toHaveBeenCalledWith("create_ai_channel", {
      name: "官方",
      protocol: "openai",
      baseUrl: "https://api.openai.com",
      apiKey: "sk-new",
      model: "gpt-image-1",
      textModel: "",
      price: null,
      currency: "$",
      proxy: "http://127.0.0.1:7890",
    });
    expect(useSettingsStore.getState().aiChannels[0]?.proxy).toBe("http://127.0.0.1:7890");
  });

  it("updateAiChannel 空串 = 清除渠道级代理（回退全局默认）", async () => {
    invokeMock.mockResolvedValue([{ ...baseChannel, proxy: "" }]);
    useSettingsStore.setState({ aiChannels: [{ ...baseChannel, proxy: "http://old:1" }] });

    await useSettingsStore.getState().updateAiChannel("ch-1", {
      name: baseChannel.name,
      protocol: "openai",
      baseUrl: baseChannel.baseUrl,
      apiKey: null,
      model: baseChannel.model,
      textModel: "",
      price: 0.07,
      currency: "$",
      proxy: "",
    });

    expect(invokeMock).toHaveBeenCalledWith("update_ai_channel", expect.objectContaining({ id: "ch-1", proxy: "" }));
    expect(useSettingsStore.getState().aiChannels[0]?.proxy).toBe("");
  });

  it("saveAiSettings 以 ai_proxy 键走 set_settings_batch 并同步本地", async () => {
    invokeMock.mockResolvedValue(undefined);

    await useSettingsStore.getState().saveAiSettings({ aiProxy: "socks5://127.0.0.1:7891" });

    expect(invokeMock).toHaveBeenCalledWith("set_settings_batch", {
      settings: { ai_proxy: "socks5://127.0.0.1:7891" },
    });
    expect(useSettingsStore.getState().aiProxy).toBe("socks5://127.0.0.1:7891");
  });
});

describe("渠道 CRUD 返回形状守卫（回归：2026-11-18 设置页必现崩溃）", () => {
  // 事故：Rust create/update_ai_channel 误返单渠道对象（Result<Value>），
  // store 原样塞进 aiChannels，下次渲染 channels.filter 当场抛
  // TypeError 崩穿根级错误边界（整窗「界面出现异常」）。守卫：形状
  // 漂移必须以可见错误上抛（表单 ui-error 呈现），绝不污染 store。
  beforeEach(() => {
    invokeMock.mockReset();
    useSettingsStore.setState({ aiChannels: [{ ...baseChannel }] });
  });

  it("updateAiChannel 返回非数组时上抛且 aiChannels 保持原状", async () => {
    invokeMock.mockResolvedValue({ ...baseChannel }); // 模拟契约漂移：单对象

    await expect(
      useSettingsStore.getState().updateAiChannel("ch-1", {
        name: baseChannel.name,
        protocol: "openai",
        baseUrl: baseChannel.baseUrl,
        apiKey: null,
        model: baseChannel.model,
        textModel: "",
        price: 0.07,
        currency: "$",
        proxy: "",
      }),
    ).rejects.toThrow("渠道列表返回形状异常");

    expect(useSettingsStore.getState().aiChannels).toEqual([{ ...baseChannel }]);
  });

  it("createAiChannel 返回非数组时上抛且 aiChannels 保持原状", async () => {
    invokeMock.mockResolvedValue(null); // 模拟契约漂移：null

    await expect(
      useSettingsStore.getState().createAiChannel({
        name: "新渠道",
        protocol: "openai",
        baseUrl: "https://api.example.com",
        apiKey: "sk-1",
        model: "",
        textModel: "",
        price: null,
        currency: "$",
        proxy: "",
      }),
    ).rejects.toThrow("渠道列表返回形状异常");

    expect(useSettingsStore.getState().aiChannels).toEqual([{ ...baseChannel }]);
  });
});

describe("listAiModels 模型清单拉取（2026-11-18「获取模型列表」）", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("透传 channelId 并原样返回清单（纯查询不写 store）", async () => {
    const list = ["gpt-image-1", "gpt-image-2.5"];
    invokeMock.mockResolvedValue(list);
    useSettingsStore.setState({ aiChannels: [{ ...baseChannel }] });

    const result = await useSettingsStore.getState().listAiModels("ch-1");

    expect(invokeMock).toHaveBeenCalledWith("ai_list_models", { channelId: "ch-1" });
    expect(result).toEqual(list);
    expect(useSettingsStore.getState().aiChannels).toEqual([{ ...baseChannel }]);
  });

  it("非数组返回上抛形状异常（同渠道 CRUD 守卫）", async () => {
    invokeMock.mockResolvedValue({ data: [] });

    await expect(useSettingsStore.getState().listAiModels("ch-1")).rejects.toThrow(
      "模型清单返回形状异常",
    );
  });

  it("命令失败（无渠道/网络）原样上抛供行内呈现", async () => {
    invokeMock.mockRejectedValue("渠道不存在：ch-x");

    await expect(useSettingsStore.getState().listAiModels("ch-x")).rejects.toThrow("渠道不存在");
  });
});

describe("setOcrSearchEnabled（图片文字检索开关）", () => {
  it("默认开、双向往返落库、不触发任何额外命令", async () => {
    // 默认态：settings 未带 ocr_search_enabled 时视为开启（本地引擎零上传）。
    expect(useSettingsStore.getState().ocrSearchEnabled).toBe(true);

    await useSettingsStore.getState().setOcrSearchEnabled(false);
    expect(useSettingsStore.getState().ocrSearchEnabled).toBe(false);
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "ocr_search_enabled",
      value: "0",
    });

    invokeMock.mockClear();
    await useSettingsStore.getState().setOcrSearchEnabled(true);
    expect(useSettingsStore.getState().ocrSearchEnabled).toBe(true);
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "ocr_search_enabled",
      value: "1",
    });
    expect(invokeMock).not.toHaveBeenCalledWith("upload_pending_error_reports");
  });
});

describe("setTranscription*（语音转文字检索，2026-12-04）", () => {
  it("开关默认关、双向往返落库", async () => {
    // 默认态：settings 未带 transcription_enabled 时视为关（先有模型才
    // 有意义，默认开会对未下载模型空转且误导）。
    expect(useSettingsStore.getState().transcriptionEnabled).toBe(false);

    await useSettingsStore.getState().setTranscriptionEnabled(true);
    expect(useSettingsStore.getState().transcriptionEnabled).toBe(true);
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "transcription_enabled",
      value: "1",
    });

    invokeMock.mockClear();
    await useSettingsStore.getState().setTranscriptionEnabled(false);
    expect(useSettingsStore.getState().transcriptionEnabled).toBe(false);
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "transcription_enabled",
      value: "0",
    });
  });

  it("语言与激活模型即时落库，默认 auto/small", async () => {
    expect(useSettingsStore.getState().transcriptionLanguage).toBe("auto");
    expect(useSettingsStore.getState().transcriptionModel).toBe("small");

    await useSettingsStore.getState().setTranscriptionLanguage("zh");
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "transcription_language",
      value: "zh",
    });

    await useSettingsStore.getState().setTranscriptionModel("large-v3-turbo-q5");
    expect(useSettingsStore.getState().transcriptionModel).toBe("large-v3-turbo-q5");
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "transcription_model",
      value: "large-v3-turbo-q5",
    });
  });
});
