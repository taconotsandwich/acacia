use super::*;
use glam::{Vec2, Vec3};

/// Identity transform at the origin (no rotation, zero emitter velocity).
fn identity_transform<V: ParticleVec>() -> SpawnTransform<V, impl Fn(V) -> V> {
    SpawnTransform {
        world_pos: V::zero(),
        world_vel: V::zero(),
        rotate: |v| v,
    }
}

/// A fixed-direction shape sampler: position ZERO, direction +X-like.
fn point_sampler<V: ParticleVec>() -> impl FnMut(&mut Rng) -> (V, V) {
    move |_rng| (V::zero(), V::zero())
}

fn params<'a, V, S>(sample: S, modifiers: &'a [Modifier<V>]) -> SpawnParams<'a, V, S>
where
    V: ParticleVec + Lerp,
    S: FnMut(&mut Rng) -> (V, V),
{
    SpawnParams {
        speed_range: (1.0, 1.0),
        lifetime_range: (1.0, 1.0),
        sample,
        modifiers,
    }
}

#[test]
fn accumulator_spawns_exact_count_over_steps() {
    // rate = 100, dt = 0.01 => exactly 1 per step => 100 over 100 steps.
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1000);
    let mut acc = 0.0;
    let mods: Vec<Modifier<Vec3>> = Vec::new();
    let xform = identity_transform::<Vec3>();
    let mut rng = Rng::new(1);
    for _ in 0..100 {
        let mut p = params(point_sampler::<Vec3>(), &mods);
        spawn_rate(
            &mut buf, &mut acc, 100.0, 1000, 0.01, &mut p, &xform, &mut rng,
        );
    }
    assert_eq!(buf.count(), 100);
}

#[test]
fn accumulator_carries_fractional_remainder() {
    // rate = 0.5, dt = 1.0 => +0.5 per step. No spawn on step 1 (acc 0.5),
    // one spawn on step 2 (acc 1.0 -> floor 1, carry 0.0).
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(10);
    let mut acc = 0.0;
    let mods: Vec<Modifier<Vec3>> = Vec::new();
    let xform = identity_transform::<Vec3>();
    let mut rng = Rng::new(2);

    let mut p = params(point_sampler::<Vec3>(), &mods);
    let n1 = spawn_rate(&mut buf, &mut acc, 0.5, 10, 1.0, &mut p, &xform, &mut rng);
    assert_eq!(n1, 0);
    assert!((acc - 0.5).abs() < 1e-6);

    let mut p = params(point_sampler::<Vec3>(), &mods);
    let n2 = spawn_rate(&mut buf, &mut acc, 0.5, 10, 1.0, &mut p, &xform, &mut rng);
    assert_eq!(n2, 1);
    assert!(acc.abs() < 1e-6);
    assert_eq!(buf.count(), 1);
}

#[test]
fn capacity_clamp_keeps_fractional_carry() {
    // Buffer holds 2, rate asks for 5 this frame. Spawn 2, drop 3, but the
    // accumulator still carries only its sub-1 fraction (0.0 here).
    let mut buf = ParticleBuffer::<Vec2>::with_capacity(2);
    let mut acc = 0.0;
    let mods: Vec<Modifier<Vec2>> = Vec::new();
    let xform = identity_transform::<Vec2>();
    let mut rng = Rng::new(3);
    let mut p = params(point_sampler::<Vec2>(), &mods);
    // rate*dt = 5.0.
    let n = spawn_rate(&mut buf, &mut acc, 5.0, 2, 1.0, &mut p, &xform, &mut rng);
    assert_eq!(n, 2);
    assert_eq!(buf.count(), 2);
    assert!(buf.is_full());
    // No panic / OOB, fractional carry is 0.
    assert!(acc.abs() < 1e-6);
}

#[test]
fn burst_one_shot_fires_once_on_crossing() {
    // count = 50, time = 0, cycles = 0: fires on the first step (window
    // [0, dt] with include_start), never again.
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1000);
    let mods: Vec<Modifier<Vec3>> = Vec::new();
    let xform = identity_transform::<Vec3>();
    let mut rng = Rng::new(4);
    let bursts = [Burst {
        time: 0.0,
        count: 50,
        cycles: 0,
        interval: 0.0,
    }];
    // First step: elapsed 0 -> 0.016, include_start = true => fires at t=0.
    let mut p = params(point_sampler::<Vec3>(), &mods);
    let n = spawn_bursts(
        &mut buf, &bursts, 1000, 0.0, 0.016, true, &mut p, &xform, &mut rng,
    );
    assert_eq!(n, 50);
    assert_eq!(buf.count(), 50);

    // Subsequent frames never re-fire (half-open, include_start = false).
    let mut p = params(point_sampler::<Vec3>(), &mods);
    let n2 = spawn_bursts(
        &mut buf, &bursts, 1000, 0.016, 1.0, false, &mut p, &xform, &mut rng,
    );
    assert_eq!(n2, 0);
    let mut p = params(point_sampler::<Vec3>(), &mods);
    let n3 = spawn_bursts(
        &mut buf, &bursts, 1000, 1.0, 2.0, false, &mut p, &xform, &mut rng,
    );
    assert_eq!(n3, 0);
    assert_eq!(buf.count(), 50);
}

