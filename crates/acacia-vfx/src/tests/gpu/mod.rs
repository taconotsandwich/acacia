use super::*;
use crate::effect::{DragModifier, GravityModifier, ModifierDesc, NoiseModifier, ParticleEffect};
use crate::value::{ParticleColor, ParticleValue};
use glam::{Quat, Vec3, Vec4};

// -- SimParams layout --

#[test]
fn sim_params_is_192_bytes() {
    assert_eq!(std::mem::size_of::<SimParams>(), 192);
    // 16-byte alignment is satisfied by the field grouping (the shape vec4
    // lands at offset 112, kind + padding round to 144, the start_color vec4
    // at 144 with start_size/rotation + padding rounding to 176, then the
    // emitter rotation vec4 at 176).
    assert_eq!(std::mem::size_of::<SimParams>() % 16, 0);
}

fn frame() -> GpuFrame {
    GpuFrame {
        capacity: 100,
        spawn_count: 4,
        delta_time: 0.016,
        elapsed: 0.0,
        elapsed_prev: 0.0,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        seed: 0,
    }
}

fn params(effect: &ParticleEffect, frame: &GpuFrame) -> SimParams {
    SimParams::from_compiled(&CompiledEffect::compile(effect), frame)
}

#[test]
fn sim_params_map_shape_kind_and_params() {
    use crate::effect::{EmitterShapeDesc, MeshRef};

    let mk = |shape: EmitterShapeDesc| {
        let effect = ParticleEffect {
            shape,
            ..Default::default()
        };
        params(&effect, &frame())
    };

    // Point (default) -> kind 0, zero params.
    let p = mk(EmitterShapeDesc::Point);
    assert_eq!(p.shape_kind, ShapeKind::Point as u32);
    assert_eq!(p.shape_params, [0.0; 4]);

    // Sphere -> kind 1, radius in .x.
    let p = mk(EmitterShapeDesc::Sphere { radius: 2.5 });
    assert_eq!(p.shape_kind, ShapeKind::Sphere as u32);
    assert_eq!(p.shape_params, [2.5, 0.0, 0.0, 0.0]);

    // Hemisphere -> kind 2, radius in .x.
    let p = mk(EmitterShapeDesc::Hemisphere { radius: 3.0 });
    assert_eq!(p.shape_kind, ShapeKind::Hemisphere as u32);
    assert_eq!(p.shape_params, [3.0, 0.0, 0.0, 0.0]);

    // Cone -> kind 3, (angle, radius) in .xy.
    let p = mk(EmitterShapeDesc::Cone {
        angle: 0.5,
        radius: 1.5,
    });
    assert_eq!(p.shape_kind, ShapeKind::Cone as u32);
    assert_eq!(p.shape_params, [0.5, 1.5, 0.0, 0.0]);

    // Box -> kind 4, half_extents in .xyz.
    let p = mk(EmitterShapeDesc::Box {
        half_extents: Vec3::new(1.0, 2.0, 3.0),
    });
    assert_eq!(p.shape_kind, ShapeKind::Box as u32);
    assert_eq!(p.shape_params, [1.0, 2.0, 3.0, 0.0]);

    // 2D-only shapes spawn like Point on the GPU, as on the CPU.
    let p = mk(EmitterShapeDesc::Circle { radius: 1.0 });
    assert_eq!(p.shape_kind, ShapeKind::Point as u32);

    // MeshSurface maps to its own kind; the triangle count starts at 0 until
    // the dispatch path binds the mesh buffer, so the kernel spawns like
    // Point meanwhile (CPU parity while the mesh loads).
    let p = mk(EmitterShapeDesc::MeshSurface {
        mesh: MeshRef::new(acacia_core::AssetId::new()),
    });
    assert_eq!(p.shape_kind, ShapeKind::MeshSurface as u32);
    assert_eq!(p.mesh_triangle_count, 0);
}

