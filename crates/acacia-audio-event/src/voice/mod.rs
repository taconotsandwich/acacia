pub mod granular;
pub mod modulation;
pub mod monitor;
pub mod oscillator;

#[cfg(test)]
#[path = "../tests/channel_voice.rs"]
pub(crate) mod channel_tests;
