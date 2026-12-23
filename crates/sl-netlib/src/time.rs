//! .NET `DateTime.UtcNow.Ticks` (100ns units since 0001-01-01), used on the wire by Pong.

use std::time::{SystemTime, UNIX_EPOCH};

const UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;

/// Current UTC time in .NET ticks.
#[inline]
pub fn utc_ticks() -> i64 {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    UNIX_EPOCH_TICKS + (d.as_nanos() / 100) as i64
}

/// Current unix timestamp in seconds (`TimeBehaviour.CurrentUnixTimestamp`).
#[inline]
pub fn unix_seconds() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
