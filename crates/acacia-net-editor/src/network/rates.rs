//! The traffic of a game between two captures.

use std::time::Instant;

use super::games::SessionCapture;

/// The traffic counters of one capture and when it was made.
#[derive(Debug)]
pub(super) struct TrafficSample {
    at: Instant,
    play: String,
    received: u64,
    sent: u64,
}

/// Bytes per second each way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Traffic {
    pub(super) received: f64,
    pub(super) sent: f64,
}

impl TrafficSample {
    /// The counters of `capture`, unless the game counts nothing.
    pub(super) fn new(capture: &SessionCapture, at: Instant) -> Option<Self> {
        let stats = capture.inspection.stats.as_ref()?;
        Some(Self {
            at,
            play: capture.play.clone(),
            received: stats.bytes_received,
            sent: stats.bytes_sent,
        })
    }

    /// The traffic between `earlier` and this sample. There is none to tell
    /// when another start of the game counted since, or when no time passed.
    pub(super) fn since(&self, earlier: &Self) -> Option<Traffic> {
        if self.play != earlier.play {
            return None;
        }
        let seconds = self.at.checked_duration_since(earlier.at)?.as_secs_f64();
        if seconds == 0.0 {
            return None;
        }
        Some(Traffic {
            received: self.received.checked_sub(earlier.received)? as f64 / seconds,
            sent: self.sent.checked_sub(earlier.sent)? as f64 / seconds,
        })
    }
}

/// `rate` in the largest unit that leaves at least one before the point.
pub(super) fn bytes_per_second(rate: f64) -> String {
    if rate >= 1_000_000.0 {
        format!("{:.1} MB/s", rate / 1_000_000.0)
    } else if rate >= 1_000.0 {
        format!("{:.1} kB/s", rate / 1_000.0)
    } else {
        format!("{rate:.0} B/s")
    }
}

#[cfg(test)]
#[path = "../tests/network/rates.rs"]
mod tests;
