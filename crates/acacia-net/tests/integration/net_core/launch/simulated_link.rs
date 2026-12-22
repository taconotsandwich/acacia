//! Round trips over a real transport whose server or client simulates latency.

use super::*;

#[cfg(feature = "quic")]
mod quic;
#[cfg(feature = "websocket")]
mod websocket;

/// The simulated latency in milliseconds, as the launch value has it.
const LATENCY: &str = "60";
/// The least that one simulated side adds to a round trip.
const LEAST: Duration = Duration::from_millis(120);
