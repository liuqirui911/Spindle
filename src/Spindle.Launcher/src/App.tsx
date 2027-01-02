import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  agentGetConfig,
  cancelGameDownload,
  cancelRuntimeDownload,
  clearBgCache,
  downloadRuntime,
  fetchBingNext,
  fetchHoyoverseBackgrounds,
  fetchMiyousheNews,
  fetchSophonBuild,
  gachaCancelSync,
  gachaDeleteProfile,
  gachaExportUigf,
  gachaGetState,
  gachaImportUigf,
  gachaSwitchProfile,
  gachaSync,
  getBgCacheStats,
  getBingState,
  getDownloadProgress,
  isTauriEnv,
  launchGame,
  listLogFiles,
  loadWorkspace,
  modMarketFetch,
  modMarketInstall,
  modMarketUninstall,
  mysApplyGameLogin,
  mysBindGameLogin,
  mysConfirmGameQrUrl,
  mysDailySignIn,
  mysGetState,
  mysRemoveAccount,
  mysScanScreenGameQr,
  mysStartAutoGameQrLogin,
  mysSwitchAccount,
  mysUnbindGameLogin,
  onAgentEvent,
  onAppUpdateProgress,
  onDownloadProgress,
  onGachaProgress,
  onGameExited,
  onLaunchFinished,
  onLaunchProgress,
  onModMarketProgress,
  onMysAutoLogin,
  onRuntimeDownloadProgress,
  openExternalUrl,
  openInExplorer,
  pickDirectoryDialog,
  pickGachaExportPathDialog,
  pickGachaImportPathDialog,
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
  updaterApplyLauncher,
  updaterCancel,
  updaterCheck,
  verifyMapHash,
} from './api';
import { AgentSettingsDialog } from './components/AgentSettingsDialog';
import { BackgroundStage, type ActiveMedia } from './components/BackgroundStage';
import { DownloadDialog } from './components/DownloadDialog';
import { LaunchDialog } from './components/LaunchDialog';
import { MysQrLoginDialog } from './components/MysQrLoginDialog';
import { NavRail } from './components/NavRail';
import { TitleBar } from './components/TitleBar';
import { ToastStack } from './components/ToastStack';
import { normalizeLanguageSetting, useI18n } from './i18n';
import type {
  AgentConfigView,
  AppUpdateProgressEvent,
  BackgroundCacheStats,
  BingBackgroundState,
  DownloadMode,
  DownloadProgressEvent,
  GachaSyncProgressEvent,
  GachaWorkspaceState,
  GameScanResult,
  HoyoverseBackgroundItem,
  HoyoverseCatalog,
  LaunchFinishedEvent,
  LaunchProgressEvent,
  LauncherPrefs,
  LocalMediaItem,
  LogFileEntry,
  MiyousheNewsFeed,
  ModMarketCatalog,
  ModMarketProgressEvent,
  MysAutoLoginEvent,
  MysWorkspaceState,
  PageId,
  RuntimeDownloadProgressEvent,
  SophonBuildInfo,
  ToastMessage,
  UpdateCheckResult,
  WorkspaceSnapshot,
} from './types';
import { AgentView } from './views/AgentView';
import { DiagnosticsView } from './views/DiagnosticsView';
import { GachaView } from './views/GachaView';
import { HomeView } from './views/HomeView';
import { MiyousheView } from './views/MiyousheView';
import { ModsView } from './views/ModsView';
import { ServerView } from './views/ServerView';
import { SettingsView } from './views/SettingsView';

const VIDEO_EXT_RE = /\.(mp4|webm|mov)$/i;

