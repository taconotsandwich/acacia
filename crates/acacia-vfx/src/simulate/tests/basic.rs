#[test]
fn simulate_spawns_at_rate() {
    // rate 100, dt 0.01 over 100 steps => 100 spawns; long lifetime so none
    // die. (Hand-checked: 1 spawn per step.)
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    let effect = point_effect(100.0, 1000.0);
    for _ in 0..100 {
        step_3d(&mut emitter, &effect, 0.01, Vec3::ZERO);
    }
    assert_eq!(emitter.particle_count(), 100);
}

#[test]
fn age_kill_invariant_holds_after_step() {
    // Mixed lifetimes; after a step every live particle has age < lifetime.
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    let mut effect = point_effect(500.0, 0.05);
    effect.lifetime_range = (0.02, 0.1);
    for _ in 0..20 {
        step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
        let buf = emitter.particles();
        for i in 0..buf.count() as usize {
            assert!(
                buf.ages()[i] < buf.lifetimes()[i],
                "live particle past its lifetime: age {} >= lifetime {}",
                buf.ages()[i],
                buf.lifetimes()[i]
            );
        }
    }
}

#[test]
fn zero_lifetime_keeps_count_zero() {
    // lifetime_range [0,0]: spawned then immediately killed each frame.
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    let effect = point_effect(100.0, 0.0);
    for _ in 0..50 {
        step_3d(&mut emitter, &effect, 0.01, Vec3::ZERO);
        assert_eq!(emitter.particle_count(), 0);
    }
}

#[test]
fn capacity_does_not_overflow_and_keeps_running() {
    // rate far exceeds capacity; count saturates at max_particles, no panic.
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 10;
    let effect = point_effect(100000.0, 1000.0);
    for _ in 0..5 {
        step_3d(&mut emitter, &effect, 0.1, Vec3::ZERO);
    }
    assert_eq!(emitter.particle_count(), 10);
    assert!(emitter.particles().is_full());
}

#[test]
fn burst_spawns_exactly_count_on_crossing() {
    // count 50, time 0, cycles 0: exactly 50 on the frame crossing t=0,
    // none after. spawn_rate is 0 so only the burst contributes.
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    let mut effect = point_effect(0.0, 1000.0);
    effect.bursts = vec![Burst {
        time: 0.0,
        count: 50,
        cycles: 0,
        interval: 0.0,
    }];
    // The emitter starts at elapsed 0, so the first step's window is
    // [0, dt] (include_start) and the time=0 burst fires exactly once.
    step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
    assert_eq!(emitter.particle_count(), 50);
    // No re-fire on subsequent steps (later windows are half-open).
    step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
    step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
    assert_eq!(emitter.particle_count(), 50);
}

#[test]
fn zero_dt_first_frame_fires_time_zero_burst_once() {
    // Regression: the engine delivers dt == 0 on the very first frame
    // (Time::delta_secs starts at 0), so `elapsed` stays 0 across the first
    // two steps. A one-shot `time: 0` burst must still fire exactly N total
    // (not 2N): once on the zero-dt step, and never again on the next step.
    const N: u32 = 50;
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    let mut effect = point_effect(0.0, 1000.0); // no continuous rate
    effect.bursts = vec![Burst {
        time: 0.0,
        count: N,
        cycles: 0,
        interval: 0.0,
    }];

    // First frame: dt == 0 (the real first-frame delta). The burst fires.
    step_3d(&mut emitter, &effect, 0.0, Vec3::ZERO);
    // Second frame: dt > 0 but elapsed is still 0 going in. The old
    // `include_burst_start = elapsed_prev == 0.0` logic re-fired here for a
    // total of 2N; with the persistent emission-start signal it must not.
    step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
    assert_eq!(emitter.particle_count(), N, "time:0 burst double-fired");

    // And it stays put on further steps.
    step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
    assert_eq!(emitter.particle_count(), N);
}

#[test]
fn normal_first_frame_fires_time_zero_burst_once() {
    // The normal case (first frame already has dt > 0) still fires the
    // time:0 burst exactly once.
    const N: u32 = 25;
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    let mut effect = point_effect(0.0, 1000.0);
    effect.bursts = vec![Burst {
        time: 0.0,
        count: N,
        cycles: 0,
        interval: 0.0,
    }];
    step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
    assert_eq!(emitter.particle_count(), N);
    step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
    assert_eq!(emitter.particle_count(), N);
}

