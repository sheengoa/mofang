视频抽帧 / 视频工具 / 语音转写抽音轨的 ffmpeg 目录
================================================

应用打包时会把本目录整体复制进安装资源（tauri.conf.json → bundle.resources）。
ffmpeg 按以下顺序解析（canvas_media.rs 的 resolve_ffmpeg）：

1. 资源目录 ffmpeg/ 下的 ffmpeg（Windows: ffmpeg.exe，Linux: ffmpeg）
2. 系统 PATH 里的 ffmpeg

每个候选都会先做一次「起得来」验证（跑一次 -version）：文件存在不等于
能加载——下载残包、架构不符、动态库缺失都会起不来，起不来就回退到下一个
候选。验证结果每个进程生命周期只算一次。

如何放置可执行文件：

    pnpm fetch:ffmpeg

脚本（scripts/fetch-ffmpeg.mjs）按 config/ffmpeg-pins.json 固定的版本下载、
校验压缩包与可执行文件的 SHA-256、只取出 ffmpeg 本体放到本目录。已就位且
哈希相符时直接跳过（CI 缓存命中即零下载）。网络不通时可设
MOFANG_FFMPEG_MIRROR_PREFIX 指向任意 GitHub 下载镜像——哈希是唯一信任根，
镜像下回来的包过不了校验不会被采用。

- 开发机：把 ffmpeg 加入 PATH 也行，无需放置本文件。
- 打包发布：CI 在构建前自动执行同一脚本；固定版本与校验值只改
  config/ffmpeg-pins.json（升级步骤见脚本头部注释）。

固定的是 BtbN 的静态 LGPL 构建，两个平台的可执行文件各 130 MB 上下
——体积偏大是已知取舍（全量解码器，任意来源的视频都能抽帧）。要压体积
需要自建裁剪构建（只留常见容器 / 解码器 + PNG / GIF 输出），在 CI 里从
固定版本源码包编译，尚未做。

LGPL 构建不含 x264（GPL 组件），只有 OpenH264：精准剪辑的编码器由
canvas_media.rs 的 TRIM_ENCODERS 按当前 ffmpeg 的能力协商（有 x264 用
x264，否则 OpenH264，画质参数按 SSIM 对齐 crf18）。升级固定版本时换成
别的构建变体不影响这条逻辑，但要知道它存在。手动验证真实二进制：
    MOFANG_TEST_FFMPEG=<ffmpeg 路径> pnpm test:rust trim_precise_with -- --ignored --nocapture

本目录的可执行文件不入库（.gitignore 忽略 ffmpeg.exe / ffmpeg）；许可材料
是入库的（见下），随本目录整体进安装包。


许可材料（随包分发，LGPL 的硬性要求）
====================================

本目录的 ffmpeg 是 LGPL-3.0-or-later 软件。LGPL（连同它并入的 GPLv3 第 4–6
条）要求分发二进制时：① 许可证全文随二进制一起给到接收方；② 给出「对应
源码」的获取位置。安装包不附带源码，走的是「网络下载 + 在二进制旁给出明确
指引」这条路径，所以下面三份文件必须和可执行文件放在一起：

    THIRD_PARTY_NOTICES.txt  第三方声明：组件 / 许可证 / 构建来源 / 对应源码
                             地址 / 接收方的权利
    COPYING.LGPLv3           GNU LGPL v3 全文
    COPYING.GPLv3            GNU GPL v3 全文（LGPL v3 并入其条款）

来源与完整性：
- 两份全文是 FFmpeg 源码树（config/ffmpeg-pins.json 的 ffmpegCommit）里
  COPYING.LGPLv3 / COPYING.GPLv3 的逐字节副本；前者与上游压缩包自带的
  LICENSE.txt 逐字节相同。.gitattributes 对这两个文件关闭换行转换，任何
  平台检出、打包都保持原样。
- 声明里的版本 / 标签 / 资产名 / 哈希 / 上游提交抄自 config/ffmpeg-pins.json
  ——升级固定版本时两处同步改，架构守卫规则 33 校验一致，漏改即红；同一条
  规则还校验 tauri.conf.json 仍把本目录映射进安装资源。

升级固定版本：先改 config/ffmpeg-pins.json（步骤见 scripts/fetch-ffmpeg.mjs
头注释），再同步改 THIRD_PARTY_NOTICES.txt，然后跑 pnpm test 看规则 33。

已知未覆盖：上游静态构建链接了几十个第三方库（多为 BSD / MIT 类宽松许可，
部分为 LGPL 2.x），按各自条款二进制分发时应一并附带其版权声明与许可文本；
上游压缩包自己也只附了一份 LGPL 全文，要补齐需按上游 scripts.d 逐库汇总
LICENSE，尚未做。MoFang 自身的 Rust / npm 依赖同理未汇总。
