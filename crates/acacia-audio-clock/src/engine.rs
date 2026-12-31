//! What the other audio crates need of the clock types. Games cannot name this
//! module.

use crate::clock::automation::control::{AudioAutomation, AudioAutomationTarget};
use crate::{AudioAutomationPoint, AutomationCurve, FadeShape, Quantization};
use acacia_audio_core::AudioError;

/// Stable `(kind, multiple)` ABI wire pair shared across event transport and FFI.
pub const fn wire_code(quantization: Quantization) -> (u8, u8) {
    match quantization {
        Quantization::Immediate => (0, 1),
        Quantization::NextBeat => (1, 1),
        Quantization::NextHalfBeat => (2, 1),
        Quantization::NextBar => (3, 1),
        Quantization::NextBeatMultiple(value) => (4, value),
        Quantization::NextWholeNote => (5, 1),
        Quantization::NextHalfNote => (6, 1),
        Quantization::NextQuarterNote => (7, 1),
        Quantization::NextEighthNote => (8, 1),
        Quantization::NextSixteenthNote => (9, 1),
        Quantization::NextThirtySecondNote => (10, 1),
        Quantization::NextDottedWholeNote => (11, 1),
        Quantization::NextDottedHalfNote => (12, 1),
        Quantization::NextDottedQuarterNote => (13, 1),
        Quantization::NextDottedEighthNote => (14, 1),
        Quantization::NextDottedSixteenthNote => (15, 1),
        Quantization::NextDottedThirtySecondNote => (16, 1),
        Quantization::NextWholeNoteTriplet => (17, 1),
        Quantization::NextHalfNoteTriplet => (18, 1),
        Quantization::NextQuarterNoteTriplet => (19, 1),
        Quantization::NextEighthNoteTriplet => (20, 1),
        Quantization::NextSixteenthNoteTriplet => (21, 1),
        Quantization::NextThirtySecondNoteTriplet => (22, 1),
        Quantization::NextTick => (23, 1),
        Quantization::NextNoteDivision(value) => (24, value),
    }
}

pub fn automation_from_parts(id: u64, target: AudioAutomationTarget) -> AudioAutomation {
    AudioAutomation { id, target }
}

pub fn automation_id(automation: AudioAutomation) -> u64 {
    automation.id
}

pub fn validate_automation_points(
    target: AudioAutomationTarget,
    points: &[AudioAutomationPoint],
) -> Result<(), AudioError> {
    match target.range() {
        Some((min, max)) => AutomationCurve::validate_points_range(points, min, max),
        None => AutomationCurve::validate_points(points),
    }
}

pub fn sample_fade(shape: FadeShape, t: f32) -> f32 {
    let ease = match shape {
        FadeShape::Linear => acacia_curve::Ease::Linear,
        FadeShape::EaseIn => acacia_curve::Ease::InQuad,
        FadeShape::EaseOut => acacia_curve::Ease::OutQuad,
        FadeShape::SCurve => acacia_curve::Ease::SMOOTH_STEP,
    };
    ease.evaluate(t)
}
