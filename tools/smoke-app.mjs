// smoke-app.mjs — launch the built ViceBench app, confirm it stays alive and
// opens its window, then kill it. Plain Node, no dependencies.
//
// Usage:
//   node tools/smoke-app.mjs [path-to-exe]
//   node tools/smoke-app.mjs              # default: src-tauri/target/debug/vicebench.exe
//
// What it checks, in order:
//   1. the executable exists and is a file
//   2. the process stays alive for the whole settle window (~10s) — a crash on
//      startup, or shortly after, is caught rather than just an instant exit
//   3. the process owns a visible top-level window (its main-window handle is
//      set; the title is printed for information)
//   4. the process and anything it spawned are killed and confirmed gone
//
// The liveness/window probe shells out to PowerShell (Get-Process), which is
// present on every Windows this repo targets — no npm packages, no Chrome.
//
// Exit codes:
//   0  smoke passed (alive + window, then killed cleanly)
//   1  a check failed (crashed, never opened a window, or wouldn't die)
//   2  bad usage (executable path missing or not a file)

import { spawn, execFile } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');
const DEFAULT_EXE = path.join(repoRoot, 'src-tauri', 'target', 'debug', 'vicebench.exe');

const SETTLE_MS = 10_000; // how long the app gets to start and open its window
const KILL_GRACE_MS = 3_000; // how long we wait for the kill to take effect

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// Run a command, resolving with its result; on a non-zero exit reject but still
// carry whatever it printed (execFile attaches stdout/stderr to the error).
const run = (cmd, args) =>
  execFileAsync(cmd, args, { windowsHide: true }).catch((err) => {
    throw Object.assign(new Error(`${cmd} failed: ${err.message}`), {
      stdout: err.stdout,
      stderr: err.stderr,
    });
  });

// PowerShell one-liner helper: run a script, return trimmed stdout.
const ps = (script) =>
  run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script]).then(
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
  const exe = exeArg ? path.resolve(exeArg) : DEFAULT_EXE;

  if (!fs.existsSync(exe) || !fs.statSync(exe).isFile()) {
    console.error(`smoke: executable not found: ${exe}`);
    console.error('smoke: build it first, or pass a path: node tools/smoke-app.mjs <exe>');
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
      console.log(`smoke: OK — alive and window "${title || '(untitled)'}" present.`);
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

  process.exit(failed ? 1 : 0);
}

main();