#[test]
fn sim_params_pull_start_values_and_velocity_ops() {
    let mut effect = ParticleEffect::default();
    effect.initial.speed = ParticleValue::range(1.0, 4.0);
    effect.initial.lifetime = ParticleValue::range(2.0, 3.0);
    effect.initial.size = ParticleValue::constant(0.5);
    effect.initial.rotation = ParticleValue::constant(0.25);
    effect.initial.color = ParticleColor::constant(Vec4::new(1.0, 0.5, 0.25, 1.0));
    let noise = NoiseModifier {
        frequency: 2.0,
        amplitude: ParticleValue::constant(5.0),
        octaves: 4,
        scroll_speed: 0.5,
        ..Default::default()
    };
    effect.modifiers = vec![
        ModifierDesc::Gravity(GravityModifier::new(Vec3::new(0.0, -9.81, 0.0))),
        ModifierDesc::LinearDrag(DragModifier::new(0.25)),
        ModifierDesc::Noise(noise),
    ];
    let p = params(
        &effect,
        &GpuFrame {
            capacity: 1000,
            spawn_count: 12,
            elapsed: 1.5,
            elapsed_prev: 1.484,
            position: Vec3::new(1.0, 2.0, 3.0),
            velocity: Vec3::Y,
            seed: 42,
            ..frame()
        },
    );
    assert_eq!(p.capacity, 1000);
    assert_eq!(p.spawn_count, 12);
    assert_eq!(p.emitter_position, [1.0, 2.0, 3.0]);
    assert_eq!(p.speed_lifetime_range, [1.0, 4.0, 2.0, 3.0]);
    assert_eq!(p.start_size, 0.5);
    assert_eq!(p.start_rotation, 0.25);
    assert_eq!(p.start_color, [1.0, 0.5, 0.25, 1.0]);
    assert_eq!(p.gravity, [0.0, -9.81, 0.0]);
    assert_eq!(p.drag, 0.25);
    assert_eq!(p.noise_frequency, 2.0);
    assert_eq!(p.noise_amplitude, 5.0);
    assert_eq!(p.noise_octaves, 4);
    // No InheritVelocity modifier -> both factors are 0.0 (CPU parity: no
    // emitter velocity is inherited).
    assert_eq!(p.inherit_initial_factor, 0.0);
    assert_eq!(p.inherit_current_factor, 0.0);
}

#[test]
fn sim_params_sanitize_non_finite_ranges() {
    // Malformed ranges must never reach the GPU spawn shader as NaN/inf (its
    // `rand_range` has no finiteness guard).
    let mut effect = ParticleEffect::default();
    effect.initial.speed = ParticleValue::range(f32::NAN, f32::INFINITY);
    effect.initial.lifetime = ParticleValue::range(f32::NEG_INFINITY, f32::NAN);
    let p = params(&effect, &frame());
    assert!(
        p.speed_lifetime_range.iter().all(|v| v.is_finite()),
        "non-finite range leaked into SimParams: {:?}",
        p.speed_lifetime_range
    );
    // Lifetime endpoints (indices 2, 3) are also coerced non-negative.
    assert!(p.speed_lifetime_range[2] >= 0.0);
    assert!(p.speed_lifetime_range[3] >= 0.0);
}

#[test]
fn sim_params_inherit_factors_split_by_mode() {
    use crate::effect::{InheritModeDesc, InheritVelocityModifier};
    let inherit = |factor: f32, mode: InheritModeDesc| {
        let modifier = InheritVelocityModifier {
            factor: ParticleValue::constant(factor),
            mode,
            ..Default::default()
        };
        ModifierDesc::InheritVelocity(modifier)
    };
    // `Initial` populates the spawn-kernel factor only.
    let mut effect = ParticleEffect {
        modifiers: vec![inherit(0.5, InheritModeDesc::Initial)],
        ..Default::default()
    };
    let p = params(&effect, &frame());
    assert_eq!(p.inherit_initial_factor, 0.5);
    assert_eq!(p.inherit_current_factor, 0.0);

    // `Current` populates the sim-kernel factor only, summed.
    effect.modifiers = vec![
        inherit(0.25, InheritModeDesc::Current),
        inherit(0.5, InheritModeDesc::Current),
    ];
    let p = params(&effect, &frame());
    assert_eq!(p.inherit_initial_factor, 0.0);
    assert_eq!(p.inherit_current_factor, 0.75);
}

#[test]
fn sim_params_spawn_seed_folds_elapsed_prev() {
    // Same emitter seed at two different `elapsed_prev` values yields
    // different spawn seeds, while a fixed (seed, elapsed_prev) replays.
    let effect = ParticleEffect::default();
    let mk = |elapsed_prev: f32, elapsed: f32| {
        params(
            &effect,
            &GpuFrame {
                elapsed,
                elapsed_prev,
                seed: 0xDEAD_BEEF,
                ..frame()
            },
        )
        .spawn_base_seed
    };
    let frame0 = mk(0.0, 0.016);
    let frame1 = mk(0.016, 0.032);
    assert_ne!(
        frame0, frame1,
        "consecutive frames derive distinct spawn seeds"
    );
    assert_eq!(frame1, mk(0.016, 0.032), "spawn seed must be deterministic");
    // Sub-millisecond steps still decorrelate (microsecond resolution).
    assert_ne!(mk(0.0001, 0.0002), mk(0.0002, 0.0003));
}

