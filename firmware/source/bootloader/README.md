# G4 CAN bootloader

The resident STM32G474RE bootloader validates application images written to the
application slot over each board's configured CAN transport. Board images define
their CAN IDs, bus, baud rate, and pin mapping. CRC detects corruption; it does
not authenticate firmware.

## Architecture

![Bootloader architecture](bootloader_architecture.drawio.png)

## State machine

![Bootloader state machine](bootloader_state_machine.drawio.png)

| Path | Responsibility |
| --- | --- |
| [`main.c`](main.c) | Boot decision and recovery loop. |
| [`bootloader/`](bootloader/) | Update state machine, flash, CRC, and application hand-off. |
| [`node_defs.h`](node_defs.h) | Per-board single-transport configuration. |
| [`../../common/bootloader/`](../../common/bootloader/) | Shared protocol, metadata, and application reset callback. |

On reset, the bootloader starts a 2s IWDG, brings up CAN, advertises READY, and
listens for START for 500 ms before validating metadata, vectors, and CRC and
launching the application. Watchdog resets follow the same path so a crashing
application remains recoverable + `RCC->CSR` flags are left for the application.
A START that fails size or erase checks enters recovery; an invalid image stays
resident.

## Update flow

1. DaqApp sends `START`. A bootloader-aware application calls
   `NVIC_SystemReset()`; a resident bootloader treats the frame as an update request.
2. After reset, the bootloader advertises READY and DaqApp resends
   `START(image_size)` within 500 ms. START invalidates metadata, erases the
   image pages, and accepts indexed words. A resident bootloader performs the
   same operation immediately and returns `ACK(size)`.
3. `CRC(expected_crc)` validates the image, vectors, and CRC, then writes metadata.
4. `JUMP` validates the committed image and launches it.

An interrupted transfer leaves metadata invalid; after 30 s without data (or on
an early `CRC`), the bootloader enters recovery and resumes info frames. Resets
during programming keep the bootloader resident; vector and CRC checks reject
partial images.

## Protocol

START, CRC, JUMP, DATA, and response IDs come from
[`generators/configs`](../../../generators/configs/); front and rear driveline use
separate IDs. Each command is a separate CAN message with a four-byte
little-endian argument. DATA uses a 24-bit little-endian word index followed by
four word bytes (DLC 7); resident firmware also accepts the legacy DLC 6 frame
with a 16-bit index.

| Message | Argument | Result |
| --- | --- | --- |
| `START` | Word-aligned image size. | Invalidates metadata, erases the complete flash pages covering the image, and returns `ACK(size)`. |
| `CRC` | Expected CRC. | Validates the application image in place and returns `ACK(calculated_crc)`. |
| `JUMP` | Zero argument. | Launches or returns `ERROR/ADDRESS`. |

| Status | Meaning |
| --- | --- |
| `READY` | Bootloader is listening; detail is the protocol version. |
| `ACK` | Command accepted. |
| `ERROR` | Locked, sequence, flash, size, or address failure. |
| `CRC_ERROR` | Application image CRC mismatch. |

Words are sequential; duplicate indices are ignored and gaps cancel the
transfer. The receive interrupt queues frames; `BL_poll()` handles flash and CRC
in main context. The FSM handles startup without blocking or reset-cause state.

## Flash validation

![Bootloader flash layout](bootloader_flash_layout.drawio.png)

The STM32G474RE map reserves 16 KiB for the resident bootloader and 16 KiB for
metadata, followed by the full 480 KiB application slot at `0x08008000`
through `0x0807FFFF`. No flash remains reserved after the application slot.
The bootloader linker script keeps executable code within the first 16 KiB and
adds a loadable 16 KiB `0xFF` padding section for metadata at `0x08004000`.
Consequently, the bootloader ELF and raw BIN include this erased-state padding.
Programming `0xFF` cannot restore previously cleared flash bits, so use a
programming operation that erases the metadata pages before writing, or erase
`0x08004000–0x08007FFF` explicitly. For a raw BIN, program the whole image from
`0x08000000` after erasing that metadata range; do not erase the application slot.

Before launch, `BL_checkAndBoot()` requires valid metadata, a stack pointer in
SRAM, a Thumb reset handler inside the image, and a matching application CRC.
The package builder, DaqApp, and target use the same word-based STM32 CRC.

## Recovery

| Symptom | Check |
| --- | --- |
| No `READY` | Resident image, wiring, board configuration, and command ID. |
| `ERROR/SEQUENCE` | Restart from word zero. |
| `CRC_ERROR` | Compare the target CRC and package image. |
| `ERROR/FLASH` | Power and flash protection. |
| `ERROR/ADDRESS` | Linker layout, metadata, and vectors. |
| Stalled update | Wait 30 s for recovery, then retry from `START`. |

The protocol has no authentication or rollback. Keep power stable and retain
a known-good resident bootloader.
