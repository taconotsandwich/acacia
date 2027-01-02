use super::*;
use acacia_core::engine::EntityBits;

/// The view histories the outputs were prepared with, in order.
#[derive(Default)]
struct PreparedHistories(Vec<Option<crate::view_history::CurrentViewHistory>>);

impl Resource for PreparedHistories {}

fn record_view_history(world: &mut World) {
    let history = world
        .get_resource::<crate::view_history::CurrentViewHistory>()
        .map(|history| history.clone());
    world.resource_mut::<PreparedHistories>().0.push(history);
}

/// The output of camera `id` seeing through `view_projection`.
fn camera_view_output(id: u32, viewport: CameraViewport, view_projection: glam::Mat4) -> RenderOutputDescriptor {
    let camera = Entity::new(id, 1);
    RenderOutputDescriptor {
        view: Some(CurrentRenderView::new(
            Some(camera),
            RenderViewSpace::World3D,
            view_projection,
            glam::Quat::IDENTITY,
            None,
        )),
        ..camera_output(id, CameraSourceKind::Camera3D, viewport)
    }
}

/// Render `outputs` as one frame into a frame target of `size`, then end
/// the frame, returning the view histories the outputs were prepared with.
fn render_history_frame(
    world: &mut World,
    size: u32,
    outputs: &[RenderOutputDescriptor],
) -> Vec<Option<crate::view_history::CurrentViewHistory>> {
    let mut graph = RhiRenderGraph::new(size, size);
    let target = FrameTarget::imported(
        crate::frame_target::FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        size,
        size,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    );
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame {
        graph: &mut graph,
        frame_target: &target,
        target_settings: &settings,
        drawn_targets: Vec::new(),
        once_per_frame: OncePerFrame::Every,
        last_output_succeeded: false,
    };
    for output in outputs {
        frame.render_output(world, output.clone());
    }
    crate::view_history::end_view_history_frame(world);
    std::mem::take(&mut world.resource_mut::<PreparedHistories>().0)
}

#[test]
fn each_output_renders_with_the_history_of_its_own_camera_view() {
    let mut world = World::new();
    world.insert_resource(pipeline_of("live"));
    world.insert_resource(crate::view_history::ViewHistoryStore::default());
    world.insert_resource(PreparedHistories::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], record_view_history);
    world.insert_resource(preparers);
    let moved = |x: f32| glam::Mat4::from_translation(glam::Vec3::new(x, 0.0, 0.0));
    let split = |x: f32| {
        [
            camera_view_output(1, half(0.0), moved(x)),
            camera_view_output(2, half(0.5), moved(x + 10.0)),
        ]
    };
    let frame_index_and_previous = |histories: Vec<Option<_>>| {
        histories
            .into_iter()
            .map(|history: Option<crate::view_history::CurrentViewHistory>| {
                let history = history.expect("each output has a view history");
                (history.frame_index(), history.previous_view_projection())
            })
            .collect::<Vec<_>>()
    };

    let first = render_history_frame(&mut world, 64, &split(1.0));
    assert_eq!(
        frame_index_and_previous(first),
        [(0, None), (0, None)],
        "a camera's first frame has no history"
    );
    let second = render_history_frame(&mut world, 64, &split(2.0));
    assert_eq!(
        frame_index_and_previous(second),
        [(1, Some(moved(1.0))), (1, Some(moved(11.0)))],
        "each camera reprojects from its own previous frame"
    );
    // Camera 2 is removed and comes back a frame later.
    render_history_frame(&mut world, 64, &split(3.0)[..1]);
    let back = render_history_frame(&mut world, 64, &split(4.0));
    assert_eq!(
        frame_index_and_previous(back),
        [(3, Some(moved(3.0))), (0, None)],
        "a camera that skipped a frame starts over"
    );
    let resized = render_history_frame(&mut world, 48, &split(5.0));
    assert_eq!(
        frame_index_and_previous(resized),
        [(0, None), (0, None)],
        "a resize starts every view over"
    );
}

#[test]
fn changing_the_project_renderer_restarts_a_views_history() {
    let mut world = World::new();
    world.insert_resource(pipeline_of("live"));
    world.insert_resource(crate::ViewHistoryStore::default());
    world.insert_resource(PreparedHistories::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], record_view_history);
    world.insert_resource(preparers);
    let first = AssetId::from_stable_name("history.renderer.first");
    let second = AssetId::from_stable_name("history.renderer.second");
    let mut renderers = CameraRenderers::default();
    renderers.insert(first, pipeline_of("first"));
    renderers.insert(second, pipeline_of("second"));
    renderers.set_default(CameraSourceKind::Camera3D, first);
    world.insert_resource(renderers);
    let output = camera_view_output(1, CameraViewport::FULL, glam::Mat4::IDENTITY);
    let index = |world: &mut World| {
        render_history_frame(world, 64, std::slice::from_ref(&output))
            .pop()
            .flatten()
            .expect("the output has a view history")
            .frame_index()
    };
    assert_eq!(index(&mut world), 0);
    assert_eq!(index(&mut world), 1);
    world
        .resource_mut::<CameraRenderers>()
        .set_default(CameraSourceKind::Camera3D, second);
    assert_eq!(
        index(&mut world),
        0,
        "changing the project renderer starts the view over"
    );
    let loading = AssetId::from_stable_name("history.renderer.loading");
    world
        .resource_mut::<CameraRenderers>()
        .set_default(CameraSourceKind::Camera3D, loading);
    assert_eq!(index(&mut world), 0);
    assert_eq!(index(&mut world), 1);
    world
        .resource_mut::<CameraRenderers>()
        .insert(loading, pipeline_of("loaded"));
    assert_eq!(
        index(&mut world),
        0,
        "loading the selected renderer starts the view over"
    );
}

