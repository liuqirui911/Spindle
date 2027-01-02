export type PageId = 'home' | 'server' | 'mods' | 'miyoushe' | 'gacha' | 'agent' | 'diagnostics' | 'settings';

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
  language: string;
  modMarketIndexUrl?: string | null;
  runtimeDownloadUrl?: string | null;
  autoCheckUpdates?: boolean;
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

export interface ModUiFieldLocaleOverride {
  label?: string | null;
  hint?: string | null;
}

export interface ModUiLocaleOverride {
  title?: string | null;
  description?: string | null;
  fields?: Record<string, ModUiFieldLocaleOverride>;
}

export interface ModUiSchema {
  schemaVersion: number;
  order: number;
  title: string;
  description: string;
  configFile: string;
  scroll?: boolean | null;
  fields: ModUiField[];
  i18n?: Record<string, ModUiLocaleOverride>;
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

export interface ModMarketFileEntry {
  path: string;
  size: number;
  sha256: string;
}

export interface ModMarketItem {
  id: string;
  version: string;
  title: string;
  description: string;
  directory: string;
  dirName: string;
  entry: string;
  dependencies: Record<string, string>;
  manifest: string;
  ui: string | null;
  fileCount: number;
  totalSize: number;
  files: ModMarketFileEntry[];
  installed: boolean;
  installedVersion: string | null;
  installedDir: string | null;
  updateAvailable: boolean;
  localFilesVerified: boolean;
}

export interface ModMarketCatalog {
  schemaVersion: number;
  generatedAt: string;
  repoUrl: string;
  indexUrl: string;
  fetchedAtMs: number;
  fromCache: boolean;
  mods: ModMarketItem[];
}

export interface ModMarketProgressEvent {
  modId: string;
  phase: 'verifying' | 'downloading' | 'installing' | 'done' | 'error' | string;
  fileIndex: number;
  fileCount: number;
  currentFile: string;
  bytesDownloaded: number;
  bytesTotal: number;
  message: string;
}

export interface ModMarketInstallResult {
  modId: string;
  dirName: string;
  version: string;
  installedFiles: number;
  reusedFiles: number;
  totalBytes: number;
  workspace: WorkspaceSnapshot;
}

export interface LoaderUiConfig {
  configPath: string | null;
  configExists: boolean;
  toggle: string;
  scale: number;
  hideUid: boolean;
  language: string;
}

export interface MappingVersionInfo {
  version: string;
  module: string;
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

export interface RuntimeInstalledMeta {
  releaseTag: string;
  assetName: string;
  assetSha256: string | null;
  installedAtMs: number;
  sourceUrl: string;
}

export interface RuntimeDownloadProgressEvent {
  phase: 'resolving' | 'downloading' | 'extracting' | 'done' | 'cancelled' | 'error' | string;
  message: string;
  bytesDownloaded: number;
  bytesTotal: number;
  percent: number;
  timestampMs: number;
}

export interface RuntimeInstallResult {
  runtimeDir: string;
  meta: RuntimeInstalledMeta;
  preservedExtraMods: string[];
  workspace: WorkspaceSnapshot;
}

export interface WorkspaceSnapshot {
  runtimeRoot: string | null;
  runtimeRootSource: string;
  managedRuntimeDir: string | null;
  appConfigDir: string | null;
  logsDir: string | null;
  runtimeMeta: RuntimeInstalledMeta | null;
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
  serverState: ServerState | null;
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

export interface MysRoleSummary {
  region: string;
  regionName: string;
  nickname: string;
  level: number;
  gameUidMasked: string;
}

export interface MysWidgetSummary {
  currentResin: number;
  maxResin: number;
  resinRecoveryTime: string;
  finishedTaskNum: number;
  totalTaskNum: number;
  isExtraTaskRewardReceived: boolean;
  currentHomeCoin: number;
  maxHomeCoin: number;
  currentExpeditionNum: number;
  maxExpeditionNum: number;
}

export interface MysSavedAccountItem {
  id: string;
  uidMasked: string;
  accountName: string;
  displayLabel: string;
  roleHint: string | null;
  hasWebTokens: boolean;
  hasGameLogin: boolean;
  gameLoginMatchesCurrent: boolean;
  isActive: boolean;
  addedAtMs: number;
}

export interface MysAccountDetail {
  id: string;
  uidMasked: string;
  accountName: string;
  hasWebTokens: boolean;
  hasGameLogin: boolean;
  gameLoginMatchesCurrent: boolean;
  gameLoginBoundAtMs: number | null;
  isSignedToday: boolean | null;
  roles: MysRoleSummary[];
  widget: MysWidgetSummary | null;
  warning: string | null;
  refreshedAtMs: number | null;
}

export interface MysWorkspaceState {
  activeAccountId: string | null;
  accounts: MysSavedAccountItem[];
  activeDetail: MysAccountDetail | null;
  currentGameLoginPresent: boolean;
  storeWarning: string | null;
}

export interface MysQrStartResponse {
  ticket: string;
  qrSvgDataUrl: string;
  expiresInSecs: number;
}

export interface MysQrPollResponse {
  status: 'created' | 'scanned' | 'confirmed' | 'expired' | string;
  workspace: MysWorkspaceState | null;
  addedAccountId: string | null;
}

export interface MysAutoLoginEvent {
  accountId: string;
  phase: 'watching' | 'qr_confirmed' | 'bound' | 'timeout' | 'error' | string;
  message: string;
}

export interface GachaProfileSummary {
  uid: string;
  region: string;
  nickname: string;
  totalPulls: number;
  updatedAtMs: number;
  isActive: boolean;
}

export interface GachaFiveStarItem {
  id: string;
  time: string;
  name: string;
  itemType: string;
  gachaType: string;
  pity: number;
  tag: 'up' | 'lost' | 'guaranteed' | '' | string;
}

export interface GachaPoolStats {
  poolType: string;
  poolName: string;
  hardPity: number;
  softPity: number;
  total: number;
  primogems: number;
  currentPity5: number;
  currentPity4: number;
  count5: number;
  count4: number;
  count3: number;
  rate5: number;
  rate4: number;
  avgPity5: number | null;
  avgUpPity5: number | null;
  win5050Count: number;
  lose5050Count: number;
  win5050Rate: number | null;
  fiveStars: GachaFiveStarItem[];
}

export interface GachaOverallStats {
  totalPulls: number;
  totalPrimogems: number;
  totalFiveStars: number;
  totalFourStars: number;
  firstTime: string | null;
  lastTime: string | null;
}

export interface GachaWorkspaceState {
  activeUid: string | null;
  profiles: GachaProfileSummary[];
  overall: GachaOverallStats;
  pools: GachaPoolStats[];
  hasGameCache: boolean;
  cachePathHint: string | null;
  storageWarning: string | null;
}

export interface GachaRecordRow {
  id: string;
  time: string;
  name: string;
  itemType: string;
  rankType: string;
  gachaType: string;
  uigfGachaType: string;
  pity: number | null;
  tag: string | null;
}

export interface GachaRecordsPage {
  total: number;
  page: number;
  pageSize: number;
  items: GachaRecordRow[];
}

export interface GachaSyncProgressEvent {
  active: boolean;
  phase: 'auth' | 'cache' | 'fetching' | 'done' | 'cancelled' | 'error' | string;
  poolType: string;
  poolName: string;
  page: number;
  fetchedInPool: number;
  totalFetched: number;
  message: string;
}

export interface GachaSyncResult {
  uid: string;
  addedCount: number;
  totalCount: number;
  cancelled: boolean;
  workspace: GachaWorkspaceState;
}

export interface GachaImportResult {
  importedUids: string[];
  addedCount: number;
  totalCount: number;
  workspace: GachaWorkspaceState;
}

export type AgentProviderKind = 'openai_compat' | 'anthropic' | 'gemini' | 'ollama';

export type AgentApprovalPolicy = 'ask_mutating' | 'auto_mutating' | 'ask_all_writes';

export type AgentToolRisk = 'read_only' | 'mutating' | 'action';

export interface AgentProviderSummary {
  id: string;
  name: string;
  kind: AgentProviderKind;
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  apiKeyMasked: string;
  temperature: number;
  maxTokens: number;
  enabled: boolean;
}

export interface AgentProviderSaveInput {
  id: string;
  name: string;
  kind: AgentProviderKind;
  baseUrl: string;
  model: string;
  apiKey?: string | null;
  clearApiKey?: boolean;
  temperature: number;
  maxTokens: number;
  enabled: boolean;
}

export interface AgentConfigView {
  activeProviderId: string;
  providers: AgentProviderSummary[];
  systemPrompt: string;
  knowledgeDirs: string[];
  allowWebKnowledge: boolean;
  approvalPolicy: AgentApprovalPolicy;
  maxToolSteps: number;
  storageWarning: string | null;
}

export interface AgentConfigSaveInput {
  activeProviderId: string;
  providers: AgentProviderSaveInput[];
  systemPrompt?: string | null;
  knowledgeDirs: string[];
  allowWebKnowledge: boolean;
  approvalPolicy: AgentApprovalPolicy;
  maxToolSteps: number;
}

export interface AgentProviderTestResult {
  ok: boolean;
  message: string;
  latencyMs: number;
  availableModels: string[];
}

export interface AgentToolTraceItem {
  id: string;
  name: string;
  arguments: Record<string, unknown>;
  summary?: string | null;
  result?: unknown;
  ok?: boolean | null;
}

export interface AgentStoredMessage {
  id: string;
  role: 'system' | 'user' | 'assistant' | 'tool' | string;
  content: string;
  reasoning: string;
  toolTraces: AgentToolTraceItem[];
  createdAtMs: number;
}

export interface AgentSessionSummary {
  id: string;
  title: string;
  messageCount: number;
  updatedAtMs: number;
}

export type AgentReasoningEffort = 'low' | 'medium' | 'high' | 'xhigh';

export interface AgentSession {
  id: string;
  title: string;
  createdAtMs: number;
  updatedAtMs: number;
  messages: AgentStoredMessage[];
  reasoningEffort: AgentReasoningEffort;
}

export interface AgentStreamEvent {
  runId: string;
  sessionId: string;
  kind:
    | 'delta'
    | 'reasoning'
    | 'tool_call'
    | 'tool_approval_required'
    | 'tool_result'
    | 'done'
    | 'cancelled'
    | 'error'
    | string;
  text?: string | null;
  toolCallId?: string | null;
  toolName?: string | null;
  toolArgs?: Record<string, unknown> | null;
  toolResult?: unknown;
  toolOk?: boolean | null;
  approvalId?: string | null;
  risk?: AgentToolRisk | null;
  summary?: string | null;
  error?: string | null;
}

export type AgentAutomationKind =
  | 'daily_mys_sign_in'
  | 'resin_threshold_alert'
  | 'post_game_exit_gacha_sync'
  | 'scheduled_agent_brief';

export interface AgentAutomationRule {
  id: string;
  name: string;
  kind: AgentAutomationKind;
  enabled: boolean;
  scheduleHhmm: string;
  intervalMins: number;
  resinThreshold: number;
  cooldownMins: number;
  accountId?: string | null;
  prompt: string;
  lastRunMs: number;
  lastTriggeredDate?: string | null;
  lastAlertMs: number;
  lastStatus?: string | null;
}

export interface AgentAutomationLogEntry {
  timestampMs: number;
  ruleId: string;
  ruleName: string;
  ok: boolean;
  summary: string;
}

export interface AgentAutomationNotification {
  ruleId: string;
  title: string;
  message: string;
  tone: 'info' | 'ok' | 'warn' | 'error' | string;
}

export interface ServerSchemeInfo {
  id: 'cn' | 'bili' | 'os' | string;
  label: string;
  description: string;
  exeName: string;
  dataDir: string;
  channel: number;
  subChannel: number;
  cps: string;
  extraSdk: boolean;
}

export interface ServerState {
  gameDir: string;
  detected: boolean;
  current: string;
  currentLabel: string;
  gameExe: string | null;
  gameVersion: string | null;
  channel: number | null;
  subChannel: number | null;
  cps: string | null;
  configExists: boolean;
  sdkInstalled: boolean;
  sdkEntries: number;
  installedLanguages: string[];
  pendingRecovery: boolean;
  blockers: string[];
  warnings: string[];
  schemes: ServerSchemeInfo[];
}

export interface PreviewChange {
  path: string;
  kind: 'changed' | 'added' | string;
  size: number;
  downloadBytes: number;
}

export interface SwitchPreview {
  gameDir: string;
  from: string;
  to: string;
  sourceTag: string;
  targetTag: string;
  upToDate: boolean;
  needBranchConversion: boolean;
  totalTargetFiles: number;
  unchangedFiles: number;
  changedFiles: number;
  addedFiles: number;
  removedFiles: number;
  downloadChunks: number;
  downloadBytes: number;
  reusedChunks: number;
  reusedBytes: number;
  stageBytes: number;
  metadataDownloadBytes: number;
  sdkAction: 'install' | 'remove' | 'keep' | 'none' | string;
  sdkVersion: string | null;
  sdkDownloadBytes: number;
  totalDownloadBytes: number;
  warnings: string[];
  blockers: string[];
  topChanges: PreviewChange[];
}

export interface SwitchResult {
  state: ServerState;
  from: string;
  to: string;
  branchConverted: boolean;
  sdkAction: string;
  downloadedBytes: number;
  durationMs: number;
  warnings: string[];
}

export interface ServerProgressEvent {
  phase: string;
  message: string;
  currentItem: string;
  downloadedBytes: number;
  totalDownloadBytes: number;
  completedUnits: number;
  totalUnits: number;
  percent: number;
  timestampMs: number;
}

export interface UpdateCheckResult {
  checkedAtMs: number;
  currentVersion: string;
  installMode: 'installer' | 'portable' | 'dev' | string;
  launcherUpdateAvailable: boolean;
  launcherLatestTag: string | null;
  launcherLatestVersion: string | null;
  launcherReleaseUrl: string | null;
  launcherAssetName: string | null;
  launcherDownloadUrl: string | null;
  launcherSha256: string | null;
  launcherPublishedAt: string | null;
  launcherNotes: string | null;
  runtimeInstalled: boolean;
  runtimeCurrentTag: string | null;
  runtimeLatestTag: string | null;
  runtimeUpdateAvailable: boolean;
  warning: string | null;
}

export interface AppUpdateProgressEvent {
  active: boolean;
  phase: string;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  message: string;
}
