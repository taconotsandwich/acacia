use crate::Fade;

pub fn resolve_fade(seconds: f32, shape: u8) -> Result<Fade, acacia_audio_core::AudioError> {
    let shape = match shape {
        0 => crate::FadeShape::Linear,
        1 => crate::FadeShape::EaseIn,
        2 => crate::FadeShape::EaseOut,
        3 => crate::FadeShape::SCurve,
        _ => {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "fade shape",
                reason: "must be in 0..=3",
            });
        }
    };
    let fade = Fade { seconds, shape };
    fade.validate()?;
    Ok(fade)
}
