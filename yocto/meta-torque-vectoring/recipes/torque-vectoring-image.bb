require recipes-core/images/core-image-minimal.bb

SUMMARY = "Raspberry Pi CM5 OS image for torque vectoring"
WKS_FILE = "usb-image.wks"

# install openssh server
IMAGE_FEATURES += "ssh-server-openssh"

# set up root with no password
IMAGE_FEATURES += " \
    allow-root-login \
    empty-root-password \
    allow-empty-password \
"

# start the deployed app on boot
IMAGE_INSTALL:append = " app-service"

# SocketCAN with MCP2518FD driver
IMAGE_INSTALL:append:raspberrypi-cm5-io-board = " \
    iproute2-ip \
    kernel-module-can-raw \
    kernel-module-mcp251xfd \
    kernel-module-spi-dw-mmio \
"

# copy the carrier overlays to the boot partition
do_image_wic[depends] += "device-overlay:do_deploy"
IMAGE_BOOT_FILES:append:raspberrypi-cm5-io-board = " \
    devicetree/can.dtbo;overlays/torque-vectoring-can.dtbo \
    devicetree/uart.dtbo;overlays/torque-vectoring-uart.dtbo \
    devicetree/leds.dtbo;overlays/torque-vectoring-leds.dtbo \
    devicetree/pps.dtbo;overlays/torque-vectoring-pps.dtbo \
"
