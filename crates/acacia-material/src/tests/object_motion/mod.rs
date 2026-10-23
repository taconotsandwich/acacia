use acacia_gpu::{TextureFormat, TextureHandle};
use acacia_post::{CompositeFeature, TonemapFeature};
use acacia_render::camera::CameraClearMode;
use acacia_render::debug::compiled_pass_names;
use acacia_render::EnvironmentEffects;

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
    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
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
    for opaque in [
        "gbuffer",
        "deferred_lighting",
        "unlit_forward",
        "forward_opaque_pbr",
    ] {
        assert!(
            pos(opaque) < motion,
            "{opaque} after object_motion: {names:?}"
        );
    }
    assert!(motion < pos("motion_probe"), "{names:?}");
}
