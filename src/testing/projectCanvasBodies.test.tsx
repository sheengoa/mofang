// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../i18n";
import type { CanvasNode } from "../stores/canvasStore";
import type { ProjectCharacter, ProjectProp, ProjectSegment } from "../stores/projectStore";
import {
  EntityBody,
  PromptPaperBody,
  ScriptPaperBody,
  SegmentBody,
} from "../pages/CanvasPage/nodes/project/bodies";
import {
  ProjectCanvasContext,
  type ProjectCanvasContextValue,
} from "../pages/CanvasPage/nodes/project/projectContext";
import type { NodeProps } from "../pages/CanvasPage/nodes/types";

// 工程节点渲染体守卫（2026-12 预览改版）：资料节点「一沓照片」堆叠
// （节点挂载集优先/实体参考图回退/单图不堆）、片段产出视频点击灯箱
// 播放（missing 不播）、剧本/提示词纸片滚轮隔离（WheelGate 截留不缩放画布）。

const propRow: ProjectProp = {
  id: "p1",
  name: "第一",
  bio: "",
  prompt: "",
  ref_path: "props/main.png",
  reference_paths: JSON.stringify(["props/a.png", "props/b.png", "props/c.png"]),
  created_at: "",
  updated_at: "",
};

const characterRow: ProjectCharacter = {
  id: "c1",
  name: "123",
  role_tag: "",
  bio: "",
  prompt: "",
  avatar_path: "chars/avatar.png",
  reference_paths: "[]",
  voice_path: "",
  created_at: "",
  updated_at: "",
};

const segmentRow: ProjectSegment = {
  id: "seg1",
  episode_id: "ep1",
  asset_id: "a1",
  sort_order: 0,
  note: "",
  canvas_x: null,
  canvas_y: null,
  created_at: "",
  updated_at: "42",
  asset: {
    id: "a1",
    file_path: "outputs/seg.mp4",
    kind: "video",
    name: "产出视频",
    shot_id: "",
    episode_id: "ep1",
    gen_from_asset: "",
    gen_from_prompt: "",
    gen_params: "",
    audio_role: "",
    missing: false,
    canvas_x: null,
    canvas_y: null,
    canvas_w: null,
    created_at: "",
    updated_at: "42",
  },
};

function makeCtx(overrides: Partial<ProjectCanvasContextValue> = {}): ProjectCanvasContextValue {
  return {
    libraryRoot: "/lib",
    episodeId: "ep1",
    overview: null,
    scenes: [],
    segments: [],
    castCharacters: [],
    episodeLocations: [],
    episodeProps: [],
    characters: [],
    locations: [],
    props: [],
    prompts: [],
    layout: {} as ProjectCanvasContextValue["layout"],
    infoGroups: [],
    entityPhs: [],
    nodeFaces: {},
    scriptPhs: [],
    promptPhs: [],
    notes: [],
    editingNoteId: null,
    noteDraft: "",
    setNoteDraft: vi.fn(),
    setEditingNoteId: vi.fn(),
    persistNotes: vi.fn(),
    shotNoOf: vi.fn(() => 1),
    onPickForShot: vi.fn(),
    setShotForm: vi.fn(),
    deleteShot: vi.fn(),
    detailFor: null,
    setDetailFor: vi.fn(),
    removeGroup: vi.fn(),
    detachScript: vi.fn(),
    removeScriptPh: vi.fn(),
    removeInfoEntity: vi.fn(),
    removeEntityPh: vi.fn(),
    setPromptPickTarget: vi.fn(),
    setPromptPickOpen: vi.fn(),
    moveSegment: vi.fn(),
    removeSegment: vi.fn(),
    outputSourceLabel: null,
    setEpisodeOutput: vi.fn(),
    ...overrides,
  };
}

function makeNodeProps(id: string, type: string): NodeProps {
  return {
    node: {
      id,
      canvas_id: "c",
      type: type as CanvasNode["type"],
      title: "第一",
      pos_x: 0,
      pos_y: 0,
      width: 208,
      height: null,
      metadata: { kind: "load_image" },
      resource_path: "",
      created_at: "",
      updated_at: "",
    },
    selected: false,
    pulsing: false,
    autoHeight: true,
  } as unknown as NodeProps;
}

/* VideoPoster 经 IntersectionObserver 决定取数时机，jsdom 没有——桩一个
   永不触发的实现（用例只断言 DOM 结构与点击路由，不取真实帧）。 */
vi.stubGlobal(
  "IntersectionObserver",
  class {
    observe() {}
    disconnect() {}
    unobserve() {}
    takeRecords() {
      return [];
    }
  },
);

afterEach(() => {
  cleanup();
  document.body.innerHTML = "";
});

