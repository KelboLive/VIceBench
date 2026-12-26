# Quick start

From nothing to your first result. The [guide](benchmark.md) has the rest.

## 1. Install it

Download the [latest release](https://github.com/KelboLive/VIceBench/releases/latest) and run it.

- **`-setup.exe`** is the one to take: when there's a new version, VIceBench installs it with one click.
- **`.msi`** works too, but takes you to the download page for updates.

## 2. Let it find your game

Open VIceBench. It looks for your layer by itself, and a short checklist shows what's left to do.

1. **App settings → Game and plugins** shows the layer it found. If there's none, pick yours and choose its
   folder under **Paths**.
2. On the same page, under **Companion plugins**, press **Install everything**.
3. **App settings → Troubleshooting → Check my setup** tells you whether it all works. If something doesn't,
   there's a button for it.

If it asks to **Allow** exact frame times, do that, then sign out of Windows and in again.

## 3. Make a scene

A scene is the drive, walk or flight that every benchmark repeats.

1. On the **Scenes** tab, press **New scene**, then **Plan a drive**.
2. Click a road where it starts, then the places to go to. The game doesn't have to be open.
3. Press **Try it now** to see it in the game, or go straight to **Save as a scene**.

Did somebody send you one? Double-click the `.vicescene` file and add it. You can also
[record yourself playing](benchmark.md#record-yourself), or [fly the camera](benchmark.md#place-camera-stops-or-orbit-a-spot).

## 4. Run it

Press **Benchmark** beside the scene. VIceBench starts the game if it's closed, waits for it to load, puts you
where the scene begins and measures. Leave the keyboard and mouse alone until it's done.

## 5. Look at the result

**History** has every run, with its average FPS, 1% low and stutters.

- Press **Graph** to see where it stuttered.
- Change something, run the same scene again, and tick both runs to compare them.

One run each doesn't prove much, because two runs are never quite the same. To really find out what a setting
costs, open **Tests** and pick **What does a setting cost?** It makes all the runs by itself, and tells you
whether the difference is real.

## Good to know

- In the game, <kbd>&#92;</kbd> opens VIceBench's menu, and <kbd>/</kbd> starts and stops a recording. **Shortcuts**, at
  the bottom of the window, lists every key.
- **App settings → HUD** has a small display of the numbers for while you play.
- Stuck? **App settings → Troubleshooting → Make a report** gathers what somebody needs to help you.
