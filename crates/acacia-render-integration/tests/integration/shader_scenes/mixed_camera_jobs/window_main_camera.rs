//! Cross-kind `acacia_render::window_main_camera` held against the driver's
//! planned render order across 2D and 3D cameras.

use acacia_app::FrameExecution;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ecs::{Entity, Resource, World, WorldTransform2D, WorldTransform3D};
use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat as GpuTextureFormat, TextureStore};
use acacia_render::{
    CameraClearMode, CameraRenderType, RenderOutputDescriptor, RenderOutputPreparers, window_main_camera,
};
use acacia_render2d::Camera2D;
use acacia_render3d::{Camera3D, CameraOverlayStack};

use super::bare_mixed_app;

#[derive(Default)]
struct PlannedWindowBaseCameras(Vec<Entity>);

impl Resource for PlannedWindowBaseCameras {}

fn record_planned_window_base_cameras(
    world: &mut World,
    outputs: &[RenderOutputDescriptor],
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let cameras: Vec<Entity> = outputs
        .iter()
        .filter(|output| output.target_texture().is_none())
        .filter_map(|output| output.camera_entity())
        .filter(|&entity| {
            world
                .get_component::<Camera3D>(entity)
                .is_none_or(|camera| camera.render_type() == CameraRenderType::Base)
        })
        .collect();
    world.insert_resource(PlannedWindowBaseCameras(cameras));
    Ok(())
}

fn spawn_camera_2d(world: &mut World, priority: i32) -> Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        Camera2D::default()
            .with_priority(priority)
            .with_clear_mode(CameraClearMode::DontClear),
    );
    world.add_component(entity, WorldTransform2D::default());
    entity
}

fn spawn_camera_3d(world: &mut World, priority: i32) -> Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        Camera3D::default()
            .with_priority(priority)
            .with_clear_mode(CameraClearMode::SolidColor),
    );
    world.add_component(entity, WorldTransform3D::default());
    entity
}

fn assert_matches_plan(app: &mut acacia_app::App, expected: Entity, label: &str) {
    app.run_frame(FrameExecution::UpdateAndRender);
    let planned = app
        .world
        .get_resource::<PlannedWindowBaseCameras>()
        .map(|recorded| recorded.0.clone())
        .unwrap_or_default();
    let last_base_in_plan = planned.last().copied();
    let selected = window_main_camera(&app.world);
    assert_eq!(
        last_base_in_plan,
        Some(expected),
        "{label}: driver plan last window base camera should be {expected:?}, \
         got {last_base_in_plan:?} (plan={planned:?})"
    );
    assert_eq!(
        selected, last_base_in_plan,
        "{label}: window_main_camera {selected:?} must match driver plan \
         last window base camera {last_base_in_plan:?}"
    );
}

#[test]
fn window_main_camera_matches_last_base_frame_camera_in_driver_plan() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    // Case 1: 3D over 2D, 2D over 3D, equal priority (3D spawned first),
    // render-texture camera with highest priority, and 3D Overlay camera.
    {
        let (mut app, _target, camera3d) = bare_mixed_app(&gpu, false);
        app.world
            .resource_mut::<RenderOutputPreparers>()
            .register_frame(record_planned_window_base_cameras);
        let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
        let rt = runtime_render_textures
            .create_with_gpu(
                32,
                32,
                GpuTextureFormat::Rgba8UnormSrgb,
                &gpu,
                &mut app.world.resource_mut::<TextureStore>(),
            )
            .expect("render texture");
        app.world.insert_resource(runtime_render_textures);
        let rt_ref = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(rt.value()));

        let camera2d = spawn_camera_2d(&mut app.world, 1);
        app.world
            .get_component_mut::<Camera3D>(camera3d)
            .unwrap()
            .set_priority(3);
        assert_matches_plan(&mut app, camera3d, "3D priority 3 over 2D priority 1");

        app.world
            .get_component_mut::<Camera2D>(camera2d)
            .unwrap()
            .set_priority(5);
        assert_matches_plan(&mut app, camera2d, "2D priority 5 over 3D priority 3");

        // Equal priority with 3D created before 2D: Camera2D draws last on top.
        app.world
            .get_component_mut::<Camera3D>(camera3d)
            .unwrap()
            .set_priority(5);
        assert_matches_plan(&mut app, camera2d, "equal priority (3D created first)");

        // Highest-priority 3D camera into a render texture is ignored.
        let rt_cam3d = spawn_camera_3d(&mut app.world, 100);
        app.world
            .get_component_mut::<Camera3D>(rt_cam3d)
            .unwrap()
            .set_target_texture(rt_ref)
            .unwrap();
        assert_matches_plan(&mut app, camera2d, "highest-priority 3D render-texture camera");

        // Highest-priority 2D camera into a render texture is ignored.
        let rt_cam2d = spawn_camera_2d(&mut app.world, 101);
        app.world
            .get_component_mut::<Camera2D>(rt_cam2d)
            .unwrap()
            .set_target_texture(rt_ref)
            .unwrap();
        assert_matches_plan(&mut app, camera2d, "highest-priority 2D render-texture camera");

        // 3D Overlay camera attached to camera3d is ignored even when 3D leads.
        app.world
            .get_component_mut::<Camera3D>(camera3d)
            .unwrap()
            .set_priority(10);
        let overlay = app.world.spawn();
        app.world.add_component(
            overlay,
            Camera3D::default()
                .with_render_type(CameraRenderType::Overlay)
                .with_priority(50),
        );
        app.world.add_component(overlay, WorldTransform3D::default());
        app.world
            .resource_mut::<CameraOverlayStack>()
            .add_overlay(camera3d, overlay);
        assert_matches_plan(&mut app, camera3d, "3D base with Overlay attached");

        // Equal priority within Camera3D: lower entity index wins and draws last.
        let camera3d_later = spawn_camera_3d(&mut app.world, 10);
        assert!(camera3d.index() < camera3d_later.index());
        assert_matches_plan(&mut app, camera3d, "equal priority within Camera3D");

        // Equal priority within Camera2D: lower entity index wins and draws last.
        app.world
            .get_component_mut::<Camera2D>(camera2d)
            .unwrap()
            .set_priority(20);
        let camera2d_later = spawn_camera_2d(&mut app.world, 20);
        assert!(camera2d.index() < camera2d_later.index());
        assert_matches_plan(&mut app, camera2d, "equal priority within Camera2D");
    }

    // Case 2: Equal priority with 2D created before 3D (lower entity index on 2D).
    {
        let (mut app, _target, initial_camera3d) = bare_mixed_app(&gpu, false);
        app.world
            .resource_mut::<RenderOutputPreparers>()
            .register_frame(record_planned_window_base_cameras);
        app.world.despawn(initial_camera3d);

        let camera2d = spawn_camera_2d(&mut app.world, 4);
        let camera3d = spawn_camera_3d(&mut app.world, 4);
        assert!(camera2d.index() < camera3d.index());
        assert_matches_plan(&mut app, camera2d, "equal priority (2D created first)");
    }
}
