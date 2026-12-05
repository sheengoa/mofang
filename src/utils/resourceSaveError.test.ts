import { describe, expect, it } from "vitest";
import { describeResourceSaveError, parseResourceSaveError } from "./resourceSaveError";

describe("parseResourceSaveError", () => {
  it("码前缀：识别重名错误并从参数提取冲突文件名（线格式与 error_code.rs 对拍）", () => {
    expect(parseResourceSaveError("[code:resource_name_exists:开箱烘鞋器.txt] 已存在同名文件：开箱烘鞋器.txt")).toEqual({
      kind: "nameExists",
      fileName: "开箱烘鞋器.txt",
    });
  });

  it("码前缀：识别分组失效与命名非法", () => {
    expect(parseResourceSaveError("[code:resource_group_missing] 资源分组不存在")).toEqual({
      kind: "groupMissing",
    });
    expect(parseResourceSaveError("[code:resource_name_invalid] 文件名包含非法字符")).toEqual({
      kind: "nameInvalid",
      message: "文件名包含非法字符",
    });
    expect(parseResourceSaveError("[code:resource_name_invalid] 该文件名是系统保留名称")).toEqual({
      kind: "nameInvalid",
      message: "该文件名是系统保留名称",
    });
  });

  it("码前缀：参数含 `]` 与空格时从右往左切并以人类文案前缀校验", () => {
    // `a] b].txt` 里的 `] ` 会制造假切点，靠「文案必须以 已存在同名文件：开头」
    // 的校验跳过，取最后一个切点。
    expect(
      parseResourceSaveError("[code:resource_name_exists:a] b].txt] 已存在同名文件：a] b].txt"),
    ).toEqual({ kind: "nameExists", fileName: "a] b].txt" });
  });

  it("未知码只剥前缀不分类，码前缀不外泄", () => {
    expect(parseResourceSaveError("[code:future_code] 某个新错误")).toBeNull();
    expect(parseResourceSaveError("[code:资源分组不存在] 不是码")).toBeNull();
    expect(parseResourceSaveError("[code:resource_name_exists] 缺参数")).toBeNull();
    expect(parseResourceSaveError("[code:resource_name_exists:x")).toBeNull();
  });

  it("兼容回退：旧文案（无码）照旧识别", () => {
    expect(parseResourceSaveError("已存在同名文件：开箱烘鞋器.txt")).toEqual({
      kind: "nameExists",
      fileName: "开箱烘鞋器.txt",
    });
    expect(parseResourceSaveError("已存在同名文件：")).toBeNull();
    expect(parseResourceSaveError("已存在同名文件： ")).toBeNull();
    // 近似但不同的消息不得误判（原文展示由调用方兜底）。
    expect(parseResourceSaveError("资源分组不存在于清单")).toBeNull();
  });

  it("兼容回退：名称校验消息族与不可分类错误", () => {
    expect(parseResourceSaveError("文件名包含非法字符")).toEqual({
      kind: "nameInvalid",
      message: "文件名包含非法字符",
    });
    expect(parseResourceSaveError("资源文件写入失败: disk full")).toBeNull();
    expect(parseResourceSaveError(new Error("network down"))).toBeNull();
    expect(parseResourceSaveError(undefined)).toBeNull();
    expect(parseResourceSaveError(42)).toBeNull();
  });
});

describe("describeResourceSaveError", () => {
  it("结构化错误给剥码后的干净文案", () => {
    expect(
      describeResourceSaveError("[code:resource_name_exists:a] b].txt] 已存在同名文件：a] b].txt"),
    ).toBe("已存在同名文件：a] b].txt");
    expect(describeResourceSaveError("[code:resource_group_missing] 资源分组不存在")).toBe("资源分组不存在");
    expect(describeResourceSaveError("[code:resource_name_invalid] 文件名包含非法字符")).toBe("文件名包含非法字符");
  });

  it("未知码剥离前缀后返回（新码先落地、界面后跟进时不透出码）", () => {
    expect(describeResourceSaveError("[code:future_code] 某个新错误")).toBe("某个新错误");
    // 非码文本原样（无前缀可剥）。
    expect(describeResourceSaveError("目标分组已存在")).toBe("目标分组已存在");
  });

  it("非结构化错误原样返回（Error / 数字 / 纯文本）", () => {
    expect(describeResourceSaveError("资源文件写入失败: disk full")).toBe("资源文件写入失败: disk full");
    expect(describeResourceSaveError(new Error("network down"))).toBe("network down");
    expect(describeResourceSaveError(42)).toBe("");
  });
});
