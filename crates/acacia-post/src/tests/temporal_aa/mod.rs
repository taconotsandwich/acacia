use super::*;
use acacia_gpu::TexturePool;
use acacia_render::camera::{CameraClearMode, EnvironmentEffects, RenderViewSpace};
use acacia_render::debug::{compiled_pass_names, pass_names};
use acacia_render::motion::MOTION_FORMAT;
use acacia_render::reactive::{REACTIVE, REACTIVE_FORMAT};
use acacia_render::{CameraSourceKind, FrameTargetKind, ViewHistoryStore, ViewKey, ViewShape, ViewTarget};
use glam::Quat;
use glam::camera::rh::proj::directx::{orthographic, perspective};
use glam::camera::rh::view::look_at_mat4;

fn perspective_view() -> Mat4 {
    perspective(60f32.to_radians(), 1.0, 0.1, 100.0) * look_at_mat4(Vec3::new(1.0, 2.0, 5.0), Vec3::ZERO, Vec3::Y)
}

fn render_view(world: &mut World, view_projection: Mat4) {
    world.insert_resource(CurrentRenderView::new(
        None,
        RenderViewSpace::World3D,
        view_projection,
        Quat::IDENTITY,
        None,
    ));
}

fn camera_output(world: &mut World, pre_exposure: f32) {
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::Sky,
        clears_color: true,
        clears_depth: true,
        draws_sky: true,
        environment_effects: EnvironmentEffects::NONE,
        pre_exposure,
        capture: false,
        motion_vectors: true,
        jitters: true,
    });
}

fn scene_graph(depth: bool, motion: bool) -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("opaque", |builder| {
        builder.write_color("hdr", TextureFormat::Rgba16Float);
        if depth {
            builder.write_depth(DEPTH, TextureFormat::Depth32Float);
        }
    });
    if motion {
        graph.add_pass("object_motion", |builder| {
            builder.write_color(MOTION, MOTION_FORMAT);
            builder.write_depth(DEPTH, TextureFormat::Depth32Float);
        });
    }
    graph
}

