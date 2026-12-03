// AUR 自动发布：把 Release 的 deb 生成 mofang-bin 包（PKGBUILD + .SRCINFO）
// 推送到 AUR（ssh://aur@aur.archlinux.org/mofang-bin.git）。
//
// 打包路线：deb payload 解包（ar x + bsdtar 解 data.tar.xz 到 /usr）——
// 官方 deb 自带 /usr/bin/mofang、/usr/bin/mofang-ctl、icons 与 .desktop，
// 解包即完整安装布局，无需重新拼装。安装依赖按 Arch 包名声明（与 deb
// depends 同源不同名，见 PKGBUILD 模板内的对照注释）。
//
// 触发：build.yml aur-publish job（v* tag 推送后）。本地手动跑法：
//   AUR_SSH_KEY=$(cat aur_key) node scripts/publish-aur.mjs --tag v0.1.11
//
// 前置（一次性，见 config/distribution.md）：AUR 账号 + 本机生成专用
// ed25519 key + 公钥填进 AUR 账户 + 私钥注入 Secrets.AUR_SSH_KEY。
// AUR 首包：clone 不存在的包名 AUR 会懒惰建空库，直接首推即建档。
//
// 提交信息走 AUR 社区惯例英文（"Update to vX.Y.Z"）——AUR 是外部服务，
// 不沿用本仓库的中文提交约定；本仓库自身提交仍以中文为准。
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const REPO = "sheengoa/mofang";
const PACKAGE = "mofang-bin";
const AUR_CLONE_URL = `ssh://aur@aur.archlinux.org/${PACKAGE}.git`;

// ── 参数与环境 ─────────────────────────────────────────────

const argv = process.argv.slice(2);
const tagArg = argv.indexOf("--tag");
const tag = tagArg >= 0 ? argv[tagArg + 1] : "";
if (!/^v\d+\.\d+\.\d+$/.test(tag)) {
  console.error(`用法: node scripts/publish-aur.mjs --tag vX.Y.Z（收到: ${tag || "(空)"}）`);
  process.exit(1);
}
const version = tag.slice(1);

// key 缺席 = 功能未开通：打 notice 干净退出（CI 不红，同 build.yml 各
// 可选开关的缺席语义）。本地跑时错误提示写清拿什么环境变量。
const sshKey = process.env.AUR_SSH_KEY;
if (!sshKey || !sshKey.includes("PRIVATE KEY")) {
  console.log(
    "::notice::未配置 AUR_SSH_KEY，跳过 AUR 提交（开通见 config/distribution.md）",
  );
  if (process.env.CI) process.exit(0);
  console.error("本地运行需 AUR_SSH_KEY 环境变量指向 AUR 私钥。");
  process.exit(1);
}

const run = (cmd, opts = {}) => {
  const result = spawnSync(cmd, { shell: true, stdio: "inherit", ...opts });
  if (result.status !== 0) {
    throw new Error(`命令失败（exit ${result.status}）: ${cmd}`);
  }
};

// ── 下载 deb 并计算 sha256 ─────────────────────────────────

const work = mkdtempSync(join(tmpdir(), "mofang-aur-"));
const debName = `MoFang_${version}_amd64.deb`;
const debUrl = `https://github.com/${REPO}/releases/download/${tag}/${debName}`;
console.log(`下载 ${debUrl}`);
run(`curl -fsSL --retry 3 -o "${join(work, debName)}" "${debUrl}"`);
const debBytes = readFileSync(join(work, debName));
const sha256 = createHash("sha256").update(debBytes).digest("hex");

// ── PKGBUILD / .SRCINFO 生成（同源数据，字段一一对应）──────

// Arch 依赖名 ↔ deb depends 对照：webkit2gtk-4.1 ↔ libwebkit2gtk-4.1-0、
// gtk3 ↔ libgtk-3-0、libayatana-appindicator ↔ libayatana-appindicator3-1、
// gst-libav ↔ gstreamer1.0-libav；gstreamer/gst-plugins-base/good 为
// AppImage bundleMediaFramework 同款媒体框架（视频/音频内嵌预览）。
const AUR_DEPENDS = [
  "webkit2gtk-4.1",
  "gtk3",
  "libayatana-appindicator",
  "gstreamer",
  "gst-plugins-base",
  "gst-plugins-good",
  "gst-libav",
];
const PKGDESC =
  "MoFang (MoFang) - PC creation workbench: clipboard, quick input, resource library, and AI storyboard canvas";

