use super::*;
use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{Resource, World};
use acacia_render::camera::CameraRenderType;
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, CameraRenderers, CameraSourceKind, CurrentRenderCamera, CurrentRenderView,
    CurrentViewHistory, KindCameras, RenderFrame, RenderOutputDescriptor, ViewKey,
};
use acacia_render3d::{Camera3D, render_camera_3d};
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
impl AcaciaRenderFeature for ObserveOutput {
    fn id(&self) -> &'static str {
        "test::ssr_output_pose"
    }
    fn name(&self) -> &str {
        "SSR actual output pose witness"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let observed = world
                .get_resource::<CurrentRenderView>()
                .zip(world.get_resource::<CurrentViewHistory>())
                .map(|(view, history)| Observed {
                    view: *view,
                    camera: world.resource::<CurrentRenderCamera>().entity,
                    key: history.key(),
                    frame: history.frame_index(),
                    extent: [graph.viewport_width(), graph.viewport_height()],
                    canonical: render_camera_3d(world)
                        .map(|(_, camera, pose)| (camera.view_matrix(&pose) * camera.projection_matrix()).to_glam()),
                });
            *world.resource::<Witness>().0.lock().unwrap() = observed;
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for ObserveOutput {}

#[derive(Clone, Copy)]
struct RetainedOutput {
    camera: Entity,
    pose: WorldTransform3D,
    view: CurrentRenderView,
    pre_exposure: f32,
    mismatch: bool,
}
impl Resource for RetainedOutput {}

fn output(world: &World) -> RenderOutputDescriptor {
    let state = world.resource::<RetainedOutput>();
    RenderOutputDescriptor::new(None, Some(state.view))
        .with_kind(Some(CameraSourceKind::Camera3D))
        .with_pre_exposure(state.pre_exposure)
}

fn cameras(world: &World) -> Vec<(i32, RenderOutputDescriptor)> {
    vec![(0, output(world))]
}

fn render(world: &mut World, frame: &mut RenderFrame<'_>, _: RenderOutputDescriptor) {
    let state = *world.resource::<RetainedOutput>();
    let camera = world.get_component::<Camera3D>(state.camera).unwrap().clone();
    let pose = *world.get_component::<WorldTransform3D>(state.camera).unwrap();
    world
        .get_component_mut::<Camera3D>(state.camera)
        .unwrap()
        .set_render_type(CameraRenderType::Base);
    *world.get_component_mut::<WorldTransform3D>(state.camera).unwrap() = acacia_ecs::engine::world_transform_3d(
        (state.pose.position()
            + if state.mismatch {
                (Vec3::X * 20.0).to_script()
            } else {
                Vector3::ZERO
            })
        .to_glam(),
        state.pose.rotation().to_glam(),
        state.pose.scale().to_glam(),
    );
    // Use the real driver and its output preparers. The actual retained view
    // and GPU uniforms stay fixed while the canonical resolver sees this pose.
    let descriptor = output(world);
    let result = catch_unwind(AssertUnwindSafe(|| frame.render_output(world, descriptor)));
    *world.get_component_mut::<Camera3D>(state.camera).unwrap() = camera;
    *world.get_component_mut::<WorldTransform3D>(state.camera).unwrap() = pose;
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
    // The entityless output renders as the cameras of a kind of its own,
    // in the kind slot this 3D scene leaves free.
    assert!(
        fixture
            .scene
            .world_mut()
            .resource::<CameraRenderers>()
            .kind_cameras(CameraSourceKind::Camera2D)
            .is_none()
    );
    fixture.scene.world_mut().insert_resource(Witness::default());
    fixture
        .scene
        .world_mut()
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(ObserveOutput));
    let (warm, _) = fixture.hit(1, "actual authored green hit before entityless control");
    let original = observed(fixture);
    let camera = original.camera.expect("the positive control is an authored output");
    let extent = (original.extent[0], original.extent[1]);
    let expected_jitter = acacia_render::jitter::jitter_clip(
        acacia_render::jitter::jitter_pixels(
            original.frame,
            acacia_render::jitter::jitter_phase_count(extent, extent),
        ),
        extent,
    );
    assert_eq!(original.view.jitter, expected_jitter);
    assert_eq!(original.canonical, Some(original.view.unjittered_view_projection));
    assert_eq!(
        original.view.view_projection,
        acacia_render::jitter::jitter_projection(original.view.unjittered_view_projection, expected_jitter,),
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
        .get_component::<WorldTransform3D>(camera)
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
        .resource_mut::<CameraRenderers>()
        .register_kind_cameras(CameraSourceKind::Camera2D, KindCameras::new(cameras, render));
    fixture
        .scene
        .world_mut()
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .set_render_type(CameraRenderType::Overlay);

    let result = catch_unwind(AssertUnwindSafe(|| {
        fixture.fallback_frame("cold real entityless view starts with probe fallback");
        fixture.hit(1, "matching canonical pose warms a real entityless green hit");
        let matched = observed(fixture);
        assert_eq!(matched.camera, None);
        assert_eq!(matched.view.entity, None);
        assert_eq!(matched.key.camera, None);
        assert_eq!(matched.key.kind, Some(CameraSourceKind::Camera3D));
        assert_eq!(matched.canonical, Some(matched.view.unjittered_view_projection));

        fixture.repaint(Vec3::Z);
        fixture.scene.world_mut().resource_mut::<RetainedOutput>().mismatch = true;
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
        assert_ne!(mismatched.canonical, Some(mismatched.view.unjittered_view_projection));
        println!("same actual entityless view/key/shape rejected the different canonical camera pose: {value:?}");

        fixture.scene.world_mut().resource_mut::<RetainedOutput>().mismatch = false;
        fixture.fallback_frame("mismatched frame did not publish source history");
        fixture.hit(2, "matching entityless pose recovers fresh blue source");
        fixture.repaint(Vec3::Y);
        fixture.hit(2, "entityless source replacement retains previous blue");
        fixture.hit(1, "entityless source replacement publishes green");
    }));

    let _ = fixture
        .scene
        .world_mut()
        .resource_mut::<CameraRenderers>()
        .remove_kind_cameras(CameraSourceKind::Camera2D);
    let _ = fixture.scene.world_mut().remove_resource::<RetainedOutput>();
    let _ = fixture.scene.world_mut().remove_resource::<Witness>();
    let removed = fixture
        .scene
        .world_mut()
        .resource_mut::<AcaciaRenderer>()
        .remove_feature("test::ssr_output_pose");
    *fixture.scene.world_mut().get_component_mut::<Camera3D>(camera).unwrap() = authored;
    *fixture
        .scene
        .world_mut()
        .get_component_mut::<WorldTransform3D>(camera)
        .unwrap() = pose;
    assert!(removed);
    if let Err(payload) = result {
        resume_unwind(payload);
    }
    fixture.fallback_frame("returning authored view must start fresh after its gap");
    fixture.hit(1, "ordinary authored view recovers after entityless outputs");
}
