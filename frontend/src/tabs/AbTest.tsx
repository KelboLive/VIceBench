/**
 * The A/B testing tab: prospective, controlled experiments on top of the run
 * machinery. A session pins one scene (name + content hash + starting
 * checkpoint) and the machine's settings/hardware/driver at creation time,
 * declares what varies between arms (the axis), and labels each arm. Runs
 * started while a session is active get tagged with it; the verdict card
 * aggregates per-arm medians against a noise-band call, with a fairness
 * checklist. Ports the History tab's conventions onto the mockup's markup —
 * only existing globals.css classes, no new CSS.
 *
 * This file owns the tab's STATE: the create-form drafts, the open verdict
 * card and its loading, the "Copied" feedback timer, and the create/delete/
 * copy callbacks. The cards live in `./abtest/` so each one is a small
 * presentational component with explicit props:
 *
 * - `abtest/active-card.tsx`   — the active tagging card
 * - `abtest/sessions-card.tsx` — the sessions table
 * - `abtest/verdict-card.tsx`  — the verdict card
 * - `abtest/create-card.tsx`   — the new-session create form
 * - `abtest/meta.ts`           — axis constants + the tone helper (callTone
 *                                is re-exported below so the unit test keeps
 *                                importing it from here)
 *
 * The components render the same DOM the monolith produced, so the
 * behavior-based tests (DOM queries) stay green.
 */
import { useCallback, useEffect, useRef, useState, type ReactElement } from 'react';
import { api, type AbAxis, type AbTest, type AbVerdict, type AppState } from '../lib/api';
import { useStore } from '../state';
import type { DDOption } from '../components/Dropdown';
import { AbReportCard } from '../components/AbReportCard';
import { ReportModal } from '../components/ReportModal';
import { ActiveCard } from './abtest/active-card';
import { SessionsCard } from './abtest/sessions-card';
import { VerdictCard } from './abtest/verdict-card';
import { CreateCard } from './abtest/create-card';
import { DEFAULT_ARMS, type ArmDraft } from './abtest/meta';

export { callTone } from './abtest/meta';

/** The next free arm id for a new option — a, b, c, … skipping ids already in
 * use, so "Add option" never starts from an empty id the user must fill in (and
 * never trips the "Every option needs an id" validation). The id stays editable
 * for anyone who wants a meaningful one. */
function nextArmId(arms: ArmDraft[]): string {
  const used = new Set(arms.map(a => a.arm_id.trim()));
  for (let i = 0; i < 26; i++) {
    const id = String.fromCharCode(97 + i); // a..z
    if (!used.has(id)) return id;
  }
  return `option-${used.size + 1}`;
}

