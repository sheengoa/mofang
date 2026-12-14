# 墨坊架构

全项目目录地图与结构约定的**唯一事实源**。新增文件、搬迁文件、评审结构相关改动时以本文为准。
本文描述的是目标结构；迁移进度见文末「迁移进度」，未完成的步骤以代码现状为准。

## 一句话模型

墨坊是一个 Tauri 桌面应用：前端 TypeScript（`src/`），后端 Rust（`src-tauri/`），另有一个 Chromium 扩展（`extension/`）和一套 Node ESM 工具链（`scripts/`）。

应用共 5 个窗口，由 `src/main.tsx` 按 URL 参数分别加载：

| 窗口 | 入口 | 加载条件 |
|:--|:--|:--|
| 主窗口 | `src/App.tsx` | 默认 |
| 径向菜单 | `src/windows/RadialMenu/index.tsx` | `?radial=1` |
| 新建内容 | `src/windows/ClipboardCreateDialog/index.tsx` | `?clipboard-create=1` |
| 截图遮罩 | `src/windows/ScreenshotOverlay/index.tsx` | `?screenshot=1` |
| 贴图 | `src/windows/PinWindow/index.tsx` | `?pin=1` |

主窗口有 5 个页面：剪切板、快捷输入、资源、画布、设置。

## 五条结构规则

1. **一个目录只装一类东西。** 先按层分（基础层、共用件、页面、窗口），层内再按领域分。
2. **依赖只向下。** 基础层 ← 共用件 ← 页面与窗口；页面与窗口互不引用，窗口之间互不引用。
3. **页面和窗口目录以 `index.tsx` 为入口**，内部需要再分子目录。
4. **一个文件一个主题。** 约 400 行是软线：超出时先问「第二个主题是什么」，不为行数硬切。
5. **测试随代码走。** 行为测试与被测文件同目录；读取源码文本的守卫集中在 `src/testing/`；搬文件必须同步守卫里的路径。

## 目录地图

```
mofang/
├── ARCHITECTURE.md          本文
├── AGENTS.md                开发会话入口（开发工具自动加载）
├── src/                                 前端
│   ├── main.tsx  App.tsx                入口 + 主窗口外壳
│   ├── pages/                           主窗口的 5 个页面
│   │   ├── ClipboardPage/ PhrasePage/ CanvasPage/
│   │   ├── ResourcePage/                index.tsx + fileView/ detail/ projectView/
│   │   └── SettingsPage/                index.tsx + sections/
│   ├── windows/                         4 个独立窗口
│   ├── components/                      跨处共用的界面件
│   ├── hooks/ domain/ stores/ utils/    基础层
│   ├── styles/ i18n/ dev/ types/
│   └── testing/                         只放守卫
├── src-tauri/src/                       后端
│   ├── main.rs  lib.rs                  入口 + 装配
│   ├── platform/ windows/ clipboard/ media/ ingest/ infra/
│   ├── ai/ db/
│   └── bin/                             随安装包分发的独立二进制
├── extension/                           Chromium 扩展（源码在 src/，纯逻辑在 src/lib/）
├── e2e/                                 Playwright 端到端（跑在 dev mock 上）
├── scripts/                             Node ESM 工具链
├── config/                              扩展名清单、ffmpeg 版本钉、维护者指南
├── packaging/                           Flatpak 清单
└── public/ assets/                      静态资源、README 截图
```

## 新代码放哪：TypeScript

| 要新增的东西 | 放哪 |
|:--|:--|
| 主窗口的一个新页面 | `src/pages/<名称>Page/index.tsx`，其余文件放同目录 |
| 页面内成规模的子视图 | 页面目录下的子目录（参考 `ResourcePage/fileView`） |
| 一个独立窗口 | `src/windows/<名称>/index.tsx`，并在 `src/main.tsx` 登记 |
| 多个页面或窗口共用的界面件 | `src/components/`；基础控件进 `components/ui/` |
| 只服务一个页面的 hook 或组件 | 该页面目录内 |
| 「这条记录是什么、能做什么、怎么显示」的判定 | `src/domain/`，细则见 `src/domain/README.md` 的决策表 |
| 跨页面共享的状态 | `src/stores/` |
| 与界面无关的纯函数 | `src/utils/` |
| 与界面无关的可复用 hook | `src/hooks/` |
| 样式 | `src/styles/`；主窗口样式由 `App.tsx` 引入，各窗口引入自己的 |
| 界面文案 | `src/i18n/zh-CN.json` 与 `en.json` 同改 |
| 后端命令的浏览器 mock | `src/dev/mock/commands<域>.ts` |
| 单元测试、行为测试 | 与被测文件同目录的 `*.test.ts(x)` |
| 读取源码文本的守卫 | `src/testing/` |

