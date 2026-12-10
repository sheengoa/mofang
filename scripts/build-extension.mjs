// 浏览器扩展构建：tsc 编译（rewriteRelativeImportExtensions 把 .ts 导入
// 重写为 .js）→ 拷贝静态件 →（--zip）打包。
//
// 产物 extension/dist/ 为 Chrome/Edge「加载解压缩的扩展」直接可用形态。
// 之所以不上 esbuild：仓库工具链刻意零新增依赖（esbuild 不是任何包的传
// 递依赖），而 tsc 本就是直接依赖——content 脚本以「零值导入自包含」的
// 约束换掉打包器，background/popup/options 走 MV3 原生 ES modules。
//
// 用法：pnpm bundle:extension [--zip]
import { createRequire } from "node:module";
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const repoRoot = dirname(dirname(fileURLToPath(import.meta.url)));
const srcDir = join(repoRoot, "extension", "src");
const outDir = join(repoRoot, "extension", "dist");
const zipPath = join(repoRoot, "extension", "MoFang-Extension.zip");

// 1) 编译（tsconfig 排除 *.test.ts；类型检查随编译一并进行）。
const tscJs = require.resolve("typescript/bin/tsc");
execFileSync(process.execPath, [tscJs, "-p", join(repoRoot, "extension", "tsconfig.json")], {
  stdio: "inherit",
});

// 2) 静态件（tsc 只出 js）。
mkdirSync(outDir, { recursive: true });
for (const name of ["manifest.json", "popup.html", "options.html"]) {
  cpSync(join(srcDir, name), join(outDir, name));
}

// 3) 可选 zip（发布链用；本地调试直接加载 dist/）。
if (process.argv.includes("--zip")) {
  if (existsSync(zipPath)) rmSync(zipPath);
  if (process.platform === "win32") {
    execFileSync(
      "powershell",
      [
        "-NoProfile", "-Command",
        `Compress-Archive -Path '${outDir.replace(/'/g, "''")}\\*' -DestinationPath '${zipPath.replace(/'/g, "''")}' -Force`,
      ],
      { stdio: "inherit" },
    );
  } else {
    execFileSync("zip", ["-r", zipPath, "."], { cwd: outDir, stdio: "inherit" });
  }
  console.log(`[bundle:extension] zip → ${zipPath} (${(statSync(zipPath).size / 1024).toFixed(1)} KB)`);
}

const manifest = JSON.parse(readFileSync(join(outDir, "manifest.json"), "utf8"));
console.log(`[bundle:extension] v${manifest.version} → ${outDir}`);
