// -----------------------------------------------------------------------
// Global budget
// -----------------------------------------------------------------------

/// Mirror the `vfx_budget_begin_frame` system: reset the budget and account
/// every emitter's existing live count before any of them spawn.
fn budget_begin_frame_3d(budget: &mut crate::budget::VfxBudget, emitters: &[&CpuParticleSystem3D]) {
    budget.begin_frame();
    for e in emitters {
        budget.account(e.particle_count());
    }
}

#[test]
fn global_budget_caps_combined_live_count() {
    // Two emitters each demand 100/frame * many frames, but the shared budget
    // caps the combined live total at 120. Neither loses existing particles.
    let effect = point_effect(100.0, 1000.0);
    let mut a = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    a.max_particles = 1000;
    let mut b = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    b.max_particles = 1000;

    let mut budget = crate::budget::VfxBudget::with_global_budget(120);

    let mut max_combined = 0;
    for _ in 0..10 {
        // Pre-account both emitters' existing particles (as the ECS
        // begin-frame system does) before either spawns.
        budget_begin_frame_3d(&mut budget, &[&a, &b]);
        step_with(
            &mut a,
            &effect,
            0.1,
            Vec3::ZERO,
            None,
            true,
            Some(&mut budget),
            None,
        );
        step_with(
            &mut b,
            &effect,
            0.1,
            Vec3::ZERO,
            None,
            true,
            Some(&mut budget),
            None,
        );
        let combined = a.particle_count() + b.particle_count();
        max_combined = max_combined.max(combined);
        // Invariant every frame: combined live never exceeds the budget.
        assert!(combined <= 120, "combined {combined} exceeded budget 120");
    }
    // The budget is actually reached (not just trivially under).
    assert_eq!(max_combined, 120);
}

#[test]
fn global_budget_never_kills_existing_particles() {
    // Fill emitter A to 100 with a generous budget, then run a frame whose
    // budget is smaller than A's live count: A keeps all 100, and B (sharing
    // the now-tight budget) spawns nothing.
    let effect = point_effect(100.0, 1000.0);
    let mut a = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    a.max_particles = 1000;
    let mut b = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    b.max_particles = 1000;

    let mut budget = crate::budget::VfxBudget::with_global_budget(100);
    // 10/frame (rate 100 * dt 0.1); 12 frames saturates A at the budget 100.
    for _ in 0..12 {
        budget_begin_frame_3d(&mut budget, &[&a, &b]);
        step_with(
            &mut a,
            &effect,
            0.1,
            Vec3::ZERO,
            None,
            true,
            Some(&mut budget),
            None,
        );
    }
    assert_eq!(a.particle_count(), 100);

    // Now the budget (80) is smaller than A's live count (100).
    let mut tight = crate::budget::VfxBudget::with_global_budget(80);
    budget_begin_frame_3d(&mut tight, &[&a, &b]);
    step_with(
        &mut a,
        &effect,
        0.1,
        Vec3::ZERO,
        None,
        true,
        Some(&mut tight),
        None,
    );
    step_with(
        &mut b,
        &effect,
        0.1,
        Vec3::ZERO,
        None,
        true,
        Some(&mut tight),
        None,
    );
    // A is never trimmed; B is throttled to zero (remaining headroom is 0).
    assert_eq!(a.particle_count(), 100);
    assert_eq!(b.particle_count(), 0);
}

// -----------------------------------------------------------------------
// Death events
// -----------------------------------------------------------------------

#[test]
fn death_events_emitted_one_per_killed_particle() {
    // Burst 10 particles with a short lifetime; once they age out, one death
    // event per particle is captured with the particle's last position.
    let mut effect = point_effect(0.0, 0.05);
    effect.events.death = true;
    effect.emission.bursts = vec![Burst::once(0.0, 10)];

    let mut emitter = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 100;

    // Frame 1: burst spawns 10 (none die yet at age 0 < 0.05).
    step_with(
        &mut emitter,
        &effect,
        0.01,
        Vec3::new(1.0, 2.0, 3.0),
        None,
        true,
        None,
        None,
    );
    assert_eq!(emitter.particle_count(), 10);
    assert!(emitter.death_events().is_empty());

    // Step until all 10 have aged past their lifetime, collecting events.
    let mut total = 0;
    for _ in 0..20 {
        step_with(
            &mut emitter,
            &effect,
            0.02,
            Vec3::new(1.0, 2.0, 3.0),
            None,
            true,
            None,
            None,
        );
        let drained = emitter.take_death_events();
        for e in &drained {
            // Point shape, zero speed => particle never moves from the
            // emitter world position.
            assert_eq!(e.position, Vec3::new(1.0, 2.0, 3.0));
            assert_eq!(e.lifetime, 0.05);
        }
        total += drained.len();
    }
    assert_eq!(total, 10);
    assert_eq!(emitter.particle_count(), 0);
}