#[test]
fn burst_at_time_zero_does_not_fire_without_include_start() {
    // Off the first frame, a half-open window (0, dt] must skip t == 0.
    let burst = Burst {
        time: 0.0,
        count: 5,
        cycles: 0,
        interval: 0.0,
    };
    assert_eq!(burst_fires_in_window(&burst, 0.0, 0.016, false), 0);
    assert_eq!(burst_fires_in_window(&burst, 0.0, 0.016, true), 1);
}

#[test]
fn burst_repeats_with_interval() {
    // time = 1, cycles = 2 (=> 3 fires), interval = 1 => fires at t=1,2,3.
    let burst = Burst {
        time: 1.0,
        count: 10,
        cycles: 2,
        interval: 1.0,
    };
    // Window (0, 1.5] catches the t=1 fire only.
    assert_eq!(burst_fires_in_window(&burst, 0.0, 1.5, false), 1);
    // Window (1.5, 3.0] catches t=2 and t=3.
    assert_eq!(burst_fires_in_window(&burst, 1.5, 3.0, false), 2);
    // Window (3.0, 100.0] catches nothing more.
    assert_eq!(burst_fires_in_window(&burst, 3.0, 100.0, false), 0);
    // A wide first window catches all 3.
    assert_eq!(burst_fires_in_window(&burst, -1.0, 10.0, false), 3);
}

#[test]
fn burst_count_is_capacity_clamped() {
    // Burst wants 50 but only 8 slots are free.
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(8);
    let mods: Vec<Modifier<Vec3>> = Vec::new();
    let xform = identity_transform::<Vec3>();
    let mut rng = Rng::new(5);
    let bursts = [Burst {
        time: 0.0,
        count: 50,
        cycles: 0,
        interval: 0.0,
    }];
    let mut p = params(point_sampler::<Vec3>(), &mods);
    let n = spawn_bursts(
        &mut buf, &bursts, 8, 0.0, 0.016, true, &mut p, &xform, &mut rng,
    );
    assert_eq!(n, 8);
    assert!(buf.is_full());
}

#[test]
fn pending_drains_subject_to_capacity() {
    let mut buf = ParticleBuffer::<Vec2>::with_capacity(4);
    let mods: Vec<Modifier<Vec2>> = Vec::new();
    let xform = identity_transform::<Vec2>();
    let mut rng = Rng::new(6);
    let mut p = params(point_sampler::<Vec2>(), &mods);
    let n = spawn_pending(&mut buf, 10, 4, &mut p, &xform, &mut rng);
    assert_eq!(n, 4);
    assert_eq!(buf.count(), 4);
}

#[test]
fn spawn_translates_position_by_emitter_world_pos() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    let mods: Vec<Modifier<Vec3>> = Vec::new();
    let xform = SpawnTransform {
        world_pos: Vec3::new(10.0, 20.0, 30.0),
        world_vel: Vec3::ZERO,
        rotate: |v| v,
    };
    let mut rng = Rng::new(7);
    // Shape sample: local pos ZERO, dir +Z.
    let mut p = SpawnParams {
        speed_range: (2.0, 2.0),
        lifetime_range: (5.0, 5.0),
        sample: |_rng: &mut Rng| (Vec3::ZERO, Vec3::Z),
        modifiers: &mods,
    };
    let n = spawn_pending(&mut buf, 1, 1, &mut p, &xform, &mut rng);
    assert_eq!(n, 1);
    // Position translated to the emitter; velocity = dir * speed.
    assert_eq!(buf.positions()[0], Vec3::new(10.0, 20.0, 30.0));
    assert_eq!(buf.velocities()[0], Vec3::new(0.0, 0.0, 2.0));
    assert_eq!(buf.lifetimes()[0], 5.0);
}

#[test]
fn inherit_velocity_initial_added_at_spawn() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    // factor 0.5 of emitter velocity (0,0,10) => +(0,0,5).
    let mods = vec![Modifier::InheritVelocity {
        factor: 0.5,
        mode: InheritMode::Initial,
    }];
    let xform = SpawnTransform {
        world_pos: Vec3::ZERO,
        world_vel: Vec3::new(0.0, 0.0, 10.0),
        rotate: |v| v,
    };
    let mut rng = Rng::new(8);
    let mut p = SpawnParams {
        speed_range: (1.0, 1.0),
        lifetime_range: (1.0, 1.0),
        sample: |_rng: &mut Rng| (Vec3::ZERO, Vec3::X),
        modifiers: &mods,
    };
    spawn_pending(&mut buf, 1, 1, &mut p, &xform, &mut rng);
    // velocity = dir*speed (1,0,0) + inherited (0,0,5).
    assert_eq!(buf.velocities()[0], Vec3::new(1.0, 0.0, 5.0));
}

