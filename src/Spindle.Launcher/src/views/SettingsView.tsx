import { useEffect, useState } from 'react';
import { Check, Download, ExternalLink, Film, FolderOpen, RefreshCw, Search, Trash2 } from 'lucide-react';
import { BUILTIN_BACKGROUND } from '../assets/builtinBackground';
import { SpindleMark } from '../components/SpindleMark';
import {
  SUPPORTED_LOCALES,
  normalizeLanguageSetting,
  resolveLocale,
  useI18n,
  type LanguageSetting,
} from '../i18n';
import type {
  AppUpdateProgressEvent,
  BackgroundCacheStats,
  GameScanResult,
  LauncherPrefs,
  RuntimeDownloadProgressEvent,
  UpdateCheckResult,
  WorkspaceSnapshot,
} from '../types';
import { captureSpindleKey } from '../utils/keybind';

interface SettingsViewProps {
  snapshot: WorkspaceSnapshot;
  initialCategory?: string;
  cacheStats: BackgroundCacheStats | null;
  gameScanning: boolean;
  scanResult: GameScanResult | null;
  runtimeDownloading: boolean;
  runtimeProgress: RuntimeDownloadProgressEvent | null;
  updateInfo: UpdateCheckResult | null;
  checkingUpdate: boolean;
  updatingLauncher: boolean;
  updateProgress: AppUpdateProgressEvent | null;
  onUpdatePrefs: (patch: Partial<LauncherPrefs>) => Promise<void>;
  onSaveLoaderConfig: (toggle: string, scale: number, hideUid: boolean, language?: string) => Promise<void>;
  onDownloadRuntime: (customUrl?: string | null) => Promise<void>;
  onCancelRuntimeDownload: () => void;
  onCheckUpdates: (silent?: boolean) => Promise<void>;
  onApplyLauncherUpdate: () => Promise<void>;
  onCancelLauncherUpdate: () => void;
  onOpenExternalUrl: (url: string) => void;
  onPickGameExe: () => void;
  onScanGameExe: () => void;
  onPickLocalFile: () => void;
  onPickSlideshowFolder: () => void;
  onClearBgCache: () => Promise<void>;
  onOpenFolder: (path: string) => void;
  onOpenServer: () => void;
}

type Category = 'paths' | 'loader' | 'launch' | 'appearance' | 'about';

