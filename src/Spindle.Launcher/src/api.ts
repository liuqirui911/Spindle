import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import type {
  BackgroundCacheStats,
  BingBackgroundState,
  HoyoverseBackgroundItem,
  HoyoverseCatalog,
  LaunchFinishedEvent,
  LaunchProgressEvent,
  LauncherPrefs,
  LocalMediaItem,
  LogFileEntry,
  MapVerifyResult,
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
  gameExe: 'D:\\Program Files\\miHoYo Launcher\\games\\Genshin Impact Game\\YuanShen.exe',
  gameExeSource: '预览模式',
  gameRunningPids: [],
  activeMappingVersion: '7.3.0',
  mappings: [
    {
      version: '7.3.0',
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
): Promise<WorkspaceSnapshot> {
  if (!isTauriEnv()) {
    previewState = {
      ...previewState,
      loaderUi: { ...previewState.loaderUi, toggle, scale, hideUid },
    };
    return structuredClone(previewState);
  }
  return invoke<WorkspaceSnapshot>('save_loader_config', { toggle, scale, hideUid });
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
    title: '选择 YuanShen.exe',
    multiple: false,
    directory: false,
    filters: [
      { name: 'YuanShen.exe', extensions: ['exe'] },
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
