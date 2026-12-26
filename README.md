# Yocto image for TV27

## Image Info
- Login: `root` (no password)
- Static IP: `192.168.50.2`
- Keyboard + HDMI enabled for CM5 IO Dev kit

| TV27 PCB | CM5 module | Linux device |
| --- | --- | --- |
| VCAN | SPI1 CS0 (`spi1.0`) | `can<N>` |
| MCAN | SPI0 CS0 (`spi0.0`) | `can<N>` |
| SCAN | SPI3 CS0 (`spi3.0`) | `can<N>` |
| GPS_R | UART0 | `/dev/ttyAMA0` |
| GPS_B | UART1 | `/dev/ttyAMA1` |
| Debug console | UART10 | `/dev/ttyAMA10` |

## Build Instructions
1. Follow Yocto quickstart [link](https://docs.yoctoproject.org/wrynose/brief-yoctoprojectqs/)
2. Clone this repo with submodules
```bash
git submodule update --init --recursive
```
3. Build the image
```bash
source ./setup-build.sh
bitbake torque-vectoring-image
```
4. Decompress the image into flashable format `torque-vectoring.img` at the repo root
```bash
../extract-build.sh
```

## Flashing Instructions
1. Flash `torque-vectoring.img` onto a USB drive using [Raspberry Pi Imager](https://www.raspberrypi.com/software/)
2. Plug the USB drive into the CM5 carrier and power on
3. Log in as `root` over serial or SSH
