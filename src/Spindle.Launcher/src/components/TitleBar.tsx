import { useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { isTauriEnv } from '../api';
import { useI18n } from '../i18n';
import { SpindleMark } from './SpindleMark';

interface TitleBarProps {
  statusTone: 'ok' | 'warn' | 'error';
  statusText: string;
  currentVersion?: string;
  availableUpdateVersion?: string | null;
  onOpenUpdate?: () => void;
}

export function TitleBar({
  statusTone,
  statusText,
  currentVersion = '0.1.1',
  availableUpdateVersion,
  onOpenUpdate,
}: TitleBarProps) {
  const { t } = useI18n();
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!isTauriEnv()) return;
    const win = getCurrentWindow();
    void win.isMaximized().then(setMaximized).catch(() => {});
    const unlistenPromise = win.onResized(() => {
      void win.isMaximized().then(setMaximized).catch(() => {});
    });
    return () => {
      void unlistenPromise.then((fn) => fn()).catch(() => {});
    };
  }, []);

  const handleMinimize = () => {
    if (!isTauriEnv()) return;
    void getCurrentWindow().minimize();
  };

  const handleToggleMaximize = () => {
    if (!isTauriEnv()) return;
    void getCurrentWindow().toggleMaximize();
  };

  const handleClose = () => {
    if (!isTauriEnv()) return;
    void getCurrentWindow().close();
  };

  return (
    <header className="titlebar">
      <div className="titlebar-brand" data-tauri-drag-region>
        <SpindleMark size={18} />
        <span className="brand-wordmark" data-tauri-drag-region>Spindle</span>
        <span className="brand-version" data-tauri-drag-region>{currentVersion}</span>
        {availableUpdateVersion && onOpenUpdate ? (
          <button
            type="button"
            className="titlebar-update-btn"
            onClick={onOpenUpdate}
            title={t('title.updateAvailable', { version: availableUpdateVersion })}
          >
            {t('title.updateAvailable', { version: availableUpdateVersion })}
          </button>
        ) : null}
        <span className="titlebar-sep" aria-hidden="true" data-tauri-drag-region />
        <span className="titlebar-status" data-tauri-drag-region>
          <span className={`status-dot ${statusTone}`} />
          <span className="tabular" data-tauri-drag-region>{statusText}</span>
        </span>
      </div>
      <div className="caption-controls">
        <button
          type="button"
          className="caption-btn"
          aria-label={t('title.minimize')}
          onClick={handleMinimize}
        >
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <line x1="0" y1="5" x2="10" y2="5" stroke="currentColor" strokeWidth="1.1" />
          </svg>
        </button>
        <button
          type="button"
          className="caption-btn"
          aria-label={maximized ? t('title.restore') : t('title.maximize')}
          onClick={handleToggleMaximize}
        >
          {maximized ? (
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true">
              <rect x="0.7" y="2.5" width="6.8" height="6.8" stroke="currentColor" strokeWidth="1.1" />
              <path d="M2.5 2.5V0.7H9.3V7.5H7.5" stroke="currentColor" strokeWidth="1.1" />
            </svg>
          ) : (
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true">
              <rect x="0.7" y="0.7" width="8.6" height="8.6" stroke="currentColor" strokeWidth="1.1" />
            </svg>
          )}
        </button>
        <button
          type="button"
          className="caption-btn close"
          aria-label={t('title.close')}
          onClick={handleClose}
        >
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <line x1="0.8" y1="0.8" x2="9.2" y2="9.2" stroke="currentColor" strokeWidth="1.15" />
            <line x1="9.2" y1="0.8" x2="0.8" y2="9.2" stroke="currentColor" strokeWidth="1.15" />
          </svg>
        </button>
      </div>
    </header>
  );
}
