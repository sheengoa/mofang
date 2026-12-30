# 墨坊 MoFang

**把散落的素材，酿成能发布的内容。**

PC 端内容创作工作台 · Windows / Linux
官网：[mofang.sheengo.ai](https://mofang.sheengo.ai) · [English](./README_EN.md)

## 这是什么

墨坊是一款面向内容创作者的桌面工作台，覆盖「收集素材 → 管理资产 → AI 创作成片」的完整链路。它不是单纯的剪藏工具，也不是单纯的生图工具——而是把收集、资产管理和 AI 生产缝进同一条流水线：平时随手收集的东西，创作时全部信手拈来。

## 谁在用它

| 你是谁 | 墨坊帮你什么 |
|:---|:---|
| 短视频 / 带货创作者 | 素材集中沉淀，分镜化组织生产，批量生图生视频 |
| 自媒体运营 / 文案策划 | 灵感与话术即收即用，历史版本随时回退 |
| 重度剪藏用户 | 一个「存得进、找得到、管得住」的本地内容库 |
| AI 绘图 / 视频玩家 | 提示词 → 参考图 → 产物的可追溯链路，渠道与代理统一管理 |

## 工作流

```mermaid
flowchart LR
    subgraph collect["收集"]
        A1["剪切板历史"]
        A2["快捷输入"]
        A3["文件 / 图片"]
    end
    subgraph manage["管理"]
        B1["资源库<br/>分组 · 标注 · 版本 · 检索"]
    end
    subgraph create["创作"]
        C1["工程画布<br/>剧 → 集 → 场景 → 镜头"]
        C2["自由画布<br/>节点式生图"]
    end
    subgraph output["产出"]
        D1["成片与产物入库"]
    end
    A1 --> B1
    A2 --> B1
    A3 --> B1
    B1 --> C1
    B1 --> C2
    C1 --> D1
    C2 --> D1
    D1 --> B1
```

平时随手收集——复制一段文案、保存一张图、拖入一个文件，全部自动沉淀进资源库；创作时在画布上按需引用（工程画布走分镜流程，自由画布随想随画）；AI 产物一键回流入库，成为下一次创作的素材；发布时从资源库或径向菜单一键粘贴、整组拖出。

## 界面预览

| 自由画布 · 节点式 AI 生图 | 工程画布 · 剧集分镜管理 |
|:---:|:---:|
| ![自由画布](assets/screenshots/free-canvas.png) | ![工程画布](assets/screenshots/project-canvas.png) |
| **剪切板 · 卡片化历史** | **快捷输入 · 场景话术** |
| ![剪切板](assets/screenshots/clipboard.png) | ![快捷输入](assets/screenshots/quick-input.png) |
| **资源库 · 内容即文件** | **设置 · 个性化** |
| ![资源库](assets/screenshots/resources.png) | ![设置](assets/screenshots/settings.png) |

## 核心能力

### 剪切板管理

- 自动记录文本与图片的复制历史，FTS 全文检索，长文即输即中
- 一键粘贴到光标位置；文本 / 链接记录可直接编辑
- 保留时长与条数上限可配，过期记录自动清理
- 隐私防护：一键暂停采集、按来源窗口 / 进程排除敏感复制

### 资源库

- 内容即文件：独立库目录（位置可自定义），文件管理器随时可开
- 多级分组 + 三处入口移动内容，目标层级自动创建、同名冲突整体取消
- 正文编辑支持查找替换（Ctrl+F），带历史回填与查找 / 替换对调
- 文本标注：划选正文添加多色标注，列表定位与统计
- 版本历史：正文与文件的历史版本记录、对比与还原
- 缺失追溯：外部文件被移动 / 删除后可复查、重连或清理
- 备注参与检索；图片、音频、视频内嵌预览播放
- 图片文字检索：本地引擎后台提取图内文字（Windows.Media.Ocr / tesseract，完全本地零上传），截图里的关键词也能搜到
- 标签系统：平铺多挂标签与层级分组互补，卡片/详情/批量打标三处入口，标签名参与全部搜索链路
- 回收站可还原；整库备份导出导入（数据 + 素材）

### 快捷输入

- 按场景分组管理常用话术与代码片段
- `{{date}}` `{{time}}` `{{datetime}}` `{{clipboard}}` 等 10 个占位符，粘贴那一刻自动展开；时间类支持相对偏移与中文格式——`{{date+1d}}` 明天、`{{date-7d}}` 一周前、`{{date_cn}}` 2026年12月10日、`{{week}}` 星期几、`{{time_s}}` 带秒（编辑框「更多」查看全部，非法写法原样保留不吞字）
- 点击即粘贴，无需手动复制

### 工程画布（AI 视频制作）

- 剧 → 集 → 场景 → 镜头四层结构，集状态机跟踪「新建 / 剧本 / 分镜中 / 生成中 / 已完成」
- 全局三库跨剧复用：角色库（人设提示词 + 形象图）、场景库、道具库
- 素材挂靠：库文件挂到集或镜头（一文件一档案），改名 / 迁移时档案路径自动跟随
- 生成溯源：提示词 → 图 → 视频的显式链路，每条素材可查「由什么生成」
- 删除工程结构只删元数据，素材文件始终保留

### 自由画布（AI 生图）

- 无限画布 + 编译期注册式节点基座：文本（提示词）、图片（生成）、参考图（引用资源）、便签
- 连线即引用：拖线建连、摘线换目标、Shift+右键切线、拖到空白建节点并自动接回
- AI 生图：OpenAI 兼容 + Gemini 双协议 Rust 全转发（Key 不进前端），可取消、失败不自动重试
- 渠道与代理：多渠道配置，渠道级代理 + 全局默认代理两级回退
- 逐张回传：并发上限 4，每张完成即入槽位，取消时已完成张数保留
- 产物自动入库，下游引用取主图；视频抽帧（首帧 / 尾帧 / 指定帧）入画布引用

### 径向菜单

- 快捷键在鼠标位置弹出快捷面板：剪切板 / 快捷输入 / 资源三标签
- 条目单击粘贴、按住原生拖出；资源区支持整组操作——Shift+单击整组粘贴，按住整组原生拖出
- 数字键速贴：呼出后按 `1`-`9` 直接粘贴列表第 N 条，呼出 → 按键零点击；搜索框为空时生效，开始输入后数字照常上屏
- 文本组合并为一段粘贴；混合内容整组作为文件列表一次粘贴

### 系统底座

- 全局快捷键、置顶显示、失焦自动隐藏（启动器式行为）
- 亮色 / 暗色 / 跟随系统主题
- 中英双语界面（简体中文 / English）
- 开机自启，Linux 单实例守卫；自动更新通道
- 崩溃记录本地留存（设置页可开目录查看），匿名错误上报 opt-in 默认关
- 设置页内置粘贴环境自检（Linux 注入工具依赖与安装指引）

### 浏览器采集（Chromium 扩展）

- 网页里悬停视频 / 图片即出「文件夹+存入」徽章：单击直接采到默认分组，旁钮展开面板挑画质、目标分组，可勾选「采集后复制到剪贴板」
- 右键菜单「存入墨坊」覆盖划词摘录（.txt）、链接收藏（.url）、图片与视频
- 格式边界：直链媒体与 HLS/DASH 清单（ffmpeg 无损转封装）都能采；网页 blob:/MSE 流靠扩展嗅探真实清单地址（有盲区）；DRM（Widevine 等）加密内容技术上不可采，也不应采——这是法律红线，应用不提供任何绕过
- 采集走本机回环服务（127.0.0.1 + 独立口令），扩展安装即自动配对（免配对码），进度 toast 实时反馈，失败可重试
- 安装：插件目录随安装包落地，**设置 → 采集 → 浏览器扩展** 内有三步引导（复制扩展管理页地址 → 打开开发者模式 → 「加载已解压的扩展」里选插件目录，可一键打开该目录）——桌面应用在运行即自动连接，无需任何配对步骤，装好后状态自动变为「已连接」

### 截图与贴图

- 快捷键（默认 `Ctrl+Shift+A`）冻结当前屏幕，十字线 + 框选，选区五动作：入库（默认分组可配）、复制到剪贴板、贴成置顶小图、识图取字（本地 OCR）、翻译（免费接口）
- 框选后可标注：矩形 / 椭圆 / 箭头 / 画笔，单按钮色盘（10 色）+ 粗细两档 + 撤销重做（Ctrl+Z），标注随动作生效（所见即所得）
- 截图翻译（微信式就地盖图）：OCR 行框定位 + 免费云端翻译，译文按块盖回原图原位，可复制译文图——走 Edge 免费端点（无需任何 Key，国内直连）为主、Google 免费接口为备（需代理，读 `translate_proxy` / `ai_proxy` 设置），文字排版随框自适应；对 UI / 网页 / 文档截图效果好，复杂照片背景不保证（不做图像修复）
- 贴图窗可拖动、滚轮缩放、调不透明度，悬停出置顶开关与关闭
- 平台形态：Windows / Linux X11 由应用内框选；**Linux Wayland 走系统截图门户**（xdg-desktop-portal，选区由系统截图 UI 完成，回传即成图）——这是合成器安全模型的正确姿势，体验略异于 X11
- Esc 取消，Enter 执行默认动作（可设为入库 / 复制 / 贴图），双击任意处直接复制——框选后手不离鼠标

### 手机上传（局域网）

- 设置页开启后，手机连同一 Wi-Fi 扫二维码（或输地址）即达上传页，多选上传、逐个进度、失败原因就地可读
- 上传落进资源库「手机上传」分组，重名自动加序号，资源页即时刷新
- 安全边界：独立口令 + 局域网明文 HTTP——口令防的是同网陌生设备随手乱投；可随时重生成口令（旧口令即刻失效），端口可改，单文件体积上限与并发数内置防御

## 下载安装

### 系统要求

- Windows 10 及以上，或 Ubuntu 24.04 等兼容的 Linux 发行版
- Linux 侧需要 Wayland（推荐）或 X11 显示服务

> **升级须知（0.1.9 及更早版本）**：0.1.10 更换了更新签名密钥，旧版无法自动升级——请到 [Releases](https://github.com/sheengoa/mofang/releases) 手动下载安装一次；装好 0.1.10 之后即可一直自动更新。

### Windows

前往 [Releases](https://github.com/sheengoa/mofang/releases) 下载并运行 `MoFang_x64-setup.exe`（NSIS 安装包）或 `MoFang_x64_zh-CN.msi`。全局快捷键由应用内自动注册，无需手动配置。

> 本项目为开源软件、未购买代码签名证书，首次运行时若 SmartScreen 弹出「Windows 已保护你的电脑」，点「更多信息 → 仍要运行」即可；安装包均由 GitHub Actions 从源码构建并在 Release 页发布，可自行核对。

### Linux

AppImage（推荐）：

```bash
chmod +x MoFang.AppImage
./MoFang.AppImage
```

deb 包：

```bash
sudo dpkg -i mofang_*.deb
```

## 快速上手

1. 启动应用，窗口以悬浮窗呈现；关闭窗口后驻留系统托盘
2. 剪切板页自动记录复制历史，点击任意记录即粘贴
3. 资源页「库设置」自定义库目录后，拖文件进去即被纳管
4. 快捷输入页建分组、录话术，点击即粘贴
5. 画布页拖入参考图、写下提示词、连线生图，产物一键入库
6. Ubuntu 全局快捷键经「设置 → 键盘 → 自定义快捷键」绑定 `mofang-ctl` 控制器（随安装包附带，deb 安装后位于 `/usr/bin/mofang-ctl`；AppImage 位于挂载目录 `usr/bin/` 下）：

   | 名称 | 命令 | 建议快捷键 |
   |:---|:---|:---|
   | 墨坊 — 窗口 | `mofang-ctl show` | `Ctrl+Shift+V` |
   | 墨坊 — 径向菜单 | `mofang-ctl radial` | `Ctrl+Shift+B` |
   | 墨坊 — 新建内容 | `mofang-ctl new-clipboard` | `Ctrl+Shift+N` |

## 技术栈

| 层级 | 选型 |
|:---:|:---|
| 桌面框架 | Tauri 2.x（Rust） |
| 前端框架 | React 19 + TypeScript |
| 构建工具 | Vite |
| UI 样式 | 纯 CSS |
| 状态管理 | Zustand |
| 本地存储 | SQLite（rusqlite, bundled） |
| 国际化 | react-i18next（简体中文 / English） |

### 语言版图与分工

双语言主体（TypeScript + Rust）是 Tauri 架构本身的形态，不做「统一」；每种语言有明确领地，新代码先看表入座：

| 语言 | 领地 | 边界 |
|:---|:---|:---|
| TypeScript | `src/` 前端全部 | UI 层唯一语言 |
| Rust | `src-tauri/` 底座 | 后端 / 系统层唯一语言；`src-tauri/src/bin/` 下随 Linux 安装包分发的 `mofang-ctl` 控制器与 X11 诊断工具 `mofang-doctor` 也是 Rust |
| CSS | `src/styles/` | 样式唯一语言——刻意不引 Tailwind / SCSS 等预处理器 |
| Node（ESM） | `scripts/*.mjs` | 仅限工具链：代码生成、发布、控制器落位、Rust 单测入口 |

新增脚本默认 Node（工具链）或 Rust（需随包分发）；GNU make / Batchfile / Shell / Python 不入库。

## 开发指南

### 环境准备

- Node.js 22.22.2+（22.x）/ 24.15+（24.x）（下限随依赖走、两条支持线都有 CI 矩阵实测，以 `package.json` 的 `engines` 为准；26 实测跑不过测试套件，勿用）、pnpm（版本由 `packageManager` 字段固定）、Rust 1.90+（stable）、Tauri CLI
- Linux 系统依赖：

```bash
# Ubuntu 24.04
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev libxdo-dev xdotool xclip
```

### 本地开发

```bash
git clone https://github.com/sheengoa/mofang.git
cd mofang

pnpm install

pnpm tauri dev     # 开发模式
pnpm tauri build   # 构建生产版本

pnpm test:rust     # Rust lib 单测（Windows 下自动经 RUSTFLAGS 内嵌 manifest，语义同 CI）
pnpm test:e2e      # 浏览器 e2e（Playwright/Chromium，首跑先 pnpm exec playwright install chromium）
pnpm bundle:ctl    # Linux cargo 命令前置：构建并落位 mofang-ctl 控制器（tauri-build 校验 externalBin 路径，bundler 不编译它）
pnpm fetch:ffmpeg  # 放置视频抽帧 / 语音转写用的 ffmpeg（固定版本 + SHA-256 校验；开发机已有 ffmpeg 在 PATH 里则可跳过）
pnpm bundle:extension  # 编译浏览器扩展并镜像到随包目录 src-tauri/resources/extension/（tauri build 打包前自动执行；开发态调试网页采集时加载 extension/dist/，可跳过）
pnpm smoke         # 真机冒烟：以隔离数据目录启动 release 二进制，验证起得来、建库、日志无 panic（需先 pnpm tauri build；CI 发版构建自动跑）
```

> Windows 提示：若 Visual Studio 被安装在非默认位置（SDK 注册表信息缺失），或在 Git Bash 中构建时报 `link.exe` 冲突（误用了 `/usr/bin/link.exe`），需要一个本地启动脚本设置 MSVC/SDK 环境变量：把真实 MSVC 的 `bin\Hostx64\x64` 置于 `PATH` 最前，并设置 `INCLUDE`/`LIB` 指向 MSVC 与 Windows SDK 的 include/lib 目录。

### 画布架构与新增节点

画布域（自由画布 + 工程画布）源文件上限 1000 行（目标 700-800），由 `src/testing/architectureGuard.test.ts` 规则 27 固化，超限即红。

- 自由画布 `src/pages/CanvasPage/`：`FreeCanvas.tsx` 是组合层；`nodes/` 是编译期注册式节点基座（`NODE_DEFS: Record<CanvasNodeType, NodeDefinition>` 声明端口/配色/尺寸/菜单分组，`NodeShell` 统一 chrome，内容组件单路径分发），`engine/` 与 `layers/` 是手势引擎与渲染子层。
- 工程画布 `src/pages/ResourcePage/projectView/canvas/`：`ProjectCanvasShell.tsx` 是壳与装配，`projectProvider.ts` 提供上下文；`types/layout/colors` 模块层、`engine/` 数据与手势 hooks（useCanvasData/useGroupOps/useCanvasView/usePorts/useNodeMetrics/useWorkflowSeed）、`layers/` 渲染组件（SceneFrames/WiresLayer/NodeExtras/CanvasBars/Dialogs）、`DetailWindow.tsx` 详情窗。工程节点定义在 `src/pages/CanvasPage/nodes/project/`——工程画布建在自由画布基座上。
- 新增节点步骤（自由画布）：1) `CanvasNodeType` 加类型（store 联合类型 + Rust `NodeMeta` serde 变体 + i18n 双语两条）；2) `nodes/` 写一个自包含 def 文件（端口、配色、默认尺寸、菜单分组，需要交互再加 `Component`/`onDoubleClick`）；3) `nodes/registry.ts` 登记一行。类型系统保证注册完整性，其余查询（上游聚合/菜单过滤/拖入分发）自动查表。

