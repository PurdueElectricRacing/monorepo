# Yocto image for TV27

## Image Info
- Login: `root` (no password)
- Static IP: `192.168.50.2`
- Keyboard + HDMI enabled for CM5 IO Dev kit

| TV27 PCB | CM5 module | Linux device |
| --- | --- | --- |
| VCAN | SPI1 CS0 (`spi1.0`) | `vcan` |
| MCAN | SPI0 CS0 (`spi0.0`) | `mcan` |
| SCAN | SPI3 CS0 (`spi3.0`) | `scan` |
| GPS_R | UART0 | `/dev/ttyGPSR` |
| GPS_B | UART1 | `/dev/ttyGPSB` |
| Debug console | UART10 | `/dev/ttyAMA10` |

## Build Instructions
1. Follow Yocto quickstart [link](https://docs.yoctoproject.org/wrynose/brief-yoctoprojectqs/)
2. Build the image from the monorepo's `yocto/` directory
```bash
source ./setup-build.sh
bitbake torque-vectoring-image
```
3. Decompress the image into a flashable format at `artifacts/yocto/torque-vectoring_<hash>.img`
```bash
python3 ../extract-build.py
```

## Flashing Instructions
1. Flash `artifacts/yocto/torque-vectoring_<hash>.img` onto a USB drive using [Raspberry Pi Imager](https://www.raspberrypi.com/software/)
2. Plug the USB drive into the CM5 carrier and power on
3. Log in as `root` over serial or SSH
