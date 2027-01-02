import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import type {
  AgentAutomationLogEntry,
  AgentAutomationNotification,
  AgentAutomationRule,
  AgentConfigSaveInput,
  AgentConfigView,
  AgentProviderSaveInput,
  AgentProviderTestResult,
  AgentReasoningEffort,
  AgentSession,
  AgentSessionSummary,
  AgentStoredMessage,
  AgentStreamEvent,
  AppUpdateProgressEvent,
  BackgroundCacheStats,
  BingBackgroundState,
  DownloadProgressEvent,
  DownloadRequest,
  GachaImportResult,
  GachaRecordsPage,
  GachaSyncProgressEvent,
  GachaSyncResult,
  GachaWorkspaceState,
  GameScanResult,
  HoyoverseBackgroundItem,
  HoyoverseCatalog,
  LaunchFinishedEvent,
  LaunchProgressEvent,
  LauncherPrefs,
  LocalMediaItem,
  LogFileEntry,
  MapVerifyResult,
  MiyousheNewsFeed,
  ModMarketCatalog,
  ModMarketInstallResult,
  ModMarketProgressEvent,
  MysAutoLoginEvent,
  MysQrPollResponse,
  MysQrStartResponse,
  MysWorkspaceState,
  RuntimeDownloadProgressEvent,
  RuntimeInstallResult,
  ServerProgressEvent,
  ServerState,
  SophonBuildInfo,
  SwitchPreview,
  SwitchResult,
  UpdateCheckResult,
  WorkspaceSnapshot,
} from './types';

