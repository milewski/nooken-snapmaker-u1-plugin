#!/usr/bin/env python3
"""Exercise the shipped companion against a local four-tool Moonraker fixture."""

import argparse
from contextlib import contextmanager
import json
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("companion", type=Path)
    args = parser.parse_args()
    demo = [sys.executable, str(ROOT / "demo/moonraker.py"), "--port", "0", "--duration", "600"]
    with serve(demo, " at ") as printer, TemporaryDirectory() as state:
        companion = [str(args.companion.resolve()), "--port", "0", "--data-dir", state]
        with serve(companion, "dashboard: ") as dashboard:
            base = dashboard.removesuffix("/dashboard")
            assert get_json(base, "/status") == {"state": "unpaired"}
            assert b"Filament and hotends" in response(base, "/dashboard")
            expect_error(base, "/status", 403, headers={"Host": "elsewhere.invalid"})
            body = {"action": "pair", "host": printer}
            expect_error(base, "/printers", 403, body=body, headers={"Origin": "http://elsewhere.invalid"})
            expect_error(base, "/printers", 400, body={"action": "pair", "host": "example.com"}, headers={"Origin": base})
            response(base, "/printers", body=body, headers={"Origin": base})
            status = wait_ready(base)
            assert status["printer_state"] == "printing"
            assert status["bed"] == 58 and status["tool"] == 0 and status["layers"] == 811
            assert len(json.dumps(status).encode()) < 2048
            job = get_json(base, "/readings")["reading"]
            assert len(job["tools"]) == 4
            assert job["filament"]["filament_type"] == ["PLA", "PETG", "PLA+", "PLA"]
            assert job["model"]["thumbnail"] and "image" not in job["model"]
            assert job["model"]["estimated"] == 5800
            assert response(base, "/thumbnail").startswith(b"\x89PNG")
            assert response(base, "/camera").startswith(b"\xff\xd8\xff")
            monitor = get_json(base, "/monitor")
            assert monitor["connection"] == "ready" and monitor["job"]["layers"] == 811
            assert monitor["bed"] == {"temperature": 58.0, "target": 58.0}
            assert monitor["job"]["preview"] and len(monitor["tools"]) == 4
            assert [tool["material"] for tool in monitor["tools"]] == ["PLA", "PETG", "PLA+", "PLA"]
            assert monitor["tools"][2]["color"] == "#2B9686"
            assert response(base, "/monitor/camera").startswith(b"\x89PNG")
        with serve(companion, "dashboard: ") as dashboard:
            base = dashboard.removesuffix("/dashboard")
            assert wait_ready(base)["printer_state"] == "printing"
            response(base, "/printers", body={"action": "forget", "host": printer}, headers={"Origin": base})
            assert get_json(base, "/status") == {"state": "unpaired"}
            expect_error(base, "/camera", 404)
    print("Pairing, persisted settings, HUD data, four hotends and spools, thumbnail, and camera passed.")


if __name__ == "__main__":
    main()
