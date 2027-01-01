import { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  Download,
  FolderOpen,
  RefreshCw,
  Search,
  ShieldCheck,
  XCircle,
} from 'lucide-react';
import { useI18n } from '../i18n';
import type { LogFileEntry, MapVerifyResult, WorkspaceSnapshot } from '../types';

interface DiagnosticsViewProps {
  snapshot: WorkspaceSnapshot;
  initialTab?: string;
  logFiles: LogFileEntry[];
  onRefresh: () => void;
  onDownloadRuntime: () => void;
  runtimeDownloading: boolean;
  onVerifyMap: (version: string) => Promise<MapVerifyResult>;
  onLoadLogFile: (path: string) => Promise<string>;
  onOpenFolder: (path: string) => void;
  onToast: (title: string, message: string | undefined, tone: 'info' | 'ok' | 'warn' | 'error') => void;
}

export function DiagnosticsView({
  snapshot,
  initialTab,
  logFiles,
  onRefresh,
  onDownloadRuntime,
  runtimeDownloading,
  onVerifyMap,
  onLoadLogFile,
  onOpenFolder,
  onToast,
}: DiagnosticsViewProps) {
  const { t } = useI18n();
  const [tab, setTab] = useState<'checks' | 'logs' | 'records'>(
    initialTab === 'logs' ? 'logs' : initialTab === 'records' ? 'records' : 'checks',
  );
  const [verifying, setVerifying] = useState(false);
  const [verifyResult, setVerifyResult] = useState<MapVerifyResult | null>(null);
  const [selectedLogPath, setSelectedLogPath] = useState<string>('');
  const [logContent, setLogContent] = useState<string>('');
  const [logFilter, setLogFilter] = useState<'all' | 'issues'>('all');
  const [logQuery, setLogQuery] = useState('');

  useEffect(() => {
    if (initialTab === 'logs' || initialTab === 'records' || initialTab === 'checks') {
      setTab(initialTab);
    }
  }, [initialTab]);

  useEffect(() => {
    if (logFiles.length === 0) return;
    if (!selectedLogPath || !logFiles.some((f) => f.path === selectedLogPath)) {
      setSelectedLogPath(logFiles[0].path);
    }
  }, [logFiles, selectedLogPath]);

  useEffect(() => {
    if (tab !== 'logs' || !selectedLogPath) return;
    let alive = true;
    void onLoadLogFile(selectedLogPath).then((text) => {
      if (alive) setLogContent(text);
    });
    return () => {
      alive = false;
    };
  }, [tab, selectedLogPath, onLoadLogFile]);

  const filteredLogText = useMemo(() => {
    if (!logContent) return '';
    const q = logQuery.trim().toLowerCase();
    const lines = logContent.split(/\r?\n/);
    const out = lines.filter((line) => {
      if (
        logFilter === 'issues' &&
        !line.includes('[WARN]') &&
        !line.includes('[ERROR]') &&
        !line.includes('FAILED')
      ) {
        return false;
      }
      if (q && !line.toLowerCase().includes(q)) return false;
      return true;
    });
    return out.join('\n');
  }, [logContent, logFilter, logQuery]);

  const activeMapping = snapshot.mappings.find((m) => m.coreExists) ?? null;

  const handleVerifyMap = async () => {
    if (!activeMapping) return;
    setVerifying(true);
    try {
      const res = await onVerifyMap(activeMapping.version);
      setVerifyResult(res);
      onToast(res.ok ? t('diag.verifyOk') : t('diag.verifyFail'), res.message, res.ok ? 'ok' : 'error');
    } catch (err) {
      onToast(t('diag.verifyFail'), String(err), 'error');
    } finally {
      setVerifying(false);
    }
  };

  return (
    <section className="curtain-page" aria-label={t('diag.label')}>
      <div className="page-header">
        <div className="page-title-group">
          <h1 className="page-title">{t('diag.title')}</h1>
          <span className="page-count tabular">
            {t('diag.passed', {
              ok: snapshot.preflight.filter((i) => i.status === 'ok').length,
              total: snapshot.preflight.length,
            })}
          </span>
        </div>
        <div className="pivot" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'checks'}
            className={`pivot-btn${tab === 'checks' ? ' active' : ''}`}
            onClick={() => setTab('checks')}
          >
            {t('diag.tabChecks')}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'logs'}
            className={`pivot-btn${tab === 'logs' ? ' active' : ''}`}
            onClick={() => setTab('logs')}
          >
            {t('diag.tabLogs')}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'records'}
            className={`pivot-btn${tab === 'records' ? ' active' : ''}`}
            onClick={() => setTab('records')}
          >
            {t('diag.tabRecords')}
          </button>
        </div>
      </div>

      {tab === 'checks' ? (
        <div className="scroller" style={{ flex: 1, minHeight: 0 }}>
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 14 }}>
            {!snapshot.runtimeRoot ? (
              <button
                type="button"
                className="btn-primary"
                disabled={runtimeDownloading}
                onClick={onDownloadRuntime}
              >
                <Download size={13} />
                <span>
                  {runtimeDownloading
                    ? t('settings.runtimeDownloading')
                    : t('diag.downloadRuntime')}
                </span>
              </button>
            ) : null}
            <button
              type="button"
              className="btn-secondary"
              disabled={!snapshot.runtimeRoot}
              onClick={() => snapshot.runtimeRoot && onOpenFolder(snapshot.runtimeRoot)}
            >
              <FolderOpen size={13} />
              <span>{t('diag.openRuntimeDir')}</span>
            </button>
            <button
              type="button"
              className="btn-secondary"
              disabled={!activeMapping?.mapExists || verifying}
              onClick={() => void handleVerifyMap()}
            >
              <ShieldCheck size={13} />
              <span>{verifying ? t('diag.verifying') : t('diag.verifyMap')}</span>
            </button>
            <button type="button" className="btn-primary" onClick={onRefresh}>
              <RefreshCw size={13} />
              <span>{t('diag.recheck')}</span>
            </button>
          </div>

          {verifyResult ? (
            <div
              className="card"
              style={{
                marginTop: 10,
                padding: '10px 14px',
                borderColor: verifyResult.ok
                  ? 'rgba(46, 160, 115, 0.35)'
                  : 'rgba(217, 72, 98, 0.35)',
              }}
            >
              <div style={{ fontSize: 12.5, fontWeight: 500 }}>{verifyResult.message}</div>
              <div className="mono" style={{ fontSize: 10.5, color: 'var(--text-tertiary)', marginTop: 3 }}>
                SHA-256: {verifyResult.actualHash}
              </div>
            </div>
          ) : null}

          <div className="diag-stack">
            {snapshot.preflight.map((item) => (
              <div key={item.id} className="card check-row">
                <div className="check-left">
                  {item.status === 'ok' ? (
                    <CheckCircle2 size={17} color="#2ea073" />
                  ) : item.status === 'warn' ? (
                    <AlertTriangle size={17} color="#d4882a" />
                  ) : (
                    <XCircle size={17} color="#d94862" />
                  )}
                  <div style={{ minWidth: 0 }}>
                    <div className="check-title">{item.label}</div>
                    <div className="check-detail">{item.detail}</div>
                    {item.path ? (
                      <div className="check-path" title={item.path}>
                        {item.path}
                      </div>
                    ) : null}
                  </div>
                </div>
                <span
                  className={`tag ${item.status === 'ok' ? 'ok' : item.status === 'warn' ? 'warn' : 'err'}`}
                >
                  {item.status === 'ok' ? t('diag.statusOk') : item.status === 'warn' ? t('diag.statusWarn') : t('diag.statusErr')}
                </span>
              </div>
            ))}
          </div>
        </div>
      ) : tab === 'logs' ? (
        <div className="log-viewer-shell">
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <select
                className="native-select mono"
                value={selectedLogPath}
                aria-label={t('diag.selectLog')}
                onChange={(e) => setSelectedLogPath(e.target.value)}
              >
                {logFiles.map((f) => (
                  <option key={f.path} value={f.path}>
                    {f.name}
                  </option>
                ))}
              </select>
              <div className="search-wrap" style={{ width: 196 }}>
                <Search />
                <input
                  type="search"
                  className="input-box"
                  placeholder={t('diag.filterLogs')}
                  value={logQuery}
                  onChange={(e) => setLogQuery(e.target.value)}
                />
              </div>
              <button
                type="button"
                className={`btn-secondary${logFilter === 'issues' ? '' : ''}`}
                style={
                  logFilter === 'issues'
                    ? { borderColor: 'var(--accent-tint-border)', color: '#6bd7d9' }
                    : undefined
                }
                onClick={() => setLogFilter(logFilter === 'all' ? 'issues' : 'all')}
              >
                {logFilter === 'issues' ? t('diag.onlyIssues') : t('diag.allLogs')}
              </button>
            </div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <button
                type="button"
                className="btn-secondary"
                onClick={() => {
                  if (!selectedLogPath) return;
                  void onLoadLogFile(selectedLogPath).then(setLogContent);
                }}
              >
                <RefreshCw size={13} />
                <span>{t('common.refresh')}</span>
              </button>
              <button
                type="button"
                className="btn-secondary"
                onClick={() => {
                  void navigator.clipboard.writeText(filteredLogText);
                  onToast(t('common.copied'), undefined, 'ok');
                }}
              >
                <Copy size={13} />
                <span>{t('common.copy')}</span>
              </button>
            </div>
          </div>
          <pre className="log-pre scroller">{filteredLogText || t('home.noLogs')}</pre>
        </div>
      ) : (
        <div className="scroller" style={{ flex: 1, minHeight: 0, marginTop: 14 }}>
          {snapshot.lastResult ? (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12, paddingBottom: 14 }}>
              <div className="card" style={{ padding: '14px 16px' }}>
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                  <div style={{ fontSize: 14, fontWeight: 600 }}>{t('diag.tabRecords')}</div>
                  <span className={`tag ${snapshot.lastResult.ok ? 'ok' : 'err'}`}>
                    {snapshot.lastResult.ok ? t('diag.statusOk') : t('diag.statusErr')}
                  </span>
                </div>
                <div
                  style={{
                    display: 'grid',
                    gridTemplateColumns: 'repeat(4, minmax(0, 1fr))',
                    gap: 10,
                    marginTop: 12,
                    fontSize: 12,
                  }}
                >
                  <div>
                    <div style={{ color: 'var(--text-tertiary)', fontSize: 11 }}>PID</div>
                    <div className="mono">{snapshot.lastResult.pid}</div>
                  </div>
                  <div>
                    <div style={{ color: 'var(--text-tertiary)', fontSize: 11 }}>游戏版本</div>
                    <div className="mono">{snapshot.lastResult.gameVersion || '-'}</div>
                  </div>
                  <div>
                    <div style={{ color: 'var(--text-tertiary)', fontSize: 11 }}>状态码</div>
                    <div className="mono">
                      {snapshot.lastResult.runtimeStatusCode ?? snapshot.lastResult.statusCode}
                    </div>
                  </div>
                  <div>
                    <div style={{ color: 'var(--text-tertiary)', fontSize: 11 }}>已加载模组</div>
                    <div className="mono">{snapshot.lastResult.loadedMods}</div>
                  </div>
                </div>
              </div>

              {snapshot.lastResult.mods.length > 0 ? (
                <div className="card" style={{ padding: '12px 16px' }}>
                  <div style={{ fontSize: 13, fontWeight: 600, marginBottom: 8 }}>已加载模组清单</div>
                  <table className="record-table">
                    <thead>
                      <tr>
                        <th>顺序</th>
                        <th>模组 ID</th>
                        <th>版本</th>
                        <th>客户端入口</th>
                      </tr>
                    </thead>
                    <tbody>
                      {snapshot.lastResult.mods.map((m) => (
                        <tr key={m.id}>
                          <td className="mono">{m.order}</td>
                          <td className="mono">{m.id}</td>
                          <td className="mono">{m.version}</td>
                          <td>{m.hasClient ? '是' : '否'}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              ) : null}

              <details className="card" style={{ padding: '12px 16px' }}>
                <summary style={{ cursor: 'pointer', fontSize: 12.5, fontWeight: 500 }}>
                  原始 launch.result.json
                </summary>
                <pre className="json-pre scroller" style={{ marginTop: 10 }}>
                  {snapshot.lastResult.rawJson}
                </pre>
              </details>

              {snapshot.lastRequestRaw ? (
                <details className="card" style={{ padding: '12px 16px' }}>
                  <summary style={{ cursor: 'pointer', fontSize: 12.5, fontWeight: 500 }}>
                    原始 launch.request.json
                  </summary>
                  <pre className="json-pre scroller" style={{ marginTop: 10 }}>
                    {snapshot.lastRequestRaw}
                  </pre>
                </details>
              ) : null}
            </div>
          ) : (
            <div className="empty-state">{t('diag.noRecords')}</div>
          )}
        </div>
      )}
    </section>
  );
}