## 新代码放哪：Rust

| 要新增的东西 | 放哪 |
|:--|:--|
| 应用装配、生命周期、窗口显示 | `lib.rs`；命令本体尽量下沉到领域模块 |
| 存储与数据类命令 | `src-tauri/src/db/<域>.rs`，命名公约见 `db/mod.rs` 头注释 |
| 操作系统集成：托盘、全局快捷键、开机自启、外部控制 IPC、窗口几何、系统文件对话框 | `platform/` |
| 某个窗口的后端逻辑 | `windows/` |
| 剪贴板采集、粘贴、定时粘贴 | `clipboard/` |
| 媒体服务、媒体类型、画布媒体、语音转写 | `media/` |
| 从外部把内容弄进来：扩展采集、手机上传、资源管理器右键、二维码、截图 | `ingest/` |
| AI 生图与生文的转发 | `ai/` |
| 基础设施：目录、时钟、密钥封存、错误码、错误上报、阻塞 IO 卸载 | `infra/` |
| 随安装包分发的独立二进制 | `src-tauri/src/bin/` |
| 测试 | 就地 `#[cfg(test)]`；`db` 的测试在 `db/tests/<域>_tests.rs` |

顶层目录只允许上表列出的条目，新模块必须归入某个目录（守卫规则 34）。

## 依赖方向（前端）

```
domain  ←  stores / hooks / utils  ←  components  ←  pages、windows
```

- 左侧不得引用右侧，类型引用也算。
- `pages` 之间不互相引用；`windows` 之间、`pages` 与 `windows` 之间也不互相引用。
- 做文件 IO 的 Tauri 命令写成 `async fn` 壳 + `blocking_io`，见 CONTRIBUTING。

Rust 侧的依赖方向由模块可见性和编译器约束，本文不做硬性规定；原则是入口向下调用领域，`infra/` 不承载业务。

## 文件粒度

| 线 | 值 | 谁在管 |
|:--|:--|:--|
| 软线 | 约 400 行 | 约定，不强制 |
| 热点目录硬线 | 1000 行 | 守卫规则 27 |
| 前端全域硬线 | 1600 行 | 守卫规则 30 |
| Rust 全域硬线 | 2000 行 | 守卫规则 31 |

超过软线不违规。超过硬线的新文件必须拆；存量豁免登记在守卫里，拆完即删行。

## 守卫

守卫是读取源码文本做断言的测试，全部在 `src/testing/`。

| 规则 | 管什么 | 所在文件 |
|:--|:--|:--|
| 27 | 热点目录文件不超过 1000 行 | `architectureGuard.test.ts` |
| 29 | `domain` 不得依赖 `stores` | 同上 |
| 30 | 前端文件不超过 1600 行 | 同上 |
| 31 | Rust 文件不超过 2000 行 | 同上 |
| 34 | `src/` 与 `src-tauri/src/` 顶层只允许白名单条目 | `moduleStructure.test.ts` |
| 35 | 依赖只向下；页面之间不互相引用 | 同上 |
| 36 | 页面和窗口目录都有 `index.tsx` | 同上 |
| 37 | `src/testing/` 里不放行为测试 | 同上 |

规则 27–31 是 `architectureGuard.test.ts` 里与结构相关的几条（其余行为类规则见该文件各规则上方的注释）。
规则 34–37 是结构规则，在独立文件 `moduleStructure.test.ts`，前后端顶层都在规则 34 的白名单里。
新增豁免必须显式写进守卫并注明理由。

## 搬迁文件的标准流程

