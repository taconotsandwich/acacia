use super::*;
use acacia_core::{Vector2, Vector3, Vector4};
use proptest::prelude::*;

mod curl_noise;

#[test]
fn push_respects_capacity() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(3);
    assert!(buf.is_empty());
    assert_eq!(buf.push(Vector3::ZERO, Vector3::ZERO, 1.0), Some(0));
    assert_eq!(buf.push(Vector3::ZERO, Vector3::ZERO, 1.0), Some(1));
    assert_eq!(buf.push(Vector3::ZERO, Vector3::ZERO, 1.0), Some(2));
    assert!(buf.is_full());
    // Pushing when full is a no-op returning None; count is unchanged.
    assert_eq!(buf.push(Vector3::ZERO, Vector3::ZERO, 1.0), None);
    assert_eq!(buf.count(), 3);
    assert_eq!(buf.count(), buf.capacity());
}

#[test]
fn with_capacity_clamps_to_max() {
    // A hostile/typo'd max_particles near u32::MAX must NOT allocate
    // gigabytes: the requested capacity is clamped to MAX_PARTICLE_CAPACITY.
    // `capacity` is the exact length the SoA arrays were `vec![..]`'d to
    // (`cap = capacity as usize`), so asserting on it proves the backing
    // storage was sized to the clamp, not to u32::MAX.
    let buf = ParticleBuffer::<Vector3>::with_capacity(u32::MAX);
    assert_eq!(buf.capacity(), MAX_PARTICLE_CAPACITY);
    assert_eq!(buf.position.len(), MAX_PARTICLE_CAPACITY as usize);
    assert!(buf.is_empty());
}

#[test]
fn with_capacity_leaves_in_range_values_unchanged() {
    // A sane capacity (well under the cap) is preserved exactly.
    let buf = ParticleBuffer::<Vector3>::with_capacity(1000);
    assert_eq!(buf.capacity(), 1000);
    assert_eq!(buf.position.len(), 1000);
}

#[test]
fn push_sets_age_zero_and_lifetime() {
    let mut buf = ParticleBuffer::<Vector2>::with_capacity(2);
    buf.push(Vector2::new(1.0, 2.0), Vector2::new(3.0, 4.0), 5.0);
    assert_eq!(buf.positions(), &[Vector2::new(1.0, 2.0)]);
    assert_eq!(buf.velocities(), &[Vector2::new(3.0, 4.0)]);
    assert_eq!(buf.ages(), &[0.0]);
    assert_eq!(buf.lifetimes(), &[5.0]);
}

