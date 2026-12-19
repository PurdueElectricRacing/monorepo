"""
test_compiler.py

Author: Irving Wang (irvingw@purdue.edu)
"""

import json

import pytest
from pydantic import ValidationError

from canpiler.pipeline.compiler import (
    CanCompilationError,
    assemble_source,
    compile_message,
    compile_source,
)
from canpiler.pipeline.linker import link_can
from canpiler.superdbc.generator import generate_superdbc
from canpiler.superdbc.models import superdbc_json_schema
from core.declarations import (
    BusAttachmentDeclaration,
    BusDeclaration,
    CanDeclarations,
    CommonMessageDeclaration,
    CommonMessageReference,
    CustomTypeDeclaration,
    MessageDeclaration,
    NodeDeclaration,
    SignalDeclaration,
)


def test_reserved_enum_suffix_rejected() -> None:
    message = MessageDeclaration(
        message_name="reserved_suffix_message",
        description="signal name uses reserved suffix",
        priority=1,
        signals=[SignalDeclaration(signal_name="mode_enum", data_type="uint8_t")],
    )

    with pytest.raises(ValueError, match="_enum"):
        compile_message(declaration=message, is_extended=False, custom_types={})


def test_compiles_message() -> None:
    message = MessageDeclaration(
        message_name="good_message",
        description="valid test message",
        priority=1,
        signals=[
            SignalDeclaration(
                signal_name="state",
                data_type="uint8_t",
            ),
            SignalDeclaration(
                signal_name="value",
                data_type="uint16_t",
            ),
        ],
    )
    compiled_message = compile_message(
        declaration=message,
        is_extended=False,
        custom_types={},
    )

    assert compiled_message.dlc == 3
    assert [signal.signal_name for signal in compiled_message.signals] == [
        "state",
        "value",
    ]
    assert [signal.data_type for signal in compiled_message.signals] == [
        "uint8_t",
        "uint16_t",
    ]
    assert [signal.length for signal in compiled_message.signals] == [8, 16]
    assert [signal.bit_offset for signal in compiled_message.signals] == [0, 8]


def test_oversized_message() -> None:
    message = MessageDeclaration(
        message_name="big_message",
        description="should fail with oversized message",
        priority=1,
        signals=[
            SignalDeclaration(
                signal_name="state",
                data_type="uint64_t",
            ),
            SignalDeclaration(
                signal_name="value",
                data_type="uint32_t",
            ),
        ],
    )

    with pytest.raises(ValueError):
        compile_message(
            declaration=message,
            is_extended=False,
            custom_types={},
        )

def test_unknown_signal_type() -> None:
    message = MessageDeclaration(
        message_name="bad_type_message",
        description="contains an unknown signal type",
        priority=1,
        signals=[
            SignalDeclaration(
                signal_name="value",
                data_type="uint24_t",
            ),
        ],
    )

    with pytest.raises(ValueError):
        compile_message(
            declaration=message,
            is_extended=False,
            custom_types={},
        )

def test_override_out_of_range() -> None:
    message = MessageDeclaration(
        message_name="bad_id_message",
        description="uses an invalid standard CAN ID",
        priority=1,
        id_override="0x800",
        signals=[],
    )

    with pytest.raises(ValueError):
        compile_message(
            declaration=message,
            is_extended=False,
            custom_types={},
        )

@pytest.mark.parametrize("base_type", ["float", "uint8_t", "int8_t"])
@pytest.mark.parametrize("custom", [False, True])
def test_resolved_signal_semantics(base_type, custom):
    from core.declarations import CustomTypeDeclaration

    types = {"test_t": CustomTypeDeclaration(name="test_t", base_type=base_type)} if custom else {}
    data_type = "test_t" if custom else base_type
    bad_length = 16 if base_type == "float" else 2
    # Unsigned two-bit enums allow four values, signed allow two nonnegative values.
    choices = [] if base_type == "float" else [str(i) for i in range(5)]
    message = MessageDeclaration(
        message_name="invalid", description="", priority=0,
        signals=[SignalDeclaration(
            signal_name="value", data_type=data_type, length=bad_length, choices=choices,
        )],
    )
    with pytest.raises(ValueError, match="Signal 'value'.*message 'invalid'"):
        compile_message(message, False, types)


