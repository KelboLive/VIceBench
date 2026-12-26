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
import { type ReactElement } from 'react';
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
import { Disclosure } from '../../components/Disclosure';
import { isIntegrated } from '../../lib/runners';
import { RUNNER_NAMES } from './meta';
import { CpuIcon, FileTextIcon, FlagIcon, FolderIcon, RocketIcon, ShieldCheckIcon } from './icons';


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
        <h3 className="m-0 with-icon">
          <CpuIcon />
          Your hardware
        </h3>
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
          <div className="value long">{hw.cpu_name}</div>
        </div>
        <div className="tile">
          <div className="label">GPU</div>
          <div className="value long">
            {hw.gpu_name} · {Math.round(mbToGb(hw.gpu_vram_total_mb))} GB
          </div>
        </div>
        <div className="tile">
          <div className="label">RAM</div>
          <div className="value long">{Math.round(mbToGb(hw.ram_total_mb))} GB</div>
        </div>
      </div>
      {props.driverLabel !== '' && (
        <p className="meta-fine" style={{ marginTop: 10, marginBottom: 0 }}>
          Graphics driver: <span className="mono">{props.driverLabel}</span>
        </p>
      )}
    </div>
  );
}

/** The runner pick card — the one field applied immediately (not part of the draft). */
export function RunnerCard(props: {
  pick: Runner | null;
  options: DDOption[];
  autoName: string | null;
  busy: boolean;
  onPick: (runner: Runner | null) => void;
  /** Take over settings a layer adds, without a review. */
  addNewSettings: boolean;
  onAddNewSettings: (on: boolean) => void;
}): ReactElement {
  return (
    <div className="card" data-focus-card={FOCUS_CARDS.runner}>
      <h3 className="with-icon">
        <RocketIcon />
        Layer
      </h3>
      <p className="desc mb-10">
        Which compatibility layer to benchmark. Auto-detect goes with the one the game last ran
        under: VODKA Continued, larp-more-better, LARPCity or Darner. Pick an additional layer yourself.
      </p>
      <div className="kv as-row">
        <span className="key">Layer</span>
        <span className="val">
          <Dropdown
            value={props.pick ?? ''}
            options={props.options}
            disabled={props.busy}
            ariaLabel="Layer"
            onChange={v => props.onPick(v === '' ? null : (v as Runner))}
          />
        </span>
        <span className="about">
          {props.autoName !== null ? (
            `Detected: ${props.autoName}`
          ) : (
            <>
              Still looking. Start the game and it’s found right away, or choose its folder in{' '}
              <SettingsLink card={FOCUS_CARDS.paths}>Paths</SettingsLink>.
            </>
          )}
        </span>
      </div>
      <div className="kv as-row">
        <span className="key">Add new game settings by itself</span>
        <span className="val">
          <input
            type="checkbox"
            aria-label="Add new game settings by itself"
            checked={props.addNewSettings}
            onChange={e => props.onAddNewSettings(e.target.checked)}
          />
        </span>
        <span className="about">
          When a layer’s update only adds settings, they show up under Game settings without asking. A
          setting that was changed, renamed or removed always waits for your review.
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
  /** Lives in the tab: a link from elsewhere to a row in here has to open it. */
  advancedOpen: boolean;
  setAdvancedOpen: (open: boolean) => void;
}): ReactElement {
  const { draft, options, patch, pickFolderInto, pickFileInto } = props;
  const { advancedOpen, setAdvancedOpen } = props;
  const runtimeLayers = options.filter(
    // An additional layer's folder, once it's picked or known.
    layer => !isIntegrated(layer.id) && (draft.runner === layer.id || draft.layer_roots[layer.id]),
  );
  return (
    <div className="card" data-focus-card={FOCUS_CARDS.paths}>
      <h3 className="with-icon">
        <FolderIcon />
        Paths
      </h3>
      <p className="desc mb-10">
        Where VIceBench finds the game. The rest sets itself, and lives under
        Advanced paths.
      </p>
      <PathRow
        label="VODKA Continued folder"
        about="Where vodka-continued.exe lives. A folder that still has the last VODKA works too. Used to auto-find settings.ini."
        value={draft.layer_roots.vodka ?? ''}
        placeholder="not set"
        rowId={FOCUS_ROWS.vodka}
        onInput={v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'vodka', v) })}
        onBrowse={() => pickFolderInto(v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'vodka', v) }))}
      />
      <PathRow
        label="larp-more-better folder"
        about="The folder whose bin\larp.exe and bin\settings-template.ini mark it. Used to auto-find settings.ini and tag runs with its commit."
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
        about="The Larp folder whose bin\larp.exe is the runtime. Used to auto-find settings.ini and tag runs with its commit."
        value={draft.layer_roots.larpcity ?? ''}
        placeholder="not set"
        rowId={FOCUS_ROWS.larpCity}
        onInput={v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'larpcity', v) })}
        onBrowse={() => pickFolderInto(v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'larpcity', v) }))}
      />
      <PathRow
        label="Darner folder"
        about="Where darner.exe lives: the game’s own folder works best. If you start Darner in a special way, do it once with VIceBench open, and it starts it the same way for a run."
        value={draft.layer_roots.darner ?? ''}
        placeholder="not set"
        rowId={layerRow('darner')}
        onInput={v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'darner', v) })}
        onBrowse={() => pickFolderInto(v => patch({ layer_roots: withLayerRoot(draft.layer_roots, 'darner', v) }))}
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
      <Disclosure
        title="Advanced paths"
        collapsed={!advancedOpen}
        onToggle={() => setAdvancedOpen(!advancedOpen)}
        variant="nested"
        className="mt-12"
      >
        <PathRow
          label="ViceBenchNatives plugin dir"
          about="Where ViceBenchNatives.asi loads from. Installing the plugins sets it, and it follows the layer."
          value={draft.vicehook_plugin_dir ?? ''}
          placeholder="not set"
          rowId={FOCUS_ROWS.natives}
          onInput={v => patch({ vicehook_plugin_dir: v === '' ? null : v })}
          onBrowse={() => pickFolderInto(v => patch({ vicehook_plugin_dir: v }))}
        />
        <PathRow
          label="Kerosene addon dir"
          about="Where ViceBenchControl.asi writes to. Installing the plugins sets it, and it follows the layer."
          value={draft.kerosene_addon_dir ?? ''}
          placeholder="not set"
          rowId={FOCUS_ROWS.kerosene}
          onInput={v => patch({ kerosene_addon_dir: v === '' ? null : v })}
          onBrowse={() => pickFolderInto(v => patch({ kerosene_addon_dir: v }))}
        />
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
          about="How PresentMon is launched; {exe} and {pid} are filled in automatically. It has to write its CSV to stdout."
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
      </Disclosure>
    </div>
  );
}