## 项目结构

完整的目录地图、「新代码放哪」决策表（TypeScript 与 Rust 各一张）、依赖方向和守卫清单见 [ARCHITECTURE.md](ARCHITECTURE.md)——全项目架构的唯一事实源，迁移进度见其文末。开发会话入口是 `AGENTS.md`。这里只列不随重构变动的顶层：

```
├── src/                    # 前端源码：pages / components / stores / domain / hooks /
│                           #   styles / i18n / utils / types / dev（浏览器 mock）/ testing（守卫）
├── src-tauri/              # Tauri 后端源码（src/ 为 Rust 源码，bin/ 为随安装包分发的独立二进制）
├── extension/              # Chromium 扩展（浏览器采集）
├── e2e/                    # Playwright 浏览器 e2e（设置页、全局搜索、径向菜单、资源库，跑在 dev mock 上）
├── config/media-types.json # 扩展名清单唯一源
├── scripts/                # Node ESM 工具链：生成器、构建与发布脚本、Rust 单测入口、真机冒烟
├── packaging/              # Flatpak 清单
└── public/  assets/        # 静态资源、README 截图
```

命名说明：应用内功能名为「快捷输入」（英文 Quick Input）；代码与 IPC 命令沿用历史标识 `quick_input` / `phrases`（如 `get_all_phrases`、`phrases` 表），与界面名语义等价，新增文档统一使用「快捷输入」。资源库磁盘约定（附件目录 `.copy-creator/attachments`、自动命名前缀 `copy-creator-{id}-`）为既有数据兼容契约，保持不变。

扩展名清单为单一配置源：`config/media-types.json` 配合 `scripts/generate-media-types.mjs` 生成 TS / Rust 代码，改配置后必须重跑 `pnpm gen:media-types` 并提交生成物。

## 许可证

本项目采用 [MIT 许可证](LICENSE) 开源。

安装包内置的 ffmpeg 是按 [LGPL-3.0-or-later](https://www.gnu.org/licenses/lgpl-3.0.html) 分发的第三方软件（[FFmpeg-Builds](https://github.com/FFmpeg-Builds/FFmpeg-Builds) 的 `lgpl` 构建原样副本，不含仅 GPL 的库）。应用以独立进程调用它，不与本项目代码链接；许可证全文、构建来源与对应源码地址见随每个安装包分发的 [THIRD_PARTY_NOTICES.txt](src-tauri/resources/ffmpeg/THIRD_PARTY_NOTICES.txt)。接收方可以把它替换成其他构建，包括自行修改的版本。

Forked from [hu-qi-jia/copy-creator](https://github.com/hu-qi-jia/copy-creator)，感谢原作者与贡献者的开源付出。
