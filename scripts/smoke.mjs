// 真机冒烟（2026-12-05）：启动真实应用二进制，验证「起得来、建库、写日志、
// 持续存活」，超时后收尾。CI 的 Windows 构建在打包后跑（build.yml），
// 本地发版前也可手动执行：
//
//   node scripts/smoke.mjs --exe src-tauri/target/release/mofang.exe
//   node scripts/smoke.mjs --exe src-tauri/target/release/mofang.exe --seconds 15
//
// 隔离：以 MOFANG_DATA_DIR 指向临时目录启动（app_dirs.rs 全量路由数据 /
// 缓存 / 日志；单实例守卫对隔离实例豁免）——不碰已安装实例与本机开发数据。
// 判据（全部满足才通过）：
//   1. 进程存活满 --seconds（提前退出即失败，附退出码与日志尾部）；
//   2. 数据目录出现 data.db（数据库迁移跑通）；
//   3. 日志文件已创建且没有 panic / ERROR 级记录（启动期错误即冒烟失败）。
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const args = process.argv.slice(2);
const flag = (name) => {
  const index = args.indexOf(name);
  return index === -1 ? undefined : args[index + 1];
};

const exe = flag("--exe") ?? join("src-tauri", "target", "release", process.platform === "win32" ? "mofang.exe" : "mofang");
const seconds = Number(flag("--seconds") ?? 12);
if (!existsSync(exe)) {
  console.error(`[smoke] 可执行文件不存在：${exe}（先构建，或用 --exe 指定）`);
  process.exit(1);
}
if (!Number.isFinite(seconds) || seconds < 3 || seconds > 120) {
  console.error(`[smoke] --seconds 需在 3~120 之间：${flag("--seconds")}`);
  process.exit(1);
}

const dataDir = mkdtempSync(join(tmpdir(), "mofang-smoke-"));
const child = spawn(exe, [], {
  detached: true,
  stdio: "ignore",
  env: { ...process.env, MOFANG_DATA_DIR: dataDir },
});
console.log(`[smoke] 已启动 ${exe}`);
console.log(`[smoke] 数据目录（隔离）：${dataDir}`);
console.log(`[smoke] 观察窗口 ${seconds}s`);

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
let failed = false;

try {
  // 1) 存活观察：窗口期里进程退出即失败。
  const exited = new Promise((resolve) => child.on("exit", (code) => resolve({ code })));
  const survived = await Promise.race([
    exited.then(({ code }) => ({ exited: true, code })),
    sleep(seconds * 1000).then(() => ({ exited: false })),
  ]);
  if (survived.exited) {
    console.error(`[smoke] 进程提前退出（code=${survived.code}）`);
    failed = true;
  } else {
    console.log(`[smoke] 存活 ${seconds}s ✓`);
  }

  // 2) data.db 出现（init_db → ensure_schema 全链路跑通）。
  const dbPath = join(dataDir, "data.db");
  if (!existsSync(dbPath) || statSync(dbPath).size === 0) {
    console.error(`[smoke] 数据目录里没有 data.db：${dbPath}`);
    failed = true;
  } else {
    console.log(`[smoke] data.db 已建（${statSync(dbPath).size} 字节）✓`);
  }

  // 3) 日志已写且无 panic / ERROR。日志在 <隔离目录>/logs（lib.rs 接管）。
  const logDir = join(dataDir, "logs");
  const logs = existsSync(logDir) ? readdirSync(logDir).filter((name) => !name.endsWith(".gz")) : [];
  if (logs.length === 0) {
    console.error(`[smoke] 日志目录为空：${logDir}（日志初始化未跑通）`);
    failed = true;
  } else {
    const text = logs.map((name) => readFileSync(join(logDir, name), "utf8")).join("\n");
    const panics = text.split("\n").filter((line) => /panic|ERROR/.test(line));
    if (panics.length > 0) {
      console.error(`[smoke] 日志里有 panic/ERROR（前 5 条）：`);
      for (const line of panics.slice(0, 5)) console.error(`  ${line}`);
      failed = true;
    } else {
      console.log(`[smoke] 日志无 panic/ERROR（${logs.length} 个文件）✓`);
    }
    // 附启动日志尾部，失败时方便定位。
    const tail = text.trimEnd().split("\n").slice(-6);
    console.log(`[smoke] 日志尾部：\n${tail.map((line) => `  ${line}`).join("\n")}`);
  }
} finally {
  if (!child.killed && child.exitCode === null) {
    if (process.platform === "win32") {
      // detached + stdio ignore：按进程树收（应用会起 webview 子进程）。
      spawn("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore" });
    } else {
      process.kill(-child.pid, "SIGTERM");
    }
  }
  // 给收尾一点时间（db 连接关闭、日志 flush），随后清掉隔离目录。
  await sleep(1500);
  rmSync(dataDir, { recursive: true, force: true });
}

if (failed) {
  console.error("[smoke] 冒烟失败");
  process.exit(1);
}
console.log("[smoke] 冒烟通过");
