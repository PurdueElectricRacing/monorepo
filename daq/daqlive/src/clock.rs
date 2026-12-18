use std::time;

/// Read the current time from the host OS wall-clock.
pub fn now() -> daqcore::time::Time {
    let ms = match time::SystemTime::now().duration_since(time::UNIX_EPOCH) {
        Ok(d) => d.as_millis().min(i64::MAX as u128) as i64,
        Err(e) => -(e.duration().as_millis().min(i64::MAX as u128) as i64),
    };
    daqcore::time::Time::from_unix_millis(ms)
}
