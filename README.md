# Snapmaker U1 for Nooken

Follow a Snapmaker U1 print from the island. The HUD widget shows the job name, progress, and active spool. Open the paired printer to see temperatures, layer counts, and available camera frames.

![Snapmaker U1 beside a character on the island](docs/media/snapmaker-u1-in-game.webp "A simulated print on the island, with progress in the lower-left HUD")

## A print in progress

The linked printer displays a miniature of the current job. In this demo, the printer is making a **Toadstool cottage**.

![The Snapmaker U1 widget showing the active spool, camera button, and progress bar](docs/media/snapmaker-u1-widget.png "Toadstool cottage at 68% in the printer HUD")

[Watch the camera orbit the printer as the job finishes](docs/media/snapmaker-u1-simulation.mp4)

## Build with Nooken

From a Nooken source checkout on Linux or WSL, point the launcher at this repository's `plugins` directory and select Snapmaker. Use Nooken 1.8.1 from [revision `1c3f5bea`](https://github.com/nooken-dev/nooken/commit/1c3f5bea) or later.

```sh
NOOKEN_PLUGIN_SOURCE=/absolute/path/to/nooken-snapmaker-u1-plugin/plugins \
  NOOKEN_EXTERNAL_PLUGINS=snapmaker bash scripts/launch/linux.sh
```

In Nooken, open **Settings → Integrations → Plugins → Snapmaker U1** and enable the plugin. Enter the printer’s local IPv4 address and select **Save & test connection**. The Moonraker port defaults to `7125`. To specify a different port, enter an address like `192.168.1.50:7126`. Edit or remove the saved connection under **Settings → Integrations → Devices**.

The plugin declares `local_network` to connect to the printer at the IP address and port you save. Print status appears in the island HUD.

## Try a simulated job

Run the demo in the same Linux or WSL environment as Nooken. Pair `127.0.0.1:7126` in the plugin settings. The demo reports a print that advances over 90 seconds, switches spools, and finishes in the HUD. Restart the script to replay the job.

```sh
python3 demo/moonraker.py
```

## Source layout

- [Godot extension](plugins/snapmaker/) includes the HUD widget, printer views, model preview and runtime manifest. Nooken stages it using the runtime ID `nooken.snapmaker`.
- [Native bridge](platform/bridge/src/plugins/snapmaker/) contains the Moonraker status adapter and print model loader. Nooken's source build supplies the host interfaces.
- [Model sources](assets/snapmaker/) include the Blender file and export instructions for the print platform.
- [Print simulator](demo/moonraker.py) serves read-only sample status and preview data over loopback.
- [Marketplace manifest](plugin.json) supplies the listing metadata, in-game badge and gallery for this GitHub repository.

Extracted from [Nooken revision `3100deee`](https://github.com/nooken-dev/nooken/tree/3100deeeed68eb0d347c080545818f4861ef975e/plugins/snapmaker).
