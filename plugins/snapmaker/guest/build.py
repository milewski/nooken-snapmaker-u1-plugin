"""Build the Rust guest and save it as a Godot resource for exports."""

from base64 import b64encode
from pathlib import Path
import subprocess


def main() -> None:
    guest = Path(__file__).resolve().parent
    target = guest / "target"
    subprocess.run(
        [
            "cargo", "build", "--locked", "--release",
            "--target", "wasm32-unknown-unknown", "--target-dir", str(target),
            "--manifest-path", str(guest / "Cargo.toml"),
        ],
        check=True,
    )
    module = target / "wasm32-unknown-unknown/release/nooken_snapmaker.wasm"
    bytecode = b64encode(module.read_bytes()).decode("ascii")
    resource = guest.parent / "godot/status_module.tres"
    resource.write_text(
        '[gd_resource type="Resource" load_steps=2 format=4]\n\n'
        '[ext_resource type="Script" path="res://plugins/external/snapmaker/status_module.gd" id="1"]\n\n'
        '[resource]\n'
        'script = ExtResource("1")\n'
        f'bytecode = PackedByteArray("{bytecode}")\n',
        encoding="ascii",
        newline="\n",
    )


if __name__ == "__main__":
    main()
