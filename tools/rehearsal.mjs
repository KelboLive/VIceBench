// rehearsal.mjs — run the shipped ViceBench app against the stub layer
// (tools/stub-layer/), with no game installed, and prove the real UI reaches
// "Monitor Attached — Window Found". The Rust integration test
// (src-tauri/tests/rehearsal.rs) drives the full pipeline headlessly; this
// script covers the other half — the SHIPPED binary booting end-to-end:
// config load from a fake world, the telemetry thread attaching to the stub
// process, and the frontend rendering the attach signal through UIA.
//
// Usage:
//   node tools/rehearsal.mjs [path-to-exe]
//   node tools/rehearsal.mjs              # default: src-tauri/target/debug/vicebench.exe
//
// What it does, in order:
//   1. the app executable exists (exit 2 otherwise)
//   2. the stub layer is built if it isn't yet (a missing stub is a loud
//      failure, never a silently skipped rehearsal)
//   3. a fake world is stood up in a temp dir: a fake VODKA root (root
//      marker + launcher-config.json + settings.ini under 7952987A), plugin
//      and addon folders, scenes and output folders
//   4. the app exe is COPIED into the temp dir with a rehearsal
//      vicebench-config.json beside it — the build dir is never touched, so
//      no stale config can leak into a later smoke run
//   5. the stub is launched under the target process name, then the app
//   6. the app must open its window ("VIceBench") and stay alive
//   7. via Windows UI Automation, the tree must contain "Monitor Attached"
//      — that text only renders once the bootstrap IPC round-trip succeeded
//      AND the telemetry thread attached to the stub process, so it proves
//      the whole chain: config → process watch → window caption source → UI
//   8. everything is killed and the temp dir removed, pass or fail
//
// Exit codes:
//   0  rehearsal passed (boot + window + attach signal, cleaned up)
//   1  a check failed (stub build, launch, crash, no window, no attach)
//   2  bad usage (executable path missing or not a file)

import { spawn, execFile } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');
const DEFAULT_EXE = path.join(repoRoot, 'src-tauri', 'target', 'debug', 'vicebench.exe');
const STUB_MANIFEST = path.join(repoRoot, 'tools', 'stub-layer');
const STUB_EXE = path.join(STUB_MANIFEST, 'target', 'debug', 'stub-layer.exe');

const SETTLE_MS = 20_000; // how long the app gets to start and open its window
const ATTACH_POLL_MS = 30_000; // how long the attach signal gets to appear
const STUB_BUILD_TIMEOUT_MS = 300_000; // first stub build compiles serde etc.
const STUB_DURATION_S = 300; // stub self-termination backstop; we kill it first
const TARGET_EXE = 'game_scarlett_master.exe'; // the pinned VODKA target name
const EXPECTED_TITLE = 'VIceBench'; // must match the window title in tauri.conf.json
const ATTACH_TEXT = 'Monitor Attached'; // ASCII prefix of "Monitor Attached — Window Found"
const KILL_GRACE_MS = 3_000;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// Run a command, resolving with its result; on a non-zero exit reject but still
// carry whatever it printed (execFile attaches stdout/stderr to the error).
const run = (cmd, args, timeout) =>
  execFileAsync(cmd, args, { windowsHide: true, timeout }).catch((err) => {
    throw Object.assign(new Error(`${cmd} failed: ${err.message}`), {
      stdout: err.stdout,
      stderr: err.stderr,
    });
  });

// PowerShell one-liner helper: run a script, return trimmed stdout. An optional
// timeout (ms) bounds how long the script may run, so a hung probe fails
// instead of blocking forever.
const ps = (script, timeout) =>
  run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], timeout).then(
    (r) => String(r.stdout).trim()
  );

// Build the stub layer if it isn't built yet. Building here (rather than
// requiring a pre-built stub) keeps the rehearsal self-contained. The stub
// crate is standalone (not in the src-tauri workspace), so the build is
// scoped to its own manifest.
async function buildStub() {
  if (fs.existsSync(STUB_EXE)) return;
  console.log('rehearsal: building the stub layer ...');
  try {
    await run(
      'cargo',
      ['build', '--manifest-path', path.join(STUB_MANIFEST, 'Cargo.toml')],
      STUB_BUILD_TIMEOUT_MS
    );
  } catch (err) {
    throw Object.assign(new Error(`building the stub layer failed: ${err.message}`), {
      stdout: err.stdout,
      stderr: err.stderr,
    });
  }
  if (!fs.existsSync(STUB_EXE)) {
    throw new Error(`the stub layer exe is missing after build: ${STUB_EXE}`);
  }
}

