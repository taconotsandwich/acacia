use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::Validate;

pub fn resolve_fade(seconds: f32, shape: u8) -> Result<AudioFade, acacia_audio_core::AudioError> {
    let shape = match shape {
        0 => acacia_audio_clock::FadeShape::Linear,
        1 => acacia_audio_clock::FadeShape::EaseIn,
        2 => acacia_audio_clock::FadeShape::EaseOut,
        3 => acacia_audio_clock::FadeShape::SCurve,
        _ => {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "fade shape",
                reason: "must be in 0..=3",
            });
        }
    };
    let fade = AudioFade { seconds, shape };
    fade.validate()?;
    Ok(fade)
}
