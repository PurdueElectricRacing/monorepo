//! Loading, validating, and looking up definitions across all buses in one object.

use crate::{frame, superdbc};
use std::{collections::HashMap, num};

/// An owned, validated SuperDBC database containing all of its buses.
///
/// Load a replacement database when switching artifacts at runtime. Only the
/// compiled SuperDBC schema version is supported; decoded results own their data
/// and remain usable after the database that produced them is dropped.
#[derive(Debug, Clone)]
pub struct Database {
    content_hash: String,
    version_hash: String,
    schema_version: String,
    buses: Vec<Bus>,
    bus_names: HashMap<String, usize>,
    bus_ids: HashMap<u8, usize>,
    message_index: HashMap<superdbc::message::MessageKey, (usize, usize)>,
    message_names: HashMap<String, (usize, usize)>,
    signal_by_raw_name: HashMap<String, (usize, usize, usize)>,
    canonical_to_raw: HashMap<String, String>,
}

impl Database {
    /// Parse and compile a complete SuperDBC JSON document from UTF-8 text in memory.
    ///
    /// Use this for downloaded, embedded, or caller-read artifacts. The database owns all
    /// metadata and retains no reference to `json`.
    ///
    /// # Errors
    ///
    /// Returns `ParseError::InvalidJson` for deserialization failures,
    /// `ParseError::UnsupportedSchemaVersion` for a different schema version,
    /// or `ParseError::InvalidDefinition` for invalid metadata or wire layouts.
    pub fn from_json(json: &str) -> Result<Self, superdbc::error::ParseError> {
        Self::from_json_bytes(json.as_bytes())
    }

    /// Parse and compile a complete SuperDBC JSON document from raw UTF-8 bytes in memory.
    ///
    /// # Errors
    ///
    /// Returns `ParseError::InvalidJson` for UTF-8 or deserialization failures,
    /// `ParseError::UnsupportedSchemaVersion` for a different schema version,
    /// or `ParseError::InvalidDefinition` for invalid metadata or wire layouts.
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, superdbc::error::ParseError> {
        // Probe the version before deserializing the full document.
        // Deserialize from the original bytes to retain bus order.
        let probe: superdbc::model::VersionProbe = serde_json::from_slice(bytes)?;

        if probe.versions.schema_version != superdbc::model::SCHEMA_VERSION {
            return Err(superdbc::error::ParseError::UnsupportedSchemaVersion {
                found: probe.versions.schema_version,
            });
        }

        let document: superdbc::model::Document = serde_json::from_slice(bytes)?;
        Self::from_document(document)
    }

    /// Start building a minimal validated SuperDBC database in code.
    pub fn builder() -> DatabaseBuilder {
        DatabaseBuilder::default()
    }

