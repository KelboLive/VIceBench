# Deliberate tradeoffs

A short record of design choices that a code review might flag as "should be
refactored", but that are intentional. Each entry says what the choice is, why
it was made, what it costs, and the condition that would justify revisiting it.
The point is to stop a well-meaning future change from "fixing" something that
is already the right call at the current scale — or, if the scale does change,
to make that change with the reasoning in hand.

## The single `AppState` snapshot

**What it is.** The frontend keeps one large snapshot of the whole command
surface — `AppState` (`frontend/src/lib/api.generated.ts`) — as the mirror of
backend state, and re-applies it wholesale after every command. The store
(`frontend/src/state.tsx`) holds that snapshot plus a small set of derived and
frontend-owned pieces: a `live` slice for high-frequency telemetry, the rolling
frame-time/hitch buffers, the toast queue, and tab navigation.

**Why it is deliberate.** The backend is the single source of truth; the
frontend is a mirror, not a second authority. Every command returns the full
updated `AppState`, so applying it wholesale keeps the UI in lockstep with the
backend without any partial-update bookkeeping. That removes a whole class of
bugs — a field updated in one place but not another, a stale row after a
delete, a list that drifts out of sync with the backend. The command surface is
small enough (a few dozen fields) that shipping the whole snapshot per command
is cheap, and commands are user-driven, not high-frequency.

**What it costs.** The store's context value changes whenever any field
changes, so a naive consumer would re-render on unrelated updates. Two things
keep that from hurting:

- The high-frequency 10 Hz telemetry is split into the separate `live` slice,
  and an idle batch (identical values, fresh objects) is detected with a
  deep-equality bail-out (`liveEqual`) so React skips the re-render instead of
  redrawing the dashboard ten times a second.
- The store object is memoized on exactly the fields it carries, so an
  unchanged provider re-render hands every consumer the same object.

**When to revisit.** If the command surface grows large enough that shipping
the whole snapshot per command becomes wasteful, or if updates become
high-frequency enough that whole-snapshot application starts to cost, a
normalized/split store with fine-grained subscriptions would pay off. At the
current scale it would add complexity and a fresh source of drift bugs for no
measurable gain — which is why it is not done.

## The single global lock behind `App`

**What it is.** The backend guards all state with one global mutex —
`SharedApp = Arc<Mutex<App>>` (`src-tauri/src/commands.rs`). Every command
locks it, mutates, and snapshots; the telemetry thread (20 Hz poll, 10 Hz
emit) locks the same mutex every tick. Blocking I/O under the lock is
tolerated at bounded scale: a focused re-audit mapped roughly two dozen sites
that do file reads/writes, process/window lookups, or plugin round-trips while
the lock is held, and every one of them is bounded — fixed small work (a stat,
a single-file read, a listing of the user's own scenes folder). The only site
whose work grows with user data — `delete_run_inner`'s history rescan,
O(every saved run) — was split into locked/unlocked/locked phases
(`fc7dab9`). The same split was then applied proactively to the bounded
command-level sites that do real file I/O — the five A/B-session commands
(`create`/`delete`/`set-active`/`verdict`/`run-session`), the two
baseline-watch commands (`set-baseline`/`delete-baseline`), and the
benchmark-duration setter — so their store reads/writes no longer run under
the lock.

**Why it is deliberate.** One lock makes every state transition atomic against
every other command and the telemetry pump, with no lock ordering to get wrong
and no per-field invariants to maintain. The alternatives — finer-grained
locks, an async command runtime, splitting state into independently-locked
pieces — would each add a class of race bugs (this repo's own audit history is
full of check-then-act races that cost real fixes) to buy a responsiveness gain
that is not currently measurable. The repo already carries the established fix
shape for the sites that matter: `extract` (read + release) → unlocked I/O →
`mutate` (re-lock + apply), used by the plugin round-trips (which busy-poll up
to ~33 s on a checkpointed start), the run-detail/import/export paths, the
settings save/pick paths, the A/B-session and baseline-watch command paths,
the benchmark-duration setter, and the run-completion three-phase split
(`PendingRunSave`). With every remaining site bounded, the lock is held for
milliseconds, not seconds.

**What it costs.** While any command holds the lock, telemetry and every other
command wait. Bounded sites keep that stall brief, but a slow disk or a large
scenes folder stretches it, and the telemetry tick's locked section (monitor
polling, run ingestion) means the lock is never free for long. A few sites stay
under the lock deliberately: `start_benchmark`'s window lookup and A/B store
load (every start path calls them under the lock, so splitting would restructure
the tick), `snapshot()`'s scene-folder listing and `ab_store.list()`, and
`plugin_status_inner`. None of this is user-visible at current scale: commands
are user-driven, and the stalls are milliseconds.

