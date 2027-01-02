use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::Validate;
use acacia_audio_effects::CurveShape;

pub fn resolve_fade(seconds: f32, shape: u8) -> Result<AudioFade, acacia_audio_core::AudioError> {
    let shape = curve_shape(shape).ok_or(acacia_audio_core::AudioError::InvalidParameter {
        name: "fade shape",
        reason: "must be in 0..=6",
    })?;
    let fade = AudioFade::new(seconds, shape);
    fade.validate()?;
    Ok(fade)
}

/// Each shape at its number in the C ABI.
const SHAPES: [CurveShape; 7] = [
    CurveShape::Linear,
    CurveShape::EaseIn,
    CurveShape::EaseOut,
    CurveShape::SCurve,
    CurveShape::Log,
    CurveShape::Exponential,
    CurveShape::Constant,
];

pub fn curve_shape(value: u8) -> Option<CurveShape> {
    SHAPES.get(usize::from(value)).copied()
}
