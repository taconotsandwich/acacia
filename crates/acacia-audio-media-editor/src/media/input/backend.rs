//! The microphone side of the runtime, cut down to where the rig gets its answers.
//! A test puts a synthetic microphone behind the engine's own `AudioInput` and
//! gets a real session back; only the device list is its own.

use acacia_app::App;
use acacia_audio::engine::AudioClockInternal as _;
use acacia_audio::{
    Audio, AudioClock, AudioDeviceInfo, AudioError, AudioInput, AudioInputOptions, AudioInputPermission,
    AudioInputProcessingCapabilities, AudioInputSession, engine::AudioState,
};

pub trait InputBackend {
    fn permission(&self, app: &App) -> AudioInputPermission;
    fn request_permission(&mut self, app: &mut App) -> Result<(), AudioError>;
    fn capabilities(&self) -> Result<AudioInputProcessingCapabilities, AudioError>;
    fn inputs(&self) -> Result<Vec<AudioDeviceInfo>, AudioError>;
    fn open(&mut self, app: &mut App, options: &AudioInputOptions) -> Result<AudioInputSession, AudioError>;
}

/// The real thing, through the engine's own `AudioInput`, whose frame notices a
/// lost device.
pub struct LiveInput;

impl InputBackend for LiveInput {
    fn permission(&self, app: &App) -> AudioInputPermission {
        app.world.resource::<AudioInput>().permission()
    }

    fn request_permission(&mut self, app: &mut App) -> Result<(), AudioError> {
        app.world.resource_mut::<AudioInput>().request_permission()
    }

    fn capabilities(&self) -> Result<AudioInputProcessingCapabilities, AudioError> {
        AudioInput::processing_capabilities()
    }

    fn inputs(&self) -> Result<Vec<AudioDeviceInfo>, AudioError> {
        let mut devices = acacia_audio::engine::enumerate_devices()?;
        devices.retain(|device| device.kind == acacia_audio::AudioDeviceKind::Input);
        Ok(devices)
    }

    fn open(&mut self, app: &mut App, options: &AudioInputOptions) -> Result<AudioInputSession, AudioError> {
        let memory = AudioState::of(&app.world.resource::<Audio>()).memory();
        let clock = AudioClock::from_dsp(app.world.resource::<AudioClock>().dsp().clone());
        app.world.resource_mut::<AudioInput>().open(options, &clock, &memory)
    }
}
