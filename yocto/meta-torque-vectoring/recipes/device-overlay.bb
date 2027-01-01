SUMMARY = "Carrier board device-tree overlays"
inherit devicetree

COMPATIBLE_MACHINE = "^raspberrypi-cm5-io-board$"

FILESEXTRAPATHS:prepend := "${THISDIR}:"
SRC_URI = "file://can.dts file://uart.dts file://leds.dts file://pps.dts"
DT_FILES = "can.dts uart.dts leds.dts pps.dts"