const pkgbuild = `# Maintainer: MoFang Contributors <sheengoa@users.noreply.github.com>
# 官方预编译版（CI 自动更新，勿手改 pkgver）：源码构建请用上游仓库
# https://github.com/sheengoa/mofang ；本包由官方 deb 解包安装。
pkgname=${PACKAGE}
pkgver=${version}
pkgrel=1
pkgdesc="${PKGDESC}"
arch=('x86_64')
url="https://mofang.sheengo.ai"
license=('MIT')
depends=(${AUR_DEPENDS.map((d) => `'${d}'`).join(" ")})
provides=('mofang')
conflicts=('mofang')
source_x86_64=("${debUrl}")
sha256sums_x86_64=('${sha256}')
options=('!strip')

package() {
    cd "$srcdir"
    # 官方 deb payload 解包：/usr/bin/mofang、/usr/bin/mofang-ctl、
    # icons 与 .desktop 一并就位（binutils 的 ar 与 libarchive 的 bsdtar
    # 均在 base-devel 内，无额外依赖）。
    ar x "${debName}" data.tar.xz
    mkdir -p "$pkgdir/usr"
    bsdtar -xf data.tar.xz -C "$pkgdir"
}
`;

// .SRCINFO 由 PKGBUILD 字段直译（CI runner 无 makepkg，手写生成保持
// 与上表同源；AUR 元数据页依赖它）。缩进必须是制表符。
const srcinfo = [
  "pkgbase = " + PACKAGE,
  `\tpkgdesc = ${PKGDESC}`,
  `\tpkgver = ${version}`,
  "\tpkgrel = 1",
  "\tarch = x86_64",
  "\turl = https://mofang.sheengo.ai",
  "\tlicense = MIT",
  "\tprovides = mofang",
  "\tconflicts = mofang",
  ...AUR_DEPENDS.map((d) => `\tdepends = ${d}`),
  `\tsource_x86_64 = ${debUrl}`,
  `\tsha256sums_x86_64 = ${sha256}`,
  "pkgname = " + PACKAGE,
].join("\n") + "\n";

// ── SSH 就绪 + clone + 提交推送 ────────────────────────────

const keyFile = join(work, "aur_key");
writeFileSync(keyFile, sshKey.endsWith("\n") ? sshKey : sshKey + "\n", { mode: 0o600 });
const gitSsh = `ssh -i ${keyFile} -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new`;
const gitEnv = { ...process.env, GIT_SSH_COMMAND: gitSsh };

const repoDir = join(work, PACKAGE);
try {
  run(`git clone --depth 1 "${AUR_CLONE_URL}" "${repoDir}"`, { env: gitEnv });
} catch {
  // AUR 懒惰建库：clone 失败按首包建档流程兜底（init + remote add）。
  console.log("clone 失败（多为首包不存在），按建档流程初始化…");
  run(`git init -b main "${repoDir}"`);
  run(`git -C "${repoDir}" remote add origin "${AUR_CLONE_URL}"`);
}

writeFileSync(join(repoDir, "PKGBUILD"), pkgbuild);
writeFileSync(join(repoDir, ".SRCINFO"), srcinfo);
run(`git -C "${repoDir}" add PKGBUILD .SRCINFO`);
const commit = spawnSync("git", ["-C", repoDir, "diff", "--cached", "--quiet"], {
  encoding: "utf8",
});
if (commit.status === 0) {
  console.log(`AUR ${PACKAGE} 已是 ${version}，无变更可提交。`);
  process.exit(0);
}
run(`git -C "${repoDir}" commit -m "Update to v${version}"`, { env: gitEnv });
console.log(`推送 ${PACKAGE} ${version} 到 AUR…`);
run(`git -C "${repoDir}" push origin main`, { env: gitEnv });
console.log(`AUR ${PACKAGE} 已更新到 ${version}。`);
rmSync(work, { recursive: true, force: true });
