export type PageId = 'home' | 'mods' | 'diagnostics' | 'settings';

export type BackgroundSource =
  | 'builtin'
  | 'hoyoverse'
  | 'bing'
  | 'local_file'
  | 'local_slideshow';

export interface LauncherPrefs {
  runtimeDir: string | null;
  gameExe: string | null;
  injectEnabled: boolean;
  wallpaperId: string;
  customWallpaperPath: string | null;
  railExpanded: boolean;
  curtainOpacity: 'soft' | 'standard' | 'solid' | string;
  minimizeOnLaunch: boolean;
  timeoutMs: number;
  extraArgs: string;
  backgroundSource: BackgroundSource | string;
  allowVideoBackground: boolean;
  isBingBackgroundEnabled: boolean;
  bingMode: 'official' | 'random' | string;
  bingLocale: string;
  backgroundSlideshowFolder: string | null;
  slideshowIntervalSec: number;
  hoyoverseRegion: 'cn' | 'global' | string;
  hoyoverseLanguage: string;
  customBackgroundApiUrl: string | null;
  hoyoverseSelectedId: string | null;
  backgroundJsonHash: string | null;
  downloadDir: string | null;
  downloadLang: 'zh-cn' | 'en-us' | 'ja-jp' | 'ko-kr' | string;
  downloadConcurrency: number;
}

export interface BingMeta {
  startdate: string;
  title: string;
  copyright: string;
  url: string;
  source: string;
  fetchedAtMs: number;
}

export interface BingBackgroundState {
  currentPath: string | null;
  currentMeta: BingMeta | null;
  hasNextCached: boolean;
  cacheDir: string;
}

export interface HoyoverseBackgroundItem {
  id: string;
  bgType: string;
  imageUrl: string;
  videoUrl: string | null;
  themeUrl: string | null;
  cachedImagePath: string | null;
  cachedVideoPath: string | null;
}

export interface HoyoverseCatalog {
  region: string;
  apiUrl: string;
  jsonHash: string;
  hashChanged: boolean;
  items: HoyoverseBackgroundItem[];
  selectedId: string | null;
  cacheDir: string;
}

export interface LocalMediaItem {
  path: string;
  name: string;
  mediaType: 'image' | 'video' | string;
}

export interface BackgroundCacheStats {
  cacheRoot: string;
  bingBytes: number;
  hoyoverseBytes: number;
}

export interface ModUiField {
  key: string;
  label: string;
  type: 'int' | 'float' | 'bool' | 'key' | 'string' | string;
  min?: number | null;
  max?: number | null;
  step?: number | null;
  default: unknown;
  unit?: string | null;
  hint?: string | null;
  holdMode?: boolean | null;
}

export interface ModUiSchema {
  schemaVersion: number;
  order: number;
  title: string;
  description: string;
  configFile: string;
  scroll?: boolean | null;
  fields: ModUiField[];
}

export interface ModRecord {
  dirName: string;
  id: string;
  version: string;
  entry: string;
  modDir: string;
  dllPath: string;
  dllExists: boolean;
  dllSizeBytes: number;
  dependencies: Record<string, string>;
  uiSchema: ModUiSchema | null;
  configPath: string | null;
  configExists: boolean;
  configValues: Record<string, string>;
}

export interface LoaderUiConfig {
  configPath: string | null;
  configExists: boolean;
  toggle: string;
  scale: number;
  hideUid: boolean;
}

export interface MappingVersionInfo {
  version: string;
  coreJsonPath: string;
  coreExists: boolean;
  targetCount: number;
  prologueCount: number;
  mapPath: string;
  mapExists: boolean;
  mapSizeBytes: number;
  sidecarExists: boolean;
  sidecarHash: string | null;
}

export interface MapVerifyResult {
  version: string;
  ok: boolean;
  actualHash: string;
  expectedHash: string | null;
  message: string;
}

export interface PreflightItem {
  id: string;
  label: string;
  status: 'ok' | 'warn' | 'error' | string;
  detail: string;
  path: string | null;
}

