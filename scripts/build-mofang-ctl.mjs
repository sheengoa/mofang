// 构建 mofang-ctl 控制器并按 target triple 落位（Linux 安装包 externalBin 所需）。
//
// Tauri bundler 不编译 externalBin，要求 src-tauri/binaries/mofang-ctl-<target-triple>
// 在打包前就位（deb 装到 /usr/bin/mofang-ctl，AppImage 装进镜像 usr/bin）。
// Linux 打包（pnpm tauri build / CI build.yml）前必须先跑本脚本：
//   pnpm bundle:ctl
// 仅在 Linux 打包时需要；Windows 打包目标不含 externalBin，无需落位。
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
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

console.log(`cargo build --release --bin mofang-ctl（host: ${triple}）`);
execFileSync("cargo", ["build", "--release", "--bin", "mofang-ctl"], {
  cwd: tauriDir,
  stdio: "inherit",
});

mkdirSync(destDir, { recursive: true });
copyFileSync(src, join(destDir, `mofang-ctl-${triple}${suffix}`));
console.log(`mofang-ctl 已落位: src-tauri/binaries/mofang-ctl-${triple}${suffix}`);
