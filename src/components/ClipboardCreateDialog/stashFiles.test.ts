import { describe, expect, it } from "vitest";
import { classifyStashPaths, createStashFileItem } from "./stashFiles";

describe("classifyStashPaths", () => {
  it("可解码图片扩展走图片流，其余一切归文件托盘", () => {
    const split = classifyStashPaths([
      "C:\\素材\\截图.PNG",
      "D:/报告.pdf",
      "E:\\剪辑\\成片.mp4",
      "C:\\图标\\logo.svg",
      "C:\\无扩展名",
    ]);
    expect(split.imagePaths).toEqual(["C:\\素材\\截图.PNG"]);
    expect(split.filePaths).toEqual(["D:/报告.pdf", "E:\\剪辑\\成片.mp4", "C:\\图标\\logo.svg", "C:\\无扩展名"]);
  });

  it("滤空与批内去重", () => {
    const split = classifyStashPaths([
      "  ",
      "C:\\a\\b.zip",
      "C:\\a\\b.zip ",
      "",
      "C:\\a\\c.png",
    ]);
    expect(split.imagePaths).toEqual(["C:\\a\\c.png"]);
    expect(split.filePaths).toEqual(["C:\\a\\b.zip"]);
  });

  it("空输入返回两个空数组", () => {
    expect(classifyStashPaths([])).toEqual({ imagePaths: [], filePaths: [] });
  });
});

describe("createStashFileItem", () => {
  it("生成的 id 不重复", () => {
    const items = Array.from({ length: 50 }, () => createStashFileItem("C:\\x.bin"));
    const ids = new Set(items.map((item) => item.id));
    expect(ids.size).toBe(items.length);
    items.forEach((item) => expect(item.path).toBe("C:\\x.bin"));
  });
});
