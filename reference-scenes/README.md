# Reference scene pack

This folder is where VIceBench looks for bundled community reference
scenes — the three described in `docs/scene-pack.md` (Fast Highway
Driving, Mayhem, Crowded City Walkthrough), or any others the community
agrees are worth shipping. Drop the recorded `.vmacro.json` file for
each one straight in here (flat, no subfolders) and commit it; anyone
running VIceBench then gets it with one click via **Install Reference
Scene Pack** on the Scenes tab, instead of everyone re-recording the
same scenes by hand.

This folder is currently empty. That's expected until someone actually
plays through and records them — nothing here can be generated without
a real playthrough, since a scene is a literal recording of real
keyboard/mouse input and its timing.

## Recording one for this folder

1. Follow the setup checklist for the scene in `docs/scene-pack.md`
   (or use its matching template on the Scenes tab, which pre-fills the
   same checklist) — bookmark, weather/time preset, whatever that scene
   calls for.
2. Record it as you normally would (Scenes tab → template → Start
   recording → do the lap/lap-equivalent → stop → save). Saving from the
   template stamps the scene as a reference scene automatically, so the
   reference suite runs it even if the name is edited afterwards; keep the
   template's name/category/checkpoint/requires anyway so the pack's
   filenames line up for everyone who installs it.
3. Your recording is saved to your own `scenes/` folder (next to the
   vicebench exe) as `<Name>.vmacro.json`. Copy that one file into
   this folder and commit it — that's the whole packaging step, no
   conversion or extra metadata needed.
4. Sanity-check it: on a second machine (or after clearing your own
   `scenes/` folder), hit **Add scenes, The reference scenes** and confirm
   it shows up and replays cleanly.

## A note on starting state

A reference scene only ever replays input. Getting the game into the
right starting position/weather/vehicle/weapon/god mode first is a
separate, optional step — either a human does it (the "in position?"
confirmation before a run starts), or, if you've built the two
companion plugins described in the root README, it's captured once and
reapplied automatically every run after that. See "Automatic scene
setup" in `docs/benchmark.md` for the full mechanism. Either way,
nothing about *this* folder's format changes: the starting-state
snapshot, if a scene has one, just lives alongside its input macro in
the same `.vmacro.json` file as an optional field older tooling ignores.
