use super::{MidiAccessState, MidiAccessStatus, MidiPortInfo, input::Producer};
use acacia_audio_core::{AudioError, AudioMemory};

#[cfg(any(
    target_os = "android",
    target_arch = "wasm32",
    any(test, feature = "test-support")
))]
#[cfg(feature = "test-support")]
pub mod registry;

#[cfg(any(
    target_os = "android",
    target_arch = "wasm32",
    any(test, feature = "test-support")
))]
#[cfg(not(feature = "test-support"))]
mod registry;

#[cfg(target_os = "android")]
#[cfg(feature = "test-support")]
pub mod android;

#[cfg(target_os = "android")]
#[cfg(not(feature = "test-support"))]
mod android;
#[cfg(target_os = "android")]
pub(super) use android::{
    Input, access_status, inputs, open_input, open_output, outputs, request_access,
};

#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios"
))]
#[cfg(feature = "test-support")]
pub mod native;

#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios"
))]
#[cfg(not(feature = "test-support"))]
mod native;
#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios"
))]
pub(super) use native::{
    Input, access_status, inputs, open_input, open_output, outputs, request_access,
};

#[cfg(target_arch = "wasm32")]
#[cfg(feature = "test-support")]
pub mod web;

#[cfg(target_arch = "wasm32")]
#[cfg(not(feature = "test-support"))]
mod web;
#[cfg(target_arch = "wasm32")]
pub(super) use web::{
    Input, access_status, inputs, open_input, open_output, outputs, request_access,
};

#[cfg(not(target_arch = "wasm32"))]
pub(super) type OutputSink = Box<dyn Output + Send>;
#[cfg(target_arch = "wasm32")]
pub(super) type OutputSink = Box<dyn Output>;
test_access! {

pub(super) trait Output {
    fn ready(&self) -> Result<bool, AudioError> {
        Ok(true)
    }
    fn send(&mut self, bytes: &[u8]) -> Result<(), AudioError>;
}
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios",
    target_os = "android",
    target_arch = "wasm32"
)))]
#[cfg(feature = "test-support")]
pub mod unavailable {
    use super::*;
    pub(crate) struct Input;
    impl Input {
        pub fn close(self) {}
        pub fn ready(&self) -> Result<bool, AudioError> {
            Err(error())
        }
    }
    fn error() -> AudioError {
        AudioError::Device("MIDI device backend is unavailable on this target".into())
    }
    pub(crate) fn access_status() -> MidiAccessStatus {
        MidiAccessStatus {
            state: MidiAccessState::Unsupported,
            sysex_enabled: false,
            last_error: None,
        }
    }
    pub(crate) fn request_access(_: bool) -> Result<(), AudioError> {
        Err(error())
    }
    pub(crate) fn inputs() -> Result<Vec<MidiPortInfo>, AudioError> {
        Err(error())
    }
    pub(crate) fn outputs() -> Result<Vec<MidiPortInfo>, AudioError> {
        Err(error())
    }
    pub(crate) fn open_input(
        _: &AudioMemory,
        _: &str,
        _: Producer,
    ) -> Result<(MidiPortInfo, Input), AudioError> {
        Err(error())
    }
    pub(crate) fn open_output(
        _: &AudioMemory,
        _: &str,
    ) -> Result<(MidiPortInfo, OutputSink), AudioError> {
        Err(error())
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios",
    target_os = "android",
    target_arch = "wasm32"
)))]
#[cfg(not(feature = "test-support"))]
mod unavailable {
    use super::*;
    pub(crate) struct Input;
    impl Input {
        pub fn close(self) {}
        pub fn ready(&self) -> Result<bool, AudioError> {
            Err(error())
        }
    }
    fn error() -> AudioError {
        AudioError::Device("MIDI device backend is unavailable on this target".into())
    }
    pub(crate) fn access_status() -> MidiAccessStatus {
        MidiAccessStatus {
            state: MidiAccessState::Unsupported,
            sysex_enabled: false,
            last_error: None,
        }
    }
    pub(crate) fn request_access(_: bool) -> Result<(), AudioError> {
        Err(error())
    }
    pub(crate) fn inputs() -> Result<Vec<MidiPortInfo>, AudioError> {
        Err(error())
    }
    pub(crate) fn outputs() -> Result<Vec<MidiPortInfo>, AudioError> {
        Err(error())
    }
    pub(crate) fn open_input(
        _: &AudioMemory,
        _: &str,
        _: Producer,
    ) -> Result<(MidiPortInfo, Input), AudioError> {
        Err(error())
    }
    pub(crate) fn open_output(
        _: &AudioMemory,
        _: &str,
    ) -> Result<(MidiPortInfo, OutputSink), AudioError> {
        Err(error())
    }
}
#[cfg(not(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios",
    target_os = "android",
    target_arch = "wasm32"
)))]
pub(super) use unavailable::{
    Input, access_status, inputs, open_input, open_output, outputs, request_access,
};
