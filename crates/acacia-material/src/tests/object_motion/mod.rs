use acacia_gpu::GpuTextureId;
use acacia_post::{CompositeFeature, TonemapFeature};
use acacia_render::EnvironmentEffects;
use acacia_render::camera::CameraClearMode;
use acacia_render::debug::compiled_pass_names;
use acacia_rhi::TextureFormat;

use super::*;
use crate::features::OpaqueUnlitFeature;
use crate::pbr_features::{DeferredLightingFeature, ForwardOpaquePbrFeature, GBufferFeature};

fn world_with_motion(motion_vectors: bool) -> World {
    let mut world = World::new();
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::Sky,
        clears_color: true,
        clears_depth: true,
        draws_sky: true,
        environment_effects: EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        capture: false,
        motion_vectors,
        jitters: false,
    });
    world
}

/// The deferred opaque passes, the object motion, a pass that samples it,
/// and the passes to the swapchain, as compiled.
fn deferred_pass_names(world: &World) -> Vec<String> {
    let mut graph = RenderGraph::new(64, 64);
    GBufferFeature.build(&mut graph, world);
    DeferredLightingFeature.build(&mut graph, world);
    OpaqueUnlitFeature.build(&mut graph, world);
    ForwardOpaquePbrFeature.build(&mut graph, world);
    ObjectMotionFeature.build(&mut graph, world);
    if graph.has_resource(MOTION) {
        graph.add_pass("motion_probe", |b| {
            b.read(MOTION);
            b.write_color("hdr", TextureFormat::Rgba16Float);
        });
    }
    TonemapFeature::new().build(&mut graph, world);
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    CompositeFeature.build(&mut graph, world);
    graph.set_output("swapchain");
    let compiled = graph.compile().expect("graph should compile");
    compiled_pass_names(&graph, &compiled)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[test]
fn object_motion_draws_only_in_outputs_that_sample_motion() {
    for motion_vectors in [false, true] {
        let world = world_with_motion(motion_vectors);
        assert_eq!(ObjectMotionFeature.draws_in_output(&world), motion_vectors);
        let names = deferred_pass_names(&world);
        assert_eq!(
            names.iter().any(|name| name == "object_motion"),
            motion_vectors,
            "{names:?}"
        );
    }
    assert!(!ObjectMotionFeature.draws_in_output(&World::new()));
}

#[test]
fn object_motion_follows_every_pass_that_draws_the_depth() {
    let names = deferred_pass_names(&world_with_motion(true));
    let pos = |name: &str| {
        names
            .iter()
            .position(|candidate| candidate == name)
            .unwrap_or_else(|| panic!("{name} missing from {names:?}"))
    };
    let motion = pos("object_motion");
    for opaque in ["gbuffer", "deferred_lighting", "unlit_forward", "forward_opaque_pbr"] {
        assert!(pos(opaque) < motion, "{opaque} after object_motion: {names:?}");
    }
    assert!(motion < pos("motion_probe"), "{names:?}");
}

#[test]
fn object_motion_warmup_selects_needed_pipeline_variants() {
    use acacia_ecs::GlobalTransform3D;
    use acacia_render3d::MeshRenderer3D;

    let mut world = World::new();
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let mut store = crate::MaterialStore::new();

    fn add_mat(world: &mut World, store: &mut crate::MaterialStore, material: crate::UnlitMaterial) {
        let entity = world.spawn();
        let renderer = MeshRenderer3D::default();
        store.insert(renderer.material, material);
        world.add_component(entity, renderer);
        world.add_component(entity, GlobalTransform3D::identity());
    }

    assert_eq!(warmup::needed_variants(&world, &store), [false, false, false]);

    // Blend materials never write motion.
    add_mat(
        &mut world,
        &mut store,
        crate::UnlitMaterial {
            alpha_mode: crate::AlphaMode::Blend,
            ..Default::default()
        },
    );
    assert_eq!(warmup::needed_variants(&world, &store), [false, false, false]);

    // Double-sided opaque selects slot 1, not GPU-driven slot 2.
    world.insert_resource(crate::GpuDrivenUnlitConfig { enabled: true });
    add_mat(
        &mut world,
        &mut store,
        crate::UnlitMaterial {
            double_sided: true,
            ..Default::default()
        },
    );
    assert_eq!(warmup::needed_variants(&world, &store), [false, true, false]);

    // Single-sided GPU-driven unlit selects slot 0 and slot 2.
    add_mat(&mut world, &mut store, crate::UnlitMaterial::default());
    assert_eq!(warmup::needed_variants(&world, &store), [true, true, true]);

    // Lit GPU-driven config alone also selects slot 2 for lit materials.
    let mut lit_world = World::new();
    let mut lit_store = crate::MaterialStore::new();
    lit_store.insert(
        acacia_render3d::MaterialId(acacia_core::AssetId::new()),
        crate::LitMaterial::default(),
    );
    assert_eq!(warmup::needed_variants(&lit_world, &lit_store), [true, false, false]);
    lit_world.insert_resource(crate::GpuDrivenLitConfig { enabled: true });
    assert_eq!(warmup::needed_variants(&lit_world, &lit_store), [true, false, true]);
}
