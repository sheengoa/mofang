// 浏览器验证专用内存后端——剪切板/快捷输入/资源域与通用命令分派。自
// dev/tauriMock.ts 零改动拆分（2026-11-14，守卫规则 27 行数上限），数据与
// 事件通道见 ./db，媒体合成与 AI 生成模拟见 ./media。

import { VIDEO_EXTENSIONS } from "../../domain/mediaKind";
import { clone, libraryRoot, mockEmit, MOCK_NOT_HANDLED, ts } from "./db";

// ── 分组树（浏览器内存账本）：保存面板「面板内新建分组」链路的创建
// 后重拉可断言；与资源记录无联动（mock 资源记录的 resource_group 静态）。 ──
interface MockFolder {
  name: string;
  path: string;
  count: number;
  children: MockFolder[];
}
const mockGroupRoots: MockFolder[] = [
  { name: "scripts", path: "scripts", count: 1, children: [] },
  {
    name: "segments",
    path: "segments",
    count: 2,
    children: [{ name: "第一集", path: "segments/第一集", count: 1, children: [] }],
  },
];
const mockGroupsFind = (path: string): MockFolder | null => {
  let level = mockGroupRoots;
  let prefix = "";
  let found: MockFolder | null = null;
  for (const seg of path.split("/")) {
    prefix = prefix ? `${prefix}/${seg}` : seg;
    found = level.find((f) => f.path === prefix) ?? null;
    if (!found) return null;
    level = found.children;
  }
  return found;
};
const mockGroupsInsert = (path: string) => {
  let level = mockGroupRoots;
  let prefix = "";
  for (const seg of path.split("/")) {
    prefix = prefix ? `${prefix}/${seg}` : seg;
    let node = level.find((f) => f.path === prefix) ?? null;
    if (!node) {
      node = { name: seg, path: prefix, count: 0, children: [] };
      level.push(node);
    }
    level = node.children;
  }
};
const mockGroupsTree = () => [
  // 未分组根（库根直放文件区）与顶级分组同层数组——与真实后端结构一致
  {
    name: "",
    path: "",
    count: 3,
    children: [] as MockFolder[],
  },
  ...mockGroupRoots.map((root) => clone(root)),
];

// 详情页内联编辑的内存补丁：update_clipboard_record_content 写这里，
// list_clipboard_records / get_clipboard_record_content 读取时应用。
const clipboardContentPatches = new Map<string, string>();
// 资源标签内存态（recordId → 标签名）：种子挂库根的视频记录——刻意不碰
// scripts 分组（滚动锚点 e2e 依赖「组内卡片同构等高、整列高度首帧确定」
// 的前提，异构标签行会把渲染化残差尾部推过容差线，实测 error=102.6 vs
// ±100px），也不碰批量深滚卡（同前提）。过滤/详情/批量三条标签 e2e 链路
// 以该记录与新打标签覆盖。目录计数由映射实时推导（list_all_tags case 处）。
const mockRecordTags = new Map<string, string[]>();
const mockTagCatalog = new Set<string>(["素材"]);
mockRecordTags.set("rec-video-1", ["素材"]);
// 转写模型下载态（会话内持久）：transcription_model_status / _download
// 两 case 共用——status 必须反映本会话下载结果（见 transcription 域注释）。
const mockTranscribeDownloaded = new Set<string>(["small"]);
// 标签输入归一化（trim / 去空 / 小写键去重），非法输入回 null。
function normalizeMockTags(raw: unknown): string[] | null {
  if (!Array.isArray(raw)) return null;
  const out: string[] = [];
  const seen = new Set<string>();
  for (const item of raw) {
    const name = String(item ?? "").trim();
    if (!name) continue;
    const key = name.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      out.push(name);
    }
  }
  return out;
}
// 清退失去引用的目录项（set/remove 后调用；目录只剩未用种子由 list 侧补零）。
function pruneMockTagCatalog(): void {
  const used = new Set<string>();
  for (const tags of mockRecordTags.values()) {
    for (const name of tags) used.add(name.toLowerCase());
  }
  for (const name of [...mockTagCatalog]) {
    if (!used.has(name.toLowerCase())) mockTagCatalog.delete(name);
  }
}
// 快捷输入文本短语的正文补丁（详情页内联编辑 → update_phrase）。
const phraseContentPatches = new Map<string, string>();
// 新建窗口 save_stash_record 的内存账本：保存的记录 prepend 进列表，
// 浏览器验证「保存 → 剪切板页/已有内容可见」链路（真实后端走 SQLite）。
// 形状与 list_clipboard_records 的静态载荷对齐（资源字段按需缺省）。
interface MockRecord {
  id: string;
  type: "text" | "link" | "image" | "file";
  content: string;
  source_app: string;
  created_at: string;
  has_images?: boolean;
  storage_mode?: string;
  attachments?: string[];
  resource_path?: string;
  resource_kind?: string;
  resource_group?: string | null;
  resource_folder?: string | null;
}
const stashSavedRecords: MockRecord[] = [];
// mock 文本文件正文账本：read_resource_text_detail/preview 按路径末段取
// 正文（与真实后端「正文在文件里」同构），资源搜索的文件正文匹配、
// save_stash_record 保存/编辑回写也走这里——编辑保存后重开下拉再选中
// 即见新正文，模拟真实库内文件被覆盖。
const mockTextFileBodies = new Map<string, string>([
  [
    "登录页分镜.md",
    // 带图片/附件引用的落盘形态（写端 render_resource_markdown 同款格式）：
    // 详情页图文混排渲染回归用（浏览器无 media server，图片走失败兜底占位）。
    "登录页分镜提示词：\n开场：地铁站台晨光逆光剪影，手持跟拍。![截图 1](.copy-creator/attachments/tx/image-1.png)\n中段：产品特写与人物视线交互，浅景深。[附件 1](.copy-creator/attachments/tx/参考材料.zip)\n收尾：logo 定帧 + 关注引导。",
  ],
  ["第一集剧本.txt", "第一集剧本：\n第一场：地铁站——小雨在末班车驶离后奔下台阶。\n第二场：天台——回声渐弱，只剩风。"],
  ["copy-creator-fresh.txt", "产品文案初稿：三秒钩子直击痛点，第二段给反差证据，尾帧引导关注。"],
]);