#[test]
fn death_events_not_captured_when_disabled() {
    // Default effect (events.death = false): the fast kill path runs and no
    // events accumulate even as particles die.
    let mut effect = point_effect(0.0, 0.05);
    effect.emission.bursts = vec![Burst::once(0.0, 5)];
    assert!(!effect.events.death);
    let mut emitter = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 100;
    for _ in 0..20 {
        step_3d(&mut emitter, &effect, 0.02, Vec3::ZERO);
        assert!(emitter.death_events().is_empty());
    }
    assert_eq!(emitter.particle_count(), 0);
}

// -----------------------------------------------------------------------
// Collision events
// -----------------------------------------------------------------------

struct AlwaysHitProvider;

impl CollisionProvider for AlwaysHitProvider {
    fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent> {
        assert_eq!(layers, 0xA5A5);
        Some(ParticleCollisionEvent::new(
            curr,
            (prev - curr).normalize_or_zero(),
            Some(Entity::new(42, 1)),
        ))
    }
}

#[test]
fn collision_events_are_captured_when_enabled_and_provider_hits() {
    let mut effect = point_effect(0.0, 10.0);
    effect.initial.speed = ParticleValue::constant(1.0);
    effect.events.collision = true;
    effect.collision.mode = CollisionMode::World;
    effect.collision.layers = 0xA5A5;
    effect.emission.bursts = vec![Burst::once(0.0, 1)];

    let mut emitter = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 10;
    let provider = AlwaysHitProvider;
    step_colliding(
        &mut emitter,
        &effect,
        0.1,
        Vec3::ZERO,
        None,
        true,
        None,
        None,
        Some(&provider),
    );

    let events = emitter.collision_events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].collided, Some(Entity::new(42, 1)));

    let drained = emitter.take_collision_events();
    assert_eq!(drained.len(), 1);
    assert!(emitter.collision_events().is_empty());
}

#[test]
fn collision_events_not_captured_when_disabled() {
    let mut effect = point_effect(0.0, 10.0);
    effect.initial.speed = ParticleValue::constant(1.0);
    effect.emission.bursts = vec![Burst::once(0.0, 1)];
    assert!(!effect.events.collision);

    let mut emitter = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 10;
    let provider = AlwaysHitProvider;
    step_colliding(
        &mut emitter,
        &effect,
        0.1,
        Vec3::ZERO,
        None,
        true,
        None,
        None,
        Some(&provider),
    );

    assert!(emitter.collision_events().is_empty());
}

// -----------------------------------------------------------------------
// Off-screen culling toggle
// -----------------------------------------------------------------------

#[test]
fn culled_emitter_keeps_simulating_when_off_screen_enabled() {
    // simulate_off_screen = true (default): a culled (visible = false)
    // emitter still advances elapsed and spawns.
    let effect = point_effect(100.0, 1000.0); // culling default = true
    let mut emitter = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    for _ in 0..10 {
        step_with(
            &mut emitter,
            &effect,
            0.1,
            Vec3::ZERO,
            None,
            false,
            None,
            None,
        );
    }
    assert!(
        (emitter.playback_time() - 1.0).abs() < 1e-5,
        "elapsed = {}",
        emitter.playback_time()
    );
    assert!(emitter.particle_count() > 0);
}

#[test]
fn culled_emitter_freezes_when_off_screen_disabled() {
    // simulate_off_screen = false: a culled emitter freezes — elapsed stays
    // 0 and nothing spawns.
    let mut effect = point_effect(100.0, 1000.0);
    effect.culling.simulate_off_screen = false;
    let mut emitter = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 1000;
    for _ in 0..10 {
        step_with(
            &mut emitter,
            &effect,
            0.1,
            Vec3::ZERO,
            None,
            false,
            None,
            None,
        );
    }
    assert_eq!(emitter.playback_time(), 0.0);
    assert_eq!(emitter.particle_count(), 0);

    // When visible again, it resumes (elapsed advances, particles spawn).
    step_with(
        &mut emitter,
        &effect,
        0.1,
        Vec3::ZERO,
        None,
        true,
        None,
        None,
    );
    assert!(emitter.playback_time() > 0.0);
    assert!(emitter.particle_count() > 0);
}
