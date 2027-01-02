#!/usr/bin/env python3
"""Build the DaqWeb WASM bundle into daq/daqweb/dist/."""

from pathlib import Path
import subprocess


def main() -> None:
    web_dir = Path(__file__).resolve().parent
    daq_dir = web_dir.parent
    dist_dir = web_dir / "dist"
    assets_dir = dist_dir / "assets"

    subprocess.run(
        [
            "cargo",
            "build",
            "--release",
            "-p",
            "daqweb",
            "--target",
            "wasm32-unknown-unknown",
            "--locked",
        ],
        cwd=daq_dir,
        check=True,
    )

    wasm_path = daq_dir / "target" / "wasm32-unknown-unknown" / "release" / "daqweb.wasm"
    subprocess.run(
        [
            "wasm-bindgen",
            "--out-dir",
            str(assets_dir),
            "--out-name",
            "daqweb",
            "--target",
            "web",
            "--no-typescript",
            str(wasm_path),
        ],
        cwd=daq_dir,
        check=True,
    )
    print(dist_dir)


if __name__ == "__main__":
    main()
