use super::*;

use crate::curve::Curve;
use crate::effect::{
    DragModifier, EmitterShapeDesc, GravityModifier, InheritModeDesc, InheritVelocityModifier,
    LimitVelocityModifier, ModifierDesc, NoiseModifier, ParticleEffect, SimulationSpace,
    SizeModifier, TextureSheetModifier, VelocityModifier,
};
use crate::emitter::StopBehavior;
use crate::value::ParticleValue;

fn modifiers(list: Vec<ModifierDesc>) -> ParticleEffect {
    ParticleEffect {
        modifiers: list,
        ..Default::default()
    }
}

fn gravity() -> ModifierDesc {
    ModifierDesc::Gravity(GravityModifier::new(Vec3::new(0.0, -9.8, 0.0)))
}

fn drag() -> ModifierDesc {
    ModifierDesc::LinearDrag(DragModifier::new(0.5))
}

fn limit() -> ModifierDesc {
    let limit = LimitVelocityModifier {
        max_speed: ParticleValue::constant(3.0),
        ..Default::default()
    };
    ModifierDesc::LimitVelocity(limit)
}

fn inherit(mode: InheritModeDesc) -> ModifierDesc {
    let inherit = InheritVelocityModifier {
        factor: ParticleValue::constant(0.5),
        mode,
        ..Default::default()
    };
    ModifierDesc::InheritVelocity(inherit)
}

fn size_curve() -> ModifierDesc {
    ModifierDesc::SizeOverLifetime(SizeModifier::new(ParticleValue::curve(Curve::from_pairs(
        [(0.0, 1.0f32), (1.0, 0.0)],
    ))))
}

#[test]
fn ops_in_the_gpu_kernel_order_stay_on_the_gpu() {
    let effect = modifiers(vec![
        ModifierDesc::Noise(NoiseModifier::default()),
        gravity(),
        drag(),
        limit(),
        inherit(InheritModeDesc::Current),
        inherit(InheritModeDesc::Current),
    ]);
    assert_eq!(reason(&effect), None);
}

#[test]
fn a_speed_limit_before_gravity_runs_on_the_cpu() {
    // The kernel always integrates gravity before clamping speed; authored the
    // other way round, the GPU result would differ.
    let effect = modifiers(vec![limit(), gravity()]);
    assert_eq!(reason(&effect), Some(CpuOnlyReason::ModifierOrder));
}

#[test]
fn a_repeated_single_slot_op_runs_on_the_cpu() {
    // The kernel keeps one gravity vector and one size table; the CPU runs
    // every entry.
    assert_eq!(
        reason(&modifiers(vec![gravity(), gravity()])),
        Some(CpuOnlyReason::ModifierOrder)
    );
    assert_eq!(
        reason(&modifiers(vec![size_curve(), size_curve()])),
        Some(CpuOnlyReason::ModifierOrder)
    );
}

#[test]
fn offsets_visual_and_spawn_time_ops_never_constrain_the_order() {
    let effect = modifiers(vec![
        size_curve(),
        drag(),
        inherit(InheritModeDesc::Initial),
        gravity(),
    ]);
    // Drag before gravity is still out of order...
    assert_eq!(reason(&effect), Some(CpuOnlyReason::ModifierOrder));
    // ...but without it the other entries are free to sit anywhere.
    let effect = modifiers(vec![
        size_curve(),
        inherit(InheritModeDesc::Initial),
        limit(),
        ModifierDesc::VelocityOverLifetime(VelocityModifier::new(Vec3::X)),
        inherit(InheritModeDesc::Current),
        gravity(),
    ]);
    assert_eq!(
        reason(&effect),
        Some(CpuOnlyReason::ModifierOrder),
        "gravity after the speed limit still reorders velocity"
    );
    let effect = modifiers(vec![
        size_curve(),
        inherit(InheritModeDesc::Initial),
        ModifierDesc::VelocityOverLifetime(VelocityModifier::new(Vec3::X)),
        gravity(),
    ]);
    assert_eq!(reason(&effect), None);
}

