pub mod effect_modulation;
pub mod fade;
pub mod granular;
pub mod group;
pub mod modulation;
pub mod monitor;
pub mod oscillator;
pub mod pool;
pub mod scoring;
#[cfg(feature = "test-support")]
pub mod sidechain;
#[cfg(not(feature = "test-support"))]
pub(crate) mod sidechain;
pub mod source;
pub mod stream;
pub mod time_stretch;

pub mod routing;

pub mod preset;
