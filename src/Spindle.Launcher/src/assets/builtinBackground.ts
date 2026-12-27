import defaultBgPoster from './wallpapers/default_bg_poster.webp';
import defaultBgVideo from './wallpapers/default_bg.mp4';

export const BUILTIN_BACKGROUND = {
  id: 'default',
  label: '默认动态背景',
  videoSrc: defaultBgVideo,
  posterSrc: defaultBgPoster,
} as const;