#[test]
fn luts_scale_curves_by_their_multiplier_and_rotate_local_vectors() {
    use crate::curve::{Curve, Gradient};
    use crate::effect::{ColorModifier, ForceModifier, SimulationSpace, SizeModifier};
    let mut force = ForceModifier::new(Vec3::X);
    force.space = SimulationSpace::Local;
    let effect = ParticleEffect {
        modifiers: vec![
            ModifierDesc::ForceOverLifetime(force),
            ModifierDesc::SizeOverLifetime(SizeModifier::new(ParticleValue::Curve {
                curve: Curve::from_pairs([(0.0, 1.0f32), (1.0, 0.0)]),
                multiplier: 2.0,
            })),
            ModifierDesc::ColorOverLifetime(ColorModifier::new(ParticleColor::gradient(
                Gradient::from_pairs([(0.0, Vec4::ONE), (1.0, Vec4::ZERO)]),
            ))),
        ],
        ..Default::default()
    };
    let compiled = CompiledEffect::compile(&effect);
    let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let luts = OverLifetimeLuts::from_compiled(&compiled, turn);
    for tap in luts.force {
        assert!(
            (Vec3::from_slice(&tap[..3]) - Vec3::Y).length() < 1e-5,
            "{tap:?}"
        );
    }
    assert_eq!(luts.size[0][0], 2.0, "first tap: 1.0 * multiplier");
    assert_eq!(luts.size[LUT_TAPS / 4 - 1][3], 0.0, "last tap");
    assert_eq!(luts.color[0], [1.0; 4]);
    assert_eq!(luts.color[LUT_TAPS - 1], [0.0; 4]);
    assert_eq!(luts.velocity, [[0.0; 4]; LUT_TAPS], "absent ops stay zero");
}

// -- GpuParticleState budget bookkeeping (no GPU needed) --

#[test]
fn budget_state_reflects_used_and_pool() {
    let state = GpuParticleState::new(1 << 20);
    let bs = state.budget_state();
    assert_eq!(bs.budget_bytes, 1 << 20);
    assert_eq!(bs.used_bytes, 0);
    assert_eq!(bs.reclaimable_bytes, 0);
    assert_eq!(state.emitter_count(), 0);
}

#[test]
fn release_unknown_emitter_is_false() {
    let mut state = GpuParticleState::new(1 << 20);
    assert!(!state.release_emitter(Entity::new(7, 0)));
}

// -- registry harness: the WGSL kernels compile-check without a GPU --