#[test]
fn gpu_unsupported_features_each_name_their_reason() {
    let mut death = ParticleEffect::default();
    death.events.death = true;
    assert_eq!(reason(&death), Some(CpuOnlyReason::DeathEvents));

    let sheet = modifiers(vec![ModifierDesc::TextureSheetAnimation(
        TextureSheetModifier::new(glam::UVec2::new(2, 2)),
    )]);
    assert_eq!(reason(&sheet), Some(CpuOnlyReason::TextureSheet));

    let mut stretched = ParticleEffect::default();
    stretched.render.mode = RenderMode::StretchedBillboard;
    assert_eq!(reason(&stretched), Some(CpuOnlyReason::RenderMode));

    let mut sorted = ParticleEffect::default();
    sorted.render.sort = SortMode::ByDistance;
    assert_eq!(reason(&sorted), Some(CpuOnlyReason::Sorting));

    // The GPU draw has no per-particle sort by age either.
    let mut by_age = ParticleEffect::default();
    by_age.render.sort = SortMode::OldestFirst;
    assert_eq!(reason(&by_age), Some(CpuOnlyReason::Sorting));

    let mut additive = ParticleEffect::default();
    additive.render.blend = crate::effect::BlendMode::Additive;
    assert_eq!(reason(&additive), Some(CpuOnlyReason::Blend));

    let mut local = ParticleEffect::default();
    local.lifecycle.simulation_space = SimulationSpace::Local;
    assert_eq!(reason(&local), Some(CpuOnlyReason::LocalSpace));

    let mut prewarm = ParticleEffect::default();
    prewarm.lifecycle.duration = Some(1.0);
    prewarm.lifecycle.prewarm = true;
    assert_eq!(reason(&prewarm), Some(CpuOnlyReason::Prewarm));

    let mut arc = ParticleEffect::default();
    arc.shape_options.arc = 1.0;
    assert_eq!(reason(&arc), Some(CpuOnlyReason::ShapeOptions));
}

#[test]
fn values_the_kernels_cannot_evaluate_run_on_the_cpu() {
    let mut ranged = ParticleEffect::default();
    ranged.initial.speed = ParticleValue::range(1.0, 2.0);
    ranged.initial.lifetime = ParticleValue::range(0.5, 1.0);
    assert_eq!(
        reason(&ranged),
        None,
        "uniform speed and lifetime ranges are drawn on the GPU"
    );

    let mut size = ParticleEffect::default();
    size.initial.size = ParticleValue::range(1.0, 2.0);
    assert_eq!(reason(&size), Some(CpuOnlyReason::Values));

    let mut spin = ParticleEffect::default();
    spin.initial.angular_velocity = ParticleValue::constant(1.0);
    assert_eq!(reason(&spin), Some(CpuOnlyReason::Values));

    // A curve the kernel samples from its lookup table is fine; a curve
    // where it reads one constant is not.
    assert_eq!(reason(&modifiers(vec![size_curve()])), None);
    let curved_drag = modifiers(vec![ModifierDesc::LinearDrag(DragModifier::new(
        ParticleValue::curve(Curve::from_pairs([(0.0, 0.0f32), (1.0, 1.0)])),
    ))]);
    assert_eq!(reason(&curved_drag), Some(CpuOnlyReason::Values));

    let random_size = modifiers(vec![ModifierDesc::SizeOverLifetime(SizeModifier::new(
        ParticleValue::range(0.5, 1.0),
    ))]);
    assert_eq!(reason(&random_size), Some(CpuOnlyReason::Values));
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
    stopped.stop_with(StopBehavior::StopEmittingAndClear);
    assert_eq!(
        slot_action(Some(&stopped), stopped.clear_generation()),
        SlotAction::Release
    );

    let mut cpu = gpu_emitter();
    cpu.backend = ParticleBackend::Cpu;
    assert_eq!(
        slot_action(Some(&cpu), cpu.clear_generation()),
        SlotAction::Release
    );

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
    emitter.restart(false);
    assert_eq!(slot_action(Some(&emitter), admitted_at), SlotAction::Reset);
    emitter.pause();
    emitter.clear();
    // Paused emitters keep their slot but must not keep drawing old particles.
    assert_eq!(slot_action(Some(&emitter), admitted_at), SlotAction::Reset);
}

#[test]
fn gpu_cull_bound_covers_shape_speed_and_gravity() {
    let mut effect = modifiers(vec![gravity()]);
    effect.shape = EmitterShapeDesc::Sphere { radius: 2.0 };
    effect.initial.speed = ParticleValue::range(1.0, 3.0);
    effect.initial.lifetime = ParticleValue::range(0.5, 2.0);
    let expected = 2.0 + 3.0 * 2.0 + 0.5 * 9.8 * 4.0;
    let bound = gpu_effect_bound_radius(&CompiledEffect::compile(&effect));
    assert!((bound - expected).abs() < 1e-4, "{bound}");

    // A force the bound cannot follow means "never cull".
    let noisy = modifiers(vec![ModifierDesc::Noise(NoiseModifier::default())]);
    assert_eq!(
        gpu_effect_bound_radius(&CompiledEffect::compile(&noisy)),
        f32::INFINITY
    );
}
