# CAN Configs

## Bus Definition (`configs/system/bus_configs.json`)
Validated by the Pydantic models in `core/declarations.py`. Describes each logical CAN bus (not how a node attaches to it).

- `name`: Logical bus name (referenced by nodes and external nodes).
- `bus_id`: unique unsigned logical bus ID. Keep this stable when adding or renaming buses.
- `baud_rate`: CAN bitrate for this bus. Must be '250000', '500000', or '1000000' (250k, 500k, 1M).
- `is_extended_id`: Boolean. Mixed-ID buses are not supported; all messages on a bus share this framing.
- `is_flexible_data_rate`: Boolean. Whether this bus uses CAN FD.
- `host_fault_library`: Boolean. If true, this bus is the primary uplink for fault communication (usually VCAN).

## Node-to-Bus Mapping (per node JSON, under `busses`)
Maps a firmware node onto hardware peripherals and message lists.

- `peripheral`: Hardware peripheral identifier. Allowed values: `FDCAN1`, `FDCAN2`, `FDCAN3` (STM32G474 only).
- `accept_all_messages`: Boolean. If true, disables hardware filter optimization (promiscuous mode).
- `tx`: Array of TX message definitions for this node on this bus.
- `rx`: Array of RX message definitions for this node on this bus.

## Node Attributes
- `node_name`: Name of the node. Must be unique.
- `fault_library_enabled`: Required boolean. If true, this node participates in the FIDR fault sync system.
- `faults`: (Optional) Array of fault definitions specific to this node.

## CAN Message Attributes (TX)
- `message_name`: Unique identifier.
- `description`: Short description of message purpose.
- `priority`: [0-5]. See priority convention below.
- `period_ms`: Optional. Transmission period in milliseconds. Omit or use `0` for event-triggered (non-periodic) messages.
- `byte_order`: Optional. `little_endian` (default) or `big_endian` for multi-byte signal packing within the frame.
- `id_override`: Optional. Manual ID (supports hex `0x...`). Overrides automatic linking. Must respect the bus framing limits.

## RX Message Attributes
- `message_name`: Name of the message to receive (must exist on the bus).
- `callback`: Boolean. If true, the generated driver declares and calls `<message_name>_CALLBACK()` after RX unpacking. Application code must define this function or the firmware link will fail.

## Signal Attributes
- `signal_name`: Signal name. Must be unique within the message.
	- Must not end with `_enum`, which is reserved for enum-label columns in DAQ CSV exports
- `description`: (Optional) Short description of signal purpose.
- `data_type`: C type (`uint8_t`...`float`) or a custom type defined in `configs/system/common_types.json`.
- `length`: (Optional for standard types) Bit-length. Required for custom packing or sub-byte types.
- `unit`: (Optional) Physical unit label exported in SuperDBC (e.g., `V`, `Amps`, `C`).
- `scale`: Multiplier for physical value conversion. Default 1.0.
- `offset`: Optional. Linear offset applied during physical conversion. Default 0.0.
- `min`: (Optional) Minimum theoretical value.
- `max`: (Optional) Maximum theoretical value.
- `choices`: (Optional) List of strings for enum-like labels in SuperDBC.
- `display_format`: (Optional) Display override exported in SuperDBC: `"hex"`, `"binary"`, `"integer"`, `"0f"`, `"1f"`, `"2f"`, `"3f"`, `"4f"`, `"5f"`, `"6f"`, or `"7f"`. `"integer"` and `"0f"` both mean zero decimal places. CANpiler infers the display format from the signal type, scale, and offset if this field is omitted. Inferred precision beyond seven decimal places requires an explicit supported override.
- `canonical`: (Optional) Opt-in vehicle-unique dotted canonical signal ID exported in SuperDBC (e.g., `"hv.pack_voltage"`). Only core channels referenced by cross-run formulas or default presets need a canonical ID; all other signals omit it. Must be lowercase dot-separated segments (`[a-z][a-z0-9_]*(\.[a-z0-9_]+)*`).


> [!NOTE]
> If `scale` is present, `unit` is required by the schema.

> [!NOTE]
> Signals named `reserved`, `reserved1`, etc. remain part of the message layout, RX data structs, and SuperDBC output. For local TX helpers, reserved signals are omitted from the `CAN_SEND_*` arguments and automatically packed as zero.

> [!TIP]
> **Scaling Constants:** Node headers generate directional `static constexpr float` constants for every local signal with a scale != 1.0.
> Use `PACK_COEFF_<MSG>_<SIG>` before passing physical values to local `CAN_SEND_*` TX helpers, and use `UNPACK_COEFF_<MSG>_<SIG>` when interpreting raw `can_data` values from local RX messages.

