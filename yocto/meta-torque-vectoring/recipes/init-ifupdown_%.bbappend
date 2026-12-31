FILESEXTRAPATHS:prepend := "${THISDIR}:"
SRC_URI:append:raspberrypi-cm5-io-board = " file://interfaces.cfg file://70-device-names.rules"

do_install:append:raspberrypi-cm5-io-board() {
    install -m 0644 "${UNPACKDIR}/interfaces.cfg" "${D}${sysconfdir}/network/interfaces"
    install -Dm 0644 "${UNPACKDIR}/70-device-names.rules" "${D}${sysconfdir}/udev/rules.d/70-device-names.rules"
}
