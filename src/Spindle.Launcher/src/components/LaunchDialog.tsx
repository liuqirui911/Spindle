import { useEffect, useRef } from 'react';
import { useI18n, type TranslationKey } from '../i18n';
import type { LaunchFinishedEvent, LaunchProgressEvent } from '../types';
import { SpindleMark } from './SpindleMark';

interface LaunchDialogProps {
  open: boolean;
  running: boolean;
  progress: LaunchProgressEvent | null;
  finished: LaunchFinishedEvent | null;
  onClose: () => void;
  onRetry: () => void;
  onOpenLogs: () => void;
}

const STAGE_KEYS: Record<string, TranslationKey> = {
  prepare: 'launch.stage.prepare',
  locate_runtime: 'launch.stage.locate_runtime',
  create_process: 'launch.stage.create_process',
  elevation: 'launch.stage.elevation',
  mapping: 'launch.stage.mapping',
  remote_load_library: 'launch.stage.remote_load_library',
  remote_initialize: 'launch.stage.remote_initialize',
  resume_process: 'launch.stage.resume_process',
  ready: 'launch.stage.ready',
};

export function LaunchDialog({
  open,
  running,
  progress,
  finished,
  onClose,
  onRetry,
  onOpenLogs,
}: LaunchDialogProps) {
  const { t } = useI18n();
  const ref = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.showModal();
    } else if (!open && dialog.open) {
      dialog.close();
    }
  }, [open]);

  const percent = finished
    ? finished.ok
      ? 100
      : Math.max(progress?.percent ?? 50, 50)
    : Math.max(progress?.percent ?? 12, 8);

  const stageKey = progress ? STAGE_KEYS[progress.stage] : undefined;
  const label = finished
    ? finished.compactMessage
    : (stageKey ? t(stageKey) : progress?.message) || t('launch.preparing');

  const barClass = finished ? (finished.ok ? 'ok' : 'error') : '';

  return (
    <dialog
      ref={ref}
      className="launch-dialog"
      aria-labelledby="launch-dialog-title"
      onCancel={(e) => {
        if (running) {
          e.preventDefault();
          return;
        }
        onClose();
      }}
    >
      <div className="launch-dialog-head">
        <div className="launch-dialog-brand" id="launch-dialog-title">
          <SpindleMark size={22} />
          <span>Spindle</span>
        </div>
        {!running ? (
          <button type="button" className="btn-ghost" onClick={onClose} aria-label={t('launch.closeLabel')}>
            {t('common.close')}
          </button>
        ) : null}
      </div>

      <div className="launch-stage-row">
        <span>{label}</span>
        <span className="mono">{percent}%</span>
      </div>
      <div className="progress-track">
        <div className={`progress-fill ${barClass}`} style={{ width: `${percent}%` }} />
      </div>

      {finished && !finished.ok ? (
        <div className="launch-dialog-error">
          {finished.result ? (
            <div>
              {t('launch.errorMeta', {
                stage: finished.result.stage || 'unknown',
                code: finished.result.runtimeStatusCode ?? finished.result.statusCode,
              })}
            </div>
          ) : null}
          <div>{finished.compactMessage}</div>
        </div>
      ) : null}

      {!running && finished ? (
        <div className="launch-dialog-actions">
          <button type="button" className="btn-secondary" onClick={onOpenLogs}>
            {t('launch.viewLogs')}
          </button>
          {!finished.ok ? (
            <button type="button" className="btn-primary" onClick={onRetry}>
              {t('common.retry')}
            </button>
          ) : (
            <button type="button" className="btn-primary" onClick={onClose}>
              {t('common.done')}
            </button>
          )}
        </div>
      ) : null}
    </dialog>
  );
}
