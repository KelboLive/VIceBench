# Third-party licenses

Data vendored into VIceBench that isn't under this project's own license
(see `LICENSE`). VIceBench's *code* only ever uses the data file linked below
— never the originating project's own code — so this file tracks data
licenses, not code dependencies (those are tracked by `Cargo.lock`/
`package-lock.json` and their own license metadata, not here).

## Location catalog — GTADB / Map GTA (CC BY 4.0)

- **What**: `src-tauri/data/locations.txt`, the bundled catalog behind the
  Scenes tab's "Browse locations…" picker
  (`src-tauri/src/location_catalog.rs`).
- **Source**: GTADB / Map GTA, via the community project
  [`navanem/gta6-leonida-atlas`](https://github.com/navanem/gta6-leonida-atlas)
  (the atlas project's own code is AGPL-3.0 and is NOT used here — only its
  bundled copy of the GTADB data file, which GTADB licenses separately).
- **License**: [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- **Required attribution**: "GTADB / Map GTA community reconstruction ·
  preferred source https://map.gtadb.org · CC BY 4.0
  https://creativecommons.org/licenses/by/4.0/ · pinned revision
  7c64dae0f7ca1a7487b4ef0655b0efafbc2b98c1 · transformed presentation ·
  deterministic, pixel-aligned transform · community placement APPROXIMATE ·
  approximate visualization scale · not an official Rockstar map" — also
  shown in-app (App Settings → Advanced → Third-party data credits).
- **Pinned revisions** (so a later upstream refresh can't silently change
  what's bundled without a deliberate re-import):
  - `navanem/gta6-leonida-atlas` commit `6e6245bf4eed50425f31cc84706fcf517f3cf5cf`.
  - The underlying GTADB data file it carries: `rolux/gtadb.org`, revision
    `7c64dae0f7ca1a7487b4ef0655b0efafbc2b98c1`,
    `map/data/6/landmarks.json`, sha256
    `7c43597876c36ff6a64d40ccbbd0d61bcf567e2ad616295568ec50be79e5fb53`.
- **What was imported, and what wasn't**: only the 1,899 of 5,742 upstream
  records that carry a known, human-readable name (the rest have no name at
  all — an empty or `"?"` address — and would be useless rows in a catalog
  whose whole point is picking a location *by name*). See
  `location_catalog.rs`'s module docs for the full reasoning, including why
  this file's own `region` field is the source's own free-text locality
  rather than a fixed set of regions, and why there is no `z`/heading.
- **Full text**: <https://creativecommons.org/licenses/by/4.0/legalcode>.

## In-game map — GTADB / Map GTA (CC BY 4.0)

`src-tauri/hud-assets/map.jpg`, shown on the in-game menu's Go to a place
screen, is the community-drawn "yanis" map from
<https://map.gtadb.org> by its contributors, licensed
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Changes: cropped
and recolored. The credit is shown on that screen. It is not an official
Rockstar map.

## Manrope (SIL OFL 1.1)

`src-tauri/hud-assets/font-*.ttf` are two weights of Manrope, renamed.
License: `src-tauri/hud-assets/font-license.txt`.

## Kerosene

The ViceBenchNatives plugin's driving (`vicehook-plugin/auto_drive.h`) and
landing after a teleport (`vicehook-plugin/landing.h`) are adapted from
Kerosene (https://github.com/ACDevkit/Kerosene).

```
MIT License

Copyright (c) 2026 ACDevkit and the Kerosene contributors (https://github.com/ACDevkit/Kerosene, https://kerosene.gg)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
