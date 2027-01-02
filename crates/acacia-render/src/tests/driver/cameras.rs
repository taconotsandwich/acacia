//! A frame renders the cameras of every kind registered with
//! [`CameraRenderers::register_kind_cameras`], through
//! [`AcaciaRenderPipelineFrame::render_cameras`].

use acacia_core::engine::EntityBits;
use std::sync::Mutex;

use super::*;
use crate::driver::cameras::prepare_frame;

fn camera(id: u32, kind: CameraSourceKind, is_main: bool) -> RenderOutputDescriptor {
    RenderOutputDescriptor::new(Some(Entity::new(id, 1)), None)
        .with_kind(Some(kind))
        .with_is_main_camera(is_main)
}

/// Two base cameras, the first with an overlay at its priority; the second
/// is the main camera.
fn cameras_3d(_: &World) -> Vec<(i32, RenderOutputDescriptor)> {
    vec![
        (0, camera(1, CameraSourceKind::Camera3D, false)),
        (0, camera(2, CameraSourceKind::Camera3D, false)),
        (2, camera(3, CameraSourceKind::Camera3D, true)),
    ]
}

/// Four cameras, the last of which the kind names its main camera.
fn cameras_2d(_: &World) -> Vec<(i32, RenderOutputDescriptor)> {
    vec![
        (-1, camera(11, CameraSourceKind::Camera2D, false)),
        (0, camera(12, CameraSourceKind::Camera2D, false)),
        (1, camera(13, CameraSourceKind::Camera2D, false)),
        (3, camera(14, CameraSourceKind::Camera2D, true)),
    ]
}

fn no_cameras(_: &World) -> Vec<(i32, RenderOutputDescriptor)> {
    Vec::new()
}

/// A kind's cameras, as [`KindCameras::new`] takes them.
type Cameras = fn(&World) -> Vec<(i32, RenderOutputDescriptor)>;

fn render(world: &mut World, frame: &mut RenderFrame<'_>, output: RenderOutputDescriptor) {
    frame.render_output(world, output);
}

fn world_with(kinds: &[(CameraSourceKind, Cameras)]) -> World {
    let mut world = World::new();
    world.insert_resource(pipeline_of("live"));
    world.insert_resource(RhiRenderGraph::new(64, 64));
    world.insert_resource(PreparedCameras::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], record_prepared_camera);
    world.insert_resource(preparers);
    let mut renderers = CameraRenderers::default();
    for &(kind, cameras) in kinds {
        renderers.register_kind_cameras(kind, KindCameras::new(cameras, render));
    }
    world.insert_resource(renderers);
    world
}

/// Render one frame as [`render_pipeline_system`] does once the frame is
/// admitted.
fn render_frame(world: &mut World, target: &FrameTarget) {
    render_admitted_frame_owned(
        world,
        target,
        &RenderTargetSettings::default(),
        prepare_frame,
        render_planned_cameras,
    );
}

/// The cameras the frame's outputs rendered: entity index, kind and whether
/// each was the main camera.
fn rendered(world: &World) -> Vec<(Option<u32>, Option<CameraSourceKind>, bool)> {
    world
        .resource::<PreparedCameras>()
        .0
        .iter()
        .map(|camera| (camera.entity.map(|entity| entity.index()), camera.kind, camera.is_main))
        .collect()
}

const CAMERA_3D: Option<CameraSourceKind> = Some(CameraSourceKind::Camera3D);
const CAMERA_2D: Option<CameraSourceKind> = Some(CameraSourceKind::Camera2D);

#[test]
fn cameras_of_two_kinds_render_by_priority_and_the_earlier_kind_first_at_equal_priority() {
    let mut world = world_with(&[
        (CameraSourceKind::Camera2D, cameras_2d),
        (CameraSourceKind::Camera3D, cameras_3d),
    ]);

    render_frame(&mut world, &frame_target());

    // Camera3D is the base kind, so only its camera is the main camera, and
    // an overlay renders right after its base camera.
    assert_eq!(
        rendered(&world),
        [
            (Some(11), CAMERA_2D, false),
            (Some(1), CAMERA_3D, false),
            (Some(2), CAMERA_3D, false),
            (Some(12), CAMERA_2D, false),
            (Some(13), CAMERA_2D, false),
            (Some(3), CAMERA_3D, true),
            (Some(14), CAMERA_2D, false),
        ]
    );
}