/** The contract-drift diagnostic card: probes the install folder against the pinned contracts. */
export function ContractCard(props: {
  report: ContractCheckReport | null;
  /** The check fetch failed — render an error state instead of a permanent
   * "Checking…". The Re-check button (always present) is the retry. */
  failed: boolean;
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
        <h3 className="m-0 with-icon">
          <ShieldCheckIcon />
          Layer check
        </h3>
        <span className="spacer" />
        <button type="button" className="btn small ghost" disabled={props.busy} onClick={props.onRecheck}>
          Check again
        </button>
      </div>
      <p className="desc" style={{ marginTop: 6 }}>
        Whether your layer's files are where VIceBench expects them. If something failed, the
        layer moved or renamed a file, or its folder isn't complete.
      </p>
      {report === null ? (
        props.failed ? (
          <p className="muted">
            Couldn't check. Try again.
          </p>
        ) : (
          <p className="muted">Checking…</p>
        )
      ) : (
        <>
          <div className="kv as-row">
            <span className="key">Result</span>
            <span className="val">
              {report.all_ok ? (
                <Pill tone="good">Everything's in place</Pill>
              ) : (
                <Pill tone="bad">Something's missing</Pill>
              )}
            </span>
            <span className="about">
              {runnerName === null
                ? 'No layer in effect yet.'
                : `Layer in effect: ${runnerName}`}
              {report.root !== null ? ` — ${report.root}` : ''}
            </span>
          </div>
          {/* Each one only when there's something to see. */}
          {!report.all_ok && report.rows.map(row => (
            <div className="kv as-row" key={row.check}>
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
        <h3 className="m-0 with-icon">
          <FileTextIcon />
          Error log
        </h3>
        <span className="spacer" />
        <button type="button" className="btn small ghost" disabled={props.busy} onClick={props.onExport}>
          Export…
        </button>
      </div>
      <p className="desc" style={{ marginTop: 6 }}>
        Everything that went wrong, also before the last restart. Export a copy when you ask for
        help.
      </p>
    </div>
  );
}

/**
 * Third-party data credits — a real CC BY 4.0 license condition, not optional
 * polish: the bundled location catalog (`location_catalog.rs`) is imported
 * from GTADB / Map GTA via `navanem/gta6-leonida-atlas`, which requires
 * crediting "gtadb.org and contributors". This is the first attribution
 * surface anywhere in the app (there wasn't one before — Kerosene's own
 * bundled vehicle/weapon lists have no license condition requiring one), so
 * it's deliberately plain: a static card, not a full About screen, since
 * nothing else needs one yet.
 */
export function ThirdPartyCreditsCard(): ReactElement {
  return (
    <div className="card">
      <h3 className="m-0 with-icon">
        <FileTextIcon />
        Third-party data credits
      </h3>
      <p className="desc" style={{ marginTop: 6 }}>
        The bundled location catalog (the "Browse locations…" picker in Scenes) is imported from{' '}
        <span className="mono">GTADB / Map GTA</span>, via the community{' '}
        <span className="mono">navanem/gta6-leonida-atlas</span> project — CC BY 4.0, credited to{' '}
        <span className="mono">gtadb.org and contributors</span>. Every imported location starts at
        VIceBench&rsquo;s own <strong>Approximate</strong> status regardless of the source&rsquo;s own
        labels; a location only becomes <strong>Confirmed</strong> once a real checkpointed run lands
        there and is manually confirmed (see the picker&rsquo;s own status badges). See{' '}
        <span className="mono">THIRD_PARTY_LICENSES.md</span> in the repo for the full attribution text
        and pinned source revision.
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
/** The setup flow's steps, in order — shown as a numbered list (the banner's
 * own checklist retraces the same steps). Pure display data; reopening
 * the banner doesn't re-run or validate any of them here. */
const GETTING_STARTED_STEPS = [
  'Find your layer folder',
  'Install the companion plugins',
  'Record a scene',
  'Run the first benchmark',
];

export function GettingStartedCard(props: { busy: boolean; onReopen: () => void }): ReactElement {
  return (
    <div className="card">
      <div className="row">
        <h3 className="m-0 with-icon">
          <FlagIcon />
          Getting started
        </h3>
        <span className="spacer" />
        <button type="button" className="btn small ghost" disabled={props.busy} onClick={props.onReopen}>
          Show the checklist
        </button>
      </div>
      <p className="desc" style={{ marginTop: 6 }}>
        You dismissed the getting-started banner. Bring it back to retrace the setup steps below.
      </p>
      <ol className="as-steps">
        {GETTING_STARTED_STEPS.map((step, i) => (
          <li className="as-step" key={step}>
            <span className="as-step-num">{i + 1}</span>
            <span className="as-step-body">{step}</span>
          </li>
        ))}
      </ol>
    </div>
  );
}