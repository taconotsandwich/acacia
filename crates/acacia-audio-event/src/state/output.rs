pub use acacia_audio_device::HapticMotors;
#[cfg(test)]
#[path = "../tests/device_seams/state/output/haptics.rs"]
mod haptics;
#[cfg(test)]
#[path = "../tests/device_seams/state/output/objects.rs"]
pub(crate) mod objects;
#[cfg(test)]
#[path = "../tests/device_seams/state/output/secondary.rs"]
pub(crate) mod secondary;
