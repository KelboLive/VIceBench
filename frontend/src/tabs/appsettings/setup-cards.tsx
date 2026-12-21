/**
 * The App settings cards that describe WHAT runs and WHERE things live: the
 * hardware snapshot, the runner pick, the configurable paths, the contract-drift
 * diagnostic and the error-log export. Split out of `AppSettings.tsx` so the tab
 * file owns the draft/save state and each card owns its own layout.
 *
 * Every card is pure presentational — it receives the data and the callbacks it
 * needs as props and renders the same markup the monolith produced, so the DOM
 * (and the `.kv` rows the tests query) is unchanged.
 */
import { useState, type ReactElement } from 'react';
import type {
  AppConfig,
  ContractCheckReport,
  HardwareInfo,
  Runner,
  RunnerOption,
} from '../../lib/api';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { Pill } from '../../components/Pill';
import { SettingsLink } from '../../components/SettingsLink';
import { FOCUS_CARDS, FOCUS_ROWS, layerRow } from '../../lib/focus';
import { mbToGb } from '../../lib/format';
import { PathRow, TextRow } from './rows';
import { RUNNER_NAMES } from './meta';

/** The layers with their own dedicated folder rows in PathsCard. Any other
 * layer in `runner.options` gets a generated row from its display name. */
const BUILT_IN_RUNNERS: ReadonlySet<Runner> = new Set(['vodka', 'larpmorebetter', 'larpcity']);

/** "A", "A or B", "A, B, or C" - the human list for Runner card copy. */
function formatLayerNames(names: string[]): string {
  if (names.length === 0) return 'a configured layer';
  if (names.length === 1) return names[0];
  if (names.length === 2) return `${names[0]} or ${names[1]}`;
  return `${names.slice(0, -1).join(', ')}, or ${names[names.length - 1]}`;
}

/**
 * Returns a copy of `layer_roots` with `runner`'s entry set to `value`, or
 * removed when `value` is empty — mirrors `AppConfig::set_root` on the
 * backend, but as an immutable update since `layer_roots` is plain JSON data
 * here, not a map with a setter.
 */
function withLayerRoot(
  layerRoots: AppConfig['layer_roots'],
  runner: Runner,
  value: string,
): AppConfig['layer_roots'] {
  const next = { ...layerRoots };
  if (value === '') {
    delete next[runner];
  } else {
    next[runner] = value;
  }
  return next;
}

/** The hardware snapshot card: CPU / GPU / RAM tiles + the driver note. */
export function HardwareCard(props: {
  hw: HardwareInfo;
  driverLabel: string;
  busy: boolean;
  onRefresh: () => void;
}): ReactElement {
  const { hw } = props;
  return (
    <div className="card">
      <div className="row">
        <h3 style={{ margin: 0 }}>Your hardware</h3>
        <span className="spacer" />
        <button type="button" className="btn small ghost" disabled={props.busy} onClick={props.onRefresh}>
          Refresh
        </button>
      </div>
      <p className="desc" style={{ marginTop: 6 }}>
        Recorded with every benchmark run so results stay comparable across machines.
      </p>
      <div className="statgrid" style={{ marginTop: 12, marginBottom: 0 }}>
        <div className="tile">
          <div className="label">CPU</div>
          <div className="value" style={{ fontSize: 16 }}>{hw.cpu_name}</div>
        </div>
        <div className="tile">
          <div className="label">GPU</div>
          <div className="value" style={{ fontSize: 16 }}>
            {hw.gpu_name} · {Math.round(mbToGb(hw.gpu_vram_total_mb))} GB
          </div>
        </div>
        <div className="tile">
          <div className="label">RAM</div>
          <div className="value" style={{ fontSize: 16 }}>{Math.round(mbToGb(hw.ram_total_mb))} GB</div>
        </div>
      </div>
      {props.driverLabel !== '' && (
        <p className="meta-fine" style={{ marginTop: 10, marginBottom: 0 }}>
          GPU driver auto-detected: <span className="mono">{props.driverLabel}</span> — stamped on
          every run and pinned by new A/B sessions.
        </p>
      )}
    </div>
  );
}

