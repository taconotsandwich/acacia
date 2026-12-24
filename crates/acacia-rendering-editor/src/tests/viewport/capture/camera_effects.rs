use super::*;
use acacia_ecs::Entity;
use acacia_editor::viewport::ViewportSurfaceKind;

use acacia_render::CameraRenderOverrides;
use acacia_render3d::{Camera3D, CameraLens};
use glam::{Quat, Vec3};

pub fn renderer() -> Option<ViewportRenderer> {
    crate::viewport_world::shared_test_gpu().map(|gpu| ViewportRenderer::new_with_gpu(16, 16, gpu))
}

pub fn game_camera(renderer: &mut ViewportRenderer, focus: f32) -> Entity {
    renderer
        .app
        .world
        .register_component::<CameraRenderOverrides>("CameraRenderOverrides");
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(
        camera,
        Camera3D::default()
            .with_lens(CameraLens {
                field_of_view: 0.5,
                near_clip: 0.3,
                far_clip: 300.0,
                sensor_height: 32.0,
                aperture: 1.4,
                focus_distance: focus,
                blade_count: 7,
                blade_rotation: 13.0,
            })
            .with_shutter_time(0.01)
            .with_iso(400.0),
    );
    let mut overrides = CameraRenderOverrides::default();
    overrides.set_feature_enabled("acacia::depth_of_field", true);
    overrides.set_feature_enabled("acacia::motion_blur", true);
    renderer.app.world.add_component(camera, overrides);
    renderer.app.world.add_component(
        camera,
        acacia_ecs::engine::world_transform_3d(Vec3::new(20.0, 5.0, 1.0), Quat::IDENTITY, Vec3::ONE),
    );
    camera
}

pub fn capture(renderer: &mut ViewportRenderer) {
    renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
}
