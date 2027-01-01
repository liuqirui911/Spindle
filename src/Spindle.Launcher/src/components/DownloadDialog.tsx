import { useEffect, useMemo, useRef, useState } from 'react';
import { FolderOpen, RefreshCw, X } from 'lucide-react';
import { useI18n, type TranslationKey } from '../i18n';
import type {
  DownloadMode,
  DownloadProgressEvent,
  LauncherPrefs,
  SophonBuildInfo,
} from '../types';

interface DownloadDialogProps {
  open: boolean;
  prefs: LauncherPrefs;
  defaultGameDir: string | null;
  buildInfo: SophonBuildInfo | null;
  buildLoading: boolean;
  buildError: string | null;
  progress: DownloadProgressEvent | null;
  onClose: () => void;
  onFetchBuild: (targetDir: string) => void;
  onPickDir: () => Promise<string | null>;
  onOpenDir: (dir: string) => void;
  onSavePrefs: (patch: Partial<LauncherPrefs>) => void;
  onStartDownload: (targetDir: string, mode: DownloadMode, lang: string, concurrency: number) => void;
  onCancelDownload: () => void;
}

const MODE_OPTIONS: Array<{ value: DownloadMode; labelKey: TranslationKey }> = [
  { value: 'fast', labelKey: 'dl.modeFast' },
  { value: 'game', labelKey: 'dl.modeGame' },
  { value: 'lang', labelKey: 'dl.modeLang' },
  { value: 'verify', labelKey: 'dl.modeVerify' },
];

const LANG_OPTIONS: Array<{ value: string; label: string }> = [
  { value: 'zh-cn', label: '简体中文 (zh-cn)' },
  { value: 'en-us', label: 'English (en-us)' },
  { value: 'ja-jp', label: '日本語 (ja-jp)' },
  { value: 'ko-kr', label: '한국어 (ko-kr)' },
];

const CONCURRENCY_OPTIONS = [16, 32, 48, 64, 96];

const PHASE_LABELS: Record<string, string> = {
  fetching_manifest: '正在获取资源清单',
  checking: '正在校验本地文件',
  downloading: '正在并发下载',
  done: '已完成',
  cancelled: '已取消',
  error: '发生错误',
};

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return `${val.toFixed(idx >= 3 ? 2 : idx >= 2 ? 1 : 0)} ${units[idx]}`;
}

