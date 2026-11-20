pub mod granular;
pub mod modulation;
pub mod monitor;
pub mod oscillator;
pub mod time_stretch;

#[cfg(test)]
#[path = "../tests/channel_voice.rs"]
pub(crate) mod channel_tests;

#[cfg(test)]
#[path = "../tests/seams/voice/group.rs"]
pub(crate) mod group;
