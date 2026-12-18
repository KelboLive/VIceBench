# Rehearsal harness

Every external contract ViceBench depends on — the target process name, the
window-caption stats marker, the companion-plugin file protocol, the
`settings.ini` location under the launcher's data folder — is a pinned guess
until the real game ships. When one of those guesses drifts, the app doesn't
crash; it fails *silently*: a process never found, a caption never matched, a
settings file never resolved. The rehearsal harness stands up a fake world
that satisfies every contract, without the game, and runs the real pipeline
against it — so a contract change shows up as a loud test failure here instead
of a mystery on the first real run.

The harness is **additive**: it adds a stub crate, one integration test, one
driver script, and this doc. It never touches the vendored settings
registries, the contract values in `src-tauri/src/runner.rs`, the plugin
SHA-256 pins, or anything the app ships.

## The stub layer

`tools/stub-layer/` is a small standalone Rust crate (Windows-only) that plays
the part of the game layer and its companion plugins:

- It runs as a process the app detects — launched under the configured
  `target_exe` name (`game_scarlett_master.exe` under VODKA), matched by exe
  name the same way `ProcessWatch` matches the real title.
- It owns a window whose caption carries the layer's live-stats suffix
  (`"| larp "` + `<fps> fps <ms> ms/frame`), so the window-caption frame
  source parses real samples from it. The frame rate follows a deterministic
  curve (a slow wave plus jitter, with an occasional hitch) instead of real
  rendering load.
- It serves the file-based plugin protocol for both plugin folders
  (`vicebench-command.json` → `vicebench-ack.json` → `vicebench-result.json`),
  so teleport, position/weapon capture, scene-state auto-apply, and vehicle
  capture/respawn all round-trip with stable, arbitrary-but-fixed answers.
- It seeds `last_spawn.json` in the addon folder at startup, the same stamp
  Kerosene's own spawner leaves, so vehicle capture reads it back.

The logic it runs — frame curve, caption format, protocol answers — lives in
the crate's lib and is unit-tested there (`cargo test` in `tools/stub-layer/`);
the binary itself is only the Win32 window and the file polling. Its CLI:

```
stub-layer [--plugin-dir DIR] [--addon-dir DIR] [--fps N] [--duration S] [--title-prefix S]
```

`--duration` makes it exit on its own after S seconds (0 = run until stopped),
so a rehearsal that forgets to kill it still cleans up.

## The two halves

The harness covers the pipeline from both ends, because the failure modes
differ:

### 1. The headless full pipeline — `src-tauri/tests/rehearsal.rs`

```powershell
cd src-tauri
cargo test --test rehearsal
```

One test drives the real `App` state machine end-to-end against the stub:
detect (the monitor attaches by process name) → plugin round-trips through the
app's own client code → a benchmark run starts, polls to completion, and lands
in the run store with sane numbers → history lists it → an A/B session tags a
second run and the verdict computes (one run per arm is below the minimum for
a noise-band call, so the call must be `InsufficientData` — not a crash, not a
fake "LikelyReal"). It also asserts the settings path resolves through the
fake `launcher-config.json`'s `dataDir` → `7952987A\settings.ini`, and that
the run's stats are the real harmonic-mean computation.

The test builds the stub itself if it isn't built yet — a missing stub is a
loud failure, never a silently skipped rehearsal (CI pre-builds it with
`--locked`, so the lockfile is enforced there). It stands up its own temp
dirs and kills the stub when done; nothing persists.

### 2. The shipped binary — `tools/rehearsal.mjs`

```powershell
node tools/rehearsal.mjs                          # default: src-tauri/target/debug/vicebench.exe
node tools/rehearsal.mjs path\to\vicebench.exe    # any build
```

The integration test constructs `App` directly; this script proves the
**shipped** binary boots end-to-end. It copies the app exe into a temp dir with
a rehearsal `vicebench-config.json` beside it (the build dir is never touched,
so no stale config can leak into a later run), stands up the same fake world,
launches the stub under the target name, then launches the app and checks —
via Windows UI Automation — that the tree contains **"Monitor Attached —
Window Found"**. That text only renders once the bootstrap IPC round-trip
succeeded *and* the telemetry thread attached to the stub process, so finding
it proves the whole chain: config load → process watch → window-caption
source → frontend. Like `smoke-app.mjs`, it uses only Node plus PowerShell
(`Get-Process`, UIAutomationClient) and `taskkill /T`; exit codes are `0`
passed, `1` a check failed, `2` bad usage.

## When a contract drifts

| Contract changes | Fails first |
| --- | --- |
| Caption marker / stats suffix format | stub lib tests + rehearsal pipeline test |
| Plugin protocol (filenames, ack shape, field names) | stub lib tests + rehearsal plugin round-trips |
| Target process name / root markers | rehearsal detect step (`default_target_exe` is pinned in both places) |
| `settings.ini` resolution (dataDir → title-id subfolder) | rehearsal path assertion |
| Run record / stats math | rehearsal stats test |
| Telemetry wire shape / attach signal | `tools/rehearsal.mjs` UIA check |

The stub's constants (`STUB_WEAPON_HASH`, `STUB_VEHICLE_MODEL_KEY`) are
mirrored, not imported, in the integration test — the stub crate is not a
dependency of the app — so a change on either side is noticed by the other.

## What it does NOT prove

The stub satisfies the contracts *as pinned today*. It cannot prove the real
game will keep its side of them — process naming, caption cadence, plugin
behavior, and settings layout are still guesses until the title ships. The
first real run remains the first real run; the harness only removes the
"the pipeline itself is broken" class of unknowns from it, and turns contract
drift into a test failure you see before the game does.

## Notes

- Windows-only by design: process detection, window captions, and UIA are all
  Win32.
- `tools/stub-layer/target/` is gitignored; the stub is a build artifact, not
  a committed binary.
- CI runs both halves in `.github/workflows/build-app.yml` (Windows): the stub
  crate's own tests and `--locked` build run before `cargo test --locked`
  (which includes the integration test), and the driver runs against the
  release exe after the app smoke test. Changes under `tools/stub-layer/` or
  to `tools/rehearsal.mjs` trigger that workflow, so stub-side drift can't
  slip through on a path the build doesn't watch.