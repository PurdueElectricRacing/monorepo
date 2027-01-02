#!/usr/bin/env python3
"""Build the DaqWeb WASM bundle into daq/daqweb/dist/."""

from pathlib import Path
import shutil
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

    if dist_dir.exists():
        shutil.rmtree(dist_dir)
    assets_dir.mkdir(parents=True)
    shutil.copy2(web_dir / "index.html", dist_dir / "index.html")
    shutil.copy2(
        daq_dir / "daqapp" / "assets" / "per_logo.png",
        assets_dir / "per_logo.png",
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
