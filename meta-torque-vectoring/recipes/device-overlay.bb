SUMMARY = "Carrier board device-tree overlays"
inherit devicetree

COMPATIBLE_MACHINE = "^raspberrypi-cm5-io-board$"

FILESEXTRAPATHS:prepend := "${THISDIR}:"
SRC_URI = "file://can.dts file://uart.dts"
DT_FILES = "can.dts uart.dts"
