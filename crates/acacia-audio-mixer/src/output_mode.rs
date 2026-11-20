/// Who advances the mixer clock and consumes rendered PCM.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum AudioOutputMode {
    #[default]
    Realtime = 0,
    Manual = 1,
}

impl TryFrom<u8> for AudioOutputMode {
    type Error = acacia_audio_core::AudioError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Realtime),
            1 => Ok(Self::Manual),
            _ => Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "output_mode",
                reason: "must be realtime or manual",
            }),
        }
    }
}
