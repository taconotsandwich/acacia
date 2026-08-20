use super::*;

fn array_from(values: &[f32]) -> [f32; MAX_LAYERS] {
    let mut out = [0.0f32; MAX_LAYERS];
    for (slot, v) in out.iter_mut().zip(values.iter()) {
        *slot = *v;
    }
    out
}

#[test]
fn zero_count_returns_all_zeros() {
    let out = height_blend(&array_from(&[1.0]), &array_from(&[0.5]), 0);
    assert!(out.iter().all(|&v| v == 0.0));
}

#[test]
fn single_layer_normalises_to_one() {
    let out = height_blend(&array_from(&[0.7]), &array_from(&[0.5]), 1);
    assert!((out[0] - 1.0).abs() < 1e-5);
    assert!(out.iter().skip(1).all(|&v| v == 0.0));
}

#[test]
fn all_zero_weights_pass_through_as_all_zero() {
    let out = height_blend(&array_from(&[0.0, 0.0]), &array_from(&[0.5, 0.5]), 2);
    assert!(out.iter().all(|&v| v == 0.0));
}

#[test]
fn output_sum_is_one_when_inputs_are_positive() {
    let out = height_blend(
        &array_from(&[0.3, 0.4, 0.3]),
        &array_from(&[0.2, 0.7, 0.1]),
        3,
    );
    let sum: f32 = out.iter().take(3).sum();
    assert!(
        (sum - 1.0).abs() < 1e-5,
        "got sum {sum}, out {:?}",
        &out[..3]
    );
}

#[test]
fn higher_height_scale_wins_when_weights_match() {
    // Same weights but layer 1 has higher height_scale; it should
    // dominate the blend (weight greater than layer 0).
    let out = height_blend(&array_from(&[0.5, 0.5]), &array_from(&[0.0, 1.0]), 2);
    assert!(out[1] > out[0], "got out[0]={}, out[1]={}", out[0], out[1]);
}

#[test]
fn count_above_max_is_clamped_to_max_layers() {
    // count == 32 is logically invalid (we only have 16 slots); the
    // function must not read past `MAX_LAYERS`.
    let out = height_blend(
        &array_from(&[1.0; MAX_LAYERS]),
        &array_from(&[0.5; MAX_LAYERS]),
        32,
    );
    let sum: f32 = out.iter().sum();
    assert!((sum - 1.0).abs() < 1e-5);
}

/// Spec §15 Phase Gate "Splatmap blend weight snapshot": run
/// `height_blend` on a fixed weights/heights pair and snapshot
/// the result. A drift in the WGSL algorithm or the Rust mirror
/// requires an explicit snapshot update.
///
/// Inputs are tuned so the height-bias and splatmap-weight terms
/// pull in opposite directions, producing a unique blend
/// distribution with no degenerate ties:
/// - Layer 0 has the largest splatmap weight (`0.40`) but a low
///   height bias (`0.10`).
/// - Layer 3 has the smallest splatmap weight (`0.15`) but the
///   highest height bias (`0.80`).
/// - Layers 1/2 sit in between with distinct combined values.
///
/// If the height-bias branch ever regresses to "splatmap
/// dominates" or "biggest height wins outright", the snapshot
/// breaks.
#[test]
fn height_blend_snapshot_with_4_layers() {
    let weights = array_from(&[0.40, 0.30, 0.20, 0.15]);
    let heights = array_from(&[0.10, 0.30, 0.60, 0.80]);
    let out = height_blend(&weights, &heights, 4);

    // Round to 5 decimal places to keep the snapshot stable under
    // FP noise across runs / architectures.
    let r = |v: f32| (v * 100_000.0).round() / 100_000.0;
    let rounded: Vec<f32> = out.iter().take(4).map(|v| r(*v)).collect();
    insta::assert_debug_snapshot!("height_blend_4layer", rounded);
}

#[test]
fn snapshot_inputs_produce_unique_max_combined_value() {
    // Guard test for the snapshot above: the four combined values
    // (`heights[i] + weights[i]`) must all be distinct so the
    // snapshot pins the height-bias dominance behaviour rather
    // than a degenerate tie. If a future reviewer rebalances
    // these values, this test catches a regression to a tied
    // input.
    let weights = [0.40f32, 0.30, 0.20, 0.15];
    let heights = [0.10f32, 0.30, 0.60, 0.80];
    let combined: Vec<f32> = weights
        .iter()
        .zip(heights.iter())
        .map(|(w, h)| w + h)
        .collect();
    for (i, a) in combined.iter().enumerate() {
        for b in &combined[i + 1..] {
            assert!((a - b).abs() > 1e-3, "tie in snapshot inputs: {a} vs {b}");
        }
    }
}