export interface LaunchProgressEvent {
  state: string;
  stage: string;
  index: number;
  total: number;
  percent: number;
  message: string;
  timestampMs: number;
}

export interface LaunchResultMod {
  id: string;
  version: string;
  order: number;
  dll: string;
  hasClient: boolean;
}

export interface LaunchResultAdapter {
  id: string;
  version: string;
  gameVersion: string;
}

export interface LaunchResultSummary {
  ok: boolean;
  status: string;
  stage: string;
  statusCode: number;
  runtimeStatusCode: number | null;
  message: string;
  pid: number;
  gameVersion: string;
  loadedMods: number;
  resumed: boolean;
  targetTerminated: boolean;
  resultTimestampMs: number | null;
  adapter: LaunchResultAdapter | null;
  mods: LaunchResultMod[];
  rawJson: string;
}

export interface LaunchFinishedEvent {
  mode: 'inject' | 'pure' | string;
  ok: boolean;
  exitCode: number;
  compactMessage: string;
  result: LaunchResultSummary | null;
}

export interface WorkspaceSnapshot {
  runtimeRoot: string | null;
  runtimeRootSource: string;
  gameExe: string | null;
  gameExeSource: string;
  gameRunningPids: number[];
  activeMappingVersion: string | null;
  mappings: MappingVersionInfo[];
  mods: ModRecord[];
  loaderUi: LoaderUiConfig;
  preflight: PreflightItem[];
  lastResult: LaunchResultSummary | null;
  lastRequestRaw: string | null;
  recentLogLines: string[];
  prefs: LauncherPrefs;
}

export interface LogFileEntry {
  name: string;
  path: string;
  sizeBytes: number;
  modifiedMs: number;
  isArchive: boolean;
}

export interface ToastMessage {
  id: number;
  title: string;
  message?: string;
  tone: 'info' | 'ok' | 'warn' | 'error';
}

export interface SophonManifestSummary {
  matchingField: string;
  categoryName: string;
  manifestId: string;
  manifestChecksum: string;
  fileCount: number;
  chunkCount: number;
  compressedSize: number;
  uncompressedSize: number;
}

export interface SophonBuildInfo {
  buildId: string;
  tag: string;
  localVersion: string | null;
  manifests: SophonManifestSummary[];
}

export type DownloadMode = 'fast' | 'game' | 'lang' | 'verify';

export interface DownloadRequest {
  targetDir: string;
  mode: DownloadMode | string;
  lang: string;
  concurrency?: number;
}

export interface DownloadProgressEvent {
  active: boolean;
  phase: 'fetching_manifest' | 'checking' | 'downloading' | 'done' | 'cancelled' | 'error' | string;
  mode: string;
  targetDir: string;
  version: string | null;
  downloadedBytes: number;
  totalDownloadBytes: number;
  verifiedBytes: number;
  totalUncompressedBytes: number;
  filesDone: number;
  filesTotal: number;
  filesSkipped: number;
  filesMismatched: number;
  chunksDone: number;
  chunksTotal: number;
  speedBytesPerSec: number;
  currentItem: string;
  message: string;
  error: string | null;
  timestampMs: number;
}

export type MiyousheNewsCategory = 'activity' | 'announce' | 'info';

export interface MiyousheNewsItem {
  postId: string;
  subject: string;
  createdAt: number;
  dateLabel: string;
  url: string;
  cover: string | null;
  category: MiyousheNewsCategory | string;
}

export interface MiyousheNewsFeed {
  activity: MiyousheNewsItem[];
  announce: MiyousheNewsItem[];
  info: MiyousheNewsItem[];
  fetchedAtMs: number;
  sourceUrl: string;
  fromCache: boolean;
}

export interface GameScanCandidate {
  path: string;
  hasGameData: boolean;
  source: 'ntfs_mft' | 'pruned_walk' | string;
}

export interface GameScanResult {
  candidates: GameScanCandidate[];
  method: 'ntfs_mft' | 'hybrid' | 'pruned_walk' | string;
  elapsedMs: number;
  drivesMft: string[];
  drivesFallback: string[];
  uacCancelled: boolean;
  elevated: boolean;
}
