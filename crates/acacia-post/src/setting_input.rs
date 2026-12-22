//! How a value a script sets becomes a post feature setting.

/// `value` clamped to `min..=max`, or `current` when `value` is not finite:
/// a script can set only what the feature's settings schema lets an
/// authored renderer set.
pub(crate) fn finite_setting(value: f32, current: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        current
    }
}

#[cfg(test)]
#[path = "tests/setting_input/mod.rs"]
mod tests;
