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
        let mut left0 = vdupq_n_f32(0.0);
        let mut left1 = vdupq_n_f32(0.0);
        let mut right0 = vdupq_n_f32(0.0);
        let mut right1 = vdupq_n_f32(0.0);
        for tap in (0..kernels[0].len()).step_by(8) {
            let mut weight0 = vld1q_f32(kernels[0].as_ptr().add(tap));
            let mut weight1 = vld1q_f32(kernels[0].as_ptr().add(tap + 4));
            if blend != 0.0 {
                let upper0 = vld1q_f32(kernels[1].as_ptr().add(tap));
                let upper1 = vld1q_f32(kernels[1].as_ptr().add(tap + 4));
                weight0 = vfmaq_f32(weight0, fraction, vsubq_f32(upper0, weight0));
                weight1 = vfmaq_f32(weight1, fraction, vsubq_f32(upper1, weight1));
            }
            if channels == 1 {
                left0 = vfmaq_f32(left0, vld1q_f32(input.as_ptr().add(tap)), weight0);
                left1 = vfmaq_f32(left1, vld1q_f32(input.as_ptr().add(tap + 4)), weight1);
            } else {
                let samples0 = vld2q_f32(input.as_ptr().add(tap * 2));
                let samples1 = vld2q_f32(input.as_ptr().add((tap + 4) * 2));
                left0 = vfmaq_f32(left0, samples0.0, weight0);
                left1 = vfmaq_f32(left1, samples1.0, weight1);
                right0 = vfmaq_f32(right0, samples0.1, weight0);
                right1 = vfmaq_f32(right1, samples1.1, weight1);
            }
        }
        let mut output = [0.0; 8];
        output[0] = vaddvq_f32(vaddq_f32(left0, left1));
        if channels == 2 {
            output[1] = vaddvq_f32(vaddq_f32(right0, right1));
        }
        output
    }
}
