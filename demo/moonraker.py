#!/usr/bin/env python3
"""A loopback Moonraker fixture for demonstrating the Snapmaker U1 companion."""

import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import math
from pathlib import Path
import time
from urllib.parse import parse_qs, urlsplit


FILENAME = "Toadstool cottage.gcode"
THUMBNAIL = ".thumbs/toadstool.png"
LAYERS = 811
ESTIMATED_SECONDS = 5800


def job_status(elapsed: float, duration: float) -> dict:
    progress = min(elapsed / duration, 1.0)
    complete = progress == 1.0
    active = min(int(progress * 4), 3)
    tools = ["extruder", "extruder1", "extruder2", "extruder3"]
    layers = round(LAYERS * progress)
    phase = elapsed * 2
    status = {
        "webhooks": {"state": "ready"},
        "print_stats": {
            "filename": FILENAME,
            "state": "complete" if complete else "printing",
            "total_duration": elapsed,
            "print_duration": ESTIMATED_SECONDS * progress,
            "info": {"current_layer": layers, "total_layer": LAYERS},
        },
        "virtual_sdcard": {"progress": progress},
        "heater_bed": {"temperature": 58.0, "target": 0.0 if complete else 58.0},
        "toolhead": {
            "position": [151 + 55 * math.sin(phase), 119 + 40 * math.cos(phase), 209 * progress, 0],
            "extruder": tools[active],
        },
        "gcode_move": {"speed_factor": 1.0},
        "print_task_config": {
            "filament_exist": [True] * 4,
            "filament_type": ["PLA", "PETG", "PLA+", "PLA"],
            "filament_color_rgba": ["FFF2BFFF", "27B4E2FF", "2B9686FF", "EE5A64FF"],
            "extruder_map_table": [0, 1, 2, 3],
        },
    }
    for index, name in enumerate(tools):
        heating = index == active and not complete
        status[name] = {"temperature": 213.9 if heating else 34.0, "target": 215.0 if heating else 0.0}
    return status


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=7126)
    parser.add_argument("--duration", type=float, default=90, help="Simulated print duration in seconds")
    args = parser.parse_args()
    if not 0 <= args.port <= 65535 or not math.isfinite(args.duration) or args.duration <= 0:
        parser.error("Use a valid port and a positive print duration.")

    thumbnail = Path(__file__).with_name("toadstool.png").read_bytes()
    camera = Path(__file__).with_name("camera.jpg").read_bytes()
    started = time.monotonic()

    class Handler(BaseHTTPRequestHandler):
        def send_result(self, result: dict) -> None:
            self.send_body("application/json", json.dumps({"result": result}).encode())

        def send_body(self, content_type: str, body: bytes) -> None:
            self.send_response(200)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self) -> None:
            target = urlsplit(self.path)
            if target.path == "/printer/objects/query":
                now = time.monotonic()
                self.send_result({"eventtime": now, "status": job_status(now - started, args.duration)})
            elif target.path == "/server/files/metadata" and parse_qs(target.query).get("filename") == [FILENAME]:
                self.send_result({
                    "estimated_time": ESTIMATED_SECONDS,
                    "object_height": 209.0,
                    "layer_height": 0.26,
                    "filament_type": "PLA;PETG;PLA+;PLA",
                    "filament_colour": "#fff2bf;#27b4e2;#2b9686;#ee5a64",
                    "thumbnails": [{"width": 336, "height": 336, "relative_path": THUMBNAIL}],
                })
            elif target.path == f"/server/files/gcodes/{THUMBNAIL}":
                self.send_body("image/png", thumbnail)
            elif target.path == "/server/files/camera/monitor.jpg":
                self.send_body("image/jpeg", camera)
            else:
                self.send_error(404)

    with HTTPServer(("127.0.0.1", args.port), Handler) as server:
        print(f"Pair the demo printer at 127.0.0.1:{server.server_port}", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
