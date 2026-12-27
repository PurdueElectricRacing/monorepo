#!/usr/bin/env bash
cd -- "$(dirname -- "${BASH_SOURCE[0]}")" || exit 1

image=build/tmp/deploy/images/raspberrypi-cm5-io-board/torque-vectoring-image-raspberrypi-cm5-io-board.rootfs.wic.bz2

if [[ ! -f "$image" ]]; then
    printf 'Image not found: %s\n' "$image" >&2
    exit 1
fi

bzip2 -dc "$image" > torque-vectoring.img
