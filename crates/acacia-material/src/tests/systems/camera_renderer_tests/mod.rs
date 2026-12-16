//! A camera job draws with the renderer its camera names, and with the live
//! project pipeline when the camera names none.

use std::sync::{Arc, Mutex};

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderPipeline, AcaciaRenderer3DId, CameraRenderers, FrameTargetDescriptor, RenderGraph,
};
use acacia_render3d::ProjectionType;

use super::*;

fn make_camera(priority: i32) -> Camera3D {
    Camera3D {
        priority,
        projection_type: ProjectionType::Perspective {
            fov_y: std::f32::consts::FRAC_PI_2,
            aspect: 1.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    }
}

fn camera_world() -> World {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world
}

fn spawn_camera(world: &mut World, camera: Camera3D) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, camera);
    world.add_component(entity, WorldTransform3D::identity());
    entity
}

#[test]
fn each_camera_job_carries_the_renderer_its_camera_names() {
    let mut world = camera_world();
    let base_renderer = AssetId::from_stable_name("base-camera-renderer");
    let overlay_renderer = AssetId::from_stable_name("overlay-camera-renderer");
    let unnamed = spawn_camera(&mut world, make_camera(0));
    let named = spawn_camera(
        &mut world,
        Camera3D {
            renderer: AcaciaRenderer3DId(base_renderer),
            ..make_camera(1)
        },
    );
    let overlay = spawn_camera(
        &mut world,
        Camera3D {
            render_type: CameraRenderType::Overlay,
            renderer: AcaciaRenderer3DId(overlay_renderer),
            ..make_camera(2)
        },
    );
    let mut stack = CameraOverlayStack::default();
    stack.add_overlay(named, overlay);
    world.insert_resource(stack);

    let renderers = camera_render_jobs(&world)
        .into_iter()
        .map(|job| {
            let output = job.settings.render_output(Some(job.entity), job.is_main, None);
            (job.entity, output.renderer)
        })
        .collect::<Vec<_>>();

    assert_eq!(
        renderers,
        [
            (unnamed, None),
            (named, Some(base_renderer)),
            (overlay, Some(overlay_renderer)),
        ]
    );
}

/// Records the label of the pipeline that built it.
struct LabelFeature {
    label: &'static str,
    log: Arc<Mutex<Vec<&'static str>>>,
}

impl AcaciaRenderFeature for LabelFeature {
    fn id(&self) -> &'static str {
        "test::label"
    }
    fn name(&self) -> &str {
        self.label
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {
        self.log.lock().unwrap().push(self.label);
    }
}

fn labelled_pipeline(label: &'static str, log: &Arc<Mutex<Vec<&'static str>>>) -> AcaciaRenderPipeline {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(LabelFeature {
        label,
        log: Arc::clone(log),
    }));
    pipeline
}

#[path = "publication.rs"]
mod publication;

#[test]
fn render3d_pipeline_builds_each_camera_with_its_renderer() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    publication::prove(&gpu);
    let mut textures = TextureStore::new();
    let frame_target = FrameTargetDescriptor::game_view(4, 4).create(&gpu, &mut textures);
    let log = Arc::new(Mutex::new(Vec::new()));
    let named_renderer = AssetId::from_stable_name("named-camera-renderer");
    let unbaked_renderer = AssetId::from_stable_name("unbaked-camera-renderer");

    let mut world = camera_world();
    world.insert_resource(gpu);
    world.insert_resource(frame_target);
    world.insert_resource(RenderGraph::new(4, 4));
    world.insert_resource(labelled_pipeline("project default", &log));
    let mut renderers = CameraRenderers::default();
    renderers.insert(named_renderer, labelled_pipeline("named", &log));
    world.insert_resource(renderers);
    spawn_camera(&mut world, make_camera(0));
    spawn_camera(
        &mut world,
        Camera3D {
            renderer: AcaciaRenderer3DId(named_renderer),
            ..make_camera(1)
        },
    );
    spawn_camera(
        &mut world,
        Camera3D {
            renderer: AcaciaRenderer3DId(unbaked_renderer),
            ..make_camera(2)
        },
    );

    render_3d_pipeline_system(&mut world);

    // A camera naming a renderer the build did not bake falls back to the
    // project default rather than drawing nothing.
    assert_eq!(*log.lock().unwrap(), ["project default", "named", "project default"]);
}
