// 资源侧原生控件播放器（<video>/<audio> + controls）：自 ResourceMedia.tsx
// 拆出——媒体引用胶囊灯箱（components/MediaRefLightbox）消费它，而
// ResourceSegments 又在 ResourceMedia.tsx 里消费灯箱，同文件互引会成环；
// 拆文件断链（架构守卫规则 3 白名单随迁）。ResourceMedia.tsx 保留转发
// 出口，既有 import 零改动。
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { openResourceFile } from "../../domain/mediaAssets";
import { useResourceMediaSrc } from "../../hooks/useResourceMediaSrc";
import { Icons } from "../../components/Icons";

export interface ResourceMediaMetadata {
  duration?: number;
  width?: number;
  height?: number;
}

export function ResourceMediaPlayer({
  kind,
  path,
  compact = false,
  resolvedSrc,
  onMediaMetadata,
  version,
  autoPlay = true,
  mediaRefCallback,
  onTimeUpdate,
}: {
  kind: "video" | "audio";
  path: string;
  compact?: boolean;
  resolvedSrc?: string;
  onMediaMetadata?: (meta: ResourceMediaMetadata) => void;
  version?: string;
  /** 画布工具节点预览窗关闭自动播放（用户拖时间轴定向查看）。 */
  autoPlay?: boolean;
  /** 媒体元素引用回调：调用方程序化 seek（播放头同步）时需要。 */
  mediaRefCallback?: (el: HTMLVideoElement | HTMLAudioElement | null) => void;
  /** 播放时刻回调：原生控件拖动时回写外部状态。 */
  onTimeUpdate?: (t: number) => void;
}) {
  const { t } = useTranslation();
  const { src, failed } = useResourceMediaSrc(path, version, resolvedSrc);
  const mediaRef = useRef<HTMLVideoElement | HTMLAudioElement | null>(null);
  const [autoplayBlocked, setAutoplayBlocked] = useState(false);
  const [mediaFailed, setMediaFailed] = useState(false);
  const [openFailed, setOpenFailed] = useState(false);

  const openInSystemPlayer = async () => {
    setOpenFailed(false);
    try {
      await openResourceFile(path);
    } catch {
      setOpenFailed(true);
    }
  };

  const handlePlaybackFailure = (error: unknown) => {
    const errorName = error && typeof error === "object" && "name" in error
      ? String(error.name)
      : "";
    if (errorName === "NotAllowedError") {
      setAutoplayBlocked(true);
    } else if (errorName !== "AbortError") {
      setMediaFailed(true);
    }
  };

  const startPlayback = (media: HTMLMediaElement) => {
    if (!autoPlay) return;
    const playResult = media.play();
    if (playResult) {
      void playResult.catch(handlePlaybackFailure);
    }
  };

  const handleRef = (el: HTMLVideoElement | HTMLAudioElement | null) => {
    mediaRef.current = el;
    mediaRefCallback?.(el);
  };

  const handleTimeUpdate = (event: React.SyntheticEvent<HTMLMediaElement>) => {
    onTimeUpdate?.(event.currentTarget.currentTime);
  };

  useEffect(() => {
    setAutoplayBlocked(false);
    setMediaFailed(false);
    setOpenFailed(false);
    const media = mediaRef.current;
    if (!media || !src) return;
    return () => {
      media.pause();
    };
  }, [src]);

  if (failed || mediaFailed) {
    return (
      <div className="resource-media-fallback resource-media-player-fallback" role="status">
        {kind === "video" ? Icons.video : Icons.audio}
        <span>{t("resources.mediaUnavailable")}</span>
        <button type="button" className="resource-secondary-button resource-media-open-button" onClick={() => void openInSystemPlayer()}>
          {Icons.play}
          <span>{t("resources.openInSystemPlayer")}</span>
        </button>
        {openFailed && <span className="resource-media-note">{t("resources.openMediaFailed")}</span>}
      </div>
    );
  }
  if (!src) return <div className="resource-media-loading resource-media-player-loading" aria-hidden="true" />;

  const player = kind === "video" ? (
    <video
      ref={handleRef}
      className="resource-media-video"
      src={src}
      key={`video-${src}`}
      controls
      autoPlay={autoPlay}
      playsInline
      preload="metadata"
      onTimeUpdate={handleTimeUpdate}
      onLoadedMetadata={(event) => {
        setMediaFailed(false);
        const media = event.currentTarget;
        if (!onMediaMetadata) return;
        onMediaMetadata({
          duration: Number.isFinite(media.duration) && media.duration > 0 ? media.duration : undefined,
          width: kind === "video" ? (media as HTMLVideoElement).videoWidth || undefined : undefined,
          height: kind === "video" ? (media as HTMLVideoElement).videoHeight || undefined : undefined,
        });
      }}
      onCanPlay={(event) => {
        setMediaFailed(false);
        startPlayback(event.currentTarget);
      }}
      onPlay={() => {
        setMediaFailed(false);
        setAutoplayBlocked(false);
      }}
      onError={(event) => {
        if (event.currentTarget !== mediaRef.current) return;
        setMediaFailed(true);
      }}
    />
  ) : (
    <audio
      ref={handleRef}
      className="resource-media-audio"
      src={src}
      key={`audio-${src}`}
      controls
      autoPlay={autoPlay}
      preload="metadata"
      onTimeUpdate={handleTimeUpdate}
      onLoadedMetadata={(event) => {
        setMediaFailed(false);
        const media = event.currentTarget;
        if (!onMediaMetadata) return;
        onMediaMetadata({
          duration: Number.isFinite(media.duration) && media.duration > 0 ? media.duration : undefined,
        });
      }}
      onCanPlay={(event) => {
        setMediaFailed(false);
        startPlayback(event.currentTarget);
      }}
      onPlay={() => {
        setMediaFailed(false);
        setAutoplayBlocked(false);
      }}
      onError={(event) => {
        if (event.currentTarget !== mediaRef.current) return;
        setMediaFailed(true);
      }}
    />
  );

  return (
    <div className={`resource-media-player${compact ? " compact" : ""}`}>
      {player}
      {!mediaFailed && autoplayBlocked && (
        <span className="resource-media-note" role="status">
          {t("resources.autoplayBlocked")}
        </span>
      )}
    </div>
  );
}
