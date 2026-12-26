// smoke-app.mjs — launch the built ViceBench app, confirm it stays alive,
// opens its window with the right title, actually renders its UI (frontend
// bundle loaded, React mounted, bootstrap IPC round-trip succeeded), then
// kill it. Optionally verify the NSIS installer end-to-end (silent install,
// binary present, silent uninstall, binary gone). Plain Node, no dependencies.
//
// Usage:
//   node tools/smoke-app.mjs [path-to-exe] [path-to-nsis-setup]
//   node tools/smoke-app.mjs              # default: src-tauri/target/debug/vicebench.exe
//
// What it checks, in order:
//   1. the executable exists and is a file
//   2. the process stays alive for the whole settle window (~10s) — a crash on
//      startup, or shortly after, is caught rather than just an instant exit
//   3. the process owns a visible top-level window whose title is "VIceBench"
//      (the window config from tauri.conf.json actually applied)
//   4. the UI really rendered, via Windows UI Automation:
//      - a healthy number of UIA elements (a white-screen/broken bundle has
//        almost none — the shell alone is ~20, a healthy UI is ~100)
//      - the "Dashboard" tab exists (UIA exposes role="tab" as TabItem; Button
//        is accepted too, so the check doesn't depend on which) — top bar rendered
//      - NO "Could not load VIceBench state" banner — that banner only appears
//        when the mount-time get_state IPC round-trip fails, so its absence
//        proves the frontend talked to the backend successfully
//   5. opening a .vicescene file the way a double-click does (through the file
//      type VIceBench registered when it started) shows that scene in the
//      window that's already open, and leaves no second VIceBench running
//   6. (only when an installer path is given) the NSIS installer runs silently
//      into a temp dir, places vicebench.exe, its uninstaller removes the
//      binary again, and the temp dir is cleaned up
//   7. from Program Files, where the .msi installs, it keeps its files in the
//      user's own folder and brings along what an older version left beside it
//   8. started for it as administrator, it lets an account record frame times
//   9. the process and anything it spawned are killed and confirmed gone
//
// The probes shell out to PowerShell (Get-Process, UIAutomationClient), which
// is present on every Windows this repo targets — no npm packages, no Chrome.
// Command-level IPC correctness (every command's own logic) is covered by the
// Rust test suite; this script proves the SHIPPED binary boots end-to-end.
//
// Exit codes:
//   0  smoke passed (alive + window + UI + IPC, then killed cleanly)
//   1  a check failed (crashed, no window, wrong title, UI not rendered,
//      bootstrap IPC banner, installer problem, or wouldn't die)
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

const SETTLE_MS = 10_000; // how long the app gets to start and open its window
const UIA_POLL_MS = 8_000; // how long the UI check waits for the UIA tree to fill in
const MIN_UI_ELEMENTS = 20; // white screen has ~3-6; the bare shell ~20; healthy ~100
const EXPECTED_TITLE = 'VIceBench'; // must match the window title in tauri.conf.json
const INSTALL_TIMEOUT_MS = 120_000; // silent install/uninstall worst case
const KILL_GRACE_MS = 3_000; // how long we wait for the kill to take effect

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
// timeout (ms) bounds how long the script may run, so a hung installer or probe
// fails instead of blocking CI forever.
const ps = (script, timeout) =>
  run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], timeout).then(
    (r) => String(r.stdout).trim()
  );

// Poll the app for the whole settle window inside ONE PowerShell process, so we
// pay PowerShell's startup cost once instead of per poll. Tracks whether a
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

