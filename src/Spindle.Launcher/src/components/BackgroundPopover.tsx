import { useState } from 'react';
import {
  Check,
  ChevronLeft,
  ChevronRight,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Pause,
  Play,
  RefreshCw,
} from 'lucide-react';
import { toMediaUrl } from '../api';
import { BUILTIN_BACKGROUND } from '../assets/builtinBackground';
import { useI18n } from '../i18n';
import type {
  BingBackgroundState,
  HoyoverseCatalog,
  LauncherPrefs,
  LocalMediaItem,
} from '../types';

export type PopoverTab = 'builtin' | 'hoyoverse' | 'bing' | 'local';

interface BackgroundPopoverProps {
  prefs: LauncherPrefs;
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
  onClose: () => void;
}

function initialTab(source: string): PopoverTab {
  if (source === 'hoyoverse') return 'hoyoverse';
  if (source === 'bing') return 'bing';
  if (source === 'local_file' || source === 'local_slideshow') return 'local';
  return 'builtin';
}

export function BackgroundPopover({
  prefs,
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
  onClose,
}: BackgroundPopoverProps) {
  const { t } = useI18n();
  const [tab, setTab] = useState<PopoverTab>(() => initialTab(prefs.backgroundSource));
  const [dateInput, setDateInput] = useState('');

  const handleTab = (next: PopoverTab) => {
    setTab(next);
    if (next === 'hoyoverse') onOpenHoyoverseTab();
  };

  return (
    <div className="bg-popover" onClick={(e) => e.stopPropagation()}>
      <div className="bg-source-tabs" role="tablist" aria-label={t('bg.title')}>
        {(
          [
            ['builtin', t('bg.tabBuiltin')],
            ['hoyoverse', t('bg.tabOfficial')],
            ['bing', t('bg.tabBing')],
            ['local', t('bg.tabLocal')],
          ] as [PopoverTab, string][]
        ).map(([id, label]) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={tab === id}
            className={`bg-source-tab${tab === id ? ' active' : ''}`}
            onClick={() => handleTab(id)}
          >
            {label}
          </button>
        ))}
      </div>

      {tab === 'builtin' ? (
        <div className="bg-pop-body">
          {(() => {
            const selected = prefs.backgroundSource === 'builtin';
            return (
              <button
                type="button"
                className={`wp-option${selected ? ' selected' : ''}`}
                style={{ height: 112 }}
                onClick={() => {
                  onSelectBuiltin();
                  onClose();
                }}
              >
                <img src={BUILTIN_BACKGROUND.posterSrc} alt={BUILTIN_BACKGROUND.label} />
                <span className="media-badge" style={{ top: 6, bottom: 'auto', left: 6 }}>
                  <Film size={10} />
                  <span>{prefs.allowVideoBackground ? t('settings.badgeVideo') : t('settings.badgeStill')}</span>
                </span>
                <span className="wp-option-label">
                  <span>{t('bg.builtinLabel')}</span>
                  {selected ? <Check size={13} color="#5fd1d3" /> : null}
                </span>
              </button>
            );
          })()}
        </div>
      ) : tab === 'hoyoverse' ? (
        <div className="bg-pop-body">
          <div className="bg-row-between">
            <div className="pivot" style={{ padding: 2 }}>
              <button
                type="button"
                className={`pivot-btn${prefs.hoyoverseRegion === 'cn' ? ' active' : ''}`}
                style={{ height: 22, padding: '0 9px', fontSize: 11 }}
                onClick={() => onSwitchHoyoverseRegion('cn')}
              >
                {t('bg.cn')}
              </button>
              <button
                type="button"
                className={`pivot-btn${prefs.hoyoverseRegion === 'global' ? ' active' : ''}`}
                style={{ height: 22, padding: '0 9px', fontSize: 11 }}
                onClick={() => onSwitchHoyoverseRegion('global')}
              >
                {t('bg.global')}
              </button>
            </div>
            <button
              type="button"
              className="btn-ghost"
              disabled={hoyoLoading}
              title={t('common.refresh')}
              onClick={onRefreshHoyoverse}
            >
              <RefreshCw size={13} className={hoyoLoading ? 'spin' : undefined} />
              <span>{t('common.refresh')}</span>
            </button>
          </div>

          {prefs.customBackgroundApiUrl ? (
            <div className="bg-note">当前使用自定义背景 API URL</div>
          ) : null}

          {hoyoLoading && !hoyoCatalog ? (
            <div className="bg-empty">{t('bg.fetching')}</div>
          ) : hoyoCatalog && hoyoCatalog.items.length > 0 ? (
            <div className="hoyo-grid scroller">
              {hoyoCatalog.items.map((item) => {
                const isVideo = item.bgType === 'BACKGROUND_TYPE_VIDEO' && !!item.videoUrl;
                const selected =
                  prefs.backgroundSource === 'hoyoverse' &&
                  prefs.hoyoverseSelectedId === item.id;
                const thumbSrc = item.cachedImagePath
                  ? toMediaUrl(item.cachedImagePath)
                  : item.imageUrl;
                const busy = hoyoPreparingId === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    className={`hoyo-card${selected ? ' selected' : ''}`}
                    aria-label={isVideo ? `官方视频背景 ${item.id}` : `官方静态背景 ${item.id}`}
                    disabled={busy}
                    onClick={() => onSelectHoyoverseItem(item.id)}
                  >
                    {thumbSrc ? (
                      <img src={thumbSrc} alt={item.id} loading="lazy" />
                    ) : (
                      <div className="hoyo-fallback">
                        <ImageIcon size={16} />
                      </div>
                    )}
                    {isVideo ? (
                      <span className="media-badge">
                        <Film size={10} />
                        <span>{prefs.allowVideoBackground ? t('settings.badgeVideo') : t('settings.badgeStill')}</span>
                      </span>
                    ) : null}
                    {busy ? <span className="hoyo-busy">{t('common.loading')}</span> : null}
                    {selected && !busy ? (
                      <span className="hoyo-check">
                        <Check size={11} />
                      </span>
                    ) : null}
                  </button>
                );
              })}
            </div>
          ) : (
            <div className="bg-empty">
              暂无数据，点击「刷新」从官方启动器接口获取。
            </div>
          )}
        </div>
      ) : tab === 'bing' ? (
        <div className="bg-pop-body">
          <div className="bg-row-between">
            <div>
              <div style={{ fontSize: 12, fontWeight: 500 }}>{t('bg.bingEnable')}</div>
              <div className="bg-note">{t('settings.bingHint')}</div>
            </div>
            <label className="switch-wrap">
              <input
                type="checkbox"
                role="switch"
                className="switch-input"
                checked={prefs.isBingBackgroundEnabled}
                onChange={(e) => onToggleBingEnabled(e.target.checked)}
              />
              <span className="switch-track" />
            </label>
          </div>

          <div className="bg-row-between">
            <div className="pivot" style={{ padding: 2 }}>
              <button
                type="button"
                className={`pivot-btn${prefs.bingMode !== 'random' ? ' active' : ''}`}
                style={{ height: 22, padding: '0 9px', fontSize: 11 }}
                onClick={() => onChangeBingMode('official')}
              >
                {t('settings.bingOfficial')}
              </button>
              <button
                type="button"
                className={`pivot-btn${prefs.bingMode === 'random' ? ' active' : ''}`}
                style={{ height: 22, padding: '0 9px', fontSize: 11 }}
                onClick={() => onChangeBingMode('random')}
              >
                {t('settings.bingRandom')}
              </button>
            </div>
            <button
              type="button"
              className="btn-secondary"
              style={{ height: 26, fontSize: 11.5 }}
              disabled={!prefs.isBingBackgroundEnabled || bingLoading}
              onClick={() => onFetchBingNext()}
            >
              {bingLoading ? t('bg.fetching') : t('bg.bingNext')}
            </button>
          </div>

          <div className="bg-date-row">
            <input
              type="text"
              className="input-box mono"
              style={{ flex: 1, height: 26, fontSize: 11 }}
              placeholder="按日期 YYYYMMDD"
              value={dateInput}
              maxLength={8}
              onChange={(e) => setDateInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                  if (prefs.isBingBackgroundEnabled && dateInput.trim().length === 8) {
                    onFetchBingNext(dateInput.trim());
                  }
                }
              }}
            />
            <button
              type="button"
              className="btn-secondary"
              style={{ height: 26, fontSize: 11.5 }}
              disabled={!prefs.isBingBackgroundEnabled || bingLoading || dateInput.trim().length !== 8}
              onClick={() => onFetchBingNext(dateInput.trim())}
            >
              查询
            </button>
          </div>

          {bingState?.currentMeta ? (
            <div className="bing-caption">
              <div className="bing-title">{bingState.currentMeta.title || bingState.currentMeta.startdate}</div>
              <div className="bing-copy">{bingState.currentMeta.copyright}</div>
              <div className="bg-note mono" style={{ marginTop: 3 }}>
                {bingState.currentMeta.startdate}
                {bingState.hasNextCached ? ' · 下一张已预缓存' : ''}
              </div>
            </div>
          ) : (
            <div className="bg-note">
              {prefs.isBingBackgroundEnabled ? '点击「下一张」加载壁纸。' : '尚未启用 Bing 壁纸联网。'}
            </div>
          )}
        </div>
      ) : (
        <div className="bg-pop-body">
          <div style={{ display: 'flex', gap: 6 }}>
            <button
              type="button"
              className="btn-secondary"
              style={{ flex: 1 }}
              onClick={onPickLocalFile}
            >
              <ImageIcon size={13} />
              <span>{t('bg.localFile')}</span>
            </button>
            <button
              type="button"
              className="btn-secondary"
              style={{ flex: 1 }}
              onClick={onPickSlideshowFolder}
            >
              <FolderOpen size={13} />
              <span>{t('bg.localFolder')}</span>
            </button>
          </div>

          {prefs.backgroundSource === 'local_file' && prefs.customWallpaperPath ? (
            <div className="bing-caption">
              <div className="bg-note">当前单文件</div>
              <div className="mono" style={{ fontSize: 10.5, wordBreak: 'break-all' }}>
                {prefs.customWallpaperPath}
              </div>
            </div>
          ) : null}

          {prefs.backgroundSource === 'local_slideshow' && prefs.backgroundSlideshowFolder ? (
            <div className="bing-caption">
              <div className="bg-note">当前幻灯片文件夹</div>
              <div className="mono" style={{ fontSize: 10.5, wordBreak: 'break-all', marginBottom: 6 }}>
                {prefs.backgroundSlideshowFolder}
              </div>
              {slideshowItems.length > 0 ? (
                <div className="slideshow-bar">
                  <span className="mono" style={{ fontSize: 11, color: 'var(--text-secondary)' }}>
                    {slideshowIndex + 1} / {slideshowItems.length}
                  </span>
                  <div style={{ display: 'flex', gap: 4 }}>
                    <button type="button" className="btn-ghost" onClick={onSlideshowPrev} aria-label={t('bg.prev')}>
                      <ChevronLeft size={14} />
                    </button>
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={onSlideshowTogglePause}
                      aria-label={slideshowPaused ? t('bg.resume') : t('bg.pause')}
                    >
                      {slideshowPaused ? <Play size={13} /> : <Pause size={13} />}
                    </button>
                    <button type="button" className="btn-ghost" onClick={onSlideshowNext} aria-label={t('bg.next')}>
                      <ChevronRight size={14} />
                    </button>
                  </div>
                </div>
              ) : (
                <div className="bg-note">该文件夹内未找到支持的图片/视频。</div>
              )}
            </div>
          ) : null}
        </div>
      )}
    </div>
  );
}