const mockTextFileBody = (path: string): string => {
  if (!path) return "";
  const name = path.replace(/\\/g, "/").split("/").pop() ?? "";
  return mockTextFileBodies.get(name) ?? "";
};

// e2e 深滚数据开关：URL ?mockBulkRecords=40 时向两类记录各注入 N 条批量
// 填充——剪切板 database 文本记录 + scripts 分组资源记录。静态载荷条数
// 撑不出滚动深度，径向菜单滚动锚点的 e2e（换视图归零/等待期污染）依赖
// 真实可滚列表；上限 500 防手滑注入崩页面。
const mockBulkRecords = (() => {
  try {
    const raw = Number(new URLSearchParams(window.location.search).get("mockBulkRecords"));
    return Number.isFinite(raw) && raw > 0 ? Math.min(Math.floor(raw), 500) : 0;
  } catch {
    return 0;
  }
})();

// http(s) 静态字节 → base64（mock 库根即 vite 静态目录）。取不到回兜底
// 资产 mock-image.png 字节——缩略图与编辑回填原图都总有画面可看。
// 响应必须过图片魔数校验才算命中：vite dev 对未收录路径会以 200 回
// SPA fallback 的 index.html（曾把 HTML 字节包进 data:image/png 造成
// 缩略恒破图小图标），非图片字节一律视作未命中转兜底。
const IMAGE_MAGIC: number[][] = [
  [0x89, 0x50, 0x4e, 0x47], // PNG
  [0xff, 0xd8], // JPEG
  [0x47, 0x49, 0x46], // GIF
  [0x52, 0x49, 0x46, 0x46], // RIFF（WebP）
];

function fetchStaticBytesAsBase64(url: string): Promise<string> {
  const fetchBase64 = async (target: string) => {
    const res = await fetch(target);
    if (!res.ok) throw new Error(String(res.status));
    const bytes = new Uint8Array(await res.arrayBuffer());
    const isImage = IMAGE_MAGIC.some((magic) =>
      magic.every((byte, index) => bytes[index] === byte),
    );
    if (!isImage) throw new Error("non-image bytes");
    let binary = "";
    for (let i = 0; i < bytes.length; i += 1) binary += String.fromCharCode(bytes[i]);
    return btoa(binary);
  };
  return fetchBase64(url).catch(() => fetchBase64(`${libraryRoot}/mock-image.png`));
}
// 新建窗口「已有内容」可编辑链路的静态资源文本记录：模块级可变数组，
// save_stash_record 编辑分支按 id 直接回写（浏览器验证编辑保存后重选
// 可见新正文；普通静态载荷每次重建无法承载更新）。
const stashPromptRecords: MockRecord[] = [
  {
    id: "rec-prompt-md-1",
    type: "file",
    content: `${libraryRoot}/分镜提示词/登录页分镜.md`,
    source_app: "mock",
    created_at: ts(),
    storage_mode: "resource",
    // 附件与 md 引用一一对应（图片在前文件在后）：编辑回填走引用反解
    // 分支（resolveStashEditSource）的浏览器验证靶子。
    attachments: [
      `${libraryRoot}/.copy-creator/attachments/tx/image-1.png`,
      `${libraryRoot}/.copy-creator/attachments/tx/参考材料.zip`,
    ],
    resource_path: `${libraryRoot}/分镜提示词/登录页分镜.md`,
    resource_kind: "text",
    resource_group: "分镜提示词",
    resource_folder: "分镜提示词",
  },
  {
    id: "rec-prompt-fresh-1",
    type: "text",
    content: "产品文案初稿：三秒钩子直击痛点，第二段给反差证据，尾帧引导关注。",
    source_app: "mock",
    created_at: ts(),
    storage_mode: "resource",
    resource_path: `${libraryRoot}/copy-creator-fresh.txt`,
    resource_group: null,
    resource_folder: null,
  },
];