// Check the rendered UI via Windows UI Automation. The webview exposes its
// content through UIA once a client is listening, so this proves the frontend
// bundle loaded and React mounted — and that the bootstrap get_state call
// succeeded (its failure banner would be visible in the tree). Polls until the
// tree is healthy or the window runs out. Returns { result, count, dash, banner }.
async function uiCheck(pid) {
  const script = `
    $ErrorActionPreference = 'Stop'
    try {
      Add-Type -AssemblyName UIAutomationClient
      Add-Type -AssemblyName UIAutomationTypes
      $targetPid = ${pid}
      $deadline = (Get-Date).AddMilliseconds(${UIA_POLL_MS})
      $count = -1
      $dash = $false
      $banner = $false
      $state = 'TIMEOUT'
      while ((Get-Date) -lt $deadline) {
        $p = Get-Process -Id $targetPid -ErrorAction SilentlyContinue
        if ($null -eq $p) { Write-Output 'RESULT=DEAD'; exit }
        $hwnd = $p.MainWindowHandle
        if ($hwnd -ne 0) {
          $root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
          if ($null -ne $root) {
            $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
            $count = $all.Count
            $dash = $false
            $banner = $false
            foreach ($el in $all) {
              $name = [string]$el.Current.Name
              $ct = $el.Current.ControlType.ProgrammaticName
              # Tab buttons carry role="tab", so UIA exposes them as TabItem
              # (Button as a fallback — the check must not depend on which).
              if ($name -eq 'Dashboard' -and ($ct -eq 'ControlType.TabItem' -or $ct -eq 'ControlType.Button')) { $dash = $true }
              if ($name.StartsWith('Could not load VIceBench state')) { $banner = $true }
            }
            if ($count -ge ${MIN_UI_ELEMENTS}) { $state = 'OK'; break }
          }
        }
        Start-Sleep -Milliseconds 700
      }
      Write-Output "RESULT=$state"
      Write-Output "COUNT=$count"
      Write-Output "DASH=$dash"
      Write-Output "BANNER=$banner"
    } catch {
      Write-Output 'RESULT=UIA_ERROR'
      Write-Output "ERROR=$($_.Exception.Message)"
    }
  `;
  const out = await ps(script);
  const result = (out.match(/RESULT=(\w+)/) || [, 'UNKNOWN'])[1];
  const count = Number((out.match(/COUNT=(-?\d+)/) || [, '-1'])[1]);
  const dash = /DASH=True/.test(out);
  const banner = /BANNER=True/.test(out);
  const error = (out.match(/ERROR=(.*)/) || [, ''])[1].trim();
  return { result, count, dash, banner, error };
}