#[test]
fn inherit_velocity_current_is_not_applied_at_spawn() {
    // Only `Initial` is folded in at spawn; `Current` is a per-frame modifier.
    let mods = vec![Modifier::InheritVelocity {
        factor: 1.0,
        mode: InheritMode::Current,
    }];
    let inherited = initial_inherited_velocity(&mods, Vec3::new(9.0, 9.0, 9.0));
    assert_eq!(inherited, Vec3::ZERO);
}

// -- Shared count helpers (used by both CPU and GPU spawn paths) --

#[test]
fn rate_spawn_count_matches_accumulator() {
    // rate 100, dt 0.01 => 1 per step (carry never reaches a second whole).
    let mut acc = 0.0;
    let mut total = 0u32;
    for _ in 0..100 {
        total += rate_spawn_count(&mut acc, 100.0, 0.01);
    }
    assert_eq!(total, 100);
    assert!(acc.abs() < 1e-4);
}

#[test]
fn rate_spawn_count_carries_fraction() {
    // rate 0.5, dt 1.0 => 0 then 1 (carry crosses 1.0 on the second call).
    let mut acc = 0.0;
    assert_eq!(rate_spawn_count(&mut acc, 0.5, 1.0), 0);
    assert!((acc - 0.5).abs() < 1e-6);
    assert_eq!(rate_spawn_count(&mut acc, 0.5, 1.0), 1);
    assert!(acc.abs() < 1e-6);
}

#[test]
fn rate_spawn_count_ignores_non_finite_rate() {
    // A NaN or inf rate (malformed asset) must not poison the accumulator or
    // spawn anything; a valid call afterwards resumes from the clean carry.
    let mut acc = 0.0;
    assert_eq!(rate_spawn_count(&mut acc, f32::NAN, 0.016), 0);
    assert!(
        acc.is_finite() && acc == 0.0,
        "NaN rate poisoned accumulator"
    );
    assert_eq!(rate_spawn_count(&mut acc, f32::INFINITY, 0.016), 0);
    assert!(
        acc.is_finite() && acc == 0.0,
        "inf rate poisoned accumulator"
    );

    // Pre-existing carry survives a poisoned call and continuous emission
    // recovers on the next valid frame.
    let mut acc = 0.75;
    assert_eq!(rate_spawn_count(&mut acc, f32::NAN, 0.016), 0);
    assert!((acc - 0.75).abs() < 1e-6);
    assert_eq!(rate_spawn_count(&mut acc, 100.0, 0.01), 1);
}

#[test]
fn rate_spawn_count_ignores_negative_rate() {
    // A negative rate contributes nothing and never drains the carry.
    let mut acc = 0.5;
    assert_eq!(rate_spawn_count(&mut acc, -100.0, 0.5), 0);
    assert!((acc - 0.5).abs() < 1e-6);
}

#[test]
fn spawn_one_sanitizes_non_finite_speed_and_lifetime() {
    // Malformed speed/lifetime ranges must not put NaN into the buffer.
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(4);
    let mut acc = 0.0;
    let mods: Vec<Modifier<Vec3>> = Vec::new();
    let xform = identity_transform::<Vec3>();
    let mut rng = Rng::new(7);
    let mut p = SpawnParams {
        speed_range: (f32::NAN, f32::NAN),
        lifetime_range: (f32::INFINITY, f32::INFINITY),
        sample: point_sampler::<Vec3>(),
        modifiers: &mods,
    };
    let n = spawn_rate(&mut buf, &mut acc, 1.0, 4, 1.0, &mut p, &xform, &mut rng);
    assert_eq!(n, 1);
    assert!(buf.velocities()[0].is_finite(), "NaN speed leaked velocity");
    assert!(buf.positions()[0].is_finite(), "NaN speed leaked position");
    let lifetime = buf.lifetimes()[0];
    assert!(
        lifetime.is_finite() && lifetime >= 0.0,
        "lifetime not sanitized"
    );
}

#[test]
fn burst_spawn_count_sums_fires_times_count() {
    // One burst of 50 at t=0 fires once in the inclusive-start first window.
    let bursts = [Burst {
        time: 0.0,
        count: 50,
        cycles: 0,
        interval: 0.0,
    }];
    assert_eq!(burst_spawn_count(&bursts, 0.0, 0.016, true), 50);
    // Half-open windows past t=0 fire nothing.
    assert_eq!(burst_spawn_count(&bursts, 0.016, 1.0, false), 0);

    // Repeating burst (3 fires of 10) all caught in a wide window = 30.
    let repeating = [Burst {
        time: 1.0,
        count: 10,
        cycles: 2,
        interval: 1.0,
    }];
    assert_eq!(burst_spawn_count(&repeating, -1.0, 10.0, false), 30);
}