/// Inject a single particle by hand (no spawn) with a known velocity and a
/// long lifetime, matching the gravity test's setup.
fn emitter_with_one_particle(velocity: Vec3) -> ParticleSystem3D {
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1;
    *emitter.particles_mut() = ParticleBuffer::with_capacity(1);
    emitter.particles_mut().push(Vec3::ZERO, velocity, 1.0e9);
    emitter
}

#[test]
fn huge_dt_is_clamped_to_max_step() {
    // A single enormous delta after a hitch must not teleport the particle a
    // full 1000 s of motion. With velocity (1,0,0) the displacement is
    // clamped to velocity * MAX_DELTA_SECS, not velocity * 1000.
    let effect = point_effect(0.0, 1.0e9); // no spawning
    let mut emitter = emitter_with_one_particle(Vec3::new(1.0, 0.0, 0.0));
    step_3d(&mut emitter, &effect, 1000.0, Vec3::ZERO);
    let pos = emitter.particles().positions()[0];
    assert_eq!(
        pos,
        Vec3::new(MAX_DELTA_SECS, 0.0, 0.0),
        "huge dt was not clamped (would be ~1000 unclamped)"
    );
    // Age advanced by the clamped amount too (so a long-lived particle
    // survives rather than being aged out by a 1000 s jump).
    assert!((emitter.particles().ages()[0] - MAX_DELTA_SECS).abs() < 1e-6);
}

#[test]
fn non_finite_dt_produces_no_nan_and_does_not_integrate() {
    // A non-finite delta (NaN / +inf) must be rejected: no particle state
    // turns into NaN, the pre-existing particle does not move, and the step
    // spawns nothing (it is skipped entirely).
    let mut effect = point_effect(1000.0, 1.0e9); // would spawn if it ran
    effect.bursts = vec![Burst {
        time: 0.0,
        count: 10,
        cycles: 0,
        interval: 0.0,
    }];
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut emitter = emitter_with_one_particle(Vec3::new(2.0, -3.0, 4.0));
        step_3d(&mut emitter, &effect, bad, Vec3::ZERO);
        // No spawns / no integration: the single injected particle is all
        // that remains, unmoved.
        assert_eq!(
            emitter.particle_count(),
            1,
            "non-finite dt spawned/killed (dt = {bad})"
        );
        let pos = emitter.particles().positions()[0];
        let vel = emitter.particles().velocities()[0];
        assert!(
            pos.is_finite(),
            "position became non-finite (dt = {bad}): {pos:?}"
        );
        assert!(
            vel.is_finite(),
            "velocity became non-finite (dt = {bad}): {vel:?}"
        );
        assert_eq!(pos, Vec3::ZERO, "particle moved on a non-finite dt ({bad})");
        // elapsed is untouched by the skipped step.
        assert_eq!(emitter.elapsed(), 0.0);
    }
}

#[test]
fn pending_emit_is_drained_on_next_step() {
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    let effect = point_effect(0.0, 1000.0);
    emitter.emit(7);
    assert_eq!(emitter.pending_emit(), 7);
    step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
    assert_eq!(emitter.particle_count(), 7);
    assert_eq!(emitter.pending_emit(), 0);
}

#[test]
fn gpu_backend_skips_simulation() {
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    emitter.backend = ParticleBackend::Gpu;
    let effect = point_effect(100.0, 1000.0);
    for _ in 0..10 {
        step_3d(&mut emitter, &effect, 0.1, Vec3::ZERO);
    }
    assert_eq!(emitter.particle_count(), 0);
}

#[test]
fn paused_emitter_does_not_spawn() {
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    emitter.pause();
    let effect = point_effect(100.0, 1000.0);
    for _ in 0..10 {
        step_3d(&mut emitter, &effect, 0.1, Vec3::ZERO);
    }
    assert_eq!(emitter.particle_count(), 0);
}

