use crate::AudioError;

/// Preparation headroom retained with power-of-two FFT plans.
pub(crate) fn plan_storage_bytes(length: usize, directions: usize) -> Result<usize, AudioError> {
    let invalid = || AudioError::InvalidParameter {
        name: "FFT plan storage",
        reason: "requires a power-of-two length and addressable plan capacity",
    };
    if !length.is_power_of_two() || !(1..=2).contains(&directions) {
        return Err(invalid());
    }
    // RustFFT 6.4.1 uses radix-4 tables or a geometric AVX radix chain for
    // these lengths. The largest temporary radix-4 table is 2*N SIMD vectors
    // of 16 bytes; packing/shrinking and RealFFT 3.5.0's N/4 complex twiddles
    // fit within 64*N bytes per direction. The fixed allowance covers the
    // base butterflies, Arc objects, recipes, and temporary planner caches.
    // Keep this admission bound with the final plan owner, including the
    // preparation headroom. Execution scratch is admitted separately.
    length
        .checked_mul(64)
        .and_then(|bytes| bytes.checked_add(32 * 1024))
        .and_then(|bytes| bytes.checked_mul(directions))
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or_else(invalid)
}

#[cfg(all(test, any(feature = "analysis", feature = "convolution")))]
#[path = "../tests/fft_memory.rs"]
mod tests;