**When to revisit.** Two triggers, at different costs. (1) A new site whose
work grows with user data — split it with the `extract`/`mutate` shape; that's
the established pattern, not a restructuring. (2) Commands becoming frequent or
high-frequency enough that millisecond stalls compound, or the bounded-site
count growing enough that auditing them becomes a burden — then finer-grained
locking or an async runtime pays off. At the current scale (~107 commands, all
user-driven, telemetry split into the `live` slice) restructuring would add race
surface for no measurable gain, which is why it is not done. On regression
coverage for a split: behavioral where the unlocked window is too small to poll
reliably (assert the disk + cache state, as the baseline-watch tests do); only a
site whose window can be widened gets a lock-polling test — `create_ab_test`'s
session save serializes the settings snapshot, so padding it widens the window
and the split is pinned by a poller.

## Styled ConfirmDialog for destructive actions

**What it is.** Destructive actions are guarded by a styled `ConfirmDialog`
(`frontend/src/components/ConfirmDialog.tsx`) built on the app's shared `Modal`
chrome, driven by the `useConfirmDialog` hook
(`frontend/src/lib/useConfirmDialog.ts`). Eight call sites across four tabs:

- Discard the pending scene — `frontend/src/tabs/Scenes.tsx` (destroys the
  only copy of a fresh recording; recovering means re-recording in-game, so
  this is the most irreversible action in the app)
- Remove a camera waypoint — `frontend/src/tabs/Scenes.tsx` (no undo for a
  removed stop)
- Delete a scene — `frontend/src/tabs/Scenes.tsx`
- Delete a run — `frontend/src/tabs/History.tsx`
- Re-pin a baseline watch — `frontend/src/tabs/History.tsx` (replaces the
  current watch; the runs it was built from stay untouched)
- Delete an A/B session — `frontend/src/tabs/AbTest.tsx` (the tagged runs keep
  their tag, but the verdict can no longer be computed)

Two softer guards use the same dialog even though they are recoverable:
removing a baseline watch (re-pin any time) and resetting staged Game Settings
changes (unsaved edits only). They deserve a blocking prompt just as much, so
they share the mechanism.

**Why it is deliberate.** These guards replaced the native `window.confirm` the
app used to hand-duplicate across the same tabs. A native confirm blocks the
whole page, can't be styled, and reads differently across browsers; the app
already shares one `Modal` chrome (extracted from `ReportModal`, its first
popup), so reusing it keeps every dialog in the app's visual language. The hook
owns the open/closed state and the pending action, so a call site is just
`requestConfirm(message, () => doTheThing())` — no per-site state plumbing.

**What it costs.** The custom dialog carries its own accessibility burden.
`Modal` provides Escape-to-close, click-outside-to-close, `role="dialog"`,
`aria-modal="true"`, `aria-label`, and (as of the focus-trap consolidation
below) a focus trap with focus restore — a native confirm gets keyboard and
screen-reader support for free, the trap has to be maintained by hand here.
Still no portal: nothing in the app renders a modal under a `transform`/
`filter` ancestor that would break its `position: fixed` backdrop, so one
hasn't been worth adding.

**When to revisit.** If a dialog needs nested focus management (a modal that
opens another modal) or animated enter/exit, extend `Modal`. If a future
caller's ancestor gets a `transform`/`filter` that breaks the backdrop's fixed
positioning, that's when a portal earns its keep. If these confirm popups
become frequent enough that the modal's full-screen backdrop hurts flow, a
non-blocking inline confirm is the move. Until then it is polish, not
correctness.