> [!TIP]
> **Offset Constants:** Node headers generate a `static constexpr float OFFSET_<MSG>_<SIG>` constant for every local signal with an offset. When the signal is also scaled, apply the offset alongside the coefficient:
> - RX: `physical = raw * UNPACK_COEFF_<MSG>_<SIG> + OFFSET_<MSG>_<SIG>`
> - TX: `raw = (physical - OFFSET_<MSG>_<SIG>) * PACK_COEFF_<MSG>_<SIG>`
>
> For an offset-only signal (no scale), no coefficient is generated, so apply the offset directly:
> - RX: `physical = raw + OFFSET_<MSG>_<SIG>`
> - TX: `raw = physical - OFFSET_<MSG>_<SIG>`


### Message Priority
Lower = higher priority.
Range: [0-5].
PER vehicle convention:

0.  event based, safety-critical
	- fault events, charge commands
1. periodic safety-critical vehicle operation
	- Motor commands, fault sync, charging
2. periodic torque path relevant
	- throttle, torque vectoring commands, steering angle
3. non torque path vehicle operation
	- cooling commands, daq log enable
4. Low frequency (<5HZ) periodic telemetry
	- battery voltage
5. High frequency (>5HZ) "best effort" telemetry
	- IMU raw data, shock pots, battery current

## External Nodes
External nodes (non-PER devices such as chargers or inverters) are defined in `configs/external_nodes/` and validated when the configuration bundle is loaded.

### Attributes
- `node_name`: Name of the external device. Must be unique.
- A single-bus file may use `bus_name`, `tx`, and `rx`.
- A multi-bus file uses `busses`, whose keys are logical buses listed in `bus_configs.json`; each value contains `tx` and `rx` arrays.
- `tx`: Array of messages this device sends toward PER nodes.
- `rx`: Array of messages this device expects to receive.

`BOOTLOADER.json` uses the multi-bus form so different targets may place their
protocol messages on different buses. Each resident image selects exactly one
physical bus in `source/bootloader/node_defs.h`.

## Custom Types
Define reusable signal types (enums and aliases) in `configs/system/common_types.json`.

### Type Attributes
- `name`: Type name. Must end in `_t` (e.g. `car_state_t`).
- `base_type`: One of `uint8_t` ... `uint64_t`, `int8_t` ... `int64_t`, `bool`.
- `choices`: (Optional) Enum choices require explicit values: `[{"name": "READY", "value": 0}]`

## Common Messages
Define reusable TX message templates in `configs/system/common_messages.json`.

### Template Attributes (`messages[]`)
- `name`: Unique template identifier referenced by nodes.
- `description`: Default description inherited by instantiations.
- `signals`: Signal list shared by every instantiation.
- `priority`: Default priority `[0-5]`.
- `period_ms`: Optional default transmission period in milliseconds (default `0`).
- `byte_order`: Optional default byte order (`little_endian` or `big_endian`).

### Instantiating a Common Message in `tx`
Any internal or external node `tx` entry may reference a template instead of defining signals inline:
- `common_message`: Name of a template in `configs/system/common_messages.json`.
- `message_name`: Concrete CAN message name for this node.
- `description`, `priority`, `period_ms`, `byte_order`: Optional per-instance overrides.
- `id_override`: Optional manual CAN ID (`0x...`) for this instance.
- `canonical_prefix`: Optional dotted prefix (e.g., `"inv.fl"`) prepended to any template signal that declares a `canonical` ID (producing e.g. `"inv.fl.actual_speed"`). Signals without `canonical` remain untagged.

## G4 CAN bootloader

`external_nodes/BOOTLOADER.json` and `nodes/BL_*.json` are the CAN source of
truth. Regenerate artifacts after changes; see the
[bootloader guide](../../source/bootloader/README.md) for the update flow.

## Fault Configuration
Node-specific faults are defined directly in the node JSON under the `"faults"` key. The library automatically generates bitfield-sync and event messages for fault communication based on these definitions.

### Node Level
- `generate_fault_messages`: Boolean. If true, generates LCD string arrays for the node (usually only true for nodes with displays like the Dashboard).

### Fault Attributes
- `fault_name`: Unique name within the node.
- `min`: Minimum healthy value. Triggers fault if value < min.
- `max`: Maximum healthy value. Triggers fault if value >= max.
- `priority`: Impact of the fault (`warning`, `error`, `fatal`).
- `time_to_latch`: Time in ms the condition must persist before the fault is latched.
- `time_to_unlatch`: Time in ms the condition must be healthy before the fault is cleared.
- `lcd_message`: String text for display on the dashboard or log.
