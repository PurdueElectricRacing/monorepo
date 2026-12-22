"""
compiler.py

Author: Irving Wang (irvingw@purdue.edu)
"""

from __future__ import annotations

import hashlib
from collections.abc import Iterable, Mapping
from decimal import Decimal
from typing import get_args

from core.declarations import (
    ByteOrder,
    CanDeclarations,
    CommonMessageDeclaration,
    CustomTypeDeclaration,
    DisplayFormat,
    EnumChoiceDeclaration,
    MessageDeclaration,
    Number,
    SignalDeclaration,
    TxEntryDeclaration,
)
from core.contributions import DeclarationContribution, RxDeclaration, TxDeclaration
from core.utils import (
    CTYPE_SIZES,
    print_as_error,
    print_as_ok,
    print_as_success,
    print_as_warning,
)
from .models import (
    CanSource,
    CompiledBusAttachment,
    CompiledCan,
    CompiledMessage,
    CompiledNode,
    CompiledRxSubscription,
    CompiledSignal,
    CompiledTxMessage,
    SourceBusAttachment,
    SourceNode,
    frozen_mapping,
)


class CanCompilationError(ValueError):
    pass


def _resolve_tx_entry(
    entry: TxEntryDeclaration,
    common_messages: Mapping[str, CommonMessageDeclaration],
) -> MessageDeclaration:
    """Expand a common message reference into a concrete MessageDeclaration."""
    if isinstance(entry, MessageDeclaration):
        return entry
    template = common_messages.get(entry.common_message)
    if template is None:
        raise ValueError(f"Unknown common message '{entry.common_message}'")
    signals = template.signals
    if entry.canonical_prefix is not None:
        if not any(signal.canonical is not None for signal in template.signals):
            raise ValueError(
                f"canonical_prefix '{entry.canonical_prefix}' set on message "
                f"'{entry.message_name}', but common message "
                f"'{entry.common_message}' has no signals with canonical IDs"
            )
        signals = [
            signal.model_copy(
                update={"canonical": f"{entry.canonical_prefix}.{signal.canonical}"}
            )
            if signal.canonical is not None
            else signal
            for signal in template.signals
        ]
    kwargs: dict[str, object] = {
        "message_name": entry.message_name,
        "description": (
            entry.description
            if entry.description is not None
            else template.description
        ),
        "signals": signals,
        "priority": (
            entry.priority
            if entry.priority is not None
            else template.priority
        ),
        "period_ms": (
            entry.period_ms
            if entry.period_ms is not None
            else template.period_ms
        ),
        "byte_order": (
            entry.byte_order
            if entry.byte_order is not None
            else template.byte_order
        ),
    }
    if entry.id_override is not None:
        kwargs["id_override"] = entry.id_override
    return MessageDeclaration(**kwargs)


def assemble_source(
    declarations: CanDeclarations,
    contributions: Iterable[DeclarationContribution],
) -> CanSource:
    """Combine configured and generated declarations before compilation."""
    custom_types = dict(declarations.custom_types)
    nodes = []
    bus_attachments = []
    tx_messages = []
    rx_subscriptions = []

    for node in declarations.internal_nodes:
        nodes.append(SourceNode(node_name=node.node_name))

        for bus_name, attachment in node.busses.items():
            bus_attachments.append(
                SourceBusAttachment(
                    node_name=node.node_name,
                    bus_name=bus_name,
                    peripheral=attachment.peripheral,
                    accept_all_messages=attachment.accept_all_messages,
                )
            )
            tx_messages.extend(
                TxDeclaration(
                    node.node_name,
                    bus_name,
                    _resolve_tx_entry(entry, declarations.common_messages),
                )
                for entry in attachment.tx
            )
            rx_subscriptions.extend(
                RxDeclaration(node.node_name, bus_name, subscription)
                for subscription in attachment.rx
            )

    for node in declarations.external_nodes:
        nodes.append(
            SourceNode(
                node_name=node.node_name,
                is_external=True,
            )
        )
        if node.busses is not None:
            bus_data_by_name = node.busses
        else:
            assert node.bus_name is not None
            bus_data_by_name = {node.bus_name: node}

        for bus_name, bus_data in bus_data_by_name.items():
            bus_attachments.append(
                SourceBusAttachment(
                    node_name=node.node_name,
                    bus_name=bus_name,
                    peripheral="UNKNOWN",
                )
            )
            tx_messages.extend(
                TxDeclaration(
                    node.node_name,
                    bus_name,
                    _resolve_tx_entry(entry, declarations.common_messages),
                )
                for entry in bus_data.tx
            )
            rx_subscriptions.extend(
                RxDeclaration(node.node_name, bus_name, subscription)
                for subscription in bus_data.rx
            )

    attachment_keys = {
        (attachment.node_name, attachment.bus_name)
        for attachment in bus_attachments
    }

    for contribution in contributions:
        for item in contribution.custom_types:
            declaration = item.declaration
            existing = custom_types.get(declaration.name)
            if item.mode == "add":
                if existing is not None:
                    raise ValueError(f"Custom type '{declaration.name}' already exists")
            elif existing is None:
                raise ValueError(
                    f"Cannot replace unknown custom type '{declaration.name}'"
                )
            elif existing.base_type != declaration.base_type:
                raise ValueError(
                    f"Replacement for custom type '{declaration.name}' changes "
                    f"base type from '{existing.base_type}' to '{declaration.base_type}'"
                )
            custom_types[declaration.name] = declaration

        for item in contribution.tx_messages:
            _validate_target(
                attachment_keys,
                item.node_name,
                item.bus_name,
            )
            tx_messages.append(item)

        for item in contribution.rx_subscriptions:
            _validate_target(
                attachment_keys,
                item.node_name,
                item.bus_name,
            )
            _merge_rx(rx_subscriptions, item)

    return CanSource(
        nodes=tuple(nodes),
        bus_attachments=tuple(bus_attachments),
        tx_messages=tuple(tx_messages),
        rx_subscriptions=tuple(rx_subscriptions),
        bus_definitions=frozen_mapping(declarations.buses),
        custom_types=frozen_mapping(custom_types),
    )