function formatMb(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

export function SettingsView({
  snapshot,
  initialCategory,
  cacheStats,
  gameScanning,
  scanResult,
  runtimeDownloading,
  runtimeProgress,
  updateInfo,
  checkingUpdate,
  updatingLauncher,
  updateProgress,
  onUpdatePrefs,
  onSaveLoaderConfig,
  onDownloadRuntime,
  onCancelRuntimeDownload,
  onCheckUpdates,
  onApplyLauncherUpdate,
  onCancelLauncherUpdate,
  onOpenExternalUrl,
  onPickGameExe,
  onScanGameExe,
  onPickLocalFile,
  onPickSlideshowFolder,
  onClearBgCache,
  onOpenFolder,
  onOpenServer,
}: SettingsViewProps) {
  const { t, setting: langSetting, setSetting: setLangSetting } = useI18n();
  const [category, setCategory] = useState<Category>(() => {
    if (
      initialCategory === 'paths' ||
      initialCategory === 'loader' ||
      initialCategory === 'launch' ||
      initialCategory === 'appearance' ||
      initialCategory === 'about'
    ) {
      return initialCategory;
    }
    return 'paths';
  });

  useEffect(() => {
    if (
      initialCategory === 'paths' ||
      initialCategory === 'loader' ||
      initialCategory === 'launch' ||
      initialCategory === 'appearance' ||
      initialCategory === 'about'
    ) {
      setCategory(initialCategory);
    }
  }, [initialCategory]);
  const systemLocaleName =
    SUPPORTED_LOCALES.find((l) => l.code === resolveLocale('auto'))?.nativeName ?? 'English';

  const handleLanguageChange = async (nextRaw: string) => {
    const next: LanguageSetting = normalizeLanguageSetting(nextRaw);
    setLangSetting(next);
    await onUpdatePrefs({ language: next });
  };
  const [capturing, setCapturing] = useState(false);
  const [extraArgsDraft, setExtraArgsDraft] = useState(snapshot.prefs.extraArgs);
  const [customApiDraft, setCustomApiDraft] = useState(
    snapshot.prefs.customBackgroundApiUrl ?? '',
  );
  const [runtimeUrlDraft, setRuntimeUrlDraft] = useState(
    snapshot.prefs.runtimeDownloadUrl ?? '',
  );

  useEffect(() => {
    setExtraArgsDraft(snapshot.prefs.extraArgs);
  }, [snapshot.prefs.extraArgs]);

  useEffect(() => {
    setCustomApiDraft(snapshot.prefs.customBackgroundApiUrl ?? '');
  }, [snapshot.prefs.customBackgroundApiUrl]);

  useEffect(() => {
    setRuntimeUrlDraft(snapshot.prefs.runtimeDownloadUrl ?? '');
  }, [snapshot.prefs.runtimeDownloadUrl]);

  useEffect(() => {
    if (!capturing) return;
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') {
        setCapturing(false);
        return;
      }
      const mapped = captureSpindleKey(event);
      if (!mapped) return;
      void onSaveLoaderConfig(mapped, snapshot.loaderUi.scale, snapshot.loaderUi.hideUid);
      setCapturing(false);
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [capturing, onSaveLoaderConfig, snapshot.loaderUi]);

  const categories: { id: Category; label: string }[] = [
    { id: 'paths', label: t('settings.cat.paths') },
    { id: 'loader', label: t('settings.cat.loader') },
    { id: 'launch', label: t('settings.cat.launch') },
    { id: 'appearance', label: t('settings.cat.appearance') },
    { id: 'about', label: t('settings.cat.about') },
  ];

  return (
    <section className="curtain-page" aria-label={t('settings.label')}>
      <div className="page-header">
        <div className="page-title-group">
          <h1 className="page-title">{t('settings.title')}</h1>
        </div>
      </div>

      <div className="settings-layout">
        <nav className="config-sidebar" aria-label={t('settings.categories')}>
          {categories.map((c) => (
            <button
              key={c.id}
              type="button"
              className={`config-nav-btn${category === c.id ? ' active' : ''}`}
              onClick={() => setCategory(c.id)}
            >
              <span className="config-nav-title">{c.label}</span>
            </button>
          ))}
        </nav>

        <div className="field-list scroller" style={{ flex: 1, minHeight: 0 }}>
          {category === 'paths' ? (
            <>
              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', flexWrap: 'wrap', gap: 10 }}>
                  <div style={{ minWidth: 0, flex: '1 1 280px' }}>
                    <div className="field-label" style={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
                      <span>{t('settings.runtimeRoot')}</span>
                      <span className={`tag ${snapshot.runtimeRoot ? 'ok' : 'warn'}`}>
                        {snapshot.runtimeMeta
                          ? snapshot.runtimeMeta.releaseTag
                          : snapshot.runtimeRoot
                            ? snapshot.runtimeRootSource
                            : t('settings.runtimeNotInstalled')}
                      </span>
                      {updateInfo?.runtimeUpdateAvailable && updateInfo.runtimeLatestTag ? (
                        <span className="tag warn">
                          {t('settings.updateRuntimeNew', { tag: updateInfo.runtimeLatestTag })}
                        </span>
                      ) : null}
                    </div>
                    <div className="field-hint">{t('settings.runtimeManagedHint')}</div>
                  </div>
                  <div style={{ display: 'flex', gap: 8, flexShrink: 0, flexWrap: 'wrap' }}>
                    {snapshot.runtimeRoot ? (
                      <button
                        type="button"
                        className="btn-ghost"
                        onClick={() => snapshot.runtimeRoot && onOpenFolder(snapshot.runtimeRoot)}
                      >
                        <FolderOpen size={13} />
                        <span>{t('common.openDir')}</span>
                      </button>
                    ) : null}
                    {runtimeDownloading ? (
                      <button
                        type="button"
                        className="btn-secondary"
                        onClick={onCancelRuntimeDownload}
                      >
                        {t('common.cancel')}
                      </button>
                    ) : (
                      <button
                        type="button"
                        className="btn-primary"
                        onClick={() => void onDownloadRuntime(runtimeUrlDraft.trim() || null)}
                      >
                        <Download size={13} />
                        <span>
                          {snapshot.runtimeRoot
                            ? t('settings.runtimeRedownload')
                            : t('settings.runtimeDownload')}
                        </span>
                      </button>
                    )}
                  </div>
                </div>
                <div className="path-box" title={snapshot.runtimeRoot ?? snapshot.managedRuntimeDir ?? undefined}>
                  {snapshot.runtimeRoot ?? snapshot.managedRuntimeDir ?? t('settings.runtimeNotInstalled')}
                </div>
                {runtimeDownloading && runtimeProgress ? (
                  <div className="market-row-progress" style={{ paddingTop: 0 }}>
                    <div className="market-progress-meta">
                      <span>{runtimeProgress.message || t('settings.runtimeDownloading')}</span>
                      <span className="mono tabular">{Math.round(runtimeProgress.percent)}%</span>
                    </div>
                    <div className="market-progress-track">
                      <div
                        className="market-progress-fill"
                        style={{ width: `${Math.max(0, Math.min(100, runtimeProgress.percent))}%` }}
                      />
                    </div>
                  </div>
                ) : null}
                <input
                  type="text"
                  className="input-box mono"
                  placeholder={t('settings.runtimeCustomUrlPlaceholder')}
                  value={runtimeUrlDraft}
                  onChange={(e) => setRuntimeUrlDraft(e.target.value)}
                  onBlur={() => {
                    const clean = runtimeUrlDraft.trim() || null;
                    if (clean !== (snapshot.prefs.runtimeDownloadUrl ?? null)) {
                      void onUpdatePrefs({ runtimeDownloadUrl: clean });
                    }
                  }}
                />
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
                  <div>
                    <div className="field-label">{t('settings.appConfigDir')}</div>
                    <div className="field-hint">{t('settings.appConfigHint')}</div>
                  </div>
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={!snapshot.appConfigDir}
                    onClick={() => snapshot.appConfigDir && onOpenFolder(snapshot.appConfigDir)}
                  >
                    <FolderOpen size={13} />
                    <span>{t('common.openDir')}</span>
                  </button>
                </div>
                <div className="path-box" title={snapshot.appConfigDir ?? undefined}>
                  {snapshot.appConfigDir ?? t('common.notDetected')}
                </div>
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
                  <div>
                    <div className="field-label" style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                      <span>{t('settings.targetGame')}</span>
                      {snapshot.serverState?.detected ? (
                        <span className="tag ok">
                          {snapshot.serverState.current === 'os'
                            ? t('server.schemeOs')
                            : snapshot.serverState.current === 'bili'
                              ? t('server.schemeBili')
                              : t('server.schemeCn')}
                        </span>
                      ) : null}
                    </div>
                    <div className="field-hint">{t('settings.source', { source: snapshot.gameExeSource })}</div>
                  </div>
                  <div style={{ display: 'flex', gap: 8 }}>
                    {snapshot.serverState?.detected ? (
                      <button type="button" className="btn-secondary" onClick={onOpenServer}>
                        {t('settings.switchServer')}
                      </button>
                    ) : null}
                    <button
                      type="button"
                      className="btn-secondary"
                      disabled={gameScanning}
                      onClick={onScanGameExe}
                    >
                      {gameScanning ? (
                        <RefreshCw size={13} className="spin" />
                      ) : (
                        <Search size={13} />
                      )}
                      <span>{gameScanning ? t('settings.scanning') : t('settings.scanAll')}</span>
                    </button>
                    <button type="button" className="btn-secondary" onClick={onPickGameExe}>
                      {t('settings.pickFile')}
                    </button>
                    {snapshot.prefs.gameExe ? (
                      <button
                        type="button"
                        className="btn-ghost"
                        onClick={() => void onUpdatePrefs({ gameExe: null })}
                      >
                        {t('common.auto')}
                      </button>
                    ) : null}
                  </div>
                </div>
                <div className="path-box" title={snapshot.gameExe ?? undefined}>
                  {snapshot.gameExe ?? t('common.notDetected')}
                </div>
                {scanResult ? (
                  <div className="scan-results-wrap">
                    <div className="scan-summary-line mono">
                      <span>
                        {scanResult.method === 'ntfs_mft'
                          ? t('settings.scanMethodMft')
                          : scanResult.method === 'hybrid'
                            ? t('settings.scanMethodHybrid')
                            : t('settings.scanMethodWalk')}
                        {' · '}
                        {scanResult.elapsedMs} ms
                        {' · '}
                        {t('settings.scanHits', { count: scanResult.candidates.length })}
                      </span>
                      {scanResult.uacCancelled ? (
                        <span className="scan-warn">{t('settings.scanUacCancelled')}</span>
                      ) : null}
                    </div>
                    {scanResult.candidates.length > 0 ? (
                      <div className="scan-candidate-list">
                        {scanResult.candidates.map((cand) => {
                          const isCurrent =
                            snapshot.gameExe?.toLowerCase() === cand.path.toLowerCase();
                          return (
                            <button
                              key={cand.path}
                              type="button"
                              className={`scan-candidate-row${isCurrent ? ' selected' : ''}`}
                              title={cand.path}
                              onClick={() => void onUpdatePrefs({ gameExe: cand.path })}
                            >
                              <span className="scan-candidate-path mono">{cand.path}</span>
                              <span className="scan-candidate-meta">
                                {cand.hasGameData ? (
                                  <span className="scan-badge ok">{t('settings.hasGameData')}</span>
                                ) : (
                                  <span className="scan-badge">{t('settings.exeOnly')}</span>
                                )}
                                {isCurrent ? <Check size={13} color="#5fd1d3" /> : null}
                              </span>
                            </button>
                          );
                        })}
                      </div>
                    ) : null}
                  </div>
                ) : null}
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.mappingsDir')}</div>
                  <div className="field-hint">
                    {(() => {
                      const activeMap = snapshot.mappings.find((m) => m.coreExists);
                      const ver = snapshot.activeMappingVersion ?? t('common.none');
                      return t('settings.activeMapVersion', {
                        version: activeMap ? `${ver} · ${activeMap.module}` : ver,
                      });
                    })()}
                  </div>
                </div>
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={!snapshot.runtimeRoot}
                  onClick={() =>
                    snapshot.runtimeRoot && onOpenFolder(`${snapshot.runtimeRoot}\\mappings`)
                  }
                >
                  <FolderOpen size={13} />
                  <span>{t('common.open')}</span>
                </button>
              </div>
            </>
          ) : category === 'loader' ? (
            <>
              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.language')}</div>
                  <div className="field-hint">{t('settings.languageHint')}</div>
                </div>
                <select
                  className="native-select"
                  aria-label={t('settings.language')}
                  value={langSetting}
                  onChange={(e) => void handleLanguageChange(e.target.value)}
                >
                  <option value="auto">{t('settings.languageAuto', { lang: systemLocaleName })}</option>
                  {SUPPORTED_LOCALES.map((loc) => (
                    <option key={loc.code} value={loc.code}>
                      {loc.nativeName}
                    </option>
                  ))}
                </select>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.loaderToggle')}</div>
                  <div className="field-hint">{t('settings.loaderToggleHint')}</div>
                </div>
                <button
                  type="button"
                  className={`keycap-btn${capturing ? ' capturing' : ''}`}
                  onClick={() => setCapturing((v) => !v)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    void onSaveLoaderConfig('PAUSE', snapshot.loaderUi.scale, snapshot.loaderUi.hideUid);
                  }}
                >
                  {capturing ? t('common.pressKey') : snapshot.loaderUi.toggle}
                </button>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.loaderScale')}</div>
                  <div className="field-hint">{t('mods.loaderScaleHint')}</div>
                </div>
                <div className="field-control">
                  <input
                    type="range"
                    className="spindle-slider"
                    min={65}
                    max={100}
                    step={1}
                    value={snapshot.loaderUi.scale}
                    style={
                      {
                        '--slider-progress': `${((snapshot.loaderUi.scale - 65) / 35) * 100}%`,
                      } as React.CSSProperties
                    }
                    onChange={(e) =>
                      void onSaveLoaderConfig(
                        snapshot.loaderUi.toggle,
                        Number(e.target.value),
                        snapshot.loaderUi.hideUid,
                      )
                    }
                  />
                  <span className="value-readout">{snapshot.loaderUi.scale}%</span>
                </div>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.loaderHideUid')}</div>
                  <div className="field-hint">{t('settings.loaderHideUidHint')}</div>
                </div>
                <label className="switch-wrap">
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch-input"
                    checked={snapshot.loaderUi.hideUid}
                    onChange={(e) =>
                      void onSaveLoaderConfig(
                        snapshot.loaderUi.toggle,
                        snapshot.loaderUi.scale,
                        e.target.checked,
                      )
                    }
                  />
                  <span className="switch-track" />
                </label>
              </div>
            </>
          ) : category === 'launch' ? (
            <>
              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.defaultInject')}</div>
                  <div className="field-hint">{t('settings.defaultInjectHint')}</div>
                </div>
                <label className="switch-wrap">
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch-input"
                    checked={snapshot.prefs.injectEnabled}
                    onChange={(e) => void onUpdatePrefs({ injectEnabled: e.target.checked })}
                  />
                  <span className="switch-track" />
                </label>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.timeoutMs')}</div>
                  <div className="field-hint">{t('settings.timeoutMsHint')}</div>
                </div>
                <select
                  className="native-select mono"
                  value={snapshot.prefs.timeoutMs}
                  onChange={(e) => void onUpdatePrefs({ timeoutMs: Number(e.target.value) })}
                >
                  <option value={15000}>15000 ms</option>
                  <option value={30000}>30000 ms</option>
                  <option value={45000}>45000 ms</option>
                  <option value={60000}>60000 ms</option>
                </select>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.minimizeOnLaunch')}</div>
                  <div className="field-hint">{t('settings.minimizeOnLaunchHint')}</div>
                </div>
                <label className="switch-wrap">
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch-input"
                    checked={snapshot.prefs.minimizeOnLaunch}
                    onChange={(e) => void onUpdatePrefs({ minimizeOnLaunch: e.target.checked })}
                  />
                  <span className="switch-track" />
                </label>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.extraArgs')}</div>
                  <div className="field-hint">{t('settings.extraArgsHint')}</div>
                </div>
                <input
                  type="text"
                  className="input-box mono"
                  style={{ width: 240 }}
                  placeholder={t('settings.extraArgsPlaceholder')}
                  value={extraArgsDraft}
                  onChange={(e) => setExtraArgsDraft(e.target.value)}
                  onBlur={() => {
                    if (extraArgsDraft !== snapshot.prefs.extraArgs) {
                      void onUpdatePrefs({ extraArgs: extraArgsDraft });
                    }
                  }}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                      void onUpdatePrefs({ extraArgs: extraArgsDraft });
                    }
                  }}
                />
              </div>
            </>
          ) : category === 'appearance' ? (
            <>
              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.language')}</div>
                  <div className="field-hint">{t('settings.languageHint')}</div>
                </div>
                <select
                  className="native-select"
                  aria-label={t('settings.language')}
                  value={langSetting}
                  onChange={(e) => void handleLanguageChange(e.target.value)}
                >
                  <option value="auto">{t('settings.languageAuto', { lang: systemLocaleName })}</option>
                  {SUPPORTED_LOCALES.map((loc) => (
                    <option key={loc.code} value={loc.code}>
                      {loc.nativeName}
                    </option>
                  ))}
                </select>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.railExpanded')}</div>
                  <div className="field-hint">{t('settings.railExpandedHint')}</div>
                </div>
                <label className="switch-wrap">
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch-input"
                    checked={snapshot.prefs.railExpanded}
                    onChange={(e) => void onUpdatePrefs({ railExpanded: e.target.checked })}
                  />
                  <span className="switch-track" />
                </label>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.curtainOpacity')}</div>
                  <div className="field-hint">{t('settings.curtainOpacityHint')}</div>
                </div>
                <select
                  className="native-select"
                  value={snapshot.prefs.curtainOpacity}
                  onChange={(e) => void onUpdatePrefs({ curtainOpacity: e.target.value })}
                >
                  <option value="soft">{t('settings.curtainSoft')}</option>
                  <option value="standard">{t('settings.curtainStandard')}</option>
                  <option value="solid">{t('settings.curtainSolid')}</option>
                </select>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.allowVideo')}</div>
                  <div className="field-hint">{t('settings.allowVideoHint')}</div>
                </div>
                <label className="switch-wrap">
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch-input"
                    checked={snapshot.prefs.allowVideoBackground}
                    onChange={(e) =>
                      void onUpdatePrefs({ allowVideoBackground: e.target.checked })
                    }
                  />
                  <span className="switch-track" />
                </label>
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <div className="field-label">{t('settings.builtinWallpaper')}</div>
                  <button type="button" className="btn-secondary" onClick={onPickLocalFile}>
                    {t('settings.pickLocalMedia')}
                  </button>
                </div>
                <button
                  type="button"
                  className={`wp-option${snapshot.prefs.backgroundSource === 'builtin' ? ' selected' : ''}`}
                  style={{ height: 108, width: 240 }}
                  onClick={() =>
                    void onUpdatePrefs({
                      backgroundSource: 'builtin',
                      wallpaperId: BUILTIN_BACKGROUND.id,
                    })
                  }
                >
                  <img src={BUILTIN_BACKGROUND.posterSrc} alt={BUILTIN_BACKGROUND.label} />
                  <span className="media-badge" style={{ top: 6, bottom: 'auto', left: 6 }}>
                    <Film size={10} />
                    <span>{snapshot.prefs.allowVideoBackground ? t('settings.badgeVideo') : t('settings.badgeStill')}</span>
                  </span>
                  <span className="wp-option-label">
                    <span>{t('bg.builtinLabel')}</span>
                    {snapshot.prefs.backgroundSource === 'builtin' ? (
                      <Check size={13} color="#5fd1d3" />
                    ) : null}
                  </span>
                </button>
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <div>
                    <div className="field-label">{t('settings.bingTitle')}</div>
                    <div className="field-hint">{t('settings.bingHint')}</div>
                  </div>
                  <label className="switch-wrap">
                    <input
                      type="checkbox"
                      role="switch"
                      className="switch-input"
                      checked={snapshot.prefs.isBingBackgroundEnabled}
                      onChange={(e) =>
                        void onUpdatePrefs({ isBingBackgroundEnabled: e.target.checked })
                      }
                    />
                    <span className="switch-track" />
                  </label>
                </div>
                <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap' }}>
                  <select
                    className="native-select"
                    aria-label={t('settings.bingTitle')}
                    value={snapshot.prefs.bingMode}
                    onChange={(e) => void onUpdatePrefs({ bingMode: e.target.value })}
                  >
                    <option value="official">{t('settings.bingOfficial')}</option>
                    <option value="random">{t('settings.bingRandom')}</option>
                  </select>
                  <select
                    className="native-select mono"
                    aria-label="Bing Locale"
                    value={snapshot.prefs.bingLocale}
                    onChange={(e) => void onUpdatePrefs({ bingLocale: e.target.value })}
                  >
                    <option value="zh-CN">zh-CN</option>
                    <option value="zh-TW">zh-TW</option>
                    <option value="en-US">en-US</option>
                    <option value="ja-JP">ja-JP</option>
                    <option value="ko-KR">ko-KR</option>
                    <option value="fr-FR">fr-FR</option>
                    <option value="de-DE">de-DE</option>
                    <option value="es-ES">es-ES</option>
                    <option value="ru-RU">ru-RU</option>
                  </select>
                </div>
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div className="field-label">{t('settings.hoyoTitle')}</div>
                <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap', alignItems: 'center' }}>
                  <select
                    className="native-select"
                    aria-label={t('settings.hoyoTitle')}
                    value={snapshot.prefs.hoyoverseRegion}
                    onChange={(e) => void onUpdatePrefs({ hoyoverseRegion: e.target.value })}
                  >
                    <option value="cn">{t('settings.regionCn')}</option>
                    <option value="global">{t('settings.regionGlobal')}</option>
                  </select>
                  {snapshot.prefs.hoyoverseRegion === 'global' ? (
                    <select
                      className="native-select mono"
                      aria-label="HoYoverse Language"
                      value={snapshot.prefs.hoyoverseLanguage}
                      onChange={(e) => void onUpdatePrefs({ hoyoverseLanguage: e.target.value })}
                    >
                      <option value="zh-cn">zh-cn</option>
                      <option value="zh-tw">zh-tw</option>
                      <option value="en-us">en-us</option>
                      <option value="ja-jp">ja-jp</option>
                      <option value="ko-kr">ko-kr</option>
                      <option value="fr-fr">fr-fr</option>
                      <option value="de-de">de-de</option>
                      <option value="es-es">es-es</option>
                      <option value="ru-ru">ru-ru</option>
                    </select>
                  ) : null}
                </div>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div className="field-hint">{t('settings.customApiHint')}</div>
                  <input
                    type="text"
                    className="input-box mono"
                    placeholder="https://..."
                    value={customApiDraft}
                    onChange={(e) => setCustomApiDraft(e.target.value)}
                    onBlur={() => {
                      const trimmed = customApiDraft.trim();
                      const next = trimmed || null;
                      if (next !== snapshot.prefs.customBackgroundApiUrl) {
                        void onUpdatePrefs({ customBackgroundApiUrl: next });
                      }
                    }}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                        void onUpdatePrefs({
                          customBackgroundApiUrl: customApiDraft.trim() || null,
                        });
                      }
                    }}
                  />
                </div>
                {snapshot.prefs.backgroundJsonHash ? (
                  <div className="field-hint mono">
                    MD5: {snapshot.prefs.backgroundJsonHash}
                  </div>
                ) : null}
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <div>
                    <div className="field-label">{t('settings.slideshowTitle')}</div>
                    <div className="field-hint">{t('settings.slideshowHint')}</div>
                  </div>
                  <div style={{ display: 'flex', gap: 8 }}>
                    <button type="button" className="btn-secondary" onClick={onPickSlideshowFolder}>
                      {t('settings.pickFolder')}
                    </button>
                    {snapshot.prefs.backgroundSlideshowFolder ? (
                      <button
                        type="button"
                        className="btn-ghost"
                        onClick={() =>
                          void onUpdatePrefs({
                            backgroundSlideshowFolder: null,
                            backgroundSource:
                              snapshot.prefs.backgroundSource === 'local_slideshow'
                                ? 'builtin'
                                : snapshot.prefs.backgroundSource,
                          })
                        }
                      >
                        {t('common.clear')}
                      </button>
                    ) : null}
                  </div>
                </div>
                <div className="path-box" title={snapshot.prefs.backgroundSlideshowFolder ?? undefined}>
                  {snapshot.prefs.backgroundSlideshowFolder ?? t('common.notSelected')}
                </div>
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                  <span className="field-hint">{t('settings.slideshowInterval')}</span>
                  <select
                    className="native-select"
                    aria-label={t('settings.slideshowInterval')}
                    value={snapshot.prefs.slideshowIntervalSec}
                    onChange={(e) =>
                      void onUpdatePrefs({ slideshowIntervalSec: Number(e.target.value) })
                    }
                  >
                    <option value={10}>{t('settings.sec10')}</option>
                    <option value={30}>{t('settings.sec30')}</option>
                    <option value={60}>{t('settings.min1')}</option>
                    <option value={300}>{t('settings.min5')}</option>
                    <option value={0}>{t('settings.manualOnly')}</option>
                  </select>
                </div>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">{t('settings.bgCache')}</div>
                  <div className="field-hint mono">
                    {t('settings.bgCacheDetail', {
                      bing: formatMb(cacheStats?.bingBytes ?? 0),
                      hoyo: formatMb(cacheStats?.hoyoverseBytes ?? 0),
                    })}
                  </div>
                </div>
                <div style={{ display: 'flex', gap: 8 }}>
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={!cacheStats?.cacheRoot}
                    onClick={() => cacheStats?.cacheRoot && onOpenFolder(cacheStats.cacheRoot)}
                  >
                    <FolderOpen size={13} />
                    <span>{t('common.openDir')}</span>
                  </button>
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() => void onClearBgCache()}
                  >
                    <Trash2 size={13} />
                    <span>{t('settings.clearCache')}</span>
                  </button>
                </div>
              </div>
            </>
          ) : (
            <>
              <div className="card" style={{ padding: '18px 20px', display: 'flex', flexDirection: 'column', gap: 14 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                  <SpindleMark size={32} />
                  <div>
                    <div style={{ fontSize: 16, fontWeight: 600 }}>Spindle Launcher</div>
                    <div className="mono" style={{ fontSize: 11.5, color: 'var(--text-tertiary)' }}>
                      v{updateInfo?.currentVersion ?? '0.1.1'} ·{' '}
                      {updateInfo?.installMode === 'installer'
                        ? t('settings.updateModeInstaller')
                        : updateInfo?.installMode === 'dev'
                          ? t('settings.updateModeDev')
                          : t('settings.updateModePortable')}{' '}
                      · Tauri v2 + React + TypeScript
                    </div>
                  </div>
                </div>
                <div style={{ fontSize: 12.5, color: 'var(--text-secondary)', lineHeight: 1.6 }}>
                  {t('settings.aboutDesc')}
                </div>
              </div>

              <div className="card" style={{ padding: '16px 20px', display: 'flex', flexDirection: 'column', gap: 12 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
                  <div>
                    <div className="field-label" style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                      <span>{t('settings.updateTitle')}</span>
                      {updateInfo ? (
                        updateInfo.launcherUpdateAvailable && updateInfo.launcherLatestVersion ? (
                          <span className="tag warn">
                            {t('settings.updateAvailable', {
                              version: updateInfo.launcherLatestVersion,
                            })}
                          </span>
                        ) : (
                          <span className="tag ok">{t('settings.updateUpToDate')}</span>
                        )
                      ) : (
                        <span className="tag">{t('settings.updateNotChecked')}</span>
                      )}
                    </div>
                    {updateInfo?.warning ? (
                      <div className="field-hint" style={{ color: 'var(--sem-warn)' }}>
                        {updateInfo.warning}
                      </div>
                    ) : null}
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    {updateInfo?.launcherReleaseUrl ? (
                      <button
                        type="button"
                        className="btn-ghost"
                        onClick={() => onOpenExternalUrl(updateInfo.launcherReleaseUrl!)}
                      >
                        <ExternalLink size={13} />
                        <span>{t('settings.updateReleasePage')}</span>
                      </button>
                    ) : null}
                    <button
                      type="button"
                      className="btn-secondary"
                      disabled={checkingUpdate || updatingLauncher}
                      onClick={() => void onCheckUpdates(false)}
                    >
                      <RefreshCw size={13} className={checkingUpdate ? 'spin' : undefined} />
                      <span>
                        {checkingUpdate ? t('settings.updateChecking') : t('settings.updateCheckNow')}
                      </span>
                    </button>
                    {updateInfo?.launcherUpdateAvailable ? (
                      updatingLauncher ? (
                        <button
                          type="button"
                          className="btn-secondary"
                          onClick={onCancelLauncherUpdate}
                        >
                          {t('common.cancel')}
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn-primary"
                          onClick={() => void onApplyLauncherUpdate()}
                        >
                          <Download size={13} />
                          <span>{t('settings.updateApply')}</span>
                        </button>
                      )
                    ) : null}
                  </div>
                </div>

                {updatingLauncher && updateProgress ? (
                  <div className="market-row-progress" style={{ paddingTop: 0 }}>
                    <div className="market-progress-meta">
                      <span>{updateProgress.message}</span>
                      <span className="mono tabular">{Math.round(updateProgress.percent)}%</span>
                    </div>
                    <div className="market-progress-track">
                      <div
                        className="market-progress-fill"
                        style={{ width: `${Math.max(0, Math.min(100, updateProgress.percent))}%` }}
                      />
                    </div>
                  </div>
                ) : null}

                <div className="settings-row" style={{ padding: '10px 0 0', borderTop: '1px solid var(--border-divider)' }}>
                  <div className="field-info">
                    <div className="field-label">{t('settings.updateAutoCheck')}</div>
                    <div className="field-hint">{t('settings.updateAutoCheckHint')}</div>
                  </div>
                  <label className="switch-wrap">
                    <input
                      type="checkbox"
                      role="switch"
                      className="switch-input"
                      aria-label={t('settings.updateAutoCheck')}
                      checked={snapshot.prefs.autoCheckUpdates !== false}
                      onChange={(e) =>
                        void onUpdatePrefs({
                          autoCheckUpdates: e.target.checked,
                        })
                      }
                    />
                    <span className="switch-track" />
                  </label>
                </div>

                <div className="settings-row" style={{ padding: '10px 0 0', borderTop: '1px solid var(--border-divider)' }}>
                  <div className="field-info">
                    <div className="field-label">{t('settings.updateRuntimeRow')}</div>
                    <div className="field-hint mono">
                      {updateInfo?.runtimeUpdateAvailable && updateInfo.runtimeLatestTag
                        ? t('settings.updateRuntimeNew', { tag: updateInfo.runtimeLatestTag })
                        : snapshot.runtimeMeta?.releaseTag
                          ? t('settings.updateRuntimeLatest', { tag: snapshot.runtimeMeta.releaseTag })
                          : t('settings.runtimeNotInstalled')}
                    </div>
                  </div>
                  {updateInfo?.runtimeUpdateAvailable ? (
                    runtimeDownloading ? (
                      <button
                        type="button"
                        className="btn-secondary"
                        onClick={onCancelRuntimeDownload}
                      >
                        {t('common.cancel')}
                      </button>
                    ) : (
                      <button
                        type="button"
                        className="btn-primary"
                        onClick={() => void onDownloadRuntime(runtimeUrlDraft.trim() || null)}
                      >
                        <Download size={13} />
                        <span>{t('settings.updateRuntimeUpdateBtn')}</span>
                      </button>
                    )
                  ) : null}
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </section>
  );
}
