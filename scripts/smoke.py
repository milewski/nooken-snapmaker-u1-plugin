#!/usr/bin/env python3
"""Exercise the shipped companion against a local four-tool Moonraker fixture."""

import argparse
from contextlib import contextmanager
import json
import struct
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[1]


@contextmanager
def serve(command, port_marker):
    with subprocess.Popen(command, stdout=subprocess.PIPE, text=True) as process:
        try:
            address = process.stdout.readline().strip().split(port_marker)[1]
            yield address
        finally:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def response(base, path, *, body=None, headers=None):
    data = json.dumps(body).encode() if body is not None else None
    with urlopen(Request(base + path, data=data, headers=headers or {}), timeout=8) as reply:
        return reply.read()


def get_json(base, path):
    return json.loads(response(base, path))


def wait_ready(base):
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        status = get_json(base, "/status")
        if status["state"] == "ready":
            return status
        time.sleep(0.25)
    raise AssertionError(get_json(base, "/readings"))


def expect_error(base, path, code, **request):
    try:
        response(base, path, **request)
    except HTTPError as error:
        assert error.code == code
    else:
        raise AssertionError(f"Expected HTTP {code} from {path}")


def wait_for_image(base, path):
    limit = time.monotonic() + 10
    while time.monotonic() < limit:
        image = response(base, path)
        if image:
            return image
        time.sleep(.25)
    raise AssertionError(f"No data arrived from {path}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("companion", type=Path)
    args = parser.parse_args()
    demo = [sys.executable, str(ROOT / "demo/moonraker.py"), "--port", "0", "--duration", "600"]
    with serve(demo, " at ") as printer, TemporaryDirectory() as state:
        companion = [str(args.companion.resolve()), "--port", "0", "--data-dir", state]
        with serve(companion, "dashboard: ") as dashboard:
            base = dashboard.removesuffix("/dashboard")
            manifest = json.loads((ROOT / "plugin.json").read_bytes())
            unpaired = get_json(base, "/status")
            assert unpaired["state"] == "unpaired"
            assert unpaired["companion"] == manifest["setup"]["companion"]
            assert unpaired["companion_version"] == manifest["version"]
            monitor = get_json(base, "/ui/monitor")
            assert monitor["buttons"] == [
                {"label": "Add printer", "view": "printers", "icon": "plus", "primary": True},
            ]
            form = get_json(base, "/ui/printers")["blocks"][1]
            assert (form["type"], form["label"], form["action"]) == ("form", "Printer IP address", "pair")
            expect_error(base, "/ui/model", 404)
            assert b"Filament and hotends" in response(base, "/dashboard")
            expect_error(base, "/status", 403, headers={"Host": "elsewhere.invalid"})
            body = {"action": "pair", "host": printer}
            expect_error(base, "/printers", 403, body=body, headers={"Origin": "http://elsewhere.invalid"})
            expect_error(base, "/printers", 400, body={"action": "pair", "host": "example.com"}, headers={"Origin": base})
            native = {"action": "pair", "value": printer}
            expect_error(base, "/ui/action", 403, body=native)
            response(base, "/ui/action", body=native, headers={"Origin": base})
            status = wait_ready(base)
            assert status["printer_state"] == "printing"
            assert status["bed"] == 58 and status["tool"] == 0 and status["layers"] == 811
            world = status["models"]["snapmaker-u1-model"]
            assert world["active"] is True
            assert world["parts"]["Filament0"]["color"] == "#FFF2BF"
            assert world["parts"]["Filament1"]["color"] == "#27B4E2"
            assert world["parts"]["Filament2"]["color"] == "#2B9686"
            assert world["parts"]["Filament3"]["color"] == "#EE5A64"
            assert world["parts"]["Carriage"]["offset"] != [0, 0, 0]
            assert len(world["preview"]["key"]) == 64
            assert printer not in json.dumps(world) and "Toadstool" not in json.dumps(world)
            assert "Toadstool cottage" in status["widget"]["title"]
            assert status["widget"]["progress"] >= 0
            art = status["widget"]["art"]
            assert art["columns"] * art["rows"] == 3 * art["fps"]
            expect_error(base, "/ui/illustration", 412, headers={"If-Match": '"old"'})
            sheet = response(base, "/ui/illustration", headers={"If-Match": f'"{art["key"]}"'})
            assert sheet.startswith(b"\x89PNG") and len(sheet) < 4 * 1024**2
            assert int.from_bytes(sheet[16:20], "big") == 168 * art["columns"]
            assert int.from_bytes(sheet[20:24], "big") == 202 * art["rows"]
            assert sheet == response(base, "/ui/illustration")
            assert len(json.dumps(status).encode()) < 16 * 1024
            job = get_json(base, "/readings")["reading"]
            assert len(job["tools"]) == 4
            assert job["filament"]["filament_type"] == ["PLA", "PETG", "PLA+", "PLA"]
            assert job["model"]["thumbnail"] and "image" not in job["model"]
            assert "job" not in job and "source" not in job
            assert job["model"]["estimated"] == 5800
            assert response(base, "/thumbnail").startswith(b"\x89PNG")
            assert get_json("http://" + printer, "/demo/files")["result"]["reads"] == 0
            glb = wait_for_image(base, "/ui/model")
            with urlopen(base + "/ui/model", timeout=6) as reply:
                assert reply.headers["X-Nooken-Preview-Key"] == world["preview"]["key"]
            fitted = get_json(base, "/status")["models"]["snapmaker-u1-model"]["preview"]
            assert fitted["key"] == world["preview"]["key"]
            assert fitted["size"] != world["preview"]["size"]
            assert len(glb) <= 8 * 1024**2
            magic, version, size, length, kind = struct.unpack_from("<4sIII4s", glb)
            assert (magic, version, size, kind) == (b"glTF", 2, len(glb), b"JSON")
            scene = json.loads(glb[20:20+length])
            assert scene["asset"]["version"] == "2.0" and scene["meshes"]
            assert b"Toadstool" not in glb and b".gcode" not in glb
            assert all(0 < a["count"] <= 90000 for a in scene["accessors"])
            primitives = scene["meshes"][0]["primitives"]
            assert 0 < sum(scene["accessors"][p["indices"]]["count"] for p in primitives) <= 3 * 75000
            assert all("COLOR_0" in p["attributes"] for p in primitives)
            assert response(base, "/ui/model") == glb
            assert get_json("http://" + printer, "/demo/files")["result"]["reads"] == 1
            monitor = get_json(base, "/ui/monitor")
            summary, temperatures, details = monitor["blocks"]
            assert summary["status"] == "Printing" and summary["image"] == "preview"
            assert [item["label"] for item in summary["facts"]] == ["Layer", "Elapsed", "Remaining"]
            assert status["widget"]["status"] == "Printing"
            assert "left" in status["widget"]["detail"]
            rows = temperatures["rows"]
            assert rows[0]["cells"][2:] == ["58 °C", "58 °C"]
            assert [row["cells"][1]["text"] for row in rows[1:]] == ["PLA", "PETG", "PLA+", "PLA"]
            assert rows[3]["cells"][1]["color"] == "#2B9686"
            assert sum(row["active"] for row in rows) == 1
            assert details["items"][2] == {"label": "Layer height", "value": "0.26 mm"}
            assert [item["label"] for item in details["items"][3:]] == ["Toolhead X", "Toolhead Y", "Toolhead Z"]
            assert wait_for_image(base, "/camera").startswith(b"\xff\xd8\xff")
            assert wait_for_image(base, "/monitor/camera").startswith(b"\x89PNG")
            assert get_json("http://" + printer, "/demo/camera")["result"]["monitoring"]
            deadline = time.monotonic() + 7
            while get_json("http://" + printer, "/demo/camera")["result"]["monitoring"]:
                assert time.monotonic() < deadline, "The camera stayed active after closing the view"
                time.sleep(.3)
        with serve(companion, "dashboard: ") as dashboard:
            base = dashboard.removesuffix("/dashboard")
            assert wait_ready(base)["printer_state"] == "printing"
            response(base, "/printers", body={"action": "forget", "host": printer}, headers={"Origin": base})
            assert get_json(base, "/status")["state"] == "unpaired"
            expect_error(base, "/camera", 404)
            expect_error(base, "/ui/model", 404)
    print("Pairing, settings, HUD, four tools, thumbnail, on-demand 3D model, cache and camera passed.")


if __name__ == "__main__":
    main()
