//! Live monitoring of a running game: the client other windows read the game's
//! audio through. Play publishes where its service listens ([`endpoint`]), a
//! worker thread does the socket work ([`socket`]) so nothing here waits on the
//! game, and [`LiveLink`] is the session's one connection, following Play.

mod client;
mod endpoint;
mod link;
mod socket;
pub mod views;

#[cfg(any(test, feature = "benchmarks"))]
#[doc(hidden)]
#[path = "../workloads/mod.rs"]
pub mod workloads;

pub use client::{
    LiveClient, LiveCommandId, LiveCommandState, LiveObservation, LiveOptions, LiveStatus,
    MIN_INSPECT_EVERY,
};
pub use endpoint::{LiveEndpoint, endpoint_path, read_endpoint};
pub use link::LiveLink;

#[cfg(test)]
#[path = "../tests/live.rs"]
mod tests;
