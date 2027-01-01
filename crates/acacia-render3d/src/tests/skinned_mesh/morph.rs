use super::super::tests::{morph_set, weight};
use super::*;
use acacia_core::Vector3;
use acacia_core::engine::ToGlam;

fn two_targets() -> Arc<MorphTargetSet> {
    morph_set(
        2,
        vec![
            (vec![[1.0, -2.0, 0.5], [-0.5, 1.0, 0.0]], Vec::new()),
            (vec![[0.0, 0.0, 3.0], [2.0, 0.0, -1.0]], vec![[0.0, 1.0, 0.0]; 2]),
        ],
    )
}

#[test]
fn level_targets_gather_each_source_vertex_delta_in_target_order() {
    let targets = morph_set(
        3,
        vec![
            (vec![[1.0, 0.0, 0.0], [2.0, 0.0, 0.0]], Vec::new()),
            (
                vec![[0.0, 1.0, 0.0], [0.0, 2.0, 0.0], [0.0, 3.0, 0.0], [0.0, 4.0, 0.0]],
                vec![[0.0, 0.0, 1.0], [0.0, 0.0, 2.0], [0.0, 0.0, 3.0]],
            ),
        ],
    );

    let level = targets.for_level(&[2, 0, 1, 3]);

    assert_eq!(level.vertex_count(), 4);
    assert_eq!(level.target_count(), 2);
    let first = level.target(0);
    assert_eq!(
        first.positions,
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
        "a short target has no delta past its end"
    );
    assert!(first.normals.is_empty());
    let second = level.target(1);
    assert_eq!(
        second.positions,
        [[0.0, 3.0, 0.0], [0.0, 1.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 0.0]],
        "a base vertex past the set's vertex count has no delta"
    );
    assert_eq!(
        second.normals,
        [[0.0, 0.0, 3.0], [0.0, 0.0, 1.0], [0.0, 0.0, 2.0], [0.0, 0.0, 0.0]]
    );
}

#[test]
fn one_target_bounds_are_its_scaled_delta_box_with_zero() {
    let targets = two_targets();
    let bounds = targets.delta_bounds(&[weight(0, 1.0)]).unwrap();
    assert_eq!(bounds.min(), Vector3::new(-0.5, -2.0, 0.0));
    assert_eq!(bounds.max(), Vector3::new(1.0, 1.0, 0.5));

    let bounds = targets.delta_bounds(&[weight(0, -2.0)]).unwrap();
    assert_eq!(bounds.min(), Vector3::new(-2.0, -2.0, -1.0));
    assert_eq!(bounds.max(), Vector3::new(1.0, 4.0, 0.0));

    let bounds = targets.delta_bounds(&[]).unwrap();
    assert_eq!(bounds.min(), Vector3::ZERO);
    assert_eq!(bounds.max(), Vector3::ZERO);
}

#[test]
fn several_targets_sum_their_weight_signed_extents() {
    let targets = two_targets();
    let weights = [weight(0, 0.5), weight(1, -1.0)];
    let bounds = targets.delta_bounds(&weights).unwrap();
    assert_eq!(bounds.min(), Vector3::new(-2.25, -1.0, -3.0));
    assert_eq!(bounds.max(), Vector3::new(0.5, 0.5, 1.25));

    // Every weighted delta sum, per vertex, lies in the box.
    for vertex in 0..2 {
        let sum = weights.iter().fold(Vec3::ZERO, |sum, active| {
            let delta = targets.target(active.target as usize).positions[vertex];
            sum + Vec3::from_array(delta) * active.weight
        });
        assert!(sum.cmpge(bounds.min().to_glam()).all());
        assert!(sum.cmple(bounds.max().to_glam()).all());
    }
}

#[test]
fn unknown_or_non_finite_inputs_have_no_bounds() {
    let targets = two_targets();
    assert!(targets.delta_bounds(&[weight(2, 1.0)]).is_none());
    assert!(targets.delta_bounds(&[weight(0, f32::NAN)]).is_none());
    assert!(targets.delta_bounds(&[weight(0, f32::INFINITY)]).is_none());

    let broken = morph_set(1, vec![(vec![[0.0, f32::NAN, 0.0]], Vec::new())]);
    assert!(broken.delta_bounds(&[weight(0, 1.0)]).is_none());
    let broken = morph_set(1, vec![(vec![[0.0; 3]], vec![[f32::INFINITY, 0.0, 0.0]])]);
    assert!(broken.delta_bounds(&[weight(0, 1.0)]).is_none());
    let broken_nan_normal = morph_set(1, vec![(vec![[0.0; 3]], vec![[f32::NAN, 0.0, 0.0]])]);
    assert!(broken_nan_normal.delta_bounds(&[weight(0, 1.0)]).is_none());

    // Sums the GPU could overflow are rejected, normal sums included.
    let large = morph_set(1, vec![(vec![[f32::MAX, 0.0, 0.0]], Vec::new())]);
    assert!(large.delta_bounds(&[weight(0, 1.0)]).is_some());
    assert!(large.delta_bounds(&[weight(0, 2.0)]).is_none());
    let product_overflow_normal = morph_set(1, vec![(vec![[1.0, 0.0, 0.0]], vec![[f32::MAX * 0.6, 0.0, 0.0]])]);
    assert!(product_overflow_normal.delta_bounds(&[weight(0, 1.0)]).is_some());
    assert!(product_overflow_normal.delta_bounds(&[weight(0, 2.0)]).is_none());
    let large_normals = morph_set(
        1,
        vec![
            (vec![[0.0; 3]], vec![[f32::MAX, 0.0, 0.0]]),
            (vec![[0.0; 3]], vec![[f32::MAX, 0.0, 0.0]]),
        ],
    );
    assert!(large_normals.delta_bounds(&[weight(0, 1.0), weight(1, 1.0)]).is_none());
}

