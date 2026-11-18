// 构建 mofang-ctl 控制器并按 target triple 落位（Linux 安装包 externalBin 所需）。
//
// Tauri bundler 不编译 externalBin，要求 src-tauri/binaries/mofang-ctl-<target-triple>
// 在打包前就位（deb 装到 /usr/bin/mofang-ctl，AppImage 装进镜像 usr/bin）。
// 且 tauri-build 构建脚本在 Linux 的任何 cargo 命令（check/test/dev/build，
// 含本脚本自身的 cargo build）都会校验该路径存在——先落 0 字节占位满足
// 校验，编译成功后真实产物覆盖（CI 打包 job 在 gate 通过后才跑本脚本，
// 编译失败不会带占位产物进包）。Linux 上任何 cargo 命令前必须先跑本脚本：
//   pnpm bundle:ctl
// 仅在 Linux 需要；Windows 打包目标不含 externalBin，无需落位。
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = dirname(dirname(fileURLToPath(import.meta.url)));
const tauriDir = join(repoRoot, "src-tauri");

function hostTriple() {
  const out = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const match = out.match(/^host: (.+)$/m);
  if (!match) throw new Error("无法从 rustc -vV 解析 host target triple");
  return match[1];
}

const triple = hostTriple();
const suffix = process.platform === "win32" ? ".exe" : "";
const src = join(tauriDir, "target", "release", `mofang-ctl${suffix}`);
const destDir = join(tauriDir, "binaries");
const dest = join(destDir, `mofang-ctl-${triple}${suffix}`);

// 占位先于 cargo：构建脚本对 externalBin 的路径校验发生在一切 cargo 命令
// 的 build.rs 阶段（0.1.1 发布实证：Linux gate 的 cargo test 被它拦死）。
mkdirSync(destDir, { recursive: true });
writeFileSync(dest, "");

console.log(`cargo build --release --bin mofang-ctl（host: ${triple}）`);
execFileSync("cargo", ["build", "--release", "--bin", "mofang-ctl"], {
  cwd: tauriDir,
  stdio: "inherit",
});

copyFileSync(src, dest);
console.log(`mofang-ctl 已落位: src-tauri/binaries/mofang-ctl-${triple}${suffix}`);