#[test]
fn gravity_integration_matches_semi_implicit_euler() {
    // One particle (no spawn), gravity (0,-9.81,0), stepped N times.
    // Semi-implicit Euler overshoots analytic free-fall by 0.5*g*dt*t; the
    // modifier crate documents this. Assert pos.y within that tolerance.
    let dt = 1.0 / 60.0;
    let steps = 120;
    let g = -9.81_f32;

    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1;
    // No continuous spawn or bursts; inject one particle by hand. The
    // default buffer has zero capacity, so size it to 1 first (matching
    // what the lazy first-run sizing would do) before pushing — otherwise
    // the push is a no-op and the lazy resize would replace the buffer.
    *emitter.particles_mut() = ParticleBuffer::with_capacity(1);
    emitter.particles_mut().push(Vec3::ZERO, Vec3::ZERO, 1000.0);

    let effect = ParticleEffect {
        spawn_rate: 0.0,
        speed_range: (0.0, 0.0),
        lifetime_range: (1000.0, 1000.0),
        max_particles: 1,
        shape: EmitterShapeDesc::Point,
        modifiers: vec![ModifierDesc::Gravity {
            acceleration: Vec3::new(0.0, g, 0.0),
        }],
        ..Default::default()
    };

    for _ in 0..steps {
        step_3d(&mut emitter, &effect, dt, Vec3::ZERO);
    }

    let t = steps as f32 * dt;
    let py = emitter.particles().positions()[0].y;
    let vy = emitter.particles().velocities()[0].y;
    // Velocity is exact under Euler for constant acceleration.
    assert!(
        (vy - g * t).abs() < 1e-3,
        "vy = {vy}, expected ~= {}",
        g * t
    );
    // Position sits between analytic and (analytic - bias), bias = 0.5|g|dt*t.
    let analytic = 0.5 * g * t * t;
    let bias = 0.5 * (-g) * dt * t;
    assert!(
        py <= analytic + 1e-2 && py >= analytic - bias - 1e-2,
        "py = {py}, analytic = {analytic}, bias = {bias}"
    );
}

// -----------------------------------------------------------------------
// LOD
// -----------------------------------------------------------------------

#[test]
fn lod_reduced_band_halves_spawn_count() {
    // Same effect + interval; one emitter at full LOD (near band), one in the
    // reduced band (factor 0.5). The reduced emitter spawns ~half as many.
    let lod = crate::lod::LodConfig {
        near: 20.0,
        far: 50.0,
        factor: 0.5,
    };
    let mut effect = point_effect(100.0, 1000.0);
    effect.lod = Some(lod);

    let mut full = ParticleSystem3D::new(Handle::new(AssetId::new()));
    full.max_particles = 10_000;
    let mut reduced = ParticleSystem3D::new(Handle::new(AssetId::new()));
    reduced.max_particles = 10_000;

    for _ in 0..100 {
        // distance 10 => Full (scale 1.0); distance 35 => Reduced (0.5).
        full.simulate_step_with(
            &effect,
            0.01,
            Vec3::ZERO,
            |v| v,
            Some(10.0),
            true,
            None,
            None,
        );
        reduced.simulate_step_with(
            &effect,
            0.01,
            Vec3::ZERO,
            |v| v,
            Some(35.0),
            true,
            None,
            None,
        );
    }
    // Full = 100, Reduced ~= 50 (accumulator may carry a sub-1 fraction).
    assert_eq!(full.particle_count(), 100);
    assert_eq!(reduced.particle_count(), 50);
}

#[test]
fn lod_culled_band_spawns_nothing() {
    let lod = crate::lod::LodConfig {
        near: 20.0,
        far: 50.0,
        factor: 0.5,
    };
    let mut effect = point_effect(100.0, 1000.0);
    effect.lod = Some(lod);
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    for _ in 0..50 {
        // distance 100 => beyond far => scale 0.0.
        emitter.simulate_step_with(
            &effect,
            0.01,
            Vec3::ZERO,
            |v| v,
            Some(100.0),
            true,
            None,
            None,
        );
    }
    assert_eq!(emitter.particle_count(), 0);
}

#[test]
fn lod_absent_distance_uses_full_rate() {
    // An effect with LOD but no camera distance falls back to full rate.
    let mut effect = point_effect(100.0, 1000.0);
    effect.lod = Some(crate::lod::LodConfig::default());
    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    for _ in 0..100 {
        emitter.simulate_step_with(&effect, 0.01, Vec3::ZERO, |v| v, None, true, None, None);
    }
    assert_eq!(emitter.particle_count(), 100);
}
