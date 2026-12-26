# Reference scenes

**Nobody has recorded these yet**, so **Add scenes, The reference scenes** has nothing to add so far. This is
how to make them. If you'd like to be the one, [say so in an issue](https://github.com/KelboLive/VIceBench/issues).

Three scenes meant to be recorded once (by anyone) and then shared as a
canonical set, so "run the Mayhem scene" means the same workload for
every build and every contributor. Each targets a different part of the
engine, so don't average their results together in Compare — a build
that helps Driving might do nothing for Crowd.

All three assume a shared `bookmarks.txt` (see [Using a trainer in a recording](benchmark.md#using-a-trainer-in-a-recording)) so "teleport to X" resolves to the same coordinate
for everyone. Record each with a fixed, documented weather/time preset
so lighting doesn't add its own variance.

Capability notes below come straight from Kerosene's own feature list —
checked rather than assumed, since a wrong assumption here would
produce a scene nobody else can reproduce.

---

## 1. Fast Highway Driving — CPU (traffic AI, physics, streaming) + GPU (motion, LOD, lighting)

What it stresses: vehicle physics at speed, traffic AI density, world
streaming/LOD transitions at high velocity, and GPU load from motion
blur/lighting across varied geometry (bridges, tunnels, elevation
changes). This is the closest analog to the original "automated
high-speed driving scene" ask.

**Setup (once, before recording):**
- Teleport to a highway on-ramp bookmark with a long, varied loop
  available (bridges/tunnels/elevation ideally included).
- Set a fixed weather and time-of-day preset (e.g. clear, noon).
- Spawn a fast vehicle via Kerosene's categorized vehicle spawner
  ("spawn inside"), and optionally set engine power / indestructible
  so a collision doesn't end the run early — indestructible and power
  multiplier (x1–x50) are both confirmed working features.
- Leave normal traffic density as-is (don't freeze/clear) — traffic AI
  load is part of what this scene measures.

**Recording:** drive a continuous loop for 60–90 seconds, favoring
routes with varied traffic density and geometry rather than one empty
straightaway.

**Metadata when saving:** Category `Driving (CPU+GPU)`; Starting
checkpoint = the bookmark name; Requires = `Kerosene`.

---

## 2. Mayhem — CPU-heavy (combat AI, physics, many actors) + GPU (particles, dynamic lighting)

The heaviest combined scene: many simultaneously active NPCs, physics
objects and particle effects (fire/explosions/muzzle flash) at once.

**Decided: riot + explosives, not organic wanted level.** Kerosene has
no direct wanted/star-level setter — its only police-adjacent feature
is Ghost Observer (F9), which does the opposite (makes police and
everyone ignore you). Real police escalation is also inherently
non-deterministic (spawn timing/count/pathing vary run to run), which
would undermine comparing this scene across builds and contributors.
So this scene uses **Kerosene's "Mass world" riot mode**, combined with
the player Weapons menu's **explosive/incendiary rounds**, fired into a
dense area — fully repeatable, no dependency on police AI timing, while
still producing heavy simultaneous NPC-combat AI, physics (explosions,
ragdolls) and particle/lighting load.

**Setup:**
- Teleport to a dense urban bookmark.
- Fixed weather/time preset.
- Trigger Kerosene's riot mode (NPCs fighting/fleeing en masse).
- Equip explosive or incendiary rounds from the player Weapons menu.

**Recording:** 60–90 seconds of continuous chaos — firing explosive/
incendiary rounds into the rioting crowd, explosions, NPCs fleeing/
fighting, ideally with a vehicle or two caught in it.

**Metadata when saving:** Category `Mayhem (CPU-heavy, riot+explosives)`;
Starting checkpoint = the bookmark name; Requires = `Kerosene`.

---

## 3. Crowded City Walkthrough — CPU (pedestrian AI/animation) + GPU (dense character rendering)

Isolates pedestrian/crowd load from driving and combat — walking (or
slow-driving) through the densest foot traffic the city has, with
nothing else going on.

**Setup:**
- Teleport to the city's busiest pedestrian bookmark (a market/downtown
  core rather than a street).
- Fixed weather/time preset, ideally midday, when pedestrian density is
  naturally highest — avoid Kerosene's NPC freeze/delete features here,
  since crowd *density* is exactly what's under test.
- On foot, not in a vehicle, so the camera moves slowly enough to stay
  in the densest area rather than driving past it.

**Recording:** walk a weaving route through the crowd for 60–90
seconds, favoring paths that keep many pedestrians on screen rather
than open plazas.

**Metadata when saving:** Category `Crowd (GPU-heavy)`; Starting
checkpoint = the bookmark name; Requires — leave empty, matching the
built-in template, which ships this scene with no required mods (it
doesn't strictly need Kerosene beyond the shared bookmark).

---

## Who should record these

Recording any of these well — actually driving at speed, fighting
convincingly, weaving through a crowd on foot — needs real-time
reflexes and judgment that a screenshot-and-click loop genuinely can't
match; attempting it that way would produce a rough, crash-prone first
pass rather than something worth treating as the community's canonical
reference. These are meant to be recorded by a person playing normally,
once each, with VIceBench's recorder running in the background.

## Shipping a recorded scene to everyone else

Once one of these three (or any other candidate) is actually recorded,
drop its saved `<Name>.vmacro.json` into `reference-scenes/` at the
repo root and commit it (see [the folder's page](../reference-scenes/README.md)). Anyone
running VIceBench can then pull it in with **Add scenes, The reference
scenes** on the Scenes tab — it adds the bundled scenes to whatever
they've already recorded themselves, rather than replacing them, so
custom and reference scenes live side by side.

Routes — the trainer-free path — have their own parallel pack: see
[route-pack](../route-pack/README.md), installed via **Add scenes, Ready-made routes** on the
Scenes tab. Route files are generated/bundled waypoint lists rather than
recorded input, so they sit alongside the recorded reference scenes
above without sharing their recording workflow.
