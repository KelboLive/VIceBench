/**
 * The Tests tab: what do you want to find out? A question, a few answers, and
 * VIceBench makes the runs, then says what came out in a sentence. What it can't
 * change itself (an update, a mod) the person changes between runs, and it keeps
 * count.
 *
 * - `abtest/questions.ts`    — the questions
 * - `abtest/test-setup.tsx`  — setting up a test VIceBench does by itself
 * - `abtest/create-card.tsx` — setting up one the person makes the changes for
 * - `abtest/active-card.tsx` — that one, while it's going on
 * - `abtest/tests-list.tsx`  — every test, with its result
 * - `abtest/verdict-card.tsx` — a result in full
 */
import { useCallback, useEffect, useState, type ReactElement } from 'react';
import { api, type AbAxis, type AbTest, type AbVerdict, type AppState } from '../lib/api';
import { useCommandRunner } from '../lib/useCommandRunner';
import { useConfirmDialog } from '../lib/useConfirmDialog';
import { useCopiedFeedback } from '../lib/useCopiedFeedback';
import { useStore } from '../state';
import type { DDOption } from '../components/Dropdown';
import { AbReportCard } from '../components/AbReportCard';
import { ReportModal } from '../components/ReportModal';
import { ActiveCard } from './abtest/active-card';
import { TestsList } from './abtest/tests-list';
import { TestSetup } from './abtest/test-setup';
import { BY_HAND, QUESTIONS, type Question } from './abtest/questions';
import { VerdictCard } from './abtest/verdict-card';
import { CreateCard } from './abtest/create-card';
import { defaultArms, type ArmDraft } from './abtest/meta';
import { armName, byItself, nextArm, testWords } from '../lib/test-words';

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

