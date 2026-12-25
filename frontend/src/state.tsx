/**
 * The global store: one snapshot of the command surface (`AppState`), the
 * live telemetry slice, the rolling frame-time buffer, the toast queue, and
 * frontend-owned tab navigation. Everything else reads from here.
 *
 * The store is split across TWO contexts so the 10 Hz telemetry stream can't
 * re-render the whole app:
 * - `useStore()` — command-driven state (snapshot, toasts, navigation, focus).
 *   Changes only on commands, refreshes, and user actions.
 * - `useLive()` — telemetry-driven state (live slice, rolling buffers).
 *   Changes at 10 Hz while a run is live; idle batches bail out via
 *   `liveEqual`, so nothing re-renders when the game isn't running.
 * Tabs that never read the live slice (History, A/B, the settings tabs, the
 * toast stack) subscribe to the store context alone and stay still during a
 * run; the dashboard surface subscribes to both.
 *
 * Lifecycle rules:
 * - The buffer is seeded once from `run_tail` on mount, then fed by the
 *   `"telemetry"` stream. A fresh run (or a restarted one) clears it; a
 *   finished run keeps its data on screen until the next run starts, so the
 *   graph and stat tiles never blank while idle.
 * - Toasts are one-shot from the backend (it dedups by message text); the
 *   frontend auto-dismisses after 3300 ms and on click.
 * - A finished run refreshes History exactly once (`finished_run_id`).
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import {
  api,
  type AppState,
  type AutoApply,
  type CreatorRunPhase,
  type Hitch,
  type MessageKind,
  type OnboardingState,
  type PendingSummary,
  type RecordingStatus,
  type RunRecord,
  type RunStatus,
  type Snapshot,
  type SuiteStatus,
  type Telemetry,
} from './lib/api';
import { FOCUS_CARDS } from './lib/focus';
import { JUST_SAVED } from './sharing/context';
import { inWords, runBefore } from './lib/in-words';
import { appendCapped, seedCapped, shouldClearBuffers } from './lib/runBuffer';
import { sceneIdentitiesMatch } from './lib/verdict';

export type TabId = 'dashboard' | 'scenes' | 'history' | 'ab' | 'game' | 'app';
export type SparkMode = 'flow' | 'bars' | 'dots';

/** A pending deep-link into App settings: which card to scroll to, and
 * (optionally) which row inside it to focus. `nonce` makes every jump unique
 * so re-jumping to the same target re-fires the scroll/flash. */
interface FocusTarget {
  card: string;
  row: string | null;
  nonce: number;
}

/** Rolling-buffer cap — mirrors the backend's `RUN_TAIL_LEN` (600). */
const GRAPH_WINDOW = 600;

/**
 * Toast action contract
 * ----------------------
 * `pushToast`'s optional third argument renders as a click-through link
 * inside the toast (e.g. the regression-drift toast jumping to History's
 * Watch card). Keep any new caller inside this contract so toast actions
 * read as one consistent affordance app-wide:
 *
 *  - Navigational or informational only ("View", "Open", jump to a tab or
 *    card). Never destructive, and never the sole confirmation step for a
 *    destructive action — a toast can vanish on its own timer or be
 *    dismissed by accident, so it must never be the only place a delete,
 *    discard, or other irreversible action is confirmed.
 *  - Label: short and verb-led — "View", "Open", "Undo" — never a sentence
 *    ("Click here to view"). `Toasts` builds the button's accessible name
 *    from this label plus the toast's own text, so the label itself can
 *    stay terse; it never needs to restate what the toast says.
 *  - Clicking the action both runs `onClick` and dismisses the toast (same
 *    as clicking anywhere else on it) — an action is a shortcut through the
 *    toast, not a second surface competing with it. This is distinct from
 *    the Error kind's own hardcoded "Details" link into the error log,
 *    which deliberately does *not* dismiss: it's the only way back to a
 *    toast that already auto-dismissed on its timer.
 *  - Keyboard: the action renders as a real `<button>`, so Tab reaches it
 *    and Enter/Space activate it natively. `Escape` dismisses the toast
 *    regardless of where focus is (the toast body or the action button) —
 *    a user must never be forced to click the action just to get rid of
 *    the toast.
 */