export function isTauriEnv(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export function toMediaUrl(localPath: string, bust?: number): string {
  if (!isTauriEnv()) return '';
  const url = convertFileSrc(localPath, 'spindle-media');
  return bust ? `${url}?v=${bust}` : url;
}

const PREVIEW_SNAPSHOT: WorkspaceSnapshot = {
  runtimeRoot: 'D:\\Spindle\\dist',
  runtimeRootSource: '预览模式',
  managedRuntimeDir: 'D:\\Spindle\\runtime',
  appConfigDir: 'C:\\Users\\demo\\AppData\\Roaming\\SpindleLauncher',
  logsDir: 'C:\\Users\\demo\\AppData\\Roaming\\SpindleLauncher\\logs',
  runtimeMeta: null,
  gameExe: 'D:\\Program Files\\miHoYo Launcher\\games\\Genshin Impact Game\\YuanShen.exe',
  gameExeSource: '预览模式',
  gameRunningPids: [],
  activeMappingVersion: '7.3.0',
  mappings: [
    {
      version: '7.3.0',
      module: 'YuanShen.exe',
      coreJsonPath: 'D:\\Spindle\\dist\\mappings\\genshin\\7.3.0\\core.json',
      coreExists: true,
      targetCount: 131,
      prologueCount: 92,
      mapPath: 'D:\\Spindle\\dist\\mappings\\genshin\\7.3.0\\spindle.map',
      mapExists: true,
      mapSizeBytes: 85_717_464,
      sidecarExists: true,
      sidecarHash: '5b4700b79d1aa40c31480cde5fdaeafd8168d80f4e09cdf3710335babea19a6c',
    },
  ],
  mods: [
    {
      dirName: 'fps_unlock',
      id: 'spindle.sample.fps_unlock',
      version: '0.1.0',
      entry: 'fps_unlock.dll',
      modDir: 'D:\\Spindle\\dist\\mods\\fps_unlock',
      dllPath: 'D:\\Spindle\\dist\\mods\\fps_unlock\\fps_unlock.dll',
      dllExists: true,
      dllSizeBytes: 210_432,
      dependencies: { spindle: '>=0.1.0', genshin: '7.3.*' },
      uiSchema: {
        schemaVersion: 1,
        order: 10,
        title: '帧率 · 视野 · 大招',
        description: '调整目标帧率、视野角度（FOV）与大招动画镜头，写入 fps_unlock.txt 并热重载。',
        configFile: 'fps_unlock.txt',
        fields: [
          { key: 'target', label: '目标帧率', type: 'int', min: 30, max: 360, step: 1, default: 120, unit: 'FPS', hint: '游戏帧率上限 · 30–360 FPS' },
          { key: 'fov', label: '视野角度', type: 'float', min: 20, max: 120, step: 1, default: 45, unit: '°', hint: '垂直视野角度（FOV）· 20–120° · 默认 45°' },
          { key: 'fov_limit_check', label: '广角特殊视角修复', type: 'bool', default: true, hint: '瞄准/特殊镜头 FOV ≤ 30° 时不套用自定义 FOV' },
          { key: 'disable_burst_anim', label: '取消大招动画', type: 'bool', default: false, hint: '跳过五星角色霸屏动画的 EventCamera 特写镜头' },
        ],
      },
      configPath: 'D:\\Spindle\\dist\\config\\mods\\spindle.sample.fps_unlock\\fps_unlock.txt',
      configExists: true,
      configValues: { target: '120', fov: '45', fov_limit_check: '1', disable_burst_anim: '0' },
    },
    {
      dirName: 'unlock',
      id: 'spindle.unlock',
      version: '0.1.0',
      entry: 'unlock.dll',
      modDir: 'D:\\Spindle\\dist\\mods\\unlock',
      dllPath: 'D:\\Spindle\\dist\\mods\\unlock\\unlock.dll',
      dllExists: true,
      dllSizeBytes: 408_576,
      dependencies: { spindle: '>=0.1.0', genshin: '7.3.*' },
      uiSchema: {
        schemaVersion: 1,
        order: 15,
        title: '解锁 · 扩展',
        description: '画面、镜头、HUD、自动化与树脂选项；预览态显示示例字段。',
        configFile: 'unlock.txt',
        scroll: true,
        fields: [
          { key: 'PreventDetectionPopup', label: '解帧防弹窗', type: 'bool', default: true, hint: '将帧率查询钳到 60/45/30 档；默认开启' },
          { key: 'LowRenderScale', label: '低渲染精度', type: 'bool', default: false, hint: '覆盖游戏内部渲染缩放目标' },
          { key: 'RenderScaleValue', label: '渲染精度', type: 'float', min: 0.01, max: 3, step: 0.01, default: 1, unit: '×', hint: '0.01–3.00 · 开启低渲染精度后生效' },
          { key: 'EnableCameraDistance', label: '镜头距离上限', type: 'bool', default: false, hint: '放宽第三人称镜头的最大距离' },
          { key: 'CameraMaxDistance', label: '最大镜头距离', type: 'float', min: 6, max: 100, step: 0.5, default: 12, unit: 'm', hint: '最小 6m · 默认 12m' },
          { key: 'CameraOffsetKey', label: '镜头偏移开关键', type: 'key', default: 'F7', hint: '默认 F7' },
          { key: 'CustomTitleText', label: '自定义窗口标题', type: 'string', default: '原神', hint: '启用自定义标题后显示' },
        ],
      },
      configPath: 'D:\\Spindle\\dist\\config\\mods\\spindle.unlock\\unlock.txt',
      configExists: true,
      configValues: {
        PreventDetectionPopup: '1',
        LowRenderScale: '0',
        RenderScaleValue: '1.00',
        EnableCameraDistance: '0',
        CameraMaxDistance: '12.0',
        CameraOffsetKey: 'F7',
        CustomTitleText: '原神',
      },
    },
    {
      dirName: 'freecam',
      id: 'spindle.sample.freecam',
      version: '0.1.0',
      entry: 'freecam.dll',
      modDir: 'D:\\Spindle\\dist\\mods\\freecam',
      dllPath: 'D:\\Spindle\\dist\\mods\\freecam\\freecam.dll',
      dllExists: true,
      dllSizeBytes: 250_880,
      dependencies: { spindle: '>=0.1.0', genshin: '7.3.*' },
      uiSchema: {
        schemaVersion: 1,
        order: 20,
        title: '自由相机',
        description: '类 Minecraft 的脱离角色相机；配置修改后立即热重载。',
        configFile: 'freecam.txt',
        fields: [
          { key: 'toggle', label: 'Freecam 开关按键', type: 'key', default: 'END', hint: '默认 END · 支持 Toggle / Hold', holdMode: true },
          { key: 'speed', label: '移动速度', type: 'float', min: 0.5, max: 50, step: 0.5, default: 8, unit: 'm/s', hint: 'WASD 水平移动速度' },
          { key: 'boost', label: '加速倍率', type: 'float', min: 1, max: 10, step: 0.5, default: 3, unit: '×', hint: '按住 Ctrl 时的速度倍率' },
          { key: 'sensitivity', label: '鼠标灵敏度', type: 'float', min: 0.02, max: 1, step: 0.01, default: 0.12, hint: '度 / 鼠标计数' },
          { key: 'key_look_speed', label: '方向键转向速度', type: 'float', min: 10, max: 360, step: 5, default: 90, unit: '°/s', hint: '方向键每秒转动角度' },
          { key: 'capture_input', label: '隔离游戏输入', type: 'bool', default: true, hint: '激活时拦截游戏键鼠输入' },
        ],
      },
      configPath: 'D:\\Spindle\\dist\\config\\mods\\spindle.sample.freecam\\freecam.txt',
      configExists: true,
      configValues: {
        toggle: 'END',
        toggle_mode: 'TOGGLE',
        speed: '8.0',
        boost: '3.0',
        sensitivity: '0.12',
        key_look_speed: '90',
        capture_input: '1',
      },
    },
    {
      dirName: 'team_switch_skip',
      id: 'spindle.sample.team_switch_skip',
      version: '0.1.0',
      entry: 'team_switch_skip.dll',
      modDir: 'D:\\Spindle\\dist\\mods\\team_switch_skip',
      dllPath: 'D:\\Spindle\\dist\\mods\\team_switch_skip\\team_switch_skip.dll',
      dllExists: true,
      dllSizeBytes: 142_848,
      dependencies: { spindle: '>=0.1.0', genshin: '7.3.*' },
      uiSchema: null,
      configPath: null,
      configExists: false,
      configValues: {},
    },
  ],
  loaderUi: {
    configPath: 'D:\\Spindle\\dist\\config\\loader_ui.txt',
    configExists: true,
    toggle: 'PAUSE',
    scale: 85,
    hideUid: false,
    language: 'auto',
  },
  preflight: [
    { id: 'runtime_root', label: 'Runtime 根目录', status: 'ok', detail: '已定位可执行组件目录', path: 'D:\\Spindle\\dist' },
    { id: 'injector', label: 'SpindleInjector.exe', status: 'ok', detail: '已就绪', path: 'D:\\Spindle\\dist\\bin\\SpindleInjector.exe' },
    { id: 'runtime_dll', label: 'SpindleRuntime.dll', status: 'ok', detail: '已就绪', path: 'D:\\Spindle\\dist\\bin\\SpindleRuntime.dll' },
    { id: 'adapter', label: 'SpindleAdapter.Genshin.dll', status: 'ok', detail: '已就绪', path: 'D:\\Spindle\\dist\\adapters\\genshin\\SpindleAdapter.Genshin.dll' },
    { id: 'mapping_core', label: '特征映射 (7.3.0)', status: 'ok', detail: '131 个目标 · 92 个 prologue', path: 'D:\\Spindle\\dist\\mappings\\genshin\\7.3.0\\core.json' },
    { id: 'mapping_map', label: '符号索引 (7.3.0)', status: 'ok', detail: '81.7 MB · 含校验和', path: 'D:\\Spindle\\dist\\mappings\\genshin\\7.3.0\\spindle.map' },
    { id: 'mods', label: '随包 Mod', status: 'ok', detail: '4 个 Mod 清单与 DLL 完整', path: 'D:\\Spindle\\dist\\mods' },
    { id: 'game_exe', label: '目标游戏 (YuanShen.exe)', status: 'ok', detail: '已定位', path: 'D:\\Program Files\\miHoYo Launcher\\games\\Genshin Impact Game\\YuanShen.exe' },
    { id: 'game_running', label: '进程占用检查', status: 'ok', detail: '未检测到运行中的 YuanShen.exe', path: null },
  ],
  lastResult: {
    ok: true,
    status: 'ready',
    stage: 'ready',
    statusCode: 0,
    runtimeStatusCode: null,
    message: 'runtime initialized and target resumed',
    pid: 39048,
    gameVersion: '7.3.0',
    loadedMods: 4,
    resumed: true,
    targetTerminated: false,
    resultTimestampMs: 1798365741496,
    adapter: { id: 'genshin', version: '0.1.0', gameVersion: '7.3.0' },
    mods: [
      { id: 'spindle.sample.fps_unlock', version: '0.1.0', order: 1, dll: 'fps_unlock.dll', hasClient: true },
      { id: 'spindle.sample.freecam', version: '0.1.0', order: 2, dll: 'freecam.dll', hasClient: true },
      { id: 'spindle.sample.team_switch_skip', version: '0.1.0', order: 3, dll: 'team_switch_skip.dll', hasClient: true },
      { id: 'spindle.unlock', version: '0.1.0', order: 4, dll: 'unlock.dll', hasClient: true },
    ],
    rawJson: JSON.stringify({ ok: true, status: 'ready', pid: 39048, loadedMods: 4, gameVersion: '7.3.0' }, null, 2),
  },
  lastRequestRaw: JSON.stringify({ schemaVersion: 1, gameId: 'genshin', gameVersion: '7.3.0', adapterModule: 'SpindleAdapter.Genshin.dll' }, null, 2),
  recentLogLines: [
    '[INFO] mapping loaded: core.json (131 targets resolved by signature scan, 92 prologues verified)',
    '[INFO] spindle.map mounted: 1316303 records, identity verified',
    '[INFO] adapter initialized: genshin 0.1.0 (gameVersion=7.3.0)',
    '[INFO] mod loaded: spindle.sample.fps_unlock 0.1.0 (order=1)',
    '[INFO] mod loaded: spindle.sample.freecam 0.1.0 (order=2)',
    '[INFO] mod loaded: spindle.sample.team_switch_skip 0.1.0 (order=3)',
    '[INFO] mod loaded: spindle.unlock 0.1.0 (order=4)',
    '[INFO] runtime initialized and target resumed',
  ],
  prefs: {
    runtimeDir: null,
    gameExe: null,
    injectEnabled: true,
    wallpaperId: 'default',
    customWallpaperPath: null,
    railExpanded: false,
    curtainOpacity: 'standard',
    minimizeOnLaunch: false,
    timeoutMs: 30000,
    extraArgs: '',
    backgroundSource: 'builtin',
    allowVideoBackground: true,
    isBingBackgroundEnabled: false,
    bingMode: 'official',
    bingLocale: 'zh-CN',
    backgroundSlideshowFolder: null,
    slideshowIntervalSec: 30,
    hoyoverseRegion: 'cn',
    hoyoverseLanguage: 'zh-cn',
    customBackgroundApiUrl: null,
    hoyoverseSelectedId: null,
    backgroundJsonHash: null,
    downloadDir: 'D:\\Genshin Impact',
    downloadLang: 'zh-cn',
    downloadConcurrency: 64,
    language: 'auto',
    modMarketIndexUrl: null,
    runtimeDownloadUrl: null,
    autoCheckUpdates: true,
  },
  serverState: {
    gameDir: 'D:\\Program Files\\miHoYo Launcher\\games\\Genshin Impact Game',
    detected: true,
    current: 'cn',
    currentLabel: '国服官服',
    gameExe: 'D:\\Program Files\\miHoYo Launcher\\games\\Genshin Impact Game\\YuanShen.exe',
    gameVersion: '7.3.0',
    channel: 1,
    subChannel: 1,
    cps: 'mihoyo',
    configExists: true,
    sdkInstalled: false,
    sdkEntries: 0,
    installedLanguages: ['zh-cn'],
    pendingRecovery: false,
    blockers: [],
    warnings: [],
    schemes: [
      { id: 'cn', label: '国服官服', description: '米哈游国服官服渠道', exeName: 'YuanShen.exe', dataDir: 'YuanShen_Data', channel: 1, subChannel: 1, cps: 'mihoyo', extraSdk: false },
      { id: 'bili', label: 'B 服', description: '哔哩哔哩渠道', exeName: 'YuanShen.exe', dataDir: 'YuanShen_Data', channel: 14, subChannel: 0, cps: 'bilibili', extraSdk: true },
      { id: 'os', label: '国际服', description: 'HoYoVerse 国际服', exeName: 'GenshinImpact.exe', dataDir: 'GenshinImpact_Data', channel: 1, subChannel: 0, cps: 'hoyoverse', extraSdk: false },
    ],
  },
};

let previewState: WorkspaceSnapshot = structuredClone(PREVIEW_SNAPSHOT);

export async function loadWorkspace(): Promise<WorkspaceSnapshot> {
  if (!isTauriEnv()) return structuredClone(previewState);
  return invoke<WorkspaceSnapshot>('load_workspace');
}

export async function updatePrefs(newPrefs: LauncherPrefs): Promise<WorkspaceSnapshot> {
  if (!isTauriEnv()) {
    previewState = { ...previewState, prefs: newPrefs };
    return structuredClone(previewState);
  }
  return invoke<WorkspaceSnapshot>('update_prefs', { newPrefs });
}

export async function saveModConfig(
  modId: string,
  values: Record<string, string>,
): Promise<WorkspaceSnapshot> {
  if (!isTauriEnv()) {
    previewState = {
      ...previewState,
      mods: previewState.mods.map((m) =>
        m.id === modId ? { ...m, configValues: { ...m.configValues, ...values } } : m,
      ),
    };
    return structuredClone(previewState);
  }
  return invoke<WorkspaceSnapshot>('save_mod_config', { modId, values });
}

export async function resetModConfig(modId: string): Promise<WorkspaceSnapshot> {
  if (!isTauriEnv()) return structuredClone(previewState);
  return invoke<WorkspaceSnapshot>('reset_mod_config', { modId });
}

export async function saveLoaderConfig(
  toggle: string,
  scale: number,
  hideUid: boolean,
  language?: string,
): Promise<WorkspaceSnapshot> {
  if (!isTauriEnv()) {
    previewState = {
      ...previewState,
      loaderUi: {
        ...previewState.loaderUi,
        toggle,
        scale,
        hideUid,
        ...(language !== undefined ? { language } : {}),
      },
      prefs: language !== undefined ? { ...previewState.prefs, language } : previewState.prefs,
    };
    return structuredClone(previewState);
  }
  return invoke<WorkspaceSnapshot>('save_loader_config', {
    toggle,
    scale,
    hideUid,
    language: language ?? null,
  });
}

export async function launchGame(injectOverride?: boolean): Promise<void> {
  if (!isTauriEnv()) {
    throw new Error('浏览器预览模式下不执行进程注入，请使用 Tauri 桌面端启动。');
  }
  return invoke<void>('launch_game', { injectOverride: injectOverride ?? null });
}

export async function verifyMapHash(version: string): Promise<MapVerifyResult> {
  if (!isTauriEnv()) {
    return {
      version,
      ok: true,
      actualHash: '5b4700b79d1aa40c31480cde5fdaeafd8168d80f4e09cdf3710335babea19a6c',
      expectedHash: '5b4700b79d1aa40c31480cde5fdaeafd8168d80f4e09cdf3710335babea19a6c',
      message: `预览态模拟：spindle.map SHA-256 校验通过（${version}）`,
    };
  }
  return invoke<MapVerifyResult>('verify_map_hash', { version });
}

export async function listLogFiles(): Promise<LogFileEntry[]> {
  if (!isTauriEnv()) {
    return [
      { name: 'spindle-loader.log', path: 'D:\\Spindle\\dist\\logs\\spindle-loader.log', sizeBytes: 18420, modifiedMs: Date.now(), isArchive: false },
      { name: 'launcher.log', path: 'D:\\Spindle\\dist\\logs\\launcher.log', sizeBytes: 3120, modifiedMs: Date.now() - 60_000, isArchive: false },
    ];
  }
  return invoke<LogFileEntry[]>('list_log_files');
}

export async function readLogFile(path: string): Promise<string> {
  if (!isTauriEnv()) {
    return previewState.recentLogLines.join('\n');
  }
  return invoke<string>('read_log_file', { path });
}

export async function openInExplorer(path: string, select = false): Promise<void> {
  if (!isTauriEnv()) return;
  return invoke<void>('open_in_explorer', { path, select });
}

export async function readImageDataUrl(path: string): Promise<string> {
  if (!isTauriEnv()) return '';
  return invoke<string>('read_image_data_url', { path });
}

export async function pickGameExeDialog(): Promise<string | null> {
  if (!isTauriEnv()) return null;
  const result = await open({
    title: '选择 YuanShen.exe / GenshinImpact.exe',
    multiple: false,
    directory: false,
    filters: [
      { name: 'YuanShen.exe / GenshinImpact.exe', extensions: ['exe'] },
    ],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickDirectoryDialog(title: string): Promise<string | null> {
  if (!isTauriEnv()) return null;
  const result = await open({
    title,
    multiple: false,
    directory: true,
  });
  return typeof result === 'string' ? result : null;
}

export async function pickImageDialog(): Promise<string | null> {
  if (!isTauriEnv()) return null;
  const result = await open({
    title: '选择背景图片',
    multiple: false,
    directory: false,
    filters: [
      { name: '图片文件', extensions: ['png', 'jpg', 'jpeg', 'webp'] },
    ],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickMediaFileDialog(): Promise<string | null> {
  if (!isTauriEnv()) return null;
  const result = await open({
    title: '选择本地背景图片或视频',
    multiple: false,
    directory: false,
    filters: [
      { name: '图片与视频', extensions: ['png', 'jpg', 'jpeg', 'webp', 'bmp', 'mp4', 'webm', 'mov'] },
      { name: '图片文件', extensions: ['png', 'jpg', 'jpeg', 'webp', 'bmp'] },
      { name: '视频文件', extensions: ['mp4', 'webm', 'mov'] },
    ],
  });
  return typeof result === 'string' ? result : null;
}

export async function getBingState(): Promise<BingBackgroundState> {
  if (!isTauriEnv()) {
    return {
      currentPath: null,
      currentMeta: null,
      hasNextCached: false,
      cacheDir: 'CacheDir\\BingBackground',
    };
  }
  return invoke<BingBackgroundState>('get_bing_state');
}

export async function fetchBingNext(
  date?: string | null,
  forceNetwork = false,
): Promise<BingBackgroundState> {
  if (!isTauriEnv()) {
    return {
      currentPath: null,
      currentMeta: {
        startdate: date || '20261226',
        title: '预览模式示例壁纸',
        copyright: '© Bing (预览态不发起网络请求)',
        url: '',
        source: date ? 'date' : previewState.prefs.bingMode,
        fetchedAtMs: Date.now(),
      },
      hasNextCached: true,
      cacheDir: 'CacheDir\\BingBackground',
    };
  }
  return invoke<BingBackgroundState>('fetch_bing_next', {
    date: date ?? null,
    forceNetwork,
  });
}

export async function fetchHoyoverseBackgrounds(
  forceRefresh = false,
): Promise<HoyoverseCatalog> {
  if (!isTauriEnv()) {
    return {
      region: previewState.prefs.hoyoverseRegion,
      apiUrl: 'https://hyp-api.mihoyo.com/hyp/hyp-connect/api/getAllGameBasicInfo',
      jsonHash: 'preview-md5-hash',
      hashChanged: false,
      selectedId: 'preview-vid-1',
      cacheDir: 'CacheDir\\BackgroundCache',
      items: [
        {
          id: 'preview-vid-1',
          bgType: 'BACKGROUND_TYPE_VIDEO',
          imageUrl: '',
          videoUrl: 'preview://video.webm',
          themeUrl: null,
          cachedImagePath: null,
          cachedVideoPath: null,
        },
        {
          id: 'preview-img-2',
          bgType: 'BACKGROUND_TYPE_UNSPECIFIED',
          imageUrl: '',
          videoUrl: null,
          themeUrl: null,
          cachedImagePath: null,
          cachedVideoPath: null,
        },
      ],
    };
  }
  return invoke<HoyoverseCatalog>('fetch_hoyoverse_backgrounds', { forceRefresh });
}

export async function prepareHoyoverseBackground(
  id: string,
): Promise<HoyoverseBackgroundItem> {
  if (!isTauriEnv()) {
    throw new Error('预览模式下不下载远程背景媒体');
  }
  return invoke<HoyoverseBackgroundItem>('prepare_hoyoverse_background', { id });
}

export async function scanLocalSlideshow(folder: string): Promise<LocalMediaItem[]> {
  if (!isTauriEnv()) return [];
  return invoke<LocalMediaItem[]>('scan_local_slideshow', { folder });
}

export async function getBgCacheStats(): Promise<BackgroundCacheStats> {
  if (!isTauriEnv()) {
    return {
      cacheRoot: 'CacheDir',
      bingBytes: 0,
      hoyoverseBytes: 0,
    };
  }
  return invoke<BackgroundCacheStats>('get_bg_cache_stats');
}

export async function clearBgCache(): Promise<BackgroundCacheStats> {
  if (!isTauriEnv()) {
    return {
      cacheRoot: 'CacheDir',
      bingBytes: 0,
      hoyoverseBytes: 0,
    };
  }
  return invoke<BackgroundCacheStats>('clear_bg_cache');
}

export async function onLaunchProgress(
  handler: (event: LaunchProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<LaunchProgressEvent>('spindle://launch-progress', (e) => handler(e.payload));
}

export async function onLaunchFinished(
  handler: (event: LaunchFinishedEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<LaunchFinishedEvent>('spindle://launch-finished', (e) => handler(e.payload));
}

export async function onGameExited(handler: () => void): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen('spindle://game-exited', () => handler());
}

export async function fetchSophonBuild(targetDir?: string | null): Promise<SophonBuildInfo> {
  if (!isTauriEnv()) {
    return {
      buildId: 'hsre7Zh6GkS5',
      tag: '7.3.0',
      localVersion: '7.3.0',
      manifests: [
        {
          matchingField: 'game',
          categoryName: '游戏资源',
          manifestId: 'preview-game',
          manifestChecksum: 'preview',
          fileCount: 2871,
          chunkCount: 122974,
          compressedSize: 138_775_463_565,
          uncompressedSize: 152_430_000_000,
        },
        {
          matchingField: 'zh-cn',
          categoryName: '汉语语音',
          manifestId: 'preview-zh-cn',
          manifestChecksum: 'preview',
          fileCount: 182,
          chunkCount: 14520,
          compressedSize: 16_820_000_000,
          uncompressedSize: 19_200_000_000,
        },
        {
          matchingField: 'en-us',
          categoryName: '英语语音',
          manifestId: 'preview-en-us',
          manifestChecksum: 'preview',
          fileCount: 182,
          chunkCount: 15100,
          compressedSize: 17_600_000_000,
          uncompressedSize: 20_100_000_000,
        },
        {
          matchingField: 'ja-jp',
          categoryName: '日语语音',
          manifestId: 'preview-ja-jp',
          manifestChecksum: 'preview',
          fileCount: 182,
          chunkCount: 16900,
          compressedSize: 19_400_000_000,
          uncompressedSize: 22_000_000_000,
        },
        {
          matchingField: 'ko-kr',
          categoryName: '韩语语音',
          manifestId: 'preview-ko-kr',
          manifestChecksum: 'preview',
          fileCount: 182,
          chunkCount: 14100,
          compressedSize: 16_100_000_000,
          uncompressedSize: 18_400_000_000,
        },
      ],
    };
  }
  return invoke<SophonBuildInfo>('fetch_sophon_build', {
    targetDir: targetDir ?? null,
  });
}

export async function startGameDownload(
  request: DownloadRequest,
): Promise<DownloadProgressEvent> {
  if (!isTauriEnv()) {
    throw new Error('浏览器预览模式下不执行游戏下载，请使用 Tauri 桌面端。');
  }
  return invoke<DownloadProgressEvent>('start_game_download', { request });
}

export async function cancelGameDownload(): Promise<boolean> {
  if (!isTauriEnv()) return false;
  return invoke<boolean>('cancel_game_download');
}

export async function getDownloadProgress(): Promise<DownloadProgressEvent | null> {
  if (!isTauriEnv()) return null;
  return invoke<DownloadProgressEvent | null>('get_download_progress');
}

export async function onDownloadProgress(
  handler: (event: DownloadProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<DownloadProgressEvent>('spindle://download-progress', (e) => handler(e.payload));
}

const PREVIEW_SERVER_SCHEMES = [
  {
    id: 'cn',
    label: '国服官服',
    description: '米哈游国服官服渠道，使用 YuanShen.exe 与 YuanShen_Data',
    exeName: 'YuanShen.exe',
    dataDir: 'YuanShen_Data',
    channel: 1,
    subChannel: 1,
    cps: 'mihoyo',
    extraSdk: false,
  },
  {
    id: 'bili',
    label: 'B 服',
    description: '哔哩哔哩渠道，官方渠道 SDK + YuanShen.exe',
    exeName: 'YuanShen.exe',
    dataDir: 'YuanShen_Data',
    channel: 14,
    subChannel: 0,
    cps: 'bilibili',
    extraSdk: true,
  },
  {
    id: 'os',
    label: '国际服',
    description: 'HoYoVerse 国际服，使用 GenshinImpact.exe 与 GenshinImpact_Data',
    exeName: 'GenshinImpact.exe',
    dataDir: 'GenshinImpact_Data',
    channel: 1,
    subChannel: 0,
    cps: 'mihoyo',
    extraSdk: false,
  },
];

function previewServerState(gameDir?: string | null): ServerState {
  const dir = gameDir || PREVIEW_SNAPSHOT.gameExe?.replace(/[\\/][^\\/]+$/, '') || '';
  return {
    gameDir: dir,
    detected: true,
    current: 'cn',
    currentLabel: '国服官服',
    gameExe: PREVIEW_SNAPSHOT.gameExe,
    gameVersion: '7.3.0',
    channel: 1,
    subChannel: 1,
    cps: 'mihoyo',
    configExists: false,
    sdkInstalled: false,
    sdkEntries: 0,
    installedLanguages: ['zh-cn'],
    pendingRecovery: false,
    blockers: [],
    warnings: ['预览模式：使用示例服务器状态'],
    schemes: PREVIEW_SERVER_SCHEMES,
  };
}

export async function getGameServerState(gameDir?: string | null): Promise<ServerState> {
  if (!isTauriEnv()) return previewServerState(gameDir);
  return invoke<ServerState>('game_server_state', { gameDir: gameDir ?? null });
}

export async function previewGameServerSwitch(
  gameDir: string | null,
  target: string,
): Promise<SwitchPreview> {
  if (!isTauriEnv()) {
    const state = previewServerState(gameDir);
    const from = state.current;
    const branch = (from === 'os') !== (target === 'os');
    const sdkAction = target === 'bili' ? 'install' : from === 'bili' ? 'remove' : 'none';
    const sdkBytes = sdkAction === 'install' ? 84_988_032 : 0;
    const gameBytes = branch ? 262_842_481 : 0;
    return {
      gameDir: state.gameDir,
      from,
      to: target,
      sourceTag: '7.3.0',
      targetTag: '7.3.0',
      upToDate: from === target && sdkAction === 'none',
      needBranchConversion: branch,
      totalTargetFiles: branch ? 3052 : 0,
      unchangedFiles: branch ? 2993 : 0,
      changedFiles: branch ? 58 : 0,
      addedFiles: branch ? 1 : 0,
      removedFiles: branch ? 1 : 0,
      downloadChunks: branch ? 424 : 0,
      downloadBytes: gameBytes,
      reusedChunks: branch ? 219 : 0,
      reusedBytes: branch ? 282_041_498 : 0,
      stageBytes: branch ? 914_570_680 : 0,
      metadataDownloadBytes: branch ? 21_535_584 : 0,
      sdkAction,
      sdkVersion: sdkAction === 'install' ? '5.0.4' : null,
      sdkDownloadBytes: sdkBytes,
      totalDownloadBytes: gameBytes + sdkBytes,
      warnings: ['预览模式：示例差量数据'],
      blockers: [],
      topChanges: branch
        ? [
            { path: 'GenshinImpact.exe', kind: 'added', size: 365_295_016, downloadBytes: 152_627_664 },
            {
              path: 'GenshinImpact_Data/Managed/Metadata/global-metadata.dat',
              kind: 'changed',
              size: 85_309_540,
              downloadBytes: 62_821_197,
            },
            {
              path: 'GenshinImpact_Data/Native/Data/Metadata/global-metadata.dat',
              kind: 'changed',
              size: 85_309_540,
              downloadBytes: 62_821_197,
            },
          ]
        : [],
    };
  }
  return invoke<SwitchPreview>('game_server_preview', { gameDir: gameDir ?? null, target });
}

export async function switchGameServer(
  gameDir: string | null,
  target: string,
): Promise<SwitchResult> {
  if (!isTauriEnv()) {
    throw new Error('浏览器预览模式不执行换服，请使用 Tauri 桌面端。');
  }
  return invoke<SwitchResult>('game_server_switch', { gameDir: gameDir ?? null, target });
}

export async function cancelGameServerSwitch(): Promise<boolean> {
  if (!isTauriEnv()) return false;
  return invoke<boolean>('game_server_cancel');
}

export async function getGameServerProgress(): Promise<ServerProgressEvent | null> {
  if (!isTauriEnv()) return null;
  return invoke<ServerProgressEvent | null>('game_server_progress');
}

export async function onServerProgress(
  handler: (event: ServerProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<ServerProgressEvent>('spindle://server-progress', (e) => handler(e.payload));
}

export async function fetchMiyousheNews(forceRefresh = false): Promise<MiyousheNewsFeed> {
  if (!isTauriEnv()) {
    return {
      sourceUrl: 'https://www.miyoushe.com/ys/home/28',
      fetchedAtMs: Date.now(),
      fromCache: false,
      activity: [
        { postId: '80508964', subject: '「提瓦特拼好豆」原神拼豆创作征集活动开启！', createdAt: 1798159810, dateLabel: '12/25', url: 'https://www.miyoushe.com/ys/article/80508964', cover: null, category: 'activity' },
        { postId: '80313163', subject: '【米游币兑换中心】原神商品上新！', createdAt: 1797415210, dateLabel: '12/16', url: 'https://www.miyoushe.com/ys/article/80313163', cover: null, category: 'activity' },
        { postId: '80299025', subject: '【有奖活动】原神启动特别征稿活动开启！', createdAt: 1797393621, dateLabel: '12/16', url: 'https://www.miyoushe.com/ys/article/80299025', cover: null, category: 'activity' },
        { postId: '80299020', subject: '【有奖活动】7.3版本第一期话题活动开启~', createdAt: 1797393616, dateLabel: '12/16', url: 'https://www.miyoushe.com/ys/article/80299020', cover: null, category: 'activity' },
      ],
      announce: [
        { postId: '80479414', subject: '近期违规使用第三方工具情况处理公示（12月23日）', createdAt: 1798027259, dateLabel: '12/23', url: 'https://www.miyoushe.com/ys/article/80479414', cover: null, category: 'announce' },
        { postId: '80431257', subject: '「幽境危战」活动：紊乱地脉挑战', createdAt: 1797825617, dateLabel: '12/21', url: 'https://www.miyoushe.com/ys/article/80431257', cover: null, category: 'announce' },
        { postId: '80299010', subject: '「详寻殊异之理」活动：差异校对挑战', createdAt: 1797393614, dateLabel: '12/16', url: 'https://www.miyoushe.com/ys/article/80299010', cover: null, category: 'announce' },
        { postId: '80292337', subject: '7.3版本游戏问题集中反馈——12月24日更新', createdAt: 1797379200, dateLabel: '12/16', url: 'https://www.miyoushe.com/ys/article/80292337', cover: null, category: 'announce' },
      ],
      info: [
        { postId: '80556099', subject: '《原神》模玩手办新品首发登场！', createdAt: 1798344015, dateLabel: '12/27', url: 'https://www.miyoushe.com/ys/article/80556099', cover: null, category: 'info' },
        { postId: '80540872', subject: '《原神》×ALTER 钟离·尘世闲游Ver. 1/7手办首发', createdAt: 1798279211, dateLabel: '12/26', url: 'https://www.miyoushe.com/ys/article/80540872', cover: null, category: 'info' },
        { postId: '80534730', subject: '展望：仍将续写的旅途', createdAt: 1798257614, dateLabel: '12/26', url: 'https://www.miyoushe.com/ys/article/80534730', cover: null, category: 'info' },
        { postId: '80511916', subject: '原神千星奇域「奇域更新速报」', createdAt: 1798176010, dateLabel: '12/25', url: 'https://www.miyoushe.com/ys/article/80511916', cover: null, category: 'info' },
      ],
    };
  }
  return invoke<MiyousheNewsFeed>('fetch_miyoushe_news', { forceRefresh });
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!isTauriEnv()) {
    window.open(url, '_blank', 'noopener,noreferrer');
    return;
  }
  return invoke<void>('open_external_url', { url });
}

export async function scanGameExe(allowElevate = true): Promise<GameScanResult> {
  if (!isTauriEnv()) {
    return {
      candidates: [
        {
          path: 'D:\\Program Files\\miHoYo Launcher\\games\\Genshin Impact Game\\YuanShen.exe',
          hasGameData: true,
          source: 'ntfs_mft',
        },
        {
          path: 'E:\\Games\\Genshin Impact Backup\\YuanShen.exe',
          hasGameData: true,
          source: 'ntfs_mft',
        },
      ],
      method: 'ntfs_mft',
      elapsedMs: 412,
      drivesMft: ['C:', 'D:', 'E:'],
      drivesFallback: [],
      uacCancelled: false,
      elevated: true,
    };
  }
  return invoke<GameScanResult>('scan_game_exe', { allowElevate });
}

let previewMysState: MysWorkspaceState = {
  activeAccountId: 'acc_preview_1',
  accounts: [
    {
      id: 'acc_preview_1',
      uidMasked: '***558',
      accountName: '空（预览主号）',
      displayLabel: '空（预览主号）',
      roleHint: '天空岛 Lv.60 · ***558',
      hasWebTokens: true,
      hasGameLogin: true,
      gameLoginMatchesCurrent: true,
      isActive: true,
      addedAtMs: Date.now() - 86_400_000,
    },
    {
      id: 'acc_preview_2',
      uidMasked: '***901',
      accountName: '荧（预览小号）',
      displayLabel: '荧（预览小号）',
      roleHint: '世界树 Lv.50 · ***901',
      hasWebTokens: false,
      hasGameLogin: false,
      gameLoginMatchesCurrent: false,
      isActive: false,
      addedAtMs: Date.now() - 3_600_000,
    },
  ],
  activeDetail: {
    id: 'acc_preview_1',
    uidMasked: '***558',
    accountName: '空（预览主号）',
    hasWebTokens: true,
    hasGameLogin: true,
    gameLoginMatchesCurrent: true,
    gameLoginBoundAtMs: Date.now() - 3_600_000,
    isSignedToday: false,
    roles: [
      {
        region: 'cn_gf01',
        regionName: '天空岛',
        nickname: '空',
        level: 60,
        gameUidMasked: '***558',
      },
    ],
    widget: {
      currentResin: 142,
      maxResin: 200,
      resinRecoveryTime: '27840',
      finishedTaskNum: 3,
      totalTaskNum: 4,
      isExtraTaskRewardReceived: false,
      currentHomeCoin: 1850,
      maxHomeCoin: 2400,
      currentExpeditionNum: 5,
      maxExpeditionNum: 5,
    },
    warning: null,
    refreshedAtMs: Date.now(),
  },
  currentGameLoginPresent: true,
  storeWarning: null,
};

export async function mysGetState(refreshActive = false): Promise<MysWorkspaceState> {
  if (!isTauriEnv()) {
    void refreshActive;
    return structuredClone(previewMysState);
  }
  return invoke<MysWorkspaceState>('mys_get_state', { refreshActive });
}

export async function mysSwitchAccount(
  accountId: string,
  refreshLive = true,
): Promise<MysWorkspaceState> {
  if (!isTauriEnv()) {
    void refreshLive;
    previewMysState = {
      ...previewMysState,
      activeAccountId: accountId,
      accounts: previewMysState.accounts.map((a) => ({
        ...a,
        isActive: a.id === accountId,
      })),
      activeDetail:
        previewMysState.accounts.find((a) => a.id === accountId)
          ? {
              id: accountId,
              uidMasked:
                previewMysState.accounts.find((a) => a.id === accountId)?.uidMasked ?? '***',
              accountName:
                previewMysState.accounts.find((a) => a.id === accountId)?.displayLabel ?? '',
              hasWebTokens: Boolean(
                previewMysState.accounts.find((a) => a.id === accountId)?.hasWebTokens,
              ),
              hasGameLogin: Boolean(
                previewMysState.accounts.find((a) => a.id === accountId)?.hasGameLogin,
              ),
              gameLoginMatchesCurrent: Boolean(
                previewMysState.accounts.find((a) => a.id === accountId)?.gameLoginMatchesCurrent,
              ),
              gameLoginBoundAtMs: null,
              isSignedToday: accountId === 'acc_preview_2',
              roles: [
                {
                  region: accountId === 'acc_preview_2' ? 'cn_qd01' : 'cn_gf01',
                  regionName: accountId === 'acc_preview_2' ? '世界树' : '天空岛',
                  nickname: accountId === 'acc_preview_2' ? '荧' : '空',
                  level: accountId === 'acc_preview_2' ? 50 : 60,
                  gameUidMasked: accountId === 'acc_preview_2' ? '***901' : '***558',
                },
              ],
              widget: {
                currentResin: accountId === 'acc_preview_2' ? 196 : 142,
                maxResin: 200,
                resinRecoveryTime: accountId === 'acc_preview_2' ? '1920' : '27840',
                finishedTaskNum: accountId === 'acc_preview_2' ? 4 : 3,
                totalTaskNum: 4,
                isExtraTaskRewardReceived: accountId === 'acc_preview_2',
                currentHomeCoin: accountId === 'acc_preview_2' ? 2400 : 1850,
                maxHomeCoin: 2400,
                currentExpeditionNum: 5,
                maxExpeditionNum: 5,
              },
              warning: null,
              refreshedAtMs: Date.now(),
            }
          : null,
    };
    return structuredClone(previewMysState);
  }
  return invoke<MysWorkspaceState>('mys_switch_account', { accountId, refreshLive });
}

export async function mysRemoveAccount(accountId: string): Promise<MysWorkspaceState> {
  if (!isTauriEnv()) {
    const remaining = previewMysState.accounts.filter((a) => a.id !== accountId);
    const nextActive = remaining[0]?.id ?? null;
    previewMysState = {
      activeAccountId: nextActive,
      accounts: remaining.map((a) => ({ ...a, isActive: a.id === nextActive })),
      activeDetail: nextActive ? previewMysState.activeDetail : null,
      currentGameLoginPresent: true,
      storeWarning: null,
    };
    return structuredClone(previewMysState);
  }
  return invoke<MysWorkspaceState>('mys_remove_account', { accountId });
}

export async function mysCreateQrLogin(): Promise<MysQrStartResponse> {
  if (!isTauriEnv()) {
    return {
      ticket: 'preview-ticket',
      qrSvgDataUrl:
        'data:image/svg+xml;base64,' +
        btoa(
          '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 21 21" width="220" height="220"><rect width="21" height="21" fill="#fff"/><rect x="2" y="2" width="7" height="7" fill="#000"/><rect x="3" y="3" width="5" height="5" fill="#fff"/><rect x="4" y="4" width="3" height="3" fill="#000"/><rect x="12" y="2" width="7" height="7" fill="#000"/><rect x="13" y="3" width="5" height="5" fill="#fff"/><rect x="14" y="4" width="3" height="3" fill="#000"/><rect x="2" y="12" width="7" height="7" fill="#000"/><rect x="3" y="13" width="5" height="5" fill="#fff"/><rect x="4" y="14" width="3" height="3" fill="#000"/></svg>',
        ),
      expiresInSecs: 120,
    };
  }
  return invoke<MysQrStartResponse>('mys_create_qr_login');
}

export async function mysPollQrLogin(ticket: string): Promise<MysQrPollResponse> {
  if (!isTauriEnv()) {
    return { status: 'created', workspace: null, addedAccountId: null };
  }
  return invoke<MysQrPollResponse>('mys_poll_qr_login', { ticket });
}

export async function mysDailySignIn(accountId?: string | null): Promise<string> {
  if (!isTauriEnv()) return '预览模式：今日已完成签到';
  return invoke<string>('mys_daily_sign_in', { accountId: accountId ?? null });
}

export async function mysBindGameLogin(accountId?: string | null): Promise<MysWorkspaceState> {
  if (!isTauriEnv()) {
    previewMysState = {
      ...previewMysState,
      accounts: previewMysState.accounts.map((a) =>
        a.id === (accountId ?? previewMysState.activeAccountId)
          ? { ...a, hasGameLogin: true, gameLoginMatchesCurrent: true }
          : { ...a, gameLoginMatchesCurrent: false },
      ),
      activeDetail: previewMysState.activeDetail
        ? {
            ...previewMysState.activeDetail,
            hasGameLogin: true,
            gameLoginMatchesCurrent: true,
            gameLoginBoundAtMs: Date.now(),
          }
        : null,
    };
    return structuredClone(previewMysState);
  }
  return invoke<MysWorkspaceState>('mys_bind_game_login', { accountId: accountId ?? null });
}

export async function mysUnbindGameLogin(accountId?: string | null): Promise<MysWorkspaceState> {
  if (!isTauriEnv()) {
    previewMysState = {
      ...previewMysState,
      accounts: previewMysState.accounts.map((a) =>
        a.id === (accountId ?? previewMysState.activeAccountId)
          ? { ...a, hasGameLogin: false, gameLoginMatchesCurrent: false }
          : a,
      ),
      activeDetail: previewMysState.activeDetail
        ? {
            ...previewMysState.activeDetail,
            hasGameLogin: false,
            gameLoginMatchesCurrent: false,
            gameLoginBoundAtMs: null,
          }
        : null,
    };
    return structuredClone(previewMysState);
  }
  return invoke<MysWorkspaceState>('mys_unbind_game_login', { accountId: accountId ?? null });
}

export async function mysApplyGameLogin(accountId?: string | null): Promise<MysWorkspaceState> {
  if (!isTauriEnv()) return mysBindGameLogin(accountId);
  return invoke<MysWorkspaceState>('mys_apply_game_login', { accountId: accountId ?? null });
}

export async function mysScanScreenGameQr(
  accountId?: string | null,
  timeoutSecs = 12,
): Promise<string> {
  if (!isTauriEnv()) return '预览模式：已模拟识别屏幕二维码并确认登录';
  return invoke<string>('mys_scan_screen_game_qr', {
    accountId: accountId ?? null,
    timeoutSecs,
  });
}

export async function mysConfirmGameQrUrl(
  accountId: string | null | undefined,
  qrUrl: string,
): Promise<string> {
  if (!isTauriEnv()) return '预览模式：已模拟确认二维码链接登录';
  return invoke<string>('mys_confirm_game_qr_url', {
    accountId: accountId ?? null,
    qrUrl,
  });
}

export async function mysStartAutoGameQrLogin(
  accountId?: string | null,
  timeoutSecs = 90,
): Promise<string> {
  if (!isTauriEnv()) return '预览模式：已模拟启动自动扫码登录监听';
  return invoke<string>('mys_start_auto_game_qr_login', {
    accountId: accountId ?? null,
    timeoutSecs,
  });
}

export async function onMysAutoLogin(
  handler: (event: MysAutoLoginEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<MysAutoLoginEvent>('spindle://mys-auto-login', (e) => handler(e.payload));
}

const PREVIEW_GACHA_STATE: GachaWorkspaceState = {
  activeUid: '100234558',
  profiles: [
    {
      uid: '100234558',
      region: 'cn_gf01',
      nickname: '空',
      totalPulls: 412,
      updatedAtMs: Date.now() - 600_000,
      isActive: true,
    },
  ],
  overall: {
    totalPulls: 412,
    totalPrimogems: 412 * 160,
    totalFiveStars: 6,
    totalFourStars: 48,
    firstTime: '2025-11-02 19:20:00',
    lastTime: '2026-12-28 21:05:12',
  },
  pools: [
    {
      poolType: '301',
      poolName: '角色活动祈愿',
      hardPity: 90,
      softPity: 74,
      total: 248,
      primogems: 248 * 160,
      currentPity5: 41,
      currentPity4: 6,
      count5: 4,
      count4: 29,
      count3: 215,
      rate5: 1.61,
      rate4: 11.69,
      avgPity5: 51.75,
      avgUpPity5: 69.0,
      win5050Count: 2,
      lose5050Count: 1,
      win5050Rate: 66.67,
      fiveStars: [
        { id: '904', time: '2026-12-12 20:10:00', name: '玛薇卡', itemType: '角色', gachaType: '301', pity: 76, tag: 'up' },
        { id: '903', time: '2026-09-18 18:22:00', name: '芙宁娜', itemType: '角色', gachaType: '400', pity: 34, tag: 'guaranteed' },
        { id: '902', time: '2026-08-03 12:04:00', name: '刻晴', itemType: '角色', gachaType: '301', pity: 79, tag: 'lost' },
        { id: '901', time: '2026-05-10 09:30:00', name: '纳西妲', itemType: '角色', gachaType: '301', pity: 18, tag: 'up' },
      ],
    },
    {
      poolType: '302',
      poolName: '武器活动祈愿',
      hardPity: 80,
      softPity: 63,
      total: 92,
      primogems: 92 * 160,
      currentPity5: 27,
      currentPity4: 3,
      count5: 1,
      count4: 11,
      count3: 80,
      rate5: 1.09,
      rate4: 11.96,
      avgPity5: 65,
      avgUpPity5: null,
      win5050Count: 0,
      lose5050Count: 0,
      win5050Rate: null,
      fiveStars: [
        { id: '801', time: '2026-11-11 22:00:00', name: '静水流涌之辉', itemType: '武器', gachaType: '302', pity: 65, tag: '' },
      ],
    },
    {
      poolType: '200',
      poolName: '常驻祈愿',
      hardPity: 90,
      softPity: 74,
      total: 72,
      primogems: 72 * 160,
      currentPity5: 12,
      currentPity4: 4,
      count5: 1,
      count4: 8,
      count3: 63,
      rate5: 1.39,
      rate4: 11.11,
      avgPity5: 60,
      avgUpPity5: null,
      win5050Count: 0,
      lose5050Count: 0,
      win5050Rate: null,
      fiveStars: [
        { id: '701', time: '2026-04-02 15:44:00', name: '阿莫斯之弓', itemType: '武器', gachaType: '200', pity: 60, tag: '' },
      ],
    },
    {
      poolType: '500',
      poolName: '集录祈愿',
      hardPity: 90,
      softPity: 74,
      total: 0,
      primogems: 0,
      currentPity5: 0,
      currentPity4: 0,
      count5: 0,
      count4: 0,
      count3: 0,
      rate5: 0,
      rate4: 0,
      avgPity5: null,
      avgUpPity5: null,
      win5050Count: 0,
      lose5050Count: 0,
      win5050Rate: null,
      fiveStars: [],
    },
    {
      poolType: '100',
      poolName: '新手祈愿',
      hardPity: 20,
      softPity: 20,
      total: 0,
      primogems: 0,
      currentPity5: 0,
      currentPity4: 0,
      count5: 0,
      count4: 0,
      count3: 0,
      rate5: 0,
      rate4: 0,
      avgPity5: null,
      avgUpPity5: null,
      win5050Count: 0,
      lose5050Count: 0,
      win5050Rate: null,
      fiveStars: [],
    },
  ],
  hasGameCache: true,
  cachePathHint: 'D:\\Program Files\\miHoYo Launcher\\games\\Genshin Impact Game\\YuanShen_Data\\webCaches\\2.58.0.0\\Cache\\Cache_Data\\data_2',
  storageWarning: null,
};

const PREVIEW_GACHA_ROWS = [
  { id: '904', time: '2026-12-12 20:10:00', name: '玛薇卡', itemType: '角色', rankType: '5', gachaType: '301', uigfGachaType: '301', pity: 76, tag: 'up' },
  { id: '903b', time: '2026-12-12 20:09:50', name: '班尼特', itemType: '角色', rankType: '4', gachaType: '301', uigfGachaType: '301', pity: 8, tag: null },
  { id: '903a', time: '2026-12-12 20:09:40', name: '冷刃', itemType: '武器', rankType: '3', gachaType: '301', uigfGachaType: '301', pity: null, tag: null },
  { id: '903', time: '2026-09-18 18:22:00', name: '芙宁娜', itemType: '角色', rankType: '5', gachaType: '400', uigfGachaType: '301', pity: 34, tag: 'guaranteed' },
  { id: '801', time: '2026-11-11 22:00:00', name: '静水流涌之辉', itemType: '武器', rankType: '5', gachaType: '302', uigfGachaType: '302', pity: 65, tag: null },
  { id: '902', time: '2026-08-03 12:04:00', name: '刻晴', itemType: '角色', rankType: '5', gachaType: '301', uigfGachaType: '301', pity: 79, tag: 'lost' },
  { id: '701', time: '2026-04-02 15:44:00', name: '阿莫斯之弓', itemType: '武器', rankType: '5', gachaType: '200', uigfGachaType: '200', pity: 60, tag: null },
];

export async function pickGachaImportPathDialog(): Promise<string | null> {
  if (!isTauriEnv()) return null;
  const result = await open({
    title: '选择 UIGF JSON 抽卡记录文件',
    multiple: false,
    directory: false,
    filters: [{ name: 'UIGF JSON', extensions: ['json'] }],
  });
  return typeof result === 'string' ? result : null;
}

export async function pickGachaExportPathDialog(defaultName: string): Promise<string | null> {
  if (!isTauriEnv()) return null;
  const result = await save({
    title: '导出 UIGF v4.0 JSON',
    defaultPath: defaultName,
    filters: [{ name: 'UIGF JSON', extensions: ['json'] }],
  });
  return typeof result === 'string' ? result : null;
}

export async function gachaGetState(uid?: string | null): Promise<GachaWorkspaceState> {
  if (!isTauriEnv()) return structuredClone(PREVIEW_GACHA_STATE);
  return invoke<GachaWorkspaceState>('gacha_get_state', { uid: uid ?? null });
}

export async function gachaSwitchProfile(uid: string): Promise<GachaWorkspaceState> {
  if (!isTauriEnv()) return structuredClone(PREVIEW_GACHA_STATE);
  return invoke<GachaWorkspaceState>('gacha_switch_profile', { uid });
}

export async function gachaDeleteProfile(uid: string): Promise<GachaWorkspaceState> {
  if (!isTauriEnv()) return structuredClone(PREVIEW_GACHA_STATE);
  return invoke<GachaWorkspaceState>('gacha_delete_profile', { uid });
}

export async function gachaSync(params: {
  source: 'miyoushe' | 'cache' | 'url';
  accountId?: string | null;
  rawUrl?: string | null;
  fullRefresh?: boolean;
}): Promise<GachaSyncResult> {
  if (!isTauriEnv()) {
    throw new Error('浏览器预览模式下不请求真实抽卡记录，请使用 Tauri 桌面端。');
  }
  return invoke<GachaSyncResult>('gacha_sync', {
    source: params.source,
    accountId: params.accountId ?? null,
    rawUrl: params.rawUrl ?? null,
    fullRefresh: params.fullRefresh ?? false,
  });
}

export async function gachaCancelSync(): Promise<boolean> {
  if (!isTauriEnv()) return false;
  return invoke<boolean>('gacha_cancel_sync');
}

export async function gachaQueryRecords(params: {
  uid?: string | null;
  poolType?: string | null;
  rankType?: string | null;
  search?: string | null;
  page?: number;
  pageSize?: number;
}): Promise<GachaRecordsPage> {
  if (!isTauriEnv()) {
    const filtered = PREVIEW_GACHA_ROWS.filter((r) => {
      if (params.poolType && params.poolType !== 'all' && r.uigfGachaType !== params.poolType) {
        return false;
      }
      if (params.rankType && params.rankType !== 'all' && r.rankType !== params.rankType) {
        return false;
      }
      if (params.search && params.search.trim()) {
        const q = params.search.trim().toLowerCase();
        if (!r.name.toLowerCase().includes(q) && !r.itemType.toLowerCase().includes(q)) {
          return false;
        }
      }
      return true;
    });
    return {
      total: filtered.length,
      page: params.page ?? 1,
      pageSize: params.pageSize ?? 50,
      items: filtered,
    };
  }
  return invoke<GachaRecordsPage>('gacha_query_records', {
    uid: params.uid ?? null,
    poolType: params.poolType ?? null,
    rankType: params.rankType ?? null,
    search: params.search ?? null,
    page: params.page ?? 1,
    pageSize: params.pageSize ?? 50,
  });
}

export async function gachaImportUigf(path: string): Promise<GachaImportResult> {
  if (!isTauriEnv()) {
    throw new Error('预览模式下不支持导入本地文件');
  }
  return invoke<GachaImportResult>('gacha_import_uigf', { path });
}

export async function gachaExportUigf(uid: string | null | undefined, path: string): Promise<string> {
  if (!isTauriEnv()) {
    throw new Error('预览模式下不支持导出本地文件');
  }
  return invoke<string>('gacha_export_uigf', { uid: uid ?? null, path });
}

export async function onGachaProgress(
  handler: (event: GachaSyncProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<GachaSyncProgressEvent>('spindle://gacha-progress', (e) => handler(e.payload));
}

let previewAgentConfig: AgentConfigView = {
  activeProviderId: 'openai-compat',
  providers: [
    {
      id: 'openai-compat',
      name: 'OpenAI 兼容 / DeepSeek',
      kind: 'openai_compat',
      baseUrl: 'https://api.deepseek.com/v1',
      model: 'deepseek-chat',
      hasApiKey: false,
      apiKeyMasked: '',
      temperature: 0.7,
      maxTokens: 2048,
      enabled: true,
    },
    {
      id: 'anthropic',
      name: 'Anthropic Claude',
      kind: 'anthropic',
      baseUrl: 'https://api.anthropic.com',
      model: 'claude-sonnet-4-20250514',
      hasApiKey: false,
      apiKeyMasked: '',
      temperature: 0.7,
      maxTokens: 2048,
      enabled: true,
    },
    {
      id: 'gemini',
      name: 'Google Gemini',
      kind: 'gemini',
      baseUrl: 'https://generativelanguage.googleapis.com',
      model: 'gemini-2.5-flash',
      hasApiKey: false,
      apiKeyMasked: '',
      temperature: 0.7,
      maxTokens: 2048,
      enabled: true,
    },
    {
      id: 'ollama',
      name: '本地 Ollama',
      kind: 'ollama',
      baseUrl: 'http://127.0.0.1:11434',
      model: 'qwen2.5:7b',
      hasApiKey: false,
      apiKeyMasked: '',
      temperature: 0.7,
      maxTokens: 2048,
      enabled: true,
    },
  ],
  systemPrompt: '你是 Spindle Launcher 内置的原神桌面助手。',
  knowledgeDirs: [],
  allowWebKnowledge: true,
  approvalPolicy: 'ask_mutating',
  maxToolSteps: 8,
  storageWarning: null,
};

let previewAutomations: AgentAutomationRule[] = [
  {
    id: 'daily_mys_signin',
    name: '每日米游社自动签到',
    kind: 'daily_mys_sign_in',
    enabled: false,
    scheduleHhmm: '09:00',
    intervalMins: 60,
    resinThreshold: 180,
    cooldownMins: 120,
    accountId: null,
    prompt: '',
    lastRunMs: 0,
    lastTriggeredDate: null,
    lastAlertMs: 0,
    lastStatus: null,
  },
  {
    id: 'resin_threshold_alert',
    name: '原粹树脂溢出提醒',
    kind: 'resin_threshold_alert',
    enabled: false,
    scheduleHhmm: '09:00',
    intervalMins: 30,
    resinThreshold: 180,
    cooldownMins: 120,
    accountId: null,
    prompt: '',
    lastRunMs: 0,
    lastTriggeredDate: null,
    lastAlertMs: 0,
    lastStatus: null,
  },
  {
    id: 'post_game_exit_gacha_sync',
    name: '退出游戏后自动同步抽卡',
    kind: 'post_game_exit_gacha_sync',
    enabled: false,
    scheduleHhmm: '09:00',
    intervalMins: 30,
    resinThreshold: 180,
    cooldownMins: 120,
    accountId: null,
    prompt: '',
    lastRunMs: 0,
    lastTriggeredDate: null,
    lastAlertMs: 0,
    lastStatus: null,
  },
  {
    id: 'scheduled_agent_brief',
    name: '定时 AI 每日简报',
    kind: 'scheduled_agent_brief',
    enabled: false,
    scheduleHhmm: '12:00',
    intervalMins: 60,
    resinThreshold: 180,
    cooldownMins: 120,
    accountId: null,
    prompt: '请用 3-4 条要点总结今天的原粹树脂、委托状态与建议。',
    lastRunMs: 0,
    lastTriggeredDate: null,
    lastAlertMs: 0,
    lastStatus: null,
  },
];

export async function agentGetConfig(): Promise<AgentConfigView> {
  if (!isTauriEnv()) return structuredClone(previewAgentConfig);
  return invoke<AgentConfigView>('agent_get_config');
}

export async function agentSaveConfig(input: AgentConfigSaveInput): Promise<AgentConfigView> {
  if (!isTauriEnv()) {
    previewAgentConfig = {
      ...previewAgentConfig,
      activeProviderId: input.activeProviderId,
      systemPrompt: input.systemPrompt ?? previewAgentConfig.systemPrompt,
      knowledgeDirs: input.knowledgeDirs,
      allowWebKnowledge: input.allowWebKnowledge,
      approvalPolicy: input.approvalPolicy,
      maxToolSteps: input.maxToolSteps,
      providers: input.providers.map((p) => {
        const old = previewAgentConfig.providers.find((x) => x.id === p.id);
        const hasKey = p.clearApiKey
          ? false
          : Boolean((p.apiKey && p.apiKey.trim()) || old?.hasApiKey);
        return {
          id: p.id,
          name: p.name,
          kind: p.kind,
          baseUrl: p.baseUrl,
          model: p.model,
          hasApiKey: hasKey,
          apiKeyMasked: hasKey ? 'sk-***demo' : '',
          temperature: p.temperature,
          maxTokens: p.maxTokens,
          enabled: p.enabled,
        };
      }),
    };
    return structuredClone(previewAgentConfig);
  }
  return invoke<AgentConfigView>('agent_save_config', { input });
}

export async function agentTestProvider(
  input: AgentProviderSaveInput,
): Promise<AgentProviderTestResult> {
  if (!isTauriEnv()) {
    return {
      ok: true,
      message: '预览模式：已模拟模型连通性检查通过',
      latencyMs: 88,
      availableModels: input.kind === 'ollama' ? ['qwen2.5:7b', 'deepseek-r1:8b'] : [],
    };
  }
  return invoke<AgentProviderTestResult>('agent_test_provider', { input });
}

export async function agentListSessions(): Promise<AgentSessionSummary[]> {
  if (!isTauriEnv()) return [];
  return invoke<AgentSessionSummary[]>('agent_list_sessions');
}

export async function agentGetSession(sessionId: string): Promise<AgentSession> {
  if (!isTauriEnv()) {
    return {
      id: sessionId,
      title: '预览对话',
      createdAtMs: Date.now(),
      updatedAtMs: Date.now(),
      messages: [],
      reasoningEffort: 'medium',
    };
  }
  return invoke<AgentSession>('agent_get_session', { sessionId });
}

export async function agentCreateSession(
  title?: string | null,
  reasoningEffort: AgentReasoningEffort = 'medium',
): Promise<AgentSession> {
  if (!isTauriEnv()) {
    return {
      id: `s_preview_${Date.now()}`,
      title: title || '新会话',
      createdAtMs: Date.now(),
      updatedAtMs: Date.now(),
      messages: [],
      reasoningEffort,
    };
  }
  return invoke<AgentSession>('agent_create_session', {
    title: title ?? null,
    reasoningEffort,
  });
}

export async function agentRenameSession(
  sessionId: string,
  title: string,
): Promise<AgentSession> {
  if (!isTauriEnv()) {
    const now = Date.now();
    return {
      id: sessionId,
      title,
      createdAtMs: now,
      updatedAtMs: now,
      messages: [],
      reasoningEffort: 'medium',
    };
  }
  return invoke<AgentSession>('agent_rename_session', { sessionId, title });
}

export async function agentSetReasoningEffort(
  sessionId: string,
  effort: AgentReasoningEffort,
): Promise<AgentSession> {
  if (!isTauriEnv()) {
    const now = Date.now();
    return {
      id: sessionId,
      title: '预览对话',
      createdAtMs: now,
      updatedAtMs: now,
      messages: [],
      reasoningEffort: effort,
    };
  }
  return invoke<AgentSession>('agent_set_reasoning_effort', { sessionId, effort });
}

export async function agentDeleteSession(sessionId: string): Promise<boolean> {
  if (!isTauriEnv()) return true;
  return invoke<boolean>('agent_delete_session', { sessionId });
}

export async function agentSendMessage(params: {
  sessionId: string;
  runId: string;
  message: string;
  providerId?: string | null;
  reasoningEffort?: AgentReasoningEffort | null;
}): Promise<AgentStoredMessage> {
  if (!isTauriEnv()) {
    throw new Error('浏览器预览模式下不调用外部大模型 API，请在 Tauri 桌面端使用。');
  }
  return invoke<AgentStoredMessage>('agent_send_message', {
    sessionId: params.sessionId,
    runId: params.runId,
    message: params.message,
    providerId: params.providerId ?? null,
    reasoningEffort: params.reasoningEffort ?? null,
  });
}

export async function agentCancelRun(runId: string): Promise<boolean> {
  if (!isTauriEnv()) return false;
  return invoke<boolean>('agent_cancel_run', { runId });
}

export async function agentRespondApproval(
  approvalId: string,
  approved: boolean,
  rememberForSession: boolean,
): Promise<boolean> {
  if (!isTauriEnv()) return false;
  return invoke<boolean>('agent_respond_approval', {
    approvalId,
    approved,
    rememberForSession,
  });
}

export async function agentListAutomations(): Promise<AgentAutomationRule[]> {
  if (!isTauriEnv()) return structuredClone(previewAutomations);
  return invoke<AgentAutomationRule[]>('agent_list_automations');
}

export async function agentSaveAutomation(
  rule: AgentAutomationRule,
): Promise<AgentAutomationRule> {
  if (!isTauriEnv()) {
    previewAutomations = previewAutomations.map((r) => (r.id === rule.id ? rule : r));
    return structuredClone(rule);
  }
  return invoke<AgentAutomationRule>('agent_save_automation', { rule });
}

export async function agentRunAutomationNow(ruleId: string): Promise<AgentAutomationLogEntry> {
  if (!isTauriEnv()) {
    return {
      timestampMs: Date.now(),
      ruleId,
      ruleName: previewAutomations.find((r) => r.id === ruleId)?.name ?? ruleId,
      ok: true,
      summary: '预览模式：已模拟执行自动化任务',
    };
  }
  return invoke<AgentAutomationLogEntry>('agent_run_automation_now', { ruleId });
}

export async function agentGetAutomationLogs(): Promise<AgentAutomationLogEntry[]> {
  if (!isTauriEnv()) return [];
  return invoke<AgentAutomationLogEntry[]>('agent_get_automation_logs');
}

export async function onAgentStream(
  handler: (event: AgentStreamEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<AgentStreamEvent>('spindle://agent-stream', (e) => handler(e.payload));
}

export async function onAgentEvent(
  handler: (event: AgentAutomationNotification) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<AgentAutomationNotification>('spindle://agent-event', (e) => handler(e.payload));
}

const PREVIEW_MOD_MARKET: ModMarketCatalog = {
  schemaVersion: 1,
  generatedAt: new Date().toISOString(),
  repoUrl: 'https://github.com/Spindle-Genshin/Spindle-Mods',
  indexUrl: 'https://raw.githubusercontent.com/Spindle-Genshin/Spindle-Mods/master/index.json',
  fetchedAtMs: Date.now(),
  fromCache: false,
  mods: [
    {
      id: 'spindle.sample.fps_unlock',
      version: '0.1.0',
      title: '帧率 · 视野 · 大招',
      description: '调整目标帧率、视野角度（FOV）与大招动画镜头，写入 fps_unlock.txt 并热重载。',
      directory: 'mods/fps_unlock',
      dirName: 'fps_unlock',
      entry: 'fps_unlock.dll',
      dependencies: { spindle: '>=0.1.0', genshin: '7.3.*' },
      manifest: 'mods/fps_unlock/spindle.mod.json',
      ui: 'mods/fps_unlock/spindle.ui.json',
      fileCount: 3,
      totalSize: 211_823,
      files: [],
      installed: true,
      installedVersion: '0.1.0',
      installedDir: 'D:\\Spindle\\dist\\mods\\fps_unlock',
      updateAvailable: false,
      localFilesVerified: true,
    },
    {
      id: 'fsr_bridge',
      version: '0.1.0',
      title: 'FSR Bridge',
      description: 'Genshin FSR Bridge 超分/帧生成宿主；修改 fsr_bridge.txt 后重启游戏生效。',
      directory: 'mods/fsr_bridge',
      dirName: 'fsr_bridge',
      entry: 'fsr_bridge.dll',
      dependencies: { spindle: '>=0.1.0', genshin: '7.3.*' },
      manifest: 'mods/fsr_bridge/spindle.mod.json',
      ui: 'mods/fsr_bridge/spindle.ui.json',
      fileCount: 10,
      totalSize: 60_202_267,
      files: [],
      installed: false,
      installedVersion: null,
      installedDir: null,
      updateAvailable: false,
      localFilesVerified: false,
    },
  ],
};

export async function modMarketFetch(forceRefresh = false): Promise<ModMarketCatalog> {
  if (!isTauriEnv()) {
    void forceRefresh;
    return structuredClone(PREVIEW_MOD_MARKET);
  }
  return invoke<ModMarketCatalog>('mod_market_fetch', { forceRefresh });
}

export async function modMarketInstall(modId: string): Promise<ModMarketInstallResult> {
  if (!isTauriEnv()) {
    throw new Error('预览模式下不执行模组下载与安装，请在桌面启动器中操作。');
  }
  return invoke<ModMarketInstallResult>('mod_market_install', { modId });
}

export async function modMarketUninstall(modId: string): Promise<WorkspaceSnapshot> {
  if (!isTauriEnv()) {
    previewState = {
      ...previewState,
      mods: previewState.mods.filter((m) => m.id !== modId),
    };
    return structuredClone(previewState);
  }
  return invoke<WorkspaceSnapshot>('mod_market_uninstall', { modId });
}

export async function onModMarketProgress(
  handler: (event: ModMarketProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<ModMarketProgressEvent>('spindle://mod-market-progress', (e) => handler(e.payload));
}

export async function downloadRuntime(customUrl?: string | null): Promise<RuntimeInstallResult> {
  if (!isTauriEnv()) {
    throw new Error('预览模式下不执行 Runtime 下载，请在桌面启动器中操作。');
  }
  return invoke<RuntimeInstallResult>('runtime_download', { customUrl: customUrl ?? null });
}

export async function cancelRuntimeDownload(): Promise<boolean> {
  if (!isTauriEnv()) return false;
  return invoke<boolean>('runtime_cancel_download');
}

export async function getRuntimeDownloadProgress(): Promise<RuntimeDownloadProgressEvent | null> {
  if (!isTauriEnv()) return null;
  return invoke<RuntimeDownloadProgressEvent | null>('runtime_download_progress');
}

export async function onRuntimeDownloadProgress(
  handler: (event: RuntimeDownloadProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<RuntimeDownloadProgressEvent>('spindle://runtime-download-progress', (e) =>
    handler(e.payload),
  );
}

export async function updaterCheck(): Promise<UpdateCheckResult> {
  if (!isTauriEnv()) {
    return {
      checkedAtMs: Date.now(),
      currentVersion: '0.1.1',
      installMode: 'dev',
      launcherUpdateAvailable: false,
      launcherLatestTag: 'launcher-v0.1.1',
      launcherLatestVersion: '0.1.1',
      launcherReleaseUrl: 'https://github.com/Spindle-Genshin/Spindle/releases/tag/launcher-v0.1.1',
      launcherAssetName: null,
      launcherDownloadUrl: null,
      launcherSha256: null,
      launcherPublishedAt: null,
      launcherNotes: null,
      runtimeInstalled: true,
      runtimeCurrentTag: 'runtime-v0.1.1',
      runtimeLatestTag: 'runtime-v0.1.1',
      runtimeUpdateAvailable: false,
      warning: null,
    };
  }
  return invoke<UpdateCheckResult>('updater_check');
}

export async function updaterApplyLauncher(params?: {
  downloadUrl?: string | null;
  assetName?: string | null;
  expectedSha256?: string | null;
  releaseTag?: string | null;
}): Promise<string> {
  if (!isTauriEnv()) {
    throw new Error('预览模式下不执行启动器更新，请在桌面启动器中操作。');
  }
  return invoke<string>('updater_apply_launcher', {
    downloadUrl: params?.downloadUrl ?? null,
    assetName: params?.assetName ?? null,
    expectedSha256: params?.expectedSha256 ?? null,
    releaseTag: params?.releaseTag ?? null,
  });
}

export async function updaterCancel(): Promise<boolean> {
  if (!isTauriEnv()) return false;
  return invoke<boolean>('updater_cancel');
}

export async function updaterProgress(): Promise<AppUpdateProgressEvent | null> {
  if (!isTauriEnv()) return null;
  return invoke<AppUpdateProgressEvent | null>('updater_progress');
}

export async function onAppUpdateProgress(
  handler: (event: AppUpdateProgressEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriEnv()) return () => {};
  return listen<AppUpdateProgressEvent>('spindle://app-update-progress', (e) =>
    handler(e.payload),
  );
}
