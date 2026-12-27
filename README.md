# Snapmaker U1 for Nooken

Follow a Snapmaker U1 print from the island. The HUD widget shows the job name, progress, and active spool. Open the paired printer to see temperatures, layer counts, and available camera frames.

![Snapmaker U1 on the island with its print status widget visible in the HUD](docs/media/snapmaker-u1-in-game.webp)

## A print in progress

The linked printer displays a miniature of the current job as the print advances. These captures show the simulated **Toadstool cottage** job running in Nooken.

![The Snapmaker U1 widget showing Toadstool cottage printing at 68 percent](docs/media/snapmaker-u1-widget.png)

[Watch the in-game simulation](docs/media/snapmaker-u1-simulation.mp4)

## Build with Nooken

From a Nooken source checkout on Linux or WSL, point the launcher at this repository's `plugins` directory and select Snapmaker.

```sh
NOOKEN_PLUGIN_SOURCE=/absolute/path/to/nooken-snapmaker-u1-plugin/plugins \
  NOOKEN_EXTERNAL_PLUGINS=snapmaker bash scripts/launch/linux.sh
```

In Nooken, open **Settings → Integrations → Plugins → Snapmaker U1**. Enable the plugin and pair your printer using its LAN IPv4 address. The Moonraker port defaults to `7125`.

## Try a simulated job

Run the demo in the same Linux or WSL environment as Nooken. Pair `127.0.0.1:7126` in the plugin settings. The demo reports a print that advances over 90 seconds, switches spools, and finishes in the HUD. Restart the script to replay the job.

```sh
python3 demo/moonraker.py
```

![The linked Snapmaker U1 printer and its miniature in Nooken](docs/media/snapmaker-u1-printer.webp)

## Source layout

- [Godot extension](plugins/snapmaker/) includes the HUD widget, printer views, model preview and runtime manifest. Nooken stages it using the runtime ID `puffin.snapmaker`.
- [Native bridge](platform/bridge/src/plugins/snapmaker/) contains the Moonraker status adapter and print model loader. Nooken's source build supplies the host interfaces.
- [Model sources](assets/snapmaker/) include the Blender file and export instructions for the print platform.
- [Print simulator](demo/moonraker.py) serves read-only sample status and preview data over loopback.
- [Marketplace manifest](plugin.json) supplies the listing metadata and gallery for this GitHub repository.

Extracted from [Nooken revision `3100deee`](https://github.com/nooken-dev/nooken/tree/3100deeeed68eb0d347c080545818f4861ef975e/plugins/snapmaker).