// Stand up the fake world in `dir`: a fake VODKA install (root marker, the
// launcher config that owns dataDir, settings.ini under the title-id
// subfolder), plugin/addon folders, and scenes/output folders. Every file
// exists only to satisfy a contract — none of it is a real game.
function setupWorld(dir) {
  const vodkaRoot = path.join(dir, 'fake-vodka');
  const pluginDir = path.join(dir, 'vicehook-plugin');
  const addonDir = path.join(dir, 'kerosene-addon');
  const scenesDir = path.join(dir, 'scenes');
  const outputDir = path.join(dir, 'benchmark-runs');
  for (const d of [vodkaRoot, pluginDir, addonDir, scenesDir, outputDir]) {
    fs.mkdirSync(d, { recursive: true });
  }
  // Root marker: either executable identifies the folder.
  fs.writeFileSync(path.join(vodkaRoot, 'vodka.exe'), '');
  // The launcher config the settings path is derived from; `dataDir` is
  // absolute so the fake tree is self-contained. The launch options are
  // recognizable so a run's launch summary would carry them.
  fs.writeFileSync(
    path.join(vodkaRoot, 'launcher-config.json'),
    JSON.stringify(
      {
        paths: { dataDir: path.join(vodkaRoot, 'data'), gameDir: vodkaRoot },
        launch: { console: 'series-s', resolution: '1920x1080' },
      },
      null,
      2
    )
  );
  // The settings file under the title-id subfolder. Its content is
  // deliberately unrecognizable: the app skips unknown keys, so this proves
  // path resolution, not the registry.
  const settingsDir = path.join(vodkaRoot, 'data', '7952987A');
  fs.mkdirSync(settingsDir, { recursive: true });
  fs.writeFileSync(path.join(settingsDir, 'settings.ini'), '[Rehearsal]\nNotARealSetting = 1\n');
  return { vodkaRoot, pluginDir, addonDir, scenesDir, outputDir };
}

// Poll the app for the whole settle window inside ONE PowerShell process, so
// we pay PowerShell's startup cost once instead of per poll. Tracks whether a
// visible window was ever seen and whether the process is alive at the end.
// Returns { result: 'WINDOW' | 'DEAD' | 'NOWINDOW', title }.
async function probe(pid) {
  const script = `
    $ErrorActionPreference = 'SilentlyContinue'
    $targetPid = ${pid}
    $deadline = (Get-Date).AddMilliseconds(${SETTLE_MS})
    $seenWindow = $false
    $title = ''
    $alive = $true
    while ((Get-Date) -lt $deadline) {
      $p = Get-Process -Id $targetPid
      if ($null -eq $p) { $alive = $false; break }
      if ($p.MainWindowHandle -ne 0) { $seenWindow = $true; $title = [string]$p.MainWindowTitle }
      Start-Sleep -Milliseconds 400
    }
    if ($alive -and ($null -eq (Get-Process -Id $targetPid -ErrorAction SilentlyContinue))) { $alive = $false }
    if (-not $alive) { Write-Output 'RESULT=DEAD' }
    elseif ($seenWindow) { Write-Output 'RESULT=WINDOW'; Write-Output "TITLE=$title" }
    else { Write-Output 'RESULT=NOWINDOW' }
  `;
  const out = await ps(script);
  const result = (out.match(/RESULT=(\w+)/) || [, 'UNKNOWN'])[1];
  const title = (out.match(/TITLE=(.*)/) || [, ''])[1].trim();
  return { result, title };
}

