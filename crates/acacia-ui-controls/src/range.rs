/// The slider's normalized `(min, max)` range. A `max` below `min` collapses to
/// a zero-width range at `min`, replicating the runtime `slider_range`.
pub fn normalize(min: f32, max: f32) -> (f32, f32) {
    if max < min {
        (min, min)
    } else {
        (min, max)
    }
}

#[cfg(test)]
#[path = "tests/range/mod.rs"]
mod tests;
