// ffmpeg 落位脚本（抽帧 / 视频工具 / 语音转写的前置引擎）：按
// config/ffmpeg-pins.json 固定的版本下载、校验 SHA-256、只取出 ffmpeg
// 可执行文件放到 src-tauri/resources/ffmpeg/（打包时随资源进安装包）。
//
// 为什么要有这个脚本（2026-12-05 供应链加固）：
// - 此前 CI 从 BtbN 的 `latest` 滚动标签下载 master 构建，每天内容都不同，
//   且没有任何校验——发版产物里混进什么全凭上游当天状态。现固定到上游
//   （仓库已迁至 FFmpeg-Builds/FFmpeg-Builds，旧地址 BtbN/FFmpeg-Builds 重定向）
//   的月度保留标签（日构建标签只留最近 14 个，每月最后一个构建保留两年——
//   见其 README 的 Release Retention Policy；到期后资产下线，靠固定文件里的
//   哈希与上游提交号仍然指得清「发出去的是哪个构建、源码在哪」），
//   压缩包与解出的可执行文件各自钉死 SHA-256，摘要取自 GitHub 资产接口的
//   digest 字段并经本地实算复核。
// - Linux 此前直接拷 runner 上 apt 装的 /usr/bin/ffmpeg：动态链接 runner
//   镜像的 libav*，用户机器上 soname 不一致就加载失败；而应用只要文件
//   存在就优先用内置版本，反而挡住了本来可用的系统 ffmpeg。现固定为
//   BtbN 的静态构建，运行时另有一道「起得来才用」的验证（canvas_media.rs
//   resolve_ffmpeg）。
//
// 用法：
//   node scripts/fetch-ffmpeg.mjs            # 按当前平台落位；已就位且哈希
//                                           # 相符则跳过（CI 缓存命中即零下载）
//   node scripts/fetch-ffmpeg.mjs --force    # 强制重新下载
//   pnpm fetch:ffmpeg                        # 同上（本地开发跑视频工具前执行）
//
// 网络慢或直连 GitHub 不通时，可设 MOFANG_FFMPEG_MIRROR_PREFIX 指向任意
// GitHub 下载镜像——例如 https://ghproxy.net/ ——脚本会在固定地址前拼上该
// 前缀。哈希是唯一信任根：镜像下回来的包过不了校验就不会被采用。
//
// 升级版本：改 config/ffmpeg-pins.json（tag / asset / 两个 sha256，以及
// ffmpegCommit / buildScriptsCommit），摘要取
// `gh api repos/FFmpeg-Builds/FFmpeg-Builds/releases/tags/<tag>` 里对应资产的
// digest；解出的可执行文件哈希用 `sha256sum` 实算后填入 binarySha256。
// ffmpegCommit 取新 version 串里 `-g` 之后那段短哈希的完整形式
// （`gh api repos/FFmpeg/FFmpeg/commits/<短哈希>`）；buildScriptsCommit 取
// 构建时刻上游默认分支的最新提交——标签名即构建的 UTC 起始时刻
// （autobuild-2026-11-30-12-45 →
// `gh api "repos/FFmpeg-Builds/FFmpeg-Builds/commits?until=2026-11-30T12:45:00Z&per_page=1"`）。
// 随后同步改随包的第三方声明 src-tauri/resources/ffmpeg/THIRD_PARTY_NOTICES.txt
// （取值全部抄自固定文件；背景见同目录 README.txt「许可材料」）——架构守卫
// 规则 33 校验两处一致，漏改即红。
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  createReadStream,
  createWriteStream,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { pipeline } from "node:stream/promises";
import { fileURLToPath } from "node:url";

const repoRoot = dirname(dirname(fileURLToPath(import.meta.url)));
// MOFANG_FFMPEG_PINS：换一份固定配置（自测校验失败路径用），日常不需要。
const pinsPath = process.env.MOFANG_FFMPEG_PINS ?? join(repoRoot, "config", "ffmpeg-pins.json");
const outputDir = join(repoRoot, "src-tauri", "resources", "ffmpeg");

