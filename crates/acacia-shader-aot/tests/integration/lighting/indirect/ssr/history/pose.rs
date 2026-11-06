use super::*;
use acacia_ecs::{Resource, World};
use acacia_render::camera::CameraRenderType;
use acacia_render::{
    CameraSourceKind, CurrentRenderCamera, CurrentRenderView, CurrentViewHistory,
    InterleavedCameraJobs, PlannedOutput, RenderFeature, RenderGraph, RenderOutputDescriptor,
    RenderPipeline, RenderPipelineFrame, ViewKey,
};
use acacia_render3d::{Camera3D, render_camera3d};
use glam::Mat4;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Mutex;

#[derive(Clone, Copy)]
struct Observed {
    view: CurrentRenderView,
    camera: Option<Entity>,
    key: ViewKey,
    frame: u64,
    extent: [u32; 2],
    canonical: Option<Mat4>,
}

#[derive(Clone, Default)]
struct Witness(Arc<Mutex<Option<Observed>>>);
impl Resource for Witness {}

struct ObserveOutput;
impl RenderFeature for ObserveOutput {
    fn id(&self) -> &'static str {
        "test::ssr_output_pose"
    }
    fn name(&self) -> &str {
        "SSR actual output pose witness"
    }
    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let observed = world
            .get_resource::<CurrentRenderView>()
            .zip(world.get_resource::<CurrentViewHistory>())
            .map(|(view, history)| Observed {
                view: *view,
                camera: world.resource::<CurrentRenderCamera>().entity,
                key: history.key(),
                frame: history.frame_index(),
                extent: [graph.viewport_width(), graph.viewport_height()],
                canonical: render_camera3d(world).map(|(_, camera, pose)| {
                    camera.projection_matrix() * camera.view_matrix(&pose)
                }),
            });
        *world.resource::<Witness>().0.lock().unwrap() = observed;
    }
}

#[derive(Clone, Copy)]
struct RetainedOutput {
    camera: Entity,
    pose: GlobalTransform3D,
    view: CurrentRenderView,
    pre_exposure: f32,
    mismatch: bool,
}
impl Resource for RetainedOutput {}

fn output(world: &World) -> RenderOutputDescriptor {
    let state = world.resource::<RetainedOutput>();
    RenderOutputDescriptor {
        kind: Some(CameraSourceKind::Camera3D),
        view: Some(state.view),
        pre_exposure: state.pre_exposure,
        ..Default::default()
    }
}

fn cameras(world: &World) -> Vec<(Entity, i32)> {
    vec![(world.resource::<RetainedOutput>().camera, 0)]
}

fn plan(world: &World, _: Entity) -> Option<PlannedOutput> {
    Some(PlannedOutput::from(&output(world)))
}

fn render(world: &mut World, frame: &mut RenderPipelineFrame<'_>, _: Entity) {
    let state = *world.resource::<RetainedOutput>();
    let camera = world
        .get_component::<Camera3D>(state.camera)
        .unwrap()
        .clone();
    let pose = *world
        .get_component::<GlobalTransform3D>(state.camera)
        .unwrap();
    world
        .get_component_mut::<Camera3D>(state.camera)
        .unwrap()
        .render_type = CameraRenderType::Base;
    *world
        .get_component_mut::<GlobalTransform3D>(state.camera)
        .unwrap() = GlobalTransform3D {
        position: state.pose.position
            + if state.mismatch {
                Vec3::X * 20.0
            } else {
                Vec3::ZERO
            },
        ..state.pose
    };
    // Use the real driver and its output preparers. The actual retained view
    // and GPU uniforms stay fixed while the canonical resolver sees this pose.
    let descriptor = output(world);
    let result = catch_unwind(AssertUnwindSafe(|| frame.render_output(world, descriptor)));
    *world.get_component_mut::<Camera3D>(state.camera).unwrap() = camera;
    *world
        .get_component_mut::<GlobalTransform3D>(state.camera)
        .unwrap() = pose;
    match result {
        Ok(encoded) => assert!(encoded, "entityless canonical output must actually submit"),
        Err(payload) => resume_unwind(payload),
    }
}

fn observed(fixture: &mut HitScene) -> Observed {
    fixture
        .scene
        .world_mut()
        .resource::<Witness>()
        .0
        .lock()
        .unwrap()
        .expect("a real prepared view was built")
}