def _validate_target(
    attachment_keys: set[tuple[str, str]],
    node_name: str,
    bus_name: str,
) -> None:
    if (node_name, bus_name) in attachment_keys:
        return

    known_nodes = {name for name, _ in attachment_keys}
    if node_name not in known_nodes:
        raise ValueError(f"Contribution targets unknown node '{node_name}'")

    raise ValueError(f"Node '{node_name}' is not attached to bus '{bus_name}'")


def _merge_rx(
    subscriptions: list[RxDeclaration],
    incoming: RxDeclaration,
) -> None:
    for index, existing in enumerate(subscriptions):
        if (
            existing.node_name == incoming.node_name
            and existing.bus_name == incoming.bus_name
            and existing.subscription.message_name
            == incoming.subscription.message_name
        ):
            subscription = existing.subscription.model_copy(
                update={
                    "callback": (
                        existing.subscription.callback
                        or incoming.subscription.callback
                    )
                }
            )
            subscriptions[index] = RxDeclaration(
                incoming.node_name,
                incoming.bus_name,
                subscription,
            )
            return

    subscriptions.append(incoming)


def compile_source(source: CanSource) -> CompiledCan:
    print("Compiling CAN declarations and performing semantic validation...")
    nodes = []

    for source_node in source.nodes:
        busses = {}

        for source_bus in source.bus_attachments:
            if source_bus.node_name != source_node.node_name:
                continue
            bus = CompiledBusAttachment(
                name=source_bus.bus_name,
                peripheral=source_bus.peripheral,
                accept_all_messages=source_bus.accept_all_messages,
            )
            busses[bus.name] = bus

        nodes.append(
            CompiledNode(
                source_node.node_name,
                frozen_mapping(busses),
                source_node.is_external,
            )
        )
        print_as_ok(f"Compiled {source_node.node_name}")

    tx_messages = []
    issues = []
    seen_canonical: dict[str, str] = {}
    for item in source.tx_messages:
        bus_definition = source.bus_definitions[item.bus_name]
        try:
            message = compile_message(
                item.message,
                bus_definition.is_extended_id,
                source.custom_types,
            )
        except ValueError as error:
            issues.append(
                f"Node '{item.node_name}', bus '{item.bus_name}', "
                f"message '{item.message.message_name}': {error}"
            )
            continue

        for signal in message.signals:
            if signal.canonical is None:
                continue
            location = (
                f"Node '{item.node_name}', bus '{item.bus_name}', "
                f"message '{message.message_name}', signal '{signal.signal_name}'"
            )
            previous = seen_canonical.get(signal.canonical)
            if previous is not None:
                issues.append(
                    f"{location}: duplicate canonical ID '{signal.canonical}' "
                    f"(already assigned to {previous})"
                )
            else:
                seen_canonical[signal.canonical] = location

        _warn_priority_period_convention(
            item.node_name,
            item.bus_name,
            message,
        )
        tx_messages.append(
            CompiledTxMessage(
                node_name=item.node_name,
                bus_name=item.bus_name,
                message=message,
            )
        )

    if issues:
        count = len(issues)
        print_as_warning(
            f"CAN compilation failed with {count} "
            f"{'issue' if count == 1 else 'issues'}:"
        )
        for issue in issues:
            print_as_error(f"  {issue}")

        raise CanCompilationError("; ".join(issues))

    rx_subscriptions = tuple(
        CompiledRxSubscription(
            node_name=item.node_name,
            bus_name=item.bus_name,
            message_name=item.subscription.message_name,
            callback=item.subscription.callback,
        )
        for item in source.rx_subscriptions
    )

    print_as_success("All CAN declarations compiled successfully")

    return CompiledCan(
        tuple(nodes),
        tuple(tx_messages),
        rx_subscriptions,
        frozen_mapping(source.bus_definitions),
        frozen_mapping(source.custom_types),
    )