**Focus trap, consolidated.** `Modal` used to ship with no focus trap at all,
and the one caller that needed one (`CatalogPickerModal`, the vehicle/weapon
picker) built its own scoped Tab-cycling logic on top rather than waiting on
`Modal` to grow one. That workaround has since been folded into `Modal`
itself — it now traps Tab/Shift+Tab within the dialog's focusable elements,
focuses the first one on open, and restores focus to whatever triggered the
modal on close. `CatalogPickerModal` keeps only its own one-line override to
steer that initial focus onto its search box instead of whatever is first in
DOM order. Every `Modal` caller (`ConfirmDialog`, `ReportModal`,
`KeyboardShortcutsModal`, `CatalogPickerModal`) gets the trap for free now,
with no duplicated implementation to keep in sync.

## Closed-loop drive steers bang-bang, not proportionally

**What it is.** The route drive (`src-tauri/src/input_macro/drive.rs`) steers
with a deadbanded left/right/straight decision and releases throttle through
sharp heading errors, rather than a proportional controller. One constant
(`BEARING_X_SIGN`) encodes the heading frame (0° = +Z, 90° = +X).

**Why it is deliberate.** The goal is to *traverse* a route, not to race it. A
proportional controller needs a handling model and tuning that the plugin's
~4 Hz position feedback can't support; bang-bang steering is unit-tested
against a fake vehicle and needs exactly one on-hardware knob — the heading
frame's sign. The control loop's tick is decoupled from the plugin cadence, so
a faster plugin read later needs no controller change.

**What it costs.** The drive is coarse — it arrives within an arrival radius
rather than tracking a precise line, and a mirrored heading frame would steer
wrong until `BEARING_X_SIGN` is flipped. That is acceptable for a tour, not a
time-trial.

**When to revisit.** If routes need precision (a racing line), or the plugin
gains a higher-rate position read, a proportional controller with a real
handling model is the move — the injected-closure + generation seams are
already in place for it.

## Run matrix varies weather + repetitions (and settings values in the new matrix)

