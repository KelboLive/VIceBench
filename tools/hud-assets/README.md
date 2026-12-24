# The in-game HUD's pictures

- `make.py` draws everything in `src-tauri/hud-assets` except the map.
- `preview.py` shows what the HUD looks like, without the game.

`src-tauri/hud-assets/map.jpg` is the community "yanis" map from
<https://map.gtadb.org> (CC BY 4.0), cropped and recolored to 2453 x 3150.
A game position falls on it at `((x + 10800) / 6, (9900 - y) / 6)`.
