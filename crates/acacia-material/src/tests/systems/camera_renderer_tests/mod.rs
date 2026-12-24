//! A camera job draws with the renderer its camera names, and with the live
//! project pipeline when the camera names none.

use std::sync::{Arc, Mutex};

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, AcaciaRenderer3DId, CameraRenderers, FrameTargetDescriptor,
    engine::RhiRenderGraph,
};
use acacia_render3d::{CameraLens, ProjectionType};

use super::*;

fn make_camera(priority: i32) -> Camera3D {
    Camera3D::default()
        .with_priority(priority)
        .with_projection_type(ProjectionType::Perspective { aspect: 1.0 })
        .with_lens(CameraLens {
            field_of_view: std::f32::consts::FRAC_PI_2,
            near_clip: 0.1,
            far_clip: 100.0,
            ..CameraLens::default()
        })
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
    let mut named_camera = make_camera(1);
    acacia_render3d::engine::set_camera_3d_renderer(&mut named_camera, AcaciaRenderer3DId(base_renderer));
    let named = spawn_camera(&mut world, named_camera);
    let mut overlay_camera = make_camera(2).with_render_type(CameraRenderType::Overlay);
    acacia_render3d::engine::set_camera_3d_renderer(&mut overlay_camera, AcaciaRenderer3DId(overlay_renderer));
    let overlay = spawn_camera(&mut world, overlay_camera);
    let mut stack = CameraOverlayStack::default();
    stack.add_overlay(named, overlay);
    world.insert_resource(stack);

    let renderers = camera_render_jobs(&world)
        .into_iter()
        .map(|job| {
            let output = job.settings.render_output(Some(job.entity), job.is_main, None);
            (job.entity, output.renderer())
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
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |_graph, _world| {
            self.log.lock().unwrap().push(self.label);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for LabelFeature {}

fn labelled_pipeline(label: &'static str, log: &Arc<Mutex<Vec<&'static str>>>) -> AcaciaRenderer {
    let mut pipeline = AcaciaRenderer::new();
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
    world.insert_resource(RhiRenderGraph::new(4, 4));
    world.insert_resource(labelled_pipeline("project default", &log));
    acacia_render::config::assemble_renderers(&mut world, &acacia_loader::RendererManifest::default()).unwrap();
    world
        .resource_mut::<CameraRenderers>()
        .insert(named_renderer, labelled_pipeline("named", &log));
    register_camera_3d_frame(&mut world);
    spawn_camera(&mut world, make_camera(0));
    let mut cam1 = make_camera(1);
    acacia_render3d::engine::set_camera_3d_renderer(&mut cam1, AcaciaRenderer3DId(named_renderer));
    spawn_camera(&mut world, cam1);
    let mut cam2 = make_camera(2);
    acacia_render3d::engine::set_camera_3d_renderer(&mut cam2, AcaciaRenderer3DId(unbaked_renderer));
    spawn_camera(&mut world, cam2);

    acacia_render::render_pipeline_system(&mut world);

    // A camera naming a renderer the build did not bake falls back to the
    // project default rather than drawing nothing.
    assert_eq!(*log.lock().unwrap(), ["project default", "named", "project default"]);
}

/// Environment passes that only record that the frame prepared them.
struct RecordedEnvironment {
    log: Arc<Mutex<Vec<String>>>,
}

impl acacia_render3d::EnvironmentPassBuilder for RecordedEnvironment {
    fn prepare_frame(&self, _world: &mut World) -> Result<(), acacia_render3d::EnvironmentPrepareError> {
        self.log.lock().unwrap().push("environment prepared".into());
        Ok(())
    }
    fn build_frame(&self, _graph: &mut RhiRenderGraph, _world: &World, _update: acacia_render3d::SkyEnvironmentUpdate) {
    }
    fn build_view(&self, _graph: &mut RhiRenderGraph, _world: &World) {}
    fn build_aerial(&self, _graph: &mut RhiRenderGraph, _world: &World, _slices: u32) -> bool {
        false
    }
    fn build_sky(&self, _graph: &mut RhiRenderGraph, _world: &World) -> bool {
        false
    }
    fn build_clouds(&self, _graph: &mut RhiRenderGraph, _world: &World, _quality: acacia_render3d::CloudQuality) {}
    fn composite_clouds(&self, _graph: &mut RhiRenderGraph, _world: &World) {}
}

/// Records, as each output builds, the receiver views of the frame and how
/// the probe bake the frame captures ended so far.
struct RecordedOutput {
    log: Arc<Mutex<Vec<String>>>,
    bake: Mutex<crate::ReflectionBakeTicket>,
}

impl AcaciaRenderFeature for RecordedOutput {
    fn id(&self) -> &'static str {
        "test::recorded_output"
    }
    fn name(&self) -> &str {
        "recorded output"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |_graph, world| {
            let views = world.resource::<acacia_render::FrameRenderViews>();
            let captures = views.0.iter().filter(|view| view.capture).count();
            let bake = match self.bake.lock().unwrap().events.try_recv() {
                Ok(crate::ReflectionBakeEvent::Finished(Err(crate::ReflectionBakeError::Bake(error))))
                    if error.starts_with("Reflection capture setup failed") =>
                {
                    "failed in its capture".to_string()
                }
                Ok(event) => format!("{event:?}"),
                Err(_) => "pending".to_string(),
            };
            self.log.lock().unwrap().push(format!(
                "output: {} views, {captures} capture, bake {bake}",
                views.0.len()
            ));
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for RecordedOutput {}

/// The frame steps the Camera3D outputs read, receiver views, probe captures
/// and environment passes, all run before the first output builds.
#[test]
fn the_camera_3d_frame_steps_run_before_the_outputs_that_read_them() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let frame_target = FrameTargetDescriptor::game_view(4, 4).create(&gpu, &mut textures);
    let log = Arc::new(Mutex::new(Vec::new()));

    let mut world = camera_world();
    world.register_component::<acacia_light3d::ReflectionProbe>("ReflectionProbe");
    world.insert_resource(gpu);
    world.insert_resource(frame_target);
    world.insert_resource(RhiRenderGraph::new(4, 4));
    world.insert_resource(crate::reflections::ReflectionState::default());
    // A library without the capture shaders, so the capture step reports its
    // failure to the bake it was asked for when it runs.
    world.insert_resource(acacia_shader::ShaderVariantCache::new(Arc::new(
        acacia_shader::ShaderLibrary::new(),
    )));
    world.insert_resource(acacia_render3d::EnvironmentPasses(Arc::new(RecordedEnvironment {
        log: Arc::clone(&log),
    })));
    spawn_camera(&mut world, make_camera(0));
    let probe = world.spawn();
    world.add_component(probe, acacia_light3d::ReflectionProbe::default());
    world.add_component(probe, WorldTransform3D::identity());
    let mut requests = crate::ReflectionBakeRequests::default();
    let bake = requests.request(probe).unwrap();
    world.insert_resource(requests);
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(RecordedOutput {
        log: Arc::clone(&log),
        bake: Mutex::new(bake),
    }));
    world.insert_resource(pipeline);
    acacia_render::config::assemble_renderers(&mut world, &acacia_loader::RendererManifest::default()).unwrap();
    register_camera_3d_frame(&mut world);

    acacia_render::render_pipeline_system(&mut world);

    assert_eq!(
        *log.lock().unwrap(),
        [
            "environment prepared",
            "output: 2 views, 1 capture, bake failed in its capture"
        ]
    );
}