1. `git mv`，保留历史。
2. 改被搬文件和引用方的 import。
3. `pnpm typecheck`：漏改的 import 会全部报出来。
4. `pnpm test`：守卫里写死的路径会报错并指出路径，逐条改指新位置。断言内容不改。
5. 同步文档里的路径（本文、各层 README）。
6. 全绿后提交。

## 已知豁免与待办

**页面之间的两处耦合**（守卫规则 35 的显式豁免，豁免粒度精确到目录）：
- 剪切板页与快捷输入页复用资源页的详情页：`pages/ClipboardPage`、`pages/PhrasePage` → `pages/ResourcePage/detail`。
- 工程画布建在自由画布基座上：壳与引擎在 `pages/ResourcePage/projectView/canvas`，节点定义在 `pages/CanvasPage/nodes/project`，类型与图纸在 `pages/ResourcePage/projectView`——`pages/CanvasPage` → `pages/ResourcePage/projectView` 与 `pages/ResourcePage/projectView/canvas` → `pages/CanvasPage` 两条。

**Rust 巨型文件**（另立项，已全部完成，2026-12-14）：生产侧四巨头 `db/resource.rs`（3,696 行）、`db/project.rs`（3,118 行）、`clipboard/paste.rs`（2,755 行）、`clipboard/clipboard.rs`（2,136 行）已各拆为同名目录模块；测试存量 `db/tests/resource_command_tests.rs`（4,288 行）按被测主题拆为 10 个文件 + 共享夹具。守卫规则 31 的存量豁免清单随之清零。

**没有现成拆分缝的文件**（逐个评估过，如实保留，不硬切）：
- `windows/ClipboardCreateDialog/index.tsx`（1,144 行）：窗口外壳；编辑器已各自成文件（StashEditor / StashEditorModel / StashPreviewLightbox）。剩余大块是分组下拉与「已有内容」下拉两组 JSX，其状态与窗口级事件链（Esc 分段关闭、clipboard-create-show 唤起、失焦收起、切换保存位置）交织，抽出必须重设状态归属，不是平移级改动。
- 画布壳、三库面板、径向菜单入口。

**其余**：CSS 内部组织与 stores 内部组织不在本轮范围（clipboard/settings/radial-menu 三个 CSS 巨头已冻结登记进守卫规则 27，只减不增）。浏览器扩展安装线已落地（2026-12-14，自另一会话的 WIP 回放归位）：插件产物随安装包分发，构建脚本对随包落位目录先清空再镜像（dist 本体覆盖式拷贝——运行中的浏览器持有句柄，先删会 ENOTEMPTY，见脚本内注释）；曾无源码残留的 pairing.js 已不在产物中。

## 迁移进度

| 步骤 | 内容 | 状态 |
|:--|:--|:--|
| 1 | 立标准：本文、`AGENTS.md`、文档对齐 | 已完成 |
| 2 | 前端归位：资源页三分、窗口出 `components/`、设置页进 `pages/`、行为测试归位、守卫 34–37 | 已完成 |
| 3 | 后端归位：39 个模块分进 8 个领域目录 | 已完成 |
| 4 | 前端瘦身与巨型文件 | 已完成（4a 资源页入口 918→696；4b 详情窗 1,571→7 文件；4c 详情页 884→575+2；4d 选择器/数据源 680→540+150；4e 工程 store 1,389→50 入口+project/ 8 文件；4f 画布设置 1,210→556+2；4g 新建编辑器 1,552→900+2） |
| 5 | 收尾：类型检查覆盖 e2e/ 与 extension/；扩展构建清理与「扩展安装」线落地（2026-12-14 自 WIP 回放归位，插件随包分发 + 应用内安装引导） | 已完成 |
| 6 | Rust 巨型文件拆分（守卫规则 31 存量豁免只减不增）：6a `db/resource.rs` 3,696 行 → `db/resource/` 11 文件；6b `db/project.rs` 3,118 行 → `db/project/` 13 文件；6c `clipboard/paste.rs` 2,755 行 → `clipboard/paste/` 9 文件；6d `clipboard/clipboard.rs` 2,136 行 → `clipboard/clipboard/` 8 文件（行为测试随代码拆回各主题文件）；6e `db/tests/resource_command_tests.rs` 4,288 行 → 按被测主题 10 文件 + 共享夹具。豁免清单清零 | 已完成 |
