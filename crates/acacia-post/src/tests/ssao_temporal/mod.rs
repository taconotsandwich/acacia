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
    let state = SsaoTemporalState::new();
    let bs = state.build_state();
    assert!(!bs.has_history);
    assert_eq!(bs.width, 0);
    assert_eq!(bs.height, 0);
}

#[test]
fn record_history_sets_flag_and_matrix() {
    let state = SsaoTemporalState::new();
    let m = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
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

/// The passes SSAO adds to a graph of the frame in `world`.
fn ssao_passes(world: &World) -> Vec<String> {
    let mut graph = RhiRenderGraph::new(SIZE.0, SIZE.1);
    graph.add_compute_pass("depth_copy", |b| {
        b.write_color("depth_linear", TextureFormat::R32Float);
    });
    graph.add_pass("gbuffer", |b| {
        b.write_color("normal", TextureFormat::Rgba16Float);
    });
    acacia_render::engine::run_feature_passes(&crate::AcaciaSsaoFeature::new(), &mut graph, world);
    pass_names(&graph)[2..].iter().map(|&name| name.to_owned()).collect()
}

#[test]
fn each_camera_resolves_ssao_against_its_own_history() {
    let mut store = ViewHistoryStore::default();
    let first = frame_of(&mut store, camera_view(1));
    let history = first.get_resource::<CurrentViewHistory>().unwrap();
    history
        .state()
        .get_or_default::<SsaoTemporalState>()
        .seed_history(SIZE.0, SIZE.1);
    store.end_frame(&mut TexturePool::new());

    let again = frame_of(&mut store, camera_view(1));
    let other = frame_of(&mut store, camera_view(2));

    assert_eq!(ssao_passes(&again), ["ssao", "ssao_temporal", "ssao_blur"]);
    assert_eq!(ssao_passes(&other), ["ssao", "ssao_blur"]);
}

#[test]
fn history_of_another_size_is_not_resolved_against() {
    let mut store = ViewHistoryStore::default();
    let first = frame_of(&mut store, camera_view(1));
    first
        .get_resource::<CurrentViewHistory>()
        .unwrap()
        .state()
        .get_or_default::<SsaoTemporalState>()
        .seed_history(SIZE.0 / 2, SIZE.1 / 2);
    store.end_frame(&mut TexturePool::new());

    let again = frame_of(&mut store, camera_view(1));

    assert_eq!(ssao_passes(&again), ["ssao", "ssao_blur"]);
}

#[test]
fn a_point_past_any_edge_of_the_previous_view_is_offscreen() {
    // With an identity view-projection, NDC is the world position.
    for point in [
        Vec3::new(-3.0, 0.0, 0.5),
        Vec3::new(3.0, 0.0, 0.5),
        Vec3::new(0.0, 3.0, 0.5),
        Vec3::new(0.0, -3.0, 0.5),
    ] {
        let reprojection = reproject_to_prev_uv(point, Mat4::IDENTITY);
        assert!(!reprojection.behind, "{point:?}");
        assert!(reprojection.offscreen, "{point:?}");
    }
    let inside = reproject_to_prev_uv(Vec3::new(0.5, -0.5, 0.5), Mat4::IDENTITY);
    assert!(!inside.rejected());
    assert_eq!(inside.prev_uv, Vec2::new(0.75, 0.75));
}
