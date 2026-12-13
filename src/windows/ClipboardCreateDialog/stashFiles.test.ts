import { describe, expect, it } from "vitest";
import { classifyStashPaths } from "./stashFiles";

describe("classifyStashPaths", () => {
  it("可解码图片扩展走图片流、视频扩展走独立视频流，其余归文件标记流", () => {
    const split = classifyStashPaths([
      "C:\\素材\\截图.PNG",
      "D:/报告.pdf",
      "E:\\剪辑\\成片.mp4",
      "C:\\图标\\logo.svg",
      "C:\\无扩展名",
    ]);
    expect(split.imagePaths).toEqual(["C:\\素材\\截图.PNG"]);
    expect(split.videoPaths).toEqual(["E:\\剪辑\\成片.mp4"]);
    expect(split.filePaths).toEqual(["D:/报告.pdf", "C:\\图标\\logo.svg", "C:\\无扩展名"]);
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
    expect(split.videoPaths).toEqual([]);
    expect(split.filePaths).toEqual(["C:\\a\\b.zip"]);
  });

  it("空输入返回三个空数组", () => {
    expect(classifyStashPaths([])).toEqual({ imagePaths: [], videoPaths: [], filePaths: [] });
  });
});