// Check the rendered UI via Windows UI Automation for the attach signal. The
// text "Monitor Attached — Window Found" only renders once the bootstrap IPC
// round-trip succeeded AND the telemetry thread attached to the stub process,
// so finding it proves the whole chain. Polls until the signal appears or the
// window runs out. Returns { result, sawNotAttached, error }.
async function attachCheck(pid) {
  const script = `
    $ErrorActionPreference = 'Stop'
    try {
      Add-Type -AssemblyName UIAutomationClient
      Add-Type -AssemblyName UIAutomationTypes
      $targetPid = ${pid}
      $deadline = (Get-Date).AddMilliseconds(${ATTACH_POLL_MS})
      $state = 'TIMEOUT'
      $sawNotAttached = $false
      while ((Get-Date) -lt $deadline) {
        $p = Get-Process -Id $targetPid -ErrorAction SilentlyContinue
        if ($null -eq $p) { Write-Output 'RESULT=DEAD'; exit }
        $hwnd = $p.MainWindowHandle
        if ($hwnd -ne 0) {
          $root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
          if ($null -ne $root) {
            $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
            foreach ($el in $all) {
              $name = [string]$el.Current.Name
              if ($name -like '*${ATTACH_TEXT}*') { Write-Output 'RESULT=ATTACHED'; exit }
              if ($name -like '*Window Not Found*') { $sawNotAttached = $true }
            }
          }
        }
        Start-Sleep -Milliseconds 700
      }
      Write-Output "RESULT=$state"
      Write-Output "SAW_NOT_ATTACHED=$sawNotAttached"
    } catch {
      Write-Output 'RESULT=UIA_ERROR'
      Write-Output "ERROR=$($_.Exception.Message)"
    }
  `;
  const out = await ps(script);
  const result = (out.match(/RESULT=(\w+)/) || [, 'UNKNOWN'])[1];
  const sawNotAttached = /SAW_NOT_ATTACHED=True/.test(out);
  const error = (out.match(/ERROR=(.*)/) || [, ''])[1].trim();
  return { result, sawNotAttached, error };
}

// Kill a process and its whole process tree (taskkill /T also reaps any helper
// processes it spawned), then confirm the pid is actually gone.
async function killAndConfirm(pid) {
  try {
    await run('taskkill', ['/F', '/T', '/PID', String(pid)]);
  } catch {
    // Already gone or not found — nothing to kill.
  }
  const deadline = Date.now() + KILL_GRACE_MS;
  while (Date.now() < deadline) {
    const state = await ps(
      `if (Get-Process -Id ${pid} -ErrorAction SilentlyContinue) { 'ALIVE' } else { 'GONE' }`
    );
    if (state === 'GONE') return true;
    await sleep(250);
  }
  return false;
}