#[test]
fn a_registered_kind_renders_its_cameras_without_other_wiring() {
    let mut world = world_with(&[(CameraSourceKind::Camera2D, cameras_2d)]);

    render_frame(&mut world, &frame_target());

    assert_eq!(
        rendered(&world),
        [
            (Some(11), CAMERA_2D, false),
            (Some(12), CAMERA_2D, false),
            (Some(13), CAMERA_2D, false),
            (Some(14), CAMERA_2D, true),
        ]
    );
}

#[test]
fn the_default_output_renders_first_when_the_base_kind_has_no_camera() {
    let default = (None, None, true);
    let mut world = world_with(&[
        (CameraSourceKind::Camera3D, no_cameras),
        (CameraSourceKind::Camera2D, cameras_2d),
    ]);
    render_frame(&mut world, &frame_target());
    assert_eq!(
        rendered(&world),
        [
            default,
            (Some(11), CAMERA_2D, false),
            (Some(12), CAMERA_2D, false),
            (Some(13), CAMERA_2D, false),
            (Some(14), CAMERA_2D, false),
        ]
    );

    let mut world = world_with(&[]);
    render_frame(&mut world, &frame_target());
    assert_eq!(rendered(&world), [default]);
}

#[test]
fn a_removed_kind_no_longer_renders_its_cameras() {
    let mut world = world_with(&[(CameraSourceKind::Camera2D, cameras_2d)]);
    let removed = world
        .resource_mut::<CameraRenderers>()
        .remove_kind_cameras(CameraSourceKind::Camera2D);
    assert!(removed.is_some());
    assert!(
        world
            .resource::<CameraRenderers>()
            .kind_cameras(CameraSourceKind::Camera2D)
            .is_none()
    );

    render_frame(&mut world, &frame_target());

    assert_eq!(rendered(&world), [(None, None, true)]);
}

/// What the frame did, in order.
#[derive(Default)]
struct Steps(Mutex<Vec<String>>);

impl Resource for Steps {}

fn step(world: &World, step: String) {
    world.resource::<Steps>().0.lock().unwrap().push(step);
}

fn prepare_frame_step(
    world: &mut World,
    outputs: &[RenderOutputDescriptor],
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    step(world, format!("prepare {} outputs", outputs.len()));
    Ok(())
}

fn before_cameras_step(world: &mut World, frame: &mut RenderFrame<'_>) {
    step(world, format!("before cameras, drawn {}", frame.has_drawn(None)));
}

fn output_step(world: &mut World) {
    let camera = world
        .resource::<CurrentRenderCamera>()
        .entity
        .map(|entity| entity.index());
    step(world, format!("output {camera:?}"));
}

struct FramePass;

impl crate::feature::AcaciaRenderFeature for FramePass {
    fn id(&self) -> &'static str {
        "frame_pass"
    }

    fn name(&self) -> &str {
        "frame pass"
    }

    fn add_frame_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |_graph, world| {
            step(world, "frame passes".into());
        });
    }

    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for FramePass {}

fn failing_frame_step(
    _: &mut World,
    _: &[RenderOutputDescriptor],
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    Err("frame preparation failed".into())
}

#[test]
fn frame_steps_run_before_the_frame_passes_and_the_camera_outputs() {
    let mut world = world_with(&[(CameraSourceKind::Camera3D, cameras_3d)]);
    world.resource_mut::<AcaciaRenderer>().add_feature(Box::new(FramePass));
    world.insert_resource(Steps::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], output_step);
    preparers.register_frame(prepare_frame_step);
    preparers.register_before_cameras(before_cameras_step);
    world.insert_resource(preparers);

    render_frame(&mut world, &frame_target());

    assert_eq!(
        *world.resource::<Steps>().0.lock().unwrap(),
        [
            "prepare 3 outputs",
            "frame passes",
            "before cameras, drawn false",
            "output Some(1)",
            "output Some(2)",
            "output Some(3)",
        ]
    );
}

#[test]
fn a_failing_frame_step_fails_the_frame_before_any_output() {
    let mut world = world_with(&[(CameraSourceKind::Camera3D, cameras_3d)]);
    world
        .resource_mut::<RenderOutputPreparers>()
        .register_frame(failing_frame_step);
    let target = frame_target();

    render_frame(&mut world, &target);

    assert!(rendered(&world).is_empty());
    assert!(target.render_result().is_err());
}