#[test]
fn swap_remove_middle_moves_last() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(4);
    buf.push(Vector3::new(0.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    buf.push(Vector3::new(1.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    buf.push(Vector3::new(2.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    buf.push(Vector3::new(3.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    assert_eq!(buf.count(), 4);

    // Remove index 1: the last element (index 3) should land in slot 1.
    buf.swap_remove(1);
    assert_eq!(buf.count(), 3);
    assert_eq!(buf.positions().len(), 3);
    assert_eq!(buf.positions()[1], Vector3::new(3.0, 0.0, 0.0));
    // Untouched neighbours stay put.
    assert_eq!(buf.positions()[0], Vector3::new(0.0, 0.0, 0.0));
    assert_eq!(buf.positions()[2], Vector3::new(2.0, 0.0, 0.0));
}

#[test]
fn swap_remove_last_just_decrements() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(3);
    buf.push(Vector3::new(0.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    buf.push(Vector3::new(1.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    buf.swap_remove(1);
    assert_eq!(buf.count(), 1);
    assert_eq!(buf.positions(), &[Vector3::new(0.0, 0.0, 0.0)]);
}

#[test]
fn enable_color_tracks_count() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(4);
    assert!(buf.colors().is_none());
    buf.enable_color();
    // enable is idempotent.
    buf.enable_color();
    assert_eq!(buf.colors().map(<[Vector4]>::len), Some(0));

    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    // Color slice length tracks count and the default slot exists.
    assert_eq!(buf.colors().map(<[Vector4]>::len), Some(2));
    assert_eq!(buf.colors().unwrap()[0], Vector4::ONE);
}

#[test]
fn clear_resets_count_without_dealloc() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(2);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.clear();
    assert!(buf.is_empty());
    assert_eq!(buf.capacity(), 2);
}

#[test]
#[should_panic(expected = "out of bounds")]
fn swap_remove_out_of_bounds_panics() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(2);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.swap_remove(1);
}

#[test]
fn particle_vec_helpers() {
    assert_eq!(<Vector3 as ParticleVec>::zero(), Vector3::ZERO);
    assert_eq!(<Vector2 as ParticleVec>::zero(), Vector2::ZERO);
    assert_eq!(ParticleVec::length(Vector3::new(3.0, 4.0, 0.0)), 5.0);
}

/// One step in the randomized swap-remove contiguity property test.
#[derive(Clone, Debug)]
enum Op {
    /// Push a particle whose position encodes a unique tag.
    Push(f32),
    /// Swap-remove the live particle at the given fraction of `count`.
    SwapRemove(f64),
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0.0f32..1.0e6).prop_map(Op::Push),
        (0.0f64..1.0).prop_map(Op::SwapRemove),
    ]
}

#[test]
fn trail_history_is_off_until_enabled() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(2);
    buf.push(Vector3::UNIT_X, Vector3::ZERO, 1.0);
    assert!(buf.trails().is_none());
    buf.enable_trail();
    assert_eq!(buf.trails().map(<[[Vector3; TRAIL_SAMPLES]]>::len), Some(1));
}

#[test]
fn enabling_trail_seeds_live_particles_at_their_position() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(2);
    buf.push(Vector3::new(4.0, 5.0, 6.0), Vector3::ZERO, 1.0);
    buf.enable_trail();
    // Every sample is the particle's own position, so the first ribbon is a
    // point at the particle rather than a streak from the origin.
    for sample in buf.trails().expect("trail enabled")[0] {
        assert_eq!(sample, Vector3::new(4.0, 5.0, 6.0));
    }
}

#[test]
fn pushed_particle_starts_with_a_flat_history() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(2);
    buf.enable_trail();
    buf.push(Vector3::new(-1.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    assert_eq!(
        buf.trails().expect("trail enabled")[0],
        [Vector3::new(-1.0, 0.0, 0.0); TRAIL_SAMPLES]
    );
}

#[test]
fn record_trail_pushes_newest_sample_to_the_front() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(1);
    buf.enable_trail();
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    for step in 1..=3 {
        buf.positions_mut()[0] = Vector3::new(step as f32, 0.0, 0.0);
        buf.record_trail(0.125, 0.125);
    }
    // Every step lands on a sample time, so each recorded sample is where
    // the particle was at the end of a step, newest first.
    let samples = buf.trails().expect("trail enabled")[0];
    assert_eq!(samples[0], Vector3::new(3.0, 0.0, 0.0));
    assert_eq!(samples[1], Vector3::new(3.0, 0.0, 0.0));
    assert_eq!(samples[2], Vector3::new(2.0, 0.0, 0.0));
    assert_eq!(samples[3], Vector3::new(1.0, 0.0, 0.0));
    // Older-than-history samples still hold the spawn point.
    assert_eq!(samples[4], Vector3::ZERO);
}

#[test]
fn record_trail_without_history_is_a_no_op() {
    let mut buf = ParticleBuffer::<Vector2>::with_capacity(1);
    buf.push(Vector2::ONE, Vector2::ZERO, 1.0);
    buf.record_trail(0.1, 0.1);
    assert!(buf.trails().is_none());
}

/// Move one particle along +X at one unit per second for `seconds`, in steps
/// of `dt`, recording its trail every `interval`; returns its history.
fn recorded_at(dt: f32, seconds: f32, interval: f32) -> [Vector3; TRAIL_SAMPLES] {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(1);
    buf.enable_trail();
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    let steps = (seconds / dt).round() as u32;
    for step in 1..=steps {
        buf.positions_mut()[0] = Vector3::new(step as f32 * dt, 0.0, 0.0);
        buf.record_trail(dt, interval);
    }
    buf.trails().expect("trail enabled")[0]
}

#[test]
fn trail_history_spans_the_same_time_at_any_frame_rate() {
    // Sampled every 1/8 s, a second of motion leaves the same ribbon whether
    // it ran at 16 or 64 steps per second. The times are exact in binary, so
    // rounding cannot move a sample across a step.
    let slow = recorded_at(0.0625, 1.0, 0.125);
    let fast = recorded_at(0.015625, 1.0, 0.125);
    for (a, b) in slow.iter().zip(&fast) {
        assert!((*a - *b).length() < 1e-3, "{slow:?} vs {fast:?}");
    }
    assert!((slow[0].x - 1.0).abs() < 1e-4, "the head follows the particle");
    assert!((slow[1].x - 1.0).abs() < 1e-4, "a sample was due at 1.0 s");
    assert!((slow[2].x - 0.875).abs() < 1e-4);
}

#[test]
fn a_long_step_fills_the_samples_it_owes_along_its_path() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(1);
    buf.enable_trail();
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.positions_mut()[0] = Vector3::new(3.0, 0.0, 0.0);
    // 3/8 s at a 1/8 s interval owes three samples, due at 1/8, 1/4 and 3/8
    // s, which the straight path from 0 to 3 passes at 1, 2 and 3.
    buf.record_trail(0.375, 0.125);
    let samples = buf.trails().expect("trail enabled")[0];
    assert_eq!(samples[0], Vector3::new(3.0, 0.0, 0.0));
    assert!((samples[1].x - 3.0).abs() < 1e-5, "a sample was due now");
    assert!((samples[2].x - 2.0).abs() < 1e-5);
    assert!((samples[3].x - 1.0).abs() < 1e-5);
    assert_eq!(samples[4], Vector3::ZERO, "the spawn point moves back");
}

#[test]
fn a_step_shorter_than_the_interval_only_moves_the_head() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(1);
    buf.enable_trail();
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.positions_mut()[0] = Vector3::UNIT_X;
    buf.record_trail(0.0625, 0.125);
    let samples = buf.trails().expect("trail enabled")[0];
    assert_eq!(samples[0], Vector3::UNIT_X);
    assert_eq!(samples[1], Vector3::ZERO);
}

#[test]
fn swap_remove_carries_trail_history_with_the_moved_particle() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(2);
    buf.enable_trail();
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.push(Vector3::new(9.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    // Kill the first particle: the survivor's ribbon must move with it, not
    // be inherited from the slot it landed in.
    buf.swap_remove(0);
    assert_eq!(buf.count(), 1);
    assert_eq!(
        buf.trails().expect("trail enabled")[0],
        [Vector3::new(9.0, 0.0, 0.0); TRAIL_SAMPLES]
    );
}

proptest! {
    /// The phase-gate property: after any sequence of push/swap_remove ops,
    /// the buffer stays contiguous and matches a reference `Vec` model that
    /// applies the identical swap-remove logic.
    #[test]
    fn swap_remove_keeps_buffer_contiguous(
        capacity in 1u32..=64,
        ops in proptest::collection::vec(op_strategy(), 0..300),
    ) {
        let mut buf = ParticleBuffer::<Vector3>::with_capacity(capacity);
        // Exercise swap-remove across an optional array too.
        buf.enable_color();

        // Reference model: each element is the unique tag of a live particle.
        let mut model: Vec<f32> = Vec::new();

        for op in ops {
            match op {
                Op::Push(tag) => {
                    let pos = Vector3::new(tag, 0.0, 0.0);
                    let result = buf.push(pos, Vector3::ZERO, 1.0);
                    if (model.len() as u32) < capacity {
                        prop_assert_eq!(result, Some(model.len() as u32));
                        model.push(tag);
                    } else {
                        prop_assert_eq!(result, None);
                    }
                }
                Op::SwapRemove(frac) => {
                    if model.is_empty() {
                        continue;
                    }
                    let count = model.len();
                    // Map fraction to a valid in-bounds index.
                    let idx = ((frac * count as f64) as usize).min(count - 1);

                    buf.swap_remove(idx as u32);

                    // Apply the same swap-remove logic to the model.
                    let last = model.len() - 1;
                    model.swap(idx, last);
                    model.pop();

                    // The value now at slot idx must match the model (which
                    // is the previously-last element, unless idx was last).
                    if idx < model.len() {
                        prop_assert_eq!(buf.positions()[idx].x, model[idx]);
                    }
                }
            }

            // Count agrees with the model.
            prop_assert_eq!(buf.count() as usize, model.len());

            // Every count-bounded slice is hole-free (length == count).
            prop_assert_eq!(buf.positions().len(), model.len());
            prop_assert_eq!(buf.velocities().len(), model.len());
            prop_assert_eq!(buf.ages().len(), model.len());
            prop_assert_eq!(buf.lifetimes().len(), model.len());
            prop_assert_eq!(buf.colors().map(<[Vector4]>::len), Some(model.len()));

            // The full live tag multiset matches the model exactly.
            let live: Vec<f32> = buf.positions().iter().map(|p| p.x).collect();
            prop_assert_eq!(&live, &model);
        }
    }
}
