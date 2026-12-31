//! Lightweight builder for constructing validated SuperDBC databases in code.

use crate::superdbc;
use std::num;

const FLOAT32_BITS: num::NonZeroU64 = num::NonZeroU64::new(32).expect("32 is non-zero");
const DEFAULT_BAUD_RATE: num::NonZeroU64 =
    num::NonZeroU64::new(500_000).expect("500_000 is non-zero");

/// Lightweight builder for constructing a validated SuperDBC database in code without hand-writing JSON.
#[derive(Default)]
pub struct DatabaseBuilder {
    signals: Vec<(String, String, String, Option<String>)>,
}

impl DatabaseBuilder {
    /// Add a 32-bit float signal to the given message with an optional canonical alias.
    pub fn signal(
        mut self,
        message: impl Into<String>,
        name: impl Into<String>,
        unit: impl Into<String>,
        canonical: Option<&str>,
    ) -> Self {
        self.signals.push((
            message.into(),
            name.into(),
            unit.into(),
            canonical.map(str::to_owned),
        ));
        self
    }

    /// Compile the registered signals into a validated SuperDBC database.
    pub fn build(self) -> Result<superdbc::database::Database, superdbc::error::ParseError> {
        let mut by_message: indexmap::IndexMap<String, Vec<(String, String, Option<String>)>> =
            indexmap::IndexMap::new();
        for (message, name, unit, canonical) in self.signals {
            by_message
                .entry(message)
                .or_default()
                .push((name, unit, canonical));
        }

        let mut messages = Vec::with_capacity(by_message.len());
        for (idx, (msg_name, sigs)) in by_message.into_iter().enumerate() {
            let mut compiled_sigs = Vec::with_capacity(sigs.len());
            for (sig_idx, (sig_name, unit, canonical)) in sigs.into_iter().enumerate() {
                compiled_sigs.push(superdbc::model::SignalModel {
                    signal_name: superdbc::model::SignalName::try_from(sig_name).map_err(|e| {
                        superdbc::error::ParseError::definition(&msg_name, e.to_string())
                    })?,
                    description: String::new(),
                    data_type: superdbc::model::DataType::try_from("float").map_err(|e| {
                        superdbc::error::ParseError::definition(&msg_name, e.to_string())
                    })?,
                    raw_type: superdbc::model::RawType::Float32,
                    start_bit: (sig_idx as i64) * 32,
                    bit_length: FLOAT32_BITS,
                    byte_order: superdbc::model::ByteOrder::LittleEndian,
                    scale: 1.0,
                    offset: 0.0,
                    limits: None,
                    unit,
                    choices: None,
                    display_format: None,
                    canonical,
                    fault_priority: None,
                });
            }
            let length_bytes = (compiled_sigs.len() as i64) * 4;
            if length_bytes > 64 {
                return Err(superdbc::error::ParseError::definition(
                    &msg_name,
                    "a message holds at most 16 float32 signals",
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
        superdbc::database::Database::from_document(document)
    }
}
