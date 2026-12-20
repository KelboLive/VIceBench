import { api } from '../lib/api';
import { useStore, type TabId } from '../state';

// The tab ids the shell can actually render. The backend hands step/next tabs
// over as plain strings; if one ever arrives outside this set, casting it
// straight to `TabId` would set a tab `<main>` doesn't know and blank the
// screen. Validate before navigating so a bad value is a harmless no-op.
const TAB_IDS: readonly TabId[] = ['dashboard', 'scenes', 'history', 'ab', 'game', 'app'];
function asTabId(tab: string): TabId | null {
  return TAB_IDS.includes(tab as TabId) ? (tab as TabId) : null;
}

/**
 * The "getting started" strip. Steps come from the backend (`OnboardingState`)
 * in the order the user meets them — confirm the game folder was found, point at
 * the layer, install the plugins, get a scene, run a benchmark — so the count is
 * whatever the backend sends. Clicking a step (or "Next step") jumps to its tab,
 * and ✕ dismisses for good.
 */
export function OnboardingBanner() {
  const { live, setTab, applyState, pushToast } = useStore();
  const onboarding = live?.onboarding;
  if (!onboarding) return null;

  const { steps, next_tab } = onboarding;
  // Only offer "Next step" when it points at a tab we can render.
  const nextTab = next_tab ? asTabId(next_tab) : null;
  // Progress readout — the dots show WHICH steps are done, this shows how
  // many remain, so the strip reads as a checklist at a glance.
  const doneCount = steps.filter(s => s.done).length;
  return (
    <div className="banner">
      <b>Getting started</b>
      <span className="meta-fine">
        {doneCount} of {steps.length} done
      </span>
      {steps.map(step => (
        <button
          key={step.label}
          type="button"
          className="btn small ghost"
          style={{ display: 'inline-flex', alignItems: 'center', gap: 7, opacity: step.done ? 0.6 : 1 }}
          onClick={() => {
            if (!step.done) {
              const t = asTabId(step.tab);
              if (t) setTab(t);
            }
          }}
        >
          <span className={`dot sm${step.done ? '' : ' hollow'}`} />
          <span style={step.done ? { textDecoration: 'line-through' } : undefined}>{step.label}</span>
        </button>
      ))}
      <span className="spacer" />
      <button
        type="button"
        className="btn small ghost"
        title="Hide this — won't show again"
        aria-label="Dismiss getting started"
        onClick={() => {
          api
            .dismissOnboarding()
            .then(next => applyState(next))
            .catch(err => {
              console.error('dismissOnboarding failed', err);
              pushToast('Could not dismiss the getting-started banner.', 'Error');
            });
        }}
      >
        ✕
      </button>
      {nextTab && (
        <button type="button" className="btn small" onClick={() => setTab(nextTab)}>
          Next step
        </button>
      )}
    </div>
  );
}