# Flathub · 提交指引

> 这份文档写给维护者自己：manifest 与 metainfo 已备料（`packaging/flatpak/`），本文档讲怎么在 Linux 上实测、怎么提交。与 winget/AUR 不同，Flathub 的首次提交必须走官方门户人工审核，无法从本仓库全自动。

## 备料现状

| 文件 | 内容 | 状态 |
|:---|:---|:---|
| `packaging/flatpak/ai.sheengo.mofang.yml` | flatpak-builder manifest（org.freedesktop 24.08 + rust/node 扩展 + ffmpeg-full） | **草稿**：需 Linux 实测一轮，vendor 构建段未回填 |
| `packaging/flatpak/ai.sheengo.mofang.metainfo.xml` | AppStream 元数据（双语描述、截图、`<releases>`） | 发版时由 `scripts/release.mjs` 自动追加版本条目 |

与 tauri 打包的关键差异（manifest 文件头也有注释）：沙箱内用 `ffmpeg-full` 扩展代替随包 ffmpeg；`mofang-ctl` 不入包（沙箱无全局注入，快捷键走应用内注册）。

## 第一步：Linux 实测（提交前必做）

```bash
# cargo vendor：flatpak-builder 构建期无网络，依赖必须离线
cd src-tauri && cargo vendor vendor && cargo vendor vendor > .cargo-vendor-config.toml
tar czf ../vendor.tar.gz vendor

# 本地构建
flatpak-builder --force-clean build-dir packaging/flatpak/ai.sheengo.mofang.yml
flatpak-builder --run build-dir packaging/flatpak/ai.sheengo.mofang.yml mofang
```

跑通后把 `vendor.tar.gz` 的加载方式回填进 manifest 的 mofang 模块 sources（`type: archive` + 构建命令加 `--config .cargo-vendor-config.toml` 或设 `CARGO_VENDOR` 路径），再复测。manifest 里标「草稿」的注释段就是这段的占位。

## 第二步：Flathub 提交（人工，走开发者门户）

1. [flathub.org](https://flathub.org) 注册并绑定 GitHub 账号（app-id `ai.sheengo.mofang` 属 mofang.sheengo.ai 域名，走 **website 验证**：Flathub 给一个验证 token，放到 `https://mofang.sheengo.ai/.well-known/org.flathub.VerifiedApps.txt`——官网部署已在 CI 里，加文件即可）。
2. 开发者门户 New Submission → 上传/指向 manifest。当前流程不再往 flathub/flathub 主库提 PR：提交获批后 Flathub 建 `flathub/ai.sheengo.mofang` 专属仓库，manifest 从 `packaging/flatpak/` 迁过去维护。
3. 审核要点自查：metainfo 的 description 无营销夸大、screenshots 真实可达（官网截图链接已验证 200）、`finish-args` 权限最小化（当前清单已按网络/通知/音频/文档目录最小集申请）、许可证声明（MIT + CC0 元数据）。

## 后续发版

- manifest 一旦在 Flathub 专属仓库落位，`flathub-infra/flatpak-external-data-checker` 机器人会监测 `source_x86_64` 类外部数据并发 PR 提醒更新（本应用的 source 是 git checkout 型——机器人盯 tag）。
- metainfo 的 `<releases>` 由 `pnpm release` 自动追加（release.mjs 步骤 2.5），迁到 Flathub 仓库后把该自动化的目标路径跟着改即可。

## 验证是否真的通了

```bash
flatpak install flathub ai.sheengo.mofang
flatpak run ai.sheengo.mofang
```

Flathub 网页上应用页出现「Verified」徽章即 website 验证通过。