/// Tone map the scene colour into the swapchain and compile, returning the
/// passes that run in order.
fn compiled_chain(graph: &mut RhiRenderGraph) -> Vec<String> {
    let scene = graph.scene_color().to_owned();
    graph.add_pass("tonemap", |builder| {
        builder.read(&scene);
        builder.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |builder| {
        builder.read("ldr");
        builder.write_to("swapchain");
    });
    graph.set_output("swapchain");
    let compiled = graph.compile().expect("graph should compile");
    compiled_pass_names(graph, &compiled)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn game_view() -> ViewKey {
    ViewKey {
        camera: None,
        kind: Some(CameraSourceKind::Camera3D),
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    }
}

fn shape() -> ViewShape {
    ViewShape {
        render_size: (64, 64),
        output_size: (64, 64),
        renderer: None,
    }
}

#[test]
fn the_resolve_publishes_the_scene_colour_tone_mapping_reads() {
    let mut world = World::new();
    render_view(&mut world, perspective_view());
    let mut graph = scene_graph(true, false);
    acacia_render::engine::run_feature_passes(&AcaciaTemporalAntiAliasingFeature::new(), &mut graph, &world);
    assert_eq!(graph.scene_color(), TEMPORAL_HDR);
    let names = compiled_chain(&mut graph);
    let order =
        ["opaque", "temporal_resolve", "tonemap"].map(|name| names.iter().position(|compiled| compiled == name));
    assert!(order.iter().all(Option::is_some), "passes {names:?}");
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "passes {names:?}");
}

#[test]
fn a_view_without_depth_or_a_camera_view_is_left_alone() {
    let mut world = World::new();
    let mut graph = scene_graph(true, false);
    acacia_render::engine::run_feature_passes(&AcaciaTemporalAntiAliasingFeature::new(), &mut graph, &world);
    assert_eq!(pass_names(&graph), ["opaque"]);
    assert_eq!(graph.scene_color(), "hdr");

    render_view(&mut world, perspective_view());
    let mut graph = scene_graph(false, false);
    acacia_render::engine::run_feature_passes(&AcaciaTemporalAntiAliasingFeature::new(), &mut graph, &world);
    assert_eq!(pass_names(&graph), ["opaque"]);
    assert_eq!(graph.scene_color(), "hdr");
}

#[test]
fn the_resolve_reads_the_motion_the_output_writes() {
    let mut world = World::new();
    render_view(&mut world, perspective_view());
    let mut graph = scene_graph(true, true);
    acacia_render::engine::run_feature_passes(&AcaciaTemporalAntiAliasingFeature::new(), &mut graph, &world);
    let names = compiled_chain(&mut graph);
    let motion = names.iter().position(|name| name == "object_motion");
    let resolve = names.iter().position(|name| name == "temporal_resolve");
    assert!(motion.is_some() && motion < resolve, "passes {names:?}");
}

#[test]
fn the_resolve_reads_the_reactive_pixels_the_output_marks() {
    let mut world = World::new();
    render_view(&mut world, perspective_view());
    let mut graph = scene_graph(true, false);
    graph.add_pass("immediate_depth", |builder| {
        builder.write_color("hdr", TextureFormat::Rgba16Float);
        builder.write_color(REACTIVE, REACTIVE_FORMAT);
        builder.read_depth(DEPTH);
    });
    acacia_render::engine::run_feature_passes(&AcaciaTemporalAntiAliasingFeature::new(), &mut graph, &world);
    let names = compiled_chain(&mut graph);
    let marks = names.iter().position(|name| name == "immediate_depth");
    let resolve = names.iter().position(|name| name == "temporal_resolve");
    assert!(marks.is_some() && marks < resolve, "passes {names:?}");
}

#[test]
fn only_a_continued_history_is_read() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let mut world = World::new();
    render_view(&mut world, perspective_view());

    // The first frame of the view has no history to read.
    world.insert_resource(store.begin(game_view(), shape(), None, &mut pool));
    let mut graph = scene_graph(true, false);
    acacia_render::engine::run_feature_passes(&AcaciaTemporalAntiAliasingFeature::new(), &mut graph, &world);
    assert!(graph.has_resource(TEMPORAL_HDR));
    assert!(!graph.has_resource(HISTORY));
    store.keep(
        game_view(),
        vec![(TEMPORAL_HDR.to_owned(), GpuTextureId::PLACEHOLDER)],
        &mut pool,
    );
    store.end_frame(&mut pool);

    // The next frame of the same shape reads what the first kept.
    world.insert_resource(store.begin(game_view(), shape(), None, &mut pool));
    let mut graph = scene_graph(true, false);
    acacia_render::engine::run_feature_passes(&AcaciaTemporalAntiAliasingFeature::new(), &mut graph, &world);
    assert_eq!(graph.imported_texture(HISTORY), Some(GpuTextureId::PLACEHOLDER));
    store.end_frame(&mut pool);

    // A frame of another shape starts the history over.
    let larger = ViewShape {
        render_size: (128, 128),
        output_size: (128, 128),
        renderer: None,
    };
    world.insert_resource(store.begin(game_view(), larger, None, &mut pool));
    let mut graph = scene_graph(true, false);
    acacia_render::engine::run_feature_passes(&AcaciaTemporalAntiAliasingFeature::new(), &mut graph, &world);
    assert!(!graph.has_resource(HISTORY));
}

#[test]
fn the_history_is_rescaled_by_the_change_of_pre_exposure() {
    let state = TemporalAaState::default();
    // A first frame has nothing to rescale.
    assert_eq!(state.exposure_ratio(2.0, false), 1.0);
    // Exposure halves the light written this frame: the history, written
    // at twice this frame's, halves with it.
    assert_eq!(state.exposure_ratio(1.0, true), 0.5);
    assert_eq!(state.exposure_ratio(4.0, true), 4.0);
    // A restarted history carries nothing over.
    assert_eq!(state.exposure_ratio(8.0, false), 1.0);
    // A pre-exposure that cannot scale leaves the history as it is.
    assert_eq!(state.exposure_ratio(0.0, true), 1.0);
    assert_eq!(state.exposure_ratio(2.0, true), 1.0);
    assert_eq!(state.exposure_ratio(f32::INFINITY, true), 1.0);
}

#[test]
fn the_view_keeps_its_pre_exposure_between_frames() {
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let mut world = World::new();
    render_view(&mut world, perspective_view());
    for pre_exposure in [1.0, 0.25] {
        camera_output(&mut world, pre_exposure);
        world.insert_resource(store.begin(game_view(), shape(), None, &mut pool));
        let mut graph = scene_graph(true, false);
        acacia_render::engine::run_feature_passes(&AcaciaTemporalAntiAliasingFeature::new(), &mut graph, &world);
        store.keep(
            game_view(),
            vec![(TEMPORAL_HDR.to_owned(), GpuTextureId::PLACEHOLDER)],
            &mut pool,
        );
        store.end_frame(&mut pool);
    }
    let state = store
        .state(&game_view())
        .and_then(|state| state.get::<TemporalAaState>())
        .expect("the resolve holds its state in the view's");
    assert_eq!(state.exposure_ratio(0.5, true), 2.0);
}

