/**
 * The app shell: a left icon rail (brand + tab navigation) beside a content
 * column — a slim status strip (runner picker, monitor status), the
 * onboarding banner, the first-run setup hint, the active tab view, and the
 * toast stack. Tab navigation is frontend-owned — only one tab renders at a
 * time, so the mockup's `.view` show/hide is not needed.
 */
import { useLayoutEffect, useRef } from 'react';
import { StoreProvider, useLive, useStore, type TabId } from './state';
import { ErrorBoundary } from './components/ErrorBoundary';
import { OnboardingBanner } from './components/OnboardingBanner';
import { RunnerPicker } from './components/RunnerPicker';
import { KeyboardShortcutsEntry } from './components/KeyboardShortcuts';
import { FOCUS_CARDS, layerRow } from './lib/focus';
import { SetupHint } from './components/SetupHint';
import { UpdateNotice } from './components/UpdateNotice';
import { Toasts } from './components/Toasts';
import { SharingProvider } from './sharing/Sharing';
import { fmtClock } from './lib/format';
import { Dashboard } from './tabs/Dashboard';
import { Scenes } from './tabs/Scenes';
import { History } from './tabs/History';
import { Tests } from './tabs/Tests';
import { GameSettings } from './tabs/GameSettings';
import { AppSettings } from './tabs/AppSettings';

/** Inline SVG rail icons — Tabler Icons' own icon-per-tab mapping (gauge /
 * movie / history / chart-bar / adjustments / settings), redrawn as tiny
 * self-contained strokes instead of pulled from Tabler's CDN font: this is a
 * desktop app that has to render its own chrome with no network available,
 * so every other visual asset here (the two display fonts) is self-hosted
 * too — a CDN icon font would be the one piece of chrome that silently goes
 * blank offline. `stroke="currentColor"` so each icon follows `.tab`'s own
 * text color (muted, or accent when `.tab.active`) with no extra CSS. */
function RailIcon({ id }: { id: TabId }) {
  const common = {
    width: 16,
    height: 16,
    viewBox: '0 0 24 24',
    fill: 'none' as const,
    stroke: 'currentColor',
    strokeWidth: 1.8,
    strokeLinecap: 'round' as const,
    strokeLinejoin: 'round' as const,
    'aria-hidden': true,
  };
  switch (id) {
    case 'dashboard':
      // Gauge: an arc with a needle.
      return (
        <svg {...common}>
          <path d="M4 15a8 8 0 1 1 16 0" />
          <path d="M12 15l4-5.5" />
          <path d="M12 15h.01" />
        </svg>
      );
    case 'scenes':
      // Movie reel: a rounded frame with sprocket notches.
      return (
        <svg {...common}>
          <rect x="3.5" y="5" width="17" height="14" rx="2" />
          <path d="M3.5 9h17M3.5 15h17M8.5 5v14M15.5 5v14" />
        </svg>
      );
    case 'history':
      // Clock with a rewind arrow.
      return (
        <svg {...common}>
          <path d="M4 9a8 8 0 1 1 1.5 7" />
          <path d="M4 5v4h4" />
          <path d="M12 9v4l3 2" />
        </svg>
      );
    case 'ab':
      // Bar chart.
      return (
        <svg {...common}>
          <path d="M5 20V10M12 20V4M19 20v-7" />
        </svg>
      );
    case 'game':
      // Sliders: three adjustment rows.
      return (
        <svg {...common}>
          <path d="M5 6h9M17 6h2M5 12h2M10 12h9M5 18h12M20 18h0" />
          <circle cx="16" cy="6" r="2" />
          <circle cx="7" cy="12" r="2" />
          <circle cx="16" cy="18" r="2" />
        </svg>
      );
    case 'app':
      // Gear.
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="3" />
          <path d="M19.4 13a7.97 7.97 0 0 0 0-2l1.9-1.5-2-3.4-2.2.9a8 8 0 0 0-1.7-1L15 3.6h-4l-.4 2.4a8 8 0 0 0-1.7 1l-2.2-.9-2 3.4L6.6 11a7.97 7.97 0 0 0 0 2l-1.9 1.5 2 3.4 2.2-.9a8 8 0 0 0 1.7 1l.4 2.4h4l.4-2.4a8 8 0 0 0 1.7-1l2.2.9 2-3.4z" />
        </svg>
      );
  }
}

const TABS: { id: TabId; label: string }[] = [
  { id: 'dashboard', label: 'Dashboard' },
  { id: 'scenes', label: 'Scenes' },
  { id: 'history', label: 'History' },
  { id: 'ab', label: 'Tests' },
  { id: 'game', label: 'Game settings' },
  { id: 'app', label: 'App settings' },
];

/** The left icon rail: brand mark + vertical tab list. Replaces the old
 * horizontal glass topbar's `<nav className="tabs">` — same roles/aria
 * wiring and keyboard behavior (arrow keys walk the list, wrapping;
 * Home/End jump to the ends), just a vertical layout. Up/Down are added
 * alongside the original Left/Right now that the list reads top-to-bottom,
 * without dropping Left/Right (muscle memory from the old layout still
 * works). */
