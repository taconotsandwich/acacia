use super::*;

fn modifiers(list: Vec<ModifierDesc>) -> ParticleEffect {
    ParticleEffect {
        modifiers: list,
        ..Default::default()
    }
}

fn gravity() -> ModifierDesc {
    ModifierDesc::Gravity {
        acceleration: Vec3::new(0.0, -9.8, 0.0),
    }
}

fn drag() -> ModifierDesc {
    ModifierDesc::LinearDrag { drag: 0.5 }
}

fn limit() -> ModifierDesc {
    ModifierDesc::LimitVelocity {
        max_speed: 3.0,
        damping: 1.0,
    }
}

fn inherit(mode: InheritModeDesc) -> ModifierDesc {
    ModifierDesc::InheritVelocity { factor: 0.5, mode }
}

#[test]
fn modifiers_in_the_gpu_kernel_order_stay_on_the_gpu() {
    let effect = modifiers(vec![
        gravity(),
        ModifierDesc::Noise {
            frequency: 1.0,
            amplitude: 1.0,
            octaves: 1,
            scroll_speed: 0.0,
        },
        drag(),
        limit(),
        inherit(InheritModeDesc::Current),
        inherit(InheritModeDesc::Current),
    ]);
    assert_eq!(cpu_only_reason(&effect), None);
}

#[test]
fn a_speed_limit_before_gravity_runs_on_the_cpu() {
    // The kernel always integrates gravity before clamping speed; authored the
    // other way round, the GPU result would differ.
    let effect = modifiers(vec![limit(), gravity()]);
    assert_eq!(cpu_only_reason(&effect), Some(CpuOnlyReason::ModifierOrder));
}

#[test]
fn a_repeated_single_slot_modifier_runs_on_the_cpu() {
    // The kernel keeps one gravity vector; the CPU applies both entries.
    let effect = modifiers(vec![gravity(), gravity()]);
    assert_eq!(cpu_only_reason(&effect), Some(CpuOnlyReason::ModifierOrder));
}

#[test]
fn visual_and_spawn_time_modifiers_never_constrain_the_order() {
    let effect = modifiers(vec![
        ModifierDesc::SizeOverLifetime {
            curve: crate::curve::Curve::constant(1.0),
        },
        drag(),
        inherit(InheritModeDesc::Initial),
        gravity(),
    ]);
    // Drag before gravity is still out of order...
    assert_eq!(cpu_only_reason(&effect), Some(CpuOnlyReason::ModifierOrder));
    // ...but without it the visual / spawn-time entries are free to sit anywhere.
    let effect = modifiers(vec![
        ModifierDesc::SizeOverLifetime {
            curve: crate::curve::Curve::constant(1.0),
        },
        inherit(InheritModeDesc::Initial),
        gravity(),
    ]);
    assert_eq!(cpu_only_reason(&effect), None);
}

#[test]
fn gpu_unsupported_features_each_name_their_reason() {
    let death = ParticleEffect {
        events: crate::events::EventConfig {
            death: true,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(cpu_only_reason(&death), Some(CpuOnlyReason::DeathEvents));

    let sheet = modifiers(vec![ModifierDesc::TextureSheetAnimation {
        grid: glam::UVec2::new(2, 2),
        frame_curve: crate::curve::Curve::constant(0.0),
        cycles: 1,
    }]);
    assert_eq!(cpu_only_reason(&sheet), Some(CpuOnlyReason::TextureSheet));

    let stretched = ParticleEffect {
        render_mode: RenderMode::StretchedBillboard,
        ..Default::default()
    };
    assert_eq!(cpu_only_reason(&stretched), Some(CpuOnlyReason::RenderMode));

    let sorted = ParticleEffect {
        sorting: SortMode::PerParticle,
        ..Default::default()
    };
    assert_eq!(cpu_only_reason(&sorted), Some(CpuOnlyReason::Sorting));

    // Sorting whole emitters needs nothing per particle: it stays on the GPU.
    let per_emitter = ParticleEffect {
        sorting: SortMode::PerEmitter,
        ..Default::default()
    };
    assert_eq!(cpu_only_reason(&per_emitter), None);
}

fn gpu_emitter() -> ParticleSystem3D {
    let mut emitter = ParticleSystem3D::default();
    emitter.backend = ParticleBackend::Gpu;
    emitter
}

#[test]
fn a_despawned_emitter_releases_its_gpu_slot() {
    assert_eq!(slot_action(None, 0), SlotAction::Release);
}

#[test]
fn a_stopped_or_rerouted_emitter_releases_its_gpu_slot() {
    let mut stopped = gpu_emitter();
    stopped.stop();
    assert_eq!(
        slot_action(Some(&stopped), stopped.clear_generation()),
        SlotAction::Release
    );

    let mut cpu = gpu_emitter();
    cpu.backend = ParticleBackend::Cpu;
    assert_eq!(slot_action(Some(&cpu), cpu.clear_generation()), SlotAction::Release);

    let mut routed = gpu_emitter();
    routed.route_to_cpu();
    assert_eq!(
        slot_action(Some(&routed), routed.clear_generation()),
        SlotAction::Release
    );
}

#[test]
fn a_cleared_gpu_emitter_resets_its_device_particles() {
    let mut emitter = gpu_emitter();
    let admitted_at = emitter.clear_generation();
    assert_eq!(slot_action(Some(&emitter), admitted_at), SlotAction::Keep);
    emitter.restart();
    assert_eq!(slot_action(Some(&emitter), admitted_at), SlotAction::Reset);
    emitter.pause();
    emitter.clear();
    // Paused emitters keep their slot but must not keep drawing old particles.
    assert_eq!(slot_action(Some(&emitter), admitted_at), SlotAction::Reset);
}

#[test]
fn gpu_cull_bound_covers_shape_speed_and_gravity() {
    let effect = ParticleEffect {
        shape: EmitterShapeDesc::Sphere { radius: 2.0 },
        speed_range: (1.0, 3.0),
        lifetime_range: (0.5, 2.0),
        modifiers: vec![gravity()],
        ..Default::default()
    };
    let expected = 2.0 + 3.0 * 2.0 + 0.5 * 9.8 * 4.0;
    assert!((gpu_effect_bound_radius(&effect) - expected).abs() < 1e-4);

    // A force the bound cannot follow means "never cull".
    let noisy = ParticleEffect {
        modifiers: vec![ModifierDesc::Noise {
            frequency: 1.0,
            amplitude: 1.0,
            octaves: 1,
            scroll_speed: 0.0,
        }],
        ..Default::default()
    };
    assert_eq!(gpu_effect_bound_radius(&noisy), f32::INFINITY);
}