    fn from_document(
        document: superdbc::model::Document,
    ) -> Result<Self, superdbc::error::ParseError> {
        // Keep definitions in document order; indexes point into the owned vectors
        // so fast lookups do not require duplicate definitions or shared ownership.
        let mut buses = Vec::with_capacity(document.buses.len());
        let mut bus_names = HashMap::with_capacity(document.buses.len());
        let mut bus_ids = HashMap::with_capacity(document.buses.len());
        let mut message_index = HashMap::new();
        let mut message_names = HashMap::new();
        let mut signal_by_raw_name = HashMap::new();
        let mut canonical_to_raw = HashMap::new();

        for (name, model) in document.buses {
            let name: String = name.into();
            let context = format!("bus {name:?}");
            superdbc::message::nonempty(&name, &context, "bus name")?;
            let bus_id: u8 = superdbc::model::narrow(model.bus_id, &context, "bus_id")?;

            if bus_id > 7 {
                return Err(superdbc::error::ParseError::definition(
                    &context,
                    "bus_id must be 0..=7",
                ));
            }

            let bus_index = buses.len();

            if bus_ids.insert(bus_id, bus_index).is_some() {
                return Err(superdbc::error::ParseError::definition(
                    &context,
                    "duplicate bus_id",
                ));
            }

            bus_names.insert(name.clone(), bus_index);
            let mut nodes = Vec::with_capacity(model.nodes.len());

            for node in model.nodes {
                superdbc::message::nonempty(&node.name, &context, "node name")?;
                nodes.push(Node {
                    name: node.name.into(),
                    is_external: node.is_external,
                });
            }

            let mut messages = Vec::with_capacity(model.messages.len());
            let mut identities = HashMap::with_capacity(model.messages.len());

            for message in model.messages {
                let message_context = format!("{context} / message {:?}", message.message_name);
                let message =
                    superdbc::message::Message::compile(bus_id, message, &message_context)?;
                let message_position = messages.len();

                // Message names are globally unique across all buses so bus-agnostic
                // "msg.sig" keys remain unambiguous across bus topology changes.
                if message_names
                    .insert(message.name().to_string(), (bus_index, message_position))
                    .is_some()
                {
                    return Err(superdbc::error::ParseError::definition(
                        message_context,
                        "duplicate message name",
                    ));
                }

                if identities
                    .insert(message.identity(), message_position)
                    .is_some()
                {
                    return Err(superdbc::error::ParseError::definition(
                        message_context,
                        "duplicate CAN identity",
                    ));
                }

                for (signal_position, signal) in message.signals().iter().enumerate() {
                    let raw_name = format!("{}.{}", message.name(), signal.name());
                    signal_by_raw_name.insert(
                        raw_name.clone(),
                        (bus_index, message_position, signal_position),
                    );

                    if let Some(canonical) = signal.canonical() {
                        canonical_to_raw.insert(canonical.to_string(), raw_name);
                    }
                }

                // A CAN identity is unique only within its bus. The global index
                // includes the bus ID to avoid collisions across networks.
                message_index.insert(message.key(), (bus_index, message_position));
                messages.push(message);
            }

            buses.push(Bus {
                name,
                bus_id,
                baud_rate: model.baud_rate.get(),
                nodes,
                messages,
                message_index: identities,
            });
        }

        // Hashes are metadata supplied by the generator, not load-time checks.
        Ok(Self {
            content_hash: document.content_hash.into(),
            version_hash: document.versions.hash.into(),
            schema_version: document.versions.schema_version.to_string(),
            buses,
            bus_names,
            bus_ids,
            message_index,
            message_names,
            signal_by_raw_name,
            canonical_to_raw,
        })
    }

    /// Return the artifact's content-hash metadata, exactly as supplied.
    pub fn content_hash(&self) -> &str {
        &self.content_hash
    }

    /// Return `versions.hash`, the artifact version metadata supplied by canpiler.
    pub fn version_hash(&self) -> &str {
        &self.version_hash
    }

    /// Return the format version used to interpret this artifact.
    pub fn schema_version(&self) -> &str {
        &self.schema_version
    }

    /// Borrow all buses in JSON declaration order, without cloning their definitions.
    pub fn buses(&self) -> &[Bus] {
        &self.buses
    }

    /// Look up a bus by its exact, case-sensitive name; return `None` if absent.
    pub fn bus(&self, name: &str) -> Option<&Bus> {
        self.bus_names.get(name).map(|&index| &self.buses[index])
    }

    /// Look up a bus by its numeric ID; return `None` if absent.
    pub fn bus_by_id(&self, bus_id: u8) -> Option<&Bus> {
        self.bus_ids.get(&bus_id).map(|&index| &self.buses[index])
    }

    /// Iterate over borrowed messages in bus declaration order, then message declaration order.
    pub fn messages(&self) -> impl Iterator<Item = &superdbc::message::Message> {
        self.buses.iter().flat_map(|bus| &bus.messages)
    }

    /// Look up a message using both its bus ID and CAN identity.
    pub fn message(
        &self,
        bus_id: u8,
        identity: frame::CanIdentity,
    ) -> Option<&superdbc::message::Message> {
        self.message_by_key(superdbc::message::MessageKey { bus_id, identity })
    }

    /// Resolve a complete key from a decoded message or retained UI selection.
    /// Returns `None` if this database lacks the key.
    pub fn message_by_key(
        &self,
        key: superdbc::message::MessageKey,
    ) -> Option<&superdbc::message::Message> {
        self.message_index
            .get(&key)
            .map(|&(bus, message)| &self.buses[bus].messages[message])
    }

    /// Look up a message by its globally unique name without specifying a bus.
    pub fn message_by_name(&self, name: &str) -> Option<&superdbc::message::Message> {
        self.message_names
            .get(name)
            .map(|&(bus, message)| &self.buses[bus].messages[message])
    }

    /// Look up a signal definition by its bus-agnostic `"msg.sig"` wire name.
    pub fn signal_by_raw_name(
        &self,
        raw_name: &str,
    ) -> Option<&superdbc::message::SignalDefinition> {
        self.signal_by_raw_name
            .get(raw_name)
            .map(|&(bus, message, signal)| &self.buses[bus].messages[message].signals[signal])
    }

