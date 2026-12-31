import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  cancelGameDownload,
  clearBgCache,
  fetchBingNext,
  fetchHoyoverseBackgrounds,
  fetchMiyousheNews,
  fetchSophonBuild,
  getBgCacheStats,
  getBingState,
  getDownloadProgress,
  isTauriEnv,
  launchGame,
  listLogFiles,
  loadWorkspace,
  onDownloadProgress,
  onGameExited,
  onLaunchFinished,
  onLaunchProgress,
  openExternalUrl,
  openInExplorer,
  pickDirectoryDialog,
  pickGameExeDialog,
  pickMediaFileDialog,
  prepareHoyoverseBackground,
  readLogFile,
  resetModConfig,
  saveLoaderConfig,
  saveModConfig,
  scanGameExe,
  scanLocalSlideshow,
  startGameDownload,
  toMediaUrl,
  updatePrefs,
  verifyMapHash,
} from './api';
import { BackgroundStage, type ActiveMedia } from './components/BackgroundStage';
import { DownloadDialog } from './components/DownloadDialog';
import { LaunchDialog } from './components/LaunchDialog';
import { NavRail } from './components/NavRail';
import { TitleBar } from './components/TitleBar';
import { ToastStack } from './components/ToastStack';
import type {
  BackgroundCacheStats,
  BingBackgroundState,
  DownloadMode,
  DownloadProgressEvent,
  GameScanResult,
  HoyoverseBackgroundItem,
  HoyoverseCatalog,
  LaunchFinishedEvent,
  LaunchProgressEvent,
  LauncherPrefs,
  LocalMediaItem,
  LogFileEntry,
  MiyousheNewsFeed,
  PageId,
  SophonBuildInfo,
  ToastMessage,
  WorkspaceSnapshot,
} from './types';
import { DiagnosticsView } from './views/DiagnosticsView';
import { HomeView } from './views/HomeView';
import { ModsView } from './views/ModsView';
import { SettingsView } from './views/SettingsView';

const VIDEO_EXT_RE = /\.(mp4|webm|mov)$/i;

