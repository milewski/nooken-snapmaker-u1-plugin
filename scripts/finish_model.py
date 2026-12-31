"""Export the original printer from Blender 5.2 without simplifying its moving parts.

Adapted from Nooken's scripts/art/export_props.py, revision d73c28a6.
See assets/snapmaker/NOOKEN-LICENSE for the source and model license.
Run blender -b --factory-startup --disable-autoexec --python-exit-code 1
    -P scripts/finish_model.py [-- --check]
"""

import json
from pathlib import Path
import struct
import sys

import bpy
import numpy as np


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "assets/snapmaker/printer.blend"
OUTPUT = ROOT / "models/snapmaker-u1.glb"

HARBOUR = """
ffffff b97440 e7a667 7b4536 fff1d7 45bbae 226b70 f78153 ffd661 fff6e0
342d40 50b9a0 f9dfae ffbd56 ef8251 fff2d3 55baad fd8051 634437 382c40 382c40
""".split()


def enamel(name, roughness):
    return {"name": name, "pbrMetallicRoughness": {
        "metallicFactor": 0, "roughnessFactor": roughness,
    }}


MATERIALS = [
    enamel("Harbour paint", .49),
    {"name": "Printer glazing", "alphaMode": "BLEND", "doubleSided": True,
     "pbrMetallicRoughness": {"baseColorFactor": [.51, .85, .96, .105],
                              "roughnessFactor": .16, "metallicFactor": 0}},
    enamel("Cardboard reels", .91),
    {"name": "Filament winding", "pbrMetallicRoughness": {
        "baseColorFactor": [.36, .36, .36, 1], "metallicFactor": 0, "roughnessFactor": .56,
    }},
]


def harbour(colors, uv):
    srgb = np.array([list(bytes.fromhex(hex_color)) for hex_color in HARBOUR]) / 255
    dyes = np.where(srgb <= .04045, srgb / 12.92, ((srgb + .055) / 1.055) ** 2.4)
    ink = dyes[uv[:, 0].astype(int).clip(0, len(dyes) - 1)]
    colors[:, :3] = np.rint(colors[:, :3] * ink)
    return colors


def read(data, field, width, dtype=np.float32):
    values = np.empty(len(data) * width, dtype=dtype)
    data.foreach_get(field, values)
    return values.reshape(-1, width)


def y_up(points):
    return points[:, [0, 2, 1]] * np.array([1, 1, -1], dtype=np.float32)


def geometry(mesh):
    mesh.calc_loop_triangles()
    triangles = mesh.loop_triangles
    loops = read(triangles, "loops", 3, np.int32)
    # Only faces completely buried inside the same rigid assembly are marked.
    # Keep those faces in the source so a part can be moved or cut open later.
    interior = mesh.attributes.get("Interior")
    if interior:
        hidden = read(interior.data, "value", 1, np.bool_).ravel()
        polygons = read(triangles, "polygon_index", 1, np.int32).ravel()
        loops = loops[~hidden[polygons]]
    corners = loops.ravel()
    vertex_ids = read(mesh.loops, "vertex_index", 1, np.int32).ravel()
    positions = y_up(read(mesh.vertices, "co", 3))[vertex_ids[corners]]
    normals = y_up(read(mesh.corner_normals, "vector", 3))[corners]
    uv = read(mesh.uv_layers["Finish and movement"].data, "uv", 2)[corners]
    uv[:, 1] = 1 - uv[:, 1]
    paint = read(mesh.color_attributes["Underpaint"].data, "color", 4)[corners]
    values = np.column_stack((positions, normals, uv, paint))
    if not len(values) or not np.isfinite(values).all():
        raise ValueError(f"Empty or non-finite mesh {mesh.name}")
    if np.max(np.abs(np.linalg.norm(normals, axis=1) - 1)) > .001:
        raise ValueError(f"Invalid corner normals on {mesh.name}")

    # A face repeated with different corner normals still fights for the same depth.
    _, point_ids = np.unique(positions, axis=0, return_inverse=True)
    faces = np.sort(point_ids.reshape(-1, 3), axis=1)
    if len(np.unique(faces, axis=0)) != len(faces):
        raise ValueError(f"Overlapping duplicate triangles on {mesh.name}")

    # Keep the first-use order. A point shared across two different finishes or
    # hard normals must expand to separate render vertices in the index buffer.
    _, first, inverse = np.unique(values, axis=0, return_index=True, return_inverse=True)
    order = np.argsort(first)
    rows = first[order]
    remap = np.empty(len(rows), dtype=np.uint16 if len(rows) < 65536 else np.uint32)
    remap[order] = np.arange(len(rows))
    colors = np.rint(np.clip(paint[rows], 0, 1) * 255).astype(np.uint8)
    return positions[rows], normals[rows], uv[rows], colors, remap[inverse.ravel()]


