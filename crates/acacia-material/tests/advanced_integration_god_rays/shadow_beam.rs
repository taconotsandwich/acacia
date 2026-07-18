use super::*;

#[test]
fn god_rays_shadow_beam_nonzero_penumbra_zero() {
    let Some(gpu) = try_init_gpu() else { return };

    let width = 64u32;
    let height = 64u32;

    let lum = render_volumetric_with_shadow_atlas(gpu, width, height);

    let mut left_sum = 0.0f64;
    let mut right_sum = 0.0f64;
    let mut left_count = 0u32;
    let mut right_count = 0u32;
    let mid = width / 2;
    for row in 0..height {
        for column in 0..width {
            let v = lum[(row * width + column) as usize];
            if column < mid {
                left_sum += v as f64;
                left_count += 1;
            } else {
                right_sum += v as f64;
                right_count += 1;
            }
        }
    }
    let left_mean = (left_sum / left_count.max(1) as f64) as f32;
    let right_mean = (right_sum / right_count.max(1) as f64) as f32;

    assert!(
        right_mean > 0.0,
        "lit half must produce non-zero inscatter (right_mean={right_mean})"
    );
    // The shadow comparison drives the lit half ~1.0 visibility and the
    // shadowed half to 0.0, so we expect the lit mean to dominate the
    // shadowed mean by at least 30%.
    let ratio = (right_mean - left_mean) / right_mean;
    assert!(
        ratio > 0.30,
        "lit (right, mean={right_mean}) should exceed shadowed (left, mean={left_mean}) by >30%, got ratio={ratio}"
    );
}