#[test]
fn complete_targets_cover_every_vertex() {
    let targets = morph_set(
        2,
        vec![
            (vec![[0.0; 3]; 2], Vec::new()),
            (vec![[0.0; 3]; 2], vec![[0.0; 3]; 2]),
            (vec![[0.0; 3]], Vec::new()),
            (vec![[0.0; 3]; 2], vec![[0.0; 3]]),
            (vec![[0.0; 3]; 3], Vec::new()),
        ],
    );
    assert!(targets.is_complete(0));
    assert!(targets.is_complete(1));
    assert!(!targets.is_complete(2));
    assert!(!targets.is_complete(3));
    assert!(!targets.is_complete(4));
    assert!(!targets.is_complete(5));
}

#[test]
fn delta_words_interleave_positions_and_normals_per_target() {
    let targets = morph_set(
        2,
        vec![
            (vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]], Vec::new()),
            (
                vec![[7.0, 8.0, 9.0], [10.0, 11.0, 12.0], [99.0; 3]],
                vec![[0.5, 0.25, 0.125]],
            ),
        ],
    );
    let words = targets.delta_words().unwrap();
    let floats: Vec<f32> = words.into_iter().map(f32::from_bits).collect();
    assert_eq!(
        floats,
        [
            1.0, 2.0, 3.0, 0.0, 0.0, 0.0, //
            4.0, 5.0, 6.0, 0.0, 0.0, 0.0, //
            7.0, 8.0, 9.0, 0.5, 0.25, 0.125, //
            10.0, 11.0, 12.0, 0.0, 0.0, 0.0,
        ]
    );
    assert_eq!(MORPH_DELTA_WORDS, 6);
}

#[test]
fn delta_bounds_rejects_non_finite_targets_weights_and_magnitude_overflow() {
    // Non-finite position delta followed by a finite one keeps the extent non-finite.
    let nan_position_then_finite = morph_set(2, vec![(vec![[f32::NAN, 0.0, 0.0], [1.0, 2.0, 3.0]], Vec::new())]);
    assert!(nan_position_then_finite.delta_bounds(&[weight(0, 1.0)]).is_none());

    // Non-finite normal delta followed by a finite one also keeps the extent non-finite.
    let nan_normal_then_finite = morph_set(
        2,
        vec![(vec![[0.0; 3]; 2], vec![[0.0, f32::NAN, 0.0], [0.0, 1.0, 0.0]])],
    );
    assert!(nan_normal_then_finite.delta_bounds(&[weight(0, 1.0)]).is_none());

    // Finite target with non-finite weight is rejected.
    let finite_targets = morph_set(1, vec![(vec![[1.0, 0.0, 0.0]], Vec::new())]);
    assert!(finite_targets.delta_bounds(&[weight(0, f32::NAN)]).is_none());

    // Overflowing the cumulative magnitude check is rejected even if extents start finite.
    let large = morph_set(1, vec![(vec![[f32::MAX * 0.4, 0.0, 0.0]], Vec::new())]);
    assert!(large.delta_bounds(&[weight(0, 4.0)]).is_none());
}

#[test]
fn delta_words_place_each_vertex_normal_at_its_vertex_stride() {
    let targets = morph_set(
        3,
        vec![(
            vec![[0.0; 3]; 3],
            vec![[0.1, 0.2, 0.3], [1.1, 1.2, 1.3], [2.1, 2.2, 2.3]],
        )],
    );
    let words = targets.delta_words().unwrap();
    let floats: Vec<f32> = words.into_iter().map(f32::from_bits).collect();
    assert_eq!(
        &floats[2 * MORPH_DELTA_WORDS + 3..2 * MORPH_DELTA_WORDS + 6],
        &[2.1, 2.2, 2.3]
    );
}