pub(super) fn check(fixture: &mut HitScene) {
    assert!(
        fixture
            .scene
            .world_mut()
            .get_resource::<InterleavedCameraJobs>()
            .is_none()
    );
    fixture
        .scene
        .world_mut()
        .insert_resource(Witness::default());
    fixture
        .scene
        .world_mut()
        .resource_mut::<RenderPipeline>()
        .add_feature(Box::new(ObserveOutput));
    let (warm, _) = fixture.hit(1, "actual authored green hit before entityless control");
    let original = observed(fixture);
    let camera = original
        .camera
        .expect("the positive control is an authored output");
    let extent = (original.extent[0], original.extent[1]);
    let expected_jitter = acacia_render::jitter::jitter_clip(
        acacia_render::jitter::jitter_pixels(
            original.frame,
            acacia_render::jitter::jitter_phase_count(extent, extent),
        ),
        extent,
    );
    assert_eq!(original.view.jitter, expected_jitter);
    assert_eq!(
        original.canonical,
        Some(original.view.unjittered_view_projection)
    );
    assert_eq!(
        original.view.view_projection,
        acacia_render::jitter::jitter_projection(
            original.view.unjittered_view_projection,
            expected_jitter,
        ),
        "the authored output uses its canonical pose with the current temporal jitter"
    );
    let authored = fixture
        .scene
        .world_mut()
        .get_component::<Camera3D>(camera)
        .unwrap()
        .clone();
    let pose = *fixture
        .scene
        .world_mut()
        .get_component::<GlobalTransform3D>(camera)
        .unwrap();
    fixture.scene.world_mut().insert_resource(RetainedOutput {
        camera,
        pose,
        pre_exposure: warm.pre_exposure,
        mismatch: false,
        view: CurrentRenderView {
            entity: None,
            ..original.view
        },
    });
    fixture
        .scene
        .world_mut()
        .insert_resource(InterleavedCameraJobs {
            cameras,
            plan,
            render,
        });
    fixture
        .scene
        .world_mut()
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .render_type = CameraRenderType::Overlay;

    let result = catch_unwind(AssertUnwindSafe(|| {
        fixture.fallback_frame("cold real entityless view starts with probe fallback");
        fixture.hit(
            1,
            "matching canonical pose warms a real entityless green hit",
        );
        let matched = observed(fixture);
        assert_eq!(matched.camera, None);
        assert_eq!(matched.view.entity, None);
        assert_eq!(matched.key.camera, None);
        assert_eq!(matched.key.kind, Some(CameraSourceKind::Camera3D));
        assert_eq!(
            matched.canonical,
            Some(matched.view.unjittered_view_projection)
        );

        fixture.repaint(Vec3::Z);
        fixture
            .scene
            .world_mut()
            .resource_mut::<RetainedOutput>()
            .mismatch = true;
        let current = fixture.frame();
        let value = physical_center(&current);
        near(
            value,
            fixture.fallback,
            "a mismatched resolver pose binds zero confidence",
        );
        assert!(
            source_pixels(&current, 2) >= 8,
            "mismatch frame must freshly draw the changed blue source"
        );
        let mismatched = observed(fixture);
        assert_eq!(mismatched.camera, None);
        assert_eq!(mismatched.view.entity, None);
        assert_eq!(mismatched.key, matched.key);
        assert_eq!(mismatched.extent, matched.extent);
        assert_eq!(
            mismatched.view.unjittered_view_projection,
            matched.view.unjittered_view_projection
        );
        assert_eq!(mismatched.frame, matched.frame + 1);
        assert!(mismatched.canonical.is_some());
        assert_ne!(
            mismatched.canonical,
            Some(mismatched.view.unjittered_view_projection)
        );
        println!(
            "same actual entityless view/key/shape rejected the different canonical camera pose: {value:?}"
        );

        fixture
            .scene
            .world_mut()
            .resource_mut::<RetainedOutput>()
            .mismatch = false;
        fixture.fallback_frame("mismatched frame did not publish source history");
        fixture.hit(2, "matching entityless pose recovers fresh blue source");
        fixture.repaint(Vec3::Y);
        fixture.hit(2, "entityless source replacement retains previous blue");
        fixture.hit(1, "entityless source replacement publishes green");
    }));

    let _ = fixture
        .scene
        .world_mut()
        .remove_resource::<InterleavedCameraJobs>();
    let _ = fixture
        .scene
        .world_mut()
        .remove_resource::<RetainedOutput>();
    let _ = fixture.scene.world_mut().remove_resource::<Witness>();
    let removed = fixture
        .scene
        .world_mut()
        .resource_mut::<RenderPipeline>()
        .remove_feature("test::ssr_output_pose");
    *fixture
        .scene
        .world_mut()
        .get_component_mut::<Camera3D>(camera)
        .unwrap() = authored;
    *fixture
        .scene
        .world_mut()
        .get_component_mut::<GlobalTransform3D>(camera)
        .unwrap() = pose;
    assert!(removed);
    if let Err(payload) = result {
        resume_unwind(payload);
    }
    fixture.fallback_frame("returning authored view must start fresh after its gap");
    fixture.hit(
        1,
        "ordinary authored view recovers after entityless outputs",
    );
}