describe("EntityBody 照片堆叠（R2「一沓照片 + 张数徽标」）", () => {
  it("实体参考图多张时：后层探边 + 张数徽标计数（含主图）", () => {
    render(
      <ProjectCanvasContext.Provider value={makeCtx({ props: [propRow] })}>
        <EntityBody {...makeNodeProps("prop:p1", "prop")} />
      </ProjectCanvasContext.Provider>,
    );
    expect(document.querySelector(".pc-photo.has-stack")).not.toBeNull();
    expect(document.querySelectorAll(".pc-photo-layer").length).toBe(2);
    expect(document.querySelector(".pc-photo-count")?.textContent).toBe("4");
  });

  it("节点挂载集与实体图集全源合并去重（挂载集在前=预览主图）", () => {
    render(
      <ProjectCanvasContext.Provider
        value={makeCtx({ props: [propRow], nodeFaces: { "prop:p1": ["props/a.png", "n1.png"] } })}
      >
        <EntityBody {...makeNodeProps("prop:p1", "prop")} />
      </ProjectCanvasContext.Provider>,
    );
    // nodeFaces[props/a.png, n1.png] + 主图 + refs(a 重复去重, b, c) = 5
    expect(document.querySelector(".pc-photo-count")?.textContent).toBe("5");
  });

  it("挂载集只挂一张时并入实体其余图，照样成堆（回归：单条挂载集不再压扁堆叠）", () => {
    render(
      <ProjectCanvasContext.Provider
        value={makeCtx({ props: [propRow], nodeFaces: { "prop:p1": ["n1.png"] } })}
      >
        <EntityBody {...makeNodeProps("prop:p1", "prop")} />
      </ProjectCanvasContext.Provider>,
    );
    expect(document.querySelector(".pc-photo-count")?.textContent).toBe("5");
    expect(document.querySelectorAll(".pc-photo-layer").length).toBe(2);
  });

  it("形象绑定图（image_bindings）并入堆叠", () => {
    const bindRow: ProjectProp = {
      ...propRow,
      reference_paths: "[]",
      image_bindings: JSON.stringify([
        { path: "props/bind-a.png" },
        { path: "props/bind-b.png" },
      ]),
    };
    render(
      <ProjectCanvasContext.Provider value={makeCtx({ props: [bindRow] })}>
        <EntityBody {...makeNodeProps("prop:p1", "prop")} />
      </ProjectCanvasContext.Provider>,
    );
    // 主图 + 2 绑定图 = 3
    expect(document.querySelector(".pc-photo-count")?.textContent).toBe("3");
  });

  it("单张参考图不堆叠、无徽标", () => {
    render(
      <ProjectCanvasContext.Provider value={makeCtx({ characters: [characterRow] })}>
        <EntityBody {...makeNodeProps("char:c1", "character")} />
      </ProjectCanvasContext.Provider>,
    );
    expect(document.querySelector(".pc-photo.has-stack")).toBeNull();
    expect(document.querySelector(".pc-photo-count")).toBeNull();
  });
});

describe("SegmentBody 产出视频播放", () => {
  it("点击播放徽标开灯箱播放器", () => {
    render(
      <ProjectCanvasContext.Provider value={makeCtx({ segments: [segmentRow] })}>
        <SegmentBody {...makeNodeProps("segment:seg1", "segment")} />
      </ProjectCanvasContext.Provider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "播放产出视频" }));
    const lightbox = document.querySelector(".image-lightbox");
    expect(lightbox).not.toBeNull();
    expect(lightbox?.getAttribute("aria-label")).toBe("产出视频");
  });

  it("封面本身不是按钮（单击不抢节点的双击进详情手势）", () => {
    render(
      <ProjectCanvasContext.Provider value={makeCtx({ segments: [segmentRow] })}>
        <SegmentBody {...makeNodeProps("segment:seg1", "segment")} />
      </ProjectCanvasContext.Provider>,
    );
    expect(document.querySelector(".pc-seg-thumb")?.tagName).toBe("DIV");
    // 封面上唯一的可聚焦控件是播放徽标
    expect(document.querySelectorAll(".pc-seg-thumb button").length).toBe(1);
  });

  it("文件缺失的产出：播放徽标禁用，不进入灯箱", () => {
    const missing = { ...segmentRow, asset: { ...segmentRow.asset!, missing: true } };
    render(
      <ProjectCanvasContext.Provider value={makeCtx({ segments: [missing] })}>
        <SegmentBody {...makeNodeProps("segment:seg1", "segment")} />
      </ProjectCanvasContext.Provider>,
    );
    const badge = screen.getByRole("button", { name: "播放产出视频" });
    expect((badge as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(badge);
    expect(document.querySelector(".image-lightbox")).toBeNull();
  });
});

describe("剧本/提示词纸片滚轮隔离（WheelGate）", () => {
  it("提示词纸片正文滚轮不冒泡到画布（不缩放）", () => {
    const ctx = makeCtx({
      promptPhs: [{ id: "ph1", promptId: "pm1", x: 0, y: 0 }],
      prompts: [{ id: "pm1", file_path: "prompts/pm1.txt", title: "提示词", category: "", content: "正文".repeat(80), created_at: "", updated_at: "" }],
    });
    const canvasWheel = vi.fn();
    const { container } = render(
      <ProjectCanvasContext.Provider value={ctx}>
        <div onWheel={canvasWheel}>
          <PromptPaperBody {...makeNodeProps("prompt:ph1", "promptPaper")} />
        </div>
      </ProjectCanvasContext.Provider>,
    );
    const paper = container.querySelector(".pc-prompt-text")!;
    fireEvent.wheel(paper);
    expect(canvasWheel).not.toHaveBeenCalled();
  });

  it("剧本纸片滚轮不冒泡到画布（不缩放）", () => {
    const ctx = makeCtx({ scriptPhs: [{ id: "s1", path: "scripts/28-塔门短剧15s.txt" }] });
    const canvasWheel = vi.fn();
    const { container } = render(
      <ProjectCanvasContext.Provider value={ctx}>
        <div onWheel={canvasWheel}>
          <ScriptPaperBody {...makeNodeProps("script:s1", "scriptPaper")} />
        </div>
      </ProjectCanvasContext.Provider>,
    );
    const paper = container.querySelector(".pc-info-script")!;
    fireEvent.wheel(paper);
    expect(canvasWheel).not.toHaveBeenCalled();
  });
});
