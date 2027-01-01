import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  CircleAlert,
  FolderOpen,
  RefreshCw,
} from 'lucide-react';
import {
  cancelGameServerSwitch,
  getGameServerProgress,
  getGameServerState,
  onServerProgress,
  previewGameServerSwitch,
  switchGameServer,
} from '../api';
import { useI18n, type TranslationKey } from '../i18n';
import type {
  ServerProgressEvent,
  ServerState,
  SwitchPreview,
  WorkspaceSnapshot,
} from '../types';

interface ServerViewProps {
  snapshot: WorkspaceSnapshot;
  onRefreshWorkspace: () => void;
  onOpenFolder: (path: string) => void;
  onToast: (title: string, message: string | undefined, tone: 'info' | 'ok' | 'warn' | 'error') => void;
}

function gameDirFromExe(exe: string | null | undefined): string | null {
  if (!exe) return null;
  const normalized = exe.replace(/\//g, '\\');
  const idx = normalized.lastIndexOf('\\');
  return idx > 0 ? normalized.slice(0, idx) : null;
}

function formatBytes(value: number | null | undefined): string {
  if (!value || value <= 0) return '0 B';
  const units = ['B', 'KiB', 'MiB', 'GiB'];
  let v = value;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i += 1;
  }
  return `${v >= 100 || i === 0 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`;
}

function schemeLabelKey(id: string): TranslationKey {
  if (id === 'os') return 'server.schemeOs';
  if (id === 'bili') return 'server.schemeBili';
  return 'server.schemeCn';
}