interface ToastItem {
  id: number;
  text: string;
  kind: MessageKind;
  /** True while the slide-out animation plays. */
  out: boolean;
  /** See "Toast action contract" above. Null when the toast has no action. */
  action: { label: string; onClick: () => void } | null;
}

/** Live fields that both telemetry batches and command returns carry. */
interface LiveSlice {
  attached: boolean;
  run: RunStatus | null;
  latest: Snapshot | null;
  recording: RecordingStatus;
  playing: boolean;
  pending: PendingSummary | null;
  onboarding: OnboardingState | null;
  checkpoint_pending: boolean;
  auto_apply: AutoApply | null;
  /** Seconds left in a verified checkpoint's settle window (auto-confirm
   * countdown), or null when no settle is pending. */
  checkpoint_settle_remaining_s: number | null;
  /** Where a creator-settings relaunch is in its lifecycle, while one is in
   * flight — the Dashboard's relaunch banner keeps up across the gap. Null
   * when no relaunch is pending. */
  creator_relaunch: CreatorRunPhase | null;
  /** True while `creator_relaunch` is pending and nothing was attached when
   * it was armed (a cold boot, not a relaunch into an already-warm engine) —
   * picks the Dashboard banner's cold-start-aware copy. */
  creator_relaunch_cold_launch: boolean;
  suite: SuiteStatus;
}

/** Deep equality for the small wire shapes in a live slice (nulls, flat
 * objects, arrays of flat objects — all pure JSON). Every mismatch falls
 * to "not equal", so the failure direction is a re-render, never a stale UI. */
function deepEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (a === null || b === null || typeof a !== typeof b) return false;
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
    return a.every((v, i) => deepEqual(v, b[i]));
  }
  if (typeof a !== 'object') return false;
  const ra = a as Record<string, unknown>;
  const rb = b as Record<string, unknown>;
  const keys = Object.keys(ra);
  if (keys.length !== Object.keys(rb).length) return false;
  return keys.every(k => deepEqual(ra[k], rb[k]));
}

/** True when a live slice's values are unchanged. Telemetry batches arrive
 * at 10 Hz re-serializing everything, so an idle batch carries fresh
 * objects with identical values — reference comparison would never match.
 * Returning the previous slice lets React bail out instead of re-rendering
 * the whole dashboard for a no-op batch. */
function liveEqual(a: LiveSlice | null, b: LiveSlice): boolean {
  return a !== null && deepEqual(a, b);
}

interface Store {
  /** The latest full snapshot from the command surface. */
  state: AppState | null;
  toasts: ToastItem[];
  tab: TabId;
  sparkMode: SparkMode;
  setTab: (tab: TabId) => void;
  setSparkMode: (mode: SparkMode) => void;
  /** Pending deep-link into App settings (null when none is pending). */
  focus: FocusTarget | null;
  /** Jump to App settings and focus a card (and optionally a row within it) —
   * the single funnel every "in App settings" reference goes through, so no
   * reference can be a dead end. */
  focusAppSettings: (card: string, row?: string | null) => void;
  /** The run History should open, from "See it" on a finished one. */
  runToShow: string | null;
  /** Go to History with this run open; `null` once it is. */
  showRun: (id: string | null) => void;
  /** Drop a consumed focus target (App settings calls this after it lands the
   * scroll + row focus). */
  clearFocus: () => void;
  /** Re-fetch the full snapshot (after a command, or on a finished run).
   * Resolves with the fresh `AppState` when it landed, null when it failed —
   * the telemetry listener's retry latches, and its drift-toast check, key
   * off the result. */
  refresh: () => Promise<AppState | null>;
  /** Apply a command's returned `AppState` (keeps live fields in step). */
  applyState: (next: AppState) => void;
  /** Push a toast directly — used to surface command-level `Err` returns.
   * An optional action renders as a click-through link inside the toast —
   * see the "Toast action contract" doc comment above `ToastItem`. */
  pushToast: (text: string, kind: MessageKind, action?: { label: string; onClick: () => void }) => void;
  dismissToast: (id: number) => void;
  /** True once the first snapshot has loaded — gates load-time flicker. */
  ready: boolean;
  /** Bootstrap failure message (null while loading or after success). */
  bootstrapError: string | null;
  /** Re-run the bootstrap fetch (clears the error, re-triggers the effect). */
  retryBootstrap: () => void;
  /** settings.ini found — drives the setup hint + metabar status-hero. */
  detected: boolean;
  /** The active layer's display name ("VODKA", "larp-more-better", "LARPCity", "the game"). */
  layerName: string;
}

