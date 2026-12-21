mod provenance;

use super::*;
use acacia_ecs::World;
use acacia_gpu::TexturePool;
use acacia_render::debug::pass_names;
use acacia_render::feature::AcaciaRenderFeature;
use acacia_render::{
    CameraSourceKind, CurrentViewHistory, FrameTargetKind, ViewHistoryStore, ViewKey, ViewShape, ViewTarget,
    engine::RhiRenderGraph,
};
use glam::Vec3;

#[test]
fn build_state_defaults_to_no_history() {
    let state = SsrTemporalState::new();
    let bs = state.build_state();
    assert!(!bs.has_history);
    assert_eq!(bs.width, 0);
    assert_eq!(bs.height, 0);
}

#[test]
fn record_history_sets_flag_and_matrix() {
    let state = SsrTemporalState::new();
    let m = Mat4::from_translation(Vec3::new(4.0, 5.0, 6.0));
    state.record_history(m);
    assert!(state.build_state().has_history);
    assert_eq!(state.prev_view_proj(), m);
}

const SIZE: (u32, u32) = (64, 64);

fn camera_view(camera: u32) -> ViewKey {
    ViewKey {
        camera: Some(acacia_core::Entity::new(camera, 1)),
        kind: Some(CameraSourceKind::Camera3D),
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    }
}

/// The world of the next frame of the view `key`, at `SIZE`.
fn frame_of(store: &mut ViewHistoryStore, key: ViewKey) -> World {
    let shape = ViewShape {
        render_size: SIZE,
        output_size: SIZE,
        renderer: None,
    };
    let mut world = World::new();
    world.insert_resource(store.begin(key, shape, None, &mut TexturePool::new()));
    world
}

/// The passes SSR adds to a graph of the frame in `world`.
fn ssr_passes(world: &World) -> Vec<String> {
    let mut graph = RhiRenderGraph::new(SIZE.0, SIZE.1);
    graph.add_pass("deferred_lighting", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
    });
    graph.add_compute_pass("depth_copy", |b| {
        b.write_color("depth_linear", TextureFormat::R32Float);
    });
    graph.add_pass("gbuffer", |b| {
        b.write_color("normal", TextureFormat::Rgba16Float);
        b.write_color("metallic_roughness", TextureFormat::Rg8Unorm);
    });
    acacia_render::engine::run_feature_passes(&crate::AcaciaSsrFeature::new(), &mut graph, world);
    pass_names(&graph)[3..].iter().map(|&name| name.to_owned()).collect()
}

#[test]
fn each_camera_resolves_ssr_against_its_own_history() {
    let mut store = ViewHistoryStore::default();
    let first = frame_of(&mut store, camera_view(1));
    let history = first.get_resource::<CurrentViewHistory>().unwrap();
    history
        .state()
        .get_or_default::<SsrTemporalState>()
        .seed_history(SIZE.0, SIZE.1);
    // CPU metadata fixture only: the sentinel stands for a kept texture identity;
    // actual GPU producer/copy completion is covered by rendered regressions.
    let source = SsrSourceFrame {
        frame: history.frame_index(),
        handle: acacia_gpu::GpuTextureId::PLACEHOLDER,
        width: SIZE.0,
        height: SIZE.1,
        pre_exposure: 2.0,
        view_proj: Mat4::IDENTITY,
    };
    history.state().get::<SsrTemporalState>().unwrap().seed_source(source);
    store.keep(
        camera_view(1),
        vec![("ssr_scene_color".into(), source.handle)],
        &mut TexturePool::new(),
    );
    store.end_frame(&mut TexturePool::new());

    let again = frame_of(&mut store, camera_view(1));
    let other = frame_of(&mut store, camera_view(2));

    assert_eq!(ssr_passes(&again), ["ssr_hiz", "ssr", "ssr_temporal"]);
    assert_eq!(ssr_passes(&other), ["ssr_hiz", "ssr"]);
    // Losing the successfully kept source invalidates the still-present private
    // reflection history; its presence alone must not resolve a later frame.
    store.keep(camera_view(1), Vec::new(), &mut TexturePool::new());
    let missing = frame_of(&mut store, camera_view(1));
    assert_eq!(ssr_passes(&missing), ["ssr_hiz", "ssr"]);
}

#[test]
fn an_ssr_result_is_ready_once_every_stage_encoded_into_that_texture() {
    let texture = GpuTextureId::from_parts(1, 1).unwrap();
    let other = GpuTextureId::from_parts(2, 1).unwrap();
    let attempt = SsrAttempt {
        frame: 0,
        pre_exposure: 1.0,
        view_proj: Mat4::IDENTITY,
        camera: None,
        required: AtomicU32::new(0),
        encoded: AtomicU32::new(0),
        result: Mutex::new(None),
    };
    let inputs = SsrProducer::DepthCopy as u32 | SsrProducer::GBuffer as u32;
    attempt.require_stages(inputs | HIZ_ENCODED | TRACE_ENCODED | RESOLVE_ENCODED | HISTORY_ENCODED);
    attempt.mark_encoded(inputs | HIZ_ENCODED | TRACE_ENCODED | RESOLVE_ENCODED);
    assert!(!attempt.result_ready(texture), "the history stage has not run");

    attempt.record_result(texture);

    assert!(attempt.result_ready(texture));
    assert!(!attempt.result_ready(other), "another texture holds no result");
}
