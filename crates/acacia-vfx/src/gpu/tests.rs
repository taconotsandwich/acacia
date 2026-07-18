#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{ModifierDesc, ParticleEffect};
    use glam::Vec3;
    use std::collections::BTreeSet;

    // -- SimParams layout --

    #[test]
    fn sim_params_is_176_bytes() {
        assert_eq!(std::mem::size_of::<SimParams>(), 176);
        // 16-byte alignment is satisfied by the field grouping (the shape vec4
        // lands at offset 112, kind + padding round to 144, then the start_color
        // vec4 at 144 with start_size/rotation + padding rounding to 176).
        assert_eq!(std::mem::size_of::<SimParams>() % 16, 0);
    }

    #[test]
    fn sim_params_from_effect_maps_shape_kind_and_params() {
        use crate::effect::EmitterShapeDesc;
        use glam::Vec3;

        let mk = |shape: EmitterShapeDesc| {
            let effect = ParticleEffect {
                shape,
                ..Default::default()
            };
            SimParams::from_effect(&effect, 100, 4, 0.016, 0.0, 0.0, Vec3::ZERO, Vec3::ZERO, 0)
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

        // Cone -> kind 3, (angle, radius) in .xy; length is intentionally dropped
        // (the CPU samples the base disk only).
        let p = mk(EmitterShapeDesc::Cone {
            angle: 0.5,
            radius: 1.5,
            length: 9.0,
        });
        assert_eq!(p.shape_kind, ShapeKind::Cone as u32);
        assert_eq!(p.shape_params, [0.5, 1.5, 0.0, 0.0]);

        // Box -> kind 4, half_extents in .xyz.
        let p = mk(EmitterShapeDesc::Box {
            half_extents: Vec3::new(1.0, 2.0, 3.0),
        });
        assert_eq!(p.shape_kind, ShapeKind::Box as u32);
        assert_eq!(p.shape_params, [1.0, 2.0, 3.0, 0.0]);

        // 2D-only shapes fall back to Point on the GPU.
        let p = mk(EmitterShapeDesc::Circle { radius: 1.0 });
        assert_eq!(p.shape_kind, ShapeKind::Point as u32);

        // MeshSurface maps to its own kind; the triangle count starts at 0 (the
        // dispatch path overwrites it after resolving + binding the mesh buffer),
        // so the kernel falls back to Point until then (CPU no-data parity).
        let p = mk(EmitterShapeDesc::MeshSurface {
            mesh: acacia_core::AssetRef::new(acacia_core::AssetId::new()),
        });
        assert_eq!(p.shape_kind, ShapeKind::MeshSurface as u32);
        assert_eq!(p.mesh_triangle_count, 0);
    }

    #[test]
    fn sim_params_from_effect_pulls_modifier_fields() {
        let effect = ParticleEffect {
            speed_range: (1.0, 4.0),
            lifetime_range: (2.0, 3.0),
            modifiers: vec![
                ModifierDesc::Gravity {
                    acceleration: Vec3::new(0.0, -9.81, 0.0),
                },
                ModifierDesc::LinearDrag { drag: 0.25 },
                ModifierDesc::Noise {
                    frequency: 2.0,
                    amplitude: 5.0,
                    octaves: 4,
                    scroll_speed: 0.5,
                },
            ],
            ..Default::default()
        };
        let p = SimParams::from_effect(
            &effect,
            1000,
            12,
            0.016,
            1.5,
            1.484,
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 1.0, 0.0),
            42,
        );
        assert_eq!(p.capacity, 1000);
        assert_eq!(p.spawn_count, 12);
        assert_eq!(p.emitter_position, [1.0, 2.0, 3.0]);
        assert_eq!(p.speed_lifetime_range, [1.0, 4.0, 2.0, 3.0]);
        assert_eq!(p.gravity, [0.0, -9.81, 0.0]);
        assert_eq!(p.drag, 0.25);
        assert_eq!(p.noise_frequency, 2.0);
        assert_eq!(p.noise_octaves, 4);
        // No InheritVelocity modifier -> both factors are 0.0 (CPU parity: no
        // emitter velocity is inherited).
        assert_eq!(p.inherit_initial_factor, 0.0);
        assert_eq!(p.inherit_current_factor, 0.0);
    }

    #[test]
    fn sim_params_from_effect_sanitizes_non_finite_ranges() {
        // Malformed `speed_range`/`lifetime_range` asset data must never reach
        // the GPU spawn shader as NaN/inf (the shader's `rand_range` has no
        // finiteness guard, which would smear NaN velocity/position and produce
        // a NaN lifetime). Valid ranges are unaffected (see the assertion in
        // `sim_params_from_effect_pulls_modifier_fields`).
        let effect = ParticleEffect {
            speed_range: (f32::NAN, f32::INFINITY),
            lifetime_range: (f32::NEG_INFINITY, f32::NAN),
            ..Default::default()
        };
        let p = SimParams::from_effect(&effect, 100, 4, 0.016, 0.0, 0.0, Vec3::ZERO, Vec3::ZERO, 0);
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
        use crate::effect::InheritModeDesc;
        // `Initial` populates the spawn-kernel factor only.
        let initial = ParticleEffect {
            modifiers: vec![ModifierDesc::InheritVelocity {
                factor: 0.5,
                mode: InheritModeDesc::Initial,
            }],
            ..Default::default()
        };
        let p = SimParams::from_effect(
            &initial,
            100,
            0,
            0.016,
            0.0,
            0.0,
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, 10.0),
            0,
        );
        assert_eq!(p.inherit_initial_factor, 0.5);
        assert_eq!(p.inherit_current_factor, 0.0);

        // `Current` populates the sim-kernel factor only.
        let current = ParticleEffect {
            modifiers: vec![ModifierDesc::InheritVelocity {
                factor: 0.25,
                mode: InheritModeDesc::Current,
            }],
            ..Default::default()
        };
        let p = SimParams::from_effect(
            &current,
            100,
            0,
            0.016,
            0.0,
            0.0,
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, 10.0),
            0,
        );
        assert_eq!(p.inherit_initial_factor, 0.0);
        assert_eq!(p.inherit_current_factor, 0.25);
    }

    #[test]
    fn sim_params_spawn_seed_folds_elapsed_prev() {
        // The GPU spawn seed must decorrelate across frames (S2): the same
        // emitter seed at two different `elapsed_prev` values yields different
        // `spawn_base_seed`s, but a fixed (seed, elapsed_prev) replays identically.
        let effect = ParticleEffect::default();
        let mk = |elapsed_prev: f32, elapsed: f32| {
            SimParams::from_effect(
                &effect,
                100,
                4,
                0.016,
                elapsed,
                elapsed_prev,
                Vec3::ZERO,
                Vec3::ZERO,
                0xDEAD_BEEF,
            )
            .spawn_base_seed
        };
        // Two consecutive frames (elapsed_prev differs by one 16 ms step).
        let frame0 = mk(0.0, 0.016);
        let frame1 = mk(0.016, 0.032);
        assert_ne!(
            frame0, frame1,
            "consecutive frames must derive distinct spawn seeds (no banding)"
        );
        // Determinism: same (seed, elapsed_prev) -> identical seed.
        assert_eq!(frame1, mk(0.016, 0.032), "spawn seed must be deterministic");
        // Sub-millisecond steps still decorrelate (microsecond resolution).
        let sub_a = mk(0.0001, 0.0002);
        let sub_b = mk(0.0002, 0.0003);
        assert_ne!(
            sub_a, sub_b,
            "sub-millisecond consecutive frames must still decorrelate (us resolution)"
        );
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

    // -- naga parse test: the WGSL kernels compile-check without a GPU --

    /// Minimal in-memory source provider so the preprocessor can resolve the
    /// `#import "vfx/particle_common.wgsl"` line in each kernel.
    fn shader_provider() -> acacia_shader::InMemorySourceProvider {
        let mut p = acacia_shader::InMemorySourceProvider::new();
        p.insert(PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC);
        p
    }

    /// Preprocess a kernel for a given define set and parse it with naga. Panics
    /// with the naga diagnostic if either step fails.
    fn parse_kernel(name: &str, src: &str, defines: &BTreeSet<String>) {
        let provider = shader_provider();
        let out = acacia_shader::preprocess(name, src, defines, &provider)
            .unwrap_or_else(|e| panic!("preprocess {name} failed: {e}"));
        if let Err(e) = naga::front::wgsl::parse_str(&out.wgsl) {
            panic!("naga parse {name} failed:\n{}", e.emit_to_string(&out.wgsl));
        }
    }

    #[test]
    fn wgsl_spawn_kernel_parses() {
        parse_kernel(
            "vfx/particle_spawn.wgsl",
            PARTICLE_SPAWN_SRC,
            &BTreeSet::new(),
        );
    }

    /// The WGSL `SimParams` layout MUST stay byte-identical to the Rust struct: a
    /// silent divergence corrupts every uniform read (wrong spawn positions/sim
    /// params). naga reports the actual std140 offsets it computes for the shared
    /// shader; we assert the total size and the offsets the Rust `#[repr(C)]`
    /// layout pins, focusing on the shape fields this commit added (the vec3<u32>
    /// vs three-scalar padding trap that inflates the struct to 160 if wrong).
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
        assert_eq!(layout.size, 176, "WGSL SimParams must be 176 bytes");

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
    }

    /// The WGSL `OverLifetimeLuts` uniform layout MUST stay byte-identical to the
    /// Rust [`OverLifetimeLuts`] struct: a divergence corrupts every LUT sample
    /// (wrong over-lifetime color/size/force/...). naga reports the std140 offsets
    /// it computes for the shared shader; assert the total size and each array
    /// member offset the Rust `#[repr(C)]` layout pins.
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
    fn wgsl_compact_kernel_parses() {
        parse_kernel(
            "vfx/particle_compact.wgsl",
            PARTICLE_COMPACT_SRC,
            &BTreeSet::new(),
        );
    }

    #[test]
    fn wgsl_sim_base_variant_parses() {
        // No MOD_* defines: the base age+integrate variant.
        parse_kernel("vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, &BTreeSet::new());
    }

    #[test]
    fn wgsl_sim_all_modifier_variants_parse() {
        // Every modifier block enabled at once is the densest variant; if it
        // parses, each individual block does too.
        let defines: BTreeSet<String> = [
            variant::MOD_GRAVITY,
            variant::MOD_FORCE_OVER_LIFETIME,
            variant::MOD_VELOCITY_OVER_LIFETIME,
            variant::MOD_DRAG,
            variant::MOD_NOISE,
            variant::MOD_LIMIT_VELOCITY,
            variant::MOD_INHERIT_VELOCITY,
            variant::MOD_COLOR_OVER_LIFETIME,
            variant::MOD_SIZE_OVER_LIFETIME,
            variant::MOD_ROTATION_OVER_LIFETIME,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        parse_kernel("vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, &defines);
    }

    #[test]
    fn wgsl_sim_variant_key_drives_a_parsing_variant() {
        // A realistic effect's variant key preprocesses + parses end to end.
        let effect = ParticleEffect {
            modifiers: vec![
                ModifierDesc::Gravity {
                    acceleration: Vec3::Y,
                },
                ModifierDesc::LinearDrag { drag: 0.1 },
            ],
            ..Default::default()
        };
        let key = ParticleVariantKey::from_modifiers(&effect.modifiers);
        parse_kernel("vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, key.defines());
    }
}
