/// Linear pointer scrub: `(pointer - origin) / px_per_unit`, clamped to
/// `[min, max]`. A non-positive `px_per_unit` yields `min`. With `origin = 0`,
/// `min = 0`, `max = duration` this reproduces the timeline's
/// `px-to-seconds(delta) = delta / px-per-second`.
pub fn linear_value(pointer: f32, origin: f32, px_per_unit: f32, min: f32, max: f32) -> f32 {
    if px_per_unit <= 0.0 {
        return min;
    }
    ((pointer - origin) / px_per_unit).clamp(min, max)
}

#[cfg(test)]
#[path = "tests/scrub/mod.rs"]
mod tests;
