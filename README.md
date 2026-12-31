# Snapmaker U1 for Nooken

Follow a Snapmaker U1 print from Nooken's HUD. Click the printer on your island to see the print job, interactive 3D preview, live camera, bed temperature, four hotends and filament spools, and toolhead position inside Nooken.


## Install in Nooken

1. In Nooken 0.2.5-beta or later, open **Settings → Integrations → Plugins**. Paste `https://github.com/milewski/nooken-snapmaker-u1-plugin`, review the requested local access and choose **Install**. You can also choose **Install from ZIP** and use **snapmaker-u1.zip** from [the releases page](https://github.com/milewski/nooken-snapmaker-u1-plugin/releases).
2. Approve companion setup during installation, then enable **Snapmaker U1** in its Settings page. Find the printer under **Builder → Studio** or choose **Build** in the plugin's Actions card. Place it on dry ground.
3. Hover the placed printer and click or press **E** to open its own window. **Open printer dashboard → Run** in plugin settings opens the same view. The printer stays on the island across sessions and blocks walking like other furniture.

The **Snapmaker U1** card in **Edit HUD → Widgets** shows the current job, status and progress. While printing, it shows the estimated time left when available. After completion it shows how long the print took. At 360 px or wider, the illustrated card shows the slicer preview on the bed. Four dots match the loaded filaments. The two visible reels represent tools 1 and 2. Only the active visible reel turns while printing, and it stops on pause or when reduced motion is on. Hover to see materials and colors for all four tools.

Click the card to open the monitor, or use the camera icon to go straight to the feed. Choose **Camera** in the monitor to see or pause the live feed. Disabling the plugin preserves the placed printer's footprint as an inactive placeholder.

The placed printer follows the U1’s live toolhead, rails, and bed while a job is printing. Its four windings show the primary colors reported by the loaded physical spools. The loaded reel turns as filament feeds and holds its angle when printing pauses. The print on the bed grows by completed layers while the monitor can show the whole sliced shape.

In the monitor, compare the bed and all four tools in **Temperatures & filament**. The active row shows the selected tool, even while idle. **Off** means the heater has a zero target. A dash means the printer has no reading for that field. The last panel shows print speed, model and layer heights, and the toolhead coordinates.

## Inspect the print in 3D

Click the thumbnail in the monitor. For jobs without a thumbnail, choose **Model**. Drag to turn the part, scroll to zoom at the pointer and hold Shift while dragging to pan. Double-click or use **Reset view** to fit it again. With the model focused, use the arrow keys to turn, + and − to zoom, and Home to reset. Esc returns to the monitor.

The companion reads the selected job's `.gcode` file from Moonraker when the placed printer’s live print or the model preview needs it. It reconstructs the sliced shape, including layers still to print, and uses mapped physical filament colors when available. The live display and monitor share the same reconstruction. Travel moves, retractions and labeled supports or purge structures are excluded. Fine details can differ from the original CAD model.

The companion keeps the current mesh in memory and sends only the model to Nooken. It never executes or saves the G-code. If the file is unavailable, exceeds 64 MiB or cannot be reconstructed within the preview limits, the window uses the slicer image when available.

## Start the companion

On Linux or WSL x86-64, Nooken can install the companion when you approve setup and run it while Snapmaker U1 is enabled. The companion connects to the printer from the environment where Nooken is running.

To run the companion yourself on Linux x86-64, download **snapmaker-u1-companion-linux-x86_64** from the same release, then start it from the directory where you saved it.

```sh
mkdir -p "$HOME/.local/bin"
install -m 755 ./snapmaker-u1-companion-linux-x86_64 "$HOME/.local/bin/snapmaker-u1-companion"
"$HOME/.local/bin/snapmaker-u1-companion"
```

Keep it running while you want printer updates. Start it again after restarting Linux or WSL. For other architectures, see the source build below.

## Pair your printer

1. Open the printer inside Nooken and choose **Add printer**. To add another printer, open **Printers**.
2. On the printer touchscreen, open **Settings → Wi-Fi** and find its LAN IP address. Enter it in **Printer IP address** and choose **Add printer**. Append `:PORT` for a custom Moonraker port. The default is `7125`. Compatible devices saved in local OrcaSlicer and Snapmaker Orca profiles appear as address suggestions.
3. If you have several paired printers, select one in **Saved printer** and choose **Open**. The HUD and monitor follow the selected printer.

The companion stores printer selection locally. Opening **Camera** starts a LAN camera session and waits for fresh frames. Pausing or leaving the view stops the session after a short idle timeout. If Moonraker rejects access, check its LAN settings on the printer. No account or cloud connection is required. You can also manage saved printers in the [companion page](http://127.0.0.1:37462/dashboard).

## Build and test

Use Python 3.11+, Rust 1.94+ and the `wasm32-unknown-unknown` Rust target.

```sh
rustup target add wasm32-unknown-unknown
python3 scripts/build.py
cargo build --locked --release --manifest-path companion/Cargo.toml
cargo test --locked --manifest-path companion/Cargo.toml
cargo test --locked --manifest-path plugins/snapmaker/guest/Cargo.toml
python3 scripts/smoke.py companion/target/release/snapmaker-u1-companion
```

The ZIP is written to `target/snapmaker-u1.zip`.

The ZIP includes the [original printer geometry](assets/snapmaker/README.md) from Nooken's Blender source. It keeps the original normals, pivots, and 73,048 triangles. Each winding exports separately from its cardboard reel so the world model can apply a filament color without recoloring the reel. The plugin exports the Harbour paint, matte cardboard and translucent door as standard glTF materials.
