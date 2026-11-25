#[cfg(feature = "test-support")]
pub mod buffers;
#[cfg(not(feature = "test-support"))]
mod buffers;

#[cfg(feature = "test-support")]
pub mod callback;

#[cfg(not(feature = "test-support"))]
mod callback;

#[cfg(feature = "test-support")]
pub mod format;

#[cfg(not(feature = "test-support"))]
mod format;

#[cfg(feature = "test-support")]
pub mod framework;

#[cfg(not(feature = "test-support"))]
mod framework;

#[cfg(feature = "test-support")]
pub mod status;

#[cfg(not(feature = "test-support"))]
mod status;

#[cfg(feature = "test-support")]
pub mod storage;

#[cfg(not(feature = "test-support"))]
mod storage;

#[cfg(feature = "test-support")]
pub mod timestamp;

#[cfg(not(feature = "test-support"))]
mod timestamp;

pub(super) use buffers::PlanarBuffer;
pub(super) use callback::block;
pub(super) use format::{audio_format, output_layout};
pub(super) use framework::Stream;
pub(super) use timestamp::HostTime;

pub(crate) const DEVICE_ID: &str = "phase:default";
pub(crate) const DEVICE_NAME: &str = "PHASE system output";

test_access! {
    pub(crate) fn available() -> bool {
        acacia_audio_mixer::backend::phase::available()
    }
}

pub(super) fn validate_device(device: Option<&str>) -> Result<(), String> {
    if device.is_some_and(|device| device != DEVICE_ID) {
        return Err("PHASE routes through the system output; select phase:default".into());
    }
    if !available() {
        return Err("PHASE pull-stream output requires macOS 15 or iOS 18 or later".into());
    }
    Ok(())
}
