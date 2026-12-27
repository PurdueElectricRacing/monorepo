SUMMARY = "SysVinit service for the deployed app"
LICENSE = "MIT"
LIC_FILES_CHKSUM = "file://${COMMON_LICENSE_DIR}/MIT;md5=0835ade698e0bcf8506ecda2f7b4f302"

inherit update-rc.d

FILESEXTRAPATHS:prepend := "${THISDIR}:"
SRC_URI = "file://app.init"
S = "${UNPACKDIR}"

INITSCRIPT_NAME = "app"
INITSCRIPT_PARAMS = "start 90 2 3 4 5 . stop 10 0 1 6 ."

do_install() {
    sed "s|@ROOT_HOME@|${ROOT_HOME}|g" "${S}/app.init" > "${T}/app.init"
    install -Dm 0755 "${T}/app.init" \
        "${D}${sysconfdir}/init.d/${INITSCRIPT_NAME}"
}