function Rail() {
  const { tab, setTab } = useStore();
  return (
    <nav
      className="rail"
      role="tablist"
      aria-label="Sections"
      onKeyDown={e => {
        const current = TABS.findIndex(t => t.id === tab);
        if (current < 0) return;
        let target = -1;
        if (e.key === 'ArrowRight' || e.key === 'ArrowDown') target = (current + 1) % TABS.length;
        else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp')
          target = (current - 1 + TABS.length) % TABS.length;
        else if (e.key === 'Home') target = 0;
        else if (e.key === 'End') target = TABS.length - 1;
        if (target < 0) return;
        e.preventDefault();
        setTab(TABS[target].id);
        e.currentTarget.querySelectorAll<HTMLElement>('.tab')[target]?.focus();
      }}
    >
      <div className="rail-brand">
        <img className="logo" src="/logo.png" alt="" />
        <div className="brand"><span className="brand-vi">VI</span>ceBench</div>
      </div>
      <div className="rail-nav">
        {TABS.map(t => (
          <button
            key={t.id}
            type="button"
            role="tab"
            id={`tab-${t.id}`}
            aria-controls={`panel-${t.id}`}
            aria-selected={tab === t.id}
            className={tab === t.id ? 'tab active' : 'tab'}
            onClick={() => setTab(t.id)}
          >
            <RailIcon id={t.id} />
            {t.label}
          </button>
        ))}
      </div>
      <div className="rail-footer">
        <UpdateNotice />
        <KeyboardShortcutsEntry />
      </div>
    </nav>
  );
}

/** The slim strip above the content area: the runner picker and the
 * monitor/recording status, carried over from the old topbar (which also
 * held the brand + tab nav — those moved into `Rail` above). */
function Topbar() {
  const { ready } = useStore();
  // The monitor/recording dots are the only live-driven chrome.
  const { live } = useLive();
  const attached = live?.attached ?? false;
  const recordingActive = live?.recording?.active ?? false;
  const recordingElapsed = live?.recording?.elapsed_s ?? 0;

  return (
    <header className="topbar">
      <RunnerPicker />
      <div className="status">
        {ready ? (
          attached ? (
            <span className="dot" />
          ) : (
            <span className="dot hollow" style={{ color: 'var(--bad)' }} />
          )
        ) : (
          // Bootstrap: no snapshot yet — a neutral placeholder dot, no claim.
          <span className="dot hollow" style={{ color: 'var(--muted)' }} aria-hidden="true" />
        )}
        <span aria-live="polite">
          {ready ? (attached ? 'Game running' : 'Game not running') : ''}
        </span>
        <span className={recordingActive ? 'rec-label on' : 'rec-label'}>
          ● Recording… {fmtClock(recordingElapsed)}
        </span>
      </div>
    </header>
  );
}

function Shell() {
  // Every tab opens at its top. A jump to one of its cards scrolls after this.
  const mainRef = useRef<HTMLElement>(null);
  const { tab, ready, detected, layerName, state, focusAppSettings, bootstrapError, retryBootstrap } =
    useStore();
  useLayoutEffect(() => {
    if (mainRef.current !== null) mainRef.current.scrollTop = 0;
  }, [tab]);
  // The layer SetupHint points at: the one in effect when there is one, so the
  // jump lands on that layer's folder row; card-only (no row) when none is
  // detected yet, where all three layer rows sit side by side to pick from.
  const autoRunner = state?.runner.auto ?? null;
  return (
    <div id="shell">
      {/* A throw here would otherwise blank the whole webview before `main`
          even renders — its own boundary keeps a crash here from taking the
          rail or the tab content down with it. */}
      <ErrorBoundary>
        <Rail />
      </ErrorBoundary>
      <div className="content-col">
        <ErrorBoundary>
          <Topbar />
          {/* While the first-run SetupHint is up (settings.ini not yet detected),
              the banner is suppressed: both point at the same App-settings folder
              step, and showing both stacks two competing CTAs on one job. Once the
              folder is detected the hint hands off and the banner takes over.
              `ready` gates it so the banner doesn't flash during bootstrap, when
              `detected` is still false for lack of a snapshot. */}
          {!(ready && !detected) && <OnboardingBanner />}
        </ErrorBoundary>
        {ready && !detected && (
          <SetupHint
            layerName={layerName}
            onOpenApp={() =>
              focusAppSettings(FOCUS_CARDS.paths, autoRunner !== null ? layerRow(autoRunner) : null)
            }
          />
        )}
        {/* Only one tab renders at a time, so <main> doubles as the active
            tabpanel (mockup: each `.view` is a `role="tabpanel"` labelled by
            its tab button). */}
        <main ref={mainRef} role="tabpanel" aria-labelledby={`tab-${tab}`}>
          {/* Bootstrap failure: every tab returns null while `!ready`, so this
              is the only thing that can render here — surface the error + Retry
              instead of a silent blank. Quiet (no animation), role=alert. */}
          {!ready && bootstrapError && (
            <div className="banner error" role="alert">
              <span>Could not load VIceBench state — {bootstrapError}</span>
              <span className="spacer" />
              <button type="button" className="btn small" onClick={retryBootstrap}>
                Retry
              </button>
            </div>
          )}
          {/* A render throw in any tab lands here instead of blanking the whole
              webview — the boundary shows an error panel with a reset button.
              Keyed by the active tab so switching tabs remounts it fresh: without
              the key, a caught error's `hasError` state survives the tab change
              and the stale fallback panel blocks every other tab until "Try
              again" is clicked. The error stays logged via `componentDidCatch`. */}
          <ErrorBoundary key={tab}>
            {/* Keyed with the boundary above so it remounts — and so its
                fade-in replays — on every tab switch, not just the first
                render. */}
            <div className="tab-enter">
              {tab === 'dashboard' && <Dashboard />}
              {tab === 'scenes' && <Scenes />}
              {tab === 'history' && <History />}
              {tab === 'ab' && <Tests />}
              {tab === 'game' && <GameSettings />}
              {tab === 'app' && <AppSettings />}
            </div>
          </ErrorBoundary>
        </main>
        <Toasts />
      </div>
    </div>
  );
}

export default function App() {
  return (
    <StoreProvider>
      <SharingProvider>
        <Shell />
      </SharingProvider>
    </StoreProvider>
  );
}