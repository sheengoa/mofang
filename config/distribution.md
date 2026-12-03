# 分发渠道 · winget 与 AUR · 接入指引

> 这份文档写给维护者自己：哪天想让用户 `winget install` / `yay -S` 就能装，照着做就行。不改代码，只配账号和 Secret。Flathub 流程独立，见 [config/flathub.md](./flathub.md)。

## 现状（不改任何东西时的行为）

两个 CI job（`winget-submit`、`aur-publish`）已在 build.yml 就位，v* tag 推送触发；Secret 未配置时只打 notice 干净跳过，不红。也就是：**什么都不做，构建行为零变化**。

- **winget**：配置 `WINGET_TOKEN` 后，每个发版自动向 microsoft/winget-pkgs 提新版本 PR（`wingetcreate update Sheengo.MoFang`）。
- **AUR**：配置 `AUR_SSH_KEY` 后，每个发版自动更新 AUR `mofang-bin` 包（官方 deb 解包路线）。

## winget 开通（首次人工一次，之后全自动）

### 第一步：首次上架（人工，只此一次）

winget-pkgs 不接受 CI 凭空建新包，首包走人工 PR：

```powershell
winget install Microsoft.WinGet.Source  # 如需 wingetcreate 本体：dotnet tool install --global Microsoft.Winget.Create
wingetcreate new "https://github.com/sheengoa/mofang/releases/latest/download/MoFang_x64-setup.exe"
```

交互式填表要点：PackageIdentifier 用 **`Sheengo.MoFang`**（与 CI 的 `wingetcreate update Sheengo.MoFang` 一致，不一致则自动提交 PR 会找不到包）；Publisher 填 `MoFang (墨坊) Contributors`；Moniker 可留 `mofang`；Installer 类型 NSIS（winget 会识别 currentUser scope）。wingetcreate 会 fork microsoft/winget-pkgs 并开 PR，社区审核通过后包就上架了。

### 第二步：配 `WINGET_TOKEN`（自动化从此开始）

GitHub PAT（classic，勾 `public_repo` 即可——它只用来在你的 winget-pkgs fork 上开 PR），注入仓库 Secret `WINGET_TOKEN`。

### 第三步：验证

发一版（`pnpm release <新版本号>`），CI 的 `winget-submit` job 应出现 `wingetcreate update` 输出并在你的 fork 提 PR；winget-pkgs 的自动化校验约 30–40 分钟过完即合。之后用户 `winget install Sheengo.MoFang`（或 `winget upgrade`）。

## AUR 开通（人工配置一次，之后全自动）

### 第一步：注册 AUR 账号并上传公钥

1. [aur.archlinux.org](https://aur.archlinux.org) 注册账号。
2. 本机生成专用 ed25519 key（勿复用已有 key）：`ssh-keygen -t ed25519 -f ~/.ssh/aur-mofang -C "mofang-aur-publish"`。
3. 账户页 My Account → SSH Keys 粘贴公钥。

### 第二步：配 `AUR_SSH_KEY` Secret

私钥全文（`-----BEGIN OPENSSH PRIVATE KEY-----` 到结尾，含换行）注入仓库 Secret `AUR_SSH_KEY`。

### 第三步：验证

发一版，CI 的 `aur-publish` job 应显示下载 deb → 生成 PKGBUILD → 推送成功；`yay -S mofang-bin` 可装。首包推送时 AUR 懒惰建库自动建档。包更新走 git，历史可回溯；`options=('!strip')` 保留官方符号，报错栈可读。

## 安全边界

- `WINGET_TOKEN` 权限最小化：只有 public_repo，只能操作你自己的 fork，PR 目标仓库由 wingetcreate 固定。
- `AUR_SSH_KEY` 是专用 key（非主 key），泄露面 = 可更新 mofang-bin 包；随时在 AUR 账户页删公钥吊销。
- 两者都与代码签名/官网部署密钥互相独立，单独轮换即可。

## FAQ

- **winget 版本号必须严格等于 tag**（去 `v` 前缀）：gate 的版本一致性校验（build.yml 开头）已保证，winget 提交失败先查 Release 是否真的发布了 4 个资产。
- **AUR `depends` 与 deb `depends` 不同名**：PKGBUILD 模板里已做 Arch 包名映射（webkit2gtk-4.1 ↔ libwebkit2gtk-4.1-0 等），改上游依赖时两边要一起改（`src-tauri/tauri.conf.json` 的 `bundle.linux.deb.depends` 与 `scripts/publish-aur.mjs` 的 `AUR_DEPENDS`）。
