//! The runtime's decode path: a Rust AV1 decoder over a permissive demuxer.
//!
//! This is the backend that has to work everywhere, because a large share of
//! machines on every platform have no AV1 hardware at all -- Apple exposes no
//! AV1 decoder below M3, and PC AV1 decode starts at 2020 silicon. The hardware
//! backends reclaim CPU on the machines that have them; they never decide what
//! the engine can play.
//!
//! Nothing here links FFmpeg, and nothing here is copyleft.

mod audio;
mod backend;
mod decoder;
mod demux;
mod obu;

pub use backend::Av1Backend;

#[cfg(test)]
#[path = "../../tests/decode/av1/mod.rs"]
mod tests;