export function Tests(): ReactElement | null {
  const { state, pushToast, setTab } = useStore();

  // Busy-guarded command runner (shared hook — see lib/useCommandRunner).
  const { busy, run } = useCommandRunner('Tests command');
  const { requestConfirm, confirmDialog } = useConfirmDialog();

  // ── Create form (frontend-local) ───────────────────────────────────────
  const [sceneIndex, setSceneIndex] = useState<number | null>(null);
  const [axis, setAxis] = useState<AbAxis>('Build');
  /** Settings-axis target: the one setting allowed to differ ('' = none). */
  const [targetSetting, setTargetSetting] = useState('');
  const [arms, setArms] = useState<ArmDraft[]>(() => defaultArms('Build'));
  const [controlArmId, setControlArmId] = useState('a');
  const [repetitions, setRepetitions] = useState(3);
  /** The question being set up, or `null` while it's still being asked. */
  const [question, setQuestion] = useState<Question | null>(null);

  // ── Verdict panel (frontend-local) ─────────────────────────────────────
  /** The session whose verdict card is open. */
  const [verdictId, setVerdictId] = useState<string | null>(null);
  const [sharingVerdict, setSharingVerdict] = useState(false);
  const [verdict, setVerdict] = useState<AbVerdict | null>(null);
  /** Brief "Copied" feedback on the Copy Summary button (shared hook —
   *  see lib/useCopiedFeedback). */
  const { copied, copy } = useCopiedFeedback();

  /** Reset the create form back to its defaults — used once a session is
   * successfully created, so a second session doesn't start from the first
   * one's leftover draft. */
  const resetCreateForm = useCallback(() => {
    setSceneIndex(null);
    setAxis('Build');
    setTargetSetting('');
    setArms(defaultArms('Build'));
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
  const settings = state.settings.registry;
  const openTest = tests.find(t => t.id === verdictId);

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
      pushToast('Pick a scene first.', 'Warn');
      return;
    }
    if (axis === 'Settings' && targetSetting === '' && state.settings.registry.length > 0) {
      pushToast('Pick the setting to compare.', 'Warn');
      return;
    }
    const trimmed = arms.map(a => ({ arm_id: a.arm_id.trim(), label: a.label.trim() }));
    if (trimmed.some(a => a.label === '')) {
      pushToast('Give every option a name.', 'Warn');
      return;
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
      if (!ok) return;
      resetCreateForm();
      setQuestion(null);
    });
  };

  const deleteSession = (id: string) => {
    requestConfirm(
      'Delete this test? Its runs stay in History.',
      () => void run(() => api.deleteAbTest(id)),
    );
  };

  // ── Verdict copy ───────────────────────────────────────────────────────
  const copyVerdict = (v: AbVerdict) => {
    if (openTest === undefined) return;
    const words = testWords(openTest, state.history, settings);
    void copy(
      [
        words.title,
        ...v.arms.map(a => `${armName(openTest, a.label)}: ${a.avg_fps_median.toFixed(1)} fps, 1% low ${a.low_1pct_median.toFixed(1)}`),
        words.about,
      ].join('\n'),
    );
  };

  /** Asks `next`, with the sides named to match when the person changes things. */
  const ask = (next: Question) => {
    const axis: AbAxis | undefined = BY_HAND[next] ?? (next === 'setting' && settings.length === 0 ? 'Settings' : undefined);
    if (axis !== undefined) {
      setAxis(axis);
      setArms(defaultArms(axis));
      setControlArmId('a');
    }
    setQuestion(next);
  };

  /** Starts it, and shows it running. */
  const begin = (start: () => Promise<AppState>) =>
    void run(start).then(ok => {
      if (ok) setTab('dashboard');
    });

  // ── Dropdown option lists ──────────────────────────────────────────────
  const sceneOptions: DDOption[] = [
    { value: '', label: 'Pick a scene…' },
    ...state.scenes.map((s, i) => ({ value: String(i), label: s.name })),
  ];
  const settingOptions: DDOption[] = [
    { value: '', label: 'Pick a setting…' },
    ...state.settings.registry.map(r => ({ value: r.key, label: r.label })),
  ];
  const activeArmOptions: DDOption[] = activeTest !== null
    ? activeTest.arms.map(a => ({ value: a.arm_id, label: a.label }))
    : [];

  return (
    <>
      <div className="page-head">
        <h2>Tests</h2>
      </div>

      {question === null ? (
        <div className="card">
          <h3 className="m-0">What do you want to find out?</h3>
          <div className="ask">
            {QUESTIONS.map(q => (
              <button key={q.id} type="button" onClick={() => ask(q.id)}>
                <b>{q.title}</b>
                <span>{q.about}</span>
              </button>
            ))}
          </div>
        </div>
      ) : question === 'version' || question === 'own' || (question === 'setting' && settings.length === 0) ? (
        <div className="card">
          <div className="row">
            <h3 className="m-0">{QUESTIONS.find(q => q.id === question)?.title}</h3>
            <span className="spacer" />
            <button type="button" className="btn ghost" onClick={() => setQuestion(null)}>
              Ask something else
            </button>
          </div>
          <CreateCard
            sceneIndex={sceneIndex}
            onSceneIndex={setSceneIndex}
            axis={axis}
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
            registryEmpty={settings.length === 0}
            sceneOptions={sceneOptions}
            settingOptions={settingOptions}
            onCreate={createSession}
          />
        </div>
      ) : (
        <TestSetup
          key={question}
          question={question}
          state={state}
          busy={busy || suite.active}
          onStart={begin}
          onBack={() => setQuestion(null)}
          onRecordScenes={() => setTab('scenes')}
        />
      )}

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

      {question === null && tests.length > 0 && (
        <TestsList
          tests={tests}
          history={state.history}
          settings={settings}
          activeAb={activeAb}
          busy={busy || suite.active}
          openId={verdictId}
          onOpen={id => setVerdictId(prev => (prev === id ? null : id))}
          onContinue={test => {
            if (byItself(test)) begin(() => api.continueTest(test.id));
            else void run(() => api.setActiveAb(test.id, nextArm(test, state.history)));
          }}
          onDelete={deleteSession}
        />
      )}

      {/* ── Verdict card ───────────────────────────────────────────────── */}
      {question === null && openTest !== undefined && (
        <VerdictCard
          shownVerdict={shownVerdict}
          words={testWords(openTest, state.history, settings)}
          nameOf={label => armName(openTest, label)}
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
            title={`${shownVerdict.scene_name} — shareable report`}
            baseName={`${shownVerdict.scene_name} comparison`}
            onClose={() => setSharingVerdict(false)}
          >
            <AbReportCard test={shownTest} verdict={shownVerdict} />
          </ReportModal>
        );
      })()}

      {confirmDialog}
    </>
  );
}