/// The views the outputs were prepared with, in order.
#[derive(Default)]
struct PreparedViews(Vec<Option<CurrentRenderView>>);

impl Resource for PreparedViews {}

fn record_view(world: &mut World) {
    let view = world.get_resource::<CurrentRenderView>().map(|view| *view);
    world.resource_mut::<PreparedViews>().0.push(view);
}

/// Resolves its result over frames, so the views it draws in jitter.
struct JitterFeature;

impl crate::feature::AcaciaRenderFeature for JitterFeature {
    fn id(&self) -> &'static str {
        "test::jitter"
    }

    fn name(&self) -> &str {
        "Jitter"
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.add_pass("resolve", |_| {});
        });
    }

    fn jitter(&self) -> bool {
        true
    }
}

impl crate::engine::NativeRenderFeature for JitterFeature {
    fn draws_in_output(&self, world: &World) -> bool {
        world
            .get_resource::<CurrentRenderView>()
            .is_some_and(|view| view.space == RenderViewSpace::World3D)
    }
}

fn jitter_world(pipeline: AcaciaRenderer) -> World {
    let mut world = World::new();
    world.insert_resource(pipeline);
    world.insert_resource(crate::ViewHistoryStore::default());
    world.insert_resource(PreparedHistories::default());
    world.insert_resource(PreparedViews::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], record_view_history);
    preparers.register(&[], record_view);
    world.insert_resource(preparers);
    world
}

/// Render `output` as one frame, returning the view it was prepared with.
fn prepared_view(world: &mut World, output: RenderOutputDescriptor) -> CurrentRenderView {
    render_history_frame(world, 64, &[output]);
    std::mem::take(&mut world.resource_mut::<PreparedViews>().0)
        .pop()
        .flatten()
        .expect("the output has a view")
}

fn moved(x: f32) -> glam::Mat4 {
    glam::Mat4::from_translation(glam::Vec3::new(x, 0.0, 0.0))
}

#[test]
fn a_view_drawn_by_a_jittering_feature_jitters_on_every_frame_of_its_history_but_the_first() {
    use crate::jitter::{JITTER_PHASES, jitter_clip, jitter_pixels, jitter_projection};

    let mut pipeline = pipeline_of("live");
    pipeline.add_feature(Box::new(JitterFeature));
    let mut world = jitter_world(pipeline);
    let output = |x: f32| camera_view_output(1, CameraViewport::FULL, moved(x));
    let jitter = |frame: u64| jitter_clip(jitter_pixels(frame, JITTER_PHASES), (64, 64));

    let first = prepared_view(&mut world, output(1.0));
    assert_eq!(
        (first.jitter, first.view_projection, first.previous_view_projection),
        (glam::Vec2::ZERO, moved(1.0), moved(1.0)),
        "a view's first frame has no history to resolve a jitter against"
    );

    let second = prepared_view(&mut world, output(2.0));
    assert_ne!(jitter(1), glam::Vec2::ZERO);
    assert_eq!((second.jitter, second.previous_jitter), (jitter(1), glam::Vec2::ZERO));
    assert_eq!(second.unjittered_view_projection, moved(2.0));
    assert_eq!(second.view_projection, jitter_projection(moved(2.0), jitter(1)));
    assert_eq!(
        second.previous_view_projection,
        moved(1.0),
        "the previous frame is the unjittered one"
    );

    let third = prepared_view(&mut world, output(3.0));
    assert_eq!((third.jitter, third.previous_jitter), (jitter(2), jitter(1)));
    assert_eq!(third.previous_view_projection, moved(2.0));
}

#[test]
fn a_view_jitters_only_in_a_pipeline_whose_active_features_resolve_over_frames() {
    let mut off = pipeline_of("live");
    off.add_feature_enabled(Box::new(JitterFeature), false);
    let mut world = jitter_world(off);
    for x in [1.0, 2.0, 3.0] {
        let view = prepared_view(&mut world, camera_view_output(1, CameraViewport::FULL, moved(x)));
        assert_eq!((view.jitter, view.view_projection), (glam::Vec2::ZERO, moved(x)));
    }
}

