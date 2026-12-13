# 贡献指南

感谢关注墨坊！本文档帮你把本地跑起来、看懂工程约定、顺利提交第一个 PR。

> English summary: pnpm + Rust toolchain, `pnpm tauri dev` to run, `pnpm lint && pnpm typecheck && pnpm test && pnpm test:rust` must pass before a PR. `ARCHITECTURE.md` is the single source of truth for where code lives and which layer may import which (session entry point: `AGENTS.md`); language rules are in README's「语言版图与分工」and `src/domain/README.md`. All of them are enforced by tests. Please open issues with the templates before large changes.

## 环境准备

- Node.js 22.22.2+（22.x）/ 24.15+（24.x）（下限见 `package.json` 的 `engines`，两条支持线均有 CI 矩阵实测；26 实测跑不过测试套件，勿用）、pnpm（仓库强制 pnpm，`preinstall` 会拦截 npm/yarn；版本由 `packageManager` 字段固定）、Rust 1.90+（stable，下限见 `src-tauri/Cargo.toml` 的 `rust-version`）、Tauri CLI
- Windows：Visual Studio Build Tools（MSVC）；若 VS 装在非默认位置，见 README「本地开发」的启动脚本提示
- Linux（Ubuntu 24.04）：

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev libxdo-dev xdotool xclip
```

## 本地开发

```bash
pnpm install
pnpm tauri dev      # 开发模式
pnpm tauri build    # 生产构建
```

## 提交前必须全绿

| 命令 | 检查内容 |
|:---|:---|
| `pnpm lint` | ESLint |
| `pnpm typecheck` | TypeScript |
| `pnpm test` | Vitest（含架构守卫测试，见下） |
| `pnpm test:rust` | Rust 单测（Windows 自动经 RUSTFLAGS 内嵌 manifest） |
| `pnpm test:e2e` | Playwright e2e（首跑先 `pnpm exec playwright install chromium`） |
| `pnpm smoke` | 真机冒烟（`scripts/smoke.mjs`，需先 `pnpm tauri build`）：以隔离数据目录（`MOFANG_DATA_DIR`）启动真实二进制，验证起得来、建库、日志无 panic——不碰已安装实例的数据（CI 发版构建自动跑 Windows 侧） |

CI（`.github/workflows/ci.yml`）在 push/PR 时跑同一套，另有 Windows 编译检查；打 `v*` 标签的发布构建会先重跑全部门禁。

## 工程约定（违反会被架构守卫测试拦下）

1. **结构规则**：目录地图与「新代码放哪」以 `ARCHITECTURE.md` 为准——一个目录只装一类东西、依赖只向下（基础层 ← 共用件 ← 页面与窗口）、页面和窗口目录以 `index.tsx` 为入口、一个文件一个主题、测试随代码走。新增文件先对照它的两张决策表；搬文件按它的标准流程走，守卫里写死的路径必须同步。
2. **语言领地**：UI 只用 TypeScript（`src/`），系统层只用 Rust（`src-tauri/`），样式只用纯 CSS（`src/styles/`，不引预处理器），工具链脚本只用 Node ESM（`scripts/*.mjs`）。
3. **扩展名单一配置源**：媒体扩展名只改 `config/media-types.json`，然后 `pnpm gen:media-types` 重新生成 TS/Rust 代码并一并提交生成物。
4. **领域规则全局共享**：`src/testing/architectureGuard.test.ts` 固化了 33 条行为规则（编号 1–33：扩展名唯一源、domain 层依赖方向、行数上限——热点目录 1000 行 + 前端全域 1600 行 + Rust 2000 行、命令面三方对齐、同步命令不得做文件 IO 等）；结构规则 34–37（`src/` 顶层白名单、依赖只向下、页面与窗口目录以 `index.tsx` 为入口、`src/testing/` 只放守卫）在 `src/testing/moduleStructure.test.ts`。新增例外必须修改守卫测试本身——这是刻意的「强制过评审」。
5. **画布/热点文件行数上限**：热点目录的源文件超 1000 行会红，拆分模式参考 `src/pages/CanvasPage/`（nodes/engine/layers）与 `src/pages/ResourcePage/`（hooks + 叶子组件）。
6. **新增 IPC 命令**：前端 invoke 字面量、`src/dev/mock` case、`lib.rs` generate_handler 清单三方必须对齐（守卫规则 28）；dev mock 命令实现参考 `src/dev/mock/commandsClipboard.ts`。
7. **文件 IO 不得留在 UI 线程**：Tauri 的同步命令（非 `async fn`）在 UI 线程上执行，复制 / 读写 / 目录遍历会冻结窗口、快捷键与全部 IPC。做文件 IO 的命令一律写成 `async fn` 壳 + `blocking_io(move || 同步实现)`（`src-tauri/src/infra/offload.rs`），守卫规则 32 沿调用图审计。
8. **i18n**：界面文案中英双语（`src/i18n/zh-CN.json` / `en.json` 平行结构），domain 层不依赖 i18n。
9. **命名兼容契约**：界面「快捷输入」对应代码 `quick_input`/`phrases`；资源库磁盘约定 `.copy-creator/attachments` 前缀不变（数据兼容）。

## 提交与 Pull Request

- 提交信息用中文、说明「为什么」而不只是「改了什么」——参考 `git log` 现有风格
- 结构改动（搬文件）与功能改动分开提交；搬文件时回归锁只改读取路径，断言内容不改、不删
- 大改动请先开 issue（模板见 `.github/ISSUE_TEMPLATE/`）讨论方案
- PR 保持自包含：一个 PR 一件事，测试随代码走
- 涉及数据形态的改动（schema 迁移、磁盘布局）必须考虑旧库升级路径与回填，测试覆盖升级前后

## 许可证

提交即表示同意代码以 [MIT](LICENSE) 许可证随本项目分发。