async function main() {
  const exeArg = process.argv[2];
  const exe = exeArg ? path.resolve(exeArg) : DEFAULT_EXE;

  if (!fs.existsSync(exe) || !fs.statSync(exe).isFile()) {
    console.error(`rehearsal: executable not found: ${exe}`);
    console.error('rehearsal: build it first, or pass a path: node tools/rehearsal.mjs <exe>');
    process.exit(2);
  }

  const tmp = path.join(os.tmpdir(), `vicebench-rehearsal-${process.pid}`);
  fs.mkdirSync(tmp, { recursive: true });

  let stubPid = null;
  let appPid = null;
  let failed = false;

  try {
    // -- The fake world and the stub ----------------------------------------
    await buildStub();
    const world = setupWorld(tmp);
    // The app matches the process by exe NAME, so the stub must run under the
    // configured target name — a copy, leaving the built artifact intact.
    const stubPath = path.join(tmp, TARGET_EXE);
    fs.copyFileSync(STUB_EXE, stubPath);

    // -- The app, in its own copy with a rehearsal config beside it ----------
    // The config lives next to the exe (portable, like the layers themselves),
    // so the app copy gets its own; the build dir is never touched.
    const appDir = path.join(tmp, 'app');
    fs.mkdirSync(appDir, { recursive: true });
    const appPath = path.join(appDir, 'vicebench.exe');
    fs.copyFileSync(exe, appPath);
    fs.writeFileSync(
      path.join(appDir, 'vicebench-config.json'),
      JSON.stringify(
        {
          runner: 'vodka',
          vodka_root: world.vodkaRoot,
          vicehook_plugin_dir: world.pluginDir,
          kerosene_addon_dir: world.addonDir,
          target_exe: TARGET_EXE,
          recording_hotkey: null, // no global hotkey in a rehearsal
          onboarding_dismissed: true,
          output_dir: world.outputDir,
          scenes_dir: world.scenesDir,
        },
        null,
        2
      )
    );

    // -- Launch: stub first, so the app's first poll already sees it ---------
    console.log(`rehearsal: launching the stub layer as ${TARGET_EXE} ...`);
    const stub = spawn(stubPath, [
      '--plugin-dir', world.pluginDir,
      '--addon-dir', world.addonDir,
      '--fps', '60',
      '--duration', String(STUB_DURATION_S),
    ], { stdio: ['ignore', 'ignore', 'ignore'] });
    stubPid = stub.pid;
    // An 'error' event without a listener would crash this script before the
    // cleanup below ever runs — record it and let the checks report it.
    let stubError = null;
    stub.once('error', (e) => {
      stubError = e;
    });
    await sleep(500);
    if (stubError || stubPid === undefined || stub.exitCode !== null) {
      console.error(
        `rehearsal: FAIL — the stub layer exited immediately on launch${stubError ? `: ${stubError.message}` : ''}.`
      );
      failed = true;
      return;
    }
    console.log(`rehearsal: stub pid ${stubPid}, launching ${appPath} ...`);

    const app = spawn(appPath, [], { stdio: ['ignore', 'pipe', 'pipe'] });
    appPid = app.pid;
    const appErr = [];
    app.stderr.on('data', (d) => appErr.push(d));
    let spawnError = null;
    app.once('error', (e) => {
      spawnError = e;
    });
    await sleep(400);
    if (spawnError || appPid === undefined) {
      console.error(
        `rehearsal: FAIL — failed to launch the app: ${spawnError ? spawnError.message : 'no pid assigned'}`
      );
      failed = true;
      return;
    }

    // -- The app must boot, open its window, and stay alive ------------------
    console.log(`rehearsal: pid ${appPid}, waiting up to ${SETTLE_MS / 1000}s for a window ...`);
    const { result, title } = await probe(appPid);
    if (result === 'WINDOW') {
      if (title !== EXPECTED_TITLE) {
        console.error(
          `rehearsal: FAIL — window title is "${title || '(untitled)'}", expected "${EXPECTED_TITLE}".`
        );
        failed = true;
      } else {
        console.log(`rehearsal: OK — alive and window "${title}" present.`);
        // -- The attach signal: the whole chain, through the real UI ----------
        const attach = await attachCheck(appPid);
        if (attach.result === 'ATTACHED') {
          console.log(
            'rehearsal: OK — "Monitor Attached — Window Found" rendered: config → process watch → caption source → UI all agree.'
          );
        } else if (attach.result === 'DEAD') {
          console.error('rehearsal: FAIL — the app exited during the attach check (crash after startup?).');
          if (appErr.length) console.error(Buffer.concat(appErr).toString().trim());
          failed = true;
        } else if (attach.result === 'UIA_ERROR') {
          console.error(`rehearsal: FAIL — UI Automation probe errored: ${attach.error}`);
          failed = true;
        } else if (attach.sawNotAttached) {
          console.error(
            'rehearsal: FAIL — the UI rendered but never attached: "Window Not Found" stayed on screen (the stub process was never matched).'
          );
          failed = true;
        } else {
          console.error(
            `rehearsal: FAIL — the attach signal never appeared within ${ATTACH_POLL_MS / 1000}s.`
          );
          failed = true;
        }
      }
    } else if (result === 'DEAD') {
      console.error('rehearsal: FAIL — the app exited before the settle window (crash on startup?).');
      if (appErr.length) console.error(Buffer.concat(appErr).toString().trim());
      failed = true;
    } else {
      console.error('rehearsal: FAIL — the app stayed alive but never opened a visible window.');
      failed = true;
    }
  } catch (err) {
    console.error(`rehearsal: FAIL — ${err.message}`);
    if (err.stdout) console.error(String(err.stdout).trim());
    if (err.stderr) console.error(String(err.stderr).trim());
    failed = true;
  } finally {
    // -- Cleanup: kill both processes, confirm gone, remove the temp dir -----
    console.log('rehearsal: cleaning up ...');
    if (appPid !== null && !(await killAndConfirm(appPid))) {
      console.error(`rehearsal: FAIL — app pid ${appPid} did not die within ${KILL_GRACE_MS / 1000}s.`);
      failed = true;
    }
    if (stubPid !== null && !(await killAndConfirm(stubPid))) {
      console.error(`rehearsal: FAIL — stub pid ${stubPid} did not die within ${KILL_GRACE_MS / 1000}s.`);
      failed = true;
    }
    // If a kill failed above, a file may still be locked; a failed removal is
    // reported but never allowed to crash the script out of its own cleanup.
    try {
      fs.rmSync(tmp, { recursive: true, force: true });
    } catch (err) {
      console.error(`rehearsal: WARN — could not remove the temp dir ${tmp}: ${err.message}`);
    }
  }

  if (!failed) console.log('rehearsal: PASSED.');
  process.exit(failed ? 1 : 0);
}

main();