export function ServerView({
  snapshot,
  onRefreshWorkspace,
  onOpenFolder,
  onToast,
}: ServerViewProps) {
  const { t } = useI18n();
  const gameDir = useMemo(() => gameDirFromExe(snapshot.gameExe), [snapshot.gameExe]);
  const [state, setState] = useState<ServerState | null>(null);
  const [loadingState, setLoadingState] = useState(false);
  const [stateError, setStateError] = useState<string | null>(null);
  const [target, setTarget] = useState<string | null>(null);
  const [preview, setPreview] = useState<SwitchPreview | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [progress, setProgress] = useState<ServerProgressEvent | null>(null);
  const [switchError, setSwitchError] = useState<string | null>(null);

  const loadState = useCallback(async () => {
    setLoadingState(true);
    setStateError(null);
    try {
      const next = await getGameServerState(gameDir);
      setState(next);
    } catch (err) {
      setStateError(String(err));
    } finally {
      setLoadingState(false);
    }
  }, [gameDir]);

  useEffect(() => {
    void loadState();
  }, [loadState, snapshot.serverState?.current]);

  useEffect(() => {
    let alive = true;
    void getGameServerProgress().then((latest) => {
      if (alive && latest && latest.phase !== 'done' && latest.phase !== 'error' && latest.phase !== 'cancelled') {
        setProgress(latest);
      }
    });
    let unlisten: (() => void) | null = null;
    void onServerProgress((event) => {
      if (alive) setProgress(event);
    }).then((fn) => {
      if (alive) unlisten = fn;
      else fn();
    });
    return () => {
      alive = false;
      if (unlisten) unlisten();
    };
  }, []);

  const runPreview = useCallback(
    async (targetId: string) => {
      setTarget(targetId);
      setPreview(null);
      setPreviewError(null);
      setConfirming(false);
      setSwitchError(null);
      setPreviewLoading(true);
      try {
        const result = await previewGameServerSwitch(gameDir || state?.gameDir || null, targetId);
        setPreview(result);
      } catch (err) {
        setPreviewError(String(err));
      } finally {
        setPreviewLoading(false);
      }
    },
    [gameDir, state?.gameDir],
  );

  const gameRunning = snapshot.gameRunningPids.length > 0;

  const executeSwitch = useCallback(async () => {
    if (!target || busy) return;
    setBusy(true);
    setProgress(null);
    setSwitchError(null);
    setConfirming(false);
    try {
      const result = await switchGameServer(gameDir || state?.gameDir || null, target);
      setState(result.state);
      setPreview(null);
      setTarget(null);
      setProgress({
        phase: 'done',
        message: t('server.switchOk'),
        currentItem: '',
        downloadedBytes: result.downloadedBytes,
        totalDownloadBytes: result.downloadedBytes,
        completedUnits: 1,
        totalUnits: 1,
        percent: 100,
        timestampMs: Date.now(),
      });
      onToast(
        t('server.switchOk'),
        t('server.switchOkDesc', { target: t(schemeLabelKey(result.to)) }),
        'ok',
      );
      onRefreshWorkspace();
    } catch (err) {
      const message = String(err);
      setSwitchError(message);
      onToast(t('server.switchFail'), message, 'error');
    } finally {
      setBusy(false);
    }
  }, [busy, gameDir, onRefreshWorkspace, onToast, state?.gameDir, t, target]);

  const handleSelect = (id: string) => {
    if (busy) return;
    void runPreview(id);
  };

  const activeScheme = state?.schemes.find((s) => s.id === state.current);
  const targetScheme = state?.schemes.find((s) => s.id === target);
  const blockers = Array.from(new Set([...(state?.blockers ?? []), ...(preview?.blockers ?? [])]));
  const warnings = Array.from(new Set([...(state?.warnings ?? []), ...(preview?.warnings ?? [])]));
  const canSwitch = Boolean(
    target &&
      preview &&
      !previewLoading &&
      !busy &&
      !gameRunning &&
      !preview.upToDate &&
      preview.blockers.length === 0 &&
      state?.detected,
  );

  const sdkActionText = preview
    ? preview.sdkAction === 'install'
      ? t('server.sdkActionInstall', { version: preview.sdkVersion || '' })
      : preview.sdkAction === 'remove'
        ? t('server.sdkActionRemove')
        : preview.sdkAction === 'keep'
          ? t('server.sdkActionKeep')
          : t('server.sdkActionNone')
    : '—';

  return (
    <section className="curtain-page server-page" aria-label={t('server.title')}>
      <div className="page-header">
        <div className="page-title-group">
          <h1 className="page-title">{t('server.title')}</h1>
          <span className="page-count mono" title={state?.gameDir || undefined}>
            {state?.gameDir || t('server.noGamePath')}
          </span>
        </div>
        <div className="server-header-actions">
          {(gameDir || state?.gameDir) ? (
            <button
              type="button"
              className="btn-ghost"
              onClick={() => onOpenFolder(gameDir || state?.gameDir || '')}
            >
              <FolderOpen size={13} />
              <span>{t('server.openDir')}</span>
            </button>
          ) : null}
          <button
            type="button"
            className="btn-secondary"
            disabled={loadingState || busy}
            onClick={() => void loadState()}
          >
            <RefreshCw size={13} className={loadingState ? 'spin' : undefined} />
            <span>{t('server.refresh')}</span>
          </button>
        </div>
      </div>

      {stateError ? (
        <div className="server-banner error">
          <CircleAlert size={14} />
          <span><strong>{t('server.stateFail')}</strong> · {stateError}</span>
        </div>
      ) : null}

      {gameRunning ? (
        <div className="server-banner warn">
          <AlertTriangle size={14} />
          <span><strong>{t('server.gameRunning')}</strong> · {t('server.gameRunningDesc')}</span>
        </div>
      ) : null}

      {state?.pendingRecovery ? (
        <div className="server-banner warn">
          <AlertTriangle size={14} />
          <span><strong>{t('server.pendingRecovery')}</strong> · {t('server.pendingRecoveryDesc')}</span>
        </div>
      ) : null}

      {state && !state.detected && !stateError ? (
        <div className="server-empty-panel">
          <AlertTriangle size={18} />
          <div>
            <strong>{t('server.noGameTitle')}</strong>
            <span>{t('server.noGameDesc')}</span>
          </div>
        </div>
      ) : (
        <div className="server-workbench">
          <aside className="server-rail scroller">
            <div className="server-list-group" role="listbox" aria-label={t('server.title')}>
              {(state?.schemes ?? []).map((scheme) => {
                const isCurrent = state?.current === scheme.id;
                const isSelected = target === scheme.id;
                return (
                  <button
                    key={scheme.id}
                    type="button"
                    role="option"
                    aria-selected={isSelected}
                    disabled={busy || previewLoading || gameRunning || !state?.detected}
                    className={`server-list-row${isSelected ? ' selected' : ''}${isCurrent ? ' current' : ''}`}
                    onClick={() => handleSelect(scheme.id)}
                  >
                    <div className="server-list-row-top">
                      <span className="server-list-title">{t(schemeLabelKey(scheme.id))}</span>
                      {isCurrent ? (
                        <span className="server-inline-badge">{t('server.currentBadge')}</span>
                      ) : null}
                    </div>
                    <div className="server-list-sub mono">
                      {scheme.exeName} · ch {scheme.channel}/{scheme.subChannel}
                    </div>
                  </button>
                );
              })}
            </div>

            {state?.detected ? (
              <div className="server-kv-panel">
                <div className="server-kv-heading">{t('server.current')}</div>
                <dl className="server-kv-list">
                  <div>
                    <dt>{t('server.exe')}</dt>
                    <dd className="mono">{activeScheme?.exeName || '—'}</dd>
                  </div>
                  <div>
                    <dt>{t('server.dataDir')}</dt>
                    <dd className="mono">{activeScheme?.dataDir || '—'}</dd>
                  </div>
                  <div>
                    <dt>{t('server.channel')}</dt>
                    <dd className="mono">
                      {state.channel ?? '—'}/{state.subChannel ?? '—'} · {state.cps || '—'}
                    </dd>
                  </div>
                  <div>
                    <dt>{t('server.config')}</dt>
                    <dd>{state.configExists ? t('server.configOk') : t('server.configMissing')}</dd>
                  </div>
                  <div>
                    <dt>{t('server.sdk')}</dt>
                    <dd>
                      {state.sdkInstalled
                        ? t('server.sdkInstalled', { count: state.sdkEntries })
                        : t('server.sdkMissing')}
                    </dd>
                  </div>
                  <div>
                    <dt>{t('server.languages')}</dt>
                    <dd className="mono">
                      {state.installedLanguages.length ? state.installedLanguages.join(', ') : '—'}
                    </dd>
                  </div>
                  {state.gameVersion ? (
                    <div>
                      <dt>Version</dt>
                      <dd className="mono">{state.gameVersion}</dd>
                    </div>
                  ) : null}
                </dl>
              </div>
            ) : null}
          </aside>

          <div className="server-inspector">
            <div className="server-inspector-body scroller">
              {busy ? (
                <div className="server-progress-block">
                  <div className="server-progress-head">
                    <strong>{t('server.switching', { target: t(schemeLabelKey(target || 'cn')) })}</strong>
                    <span className="mono tabular">
                      {progress && progress.totalDownloadBytes > 0
                        ? `${formatBytes(progress.downloadedBytes)} / ${formatBytes(progress.totalDownloadBytes)} · ${progress.percent.toFixed(0)}%`
                        : `${(progress?.percent ?? 0).toFixed(0)}%`}
                    </span>
                  </div>
                  <div className="server-progress-bar">
                    <div
                      className="server-progress-fill"
                      style={{ width: `${Math.max(0, Math.min(100, progress?.percent ?? 0))}%` }}
                    />
                  </div>
                  <div className="server-progress-meta">
                    <span>{progress?.message || t('server.working')}</span>
                    <span className="mono">{progress?.currentItem || progress?.phase || ''}</span>
                  </div>
                </div>
              ) : previewLoading ? (
                <div className="server-placeholder">
                  <RefreshCw size={14} className="spin" />
                  <span>{t('server.previewLoading')}</span>
                </div>
              ) : previewError ? (
                <div className="server-inline-msg error">
                  <CircleAlert size={14} />
                  <div>
                    <strong>{t('server.previewFail')}</strong>
                    <span>{previewError}</span>
                  </div>
                </div>
              ) : switchError ? (
                <div className="server-inline-msg error">
                  <CircleAlert size={14} />
                  <div>
                    <strong>{t('server.switchFail')}</strong>
                    <span>{switchError}</span>
                  </div>
                </div>
              ) : preview ? (
                <>
                  <div className="server-inspect-head">
                    <div className="server-inspect-route">
                      <span>{t(schemeLabelKey(preview.from))}</span>
                      <ArrowRight size={13} />
                      <strong>{t(schemeLabelKey(preview.to))}</strong>
                      <span className="server-inspect-ver mono">
                        {preview.sourceTag}
                        {preview.sourceTag !== preview.targetTag ? ` → ${preview.targetTag}` : ''}
                      </span>
                    </div>
                    <span className={`server-status-text${preview.upToDate ? ' ok' : ' pending'}`}>
                      {preview.upToDate ? t('server.previewUpToDate') : t('server.previewPending')}
                    </span>
                  </div>

                  {preview.upToDate ? (
                    <p className="server-muted-note">{t('server.previewSameServer')}</p>
                  ) : (
                    <>
                      <div className="server-metrics-strip">
                        <div className="server-metric-cell">
                          <span className="server-metric-label">{t('server.totalDownload')}</span>
                          <strong className="server-metric-val mono">
                            {formatBytes(preview.totalDownloadBytes)}
                          </strong>
                          <span className="server-metric-sub">
                            {t('server.gameData', { bytes: formatBytes(preview.downloadBytes) })} ·{' '}
                            {t('server.sdkData', { bytes: formatBytes(preview.sdkDownloadBytes) })}
                          </span>
                        </div>
                        {preview.needBranchConversion ? (
                          <>
                            <div className="server-metric-cell">
                              <span className="server-metric-label">{t('server.changed')} / {t('server.added')} / {t('server.removed')}</span>
                              <strong className="server-metric-val mono">
                                {preview.changedFiles} / {preview.addedFiles} / {preview.removedFiles}
                              </strong>
                              <span className="server-metric-sub">
                                {t('server.unchanged')} {preview.unchangedFiles} · {t('server.reused')} {formatBytes(preview.reusedBytes)}
                              </span>
                            </div>
                            <div className="server-metric-cell">
                              <span className="server-metric-label">{t('server.stageSpace')}</span>
                              <strong className="server-metric-val mono">{formatBytes(preview.stageBytes)}</strong>
                              <span className="server-metric-sub">
                                {t('server.metadataData', { bytes: formatBytes(preview.metadataDownloadBytes) })}
                              </span>
                            </div>
                          </>
                        ) : null}
                        <div className="server-metric-cell">
                          <span className="server-metric-label">{t('server.sdkAction')}</span>
                          <strong className="server-metric-val">{sdkActionText}</strong>
                        </div>
                      </div>

                      {preview.topChanges.length > 0 ? (
                        <div className="server-diff-section">
                          <div className="server-section-label">{t('server.topChanges')}</div>
                          <div className="server-diff-table">
                            {preview.topChanges.slice(0, 12).map((change) => (
                              <div className="server-diff-row" key={change.path}>
                                <span className={`server-diff-kind mono ${change.kind === 'added' ? 'add' : 'mod'}`}>
                                  {change.kind === 'added' ? '+' : '~'}
                                </span>
                                <span className="server-diff-path mono" title={change.path}>
                                  {change.path}
                                </span>
                                <span className="server-diff-size mono tabular">
                                  {formatBytes(change.downloadBytes)}
                                </span>
                              </div>
                            ))}
                          </div>
                        </div>
                      ) : null}
                    </>
                  )}

                  {blockers.length > 0 ? (
                    <div className="server-note-list error">
                      <div className="server-section-label">{t('server.blockers')}</div>
                      <ul>
                        {blockers.map((item, i) => (
                          <li key={`b-${i}`}>{item}</li>
                        ))}
                      </ul>
                    </div>
                  ) : null}

                  {warnings.length > 0 ? (
                    <div className="server-note-list">
                      <div className="server-section-label">{t('server.warnings')}</div>
                      <ul>
                        {warnings.map((item, i) => (
                          <li key={`w-${i}`}>{item}</li>
                        ))}
                      </ul>
                    </div>
                  ) : null}

                  <p className="server-muted-note server-account-foot">{t('server.accountNote')}</p>
                </>
              ) : (
                <div className="server-placeholder">
                  <span>{t('server.choose')}</span>
                </div>
              )}
            </div>

            {busy || (canSwitch && targetScheme) ? (
              <div className="server-inspector-foot">
                {busy ? (
                  <>
                    <span className="server-foot-note">{t('server.working')}</span>
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() =>
                        void cancelGameServerSwitch().then(() =>
                          onToast(t('server.cancelRequested'), undefined, 'info'),
                        )
                      }
                    >
                      {t('server.cancel')}
                    </button>
                  </>
                ) : confirming && targetScheme ? (
                  <>
                    <span className="server-foot-note warn">
                      {t('server.confirmTitle', { target: t(schemeLabelKey(targetScheme.id)) })} · {t('server.confirmDesc')}
                    </span>
                    <div className="server-foot-actions">
                      <button type="button" className="btn-secondary" onClick={() => setConfirming(false)}>
                        {t('server.back')}
                      </button>
                      <button type="button" className="btn-primary" onClick={() => void executeSwitch()}>
                        {t('server.confirm')}
                      </button>
                    </div>
                  </>
                ) : targetScheme ? (
                  <>
                    <span className="server-foot-note">
                      {t('server.readyTitle', { target: t(schemeLabelKey(targetScheme.id)) })}
                    </span>
                    <button type="button" className="btn-primary" onClick={() => setConfirming(true)}>
                      {t('server.switch')}
                    </button>
                  </>
                ) : null}
              </div>
            ) : null}
          </div>
        </div>
      )}
    </section>
  );
}