def infer_display_format(
    base_type: str,
    has_choices: bool,
    scale: Number | None = None,
    offset: Number | None = None,
) -> DisplayFormat | None:
    """Infer physical-value precision while preserving boolean and enum labels."""
    if base_type == "bool" or has_choices:
        return None
    if base_type == "float":
        return "2f"

    places = max(
        0,
        -Decimal(str(scale if scale is not None else 1)).normalize().as_tuple().exponent,
        -Decimal(str(offset if offset is not None else 0)).normalize().as_tuple().exponent,
    )
    display_format = "integer" if places == 0 else f"{places}f"
    if display_format not in get_args(DisplayFormat):
        raise ValueError(
            f"Inferred display format '{display_format}' is not supported; "
            "specify an explicit display_format override"
        )
    return display_format


def _resolve_signal_base_type(
    signal: SignalDeclaration,
    message_name: str,
    custom_types: Mapping[str, CustomTypeDeclaration],
) -> str:
    if signal.data_type in CTYPE_SIZES:
        return signal.data_type
    if signal.data_type in custom_types:
        return custom_types[signal.data_type].base_type
    raise ValueError(
        f"Signal '{signal.signal_name}' in message "
        f"'{message_name}' has unknown type '{signal.data_type}'"
    )


def _resolve_signal_choices(
    signal: SignalDeclaration,
    custom_types: Mapping[str, CustomTypeDeclaration],
) -> list[EnumChoiceDeclaration] | None:
    custom = custom_types.get(signal.data_type)
    if custom and custom.choices:
        if signal.choices:
            raise ValueError(f"Signal '{signal.signal_name}' cannot override common enum choices")
        return custom.choices
    if signal.choices:
        return [EnumChoiceDeclaration(name=name, value=value)
                for value, name in enumerate(signal.choices)]
    return None


def _validate_signal_encoding(
    signal_name: str,
    message_name: str,
    base_type: str,
    length: int,
    choices: list[EnumChoiceDeclaration] | None,
    scale: float | None,
    offset: float | None,
) -> None:
    """Check that every raw enum value fits the signal encoding."""
    if choices and (scale is not None or offset is not None):
        raise ValueError(
            f"Signal '{signal_name}' in message "
            f"'{message_name}': enum signals cannot have scale or offset"
        )
    if base_type == "float":
        if length != 32 or choices:
            raise ValueError(
                f"Signal '{signal_name}' in message "
                f"'{message_name}': float requires 32 bits and no choices"
            )
    elif choices:
        value_bits = length - int(base_type.startswith("int"))
        low = -(1 << value_bits) if base_type.startswith("int") else 0
        high = (1 << value_bits) - 1
        if any(not low <= choice.value <= high for choice in choices):
            raise ValueError(
                f"Signal '{signal_name}' in message "
                f"'{message_name}': enum values do not fit {length}-bit {base_type}"
            )


