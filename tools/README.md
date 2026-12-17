# ViceBench asset tooling

Scripts that regenerate every committed image under `assets/screenshots/`, so a
clean clone can produce identical assets without any temp-dir leftovers.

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