/** The telemetry-driven slice, split out of the store so the 10 Hz stream
 * only re-renders the components that actually read it. Kept separate from
 * `Store` so a live batch never churns command-driven consumers. */
interface LiveStore {
  /** The live slice — telemetry merged with command returns. */
  live: LiveSlice | null;
  /** Rolling frame-time buffer for the current/last run (≤ 600 samples). */
  samples: Snapshot[];
  /** Hitches of the current/last run (≤ 600). */
  hitches: Hitch[];
}

const StoreContext = createContext<Store | null>(null);
const LiveContext = createContext<LiveStore | null>(null);

export function useStore(): Store {
  const store = useContext(StoreContext);
  if (!store) throw new Error('useStore must be used inside <StoreProvider>');
  return store;
}

/** The live telemetry slice + rolling buffers. Only the dashboard surface
 * (and the few components that mirror run/recording status) reads this;
 * everything else uses `useStore` alone. */
export function useLive(): LiveStore {
  const live = useContext(LiveContext);
  if (!live) throw new Error('useLive must be used inside <StoreProvider>');
  return live;
}

export function StoreProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<AppState | null>(null);
  const [live, setLive] = useState<LiveSlice | null>(null);
  const [samples, setSamples] = useState<Snapshot[]>([]);
  const [hitches, setHitches] = useState<Hitch[]>([]);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [tab, setTab] = useState<TabId>('dashboard');
  const [sparkMode, setSparkMode] = useState<SparkMode>('flow');
  const [bootstrapError, setBootstrapError] = useState<string | null>(null);
  /** Bumped by retryBootstrap so the bootstrap effect re-runs on demand. */
  const [bootstrapNonce, setBootstrapNonce] = useState(0);
  const [focus, setFocus] = useState<FocusTarget | null>(null);
  /** Monotonic counter so every jump gets a unique nonce (re-jumping to the
   * same card/row must still re-fire the scroll + flash). */
  const focusNonce = useRef(0);

  const toastSeq = useRef(0);
  const prevRun = useRef<RunStatus | null>(null);
  const handledFinishedRun = useRef<string | null>(null);
  const pendingSeen = useRef(false);
  /** The `error_log_count` last applied from a command/bootstrap snapshot —
   * the telemetry listener's "last seen" cursor. `null` until the first
   * snapshot lands, so the very first telemetry batch never toasts entries
   * logged before this session even opened. */
  const lastErrorLogCount = useRef<number | null>(null);
  /** In-flight toast timers: toast id → pending timeout handles. */
  const toastTimers = useRef<Map<number, number[]>>(new Map());

  const pushToast = useCallback(
    (text: string, kind: MessageKind, action?: { label: string; onClick: () => void }) => {
      const id = ++toastSeq.current;
      setToasts(prev => [...prev, { id, text, kind, out: false, action: action ?? null }]);
      const handles: number[] = [];
      const autoDismiss = window.setTimeout(() => {
        setToasts(prev => prev.map(t => (t.id === id ? { ...t, out: true } : t)));
        const remove = window.setTimeout(() => {
          setToasts(prev => prev.filter(t => t.id !== id));
          // The toast's lifecycle is over: drop the Map entry so it can't
          // linger (the auto-dismiss path never passes through dismissToast,
          // which is the only other place entries are removed).
          toastTimers.current.delete(id);
        }, 200);
        handles.push(remove);
      }, action || JUST_SAVED.test(text) ? 8000 : 3300); // Longer when there's something to press.
      handles.push(autoDismiss);
      toastTimers.current.set(id, handles);
    },
    [],
  );

  const dismissToast = useCallback((id: number) => {
    setToasts(prev => {
      const target = prev.find(t => t.id === id);
      if (!target || target.out) return prev;
      return prev.map(t => (t.id === id ? { ...t, out: true } : t));
    });
    // Cancel any pending auto-dismiss timers so the 3300 ms path can't later
    // re-fire on an already-dismissed toast.
    const pending = toastTimers.current.get(id);
    if (pending) {
      pending.forEach(h => window.clearTimeout(h));
      toastTimers.current.delete(id);
    }
    const remove = window.setTimeout(() => {
      setToasts(prev => prev.filter(t => t.id !== id));
      // Last handle for this toast has fired — release the entry.
      toastTimers.current.delete(id);
    }, 200);
    toastTimers.current.set(id, [remove]);
  }, []);

  // Unmount: clear every pending toast timer so none can fire on an
  // unmounted provider (setState-after-unmount) and no handles leak.
  useEffect(() => {
    const timers = toastTimers.current;
    return () => {
      timers.forEach(handles => handles.forEach(h => window.clearTimeout(h)));
      timers.clear();
    };
  }, []);

  /** A command's returned snapshot: update the snapshot and the live slice. */
  const applyState = useCallback((next: AppState) => {
    setState(next);
    setLive(prev => {
      const liveNext: LiveSlice = {
        attached: next.attached,
        run: next.run,
        latest: prev?.latest ?? null,
        recording: next.recording,
        playing: next.playing,
        pending: next.pending,
        onboarding: next.onboarding,
        checkpoint_pending: next.checkpoint_pending,
        auto_apply: next.auto_apply,
        checkpoint_settle_remaining_s: next.checkpoint_settle_remaining_s,
        creator_relaunch: next.creator_relaunch,
        creator_relaunch_cold_launch: next.creator_relaunch_cold_launch,
        suite: next.suite,
      };
      // Keep the slice's identity stable when its values didn't change, so
      // consumers keyed on `live` don't churn on every command return.
      return liveEqual(prev, liveNext) ? prev : liveNext;
    });
    // The pending-refresh latch is owned HERE, not by the telemetry listener:
    // it tracks what the last APPLIED snapshot says, so a failed refresh leaves
    // it unset (the next telemetry batch retries) and a stale command response
    // that re-nulls `pending` re-arms it (the next batch refreshes again and the
    // fresh snapshot lands). Latching on the telemetry observation instead made
    // a failed refresh permanent and let a stale `pending: null` persist until
    // the next command.
    pendingSeen.current = next.pending !== null;
    // A command that itself logged an error (e.g. a failed save) already
    // surfaces its own toast from the command's catch site — jump the
    // cursor to match so the next telemetry batch doesn't ALSO toast for it.
    lastErrorLogCount.current = next.error_log_count;
  }, []);

  const refresh = useCallback(async (): Promise<AppState | null> => {
    try {
      const next = await api.getState();
      applyState(next);
      return next;
    } catch (err) {
      console.error('ViceBench: refresh failed', err);
      // Surface it — a silent no-op leaves the user staring at stale data
      // with no clue why Refresh "did nothing".
      pushToast('Could not refresh — the app did not respond.', 'Error');
      return null;
    }
  }, [applyState, pushToast]);

  const [runToShow, setRunToShow] = useState<string | null>(null);
  const showRun = useCallback((id: string | null) => {
    setRunToShow(id);
    if (id !== null) setTab('history');
  }, []);

  /** How the run that just finished went, with the way to it. */
  const sayHowItWent = useCallback(
    (next: AppState, finishedRunId: string) => {
      const run = next.history.find(r => r.id === finishedRunId);
      if (run === undefined) return;
      const layer = (r: RunRecord) => next.runner.options.find(o => o.id === r.runner)?.display_name ?? 'VODKA';
      const words = inWords(run, runBefore(run, next.history), layer);
      const fps = `${run.scene_name}: ${Math.round(run.stats.avg_fps)} fps.`;
      pushToast(words === null ? fps : `${fps} ${words.text}.`, 'Info', {
        label: 'See it',
        onClick: () => showRun(run.id),
      });
    },
    [pushToast, showRun],
  );

  /** Regression-watch proactive trigger: when a completed run belongs to a
   * Watched scene and its drift verdict is `LikelyReal`, fire a toast right
   * away instead of waiting for someone to open History's Watch card. Runs
   * off the fresh snapshot `refresh()` just applied, so it fires regardless
   * of which tab is active — it's driven by the finished-run event, not by
   * the Watch card being mounted. */
  const maybeNotifyDrift = useCallback(
    (next: AppState, finishedRunId: string): boolean => {
      const finishedRun = next.history.find(r => r.id === finishedRunId);
      if (finishedRun === undefined) return false;
      const watch = next.watches.find(
        w =>
          w.scene_name === finishedRun.scene_name &&
          sceneIdentitiesMatch(
            finishedRun.scene_macro_hash,
            finishedRun.scene_fingerprint,
            w.scene_macro_hash,
            w.scene_fingerprint,
          ),
      );
      if (watch === undefined) return false;
      const verdict = next.drift.find(d => d.watch_id === watch.id);
      if (verdict === undefined || verdict.call !== 'LikelyReal') return false;
      pushToast(`${watch.scene_name}: ${verdict.summary}`, 'Warn', {
        label: 'View',
        onClick: () => setTab('history'),
      });
      return true;
    },
    [pushToast, setTab],
  );

  // Bootstrap: one snapshot; the run tail seeds the buffers.
  useEffect(() => {
    let cancelled = false;
    api
      .getState()
      .then(next => {
        if (cancelled) return;
        setBootstrapError(null);
        setState(next);
        // Cap the seed like every telemetry append does (rationale in
        // lib/runBuffer): the backend's RUN_TAIL_LEN mirrors GRAPH_WINDOW,
        // but enforce it here too so the buffer invariant never depends on
        // the backend staying in step.
        setSamples(seedCapped(next.run_tail.samples, GRAPH_WINDOW));
        setHitches(seedCapped(next.run_tail.hitches, GRAPH_WINDOW));
        prevRun.current = next.run;
        lastErrorLogCount.current = next.error_log_count;
        setLive(prev => ({
          attached: next.attached,
          run: next.run,
          latest: prev?.latest ?? null,
          recording: next.recording,
          playing: next.playing,
          pending: next.pending,
          onboarding: next.onboarding,
          checkpoint_pending: next.checkpoint_pending,
          auto_apply: next.auto_apply,
          checkpoint_settle_remaining_s: next.checkpoint_settle_remaining_s,
          creator_relaunch: next.creator_relaunch,
          creator_relaunch_cold_launch: next.creator_relaunch_cold_launch,
          suite: next.suite,
        }));
        // The message slot is sticky, so a toast already on screen before a
        // window reload survives it — surface it once here. Telemetry stays
        // the live toast source; applyState deliberately does not re-push.
        if (next.message) pushToast(next.message.text, next.message.kind);
      })
      .catch(err => {
        // Never leave a silent blank: a failed first fetch must be visible.
        console.error('ViceBench: bootstrap get_state failed', err);
        if (!cancelled) {
          setBootstrapError(err instanceof Error ? err.message : String(err));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [pushToast, bootstrapNonce]);

  const retryBootstrap = useCallback(() => {
    setBootstrapError(null);
    setBootstrapNonce(n => n + 1);
  }, []);

  // Deep-link into App settings: set the focus target and switch to the tab.
  // App settings consumes it (scroll + row focus) and clears it via
  // `clearFocus`; if the tab isn't mounted when the jump fires, the target
  // simply waits there until it is.
  const focusAppSettings = useCallback((card: string, row?: string | null) => {
    focusNonce.current += 1;
    setFocus({ card, row: row ?? null, nonce: focusNonce.current });
    setTab('app');
  }, []);

  const clearFocus = useCallback(() => setFocus(null), []);

  // Telemetry stream: 10 Hz batches of everything live.
  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | null = null;
    listen<Telemetry>('telemetry', ev => {
      const t = ev.payload;
      setLive(prev => {
        const liveNext: LiveSlice = {
          attached: t.attached,
          run: t.run,
          latest: t.latest ?? prev?.latest ?? null,
          recording: t.recording,
          playing: t.playing,
          pending: t.pending,
          onboarding: t.onboarding,
          checkpoint_pending: t.checkpoint_pending,
          auto_apply: t.auto_apply,
          checkpoint_settle_remaining_s: t.checkpoint_settle_remaining_s,
          creator_relaunch: t.creator_relaunch,
          creator_relaunch_cold_launch: t.creator_relaunch_cold_launch,
          suite: t.suite,
        };
        // An idle batch re-sends identical values (the backend re-serializes
        // everything each time); returning `prev` lets React bail out
        // instead of re-rendering the whole dashboard 10× a second.
        return liveEqual(prev, liveNext) ? prev : liveNext;
      });

      // Buffer lifecycle: a fresh run (or a restarted one) clears the
      // buffers; a finished run keeps its data until the next run starts.
      // Full rules and rationale live in lib/runBuffer.
      const prev = prevRun.current;
      prevRun.current = t.run;
      if (shouldClearBuffers(prev, t.run)) {
        setSamples([]);
        setHitches([]);
      }
      if (t.new_samples.length > 0) {
        setSamples(prevSamples => appendCapped(prevSamples, t.new_samples, GRAPH_WINDOW));
      }
      if (t.new_hitches.length > 0) {
        setHitches(prevHitches => appendCapped(prevHitches, t.new_hitches, GRAPH_WINDOW));
      }
      if (t.toast) pushToast(t.toast.text, t.toast.kind);
      // Push path for error-log entries that never went through the message
      // slot above (a panic, or a silently-caught error recorded directly) —
      // without this a user only ever learns about them by opening App
      // settings and exporting the log. `lastErrorLogCount` starts at the
      // bootstrap/command snapshot's count, so this only fires for entries
      // logged AFTER this session observed the app, never a backlog from
      // before.
      const seenErrorCount = lastErrorLogCount.current;
      if (seenErrorCount !== null && t.error_log_count > seenErrorCount) {
        const delta = t.error_log_count - seenErrorCount;
        pushToast(`${delta} new error${delta === 1 ? '' : 's'} logged`, 'Warn', {
          label: 'View',
          onClick: () => focusAppSettings(FOCUS_CARDS.errorlog),
        });
      }
      lastErrorLogCount.current = t.error_log_count;
      // A pending scene created by the GLOBAL HOTKEY never round-trips a
      // command (poll_hotkey runs inside the telemetry thread), so the command
      // snapshot (`state`) goes stale and the Scenes tab would silently miss it
      // — and its Start-Recording button would stay visible, letting a new
      // recording overwrite the pending one. Refresh the snapshot the moment
      // telemetry first reports a pending, so the pending card (and its name
      // pre-fill) appear. Only the null→some direction is out-of-band; the
      // some→null direction always comes back through a command. `pendingSeen`
      // is set by applyState (the last APPLIED snapshot), so a failed refresh
      // leaves it unset and the next batch retries, and a stale command
      // snapshot that re-nulls `pending` re-arms the refresh.
      const hasPending = t.pending !== null;
      if (hasPending && !pendingSeen.current) void refresh();
      // A finished run refreshes History exactly once — but a FAILED refresh
      // re-arms the latch, so the next batch retries instead of leaving History
      // stale until the next finished run.
      const finishedId = t.finished_run_id;
      if (finishedId && finishedId !== handledFinishedRun.current) {
        handledFinishedRun.current = finishedId;
        void refresh().then(next => {
          if (next === null) {
            if (handledFinishedRun.current === finishedId) {
              handledFinishedRun.current = null;
            }
            return;
          }
          // Proactive Watch trigger — regardless of which tab is active.
          // It says how the run went as well, so one message is enough.
          if (!maybeNotifyDrift(next, finishedId)) sayHowItWent(next, finishedId);
        });
      }
    }).then(fn => {
      if (cancelled) fn();
      else unlisten = fn;
    }).catch(err => {
      // `listen()` only rejects when there's no Tauri event bridge (a bare
      // browser); the packaged app always resolves it. Log rather than leave
      // an unhandled rejection so a dev session stays quiet.
      console.error('ViceBench: telemetry listen failed', err);
      // Without the event bridge the whole live UI (run clock, stat tiles,
      // graph, recording status) freezes — say so instead of going silent.
      pushToast('Live updates stopped — the app could not attach to telemetry.', 'Error');
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [pushToast, refresh, maybeNotifyDrift, sayHowItWent, focusAppSettings]);

  // HUD-toggle hotkey: the backend drains a swallowed keypress from the
  // input listener and emits `hud-toggle` (the telemetry thread can't build
  // the overlay window itself — no WebView2 message pump there). Run the
  // same async `toggle_hud` command the Dashboard button uses, so the
  // window open/close happens on the proven path.
  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | null = null;
    listen('hud-toggle', () => {
      api
        .toggleHud()
        .then(applyState)
        .catch(err => {
          console.error('ViceBench: hud-toggle failed', err);
          pushToast('Could not toggle the HUD overlay.', 'Error');
        });
    }).then(fn => {
      if (cancelled) fn();
      else unlisten = fn;
    }).catch(err => {
      // Only rejects without the Tauri event bridge (a bare browser); the
      // hotkey simply won't work there — log rather than go silent.
      console.error('ViceBench: hud-toggle listen failed', err);
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [applyState, pushToast]);

  // The in-game menu runs commands on the backend directly, so nothing here
  // gets their answer: it says when something changed, and this catches up.
  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | null = null;
    listen('app-state-changed', () => {
      api
        .getState()
        .then(applyState)
        .catch(err => console.error('ViceBench: catching up with the in-game menu failed', err));
    }).then(fn => {
      if (cancelled) fn();
      else unlisten = fn;
    }).catch(err => {
      console.error('ViceBench: app-state-changed listen failed', err);
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [applyState]);

  // Camera-waypoint hotkey: mirrors hud-toggle above. The backend drains a
  // swallowed keypress and emits one `cam-waypoint-hotkey` event per press
  // (not a batched count), so a single `add_cam_waypoint` call per event is
  // correct. The command never rejects — it notifies (toast) instead of
  // throwing when there's no ViceHook plugin dir or no pending freecam scene
  // open, so this listener needs no error branch beyond the bridge itself.
  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | null = null;
    listen('cam-waypoint-hotkey', () => {
      api
        .addCamWaypoint()
        .then(applyState)
        .catch(err => {
          console.error('ViceBench: cam-waypoint-hotkey failed', err);
          pushToast('Could not add a camera waypoint.', 'Error');
        });
    }).then(fn => {
      if (cancelled) fn();
      else unlisten = fn;
    }).catch(err => {
      console.error('ViceBench: cam-waypoint-hotkey listen failed', err);
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [applyState, pushToast]);

  // Undo-waypoint hotkey: mirrors cam-waypoint-hotkey above. Deliberately no
  // confirm dialog — the whole point of a hotkey undo is to correct a stop
  // added in the wrong spot without breaking flow by alt-tabbing to a popup;
  // the deliberate, pick-which-stop Remove button in the pending card's own
  // waypoint list is where the confirm dialog belongs.
  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | null = null;
    listen('undo-cam-waypoint-hotkey', () => {
      api
        .undoCamWaypoint()
        .then(applyState)
        .catch(err => {
          console.error('ViceBench: undo-cam-waypoint-hotkey failed', err);
          pushToast('Could not undo the last camera waypoint.', 'Error');
        });
    }).then(fn => {
      if (cancelled) fn();
      else unlisten = fn;
    }).catch(err => {
      console.error('ViceBench: undo-cam-waypoint-hotkey listen failed', err);
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [applyState, pushToast]);

  // Last-leg nudge hotkeys: mirror cam-waypoint-hotkey above. The backend
  // emits one event per press (not a batched count), so a single
  // adjust_last_cam_waypoint_leg call per event is correct. The command never
  // rejects — it notifies (toast) instead of throwing when there's no pending
  // freecam scene or only one stop — so this listener needs no error branch
  // beyond the bridge itself. `legNudgeStepMs` reads the backend's own
  // read-only constant off state instead of hardcoding a second copy of it.
  const legNudgeStepMs = state?.leg_nudge_step_ms ?? 250;
  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | null = null;
    listen('cam-waypoint-leg-increase-hotkey', () => {
      api
        .adjustLastCamWaypointLeg(legNudgeStepMs)
        .then(applyState)
        .catch(err => {
          console.error('ViceBench: cam-waypoint-leg-increase-hotkey failed', err);
          pushToast('Could not lengthen the last leg.', 'Error');
        });
    }).then(fn => {
      if (cancelled) fn();
      else unlisten = fn;
    }).catch(err => {
      console.error('ViceBench: cam-waypoint-leg-increase-hotkey listen failed', err);
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [applyState, pushToast, legNudgeStepMs]);

  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | null = null;
    listen('cam-waypoint-leg-decrease-hotkey', () => {
      api
        .adjustLastCamWaypointLeg(-legNudgeStepMs)
        .then(applyState)
        .catch(err => {
          console.error('ViceBench: cam-waypoint-leg-decrease-hotkey failed', err);
          pushToast('Could not shorten the last leg.', 'Error');
        });
    }).then(fn => {
      if (cancelled) fn();
      else unlisten = fn;
    }).catch(err => {
      console.error('ViceBench: cam-waypoint-leg-decrease-hotkey listen failed', err);
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [applyState, pushToast, legNudgeStepMs]);

  const ready = state !== null;
  const detected = state !== null && state.settings.path !== null;
  const layerName =
    state?.runner.auto
      ? state.runner.options.find(o => o.id === state.runner.auto)?.display_name ?? 'the game'
      : 'the game';

  // Memoized so the context value only changes when a field it carries
  // actually changes — a provider re-render with unchanged fields hands
  // every consumer the same object instead of a fresh one. The store value
  // deliberately carries NO telemetry-driven fields (live/samples/hitches):
  // those live in the Live context below, so a 10 Hz batch re-renders only
  // the components that read the live slice.
  const store: Store = useMemo(
    () => ({
      state,
      toasts,
      tab,
      sparkMode,
      setTab,
      setSparkMode,
      focus,
      focusAppSettings,
      clearFocus,
      runToShow,
      showRun,
      refresh,
      applyState,
      pushToast,
      dismissToast,
      ready,
      bootstrapError,
      retryBootstrap,
      detected,
      layerName,
    }),
    [
      state,
      toasts,
      tab,
      sparkMode,
      setTab,
      setSparkMode,
      focus,
      focusAppSettings,
      clearFocus,
      runToShow,
      showRun,
      refresh,
      applyState,
      pushToast,
      dismissToast,
      ready,
      bootstrapError,
      retryBootstrap,
      detected,
      layerName,
    ],
  );

  // The live context value — same memoization rule, but its deps are exactly
  // the three telemetry-driven fields, so an idle batch (liveEqual bail-out,
  // empty new_samples/new_hitches) hands every live consumer the same object.
  const liveStore: LiveStore = useMemo(() => ({ live, samples, hitches }), [live, samples, hitches]);

  return (
    <StoreContext.Provider value={store}>
      <LiveContext.Provider value={liveStore}>{children}</LiveContext.Provider>
    </StoreContext.Provider>
  );
}
