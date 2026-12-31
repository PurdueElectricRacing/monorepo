#!/usr/bin/env python3
"""Stage the compressed Yocto image and extract a flashable copy."""

from pathlib import Path
import bz2
import shutil
import subprocess


ROOT = Path(__file__).resolve().parent
OUTPUT_DIR = ROOT.parent / "artifacts" / "yocto"
MACHINE = "raspberrypi-cm5-io-board"
SOURCE_IMAGE = (
    ROOT / "build" / "tmp" / "deploy" / "images" / MACHINE
    / f"torque-vectoring-image-{MACHINE}.rootfs.wic.bz2"
)

if not SOURCE_IMAGE.is_file():
    raise SystemExit(f"Image not found: {SOURCE_IMAGE}")

short_sha = subprocess.check_output(
    ["git", "rev-parse", "--short=7", "HEAD"],
    cwd=ROOT,
    text=True,
).strip()
OUTPUT_DIR.mkdir(parents=True, exist_ok=True)

image = OUTPUT_DIR / f"torque-vectoring_{short_sha}.img"
compressed = image.with_suffix(".img.bz2")

shutil.copyfile(SOURCE_IMAGE, compressed)
with bz2.open(compressed, "rb") as archive, image.open("wb") as output:
    shutil.copyfileobj(archive, output)

print(compressed)
print(image)
