import type { ToastMessage } from '../types';

interface ToastStackProps {
  toasts: ToastMessage[];
}

export function ToastStack({ toasts }: ToastStackProps) {
  if (toasts.length === 0) return null;
  return (
    <div className="toast-stack" role="status" aria-live="polite">
      {toasts.map((toast) => (
        <div key={toast.id} className="toast-item">
          <div className={`toast-bar ${toast.tone}`} />
          <div>
            <div className="toast-title">{toast.title}</div>
            {toast.message ? <div className="toast-msg">{toast.message}</div> : null}
          </div>
        </div>
      ))}
    </div>
  );
}