export function handleClipboardCommands(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    // ── 资源域与通用命令（画布链路会碰到的） ──
    case "get_resource_library_path":
      return libraryRoot;
    case "get_storage_path":
      // 存储根目录与资源库根同义（mock 记录的相对路径都拼在它下面）。
      return libraryRoot;
    case "trash_items_count":
      // mock 无回收站写入路径（删除即彻底删除），计数恒 0。
      return 0;
    case "get_media_server_origin":
      // 浏览器 mock 无回环媒体服务：返回确定结构让 resolveResourceMediaUrl
      // 走完正常链路，产出 /media?… 地址 404 后由各媒体组件的占位/回退
      // 兜底（与真实后端不可用时同语义）；卡片缩略图仍走 fetch 静态资产
      // 的真预览（见 get_resource_file_thumbnail）。
      return { origin: window.location.origin, token: "mock" };
    case "get_clipboard_record_content":
      // 剪切板详情视图全文 / 编辑底稿（列表载荷是截断预览）。先查内联
      // 编辑补丁，再查新建窗口保存的账本记录，最后回退静态底稿。
      return clipboardContentPatches.get(String(args?.id ?? ""))
        ?? stashSavedRecords.find((record) => record.id === args?.id)?.content
        ?? "这是 mock 记录的完整正文：\n第一行——剪切板详情视图渲染验证。\n第二行——可全选复制。";
    case "update_clipboard_record_content": {
      // 详情页内联编辑的保存通道：mock 用内存补丁承载，重拉列表即可见
      // 更新（与真实后端的 DB 写入同语义）。
      clipboardContentPatches.set(String(args?.id ?? ""), String(args?.content ?? ""));
      return "";
    }
    case "read_clipboard_text_preview":
    case "read_quick_input_text_preview":
      // 文件承载文本的正文预览（卡片文本预览与查看弹窗共用管线）。
      return "文件承载的 mock 正文：\n第一场：地铁站——小雨在末班车驶离后奔下台阶。\n第二场：天台——回声渐弱，只剩风。";
    case "list_clipboard_records": {
      // 供「从资源库选文件」浮层挑选：剧本文件（挂剧本链路验证）、视频
      // （视频首帧/尾帧节点选片，2026-11-01）、图片与音频（类型过滤与
      // 音频保存/预览链路验证，2026-11-02——浮层按节点类型白名单过滤后
      // 各节点只见自己吃得掉的类型）。resourceGroup 过滤与后端同语义：
      // ""=库根未分组，路径=该分组含子级。
      const mockRecords: MockRecord[] = [
        {
          id: "rec-script-1",
          type: "file",
          content: `${libraryRoot}/scripts/第一集剧本.txt`,
          source_app: "mock",
          created_at: ts(),
          storage_mode: "resource",
          resource_path: `${libraryRoot}/scripts/第一集剧本.txt`,
          resource_kind: "text",
          resource_group: null,
        },
        {
          id: "rec-video-1",
          type: "file",
          // 指向可真实播放的 vite 静态视频（浏览器 mock 里 <video> 有真
          // 画面，视频工具节点的预览/钳制播放才可验证）。
          content: `${libraryRoot}/mock-clip.mp4`,
          source_app: "mock",
          created_at: ts(),
          storage_mode: "resource",
          resource_path: `${libraryRoot}/mock-clip.mp4`,
          resource_kind: "video",
          resource_group: null,
        },
        {
          id: "rec-image-1",
          type: "file",
          content: `${libraryRoot}/mock-image.png`,
          source_app: "mock",
          created_at: ts(),
          storage_mode: "resource",
          resource_path: `${libraryRoot}/mock-image.png`,
          resource_kind: "image",
          resource_group: null,
        },
        {
          id: "rec-audio-1",
          type: "file",
          content: `${libraryRoot}/mock-tone.wav`,
          source_app: "mock",
          created_at: ts(),
          storage_mode: "resource",
          resource_path: `${libraryRoot}/mock-tone.wav`,
          resource_kind: "audio",
          resource_group: null,
        },
        // ── 剪切板页卡片网格可视化验证的 database 记录（资源记录被
        // 「全部」视图排除，剪切板列表必须另有 database 载荷）──
        {
          id: "clip-text-1",
          type: "text",
          content: "第一条剪切板文本记录：卡片网格与查看弹窗验证用。",
          source_app: "Chrome",
          created_at: ts(),
        },
        {
          id: "clip-text-2",
          type: "text",
          content: "多行文本记录\n第二行\n第三行\n第四行\n第五行\n第六行\n第七行——超六行走摘要截断。",
          source_app: "VSCode",
          created_at: ts(),
        },
        {
          id: "clip-link-1",
          type: "link",
          content: "https://example.com/articles/卡片化验证",
          source_app: "Chrome",
          created_at: ts(),
        },
        {
          id: "clip-image-1",
          type: "image",
          content: `${libraryRoot}/mock-image.png`,
          source_app: "截图工具",
          created_at: ts(),
        },
        {
          id: "clip-file-video",
          type: "file",
          content: `${libraryRoot}/mock-clip.mp4`,
          source_app: "文件管理器",
          created_at: ts(),
        },
        {
          id: "clip-file-audio",
          type: "file",
          content: `${libraryRoot}/mock-tone.wav`,
          source_app: "音乐播放器",
          created_at: ts(),
        },
        {
          id: "clip-text-3",
          type: "text",
          content: "开场钩子：前 3 秒抛出反差疑问——「为什么你的素材库永远找不到那条素材？」，让用户停下来。",
          source_app: "剪映",
          created_at: ts(),
        },
        {
          id: "clip-text-4",
          type: "text",
          content: "分镜提示词：地铁站台，晨光逆光剪影，手持跟拍，浅景深，电影感调色，16mm 胶片颗粒。",
          source_app: "豆包",
          created_at: ts(),
        },
        {
          id: "clip-text-5",
          type: "text",
          content: "Opening hook: What if your entire asset library could fit in one search box?",
          source_app: "Notion",
          created_at: ts(),
        },
        {
          id: "clip-link-2",
          type: "link",
          content: "https://example.com/inspiration/分镜参考合集",
          source_app: "Chrome",
          created_at: ts(),
        },
        {
          id: "clip-link-3",
          type: "link",
          content: "https://example.com/tools/ai-video-workflow",
          source_app: "Chrome",
          created_at: ts(),
        },
      ];
      // 批量填充（e2e 深滚靶子）：database 记录进剪切板页/剪藏 tab，资源
      // 记录按 resource_path 目录归入 scripts 分组（分组过滤按路径推导，
      // 与上方 group 过滤逻辑同一口径）。
      if (mockBulkRecords > 0) {
        for (let n = 1; n <= mockBulkRecords; n += 1) {
          mockRecords.push({
            id: `clip-bulk-db-${n}`,
            type: "text",
            content: `批量滚动填充 DB-${n}：滚动锚点 e2e 深滚靶子，位置感可知。`,
            source_app: "Bulk",
            created_at: ts(),
          });
          mockRecords.push({
            id: `clip-bulk-res-${n}`,
            type: "file",
            content: `${libraryRoot}/scripts/bulk-滚动填充-${n}.txt`,
            source_app: "Bulk",
            created_at: ts(),
            storage_mode: "resource",
            resource_path: `${libraryRoot}/scripts/bulk-滚动填充-${n}.txt`,
            resource_kind: "text",
            resource_group: "scripts",
          });
        }
      }
      const group = typeof args?.resourceGroup === "string" ? args.resourceGroup : null;
      // category 分流与后端同语义：resources=仅资源记录，其余=仅非资源
      // （此前 mock 恒回全量混合载荷，靠前端二次过滤兜底）。
      const category = typeof args?.category === "string" ? args.category : "all";
      // 关键词过滤与后端同语义（正文/路径/文件正文/标签名子串，大小写
      // 不敏感——标签名进搜索与真实后端 resource_row_matches_query 对齐，
      // 资源页/径向菜单/Ctrl+K 三入口的「按标签命中」e2e 都依赖它）。
      // 文件正文经 mockTextFileBodies 模拟。
      const query = typeof args?.search === "string" ? args.search.trim().toLowerCase() : "";
      // 标签过滤（大小写不敏感精确匹配）与后端同语义。
      const tagFilter = typeof args?.tag === "string" ? args.tag.trim().toLowerCase() : "";
      const patched = [...stashSavedRecords, ...stashPromptRecords, ...mockRecords].map((record) => {
        const withPatch = clipboardContentPatches.has(String(record.id))
          ? { ...record, content: clipboardContentPatches.get(String(record.id))! }
          : record;
        return { ...withPatch, tags: mockRecordTags.get(String(record.id)) ?? [] };
      });
      return patched
        .filter((record) => category === "resources"
          ? record.storage_mode === "resource"
          : record.storage_mode !== "resource")
        .filter((record) => {
          if (tagFilter && !(record.tags ?? []).some((name) => name.toLowerCase() === tagFilter)) {
            return false;
          }
          return true;
        })
        .filter((record) => {
          if (!query) return true;
          const tagHit = (record.tags ?? []).some((name) => name.toLowerCase().includes(query));
          return (
            tagHit ||
            [record.content, record.resource_path ?? "", mockTextFileBody(record.resource_path ?? record.content)]
              .some((field) => field.toLowerCase().includes(query))
          );
        })
        .filter((record) => {
          if (group === null) return true;
          // database 记录无库内路径，分组过滤只作用于资源记录。
          const resourcePath = record.resource_path;
          if (!resourcePath) return false;
          const prefix = `${libraryRoot}/`;
          if (!resourcePath.startsWith(prefix)) return false;
          const dir = resourcePath
            .slice(prefix.length)
            .replace(/[^\\/]+$/, "")
            .replace(/[\\/]+$/, "");
          if (group === "") return dir === "";
          return dir === group || dir.startsWith(`${group}/`) || dir.startsWith(`${group}\\`);
        });
    }
    case "get_image_thumbnail":
    case "get_resource_file_thumbnail": {
      // 浏览器 mock 的真预览：mock 库根即 vite 静态目录（mock/db.ts 的
      // libraryRoot），图片缩略图命令直接取原文件字节转 base64，列表与
      // 选择浮层的图片行因此有真画面可看（此前恒回空串 → 空 data URL
      // 永远裂图）。调用方自 2026-12-05 按 image/jpeg 包 data URL（真实
      // 后端恒回 JPEG）；mock 原样回静态字节，MIME 不符由浏览器按内容
      // 嗅探兜住。非 http 路径或取不到回空串，走「无预览」占位回退，与后端
      // 解不动格式的语义一致。视频封面帧不在此列：load_resource_video_
      // poster 会被包成 image/jpeg，字节错配必裂图，现场抽帧已可用。
      // 粘贴提示路径（mock-assets/<粘贴文件名>）不指向真实文件：404 兜
      // 底回 mock-image.png 字节，粘贴图片的标记缩略有真画面。
      const thumbPath = String(args?.path ?? "");
      if (!/^https?:/i.test(thumbPath)) return "";
      return fetchStaticBytesAsBase64(thumbPath);
    }
    case "get_image_base64": {
      // 编辑回填图片记录的原图读取（真实后端：直读管理目录内图片字节转
      // base64）。与缩略图 mock 同机制，404 兜底 mock-image.png——回填
      // 的图片标记缩略不再裂图。
      const imagePath = String(args?.path ?? "");
      if (!/^https?:/i.test(imagePath)) return "";
      return fetchStaticBytesAsBase64(imagePath);
    }
    case "load_resource_video_poster":
      return "";
    case "read_resource_text_preview":
    case "read_resource_text_detail":
    case "read_text_file_content": {
      // 按路径末段取正文账本（未收录路径回退通用样例）——文件承载文本
      // 资源选中编辑的正文回填与保存后重读都依赖它。
      const body = mockTextFileBody(String(args?.path ?? ""));
      return {
        content: body || "第一场：地铁站\n小雨在末班车驶离后奔下台阶，身后传来金属撞击的回响……",
        truncated: false,
      };
    }
    case "open_resource_file":
    case "reveal_resource_file":
    case "open_external_url":
    case "save_resource_video_poster":
    case "set_setting":
    case "set_settings_batch":
    case "hide_radial_menu":
      // 径向菜单 Esc/失焦收起（mockStrict 下不补会以未模拟命令 reject，
      // e2e 的 Esc 两段式场景依赖此命令干净兑现）；浏览器无窗口可停泊。
      return null;
    case "select_backup_folder":
      // 浏览器无原生目录对话框：回固定演示路径（真机走系统对话框）。
      return "/mock/mofang-backups";
    case "select_backup_save_path":
    case "select_backup_zip_path":
      // 浏览器无原生保存/选择对话框：回固定演示文件路径（含 .age 形态
      // 的入参对 mock 无意义——预览/导入分支直接返回成功样例）。
      return "/mock/mofang-backup.zip";
    case "export_backup":
      // 导出：回打包条数（真机加密与否对前端契约无差别——文件名 .age
      // 追加发生在后端内部）。
      return 3;
    case "preview_backup":
      // 概要：与真机 BackupManifest 同构；password 参数（加密备份解密）
      // 在 mock 里无实际密文可验，直接出清单。
      return {
        format_version: 1,
        app_version: "0.1.10",
        exported_at: new Date().toISOString(),
        includes_library: false,
        library_path: "",
        table_counts: { clipboard_records: 15, phrases: 4, phrase_groups: 2 },
      };
    case "import_backup":
      // 导入：回「无缺失文件」的巡检结果（BackupSection 依赖 missing_files
      // 数组长度展示提示），与真机成功路径同构。
      return { restore_dir: "/mock/restore-1", library_restored_to: null, missing_files: [] };
    case "open_backup_folder":
      // 浏览器无文件管理器可开：干净兑现为 no-op。
      return null;
    case "run_auto_backup_now":
      // 「立即备份一次」试跑：回打包条数并广播完成事件——BackupSection
      // 监听 auto-backup-changed 刷新「上次自动备份」显示，与真机
      // emit 链路一致（时间戳本体走 get_setting，mock 返回空串见空态）。
      mockEmit("auto-backup-changed", null);
      return 3;
    case "validate_autostart":
      return { enabled: false, file_exists: false, path_correct: true, message: "" };
    case "is_autostart_enabled":
    case "set_autostart":
      return false;
    case "get_quick_input_file_limit":
      return 10485760;
    case "get_setting":
      return "";
    case "list_all_settings":
      // 全量设置表（对齐 settingsStore.loadAll 的读取字段）：mock 返回空
      // 会让 store 读 theme 报 TypeError 并每分钟重试刷屏，这里给一份
      // 缺省值齐整的表（与真实后端的 SQLite settings 表同构）。
      return {
        theme: "system",
        language: "zh-CN",
        clipboard_retention: "1month",
        shortcut_key: "",
        shortcut_radial: "",
        shortcut_clipboard_create: "",
        shortcut_screenshot: "Ctrl+Shift+A",
        screenshot_default_action: "save",
        screenshot_default_group: "",
        screenshot_pin_opacity: "80",
        radial_menu_enabled: "1",
        radial_menu_scale: "1",
        paste_left_click: "normal",
        content_sort: "",
        ai_proxy: "",
      };
    case "project_search":
      return [];
    case "list_resource_groups":
      // 「从资源库选文件」浮层与保存面板的分组树：mock 库里 scripts/、
      // segments/ 两个顶级分组（与上方资源路径对应，segments 带一层子级
      // 供折叠树/记忆链路验证），根下另有三个直放文件（视频/图片/音频），
      // 首项固定为「未分组」空路径根；面板内新建分组经 mockGroupsInsert
      // 落进同一棵树（创建后重拉即可见）。
      return mockGroupsTree();
    case "create_resource_group": {
      // 面板内新建分组（保存目标面板）：多级路径自动补建父级，重名报错
      // 与后端同语义。
      const path = String(args?.name ?? "").replace(/[\\/]+/g, "/").replace(/^\/|\/$/g, "");
      if (!path) throw new Error("分组名称不能为空");
      if (mockGroupsFind(path)) throw new Error("分组已存在");
      mockGroupsInsert(path);
      return { name: path, count: 0 };
    }

    // ── 快捷输入（卡片化可视化验证的最小数据集） ──
    case "list_phrase_groups":
      return [
        { id: "pg-1", name: "日常话术", sort_order: 0, created_at: ts(), updated_at: ts() },
        { id: "pg-2", name: "素材引用", sort_order: 1, created_at: ts(), updated_at: ts() },
      ];
    case "list_all_phrases":
    case "list_phrases": {
      // 覆盖卡片各预览分支：纯文本 / 多行话术（占位符）/ 图片文件 /
      // 文本文件。list_phrases 按 group_id 过滤（空数组兜底其它分组）。
      const phrases = [
        {
          id: "ph-1", group_id: "pg-1", title: "开场白",
          content: phraseContentPatches.get("ph-1") ?? "您好，我是验证助手，这条话术用于卡片文本预览。",
          input_type: "text", source_path: "", file_size: 0,
          sort_order: 0, created_at: ts(), updated_at: ts(),
          group_name: "日常话术", last_used_at: ts(), use_count: 3,
        },
        {
          id: "ph-2", group_id: "pg-1", title: "排期模板",
          content: "本批交付时间：{{date}} {{time}}\n占位符在粘贴时由后端展开，卡片原样展示。",
          input_type: "text", source_path: "", file_size: 0,
          sort_order: 1, created_at: ts(), updated_at: ts(),
          group_name: "日常话术", last_used_at: ts(), use_count: 7,
        },
        {
          id: "ph-3", group_id: "pg-2", title: "示例形象图",
          content: `${libraryRoot}/mock-image.png`,
          input_type: "file", source_path: `${libraryRoot}/mock-image.png`, file_size: 102400,
          sort_order: 2, created_at: ts(), updated_at: ts(),
          group_name: "素材引用", last_used_at: ts(), use_count: 1,
        },
        {
          id: "ph-4", group_id: "pg-2", title: "剧本片段",
          content: `${libraryRoot}/scripts/第一集剧本.txt`,
          input_type: "file", source_path: `${libraryRoot}/scripts/第一集剧本.txt`, file_size: 2048,
          sort_order: 3, created_at: ts(), updated_at: ts(),
          group_name: "素材引用", last_used_at: ts(), use_count: 0,
        },
        {
          id: "ph-5", group_id: "pg-1", title: "售后安抚",
          content: "抱歉给您带来不便，这边马上为您优先处理，处理结果会第一时间同步给您。",
          input_type: "text", source_path: "", file_size: 0,
          sort_order: 4, created_at: ts(), updated_at: ts(),
          group_name: "日常话术", last_used_at: ts(), use_count: 5,
        },
        {
          id: "ph-6", group_id: "pg-1", title: "直播口播",
          content: "喜欢的姐妹把「想要」打在公屏上，我看看人数安排福利。",
          input_type: "text", source_path: "", file_size: 0,
          sort_order: 5, created_at: ts(), updated_at: ts(),
          group_name: "日常话术", last_used_at: ts(), use_count: 12,
        },
        {
          id: "ph-7", group_id: "pg-1", title: "Follow-up DM",
          content: "Thanks for reaching out! Here is the workflow doc you asked for — sent on {{date}}.",
          input_type: "text", source_path: "", file_size: 0,
          sort_order: 6, created_at: ts(), updated_at: ts(),
          group_name: "日常话术", last_used_at: ts(), use_count: 2,
        },
        {
          id: "ph-8", group_id: "pg-2", title: "示例音效",
          content: `${libraryRoot}/mock-tone.wav`,
          input_type: "file", source_path: `${libraryRoot}/mock-tone.wav`, file_size: 88320,
          sort_order: 7, created_at: ts(), updated_at: ts(),
          group_name: "素材引用", last_used_at: ts(), use_count: 1,
        },
      ];
      const patchedPhrases = phrases.map((p) =>
        phraseContentPatches.has(p.id) ? { ...p, content: phraseContentPatches.get(p.id)! } : p,
      );
      if (cmd === "list_phrases") {
        const groupId = String(args?.groupId ?? "");
        return patchedPhrases.filter((p) => p.group_id === groupId);
      }
      return patchedPhrases;
    }
    case "update_phrase": {
      // 快捷输入详情页内联编辑的保存通道：内存补丁承载正文更新。
      phraseContentPatches.set(String(args?.id ?? ""), String(args?.content ?? ""));
      return "";
    }

    // ── 上传链路（详情窗口「上传文件」）：选本机文件 → 复制入库 ──
    case "select_resource_trace_file":
      return { path: `${libraryRoot}\\scripts\\第一集剧本.txt` };
    case "import_resource_file":
      return { file_path: "scripts/第一集剧本.txt", kind: "text", name: "第一集剧本.txt" };

    // ── 资源标签（mock 内存态）：recordId → 标签名数组，目录由当前
    // 映射实时推导计数。种子只挂库根视频记录（rec-video-1 →「素材」，见
    // 文件头 mockRecordTags 声明处的滚动锚点前提说明）；写命令真实变更
    // 映射，标签过滤下拉与详情/批量打标在浏览器里是活的。
    case "list_all_tags": {
      const counts = new Map<string, number>();
      for (const tags of mockRecordTags.values()) {
        for (const name of tags) counts.set(name, (counts.get(name) ?? 0) + 1);
      }
      for (const name of mockTagCatalog) {
        if (!counts.has(name)) counts.set(name, 0);
      }
      return [...counts]
        .sort((a, b) => a[0].localeCompare(b[0]))
        .map(([name, count]) => ({ name, count }));
    }
    case "get_record_tags":
      return mockRecordTags.get(String(args?.recordId ?? "")) ?? [];
    case "set_record_tags": {
      const id = String(args?.recordId ?? "");
      const names = normalizeMockTags(args?.tags);
      if (names === null) return [];
      if (names.length > 0) mockRecordTags.set(id, names);
      else mockRecordTags.delete(id);
      for (const name of names) mockTagCatalog.add(name);
      pruneMockTagCatalog();
      return names;
    }
    case "add_record_tags": {
      const id = String(args?.recordId ?? "");
      const incoming = normalizeMockTags(args?.tags);
      if (incoming === null) return [];
      const merged = [...(mockRecordTags.get(id) ?? [])];
      for (const name of incoming) {
        if (!merged.some((existing) => existing.toLowerCase() === name.toLowerCase())) {
          merged.push(name);
        }
      }
      mockRecordTags.set(id, merged);
      for (const name of merged) mockTagCatalog.add(name);
      return merged;
    }
    case "remove_record_tag": {
      const id = String(args?.recordId ?? "");
      const target = String(args?.tag ?? "").trim().toLowerCase();
      const remaining = (mockRecordTags.get(id) ?? []).filter(
        (name) => name.toLowerCase() !== target,
      );
      if (remaining.length > 0) mockRecordTags.set(id, remaining);
      else mockRecordTags.delete(id);
      pruneMockTagCatalog();
      return remaining;
    }
    case "rename_tag":
    case "delete_tag":
      // 管理面（重命名/删除标签）V1 mock 不支持变更：返回成功但映射不动。
      return null;

    case "find_duplicate_image_groups": {
      // 重复图审查模拟（2026-12-04）：一组完全相同（minDistance 0）+
      // 一组相似（minDistance 4），条目路径用 mock 图片（缩略图经 ResourceImage
      // 直出）；阈值只影响回显数字，不改变 canned 分组。
      const img = (name: string) => `${libraryRoot}/${name}`;
      const item = (id: string, name: string) => ({
        id,
        title: name,
        path: img(name),
        createdAt: ts(),
      });
      return {
        groups: [
          {
            minDistance: 0,
            items: [item("dup-exact-1", "mock-image.png"), item("dup-exact-2", "mock-image.png")],
          },
          {
            minDistance: 4,
            items: [
              item("dup-sim-1", "mock-image-2.png"),
              item("dup-sim-2", "mock-image-3.png"),
              item("dup-sim-3", "mock-image-4.png"),
            ],
          },
        ],
        hashedTotal: 42,
        skippedInvalid: 2,
        threshold: Number(args.threshold ?? 5),
      };
    }

    // ── 视频预览授权（编辑器未保存视频走媒体服务白名单）：浏览器无媒体
    // 服务（资产经 vite 直出），授权登记即无操作。
    case "canvas_authorize_media":
      return null;

    // ── 新建窗口：粘贴文件与保存（文字 + 图片 + 文件一体一条）──
    case "read_clipboard_file_paths": {
      // 浏览器验证粘贴文件链路：资源管理器复制文件后 Ctrl+V，编辑器把
      // webview 事件能看到的粘贴文件名作为 hintNames 传入（真实后端忽略
      // 该参数，经 arboard 读 CF_HDROP）——mock 按名回显路径，粘贴什么
      // 就出什么标记；图片扩展名同样回原名路径（缩略图经 mock 缩略命令
      // 的兜底资产出真画面）。无提示（clipboardData 全空的兜底通道）回
      // 退固定样例两条。
      const hints = Array.isArray(args?.hintNames)
        ? (args!.hintNames as unknown[]).map(String).filter((name) => name.trim())
        : [];
      if (hints.length === 0) {
        return [
          `${libraryRoot}/mock-assets/产品需求说明.pdf`,
          `${libraryRoot}/mock-assets/素材包.zip`,
        ];
      }
      return hints.map((name) => {
        const extension = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1).toLowerCase() : "";
        // 视频扩展名映射到可播放的静态资产（浏览器预览灯箱有真画面）。
        if (VIDEO_EXTENSIONS.has(extension)) {
          return `${libraryRoot}/mock-clip.mp4`;
        }
        return `${libraryRoot}/mock-assets/${name.replace(/[\\/]/g, "_")}`;
      });
    }
    case "get_stash_record_images": {
      // 编辑回填/预览分段取附件：按 id 返回该记录的全量 attachments
      // （图片在前文件在后，消费端按正文图片占位数拆分），无记录回空。
      // 提示词静态记录同在可编辑列表，一并可查。
      const record = stashSavedRecords.find((item) => item.id === args?.id)
        ?? stashPromptRecords.find((item) => item.id === args?.id);
      return Array.isArray(record?.attachments) ? (record!.attachments as string[]) : [];
    }
    case "save_stash_record": {
      // 与真实后端同语义：一次保存整体一条记录——正文（含 [Image #N]/
      // [File #N] 字面占位）+ attachments（图片在前文件在后）；资源模式
      // 附加 resource_path/group 指向 mock 库内 md。带 id 走编辑更新：
      // 正文/附件/分组回写，资源模式名称留空保持原 resource_path、非空
      // 改文件名主干（与真实后端编辑分支同语义）。
      const content = String(args?.content ?? "").trim();
      const images = Array.isArray(args?.images) ? (args!.images as unknown[]).map(String) : [];
      const videos = Array.isArray(args?.videos) ? (args!.videos as unknown[]).map(String) : [];
      const files = Array.isArray(args?.files) ? (args!.files as unknown[]).map(String) : [];
      const storageMode = args?.storageMode === "resource" ? "resource" : "database";
      const groupName = typeof args?.groupName === "string" ? args.groupName : "";
      const resourceName = typeof args?.resourceName === "string" ? args.resourceName.trim() : "";
      const editId = typeof args?.id === "string" && args.id ? args.id : null;
      if (editId) {
        const record = stashSavedRecords.find((item) => item.id === editId)
          ?? stashPromptRecords.find((item) => item.id === editId);
        if (record) {
          const isUrl = /^(https?|ftp|ftps):\/\//i.test(content);
          record.type = isUrl ? "link" : "text";
          record.content = content;
          record.has_images = images.length + videos.length + files.length > 0;
          record.attachments = [...images, ...videos, ...files];
          record.storage_mode = storageMode;
          if (storageMode === "resource") {
            record.resource_group = groupName || null;
            record.resource_folder = groupName || null;
            const oldPath = record.resource_path;
            if (oldPath) {
              const separatorIndex = Math.max(oldPath.lastIndexOf("/"), oldPath.lastIndexOf("\\"));
              const oldName = oldPath.slice(separatorIndex + 1);
              const dotIndex = oldName.lastIndexOf(".");
              const extension = dotIndex >= 0 ? oldName.slice(dotIndex) : "";
              const stem = resourceName || (dotIndex >= 0 ? oldName.slice(0, dotIndex) : oldName);
              const renamed = resourceName
                ? `${oldPath.slice(0, separatorIndex + 1)}${stem}${extension}`
                : oldPath;
              record.resource_path = renamed;
              // 库内文件被覆盖：正文账本回写（重开下拉再选中即见新正文）。
              mockTextFileBodies.set(renamed.replace(/\\/g, "/").split("/").pop() ?? "", content);
            }
          }
          return {
            id: record.id,
            storage_mode: record.storage_mode,
            resource_path: record.resource_path ?? "",
            resource_group: groupName,
          };
        }
      }
      const groupPrefix = groupName ? `${groupName}/` : "";
      const stamp = Date.now();
      const isUrl = /^(https?|ftp|ftps):\/\//i.test(content);
      const resourcePath = storageMode === "resource"
        ? `${libraryRoot}/${groupPrefix}copy-creator-${stamp}.${images.length + videos.length + files.length > 0 ? "md" : "txt"}`
        : undefined;
      stashSavedRecords.unshift({
        id: `stash-${stamp}`,
        type: isUrl ? "link" : "text",
        content,
        source_app: "新建",
        created_at: ts(),
        storage_mode: storageMode,
        has_images: images.length + videos.length + files.length > 0,
        attachments: [...images, ...videos, ...files],
        ...(storageMode === "resource"
          ? { resource_path: resourcePath, resource_group: groupName || null, resource_folder: groupName || null }
          : {}),
      });
      if (resourcePath) {
        mockTextFileBodies.set(resourcePath.replace(/\\/g, "/").split("/").pop() ?? "", content);
      }
      return { id: `stash-${stamp}`, storage_mode: storageMode, resource_path: resourcePath ?? "", resource_group: groupName };
    }

    case "transcription_model_status": {
      // 转写模型状态模拟（2026-12-04）：下载态记录在 mockTranscribeDownloaded
      // （small 种子已下载）——status 必须反映本会话内的下载结果，否则
      // 下载完成后按钮立刻回来，与真实后端观感相悖。
      return {
        models: [
          { id: "small", file: "ggml-small.bin", sizeBytes: 487601967, downloaded: mockTranscribeDownloaded.has("small"), bytes: mockTranscribeDownloaded.has("small") ? 487601967 : 0 },
          { id: "large-v3-turbo-q5", file: "ggml-large-v3-turbo-q5_0.bin", sizeBytes: 574041195, downloaded: mockTranscribeDownloaded.has("large-v3-turbo-q5"), bytes: mockTranscribeDownloaded.has("large-v3-turbo-q5") ? 574041195 : 0 },
        ],
        activeModel: "small",
        activeAvailable: mockTranscribeDownloaded.has("small"),
        customPath: null,
        modelDir: "C:\\mock\\whisper-models",
      };
    }
    case "transcription_model_download": {
      // 下载模拟：约 2.2s 内 20 档进度事件（requestId 关联），终态与
      // 真实命令同构 {path, bytes}。完成即记入下载态（status 随后可查）。
      // 取消走 transcription_cancel_download——mock 无常驻下载任务，取消
      // 即提前 resolve（进度事件停发由终态 resolve 自然带动前端清理）。
      const requestId = String(args.requestId ?? "");
      const modelId = String(args.modelId ?? "small");
      const total = modelId === "small" ? 487601967 : 574041195;
      return new Promise((resolve) => {
        for (let i = 1; i <= 20; i++) {
          window.setTimeout(() => {
            mockEmit("transcription-download-progress", {
              requestId,
              modelId,
              received: Math.round((total * i) / 20),
              total,
            });
          }, 100 * i);
        }
        window.setTimeout(() => {
          mockTranscribeDownloaded.add(modelId);
          resolve({ path: `C:\\mock\\whisper-models\\${modelId}.bin`, bytes: total });
        }, 2200);
      });
    }
    case "transcription_cancel_download":
      return null;

    default:
      return MOCK_NOT_HANDLED;
  }
}