// Open a scene file as Explorer would, with the app already running. Returns
// { ok, detail }.
async function openSceneCheck(exe) {
  const name = 'Smoke test drive';
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'vicebench scene '));
  const file = path.join(dir, `${name}.vicescene`);
  const stop = (x, y, t_ms) => ({ t_ms, x, y, z: 5, heading: 0 });
  fs.writeFileSync(
    file,
    JSON.stringify({ name, duration_ms: 60000, waypoints: [stop(-661, 348, 0), stop(1607, 352, 60000)] })
  );
  const script = `
    $ErrorActionPreference = 'Stop'
    try {
      Add-Type -AssemblyName UIAutomationClient
      Add-Type -AssemblyName UIAutomationTypes
      Start-Process -FilePath '${file.replace(/'/g, "''")}'
      $deadline = (Get-Date).AddMilliseconds(20000)
      $seen = $false
      $names = @()
      while (-not $seen -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 700
        foreach ($p in Get-Process -Name '${path.basename(exe, '.exe')}' -ErrorAction SilentlyContinue) {
          if ($p.MainWindowHandle -eq 0) { continue }
          $root = [System.Windows.Automation.AutomationElement]::FromHandle($p.MainWindowHandle)
          $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
          $names = @($all | ForEach-Object { [string]$_.Current.Name } | Where-Object { $_ })
          if ($names -contains '${name}' -and $names -contains 'Add scene') { $seen = $true }
        }
      }
      Start-Sleep -Milliseconds 1500
      $running = @(Get-Process -Name '${path.basename(exe, '.exe')}' -ErrorAction SilentlyContinue).Count
      Write-Output "SEEN=$seen"
      Write-Output "RUNNING=$running"
      if (-not $seen) { Write-Output ('NAMES=' + (($names | Select-Object -First 60) -join ' / ')) }
    } catch {
      Write-Output "ERROR=$($_.Exception.Message)"
    }
  `;
  try {
    const out = await ps(script, 60_000);
    const running = Number((out.match(/RUNNING=(\d+)/) || [, '-1'])[1]);
    if (/SEEN=True/.test(out) && running === 1) return { ok: true, detail: 'a double-clicked scene file is shown in the open window' };
    return { ok: false, detail: `a double-clicked scene file wasn't shown in the open window: ${out}` };
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

// Verify the NSIS installer end-to-end: silent install into a temp dir, the
// binary must appear, the uninstaller must remove it again. NSIS wants /D as
// the last, unquoted argument, so the dir is passed via its 8.3 short path.
// Returns { ok, detail }.
async function installerCheck(installer) {
  const st = fs.statSync(installer);
  if (!st.isFile() || st.size === 0) {
    return { ok: false, detail: `installer is not a non-empty file: ${installer}` };
  }
  const dir = path.join(os.tmpdir(), `vicebench-smoke-${process.pid}`);
  const script = `
    $ErrorActionPreference = 'Stop'
    $installer = '${installer.replace(/'/g, "''")}'
    $dir = '${dir.replace(/'/g, "''")}'
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    $fso = New-Object -ComObject Scripting.FileSystemObject
    $short = $fso.GetFolder($dir).ShortPath
    $p = Start-Process -FilePath $installer -ArgumentList @('/S', "/D=$short") -Wait -PassThru
    Write-Output "INSTALL_EXIT=$($p.ExitCode)"
    $exe = Join-Path $dir 'vicebench.exe'
    Write-Output "EXE=$(Test-Path $exe)"
    $uninst = Join-Path $dir 'uninstall.exe'
    if (Test-Path $uninst) {
      $u = Start-Process -FilePath $uninst -ArgumentList @('/S') -Wait -PassThru
      Write-Output "UNINST_EXIT=$($u.ExitCode)"
    } else {
      Write-Output 'UNINST_EXIT=missing'
    }
    Start-Sleep -Seconds 2
    Write-Output "EXE_AFTER=$(Test-Path $exe)"
  `;
  try {
    const out = await ps(script, INSTALL_TIMEOUT_MS);
    const val = (key) => (out.match(new RegExp(`${key}=(\\S+)`)) || [, ''])[1];
    const installExit = val('INSTALL_EXIT');
    const exe = val('EXE');
    const uninstExit = val('UNINST_EXIT');
    const exeAfter = val('EXE_AFTER');
    // Binary presence/absence is the authoritative signal. NSIS silent installs
    // can occasionally return a non-zero exit code even when the install
    // succeeded, so exit codes are diagnostic only — never the gate.
    if (exe !== 'True') {
      return {
        ok: false,
        detail: `installer ran (exit ${installExit || '?'}) but vicebench.exe is not in the install dir`,
      };
    }
    if (uninstExit === 'missing') {
      return { ok: false, detail: 'install placed the binary but no uninstall.exe was created' };
    }
    if (exeAfter !== 'False') {
      return { ok: false, detail: `uninstall (exit ${uninstExit}) left vicebench.exe behind` };
    }
    return { ok: true, detail: 'install → binary present → uninstall → binary gone' };
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

// VIceBench in Program Files, with the settings and a scene of an older version
// beside it. They have to turn up in the user's folder, and nothing may change
// where they were. Returns { ok, detail }.
async function programFilesCheck(exe) {
  const dir = path.join(process.env.ProgramFiles ?? 'C:\\Program Files', `VIceBench smoke ${process.pid}`);
  const local = fs.mkdtempSync(path.join(os.tmpdir(), 'vicebench Имя '));
  const list = (from) => fs.readdirSync(from, { recursive: true }).map(String).sort().join('\n');
  let pid;
  try {
    fs.mkdirSync(path.join(dir, 'scenes'), { recursive: true });
    fs.copyFileSync(exe, path.join(dir, 'vicebench.exe'));
    fs.writeFileSync(path.join(dir, 'vicebench-config.json'), JSON.stringify({ benchmark_duration_s: 123 }));
    fs.writeFileSync(path.join(dir, 'scenes', 'Старая сцена.json'), '{}');
    const before = list(dir);
    const child = spawn(path.join(dir, 'vicebench.exe'), [], { stdio: 'ignore', env: { ...process.env, LOCALAPPDATA: local } });
    child.on('error', () => {});
    pid = child.pid;
    if (pid === undefined) return { ok: false, detail: "VIceBench didn't start from Program Files" };
    const { result } = await probe(pid);
    if (result !== 'WINDOW') return { ok: false, detail: `VIceBench in Program Files opened no window (${result})` };
    await killAndConfirm(pid);
    const home = path.join(local, 'VIceBench');
    const config = path.join(home, 'vicebench-config.json');
    if (!fs.existsSync(config) || !/"benchmark_duration_s": *123\b/.test(fs.readFileSync(config, 'utf8'))) {
      return { ok: false, detail: `the old settings didn't come along to ${home}` };
    }
    if (!fs.existsSync(path.join(home, 'scenes', 'Старая сцена.json'))) {
      return { ok: false, detail: `the old scene didn't come along to ${home}` };
    }
    if (list(dir) !== before) return { ok: false, detail: `VIceBench wrote in Program Files:\n${list(dir)}` };
    return { ok: true, detail: 'in Program Files its files go to the user folder, with the old ones brought along' };
  } finally {
    if (pid !== undefined) await killAndConfirm(pid);
    for (const folder of [dir, local]) {
      try {
        fs.rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
      } catch {
        // The webview can hold on to its files for a moment.
      }
    }
  }
}

// The part of "Allow it" that runs once Windows has asked: the account ends up in
// Performance Log Users, whatever that group is called here. Returns
// { ok, detail }.
async function frameTimesCheck(exe) {
  const out = await ps(`
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $first = Start-Process -FilePath '${exe.replace(/'/g, "''")}' -ArgumentList '--allow-frame-times', $sid -Wait -PassThru
    $again = Start-Process -FilePath '${exe.replace(/'/g, "''")}' -ArgumentList '--allow-frame-times', $sid -Wait -PassThru
    $in = @(Get-LocalGroupMember -SID 'S-1-5-32-559' | Where-Object { $_.SID.Value -eq $sid }).Count
    Write-Output "EXIT=$($first.ExitCode),$($again.ExitCode) IN=$in"
  `, 60_000);
  return out.includes('EXIT=0,0 IN=1')
    ? { ok: true, detail: 'an account can be allowed to record frame times' }
    : { ok: false, detail: `an account couldn't be allowed to record frame times: ${out}` };
}

// Kill the app and its whole process tree (taskkill /T also reaps any helper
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
  const installerArg = process.argv[3];
  const exe = exeArg ? path.resolve(exeArg) : DEFAULT_EXE;

  if (!fs.existsSync(exe) || !fs.statSync(exe).isFile()) {
    console.error(`smoke: executable not found: ${exe}`);
    console.error('smoke: build it first, or pass a path: node tools/smoke-app.mjs <exe> [installer]');
    process.exit(2);
  }

  console.log(`smoke: launching ${exe}`);
  const child = spawn(exe, [], { stdio: ['ignore', 'pipe', 'pipe'] });
  const out = [];
  const err = [];
  child.stdout.on('data', (d) => out.push(d));
  child.stderr.on('data', (d) => err.push(d));

  let spawnError = null;
  child.once('error', (e) => {
    spawnError = e;
  });

  // Give the spawn a moment to either fail fast (bad path/permission) or start.
  await sleep(400);
  if (spawnError || child.pid === undefined) {
    console.error(
      `smoke: failed to launch: ${spawnError ? spawnError.message : 'no pid assigned'}`
    );
    if (err.length) console.error(Buffer.concat(err).toString().trim());
    process.exit(1);
  }

  const pid = child.pid;
  console.log(`smoke: pid ${pid}, waiting up to ${SETTLE_MS / 1000}s for a window ...`);

  let failed = false;
  try {
    const { result, title } = await probe(pid);
    if (result === 'WINDOW') {
      if (title !== EXPECTED_TITLE) {
        failed = true;
        console.error(
          `smoke: FAIL — window title is "${title || '(untitled)'}", expected "${EXPECTED_TITLE}".`
        );
      } else {
        console.log(`smoke: OK — alive and window "${title}" present.`);
        // UI + bootstrap-IPC check (the webview needs a moment after the window
        // appears before the UIA tree is populated; uiCheck polls internally).
        const ui = await uiCheck(pid);
        if (ui.result === 'DEAD') {
          failed = true;
          console.error('smoke: FAIL — the process exited during the UI check (crash after startup?).');
          if (err.length) console.error(Buffer.concat(err).toString().trim());
        } else if (ui.banner) {
          failed = true;
          console.error(
            'smoke: FAIL — the bootstrap IPC round-trip failed: the "Could not load VIceBench state" banner is on screen.'
          );
        } else if (ui.result === 'UIA_ERROR') {
          failed = true;
          console.error(`smoke: FAIL — UI Automation probe errored: ${ui.error}`);
        } else if (ui.count < MIN_UI_ELEMENTS) {
          failed = true;
          console.error(
            `smoke: FAIL — UI did not render (${ui.count} UIA elements, expected ≥ ${MIN_UI_ELEMENTS}; a white screen has almost none).`
          );
        } else if (!ui.dash) {
          failed = true;
          console.error('smoke: FAIL — the Dashboard tab button is missing; the top bar did not render.');
        } else {
          console.log(
            `smoke: OK — UI rendered (${ui.count} UIA elements), tab navigation present, no bootstrap error banner.`
          );
          const opened = await openSceneCheck(exe);
          if (opened.ok) console.log(`smoke: OK — ${opened.detail}.`);
          else {
            failed = true;
            console.error(`smoke: FAIL — ${opened.detail}`);
          }
        }
      }
    } else if (result === 'DEAD') {
      failed = true;
      console.error('smoke: FAIL — the process exited before the settle window (crash on startup?).');
      if (err.length) console.error(Buffer.concat(err).toString().trim());
    } else {
      failed = true;
      console.error('smoke: FAIL — the process stayed alive but never opened a visible window.');
    }
  } finally {
    console.log('smoke: killing the process tree ...');
    const gone = await killAndConfirm(pid);
    if (!gone) {
      failed = true;
      console.error(`smoke: FAIL — pid ${pid} did not die within ${KILL_GRACE_MS / 1000}s.`);
    }
  }

  // Needs to be allowed to write in Program Files, as the build machine is.
  if (!failed && process.env.CI) {
    for (const check of [programFilesCheck, frameTimesCheck]) {
      const { ok, detail } = await check(exe);
      if (ok) {
        console.log(`smoke: OK — ${detail}.`);
      } else {
        failed = true;
        console.error(`smoke: FAIL — ${detail}`);
      }
    }
  }

  // Installer round-trip (only when a setup exe was passed). Runs after the
  // app is dead so a leftover install can't interfere with the launch checks.
  if (installerArg && !failed) {
    const installer = path.resolve(installerArg);
    if (!fs.existsSync(installer)) {
      console.error(`smoke: installer not found: ${installer}`);
      failed = true;
    } else {
      console.log(`smoke: installer round-trip: ${installer}`);
      const { ok, detail } = await installerCheck(installer);
      if (ok) {
        console.log(`smoke: OK — installer: ${detail}.`);
      } else {
        failed = true;
        console.error(`smoke: FAIL — installer: ${detail}`);
      }
    }
  }

  process.exit(failed ? 1 : 0);
}

main();