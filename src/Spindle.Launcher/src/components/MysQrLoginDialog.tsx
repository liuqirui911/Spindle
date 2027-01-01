import { useCallback, useEffect, useRef, useState } from 'react';
import { QrCode, RefreshCw, ShieldCheck } from 'lucide-react';
import { mysCreateQrLogin, mysPollQrLogin } from '../api';
import { useI18n } from '../i18n';
import type { MysQrStartResponse, MysWorkspaceState } from '../types';

interface MysQrLoginDialogProps {
  open: boolean;
  title: string;
  onClose: () => void;
  onConfirmed: (workspace: MysWorkspaceState, addedAccountId: string | null) => void;
}

export function MysQrLoginDialog({
  open,
  title,
  onClose,
  onConfirmed,
}: MysQrLoginDialogProps) {
  const { t } = useI18n();
  const ref = useRef<HTMLDialogElement>(null);
  const [qr, setQr] = useState<MysQrStartResponse | null>(null);
  const [qrStatus, setQrStatus] = useState<
    'idle' | 'loading' | 'created' | 'scanned' | 'expired' | 'error'
  >('idle');
  const [qrError, setQrError] = useState<string | null>(null);

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.showModal();
    } else if (!open && dialog.open) {
      dialog.close();
    }
  }, [open]);

  // Fallback light-dismiss for engines without HTMLDialogElement.prototype.closedBy
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog || 'closedBy' in HTMLDialogElement.prototype) return;

    const isOutside = (e: PointerEvent) => {
      const r = dialog.getBoundingClientRect();
      return (
        e.clientX < r.left ||
        e.clientX > r.right ||
        e.clientY < r.top ||
        e.clientY > r.bottom
      );
    };

    let pressedOutside = false;
    const onDown = (e: PointerEvent) => {
      pressedOutside = isOutside(e);
    };
    const onUp = (e: PointerEvent) => {
      if (pressedOutside && isOutside(e)) {
        dialog.close();
      }
      pressedOutside = false;
    };

    dialog.addEventListener('pointerdown', onDown);
    dialog.addEventListener('pointerup', onUp);
    return () => {
      dialog.removeEventListener('pointerdown', onDown);
      dialog.removeEventListener('pointerup', onUp);
    };
  }, []);

  const startQrSession = useCallback(async () => {
    setQrStatus('loading');
    setQrError(null);
    setQr(null);
    try {
      const started = await mysCreateQrLogin();
      setQr(started);
      setQrStatus('created');
    } catch (err) {
      setQrError(String(err));
      setQrStatus('error');
    }
  }, []);

  useEffect(() => {
    if (!open) {
      setQr(null);
      setQrStatus('idle');
      setQrError(null);
      return;
    }
    void startQrSession();
  }, [open, startQrSession]);

  useEffect(() => {
    if (!open || !qr?.ticket) return;
    if (qrStatus !== 'created' && qrStatus !== 'scanned') return;

    let cancelled = false;
    let timer: number | null = null;

    const tick = async () => {
      if (cancelled) return;
      try {
        const res = await mysPollQrLogin(qr.ticket);
        if (cancelled) return;
        if (res.status === 'scanned') {
          setQrStatus('scanned');
        } else if (res.status === 'expired') {
          setQrStatus('expired');
          return;
        } else if (res.status === 'confirmed' && res.workspace) {
          onConfirmed(res.workspace, res.addedAccountId);
          return;
        }
      } catch (err) {
        if (cancelled) return;
        setQrError(String(err));
        setQrStatus('error');
        return;
      }
      if (!cancelled) {
        timer = window.setTimeout(() => void tick(), 2000);
      }
    };

    timer = window.setTimeout(() => void tick(), 1800);
    return () => {
      cancelled = true;
      if (timer !== null) window.clearTimeout(timer);
    };
  }, [open, qr, qrStatus, onConfirmed]);

  const statusText =
    qrStatus === 'loading'
      ? t('mys.qrLoading')
      : qrStatus === 'created'
        ? t('mys.qrCreated')
        : qrStatus === 'scanned'
          ? t('mys.qrScanned')
          : qrStatus === 'expired'
            ? t('mys.qrExpired')
            : qrStatus === 'error'
              ? qrError || t('mys.qrError')
              : '';

  return (
    <dialog
      ref={ref}
      className="mys-dialog"
      aria-labelledby="mys-qr-dialog-title"
      {...({ closedby: 'any' } as Record<string, string>)}
      onClose={() => {
        if (ref.current) {
          ref.current.returnValue = '';
        }
        onClose();
      }}
    >
      <div className="mys-dialog-head">
        <div className="mys-dialog-title-group">
          <QrCode size={17} />
          <h1 id="mys-qr-dialog-title">{title}</h1>
        </div>
        <form method="dialog">
          <button type="submit" className="btn-ghost" aria-label={t('launch.closeLabel')}>
            {t('common.close')}
          </button>
        </form>
      </div>

      <div className="mys-qr-stage">
        <div className="mys-qr-frame">
          {qr?.qrSvgDataUrl ? (
            <img
              src={qr.qrSvgDataUrl}
              alt={t('mys.qrAlt')}
              width={200}
              height={200}
            />
          ) : (
            <div className="mys-qr-placeholder">
              {qrStatus === 'loading' ? t('common.loading') : t('mys.qrPlaceholder')}
            </div>
          )}
        </div>
        <div
          className={`mys-qr-status${
            qrStatus === 'scanned'
              ? ' is-scanned'
              : qrStatus === 'expired' || qrStatus === 'error'
                ? ' is-warn'
                : ''
          }`}
        >
          {statusText}
        </div>
        <div className="mys-qr-hint">
          <ShieldCheck size={13} />
          <span>{t('mys.qrHint')}</span>
        </div>
        <div className="mys-dialog-actions center">
          <button
            type="button"
            className="btn-secondary"
            disabled={qrStatus === 'loading'}
            onClick={() => void startQrSession()}
          >
            <RefreshCw size={13} />
            <span>{t('mys.qrRefresh')}</span>
          </button>
        </div>
      </div>
    </dialog>
  );
}
