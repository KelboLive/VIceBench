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

## Native `window.confirm` for destructive actions

**What it is.** The three genuinely destructive actions ask for confirmation
with the browser-native `window.confirm`:

- Delete a scene — `frontend/src/tabs/Scenes.tsx`
- Delete a run — `frontend/src/tabs/History.tsx`
- Delete an A/B session — `frontend/src/tabs/AbTest.tsx`

**Why it is deliberate.** These are rare, irreversible actions where a native
confirm is the right tool: it is unambiguous, it blocks the action until the
user answers, and it comes with keyboard and screen-reader support for free. A
custom in-app modal would add code, its own accessibility burden, and styling,
to buy a marginally nicer look for an interaction that happens a few times per
session at most. The native dialog briefly blocks the UI thread, which is
acceptable — and arguably desirable — for a "are you sure?" on an
un-deletable-by-design action.

**What it costs.** The dialog is a stock OS confirm, so it does not match the
app's visual language, and it blocks the window while open. Both are cosmetic
and low-impact at this interaction frequency.

**When to revisit.** If the app later adopts a consistent design language for
all dialogs, or if these actions become frequent enough that a blocking native
prompt hurts flow, replacing them with a styled, non-blocking confirm component
is the move. Until then it is polish, not correctness.