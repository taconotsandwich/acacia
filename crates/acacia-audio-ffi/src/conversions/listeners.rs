use super::{FromFfi, IntoFfi};
use crate::ffi_types::FfiAudioListener;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use acacia_audio_spatial::spatial::listeners::AudioListener;
use acacia_core::Vector3;

impl IntoFfi<FfiAudioListener> for AudioListener {
    fn into_ffi(self) -> FfiAudioListener {
        FfiAudioListener {
            position_x: self.position.x,
            position_y: self.position.y,
            position_z: self.position.z,
            forward_x: self.forward.x,
            forward_y: self.forward.y,
            forward_z: self.forward.z,
            up_x: self.up.x,
            up_y: self.up.y,
            up_z: self.up.z,
            velocity_x: self.velocity.x,
            velocity_y: self.velocity.y,
            velocity_z: self.velocity.z,
            volume: self.volume,
            weight: self.weight,
            enabled: u8::from(self.enabled),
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
        let listener = Self::default()
            .with_position(Vector3::new(value.position_x, value.position_y, value.position_z))
            .with_forward(Vector3::new(value.forward_x, value.forward_y, value.forward_z))
            .with_up(Vector3::new(value.up_x, value.up_y, value.up_z))
            .with_velocity(Vector3::new(value.velocity_x, value.velocity_y, value.velocity_z))
            .with_volume(value.volume)
            .with_weight(value.weight)
            .with_enabled(value.enabled != 0);
        listener.validate()?;
        Ok(listener)
    }
}
