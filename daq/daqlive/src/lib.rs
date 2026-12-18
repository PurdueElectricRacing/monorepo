//! Live CAN hardware runtime: drivers, single-owner `CanThread`, raw logger,
//! STM32 bootloader, and HIL engine.
pub mod can;
pub mod can_thread;
pub mod connection;
pub mod driver;
pub mod firmware;
pub mod hil;
