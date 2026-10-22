use super::*;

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
fn camera_view_output(
    id: u32,
    viewport: CameraViewport,
    view_projection: glam::Mat4,
) -> RenderOutputDescriptor {
    let camera = Entity::new(id, 1);
    RenderOutputDescriptor {
        view: Some(CurrentRenderView {
            entity: Some(camera),
            space: RenderViewSpace::World3D,
            view_projection,
            camera_rotation: glam::Quat::IDENTITY,
            target_texture: None,
        }),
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
    let mut graph = RenderGraph::new(size, size);
    let target = FrameTarget::imported(
        crate::frame_target::FrameTargetKind::Swapchain,
        TextureHandle::PLACEHOLDER,
        size,
        size,
        acacia_gpu::TextureFormat::Rgba8UnormSrgb,
    );
    let settings = RenderTargetSettings::default();
    let mut frame = RenderPipelineFrame {
        graph: &mut graph,
        frame_target: &target,
        target_settings: &settings,
        drawn_targets: Vec::new(),
        once_per_frame: OncePerFrame::Every,
    };
    for output in outputs {
        frame.render_output(world, *output);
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
        render_history_frame(world, 64, &[output])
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