/** The runner pick card — the one field applied immediately (not part of the draft). */
export function RunnerCard(props: {
  pick: Runner | null;
  options: DDOption[];
  layerNames: string[];
  autoName: string | null;
  busy: boolean;
  onPick: (runner: Runner | null) => void;
}): ReactElement {
  return (
    <div className="card" data-focus-card={FOCUS_CARDS.runner}>
      <h3>Runner</h3>
      <p className="desc" style={{ marginBottom: 10 }}>
        Which compatibility layer to benchmark. Auto-detect picks{' '}
        {formatLayerNames(props.layerNames)} from the folder you point at.
      </p>
      <div className="kv">
        <span className="key">Runner</span>
        <span className="val">
          <Dropdown
            value={props.pick ?? ''}
            options={props.options}
            disabled={props.busy}
            ariaLabel="Runner"
            onChange={v => props.onPick(v === '' ? null : (v as Runner))}
          />
        </span>
        <span className="about">
          {props.autoName !== null ? (
            `Detected: ${props.autoName}`
          ) : (
            <>
              No layer detected yet — point VIceBench at a folder in{' '}
              <SettingsLink card={FOCUS_CARDS.paths}>Paths</SettingsLink>.
            </>
          )}
        </span>
      </div>
    </div>
  );
}

/** The configurable-paths card. The rows that decide WHERE the game and its
 * plugins live stay visible (they're the deep-link targets and the setup
 * flow); the rows that are set once and rarely revisited (target exe, ini
 * override, PresentMon, output/scenes dirs) collapse into an "Advanced paths"
 * disclosure so the card stays a short list for daily use. */