class FetchError extends Error {}

const fail = (message) => {
  throw new FetchError(message);
};

async function sha256File(path) {
  const hash = createHash("sha256");
  await pipeline(createReadStream(path), hash);
  return hash.digest("hex");
}

async function download(url, target) {
  const response = await fetch(url, { redirect: "follow", signal: AbortSignal.timeout(20 * 60 * 1000) });
  if (!response.ok) fail(`下载失败：HTTP ${response.status} ${url}`);
  if (!response.body) fail(`下载失败：响应没有正文 ${url}`);
  await pipeline(response.body, createWriteStream(target));
}

/** 解包工具：Windows 优先系统自带的 bsdtar（同时认 zip 与 tar.xz）。 */
function tarCommand() {
  if (process.platform === "win32") {
    const systemTar = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");
    if (existsSync(systemTar)) return systemTar;
  }
  return "tar";
}

async function main() {
  const force = process.argv.includes("--force");
  const targetKey =
    process.platform === "win32" ? "win32-x64" : process.platform === "linux" ? "linux-x64" : null;
  if (!targetKey) fail(`不支持的平台：${process.platform}（只提供 win32-x64 / linux-x64）`);

  const pins = JSON.parse(readFileSync(pinsPath, "utf8"));
  const pin = pins.targets?.[targetKey];
  if (!pin?.asset || !pin?.sha256 || !pin?.binarySha256 || !pin?.member || !pin?.output) {
    fail(`config/ffmpeg-pins.json 缺少 ${targetKey} 的固定信息`);
  }
  const outputPath = join(outputDir, pin.output);

  if (!force && existsSync(outputPath) && (await sha256File(outputPath)) === pin.binarySha256) {
    console.log(`ffmpeg 已就位且与固定版本一致，跳过下载：${outputPath}`);
    return;
  }

  const url = `${process.env.MOFANG_FFMPEG_MIRROR_PREFIX ?? ""}${pins.baseUrl}/${pins.tag}/${pin.asset}`;
  const tempDir = mkdtempSync(join(tmpdir(), "mofang-ffmpeg-"));
  try {
    const archivePath = join(tempDir, pin.asset);
    console.log(`下载 ffmpeg：${url}`);
    await download(url, archivePath);

    const archiveHash = await sha256File(archivePath);
    if (archiveHash !== pin.sha256) {
      fail(
        `压缩包 SHA-256 不符，拒绝使用：\n  期望 ${pin.sha256}\n  实际 ${archiveHash}\n` +
          `  来源 ${url}`,
      );
    }
    console.log(`压缩包校验通过（${(statSync(archivePath).size / 1048576).toFixed(1)} MB）`);

    const extracted = join(tempDir, pin.member);
    const untar = spawnSync(tarCommand(), ["-xf", archivePath, "-C", tempDir, pin.member], {
      stdio: "inherit",
    });
    if (untar.status !== 0 || !existsSync(extracted)) {
      fail(`解包失败：压缩包里取不到 ${pin.member}`);
    }
    const binaryHash = await sha256File(extracted);
    if (binaryHash !== pin.binarySha256) {
      fail(
        `可执行文件 SHA-256 不符，拒绝使用：\n  期望 ${pin.binarySha256}\n  实际 ${binaryHash}`,
      );
    }

    mkdirSync(outputDir, { recursive: true });
    // 临时目录与仓库可能不在同一卷（rename 跨卷会失败）：先拷到目标旁再
    // 原子改名顶替，任何时刻目标路径都不会出现半个文件。
    const staging = `${outputPath}.tmp`;
    copyFileSync(extracted, staging);
    if (process.platform !== "win32") chmodSync(staging, 0o755);
    renameSync(staging, outputPath);
    console.log(
      `ffmpeg ${pins.version} 已落位：${outputPath}（${(statSync(outputPath).size / 1048576).toFixed(1)} MB）`,
    );
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
}

main().catch((error) => {
  console.error(`[fetch-ffmpeg] ${error instanceof FetchError ? error.message : String(error)}`);
  process.exit(1);
});
