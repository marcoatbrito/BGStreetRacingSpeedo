![BG Street Racing Speedometer for GTA VI](assets/banner.png)

# BGStreetRacingSpeedo

![Release 0.1.1](https://img.shields.io/badge/release-v0.1.1-64f6f6?style=flat-square)
![Windows x64](https://img.shields.io/badge/Windows-x64-2882bf?style=flat-square)
![Direct3D 12](https://img.shields.io/badge/Direct3D-12-93c83e?style=flat-square)
[![GPL 3.0 or later](https://img.shields.io/badge/license-GPL--3.0--or--later-8899bb?style=flat-square)](LICENSE)

A customizable speedometer for **GTA VI on LARP 1.0.2.1**. Choose a dial, switch between km/h and mph, and position the overlay above the minimap or in the bottom-right corner. Press **F6** to preview changes while you play.

[Installation](#installation) · [Styles](#styles) · [Controls](#controls) · [Troubleshooting](#troubleshooting) · [Build from source](#build-from-source)

## Installation

1. Open **Releases** on this repository and download **bgstreesracingspeedo-0.1.1.zip**. Choose the release asset containing the DLL. GitHub's automatic source archives contain the code.
2. Close the game. Move any previous `villain_fpv.dll` or `StreetSpeedo.dll` outside the mods folder to avoid duplicate overlays.
3. Extract `mods/bgstreesracingspeedo.dll` into `Larp/mods/`. Enable it in the launcher if required.
4. Start the game and enter a car. Press **F6** to customize the display and press it again to save.

**Upgrading?** Replace the DLL and keep `bgstreesracingspeedo.ini` beside it. To uninstall, close the game and remove the DLL.

## Styles

| BG_Standard | BG_Pulse |
| :---: | :---: |
| ![Circular tachometer with boost and nitrous dials](assets/standard.png) | ![Digital speed and horizontal RPM bar](assets/pulse.png) |
| Circular tachometer, digital speed and an optional wheelspin warning. | Compact RPM bar and large digits. A good fit above the minimap. |
| **BG_Frost** | **BG_Apex** |
| ![Blue dial with a glowing red needle](assets/frost.png) | ![Turquoise RPM ring with a digital display](assets/apex.png) |
| Ice-blue markings, a glowing needle and separate boost and nitrous gauges. | Turquoise RPM ring, segmented speed display and a blue nitrous bar. |

*These previews were rendered by the mod against a plain background. The game world shows through the transparent areas.*

## Controls

<img src="assets/editor.png" alt="F6 settings panel showing the Above Map preset and wheelspin toggle" width="320" align="right">

Press **F6** to open the editor, even on foot. Use the mouse to select options and drag sliders, or use the keyboard.

| Key | Action |
| --- | --- |
| **F6** | Open or save and close |
| **Tab** / **Shift + Tab** | Next / previous setting |
| **←** / **→** | Adjust the highlighted option |
| **↑** / **↓** | Move vertically when Position Y is selected |
| **Shift** + adjustment | Make finer adjustments |
| **Page Up / Down** or **Numpad + / −** | Resize from 50% to 200% |
| **U** | Switch units |
| **Home** | Restore defaults |
| **Shift + F9** | Hide or show the overlay outside the editor |

<br clear="all">

**Standard** starts in the bottom-right corner. **Above Map** centers a smaller display over the default minimap. Each preset saves its own scale and X/Y adjustments. If you use a custom HUD, fine-tune the position with the sliders.

## Reading the gauges

- **Speed, gear, RPM and nitrous** use vehicle telemetry.
- **Boost** is simulated on a 0–1 scale. It follows throttle input until you press W, then follows W until you switch vehicles. At full throttle, upshifts briefly drop boost to about 56%. Boost recovers faster as RPM rises.
- **Tracking control icon** is an optional amber wheelspin warning available on all four styles. It flashes when a driven wheel slips under throttle below 60 km/h. It requires wheel telemetry and does not change vehicle handling.

![Wheelspin warning on all four styles](assets/tracking.png)

## Troubleshooting

**Tab opens the weapon wheel or the mouse is locked**

With TrueKeys 0.6.3, find the existing `[options]` section in `truekeys.ini`, set the following value and restart the game.

```ini
[options]
overlay_key = F6
```

TrueKeys uses F6 to release the cursor and suspend gameplay keys and clicks. Other input systems may still pass controls through to the game. Restore the previous value if you uninstall the mod.

**The overlay is missing**

Check the DLL path and launcher settings, enter a road vehicle, then try **Shift + F9** with the editor closed. Check `bgstreesracingspeedo.log` beside the DLL for startup errors.

**Compatibility**

The overlay reads vehicle data without changing fuel, engine damage, camera or transmission settings. Compatibility with the native fuel and engine indicators still needs in-game verification.

## Build from source

Use Rust 1.98.1 for `x86_64-pc-windows-msvc` and Visual Studio Build Tools with C++ support. Run these commands from the repository root.

```powershell
cargo test --offline
cargo build --release --offline
```

The compiled DLL is written to `target/release/bgstreesracingspeedo.dll`.

## Credits and license

This independent project adapts Windows and Direct3D integration, drawing code, font and telemetry readings from [Villain-GH/Villain-FPV 1.5.2](https://github.com/Villain-GH/Villain-FPV).

Modified on December 30, 2026. Distributed under [GPL-3.0-or-later](LICENSE).


