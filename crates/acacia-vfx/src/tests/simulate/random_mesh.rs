// -----------------------------------------------------------------------
// Per-step spawn RNG decorrelation (sub-millisecond dt)
// -----------------------------------------------------------------------

/// A sphere-shape effect whose spawn position and speed are RNG-driven, so
/// reused vs. distinct random streams are observable in the spawned
/// particles.
fn sphere_effect(spawn_rate: f32) -> ParticleEffect {
    let mut effect = point_effect(spawn_rate, 1000.0);
    effect.initial.speed = ParticleValue::range(1.0, 5.0);
    effect.shape = EmitterShapeDesc::Sphere { radius: 1.0 };
    effect
}

#[test]
fn sub_millisecond_steps_draw_distinct_spawn_randomness() {
    // 100 us per step is sub-millisecond. Each particle's randomness is keyed
    // by its spawn index, so the second step's spawns differ from the first's
    // however short the steps are.
    let dt = 0.0001_f32; // 100 us, < 1 ms
    let effect = sphere_effect(0.0);

    let mut emitter = TestCpuSystem::new(AssetRef::new(AssetId::new()));
    emitter.set_seed(12345);
    emitter.set_max_particles(1000);

    // Step 1 spawns 2 particles (indices 0,1).
    emitter.emit(2);
    step_3d(&mut emitter, &effect, dt, Vector3::ZERO);
    assert_eq!(emitter.particle_count(), 2);
    let s1 = [emitter.particle_buffer().positions()[0], emitter.particle_buffer().positions()[1]];

    // Step 2 spawns 2 more (indices 2,3) a sub-millisecond later.
    emitter.emit(2);
    step_3d(&mut emitter, &effect, dt, Vector3::ZERO);
    assert_eq!(emitter.particle_count(), 4);
    let s2 = [emitter.particle_buffer().positions()[2], emitter.particle_buffer().positions()[3]];

    // The second step's spawns must not be a replay of the first step's
    assert!(
        s2[0] != s1[0] || s2[1] != s1[1],
        "consecutive sub-ms steps reused the same spawn RNG stream: {s1:?} vs {s2:?}"
    );
}

#[test]
fn fixed_seed_and_step_sequence_replays_identically() {
    // Determinism guarantee: the same seed driven through the same step/dt
    // sequence (including sub-ms steps) must reproduce identical particle
    // state bit-for-bit.
    let effect = sphere_effect(20_000.0);
    // A mix of sub-ms and normal steps.
    let dts = [0.0001_f32, 0.0001, 0.0002, 0.016, 0.0001, 0.005];

    let run = || {
        let mut e = TestCpuSystem::new(AssetRef::new(AssetId::new()));
        e.set_seed(99);
        e.set_max_particles(1000);
        for &dt in &dts {
            e.simulate_step(&effect, dt, Vector3::ZERO, Quaternion::IDENTITY).unwrap();
        }
        (
            e.particle_buffer().positions().to_vec(),
            e.particle_buffer().velocities().to_vec(),
            e.particle_buffer().lifetimes().to_vec(),
        )
    };

    let (pos_a, vel_a, life_a) = run();
    let (pos_b, vel_b, life_b) = run();
    assert_eq!(pos_a, pos_b, "positions diverged across identical replays");
    assert_eq!(vel_a, vel_b, "velocities diverged across identical replays");
    assert_eq!(life_a, life_b, "lifetimes diverged across identical replays");
    assert!(!pos_a.is_empty(), "expected the run to actually spawn");
}
