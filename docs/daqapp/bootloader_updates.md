# DaqApp bootloader updates

This guide covers firmware updates from DaqApp. See the
[resident G4 bootloader guide](../../firmware/source/bootloader/README.md) for
architecture, protocol, flash layout, and recovery.

The updater supports the seven STM32G474 nodes:
`main_module`, `dashboard`, `torque_vector`, `a_box`, `front_driveline`,
`rear_driveline`, and `pdu`.

## Prepare the firmware package

From the repository root, build the firmware and package:

```bash
python3 firmware/build_firmware.py
```

The command writes `artifacts/firmware/manifest.json`,
`artifacts/firmware/firmware_<git-ref>.tar.gz`, and resident images under
`artifacts/firmware/bootloader_<node>/`. Flash the matching
`bootloader_<node>.bin` before the first application update. The archive contains
application payloads; it does not replace resident bootloaders.

## Update an application

1. Connect DaqApp and choose a **CAN Bus** selection that includes every
   target's bus (for example **Vehicle** for VCAN and SCAN targets). Confirm
   target telemetry is visible.
2. Open **Bootloader** from the sidebar or command palette.
3. Select `artifacts/firmware/manifest.json` or `firmware_*.tar.gz`.
4. Select targets with recent bootloader telemetry for normal updates, or choose
**Select available**. A nonresponding target can also be selected for single-target
armed recovery.
5. Choose **Review update** and verify the target list. Choose **Start update** for
the normal automatic reset-and-update flow. For manual recovery, choose **Arm
and wait for READY**; DaqApp sends no reset/start frame while armed.
6. Keep power and CAN connected until DaqApp reports **Update complete**; verify telemetry.

Selected boards update sequentially. Front and rear driveline are separate nodes.

## Multi-bus targets

Each manifest board has a `can_bus` taken from its `BL_<node>` Canpiler config:

| Bus | Boards |
| --- | --- |
| VCAN | main_module, dashboard, torque_vector, a_box, pdu |
| SCAN | front_driveline, rear_driveline |

DaqApp resolves `can_bus` against the loaded SuperDBC, sends every bootloader
frame on that bus, and only accepts responses from it. The Bootloader widget
shows each target's bus and blocks a board whose bus is not in the active
selection. A single run may mix buses; boards still update one at a time.

Single-bus adapters (serial) do not report a bus, so DaqApp accepts their
responses as-is. Select the single bus the adapter is wired to.

The conflict warning only counts a bootloader ID seen on that bootloader's own
bus; the same ID on another bus is an unrelated message and is ignored.

## Updater architecture and state machine

![DaqApp bootloader architecture](daqapp_bootloader_architecture.drawio.png)

![DaqApp bootloader updater state machine](daqapp_bootloader_state_machine.drawio.png)

In the normal flow, DaqApp sends `START` to reset a running application into
the resident bootloader. After `READY`, it erases, transfers, validates, and
hands off the image. A target already in the resident bootloader starts directly.

Armed mode requires exactly one selected target and sends no CAN frames while
waiting. After arming, manually reset or power-cycle the target into the
resident bootloader. When its matching `READY` response arrives, DaqApp begins
the update automatically. Normal **Start update** requires recent bootloadable
telemetry for every selected target and supports multi-target sequential
updates. Cancel the armed wait from the Bootloader widget if the target does not
become ready.

See the [resident guide](../../firmware/source/bootloader/README.md) for
protocol and flash details.

**Cancel** stops DaqApp's host state machine but cannot undo target writes. Retry
a cancelled or failed board before vehicle use. The protocol has no
authentication or rollback; use stable power and a trusted bus.
