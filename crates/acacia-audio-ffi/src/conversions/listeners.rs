use super::{FromFfi, IntoFfi};
use acacia_audio_core::AudioError;
use acacia_audio_spatial::spatial::listeners::AudioListener;
use acacia_scripting_core::FfiAudioListener;

impl IntoFfi<FfiAudioListener> for AudioListener {
    fn into_ffi(self) -> FfiAudioListener {
        let listener = self;
        let state = listener.state;
        FfiAudioListener {
            position_x: state.position.x,
            position_y: state.position.y,
            position_z: state.position.z,
            forward_x: state.forward.x,
            forward_y: state.forward.y,
            forward_z: state.forward.z,
            up_x: state.up.x,
            up_y: state.up.y,
            up_z: state.up.z,
            velocity_x: state.velocity.x,
            velocity_y: state.velocity.y,
            velocity_z: state.velocity.z,
            volume: listener.volume,
            weight: listener.weight,
            enabled: u8::from(listener.enabled),
        }
    }
}

impl FromFfi<FfiAudioListener> for AudioListener {
    fn from_ffi(value: FfiAudioListener) -> Result<Self, AudioError> {
        if value.enabled > 1 {
            return Err(AudioError::InvalidParameter {
                name: "listener enabled",
                reason: "must be zero or one",
            });
        }
        let listener = Self {
            state: acacia_audio_spatial::spatial::ListenerState {
                position: glam::Vec3::new(value.position_x, value.position_y, value.position_z),
                forward: glam::Vec3::new(value.forward_x, value.forward_y, value.forward_z),
                up: glam::Vec3::new(value.up_x, value.up_y, value.up_z),
                velocity: glam::Vec3::new(value.velocity_x, value.velocity_y, value.velocity_z),
            },
            volume: value.volume,
            weight: value.weight,
            enabled: value.enabled != 0,
        };
        listener.validate()?;
        Ok(listener)
    }
}
