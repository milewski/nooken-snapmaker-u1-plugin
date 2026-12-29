"""Bake the printer's Harbour finish into a self-contained GLB.

The source is the reduced mesh with the original Nooken dye indices in UV.x.
The ZIP guest uses standard glTF materials for paint and glazing.
"""

import argparse
import json
from pathlib import Path
import struct

HARBOUR = """
ffffff b97440 e7a667 7b4536 fff1d7 45bbae 226b70 f78153 ffd661 fff6e0
342d40 50b9a0 f9dfae ffbd56 ef8251 fff2d3 55baad fd8051 634437 382c40 382c40
""".split()


def linear(value):
    srgb = value / 255
    return srgb / 12.92 if srgb <= 0.04045 else ((srgb + 0.055) / 1.055) ** 2.4


def finish(source):
    magic, version, size, json_size, json_magic = struct.unpack_from("<5I", source)
    if (magic, version, size, json_magic) != (0x46546C67, 2, len(source), 0x4E4F534A):
        raise ValueError("Expected a binary glTF 2.0 printer model")
    model = json.loads(source[20 : 20 + json_size])
    data = bytearray(source[28 + json_size :])
    palette = [tuple(map(linear, bytes.fromhex(dye))) for dye in HARBOUR]
    materials = model["materials"]
    if len(materials) != 1 or materials[0]["name"] != "Glaze":
        raise ValueError("Expected the original dye-indexed material")
    materials[0]["name"] = "Harbour paint"
    glass = len(materials)
    materials.append({
        "name": "Printer glazing",
        "alphaMode": "BLEND",
        "doubleSided": True,
        "pbrMetallicRoughness": {
            "baseColorFactor": [0.51, 0.85, 0.96, 0.105],
            "roughnessFactor": 0.16,
            "metallicFactor": 0.0,
        },
    })

    for node in model["nodes"]:
        for primitive in model["meshes"][node["mesh"]]["primitives"]:
            attrs = primitive["attributes"]
            if node["name"] == "Glass":
                del attrs["COLOR_0"]
                primitive["material"] = glass
                continue
            color = model["accessors"][attrs["COLOR_0"]]
            uv = model["accessors"][attrs["TEXCOORD_0"]]
            view = model["bufferViews"][color["bufferView"]]
            if not (color["componentType"] == 5121 and color.get("normalized")
                    and uv["componentType"] == 5126 and color["bufferView"] == uv["bufferView"]
                    and color["count"] == uv["count"]):
                raise ValueError("Expected interleaved dye coordinates and normalized colors")
            for vertex in range(color["count"]):
                start = view.get("byteOffset", 0) + vertex * view["byteStride"]
                dye = int(struct.unpack_from("<f", data, start + uv["byteOffset"])[0])
                offset = start + color["byteOffset"]
                for channel, pigment in enumerate(palette[max(0, min(dye, 20))]):
                    data[offset + channel] = round(data[offset + channel] * pigment)

    table = json.dumps(model, separators=(",", ":")).encode()
    table += b" " * (-len(table) % 4)
    return (struct.pack("<5I", magic, version, 28 + len(table) + len(data), len(table), json_magic)
            + table + struct.pack("<2I", len(data), 0x004E4942) + data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.write_bytes(finish(args.source.read_bytes()))
