/**
 * Setting up a test that VIceBench does by itself: the setting and its values,
 * the weather, the same thing over and over, or the reference scenes. Says how
 * many runs that makes and about how long it takes before anything starts.
 */
import { useState, type ReactElement, type ReactNode } from 'react';
import { api, type AppState } from '../../lib/api';
import { dispVal } from '../../lib/format';
import { Dropdown } from '../../components/Dropdown';
import { PluginLink } from '../../components/PluginLink';
import { howLong } from '../../lib/test-words';
import { WEATHERS } from '../../lib/weather';
import { QUESTIONS, type Question } from './questions';

/** A row of answers to press. */
function Picks(props: {
  label: string;
  options: { id: string; label: string }[];
  picked: string[];
  disabled?: boolean;
  onPick: (id: string) => void;
}): ReactElement {
  return (
    <div className="picks" role="group" aria-label={props.label}>
      {props.options.map(o => (
        <button
          key={o.id}
          type="button"
          aria-pressed={props.picked.includes(o.id)}
          disabled={props.disabled}
          onClick={() => props.onPick(o.id)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

function Row(props: { label: string; children: ReactNode }): ReactElement {
  return (
    <div className="setup-row">
      <span>{props.label}</span>
      <div>{props.children}</div>
    </div>
  );
}

const count = (n: number, one: string, more: string) => `${n} ${n === 1 ? one : more}`;

export function TestSetup(props: {
  question: Exclude<Question, 'version' | 'own'>;
  state: AppState;
  busy: boolean;
  onStart: (start: () => Promise<AppState>) => void;
  onBack: () => void;
  onRecordScenes: () => void;
}): ReactElement {
  const { question, state, busy } = props;
  const names = state.scenes.map(s => s.name);
  const selected = state.selected_scene === null ? undefined : names[state.selected_scene];
  const [scene, setScene] = useState(selected ?? names[0] ?? '');
  const [several, setSeveral] = useState<string[]>(scene === '' ? [] : [scene]);
  const [key, setKey] = useState('');
  const [values, setValues] = useState<string[]>([]);
  const [weathers, setWeathers] = useState<string[]>(question === 'weather' ? ['am_clear', 'am_rain'] : []);
  const [times, setTimes] = useState(question === 'steady' ? 5 : 3);

  const toggle = (list: string[], id: string) => (list.includes(id) ? list.filter(x => x !== id) : [...list, id]);
  const setting = state.settings.registry.find(s => s.key === key) ?? null;
  const pickSetting = (next: string) => {
    setKey(next);
    const choices = state.settings.registry.find(s => s.key === next)?.choices ?? [];
    // All of them when that's a test, or else what's in effect, to add to.
    const now = state.settings.values[next];
    setValues(
      choices.length <= 4 ? choices.map(c => c.text) : choices.map(c => c.text).filter(text => text === now),
    );
  };
  // In the order they're listed, whichever was pressed first: the first is what
  // the others are measured against.
  const valuesInOrder = setting?.choices.map(c => c.text).filter(text => values.includes(text)) ?? [];
  const weathersInOrder = WEATHERS.map(w => w.id).filter(id => weathers.includes(id));

  const withWeather = question === 'weather' || (question === 'setting' && weathers.length > 0);
  const noPlugin = state.config.vicehook_plugin_dir === null;
  const noStart = scene !== '' && state.scenes.find(s => s.name === scene)?.scene_state == null;
  const missingReference = state.templates.map(t => t.name).filter(name => !names.includes(name));

  const runs =
    question === 'setting'
      ? valuesInOrder.length * times * Math.max(1, weathersInOrder.length)
      : question === 'weather'
        ? weathersInOrder.length * times
        : question === 'steady'
          ? several.length * times
          : state.templates.length;
  const problem =
    names.length === 0 && question !== 'reference'
      ? 'Make a scene first, under Scenes.'
      : question === 'setting' && setting === null
        ? 'Pick a setting.'
        : question === 'setting' && valuesInOrder.length < 2
          ? 'Pick at least two values.'
          : question === 'weather' && weathersInOrder.length < 2
            ? 'Pick at least two kinds of weather.'
            : question === 'steady' && several.length === 0
              ? 'Pick a scene.'
              : withWeather && noPlugin
                ? 'Changing the weather needs the VIceBench plugin.'
                : withWeather && noStart
                  ? 'This scene was saved without where it starts, so its weather can’t be changed. Pick another one.'
                  : null;
  const minutes = howLong((runs * state.config.benchmark_duration_s) / 60);
  const each = times === 1 ? 'once' : `${times} times`;
  const plan =
    question === 'setting'
      ? `${count(valuesInOrder.length, 'value', 'values')}${
          weathersInOrder.length > 0 ? ` in ${count(weathersInOrder.length, 'kind', 'kinds')} of weather` : ''
        }, ${each} each: ${runs} runs, about ${minutes}, plus starting the game ${valuesInOrder.length * times} times.`
      : question === 'reference'
        ? `${count(runs, 'run', 'runs')}, about ${minutes}.`
        : `${each === 'once' ? 'Once' : `${times} times`} each: ${count(runs, 'run', 'runs')}, about ${minutes}.`;

  const start = () =>
    props.onStart(() =>
      question === 'steady'
        ? api.queueCustomSuite(several, several.map(() => times))
        : question === 'reference'
          ? api.queueReferenceSuite()
          : api.startTest(scene, question === 'setting' ? key : null, question === 'setting' ? valuesInOrder : [], weathersInOrder, times),
    );

  return (
    <>
      <div className="card test-setup">
        <div className="row">
          <h3 className="m-0">{QUESTIONS.find(q => q.id === question)?.title}</h3>
          <span className="spacer" />
          <button type="button" className="btn ghost" onClick={props.onBack}>
            Ask something else
          </button>
        </div>

        {question === 'reference' && (
          <p className="desc">
            {state.templates.map(t => t.name).join(', ')}: the same scenes for everyone, so results can be
            compared.
            {missingReference.length > 0 && (
              <>
                {' '}
                You don’t have {missingReference.join(' or ')} yet. The ready-made ones are added when you start.{' '}
                <button type="button" className="settings-link" onClick={props.onRecordScenes}>
                  Record them yourself
                </button>
              </>
            )}
          </p>
        )}
        {question === 'setting' && (
          <>
            <Row label="Setting">
              <Dropdown
                value={key}
                options={[
                  { value: '', label: 'Pick a setting…' },
                  ...state.settings.registry.map(s => ({ value: s.key, label: s.label })),
                ]}
                ariaLabel="Setting to test"
                onChange={pickSetting}
              />
            </Row>
            {setting !== null && (
              <Row label="Values to try">
                <Picks
                  label="Values to try"
                  options={setting.choices.map(c => ({ id: c.text, label: dispVal(c.text) }))}
                  picked={values}
                  disabled={busy}
                  onPick={id => setValues(v => toggle(v, id))}
                />
              </Row>
            )}
          </>
        )}
        {(question === 'setting' || question === 'weather') && (
          <Row label="Scene">
            <Dropdown
              value={scene}
              options={names.map(name => ({ value: name, label: name }))}
              ariaLabel="Scene to test in"
              onChange={setScene}
            />
          </Row>
        )}
        {question === 'steady' && (
          <Row label="Scenes">
            <Picks
              label="Scenes"
              options={names.map(name => ({ id: name, label: name }))}
              picked={several}
              disabled={busy}
              onPick={id => setSeveral(s => toggle(s, id))}
            />
          </Row>
        )}
        {question !== 'reference' && (
          <Row label="Times each">
            <Picks
              label="Times each"
              options={(question === 'steady' ? [3, 5, 10] : [1, 3, 5]).map(n => ({ id: String(n), label: String(n) }))}
              picked={[String(times)]}
              disabled={busy}
              onPick={id => setTimes(Number(id))}
            />
            {times < 3 && <p className="meta-fine">From 3 on, it can tell a real difference from luck.</p>}
          </Row>
        )}
        {(question === 'setting' || question === 'weather') && (
          <Row label="Weather">
            <Picks
              label="Weather"
              options={[...(question === 'setting' ? [{ id: '', label: 'As the scene has it' }] : []), ...WEATHERS]}
              picked={question === 'setting' && weathers.length === 0 ? [''] : weathers}
              disabled={busy}
              onPick={id => setWeathers(w => (id === '' ? [] : toggle(w, id)))}
            />
          </Row>
        )}

        <div className="setup-start">
          <span role="status">
            {problem ?? plan}
            {withWeather && noPlugin && (
              <>
                {' '}
                <PluginLink plugin="plugin-natives">Install it</PluginLink>
              </>
            )}
          </span>
          <button type="button" className="btn primary" disabled={busy || problem !== null || runs === 0} onClick={start}>
            Start the test
          </button>
        </div>
      </div>
      <p className="meta-fine">
        {question === 'steady'
          ? 'VIceBench does it all by itself. How steady they are is under History, in Repeatability.'
          : question === 'reference'
            ? 'VIceBench does it all by itself. The results are in History.'
            : `VIceBench does it all by itself${
                question === 'setting' ? ', puts your settings back afterwards' : ''
              }, and says which differences are real and which are just luck.`}
      </p>
    </>
  );
}
