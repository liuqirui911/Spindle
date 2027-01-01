import { useEffect, useRef, useState } from 'react';
import {
  Check,
  ChevronDown,
  Download,
  ExternalLink,
  FolderOpen,
  Image as ImageIcon,
  Play,
  RefreshCw,
  SlidersHorizontal,
  Syringe,
} from 'lucide-react';
import { BackgroundPopover } from '../components/BackgroundPopover';
import { useI18n } from '../i18n';
import type {
  BingBackgroundState,
  DownloadProgressEvent,
  HoyoverseCatalog,
  LocalMediaItem,
  MiyousheNewsCategory,
  MiyousheNewsFeed,
  PageId,
  WorkspaceSnapshot,
} from '../types';

interface HomeViewProps {
  snapshot: WorkspaceSnapshot;
  launching: boolean;
  bingState: BingBackgroundState | null;
  bingLoading: boolean;
  hoyoCatalog: HoyoverseCatalog | null;
  hoyoLoading: boolean;
  hoyoPreparingId: string | null;
  slideshowItems: LocalMediaItem[];
  slideshowIndex: number;
  slideshowPaused: boolean;
  onSelectBuiltin: () => void;
  onOpenHoyoverseTab: () => void;
  onSwitchHoyoverseRegion: (region: 'cn' | 'global') => void;
  onRefreshHoyoverse: () => void;
  onSelectHoyoverseItem: (id: string) => void;
  onToggleBingEnabled: (enabled: boolean) => void;
  onChangeBingMode: (mode: 'official' | 'random') => void;
  onFetchBingNext: (date?: string) => void;
  onPickLocalFile: () => void;
  onPickSlideshowFolder: () => void;
  onSlideshowPrev: () => void;
  onSlideshowNext: () => void;
  onSlideshowTogglePause: () => void;
  onToggleInject: () => void;
  onRefresh: () => void;
  onOpenLogsDir: () => void;
  onPickGameExe: () => void;
  onScanGameExe: () => void;
  gameScanning: boolean;
  onOpenGameDir: () => void;
  onOpenDownload: () => void;
  onDownloadRuntime: () => void;
  runtimeDownloading: boolean;
  downloadProgress: DownloadProgressEvent | null;
  newsFeed: MiyousheNewsFeed | null;
  newsLoading: boolean;
  newsError: string | null;
  onRefreshNews: () => void;
  onOpenExternalUrl: (url: string) => void;
  onLaunch: (injectOverride?: boolean) => void;
  onNavigate: (page: PageId, subtab?: string) => void;
}

