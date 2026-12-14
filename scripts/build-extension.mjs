// 浏览器扩展构建：tsc 编译（rewriteRelativeImportExtensions 把 .ts 导入
// 重写为 .js）→ 拷贝静态件 → 镜像到随包落位目录 →（--zip）打包。
//
// 产物 extension/dist/ 为 Chrome/Edge「加载解压缩的扩展」直接可用形态。
// 之所以不上 esbuild：仓库工具链刻意零新增依赖（esbuild 不是任何包的传
// 递依赖），而 tsc 本就是直接依赖——content 脚本以「零值导入自包含」的
// 约束换掉打包器，background/popup/options 走 MV3 原生 ES modules。
//
// 用法：pnpm bundle:extension [--zip]
// tauri.conf.json 的 beforeBundleCommand 会在每次打包前自动跑一遍——安装包
// 自带插件目录，应用内引导「加载已解压的扩展」直接指向它（此前插件只以
// zip 挂在 GitHub Release，装了安装包的用户在应用内与官网都找不到）。
import { createRequire } from "node:module";
import { execFileSync } from "node:child_process";
import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const repoRoot = dirname(dirname(fileURLToPath(import.meta.url)));
const srcDir = join(repoRoot, "extension", "src");
const outDir = join(repoRoot, "extension", "dist");
const zipPath = join(repoRoot, "extension", "MoFang-Extension.zip");
const stageDir = join(repoRoot, "src-tauri", "resources", "extension");

// 1) 编译（tsconfig 排除 *.test.ts；类型检查随编译一并进行）。
const tscJs = require.resolve("typescript/bin/tsc");
execFileSync(process.execPath, [tscJs, "-p", join(repoRoot, "extension", "tsconfig.json")], {
  stdio: "inherit",
});

// 1.5) content.js 经典脚本化整形 + 守卫。两层事实：
//   ① `import type` 会让 tsc 判定模块；② module=NodeNext + 仓库根
//   package.json 的 "type": "module" 会让零导入文件也被判模块——两者都
//   在产物尾部追加纯标记 `export {};`，经典 content script 加载到 ES
//   module 语法即 SyntaxError，整段脚本不运行（悬停徽章全灭，实机抓过）。
//   这里剥掉该标记；真实 import/export 语句则由守卫直接拦截构建。
const contentJsPath = join(outDir, "content.js");
if (!existsSync(contentJsPath)) {
  console.error("[bundle:extension] dist/content.js 缺失（tsconfig 应包含 content.ts）");
  process.exit(1);
}
const contentJs = readFileSync(contentJsPath, "utf8").replace(/^export \{\};?\s*$/m, "");
if (/^\s*(import|export)[\s{]/m.test(contentJs)) {
  console.error("[bundle:extension] dist/content.js 含 import/export 语句——content script 必须是经典脚本，构建终止");
  process.exit(1);
}
writeFileSync(contentJsPath, contentJs);

// 2) 静态件（tsc 只出 js）：页面/清单 + 图标 + _locales 双语消息包。
//    覆盖式拷贝（force），不先删目录——运行中的 Edge/Chrome 持有 dist
//    文件句柄时 rmSync 会 ENOTEMPTY（用户与应用同时在线是常态）。
mkdirSync(outDir, { recursive: true });
for (const name of ["manifest.json", "popup.html", "options.html"]) {
  cpSync(join(srcDir, name), join(outDir, name), { force: true });
}
for (const name of ["icons", "_locales"]) {
  cpSync(join(srcDir, name), join(outDir, name), { recursive: true, force: true });
}

// 2.5) 镜像到随包落位目录 src-tauri/resources/extension/（tauri.conf.json
//      bundle.resources 从这里取，与 ffmpeg 同一先例）。不直接打包
//      extension/dist：它不入库（根 .gitignore 的 dist/），而 tauri-build
//      在一切 cargo 命令下校验资源路径存在——干净检出时目录缺失会让
//      cargo check / test 一起失败。落位目录靠一个入库的 .gitignore 常驻
//      （占位），产物本身不入库。先清空再拷：上一版多出来的文件不得
//      残留在安装包里（.gitignore 是占位常驻，保留）。
mkdirSync(stageDir, { recursive: true });
for (const entry of readdirSync(stageDir)) {
  if (entry === ".gitignore") continue;
  rmSync(join(stageDir, entry), { recursive: true, force: true });
}
mirror(outDir, stageDir);

/** 递归拷贝目录内容（不依赖 cpSync 对「目标已存在」的并入语义）。 */
function mirror(from, to) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    const source = join(from, entry.name);
    const target = join(to, entry.name);
    if (entry.isDirectory()) {
      mirror(source, target);
    } else if (entry.isFile()) {
      copyFileSync(source, target);
    }
  }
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
