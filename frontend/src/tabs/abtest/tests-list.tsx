/** Every test, newest first: what came out of it, or how far it is. */
import type { ReactElement } from 'react';
import type { AbTest, ActiveAb, RunRecord, SettingRow } from '../../lib/api';
import { byItself, testWords } from '../../lib/test-words';
import { Menu, MoreIcon } from '../../components/Menu';
import { Pill } from '../../components/Pill';

export function TestsList(props: {
  tests: AbTest[];
  history: RunRecord[];
  settings: SettingRow[];
  /** The comparison new runs count for, when one is made by hand. */
  activeAb: ActiveAb | null;
  busy: boolean;
  /** The test whose result is open. */
  openId: string | null;
  onOpen: (id: string) => void;
  onContinue: (test: AbTest) => void;
  onDelete: (id: string) => void;
}): ReactElement {
  return (
    <>
      <h3 className="tests-title">Your tests</h3>
      <div className="tests-list">
        {props.tests.map(test => {
          const words = testWords(test, props.history, props.settings);
          const active = props.activeAb?.test_id === test.id;
          const open = props.openId === test.id;
          const see = (
            <button
              type="button"
              className="btn"
              aria-expanded={open}
              aria-label={`${open ? 'Close' : 'See'} ${words.title}`}
              onClick={() => props.onOpen(test.id)}
            >
              {open ? 'Close' : 'See it'}
            </button>
          );
          return (
            <div key={test.id} className="tests-row">
              <div className="tests-words">
                <b>{words.title}</b>
                <span>{words.about}</span>
              </div>
              {active && <Pill tone="good">Comparing now</Pill>}
              {words.left > 0 && !active && !open ? (
                <button
                  type="button"
                  className="btn"
                  aria-label={`Continue ${words.title}`}
                  disabled={props.busy}
                  title={byItself(test) ? undefined : 'The runs you start from now on count for it'}
                  onClick={() => props.onContinue(test)}
                >
                  Continue
                </button>
              ) : (
                see
              )}
              <Menu
                className="hr-icon-btn"
                label={`More for ${words.title}`}
                disabled={props.busy}
                items={[
                  ...(words.left > 0 && !open
                    ? [{ label: 'See how it looks so far', onClick: () => props.onOpen(test.id) }]
                    : []),
                  { label: 'Delete…', danger: true, onClick: () => props.onDelete(test.id) },
                ]}
              >
                <MoreIcon />
              </Menu>
            </div>
          );
        })}
      </div>
    </>
  );
}
