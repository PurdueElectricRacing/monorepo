#!/usr/bin/env python3
"""Build every project and the host test suite in the PER monorepo."""

from pathlib import Path
import subprocess
import sys


ROOT = Path(__file__).resolve().parent

def build_project(project_name: str, command: list[str], cwd: Path) -> None:
    print("\nBuilding project:", project_name)
    print("=" * 80)
    print(f"$ (cd {cwd} && {' '.join(command)})", flush=True)
    subprocess.run(command, cwd=cwd, check=True)


def build() -> None:
    """Run the complete repository build in a fixed order."""

    build_project(
        "firmware",
        [sys.executable, "build_firmware.py"],
        ROOT / "firmware",
    )
    build_project(
        "torque_vectoring",
        [sys.executable, "build_tv.py"],
        ROOT / "torque_vectoring",
    )
    build_project(
        "DAQ workspace",
        ["cargo", "build", "--workspace", "--all-targets", "--locked"],
        ROOT / "daq",
    )
    build_project(
        "DaqWeb WASM bundle",
        [sys.executable, "build_web.py"],
        ROOT / "daq" / "daqweb",
    )
    build_project(
        "DAQ workspace tests",
        ["cargo", "test", "--workspace", "--locked"],
        ROOT / "daq",
    )
    build_project(
        "tests",
        [sys.executable, "tests/run_tests.py"],
        ROOT,
    )
    build_project(
        "FIL and PER firmware integration tests",
        [sys.executable, "tests/fil/run_tests.py", "--build"],
        ROOT,
    )


build()
