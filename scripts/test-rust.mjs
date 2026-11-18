// Rust lib 单测统一入口（替代已移除的 src-tauri/test.cmd Batchfile）。
//
// Windows：lib 单元测试进程需要嵌入 Common-Controls v6 清单才能启动
// （src-tauri/build.rs 注释实证了构建脚本与 rustc-link-arg-tests 均无法只
// 作用于 lib 测试二进制），经 RUSTFLAGS 注入 /MANIFESTINPUT 内嵌
// tests.manifest——与 CI（ci.yml / build.yml Windows job）同一语义。
// 非 Windows 直接透传 cargo test --lib。
//
// 本机 MSVC/SDK 的 PATH 需求（VS 非默认位置、Git Bash link.exe 抢占）
// 不在本脚本职责内，见 README「本地开发」的 Windows 提示。
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = dirname(dirname(fileURLToPath(import.meta.url)));
const tauriDir = join(repoRoot, "src-tauri");
const args = process.argv.slice(2);

// MANIFESTINPUT 路径由脚本位置推导，无本机硬编码；RUSTFLAGS 按空白切分，
// 仓库检出路径含空格时不适用（与 CI 内联写法同假设）。
const env = { ...process.env };
if (process.platform === "win32") {
  env.RUSTFLAGS = [
    "-C link-arg=/MANIFEST:EMBED",
    `-C link-arg=/MANIFESTINPUT:${join(tauriDir, "tests.manifest")}`,
  ].join(" ");
}

const result = spawnSync("cargo", ["test", "--lib", ...args], {
  cwd: tauriDir,
  stdio: "inherit",
  env,
});
process.exit(result.status ?? 1);