export function HomeView({
  snapshot,
  launching,
  bingState,
  bingLoading,
  hoyoCatalog,
  hoyoLoading,
  hoyoPreparingId,
  slideshowItems,
  slideshowIndex,
  slideshowPaused,
  onSelectBuiltin,
  onOpenHoyoverseTab,
  onSwitchHoyoverseRegion,
  onRefreshHoyoverse,
  onSelectHoyoverseItem,
  onToggleBingEnabled,
  onChangeBingMode,
  onFetchBingNext,
  onPickLocalFile,
  onPickSlideshowFolder,
  onSlideshowPrev,
  onSlideshowNext,
  onSlideshowTogglePause,
  onToggleInject,
  onRefresh,
  onOpenLogsDir,
  onPickGameExe,
  onScanGameExe,
  gameScanning,
  onOpenGameDir,
  onOpenDownload,
  onDownloadRuntime,
  runtimeDownloading,
  downloadProgress,
  newsFeed,
  newsLoading,
  newsError,
  onRefreshNews,
  onOpenExternalUrl,
  onLaunch,
  onNavigate,
}: HomeViewProps) {
  const { t } = useI18n();
  const [infoTab, setInfoTab] = useState<'overview' | 'logs'>('overview');
  const [newsTab, setNewsTab] = useState<MiyousheNewsCategory>('activity');
  const [wpOpen, setWpOpen] = useState(false);
  const [menuPos, setMenuPos] = useState<{ x: number; y: number } | null>(null);
  const wpWrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onDocClick = (event: MouseEvent) => {
      if (wpWrapRef.current && !wpWrapRef.current.contains(event.target as Node)) {
        setWpOpen(false);
      }
      setMenuPos(null);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setWpOpen(false);
        setMenuPos(null);
      }
    };
    document.addEventListener('click', onDocClick);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('click', onDocClick);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, []);

  const injectEnabled = snapshot.prefs.injectEnabled;
  const activeMapping = snapshot.mappings.find((m) => m.coreExists) ?? null;
  const configurableCount = snapshot.mods.filter((m) => m.uiSchema !== null).length;
  const fpsMod = snapshot.mods.find((m) => m.id === 'spindle.sample.fps_unlock');
  const fpsTarget = fpsMod?.configValues.target ?? '120';
  const fovValue = fpsMod?.configValues.fov ?? '45';

  const openLaunchMenu = (event: React.MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    const x = Math.min(event.clientX, window.innerWidth - 228);
    const y = Math.min(event.clientY, window.innerHeight - 216);
    setMenuPos({ x, y });
  };

  return (
    <section className="home-view" aria-label={t('home.label')}>
      <div className="home-rail-wrap" ref={wpWrapRef}>
        <div className="home-vertical-rail">
          <button
            type="button"
            className="rail-tool-btn"
            title={t('home.switchWallpaper')}
            aria-label={t('home.switchWallpaper')}
            onClick={(e) => {
              e.stopPropagation();
              setWpOpen((v) => !v);
            }}
          >
            <ImageIcon size={16} />
          </button>
          <button
            type="button"
            className={`rail-tool-btn${injectEnabled ? ' active-accent' : ''}`}
            title={injectEnabled ? t('home.toggleInjectTitleOn') : t('home.toggleInjectTitleOff')}
            aria-label={t('home.toggleInjectLabel')}
            onClick={onToggleInject}
          >
            <Syringe size={16} />
          </button>
          <button
            type="button"
            className="rail-tool-btn"
            title={t('home.refreshState')}
            aria-label={t('home.refreshState')}
            onClick={onRefresh}
          >
            <RefreshCw size={15} />
          </button>
          <button
            type="button"
            className="rail-tool-btn"
            title={t('home.openLogsDir')}
            aria-label={t('home.openLogsDir')}
            onClick={onOpenLogsDir}
          >
            <FolderOpen size={15} />
          </button>
        </div>

        {wpOpen ? (
          <BackgroundPopover
            prefs={snapshot.prefs}
            bingState={bingState}
            bingLoading={bingLoading}
            hoyoCatalog={hoyoCatalog}
            hoyoLoading={hoyoLoading}
            hoyoPreparingId={hoyoPreparingId}
            slideshowItems={slideshowItems}
            slideshowIndex={slideshowIndex}
            slideshowPaused={slideshowPaused}
            onSelectBuiltin={onSelectBuiltin}
            onOpenHoyoverseTab={onOpenHoyoverseTab}
            onSwitchHoyoverseRegion={onSwitchHoyoverseRegion}
            onRefreshHoyoverse={onRefreshHoyoverse}
            onSelectHoyoverseItem={onSelectHoyoverseItem}
            onToggleBingEnabled={onToggleBingEnabled}
            onChangeBingMode={onChangeBingMode}
            onFetchBingNext={onFetchBingNext}
            onPickLocalFile={onPickLocalFile}
            onPickSlideshowFolder={onPickSlideshowFolder}
            onSlideshowPrev={onSlideshowPrev}
            onSlideshowNext={onSlideshowNext}
            onSlideshowTogglePause={onSlideshowTogglePause}
            onClose={() => setWpOpen(false)}
          />
        ) : null}
      </div>

      <div className="home-bottom-row">
        <div className="home-left-stack">
          <div className="home-info-card">
            <div className="card-tabs" role="tablist" aria-label={t('home.infoLabel')}>
              <div className="card-tabs-left">
                <button
                  type="button"
                  role="tab"
                  aria-selected={infoTab === 'overview'}
                  className={`card-tab${infoTab === 'overview' ? ' active' : ''}`}
                  onClick={() => setInfoTab('overview')}
                >
                  {t('home.tabOverview')}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={infoTab === 'logs'}
                  className={`card-tab${infoTab === 'logs' ? ' active' : ''}`}
                  onClick={() => setInfoTab('logs')}
                >
                  {t('home.tabLogs')}
                </button>
              </div>
            </div>
            <div className="card-body">
              {infoTab === 'overview' ? (
                <div className="overview-grid">
                  <div className="overview-row">
                    <span className="overview-key">{t('home.targetGame')}</span>
                    <button
                      type="button"
                      className="overview-val link-btn"
                      title={snapshot.gameExe ?? t('home.menuPickGame')}
                      onClick={onPickGameExe}
                    >
                      {snapshot.gameExe
                        ? `${snapshot.gameExe.replace(/\//g, '\\').split('\\').pop() || 'PC'} · ${snapshot.activeMappingVersion ?? t('common.unknown')}`
                        : t('common.notDetected')}
                    </button>
                  </div>
                  {snapshot.serverState?.detected ? (
                    <div className="overview-row">
                      <span className="overview-key">{t('home.server')}</span>
                      <button
                        type="button"
                        className="overview-val link-btn"
                        onClick={() => onNavigate('server')}
                      >
                        {snapshot.serverState.current === 'os'
                          ? t('server.schemeOs')
                          : snapshot.serverState.current === 'bili'
                            ? t('server.schemeBili')
                            : t('server.schemeCn')}
                        {snapshot.serverState.pendingRecovery ? ` · ${t('server.pendingRecovery')}` : ''}
                      </button>
                    </div>
                  ) : null}
                  <div className="overview-row">
                    <span className="overview-key">{t('home.coreMapping')}</span>
                    <span className="overview-val mono">
                      {activeMapping
                        ? t('home.mappingMeta', {
                            targets: activeMapping.targetCount,
                            prologues: activeMapping.prologueCount,
                          })
                        : t('common.none')}
                    </span>
                  </div>
                  <div className="overview-row">
                    <span className="overview-key">{t('home.currentConfig')}</span>
                    <span className="overview-val mono">
                      {fpsTarget} FPS · FOV {fovValue}° · {snapshot.loaderUi.toggle}
                      {snapshot.loaderUi.hideUid ? ` · ${t('home.hideUidTag')}` : ''}
                    </span>
                  </div>
                  <div className="overview-row">
                    <span className="overview-key">{t('home.lastInject')}</span>
                    <span className="overview-val">
                      {snapshot.lastResult
                        ? snapshot.lastResult.ok
                          ? t('home.lastInjectOk', {
                              pid: snapshot.lastResult.pid,
                              mods: snapshot.lastResult.loadedMods,
                            })
                          : t('home.lastInjectFail', {
                              code:
                                snapshot.lastResult.runtimeStatusCode ??
                                snapshot.lastResult.statusCode,
                            })
                        : t('diag.noRecords')}
                    </span>
                  </div>
                </div>
              ) : (
                <div>
                  <div className="log-mini-list scroller">
                    {snapshot.recentLogLines.length > 0 ? (
                      snapshot.recentLogLines.slice(-6).map((line, idx) => {
                        const cls =
                          line.includes('[ERROR]') || line.includes('FAILED')
                            ? 'err'
                            : line.includes('[WARN]')
                              ? 'warn'
                              : '';
                        return (
                          <div key={idx} className={`log-mini-line ${cls}`} title={line}>
                            {line}
                          </div>
                        );
                      })
                    ) : (
                      <div className="log-mini-line">{t('home.noLogs')}</div>
                    )}
                  </div>
                  <div style={{ display: 'flex', justifyContent: 'flex-end', marginTop: 6 }}>
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={() => onNavigate('diagnostics', 'logs')}
                    >
                      {t('launch.viewLogs')}
                    </button>
                  </div>
                </div>
              )}
            </div>
          </div>

          <div className="home-info-card home-news-card">
            <div className="card-tabs" role="tablist" aria-label={t('home.newsInfo')}>
              <div className="card-tabs-left">
                <button
                  type="button"
                  role="tab"
                  aria-selected={newsTab === 'activity'}
                  className={`card-tab${newsTab === 'activity' ? ' active' : ''}`}
                  onClick={() => setNewsTab('activity')}
                >
                  {t('home.newsActivity')}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={newsTab === 'announce'}
                  className={`card-tab${newsTab === 'announce' ? ' active' : ''}`}
                  onClick={() => setNewsTab('announce')}
                >
                  {t('home.newsAnnounce')}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={newsTab === 'info'}
                  className={`card-tab${newsTab === 'info' ? ' active' : ''}`}
                  onClick={() => setNewsTab('info')}
                >
                  {t('home.newsInfo')}
                </button>
              </div>
              <div className="card-tabs-actions">
                <button
                  type="button"
                  className="card-tab-icon"
                  title={t('common.refresh')}
                  aria-label={t('common.refresh')}
                  disabled={newsLoading}
                  onClick={onRefreshNews}
                >
                  <RefreshCw size={12.5} className={newsLoading ? 'spin' : undefined} />
                </button>
                <button
                  type="button"
                  className="card-tab-icon"
                  title={t('common.open')}
                  aria-label={t('common.open')}
                  onClick={() =>
                    onOpenExternalUrl(newsFeed?.sourceUrl ?? 'https://www.miyoushe.com/ys/home/28')
                  }
                >
                  <ExternalLink size={12.5} />
                </button>
              </div>
            </div>
            <div className="card-body">
              {(() => {
                const items = newsFeed ? newsFeed[newsTab] : [];
                if (newsLoading && items.length === 0) {
                  return (
                    <div className="news-list" aria-busy="true">
                      {[0, 1, 2, 3, 4].map((i) => (
                        <div key={i} className="news-skeleton" />
                      ))}
                    </div>
                  );
                }
                if (items.length === 0 && newsError) {
                  return (
                    <div className="news-empty">
                      <span className="news-empty-text" title={newsError}>
                        {t('home.newsEmpty')}
                      </span>
                      <button type="button" className="btn-ghost" onClick={onRefreshNews}>
                        {t('common.retry')}
                      </button>
                    </div>
                  );
                }
                if (items.length === 0) {
                  return (
                    <div className="news-empty">
                      <span className="news-empty-text">{t('home.newsEmpty')}</span>
                    </div>
                  );
                }
                return (
                  <div className="news-list">
                    {items.slice(0, 5).map((item) => (
                      <button
                        key={item.postId}
                        type="button"
                        className="news-row"
                        title={item.subject}
                        onClick={() => onOpenExternalUrl(item.url)}
                      >
                        <span className="news-title">{item.subject}</span>
                        <span className="news-date mono">{item.dateLabel}</span>
                      </button>
                    ))}
                  </div>
                );
              })()}
            </div>
          </div>
        </div>

        <div className="home-launch-cluster">
          <div className="summary-strip">
            <div className="summary-strip-left">
              <SlidersHorizontal size={15} color="#9893a2" />
              <div>
                <div className="summary-strip-title">{t('home.bundledMods')}</div>
                <div className="summary-strip-value tabular">
                  {t('home.bundledSummary', {
                    total: snapshot.mods.length,
                    configurable: configurableCount,
                  })}
                </div>
              </div>
            </div>
            <button
              type="button"
              className="btn-secondary"
              disabled={runtimeDownloading}
              onClick={() =>
                snapshot.runtimeRoot ? onNavigate('mods', 'config') : onDownloadRuntime()
              }
            >
              {snapshot.runtimeRoot
                ? t('home.configure')
                : runtimeDownloading
                  ? t('settings.runtimeDownloading')
                  : t('home.downloadRuntime')}
            </button>
          </div>

          <div className="action-row">
            <button
              type="button"
              className={`icon-action-btn${downloadProgress?.active ? ' downloading' : ''}`}
              title={t('home.menuDownload')}
              aria-label={t('home.menuDownload')}
              onClick={onOpenDownload}
            >
              <Download size={17} />
              {downloadProgress?.active ? (
                <span
                  className="icon-action-progress"
                  style={{
                    width: `${Math.min(
                      100,
                      downloadProgress.totalDownloadBytes > 0
                        ? (downloadProgress.downloadedBytes / downloadProgress.totalDownloadBytes) * 100
                        : downloadProgress.filesTotal > 0
                          ? (downloadProgress.filesDone / downloadProgress.filesTotal) * 100
                          : 0,
                    )}%`,
                  }}
                />
              ) : null}
            </button>
            <div
              className={`launch-split${injectEnabled ? '' : ' pure'}`}
              onContextMenu={openLaunchMenu}
            >
              <button
                type="button"
                className="launch-primary"
                disabled={launching}
                onClick={() => onLaunch(injectEnabled)}
              >
                <Play size={13} fill="currentColor" />
                <span>{injectEnabled ? t('home.launchInject') : t('home.launchGame')}</span>
              </button>
              <div className="launch-divider" />
              <button
                type="button"
                className="launch-chevron"
                aria-label={t('home.moreActions')}
                onClick={openLaunchMenu}
              >
                <ChevronDown size={14} />
              </button>
            </div>
          </div>
        </div>
      </div>

      {menuPos ? (
        <div
          className="context-menu"
          style={{ left: menuPos.x, top: menuPos.y }}
          onClick={(e) => e.stopPropagation()}
        >
          <div className="context-menu-header">{t('home.moreActions')}</div>
          <button
            type="button"
            className={`context-menu-item${injectEnabled ? ' selected' : ''}`}
            onClick={() => {
              setMenuPos(null);
              if (!injectEnabled) onToggleInject();
              onLaunch(true);
            }}
          >
            <span>{t('home.launchInject')}</span>
            {injectEnabled ? <Check size={13} /> : null}
          </button>
          <button
            type="button"
            className={`context-menu-item${!injectEnabled ? ' selected' : ''}`}
            onClick={() => {
              setMenuPos(null);
              if (injectEnabled) onToggleInject();
              onLaunch(false);
            }}
          >
            <span>{t('home.launchGame')}</span>
            {!injectEnabled ? <Check size={13} /> : null}
          </button>
          <div className="nav-divider" />
          <button
            type="button"
            className="context-menu-item"
            onClick={() => {
              setMenuPos(null);
              onPickGameExe();
            }}
          >
            <span>{t('home.menuPickGame')}</span>
          </button>
          <button
            type="button"
            className="context-menu-item"
            disabled={gameScanning}
            onClick={() => {
              setMenuPos(null);
              onScanGameExe();
            }}
          >
            <span>{gameScanning ? t('home.menuScanning') : t('home.menuScanGame')}</span>
          </button>
          <button
            type="button"
            className="context-menu-item"
            disabled={!snapshot.gameExe}
            onClick={() => {
              setMenuPos(null);
              onOpenGameDir();
            }}
          >
            <span>{t('home.menuOpenGameDir')}</span>
          </button>
          <button
            type="button"
            className="context-menu-item"
            onClick={() => {
              setMenuPos(null);
              onNavigate('server');
            }}
          >
            <span>{t('home.menuSwitchServer')}</span>
          </button>
        </div>
      ) : null}
    </section>
  );
}
