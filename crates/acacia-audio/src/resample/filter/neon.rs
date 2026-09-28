use std::arch::aarch64::*;

#[target_feature(enable = "neon")]
pub(super) unsafe fn interpolate(output: &mut [f32], kernels: [&[f32]; 2], blend: f32) {
    // SAFETY: the caller supplies equally sized kernels covering output,
    // with a length divisible by eight. NEON permits unaligned loads.
    unsafe {
        let fraction = vdupq_n_f32(blend);
        for i in (0..output.len()).step_by(4) {
            let lower = vld1q_f32(kernels[0].as_ptr().add(i));
            let upper = vld1q_f32(kernels[1].as_ptr().add(i));
            vst1q_f32(
                output.as_mut_ptr().add(i),
                vfmaq_f32(lower, fraction, vsubq_f32(upper, lower)),
            );
        }
    }
}

#[target_feature(enable = "neon")]
pub(super) unsafe fn dot(
    input: &[f32],
    kernels: [&[f32]; 2],
    blend: f32,
    channels: usize,
) -> [f32; 8] {
    // SAFETY: channels is one or two, input covers both kernels' frames,
    // and their matching tap counts are divisible by eight.
    unsafe {
        let fraction = vdupq_n_f32(blend);
        let mut left = [vdupq_n_f32(0.0); 2];
        let mut right = [vdupq_n_f32(0.0); 2];
        for i in (0..kernels[0].len()).step_by(8) {
            for lane in 0..2 {
                let tap = i + lane * 4;
                let lower = vld1q_f32(kernels[0].as_ptr().add(tap));
                let weight = if blend == 0.0 {
                    lower
                } else {
                    let upper = vld1q_f32(kernels[1].as_ptr().add(tap));
                    vfmaq_f32(lower, fraction, vsubq_f32(upper, lower))
                };
                if channels == 1 {
                    left[lane] = vfmaq_f32(left[lane], vld1q_f32(input.as_ptr().add(tap)), weight);
                } else {
                    let samples = vld2q_f32(input.as_ptr().add(tap * 2));
                    left[lane] = vfmaq_f32(left[lane], samples.0, weight);
                    right[lane] = vfmaq_f32(right[lane], samples.1, weight);
                }
            }
        }
        let mut output = [0.0; 8];
        output[0] = vaddvq_f32(vaddq_f32(left[0], left[1]));
        if channels == 2 {
            output[1] = vaddvq_f32(vaddq_f32(right[0], right[1]));
        }
        output
    }
}
