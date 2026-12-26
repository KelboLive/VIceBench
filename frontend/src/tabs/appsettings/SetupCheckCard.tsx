/**
 * "Check my setup": everything a benchmark needs, one row each, with what's
 * wrong in plain words and a button that fixes it. The backend tries each thing
 * out (`setup_check.rs`), so this only shows it and does the fixing.
 */
import { useCallback, useEffect, useRef, useState, type ReactElement } from 'react';
import { api, type AppState, type CheckFix, type CheckId, type CheckRow, type CheckState } from '../../lib/api';
import { FOCUS_CARDS } from '../../lib/focus';
import { ICON } from '../../lib/icon';
import { useStore } from '../../state';
import { ShieldCheckIcon } from './icons';

const NAMES: Record<CheckId, string> = {
  Layer: 'Layer',
  Settings: 'Game settings',
  Plugins: 'Plugins',
  Saving: 'Saving',
  FrameTimes: 'Frame times',
  Graphics: 'Graphics card',
  Game: 'Game',
  InGame: 'In the game',
};
const ORDER = Object.keys(NAMES) as CheckId[];

const STATES: Record<CheckState, { word: string; icon: ReactElement }> = {
  Good: { word: 'Works', icon: <polyline points="6 12.5 10.5 17 18.5 8" /> },
  Warn: { word: 'Could be better', icon: <path d="M12 6.5v7M12 17.2v.1" /> },
  Bad: { word: 'Doesn’t work', icon: <path d="M7.5 7.5l9 9M16.5 7.5l-9 9" /> },
  Waiting: { word: 'Can’t tell yet', icon: <path d="M7 12v.1M12 12v.1M17 12v.1" /> },
};

const FIXES: Record<CheckFix, { label: string; doing: string }> = {
  PickLayer: { label: 'Pick a layer', doing: '' },
  SetFolder: { label: 'Set the folder', doing: '' },
  InstallPlugins: { label: 'Install the plugins', doing: 'Installing…' },
  InstallPresentMon: { label: 'Install PresentMon', doing: 'Installing…' },
  AllowFrameTimes: { label: 'Allow it', doing: 'Waiting for Windows…' },
};

function headline(rows: CheckRow[]): string {
  const count = (state: CheckState) => rows.filter(row => row.state === state).length;
  const bad = count('Bad');
  if (bad > 0) return bad === 1 ? '1 thing doesn’t work' : `${bad} things don’t work`;
  const warn = count('Warn');
  if (warn > 0) return warn === 1 ? 'It works, and 1 thing could be better' : `It works, and ${warn} things could be better`;
  return count('Waiting') > 0 ? 'Good so far' : 'Everything works';
}

export function SetupCheckCard({ asked }: {
  /** Goes up when a link elsewhere asked for the check itself. */
  asked: number;
}): ReactElement {
  const { state, applyState, pushToast, focusAppSettings } = useStore();
  const [rows, setRows] = useState<CheckRow[] | null>(null);
  const [doing, setDoing] = useState<CheckFix | 'check' | null>(null);
  const busy = useRef(false);

  /** One thing at a time. After a fix it checks again. */
  const go = useCallback(
    async (fix: CheckFix | null) => {
      if (busy.current) return;
      busy.current = true;
      try {
        if (fix !== null) {
          setDoing(fix);
          const install: Partial<Record<CheckFix, () => Promise<AppState>>> = {
            InstallPlugins: api.installAllCompanionPlugins,
            InstallPresentMon: api.installPresentmon,
          };
          const next = await (install[fix] ?? api.allowFrameTimes)();
          if (next) applyState(next);
        }
        setDoing('check');
        setRows((await api.checkSetup()).rows);
      } catch (err) {
        console.error(fix === null ? 'check_setup failed' : `${fix} failed`, err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      } finally {
        busy.current = false;
        setDoing(null);
      }
    },
    [applyState, pushToast],
  );

  useEffect(() => {
    if (asked > 0) void go(null);
  }, [asked, go]);

  const press = (fix: CheckFix) => {
    if (fix === 'PickLayer') focusAppSettings(FOCUS_CARDS.runner);
    else if (fix === 'SetFolder') focusAppSettings(FOCUS_CARDS.paths);
    else void go(fix);
  };
  const checking = doing === 'check';
  const waiting = state?.setup_waiting ?? false;

  return (
    <div className="card" data-focus-card={FOCUS_CARDS.setup}>
      <div className="row">
        <h3 className="m-0 with-icon">
          <ShieldCheckIcon />
          Check my setup
        </h3>
        <span className="spacer" />
        <button
          type="button"
          className={rows === null ? 'btn teal' : 'btn small ghost'}
          disabled={doing !== null}
          onClick={() => void go(null)}
        >
          {checking ? 'Checking…' : rows === null ? 'Check it' : 'Check again'}
        </button>
      </div>
      <p className="desc" style={{ marginTop: 6 }}>
        {rows === null || checking
          ? 'Tries out everything a benchmark needs and says how to fix what doesn’t work. With the game running it checks more.'
          : null}
        {rows !== null && !checking && <b className="su-headline" role="status">{headline(rows)}</b>}
      </p>
      {(rows !== null || checking) && (
        <ul className={`su-rows${checking ? ' checking' : ''}`} aria-busy={checking}>
          {ORDER.map(id => {
            const row = rows?.find(r => r.id === id);
            const look = STATES[row?.state ?? 'Waiting'];
            // The plugins are ready, and go in when the game lets go of them.
            const closesFirst = waiting && row?.fix === 'InstallPlugins';
            return (
              <li key={id} className={`su-row ${(row?.state ?? 'Waiting').toLowerCase()}`}>
                <span className="su-mark" role="img" aria-label={row ? look.word : 'Checking'}>
                  <svg {...ICON} strokeWidth={2.4}>{look.icon}</svg>
                </span>
                <span className="su-name">{NAMES[id]}</span>
                <span className="su-says">
                  {closesFirst ? 'Close the game, and the install finishes by itself.' : (row?.says ?? '')}
                </span>
                {row?.fix && !checking && !closesFirst && (
                  <button
                    type="button"
                    className={`btn small${row.state === 'Bad' ? ' teal' : ''}`}
                    disabled={doing !== null}
                    onClick={() => row.fix && press(row.fix)}
                  >
                    {doing === row.fix ? FIXES[row.fix].doing : FIXES[row.fix].label}
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