export function AbTest(): ReactElement | null {
  const { state, applyState, pushToast } = useStore();

  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);

  // ── Create form (frontend-local) ───────────────────────────────────────
  const [sceneIndex, setSceneIndex] = useState<number | null>(null);
  const [axis, setAxis] = useState<AbAxis>('Build');
  /** Settings-axis target: the one setting allowed to differ ('' = none). */
  const [targetSetting, setTargetSetting] = useState('');
  const [arms, setArms] = useState<ArmDraft[]>(DEFAULT_ARMS);
  const [controlArmId, setControlArmId] = useState('a');
  const [repetitions, setRepetitions] = useState(3);

  // ── Verdict panel (frontend-local) ─────────────────────────────────────
  /** The session whose verdict card is open. */
  const [verdictId, setVerdictId] = useState<string | null>(null);
  const [sharingVerdict, setSharingVerdict] = useState(false);
  const [verdict, setVerdict] = useState<AbVerdict | null>(null);
  /** Brief "Copied" feedback on the Copy Summary button. */
  const [copied, setCopied] = useState(false);
  /** Pending "Copied" reset timer — tracked so repeat clicks don't stack
   * timers and unmount clears it. */
  const copiedTimer = useRef<number | null>(null);

  /**
   * Run one mutation command, then apply the fresh AppState it returns.
   * Resolves `true` when the command landed, `false` on failure — so a caller
   * that needs to know (e.g. resetting the create form only once the session
   * actually exists) doesn't have to guess from a void return.
   */
  const run = useCallback(
    async (fn: () => Promise<AppState>): Promise<boolean> => {
      // Synchronous re-entry guard: the `busy` state lags a click by a render,
      // so a second click in the same frame would slip past it.
      if (busyRef.current) return false;
      busyRef.current = true;
      setBusy(true);
      try {
        applyState(await fn());
        return true;
      } catch (err) {
        // Command-level `Err` rejects `invoke` and never reaches the telemetry
        // toast slot, so surface it here — otherwise the failure is silent.
        console.error('A/B command failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
        return false;
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [applyState, pushToast],
  );

  /** Reset the create form back to its defaults — used once a session is
   * successfully created, so a second session doesn't start from the first
   * one's leftover draft. */
  const resetCreateForm = useCallback(() => {
    setSceneIndex(null);
    setAxis('Build');
    setTargetSetting('');
    setArms(DEFAULT_ARMS);
    setControlArmId('a');
    setRepetitions(3);
  }, []);

  // If the open session vanished (deleted elsewhere), close the verdict card.
  useEffect(() => {
    if (state === null || verdictId === null) return;
    if (!state.ab_tests.some(t => t.id === verdictId)) {
      setVerdictId(null);
      setVerdict(null);
    }
  }, [state, verdictId]);

  // The verdict is recomputed on demand — but also whenever a newly tagged run
  // lands in History while the card is open, so it never goes stale silently.
  const taggedCount =
    state === null || verdictId === null
      ? 0
      : state.history.filter(r => r.ab_test_id === verdictId).length;
  useEffect(() => {
    if (verdictId === null) {
      setVerdict(null);
      return;
    }
    let cancelled = false;
    api
      .abVerdict(verdictId)
      .then(v => {
        if (!cancelled) setVerdict(v);
      })
      .catch(err => {
        console.error('ab_verdict failed', err);
        if (!cancelled) {
          setVerdictId(null);
          setVerdict(null);
          pushToast(err instanceof Error ? err.message : 'Could not compute the verdict.', 'Error');
        }
      });
    return () => {
      cancelled = true;
    };
  }, [verdictId, taggedCount, pushToast]);

  // Clear the pending "Copied" reset on unmount so the timer can't fire
  // against a torn-down component.
  useEffect(() => {
    return () => {
      if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current);
    };
  }, []);

  if (state === null) return null;

  const tests = state.ab_tests;
  const activeAb = state.active_ab;
  const activeTest = activeAb !== null ? tests.find(t => t.id === activeAb.test_id) ?? null : null;

  // The suite, and whether it's this session's "Run N×" suite — the same
  // derivation the Dashboard uses (an active suite whose current scene is the
  // tagged session's pinned scene is that session's suite; anything else reads
  // as the reference suite).
  const suite = state.suite;
  const suiteIsAb =
    suite.active && activeTest !== null && suite.current_scene === activeTest.scene_name;

  const armLabel = (test: AbTest, armId: string): string =>
    test.arms.find(a => a.arm_id === armId)?.label ?? armId;

  // The verdict only renders when it belongs to the currently open session —
  // switching sessions shows "Computing…" instead of the previous session's
  // numbers while the new one loads.
  const shownVerdict = verdict !== null && verdict.test_id === verdictId ? verdict : null;

  // ── Create-form handlers ───────────────────────────────────────────────
  const updateArm = (index: number, patch: Partial<ArmDraft>) => {
    setArms(prev => prev.map((a, i) => (i === index ? { ...a, ...patch } : a)));
  };

  const removeArm = (index: number) => {
    const removed = arms[index];
    const next = arms.filter((_, i) => i !== index);
    setArms(next);
    // Dropping the control arm re-points it at the first remaining arm.
    if (removed !== undefined && removed.arm_id === controlArmId && next.length > 0) {
      setControlArmId(next[0].arm_id);
    }
  };

  const createSession = () => {
    if (sceneIndex === null) {
      pushToast('Pick a scene to pin first — the session replays exactly this recording.', 'Warn');
      return;
    }
    const trimmed = arms.map(a => ({ arm_id: a.arm_id.trim(), label: a.label.trim() }));
    if (trimmed.some(a => a.arm_id === '')) {
      pushToast('Every option needs an id.', 'Warn');
      return;
    }
    // Duplicate ids are rejected client-side with the backend's exact message
    // (commands/ab_test.rs: "Option id \"{id}\" is used twice.") — the same
    // toast the user would get from the round-trip, without the round-trip.
    const seen = new Set<string>();
    for (const arm of trimmed) {
      if (seen.has(arm.arm_id)) {
        pushToast(`Option id "${arm.arm_id}" is used twice.`, 'Warn');
        return;
      }
      seen.add(arm.arm_id);
    }
    void run(() =>
      api.createAbTest(
        sceneIndex,
        axis,
        trimmed,
        controlArmId,
        repetitions,
        axis === 'Settings' && targetSetting !== '' ? targetSetting : null,
      ),
    ).then(ok => {
      // Only clear the draft once the session actually exists — a failed
      // create (rejected invoke, surfaced as a toast by `run`) must leave the
      // user's input in place to fix and resubmit.
      if (ok) resetCreateForm();
    });
  };

  const deleteSession = (id: string) => {
    if (!window.confirm('Delete this A/B session? Its tagged runs keep their tag, but the verdict can no longer be computed.')) return;
    void run(() => api.deleteAbTest(id));
  };

  // ── Verdict copy ───────────────────────────────────────────────────────
  const copyVerdict = (v: AbVerdict) => {
    if (!navigator.clipboard) return;
    const lines = [
      `A/B — ${v.scene_name} (compare by ${v.axis}, baseline: ${armLabelFor(v, v.control_arm_id)})`,
      v.summary,
      ...v.deltas.map(d => d.summary),
    ];
    navigator.clipboard.writeText(lines.join('\n')).then(() => {
      setCopied(true);
      if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current);
      copiedTimer.current = window.setTimeout(() => {
        setCopied(false);
        copiedTimer.current = null;
      }, 1500);
    }).catch(err => {
      // Clipboard write failed — surface it instead of failing silently.
      console.error('clipboard copy failed', err);
      pushToast("Couldn't copy to the clipboard.", 'Error');
    });
  };

  /** Arm label for the verdict copy (the verdict carries arms + deltas). */
  function armLabelFor(v: AbVerdict, armId: string): string {
    return v.arms.find(a => a.arm_id === armId)?.label ?? armId;
  }

  // ── Dropdown option lists ──────────────────────────────────────────────
  const sceneOptions: DDOption[] = [
    { value: '', label: 'Pick a scene…' },
    ...state.scenes.map((s, i) => ({ value: String(i), label: s.name })),
  ];
  const settingOptions: DDOption[] = [
    { value: '', label: 'None — pin every setting' },
    ...state.settings.registry.map(r => ({ value: r.key, label: r.label })),
  ];
  const activeArmOptions: DDOption[] = activeTest !== null
    ? activeTest.arms.map(a => ({ value: a.arm_id, label: a.label }))
    : [];
  const controlOptions: DDOption[] = arms.map(a => ({
    value: a.arm_id,
    label: a.label.trim() === '' ? a.arm_id : a.label,
  }));

  return (
    <>
      {/* ── Subbar ─────────────────────────────────────────────────────── */}
      <div className="subbar">
        <span className="section-title m-0">
          {tests.length} {tests.length === 1 ? 'A/B session' : 'A/B sessions'}
        </span>
        <span className="spacer" />
      </div>

      <p className="desc mb-12">
        A session pins one scene and the machine's settings, then tags every run you start with
        the option you pick. The verdict compares options beyond run-to-run noise.
      </p>

      {/* ── Active tagging ─────────────────────────────────────────────── */}
      {activeAb !== null && (
        <ActiveCard
          activeAb={activeAb}
          activeTest={activeTest}
          busy={busy}
          suite={suite}
          suiteIsAb={suiteIsAb}
          activeArmOptions={activeArmOptions}
          armLabel={armLabel}
          onSetArm={armId => {
            // The switcher only renders for a live session, so the guard is
            // unreachable — it just lets the call keep the non-null `id`.
            if (activeTest === null) return;
            void run(() => api.setActiveAb(activeTest.id, armId));
          }}
          onRunSession={() => void run(() => api.runAbSession())}
          onClearTag={() => void run(() => api.clearActiveAb())}
          onCancelSuite={() => void run(() => api.cancelSuite())}
        />
      )}

      {/* ── Sessions ───────────────────────────────────────────────────── */}
      <SessionsCard
        tests={tests}
        history={state.history}
        activeAb={activeAb}
        busy={busy}
        verdictId={verdictId}
        armLabel={armLabel}
        onTagRuns={test => void run(() => api.setActiveAb(test.id, test.control_arm_id))}
        onToggleVerdict={id => setVerdictId(prev => (prev === id ? null : id))}
        onDeleteSession={deleteSession}
      />

      {/* ── Verdict card ───────────────────────────────────────────────── */}
      {verdictId !== null && (
        <VerdictCard
          shownVerdict={shownVerdict}
          copied={copied}
          onCopy={() => {
            if (shownVerdict !== null) copyVerdict(shownVerdict);
          }}
          onShare={() => setSharingVerdict(true)}
          onClose={() => setVerdictId(null)}
        />
      )}

      {sharingVerdict && shownVerdict !== null && (() => {
        const shownTest = tests.find(t => t.id === shownVerdict.test_id);
        return shownTest === undefined ? null : (
          <ReportModal
            title={`${shownVerdict.scene_name} — A/B shareable report`}
            baseName={`${shownVerdict.scene_name} comparison`}
            onClose={() => setSharingVerdict(false)}
          >
            <AbReportCard test={shownTest} verdict={shownVerdict} />
          </ReportModal>
        );
      })()}

      {/* ── Create session ─────────────────────────────────────────────── */}
      <CreateCard
        sceneIndex={sceneIndex}
        onSceneIndex={setSceneIndex}
        axis={axis}
        onAxis={setAxis}
        targetSetting={targetSetting}
        onTargetSetting={setTargetSetting}
        arms={arms}
        onUpdateArm={updateArm}
        onRemoveArm={removeArm}
        onAddArm={() => setArms(prev => [...prev, { arm_id: nextArmId(prev), label: '' }])}
        controlArmId={controlArmId}
        onControlArmId={setControlArmId}
        repetitions={repetitions}
        onRepetitions={setRepetitions}
        busy={busy}
        registryEmpty={state.settings.registry.length === 0}
        sceneOptions={sceneOptions}
        settingOptions={settingOptions}
        controlOptions={controlOptions}
        onCreate={createSession}
      />
    </>
  );
}