@pytest.mark.parametrize("base_type,length,labels", [
    ("uint8_t", 2, 4), ("int8_t", 2, 2),
])
def test_enum_capacity_boundary(base_type, length, labels):
    def custom(count):
        return CustomTypeDeclaration(name="test_t", base_type=base_type,
                                     choices=[{"name": str(i), "value": i} for i in range(count)])
    def message(choices=None):
        kwargs = {} if choices is None else {"choices": choices}
        return MessageDeclaration(
            message_name="test", description="", priority=0,
            signals=[SignalDeclaration(signal_name="value", data_type="test_t", length=length, **kwargs)],
        )
    compile_message(message(), False, {"test_t": custom(labels)})
    types = {"test_t": custom(labels + 1)}
    with pytest.raises(ValueError, match="enum values do not fit"):
        compile_message(message(), False, types)
    with pytest.raises(ValueError, match="cannot override"):
        compile_message(message(["override"]), False, types)
    with pytest.raises(ValueError, match="enum values do not fit"):
        compile_message(message([]), False, types)


def test_enum_limits_inferred():
    types = {"test_t": CustomTypeDeclaration(name="test_t", base_type="uint8_t",
                                             choices=[{"name": "A", "value": 2}, {"name": "B", "value": 7}])}
    message = MessageDeclaration(
        message_name="test", description="", priority=0,
        signals=[
            SignalDeclaration(signal_name="custom", data_type="test_t"),
            SignalDeclaration(signal_name="inline", data_type="uint8_t", choices=["A", "B", "C"]),
            SignalDeclaration(signal_name="explicit", data_type="uint8_t", choices=["A", "B"], min=0, max=5),
            SignalDeclaration(signal_name="plain", data_type="uint8_t"),
        ],
    )
    limits = [(signal.min, signal.max) for signal in compile_message(message, False, types).signals]
    assert limits == [(2, 7), (0, 2), (0, 5), (None, None)]


def test_float_enum_rejected():
    with pytest.raises(ValueError, match="float cannot have enum choices"):
        CustomTypeDeclaration(name="test_t", base_type="float",
                              choices=[{"name": "invalid", "value": 0}])
    message = MessageDeclaration(
        message_name="test", description="", priority=0,
        signals=[SignalDeclaration(signal_name="value", data_type="float", choices=["invalid"])],
    )
    with pytest.raises(ValueError, match="float requires 32 bits and no choices"):
        compile_message(message, False, {})


@pytest.mark.parametrize("byte_order,offsets,orders", [
    ("little_endian", [0, 8, 24], ["little_endian"] * 3),
    ("big_endian", [0, 15, 24], ["little_endian", "big_endian", "little_endian"]),
])
def test_mixed_width_bit_placement(byte_order, offsets, orders):
    message = MessageDeclaration(
        message_name="mixed", description="", priority=0, byte_order=byte_order,
        signals=[
            SignalDeclaration(signal_name="first", data_type="uint8_t"),
            SignalDeclaration(signal_name="middle", data_type="int16_t"),
            SignalDeclaration(signal_name="last", data_type="uint8_t"),
        ],
    )
    compiled = compile_message(message, False, {})
    assert compiled.dlc == 4
    assert [signal.bit_shift for signal in compiled.signals] == [0, 8, 24]
    assert [signal.bit_offset for signal in compiled.signals] == offsets
    assert [signal.byte_order for signal in compiled.signals] == orders
    assert [signal.mask for signal in compiled.signals] == [0xFF, 0xFFFF, 0xFF]
    assert [signal.is_signed for signal in compiled.signals] == [False, True, False]


