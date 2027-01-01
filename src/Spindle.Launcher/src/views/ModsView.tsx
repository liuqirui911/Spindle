import { useEffect, useMemo, useState } from 'react';
import {
  Download,
  ExternalLink,
  FolderOpen,
  RefreshCw,
  RotateCcw,
  Search,
  SlidersHorizontal,
  Trash2,
} from 'lucide-react';
import {
  SUPPORTED_LOCALES,
  localizeModField,
  localizeModSchema,
  normalizeLanguageSetting,
  resolveLocale,
  useI18n,
} from '../i18n';
import type {
  ModMarketCatalog,
  ModMarketProgressEvent,
  ModRecord,
  ModUiField,
  WorkspaceSnapshot,
} from '../types';
import { captureSpindleKey } from '../utils/keybind';

interface ModsViewProps {
  snapshot: WorkspaceSnapshot;
  initialTab?: string;
  marketCatalog: ModMarketCatalog | null;
  marketLoading: boolean;
  marketError: string | null;
  marketBusyId: string | null;
  marketProgress: ModMarketProgressEvent | null;
  onSaveModConfig: (modId: string, values: Record<string, string>) => Promise<void>;
  onResetModConfig: (modId: string) => Promise<void>;
  onSaveLoaderConfig: (toggle: string, scale: number, hideUid: boolean, language?: string) => Promise<void>;
  onOpenFolder: (path: string) => void;
  onRefreshMarket: (forceRefresh: boolean) => void;
  onInstallMarketMod: (modId: string) => Promise<void>;
  onUninstallMod: (modId: string) => Promise<void>;
  onOpenExternalUrl: (url: string) => void;
}

const LOADER_TARGET_ID = '__loader__';

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

function isTruthyValue(v: string | undefined): boolean {
  if (!v) return false;
  return ['1', 'true', 'on', 'yes'].includes(v.trim().toLowerCase());
}

interface NumericFieldControlProps {
  field: ModUiField;
  value: string;
  onCommit: (nextVal: string) => void;
}

function NumericFieldControl({
  field,
  label,
  value,
  onCommit,
}: NumericFieldControlProps & { label: string }) {
  const { t } = useI18n();
  const min = field.min ?? 0;
  const max = field.max ?? 100;
  const step = field.step ?? (field.type === 'int' ? 1 : 0.1);
  const numeric = Number.isFinite(Number(value)) ? Number(value) : Number(field.default ?? min);
  const clamped = Math.min(max, Math.max(min, numeric));
  const [draft, setDraft] = useState(String(clamped));
  const [editing, setEditing] = useState(false);

  useEffect(() => {
    if (!editing) setDraft(value);
  }, [value, editing]);

  const progressPct = max > min ? ((clamped - min) / (max - min)) * 100 : 0;

  const commitDraft = () => {
    setEditing(false);
    const parsed = Number(draft.trim());
    if (!Number.isFinite(parsed)) {
      setDraft(value);
      return;
    }
    const bounded = Math.min(max, Math.max(min, parsed));
    const formatted =
      field.type === 'int' ? String(Math.round(bounded)) : String(Number(bounded.toFixed(3)));
    setDraft(formatted);
    if (formatted !== value) onCommit(formatted);
  };

  return (
    <div className="field-control">
      <input
        type="range"
        className="spindle-slider"
        min={min}
        max={max}
        step={step}
        value={clamped}
        aria-label={label}
        aria-valuetext={`${clamped}${field.unit ?? ''}`}
        style={
          {
            '--attr-min': min,
            '--attr-max': max,
            '--control-value': clamped,
            '--slider-progress': `${Math.max(0, Math.min(100, progressPct))}%`,
          } as React.CSSProperties
        }
        onChange={(e) => {
          const v = e.target.value;
          setDraft(v);
          onCommit(v);
        }}
      />
      {editing ? (
        <input
          type="text"
          className="value-edit-input"
          value={draft}
          autoFocus
          aria-label={label}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commitDraft}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              commitDraft();
            } else if (e.key === 'Escape') {
              setDraft(value);
              setEditing(false);
            }
          }}
        />
      ) : (
        <button
          type="button"
          className="value-readout"
          title={t('mods.exactValueTitle')}
          onClick={() => {
            setDraft(value);
            setEditing(true);
          }}
        >
          <span>{value}</span>
          {field.unit ? <span style={{ color: 'var(--text-tertiary)' }}>{field.unit}</span> : null}
        </button>
      )}
    </div>
  );
}

