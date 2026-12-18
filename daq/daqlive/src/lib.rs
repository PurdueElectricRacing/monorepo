pub mod can;
pub mod can_thread;
pub mod connection;
pub mod driver;
pub mod firmware;
pub mod hil;

/// Read the host OS wall-clock as a [`daqcore::time::Time`].
pub fn now() -> daqcore::time::Time {
    let ms = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_millis().min(i64::MAX as u128) as i64,
        Err(e) => -(e.duration().as_millis().min(i64::MAX as u128) as i64),
    };
    daqcore::time::Time::from_unix_millis(ms)
}
