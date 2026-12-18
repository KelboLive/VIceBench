# ViceBench asset tooling

Scripts that regenerate every committed image under `assets/screenshots/`, plus
an on-demand check that the vendored settings registries haven't drifted from
their upstream sources. A clean clone can produce identical assets without any
temp-dir leftovers.

## Prerequisites

1. **Google Chrome** installed (default path `C:\Program Files\Google\Chrome\Application\chrome.exe`; override with `CHROME_PATH`).
2. **Dependencies** — run `npm install` inside `tools/` (single dependency: `puppeteer-core`).
3. **Dev server** running at `http://localhost:5173` (`npm run dev` in `frontend/`); override with `BASE_URL`.

## Scripts

| Script | Regenerates | Notes |
| --- | --- | --- |
| `capture.mjs` | `dashboard.png`, `scenes.png`, `history.png`, `ab-testing.png`, `game-settings.png`, `app-settings.png`, `hud.png` | All six app tabs at 1600x900 in demo mode, plus the HUD element shot from `hud.html`. |
| `recapture-appsettings.mjs` | `app-settings.png` | Same tab, but scrolled so the "HUD overlay" card is framed at the top — matches the committed shot. |
| `recapture-gamesettings.mjs` | `game-settings.png` | Standalone re-capture of the game-settings tab with the same demo flow. |
| `capture-social.mjs` | `social-preview.png` | Renders `social-preview.html` (the source of the card) at 1280x640, deviceScaleFactor 1. |

Usage:

```powershell
cd tools
npm install
node capture.mjs
node recapture-appsettings.mjs
node recapture-gamesettings.mjs
node capture-social.mjs
```

## Env overrides

All scripts honour the same three variables:

- `CHROME_PATH` — Chrome executable (default `C:\Program Files\Google\Chrome\Application\chrome.exe`)
- `BASE_URL` — dev server origin (default `http://localhost:5173`)
- `OUT_DIR` — output directory (default `<repo>/assets/screenshots`)

Example, writing elsewhere without touching the committed assets:

```powershell
$env:OUT_DIR = 'C:\temp\toolcheck'; node capture.mjs
```

## Determinism

Shots are deterministic: demo mode (`?demo=1`) drives a seeded telemetry pump,
the onboarding banner is dismissed before capture, and fixed sleeps let the
frame graph settle. `social-preview.html` draws its sparkline from a fixed
seed, so the card is reproducible byte-for-byte on the same Chrome version.
Minor anti-aliasing differences can still appear across Chrome versions.

## GitHub social preview

`social-preview.png` is committed for local/README use, but the **live** GitHub
social preview must be uploaded manually: repository **Settings → General →
Social preview**. Re-run `capture-social.mjs` after any tagline/branding change,
then upload the regenerated PNG.

## Vendor sync check

`check-vendor-sync.mjs` compares the three hand-copied settings registries under
`src-tauri/src/vendor/` against the upstream runner-repo files they were copied
from (`crates/larp-game/src/settings.rs` in VODKA, LARPCity, and
larp-more-better). It fetches the upstream file at a git ref you supply (via
GitHub raw, or the Gitea mirror for LARPCity, using Node's built-in `fetch` —
no dependencies) and diffs it against the local copy, ignoring the ViceBench
provenance note at the top of each file and CRLF/LF line-ending differences.
It reports added/removed lines as diff hunks and exits non-zero if any drift
is found.

The upstream repo slugs live in the `SOURCES` config map at the top of the
script; they are best-effort identification, **not pinned provenance** — no
upstream commit is recorded anywhere in ViceBench, so you supply the repo and
ref (via CLI flags or by editing the map) each time you check.

```powershell
node tools/check-vendor-sync.mjs                       # all three, refs from the config map
node tools/check-vendor-sync.mjs settings_registry     # one file
node tools/check-vendor-sync.mjs --repo skuza-oss/vodka --path crates/larp-game/src/settings.rs --ref <sha> --local src-tauri/src/vendor/settings_registry.rs   # ad-hoc target
node tools/check-vendor-sync.mjs --url https://git.larpcity.xyz/larpcity/larp/raw/commit/<sha>/crates/larp-game/src/settings.rs --local src-tauri/src/vendor/larp_settings_registry.rs   # pin a commit on the Gitea mirror
```

Exit codes: `0` in sync, `1` drift found, `2` error (fetch failure, bad
arguments). Use `--max-hunks 0` to print every hunk; `--help` for the rest.

**This is an on-demand check, not a CI-blocking gate.** Because the upstream
commits aren't pinned, drift against a moving branch like `main` is expected
over time and can't fail a build. Run it manually when you suspect an upstream
registry changed; re-sync by re-copying the upstream file over the vendored
one, then update that file's header note.

Two notes on the sources: the LARPCity copy intentionally drops the upstream
`locale_tests` module, so its diff always shows removed lines at the end. And
the `larpcity/larp` GitHub repo is DMCA-blocked (since 2026-12-16); the project
mirrors it on a Gitea host at `git.larpcity.xyz`, which the config map points
at via the `host` field, so that check works there. Gitea's `/raw/branch/` form
only resolves branches — to compare against a tag or commit on that host, pass
a full `--url` (e.g. `.../raw/commit/<sha>/...`).
