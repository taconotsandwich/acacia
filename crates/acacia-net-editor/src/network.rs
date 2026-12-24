//! The Network window: the network session of each running game of Play, and
//! the link it simulates.

mod counters;
mod games;
mod link;
mod model;
mod rates;
mod window;

#[cfg(test)]
#[path = "tests/network/play.rs"]
mod play;
#[cfg(test)]
#[path = "tests/network/provider.rs"]
mod provider;
