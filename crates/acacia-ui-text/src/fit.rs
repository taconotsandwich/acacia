//! The size a text is fitted at: the largest in a range at which it fits.

/// The largest size from `min` to `max`, in half-pixel steps from `min`, at
/// which the result of `shape` `fits`, with the result taken at it; or `min`
/// and its result when no size fits.
///
/// A text never grows narrower as its size grows, so the sizes are bisected:
/// `shape` runs about log2 of the number of steps times, not once a step. The
/// largest size is tried first, since a text that fits there needs no search.
pub fn fitted_size<T>(
    min: f32,
    max: f32,
    fits: impl Fn(&T) -> bool,
    mut shape: impl FnMut(f32) -> T,
) -> (f32, T) {
    let largest = shape(max);
    if min >= max || fits(&largest) {
        return (max, largest);
    }
    let size = |step: u32| (min + step as f32 * 0.5).min(max);
    // `fitting` is the largest step known to fit, or step 0 while none is
    // known to; `too_wide` the smallest step known not to.
    let mut fitting = (0, shape(min));
    let mut too_wide = ((max - min) * 2.0).ceil() as u32;
    if fits(&fitting.1) {
        while too_wide - fitting.0 > 1 {
            let step = (fitting.0 + too_wide) / 2;
            let result = shape(size(step));
            if fits(&result) {
                fitting = (step, result);
            } else {
                too_wide = step;
            }
        }
    }
    (size(fitting.0), fitting.1)
}

#[cfg(test)]
#[path = "tests/fit/mod.rs"]
mod tests;