/// Every registered variant of the three compute kernels (spawn, compact,
/// and the sim kernel's base + single-modifier + all-modifiers coverage)
/// composes and naga-validates through the shared AOT harness.
#[cfg(feature = "shader-authoring")]
#[test]
fn wgsl_registered_kernel_variants_validate() {
    use crate::shader_registry::{PARTICLE_COMPACT, PARTICLE_SIM, PARTICLE_SPAWN};
    for set in [&PARTICLE_SPAWN, &PARTICLE_SIM, &PARTICLE_COMPACT] {
        acacia_shader::validate_variant_set(set).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// The WGSL `SimParams` layout MUST stay byte-identical to the Rust struct: a
/// silent divergence corrupts every uniform read (wrong spawn positions/sim
/// params). naga reports the actual std140 offsets it computes for the shared
/// shader; we assert the total size and the offsets the Rust `#[repr(C)]`
/// layout pins, focusing on the shape fields this commit added (the vec3<u32>
/// vs three-scalar padding trap that inflates the struct to 160 if wrong).
#[cfg(feature = "shader-authoring")]
#[test]
fn wgsl_sim_params_layout_matches_rust() {
    let module =
        naga::front::wgsl::parse_str(PARTICLE_COMMON_SRC).expect("particle_common.wgsl parses");
    let mut layouter = naga::proc::Layouter::default();
    layouter
        .update(module.to_ctx())
        .expect("layout particle_common.wgsl");

    let (handle, ty) = module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("SimParams"))
        .expect("SimParams struct present in WGSL");

    // Total size must match the Rust struct byte-for-byte.
    let layout = layouter[handle];
    assert_eq!(
        layout.size as usize,
        std::mem::size_of::<SimParams>(),
        "WGSL SimParams size must equal the Rust SimParams size"
    );
    assert_eq!(layout.size, 192, "WGSL SimParams must be 192 bytes");

    let naga::TypeInner::Struct { members, .. } = &ty.inner else {
        panic!("SimParams must be a struct");
    };
    let offset_of = |name: &str| {
        members
            .iter()
            .find(|m| m.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("WGSL SimParams missing field {name}"))
            .offset
    };
    // The fields the Rust `#[repr(C)]` comments pin (the load-bearing ones).
    assert_eq!(offset_of("emitter_position"), 16);
    assert_eq!(offset_of("speed_lifetime_range"), 48);
    assert_eq!(offset_of("inherit_initial_factor"), 104);
    assert_eq!(offset_of("inherit_current_factor"), 108);
    // The shape fields: the vec4 lands at 112; the kind at 128; the mesh
    // triangle count at 132 (the former first pad scalar), with two scalar
    // pads after it — still NOT a 16-aligned vec/array that would inflate the
    // struct past 144.
    assert_eq!(offset_of("shape_params"), 112);
    assert_eq!(offset_of("shape_kind"), 128);
    assert_eq!(offset_of("mesh_triangle_count"), 132);
    assert_eq!(offset_of("_pad_shape_0"), 136);
    // The spawn-time start fields: the vec4 color lands at the next 16-aligned
    // offset 144; start_size/rotation follow at 160/164, with two scalar pads
    // rounding the struct to 176 (NOT a vec2 that would re-align past 176).
    assert_eq!(offset_of("start_color"), 144);
    assert_eq!(offset_of("start_size"), 160);
    assert_eq!(offset_of("start_rotation"), 164);
    assert_eq!(offset_of("_pad_start_0"), 168);
    // The emitter rotation quaternion takes the next 16-aligned slot.
    assert_eq!(offset_of("emitter_rotation"), 176);
}

/// The WGSL `OverLifetimeLuts` uniform layout MUST stay byte-identical to the
/// Rust [`OverLifetimeLuts`] struct: a divergence corrupts every LUT sample
/// (wrong over-lifetime color/size/force/...). naga reports the std140 offsets
/// it computes for the shared shader; assert the total size and each array
/// member offset the Rust `#[repr(C)]` layout pins.
#[cfg(feature = "shader-authoring")]
#[test]
fn wgsl_over_lifetime_luts_layout_matches_rust() {
    let module =
        naga::front::wgsl::parse_str(PARTICLE_COMMON_SRC).expect("particle_common.wgsl parses");
    let mut layouter = naga::proc::Layouter::default();
    layouter
        .update(module.to_ctx())
        .expect("layout particle_common.wgsl");

    let (handle, ty) = module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("OverLifetimeLuts"))
        .expect("OverLifetimeLuts struct present in WGSL");

    let layout = layouter[handle];
    assert_eq!(
        layout.size as usize,
        std::mem::size_of::<OverLifetimeLuts>(),
        "WGSL OverLifetimeLuts size must equal the Rust struct size"
    );
    assert_eq!(layout.size, 896, "WGSL OverLifetimeLuts must be 896 bytes");

    let naga::TypeInner::Struct { members, .. } = &ty.inner else {
        panic!("OverLifetimeLuts must be a struct");
    };
    let offset_of = |name: &str| {
        members
            .iter()
            .find(|m| m.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("WGSL OverLifetimeLuts missing field {name}"))
            .offset
    };
    // Three vec4-per-tap tables (256 bytes each), then two scalar tables
    // packed 4-taps-per-vec4 (64 bytes each).
    assert_eq!(offset_of("color"), 0);
    assert_eq!(offset_of("force"), 256);
    assert_eq!(offset_of("velocity"), 512);
    assert_eq!(offset_of("size"), 768);
    assert_eq!(offset_of("rotation"), 832);
}

#[test]
#[cfg(feature = "shader-authoring")]
fn wgsl_sim_variant_key_drives_a_validating_variant() {
    // A realistic effect's content-driven variant key composes + validates
    // end to end through the registry's dynamic-variant path.
    let mut effect = ParticleEffect::default();
    effect.modifiers = vec![
        ModifierDesc::Gravity(GravityModifier::new(Vec3::Y)),
        ModifierDesc::LinearDrag(DragModifier::new(0.1)),
    ];
    let key = ParticleVariantKey::from_effect(&effect);
    crate::shader_registry::validate_dynamic_variant(
        &crate::shader_registry::PARTICLE_SIM,
        key.defines(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
}
