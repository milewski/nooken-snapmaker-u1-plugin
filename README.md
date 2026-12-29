# Snapmaker U1 for Nooken

Follow a Snapmaker U1 print from Nooken's HUD. The local dashboard shows its camera, current and target temperatures, four hotends and filament spools, toolhead position, and the sliced print thumbnail when available.

![The Snapmaker U1 dashboard with a simulated print](docs/media/snapmaker-u1-dashboard.png)

## Install in Nooken

1. In Nooken 0.1.1-beta or later, open **Settings → Integrations → Plugins**. Paste `https://github.com/milewski/nooken-snapmaker-u1-plugin`, review the requested local access and choose **Install**. You can also choose **Install from ZIP** and use **snapmaker-u1.zip** from [the releases page](https://github.com/milewski/nooken-snapmaker-u1-plugin/releases).
2. Enable **Snapmaker U1** in its Settings page. Find the printer under **Builder → Studio** or choose **Build** in the plugin's Actions card. Place it on dry ground.
3. With the companion running, hover the placed printer and click or press **E** to open its dashboard. The printer stays on the island across sessions and blocks walking like other furniture.

The HUD reports progress, layer and active tool. The dashboard shows the live camera, the print thumbnail and detailed readings. Disabling the plugin preserves the placed printer's footprint as an inactive placeholder.

## Start the companion

The companion communicates with the printer from the Linux or WSL environment where Nooken runs. For x86-64, download **snapmaker-u1-companion-linux-x86_64** from the same release, then start it from the directory where you saved it.

```sh
mkdir -p "$HOME/.local/bin"
install -m 755 ./snapmaker-u1-companion-linux-x86_64 "$HOME/.local/bin/snapmaker-u1-companion"
"$HOME/.local/bin/snapmaker-u1-companion"
```

Keep it running while you want printer updates. Start it again after restarting Linux or WSL. For other architectures, see the source build below.

## Pair your printer

1. Choose **Open printer dashboard → Run** in the plugin's settings. You can also open [the local dashboard](http://127.0.0.1:37462/dashboard) in a browser running in the same environment.
2. Enter the printer's LAN IPv4 address and choose **Pair**. Add `:PORT` for a custom Moonraker port. The default is `7125`. Compatible devices saved in local OrcaSlicer and Snapmaker Orca profiles appear as address suggestions.
3. Select the printer to show in the HUD if you have several paired printers. Use **Start** to see camera frames where the printer firmware exposes its snapshot.

Pair your printer again if you used the old **Devices** settings. The companion saves printer selection locally and reads only the selected Moonraker printer. If Moonraker rejects access, check its LAN settings on the printer. No account or cloud connection is required.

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

The ZIP is written to `target/snapmaker-u1.zip`. To try a simulated print, start `python3 demo/moonraker.py` and pair `127.0.0.1:7126` from the local dashboard.

The printer model comes from Nooken's original Snapmaker U1 artwork. Its mesh was simplified with glTF Transform to fit the ZIP plugin's triangle budget. `scripts/finish_model.py` bakes the original Harbour dyes and the translucent door into standard glTF materials from the unpainted v1.1.0 model.