#[test]
fn the_camera_sits_where_its_projection_meets_w_zero() {
    let position = camera_position(perspective_view());
    assert!((position - Vec3::new(1.0, 2.0, 5.0)).length() < 1e-4, "{position}");
    assert!(is_perspective(perspective_view()));

    let parallel = orthographic(-1.0, 1.0, -1.0, 1.0, 0.1, 100.0);
    assert!(!is_perspective(parallel));
    assert_eq!(camera_position(parallel), Vec3::ZERO);
}

#[test]
fn the_parameters_hold_the_settings_to_their_ranges() {
    let unjittered = perspective_view();
    let mut view = CurrentRenderView::new(None, RenderViewSpace::World3D, unjittered, Quat::IDENTITY, None);
    view.jitter = Vec2::new(0.01, -0.02);
    view.view_projection = view.jitter_projection(unjittered);
    let config = TemporalAntiAliasingConfig {
        quality: TemporalAntiAliasingQuality::High,
        sharpness: 3.0,
        current_frame_weight: 0.0,
        anti_flicker: -1.0,
    };
    let params = resolve_params(config, &view, 0.5, true, false, true);
    assert_eq!(params.inv_view_proj, view.view_projection.inverse());
    assert_eq!(params.unjittered_view_proj, unjittered);
    assert_eq!(params.jitter, view.jitter);
    assert_eq!(params.perspective, 1);
    assert_eq!(
        (params.sharpness, params.current_frame_weight, params.anti_flicker),
        (1.0, 0.01, 0.0)
    );
    assert_eq!(
        (
            params.quality,
            params.history_valid,
            params.has_motion,
            params.has_reactive
        ),
        (2, 1, 0, 1)
    );
    assert_eq!(params.exposure_ratio, 0.5);
}

#[test]
fn the_authored_quality_names_each_level_once() {
    for quality in [
        TemporalAntiAliasingQuality::Low,
        TemporalAntiAliasingQuality::Medium,
        TemporalAntiAliasingQuality::High,
    ] {
        assert_eq!(TemporalAntiAliasingQuality::from_index(quality.index()), Some(quality));
    }
    assert_eq!(TemporalAntiAliasingQuality::from_index(3), None);
}

#[test]
fn the_feature_jitters_and_reads_motion_only_in_views_it_resolves() {
    let feature = AcaciaTemporalAntiAliasingFeature::new();
    assert!(feature.jitter());
    assert!(feature.reads_motion());
    assert!(!feature.in_capture());
    assert_eq!(feature.id(), TEMPORAL_ANTI_ALIASING);
}

#[test]
fn temporal_resolve_requests_frames_until_it_settles_and_restarts_after_a_change() {
    use acacia_render::RenderConvergence;
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let mut world = World::new();
    render_view(&mut world, perspective_view());
    let feature = AcaciaTemporalAntiAliasingFeature::new();
    for frame in 0..256 {
        let history = store.begin(game_view(), shape(), Some(perspective_view()), &mut pool);
        let convergence = history.state().get_or_default::<RenderConvergence>();
        world.insert_resource(history);
        acacia_render::engine::run_feature_passes(&feature, &mut scene_graph(true, false), &world);
        if frame == 0 {
            assert!(!convergence.is_converged(), "a first resolve needs further frames");
        }
        if frame == 255 {
            assert!(convergence.is_converged(), "a static view eventually settles");
        }
        store.keep(
            game_view(),
            vec![(TEMPORAL_HDR.to_owned(), GpuTextureId::PLACEHOLDER)],
            &mut pool,
        );
        store.end_frame(&mut pool);
    }
    store.invalidate_convergence();
    let history = store.begin(game_view(), shape(), Some(perspective_view()), &mut pool);
    let convergence = history.state().get_or_default::<RenderConvergence>();
    world.insert_resource(history);
    acacia_render::engine::run_feature_passes(&feature, &mut scene_graph(true, false), &world);
    assert!(!convergence.is_converged(), "a scene edit restarts accumulation");

    // With the feature absent on the next frame, its request must vanish.
    store.begin(game_view(), shape(), Some(perspective_view()), &mut pool);
    assert!(convergence.is_converged(), "an inactive effect leaves no stale request");
}

#[test]
fn a_2d_view_keeps_its_unresolved_scene_color() {
    let mut world = World::new();
    render_view(&mut world, perspective_view());
    world.resource_mut::<CurrentRenderView>().space = RenderViewSpace::World2D;
    let mut graph = scene_graph(true, false);
    acacia_render::engine::run_feature_passes(&AcaciaTemporalAntiAliasingFeature::new(), &mut graph, &world);
    assert_eq!(graph.scene_color(), "hdr");
}