export function PathsCard(props: {
  draft: AppConfig;
  options: RunnerOption[];
  patch: (partial: Partial<AppConfig>) => void;
  pickFolderInto: (set: (value: string) => void) => void;
  pickFileInto: (set: (value: string) => void) => void;
}): ReactElement {
  const { draft, options, patch, pickFolderInto, pickFileInto } = props;
  // Purely presentational disclosure state — the draft lives in the tab, so
  // collapsing never loses an edit.
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const runtimeLayers = options.filter(layer => !BUILT_IN_RUNNERS.has(layer.id));
  return (
    <div className="card" data-focus-card={FOCUS_CARDS.paths}>
      <h3>Paths</h3>
      <p className="desc" style={{ marginBottom: 10 }}>
        Where VIceBench finds the game and its plugins. Everything else is set
        once and lives under Advanced.
      </p>
      <PathRow
        label="VODKA folder"
        about="Where vodka.exe lives. Used to auto-find settings.ini and, on a git checkout, tag each run with its commit."
        value={draft.layer_roots.vodka ?? ''}
        placeholder="not set"
        rowId={FOCUS_ROWS.vodka}
        onInput={v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'vodka', v) })}
        onBrowse={() => pickFolderInto(v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'vodka', v) }))}
      />
      <PathRow
        label="larp-more-better folder"
        about="The folder whose bin\\larp.exe and bin\\settings-template.ini mark it. Used to auto-find settings.ini and tag runs with its commit."
        value={draft.layer_roots.larpmorebetter ?? ''}
        placeholder="not set"
        rowId={FOCUS_ROWS.larpMoreBetter}
        onInput={v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'larpmorebetter', v) })}
        onBrowse={() =>
          pickFolderInto(v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'larpmorebetter', v) }))
        }
      />
      <PathRow
        label="LARPCity folder"
        about="The Larp folder whose bin\\larp.exe is the runtime. Used to auto-find settings.ini and tag runs with its commit."
        value={draft.layer_roots.larpcity ?? ''}
        placeholder="not set"
        rowId={FOCUS_ROWS.larpCity}
        onInput={v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'larpcity', v) })}
        onBrowse={() => pickFolderInto(v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'larpcity', v) }))}
      />
      {runtimeLayers.map(layer => (
        <PathRow
          key={layer.id}
          label={`${layer.display_name} folder`}
          about={`Where ${layer.display_name} is installed. Used to auto-find settings.ini and tag runs with its commit.`}
          value={draft.layer_roots[layer.id] ?? ''}
          placeholder="not set"
          rowId={layerRow(layer.id)}
          onInput={v => patch({ layer_roots: withLayerRoot(draft.layer_roots, layer.id, v) })}
          onBrowse={() =>
            pickFolderInto(v => patch({ layer_roots: withLayerRoot(draft.layer_roots, layer.id, v) }))
          }
        />
      ))}
      <PathRow
        label="ViceBenchNatives plugin dir"
        about="Optional — where ViceBenchNatives.asi loads from, letting scenes auto-apply their starting position/weather/wanted level."
        value={draft.vicehook_plugin_dir ?? ''}
        placeholder="not set"
        rowId={FOCUS_ROWS.natives}
        onInput={v => patch({ vicehook_plugin_dir: v === '' ? null : v })}
        onBrowse={() => pickFolderInto(v => patch({ vicehook_plugin_dir: v }))}
      />
      <PathRow
        label="Kerosene addon dir"
        about="Optional — where ViceBenchControl.asi writes from, for capturing and respawning a Kerosene-spawned vehicle."
        value={draft.kerosene_addon_dir ?? ''}
        placeholder="not set"
        rowId={FOCUS_ROWS.kerosene}
        onInput={v => patch({ kerosene_addon_dir: v === '' ? null : v })}
        onBrowse={() => pickFolderInto(v => patch({ kerosene_addon_dir: v }))}
      />
      <div
        className={advancedOpen ? 'group-card' : 'group-card collapsed'}
        style={{
          marginTop: 12,
          padding: '10px 12px',
          border: '1px solid var(--glass-border)',
          borderRadius: 'var(--radius-sm)',
        }}
      >
        <div
          className="group-head clickable"
          role="button"
          tabIndex={0}
          aria-expanded={advancedOpen ? 'true' : 'false'}
          onClick={() => setAdvancedOpen(v => !v)}
          onKeyDown={e => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              setAdvancedOpen(v => !v);
            }
          }}
        >
          <span className="caret" aria-hidden="true">
            <svg
              width="12"
              height="12"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2.6"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <polyline points="6 9 12 15 18 9" />
            </svg>
          </span>
          <h3>Advanced paths</h3>
        </div>
        <div className="group-body">
          <PathRow
            label="Target exe"
            about="The process name VIceBench watches for CPU, memory and frame timing. Browse picks a file and keeps just its name."
            value={draft.target_exe}
            onInput={v => patch({ target_exe: v })}
            onBrowse={() => pickFileInto(v => patch({ target_exe: v.split(/[/\\]/).pop() ?? v }))}
          />
          <PathRow
            label="settings.ini override"
            about="Leave unset to use the active layer's folder. Set this only if settings.ini lives somewhere the layer doesn't look."
            value={draft.settings_ini_override ?? ''}
            placeholder="not set"
            onInput={v => patch({ settings_ini_override: v === '' ? null : v })}
            onBrowse={() => pickFileInto(v => patch({ settings_ini_override: v }))}
          />
          <PathRow
            label="PresentMon exe"
            about="Optional — Intel's PresentMon for a fine-grained per-present frame timeline. Left unset, the window caption is used."
            value={draft.presentmon_exe ?? ''}
            placeholder="not set"
            onInput={v => patch({ presentmon_exe: v === '' ? null : v })}
            onBrowse={() => pickFileInto(v => patch({ presentmon_exe: v }))}
          />
          <TextRow
            label="PresentMon template"
            about="How PresentMon is launched; {exe}, {pid} and {out} are filled in automatically."
            value={draft.presentmon_template}
            onInput={v => patch({ presentmon_template: v })}
          />
          <PathRow
            label="Output dir"
            about="Where each run's run.json, samples.csv and hitches.csv are saved. Relative paths resolve next to the tool."
            value={draft.output_dir}
            onInput={v => patch({ output_dir: v })}
            onBrowse={() => pickFolderInto(v => patch({ output_dir: v }))}
          />
          <PathRow
            label="Scenes dir"
            about="Where recorded input macros (Scenes tab) are saved. Relative paths resolve next to the tool."
            value={draft.scenes_dir}
            onInput={v => patch({ scenes_dir: v })}
            onBrowse={() => pickFolderInto(v => patch({ scenes_dir: v }))}
          />
          <PathRow
            label="Reference scenes dir"
            about="Where bundled reference scenes are looked for when installing the reference scene pack."
            value={draft.reference_scenes_dir}
            onInput={v => patch({ reference_scenes_dir: v })}
            onBrowse={() => pickFolderInto(v => patch({ reference_scenes_dir: v }))}
          />
          <PathRow
            label="Route pack dir"
            about="Where bundled route files are looked for when installing the route pack."
            value={draft.route_pack_dir}
            onInput={v => patch({ route_pack_dir: v })}
            onBrowse={() => pickFolderInto(v => patch({ route_pack_dir: v }))}
          />
        </div>
      </div>
    </div>
  );
}

