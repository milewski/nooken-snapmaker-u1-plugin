# Snapmaker U1 for Nooken

Keep an eye on your Snapmaker U1 while you’re on the island. The HUD shows what’s printing, how far along it is, and which spool is in use. Open the printer in Devices for temperatures and a camera view when available.

![Snapmaker U1 print progress in the Nooken HUD](docs/media/snapmaker-u1-in-game.webp)

## Install

Open [Snapmaker U1 in the Nooken plugin catalog](https://plugins.nooken.dev/milewski/nooken-snapmaker-u1-plugin) for plugin details. In Nooken, open **Settings → Integrations → Plugins → Browse plugins** and search for **Snapmaker U1**. If it’s already listed under **Settings → Integrations → Plugins**, select **Enable** there.

If you installed Nooken on Linux or WSL, launch it once before using the terminal command.

```sh
nooken plugin install nooken-snapmaker-u1-plugin
```

## Pair your printer

In Nooken, go to **Settings → Integrations → Devices → Pair printer** and enter your printer’s local IP address. The default port is `7125`. Once paired, your printer appears in the HUD.
