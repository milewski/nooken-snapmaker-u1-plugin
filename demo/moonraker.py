#!/usr/bin/env python3
"""A loopback Moonraker fixture for demonstrating the Snapmaker U1 companion."""

import argparse
import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import math
from pathlib import Path
import struct
import threading
import time
from urllib.parse import parse_qs, unquote, urlsplit


FILENAME = "Toadstool cottage.gcode"
THUMBNAIL = ".thumbs/toadstool.png"
LAYERS = 811
ESTIMATED_SECONDS = 5800


def sample_paths() -> bytes:
    """Synthetic outlines for the demo only. Never send these to a printer."""
    scale = 209 / 60
    lines = ["G90", "M83", ";TYPE:Outer wall", ";WIDTH:0.65", f";HEIGHT:{209 / LAYERS}"]
    for layer in range(1, LAYERS + 1):
        z = layer * 60 / LAYERS
        radius = 20 if z <= 3 else 10 + 4 * ((32 - z) / 29) ** 2
        if z > 32:
            radius = 26 * math.sqrt(max(.0001, 1 - ((z - 32) / 28) ** 2))
        lines += [";LAYER_CHANGE", f"G0 Z{z * scale:.4f}"]
        previous = None
        for step in range(97):
            angle = step * math.tau / 96
            x, y = radius * math.cos(angle), radius * math.sin(angle)
            tool = 2 if z <= 3 else 0
            if z > 32:
                tool = 3
                for azimuth, height in ((-.9, 43), (-1.9, 48), (-2.8, 39), (.3, 51), (1.6, 39), (2.6, 52)):
                    if (radius * math.sin((angle - azimuth) / 2) * 2) ** 2 + (z - height) ** 2 < 17:
                        tool = 0
            elif z > 3 and y < 0 and abs(x) < 5 and z < 17 + math.sqrt(25 - x * x):
                tool = 1 if x * x + (z - 16) ** 2 > 6 else 0
            if tool != previous:
                lines.append(f"T{tool}")
                previous = tool
            lines.append(f"G1 X{x*scale+130:.3f} Y{y*scale+130:.3f}" + (" E0.1" if step else ""))
        # Solid layers close the base, underside and shallow crown of the cap.
        if layer == 1 or abs(z - 3) < .08 or abs(z - 32) < .08 or z >= 57:
            radius *= scale
            for i in range(math.ceil(radius * 2)):
                d = math.sqrt(radius * radius - i * i / 4)
                for sign in (-1, 1):
                    lines.extend([f"G0 X{130-d:.3f} Y{130+sign*i/2}", f"G1 X{130+d:.3f} E1"])
    return "\n".join(lines).encode()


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
        "motion_report": {
            "live_position": [149 + 54 * math.sin(phase), 116 + 40 * math.cos(phase), 209 * progress, elapsed * 4],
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
    active = set()
    lock = threading.Lock()
    paths = sample_paths()

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"
        reads = 0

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
            elif unquote(target.path) == f"/server/files/gcodes/{FILENAME}":
                with lock:
                    Handler.reads += 1
                self.send_body("text/plain", paths)
            elif target.path == "/demo/files":
                self.send_result({"reads": Handler.reads})
            elif target.path == "/server/files/camera/monitor.jpg":
                with lock:
                    live = bool(active)
                stamp = str(int((time.monotonic() - started) * 5) if live else 0).encode()
                comment = b"\xff\xfe" + struct.pack("!H", len(stamp) + 2) + stamp
                self.send_body("image/jpeg", camera[:2] + comment + camera[2:])
            elif target.path == "/websocket":
                self.websocket()
            elif target.path == "/demo/camera":
                with lock:
                    self.send_result({"monitoring": bool(active)})
            else:
                self.send_error(404)

        def websocket(self):
            key = self.headers.get("Sec-WebSocket-Key")
            if not key or self.headers.get("Upgrade", "").lower() != "websocket":
                self.send_error(400)
                return
            response = hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()
            self.send_response(101)
            self.send_header("Upgrade", "websocket")
            self.send_header("Connection", "Upgrade")
            self.send_header("Sec-WebSocket-Accept", base64.b64encode(response).decode())
            self.end_headers()
            self.close_connection = True
            self.connection.settimeout(75)
            try:
                while header := self.rfile.read(2):
                    if len(header) != 2 or header[0] == 0x88:
                        break
                    length = header[1] & 127
                    if header[0] != 0x81 or not header[1] & 128 or length >= 126:
                        break
                    mask = self.rfile.read(4)
                    payload = self.rfile.read(length)
                    request = json.loads(bytes(byte ^ mask[i % 4] for i, byte in enumerate(payload)))
                    method = request.get("method")
                    with lock:
                        if method == "camera.start_monitor":
                            active.add(self)
                        elif method == "camera.stop_monitor":
                            active.discard(self)
                    result = json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": "ok"}).encode()
                    self.wfile.write(bytes([0x81, len(result)]) + result)
                    self.wfile.flush()
            except (OSError, ValueError, KeyError):
                pass
            finally:
                with lock:
                    active.discard(self)

    with ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
        print(f"Pair the demo printer at 127.0.0.1:{server.server_port}", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
