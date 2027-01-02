#!/usr/bin/env python3
"""Build the DaqWeb WASM bundle into daq/daqweb/dist/."""

from pathlib import Path
import shutil
import subprocess
import sys
import tomllib


def lockfile_wasm_bindgen_version(lock_path: Path) -> str:
    data = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    for pkg in data.get("package", []):
        if pkg.get("name") == "wasm-bindgen":
            return str(pkg["version"])
    sys.exit(f"error: wasm-bindgen not found in {lock_path}")


def cli_wasm_bindgen_version() -> str:
    if shutil.which("wasm-bindgen") is None:
        sys.exit(
            "error: wasm-bindgen CLI not found in PATH "
            "(enter 'nix develop ./nix_flake' or run 'cargo install wasm-bindgen-cli')."
        )
    out = subprocess.check_output(["wasm-bindgen", "--version"], text=True).strip()
    parts = out.split()
    if len(parts) < 2:
        sys.exit(f"error: unexpected wasm-bindgen --version output: {out!r}")
    return parts[1]


def main() -> None:
    web_dir = Path(__file__).resolve().parent
    daq_dir = web_dir.parent
    dist_dir = web_dir / "dist"
    assets_dir = dist_dir / "assets"

    lock_version = lockfile_wasm_bindgen_version(daq_dir / "Cargo.lock")
    cli_version = cli_wasm_bindgen_version()
    if cli_version != lock_version:
        sys.exit(
            f"error: wasm-bindgen CLI ({cli_version}) does not match Cargo.lock ({lock_version})."
        )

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
