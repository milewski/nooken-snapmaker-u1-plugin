#!/usr/bin/env python3
"""Build the installable Snapmaker U1 ZIP."""

import argparse
import json
from pathlib import Path
import subprocess
import tomllib
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
GUEST = ROOT / "plugins/snapmaker/guest/Cargo.toml"
TARGET = ROOT / "target"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=TARGET / "snapmaker-u1.zip")
    output = parser.parse_args().output
    manifest = json.loads((ROOT / "plugin.json").read_text(encoding="utf-8"))
    for cargo in (GUEST, ROOT / "companion/Cargo.toml"):
        with cargo.open("rb") as source:
            if tomllib.load(source)["package"]["version"] != manifest["version"]:
                parser.error(f"The version in {cargo.relative_to(ROOT)} must match plugin.json.")
    subprocess.run([
        "cargo", "build", "--locked", "--release", "--manifest-path", str(GUEST),
        "--target", "wasm32-unknown-unknown", "--target-dir", str(TARGET),
    ], check=True)
    entries = {
        "plugin.json": ROOT / "plugin.json",
        "LICENSE.txt": ROOT / "assets/snapmaker/NOOKEN-LICENSE",
        manifest["wasm"]: TARGET / "wasm32-unknown-unknown/release/nooken_snapmaker.wasm",
        manifest["icon"]: ROOT / manifest["icon"],
    }
    for model in manifest.get("models", []):
        entries[model["asset"]] = ROOT / model["asset"]
    output.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(output, "w") as package:
        for name, path in entries.items():
            entry = ZipInfo(name)
            entry.external_attr = 0o100644 << 16
            package.writestr(entry, path.read_bytes(), compress_type=ZIP_DEFLATED)
    print(output)


if __name__ == "__main__":
    main()