export function App() {
  const { t, setSetting: setLangSetting } = useI18n();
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

  const [mysState, setMysState] = useState<MysWorkspaceState | null>(null);
  const [mysLoading, setMysLoading] = useState(false);
  const [mysSignInBusy, setMysSignInBusy] = useState(false);
  const [mysGameQrBusy, setMysGameQrBusy] = useState(false);
  const [mysGameBindBusy, setMysGameBindBusy] = useState(false);
  const [mysAutoLoginStatus, setMysAutoLoginStatus] = useState<MysAutoLoginEvent | null>(null);
  const [mysQrOpen, setMysQrOpen] = useState(false);
  const [mysQrTitle, setMysQrTitle] = useState('扫码添加米游社账号');

  const [gachaState, setGachaState] = useState<GachaWorkspaceState | null>(null);
  const [gachaSyncing, setGachaSyncing] = useState(false);
  const [gachaSyncProgress, setGachaSyncProgress] = useState<GachaSyncProgressEvent | null>(null);

  const [agentConfig, setAgentConfig] = useState<AgentConfigView | null>(null);
  const [agentSettingsOpen, setAgentSettingsOpen] = useState(false);
  const [agentSettingsTab, setAgentSettingsTab] = useState<'providers' | 'automations' | 'knowledge'>('providers');

  const [modMarketCatalog, setModMarketCatalog] = useState<ModMarketCatalog | null>(null);
  const [modMarketLoading, setModMarketLoading] = useState(false);
  const [modMarketError, setModMarketError] = useState<string | null>(null);

  const [updateInfo, setUpdateInfo] = useState<UpdateCheckResult | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updatingLauncher, setUpdatingLauncher] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<AppUpdateProgressEvent | null>(null);
  const autoUpdateCheckedRef = useRef(false);
  const [modMarketBusyId, setModMarketBusyId] = useState<string | null>(null);
  const [modMarketProgress, setModMarketProgress] = useState<ModMarketProgressEvent | null>(null);

  const [runtimeDownloading, setRuntimeDownloading] = useState(false);
  const [runtimeProgress, setRuntimeProgress] = useState<RuntimeDownloadProgressEvent | null>(null);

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
      if (data.prefs.language) {
        setLangSetting(normalizeLanguageSetting(data.prefs.language));
      }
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

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void onRuntimeDownloadProgress((event) => {
      setRuntimeProgress(event);
      if (event.phase === 'done' || event.phase === 'error' || event.phase === 'cancelled') {
        setRuntimeDownloading(false);
      }
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void onAppUpdateProgress((event) => {
      setUpdateProgress(event);
      if (!event.active && (event.phase === 'done' || event.phase === 'error' || event.phase === 'cancelled')) {
        setUpdatingLauncher(false);
      }
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const handleCheckUpdates = useCallback(
    async (silent = false) => {
      if (checkingUpdate) return;
      setCheckingUpdate(true);
      try {
        const res = await updaterCheck();
        setUpdateInfo(res);
        if (res.launcherUpdateAvailable && res.launcherLatestVersion) {
          pushToast(
            t('settings.updateAvailable', { version: res.launcherLatestVersion }),
            '前往「设置 → 关于」可一键下载并更新',
            'info',
          );
        } else if (res.runtimeUpdateAvailable && res.runtimeLatestTag) {
          pushToast(
            t('settings.updateRuntimeNew', { tag: res.runtimeLatestTag }),
            '前往「设置 → 路径与运行期」可一键更新',
            'info',
          );
        } else if (!silent) {
          pushToast(t('settings.updateUpToDate'), `v${res.currentVersion}`, 'ok');
        }
      } catch (err) {
        if (!silent) {
          pushToast('检查更新失败', String(err), 'error');
        }
      } finally {
        setCheckingUpdate(false);
      }
    },
    [checkingUpdate, pushToast, t],
  );

  useEffect(() => {
    if (!snapshot || autoUpdateCheckedRef.current || !isTauriEnv()) return;
    if (snapshot.prefs.autoCheckUpdates === false) {
      autoUpdateCheckedRef.current = true;
      return;
    }
    autoUpdateCheckedRef.current = true;
    const timer = window.setTimeout(() => {
      void handleCheckUpdates(true);
    }, 2500);
    return () => window.clearTimeout(timer);
  }, [snapshot, handleCheckUpdates]);

  const handleApplyLauncherUpdate = useCallback(async () => {
    if (updatingLauncher) return;
    setUpdatingLauncher(true);
    setUpdateProgress({
      active: true,
      phase: 'resolving',
      downloadedBytes: 0,
      totalBytes: 0,
      percent: 0,
      message: '正在准备下载更新…',
    });
    try {
      const msg = await updaterApplyLauncher({
        downloadUrl: updateInfo?.launcherDownloadUrl ?? null,
        assetName: updateInfo?.launcherAssetName ?? null,
        expectedSha256: updateInfo?.launcherSha256 ?? null,
        releaseTag: updateInfo?.launcherLatestTag ?? null,
      });
      pushToast('启动器更新', msg, 'info');
    } catch (err) {
      setUpdatingLauncher(false);
      pushToast('更新失败', String(err), 'error');
    }
  }, [updatingLauncher, updateInfo, pushToast]);

  const handleCancelLauncherUpdate = useCallback(() => {
    void updaterCancel();
    setUpdatingLauncher(false);
  }, []);

  const handleDownloadRuntime = useCallback(
    async (customUrl?: string | null) => {
      if (runtimeDownloading) return;
      setRuntimeDownloading(true);
      setRuntimeProgress({
        phase: 'resolving',
        message: '正在查询最新 Runtime 发布信息…',
        bytesDownloaded: 0,
        bytesTotal: 0,
        percent: 0,
        timestampMs: Date.now(),
      });
      try {
        const res = await downloadRuntime(customUrl);
        setSnapshot(res.workspace);
        const preservedNote =
          res.preservedExtraMods.length > 0
            ? ` · 已保留额外模组：${res.preservedExtraMods.join(', ')}`
            : '';
        pushToast(
          'Runtime 已安装',
          `${res.meta.releaseTag} → ${res.runtimeDir}${preservedNote}`,
          'ok',
        );
      } catch (err) {
        pushToast('Runtime 下载失败', String(err), 'error');
      } finally {
        setRuntimeDownloading(false);
      }
    },
    [runtimeDownloading, pushToast],
  );

  const handleCancelRuntimeDownload = useCallback(() => {
    void cancelRuntimeDownload();
  }, []);

  const handleRefreshModMarket = useCallback(async (forceRefresh: boolean) => {
    setModMarketLoading(true);
    setModMarketError(null);
    try {
      const cat = await modMarketFetch(forceRefresh);
      setModMarketCatalog(cat);
    } catch (err) {
      setModMarketError(String(err));
    } finally {
      setModMarketLoading(false);
    }
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void onModMarketProgress((event) => {
      setModMarketProgress(event);
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const handleInstallMarketMod = useCallback(
    async (modId: string) => {
      setModMarketBusyId(modId);
      setModMarketProgress(null);
      try {
        const res = await modMarketInstall(modId);
        setSnapshot(res.workspace);
        pushToast(
          '模组已安装',
          `${res.dirName} v${res.version} · ${res.installedFiles} 个文件`,
          'ok',
        );
        await handleRefreshModMarket(false);
      } catch (err) {
        pushToast('模组安装失败', String(err), 'error');
      } finally {
        setModMarketBusyId(null);
      }
    },
    [pushToast, handleRefreshModMarket],
  );

  const handleUninstallMod = useCallback(
    async (modId: string) => {
      setModMarketBusyId(modId);
      try {
        const next = await modMarketUninstall(modId);
        setSnapshot(next);
        pushToast('已卸载模组', modId, 'info');
        if (modMarketCatalog) {
          await handleRefreshModMarket(false);
        }
      } catch (err) {
        pushToast('卸载模组失败', String(err), 'error');
      } finally {
        setModMarketBusyId(null);
      }
    },
    [pushToast, modMarketCatalog, handleRefreshModMarket],
  );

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

  const handleRefreshMysState = useCallback(
    async (refreshActive: boolean) => {
      setMysLoading(true);
      try {
        const next = await mysGetState(refreshActive);
        setMysState(next);
      } catch (err) {
        pushToast('米游社状态获取失败', String(err), 'error');
      } finally {
        setMysLoading(false);
      }
    },
    [pushToast],
  );

  useEffect(() => {
    void mysGetState(false)
      .then((res) => setMysState(res))
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (activePage === 'gacha' && !gachaState) {
      void gachaGetState()
        .then((res) => setGachaState(res))
        .catch((err) => pushToast('读取祈愿记录失败', String(err), 'error'));
    }
  }, [activePage, gachaState, pushToast]);

  useEffect(() => {
    void agentGetConfig()
      .then((cfg) => setAgentConfig(cfg))
      .catch(() => {});
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void onAgentEvent((event) => {
      const tone =
        event.tone === 'ok' || event.tone === 'warn' || event.tone === 'error'
          ? event.tone
          : 'info';
      pushToast(event.title, event.message, tone);
      if (event.ruleId === 'post_game_exit_gacha_sync') {
        void gachaGetState().then((res) => setGachaState(res)).catch(() => {});
      } else if (event.ruleId === 'daily_mys_signin') {
        void handleRefreshMysState(false);
      }
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [pushToast, handleRefreshMysState]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void onGachaProgress((event) => {
      setGachaSyncProgress(event);
      if (!event.active) {
        setGachaSyncing(false);
      }
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const handleGachaSync = useCallback(
    async (source: 'miyoushe' | 'cache' | 'url', rawUrl?: string, fullRefresh?: boolean) => {
      setGachaSyncing(true);
      setGachaSyncProgress({
        active: true,
        phase: source === 'cache' ? 'cache' : 'auth',
        poolType: '',
        poolName: '',
        page: 0,
        fetchedInPool: 0,
        totalFetched: 0,
        message: '正在准备同步祈愿记录…',
      });
      try {
        const res = await gachaSync({
          source,
          accountId: source === 'miyoushe' ? mysState?.activeAccountId ?? null : null,
          rawUrl: rawUrl ?? null,
          fullRefresh: Boolean(fullRefresh),
        });
        setGachaState(res.workspace);
        pushToast(
          res.cancelled ? '已取消同步' : '祈愿记录已同步',
          `UID ${res.uid || '—'} · 新增 ${res.addedCount} 条（共 ${res.totalCount} 条）`,
          res.cancelled ? 'info' : 'ok',
        );
      } catch (err) {
        pushToast('祈愿记录同步失败', String(err), 'error');
      } finally {
        setGachaSyncing(false);
      }
    },
    [mysState?.activeAccountId, pushToast],
  );

  const handleGachaCancelSync = useCallback(() => {
    void gachaCancelSync();
  }, []);

  const handleGachaSwitchProfile = useCallback(
    async (uid: string) => {
      try {
        const next = await gachaSwitchProfile(uid);
        setGachaState(next);
      } catch (err) {
        pushToast('切换 UID 档案失败', String(err), 'error');
      }
    },
    [pushToast],
  );

  const handleGachaDeleteProfile = useCallback(
    async (uid: string) => {
      try {
        const next = await gachaDeleteProfile(uid);
        setGachaState(next);
        pushToast('已删除祈愿档案', `UID ${uid}`, 'info');
      } catch (err) {
        pushToast('删除档案失败', String(err), 'error');
      }
    },
    [pushToast],
  );

  const handleGachaImportUigf = useCallback(async () => {
    const path = await pickGachaImportPathDialog();
    if (!path) return;
    try {
      const res = await gachaImportUigf(path);
      setGachaState(res.workspace);
      pushToast(
        'UIGF 导入成功',
        `UID ${res.importedUids.join(', ')} · 新增 ${res.addedCount} 条（共 ${res.totalCount} 条）`,
        'ok',
      );
    } catch (err) {
      pushToast('UIGF 导入失败', String(err), 'error');
    }
  }, [pushToast]);

  const handleGachaExportUigf = useCallback(async () => {
    const uid = gachaState?.activeUid;
    if (!uid) return;
    const path = await pickGachaExportPathDialog(`genshin-gacha-${uid}.json`);
    if (!path) return;
    try {
      const msg = await gachaExportUigf(uid, path);
      pushToast('UIGF 导出成功', msg, 'ok');
    } catch (err) {
      pushToast('UIGF 导出失败', String(err), 'error');
    }
  }, [gachaState?.activeUid, pushToast]);

  useEffect(() => {
    if (
      activePage === 'miyoushe' &&
      mysState?.activeAccountId &&
      mysState.activeDetail?.refreshedAtMs == null &&
      !mysLoading
    ) {
      void handleRefreshMysState(true);
    }
  }, [activePage, mysState?.activeAccountId, mysState?.activeDetail?.refreshedAtMs, mysLoading, handleRefreshMysState]);

  const handleOpenAddMysAccount = useCallback(() => {
    setMysQrTitle('扫码添加米游社账号');
    setMysQrOpen(true);
  }, []);

  const handleOpenRescanMysAccount = useCallback(() => {
    setMysQrTitle('重新扫码更新账号');
    setMysQrOpen(true);
  }, []);

  const handleSwitchMysAccount = useCallback(
    async (accountId: string) => {
      setMysLoading(true);
      try {
        const next = await mysSwitchAccount(accountId, true);
        setMysState(next);
      } catch (err) {
        pushToast('切换账号失败', String(err), 'error');
      } finally {
        setMysLoading(false);
      }
    },
    [pushToast],
  );

  const handleRemoveMysAccount = useCallback(
    async (accountId: string) => {
      try {
        const next = await mysRemoveAccount(accountId);
        setMysState(next);
        pushToast('已移除米游社账号', undefined, 'info');
      } catch (err) {
        pushToast('移除账号失败', String(err), 'error');
      }
    },
    [pushToast],
  );

  const handleMysDailySignIn = useCallback(
    async (accountId: string) => {
      setMysSignInBusy(true);
      try {
        const msg = await mysDailySignIn(accountId);
        pushToast('米游社签到', msg, 'ok');
        await handleRefreshMysState(true);
      } catch (err) {
        pushToast('米游社签到失败', String(err), 'error');
      } finally {
        setMysSignInBusy(false);
      }
    },
    [pushToast, handleRefreshMysState],
  );

  const handleMysScanScreenQr = useCallback(
    async (accountId: string) => {
      setMysGameQrBusy(true);
      pushToast('正在监听屏幕二维码', '请切到原神扫码登录界面（最长 12 秒）', 'info');
      try {
        const msg = await mysScanScreenGameQr(accountId, 12);
        pushToast('游戏扫码登录已确认', msg, 'ok');
      } catch (err) {
        pushToast('游戏扫码登录失败', String(err), 'error');
      } finally {
        setMysGameQrBusy(false);
      }
    },
    [pushToast],
  );

  const handleMysConfirmQrUrl = useCallback(
    async (accountId: string, qrUrl: string): Promise<boolean> => {
      setMysGameQrBusy(true);
      try {
        const msg = await mysConfirmGameQrUrl(accountId, qrUrl);
        pushToast('游戏扫码登录已确认', msg, 'ok');
        return true;
      } catch (err) {
        pushToast('二维码确认失败', String(err), 'error');
        return false;
      } finally {
        setMysGameQrBusy(false);
      }
    },
    [pushToast],
  );

  const handleMysBindGameLogin = useCallback(
    async (accountId: string) => {
      setMysGameBindBusy(true);
      try {
        const next = await mysBindGameLogin(accountId);
        setMysState(next);
        pushToast('已绑定当前游戏登录态', '以后切换/启动此号时会自动写入快照', 'ok');
      } catch (err) {
        pushToast('绑定失败', String(err), 'error');
      } finally {
        setMysGameBindBusy(false);
      }
    },
    [pushToast],
  );

  const handleMysUnbindGameLogin = useCallback(
    async (accountId: string) => {
      setMysGameBindBusy(true);
      try {
        const next = await mysUnbindGameLogin(accountId);
        setMysState(next);
        pushToast('已解绑游戏登录态快照', undefined, 'info');
      } catch (err) {
        pushToast('解绑失败', String(err), 'error');
      } finally {
        setMysGameBindBusy(false);
      }
    },
    [pushToast],
  );

  const handleMysApplyGameLogin = useCallback(
    async (accountId: string) => {
      setMysGameBindBusy(true);
      try {
        const next = await mysApplyGameLogin(accountId);
        setMysState(next);
        pushToast('已切换游戏登录态', '启动原神将直接登录该账号', 'ok');
      } catch (err) {
        pushToast('切换登录态失败', String(err), 'error');
      } finally {
        setMysGameBindBusy(false);
      }
    },
    [pushToast],
  );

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
    async (toggle: string, scale: number, hideUid: boolean, language?: string) => {
      try {
        const next = await saveLoaderConfig(toggle, scale, hideUid, language);
        setSnapshot(next);
        if (language !== undefined) {
          setLangSetting(normalizeLanguageSetting(language));
        }
      } catch (err) {
        pushToast(t('common.error'), String(err), 'error');
      }
    },
    [pushToast, setLangSetting, t],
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

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void onMysAutoLogin((event) => {
      setMysAutoLoginStatus(event);
      if (event.phase === 'qr_confirmed') {
        pushToast('游戏扫码登录已确认', event.message, 'ok');
      } else if (event.phase === 'bound') {
        pushToast('已自动绑定游戏登录态', event.message, 'ok');
        void handleRefreshMysState(false);
      } else if (event.phase === 'timeout' || event.phase === 'error') {
        pushToast('自动扫码登录提示', event.message, 'warn');
      }
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });
    return () => {
      disposed = true;
      if (unlisten) unlisten();
    };
  }, [pushToast, handleRefreshMysState]);

  const handleLaunchWithAccount = useCallback(
    async (accountId: string) => {
      const item = mysState?.accounts.find((a) => a.id === accountId);
      if (item && !item.isActive) {
        try {
          const next = await mysSwitchAccount(accountId, false);
          setMysState(next);
        } catch (err) {
          pushToast('切换账号失败', String(err), 'error');
          return;
        }
      }
      if (item?.hasGameLogin) {
        if (!item.gameLoginMatchesCurrent) {
          try {
            const next = await mysApplyGameLogin(accountId);
            setMysState(next);
          } catch (err) {
            pushToast('切换游戏登录态失败', String(err), 'error');
            return;
          }
        }
        await handleLaunch(snapshot?.prefs.injectEnabled);
        return;
      }
      await handleLaunch(snapshot?.prefs.injectEnabled);
      try {
        await mysStartAutoGameQrLogin(accountId, 90);
        pushToast(
          '该账号尚未绑定游戏快照',
          '已启动自动扫码监听（最长 90s）：进游戏后切到二维码界面即可自动登录并绑定',
          'info',
        );
      } catch (err) {
        pushToast('启动自动扫码监听失败', String(err), 'warn');
      }
    },
    [mysState?.accounts, handleLaunch, snapshot?.prefs.injectEnabled, pushToast],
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
    ? t('status.missingRuntime')
    : gameRunning
      ? t('status.running', { pid: snapshot.gameRunningPids.join(', ') })
      : snapshot.prefs.injectEnabled
        ? snapshot.activeMappingVersion
          ? t('status.ready', {
              mods: snapshot.mods.length,
              version: snapshot.activeMappingVersion,
            })
          : t('status.readyNoMap', { mods: snapshot.mods.length })
        : t('status.noInject', { version: snapshot.activeMappingVersion ?? t('common.none') });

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
        <TitleBar
          statusTone={statusTone}
          statusText={statusText}
          currentVersion={updateInfo?.currentVersion ?? '0.1.1'}
          availableUpdateVersion={
            updateInfo?.launcherUpdateAvailable ? updateInfo.launcherLatestVersion : null
          }
          onOpenUpdate={() => handleNavigate('settings', 'about')}
        />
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
                const targetLogs = snapshot.logsDir ?? (snapshot.runtimeRoot ? `${snapshot.runtimeRoot}\\logs` : null);
                if (targetLogs) handleOpenFolder(targetLogs);
              }}
              onPickGameExe={() => void handlePickGameExe()}
              onScanGameExe={() => void handleScanGameExe()}
              gameScanning={gameScanning}
              onOpenGameDir={() => {
                if (snapshot.gameExe) void openInExplorer(snapshot.gameExe, true);
              }}
              onOpenDownload={() => setDownloadOpen(true)}
              onDownloadRuntime={() => void handleDownloadRuntime()}
              runtimeDownloading={runtimeDownloading}
              downloadProgress={downloadProgress}
              newsFeed={newsFeed}
              newsLoading={newsLoading}
              newsError={newsError}
              onRefreshNews={() => void handleRefreshNews(true)}
              onOpenExternalUrl={handleOpenExternalUrl}
              onLaunch={(inject) => void handleLaunch(inject)}
              onNavigate={handleNavigate}
            />
          ) : activePage === 'server' ? (
            <ServerView
              snapshot={snapshot}
              onRefreshWorkspace={() => void refreshWorkspace()}
              onOpenFolder={handleOpenFolder}
              onToast={pushToast}
            />
          ) : activePage === 'mods' ? (
            <ModsView
              snapshot={snapshot}
              initialTab={subtab}
              marketCatalog={modMarketCatalog}
              marketLoading={modMarketLoading}
              marketError={modMarketError}
              marketBusyId={modMarketBusyId}
              marketProgress={modMarketProgress}
              onSaveModConfig={handleSaveModConfig}
              onResetModConfig={handleResetModConfig}
              onSaveLoaderConfig={handleSaveLoaderConfig}
              onOpenFolder={handleOpenFolder}
              onRefreshMarket={(force) => void handleRefreshModMarket(force)}
              onInstallMarketMod={handleInstallMarketMod}
              onUninstallMod={handleUninstallMod}
              onOpenExternalUrl={handleOpenExternalUrl}
            />
          ) : activePage === 'miyoushe' ? (
            <MiyousheView
              state={mysState}
              loading={mysLoading}
              signInBusy={mysSignInBusy}
              gameQrBusy={mysGameQrBusy}
              gameBindBusy={mysGameBindBusy}
              gameRunning={snapshot.gameRunningPids.length > 0}
              serverScheme={snapshot.serverState?.current ?? null}
              autoLoginStatus={mysAutoLoginStatus}
              onDismissAutoLoginStatus={() => setMysAutoLoginStatus(null)}
              onOpenServer={() => handleNavigate('server')}
              onAddAccount={handleOpenAddMysAccount}
              onRescanAccount={handleOpenRescanMysAccount}
              onSwitchAccount={(id) => void handleSwitchMysAccount(id)}
              onRemoveAccount={(id) => void handleRemoveMysAccount(id)}
              onRefreshActive={() => void handleRefreshMysState(true)}
              onDailySignIn={(id) => void handleMysDailySignIn(id)}
              onScanScreenQr={(id) => void handleMysScanScreenQr(id)}
              onConfirmQrUrl={handleMysConfirmQrUrl}
              onBindGameLogin={(id) => void handleMysBindGameLogin(id)}
              onUnbindGameLogin={(id) => void handleMysUnbindGameLogin(id)}
              onApplyGameLogin={(id) => void handleMysApplyGameLogin(id)}
              onLaunchWithAccount={(id) => void handleLaunchWithAccount(id)}
            />
          ) : activePage === 'gacha' ? (
            <GachaView
              state={gachaState}
              hasMysAccount={(mysState?.accounts.length ?? 0) > 0}
              syncing={gachaSyncing}
              syncProgress={gachaSyncProgress}
              onSync={(source, rawUrl, full) => void handleGachaSync(source, rawUrl, full)}
              onCancelSync={handleGachaCancelSync}
              onSwitchProfile={(uid) => void handleGachaSwitchProfile(uid)}
              onDeleteProfile={(uid) => void handleGachaDeleteProfile(uid)}
              onImportUigf={() => void handleGachaImportUigf()}
              onExportUigf={() => void handleGachaExportUigf()}
            />
          ) : activePage === 'agent' ? (
            <AgentView
              config={agentConfig}
              onOpenSettings={(tab) => {
                setAgentSettingsTab(tab ?? 'providers');
                setAgentSettingsOpen(true);
              }}
              onOpenExternalUrl={handleOpenExternalUrl}
              onToast={pushToast}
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
              onDownloadRuntime={() => void handleDownloadRuntime()}
              runtimeDownloading={runtimeDownloading}
              onVerifyMap={verifyMapHash}
              onLoadLogFile={readLogFile}
              onOpenFolder={handleOpenFolder}
              onToast={pushToast}
            />
          ) : (
            <SettingsView
              snapshot={snapshot}
              initialCategory={subtab}
              cacheStats={cacheStats}
              onUpdatePrefs={handleUpdatePrefs}
              onSaveLoaderConfig={handleSaveLoaderConfig}
              onDownloadRuntime={handleDownloadRuntime}
              onCancelRuntimeDownload={handleCancelRuntimeDownload}
              runtimeDownloading={runtimeDownloading}
              runtimeProgress={runtimeProgress}
              updateInfo={updateInfo}
              checkingUpdate={checkingUpdate}
              updatingLauncher={updatingLauncher}
              updateProgress={updateProgress}
              onCheckUpdates={handleCheckUpdates}
              onApplyLauncherUpdate={handleApplyLauncherUpdate}
              onCancelLauncherUpdate={handleCancelLauncherUpdate}
              onOpenExternalUrl={handleOpenExternalUrl}
              onPickGameExe={() => void handlePickGameExe()}
              onScanGameExe={() => void handleScanGameExe()}
              gameScanning={gameScanning}
              scanResult={scanResult}
              onPickLocalFile={() => void handlePickLocalFile()}
              onPickSlideshowFolder={() => void handlePickSlideshowFolder()}
              onClearBgCache={handleClearBgCache}
              onOpenFolder={handleOpenFolder}
              onOpenServer={() => handleNavigate('server')}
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

      <MysQrLoginDialog
        open={mysQrOpen}
        title={mysQrTitle}
        onClose={() => setMysQrOpen(false)}
        onConfirmed={(workspace, addedId) => {
          setMysState(workspace);
          setMysQrOpen(false);
          const added = workspace.accounts.find((a) => a.id === addedId);
          pushToast(
            '米游社账号已保存',
            added ? `${added.displayLabel} (${added.uidMasked})` : undefined,
            'ok',
          );
        }}
      />

      <AgentSettingsDialog
        open={agentSettingsOpen}
        initialTab={agentSettingsTab}
        config={agentConfig}
        onClose={() => setAgentSettingsOpen(false)}
        onConfigSaved={(next) => setAgentConfig(next)}
        onToast={pushToast}
      />

      <ToastStack toasts={toasts} />
    </div>
  );
}
