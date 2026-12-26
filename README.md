<p align="center">
  <a href="https://github.com/KelboLive/VIceBench/releases/latest"><img src="assets/screenshots/social-preview.png" alt="VIceBench: drive it once, benchmark it forever" width="840"></a>
</p>

<p align="center">
  <a href="https://github.com/KelboLive/VIceBench/releases/latest"><img src="https://img.shields.io/github/v/release/KelboLive/VIceBench?label=release&color=4fe8d3&labelColor=1a1329" alt="Latest release"></a>
  <a href="https://github.com/KelboLive/VIceBench/releases"><img src="https://img.shields.io/github/downloads/KelboLive/VIceBench/total?color=4fe8d3&labelColor=1a1329" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-Windows-4fe8d3?labelColor=1a1329" alt="Windows">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-4fe8d3?labelColor=1a1329" alt="GPL-3.0"></a>
</p>

<p align="center">
  <a href="https://github.com/KelboLive/VIceBench/releases/latest"><b>Download</b></a> &nbsp;·&nbsp;
  <a href="docs/quickstart.md"><b>Quick start</b></a> &nbsp;·&nbsp;
  <a href="docs/benchmark.md"><b>Guide</b></a> &nbsp;·&nbsp;
  <a href="CHANGELOG.md"><b>What's new</b></a>
</p>

VIceBench benchmarks the game that keeps getting "next year" on the community layers that run
its Xbox Series version. It plays the same drive, walk or camera flight every time and measures
it, so when two runs differ, it's because of what you changed: a setting, a driver, a build or a
graphics card.

## See it

![Planning a drive on the map](assets/screenshots/map.png)
*Click where a drive goes, and the game drives it. The game doesn't even have to be open.*

<table>
  <tr>
    <td width="50%"><img src="assets/screenshots/dashboard.png" alt="Dashboard, with a benchmark running"><br><sub><b>Dashboard.</b> One Start button, then the run as it happens.</sub></td>
    <td width="50%"><img src="assets/screenshots/tests.png" alt="Tests"><br><sub><b>Tests.</b> Ask a question. VIceBench makes the runs and answers it.</sub></td>
  </tr>
  <tr>
    <td><img src="assets/screenshots/history.png" alt="History"><br><sub><b>History.</b> Every run, side by side with any other.</sub></td>
    <td><img src="assets/screenshots/game-settings.png" alt="Game settings"><br><sub><b>Game settings.</b> What the layer understands, in plain words.</sub></td>
  </tr>
</table>

## What it does

- **Makes scenes without any fuss.** Plan a route on the map to drive, walk or fly it, or record
  yourself playing. Send a scene to a friend as one small file.
- **Measures what matters.** Average FPS, 1% and 0.1% lows, stutters, processor, memory and video
  memory, plus load, power, clocks and temperature on NVIDIA cards. It also says whether your
  processor or your graphics card held the game back.
- **Answers questions.** What does a setting cost? Did an update change anything? How much does the
  weather matter? It makes the runs while you're away, and tells you when a difference is only noise.
- **Keeps comparisons fair.** Every run remembers its scene, settings, hardware and driver. If two
  runs shouldn't be compared, VIceBench says so.
- **Works inside the game.** Press <kbd>&#92;</kbd> for a menu to record, plan routes, travel to 1,899
  mapped places, and set the vehicle and weather. A small HUD shows the numbers while you play.
- **Sets itself up.** It finds your layer, installs what it needs with one click, starts the game for
  you, and explains what's wrong when something is.

## Layers

| Support | Layers |
| --- | --- |
| **Built in** | VODKA Continued, larp-more-better, LARPCity, Darner |
| **Recognized** | VIctory, foxhound, Ocean Drive |
| **Any other** | [Describe it in a small file](docs/benchmark.md#describing-another-layer-in-layersjson); no programming needed |

The built-in ones can be started for you and have their settings in the app. With the others you start
the game yourself.

## Get started

1. Download the [latest release](https://github.com/KelboLive/VIceBench/releases/latest). Take the
   `-setup.exe`: it's the one that updates itself.
2. Open VIceBench. It looks for your layer, and a short checklist takes you through the rest.
3. Go to **App settings → Troubleshooting → Check my setup**. It tries out everything a benchmark
   needs, and has a button for what doesn't work.

The [quick start](docs/quickstart.md) goes from there to your first result in a few minutes.

## Your data stays with you

There's no account, no tracking and no analytics. Scenes, runs and settings are files on your PC, and
nothing is uploaded. VIceBench goes online for three things only, and sends nothing of yours:

- **New game settings:** every 30 minutes it looks whether a layer has added any.
- **A new VIceBench:** once when it starts. You can turn that off, and nothing installs until you say so.
- **Downloads you ask for:** Kerosene and PresentMon are checked against a known fingerprint before
  they're installed. The two companion plugins come with VIceBench.

## Documentation

| For playing | For building |
| --- | --- |
| [Quick start](docs/quickstart.md) | [Contributing](CONTRIBUTING.md), with how to build it |
| [Guide](docs/benchmark.md), everything it can do | [All documentation](docs/README.md) |
| [Reference scenes](docs/scene-pack.md) | [`ViceBenchNatives`](vicehook-plugin/README.md), the plugin behind the in-game menu |
| [What's new](CHANGELOG.md) | [`ViceBenchControl`](kerosene-addon/README.md), the Kerosene addon for vehicles |

**Something not working?** Use **App settings → Troubleshooting → Make a report**, then
[open an issue](https://github.com/KelboLive/VIceBench/issues/new/choose) and paste it in.

## Credits and license

Map: [gtadb.org](https://map.gtadb.org), CC BY 4.0, recolored. Places come from the same project, by way
of [gta6-leonida-atlas](https://github.com/navanem/gta6-leonida-atlas). Vehicles and weapons are from
[Kerosene](https://github.com/ACDevkit/Kerosene), as is the driving. The details are in
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

VIceBench is free software under the [GPL-3.0 or later](LICENSE). It isn't connected to Rockstar Games,
Take-Two or Microsoft.
