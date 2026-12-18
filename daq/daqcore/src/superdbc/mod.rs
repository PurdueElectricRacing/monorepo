//! Bus-aware CAN encoding, decoding, and metadata from a SuperDBC artifact.
//!
//! Start with [`database::Database::from_json`] or [`database::Database::from_json_bytes`].
//! Lookups use a bus ID plus a [`crate::frame::CanIdentity`]. Reuse
//! borrowed [`message::Message`] definitions
//! for repeated codec operations; [`decode::DecodedMessage`] results own their
//! contents so they can outlive a database replacement.
//!
//! Physical encoding applies inverse scaling and offset. Raw encoding accepts
//! exact unscaled integers or Float32 values

pub mod database;
pub mod decode;
pub mod encode;
pub mod error;
pub mod message;

mod extract;
mod model;
