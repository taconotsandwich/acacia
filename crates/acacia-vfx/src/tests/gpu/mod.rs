use super::*;

/// One composed kernel module, parsed and laid out by naga.
#[cfg(feature = "shader-authoring")]
struct Parsed {
    name: String,
    module: naga::Module,
    layouter: naga::proc::Layouter,
}

#[cfg(feature = "shader-authoring")]
fn parsed_modules() -> Vec<Parsed> {
    crate::test_support::shader_library()
        .iter()
        .map(|(key, package)| {
            let artifact = package
                .artifact(acacia_gpu::BackendId::WGPU)
                .expect("the baked package contains WGSL");
            let wgsl = std::str::from_utf8(&artifact.artifact.payload)
                .expect("the Wgpu artifact is UTF-8 WGSL");
            let module = naga::front::wgsl::parse_str(wgsl)
                .unwrap_or_else(|error| panic!("{}: {error}", key.shader));
            let mut layouter = naga::proc::Layouter::default();
            layouter
                .update(module.to_ctx())
                .unwrap_or_else(|error| panic!("{}: {error}", key.shader));
            Parsed {
                name: key.shader.clone(),
                module,
                layouter,
            }
        })
        .collect()
}

/// Every WGSL struct shared with Rust has the size of its `#[repr(C)]`
/// mirror, in every module that declares it: a divergence corrupts every
/// read of it.
#[cfg(feature = "shader-authoring")]
#[test]
fn wgsl_structs_match_their_rust_layouts() {
    use crate::gpu::program::{GpuOp, GpuParticle, GpuShape, GpuValue};
    let expected: &[(&str, usize)] = &[
        ("Particle", std::mem::size_of::<GpuParticle>()),
        ("GpuValue", std::mem::size_of::<GpuValue>()),
        ("GpuOp", std::mem::size_of::<GpuOp>()),
        ("GpuShape", std::mem::size_of::<GpuShape>()),
        ("GpuProgram", std::mem::size_of::<GpuProgram>()),
        ("GpuStep", std::mem::size_of::<GpuStep>()),
        ("SpawnRecord", std::mem::size_of::<SpawnRecord>()),
        // Only the 3D particle package builds the mesh shape's mirror.
        #[cfg(feature = "particles3d")]
        (
            "MeshTriangle",
            std::mem::size_of::<crate::mesh_source::MeshTriangleGpu>(),
        ),
        ("DrawEmitter", std::mem::size_of::<GpuDrawEmitter>()),
        ("SortStep", std::mem::size_of::<GpuSortStep>()),
        (
            "CollisionStep",
            std::mem::size_of::<crate::render_gpu::GpuCollisionStep>(),
        ),
    ];
    let mut seen = std::collections::BTreeSet::<String>::new();
    for parsed in parsed_modules() {
        for (handle, ty) in parsed.module.types.iter() {
            let Some(name) = ty.name.as_deref() else {
                continue;
            };
            let Some(&(_, size)) = expected.iter().find(|(wgsl, _)| *wgsl == name) else {
                continue;
            };
            assert_eq!(
                parsed.layouter[handle].size as usize, size,
                "{}: WGSL `{name}` differs from its Rust mirror",
                parsed.name
            );
            seen.insert(name.to_string());
        }
    }
    for (name, _) in expected {
        assert!(seen.contains(*name), "no kernel declares `{name}`");
    }
}

/// Every entry point binds at most four storage buffers, the downlevel
/// `maxStorageBuffersPerShaderStage`, so the kernels run on every adapter.
#[cfg(feature = "shader-authoring")]
#[test]
fn every_entry_point_binds_at_most_four_storage_buffers() {
    let mut entry_points = 0;
    for parsed in parsed_modules() {
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&parsed.module)
        .unwrap_or_else(|error| panic!("{}: {error:?}", parsed.name));
        for (index, entry) in parsed.module.entry_points.iter().enumerate() {
            let function = info.get_entry_point(index);
            let storage = parsed
                .module
                .global_variables
                .iter()
                .filter(|(handle, global)| {
                    matches!(global.space, naga::AddressSpace::Storage { .. })
                        && !function[*handle].is_empty()
                })
                .count();
            assert!(
                storage <= 4,
                "{}::{} binds {storage} storage buffers",
                parsed.name,
                entry.name
            );
            entry_points += 1;
        }
    }
    assert!(entry_points >= 15, "every kernel entry point was checked");
}

/// The kernels' entry points are the ones the executor and the draw
/// pipelines build.
#[cfg(feature = "shader-authoring")]
#[test]
fn kernels_expose_the_entry_points_the_runtime_builds() {
    let expected: &[(&str, &[&str])] = &[
        ("vfx_particle_spawn", &["cs_main", "cs_commit"]),
        ("vfx_particle_sim", &["cs_main"]),
        ("vfx_particle_compact", &["cs_reset", "cs_main", "cs_clear"]),
        ("vfx_particle_events", &["cs_release", "cs_commit"]),
        ("vfx_particle_sort", &["cs_keys", "cs_step", "cs_write"]),
        ("vfx_particle_collision", &["cs_main"]),
        (
            "vfx_draw_gpu",
            &[
                "vs_billboard",
                "vs_mesh",
                "vs_trail",
                "fs_main",
                "fs_premultiplied",
                "fs_multiply",
            ],
        ),
    ];
    let parsed = parsed_modules();
    for (name, entries) in expected {
        let module = &parsed
            .iter()
            .find(|parsed| parsed.name == *name)
            .unwrap_or_else(|| panic!("{name} is registered"))
            .module;
        for entry in *entries {
            assert!(
                module.entry_points.iter().any(|point| point.name == *entry),
                "{name} has no `{entry}`"
            );
        }
    }
}

#[test]
fn layouts_follow_the_effect() {
    use crate::effect::{ParticleEffect, RenderMode, SortMode};
    let mut effect = ParticleEffect::default();
    effect.lifecycle.max_particles = 10;
    let compiled = crate::compiled::CompiledEffect::compile(&effect);
    let plain = compiled.layout;
    assert!(!plain.trail);

    effect.render.mode = RenderMode::Trail;
    effect.render.sort = SortMode::ByDistance;
    let compiled = crate::compiled::CompiledEffect::compile(&effect);
    assert!(compiled.layout.trail);
    assert!(sort_mode(compiled.render.sort).is_some());
    assert!(sort_mode(SortMode::None).is_none());
}