**What it is.** The run matrix (`src-tauri/src/run_matrix.rs`,
`queue_matrix_suite`) crosses one scene with a set of weather presets and a
repetition count — not time of day, traffic density, or other conditions.
The newer weather × setting matrix (`queue_weather_settings_matrix`, the
"Automation" panel's Weather × setting mode) adds a third axis: one setting's
values, crossed with weather and repetitions.

**Why it is deliberate.** The companion plugin exposes no time-of-day or
traffic-density commands, and `SceneState` carries no such fields, so those
axes can't actually be applied per pass. Offering them would queue passes that
silently don't vary. Weather is applied per pass through the checkpoint path
(frozen, off the lock), which the plugin does support; the setting axis is
applied the same way a live settings change is.

**What it costs.** The matrix is narrower than the design doc's aspirational
"time of day, weather, traffic density" — a build comparison can't yet isolate
time-of-day lighting or traffic-load differences through the matrix.

**When to revisit.** When the plugin gains time-of-day / traffic commands (or
`SceneState` grows those fields), widening the matrix axes is a small change —
each suite entry carries its own conditions, so adding an axis is a generator
change, not a rewiring.

## No `SceneProvider` trait — one composition, flagged dependencies

**What it is.** The port-agnostic plan's Phase 2 originally called for a
`SceneProvider` interface with swappable implementations (Kerosene vs
trainer-free). That trait was not built. Scene setup stays one fixed
composition — `apply_checkpoint` runs the bare-plugin scene-state step
(ViceBenchNatives: teleport/weather/weapon/invincible) first, then appends the
Kerosene `spawn_vehicle` step — and the one setup dependency the app actually
enforces (a scene's vehicle needs the Kerosene addon folder) is flagged on the
scene row (`vehicle_needs_kerosene`) instead of abstracted behind a provider.

**Why it is deliberate.** The premise didn't match the code: ViceBenchNatives
is already the trainer-free path, and the Kerosene addon is complementary
(vehicle capture/respawn only), not a second way to do position/weather/weapon.
The two plugins are halves of one composition, composed in a fixed order —
there is no seam where one provider replaces the other. A trait with a single
implementation and no second caller is speculative generality: indirection with
no payoff. Flagging the concrete dependency delivers the plan's actual goal —
"a scene authored with Kerosene is clearly flagged when Kerosene is not
available" — without the abstraction. Declared `requires_mods` stays
informational on purpose: the app can't act on most of what an author declares
(riot mode, unique variants), and enforcing the string would false-alarm.

**What it costs.** A future second setup backend (a port's own mechanism, a
detached freecam provider) has no plug-in point today — it would extend the
checkpoint apply path directly. The seam is already visible, though: the
plugin-step / vehicle-step split in `apply_checkpoint`, and the two config
plugin dirs (`vicehook_plugin_dir`, `kerosene_addon_dir`).

**When to revisit.** When a second setup backend appears, the trait earns its
keep — adding it then is a refactor of two call sites, not a rewrite. The seam
is documented in `docs/port-agnostic-phase2-design.md` (untracked).

## Hand-edited wire test vectors are unverified in this sandbox

**What it is.** `frontend/src/test-vectors/appstate-vectors.json` has been
hand-edited directly (not regenerated from the Rust constructors the file's
own `$comment` calls for) several times across this project's rounds of work,
whenever a wire shape changed and the sandbox doing the editing couldn't run
the check that's supposed to catch a mistake in that edit:
`wire_vectors_match_rust_serialization` (`src-tauri/src/app/tests.rs`) is a
Rust test, so it only runs as a compiled Windows binary — and this sandbox
can compile and `clippy` that binary but can't execute it (confirmed by
actually trying it under Wine here, which crashes immediately on an unrelated
dependency issue before it ever reaches the test). `frontend/src/test-vectors/wire.test.ts`
still runs and still checks the file's *key sets* against the TS wire types,
so a missing or renamed field is caught — but not a wrong *value* (a field
present under the right name with the wrong shape or content), which is what
`wire_vectors_match_rust_serialization` alone would catch.

**Why it is deliberate (as a known gap, not a fix).** Hand-editing the JSON
is the only way to keep the vectors in sync with a wire-shape change made in
this sandbox at all, given the real check can't run here — refusing to touch
the file would just leave it stale (failing the TS side's key-set check
outright) instead of merely unverified on the value side.

**What it costs.** Every hand-edit since — across the suite-kind-enum
refactor, the repeatability panel, the run-queue/settings-used wiring, the
weather × settings matrix, and this round's `is_custom` → `suite_kind_label`
change among them — has gone in without the one test built specifically to
catch a hand-edit mistake actually running. None is known to be wrong, but
none has been positively confirmed right by that test either; this is a
structural sandbox limitation that silently applies to every PR built here,
not a one-off caveat specific to any single change.

**When to revisit.** The next time a real Windows CI run (or any environment
that can execute the compiled test binary) is available, run
`cargo test wire_vectors_match_rust_serialization` once against current
`main` to confirm the accumulated hand-edits, rather than re-flagging this
same gap in every future PR's description.
## Location region grouping: a hand-reviewed 55→48 mapping, not raw text or a fixed six

**What it is.** `location_catalog.rs`'s `LocationRow::region` is no longer
the imported GTADB record's own trailing address segment verbatim. An
earlier version of this entry assumed that address segment was unbounded
free text — "~70 distinct strings" — and left it ungrouped for exactly that
reason. That assumption was wrong: direct inspection of the bundled
`data/locations.txt` shows the address field is actually a **closed
vocabulary of exactly 55 distinct values** (54 named strings, plus 13 blank
rows), not an open-ended one. `region` is now the output of
`canonical_region`, a hand-reviewed `match` over those exact 55 values,
mapping them to **48 canonical top-level regions**. `LocationRow::raw_address`
keeps the untouched original string (not currently surfaced by the picker UI,
but preserved — it's the real upstream data and useful for debugging).

**How the 55→48 mapping was made.** Of the 55 raw values, 45 map 1:1 to
themselves (kept as their own canonical region, unchanged), and three raw
values absorb near-duplicates that are plainly the *same place*, not a
geographic guess:

- `"Vice City"`, `"Vice City International Airport"`, `"Port Vice City"`,
  and `"Little Cuba"` → canonical **Vice City** (the city's own airport, its
  own port district, and a named neighborhood inside it).
- `"Vice Beach"` and `"Vice Veach"` → canonical **Vice Beach** (`"Vice
  Veach"` is a one-row upstream typo, not a distinct place).
- `"Port Gellhorn"`, `"Gellhorn International Raceway"`, and `"Port Gellhorn
  International Raceway"` → canonical **Port Gellhorn** (the same raceway,
  named with and without the city prefix, in the same place as the city
  itself).

A blank address (13 rows) stays in the existing "Unregioned" bucket, as
before. 55 raw values − 9 absorbed into 3 merged canonicals + 3 (the merged
canonicals themselves) − 1 blank = 48 named canonical regions.

**Why it is deliberate, and why NOT a fixed six.** The location picker's
grouping UX was originally scoped expecting Leonida's six commonly-cited
top-level regions (Vice City, Leonida Keys, Grassrivers, Port Gellhorn,
Ambrosia, Mount Kalaga National Park). That six-way split is still not used:
collapsing 48 real, distinctly-named places (e.g. `"Capri"`, `"Hamlet"`,
`"Rialto Islands"`, `"Tequesta"`) into six buckets would mean guessing real
geographic boundaries this import has no authoritative source for — the
exact silent over-confidence this whole feature (Approximate vs Confirmed,
never-invented coordinates) is built to avoid. The 55→48 mapping only merges
where the raw values are obviously naming the *same* place (a city with its
own airport/port, or a one-row typo); every other raw value is kept as its
own distinct canonical region rather than guessed into a larger one it might
not actually belong to.

**What it costs.** The picker's region chip row still has 48 entries instead
of six — more to scroll through than the originally-scoped UX, though a flat,
alphabetical, search-filterable list at that count is still perfectly
usable, and search works across the whole catalog regardless of region
selection. The mapping is a judgment call on 51 of those 55 raw values (which
ones genuinely name the same place), not a verified fact from upstream, and
isn't expected to be revisited lightly — see below.

**When to revisit.** If upstream GTADB ever starts tagging records with its
own canonical region id, switch to that id instead of this local mapping. If
a future data refresh adds raw address values not in the current 55 (the
`raw_address_is_a_closed_55_value_vocabulary` test in `location_catalog.rs`
will fail and flag this), hand-review the new values into `canonical_region`
rather than letting them silently fall into "Unregioned" indefinitely.

## The location catalog has no z or heading, by source, not by omission

**What it is.** `LocationCatalogEntry`/`LocationRow` carry only `(x, y)`,
never a `z` (height) or heading. Picking a catalog location
(`use_catalog_location`) stamps only x/y onto a scene's captured state;
whatever z/heading the scene already had (0.0/0.0 for a brand-new one) is
left untouched.

**Why it is deliberate.** The upstream GTADB data is strictly 2D — every
coordinate is a `(x, y)` pair, with no third dimension and no facing anywhere
in the source. Inventing a plausible-looking z (e.g. sea level, or "snap to
ground") would be exactly the kind of fabricated coordinate this feature's
whole design (never invent what the source doesn't have) exists to prevent —
a wrong invented z is worse than an honest gap, since it looks confident
right up until someone teleports underground.

**What it costs.** A scene built purely from a catalog pick, with no prior
manual capture, starts at the catalog's x/y but an arbitrary height (0.0) —
likely wrong for most of the map. The picker's own help text says so
("stand there and Capture Position once to fine-tune"), and the existing
landing-verification + manual-confirm promotion gate is the same honest,
already-documented-as-imperfect proxy the ticket itself specifies for "is
this actually a good spot" (it would not catch a technically-landed-but-
underground teleport either — see `location_confirmations.rs`'s module
docs).

**When to revisit.** If GTADB (or a successor source) ever publishes a
genuine 3D coordinate, add it as a real `Option<f32>` field fed from the
source — never backfilled locally.