def _place_signal(
    signal_name: str,
    message_name: str,
    byte_order: ByteOrder,
    length: int,
    bit_shift: int,
) -> tuple[int, ByteOrder]:
    """Convert the sequential packing position to the signal start bit and byte order."""
    if byte_order == "big_endian" and length > 8:
        if bit_shift % 8 != 0 or length not in (16, 32, 64):
            raise ValueError(
                f"Signal '{signal_name}' in big-endian message "
                f"'{message_name}' must be byte-aligned with a "
                "16, 32, or 64-bit length"
            )
        return (bit_shift // 8) * 8 + 7, "big_endian"
    return bit_shift, "little_endian"


def _compile_signal(
    signal: SignalDeclaration,
    message_name: str,
    byte_order: ByteOrder,
    bit_shift: int,
    custom_types: Mapping[str, CustomTypeDeclaration],
) -> CompiledSignal:
    if signal.signal_name.endswith("_enum"):
        raise ValueError(
            f"Signal '{signal.signal_name}' in message '{message_name}' "
            "must not end with '_enum'; this suffix is reserved for "
            "enum-label columns in DAQ CSV exports. Rename the signal."
        )
    base_type = _resolve_signal_base_type(signal, message_name, custom_types)
    length = signal.length or CTYPE_SIZES[base_type]
    choices = _resolve_signal_choices(signal, custom_types)
    _validate_signal_encoding(
        signal.signal_name, message_name, base_type, length, choices,
        signal.scale, signal.offset,
    )
    bit_offset, signal_byte_order = _place_signal(
        signal.signal_name, message_name, byte_order, length, bit_shift,
    )
    signal_min = signal.min
    signal_max = signal.max
    if choices:
        values = []
        for choice in choices:
            values.append(choice.value)
        if signal_min is None:
            signal_min = min(values)
        if signal_max is None:
            signal_max = max(values)
    return CompiledSignal(
        signal_name=signal.signal_name,
        data_type=signal.data_type,
        base_type=base_type,
        description=signal.description,
        length=length,
        unit=signal.unit,
        choices=tuple(choices) if choices else None,
        scale=signal.scale,
        offset=signal.offset,
        min=signal_min,
        max=signal_max,
        byte_order=signal_byte_order,
        bit_offset=bit_offset,
        bit_shift=bit_shift,
        is_signed=base_type.startswith("int"),
        mask=(1 << length) - 1,
        display_format=(
            signal.display_format
            if signal.display_format is not None
            else infer_display_format(base_type, bool(choices), signal.scale, signal.offset)
        ),
        canonical=signal.canonical,
        fault_priority=signal.fault_priority,
    )


def _calculate_message_dlc(message_name: str, bit_length: int) -> int:
    """Validate classic CAN payload size and round up to whole bytes."""
    if bit_length > 64:
        raise ValueError(
            f"Message '{message_name}' exceeds 64 bits (has {bit_length})"
        )
    return (bit_length + 7) // 8


def _resolve_id_override(declaration: MessageDeclaration, is_extended: bool) -> int | None:
    id_override = int(declaration.id_override, 0) if declaration.id_override else None
    limit = 0x1FFFFFFF if is_extended else 0x7FF
    if id_override is not None and id_override > limit:
        raise ValueError(
            f"Message '{declaration.message_name}' override ID {hex(id_override)} "
            f"exceeds {'29' if is_extended else '11'}-bit limit"
        )
    return id_override


def _calculate_layout_hash(signals: Iterable[CompiledSignal]) -> str:
    """Hash the ordered wire layout, excluding display and conversion metadata."""
    layout = "".join(
        f"{signal.signal_name}:{signal.data_type}:"
        f"{signal.bit_shift}:{signal.length};"
        for signal in signals
    )
    return f"0x{hashlib.sha256(layout.encode()).hexdigest()[:16].upper()}"


def compile_message(
    declaration: MessageDeclaration,
    is_extended: bool,
    custom_types: Mapping[str, CustomTypeDeclaration],
) -> CompiledMessage:
    current_offset = 0
    signals = []
    for signal in declaration.signals:
        compiled_signal = _compile_signal(
            signal, declaration.message_name, declaration.byte_order, current_offset, custom_types,
        )
        signals.append(compiled_signal)
        current_offset += compiled_signal.length

    dlc = _calculate_message_dlc(declaration.message_name, current_offset)
    id_override = _resolve_id_override(declaration, is_extended)
    return CompiledMessage(
        message_name=declaration.message_name,
        description=declaration.description,
        signals=tuple(signals),
        priority=declaration.priority,
        period_ms=declaration.period_ms,
        id_override=id_override,
        is_extended=is_extended,
        byte_order=declaration.byte_order,
        dlc=dlc,
        layout_hash=_calculate_layout_hash(signals),
    )


def _warn_priority_period_convention(
    node_name: str,
    bus_name: str,
    msg: CompiledMessage,
) -> None:
    reason = None
    if msg.priority == 0 and msg.period_ms > 0:
        reason = "priority 0 is event-based, but period_ms is positive (use 0 or omit period_ms for event-triggered messages)"
    elif msg.priority in (1, 2) and msg.period_ms == 0:
        reason = f"priority {msg.priority} is periodic by convention, but period_ms is 0 (set a positive period_ms for periodic messages)"
    elif msg.priority == 4 and msg.period_ms <= 200:
        reason = "priority 4 is low-frequency periodic telemetry (<5 Hz), but period_ms is not greater than 200 ms"
    elif msg.priority == 5 and (msg.period_ms == 0 or msg.period_ms >= 200):
        reason = "priority 5 is high-frequency telemetry (>5 Hz), but period_ms is not between 1 and 199 ms"

    if reason:
        print_as_warning(
            f"Node '{node_name}': Bus '{bus_name}': Message '{msg.message_name}' "
            f"violates priority-period convention: priority={msg.priority}, "
            f"period={msg.period_ms} ms. {reason}."
        )