@pytest.mark.parametrize("prefix_bits,value_bits", [(1, 16), (0, 24)])
def test_big_endian_invalid_placement(prefix_bits, value_bits):
    signals = [SignalDeclaration(signal_name="value", data_type="uint32_t", length=value_bits)]
    if prefix_bits:
        signals.insert(0, SignalDeclaration(signal_name="prefix", data_type="bool"))
    message = MessageDeclaration(
        message_name="bad_layout", description="", priority=0,
        byte_order="big_endian", signals=signals,
    )
    with pytest.raises(ValueError, match="Signal 'value'.*must be byte-aligned"):
        compile_message(message, False, {})


def _test_bus(name: str = "VCAN", bus_id: int = 0) -> BusDeclaration:
    return BusDeclaration(
        name=name,
        bus_id=bus_id,
        baud_rate=500000,
        is_extended_id=False,
        host_fault_library=False,
    )


def test_canonical_opt_in_and_validation() -> None:
    message = MessageDeclaration(
        message_name="pack_status",
        description="HV pack status",
        priority=4,
        period_ms=500,
        signals=[
            SignalDeclaration(
                signal_name="voltage",
                data_type="uint16_t",
                canonical="hv.pack_voltage",
            ),
            SignalDeclaration(
                signal_name="raw_counter",
                data_type="uint8_t",
            ),
        ],
    )
    compiled = compile_message(message, False, {})
    assert [s.canonical for s in compiled.signals] == ["hv.pack_voltage", None]

    with pytest.raises(ValidationError):
        SignalDeclaration.model_validate(
            {"signal_name": "v", "data_type": "uint8_t", "canonical": None}
        )

    for bad in ("", "Inv.Upper", "inv..speed", ".inv.speed", "inv.speed.", "inv speed"):
        with pytest.raises(ValidationError):
            SignalDeclaration(signal_name="v", data_type="uint8_t", canonical=bad)
        with pytest.raises(ValidationError):
            CommonMessageReference(
                common_message="amk_crit",
                message_name="INVA_CRIT",
                canonical_prefix=bad,
            )


def test_common_message_canonical_prefix_expansion() -> None:
    template = CommonMessageDeclaration(
        name="amk_crit",
        description="Inverter critical status",
        priority=1,
        period_ms=15,
        signals=[
            SignalDeclaration(
                signal_name="actual_speed",
                data_type="int16_t",
                canonical="actual_speed",
            ),
            SignalDeclaration(
                signal_name="status_raw",
                data_type="uint16_t",
            ),
        ],
    )
    node = NodeDeclaration(
        node_name="INV",
        fault_library_enabled=False,
        busses={
            "MCAN": BusAttachmentDeclaration(
                peripheral="FDCAN1",
                tx=[
                    CommonMessageReference(
                        common_message="amk_crit",
                        message_name="INVA_CRIT",
                        canonical_prefix="inv.fl",
                    ),
                    CommonMessageReference(
                        common_message="amk_crit",
                        message_name="INVB_CRIT",
                        canonical_prefix="inv.fr",
                    ),
                ],
            )
        },
    )
    declarations = CanDeclarations(
        buses={"MCAN": _test_bus("MCAN", 1)},
        custom_types={},
        internal_nodes=[node],
        external_nodes=[],
        common_messages={"amk_crit": template},
    )
    compiled = compile_source(assemble_source(declarations, ()))
    by_msg = {
        tx.message.message_name: [s.canonical for s in tx.message.signals]
        for tx in compiled.tx_messages
    }
    assert by_msg == {
        "INVA_CRIT": ["inv.fl.actual_speed", None],
        "INVB_CRIT": ["inv.fr.actual_speed", None],
    }


