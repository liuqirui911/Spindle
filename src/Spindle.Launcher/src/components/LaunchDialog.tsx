import { useEffect, useRef } from 'react';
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

const STAGE_LABELS: Record<string, string> = {
  prepare: '正在准备启动请求…',
  locate_runtime: '正在定位 Runtime 组件…',
  create_process: '正在创建挂起游戏进程…',
  elevation: '等待管理员授权…',
  mapping: '正在校验特征映射…',
  remote_load_library: '正在载入 SpindleRuntime…',
  remote_initialize: '正在初始化桥接与模组…',
  resume_process: '正在恢复游戏主线程…',
  ready: '注入完成，游戏正在启动',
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

  const label = finished
    ? finished.compactMessage
    : (progress && (STAGE_LABELS[progress.stage] || progress.message)) || '正在准备启动环境…';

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
          <button type="button" className="btn-ghost" onClick={onClose} aria-label="关闭弹窗">
            关闭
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
              阶段：{finished.result.stage || 'unknown'} · 状态码：
              {finished.result.runtimeStatusCode ?? finished.result.statusCode}
            </div>
          ) : null}
          <div>{finished.compactMessage}</div>
        </div>
      ) : null}

      {!running && finished ? (
        <div className="launch-dialog-actions">
          <button type="button" className="btn-secondary" onClick={onOpenLogs}>
            查看日志
          </button>
          {!finished.ok ? (
            <button type="button" className="btn-primary" onClick={onRetry}>
              重试
            </button>
          ) : (
            <button type="button" className="btn-primary" onClick={onClose}>
              完成
            </button>
          )}
        </div>
      ) : null}
    </dialog>
  );
}
