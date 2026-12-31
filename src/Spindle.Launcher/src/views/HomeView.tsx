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
  downloadProgress,
  newsFeed,
  newsLoading,
  newsError,
  onRefreshNews,
  onOpenExternalUrl,
  onLaunch,
  onNavigate,
}: HomeViewProps) {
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
    <section className="home-view" aria-label="主页">
      <div className="home-rail-wrap" ref={wpWrapRef}>
        <div className="home-vertical-rail">
          <button
            type="button"
            className="rail-tool-btn"
            title="切换壁纸"
            aria-label="切换壁纸"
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
            title={injectEnabled ? '当前：启动并注入（点击切换启动游戏）' : '当前：启动游戏（点击启用注入）'}
            aria-label="切换注入模式"
            onClick={onToggleInject}
          >
            <Syringe size={16} />
          </button>
          <button
            type="button"
            className="rail-tool-btn"
            title="刷新本地状态"
            aria-label="刷新本地状态"
            onClick={onRefresh}
          >
            <RefreshCw size={15} />
          </button>
          <button
            type="button"
            className="rail-tool-btn"
            title="打开日志目录"
            aria-label="打开日志目录"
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
            <div className="card-tabs" role="tablist" aria-label="信息概览">
              <div className="card-tabs-left">
                <button
                  type="button"
                  role="tab"
                  aria-selected={infoTab === 'overview'}
                  className={`card-tab${infoTab === 'overview' ? ' active' : ''}`}
                  onClick={() => setInfoTab('overview')}
                >
                  概览
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={infoTab === 'logs'}
                  className={`card-tab${infoTab === 'logs' ? ' active' : ''}`}
                  onClick={() => setInfoTab('logs')}
                >
                  最近日志
                </button>
              </div>
            </div>
            <div className="card-body">
              {infoTab === 'overview' ? (
                <div className="overview-grid">
                  <div className="overview-row">
                    <span className="overview-key">目标游戏</span>
                    <button
                      type="button"
                      className="overview-val link-btn"
                      title={snapshot.gameExe ?? '点击选择 YuanShen.exe'}
                      onClick={onPickGameExe}
                    >
                      {snapshot.gameExe
                        ? `原神 PC · ${snapshot.activeMappingVersion ?? '未知版本'}`
                        : '未定位 · 点击选择'}
                    </button>
                  </div>
                  <div className="overview-row">
                    <span className="overview-key">核心映射</span>
                    <span className="overview-val mono">
                      {activeMapping
                        ? `${activeMapping.targetCount} 目标 / ${activeMapping.prologueCount} 校验`
                        : '缺失 core.json'}
                    </span>
                  </div>
                  <div className="overview-row">
                    <span className="overview-key">当前配置</span>
                    <span className="overview-val mono">
                      {fpsTarget} FPS · FOV {fovValue}° · {snapshot.loaderUi.toggle}
                      {snapshot.loaderUi.hideUid ? ' · 隐藏UID' : ''}
                    </span>
                  </div>
                  <div className="overview-row">
                    <span className="overview-key">上次注入</span>
                    <span className="overview-val">
                      {snapshot.lastResult
                        ? snapshot.lastResult.ok
                          ? `成功 · PID ${snapshot.lastResult.pid} · ${snapshot.lastResult.loadedMods} 模组`
                          : `失败 · 错误码 ${snapshot.lastResult.runtimeStatusCode ?? snapshot.lastResult.statusCode}`
                        : '暂无记录'}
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
                      <div className="log-mini-line">暂无运行日志</div>
                    )}
                  </div>
                  <div style={{ display: 'flex', justifyContent: 'flex-end', marginTop: 6 }}>
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={() => onNavigate('diagnostics', 'logs')}
                    >
                      查看完整日志
                    </button>
                  </div>
                </div>
              )}
            </div>
          </div>

          <div className="home-info-card home-news-card">
            <div className="card-tabs" role="tablist" aria-label="米游社官方资讯">
              <div className="card-tabs-left">
                <button
                  type="button"
                  role="tab"
                  aria-selected={newsTab === 'activity'}
                  className={`card-tab${newsTab === 'activity' ? ' active' : ''}`}
                  onClick={() => setNewsTab('activity')}
                >
                  活动
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={newsTab === 'announce'}
                  className={`card-tab${newsTab === 'announce' ? ' active' : ''}`}
                  onClick={() => setNewsTab('announce')}
                >
                  公告
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={newsTab === 'info'}
                  className={`card-tab${newsTab === 'info' ? ' active' : ''}`}
                  onClick={() => setNewsTab('info')}
                >
                  资讯
                </button>
              </div>
              <div className="card-tabs-actions">
                <button
                  type="button"
                  className="card-tab-icon"
                  title="刷新米游社资讯"
                  aria-label="刷新米游社资讯"
                  disabled={newsLoading}
                  onClick={onRefreshNews}
                >
                  <RefreshCw size={12.5} className={newsLoading ? 'spin' : undefined} />
                </button>
                <button
                  type="button"
                  className="card-tab-icon"
                  title="打开米游社原神官方主页"
                  aria-label="打开米游社原神官方主页"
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
                        暂时无法拉取米游社资讯
                      </span>
                      <button type="button" className="btn-ghost" onClick={onRefreshNews}>
                        重试
                      </button>
                    </div>
                  );
                }
                if (items.length === 0) {
                  return (
                    <div className="news-empty">
                      <span className="news-empty-text">暂无条目</span>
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
                <div className="summary-strip-title">随包模组</div>
                <div className="summary-strip-value tabular">
                  {snapshot.mods.length} 个已就绪 · {configurableCount} 个可配置
                </div>
              </div>
            </div>
            <button
              type="button"
              className="btn-secondary"
              onClick={() => onNavigate('mods', 'config')}
            >
              配置
            </button>
          </div>

          <div className="action-row">
            <button
              type="button"
              className={`icon-action-btn${downloadProgress?.active ? ' downloading' : ''}`}
              title={downloadProgress?.active ? '查看下载进度' : '下载与校验游戏'}
              aria-label={downloadProgress?.active ? '查看下载进度' : '下载与校验游戏'}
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
                <span>{injectEnabled ? '启动并注入' : '启动游戏'}</span>
              </button>
              <div className="launch-divider" />
              <button
                type="button"
                className="launch-chevron"
                aria-label="更多启动选项"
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
          <div className="context-menu-header">启动选项</div>
          <button
            type="button"
            className={`context-menu-item${injectEnabled ? ' selected' : ''}`}
            onClick={() => {
              setMenuPos(null);
              if (!injectEnabled) onToggleInject();
              onLaunch(true);
            }}
          >
            <span>启动并注入</span>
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
            <span>启动游戏</span>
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
            <span>选择 YuanShen.exe…</span>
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
            <span>{gameScanning ? '正在查找 YuanShen.exe…' : '全盘查找 YuanShen.exe'}</span>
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
            <span>打开游戏目录</span>
          </button>
        </div>
      ) : null}
    </section>
  );
}