    /// Resolve a canonical signal ID to its bus-agnostic `"msg.sig"` wire name.
    pub fn resolve_canonical(&self, canonical: &str) -> Option<&str> {
        self.canonical_to_raw.get(canonical).map(String::as_str)
    }

    /// Look up a signal definition by its vehicle-wide canonical ID.
    pub fn signal_by_canonical(
        &self,
        canonical: &str,
    ) -> Option<&superdbc::message::SignalDefinition> {
        let raw_name = self.resolve_canonical(canonical)?;
        self.signal_by_raw_name(raw_name)
    }

    /// Iterate over all `(canonical, "msg.sig")` mappings present in this database.
    pub fn canonical_signals(&self) -> impl Iterator<Item = (&str, &str)> {
        self.canonical_to_raw
            .iter()
            .map(|(canonical, raw_name)| (canonical.as_str(), raw_name.as_str()))
    }

    /// Look up and decode a frame on the specified bus into an owned result.
    ///
    /// `identity` is an 11-bit or 29-bit CAN identifier. `data` must contain
    /// at least the message's declared length and at most eight bytes; trailing
    /// padding is ignored. Scaling and offset are applied to physical values,
    /// while exact raw integers are retained. Non-finite telemetry is accepted.
    /// See `Message::decode` for the numeric and ownership semantics.
    ///
    /// # Errors
    ///
    /// Returns `DecodeError::UnknownBus`, `DecodeError::UnknownMessage`, or
    /// `DecodeError::InvalidPayloadLength`. JSON errors occur only at load time.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use std::error;
    ///
    /// # fn main() -> Result<(), Box<dyn error::Error>> {
    /// let json = "{}";
    /// let database = daqcore::superdbc::database::Database::from_json(json)?;
    /// let identity: daqcore::frame::CanIdentity = 0x123;
    /// if let Some(message) = database.message(0, identity) {
    ///     let payload = vec![0; usize::from(message.length_bytes())];
    ///     let decoded = database.decode(0, identity, &payload)?;
    ///     for (name, value) in decoded.iter() {
    ///         println!("{name}: {} ({:?})", value.physical(), value.raw());
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn decode(
        &self,
        bus_id: u8,
        identity: frame::CanIdentity,
        data: &[u8],
    ) -> Result<superdbc::decode::DecodedMessage, superdbc::error::DecodeError> {
        self.bus_by_id(bus_id)
            .ok_or(superdbc::error::DecodeError::UnknownBus { bus_id })?
            .decode(identity, data)
    }

    /// Look up a message on a bus and encode named physical values.
    ///
    /// Each signal must appear exactly once, in any order. Applies inverse
    /// scaling `(physical - offset) / scale`, rounds integer values with ties
    /// away from zero, and returns the declared payload length. Values are never
    /// clamped; physical limits are presentation metadata. For exact large
    /// integers that `f64` cannot represent, use `encode_raw`.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown bus or message, unknown/duplicate/missing
    /// signals, non-finite values, or values outside the wire representation.
    /// See `Message::encode` for the conversion details.
    pub fn encode(
        &self,
        bus_id: u8,
        identity: frame::CanIdentity,
        values: &[(&str, f64)],
    ) -> Result<Vec<u8>, superdbc::error::EncodeError> {
        self.bus_by_id(bus_id)
            .ok_or(superdbc::error::EncodeError::UnknownBus { bus_id })?
            .encode(identity, values)
    }

    /// Look up a message on a bus and encode exact, unscaled wire values.
    ///
    /// No scaling or offset is applied. Use this for exact integer counters,
    /// bitfields, or test payloads. Each signal must appear exactly once, in any
    /// order, as an integer or Float32 matching its definition. The result has
    /// the message's declared payload length; physical limits are not enforced.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown bus or message, unknown/duplicate/missing
    /// signals, mismatched raw types, out-of-range integers, or non-finite Float32
    /// values. See `Message::encode_raw` for details.
    pub fn encode_raw(
        &self,
        bus_id: u8,
        identity: frame::CanIdentity,
        values: &[(&str, superdbc::message::RawValue)],
    ) -> Result<Vec<u8>, superdbc::error::EncodeError> {
        self.bus_by_id(bus_id)
            .ok_or(superdbc::error::EncodeError::UnknownBus { bus_id })?
            .encode_raw(identity, values)
    }
}

