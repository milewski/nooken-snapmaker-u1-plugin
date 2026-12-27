# Snapmaker U1 for Nooken

See print progress, nozzle and bed temperatures, and available camera frames from a paired Snapmaker U1. A linked printer prop and the HUD show the current job. The plugin also previews supported print files and places a miniature of the model on the print platform.

![The Snapmaker U1 printer and its four tool heads](docs/ui-preview/assets/printer-portrait.webp)

## Build with Nooken

From a Nooken source checkout on Linux or WSL, point the launcher at this repository's `plugins` directory and select Snapmaker.

```sh
NOOKEN_PLUGIN_SOURCE=/absolute/path/to/nooken-snapmaker-u1-plugin/plugins \
  NOOKEN_EXTERNAL_PLUGINS=snapmaker bash scripts/launch/linux.sh
```

In Nooken, open **Settings → Integrations → Plugins → Snapmaker U1**. Enable the plugin and pair your printer using its LAN IPv4 address. The Moonraker port defaults to `7125`. Use the printer settings to open its status and camera views.

![Preview of the Snapmaker U1 print chamber](docs/ui-preview/assets/printer-camera.webp)

## Source layout

- [Godot extension](plugins/snapmaker/) includes the HUD widget, printer views, model preview and runtime manifest. Nooken stages it using the runtime ID `puffin.snapmaker`.
- [Native bridge](platform/bridge/src/plugins/snapmaker/) contains the Moonraker status adapter and print model loader. Nooken's source build supplies the host interfaces.
- [Model sources](assets/snapmaker/) include the Blender file and export instructions for the print platform.
- [Marketplace manifest](plugin.json) supplies the listing metadata and gallery for this GitHub repository.

Extracted from [Nooken revision `3100deee`](https://github.com/nooken-dev/nooken/tree/3100deeeed68eb0d347c080545818f4861ef975e/plugins/snapmaker).
