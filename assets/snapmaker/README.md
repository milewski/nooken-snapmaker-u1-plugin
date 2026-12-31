# Printer artwork

[printer.blend](printer.blend) is the editable printer from [Nooken revision d73c28a6](https://github.com/nooken-dev/nooken/blob/d73c28a6277677b08adef31e0546f5d3e356eefa/assets/studio/printer.blend). The [exporter](../../scripts/finish_model.py) is adapted from the same revision's studio exporter. See [Nooken's license](NOOKEN-LICENSE).

Open the scene in Blender 5.2. Keep the 17 source part IDs, object pivots, corner normals, `Underpaint` colors and `Finish and movement` UVs intact. The exporter separates each winding and leaves both pieces on the same reel pivot, producing 21 named parts at the original triangle count. Global mesh simplification distorts the planar reel faces. The source uses metres, and the full printer measures about 1.094 m wide, 0.930 m deep and 1.360 m tall before placement.

Run these commands from the plugin root. The second export checks the shipped GLB byte for byte. The ZIP builder reads the checked-in GLB and does not require Blender.

```sh
blender -b --factory-startup --disable-autoexec --python-exit-code 1 -P scripts/finish_model.py
blender -b --factory-startup --disable-autoexec --python-exit-code 1 -P scripts/finish_model.py -- --check
python3 scripts/build.py
```

## Original miniature print platform

[print_bed.blend](print_bed.blend) is the source for the platform used by the original bundled printer. The standalone package places the printer model from [models/](../../models/) and attaches the live print preview to the model’s bed.

Keep the active mesh named `PrintBed`, its object transform applied and the foot on Z = 0. Its finished dimensions are 540 × 370 × 64 mm. Keep the linear `Underpaint` channel and the UV islands for the platform, inset and brass. The working surface center after the glTF V flip is (0.5, 0.25). The brass occupies V from 0.5 to 0.57.

Verify the archived asset with Blender 5.2.3. Omit `-- --check` to update it.

```sh
blender -b --factory-startup --disable-autoexec --python-exit-code 1 -P assets/snapmaker/export.py -- --check
```