/// Definitions and metadata for one bus, borrowed from a `Database`.
///
/// Use its lookup and codec methods when the bus is already known, so callers
/// only need to supply the CAN identity rather than repeating the bus ID.
#[derive(Debug, Clone)]
pub struct Bus {
    name: String,
    bus_id: u8,
    baud_rate: u64,
    nodes: Vec<Node>,
    messages: Vec<superdbc::message::Message>,
    message_index: HashMap<frame::CanIdentity, usize>,
}

/// A node declared on a bus, including nodes supplied by external systems.
#[derive(Debug, Clone)]
pub struct Node {
    /// Node name as declared in the artifact.
    pub name: String,
    /// Whether the node is external to the generated firmware system.
    pub is_external: bool,
}

impl Bus {
    /// Return the bus name as declared in the artifact.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Return the numeric bus ID (0 through 7) used in message lookup keys.
    pub fn bus_id(&self) -> u8 {
        self.bus_id
    }

    /// Return the declared CAN bitrate in bits per second; this does not configure hardware.
    pub fn baud_rate(&self) -> u64 {
        self.baud_rate
    }

    /// Borrow the declared nodes in artifact order.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// Borrow all message definitions on this bus in declaration order.
    pub fn messages(&self) -> &[superdbc::message::Message] {
        &self.messages
    }

    /// Look up a message on this bus by its 11-bit or 29-bit CAN identifier.
    ///
    /// Returns `None` if absent. Each numeric ID appears at most once per bus.
    pub fn message(&self, identity: frame::CanIdentity) -> Option<&superdbc::message::Message> {
        self.message_index
            .get(&identity)
            .map(|&index| &self.messages[index])
    }

    /// Decode a frame on this bus, returning owned names and signal values.
    ///
    /// Accepts the declared payload length through eight bytes and ignores
    /// padding. See `Message::decode` for scaling and raw-value semantics.
    ///
    /// # Errors
    ///
    /// Returns `DecodeError::UnknownMessage` if this bus lacks the identity,
    /// or `DecodeError::InvalidPayloadLength` for a short or oversized payload.
    pub fn decode(
        &self,
        identity: frame::CanIdentity,
        data: &[u8],
    ) -> Result<superdbc::decode::DecodedMessage, superdbc::error::DecodeError> {
        self.message(identity)
            .ok_or(superdbc::error::DecodeError::UnknownMessage {
                key: superdbc::message::MessageKey {
                    bus_id: self.bus_id,
                    identity,
                },
            })?
            .decode(data)
    }

    /// Encode named physical values for a message on this bus.
    ///
    /// Applies inverse scaling and offset, with integer rounding. Supply every
    /// signal exactly once, in any order; the result has the declared payload
    /// length. See `Message::encode` for precision and range details.
    ///
    /// # Errors
    ///
    /// Returns `EncodeError::UnknownMessage` if absent, or an encoding error
    /// for invalid signal names, completeness, or numeric values.
    pub fn encode(
        &self,
        identity: frame::CanIdentity,
        values: &[(&str, f64)],
    ) -> Result<Vec<u8>, superdbc::error::EncodeError> {
        self.resolve_encoder(identity)?.encode(values)
    }

    /// Encode exact raw integers or finite Float32 values for a message on this bus.
    ///
    /// Bypasses scaling and offset. Supply every signal exactly once, in any
    /// order; the result has the declared payload length. See
    /// `Message::encode_raw` for type and range requirements.
    ///
    /// # Errors
    ///
    /// Returns `EncodeError::UnknownMessage` if absent, or an encoding error
    /// for invalid signal names, completeness, raw types, or values.
    pub fn encode_raw(
        &self,
        identity: frame::CanIdentity,
        values: &[(&str, superdbc::message::RawValue)],
    ) -> Result<Vec<u8>, superdbc::error::EncodeError> {
        self.resolve_encoder(identity)?.encode_raw(values)
    }

    fn resolve_encoder(
        &self,
        identity: frame::CanIdentity,
    ) -> Result<&superdbc::message::Message, superdbc::error::EncodeError> {
        self.message(identity)
            .ok_or(superdbc::error::EncodeError::UnknownMessage {
                key: superdbc::message::MessageKey {
                    bus_id: self.bus_id,
                    identity,
                },
            })
    }
}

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
    pub fn build(self) -> Result<Database, superdbc::error::ParseError> {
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
        Database::from_document(document)
    }
}
