/**
 * A render error boundary: a throw anywhere in the wrapped subtree (a tab's
 * render, a child's render) would otherwise unmount the whole React tree and
 * leave a blank webview. This catches it, shows a visible panel with the
 * error text and a reset button, and keeps the rest of the app alive.
 *
 * The panel reuses only existing globals.css classes (.card, .desc, .mono,
 * .btn) — no new CSS.
 */
import { Component, type ErrorInfo, type ReactNode } from 'react';

interface Props {
  children: ReactNode;
}

interface State {
  hasError: boolean;
  error: Error | null;
}

export class ErrorBoundary extends Component<Props, State> {
  override state: State = { hasError: false, error: null };

  static getDerivedStateFromError(error: Error): State {
    return { hasError: true, error };
  }

  override componentDidCatch(error: Error, info: ErrorInfo): void {
    // Keep the stack in the console; the panel shows the message.
    console.error('VIceBench: render error', error, info);
  }

  private readonly reset = (): void => {
    this.setState({ hasError: false, error: null });
  };

  override render(): ReactNode {
    if (this.state.hasError) {
      return (
        <div className="card" role="alert">
          <h3>Something went wrong</h3>
          <p className="desc">
            A view failed to render. The rest of the app is unaffected — try
            again, or reload the window if it keeps happening.
          </p>
          {this.state.error !== null && (
            <p className="desc mono">{this.state.error.message}</p>
          )}
          <div className="row">
            <button type="button" className="btn small" onClick={this.reset}>
              Try again
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}