/** The contract-drift diagnostic card: probes the install folder against the pinned contracts. */
export function ContractCard(props: {
  report: ContractCheckReport | null;
  options: RunnerOption[];
  busy: boolean;
  onRecheck: () => void;
}): ReactElement {
  const { report } = props;
  const runner = report?.runner ?? null;
  const runnerName =
    runner === null
      ? null
      : (props.options.find(o => o.id === runner)?.display_name ??
        RUNNER_NAMES[runner] ??
        runner);
  return (
    <div className="card">
      <div className="row">
        <h3 style={{ margin: 0 }}>Contract check</h3>
        <span className="spacer" />
        <button type="button" className="btn small ghost" disabled={props.busy} onClick={props.onRecheck}>
          Re-check
        </button>
      </div>
      <p className="desc" style={{ marginTop: 6 }}>
        Probes the install folder of the layer in effect against the pinned contracts VIceBench
        depends on — install-folder markers, launch entrypoints and the settings-file layout. A
        failed row means the layer's files moved or were renamed (or the folder is incomplete).
        Runtime contracts — window captions, process matching — can only be verified with the
        game running.
      </p>
      {report === null ? (
        <p className="muted">Checking…</p>
      ) : (
        <>
          <div className="kv">
            <span className="key">Result</span>
            <span className="val">
              {report.all_ok ? (
                <Pill tone="good">All Checks Passed</Pill>
              ) : (
                <Pill tone="bad">Drift Or Missing Files</Pill>
              )}
            </span>
            <span className="about">
              {runnerName === null
                ? 'No layer in effect yet.'
                : `Layer in effect: ${runnerName}`}
              {report.root !== null ? ` — ${report.root}` : ''}
            </span>
          </div>
          {report.rows.map(row => (
            <div className="kv" key={row.check}>
              <span className="key">{row.check}</span>
              <span className="val">
                <Pill tone={row.ok ? 'good' : 'bad'}>{row.ok ? 'Passed' : 'Failed'}</Pill>{' '}
                <span className="meta-fine">Expects: {row.expected}</span>
              </span>
              <span className="about">{row.detail}</span>
            </div>
          ))}
        </>
      )}
    </div>
  );
}

/** The error-log export card. */
export function ErrorLogCard(props: { busy: boolean; onExport: () => void }): ReactElement {
  return (
    <div className="card" data-focus-card={FOCUS_CARDS.errorlog}>
      <div className="row">
        <h3 style={{ margin: 0 }}>Error log</h3>
        <span className="spacer" />
        <button type="button" className="btn small ghost" disabled={props.busy} onClick={props.onExport}>
          Export…
        </button>
      </div>
      <p className="desc" style={{ marginTop: 6 }}>
        Every error and warning ViceBench hits is logged to a file next to the tool
        (<span className="mono">vicebench-error-log.txt</span>), so nothing vanishes with its
        toast. Export a copy to share when something goes wrong — the log survives restarts, so
        a crash before a relaunch is still in there.
      </p>
    </div>
  );
}

/**
 * The getting-started re-open card: the banner's ✕ hides it for good, so this
 * is the way back — a small card offering to bring the checklist back. Only
 * rendered while the banner is dismissed, so it never competes with the banner
 * itself.
 */
export function GettingStartedCard(props: { busy: boolean; onReopen: () => void }): ReactElement {
  return (
    <div className="card">
      <div className="row">
        <h3 style={{ margin: 0 }}>Getting started</h3>
        <span className="spacer" />
        <button type="button" className="btn small ghost" disabled={props.busy} onClick={props.onReopen}>
          Show the checklist
        </button>
      </div>
      <p className="desc" style={{ marginTop: 6 }}>
        You dismissed the getting-started banner. Bring it back to retrace the setup steps —
        find the game folder, point VIceBench at it, install the plugins, record a scene, run
        the first benchmark.
      </p>
    </div>
  );
}