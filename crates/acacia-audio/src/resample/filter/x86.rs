use std::arch::x86_64::*;

#[target_feature(enable = "avx,fma")]
pub(super) unsafe fn interpolate(output: &mut [f32], kernels: [&[f32]; 2], blend: f32) {
    // SAFETY: the caller checks CPU support and supplies equally sized
    // kernels, with a length divisible by eight. Unaligned loads are used.
    unsafe {
        let blend = _mm256_set1_ps(blend);
        for i in (0..output.len()).step_by(8) {
            let a = _mm256_loadu_ps(kernels[0].as_ptr().add(i));
            let b = _mm256_loadu_ps(kernels[1].as_ptr().add(i));
            _mm256_storeu_ps(
                output.as_mut_ptr().add(i),
                _mm256_fmadd_ps(blend, _mm256_sub_ps(b, a), a),
            );
        }
    }
}

#[target_feature(enable = "avx,fma")]
pub(super) unsafe fn dot(
    input: &[f32],
    kernels: [&[f32]; 2],
    blend: f32,
    channels: usize,
) -> [f32; 8] {
    // SAFETY: the caller checks CPU support, channels is one or two, input
    // covers both kernels' frames, and the tap count is divisible by eight.
    unsafe {
        let fraction = _mm256_set1_ps(blend);
        let mut a = _mm256_setzero_ps();
        let mut b = _mm256_setzero_ps();
        for i in (0..kernels[0].len()).step_by(8) {
            let lower = _mm256_loadu_ps(kernels[0].as_ptr().add(i));
            let weight = if blend == 0.0 {
                lower
            } else {
                let upper = _mm256_loadu_ps(kernels[1].as_ptr().add(i));
                _mm256_fmadd_ps(fraction, _mm256_sub_ps(upper, lower), lower)
            };
            if channels == 1 {
                a = _mm256_fmadd_ps(_mm256_loadu_ps(input.as_ptr().add(i)), weight, a);
            } else {
                let lo = _mm256_unpacklo_ps(weight, weight);
                let hi = _mm256_unpackhi_ps(weight, weight);
                let first = _mm256_permute2f128_ps::<0x20>(lo, hi);
                let second = _mm256_permute2f128_ps::<0x31>(lo, hi);
                a = _mm256_fmadd_ps(_mm256_loadu_ps(input.as_ptr().add(i * 2)), first, a);
                b = _mm256_fmadd_ps(_mm256_loadu_ps(input.as_ptr().add(i * 2 + 8)), second, b);
            }
        }
        let mut lanes = [0.0; 8];
        _mm256_storeu_ps(lanes.as_mut_ptr(), _mm256_add_ps(a, b));
        let mut output = [0.0; 8];
        if channels == 1 {
            output[0] = lanes.iter().sum();
        } else {
            output[0] = lanes[0] + lanes[2] + lanes[4] + lanes[6];
            output[1] = lanes[1] + lanes[3] + lanes[5] + lanes[7];
        }
        output
    }
}
