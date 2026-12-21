/**
 * The app shell: glass top bar (brand, tab navigation, monitor status), the
 * onboarding banner, the first-run setup hint, the active tab view, and the
 * toast stack. Tab navigation is frontend-owned — only one tab renders at a
 * time, so the mockup's `.view` show/hide is not needed.
 */
import { StoreProvider, useLive, useStore, type TabId } from './state';
import { ErrorBoundary } from './components/ErrorBoundary';
import { OnboardingBanner } from './components/OnboardingBanner';
import { RunnerPicker } from './components/RunnerPicker';
import { FOCUS_CARDS, layerRow } from './lib/focus';
import { SetupHint } from './components/SetupHint';
import { Toasts } from './components/Toasts';
import { fmtClock } from './lib/format';
import { Dashboard } from './tabs/Dashboard';
import { Scenes } from './tabs/Scenes';
import { History } from './tabs/History';
import { AbTest } from './tabs/AbTest';
import { GameSettings } from './tabs/GameSettings';
import { AppSettings } from './tabs/AppSettings';

const TABS: { id: TabId; label: string }[] = [
  { id: 'dashboard', label: 'Dashboard' },
  { id: 'scenes', label: 'Scenes' },
  { id: 'history', label: 'History' },
  { id: 'ab', label: 'A/B testing' },
  { id: 'game', label: 'Game settings' },
  { id: 'app', label: 'App settings' },
];

function Topbar() {
  const { tab, setTab, ready } = useStore();
  // The monitor/recording dots are the only live-driven chrome.
  const { live } = useLive();
  const attached = live?.attached ?? false;
  const recordingActive = live?.recording?.active ?? false;
  const recordingElapsed = live?.recording?.elapsed_s ?? 0;

  return (
    <header className="topbar">
      <img className="logo" src="/logo.png" alt="" />
      <div className="brand"><span className="brand-vi">VI</span>ceBench</div>
      <nav
        className="tabs"
        role="tablist"
        aria-label="Sections"
        onKeyDown={e => {
          // Arrow keys walk the tablist (wrapping), Home/End jump to the
          // ends — same as the mockup. Focus follows the activation.
          const current = TABS.findIndex(t => t.id === tab);
          if (current < 0) return;
          let target = -1;
          if (e.key === 'ArrowRight') target = (current + 1) % TABS.length;
          else if (e.key === 'ArrowLeft') target = (current - 1 + TABS.length) % TABS.length;
          else if (e.key === 'Home') target = 0;
          else if (e.key === 'End') target = TABS.length - 1;
          if (target < 0) return;
          e.preventDefault();
          setTab(TABS[target].id);
          e.currentTarget.querySelectorAll<HTMLElement>('.tab')[target]?.focus();
        }}
      >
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
            {t.label}
          </button>
        ))}
      </nav>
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
          {ready ? (attached ? 'Monitor Attached — Window Found' : 'Window Not Found') : ''}
        </span>
        <span className={recordingActive ? 'rec-label on' : 'rec-label'}>
          ● Recording… {fmtClock(recordingElapsed)}
        </span>
      </div>
    </header>
  );
}

function Shell() {
  const { tab, ready, detected, layerName, state, focusAppSettings, bootstrapError, retryBootstrap } =
    useStore();
  // The layer SetupHint points at: the one in effect when there is one, so the
  // jump lands on that layer's folder row; card-only (no row) when none is
  // detected yet, where all three layer rows sit side by side to pick from.
  const autoRunner = state?.runner.auto ?? null;
  return (
    <>
      {/* A throw here would otherwise blank the whole webview before `main`
          even renders — its own boundary keeps a crash here from taking the
          tab content down with it. */}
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
      <main role="tabpanel" aria-labelledby={`tab-${tab}`}>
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
            {tab === 'ab' && <AbTest />}
            {tab === 'game' && <GameSettings />}
            {tab === 'app' && <AppSettings />}
          </div>
        </ErrorBoundary>
      </main>
      <Toasts />
    </>
  );
}

export default function App() {
  return (
    <StoreProvider>
      <Shell />
    </StoreProvider>
  );
}