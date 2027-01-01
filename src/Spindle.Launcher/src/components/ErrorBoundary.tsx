import { Component, type ErrorInfo, type ReactNode } from 'react';
import { AlertTriangle, RotateCw } from 'lucide-react';
import { tGlobal } from '../i18n';

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  error: Error | null;
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('[Spindle UI] render error', error, info.componentStack);
  }

  render() {
    if (this.state.error) {
      const message = this.state.error.message || String(this.state.error);
      return (
        <div className="fatal-boundary" role="alert">
          <div className="fatal-card">
            <div className="fatal-title">
              <AlertTriangle size={16} />
              <span>{tGlobal('error.boundaryTitle')}</span>
            </div>
            <p className="fatal-hint">{tGlobal('error.boundaryHint')}</p>
            <pre className="fatal-detail">{message}</pre>
            <div className="fatal-actions">
              <button
                type="button"
                className="btn-primary"
                onClick={() => window.location.reload()}
              >
                <RotateCw size={13} />
                <span>{tGlobal('error.reload')}</span>
              </button>
              <button
                type="button"
                className="btn-secondary"
                onClick={() => this.setState({ error: null })}
              >
                {tGlobal('error.retryRender')}
              </button>
            </div>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
