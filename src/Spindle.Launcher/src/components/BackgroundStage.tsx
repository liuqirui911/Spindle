import { useEffect, useRef } from 'react';
import { BUILTIN_BACKGROUND } from '../assets/builtinBackground';
import type { PageId } from '../types';

export interface ActiveMedia {
  kind: 'builtin' | 'image' | 'video';
  src?: string;
  poster?: string;
}

interface BackgroundStageProps {
  allowVideoBackground: boolean;
  activeMedia: ActiveMedia;
  activePage: PageId;
  loopVideo: boolean;
  onVideoEnded?: () => void;
}

export function BackgroundStage({
  allowVideoBackground,
  activeMedia,
  activePage,
  loopVideo,
  onVideoEnded,
}: BackgroundStageProps) {
  const videoRef = useRef<HTMLVideoElement>(null);

  const isBuiltin = activeMedia.kind === 'builtin' || !activeMedia.src;
  const resolvedKind: 'image' | 'video' = isBuiltin
    ? allowVideoBackground
      ? 'video'
      : 'image'
    : activeMedia.kind === 'video'
      ? 'video'
      : 'image';
  const resolvedSrc = isBuiltin
    ? allowVideoBackground
      ? BUILTIN_BACKGROUND.videoSrc
      : BUILTIN_BACKGROUND.posterSrc
    : activeMedia.src!;
  const resolvedPoster = isBuiltin ? BUILTIN_BACKGROUND.posterSrc : activeMedia.poster;

  useEffect(() => {
    const video = videoRef.current;
    if (!video || resolvedKind !== 'video') return;

    const syncPlayback = () => {
      if (document.hidden || activePage !== 'home') {
        video.pause();
      } else {
        void video.play().catch(() => {});
      }
    };

    syncPlayback();
    document.addEventListener('visibilitychange', syncPlayback);
    return () => document.removeEventListener('visibilitychange', syncPlayback);
  }, [resolvedKind, resolvedSrc, activePage]);

  return (
    <div className="wallpaper-layer" aria-hidden="true">
      {resolvedKind === 'image' ? (
        <img key={resolvedSrc} src={resolvedSrc} alt="" className="wallpaper-img active" />
      ) : (
        <video
          key={resolvedSrc}
          ref={videoRef}
          className="wallpaper-video active"
          src={resolvedSrc}
          poster={resolvedPoster}
          autoPlay
          muted
          playsInline
          loop={isBuiltin ? true : loopVideo}
          onEnded={isBuiltin ? undefined : onVideoEnded}
        />
      )}

      <div className="wallpaper-vignette" />
    </div>
  );
}
