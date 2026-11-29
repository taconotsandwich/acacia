use super::*;
use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_editor::viewport::ViewportSurfaceKind;

use acacia_render3d::{Camera3D, CameraEffects, CameraLens};
use glam::{Quat, Vec3};

pub fn renderer() -> Option<ViewportRenderer> {
    crate::viewport_world::shared_test_gpu().map(|gpu| ViewportRenderer::new_with_gpu(16, 16, gpu))
}

pub fn game_camera(renderer: &mut ViewportRenderer, focus: f32) -> Entity {
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(
        camera,
        Camera3D {
            lens: CameraLens {
                sensor_height: 32.0,
                aperture: 1.4,
                focus_distance: focus,
                blade_count: 7,
                blade_rotation: 13.0,
            },
            effects: CameraEffects::ALL,
            shutter_time: 0.01,
            iso: 400.0,
            ..Default::default()
        },
    );
    renderer.app.world.add_component(
        camera,
        GlobalTransform3D {
            position: Vec3::new(20.0, 5.0, 1.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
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
