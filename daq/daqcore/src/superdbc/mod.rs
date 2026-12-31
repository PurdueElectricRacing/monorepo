//! Bus-aware CAN encoding, decoding, and metadata from a SuperDBC artifact.
//!
//! Start with `Database::from_json` or `Database::from_json_bytes`.
//! Lookups use a bus ID plus a CAN identity. Reuse
//! borrowed message definitions
//! for repeated codec operations; decoded messages own their
//! contents so they can outlive a database replacement.
//!
//! Physical encoding applies inverse scaling and offset. Raw encoding accepts
//! exact unscaled integers or Float32 values

pub mod builder;
pub mod database;
pub mod decode;
pub mod encode;
pub mod error;
pub mod message;

mod extract;
pub mod model;