export function DownloadDialog({
  open,
  prefs,
  defaultGameDir,
  buildInfo,
  buildLoading,
  buildError,
  progress,
  onClose,
  onFetchBuild,
  onPickDir,
  onOpenDir,
  onSavePrefs,
  onStartDownload,
  onCancelDownload,
}: DownloadDialogProps) {
  const { t } = useI18n();
  const ref = useRef<HTMLDialogElement>(null);
  const autoFetchedRef = useRef(false);
  const [targetDir, setTargetDir] = useState<string>(
    prefs.downloadDir ?? defaultGameDir ?? 'D:\\Genshin Impact',
  );
  const [mode, setMode] = useState<DownloadMode>('fast');
  const [lang, setLang] = useState<string>(prefs.downloadLang || 'zh-cn');
  const [concurrency, setConcurrency] = useState<number>(prefs.downloadConcurrency || 64);

  const isRunning = Boolean(progress?.active);

  useEffect(() => {
    if (prefs.downloadDir) {
      setTargetDir(prefs.downloadDir);
    } else if (defaultGameDir) {
      setTargetDir(defaultGameDir);
    }
  }, [prefs.downloadDir, defaultGameDir]);

  useEffect(() => {
    if (prefs.downloadLang) setLang(prefs.downloadLang);
  }, [prefs.downloadLang]);

  useEffect(() => {
    if (prefs.downloadConcurrency) setConcurrency(prefs.downloadConcurrency);
  }, [prefs.downloadConcurrency]);

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.showModal();
      if (!autoFetchedRef.current && !buildInfo && !buildLoading && !buildError) {
        autoFetchedRef.current = true;
        onFetchBuild(targetDir);
      }
    } else if (!open && dialog.open) {
      dialog.close();
      autoFetchedRef.current = false;
    }
  }, [open, buildInfo, buildLoading, buildError, onFetchBuild, targetDir]);

  const estimate = useMemo(() => {
    if (!buildInfo) return null;
    const needed =
      mode === 'game' ? ['game'] : mode === 'lang' ? [lang] : ['game', lang];
    let compressedSize = 0;
    let uncompressedSize = 0;
    let fileCount = 0;
    let chunkCount = 0;
    let matched = 0;
    for (const key of needed) {
      const m = buildInfo.manifests.find((item) => item.matchingField === key);
      if (!m) continue;
      matched += 1;
      compressedSize += m.compressedSize;
      uncompressedSize += m.uncompressedSize;
      fileCount += m.fileCount;
      chunkCount += m.chunkCount;
    }
    return { compressedSize, uncompressedSize, fileCount, chunkCount, matched };
  }, [buildInfo, mode, lang]);

  const pct = useMemo(() => {
    if (!progress) return 0;
    if (progress.phase === 'done') return 100;
    if (progress.phase === 'checking' || progress.mode === 'verify') {
      if (progress.totalUncompressedBytes > 0) {
        return Math.min(99, (progress.verifiedBytes / progress.totalUncompressedBytes) * 100);
      }
      if (progress.filesTotal > 0) {
        return Math.min(99, (progress.filesDone / progress.filesTotal) * 100);
      }
      return 0;
    }
    if (progress.phase === 'downloading') {
      if (progress.totalDownloadBytes > 0) {
        return Math.min(99.9, (progress.downloadedBytes / progress.totalDownloadBytes) * 100);
      }
      if (progress.chunksTotal > 0) {
        return Math.min(99.9, (progress.chunksDone / progress.chunksTotal) * 100);
      }
    }
    return progress.phase === 'fetching_manifest' ? 3 : 0;
  }, [progress]);

  const speedMBs = progress ? progress.speedBytesPerSec / (1024 * 1024) : 0;
  const speedMbps = progress ? (progress.speedBytesPerSec * 8) / 1_000_000 : 0;

  const barClass =
    progress?.phase === 'error' || progress?.phase === 'cancelled'
      ? 'error'
      : progress?.phase === 'done'
        ? 'ok'
        : '';

  const handlePick = async () => {
    const picked = await onPickDir();
    if (!picked) return;
    setTargetDir(picked);
    onSavePrefs({ downloadDir: picked });
    onFetchBuild(picked);
  };

  return (
    <dialog
      ref={ref}
      className="download-dialog"
      aria-labelledby="download-dialog-title"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
    >
      <div className="dl-head">
        <div className="dl-title-group">
          <h2 id="download-dialog-title" className="dl-title">
            {t('dl.title')}
          </h2>
          {buildInfo ? (
            <span className="dl-version-tag mono">{buildInfo.tag}</span>
          ) : null}
        </div>
        <div className="dl-head-actions">
          <button
            type="button"
            className="btn-ghost"
            title="刷新版本信息"
            aria-label="刷新版本信息"
            disabled={buildLoading}
            onClick={() => onFetchBuild(targetDir)}
          >
            <RefreshCw size={14} className={buildLoading ? 'spin' : undefined} />
          </button>
          <button
            type="button"
            className="btn-ghost"
            aria-label={t('common.close')}
            onClick={onClose}
          >
            <X size={15} />
          </button>
        </div>
      </div>

      <div className="dl-section">
        <div className="dl-label-row">
          <span className="dl-label">{t('dl.targetDir')}</span>
          <span className="dl-sub mono">
            {buildInfo?.localVersion ?? t('common.none')}
          </span>
        </div>
        <div className="dl-dir-row">
          <div className="path-box dl-path-box" title={targetDir}>
            {targetDir || t('common.notSelected')}
          </div>
          <button
            type="button"
            className="btn-secondary"
            disabled={isRunning}
            onClick={() => void handlePick()}
          >
            {t('settings.pickDir')}
          </button>
          <button
            type="button"
            className="btn-secondary"
            title={t('common.openDir')}
            aria-label={t('common.openDir')}
            disabled={!targetDir}
            onClick={() => onOpenDir(targetDir)}
          >
            <FolderOpen size={13} />
          </button>
        </div>
      </div>

      <div className="dl-options-grid">
        <label className="dl-field">
          <span className="dl-label">{t('dl.mode')}</span>
          <select
            className="native-select"
            value={mode}
            disabled={isRunning}
            onChange={(e) => setMode(e.target.value as DownloadMode)}
          >
            {MODE_OPTIONS.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {t(opt.labelKey)}
              </option>
            ))}
          </select>
        </label>

        <label className="dl-field">
          <span className="dl-label">{t('dl.voiceLang')}</span>
          <select
            className="native-select"
            value={lang}
            disabled={isRunning || mode === 'game'}
            onChange={(e) => {
              const next = e.target.value;
              setLang(next);
              onSavePrefs({ downloadLang: next });
            }}
          >
            {LANG_OPTIONS.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {opt.label}
              </option>
            ))}
          </select>
        </label>

        <label className="dl-field">
          <span className="dl-label">{t('dl.concurrency')}</span>
          <select
            className="native-select mono"
            value={concurrency}
            disabled={isRunning || mode === 'verify'}
            onChange={(e) => {
              const next = Number(e.target.value);
              setConcurrency(next);
              onSavePrefs({ downloadConcurrency: next });
            }}
          >
            {CONCURRENCY_OPTIONS.map((n) => (
              <option key={n} value={n}>
                {n} 线程
              </option>
            ))}
          </select>
        </label>
      </div>

      <div className="dl-summary-bar">
        {buildError ? (
          <span className="dl-err-inline">{buildError}</span>
        ) : buildLoading && !estimate ? (
          <span className="dl-sub">正在查询 Sophon 构建信息…</span>
        ) : estimate ? (
          <>
            <div>
              <span className="dl-sum-k">预计下载</span>
              <span className="dl-sum-v mono">{formatBytes(estimate.compressedSize)}</span>
            </div>
            <div>
              <span className="dl-sum-k">解压体积</span>
              <span className="dl-sum-v mono">{formatBytes(estimate.uncompressedSize)}</span>
            </div>
            <div>
              <span className="dl-sum-k">文件数</span>
              <span className="dl-sum-v mono">{estimate.fileCount.toLocaleString()}</span>
            </div>
            <div>
              <span className="dl-sum-k">分块数</span>
              <span className="dl-sum-v mono">{estimate.chunkCount.toLocaleString()}</span>
            </div>
          </>
        ) : (
          <span className="dl-sub">点击右上角刷新或下方「获取版本信息」读取资源清单。</span>
        )}
      </div>

      {progress ? (
        <div className="dl-progress-panel">
          <div className="launch-stage-row">
            <span className="dl-phase-text">
              {PHASE_LABELS[progress.phase] ?? progress.phase}
              {progress.message ? ` · ${progress.message}` : ''}
            </span>
            <span className="mono">{pct.toFixed(1)}%</span>
          </div>
          <div className="progress-track">
            <div className={`progress-fill ${barClass}`} style={{ width: `${pct}%` }} />
          </div>

          <div className="dl-metrics-grid">
            <div className="dl-metric-card">
              <span className="dl-metric-label">实时速度</span>
              <span className="dl-metric-value mono">
                {speedMBs.toFixed(1)} MB/s
                <span className="dl-metric-sub"> {speedMbps.toFixed(0)} Mbps</span>
              </span>
            </div>
            <div className="dl-metric-card">
              <span className="dl-metric-label">
                {progress.phase === 'checking' || progress.mode === 'verify'
                  ? '已校验 / 总体积'
                  : '已下载 / 需下载'}
              </span>
              <span className="dl-metric-value mono">
                {progress.phase === 'checking' || progress.mode === 'verify'
                  ? `${formatBytes(progress.verifiedBytes)} / ${formatBytes(progress.totalUncompressedBytes)}`
                  : `${formatBytes(progress.downloadedBytes)} / ${formatBytes(progress.totalDownloadBytes)}`}
              </span>
            </div>
            <div className="dl-metric-card">
              <span className="dl-metric-label">文件进度</span>
              <span className="dl-metric-value mono">
                {progress.filesDone.toLocaleString()} / {progress.filesTotal.toLocaleString()}
                {progress.filesMismatched > 0 ? (
                  <span className="dl-metric-warn"> · 异常 {progress.filesMismatched}</span>
                ) : progress.filesSkipped > 0 ? (
                  <span className="dl-metric-sub"> · 跳过 {progress.filesSkipped}</span>
                ) : null}
              </span>
            </div>
            <div className="dl-metric-card">
              <span className="dl-metric-label">分块进度</span>
              <span className="dl-metric-value mono">
                {progress.chunksDone.toLocaleString()} / {progress.chunksTotal.toLocaleString()}
              </span>
            </div>
          </div>

          {progress.currentItem ? (
            <div className="dl-current-item mono" title={progress.currentItem}>
              {progress.currentItem}
            </div>
          ) : null}

          {progress.error ? (
            <div className="launch-dialog-error">{progress.error}</div>
          ) : null}
        </div>
      ) : null}

      <div className="launch-dialog-actions">
        {isRunning ? (
          <>
            <button type="button" className="btn-secondary" onClick={onClose}>
              后台运行
            </button>
            <button type="button" className="btn-danger" onClick={onCancelDownload}>
              {t('dl.stop')}
            </button>
          </>
        ) : (
          <>
            <button
              type="button"
              className="btn-secondary"
              disabled={buildLoading}
              onClick={() => onFetchBuild(targetDir)}
            >
              {t('common.refresh')}
            </button>
            <button
              type="button"
              className="btn-primary"
              disabled={!targetDir.trim()}
              onClick={() => onStartDownload(targetDir, mode, lang, concurrency)}
            >
              {t('dl.start')}
            </button>
          </>
        )}
      </div>
    </dialog>
  );
}