interface StringFieldControlProps {
  label: string;
  value: string;
  onCommit: (nextVal: string) => void;
}

function StringFieldControl({ label, value, onCommit }: StringFieldControlProps) {
  const [draft, setDraft] = useState(value);
  useEffect(() => {
    setDraft(value);
  }, [value]);

  const commit = () => {
    if (draft !== value) onCommit(draft);
  };

  return (
    <input
      type="text"
      className="input-box"
      style={{ width: 196 }}
      value={draft}
      aria-label={label}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          commit();
        } else if (e.key === 'Escape') {
          setDraft(value);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}

export function ModsView({
  snapshot,
  initialTab,
  marketCatalog,
  marketLoading,
  marketError,
  marketBusyId,
  marketProgress,
  onSaveModConfig,
  onResetModConfig,
  onSaveLoaderConfig,
  onOpenFolder,
  onRefreshMarket,
  onInstallMarketMod,
  onUninstallMod,
  onOpenExternalUrl,
}: ModsViewProps) {
  const { t, locale, setting: langSetting, setSetting: setLangSetting } = useI18n();
  const systemLocaleName =
    SUPPORTED_LOCALES.find((l) => l.code === resolveLocale('auto'))?.nativeName ?? 'English';
  const [tab, setTab] = useState<'list' | 'market' | 'config'>(
    initialTab === 'config' ? 'config' : initialTab === 'market' ? 'market' : 'list',
  );
  const [modQuery, setModQuery] = useState('');
  const [marketQuery, setMarketQuery] = useState('');
  const [marketFilter, setMarketFilter] = useState<'all' | 'updates' | 'available' | 'installed'>('all');
  const [confirmUninstallId, setConfirmUninstallId] = useState<string | null>(null);
  const [fieldQuery, setFieldQuery] = useState('');
  const [selectedTarget, setSelectedTarget] = useState<string>(LOADER_TARGET_ID);
  const [capturingKey, setCapturingKey] = useState<string | null>(null);

  const configurableMods = useMemo(
    () => snapshot.mods.filter((m): m is ModRecord & { uiSchema: NonNullable<ModRecord['uiSchema']> } => m.uiSchema !== null),
    [snapshot.mods],
  );

  useEffect(() => {
    if (initialTab === 'config') setTab('config');
    else if (initialTab === 'market') setTab('market');
    else if (initialTab === 'list') setTab('list');
  }, [initialTab]);

  useEffect(() => {
    if (tab === 'market' && !marketCatalog && !marketLoading && !marketError) {
      onRefreshMarket(false);
    }
  }, [tab, marketCatalog, marketLoading, marketError, onRefreshMarket]);

  useEffect(() => {
    if (!confirmUninstallId) return;
    const timer = window.setTimeout(() => setConfirmUninstallId(null), 4000);
    return () => window.clearTimeout(timer);
  }, [confirmUninstallId]);

  useEffect(() => {
    if (selectedTarget === LOADER_TARGET_ID) return;
    if (!configurableMods.some((m) => m.id === selectedTarget)) {
      setSelectedTarget(configurableMods[0]?.id ?? LOADER_TARGET_ID);
    }
  }, [configurableMods, selectedTarget]);

  useEffect(() => {
    if (configurableMods.length > 0 && selectedTarget === LOADER_TARGET_ID && !capturingKey) {
      setSelectedTarget(configurableMods[0].id);
    }
  }, [configurableMods.length]);

  const activeMod = configurableMods.find((m) => m.id === selectedTarget) ?? null;

  useEffect(() => {
    if (!capturingKey) return;
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') {
        setCapturingKey(null);
        return;
      }
      const mapped = captureSpindleKey(event);
      if (!mapped) return;
      if (capturingKey === '__loader_toggle__') {
        void onSaveLoaderConfig(mapped, snapshot.loaderUi.scale, snapshot.loaderUi.hideUid);
      } else if (activeMod) {
        void onSaveModConfig(activeMod.id, { [capturingKey]: mapped });
      }
      setCapturingKey(null);
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [capturingKey, activeMod, onSaveModConfig, onSaveLoaderConfig, snapshot.loaderUi]);

  const filteredMods = useMemo(() => {
    const q = modQuery.trim().toLowerCase();
    if (!q) return snapshot.mods;
    return snapshot.mods.filter((m) => {
      const loc = m.uiSchema ? localizeModSchema(m.uiSchema, locale) : null;
      return (
        m.id.toLowerCase().includes(q) ||
        m.dirName.toLowerCase().includes(q) ||
        (loc?.title.toLowerCase().includes(q) ?? false) ||
        (loc?.description.toLowerCase().includes(q) ?? false)
      );
    });
  }, [snapshot.mods, modQuery, locale]);

  const filteredFields = useMemo(() => {
    if (!activeMod) return [];
    const q = fieldQuery.trim().toLowerCase();
    if (!q) return activeMod.uiSchema.fields;
    return activeMod.uiSchema.fields.filter((f) => {
      const loc = localizeModField(activeMod.uiSchema, f, locale);
      return (
        loc.label.toLowerCase().includes(q) ||
        f.key.toLowerCase().includes(q) ||
        (loc.hint?.toLowerCase().includes(q) ?? false)
      );
    });
  }, [activeMod, fieldQuery, locale]);

  const missingCount = snapshot.mods.filter((m) => !m.dllExists).length;

  const filteredMarketMods = useMemo(() => {
    const items = marketCatalog?.mods ?? [];
    const q = marketQuery.trim().toLowerCase();
    return items.filter((item) => {
      if (marketFilter === 'updates' && !item.updateAvailable) return false;
      if (marketFilter === 'available' && item.installed) return false;
      if (marketFilter === 'installed' && !item.installed) return false;
      if (!q) return true;
      return (
        item.id.toLowerCase().includes(q) ||
        item.dirName.toLowerCase().includes(q) ||
        item.title.toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q)
      );
    });
  }, [marketCatalog, marketQuery, marketFilter]);

  const handleUninstallClick = (modId: string) => {
    if (confirmUninstallId !== modId) {
      setConfirmUninstallId(modId);
      return;
    }
    setConfirmUninstallId(null);
    void onUninstallMod(modId);
  };

  return (
    <section className="curtain-page" aria-label={t('mods.label')}>
      <div className="page-header">
        <div className="page-title-group">
          <h1 className="page-title">{t('mods.title')}</h1>
          <span className="page-count tabular">
            {t('mods.count', { count: snapshot.mods.length })}
            {missingCount > 0 ? t('mods.missing', { count: missingCount }) : ''}
          </span>
        </div>
        <div className="pivot" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'list'}
            className={`pivot-btn${tab === 'list' ? ' active' : ''}`}
            onClick={() => setTab('list')}
          >
            {t('mods.tabList')}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'market'}
            className={`pivot-btn${tab === 'market' ? ' active' : ''}`}
            onClick={() => setTab('market')}
          >
            {t('mods.tabMarket')}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'config'}
            className={`pivot-btn${tab === 'config' ? ' active' : ''}`}
            onClick={() => setTab('config')}
          >
            {t('mods.tabConfig')}
          </button>
        </div>
      </div>

      {tab === 'list' ? (
        <>
          <div className="mods-toolbar">
            <div className="search-wrap">
              <Search />
              <input
                type="search"
                className="input-box"
                placeholder={t('mods.searchPlaceholder')}
                value={modQuery}
                onChange={(e) => setModQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && (e.nativeEvent.isComposing || e.keyCode === 229)) {
                    e.preventDefault();
                  }
                }}
              />
            </div>
            <span style={{ fontSize: 11.5, color: 'var(--text-tertiary)' }}>
              {t('mods.hotReloadHint')}
            </span>
          </div>

          <div className="scroller" style={{ flex: 1, minHeight: 0 }}>
            <div className="mods-grid">
              {filteredMods.map((mod) => {
                const loc = mod.uiSchema ? localizeModSchema(mod.uiSchema, locale) : null;
                return (
                <article key={mod.id} className="card mod-card">
                  <div className="mod-card-head">
                    <div style={{ minWidth: 0 }}>
                      <div className="mod-name-row">
                        <span className="mod-title">{loc?.title ?? mod.dirName}</span>
                        <span className="tag mono">v{mod.version}</span>
                        <span className={`tag ${mod.dllExists ? 'ok' : 'err'}`}>
                          {mod.dllExists ? formatBytes(mod.dllSizeBytes) : t('mods.dllMissing')}
                        </span>
                      </div>
                      <div className="mod-id">{mod.id}</div>
                    </div>
                  </div>
                  <div className="mod-desc">
                    {loc?.description ?? t('mods.noUiDesc')}
                  </div>
                  <div className="mod-meta-row">
                    {Object.entries(mod.dependencies).map(([dep, ver]) => (
                      <span key={dep} className="tag mono">
                        {dep} {ver}
                      </span>
                    ))}
                    {mod.uiSchema ? (
                      <span className="tag tabular">{t('mods.fieldCount', { count: mod.uiSchema.fields.length })}</span>
                    ) : null}
                  </div>
                  <div className="mod-actions">
                    <button
                      type="button"
                      className={`btn-danger-ghost${confirmUninstallId === mod.id ? ' armed' : ''}`}
                      disabled={marketBusyId !== null}
                      onClick={() => handleUninstallClick(mod.id)}
                    >
                      <Trash2 size={13} />
                      <span>
                        {confirmUninstallId === mod.id
                          ? t('mods.marketConfirmUninstall')
                          : t('mods.marketUninstall')}
                      </span>
                    </button>
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={() => onOpenFolder(mod.modDir)}
                    >
                      <FolderOpen size={13} />
                      <span>{t('mods.dirBtn')}</span>
                    </button>
                    {mod.uiSchema ? (
                      <button
                        type="button"
                        className="btn-secondary"
                        onClick={() => {
                          setSelectedTarget(mod.id);
                          setFieldQuery('');
                          setTab('config');
                        }}
                      >
                        <SlidersHorizontal size={13} />
                        <span>{t('mods.editBtn')}</span>
                      </button>
                    ) : null}
                  </div>
                </article>
                );
              })}
            </div>
            {filteredMods.length === 0 ? (
              <div className="empty-state">{t('mods.emptySearch')}</div>
            ) : null}
          </div>
        </>
      ) : tab === 'market' ? (
        <>
          <div className="mods-toolbar" style={{ flexWrap: 'wrap' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap', flex: 1, minWidth: 260 }}>
              <div className="search-wrap" style={{ minWidth: 200, flex: '1 1 220px', maxWidth: 300 }}>
                <Search />
                <input
                  type="search"
                  className="input-box"
                  placeholder={t('mods.marketSearchPlaceholder')}
                  value={marketQuery}
                  onChange={(e) => setMarketQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && (e.nativeEvent.isComposing || e.keyCode === 229)) {
                      e.preventDefault();
                    }
                  }}
                />
              </div>
              <div className="pivot" role="tablist">
                {(
                  [
                    ['all', t('mods.marketFilterAll')],
                    ['updates', t('mods.marketFilterUpdates')],
                    ['available', t('mods.marketFilterAvailable')],
                    ['installed', t('mods.marketFilterInstalled')],
                  ] as const
                ).map(([key, label]) => (
                  <button
                    key={key}
                    type="button"
                    role="tab"
                    aria-selected={marketFilter === key}
                    className={`pivot-btn${marketFilter === key ? ' active' : ''}`}
                    onClick={() => setMarketFilter(key)}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>
            <div className="market-source-bar">
              {marketCatalog?.fromCache ? (
                <span className="market-cache-note">{t('mods.marketFromCache')}</span>
              ) : null}
              <button
                type="button"
                className="btn-ghost"
                onClick={() =>
                  onOpenExternalUrl(
                    marketCatalog?.repoUrl ?? 'https://github.com/Spindle-Genshin/Spindle-Mods',
                  )
                }
              >
                <ExternalLink size={13} />
                <span>{t('mods.marketSourceRepo')}</span>
              </button>
              <button
                type="button"
                className="btn-secondary"
                disabled={marketLoading}
                onClick={() => onRefreshMarket(true)}
              >
                <RefreshCw size={13} className={marketLoading ? 'spin' : undefined} />
                <span>{t('common.refresh')}</span>
              </button>
            </div>
          </div>

          <div className="scroller" style={{ flex: 1, minHeight: 0 }}>
            {marketLoading && !marketCatalog ? (
              <div className="empty-state">{t('mods.marketLoading')}</div>
            ) : marketError && !marketCatalog ? (
              <div className="empty-state" style={{ flexDirection: 'column', gap: 10 }}>
                <div>{t('mods.marketLoadFailed')}</div>
                <div style={{ fontSize: 11.5, color: 'var(--text-tertiary)', maxWidth: 520, wordBreak: 'break-all' }}>
                  {marketError}
                </div>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => onRefreshMarket(true)}
                >
                  <RefreshCw size={13} />
                  <span>{t('common.retry')}</span>
                </button>
              </div>
            ) : (
              <>
                <div className="market-list">
                  {filteredMarketMods.map((item) => {
                    const localMatch = snapshot.mods.find(
                      (m) => m.id.toLowerCase() === item.id.toLowerCase(),
                    );
                    const loc = localMatch?.uiSchema
                      ? localizeModSchema(localMatch.uiSchema, locale)
                      : null;
                    const displayTitle = loc?.title ?? item.title;
                    const displayDesc = loc?.description ?? item.description;
                    const isBusy = marketBusyId === item.id;
                    const activeProgress =
                      isBusy && marketProgress?.modId === item.id ? marketProgress : null;
                    const pct =
                      activeProgress && activeProgress.bytesTotal > 0
                        ? Math.min(
                            100,
                            Math.round(
                              (activeProgress.bytesDownloaded / activeProgress.bytesTotal) * 100,
                            ),
                          )
                        : activeProgress?.phase === 'done'
                          ? 100
                          : 0;
                    const statusTone = !item.installed
                      ? 'none'
                      : item.updateAvailable
                        ? 'warn'
                        : 'ok';
                    const statusLabel = !item.installed
                      ? t('mods.marketStatusNotInstalled')
                      : item.updateAvailable
                        ? t('mods.marketStatusUpdate')
                        : t('mods.marketStatusInstalled');
                    const primaryActionLabel = isBusy
                      ? t('mods.marketInstalling')
                      : !item.installed
                        ? t('mods.marketInstall')
                        : item.updateAvailable
                          ? t('mods.marketUpdate')
                          : t('mods.marketReinstall');
                    const depText = Object.entries(item.dependencies)
                      .map(([dep, ver]) => `${dep} ${ver}`)
                      .join(' · ');

                    return (
                      <article key={item.id} className="market-row">
                        <div className="market-row-main">
                          <div className="market-row-title-line">
                            <span className="mod-title">{displayTitle}</span>
                            <span className="market-row-ver mono">v{item.version}</span>
                            <span className="market-row-id mono">{item.id}</span>
                          </div>
                          <div className="market-row-desc">
                            {displayDesc || t('mods.noUiDesc')}
                          </div>
                          <div className="market-row-meta mono tabular">
                            {formatBytes(item.totalSize)} · {t('mods.marketFileCount', { count: item.fileCount })}
                            {depText ? ` · ${depText}` : ''}
                          </div>
                        </div>

                        <div className="market-row-side">
                          <span className={`market-status-dot ${statusTone}`}>
                            <i />
                            {statusLabel}
                          </span>
                          <div className="market-row-actions">
                            {item.installed ? (
                              <button
                                type="button"
                                className={`btn-danger-ghost${confirmUninstallId === item.id ? ' armed' : ''}`}
                                disabled={marketBusyId !== null}
                                onClick={() => handleUninstallClick(item.id)}
                              >
                                <Trash2 size={13} />
                                <span>
                                  {confirmUninstallId === item.id
                                    ? t('mods.marketConfirmUninstall')
                                    : t('mods.marketUninstall')}
                                </span>
                              </button>
                            ) : null}
                            {localMatch?.uiSchema ? (
                              <button
                                type="button"
                                className="btn-ghost"
                                onClick={() => {
                                  setSelectedTarget(localMatch.id);
                                  setFieldQuery('');
                                  setTab('config');
                                }}
                              >
                                <SlidersHorizontal size={13} />
                                <span>{t('mods.marketConfigure')}</span>
                              </button>
                            ) : null}
                            <button
                              type="button"
                              className={!item.installed || item.updateAvailable ? 'btn-primary' : 'btn-secondary'}
                              disabled={marketBusyId !== null}
                              onClick={() => void onInstallMarketMod(item.id)}
                            >
                              <Download size={13} />
                              <span>{primaryActionLabel}</span>
                            </button>
                          </div>
                        </div>

                        {activeProgress ? (
                          <div className="market-row-progress">
                            <div className="market-progress-meta">
                              <span>{activeProgress.message}</span>
                              <span className="mono tabular">{pct}%</span>
                            </div>
                            <div className="market-progress-track">
                              <div className="market-progress-fill" style={{ width: `${pct}%` }} />
                            </div>
                          </div>
                        ) : null}
                      </article>
                    );
                  })}
                </div>
                {filteredMarketMods.length === 0 ? (
                  <div className="empty-state">{t('mods.marketEmpty')}</div>
                ) : null}
              </>
            )}
          </div>
        </>
      ) : (
        <div className="config-split">
          <nav className="config-sidebar scroller" aria-label={t('mods.configPagesLabel')}>
            {configurableMods.map((mod) => {
              const loc = localizeModSchema(mod.uiSchema, locale);
              return (
              <button
                key={mod.id}
                type="button"
                className={`config-nav-btn${selectedTarget === mod.id ? ' active' : ''}`}
                onClick={() => {
                  setSelectedTarget(mod.id);
                  setFieldQuery('');
                  setCapturingKey(null);
                }}
              >
                <span className="config-nav-title">{loc.title}</span>
                <span className="config-nav-sub mono">
                  {t('mods.configSub', { file: mod.uiSchema.configFile, count: mod.uiSchema.fields.length })}
                </span>
              </button>
              );
            })}
            <div className="nav-divider" />
            <button
              type="button"
              className={`config-nav-btn${selectedTarget === LOADER_TARGET_ID ? ' active' : ''}`}
              onClick={() => {
                setSelectedTarget(LOADER_TARGET_ID);
                setFieldQuery('');
                setCapturingKey(null);
              }}
            >
              <span className="config-nav-title">{t('mods.loaderTitle')}</span>
              <span className="config-nav-sub mono">{t('mods.loaderSub')}</span>
            </button>
          </nav>

          <div className="config-panel">
            {selectedTarget === LOADER_TARGET_ID ? (
              <>
                <div className="config-panel-header">
                  <div>
                    <div style={{ fontSize: 15, fontWeight: 600 }}>{t('mods.loaderTitle')}</div>
                    <p className="config-panel-desc">{t('mods.loaderDesc')}</p>
                  </div>
                </div>
                <div className="field-list scroller">
                  <div className="field-row">
                    <div className="field-info">
                      <div className="field-label">{t('mods.loaderToggle')}</div>
                      <div className="field-hint">{t('mods.loaderToggleHint')}</div>
                    </div>
                    <div className="field-control">
                      <button
                        type="button"
                        className={`keycap-btn${capturingKey === '__loader_toggle__' ? ' capturing' : ''}`}
                        onClick={() =>
                          setCapturingKey(
                            capturingKey === '__loader_toggle__' ? null : '__loader_toggle__',
                          )
                        }
                        onContextMenu={(e) => {
                          e.preventDefault();
                          void onSaveLoaderConfig(
                            'PAUSE',
                            snapshot.loaderUi.scale,
                            snapshot.loaderUi.hideUid,
                          );
                        }}
                      >
                        {capturingKey === '__loader_toggle__' ? t('common.pressKey') : snapshot.loaderUi.toggle}
                      </button>
                    </div>
                  </div>

                  <div className="field-row">
                    <div className="field-info">
                      <div className="field-label">{t('mods.loaderScale')}</div>
                      <div className="field-hint">{t('mods.loaderScaleHint')}</div>
                    </div>
                    <NumericFieldControl
                      label={t('mods.loaderScale')}
                      field={{
                        key: 'scale',
                        label: t('mods.loaderScale'),
                        type: 'int',
                        min: 65,
                        max: 100,
                        step: 1,
                        default: 85,
                        unit: '%',
                      }}
                      value={String(snapshot.loaderUi.scale)}
                      onCommit={(nextVal) => {
                        const n = Math.min(100, Math.max(65, Math.round(Number(nextVal) || 85)));
                        void onSaveLoaderConfig(
                          snapshot.loaderUi.toggle,
                          n,
                          snapshot.loaderUi.hideUid,
                        );
                      }}
                    />
                  </div>

                  <div className="field-row">
                    <div className="field-info">
                      <div className="field-label">{t('mods.loaderHideUid')}</div>
                      <div className="field-hint">{t('mods.loaderHideUidHint')}</div>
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

                  <div className="field-row">
                    <div className="field-info">
                      <div className="field-label">{t('mods.loaderLanguage')}</div>
                      <div className="field-hint">{t('mods.loaderLanguageHint')}</div>
                    </div>
                    <select
                      className="native-select"
                      aria-label={t('mods.loaderLanguage')}
                      value={langSetting}
                      onChange={(e) => {
                        const next = normalizeLanguageSetting(e.target.value);
                        setLangSetting(next);
                        void onSaveLoaderConfig(
                          snapshot.loaderUi.toggle,
                          snapshot.loaderUi.scale,
                          snapshot.loaderUi.hideUid,
                          next,
                        );
                      }}
                    >
                      <option value="auto">{t('settings.languageAuto', { lang: systemLocaleName })}</option>
                      {SUPPORTED_LOCALES.map((loc) => (
                        <option key={loc.code} value={loc.code}>
                          {loc.nativeName}
                        </option>
                      ))}
                    </select>
                  </div>
                </div>
              </>
            ) : activeMod ? (
              (() => {
                const activeSchemaLoc = localizeModSchema(activeMod.uiSchema, locale);
                return (
              <>
                <div className="config-panel-header">
                  <div style={{ minWidth: 0 }}>
                    <div style={{ fontSize: 15, fontWeight: 600 }}>{activeSchemaLoc.title}</div>
                    <p className="config-panel-desc">{activeSchemaLoc.description}</p>
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    {activeMod.uiSchema.fields.length > 8 ? (
                      <div className="search-wrap" style={{ width: 176 }}>
                        <Search />
                        <input
                          type="search"
                          className="input-box"
                          placeholder={t('mods.filterFields')}
                          value={fieldQuery}
                          onChange={(e) => setFieldQuery(e.target.value)}
                        />
                      </div>
                    ) : null}
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => void onResetModConfig(activeMod.id)}
                    >
                      <RotateCcw size={13} />
                      <span>{t('common.resetDefault')}</span>
                    </button>
                  </div>
                </div>

                <div className="field-list scroller" style={{ flex: 1, minHeight: 0 }}>
                  {filteredFields.map((field) => {
                    const fLoc = localizeModField(activeMod.uiSchema, field, locale);
                    const currentValue = activeMod.configValues[field.key] ?? '';
                    const modeKey = `${field.key}_mode`;
                    const isHold =
                      field.holdMode && (activeMod.configValues[modeKey] ?? 'TOGGLE') === 'HOLD';
                    const isCapturing = capturingKey === field.key;
                    const defaultKey =
                      typeof field.default === 'string' ? field.default : String(field.default ?? '');

                    return (
                      <div key={field.key} className="field-row">
                        <div className="field-info">
                          <div className="field-label">{fLoc.label}</div>
                          {fLoc.hint ? <div className="field-hint">{fLoc.hint}</div> : null}
                        </div>

                        {field.type === 'bool' ? (
                          <label className="switch-wrap">
                            <input
                              type="checkbox"
                              role="switch"
                              className="switch-input"
                              checked={isTruthyValue(currentValue)}
                              aria-label={fLoc.label}
                              onChange={(e) =>
                                void onSaveModConfig(activeMod.id, {
                                  [field.key]: e.target.checked ? '1' : '0',
                                })
                              }
                            />
                            <span className="switch-track" />
                          </label>
                        ) : field.type === 'int' || field.type === 'float' ? (
                          <NumericFieldControl
                            field={field}
                            label={fLoc.label}
                            value={currentValue}
                            onCommit={(nextVal) =>
                              void onSaveModConfig(activeMod.id, { [field.key]: nextVal })
                            }
                          />
                        ) : field.type === 'key' ? (
                          <div className="field-control">
                            {field.holdMode ? (
                              <button
                                type="button"
                                className={`mode-pill${isHold ? ' hold' : ''}`}
                                title={t('mods.modeSwitchTitle')}
                                onClick={() =>
                                  void onSaveModConfig(activeMod.id, {
                                    [modeKey]: isHold ? 'TOGGLE' : 'HOLD',
                                  })
                                }
                              >
                                {isHold ? 'HOLD' : 'TOGGLE'}
                              </button>
                            ) : null}
                            <button
                              type="button"
                              className={`keycap-btn${isCapturing ? ' capturing' : ''}${isHold ? ' hold' : ''}`}
                              title={t('common.rebindHint')}
                              onClick={() => setCapturingKey(isCapturing ? null : field.key)}
                              onContextMenu={(e) => {
                                e.preventDefault();
                                const updates: Record<string, string> = { [field.key]: defaultKey };
                                if (field.holdMode) updates[modeKey] = 'TOGGLE';
                                void onSaveModConfig(activeMod.id, updates);
                              }}
                            >
                              {isCapturing ? t('common.pressKey') : currentValue || defaultKey}
                            </button>
                          </div>
                        ) : (
                          <StringFieldControl
                            label={fLoc.label}
                            value={currentValue}
                            onCommit={(nextVal) =>
                              void onSaveModConfig(activeMod.id, { [field.key]: nextVal })
                            }
                          />
                        )}
                      </div>
                    );
                  })}
                  {filteredFields.length === 0 ? (
                    <div className="empty-state">{t('mods.noFieldMatch')}</div>
                  ) : null}
                </div>
              </>
                );
              })()
            ) : (
              <div className="empty-state">{t('mods.noConfigurable')}</div>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
