/**
 * The A/B testing tab: prospective, controlled experiments on top of the run
 * machinery. A session pins one scene (name + content hash + starting
 * checkpoint) and the machine's settings/hardware/driver at creation time,
 * declares what varies between arms (the axis), and labels each arm. Runs
 * started while a session is active get tagged with it; the verdict card
 * aggregates per-arm medians against a noise-band call, with a fairness
 * checklist. Ports the History tab's conventions onto the mockup's markup —
 * only existing globals.css classes, no new CSS.
 */
import { useCallback, useEffect, useRef, useState, type ReactElement } from 'react';
import {
  api,
  type AbAxis,
  type AbTest,
  type AbVerdict,
  type AppState,
  type VerdictCall,
} from '../lib/api';
import { useStore } from '../state';
import { fmtRunDate } from '../lib/format';
import { Dropdown, type DDOption } from '../components/Dropdown';
import { Pill } from '../components/Pill';
import { EmptyNote } from '../components/EmptyNote';
import { AbReportCard } from '../components/AbReportCard';
import { ReportModal } from '../components/ReportModal';

/** Axis labels + the fairness rule each one implies. */
const AXIS_OPTIONS: DDOption[] = [
  { value: 'Build', label: 'Build' },
  { value: 'Settings', label: 'Settings' },
  { value: 'Custom', label: 'Custom' },
];

const AXIS_ABOUT: Record<AbAxis, string> = {
  Build: 'Two different builds — everything else stays the same.',
  Settings: 'One setting differs (the one you pick below); everything else stays the same.',
  Custom: 'Anything else — a driver, a mod, a config tweak. Settings are not checked.',
};

/** Noise-band call → pill tone. */
export function callTone(call: VerdictCall): 'default' | 'good' | 'warn' | 'bad' | 'accent' {
  switch (call) {
    case 'LikelyReal':
      return 'accent';
    case 'InsufficientData':
      return 'warn';
    default:
      return 'default';
  }
}

/** One arm as the create form holds it (raw text, trimmed on submit). */
interface ArmDraft {
  arm_id: string;
  label: string;
}

/** The create form's default two-arm starting point — also the reset target
 * once a session is successfully created. */