class Model:
    def __init__(self):
        self.data = bytearray()
        self.views = []
        self.accessors = []
        self.meshes = []
        self.nodes = []

    def add(self, values, *, bounds=False):
        self.data.extend(b"\0" * (-len(self.data) % 4))
        index = values.ndim == 1
        accessor = {
            "bufferView": len(self.views),
            "componentType": {"uint8": 5121, "uint16": 5123, "uint32": 5125,
                              "float32": 5126}[values.dtype.name],
            "count": len(values),
            "type": "SCALAR" if index else f"VEC{values.shape[1]}",
        }
        if bounds:
            accessor["min"] = values.min(axis=0).tolist()
            accessor["max"] = values.max(axis=0).tolist()
        if values.dtype == np.uint8:
            accessor["normalized"] = True
        self.views.append({
            "buffer": 0, "byteOffset": len(self.data), "byteLength": values.nbytes,
            "target": 34963 if index else 34962,
        })
        self.accessors.append(accessor)
        self.data.extend(values.tobytes())
        return len(self.accessors) - 1

    def part(self, obj):
        if obj.parent or not np.allclose(np.array(obj.matrix_world)[:3, :3], np.eye(3)):
            raise ValueError(f"Apply scale and rotation and keep {obj.name} unparented")
        position, normal, uv, color, indices = geometry(obj.data)
        origin = y_up(np.array([obj.location], dtype=np.float32))[0]
        if obj.name.startswith("Spool"):
            faces = indices.reshape(-1, 3)
            winding = uv[faces, 1].astype(int) == 20
            if np.any(winding.any(axis=1) != winding.all(axis=1)):
                raise ValueError(f"A face crosses the winding material boundary on {obj.name}")
            mask = winding.all(axis=1)
            if not mask.any() or mask.all():
                raise ValueError(f"Expected both winding and flange on {obj.name}")
            self.mesh(obj.name, origin, position, normal, uv, color, faces[~mask].ravel(), 2)
            self.mesh("Filament" + obj.name.removeprefix("Spool"), origin, position, normal, uv, color,
                      faces[mask].ravel(), 3)
        else:
            self.mesh(obj.name, origin, position, normal, uv, color, indices, int(obj.name == "Glass"))

    def mesh(self, name, origin, position, normal, uv, color, indices, material):
        used, remap = np.unique(indices, return_inverse=True)
        index_type = np.uint16 if len(used) < 65536 else np.uint32
        primitive = {
            "attributes": {
                "POSITION": self.add(position[used], bounds=True),
                "NORMAL": self.add(normal[used]),
                "TEXCOORD_0": self.add(uv[used]),
            },
            "indices": self.add(remap.astype(index_type)),
            "material": material,
        }
        if material != 1:
            paint = color[used] if material == 3 else harbour(color[used], uv[used])
            primitive["attributes"]["COLOR_0"] = self.add(paint)
        node = {"mesh": len(self.meshes), "name": name}
        if origin.any():
            node["translation"] = origin.tolist()
        self.nodes.append(node)
        self.meshes.append({"name": name + "Mesh",
                            "primitives": [primitive]})

    def encode(self):
        doc = {
            "asset": {"version": "2.0", "generator": "Blender / Snapmaker U1"},
            "scene": 0, "scenes": [{"nodes": list(range(len(self.nodes)))}],
            "nodes": self.nodes, "meshes": self.meshes, "materials": MATERIALS,
            "accessors": self.accessors, "bufferViews": self.views,
            "buffers": [{"byteLength": len(self.data)}],
        }
        blob = json.dumps(doc, separators=(",", ":"), allow_nan=False).encode()
        blob += b" " * (-len(blob) % 4)
        self.data.extend(b"\0" * (-len(self.data) % 4))
        size = 28 + len(blob) + len(self.data)
        return (struct.pack("<4sIII4s", b"glTF", 2, size, len(blob), b"JSON") + blob
                + struct.pack("<I4s", len(self.data), b"BIN\0") + self.data)


def export(check):
    bpy.ops.wm.open_mainfile(filepath=str(SOURCE), load_ui=False, use_scripts=False)
    parts = [o for o in bpy.context.scene.objects if o.type == "MESH" and "GLTF part" in o]
    if len(parts) != 17 or len({o["GLTF part"] for o in parts}) != len(parts):
        raise ValueError("Expected all 17 printer parts with unique IDs")
    model = Model()
    for obj in sorted(parts, key=lambda o: o["GLTF part"]):
        model.part(obj)
    packed = model.encode()
    if check:
        if OUTPUT.read_bytes() != packed:
            raise ValueError("Re-export printer.blend to update the installable model")
    else:
        OUTPUT.write_bytes(packed)
    print(OUTPUT.name, len(parts), "source parts", len(model.nodes), "GLB parts", len(packed), "bytes")


if __name__ == "__main__":
    export("--check" in sys.argv)
