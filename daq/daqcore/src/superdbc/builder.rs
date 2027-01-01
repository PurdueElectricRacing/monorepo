//! Lightweight builder for constructing validated SuperDBC databases in code.

use crate::superdbc;
use std::num;

const SLOT_BITS: num::NonZeroU64 = num::NonZeroU64::new(32).expect("32 is non-zero");
const DEFAULT_BAUD_RATE: num::NonZeroU64 =
    num::NonZeroU64::new(500_000).expect("500_000 is non-zero");

enum SignalKind {
    Float32(String),
    Fault(superdbc::message::FaultPriority),
    Enum(indexmap::IndexMap<String, String>),
}

struct BuilderSignal {
    name: String,
    canonical: Option<String>,
    kind: SignalKind,
}

/// Lightweight builder for constructing a validated SuperDBC database in code without hand-writing JSON.
#[derive(Default)]
pub struct DatabaseBuilder {
    by_message: indexmap::IndexMap<String, Vec<BuilderSignal>>,
}

impl DatabaseBuilder {
    fn push(
        mut self,
        message: impl Into<String>,
        name: impl Into<String>,
        canonical: Option<&str>,
        kind: SignalKind,
    ) -> Self {
        self.by_message
            .entry(message.into())
            .or_default()
            .push(BuilderSignal {
                name: name.into(),
                canonical: canonical.map(str::to_owned),
                kind,
            });
        self
    }

    /// Add a 32-bit float signal to the given message with an optional canonical alias.
    pub fn signal(
        self,
        message: impl Into<String>,
        name: impl Into<String>,
        unit: impl Into<String>,
        canonical: Option<&str>,
    ) -> Self {
        self.push(message, name, canonical, SignalKind::Float32(unit.into()))
    }

    /// Add an unsigned integer fault signal with the given severity tier and optional canonical alias.
    pub fn fault_signal(
        self,
        message: impl Into<String>,
        name: impl Into<String>,
        priority: superdbc::message::FaultPriority,
        canonical: Option<&str>,
    ) -> Self {
        self.push(message, name, canonical, SignalKind::Fault(priority))
    }

    /// Add a signed integer enum signal with discrete value labels and optional canonical alias.
    pub fn enum_signal(
        self,
        message: impl Into<String>,
        name: impl Into<String>,
        choices: &[(i32, &str)],
        canonical: Option<&str>,
    ) -> Self {
        let map = choices
            .iter()
            .map(|&(raw, label)| (raw.to_string(), label.to_owned()))
            .collect();
        self.push(message, name, canonical, SignalKind::Enum(map))
    }

    /// Compile the registered signals into a validated SuperDBC database.
    pub fn build(self) -> Result<superdbc::database::Database, superdbc::error::ParseError> {
        superdbc::database::Database::from_document(self.build_document()?)
    }

    /// Build the raw SuperDBC document model for serialization or archiving.
    pub fn build_document(self) -> Result<superdbc::model::Document, superdbc::error::ParseError> {
        let mut messages = Vec::with_capacity(self.by_message.len());
        for (idx, (msg_name, sigs)) in self.by_message.into_iter().enumerate() {
            let mut compiled_sigs = Vec::with_capacity(sigs.len());
            for (sig_idx, sig) in sigs.into_iter().enumerate() {
                let (data_type_str, raw_type, unit, choices, fault_priority) = match sig.kind {
                    SignalKind::Float32(unit) => {
                        ("float", superdbc::model::RawType::Float32, unit, None, None)
                    }
                    SignalKind::Fault(priority) => {
                        let model_priority = match priority {
                            superdbc::message::FaultPriority::Warning => {
                                superdbc::model::SignalExportFaultPriority::Warning
                            }
                            superdbc::message::FaultPriority::Error => {
                                superdbc::model::SignalExportFaultPriority::Error
                            }
                            superdbc::message::FaultPriority::Fatal => {
                                superdbc::model::SignalExportFaultPriority::Fatal
                            }
                        };
                        (
                            "uint32",
                            superdbc::model::RawType::Unsigned,
                            String::new(),
                            None,
                            Some(model_priority),
                        )
                    }
                    SignalKind::Enum(map) => (
                        "int32",
                        superdbc::model::RawType::Signed,
                        String::new(),
                        Some(map),
                        None,
                    ),
                };
                compiled_sigs.push(superdbc::model::SignalModel {
                    signal_name: superdbc::model::SignalName::try_from(sig.name).map_err(|e| {
                        superdbc::error::ParseError::definition(&msg_name, e.to_string())
                    })?,
                    description: String::new(),
                    data_type: superdbc::model::DataType::try_from(data_type_str).map_err(|e| {
                        superdbc::error::ParseError::definition(&msg_name, e.to_string())
                    })?,
                    raw_type,
                    start_bit: (sig_idx as i64) * 32,
                    bit_length: SLOT_BITS,
                    byte_order: superdbc::model::ByteOrder::LittleEndian,
                    scale: 1.0,
                    offset: 0.0,
                    limits: None,
                    unit,
                    choices,
                    display_format: None,
                    canonical: sig.canonical,
                    fault_priority,
                });
            }
            let length_bytes = (compiled_sigs.len() as i64) * 4;
            if length_bytes > 64 {
                return Err(superdbc::error::ParseError::definition(
                    &msg_name,
                    "a message holds at most 16 signals",
                ));
            }
            messages.push(superdbc::model::MessageModel {
                id: 100 + idx as i64,
                is_extended_id: false,
                message_name: superdbc::model::MessageName::try_from(msg_name.clone()).map_err(
                    |e| superdbc::error::ParseError::definition(&msg_name, e.to_string()),
                )?,
                transmitter: superdbc::model::Transmitter::try_from("TEST").map_err(|e| {
                    superdbc::error::ParseError::definition(&msg_name, e.to_string())
                })?,
                receivers: Vec::new(),
                length_bytes,
                nominal_period_ms: num::NonZeroU64::new(100),
                priority: 1,
                description: String::new(),
                signals: compiled_sigs,
            });
        }

        let mut buses = indexmap::IndexMap::new();
        buses.insert(
            superdbc::model::SuperDbcExportBusesKey::try_from("VCAN")
                .map_err(|e| superdbc::error::ParseError::definition("VCAN", e.to_string()))?,
            superdbc::model::BusExport {
                bus_id: 0,
                baud_rate: DEFAULT_BAUD_RATE,
                nodes: vec![superdbc::model::NodeExport {
                    name: superdbc::model::Name::try_from("TEST").map_err(|e| {
                        superdbc::error::ParseError::definition("VCAN", e.to_string())
                    })?,
                    is_external: false,
                }],
                messages,
            },
        );

        let document = superdbc::model::Document {
            content_hash: superdbc::model::ContentHash::try_from("0".repeat(64))
                .map_err(|e| superdbc::error::ParseError::definition("document", e.to_string()))?,
            versions: superdbc::model::VersionsExport {
                schema_version: superdbc::model::SchemaVersion::try_from(
                    superdbc::model::SCHEMA_VERSION,
                )
                .map_err(|e| superdbc::error::ParseError::definition("document", e.to_string()))?,
                hash: superdbc::model::Hash::try_from("0000000").map_err(|e| {
                    superdbc::error::ParseError::definition("document", e.to_string())
                })?,
            },
            buses,
        };
        Ok(document)
    }
}
