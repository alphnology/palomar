//! Wall timestamps are replaceable in tests; lifecycle delays use Tokio's monotonic clock.

use std::time::{SystemTime, UNIX_EPOCH};

/// Time seam for service windows and webhook timestamps, independent of HTTP.
pub trait Clock: std::fmt::Debug + Send + Sync {
    fn now_seconds(&self) -> u64;
}

#[derive(Debug)]
pub(crate) struct WallClock;

impl Clock for WallClock {
    fn now_seconds(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }
}
