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

本目录除本说明外的内容均不入库（.gitignore 忽略 ffmpeg.exe / ffmpeg）。
