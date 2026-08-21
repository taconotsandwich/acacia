#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    #[test]
    fn emitter_state_default_is_playing() {
        assert_eq!(EmitterState::default(), EmitterState::Playing);
    }

    #[test]
    fn backend_default_is_cpu() {
        assert_eq!(ParticleBackend::default(), ParticleBackend::Cpu);
    }

    #[test]
    fn new_records_effect_id_and_starts_playing() {
        let id = AssetId::new();
        let emitter = ParticleSystem3D::new(Handle::new(id));
        assert_eq!(emitter.effect.id(), id);
        assert!(emitter.is_playing());
        assert!(!emitter.is_paused());
        assert!(emitter.auto_play);
        assert_eq!(emitter.particle_count(), 0);
    }

    #[test]
    fn taking_event_buffers_preserves_internal_capacity() {
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));

        emitter.death_events.reserve(4);
        let death_capacity = emitter.death_events.capacity();
        emitter
            .death_events
            .push(crate::events::ParticleDeathEvent {
                position: Vec3::ONE,
                velocity: Vec3::ZERO,
                lifetime: 1.0,
            });

        let deaths = emitter.take_death_events();
        assert_eq!(deaths.len(), 1);
        assert!(emitter.death_events.is_empty());
        assert_eq!(emitter.death_events.capacity(), death_capacity);

        emitter.collision_events.reserve(4);
        let collision_capacity = emitter.collision_events.capacity();
        emitter
            .collision_events
            .push(crate::events::ParticleCollisionEvent {
                position: Vec3::ZERO,
                normal: Vec3::Y,
                collided: None,
            });

        let collisions = emitter.take_collision_events();
        assert_eq!(collisions.len(), 1);
        assert!(emitter.collision_events.is_empty());
        assert_eq!(emitter.collision_events.capacity(), collision_capacity);
    }

    #[test]
    fn draining_event_buffers_preserves_internal_capacity() {
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));

        emitter.death_events.reserve(4);
        let death_capacity = emitter.death_events.capacity();
        emitter
            .death_events
            .push(crate::events::ParticleDeathEvent {
                position: Vec3::ONE,
                velocity: Vec3::ZERO,
                lifetime: 1.0,
            });

        let deaths = emitter.drain_death_events().count();
        assert_eq!(deaths, 1);
        assert!(emitter.death_events.is_empty());
        assert_eq!(emitter.death_events.capacity(), death_capacity);

        emitter.collision_events.reserve(4);
        let collision_capacity = emitter.collision_events.capacity();
        emitter
            .collision_events
            .push(crate::events::ParticleCollisionEvent {
                position: Vec3::ZERO,
                normal: Vec3::Y,
                collided: None,
            });

        let collisions = emitter.drain_collision_events().count();
        assert_eq!(collisions, 1);
        assert!(emitter.collision_events.is_empty());
        assert_eq!(emitter.collision_events.capacity(), collision_capacity);
    }

    #[test]
    fn state_machine_play_pause_stop_restart() {
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 16;

        // new -> playing
        assert!(emitter.is_playing());

        // emit queues particles for the next simulate step (no immediate spawn).
        emitter.emit(4);
        assert_eq!(emitter.pending_emit(), 4);
        emitter.pause();
        assert!(emitter.is_paused());
        assert!(!emitter.is_playing());
        // Pause retains both live particles and the pending queue.
        assert_eq!(emitter.pending_emit(), 4);

        // stop -> not playing, particles cleared and pending queue reset.
        emitter.stop();
        assert!(!emitter.is_playing());
        assert_eq!(emitter.state(), EmitterState::Stopped);
        assert_eq!(emitter.particle_count(), 0);
        assert_eq!(emitter.pending_emit(), 0);

        // emit while stopped is a no-op.
        emitter.emit(4);
        assert_eq!(emitter.pending_emit(), 0);

        // restart -> playing again.
        emitter.restart();
        assert!(emitter.is_playing());
        assert_eq!(emitter.particle_count(), 0);
        emitter.emit(2);
        assert_eq!(emitter.pending_emit(), 2);
    }

    #[test]
    fn emit_queues_pending_and_accumulates() {
        let mut emitter = ParticleSystem2D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 5;
        // emit no longer spawns directly; it accumulates a pending count that
        // the simulate step drains (and caps at max_particles).
        emitter.emit(10);
        assert_eq!(emitter.particle_count(), 0);
        assert_eq!(emitter.pending_emit(), 10);
        // Repeated calls in one frame add up.
        emitter.emit(3);
        assert_eq!(emitter.pending_emit(), 13);
    }

    #[test]
    fn emit_while_stopped_queues_nothing() {
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.stop();
        emitter.emit(4);
        assert_eq!(emitter.pending_emit(), 0);
    }

    #[test]
    fn clear_resets_particles_accumulator_and_pending() {
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 8;
        emitter.emit(3);
        emitter.clear();
        assert_eq!(emitter.particle_count(), 0);
        assert_eq!(emitter.pending_emit(), 0);
    }

    #[test]
    fn emitter_2d_constructs_and_plays() {
        let id = AssetId::new();
        let emitter = ParticleSystem2D::new(Handle::new(id));
        assert_eq!(emitter.effect.id(), id);
        assert!(emitter.is_playing());
    }

    #[test]
    fn emitter_serde_round_trip_authored_fields() {
        let id = AssetId::new();
        let mut emitter = ParticleSystem3D::from_ref(AssetRef::new(id));
        emitter.backend = ParticleBackend::Gpu;
        emitter.seed = 42;
        emitter.max_particles = 512;
        emitter.auto_play = false;

        let json = serde_json::to_string(&emitter).expect("serialize");
        let parsed: ParticleSystem3D = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.effect.id(), id);
        assert_eq!(parsed.backend, ParticleBackend::Gpu);
        assert_eq!(parsed.seed, 42);
        assert_eq!(parsed.max_particles, 512);
        assert!(!parsed.auto_play);
        // Runtime-only fields rebuild from the authored data: `auto_play = false`
        // deserializes to a Stopped (non-playing) emitter, not Playing.
        assert_eq!(parsed.particle_count(), 0);
        assert!(!parsed.is_playing());
        assert_eq!(parsed.state(), EmitterState::Stopped);
    }

    #[test]
    fn auto_play_true_default_starts_playing() {
        // The default (and `new`/`from_ref`) keep auto_play = true -> Playing.
        let emitter = ParticleSystem3D::default();
        assert!(emitter.auto_play);
        assert!(emitter.is_playing());
        assert_eq!(emitter.state(), EmitterState::Playing);
    }

    /// Round-trip an emitter through JSON with `auto_play` set as requested.
    /// Serializing a real emitter avoids hardcoding the (Uuid-string) `effect`
    /// wire format; the runtime `state` is rebuilt from `auto_play` on the way
    /// back in.
    fn deserialize_emitter_with_auto_play(auto_play: bool) -> ParticleSystem3D {
        let emitter = ParticleSystem3D {
            auto_play,
            ..Default::default()
        };
        let json = serde_json::to_string(&emitter).expect("serialize");
        serde_json::from_str(&json).expect("deserialize")
    }

    #[test]
    fn auto_play_false_deserializes_to_non_playing() {
        // A node/asset authored with auto_play = false must NOT auto-start: it
        // deserializes straight into a non-playing (Stopped) state.
        let emitter = deserialize_emitter_with_auto_play(false);
        assert!(!emitter.auto_play);
        assert!(!emitter.is_playing());
        assert_eq!(emitter.state(), EmitterState::Stopped);
    }

    #[test]
    fn auto_play_false_emits_nothing_until_play() {
        // Build an auto_play = false emitter (via the serialized path) and an
        // effect that would spawn briskly. Until Play() is called the simulate
        // step is gated off, so no particles appear; after Play() it emits.
        let mut emitter = deserialize_emitter_with_auto_play(false);
        emitter.max_particles = 64;
        let effect = ParticleEffect {
            spawn_rate: 100.0,
            speed_range: (1.0, 1.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 64,
            ..Default::default()
        };

        // Not playing -> simulate is a no-op, nothing spawns.
        assert!(!emitter.is_playing());
        emitter.simulate_step(&effect, 0.1, Vec3::ZERO, |v| v);
        assert_eq!(emitter.particle_count(), 0);

        // After Play() the emitter spawns on the next step.
        emitter.play();
        assert!(emitter.is_playing());
        emitter.simulate_step(&effect, 0.1, Vec3::ZERO, |v| v);
        assert!(emitter.particle_count() > 0);
    }

    #[test]
    fn auto_play_true_emits_immediately() {
        // The default auto_play = true emitter spawns on the first step without
        // any explicit Play() call.
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 64;
        assert!(emitter.is_playing());
        let effect = ParticleEffect {
            spawn_rate: 100.0,
            speed_range: (1.0, 1.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 64,
            ..Default::default()
        };
        emitter.simulate_step(&effect, 0.1, Vec3::ZERO, |v| v);
        assert!(emitter.particle_count() > 0);
    }

    // -----------------------------------------------------------------------
    // GPU spawn step (CPU-side spawn-count bookkeeping for the GPU backend)
    // -----------------------------------------------------------------------

    fn gpu_point_effect(spawn_rate: f32) -> ParticleEffect {
        ParticleEffect {
            spawn_rate,
            speed_range: (1.0, 1.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 1000,
            ..Default::default()
        }
    }

    #[test]
    fn gpu_spawn_step_none_for_cpu_backend() {
        // The GPU spawn step only drives Gpu-backed emitters.
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        assert_eq!(emitter.backend, ParticleBackend::Cpu);
        let effect = gpu_point_effect(100.0);
        assert!(emitter
            .gpu_spawn_step(&effect, 0.1, Vec3::ZERO, None, true, None)
            .is_none());
    }

    #[test]
    fn gpu_spawn_step_counts_match_cpu_rate() {
        // rate 100, dt 0.01 => exactly 1 spawn per step (same arithmetic as the
        // CPU spawn_rate accumulator), so 100 steps request 100 total.
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let effect = gpu_point_effect(100.0);

        let mut total = 0u32;
        for _ in 0..100 {
            let step = emitter
                .gpu_spawn_step(&effect, 0.01, Vec3::ZERO, None, true, None)
                .expect("gpu emitter yields a step");
            total += step.spawn_count;
        }
        assert_eq!(total, 100);
    }

    #[test]
    fn gpu_spawn_step_includes_bursts_and_pending() {
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        emitter.emit(7); // scripted pending
        let mut effect = gpu_point_effect(0.0);
        effect.bursts = vec![crate::effect::Burst {
            time: 0.0,
            count: 50,
            cycles: 0,
            interval: 0.0,
        }];
        // First step: burst (50) at t=0 + drained pending (7) = 57.
        let step = emitter
            .gpu_spawn_step(&effect, 0.016, Vec3::ZERO, None, true, None)
            .unwrap();
        assert_eq!(step.spawn_count, 57);
        assert_eq!(emitter.pending_emit(), 0);
        // Next step: no rate, burst already fired -> 0.
        let step2 = emitter
            .gpu_spawn_step(&effect, 0.016, Vec3::ZERO, None, true, None)
            .unwrap();
        assert_eq!(step2.spawn_count, 0);
    }

    #[test]
    fn gpu_spawn_step_clamped_by_budget() {
        // A tight global budget caps the GPU spawn count (existing particles are
        // never killed; only spawns are throttled — same rule as the CPU path).
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let effect = gpu_point_effect(1000.0); // wants 100 at dt 0.1

        let mut budget = crate::budget::VfxBudget::with_global_budget(30);
        budget.begin_frame();
        let step = emitter
            .gpu_spawn_step(&effect, 0.1, Vec3::ZERO, None, true, Some(&mut budget))
            .unwrap();
        // Clamped to the 30 the budget allows.
        assert_eq!(step.spawn_count, 30);
        assert_eq!(budget.frame_remaining(), 0);
    }

    #[test]
    fn gpu_spawn_step_paused_returns_none() {
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        emitter.pause();
        let effect = gpu_point_effect(100.0);
        assert!(emitter
            .gpu_spawn_step(&effect, 0.1, Vec3::ZERO, None, true, None)
            .is_none());
    }

    #[test]
    fn gpu_spawn_step_frozen_when_culled_offscreen_disabled() {
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let mut effect = gpu_point_effect(100.0);
        effect.culling.simulate_off_screen = false;
        // Culled (visible = false) + off-screen sim disabled -> frozen (None).
        assert!(emitter
            .gpu_spawn_step(&effect, 0.1, Vec3::ZERO, None, false, None)
            .is_none());
        assert_eq!(emitter.elapsed(), 0.0);
    }

    #[test]
    fn gpu_spawn_step_time_zero_burst_fires_once_across_zero_dt_first_frame() {
        // Regression (GPU-side S3): the engine delivers dt == 0 on the very first
        // frame, so `elapsed` stays 0 across the first two steps. A one-shot
        // `time: 0` burst must fire exactly N total (not 2N): the dt==0 first
        // frame is SKIPPED (no spawn), and the following real frame fires it once.
        const N: u32 = 50;
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let mut effect = gpu_point_effect(0.0); // no continuous rate
        effect.bursts = vec![crate::effect::Burst {
            time: 0.0,
            count: N,
            cycles: 0,
            interval: 0.0,
        }];

        // First frame: dt == 0 (the real first-frame delta). Skipped entirely:
        // no step yielded, nothing spawned, elapsed untouched.
        assert!(
            emitter
                .gpu_spawn_step(&effect, 0.0, Vec3::ZERO, None, true, None)
                .is_none(),
            "dt==0 first frame must be skipped (no spawn)"
        );
        assert_eq!(
            emitter.elapsed(),
            0.0,
            "skipped dt==0 must not advance elapsed"
        );

        // Second frame: dt > 0, elapsed still 0 going in -> the burst fires once.
        let step = emitter
            .gpu_spawn_step(&effect, 0.016, Vec3::ZERO, None, true, None)
            .expect("first advancing frame yields a step");
        assert_eq!(step.spawn_count, N, "time:0 burst must fire exactly once");

        // Third frame: elapsed > 0 now, the one-shot burst never re-fires.
        let step3 = emitter
            .gpu_spawn_step(&effect, 0.016, Vec3::ZERO, None, true, None)
            .expect("step");
        assert_eq!(step3.spawn_count, 0, "one-shot burst must not re-fire");
    }

    #[test]
    fn gpu_spawn_step_skips_non_positive_dt_preserving_state() {
        // dt <= 0 (and non-finite) is skipped without draining pending or
        // advancing elapsed/accumulator — mirrors the CPU sim's dt guard.
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        emitter.emit(9); // scripted pending must survive a skipped step
        let effect = gpu_point_effect(1000.0); // would spawn ~16 at dt 0.016

        for bad in [0.0_f32, -0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(
                emitter
                    .gpu_spawn_step(&effect, bad, Vec3::ZERO, None, true, None)
                    .is_none(),
                "dt = {bad} must skip (no step)"
            );
            assert_eq!(
                emitter.elapsed(),
                0.0,
                "elapsed must be untouched (dt={bad})"
            );
            assert_eq!(
                emitter.pending_emit(),
                9,
                "pending_emit must survive a skipped step (dt={bad})"
            );
        }

        // The first real step then spawns the rate (16) + the preserved pending (9).
        let step = emitter
            .gpu_spawn_step(&effect, 0.016, Vec3::ZERO, None, true, None)
            .expect("real step yields work");
        assert_eq!(step.spawn_count, 16 + 9);
        assert_eq!(emitter.pending_emit(), 0);
    }

    #[test]
    fn gpu_spawn_step_clamps_huge_dt() {
        // A huge dt (post-hitch) is clamped to MAX_DELTA_SECS so elapsed advances
        // by at most the cap, not the raw delta.
        let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let effect = gpu_point_effect(0.0);
        let step = emitter
            .gpu_spawn_step(&effect, 1000.0, Vec3::ZERO, None, true, None)
            .expect("step");
        assert_eq!(step.elapsed, crate::simulate::MAX_DELTA_SECS);
        assert_eq!(emitter.elapsed(), crate::simulate::MAX_DELTA_SECS);
    }
}