const DEFAULT_ARMS: ArmDraft[] = [
  { arm_id: 'a', label: 'Build A' },
  { arm_id: 'b', label: 'Build B' },
];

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

  /** Runs tagged with one session (all of them, tagged or not — the verdict
   * re-checks eligibility itself). */
  const taggedRuns = (test: AbTest) => state.history.filter(r => r.ab_test_id === test.id);

  const armLabel = (test: AbTest, armId: string): string =>
    test.arms.find(a => a.arm_id === armId)?.label ?? armId;

  // The verdict only renders when it belongs to the currently open session —
  // switching sessions shows "Computing…" instead of the previous session's
  // numbers while the new one loads.
  const shownVerdict = verdict !== null && verdict.test_id === verdictId ? verdict : null;

  // Verdict headline, derived from the per-arm calls so the card reads as a
  // conclusion before the tables. Only the compared arms count (the control
  // is the baseline, not a finding); a LikelyReal finding outranks "needs
  // more runs", which outranks all-within-noise.
  const comparedDeltas = shownVerdict !== null ? shownVerdict.deltas.filter(d => !d.is_control) : [];
  const likelyRealDeltas = comparedDeltas.filter(d => d.call === 'LikelyReal');
  const insufficientDeltas = comparedDeltas.filter(d => d.call === 'InsufficientData');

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
        <span className="section-title" style={{ margin: 0 }}>
          {tests.length} {tests.length === 1 ? 'A/B session' : 'A/B sessions'}
        </span>
        <span className="spacer" />
      </div>

      <p className="desc" style={{ marginBottom: 12 }}>
        A session pins one scene and the machine's settings, then tags every run you start with
        the option you pick. The verdict compares options beyond run-to-run noise.
      </p>

      {/* ── Active tagging ─────────────────────────────────────────────── */}
      {activeAb !== null && (
        <div className="card">
          <h3>Tagging runs</h3>
          {activeTest === null ? (
            <>
              <div className="banner warn">
                ◆&nbsp;
                <span>
                  The tagged session <span className="mono">{activeAb.test_id}</span> no longer
                  exists — clear the tag to stop attributing runs to it.
                </span>
              </div>
              <button type="button" className="btn small ghost" disabled={busy} onClick={() => void run(() => api.clearActiveAb())}>
                Clear tag
              </button>
            </>
          ) : (
            <>
              <p className="desc" style={{ marginTop: 0 }}>
                Every run you start is tagged with <b>{activeTest.scene_name}</b> — option{' '}
                <b>{armLabel(activeTest, activeAb.arm_id)}</b>. Switch options or clear the tag below;
                the tag persists across runs.
              </p>
              <div className="row">
                <Dropdown
                  value={activeAb.arm_id}
                  options={activeArmOptions}
                  disabled={busy}
                  ariaLabel="Active option"
                  onChange={armId => void run(() => api.setActiveAb(activeTest.id, armId))}
                />
                <button
                  type="button"
                  className="btn small teal"
                  disabled={busy || state.suite.active}
                  title={
                    state.suite.active
                      ? 'A suite is already running — let it finish or cancel it first.'
                      : `Queue ${activeTest.repetitions} runs of ${activeTest.scene_name} back to back`
                  }
                  onClick={() => void run(() => api.runAbSession())}
                >
                  Run {activeTest.repetitions}×
                </button>
                <button type="button" className="btn small ghost" disabled={busy} onClick={() => void run(() => api.clearActiveAb())}>
                  Stop tagging
                </button>
              </div>
              {/* Live progress while this session's "Run N×" suite runs — the
                  same derivation the Dashboard uses to tell an A/B suite from
                  the reference suite (current scene == the tagged session's
                  pinned scene). Keeps the flow visible on this tab too. */}
              {suiteIsAb && (
                <div className="row" style={{ marginTop: 10 }}>
                  <strong>
                    {`A/B suite: scene ${suite.total - suite.remaining} of ${suite.total} — running ${suite.current_scene ?? ''}`}
                  </strong>
                  <button
                    type="button"
                    className="btn danger"
                    disabled={busy}
                    onClick={() => void run(() => api.cancelSuite())}
                  >
                    Cancel Suite
                  </button>
                </div>
              )}
              <p className="desc" style={{ marginBottom: 0 }}>
                “Run {activeTest.repetitions}×” queues this session's repetitions of the pinned scene
                back to back. Between arms, change the environment and restart the game, pick the next
                option, and run again — the verdict is notified once every option has its runs.
              </p>
            </>
          )}
        </div>
      )}

      {/* ── Sessions ───────────────────────────────────────────────────── */}
      <div className="card">
        <h3>Sessions</h3>
        {tests.length === 0 ? (
          <EmptyNote>No A/B sessions yet — create one below, then run the pinned scene once per option.</EmptyNote>
        ) : (
          <div className="table-scroll">
            <table>
              <thead>
                <tr>
                  <th>Session</th>
                  <th>Compare by</th>
                  <th>Options</th>
                  <th>Runs</th>
                  <th>Created</th>
                  <th></th>
                </tr>
              </thead>
              <tbody>
                {tests.map(test => {
                  const runs = taggedRuns(test);
                  const isActive = activeAb !== null && activeAb.test_id === test.id;
                  return (
                    <tr key={test.id}>
                      <td>
                        <b>{test.scene_name}</b>
                        <div className="mono muted" style={{ fontSize: 11 }}>{test.id}</div>
                        <div className="muted" style={{ fontSize: 11 }}>
                          Checkpoint: {test.scene_starting_checkpoint}
                        </div>
                      </td>
                      <td>
                        <Pill tone="accent">{test.axis}</Pill>
                        {test.axis === 'Settings' && test.target_setting !== null && (
                          <div className="muted mono" style={{ fontSize: 11 }}>{test.target_setting}</div>
                        )}
                      </td>
                      <td>
                        {test.arms.map(a => (
                          <span key={a.arm_id} style={{ marginRight: 6 }}>
                            {a.label}
                            {a.arm_id === test.control_arm_id && (
                              <span style={{ marginLeft: 4 }}>
                                <Pill tone="accent">Baseline</Pill>
                              </span>
                            )}
                          </span>
                        ))}
                      </td>
                      <td className="num">
                        {runs.length} / {test.repetitions}
                        {isActive && (
                          <div style={{ marginTop: 4 }}>
                            <Pill tone="good">Tagging: {armLabel(test, activeAb?.arm_id ?? '')}</Pill>
                          </div>
                        )}
                      </td>
                      <td className="mono muted">{fmtRunDate(test.created_at)}</td>
                      <td>
                        <div className="row" style={{ gap: 6 }}>
                          {!isActive && (
                            <button
                              type="button"
                              className="btn small ghost"
                              disabled={busy}
                              onClick={() =>
                                void run(() => api.setActiveAb(test.id, test.control_arm_id))
                              }
                            >
                              Tag runs
                            </button>
                          )}
                          <button
                            type="button"
                            className="btn small ghost"
                            aria-pressed={verdictId === test.id}
                            onClick={() => setVerdictId(prev => (prev === test.id ? null : test.id))}
                          >
                            Verdict
                          </button>
                          <button
                            type="button"
                            className="btn small ghost quiet danger-quiet"
                            disabled={busy}
                            onClick={() => deleteSession(test.id)}
                          >
                            Delete
                          </button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {/* ── Verdict card ───────────────────────────────────────────────── */}
      {verdictId !== null && (
        <div className="card">
          <div className="row" style={{ marginBottom: 8 }}>
            <h3 style={{ margin: 0 }}>
              {shownVerdict !== null ? `Verdict — ${shownVerdict.scene_name}` : 'Verdict'}
            </h3>
            <span className="spacer" />
            <button
              type="button"
              className="btn small ghost"
              disabled={shownVerdict === null}
              onClick={() => {
                if (shownVerdict !== null) copyVerdict(shownVerdict);
              }}
            >
              {copied ? 'Copied' : 'Copy Summary'}
            </button>
            <button
              type="button"
              className="btn small ghost"
              disabled={shownVerdict === null}
              onClick={() => setSharingVerdict(true)}
            >
              Share
            </button>
            <button
              type="button"
              className="btn small ghost quiet"
              aria-label="Close verdict"
              onClick={() => setVerdictId(null)}
            >
              ✕
            </button>
          </div>

          {shownVerdict === null ? (
            <div className="meta-fine">Computing the verdict…</div>
          ) : (
            <>
              {/* Headline banner — the conclusion at a glance. Skipped for a
                  control-only session (nothing is compared yet). */}
              {comparedDeltas.length > 0 && (
                likelyRealDeltas.length > 0 ? (
                  <div className="banner warn" style={{ marginBottom: 10 }}>
                    ◆&nbsp;
                    <span>
                      {likelyRealDeltas.length === 1
                        ? 'One option differs beyond run-to-run noise'
                        : `${likelyRealDeltas.length} options differ beyond run-to-run noise`}{' '}
                      — {likelyRealDeltas.map(d => d.label).join(', ')}.
                    </span>
                  </div>
                ) : insufficientDeltas.length > 0 ? (
                  <div className="banner warn" style={{ marginBottom: 10 }}>
                    ◆&nbsp;
                    <span>
                      {insufficientDeltas.length === 1
                        ? 'One option still needs more runs before a call lands.'
                        : `${insufficientDeltas.length} options still need more runs before a call lands.`}
                    </span>
                  </div>
                ) : (
                  <div className="banner" style={{ marginBottom: 10 }}>
                    Every option is within run-to-run noise.
                  </div>
                )
              )}
              <p className="desc" style={{ marginTop: 0 }}>{shownVerdict.summary}</p>

              {/* Fairness checklist */}
              <div style={{ marginBottom: 10 }}>
                {shownVerdict.fairness.map(f => (
                  <div key={f.label} className="row" style={{ gap: 8, marginBottom: 4 }}>
                    <Pill tone={f.ok ? 'good' : 'warn'}>{f.ok ? 'OK' : 'Check'}</Pill>
                    <b>{f.label}</b>
                    <span className="muted">{f.detail}</span>
                  </div>
                ))}
              </div>

              {/* Per-arm aggregation */}
              <div className="table-scroll">
                <table>
                  <thead>
                    <tr>
                      <th>Option</th>
                      <th>Runs</th>
                      <th>Avg FPS</th>
                      <th>1% low</th>
                      <th>95% frame</th>
                      <th>Hitches</th>
                    </tr>
                  </thead>
                  <tbody>
                    {shownVerdict.arms.map(a => (
                      <tr key={a.arm_id}>
                        <td>
                          <b>{a.label}</b>
                          {a.is_control && (
                            <span style={{ marginLeft: 6 }}>
                              <Pill tone="accent">Baseline</Pill>
                            </span>
                          )}
                          {a.below_repetitions && a.run_count > 0 && (
                            <span style={{ marginLeft: 6 }}>
                              <Pill tone="warn" title={`Below the session's ${shownVerdict.repetitions} runs each`}>
                                {a.run_count}/{shownVerdict.repetitions}
                              </Pill>
                            </span>
                          )}
                        </td>
                        <td className="num">{a.run_count}</td>
                        <td className="num">
                          {a.run_count > 0 ? (
                            <>
                              {a.avg_fps_median.toFixed(1)}
                              <span className="muted" style={{ marginLeft: 6 }}>
                                {a.avg_fps_min.toFixed(1)}–{a.avg_fps_max.toFixed(1)}
                              </span>
                            </>
                          ) : (
                            <span className="muted">—</span>
                          )}
                        </td>
                        <td className="num">{a.run_count > 0 ? a.low_1pct_median.toFixed(1) : <span className="muted">—</span>}</td>
                        <td className="num">{a.run_count > 0 ? `${a.frame_ms_p95_median.toFixed(2)} ms` : <span className="muted">—</span>}</td>
                        <td className="num">
                          {a.run_count > 0 ? a.hitch_count_median.toFixed(1) : <span className="muted">—</span>}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              {/* Deltas vs the control + noise-band calls */}
              <div className="table-scroll" style={{ marginTop: 10 }}>
                <table>
                  <thead>
                    <tr>
                      <th>Option</th>
                      <th>Δ Avg FPS</th>
                      <th>Δ 1% low</th>
                      <th>Δ 95% frame</th>
                      <th>Call</th>
                    </tr>
                  </thead>
                  <tbody>
                    {shownVerdict.deltas.map(d => {
                      const pct = d.avg_fps_delta_pct;
                      const color =
                        d.is_control || Math.abs(pct) < 1
                          ? 'var(--muted)'
                          : pct > 0
                            ? 'var(--good)'
                            : 'var(--bad)';
                      return (
                        <tr key={d.arm_id}>
                          <td>
                            <b>{d.label}</b>
                            {d.is_control && (
                              <span style={{ marginLeft: 6 }}>
                                <Pill tone="accent">Baseline</Pill>
                              </span>
                            )}
                          </td>
                          <td className="num">
                            {d.is_control || d.call === 'InsufficientData' ? (
                              <span className="muted">—</span>
                            ) : (
                              <>
                                {d.avg_fps_delta >= 0 ? '+' : ''}
                                {d.avg_fps_delta.toFixed(1)}
                                <span style={{ color, marginLeft: 6, fontFamily: 'var(--font-mono)', fontSize: 11 }}>
                                  {pct >= 0 ? '+' : ''}
                                  {pct.toFixed(1)}%
                                </span>
                              </>
                            )}
                          </td>
                          <td className="num">
                            {d.is_control || d.call === 'InsufficientData'
                              ? <span className="muted">—</span>
                              : `${d.low_1pct_delta >= 0 ? '+' : ''}${d.low_1pct_delta.toFixed(1)}`}
                          </td>
                          <td className="num">
                            {d.is_control || d.call === 'InsufficientData'
                              ? <span className="muted">—</span>
                              : `${d.frame_ms_p95_delta >= 0 ? '+' : ''}${d.frame_ms_p95_delta.toFixed(2)} ms`}
                          </td>
                          <td>
                            <Pill tone={callTone(d.call)} title={d.summary}>
                              {d.call === 'LikelyReal'
                                ? 'Likely real'
                                : d.call === 'WithinNoise'
                                  ? 'Within noise'
                                  : d.call === 'InsufficientData'
                                    ? 'No call yet'
                                    : 'Baseline'}
                            </Pill>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </>
          )}
        </div>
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
      <div className="card">
        <h3>New session</h3>
        <p className="desc" style={{ marginTop: 0 }}>
          Pins the selected scene (name + content hash + starting checkpoint) and the current
          settings, hardware, and driver. Runs started afterwards are tagged with the option you pick.
        </p>

        <div className="kv">
          <span className="key">Scene</span>
          <span className="val">
            <Dropdown
              value={sceneIndex === null ? '' : String(sceneIndex)}
              options={sceneOptions}
              disabled={busy}
              ariaLabel="Pinned scene"
              onChange={v => setSceneIndex(v === '' ? null : Number(v))}
            />
          </span>
          <span className="about">The session replays exactly this recording — runs on any other scene are excluded from the verdict.</span>
        </div>

        <div className="kv">
          <span className="key">Compare by</span>
          <span className="val">
            <Dropdown
              value={axis}
              options={AXIS_OPTIONS}
              disabled={busy}
              ariaLabel="Compare by"
              onChange={v => setAxis(v as AbAxis)}
            />
          </span>
          <span className="about">{AXIS_ABOUT[axis]}</span>
        </div>

        {axis === 'Settings' && (
          <div className="kv">
            <span className="key">Setting that differs</span>
            <span className="val">
              <Dropdown
                value={targetSetting}
                options={settingOptions}
                disabled={busy || state.settings.registry.length === 0}
                ariaLabel="Setting that differs"
                onChange={setTargetSetting}
              />
            </span>
            <span className="about">The one setting allowed to differ; everything else stays the same.</span>
          </div>
        )}

        <div className="kv">
          <span className="key">Options</span>
          <span className="val" style={{ display: 'block' }}>
            {arms.map((arm, i) => (
              <div key={i} className="row" style={{ gap: 6, marginBottom: 6 }}>
                <input
                  type="text"
                  value={arm.arm_id}
                  placeholder="id"
                  aria-label={`Option ${i + 1} id`}
                  style={{ maxWidth: 120 }}
                  onChange={e => updateArm(i, { arm_id: e.target.value })}
                />
                <input
                  type="text"
                  value={arm.label}
                  placeholder="label"
                  aria-label={`Option ${i + 1} label`}
                  style={{ maxWidth: 200 }}
                  onChange={e => updateArm(i, { label: e.target.value })}
                />
                <button
                  type="button"
                  className="btn small ghost quiet danger-quiet"
                  disabled={busy || arms.length <= 1}
                  aria-label={`Remove option ${i + 1}`}
                  onClick={() => removeArm(i)}
                >
                  ✕
                </button>
              </div>
            ))}
            <button
              type="button"
              className="btn small ghost"
              disabled={busy}
              onClick={() => setArms(prev => [...prev, { arm_id: '', label: '' }])}
            >
              Add option
            </button>
          </span>
          <span className="about">Id + label per option. Ids follow the run-id rules (no path separators, no “..”).</span>
        </div>

        <div className="kv">
          <span className="key">Baseline</span>
          <span className="val">
            <Dropdown
              value={controlArmId}
              options={controlOptions}
              disabled={busy}
              ariaLabel="Baseline"
              onChange={setControlArmId}
            />
          </span>
          <span className="about">Every difference is measured against this option.</span>
        </div>

        <div className="kv">
          <span className="key">Runs each</span>
          <span className="val">
            <input
              type="number"
              min={1}
              max={20}
              value={repetitions}
              aria-label="Runs each option"
              style={{ maxWidth: 100 }}
              onChange={e => {
                const n = Number(e.target.value);
                if (Number.isFinite(n)) setRepetitions(Math.min(20, Math.max(1, Math.round(n))));
              }}
            />
          </span>
          <span className="about">How many runs to take per option — the verdict notes options below it.</span>
        </div>

        <div className="row" style={{ marginTop: 10 }}>
          <button type="button" className="btn teal" disabled={busy} onClick={createSession}>
            Create session
          </button>
        </div>
      </div>
    </>
  );
}