#[test]
fn a_capture_never_jitters() {
    let mut pipeline = pipeline_of("live");
    pipeline.add_feature(Box::new(JitterFeature));
    let mut world = jitter_world(pipeline);
    for x in [1.0, 2.0, 3.0] {
        let capture = RenderOutputDescriptor {
            capture: true,
            ..camera_view_output(1, CameraViewport::FULL, moved(x))
        };
        let view = prepared_view(&mut world, capture);
        assert_eq!(
            (view.jitter, view.view_projection),
            (glam::Vec2::ZERO, moved(x)),
            "a capture is a still no later frame resolves"
        );
    }
}

/// Samples each pixel's motion, so the outputs it draws in write motion.
struct MotionFeature;

impl crate::feature::AcaciaRenderFeature for MotionFeature {
    fn id(&self) -> &'static str {
        "test::motion"
    }

    fn name(&self) -> &str {
        "Motion"
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.add_pass("blur", |_| {});
        });
    }

    fn reads_motion(&self) -> bool {
        true
    }
}

impl crate::engine::NativeRenderFeature for MotionFeature {}

/// Whether each output was prepared to write motion, in order.
#[derive(Default)]
struct PreparedMotion(Vec<bool>);

impl Resource for PreparedMotion {}

fn record_motion(world: &mut World) {
    let motion = world.resource::<CurrentRenderCameraOutput>().motion_vectors;
    world.resource_mut::<PreparedMotion>().0.push(motion);
}

/// Whether one frame of a camera output, a capture or not, drawn with the
/// motion reader enabled or not, was prepared to write motion.
fn writes_motion(reader_enabled: bool, capture: bool) -> bool {
    let mut pipeline = pipeline_of("live");
    pipeline.add_feature_enabled(Box::new(MotionFeature), reader_enabled);
    let mut world = jitter_world(pipeline);
    world.insert_resource(PreparedMotion::default());
    world
        .resource_mut::<RenderOutputPreparers>()
        .register(&[], record_motion);
    let output = RenderOutputDescriptor {
        capture,
        ..camera_view_output(1, CameraViewport::FULL, moved(1.0))
    };
    render_history_frame(&mut world, 64, &[output]);
    let prepared = std::mem::take(&mut world.resource_mut::<PreparedMotion>().0);
    assert_eq!(prepared.len(), 1);
    prepared[0]
}

#[test]
fn an_output_writes_motion_only_when_an_active_feature_drawing_in_it_samples_motion() {
    assert!(writes_motion(true, false));
    assert!(!writes_motion(false, false), "a disabled reader samples nothing");
    assert!(!writes_motion(true, true), "a capture is a still");
}

/// Whether each output was prepared as jittered, in order.
#[derive(Default)]
struct PreparedJitters(Vec<bool>);

impl Resource for PreparedJitters {}

fn record_jitters(world: &mut World) {
    let jitters = world.resource::<CurrentRenderCameraOutput>().jitters;
    world.resource_mut::<PreparedJitters>().0.push(jitters);
}

/// Whether one frame of a camera output, a capture or not, drawn with the
/// jittering feature enabled or not, was prepared as jittered.
fn prepared_as_jittered(feature_enabled: bool, capture: bool) -> bool {
    let mut pipeline = pipeline_of("live");
    pipeline.add_feature_enabled(Box::new(JitterFeature), feature_enabled);
    let mut world = jitter_world(pipeline);
    world.insert_resource(PreparedJitters::default());
    world
        .resource_mut::<RenderOutputPreparers>()
        .register(&[], record_jitters);
    let output = RenderOutputDescriptor {
        capture,
        ..camera_view_output(1, CameraViewport::FULL, moved(1.0))
    };
    render_history_frame(&mut world, 64, &[output]);
    let prepared = std::mem::take(&mut world.resource_mut::<PreparedJitters>().0);
    assert_eq!(prepared.len(), 1);
    prepared[0]
}

#[test]
fn the_camera_output_says_whether_its_view_jitters() {
    assert!(
        prepared_as_jittered(true, false),
        "even a first frame, whose jitter is zero, is drawn for a resolve"
    );
    assert!(
        !prepared_as_jittered(false, false),
        "a disabled feature resolves nothing"
    );
    assert!(!prepared_as_jittered(true, true), "a capture is a still");
}

#[test]
fn a_view_an_enabled_temporal_feature_does_not_draw_in_stays_unjittered() {
    let mut pipeline = pipeline_of("live");
    pipeline.add_feature(Box::new(JitterFeature));
    let mut world = jitter_world(pipeline);
    for x in [1.0, 2.0, 3.0] {
        let mut output = camera_view_output(1, CameraViewport::FULL, moved(x));
        output.kind = Some(CameraSourceKind::Camera2D);
        output.view.as_mut().unwrap().space = RenderViewSpace::World2D;
        let view = prepared_view(&mut world, output);
        assert_eq!((view.jitter, view.view_projection), (glam::Vec2::ZERO, moved(x)));
    }
}

#[path = "view_history/cut.rs"]
mod cut;
