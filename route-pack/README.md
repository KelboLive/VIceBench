# Route pack

This folder is where VIceBench looks for bundled **route** files — the
trainer-free path half of Phase 3 (see `docs/port-agnostic-phase3-design.md`,
untracked).
A route is a world-space path the closed-loop drive steers along, instead of a
recorded input sequence the replay engine plays back. Drop a route file
(`.vmacro.json`, flat, no subfolders) straight in here and commit it; anyone
running VIceBench then gets it with one click via **Install Route Pack** on the
Scenes tab, next to their own recordings.

This folder is currently empty. That's expected — routes are authored, not
recorded, and none are committed yet. The install button reports "no routes
bundled yet" gracefully until someone adds one.

## What a route file is

A route is the same `.vmacro.json` scene format the rest of VIceBench uses,
with one difference in how it's *used*:

- `waypoints` — a list of world-space points (`t_ms`, `x`, `y`, `z`,
  `heading`) describing the path. This is the route's actual content.
- `events` — left **empty**. A route has no recorded keyboard/mouse input to
  replay; the drive steers along the waypoints using the companion plugin's
  `get_position` feedback (see `src-tauri/src/input_macro/drive.rs`).
- `scene_state` — the starting state. For a route, position and heading come
  from the **first waypoint**, so a run begins where the path begins.

Waypoints are route metadata, not replayed input — the same rule scout
waypoints follow: they don't change `content_hash`, which hashes only the
timed events.

## Adding one for this folder

There are two ways to produce a route file:

1. **Scout a path.** With the companion plugin installed, record a drive and
   let the position sampler drop a waypoint as you go (scout mode). Stop when
   you've covered the path you want; the saved scene carries the waypoints.
   Copy that `.vmacro.json` into this folder.
2. **Generate from a waypoint list.** The waypoint generator
   (`crate::route_pack::generate_route`) turns a known map path — a list of
   world-space points, VIrage's `tracks/zones/` style — into a route scene,
   deriving the starting state from the first waypoint. Save the result and
   copy it into this folder.

Either way the packaging step is the same: copy the `.vmacro.json` file into
this folder and commit it. No conversion or extra metadata needed.

## Install behaviour

**Install Route Pack** copies every bundled route into your own `scenes/`
folder, **skipping** (never overwriting) any route whose filename is already
taken — so your own version of a route you recorded or edited survives, and
one collision never sinks the rest of the pack. Bundled routes are *not*
flagged `reference`; that flag marks the three benchmark scenes the reference
suite runs. A route is an ordinary scene the drive picks up by its waypoints.