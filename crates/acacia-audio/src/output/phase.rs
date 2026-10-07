mod buffers;
mod callback;
mod format;
mod framework;
mod status;
mod storage;
mod timestamp;

pub(super) use buffers::PlanarBuffer;
pub(super) use callback::block;
pub(super) use format::{audio_format, output_layout};
pub(super) use framework::Stream;
pub(super) use timestamp::HostTime;

pub(crate) const DEVICE_ID: &str = "phase:default";
pub(crate) const DEVICE_NAME: &str = "PHASE system output";

pub(crate) fn available() -> bool {
    framework::available()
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
