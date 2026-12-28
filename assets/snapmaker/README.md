# Original miniature print platform

[print_bed.blend](print_bed.blend) is the source for the platform used by the original bundled printer. The standalone package places the printer model from [models/](../../models/) and shows the current print thumbnail in the dashboard.

Keep the active mesh named `PrintBed`, its object transform applied and the foot on Z = 0. Its finished dimensions are 540 × 370 × 64 mm. Keep the linear `Underpaint` channel and the UV islands for the platform, inset and brass. The working surface center after the glTF V flip is (0.5, 0.25). The brass occupies V from 0.5 to 0.57.

Verify the archived asset with Blender 5.2.3. Omit `-- --check` to update it.

```sh
blender -b --factory-startup --disable-autoexec --python-exit-code 1 -P assets/snapmaker/export.py -- --check
```