export function App() {
  const [snapshot, setSnapshot] = useState<WorkspaceSnapshot | null>(null);
  const [activePage, setActivePage] = useState<PageId>('home');
  const [subtab, setSubtab] = useState<string | undefined>(undefined);
  const [logFiles, setLogFiles] = useState<LogFileEntry[]>([]);
  const [toasts, setToasts] = useState<ToastMessage[]>([]);
  const toastIdRef = useRef(1);

  // Background pipelines state
  const [bingState, setBingState] = useState<BingBackgroundState | null>(null);
  const [bingBust, setBingBust] = useState<number>(0);
  const [bingLoading, setBingLoading] = useState(false);

  const [hoyoCatalog, setHoyoCatalog] = useState<HoyoverseCatalog | null>(null);
  const [hoyoLoading, setHoyoLoading] = useState(false);
  const [hoyoPreparingId, setHoyoPreparingId] = useState<string | null>(null);
  const [hoyoActiveItem, setHoyoActiveItem] = useState<HoyoverseBackgroundItem | null>(null);

  const [slideshowItems, setSlideshowItems] = useState<LocalMediaItem[]>([]);
  const [slideshowIndex, setSlideshowIndex] = useState(0);
  const [slideshowPaused, setSlideshowPaused] = useState(false);
  const [cacheStats, setCacheStats] = useState<BackgroundCacheStats | null>(null);

  const [launchOpen, setLaunchOpen] = useState(false);
  const [launchRunning, setLaunchRunning] = useState(false);
  const [launchProgress, setLaunchProgress] = useState<LaunchProgressEvent | null>(null);
  const [launchFinished, setLaunchFinished] = useState<LaunchFinishedEvent | null>(null);
  const lastInjectOverrideRef = useRef<boolean | undefined>(undefined);
  const minimizeOnLaunchRef = useRef(false);
  const minimizeTimerRef = useRef<number | null>(null);
  const toastTimersRef = useRef<Map<number, number>>(new Map());

  const [downloadOpen, setDownloadOpen] = useState(false);
  const [buildInfo, setBuildInfo] = useState<SophonBuildInfo | null>(null);
  const [buildLoading, setBuildLoading] = useState(false);
  const [buildError, setBuildError] = useState<string | null>(null);
  const [downloadProgress, setDownloadProgress] = useState<DownloadProgressEvent | null>(null);

  const [newsFeed, setNewsFeed] = useState<MiyousheNewsFeed | null>(null);
  const [newsLoading, setNewsLoading] = useState(false);
  const [newsError, setNewsError] = useState<string | null>(null);

  const [gameScanning, setGameScanning] = useState(false);
  const [scanResult, setScanResult] = useState<GameScanResult | null>(null);

  useEffect(() => {
    minimizeOnLaunchRef.current = Boolean(snapshot?.prefs.minimizeOnLaunch);
  }, [snapshot?.prefs.minimizeOnLaunch]);

  const pushToast = useCallback(
    (title: string, message: string | undefined, tone: ToastMessage['tone'] = 'info') => {
      setToasts((prev) => {
        const existing = prev.find(
          (t) => t.title === title && t.message === message && t.tone === tone,
        );
        if (existing) {
          const prevTimer = toastTimersRef.current.get(existing.id);
          if (prevTimer !== undefined) window.clearTimeout(prevTimer);
          const nextTimer = window.setTimeout(() => {
            toastTimersRef.current.delete(existing.id);
            setToasts((cur) => cur.filter((t) => t.id !== existing.id));
          }, 3200);
          toastTimersRef.current.set(existing.id, nextTimer);
          return prev;
        }
        const id = toastIdRef.current++;
        const nextTimer = window.setTimeout(() => {
          toastTimersRef.current.delete(id);
          setToasts((cur) => cur.filter((t) => t.id !== id));
        }, 3200);
        toastTimersRef.current.set(id, nextTimer);
        return [...prev.slice(-3), { id, title, message, tone }];
      });
    },
    [],
  );

  const refreshCacheStats = useCallback(async () => {
    try {
      setCacheStats(await getBgCacheStats());
    } catch {
      // Ignore cache stats failure
    }
  }, []);

  const refreshWorkspace = useCallback(async () => {
    try {
      const data = await loadWorkspace();
      setSnapshot(data);
      const logs = await listLogFiles();
      setLogFiles(logs);
      const bingCached = await getBingState();
      setBingState(bingCached);
      void refreshCacheStats();

      if (data.prefs.backgroundSlideshowFolder) {
        try {
          const items = await scanLocalSlideshow(data.prefs.backgroundSlideshowFolder);
          setSlideshowItems(items);
          setSlideshowIndex((idx) => (items.length > 0 ? idx % items.length : 0));
        } catch {
          setSlideshowItems([]);
        }
      } else {
        setSlideshowItems([]);
      }

      if (data.prefs.backgroundSource === 'hoyoverse') {
        try {
          const cat = await fetchHoyoverseBackgrounds(false);
          setHoyoCatalog(cat);
          const sel =
            cat.items.find((i) => i.id === (cat.selectedId ?? data.prefs.hoyoverseSelectedId)) ??
            cat.items[0] ??
            null;
          setHoyoActiveItem(sel);
        } catch {
          // Offline or uncached; user can refresh manually
        }
      }
    } catch (err) {
      pushToast('加载失败', String(err), 'error');
    }
  }, [pushToast, refreshCacheStats]);

  useEffect(() => {
    void refreshWorkspace();
  }, [refreshWorkspace]);

  const handleRefreshNews = useCallback(async (forceRefresh: boolean) => {
    setNewsLoading(true);
    setNewsError(null);
    try {
      const feed = await fetchMiyousheNews(forceRefresh);
      setNewsFeed(feed);
    } catch (err) {
      setNewsError(String(err));
    } finally {
      setNewsLoading(false);
    }
  }, []);

  useEffect(() => {
    void handleRefreshNews(false);
  }, [handleRefreshNews]);

  const handleOpenExternalUrl = useCallback(
    (url: string) => {
      void openExternalUrl(url).catch((err) => {
        pushToast('无法打开链接', String(err), 'error');
      });
    },
    [pushToast],
  );

  // Slideshow auto-advance timer
  useEffect(() => {
    if (
      !snapshot ||
      snapshot.prefs.backgroundSource !== 'local_slideshow' ||
      slideshowItems.length <= 1 ||
      slideshowPaused ||
      snapshot.prefs.slideshowIntervalSec <= 0 ||
      activePage !== 'home'
    ) {
      return;
    }
    const current = slideshowItems[slideshowIndex % slideshowItems.length];
    if (current?.mediaType === 'video' && snapshot.prefs.allowVideoBackground) {
      // Let video end event drive the advance
      return;
    }
    const timer = window.setInterval(() => {
      setSlideshowIndex((prev) => (prev + 1) % slideshowItems.length);
    }, snapshot.prefs.slideshowIntervalSec * 1000);
    return () => window.clearInterval(timer);
  }, [
    snapshot,
    slideshowItems,
    slideshowIndex,
    slideshowPaused,
    activePage,
  ]);

  useEffect(() => {
    let disposed = false;
    let unlistenProg: (() => void) | null = null;
    let unlistenDone: (() => void) | null = null;
    void onLaunchProgress((event) => {
      setLaunchProgress(event);
    }).then((fn) => {
      if (disposed) {
        fn();
        return;
      }
      unlistenProg = fn;
    });
    void onLaunchFinished((event) => {
      setLaunchRunning(false);
      setLaunchFinished(event);
      void refreshWorkspace();
      if (event.ok && event.mode === 'pure') {
        setLaunchOpen(false);
        pushToast('已启动游戏', 'YuanShen.exe 已拉起', 'ok');
      } else if (event.ok) {
        pushToast('注入完成', '游戏正在启动', 'ok');
        if (minimizeOnLaunchRef.current) {
          if (minimizeTimerRef.current !== null) {
            window.clearTimeout(minimizeTimerRef.current);
          }
          minimizeTimerRef.current = window.setTimeout(() => {
            minimizeTimerRef.current = null;
            setLaunchOpen(false);
            if (isTauriEnv()) {
              void getCurrentWindow().minimize();
            }
          }, 800);
        }
      }
    }).then((fn) => {
      if (disposed) {
        fn();
        return;
      }
      unlistenDone = fn;
    });
    let unlistenExit: (() => void) | null = null;
    void onGameExited(() => {
      void refreshWorkspace();
    }).then((fn) => {
      if (disposed) {
        fn();
        return;
      }
      unlistenExit = fn;
    });
    return () => {
      disposed = true;
      if (minimizeTimerRef.current !== null) {
        window.clearTimeout(minimizeTimerRef.current);
        minimizeTimerRef.current = null;
      }
      unlistenProg?.();
      unlistenDone?.();
      unlistenExit?.();
    };
  }, [pushToast, refreshWorkspace]);

  useEffect(() => {
    let disposed = false;
    let unlistenDl: (() => void) | null = null;
    void getDownloadProgress().then((cur) => {
      if (!disposed && cur) setDownloadProgress(cur);
    });
    void onDownloadProgress((event) => {
      setDownloadProgress(event);
      if (!event.active && event.phase === 'done') {
        void refreshWorkspace();
        pushToast(
          event.mode === 'verify' ? '校验完成' : '下载完成',
          event.message,
          event.filesMismatched > 0 ? 'warn' : 'ok',
        );
      } else if (!event.active && event.phase === 'error' && event.error) {
        pushToast('下载失败', event.error, 'error');
      } else if (!event.active && event.phase === 'cancelled') {
        pushToast('已取消下载', undefined, 'info');
      }
    }).then((fn) => {
      if (disposed) {
        fn();
        return;
      }
      unlistenDl = fn;
    });
    return () => {
      disposed = true;
      unlistenDl?.();
    };
  }, [pushToast, refreshWorkspace]);

  const handleUpdatePrefs = useCallback(
    async (patch: Partial<LauncherPrefs>) => {
      if (!snapshot) return;
      try {
        const next = await updatePrefs({ ...snapshot.prefs, ...patch });
        setSnapshot(next);
        if ('backgroundSlideshowFolder' in patch || 'allowVideoBackground' in patch) {
          if (next.prefs.backgroundSlideshowFolder) {
            const items = await scanLocalSlideshow(next.prefs.backgroundSlideshowFolder);
            setSlideshowItems(items);
            setSlideshowIndex(0);
          } else {
            setSlideshowItems([]);
          }
        }
      } catch (err) {
        pushToast('保存偏好失败', String(err), 'error');
      }
    },
    [snapshot, pushToast],
  );

  const handleFetchBuild = useCallback(async (targetDir: string) => {
    setBuildLoading(true);
    setBuildError(null);
    try {
      const info = await fetchSophonBuild(targetDir || null);
      setBuildInfo(info);
    } catch (err) {
      setBuildError(String(err));
    } finally {
      setBuildLoading(false);
    }
  }, []);

  const handleStartDownload = useCallback(
    async (targetDir: string, mode: DownloadMode, lang: string, concurrency: number) => {
      await handleUpdatePrefs({
        downloadDir: targetDir,
        downloadLang: lang,
        downloadConcurrency: concurrency,
      });
      try {
        await startGameDownload({ targetDir, mode, lang, concurrency });
      } catch (err) {
        const msg = String(err);
        if (!msg.includes('取消')) {
          pushToast('启动下载失败', msg, 'error');
        }
      }
    },
    [handleUpdatePrefs, pushToast],
  );

  const handleCancelDownload = useCallback(async () => {
    await cancelGameDownload();
  }, []);

  const handleLoadHoyoverse = useCallback(
    async (forceRefresh: boolean) => {
      setHoyoLoading(true);
      try {
        const cat = await fetchHoyoverseBackgrounds(forceRefresh);
        setHoyoCatalog(cat);
        if (cat.hashChanged) {
          pushToast('检测到官方背景更新', '已自动重置背景选择', 'info');
          const refreshed = await loadWorkspace();
          setSnapshot(refreshed);
        }
        void refreshCacheStats();
      } catch (err) {
        pushToast('获取官方背景失败', String(err), 'error');
      } finally {
        setHoyoLoading(false);
      }
    },
    [pushToast, refreshCacheStats],
  );

  const handleSwitchHoyoverseRegion = useCallback(
    async (region: 'cn' | 'global') => {
      await handleUpdatePrefs({ hoyoverseRegion: region });
      await handleLoadHoyoverse(true);
    },
    [handleUpdatePrefs, handleLoadHoyoverse],
  );

  const handleSelectHoyoverseItem = useCallback(
    async (id: string) => {
      setHoyoPreparingId(id);
      try {
        const prepared = await prepareHoyoverseBackground(id);
        setHoyoActiveItem(prepared);
        setHoyoCatalog((prev) =>
          prev
            ? {
                ...prev,
                selectedId: id,
                items: prev.items.map((item) => (item.id === id ? prepared : item)),
              }
            : prev,
        );
        await handleUpdatePrefs({
          backgroundSource: 'hoyoverse',
          hoyoverseSelectedId: id,
        });
        void refreshCacheStats();
      } catch (err) {
        pushToast('加载官方背景失败', String(err), 'error');
      } finally {
        setHoyoPreparingId(null);
      }
    },
    [handleUpdatePrefs, pushToast, refreshCacheStats],
  );

  const handleToggleBingEnabled = useCallback(
    async (enabled: boolean) => {
      await handleUpdatePrefs({ isBingBackgroundEnabled: enabled });
      if (!enabled) {
        pushToast('已关闭 Bing 每日壁纸', '不再发起 Bing 网络请求', 'info');
        return;
      }
      if (!bingState?.currentPath && isTauriEnv()) {
        setBingLoading(true);
        try {
          const nextState = await fetchBingNext(null, false);
          setBingState(nextState);
          setBingBust(Date.now());
          await handleUpdatePrefs({ backgroundSource: 'bing', isBingBackgroundEnabled: true });
          void refreshCacheStats();
        } catch (err) {
          pushToast('获取 Bing 壁纸失败', String(err), 'error');
        } finally {
          setBingLoading(false);
        }
      } else {
        await handleUpdatePrefs({ backgroundSource: 'bing', isBingBackgroundEnabled: true });
      }
    },
    [handleUpdatePrefs, bingState?.currentPath, pushToast, refreshCacheStats],
  );

  const handleFetchBingNext = useCallback(
    async (date?: string) => {
      if (!snapshot?.prefs.isBingBackgroundEnabled) {
        pushToast('请先启用 Bing 每日壁纸', undefined, 'warn');
        return;
      }
      setBingLoading(true);
      try {
        const nextState = await fetchBingNext(date ?? null, Boolean(date));
        setBingState(nextState);
        setBingBust(Date.now());
        await handleUpdatePrefs({ backgroundSource: 'bing' });
        void refreshCacheStats();
      } catch (err) {
        pushToast('获取 Bing 壁纸失败', String(err), 'error');
      } finally {
        setBingLoading(false);
      }
    },
    [snapshot?.prefs.isBingBackgroundEnabled, handleUpdatePrefs, pushToast, refreshCacheStats],
  );

  const handlePickLocalFile = useCallback(async () => {
    const picked = await pickMediaFileDialog();
    if (!picked) return;
    await handleUpdatePrefs({
      backgroundSource: 'local_file',
      customWallpaperPath: picked,
    });
    pushToast('已切换本地背景', undefined, 'ok');
  }, [handleUpdatePrefs, pushToast]);

  const handlePickSlideshowFolder = useCallback(async () => {
    const folder = await pickDirectoryDialog('选择背景幻灯片文件夹');
    if (!folder) return;
    await handleUpdatePrefs({
      backgroundSource: 'local_slideshow',
      backgroundSlideshowFolder: folder,
    });
    try {
      const items = await scanLocalSlideshow(folder);
      setSlideshowItems(items);
      setSlideshowIndex(0);
      setSlideshowPaused(false);
      pushToast('已开启文件夹幻灯片', `共找到 ${items.length} 个媒体文件`, 'ok');
    } catch (err) {
      pushToast('扫描文件夹失败', String(err), 'error');
    }
  }, [handleUpdatePrefs, pushToast]);

  const handleClearBgCache = useCallback(async () => {
    try {
      const stats = await clearBgCache();
      setCacheStats(stats);
      setBingState(await getBingState());
      setHoyoActiveItem(null);
      setHoyoCatalog((prev) =>
        prev
          ? {
              ...prev,
              items: prev.items.map((i) => ({
                ...i,
                cachedImagePath: null,
                cachedVideoPath: null,
              })),
            }
          : prev,
      );
      pushToast('已清理背景缓存', undefined, 'ok');
    } catch (err) {
      pushToast('清理缓存失败', String(err), 'error');
    }
  }, [pushToast]);

  const handleSaveModConfig = useCallback(
    async (modId: string, values: Record<string, string>) => {
      try {
        const next = await saveModConfig(modId, values);
        setSnapshot(next);
      } catch (err) {
        pushToast('保存配置失败', String(err), 'error');
      }
    },
    [pushToast],
  );

  const handleResetModConfig = useCallback(
    async (modId: string) => {
      try {
        const next = await resetModConfig(modId);
        setSnapshot(next);
        pushToast('已恢复默认配置', undefined, 'ok');
      } catch (err) {
        pushToast('重置失败', String(err), 'error');
      }
    },
    [pushToast],
  );

  const handleSaveLoaderConfig = useCallback(
    async (toggle: string, scale: number, hideUid: boolean) => {
      try {
        const next = await saveLoaderConfig(toggle, scale, hideUid);
        setSnapshot(next);
      } catch (err) {
        pushToast('保存加载器配置失败', String(err), 'error');
      }
    },
    [pushToast],
  );

  const handleLaunch = useCallback(
    async (injectOverride?: boolean) => {
      if (!snapshot || launchRunning) return;
      if (minimizeTimerRef.current !== null) {
        window.clearTimeout(minimizeTimerRef.current);
        minimizeTimerRef.current = null;
      }
      const inject = injectOverride ?? snapshot.prefs.injectEnabled;
      lastInjectOverrideRef.current = inject;
      setLaunchProgress(null);
      setLaunchFinished(null);
      setLaunchRunning(true);
      setLaunchOpen(inject);
      try {
        await launchGame(inject);
      } catch (err) {
        setLaunchRunning(false);
        setLaunchFinished({
          mode: inject ? 'inject' : 'pure',
          ok: false,
          exitCode: 1,
          compactMessage: String(err),
          result: null,
        });
        if (!inject) {
          pushToast('启动失败', String(err), 'error');
        }
      }
    },
    [snapshot, launchRunning, pushToast],
  );

  const handlePickGameExe = useCallback(async () => {
    const picked = await pickGameExeDialog();
    if (!picked) return;
    await handleUpdatePrefs({ gameExe: picked });
    pushToast('已更新游戏路径', picked, 'ok');
  }, [handleUpdatePrefs, pushToast]);

  const handleScanGameExe = useCallback(async () => {
    if (gameScanning) return;
    setGameScanning(true);
    try {
      const result = await scanGameExe(true);
      setScanResult(result);
      const methodLabel =
        result.method === 'ntfs_mft'
          ? 'NTFS MFT'
          : result.method === 'hybrid'
            ? 'MFT+目录扫描'
            : '目录扫描';
      if (result.candidates.length === 0) {
        pushToast(
          '未找到 YuanShen.exe',
          `${methodLabel} · ${result.elapsedMs} ms${result.uacCancelled ? '（已取消提权，仅普通扫描）' : ''}`,
          'warn',
        );
      } else if (result.candidates.length === 1) {
        const only = result.candidates[0];
        await handleUpdatePrefs({ gameExe: only.path });
        pushToast(
          '已自动定位 YuanShen.exe',
          `${methodLabel} · ${result.elapsedMs} ms`,
          'ok',
        );
      } else {
        pushToast(
          `找到 ${result.candidates.length} 个 YuanShen.exe`,
          `${methodLabel} · ${result.elapsedMs} ms · 可在设置中选择`,
          'ok',
        );
      }
    } catch (err) {
      pushToast('全盘查找失败', String(err), 'error');
    } finally {
      setGameScanning(false);
    }
  }, [gameScanning, handleUpdatePrefs, pushToast]);

  const handlePickRuntimeDir = useCallback(async () => {
    const picked = await pickDirectoryDialog('选择 Spindle Runtime 根目录');
    if (!picked) return;
    await handleUpdatePrefs({ runtimeDir: picked });
    await refreshWorkspace();
    pushToast('已更新 Runtime 目录', picked, 'ok');
  }, [handleUpdatePrefs, refreshWorkspace, pushToast]);

  const handleOpenFolder = useCallback(
    (path: string) => {
      void openInExplorer(path, false).catch((err) => {
        pushToast('无法打开目录', String(err), 'error');
      });
    },
    [pushToast],
  );

  const handleNavigate = useCallback((page: PageId, nextSubtab?: string) => {
    setActivePage(page);
    setSubtab(nextSubtab);
  }, []);

  const activeMedia: ActiveMedia = useMemo(() => {
    if (!snapshot) return { kind: 'builtin' };
    const { prefs } = snapshot;

    if (prefs.backgroundSource === 'bing' && bingState?.currentPath) {
      return { kind: 'image', src: toMediaUrl(bingState.currentPath, bingBust || undefined) };
    }

    if (prefs.backgroundSource === 'hoyoverse' && hoyoActiveItem) {
      const poster = hoyoActiveItem.cachedImagePath
        ? toMediaUrl(hoyoActiveItem.cachedImagePath)
        : hoyoActiveItem.imageUrl || undefined;
      if (
        prefs.allowVideoBackground &&
        hoyoActiveItem.bgType === 'BACKGROUND_TYPE_VIDEO' &&
        hoyoActiveItem.cachedVideoPath
      ) {
        return {
          kind: 'video',
          src: toMediaUrl(hoyoActiveItem.cachedVideoPath),
          poster,
        };
      }
      if (poster) {
        return { kind: 'image', src: poster };
      }
    }

    if (prefs.backgroundSource === 'local_file' && prefs.customWallpaperPath) {
      const isVideo = VIDEO_EXT_RE.test(prefs.customWallpaperPath);
      if (isVideo) {
        return prefs.allowVideoBackground
          ? { kind: 'video', src: toMediaUrl(prefs.customWallpaperPath) }
          : { kind: 'builtin' };
      }
      return { kind: 'image', src: toMediaUrl(prefs.customWallpaperPath) };
    }

    if (prefs.backgroundSource === 'local_slideshow' && slideshowItems.length > 0) {
      const item = slideshowItems[slideshowIndex % slideshowItems.length];
      if (item.mediaType === 'video' && prefs.allowVideoBackground) {
        return { kind: 'video', src: toMediaUrl(item.path) };
      }
      if (item.mediaType === 'image') {
        return { kind: 'image', src: toMediaUrl(item.path) };
      }
    }

    return { kind: 'builtin' };
  }, [snapshot, bingState, bingBust, hoyoActiveItem, slideshowItems, slideshowIndex]);

  if (!snapshot) {
    return (
      <div className="app-shell" style={{ display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
        <span style={{ color: 'var(--text-tertiary)', fontSize: 12 }}>正在读取 Spindle 工作区…</span>
      </div>
    );
  }

  const curtainAttr =
    snapshot.prefs.curtainOpacity === 'soft' || snapshot.prefs.curtainOpacity === 'solid'
      ? snapshot.prefs.curtainOpacity
      : undefined;

  const hasError = snapshot.preflight.some((i) => i.status === 'error');
  const gameRunning = snapshot.gameRunningPids.length > 0;
  const statusTone: 'ok' | 'warn' | 'error' = hasError
    ? 'error'
    : gameRunning || !snapshot.prefs.injectEnabled
      ? 'warn'
      : 'ok';
  const statusText = hasError
    ? '环境待完善 · 点击左侧诊断查看详情'
    : gameRunning
      ? `YuanShen.exe 运行中 (PID ${snapshot.gameRunningPids.join(', ')})`
      : snapshot.prefs.injectEnabled
        ? `就绪 · ${snapshot.mods.length} 个模组 · 映射 ${snapshot.activeMappingVersion ?? '未就绪'}`
        : `未启用注入 · 映射 ${snapshot.activeMappingVersion ?? '无'}`;

  return (
    <div className="app-shell" data-curtain={curtainAttr}>
      <BackgroundStage
        allowVideoBackground={snapshot.prefs.allowVideoBackground}
        activeMedia={activeMedia}
        activePage={activePage}
        loopVideo={snapshot.prefs.backgroundSource !== 'local_slideshow' || slideshowItems.length <= 1}
        onVideoEnded={() => {
          if (
            snapshot.prefs.backgroundSource === 'local_slideshow' &&
            slideshowItems.length > 1 &&
            !slideshowPaused
          ) {
            setSlideshowIndex((prev) => (prev + 1) % slideshowItems.length);
          }
        }}
      />

      <NavRail
        activePage={activePage}
        expanded={snapshot.prefs.railExpanded}
        onSelectPage={(page) => handleNavigate(page)}
        onToggleExpanded={() =>
          void handleUpdatePrefs({ railExpanded: !snapshot.prefs.railExpanded })
        }
      />

      <div className="workspace">
        <TitleBar statusTone={statusTone} statusText={statusText} />
        <main className="page-host">
          {activePage === 'home' ? (
            <HomeView
              snapshot={snapshot}
              launching={launchRunning}
              bingState={bingState}
              bingLoading={bingLoading}
              hoyoCatalog={hoyoCatalog}
              hoyoLoading={hoyoLoading}
              hoyoPreparingId={hoyoPreparingId}
              slideshowItems={slideshowItems}
              slideshowIndex={slideshowIndex}
              slideshowPaused={slideshowPaused}
              onSelectBuiltin={() =>
                void handleUpdatePrefs({ backgroundSource: 'builtin', wallpaperId: 'default' })
              }
              onOpenHoyoverseTab={() => {
                if (!hoyoCatalog && !hoyoLoading) void handleLoadHoyoverse(false);
              }}
              onSwitchHoyoverseRegion={(region) => void handleSwitchHoyoverseRegion(region)}
              onRefreshHoyoverse={() => void handleLoadHoyoverse(true)}
              onSelectHoyoverseItem={(id) => void handleSelectHoyoverseItem(id)}
              onToggleBingEnabled={(enabled) => void handleToggleBingEnabled(enabled)}
              onChangeBingMode={(mode) => void handleUpdatePrefs({ bingMode: mode })}
              onFetchBingNext={(date) => void handleFetchBingNext(date)}
              onPickLocalFile={() => void handlePickLocalFile()}
              onPickSlideshowFolder={() => void handlePickSlideshowFolder()}
              onSlideshowPrev={() =>
                setSlideshowIndex((prev) =>
                  slideshowItems.length > 0
                    ? (prev - 1 + slideshowItems.length) % slideshowItems.length
                    : 0,
                )
              }
              onSlideshowNext={() =>
                setSlideshowIndex((prev) =>
                  slideshowItems.length > 0 ? (prev + 1) % slideshowItems.length : 0,
                )
              }
              onSlideshowTogglePause={() => setSlideshowPaused((v) => !v)}
              onToggleInject={() =>
                void handleUpdatePrefs({ injectEnabled: !snapshot.prefs.injectEnabled })
              }
              onRefresh={() => {
                void refreshWorkspace();
                pushToast('已刷新状态', undefined, 'info');
              }}
              onOpenLogsDir={() => {
                if (snapshot.runtimeRoot) handleOpenFolder(`${snapshot.runtimeRoot}\\logs`);
              }}
              onPickGameExe={() => void handlePickGameExe()}
              onScanGameExe={() => void handleScanGameExe()}
              gameScanning={gameScanning}
              onOpenGameDir={() => {
                if (snapshot.gameExe) void openInExplorer(snapshot.gameExe, true);
              }}
              onOpenDownload={() => setDownloadOpen(true)}
              downloadProgress={downloadProgress}
              newsFeed={newsFeed}
              newsLoading={newsLoading}
              newsError={newsError}
              onRefreshNews={() => void handleRefreshNews(true)}
              onOpenExternalUrl={handleOpenExternalUrl}
              onLaunch={(inject) => void handleLaunch(inject)}
              onNavigate={handleNavigate}
            />
          ) : activePage === 'mods' ? (
            <ModsView
              snapshot={snapshot}
              initialTab={subtab}
              onSaveModConfig={handleSaveModConfig}
              onResetModConfig={handleResetModConfig}
              onSaveLoaderConfig={handleSaveLoaderConfig}
              onOpenFolder={handleOpenFolder}
            />
          ) : activePage === 'diagnostics' ? (
            <DiagnosticsView
              snapshot={snapshot}
              initialTab={subtab}
              logFiles={logFiles}
              onRefresh={() => {
                void refreshWorkspace();
                pushToast('已重新检测', undefined, 'info');
              }}
              onVerifyMap={verifyMapHash}
              onLoadLogFile={readLogFile}
              onOpenFolder={handleOpenFolder}
              onToast={pushToast}
            />
          ) : (
            <SettingsView
              snapshot={snapshot}
              cacheStats={cacheStats}
              onUpdatePrefs={handleUpdatePrefs}
              onSaveLoaderConfig={handleSaveLoaderConfig}
              onPickRuntimeDir={() => void handlePickRuntimeDir()}
              onPickGameExe={() => void handlePickGameExe()}
              onScanGameExe={() => void handleScanGameExe()}
              gameScanning={gameScanning}
              scanResult={scanResult}
              onPickLocalFile={() => void handlePickLocalFile()}
              onPickSlideshowFolder={() => void handlePickSlideshowFolder()}
              onClearBgCache={handleClearBgCache}
              onOpenFolder={handleOpenFolder}
            />
          )}
        </main>
      </div>

      <LaunchDialog
        open={launchOpen}
        running={launchRunning}
        progress={launchProgress}
        finished={launchFinished}
        onClose={() => setLaunchOpen(false)}
        onRetry={() => void handleLaunch(lastInjectOverrideRef.current)}
        onOpenLogs={() => {
          setLaunchOpen(false);
          handleNavigate('diagnostics', 'logs');
        }}
      />

      <DownloadDialog
        open={downloadOpen}
        prefs={snapshot.prefs}
        defaultGameDir={
          snapshot.gameExe
            ? snapshot.gameExe.replace(/[\\/][^\\/]+$/, '')
            : null
        }
        buildInfo={buildInfo}
        buildLoading={buildLoading}
        buildError={buildError}
        progress={downloadProgress}
        onClose={() => setDownloadOpen(false)}
        onFetchBuild={(dir) => void handleFetchBuild(dir)}
        onPickDir={() => pickDirectoryDialog('选择原神安装目录')}
        onOpenDir={handleOpenFolder}
        onSavePrefs={(patch) => void handleUpdatePrefs(patch)}
        onStartDownload={(dir, mode, lang, conc) =>
          void handleStartDownload(dir, mode, lang, conc)
        }
        onCancelDownload={() => void handleCancelDownload()}
      />

      <ToastStack toasts={toasts} />
    </div>
  );
}
