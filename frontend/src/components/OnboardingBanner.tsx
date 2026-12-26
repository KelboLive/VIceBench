import { api } from '../lib/api';
import { useLive, useStore, type TabId } from '../state';
import { FOCUS_CARDS, layerRow, RUN_THE_CHECK } from '../lib/focus';

// The tab ids the shell can actually render. The backend hands step/next tabs
// over as plain strings; if one ever arrives outside this set, casting it
// straight to `TabId` would set a tab `<main>` doesn't know and blank the
// screen. Validate before navigating so a bad value is a harmless no-op.
const TAB_IDS: readonly TabId[] = ['dashboard', 'scenes', 'history', 'ab', 'game', 'app'];
function asTabId(tab: string): TabId | null {
  return TAB_IDS.includes(tab as TabId) ? (tab as TabId) : null;
}

/**
 * Where a step click lands: a deep-link into an App-settings card when the
 * step carries `focus` (the backend's `StepFocus`), else the plain tab jump.
 * The backend sends the layer id as the row; `layerRow` maps it to the Paths
 * card's folder row (built-ins get their dedicated rows, runtime layers a
 * stable `layer:<id>` row).
 */
function stepDestination(
  step: { tab: string; focus: { card: string; row: string | null } | null },
): { card: string; row?: string | null } | { tab: TabId } | null {
  if (step.focus) return { card: step.focus.card, row: step.focus.row ? layerRow(step.focus.row) : null };
  const tab = asTabId(step.tab);
  return tab ? { tab } : null;
}

/**
 * The "getting started" strip. Steps come from the backend (`OnboardingState`)
 * in the order the user meets them — confirm the game folder was found, point at
 * the layer, install the plugins, get a scene, run a benchmark — so the count is
 * whatever the backend sends. Clicking a step (or "Next step") jumps to where
 * its work lives — an App-settings card when the step deep-links there, else
 * its tab — and ✕ dismisses for good.
 */
export function OnboardingBanner() {
  const { setTab, focusAppSettings, applyState, pushToast } = useStore();
  // The onboarding block arrives on the live slice (telemetry + command returns).
  const { live } = useLive();
  const onboarding = live?.onboarding;
  if (!onboarding) return null;

  const { steps, next_tab } = onboarding;
  // Only offer "Next step" when it points at a tab we can render.
  const nextTab = next_tab ? asTabId(next_tab) : null;
  // The first unfinished step's destination — "Next step" deep-links the same
  // way a click on that step does, so the button never lands somewhere the
  // step itself wouldn't.
  const nextStep = steps.find(s => !s.done);
  const nextDest = nextStep ? stepDestination(nextStep) : null;
  // Progress readout — the dots show WHICH steps are done, this shows how
  // many remain, so the strip reads as a checklist at a glance.
  const doneCount = steps.filter(s => s.done).length;
  return (
    <div className="banner onboarding">
      <b>{doneCount === steps.length ? "You're all set up" : 'Getting started'}</b>
      <span className="meta-fine">
        {doneCount} of {steps.length} done
      </span>
      {/* Once everything is done the individual steps have nothing left to say. */}
      {doneCount < steps.length && steps.map(step => (
        <button
          key={step.label}
          type="button"
          className="onboarding-step"
          disabled={step.done}
          aria-disabled={step.done}
          onClick={() => {
            if (step.done) return;
            const dest = stepDestination(step);
            if (!dest) return;
            if ('card' in dest) focusAppSettings(dest.card, dest.row);
            else setTab(dest.tab);
          }}
        >
          <span className={`dot sm${step.done ? '' : ' hollow'}`} />
          <span>{step.label}</span>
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
      {doneCount === steps.length && (
        <button
          type="button"
          className="btn small"
          onClick={() => focusAppSettings(FOCUS_CARDS.setup, RUN_THE_CHECK)}
        >
          Check my setup
        </button>
      )}
      {nextTab && nextDest && (
        <button
          type="button"
          className="btn small"
          onClick={() => {
            if ('card' in nextDest) focusAppSettings(nextDest.card, nextDest.row);
            else setTab(nextDest.tab);
          }}
        >
          Next step
        </button>
      )}
    </div>
  );
}