def test_duplicate_canonical_id_rejected_across_buses() -> None:
    node_a = NodeDeclaration(
        node_name="NODE_A",
        fault_library_enabled=False,
        busses={
            "VCAN": BusAttachmentDeclaration(
                peripheral="FDCAN1",
                tx=[
                    MessageDeclaration(
                        message_name="msg_a",
                        description="",
                        priority=4,
                        period_ms=500,
                        signals=[
                            SignalDeclaration(
                                signal_name="sig_a",
                                data_type="uint16_t",
                                canonical="hv.pack_voltage",
                            )
                        ],
                    )
                ],
            )
        },
    )
    node_b = NodeDeclaration(
        node_name="NODE_B",
        fault_library_enabled=False,
        busses={
            "MCAN": BusAttachmentDeclaration(
                peripheral="FDCAN2",
                tx=[
                    MessageDeclaration(
                        message_name="msg_b",
                        description="",
                        priority=4,
                        period_ms=500,
                        signals=[
                            SignalDeclaration(
                                signal_name="sig_b",
                                data_type="uint16_t",
                                canonical="hv.pack_voltage",
                            )
                        ],
                    )
                ],
            )
        },
    )
    declarations = CanDeclarations(
        buses={"VCAN": _test_bus("VCAN", 0), "MCAN": _test_bus("MCAN", 1)},
        custom_types={},
        internal_nodes=[node_a, node_b],
        external_nodes=[],
    )
    with pytest.raises(CanCompilationError, match="duplicate canonical ID 'hv.pack_voltage'"):
        compile_source(assemble_source(declarations, ()))


def test_duplicate_canonical_id_from_unprefixed_common_messages_rejected() -> None:
    template = CommonMessageDeclaration(
        name="amk_crit",
        description="",
        priority=1,
        period_ms=15,
        signals=[
            SignalDeclaration(
                signal_name="actual_speed",
                data_type="int16_t",
                canonical="actual_speed",
            )
        ],
    )
    node = NodeDeclaration(
        node_name="INV",
        fault_library_enabled=False,
        busses={
            "MCAN": BusAttachmentDeclaration(
                peripheral="FDCAN1",
                tx=[
                    CommonMessageReference(
                        common_message="amk_crit",
                        message_name="INVA_CRIT",
                    ),
                    CommonMessageReference(
                        common_message="amk_crit",
                        message_name="INVB_CRIT",
                    ),
                ],
            )
        },
    )
    declarations = CanDeclarations(
        buses={"MCAN": _test_bus("MCAN", 1)},
        custom_types={},
        internal_nodes=[node],
        external_nodes=[],
        common_messages={"amk_crit": template},
    )
    with pytest.raises(CanCompilationError, match="duplicate canonical ID 'actual_speed'"):
        compile_source(assemble_source(declarations, ()))


def test_superdbc_emits_canonical_field() -> None:
    schema = superdbc_json_schema()
    signal_schema = schema["$defs"]["SignalExport"]
    assert "canonical" in signal_schema["properties"]
    assert "canonical" not in signal_schema.get("required", [])

    node = NodeDeclaration(
        node_name="A_BOX",
        fault_library_enabled=False,
        busses={
            "VCAN": BusAttachmentDeclaration(
                peripheral="FDCAN1",
                tx=[
                    MessageDeclaration(
                        message_name="pack_status",
                        description="Pack voltage",
                        priority=4,
                        period_ms=500,
                        signals=[
                            SignalDeclaration(
                                signal_name="voltage",
                                data_type="uint16_t",
                                canonical="hv.pack_voltage",
                            ),
                            SignalDeclaration(
                                signal_name="counter",
                                data_type="uint8_t",
                            ),
                        ],
                    )
                ],
            )
        },
    )
    declarations = CanDeclarations(
        buses={"VCAN": _test_bus("VCAN", 0)},
        custom_types={},
        internal_nodes=[node],
        external_nodes=[],
    )
    linked = link_can(compile_source(assemble_source(declarations, ())))
    artifact = generate_superdbc(linked, "deadbee")
    exported = json.loads(artifact.content)
    signals = {
        sig["signal_name"]: sig["canonical"]
        for sig in exported["buses"]["VCAN"]["messages"][0]["signals"]
    }
    assert signals == {"voltage": "hv.pack_voltage", "counter": None}
