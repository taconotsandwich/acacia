use super::AudioEffectParameterInfo;

/// A parameter range used to reserve the lifetime of a modulated effect tail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioEffectParameterRange {
    pub index: usize,
    pub min: f32,
    pub max: f32,
}

pub(super) fn bounds(
    table: &[AudioEffectParameterInfo],
    ranges: &[AudioEffectParameterRange],
    index: usize,
    current: f32,
) -> (f32, f32) {
    let Some((min, max, _)) = crate::engine::float_bounds(&table[index]) else {
        return (current, current);
    };
    let mut bounds = (current, current);
    for range in ranges.iter().filter(|range| range.index == index) {
        if range.min.is_finite() && range.max.is_finite() && range.min <= range.max {
            bounds.0 = bounds.0.min(range.min.clamp(min, max));
            bounds.1 = bounds.1.max(range.max.clamp(min, max));
        }
    }
    bounds
}

pub(super) fn decay_repeats(feedback: f32) -> usize {
    if feedback <= 0.0 {
        1
    } else {
        (-3.0 / feedback.log10()).ceil() as usize
    }
}

#[cfg(test)]
#[path = "../tests/effects/tail_ranges.rs"]
mod tests;
